// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 异步状态缓存（Async State Cache）。
//!
//! 目标（对应 MT5700 异步化架构的「状态采集异步化 / 数据缓存异步更新 / 请求去重」）：
//!   前端每 5s 的网络状态刷新会串行发一大堆只读 AT 查询；
//!   反复查询同一指令、且查询本身还要排队 + 等模组应答，既慢又重复。
//! 本模块把「读缓存」与「写模组」分离：
//!   - 后台单任务按各自刷新周期预热白名单内指令；
//!   - 前端 RPC 读取走缓存（新鲜命中即毫秒级返回，不下发 AT）；
//!   - 同一指令的并发读取通过 per-command 锁去重，一个时间窗只发一条 AT；
//!   - 模组断开时清空缓存，避免跨重连的陈旧数据；
//!   - 只刷新「最近仍被读取」的指令，页面离开后自动停止后台轮询，省 CPU/AT。

use crate::{log_debug, log_warn};
use crate::atclient::AtClient;
use crate::state_cfg::{CacheRule, cache_rules};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock, watch};

/// 一条缓存条目。
#[derive(Clone)]
struct Entry {
    /// 模组返回的完整应答行（不含命令回显），与 live 路径语义一致。
    lines: Vec<String>,
    /// 最近一次成功抓取时刻（后台刷新成功后也更新）。
    fetched_at: Instant,
    /// 最近一次被读取时刻；用于决定该指令是否仍需保持后台活跃。
    last_read: Instant,
}

/// 短信模式生效时的跳过文案。与普通失败严格区分：**这不是故障**，
/// 是「不占通道、沿用旧数据」的设计行为（issue #23 的修复核心）。
/// 循环侧靠这个常量识别该走哪条日志路径，勿改文案开头。
pub const SMS_SKIP_ERR: &str = "模组正忙（短信操作进行中），本轮跳过缓存刷新";

/// 跳过日志的报送间隔：短信模式生效期间每 30s 最多一条。
///
/// 动机（issue #23 反馈）：各缓存键按自己的周期分别跑，跳过时一秒内
/// 能刷出十几条「缓存刷新 XX 失败」，日志页一片红，用户以为出了大事。
/// 跳过是设计行为，不该按失败的密度刷；真正该关注的失败仍然逐条报。
const SKIP_LOG_INTERVAL: Duration = Duration::from_secs(30);

/// 「恢复」日志的归属窗口：跳过发生后这么久以内成功刷新，才补一条恢复日志。
const SKIP_RECOVER_WINDOW: Duration = Duration::from_secs(120);

pub struct StateCache {
    client: Arc<AtClient>,
    /// 每条可缓存指令的刷新规则（白名单），直接引用静态表，零拷贝。
    rules: HashMap<String, &'static CacheRule>,
    /// command -> 缓存条目。
    entries: RwLock<HashMap<String, Entry>>,
    /// command -> per-command 锁，用于同一指令并发读取去重。
    locks: RwLock<HashMap<String, Arc<Mutex<()>>>>,
    /// 最近一条「短信模式跳过」日志的时刻（限流 + 恢复提示用）。
    last_skip_log: Mutex<Option<Instant>>,
    ctx: watch::Receiver<bool>,
}

/// 最近一次『连接 -> 断开』翻转已清除过缓存；避免每个周期重复清空。
struct LoopState {
    prev_connected: bool,
}

impl StateCache {
    pub fn new(client: Arc<AtClient>, ctx: watch::Receiver<bool>) -> Arc<StateCache> {
        // 直接引用静态表（&'static），键为统一大写后的指令，零拷贝。
        let rules = cache_rules()
            .iter()
            .map(|r| (r.key(), r))
            .collect();
        Arc::new(StateCache {
            client,
            rules,
            entries: RwLock::new(HashMap::new()),
            locks: RwLock::new(HashMap::new()),
            last_skip_log: Mutex::new(None),
            ctx,
        })
    }

    /// 该指令是否在白名单（可缓存）。业务读取统一走 `resolve`，因此只有单测用得上。
    #[cfg(test)]
    pub fn is_cacheable(&self, command: &str) -> bool {
        self.rules.contains_key(&command.trim().to_uppercase())
    }

