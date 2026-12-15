// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 定时锁频调度器：按时段切换 LTE/NR 锁频，可选切换飞行模式；
//! 长时间无服务时自动解锁恢复，并推送通知。

use chrono::Timelike;
use crate::{log_info, log_warn};
use crate::atclient::AtClient;
use crate::config::{BandLock, ScheduleConfig};
use crate::notify::{Notification, NotifyKind, Notifier, SENDER_SIGNAL};
use crate::schedconfig::{SchedStatusDto, next_switch_at, next_switch_time, parse_hhmm, seconds_to_next_switch, split_list};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// 扫频结束后留给模组重新驻留的时间，这段时间内不做无服务判定。
const SCAN_RECOVERY_GRACE: Duration = Duration::from_secs(60);

/// 连续失败退避上限：坏配置（如 type=3 但 bands 为空）不能每个检测周期
/// 都复位一次射频/推一条通知，重试间隔指数拉长到封顶。
const FAIL_BACKOFF_MAX: Duration = Duration::from_secs(1800);

/// 重连后补下发锁频的静默期。
///
/// USB 重新枚举 / 模组自重启会把锁频清掉，此时必须重新下发一次，否则「夜里锁了
/// B8、模组重启后就一直不锁」——用户不在页面跟前根本发现不了。
/// 但链路抖动会让 connected 反复跳变，每次跳变都补一次 `CFUN=0/1` + 锁频
/// 会把模组拖进复位循环，所以刚下发过（默认 2 分钟内）就不再重复。
const REAPPLY_AFTER_RECONNECT_QUIET: Duration = Duration::from_secs(120);

/// SSB 默认按 30kHz 子载波间隔的频段（sub-6 的 TDD 中高频段）。
const NR_30KHZ_BANDS: &[i64] = &[41, 48, 77, 78, 79];
/// 走 120kHz 的毫米波频段，其余（FDD 与低频段）按 15kHz。
const NR_MMWAVE_BANDS: &[i64] = &[257, 258, 260, 261];

#[derive(Clone, PartialEq)]
pub struct LockPair {
    pub lte: BandLock,
    pub nr: BandLock,
}

pub struct Scheduler {
    client: Arc<AtClient>,
    notifier: Arc<Notifier>,
    ctx: tokio::sync::watch::Receiver<bool>,

    state: Arc<RwLock<SchedState>>,
}

pub struct SchedState {
    pub cfg: ScheduleConfig,
    pub last_service_at: Instant,
    pub current_mode: String,
    pub switch_count: i64,
    pub last_applied: LockPair,
    pub applied: bool,
    pub announced: bool,
    /// 最近一次成功下发锁频的时刻（用于重连补下发的静默期判断）。
    pub applied_at: Instant,
    /// 已处理过的 AT 连接代次：模组重连后锁频会失效，靠它识别「需要补下发」。
    pub connect_epoch: u64,
    /// 连续下发失败次数（退避用）：成功或配置热替换时清零。
    pub fail_count: u32,
    /// 退避窗口：此刻之前不再重试下发（时段切换不受限）。
    pub retry_not_before: Option<Instant>,
}

impl Scheduler {
    pub fn new(
        cfg: ScheduleConfig,
        client: Arc<AtClient>,
        notifier: Arc<Notifier>,
        ctx: tokio::sync::watch::Receiver<bool>,
    ) -> Arc<Scheduler> {
        Arc::new(Scheduler {
            client,
            notifier,
            ctx,
            state: Arc::new(RwLock::new(SchedState {
                cfg,
                last_service_at: Instant::now(),
                current_mode: String::new(),
                switch_count: 0,
                last_applied: LockPair { lte: BandLock { type_: -1, ..Default::default() }, nr: BandLock { type_: -1, ..Default::default() } },
                applied: false,
                announced: false,
                applied_at: Instant::now(),
                connect_epoch: 0,
                fail_count: 0,
                retry_not_before: None,
            })),
        })
    }

    pub async fn config(&self) -> ScheduleConfig {
        self.state.read().await.cfg.clone()
    }