    fn rule(&self, command: &str) -> Option<&'static CacheRule> {
        self.rules.get(&command.trim().to_uppercase()).copied()
    }

    async fn entry(&self, key: &str) -> Option<Entry> {
        self.entries.read().await.get(key).cloned()
    }

    async fn touch_read(&self, key: &str) {
        if let Some(e) = self.entries.write().await.get_mut(key) {
            e.last_read = Instant::now();
        }
    }

    /// 快速命中：条目存在且年龄 <= interval * freshness。
    async fn fresh_hit(&self, key: &str, rule: &CacheRule) -> Option<Vec<String>> {
        let e = self.entry(key).await?;
        if e.fetched_at.elapsed() <= rule.interval.saturating_mul(rule.freshness) {
            return Some(e.lines);
        }
        None
    }

    /// 取 per-command 去重锁。
    async fn fetch_lock(&self, key: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.write().await;
        locks
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// 真正下发一次 AT 并写入缓存。per-command 锁内串行，避免同一指令并发重发。
    async fn do_fetch(&self, key: &str, rule: &CacheRule) -> Result<(), String> {
        let lock = self.fetch_lock(key).await;
        let _guard = lock.lock().await;

        // 双检：等锁期间可能已被其它读取/后台刷新写好，避免重复下发。
        if let Some(e) = self.entry(key).await {
            if e.fetched_at.elapsed() <= rule.interval.saturating_mul(rule.freshness) {
                return Ok(());
            }
        }

        if !self.client.connected() {
            return Err("AT 通道未连接".into());
        }

        // 扫频/锁频等长命令独占通道：本函数直接返回 Err，不下发新 AT，
        // 回退旧缓存由 resolve 的 long-command 分支处理。
        if self.client.long_command_active() {
            return Err("模组正忙（长命令进行中），暂不刷新缓存".into());
        }

        // 短信优先模式生效：与长命令避让同一范式，直接跳过本轮（issue #23）。
        // 缓存继续显示上一轮数据，下一轮刷新补上；刷新 worker 不再被白占
        // （旧实现每个缓存键各占一个 worker 干等 30s，日志里 6 条
        //  「通道已被占用 30s」正是这么来的）。
        if self.client.sms_mode_active().await {
            return Err(SMS_SKIP_ERR.into());
        }

        let resp = self
            .client
            // 后台缓存刷新：Low 优先级，绝不抢占用户终端的 High 与状态查询的 Normal。
            .send_command_pri(
                &self.ctx,
                crate::at_queue::AtPriority::Low,
                rule.command,
                rule.interval,
                None,
            )
            .await
            .map_err(|e| e.to_string())?;
        let lines = resp.lines;
        self.entries.write().await.insert(
            key.to_string(),
            Entry { lines, fetched_at: Instant::now(), last_read: Instant::now() },
        );
        // 跳过窗口之后首次真实抓取成功：补一条恢复日志。
        // 放在 do_fetch 而不是后台循环的 Ok 分支——释放租约后用户的读取走
        // resolve → do_fetch 直接刷新条目，循环看到新鲜就 continue，
        // 恢复标志在循环里永远没人消费（实测复现：恢复日志一次都不出）。
        // do_fetch 是读取路径与后台循环的共同汇聚点，两条路径都覆盖。
        {
            let mut last = self.last_skip_log.lock().await;
            if let Some(t) = last.take() {
                if t.elapsed() < SKIP_RECOVER_WINDOW {
                    drop(last);
                    log_debug!("短信中心已退出，缓存刷新恢复（{}）", key);
                }
            }
        }
        Ok(())
    }

    /// 读穿接口：返回 `Some(text)` 表示从缓存/一次抓取得到结果（毫秒级命中）；
    /// 返回 `Ok(None)` 表示该指令不在白名单，调用方走原有 live 路径；
    /// 返回 `Err(msg)` 表示白名单内但抓取失败（如未连接 / 模组正忙），调用方可回退或报错。
    pub async fn resolve(&self, command: &str) -> Result<Option<String>, String> {
        let key = command.trim().to_uppercase();
        let Some(rule) = self.rule(&key) else {
            return Ok(None);
        };

        // 长命令进行中：尽量用已有缓存（哪怕略旧），避免阻塞通道。
        if self.client.long_command_active() {
            if let Some(e) = self.entry(&key).await {
                self.touch_read(&key).await;
                return Ok(Some(e.lines.join("\r\n")));
            }
            return Err("模组正忙（长命令进行中），暂无缓存可读".into());
        }

        // fast path：新鲜命中直接返回，不下发 AT。
        if let Some(lines) = self.fresh_hit(&key, rule).await {
            self.touch_read(&key).await;
            return Ok(Some(lines.join("\r\n")));
        }

        // slow path：只读一次 AT 并回填缓存（去重），随后从缓存返回。
        match self.do_fetch(&key, rule).await {
            Ok(()) => {
                let text = self
                    .entry(&key)
                    .await
                    .map(|e| e.lines.join("\r\n"))
                    .unwrap_or_default();
                Ok(Some(text))
            }
            Err(e) => Err(e),
        }
    }

    /// 清空缓存（模组断开 / 重连语义）。
    pub async fn clear(&self) {
        self.entries.write().await.clear();
    }

    /// 激活一条白名单指令：不存在时插入空占位条目并刷新 `last_read`，由后台
    /// 单任务按规则周期刷新（不在调用方上下文里下发 AT）。返回该指令是否在
    /// 白名单内。供外部 WebSocket 订阅者在线时预热核心状态，避免订阅者把串口堵住。
    pub async fn activate(&self, command: &str) -> bool {
        let key = command.trim().to_uppercase();
        let Some(rule) = self.rule(&key) else {
            return false;
        };
        let mut entries = self.entries.write().await;
        match entries.get_mut(&key) {
            Some(entry) => {
                entry.last_read = Instant::now();
            }
            None => {
                // fetched_at 回拨到足够旧，下一轮后台循环立刻刷新；lines 为空时
                // snapshot() 会跳过该条目，不会向外部暴露「空值」。
                let stale = Instant::now()
                    .checked_sub(rule.interval.saturating_mul(2))
                    .unwrap_or_else(Instant::now);
                entries.insert(
                    key,
                    Entry {
                        lines: Vec::new(),
                        fetched_at: stale,
                        last_read: Instant::now(),
                    },
                );
            }
        }
        true
    }

    /// 当前缓存的全量只读快照：`command（大写） -> 应答文本（行间 \r\n）`。
    ///
    /// 只读取已有缓存、不触发任何 AT；供外部 WebSocket 状态同步（Snapshot / Delta）
    /// 使用。空条目（模组未应答）不进入快照，避免状态里出现无意义的空字符串。
    pub async fn snapshot(&self) -> std::collections::BTreeMap<String, String> {
        let entries = self.entries.read().await;
        entries
            .iter()
            .filter(|(_, e)| !e.lines.is_empty())
            .map(|(k, e)| (k.clone(), e.lines.join("\r\n")))
            .collect()
    }

    /// 后台刷新单任务：按各指令刷新周期预热「最近仍被读取」的指令。
    /// 整进程仅一个任务；页面离开后指令因 `last_read` 过期而自动停止刷新。
    pub async fn run(self: Arc<Self>, mut ctx: watch::Receiver<bool>) {
        let tick = Duration::from_secs(1);
        let mut loop_state = LoopState { prev_connected: self.client.connected() };

        loop {
            tokio::select! {
                _ = tokio::time::sleep(tick) => {}
                _ = ctx.changed() => return,
            }

            let connected = self.client.connected();
            if !connected && loop_state.prev_connected {
                log_warn!(Cat::At, "模组连接断开，清空状态缓存");
                self.clear().await;
            }
            loop_state.prev_connected = connected;
            if !connected {
                continue;
            }

            // 收集仍活跃（最近被读取）的指令。
            let active: Vec<(String, Duration)> = {
                let entries = self.entries.read().await;
                self.rules
                    .iter()
                    .filter(|(key, rule)| {
                        entries
                            .get(*key)
                            .map(|e| e.last_read.elapsed() <= rule.interval.saturating_mul(rule.active))
                            .unwrap_or(false)
                    })
                    .map(|(key, rule)| (key.clone(), rule.interval))
                    .collect()
            };

            for (key, interval) in active {
                // 后台按自身刷新周期(interval)预热；超过一个周期才需要刷新。
                let overdue = match self.entry(&key).await {
                    Some(e) => e.fetched_at.elapsed() > interval,
                    None => true,
                };
                if !overdue {
                    continue;
                }
                match self.do_fetch(&key, self.rule(&key).expect("active 来自 rules")).await {
                    // 恢复日志在 do_fetch 内统一处理（读取路径与后台路径都覆盖）
                    Ok(()) => {}
                    Err(e) if e == SMS_SKIP_ERR => {
                        // 跳过是设计行为，不是故障：换掉「失败」措辞，并按 30s 限流，
                        // 不再每键每秒刷满日志页（issue #23 反馈）。
                        let mut last = self.last_skip_log.lock().await;
                        let now = Instant::now();
                        let quiet = matches!(last.as_ref(), Some(t) if now.duration_since(*t) < SKIP_LOG_INTERVAL);
                        if !quiet {
                            *last = Some(now);
                            drop(last);
                            log_debug!(
                                "短信中心使用中，本轮缓存刷新跳过（{}，沿用旧数据，恢复后自动补齐）",
                                key
                            );
                        }
                    }
                    Err(e) => {
                        log_debug!("缓存刷新 {} 失败: {}", key, e);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::atclient::Unsolicited;
    use tokio::sync::watch;

    // 说明：StateCache 的去重/新鲜/命中逻辑不依赖真实模组，
    // 通过对空缓存 + 命中路径的断言覆盖核心语义。
    #[tokio::test]
    async fn white_list_and_key_normalization() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);

        assert!(cache.is_cacheable("AT^HCSQ?"));
        assert!(cache.is_cacheable("  at^hcsq?  "));
        assert!(!cache.is_cacheable("AT^LTEFREQLOCK?"));
        assert!(!cache.is_cacheable("AT+CMGL=4"));
        assert_eq!(cache.resolve("AT+CPMS?").await.unwrap(), None);
    }

    #[tokio::test]
    async fn resolve_uncached_command_falls_through() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);

        let r = cache.resolve("AT+CPMS?").await.unwrap();
        assert!(r.is_none(), "非白名单指令应返回 None 走 live 路径");
    }

    #[tokio::test]
    async fn cached_command_not_connected_reports_error() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);

        // 未连接且冷缓存：返回 Err（白名单内，但抓取失败）
        let r = cache.resolve("AT^HCSQ?").await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn freshness_server_path_returns_immediately() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);
        cache
            .entries
            .write()
            .await
            .insert("AT^HCSQ?".to_string(), Entry {
                lines: vec![r#""NR",77,236,31"#.to_string(), "OK".to_string()],
                fetched_at: Instant::now(),
                last_read: Instant::now(),
            });

        // 新鲜命中：直接返回缓存文本。
        let r = cache.resolve("at^hcsq?").await.unwrap().unwrap();
        assert!(r.contains("77,236,31"), "应返回缓存内容，实际: {r}");
    }

    #[tokio::test]
    async fn clear_empties_cache() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);
        cache
            .entries
            .write()
            .await
            .insert("AT^HCSQ?".into(), Entry { lines: vec![], fetched_at: Instant::now(), last_read: Instant::now() });
        cache.clear().await;
        assert!(cache.entries.read().await.is_empty());
    }

    #[tokio::test]
    async fn activate_only_whitelisted_commands_and_marks_active() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);
        assert!(cache.activate("at^hcsq?").await);
        assert!(cache.entries.read().await.contains_key("AT^HCSQ?"));
        assert!(cache.snapshot().await.is_empty(), "空占位条目不应进入状态快照");
        assert!(!cache.activate("AT+CPMS?").await, "非白名单指令不得被激活");
        assert!(!cache.entries.read().await.contains_key("AT+CPMS?"));
    }

    #[tokio::test]
    async fn snapshot_captures_cached_values_without_empty_entries() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Unsolicited>(8);
        let client = AtClient::new(config::default_config().at, tx);
        let (_ctx_tx, ctx) = watch::channel(false);
        let cache = StateCache::new(client, ctx);
        cache.entries.write().await.insert(
            "AT^HCSQ?".to_string(),
            Entry {
                lines: vec!["\"NR\",77,236,31".to_string(), "OK".to_string()],
                fetched_at: Instant::now(),
                last_read: Instant::now(),
            },
        );
        cache.entries.write().await.insert(
            "AT+CSQ?".to_string(),
            Entry { lines: vec![], fetched_at: Instant::now(), last_read: Instant::now() },
        );
        let snap = cache.snapshot().await;
        assert_eq!(snap.len(), 1, "空条目不应进入状态快照");
        assert_eq!(snap.get("AT^HCSQ?").map(String::as_str), Some("\"NR\",77,236,31\r\nOK"));
        assert!(!snap.contains_key("AT+CSQ?"));
    }
}