    /// 热替换配置。下一个检测周期就会按新配置判断。
    pub async fn set_config(&self, cfg: ScheduleConfig) {
        let mut s = self.state.write().await;
        s.cfg = cfg;
        s.announced = false;
        // 新配置（可能已修好频段）值得立即重试，不继承旧配置的退避窗口。
        s.fail_count = 0;
        s.retry_not_before = None;
    }

    pub async fn status(&self) -> SchedStatusDto {
        let s = self.state.read().await;
        // 三个时间字段取同一个 now：分别取会让「插件时间 / 下次切换 / 倒计时」
        // 相差几秒，用户拿它们互相校对就会觉得对不上。
        let now = crate::nettime::now();
        SchedStatusDto {
            current_mode: s.current_mode.clone(),
            next_switch: next_switch_at(&s.cfg, now),
            switch_count: s.switch_count,
            applied: s.applied,
            next_switch_time: next_switch_time(&s.cfg, now),
            next_switch_in: seconds_to_next_switch(&s.cfg, now).unwrap_or(-1),
            server_time: now.format("%Y-%m-%d %H:%M:%S").to_string(),
        }
    }

    /// 即使当前未启用也要保持轮询：用户可能在 WebUI 里随时打开开关。
    ///
    /// 这个循环是**唯一**的调度入口，与浏览器、LuCI 页面完全无关：页面关掉、
    /// 手机断网、没人登录，只要守护进程在跑，到点就切。
    pub async fn run(self: Arc<Self>) {
        loop {
            /*
             * 睡多久：取「检测间隔」与「距下一个切换点」的较小值。
             *
             * 只按检测间隔睡的话，间隔设成 1 小时就等于切换点最多晚 1 小时生效 ——
             * 22:00 的配置 22:59 才下发，用户会认为「定时根本没生效」。
             * 按切换点醒则保证到点后 1 秒内判定一次；期间仍按检测间隔做无服务巡检。
             */
            let wait = {
                let s = self.state.read().await;
                let mut wait = s.cfg.check_interval;
                if let Some(secs) = seconds_to_next_switch(&s.cfg, crate::nettime::now()) {
                    // +1 秒跨过端点：正好落在 22:00:00 时 is_night 已按夜间算
                    let to_boundary = Duration::from_secs(secs.max(0) as u64 + 1);
                    if to_boundary < wait {
                        wait = to_boundary;
                    }
                }
                // 兜底下限：时钟回拨 / 端点刚过去时不要空转
                wait.max(Duration::from_secs(1))
            };
            if !sleep_ctx(&self.ctx, wait).await {
                return;
            }

            self.announce().await;

            // 模组重连（USB 重枚举 / 模组复位）后锁频已丢，标记成「待下发」，
            // 交给本轮 tick 重新走一遍；静默期内不重复，避免抖动引发 CFUN 反复切换。
            self.note_reconnect().await;

            let (enabled, connected) = {
                let s = self.state.read().await;
                (s.cfg.enabled, self.client.connected())
            };
            if !enabled || !connected {
                continue;
            }

            // 扫频会独占模组几分钟，跳过本轮并把计时起点推到现在。
            if self.client.long_command_active() {
                self.state.write().await.last_service_at = Instant::now();
                continue;
            }

            self.tick().await;
        }
    }

    /// 记录 AT 连接代次；代次变化说明模组重连过，模组侧的锁频已被清空。
    ///
    /// 静默期内**不消费**这次代次变化：若先更新 connect_epoch 再因静默期跳过，
    /// 下一轮 tick 会认为「没有新重连」而永久漏掉这次锁频重下发。
    async fn note_reconnect(&self) {
        let epoch = self.client.connect_epoch();
        let mut s = self.state.write().await;
        if epoch == s.connect_epoch {
            return;
        }
        if s.applied && s.applied_at.elapsed() < REAPPLY_AFTER_RECONNECT_QUIET {
            // 仍在静默期：保留旧代次，下一轮再判，事件不丢
            return;
        }
        s.connect_epoch = epoch;
        if s.applied {
            log_info!("模组重连，按当前时段重新下发锁频");
            s.applied = false;
        }
    }

    async fn announce(&self) {
        let mut s = self.state.write().await;
        if s.announced {
            return;
        }
        s.announced = true;
        if !s.cfg.enabled {
            log_info!("定时锁频未启用");
            return;
        }
        log_info!(
            "定时锁频已启用：检测间隔 {}s，无服务超时 {}s",
            s.cfg.check_interval.as_secs(),
            s.cfg.no_service_limit.as_secs()
        );
        log_info!(
            "  夜间模式 {} ({} - {})，日间模式 {}",
            enabled_text(s.cfg.night_enabled),
            s.cfg.night_start,
            s.cfg.night_end,
            enabled_text(s.cfg.day_enabled)
        );
    }

    async fn tick(&self) {
        let now = crate::nettime::now();
        let target = self.target_mode(now).await;
        let want = self.lock_for(&target).await;

        let (mode, applied, last) = {
            let s = self.state.read().await;
            (s.current_mode.clone(), s.applied, s.last_applied.clone())
        };

        if target != mode || !applied || want != last {
            // 退避窗口：连续失败后不再每个周期都重试（坏配置否则会周期性
            // 复位射频并刷推送）。时段切换（target != mode）是新意图，不受退避限制。
            let in_backoff = {
                let s = self.state.read().await;
                target == mode
                    && s.retry_not_before.is_some_and(|t| Instant::now() < t)
            };
            if in_backoff {
                // 静默跳过：失败时已记过 warn，这里再记就是每周期一条噪声。
            } else {
                let ok = if !target.is_empty() {
                    log_info!("时段切换: {} -> {}", or_none(&mode), target);
                    self.apply_lock(&want, &target).await
                } else if applied {
                    log_info!("当前时段无需锁频，解锁所有频段");
                    self.apply_lock(&unlock_config(), "解锁").await
                } else {
                    true
                };
                let mut s = self.state.write().await;
                if ok {
                    s.current_mode = target.clone();
                    s.last_applied = want.clone();
                    s.applied = true;
                    s.applied_at = Instant::now();
                    s.fail_count = 0;
                    s.retry_not_before = None;
                } else {
                    s.fail_count = s.fail_count.saturating_add(1);
                    let delay = fail_backoff(s.cfg.check_interval, s.fail_count);
                    s.retry_not_before = Some(Instant::now() + delay);
                    log_warn!(
                        "锁频下发失败（连续第 {} 次），{}s 后重试",
                        s.fail_count,
                        delay.as_secs()
                    );
                }
            }
        }

        if self.has_service().await {
            self.state.write().await.last_service_at = Instant::now();
            return;
        }

        // 刚扫过频，跳过无服务判定。
        if self.modem_busy_recently() {
            self.state.write().await.last_service_at = Instant::now();
            return;
        }

        let down = {
            let s = self.state.read().await;
            s.last_service_at.elapsed()
        };
        let no_service_limit = {
            let s = self.state.read().await;
            s.cfg.no_service_limit
        };
        if down < no_service_limit {
            return;
        }

        // 锁频锁到了没有覆盖的小区会一直无服务，这时解锁比守着配置更重要。
        log_warn!("网络无服务已持续 {}s，解锁频段恢复", down.as_secs());
        self.apply_lock(&unlock_config(), "恢复").await;
        self.state.write().await.last_service_at = Instant::now();
    }

    fn modem_busy_recently(&self) -> bool {
        if self.client.long_command_active() {
            return true;
        }
        if let Some(end) = self.client.long_command_ended_at() {
            return end.elapsed() < SCAN_RECOVERY_GRACE;
        }
        false
    }

    /// 当前时刻应该使用的模式，"" 表示不锁频。
    async fn target_mode(&self, now: chrono::DateTime<crate::localtime::Tz>) -> String {
        let s = self.state.read().await;
        let night = is_night(&s.cfg, now);
        match (night && s.cfg.night_enabled, !night && s.cfg.day_enabled) {
            (true, _) => "夜间".into(),
            (_, true) => "日间".into(),
            _ => String::new(),
        }
    }

    async fn lock_for(&self, mode: &str) -> LockPair {
        let s = self.state.read().await;
        match mode {
            "夜间" => LockPair { lte: s.cfg.night_lte.clone(), nr: s.cfg.night_nr.clone() },
            "日间" => LockPair { lte: s.cfg.day_lte.clone(), nr: s.cfg.day_nr.clone() },
            _ => unlock_config(),
        }
    }

    /// 通过注册状态判断是否有网络服务。C5GREG 覆盖 SA，CEREG 覆盖 LTE/NSA，CREG 兜底。
    async fn has_service(&self) -> bool {
        for cmd in ["AT+C5GREG?", "AT+CEREG?", "AT+CREG?"] {
            if let Ok(resp) = self.client.send_command(&self.ctx, cmd, crate::atclient::COMMAND_TIMEOUT, None).await {
                if registered(&resp.text()) {
                    return true;
                }
            }
        }
        false
    }

    /// 下发一次完整的锁频切换。
    /// 返回是否成功：至少下发一条锁频命令且均 OK；一条锁频命令都未下发时视为失败。
    async fn apply_lock(&self, cfg: &LockPair, mode: &str) -> bool {
        // 先生成命令再决定动不动射频：LTE/NR 都生成不出命令（如出厂配置
        // type=3 但 bands 为空、解锁开关全关）时，CFUN=0/1 白打一轮会把 WAN
        // 断一次，叠加失败重试就成了周期性复位循环。此时直接跳过，不碰射频、
        // 不推通知，由 tick 的退避窗口拉长重试间隔。
        let lte = self.lte_command(&cfg.lte).await;
        let nr = self.nr_command(&cfg.nr).await;
        if lte.is_none() && nr.is_none() {
            log_warn!("{mode}：生成不出任何锁频/解锁命令（频段为空或解锁开关关闭），跳过本轮，不切换飞行模式");
            return false;
        }

        let switch_count = {
            let mut s = self.state.write().await;
            s.switch_count += 1;
            s.switch_count
        };
        let sched = self.state.read().await.cfg.clone();
        log_info!("开始切换到{mode}锁频设置 (第 {switch_count} 次)");

        let mut done: Vec<String> = Vec::new();
        let mut lock_ok = true;
        let mut lock_attempts = 0usize;

        if sched.toggle_airplane {
            match self.client.send_command(&self.ctx, "AT+CFUN=0", crate::atclient::COMMAND_TIMEOUT, None).await {
                Ok(r) if r.ok() => {
                    log_info!("已进入飞行模式");
                    if !sleep_ctx(&self.ctx, Duration::from_secs(2)).await {
                        return false;
                    }
                }
                _ => log_warn!("进入飞行模式失败"),
            }
        }

        if let Some((cmd, action)) = lte {
            lock_attempts += 1;
            if self.run_lock_command(&cmd, &action).await {
                done.push(action);
            } else {
                lock_ok = false;
            }
            if !sleep_ctx(&self.ctx, Duration::from_secs(1)).await {
                return false;
            }
        }

        if let Some((cmd, action)) = nr {
            lock_attempts += 1;
            if self.run_lock_command(&cmd, &action).await {
                done.push(action);
            } else {
                lock_ok = false;
            }
            if !sleep_ctx(&self.ctx, Duration::from_secs(1)).await {
                return false;
            }
        }

        if sched.toggle_airplane {
            match self.client.send_command(&self.ctx, "AT+CFUN=1", crate::atclient::COMMAND_TIMEOUT, None).await {
                Ok(r) if r.ok() => {
                    log_info!("已退出飞行模式");
                    done.push("切飞行模式".into());
                }
                _ => log_warn!("退出飞行模式失败"),
            }
            if !sleep_ctx(&self.ctx, Duration::from_secs(3)).await {
                return false;
            }
        }

        // 一条锁频命令都未下发（如 type=3 且 bands 为空）视为失败，避免空操作被标成 applied
        if lock_attempts == 0 {
            log_warn!("未生成任何锁频命令（配置可能为空），视为下发失败");
            lock_ok = false;
        }

        let actions = if done.is_empty() { "未执行任何操作".to_string() } else { done.join("、") };
        let notifier = self.notifier.clone();
        /*
         * 正文里的时刻和 Notification.time 取同一次 now：原来各取一次，相差可达数秒，
         * 用户拿推送列表和正文对时间会以为对不上。格式与 now_string 完全相同。
         */
        let now_text = crate::nettime::now_string();
        let content = format!(
            "定时锁频切换\n时间：{}\n模式：{}\nLTE：{}\nNR：{}\n执行操作：{}\n切换次数：第 {} 次\n结果：{}",
            now_text,
            mode,
            lock_summary("LTE", &cfg.lte),
            lock_summary("NR", &cfg.nr),
            actions,
            switch_count,
            if lock_ok { "成功" } else { "失败" }
        );
        tokio::spawn(async move {
            notifier
                .notify(Notification { sender: SENDER_SIGNAL.into(), content, kind: NotifyKind::Signal, memory_full: false, time: now_text, qq_card: None })
                .await;
        });
        log_info!("定时锁频切换完成: {}（{}）", actions, if lock_ok { "成功" } else { "失败" });
        lock_ok
    }

    async fn run_lock_command(&self, cmd: &str, action: &str) -> bool {
        log_info!("下发 {}: {}", action, cmd);
        match self.client.send_command(&self.ctx, cmd, crate::atclient::COMMAND_TIMEOUT, None).await {
            Ok(r) if r.ok() => {
                log_info!("{} 成功", action);
                true
            }
            Ok(r) => {
                log_warn!("{} 失败: {}", action, r.text());
                false
            }
            Err(e) => {
                log_warn!("{} 失败: {}", action, e);
                false
            }
        }
    }

    /// 组装 `AT^LTEFREQLOCK=<operatetype>,<forbidFlag>,<num>,...`（手册 13.12）。
    ///
    /// `<forbidFlag>` 固定写 0：手册 13.12.3 定义 0=不允许重选和切换、1=允许，
    /// 定时锁频的语义就是「到这个时间点必须驻留在指定频点/小区」，
    /// 允许重选会让锁定形同虚设。
    async fn lte_command(&self, l: &BandLock) -> Option<(String, String)> {
        let sched = self.state.read().await.cfg.clone();
        if l.type_ <= 0 {
            if !sched.unlock_lte {
                return None;
            }
            return Some(("AT^LTEFREQLOCK=0".into(), "LTE解锁".into()));
        }

        let bands = split_list(&l.bands);
        if bands.is_empty() {
            return None;
        }

        match l.type_ {
            3 => Some((
                format!("AT^LTEFREQLOCK=3,0,{},\"{}\"", bands.len(), bands.join(",")),
                format!("LTE锁频(类型{})", l.type_),
            )),
            1 | 2 => {
                let arfcns = split_list(&l.arfcns);
                if arfcns.len() != bands.len() {
                    log_warn!("LTE 锁频：频段与频点数量不一致({}/{})，改为解锁", bands.len(), arfcns.len());
                    return Some(("AT^LTEFREQLOCK=0".into(), "LTE解锁".into()));
                }
                if !validate_pairs(&bands, &arfcns, crate::schedconfig::lte_band_arfcn(), "LTE") {
                    return Some(("AT^LTEFREQLOCK=0".into(), "LTE解锁".into()));
                }
                if l.type_ == 1 {
                    return Some((
                        format!("AT^LTEFREQLOCK=1,0,{},\"{}\",\"{}\"", bands.len(), bands.join(","), arfcns.join(",")),
                        "LTE锁频(类型1)".into(),
                    ));
                }
                let pcis = split_list(&l.pcis);
                if pcis.len() != bands.len() {
                    log_warn!("LTE 小区锁定：PCI 数量与频段不一致({}/{})，改为解锁", bands.len(), pcis.len());
                    return Some(("AT^LTEFREQLOCK=0".into(), "LTE解锁".into()));
                }
                Some((
                    format!("AT^LTEFREQLOCK=2,0,{},\"{}\",\"{}\",\"{}\"", bands.len(), bands.join(","), arfcns.join(","), pcis.join(",")),
                    "LTE锁频(类型2)".into(),
                ))
            }
            _ => Some(("AT^LTEFREQLOCK=0".into(), "LTE解锁".into())),
        }
    }

    async fn nr_command(&self, l: &BandLock) -> Option<(String, String)> {
        let sched = self.state.read().await.cfg.clone();
        if l.type_ <= 0 {
            if !sched.unlock_nr {
                return None;
            }
            return Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into()));
        }

        let bands = split_list(&l.bands);
        if bands.is_empty() {
            return None;
        }

        match l.type_ {
            3 => Some((
                format!("AT^NRFREQLOCK=3,0,{},\"{}\"", bands.len(), bands.join(",")),
                format!("NR锁频(类型{})", l.type_),
            )),
            1 | 2 => {
                let arfcns = split_list(&l.arfcns);
                if arfcns.len() != bands.len() {
                    log_warn!("NR 锁频：频段与频点数量不一致({}/{})，改为解锁", bands.len(), arfcns.len());
                    return Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into()));
                }
                let mut scs = split_list(&l.scs_types);
                if scs.is_empty() {
                    scs = auto_detect_scs(&bands);
                }
                if scs.len() != bands.len() {
                    log_warn!("NR 锁频：SCS 数量与频段不一致({}/{})，改为解锁", bands.len(), scs.len());
                    return Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into()));
                }
                if !validate_pairs(&bands, &arfcns, crate::schedconfig::nr_band_arfcn(), "NR") {
                    return Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into()));
                }
                if l.type_ == 1 {
                    return Some((
                        format!("AT^NRFREQLOCK=1,0,{},\"{}\",\"{}\",\"{}\"", bands.len(), bands.join(","), arfcns.join(","), scs.join(",")),
                        "NR锁频(类型1)".into(),
                    ));
                }
                let pcis = split_list(&l.pcis);
                if pcis.len() != bands.len() {
                    log_warn!("NR 小区锁定：PCI 数量与频段不一致({}/{})，改为解锁", bands.len(), pcis.len());
                    return Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into()));
                }
                Some((
                    format!(
                        "AT^NRFREQLOCK=2,0,{},\"{}\",\"{}\",\"{}\",\"{}\"",
                        bands.len(),
                        bands.join(","),
                        arfcns.join(","),
                        scs.join(","),
                        pcis.join(",")
                    ),
                    "NR锁频(类型2)".into(),
                ))
            }
            _ => Some(("AT^NRFREQLOCK=0".into(), "NR解锁".into())),
        }
    }
}

fn enabled_text(b: bool) -> &'static str {
    if b {
        "启用"
    } else {
        "禁用"
    }
}

fn or_none(s: &str) -> &str {
    if s.is_empty() {
        "无"
    } else {
        s
    }
}

fn unlock_config() -> LockPair {
    LockPair { lte: BandLock { type_: 0, ..Default::default() }, nr: BandLock { type_: 0, ..Default::default() } }
}

/// 失败退避时长：检测间隔 × 2^(连续失败次数-1)，封顶 FAIL_BACKOFF_MAX。
/// 第一次失败仍按原检测间隔重试（偶发失败不该被惩罚），之后指数拉长。
fn fail_backoff(check_interval: Duration, fail_count: u32) -> Duration {
    let base = check_interval.as_secs().max(1);
    let shift = fail_count.saturating_sub(1).min(16);
    let secs = base.saturating_mul(1u64 << shift).min(FAIL_BACKOFF_MAX.as_secs());
    Duration::from_secs(secs)
}

/*
 * 夜间时段判定。区间是**半开** `[start, end)`：`end` 那一分钟已算日间。
 * 别和 `config::in_poll_window` 互相照抄 —— 那边是闭区间且「起止相等」按全天处理，
 * 这里起止相等时 `cur >= start && cur < end` 恒为假，等于夜间档不生效。
 * 两者各自成立：调度端点是模式切换时刻（不该重复命中），巡检窗口要含末分钟。
 */
fn is_night(cfg: &ScheduleConfig, now: chrono::DateTime<crate::localtime::Tz>) -> bool {
    let (Some(start), Some(end)) = (parse_hhmm(&cfg.night_start), parse_hhmm(&cfg.night_end)) else {
        log_warn!("夜间时段配置无法解析: {:?}-{:?}", cfg.night_start, cfg.night_end);
        return false;
    };
    let cur = now.hour() as i64 * 60 + now.minute() as i64;
    if start > end {
        // 跨零点，例如 22:00-06:00
        cur >= start || cur < end
    } else {
        cur >= start && cur < end
    }
}

/// 匹配含 +CxREG 的查询应答（实际下发 C5GREG / CEREG / CREG）。
/// 按 3GPP 27.007，查询应答是 "+CxREG: <n>,<stat>[,...]"，<stat> 为 1=已注册本地网络，5=已注册漫游网络。
fn registered(text: &str) -> bool {
    let mut rest = text;
    while let Some(rel) = rest.find("REG:") {
        let after = &rest[rel + 4..];
        // 跳过空白后读第一个整数 <n>
        let after = after.trim_start();
        let n_len = after.chars().take_while(|c| c.is_ascii_digit()).count();
        if n_len == 0 {
            rest = after;
            continue;
        }
        let after_n = &after[n_len..];
        if let Some(comma) = after_n.find(',') {
            let stat_part = after_n[comma + 1..].trim_start();
            let stat_digits: String = stat_part.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = stat_digits.parse::<u32>() {
                if v == 1 || v == 5 {
                    return true;
                }
            }
        }
        rest = after;
    }
    false
}

fn validate_pairs(bands: &[String], arfcns: &[String], table: &std::collections::HashMap<i64, (i64, i64)>, kind: &str) -> bool {
    for (i, band_s) in bands.iter().enumerate() {
        let band: i64 = match band_s.parse() {
            Ok(b) => b,
            Err(_) => {
                log_warn!("{} 锁频参数不是数字: 频段 {:?}", kind, band_s);
                return false;
            }
        };
        // ARFCN 按 64 位解析：配置校验允许到 4294967295。
        let arfcn: i64 = match arfcns[i].parse() {
            Ok(a) => a,
            Err(_) => {
                log_warn!("{} 锁频参数不是数字: 频点 {:?}", kind, arfcns[i]);
                return false;
            }
        };
        if let Some((lo, hi)) = table.get(&band) {
            if arfcn < *lo || arfcn > *hi {
                log_warn!("{} 频段 {} 与频点 {} 不匹配(应在 {}-{})", kind, band, arfcn, lo, hi);
                return false;
            }
        }
    }
    true
}

/// 未显式配置时按频段推断 SSB 的子载波间隔类型。
/// 取值含义：0=15kHz 1=30kHz 3=120kHz。
fn auto_detect_scs(bands: &[String]) -> Vec<String> {
    bands
        .iter()
        .map(|b| match b.parse::<i64>() {
            Err(_) => "1".to_string(),
            Ok(band) if NR_MMWAVE_BANDS.contains(&band) => "3".to_string(),
            Ok(band) if NR_30KHZ_BANDS.contains(&band) => "1".to_string(),
            Ok(_) => "0".to_string(),
        })
        .collect()
}

fn lock_summary(kind: &str, l: &BandLock) -> String {
    if l.type_ > 0 && !l.bands.trim().is_empty() {
        format!("{}类型{}", kind, l.type_)
    } else {
        format!("{}解锁", kind)
    }
}

/// 可被关闭信号打断的睡眠。返回 `false` 表示收到关闭信号，调用方应退出。
/// 供定时锁频与定时轮询推送（signalwatch）共用。
pub(crate) async fn sleep_ctx(ctx: &tokio::sync::watch::Receiver<bool>, d: Duration) -> bool {
    let mut ctx_c = ctx.clone();
    tokio::select! {
        _ = tokio::time::sleep(d) => true,
        _ = ctx_c.changed() => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atclient::testutil::{attach_mock_modem, Reply};

    #[test]
    fn fail_backoff_grows_exponentially_and_caps() {
        let i = Duration::from_secs(60);
        assert_eq!(fail_backoff(i, 1), Duration::from_secs(60), "第一次失败仍按原间隔");
        assert_eq!(fail_backoff(i, 2), Duration::from_secs(120));
        assert_eq!(fail_backoff(i, 3), Duration::from_secs(240));
        assert_eq!(fail_backoff(i, 20), FAIL_BACKOFF_MAX, "指数增长必须封顶");
        assert_eq!(fail_backoff(Duration::ZERO, 1), Duration::from_secs(1), "间隔为 0 时兜底 1s");
    }

    /// 出厂式坏配置：type=3 但 bands 为空 —— 一条锁频命令都生成不出来。
    /// 绝不能下发 CFUN=0/1（白断一次 WAN），也不推通知；失败交给退避窗口。
    #[tokio::test]
    async fn empty_lock_config_never_toggles_airplane_mode() {
        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let modem = attach_mock_modem(client.clone(), ctx_rx.clone(), |_| Reply::ok(&[])).await;
        let (notifier, mut nrx) = Notifier::new(crate::config::default_config().notification);
        let mut cfg = crate::config::default_config().schedule;
        cfg.enabled = true;
        cfg.toggle_airplane = true;
        cfg.unlock_lte = false;
        cfg.unlock_nr = false;
        let empty = BandLock { type_: 3, bands: String::new(), ..Default::default() };
        cfg.night_lte = empty.clone();
        cfg.night_nr = empty.clone();
        cfg.day_lte = empty.clone();
        cfg.day_nr = empty;
        let sched = Scheduler::new(cfg, client, Arc::new(notifier), ctx_rx);

        let ok = sched.apply_lock(&sched.lock_for("日间").await, "日间").await;
        assert!(!ok, "空配置应判失败");
        assert!(modem.cmds().is_empty(), "不能下发任何命令（尤其 CFUN）：{:?}", modem.cmds());
        assert!(nrx.try_recv().is_err(), "空转失败不该推通知");
    }

    /// 有效配置照常下发锁频命令（回归：先算命令再动射频的重排不改变正常路径）。
    #[tokio::test]
    async fn valid_lock_still_sends_lock_commands() {
        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let modem = attach_mock_modem(client.clone(), ctx_rx.clone(), |_| Reply::ok(&[])).await;
        let (notifier, _nrx) = Notifier::new(crate::config::default_config().notification);
        let mut cfg = crate::config::default_config().schedule;
        cfg.toggle_airplane = false; // 测试不真的等飞行模式睡眠
        cfg.day_lte = BandLock { type_: 3, bands: "8".into(), ..Default::default() };
        cfg.day_nr = BandLock { type_: 0, ..Default::default() };
        let sched = Scheduler::new(cfg, client, Arc::new(notifier), ctx_rx);

        let ok = sched.apply_lock(&sched.lock_for("日间").await, "日间").await;
        assert!(ok, "有效配置应成功");
        let cmds = modem.cmds();
        assert!(cmds.iter().any(|c| c.starts_with("AT^LTEFREQLOCK=3")), "应下发 LTE 锁频：{cmds:?}");
    }

    #[tokio::test]
    async fn set_config_clears_backoff() {
        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let (notifier, _nrx) = Notifier::new(crate::config::default_config().notification);
        let sched = Scheduler::new(
            crate::config::default_config().schedule,
            client,
            Arc::new(notifier),
            ctx_rx,
        );
        {
            let mut s = sched.state.write().await;
            s.fail_count = 5;
            s.retry_not_before = Some(Instant::now() + Duration::from_secs(600));
        }
        sched.set_config(crate::config::default_config().schedule).await;
        let s = sched.state.read().await;
        assert_eq!(s.fail_count, 0, "新配置不继承旧退避");
        assert!(s.retry_not_before.is_none());
    }
}
