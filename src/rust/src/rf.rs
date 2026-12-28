// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 射频开关与锁频原子事务：手动锁频与定时锁频共用的唯一实现。
//!
//! Issue #68 暴露的两类缺陷在这里一并收口：
//!
//! 1. 锁 Band（`operatetype=3`）必须带 `<forbidFlag>=1`（允许频段内小区重选/切换）。
//!    `0` 只适用于锁频点/锁小区；对锁 Band 用 `0` 会把模组钉死在单一小区上，
//!    `CFUN=0/1` 后无法重新驻留，表现为「无法恢复注网」。
//!    本模块在 [build_command] 里对 `type=3` 强制写 `1`，不依赖前端或配置。
//! 2. `AT+CFUN=1` 应答不能沿用普通命令的 2 秒预算，且关过射频后任何一步失败
//!    都必须补发 `AT+CFUN=1` 并回读 `AT+CFUN?` 确认，否则模组会永久停在 `CFUN=0`。
//! 3. 回滚预算与任务生命周期必须抗取消（Codex P1）：正常阶段受单调截止时间约束，
//!    恢复阶段独享 [`LOCK_RECOVER_RESERVE`] 保留预算；事务本体在独立 Tokio 任务中运行，
//!    外层 RPC 超时即使 drop 掉调用方 future，也只会 detach 而非中止回滚。
//!
//! 整个 `CFUN=0 → 锁频 → CFUN=1 → 回读核验` 序列在同一通道独占事务内执行，
//! 使用最高优先级并禁止协作让出，后台巡检/状态查询不会插进 `CFUN=0` 窗口。

use crate::atclient::AtClient;
use crate::at_queue::SmsTransaction;
use crate::log_warn;
use crate::schedconfig::{lte_band_arfcn, nr_band_arfcn};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// `AT+CFUN=1` 的应答预算。
///
/// 不能用默认的 2 秒：模组拉起射频、重新附着时这条命令的回话本身就会变慢，
/// 实测（mock 注入 3 秒延迟）2 秒预算会让整串在 `AT+CFUN=1` 上判超时，
/// 而射频已经被关闭着 —— 比不开更糟。
pub const CFUN_SET_TIMEOUT: Duration = Duration::from_secs(10);
/// `AT+CFUN=1` 之后确认「射频回来了、网也注册上了」的轮询上限。
/// 供 `sms.rs` 功率恢复使用；锁频事务自身改用 [`LOCK_RECOVER_RESERVE`] 独立保留窗口收口。
pub const RF_RECOVER_BUDGET: Duration = Duration::from_secs(15);
/// 射频恢复轮询的间隔（同时也是两次查询之间的天然喘息）。
pub const RF_RECOVER_STEP: Duration = Duration::from_millis(1500);
/// `AT+CFUN=0` 与 `AT+CFUN=1` 之间必须保持的间隔（手册 6.1.2）。
pub const CFUN_SWITCH_GAP: Duration = Duration::from_millis(1100);
/// 锁频写命令的应答预算：比普通只读查询长，避免模组在射频切换期间被误判超时。
pub const LOCK_CMD_TIMEOUT: Duration = Duration::from_secs(5);
/// 获取通道独占事务的等待上限（排队期间尚未下发 `CFUN=0`，超时直接失败不会触碰射频）。
pub const LOCK_TX_WAIT: Duration = Duration::from_secs(5);
/// 正常阶段（排队 + CFUN=0 + 锁频 + 常规 CFUN=1 + 核验）的内部墙钟目标窗口。
///
/// 取 `LOCK_TOTAL_BUDGET - LOCK_RECOVER_RESERVE`（26s - 13s = 13s）。
/// 整个链路的最坏预算顺序为：
/// `正常 13s + 恢复保留 13s（=26s）` < ubus_rpc 外层 28s < 前端 28.5s
/// < ucode `ubus.connect()` 默认 30s < uhttpd 默认 `script_timeout` 60s。
/// 之所以不把预算一路放大到 70s+，是因为 ucode `conn.call` 的超时来自连接
/// （默认 30s，而非 call 参数），且 uhttpd 默认 60s 就会终止 `/ubus` 请求。
pub const LOCK_TOTAL_BUDGET: Duration = Duration::from_secs(26);
/// 射频恢复阶段独享的保留预算：从进入恢复时重新计时，任何正常阶段超时/卡顿都不能挪用。
pub const LOCK_RECOVER_RESERVE: Duration = Duration::from_secs(13);
/// 恢复阶段单次补发 `AT+CFUN=1` 的应答上限：保证 13s 保留预算能放下
/// 两次补发（5s + 1.1s 间隔 + 4.4s）以及收尾 `AT+CFUN?`（≤2s）回读。
const LOCK_RESTORE_CFUN_TIMEOUT: Duration = Duration::from_secs(5);
/// 正常阶段单条命令的最小有效预算；剩余额度不足该值时不再下发注定超时的命令。
const MIN_STEP_SLICE: Duration = Duration::from_millis(500);
/// 单步前导开销预留：命令间隔 `COMMAND_GAP`(100ms) + 失步重同步（通常 150ms 静默窗，
/// 持续输出时上限 `RESYNC_MAX_WAIT`=2s）。`exec_locked` 的应答计时从写完命令才开始，
/// 预算切片若不扣掉这段前导，连续超时失步会顶穿单调截止时间。
const STEP_PRELUDE_BUDGET: Duration = Duration::from_millis(2200);
/// 进程退出 / AT 通道关闭前等待活动射频事务收尾的上限：覆盖恢复保留窗口 13s 并留 2s 余量。
pub const RADIO_QUIESCE_WAIT: Duration = Duration::from_secs(15);

/// 进行中的锁频/射频事务计数（watch 保存最新计数，无遗失唤醒）。
fn rf_active_tx() -> &'static tokio::sync::watch::Sender<usize> {
    static TX: OnceLock<tokio::sync::watch::Sender<usize>> = OnceLock::new();
    TX.get_or_init(|| tokio::sync::watch::channel(0).0)
}

/// 在事务任务生命周期内持有计数；任务真正跑完（含外层 detach 后自行回滚完）才释放。
struct ActiveTxGuard;

impl ActiveTxGuard {
    fn new() -> Self {
        rf_active_tx().send_modify(|n| *n += 1);
        Self
    }
}

impl Drop for ActiveTxGuard {
    fn drop(&mut self) {
        rf_active_tx().send_modify(|n| *n = n.saturating_sub(1));
    }
}

/// 等待所有进行中的锁频/射频事务退出（上限 `max_wait`）；无活动事务立即返回。
///
/// 供两条退出路径调用，保证模组不会停在 `CFUN=0`：
/// - `AtClient::run`：全局 `ctx` 关闭后、关闭 transport 前（否则回滚命令无串口可写）；
/// - `main.rs`：5s 后台任务收尾后、进程退出 Tokio runtime 前（否则 runtime 直接杀掉任务）。
pub async fn wait_active_transactions(max_wait: Duration) {
    let mut rx = rf_active_tx().subscribe();
    let wait_zero = async {
        loop {
            if *rx.borrow_and_update() == 0 {
                break;
            }
            if rx.changed().await.is_err() {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(max_wait, wait_zero).await;
}

/// 一条锁频/解锁命令及其日志动作名。
#[derive(Debug, Clone)]
pub struct LockStep {
    pub command: String,
    pub action: String,
}

/// 锁频事务结果（字段名与前端约定为 camelCase）。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockApplyResult {
    pub success: bool,
    pub steps_done: Vec<String>,
    pub failed_at: Option<String>,
    pub failed_detail: Option<String>,
    pub radio_recovered: bool,
    pub registered: Option<bool>,
    pub commands: Vec<String>,
}

impl LockApplyResult {
    pub fn fail(&mut self, at: &str, detail: impl Into<String>) {
        self.success = false;
        self.failed_at = Some(at.to_string());
        self.failed_detail = Some(detail.into());
    }
}

/// `AT+CFUN?` 应答 → 射频功能状态（无法判定为 None）。
pub fn parse_cfun_state(text: &str) -> Option<u8> {
    for line in text.replace('\r', "").lines() {
        let line = line.trim();
        let Some(payload) = line.strip_prefix("+CFUN:") else {
            continue;
        };
        let first = payload.split(',').next()?.trim().trim_matches('"');
        return first.parse::<u8>().ok();
    }
    None
}

/// `AT+C5GREG?` / `AT+CEREG?` / `AT+CREG?` 应答 → 是否已注册（1=本地、5=漫游）。
///
/// 返回 None 表示「答不上来 / 看不懂」，调用方据此换用下一条注册查询，
/// 而不是当成未注册死等到超时上限。
pub fn parse_reg_state(text: &str) -> Option<bool> {
    for line in text.replace('\r', "").lines() {
        let line = line.trim();
        let Some(payload) = line
            .strip_prefix("+C5GREG:")
            .or_else(|| line.strip_prefix("+CEREG:"))
            .or_else(|| line.strip_prefix("+CREG:"))
        else {
            continue;
        };
        let second_quoted = payload
            .split(',')
            .nth(1)
            .map(|f| f.trim().starts_with('"'))
            .unwrap_or(false);
        let fields: Vec<&str> = payload.split(',').map(|f| f.trim().trim_matches('"')).collect();
        let stat = if second_quoted {
            fields.first()
        } else {
            fields.get(1).or_else(|| fields.first())
        }?;
        return match *stat {
            "1" | "5" => Some(true),
            "0" | "2" | "3" | "4" | "8" => Some(false),
            _ => None,
        };
    }
    None
}

/// 把模组应答压成一行简明失败原因，供日志和前端提示共用。
pub fn compact_detail(detail: &str) -> String {
    let line = detail
        .lines()
        .map(|l| l.trim())
        .find(|l| l.starts_with("+CMS ERROR:") || l.starts_with("+CME ERROR:") || *l == "ERROR")
        .or_else(|| detail.lines().last())
        .unwrap_or(detail)
        .trim();
    if line.is_empty() {
        "(无应答)".into()
    } else if line.chars().count() > 120 {
        format!("{}…", line.chars().take(120).collect::<String>())
    } else {
        line.to_string()
    }
}

/// 匹配含 `+CxREG` 的查询应答（C5GREG / CEREG / CREG）。
/// 按 3GPP 27.007，查询应答是 `+CxREG: <n>,<stat>[,...]`，<stat> 为 1=已注册本地网络，5=已注册漫游网络。
pub fn registered(text: &str) -> bool {
    let mut rest = text;
    while let Some(rel) = rest.find("REG:") {
        let after = &rest[rel + 4..];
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

/// 按频段推断 NR 的子载波间隔类型（0=15kHz 1=30kHz 3=120kHz）。
fn auto_detect_scs(bands: &[String]) -> Vec<String> {
    const NR_30KHZ_BANDS: &[i64] = &[41, 48, 77, 78, 79];
    const NR_MMWAVE_BANDS: &[i64] = &[257, 258, 260, 261];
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

/// 严格数字项：非空且全部字符为 ASCII 数字。
///
/// 所有拼进 AT 命令的列表参数（bands / arfcns / pcis / scs）都必须先过这一关：
/// `exec_locked` 只补尾部 CR、不过滤内容中的 `\r`，若放过非数字字符，含 `\r` 或引号的
/// 参数就会拆出额外 AT 命令。纯数字校验后参数只是数据，不存在 AT 注入面。
fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// 校验频段与频点是否匹配已知范围；表里没有的频段直接放行。
fn validate_pairs(bands: &[String], arfcns: &[String], table: &HashMap<i64, (i64, i64)>, kind: &str) -> bool {
    for (i, band_s) in bands.iter().enumerate() {
        if !is_digits(band_s) {
            log_warn!("{} 锁频参数不是纯数字: 频段 {:?}", kind, band_s);
            return false;
        }
        if !is_digits(&arfcns[i]) {
            log_warn!("{} 锁频参数不是纯数字: 频点 {:?}", kind, arfcns[i]);
            return false;
        }
        let band: i64 = match band_s.parse() {
            Ok(b) => b,
            Err(_) => {
                log_warn!("{} 锁频参数不是数字: 频段 {:?}", kind, band_s);
                return false;
            }
        };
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

fn split_list(s: &str) -> Vec<String> {
    s.split(',').map(|v| v.trim()).filter(|v| !v.is_empty()).map(|v| v.to_string()).collect()
}

/// 组装一条 `AT^LTEFREQLOCK` / `AT^NRFREQLOCK` 命令及动作名。
///
/// `<forbidFlag>` 规则（单一来源，前端与定时锁频都经此函数）：
/// - `type=3`（锁 Band）固定写 `1`：只允许频段范围，保留频段内重选/切换；
/// - `type=1/2`（锁频点/锁小区）允许 `0`（硬锁）或 `1`（软锁），非法值回落 `1`；
/// - `type<=0` 生成解锁命令。
///
/// 参数异常时回落解锁命令（而不是下发一条会被模组拒绝的非法锁频），
/// 频段为空时返回 `None`（无命令可下发）。
pub fn build_command(
    kind: &str,
    type_: i64,
    forbid_flag: i64,
    bands: &str,
    arfcns: &str,
    scs_types: &str,
    pcis: &str,
) -> Option<(String, String)> {
    let (cmd, unlock_action, label) = match kind {
        "lte" => ("AT^LTEFREQLOCK", "LTE解锁", "LTE"),
        "nr" => ("AT^NRFREQLOCK", "NR解锁", "NR"),
        _ => return None,
    };
    let unlock = || Some((format!("{cmd}=0"), unlock_action.to_string()));
    if type_ <= 0 {
        return unlock();
    }
    let band_list = split_list(bands);
    if band_list.is_empty() {
        return None;
    }
    let flag = if type_ == 3 { 1 } else if forbid_flag == 0 { 0 } else { 1 };
    let num = band_list.len();
    let bands_q = format!("\"{}\"", band_list.join(","));
    match type_ {
        3 => {
            if !band_list.iter().all(|b| is_digits(b)) {
                log_warn!("{label} 锁 Band：频段含非数字字符，改为解锁");
                return unlock();
            }
            Some((
                format!("{cmd}=3,{flag},{num},{bands_q}"),
                format!("{label}锁频段(类型3)"),
            ))
        }
        1 | 2 => {
            let arfcn_list = split_list(arfcns);
            if arfcn_list.len() != num {
                log_warn!("{label} 锁频：频段与频点数量不一致({}/{})，改为解锁", num, arfcn_list.len());
                return unlock();
            }
            let table = if kind == "lte" { lte_band_arfcn() } else { nr_band_arfcn() };
            if !validate_pairs(&band_list, &arfcn_list, table, label) {
                return unlock();
            }
            let arfcns_q = format!("\"{}\"", arfcn_list.join(","));
            if kind == "lte" {
                if type_ == 1 {
                    return Some((
                        format!("{cmd}=1,{flag},{num},{bands_q},{arfcns_q}"),
                        "LTE锁频(类型1)".into(),
                    ));
                }
                let pci_list = split_list(pcis);
                if pci_list.len() != num {
                    log_warn!("LTE 小区锁定：PCI 数量与频段不一致({}/{})，改为解锁", num, pci_list.len());
                    return unlock();
                }
                if !pci_list.iter().all(|p| is_digits(p)) {
                    log_warn!("LTE 小区锁定：PCI 含非数字字符，改为解锁");
                    return unlock();
                }
                return Some((
                    format!("{cmd}=2,{flag},{num},{bands_q},{arfcns_q},\"{}\"", pci_list.join(",")),
                    "LTE锁频(类型2)".into(),
                ));
            }
            let mut scs = split_list(scs_types);
            if scs.is_empty() {
                scs = auto_detect_scs(&band_list);
            }
            if scs.len() != num {
                log_warn!("NR 锁频：SCS 数量与频段不一致({}/{})，改为解锁", num, scs.len());
                return unlock();
            }
            if !scs.iter().all(|s| is_digits(s)) {
                log_warn!("NR 锁频：SCS 含非数字字符，改为解锁");
                return unlock();
            }
            let scs_q = format!("\"{}\"", scs.join(","));
            if type_ == 1 {
                return Some((
                    format!("{cmd}=1,{flag},{num},{bands_q},{arfcns_q},{scs_q}"),
                    "NR锁频(类型1)".into(),
                ));
            }
            let pci_list = split_list(pcis);
            if pci_list.len() != num {
                log_warn!("NR 小区锁定：PCI 数量与频段不一致({}/{})，改为解锁", num, pci_list.len());
                return unlock();
            }
            if !pci_list.iter().all(|p| is_digits(p)) {
                log_warn!("NR 小区锁定：PCI 含非数字字符，改为解锁");
                return unlock();
            }
            Some((
                format!("{cmd}=2,{flag},{num},{bands_q},{arfcns_q},{scs_q},\"{}\"", pci_list.join(",")),
                "NR锁频(类型2)".into(),
            ))
        }
        _ => unlock(),
    }
}

/// 从锁频命令里提取 `<operatetype>`，用于回读核验。
fn expected_lock_type(command: &str) -> Option<i64> {
    let (_, args) = command.split_once('=')?;
    args.split(',').next()?.trim().parse().ok()
}

/// 从 `AT^LTEFREQLOCK?` / `AT^NRFREQLOCK?` 应答提取当前 `<operatetype>`。
fn query_lock_type(text: &str) -> Option<i64> {
    for line in text.replace('\r', "").lines() {
        let line = line.trim();
        if let Some(payload) = line.strip_prefix("^LTEFREQLOCK:").or_else(|| line.strip_prefix("^NRFREQLOCK:")) {
            return payload.split(',').next()?.trim().parse().ok();
        }
    }
    None
}

/// 在事务内执行一条命令，返回 `(是否成功, 简明失败原因)`。
///
/// `reply_budget` 是传给 AT 执行器的**应答窗口**；`timeout` 是包含 `COMMAND_GAP`、
/// `resync_if_suspect` 与写入开销的**本步外层总墙钟**，再套 `tokio::time::timeout`
/// 硬约束：即使前导同步/写入停滞，本步也绝不越过单调截止时间；硬 drop
/// `run_in_transaction` 由 `PendingGuard` 负责清理并标记失步。
async fn step(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    command: &str,
    reply_budget: Duration,
    timeout: Duration,
) -> (bool, String) {
    match tokio::time::timeout(timeout, client.run_in_transaction(ctx, tx, command, reply_budget)).await {
        Ok(Ok(resp)) if resp.ok() && !resp.has_error() => (true, String::new()),
        // exec_locked 在超时窗口内收到过 URC 等零散行时会返回不带 OK/ERROR 的 Ok(AtResponse)，
        // 不能把 URC 行当成本命令的失败原因，必须明确报告超时。
        Ok(Ok(resp)) if !resp.ok() && !resp.has_error() => (
            false,
            format!("命令超时（{}ms 内未收到 OK/ERROR，期间仅收到 {}）", reply_budget.as_millis(), compact_detail(&resp.text())),
        ),
        Ok(Ok(resp)) => (false, compact_detail(&resp.text())),
        // exec_locked 纯静默超时返回 Err("模组无响应（已等待 Xms）...")，与写失败/取消统一区分开，明确报「超时」。
        Ok(Err(e)) if e.starts_with("模组无响应") => (
            false,
            format!("命令超时（{}ms 内模组无响应）", reply_budget.as_millis()),
        ),
        Ok(Err(e)) => (false, compact_detail(&e)),
        Err(_) => (
            false,
            format!("命令超时（{}ms 总预算耗尽，含通道间隔与同步开销）", timeout.as_millis()),
        ),
    }
}

/// 可被关闭信号打断的睡眠；返回 `false` 表示收到关闭信号。
async fn gap(ctx: &tokio::sync::watch::Receiver<bool>, d: Duration) -> bool {
    let mut ctx_c = ctx.clone();
    tokio::select! {
        _ = tokio::time::sleep(d) => true,
        _ = ctx_c.changed() => false,
    }
}

/// 距单调截止时间的剩余预算（不用墙上时间，避免 NTP 校时跳变）。
fn remaining_until(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// 单步预算分配：先扣掉 `reserve` 预留额度，再取 `max_timeout`；不足 `min_slice` 返回 `None`。
fn budgeted_step_timeout(remaining: Duration, max_timeout: Duration, reserve: Duration, min_slice: Duration) -> Option<Duration> {
    let avail = remaining.checked_sub(reserve)?;
    if avail < min_slice {
        None
    } else {
        Some(avail.min(max_timeout))
    }
}

#[derive(Debug, Clone, Copy)]
struct Budget {
    deadline: Instant,
    reserve: Duration,
    min_slice: Duration,
}

impl Budget {
    fn timeout(self, max_timeout: Duration) -> Option<Duration> {
        budgeted_step_timeout(remaining_until(self.deadline), max_timeout, self.reserve, self.min_slice)
    }
}

/// 事务内部计时参数：生产取全局常量，单测注入毫秒级缩放预算以避免慢测。
#[derive(Debug, Clone, Copy)]
struct LockTiming {
    total_budget: Duration,
    recover_reserve: Duration,
    tx_wait: Duration,
    cfun_set_timeout: Duration,
    lock_cmd_timeout: Duration,
    switch_gap: Duration,
    restore_cfun_timeout: Duration,
    query_timeout: Duration,
    recover_poll_step: Duration,
    min_step_slice: Duration,
}

impl Default for LockTiming {
    fn default() -> Self {
        Self {
            total_budget: LOCK_TOTAL_BUDGET,
            recover_reserve: LOCK_RECOVER_RESERVE,
            tx_wait: LOCK_TX_WAIT,
            cfun_set_timeout: CFUN_SET_TIMEOUT,
            lock_cmd_timeout: LOCK_CMD_TIMEOUT,
            switch_gap: CFUN_SWITCH_GAP,
            restore_cfun_timeout: LOCK_RESTORE_CFUN_TIMEOUT,
            query_timeout: crate::atclient::COMMAND_TIMEOUT,
            recover_poll_step: RF_RECOVER_STEP,
            min_step_slice: MIN_STEP_SLICE,
        }
    }
}

/// 在预算内下发一条命令；预算不足返回 `None`（调用方转交恢复阶段，不硬塞超时命令）。
async fn step_bounded(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    command: &str,
    max_timeout: Duration,
    budget: Budget,
) -> Option<(bool, String)> {
    let t = budget.timeout(max_timeout)?;
    let reply_budget = t
        .saturating_sub(STEP_PRELUDE_BUDGET)
        .max(Duration::from_millis(500).min(t));
    Some(step(ctx, client, tx, command, reply_budget, t).await)
}

/// 睡眠至多 `d`，但不越过 `deadline`；返回 `false` 表示截止或收到关闭信号。
async fn gap_budget(
    ctx: &tokio::sync::watch::Receiver<bool>,
    d: Duration,
    deadline: Instant,
) -> bool {
    let left = remaining_until(deadline);
    if left.is_zero() {
        return false;
    }
    gap(ctx, d.min(left)).await
}

/// 预算内回读 `AT+CFUN?`；无预算、超时或无法解析均返回 `None`。
async fn query_cfun_state(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    budget: Budget,
    max_timeout: Duration,
) -> Option<u8> {
    let t = budget.timeout(max_timeout)?;
    let resp = tokio::time::timeout(t, client.run_in_transaction(ctx, tx, "AT+CFUN?", t)).await.ok()?.ok()?;
    parse_cfun_state(&resp.text())
}

/// 轮询 `AT+CFUN?` 与 `AT+C5GREG?` / `AT+CEREG?`（受 `deadline` 严格约束），
/// 返回 `(cfun_back, reg)`：`cfun_back` 为 `Some(true)`（明确读到 1）、`Some(false)`
/// （明确读到非 1）或 `None`（始终未读到有效 `+CFUN:`，调用方不得把 None 当成 0）。
async fn wait_for_rf(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    deadline: Instant,
    timing: &LockTiming,
) -> (Option<bool>, Option<bool>) {
    let mut cfun_back: Option<bool> = None;
    let mut reg: Option<bool> = None;
    let mut reg_unsupported = false;
    loop {
        let budget = Budget { deadline, reserve: Duration::ZERO, min_slice: timing.min_step_slice };
        if budget.timeout(timing.query_timeout).is_none() {
            break;
        }
        if let Some(state) = query_cfun_state(ctx, client, tx, budget, timing.query_timeout).await {
            // 单次查询超时不清掉上一次已确认的 CFUN 状态；首次即失败保持 None（未确认）。
            cfun_back = Some(state == 1);
        }
        if cfun_back == Some(true) && !reg_unsupported {
            let mut unsupported = 0usize;
            // 5G 模组优先查 C5GREG?（parse_reg_state 同时识别 +C5GREG: / +CEREG:），再回退 CEREG?。
            for cmd in ["AT+C5GREG?", "AT+CEREG?"] {
                let Some(t) = budget.timeout(timing.query_timeout) else { break; };
                let Ok(Ok(resp)) = tokio::time::timeout(t, client.run_in_transaction(ctx, tx, cmd, t)).await else {
                    continue;
                };
                match parse_reg_state(&resp.text()) {
                    Some(ok) => {
                        reg = Some(ok);
                        if ok {
                            return (cfun_back, reg);
                        }
                        // 明确答出了注册状态（未注册）：模组支持注册查询，本轮不再换命令。
                        break;
                    }
                    // 回 OK 但无对应 +CxREG 行：再试下一条，两条都形态不符才判不支持。
                    None if resp.ok() && !resp.has_error() => {
                        unsupported += 1;
                    }
                    // ERROR / 超时：本条不可用，继续尝试回退命令，不直接终止整个注册观察。
                    None => {}
                }
            }
            if unsupported == 2 {
                reg_unsupported = true;
            }
        }
        if reg_unsupported || !gap_budget(ctx, timing.recover_poll_step, deadline).await {
            break;
        }
    }
    (cfun_back, reg)
}

/// 强制恢复射频：在独立的恢复保留预算内补发 `AT+CFUN=1`（最多两次）并回读确认。
///
/// 关键点：这里使用**独立的、不可被关闭信号取消**的 `watch` 通道（sender 在本函数
/// 作用域内存活到最后一次回读结束），因此即使外层 RPC 超时 drop 掉调用方 future、
/// 或服务收到退出信号，也不会把 `AT+CFUN=1` / `AT+CFUN?` 卡在半路。
async fn restore_radio(
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    out: &mut LockApplyResult,
    timing: &LockTiming,
) {
    // 恢复预算从进入恢复时重新计时，独享完整保留窗口，不被正常阶段超支挤占。
    let deadline = Instant::now() + timing.recover_reserve;
    let (_recover_tx, recover_ctx) = tokio::sync::watch::channel(false);
    let readback_reserve = timing.query_timeout.saturating_add(timing.min_step_slice);
    for attempt in 0..2 {
        if attempt > 0 && !gap_budget(&recover_ctx, timing.switch_gap, deadline).await {
            break;
        }
        let budget = Budget { deadline, reserve: readback_reserve, min_slice: timing.min_step_slice };
        let Some(reply_t) = budget.timeout(timing.restore_cfun_timeout) else { break; };
        // Codex P2：恢复补发的应答窗口不按固定前导预算扣减（无失步时前导常仅百毫秒级，
        // 固定扣 2.2s 会把 5s 窗口压成 2.8s，慢模组回 OK 被误判超时）。外层总墙钟单独
        // 用 `reply_t + STEP_PRELUDE_BUDGET` 兜底并受剩余恢复保留预算封顶。
        let wall_t = reply_t.saturating_add(STEP_PRELUDE_BUDGET).min(remaining_until(deadline));
        let (ok, detail) = step(&recover_ctx, client, tx, "AT+CFUN=1", reply_t, wall_t).await;
        if ok {
            let rb_budget = Budget { deadline, reserve: Duration::ZERO, min_slice: timing.min_step_slice };
            if query_cfun_state(&recover_ctx, client, tx, rb_budget, timing.query_timeout).await == Some(1) {
                out.radio_recovered = true;
                out.steps_done.push("回滚恢复射频".into());
                return;
            }
            log_warn!("锁频事务恢复射频：AT+CFUN=1 已回 OK，但回读尚未确认 +CFUN: 1");
        } else {
            log_warn!("锁频事务恢复射频第 {} 次失败：{}", attempt + 1, detail);
        }
    }
    // 收尾再读一次 CFUN?：只要预算还剩一点就用完这点时间做权威确认。
    let left = remaining_until(deadline);
    let t = left.min(timing.query_timeout);
    if !t.is_zero() {
        match tokio::time::timeout(t, client.run_in_transaction(&recover_ctx, tx, "AT+CFUN?", t)).await {
            Ok(Ok(resp)) if parse_cfun_state(&resp.text()) == Some(1) => {
                out.radio_recovered = true;
                return;
            }
            Ok(Ok(resp)) => {
                log_warn!("锁频事务补发 CFUN=1 后回读仍非 1：{}", compact_detail(&resp.text()));
            }
            Ok(Err(e)) => {
                log_warn!("锁频事务补发 CFUN=1 后无法回读：{}", e);
            }
            Err(_) => {
                log_warn!("锁频事务补发 CFUN=1 后收尾回读超时（{}ms）", t.as_millis());
            }
        }
    }
    if !out.radio_recovered {
        out.failed_detail = Some(format!(
            "{}（已补发 AT+CFUN=1 但回读未能确认射频恢复，请手动执行 AT+CFUN? 或 AT+CFUN=1）",
            out.failed_detail.as_deref().unwrap_or("恢复射频失败")
        ));
    }
}

/// 在一次独占事务里完成 `CFUN=0 → 锁频 → CFUN=1 → 回读核验`，失败强制回滚射频。
///
/// `toggle_airplane=false` 时不主动开关射频，但仍会回读确认当前 `CFUN` 状态，
/// 若发现射频处于 0 则尝试恢复，避免锁频写入 NV 后仍停留在飞行模式。
///
/// # 抗外层取消（Codex P1）
///
/// 事务本体放在独立 `tokio::spawn` 任务里执行，调用方只是 `await` 它的 `JoinHandle`。
/// `ubus_rpc` / `ws_rpc` 外层 `tokio::time::timeout` 超时 drop 掉本 future 时，
/// Tokio 对 `JoinHandle` 的 drop 语义是 **detach 而不是 abort**：内部事务继续持有
/// 独占通道跑完 `CFUN=1` 与回滚确认后才释放锁，绝不会在回滚途中被取消而留下 `CFUN=0`。
///
/// 任务生命周期（AGENTS.md §5）：短生命周期非守护任务；取消/退出由内部 `LockTiming`
/// 的单调截止时间约束（正常阶段 13s 窗口 + 恢复阶段独享 13s 保留窗口）；`JoinHandle`
/// 由本函数立即 await（外层超时 detach 属刻意保护回滚的设计），内部失败除写入返回值外
/// 还会 `log_warn` 落日志，`JoinError` 也转换成结构化失败返回、不静默吞掉。
pub async fn apply_lock_transaction(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    label: &str,
    steps: &[LockStep],
    toggle_airplane: bool,
) -> LockApplyResult {
    apply_lock_transaction_with_timing(ctx, client, label, steps, toggle_airplane, LockTiming::default()).await
}

async fn apply_lock_transaction_with_timing(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    label: &str,
    steps: &[LockStep],
    toggle_airplane: bool,
    timing: LockTiming,
) -> LockApplyResult {
    if steps.is_empty() {
        let mut out = LockApplyResult {
            commands: Vec::new(),
            radio_recovered: true, // 尚未触碰射频，模组保持原状态
            ..Default::default()
        };
        out.fail("生成锁频命令", "没有可下发的锁频/解锁命令");
        return out;
    }
    let commands: Vec<String> = steps.iter().map(|s| s.command.clone()).collect();
    let label_owned = label.to_string();
    let ctx_owned = ctx.clone();
    let client_arc = Arc::clone(client);
    let steps_owned = steps.to_vec();
    // 在 spawn 前登记活动计数并移入任务：外层 JoinHandle 被 detach 或正常 await，
    // guard 都只在事务真正跑完（含回滚与回读确认）后才 Drop。
    let active_guard = ActiveTxGuard::new();
    let handle = tokio::spawn(async move {
        let _active_guard = active_guard;
        run_lock_transaction(&ctx_owned, &client_arc, &label_owned, &steps_owned, toggle_airplane, &timing).await
    });
    match handle.await {
        Ok(out) => out,
        Err(e) => {
            log_warn!("锁频事务任务异常结束（{label}）：{e}");
            let mut out = LockApplyResult {
                commands,
                radio_recovered: false,
                ..Default::default()
            };
            out.fail("锁频事务任务", format!("内部任务异常结束：{e}，请检查 AT+CFUN?（必要时手动执行 AT+CFUN=1）"));
            out
        }
    }
}

async fn run_lock_transaction(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    label: &str,
    steps: &[LockStep],
    toggle_airplane: bool,
    timing: &LockTiming,
) -> LockApplyResult {
    let started = Instant::now();
    let normal_window = timing.total_budget.saturating_sub(timing.recover_reserve);
    let normal_deadline = started + normal_window;
    let normal_budget = Budget { deadline: normal_deadline, reserve: Duration::ZERO, min_slice: timing.min_step_slice };

    let mut out = LockApplyResult {
        commands: steps.iter().map(|s| s.command.clone()).collect(),
        // 尚未下发 CFUN=0 之前，射频未被我们关闭（如排队超时直接失败，不应误导用户去补 CFUN=1）。
        radio_recovered: true,
        ..Default::default()
    };

    let queue_wait = timing.tx_wait.min(remaining_until(normal_deadline));
    let tx = match client.open_sms_transaction(ctx, label, queue_wait).await {
        Ok(tx) => tx,
        Err(e) => {
            out.fail("获取 AT 通道", e);
            log_warn!("锁频事务 {} 未能获取 AT 通道：{}", label, out.failed_detail.as_deref().unwrap_or(""));
            return out;
        }
    };
    // 整个锁频序列不可被协作让出拆开：后台 AT 不得插进 CFUN=0 窗口。
    let _atomic = tx.atomic_section();
    let mut failed = false;

    if toggle_airplane {
        // CFUN=0 一旦下发，回话丢失也可能已被模组执行：先标记未确认恢复，回读确认后再置回 true。
        out.radio_recovered = false;
        match step_bounded(ctx, client, &tx, "AT+CFUN=0", timing.cfun_set_timeout, normal_budget).await {
            Some((true, _)) => out.steps_done.push("进入飞行模式".into()),
            Some((false, detail)) => {
                out.fail("进入飞行模式", format!("{detail}（已视为射频关闭，将尝试回滚）"));
                failed = true;
            }
            None => {
                out.fail("进入飞行模式", "正常阶段预算不足，未下发 AT+CFUN=0");
                failed = true;
            }
        }
        if !failed && !gap_budget(ctx, timing.switch_gap, normal_deadline).await {
            out.fail("射频切换间隔", "收到关闭信号或正常阶段预算耗尽，转入射频恢复");
            failed = true;
        }
    }

    if !failed {
        for s in steps {
            match step_bounded(ctx, client, &tx, &s.command, timing.lock_cmd_timeout, normal_budget).await {
                Some((true, _)) => out.steps_done.push(s.action.clone()),
                Some((false, detail)) => {
                    out.fail(&s.action, detail);
                    failed = true;
                    break;
                }
                None => {
                    out.fail(&s.action, "正常阶段预算不足，锁频命令未下发，转入射频恢复");
                    failed = true;
                    break;
                }
            }
            // 手册 6.1.2：多条锁频命令之间留喘息，也给后续 CFUN=1 留足间隔。
            if !gap_budget(ctx, timing.switch_gap, normal_deadline).await {
                out.fail("锁频命令间隔", "收到关闭信号或正常阶段预算耗尽，转入射频恢复");
                failed = true;
                break;
            }
        }
    }

    if !failed && toggle_airplane {
        // 常规路径保留两次尝试覆盖 `+CME ERROR: 50` 瞬态拒绝（此时整体仍可成功），
        // 但每次尝试都受 normal_deadline 约束；窗口耗尽则立即交给恢复保留预算。
        let mut cfun1_ok = false;
        let mut last_detail = String::new();
        for attempt in 0..2 {
            if attempt > 0 && !gap_budget(ctx, timing.switch_gap, normal_deadline).await {
                break;
            }
            let Some((ok, detail)) = step_bounded(ctx, client, &tx, "AT+CFUN=1", timing.cfun_set_timeout, normal_budget).await else {
                break;
            };
            if ok {
                cfun1_ok = true;
                out.steps_done.push("退出飞行模式".into());
                break;
            }
            last_detail = detail;
            log_warn!("锁频事务退出飞行模式第 {} 次失败：{}", attempt + 1, last_detail);
        }
        if !cfun1_ok {
            let detail = if last_detail.is_empty() {
                "正常阶段预算耗尽，常规 AT+CFUN=1 未完成，转入恢复回滚".to_string()
            } else {
                last_detail
            };
            out.fail("退出飞行模式", detail);
            failed = true;
        }
    }

    // 射频确认与注册观察只在尚未失败时做：若锁频步骤已失败（failed=true），
    // 模组很可能还在 CFUN=0，绝不能先空轮询把正常窗口耗尽才回滚，必须立即进 restore_radio。
    if !failed {
        let (cfun_back, reg) = wait_for_rf(ctx, client, &tx, normal_deadline, timing).await;
        out.registered = reg;
        match cfun_back {
            Some(true) => {
                out.radio_recovered = true;
            }
            Some(false) => {
                // 明确读到非 1：toggle=false 时表示模组原本就在飞行模式，同样进入恢复。
                out.radio_recovered = false;
                if toggle_airplane {
                    out.fail("确认射频状态", "回读 AT+CFUN? 不是 1，射频未恢复");
                } else {
                    out.fail("确认射频状态", "当前 AT+CFUN? 为 0，锁频无法生效，将尝试恢复射频");
                }
                failed = true;
            }
            None => {
                // 读不到（None）不等于读到 0：区分「未确认」与「明确关闭」。
                if toggle_airplane {
                    // 本次事务关过射频却没确认到恢复：必须交给 restore_radio 兜底确认。
                    out.radio_recovered = false;
                    out.fail("确认射频状态", "未能读取 AT+CFUN? 确认射频已恢复，转入射频恢复确认");
                } else {
                    // toggle=false 未动过射频开关：不盲目强发 CFUN=1、不弹「手动补 CFUN=1」警告，
                    // 只如实报告本次状态未核验成功。
                    out.radio_recovered = true;
                    out.fail("确认射频状态", "未能读取 AT+CFUN?（超时/无有效应答），未改动射频开关，锁频结果未核验");
                }
                failed = true;
            }
        }
    }

    // 锁频回读核验：只在命令与射频都正常时做，避免误报失败。
    if !failed {
        for (cmd, expected) in steps.iter().filter_map(|s| expected_lock_type(&s.command).map(|t| (&s.command, t))) {
            let query = if cmd.starts_with("AT^LTEFREQLOCK") {
                "AT^LTEFREQLOCK?"
            } else {
                "AT^NRFREQLOCK?"
            };
            let Some(t) = normal_budget.timeout(timing.query_timeout) else {
                out.fail("回读锁频状态", "正常阶段预算不足，未完成锁频回读核验");
                failed = true;
                break;
            };
            match tokio::time::timeout(t, client.run_in_transaction(ctx, &tx, query, t)).await {
                Ok(Ok(resp)) => {
                    if query_lock_type(&resp.text()) != Some(expected) {
                        out.fail("回读锁频状态", format!("{query} 回读与期望类型 {expected} 不一致"));
                        failed = true;
                        break;
                    }
                }
                Ok(Err(e)) => {
                    out.fail("回读锁频状态", compact_detail(&e));
                    failed = true;
                    break;
                }
                Err(_) => {
                    out.fail("回读锁频状态", format!("{query} 回读超时（{}ms 预算耗尽）", t.as_millis()));
                    failed = true;
                    break;
                }
            }
        }
    }

    // 只要射频尚未确认处于 CFUN=1（含失败回滚、toggle=false 但原处飞行模式等情况），
    // 都进入独享恢复保留预算的 restore_radio，绝不把模组留在 CFUN=0。
    if !out.radio_recovered {
        restore_radio(client, &tx, &mut out, timing).await;
    }

    out.success = !failed && (!toggle_airplane || out.radio_recovered);
    if out.success {
        out.steps_done.push("锁频状态核验通过".into());
    } else {
        // 外层超时 detach 本任务时返回值无人接收，必须保证失败原因在日志中可追溯。
        log_warn!(
            "锁频事务 {} 未成功：failedAt={:?} detail={:?} radioRecovered={}",
            label,
            out.failed_at,
            out.failed_detail,
            out.radio_recovered
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

    #[test]
    fn band_lock_always_allows_mobility_regardless_of_forbid_flag() {
        let lte = build_command("lte", 3, 0, "8", "", "", "").unwrap();
        assert_eq!(lte.0, "AT^LTEFREQLOCK=3,1,1,\"8\"");
        let nr = build_command("nr", 3, 1, "78,41", "", "", "").unwrap();
        assert_eq!(nr.0, "AT^NRFREQLOCK=3,1,2,\"78,41\"");
    }

    #[test]
    fn cell_lock_respects_forbid_flag() {
        let hard = build_command("lte", 2, 0, "8", "3450", "", "256").unwrap();
        assert!(hard.0.starts_with("AT^LTEFREQLOCK=2,0,1,"), "{}", hard.0);
        let soft = build_command("lte", 2, 1, "8", "3450", "", "256").unwrap();
        assert!(soft.0.starts_with("AT^LTEFREQLOCK=2,1,1,"), "{}", soft.0);
    }

    #[test]
    fn unlock_and_empty_bands() {
        assert_eq!(build_command("lte", 0, 0, "", "", "", "").unwrap().0, "AT^LTEFREQLOCK=0");
        assert_eq!(build_command("nr", 3, 0, "", "", "", ""), None);
    }

    #[test]
    fn parse_cfun_and_reg_states() {
        assert_eq!(parse_cfun_state("+CFUN: 1\r\nOK"), Some(1));
        assert_eq!(parse_cfun_state("+CFUN: 0"), Some(0));
        assert_eq!(parse_cfun_state("ERROR"), None);
        assert_eq!(parse_reg_state("+CEREG: 0,1\r\nOK"), Some(true));
        assert_eq!(parse_reg_state("+CEREG: 0,2\r\nOK"), Some(false));
        assert!(registered("+C5GREG: 0,5\r\nOK"));
        assert!(registered("+CEREG: 0,1\r\nOK"));
        assert!(!registered("+CREG: 0,0\r\nOK"));
    }

    #[test]
    fn expected_and_query_lock_type() {
        assert_eq!(expected_lock_type("AT^LTEFREQLOCK=3,1,1,\"8\""), Some(3));
        assert_eq!(expected_lock_type("AT^NRFREQLOCK=0"), Some(0));
        assert_eq!(query_lock_type("^LTEFREQLOCK: 3\r\n1,1\r\n\"8\"\r\nOK"), Some(3));
        assert_eq!(query_lock_type("^NRFREQLOCK: 0,0,0,\"\"\r\nOK"), Some(0));
    }

    #[test]
    fn step_timeout_deducts_reserve_and_honors_min_slice() {
        let s = Duration::from_secs;
        let ms = Duration::from_millis;
        assert_eq!(budgeted_step_timeout(s(10), s(10), ms(2500), ms(500)), Some(ms(7500)));
        assert_eq!(budgeted_step_timeout(s(3), s(10), ms(2500), ms(500)), Some(ms(500)));
        assert_eq!(budgeted_step_timeout(ms(2499), s(10), ms(2500), ms(500)), None);
        assert_eq!(budgeted_step_timeout(s(5), s(2), ms(2500), ms(500)), Some(s(2)), "仍受单步 max 上限约束");
    }

    #[test]
    fn lock_budgets_fit_below_ubus_channel_and_uhttpd() {
        assert!(LOCK_RECOVER_RESERVE < LOCK_TOTAL_BUDGET, "恢复预算必须内嵌于总预算");
        let normal_window = LOCK_TOTAL_BUDGET - LOCK_RECOVER_RESERVE;
        assert!(normal_window >= LOCK_TX_WAIT + CFUN_SWITCH_GAP, "正常窗口至少容得下排队与射频切换间隔");
        assert!(LOCK_TOTAL_BUDGET < Duration::from_secs(28), "内部目标预算必须小于 ubus_rpc 外层 28s 预算");
        assert!(LOCK_RESTORE_CFUN_TIMEOUT * 2 + CFUN_SWITCH_GAP < LOCK_RECOVER_RESERVE,
            "恢复保留预算必须容得下两次补发 CFUN=1 及切换间隔");
    }

    #[tokio::test]
    async fn empty_steps_fail_without_touching_radio() {
        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let out = apply_lock_transaction(&ctx_rx, &client, "test.empty", &[], true).await;
        assert!(!out.success);
        assert_eq!(out.failed_at.as_deref(), Some("生成锁频命令"));
        assert!(out.radio_recovered, "未下发任何 AT 的失败不得误报射频未恢复");
    }

    /// Codex P1 回归：外层 RPC `timeout` 在 CFUN=1 仍在等待应答时 drop 掉调用方 future，
    /// 后台事务必须继续完成恢复（补发 CFUN=1 并把模组带回 +CFUN: 1），随后释放 AT 通道。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn outer_timeout_drop_does_not_interrupt_rf_rollback() {
        use crate::atclient::testutil::{attach_mock_modem, Reply};
        use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let cfun_state = Arc::new(AtomicU8::new(1));
        let outer_dropped = Arc::new(AtomicBool::new(false));
        let cfun1_calls = Arc::new(AtomicUsize::new(0));
        let recovery_cfun1_after_drop = Arc::new(AtomicUsize::new(0));
        let first_cfun1_seen = Arc::new(tokio::sync::Notify::new());

        let _mock = attach_mock_modem(client.clone(), ctx_rx.clone(), {
            let cfun_state = Arc::clone(&cfun_state);
            let outer_dropped = Arc::clone(&outer_dropped);
            let cfun1_calls = Arc::clone(&cfun1_calls);
            let recovery_cfun1_after_drop = Arc::clone(&recovery_cfun1_after_drop);
            let first_cfun1_seen = Arc::clone(&first_cfun1_seen);
            move |cmd| match cmd {
                "AT+CFUN?" => Reply::Lines(vec![format!("+CFUN: {}", cfun_state.load(Ordering::SeqCst)), "OK".into()]),
                "AT+CFUN=0" => {
                    cfun_state.store(0, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                "AT+CFUN=1" => {
                    let call_no = cfun1_calls.fetch_add(1, Ordering::SeqCst);
                    if call_no == 0 {
                        // 第一次 CFUN=1 静默：通知测试端「外层现在超时并 drop future」的确切时刻。
                        first_cfun1_seen.notify_one();
                        Reply::Silent
                    } else {
                        if outer_dropped.load(Ordering::SeqCst) {
                            recovery_cfun1_after_drop.fetch_add(1, Ordering::SeqCst);
                        }
                        cfun_state.store(1, Ordering::SeqCst);
                        Reply::ok(&[])
                    }
                }
                "AT+CEREG?" | "AT+C5GREG?" => Reply::Lines(vec![
                    format!("+CEREG: 0,{}", if cfun_state.load(Ordering::SeqCst) == 1 { 1 } else { 2 }),
                    "OK".into(),
                ]),
                _ if cmd.starts_with("AT^LTEFREQLOCK?") => {
                    Reply::Lines(vec!["^LTEFREQLOCK: 3,1,1,\"8\"".into(), "OK".into()])
                }
                _ if cmd.starts_with("AT^LTEFREQLOCK=") => Reply::ok(&[]),
                _ => Reply::ok(&[]),
            }
        }).await;

        let timing = LockTiming {
            total_budget: Duration::from_millis(900),
            recover_reserve: Duration::from_millis(500),
            tx_wait: Duration::from_millis(100),
            cfun_set_timeout: Duration::from_millis(300),
            lock_cmd_timeout: Duration::from_millis(100),
            switch_gap: Duration::from_millis(30),
            restore_cfun_timeout: Duration::from_millis(150),
            query_timeout: Duration::from_millis(60),
            recover_poll_step: Duration::from_millis(30),
            min_step_slice: Duration::from_millis(20),
        };
        let steps = vec![LockStep {
            command: "AT^LTEFREQLOCK=3,1,1,\"8\"".into(),
            action: "LTE锁频段(类型3)".into(),
        }];

        // 等 mock 确认第一次 CFUN=1 已下发且正在静默等待（无应答），此时确定性 drop 外层 future
        // —— 与 ubus_rpc / ws_rpc 外层 tokio::time::timeout 到期丢弃内部 future 的行为完全一致。
        {
            let fut = apply_lock_transaction_with_timing(&ctx_rx, &client, "test.outer_drop", &steps, true, timing);
            tokio::pin!(fut);
            tokio::select! {
                res = &mut fut => panic!("外层等待期间事务不应自行完成：{:?}", res),
                _ = tokio::time::timeout(Duration::from_secs(2), first_cfun1_seen.notified()) => {}
            }
            assert_eq!(cfun_state.load(Ordering::SeqCst), 0, "外层 drop 时模组仍处于 CFUN=0");
            assert_eq!(cfun1_calls.load(Ordering::SeqCst), 1, "外层 drop 时第一次 CFUN=1 正在等待应答");
        } // fut 离开作用域在此 drop（等价外层 timeout 取消），内部 spawn 任务 detach 继续执行
        outer_dropped.store(true, Ordering::SeqCst);

        // 后台任务未被中止：应在保留预算内自行补发 CFUN=1 并把模组恢复到 CFUN=1。
        let deadline = Instant::now() + Duration::from_secs(3);
        while recovery_cfun1_after_drop.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(cfun_state.load(Ordering::SeqCst), 1, "外层超时后后台任务必须把射频恢复回 CFUN=1");
        assert!(recovery_cfun1_after_drop.load(Ordering::SeqCst) >= 1,
            "外层 drop 之后后台任务必须继续补发过 AT+CFUN=1");
        assert!(cfun1_calls.load(Ordering::SeqCst) >= 2, "至少下发过一次恢复用 CFUN=1");

        // 事务结束后独占通道必须已释放（不会被卡死的事务永久占住）。
        let permit = client.open_sms_transaction(&ctx_rx, "test.after_rollback", Duration::from_millis(500)).await;
        assert!(permit.is_ok(), "回滚完成后必须释放 AT 通道独占许可");
    }

    #[test]
    fn build_command_rejects_non_digit_injection_in_all_lists() {
        // type=3 bands 含 CR/引号注入：必须回落为纯解锁常量，绝不拼接原串
        let evil_band = "8\rAT+CFUN=1,\"x";
        let b3 = build_command("lte", 3, 0, evil_band, "", "", "").unwrap();
        assert_eq!(b3.0, "AT^LTEFREQLOCK=0");
        let b3n = build_command("nr", 3, 1, "78\nAT^RESET", "", "", "").unwrap();
        assert_eq!(b3n.0, "AT^NRFREQLOCK=0");
        // type=1/2 bands / arfcns 非纯数字（含 +、-、内部 CR）一律拒绝；
        // 首尾 CR 会被 split_list 的 trim() 剥离，生成结果同样不含 CR。
        assert_eq!(build_command("lte", 1, 0, "-8", "3450", "", "").unwrap().0, "AT^LTEFREQLOCK=0");
        assert_eq!(build_command("lte", 1, 0, "8", "34\r50", "", "").unwrap().0, "AT^LTEFREQLOCK=0");
        let trimmed = build_command("lte", 1, 0, "8", "3450\r", "", "").unwrap();
        assert_eq!(trimmed.0, "AT^LTEFREQLOCK=1,0,1,\"8\",\"3450\"");
        assert!(!trimmed.0.contains(['\r', '\n']));
        // type=2 pcis / NR scs 非纯数字一律拒绝
        let pcr = build_command("lte", 2, 0, "8", "3450", "", "256\rAT+CFUN=0").unwrap();
        assert_eq!(pcr.0, "AT^LTEFREQLOCK=0");
        assert_eq!(build_command("nr", 2, 0, "78", "630000", "1\"x", "256").unwrap().0, "AT^NRFREQLOCK=0");
        assert_eq!(build_command("nr", 1, 0, "78", "630000", "1\r2", "").unwrap().0, "AT^NRFREQLOCK=0");
        assert_eq!(build_command("nr", 1, 0, "78", "630000", "1\"x", "").unwrap().0, "AT^NRFREQLOCK=0");
    }

    #[test]
    fn parse_reg_state_supports_c5greg_and_creg() {
        assert_eq!(parse_reg_state("+C5GREG: 0,5\r\nOK"), Some(true));
        assert_eq!(parse_reg_state("+C5GREG: 1,2\r\nOK"), Some(false));
        assert_eq!(parse_reg_state("+CREG: 0,1\r\nOK"), Some(true));
        assert_eq!(parse_reg_state("+CEREG: 0,1\r\nOK"), Some(true));
    }

    fn scaled_timing(normal_ms: u64, recover_ms: u64) -> LockTiming {
        LockTiming {
            total_budget: Duration::from_millis(normal_ms + recover_ms),
            recover_reserve: Duration::from_millis(recover_ms),
            tx_wait: Duration::from_millis(150),
            cfun_set_timeout: Duration::from_millis(400),
            lock_cmd_timeout: Duration::from_millis(200),
            switch_gap: Duration::from_millis(30),
            restore_cfun_timeout: Duration::from_millis(200),
            query_timeout: Duration::from_millis(220),
            recover_poll_step: Duration::from_millis(40),
            min_step_slice: Duration::from_millis(30),
        }
    }

    /// P1-2 回归：锁频写命令被拒后必须立即回滚，不得先跑 wait_for_rf 空耗正常窗口。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn failed_lock_step_rolls_back_immediately_without_polling() {
        use crate::atclient::testutil::{attach_mock_modem, Reply};

        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let cfun_state = Arc::new(AtomicU8::new(1));
        let reg_queries = Arc::new(AtomicUsize::new(0));

        let _mock = attach_mock_modem(client.clone(), ctx_rx.clone(), {
            let cfun_state = Arc::clone(&cfun_state);
            let reg_queries = Arc::clone(&reg_queries);
            move |cmd| match cmd {
                "AT+CFUN?" => Reply::Lines(vec![format!("+CFUN: {}", cfun_state.load(Ordering::SeqCst)), "OK".into()]),
                "AT+CFUN=0" => {
                    cfun_state.store(0, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                "AT+CFUN=1" => {
                    cfun_state.store(1, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                "AT+CEREG?" | "AT+C5GREG?" => {
                    reg_queries.fetch_add(1, Ordering::SeqCst);
                    Reply::Lines(vec!["+CEREG: 0,2".into(), "OK".into()])
                }
                _ if cmd.starts_with("AT^LTEFREQLOCK=") => {
                    Reply::Lines(vec!["+CME ERROR: 3".into(), "ERROR".into()])
                }
                _ => Reply::ok(&[]),
            }
        }).await;

        let steps = vec![LockStep { command: "AT^LTEFREQLOCK=3,1,1,\"8\"".into(), action: "LTE锁频段(类型3)".into() }];
        let out = apply_lock_transaction_with_timing(&ctx_rx, &client, "test.fast_rollback", &steps, true, scaled_timing(1500, 800)).await;
        assert!(!out.success);
        assert_eq!(out.failed_at.as_deref(), Some("LTE锁频段(类型3)"));
        assert!(out.radio_recovered, "失败后必须立即回滚恢复射频");
        assert_eq!(cfun_state.load(Ordering::SeqCst), 1);
        assert_eq!(reg_queries.load(Ordering::SeqCst), 0, "failed=true 时不得再执行注册轮询空耗预算");
    }

    /// P2-5 回归：toggle_airplane=false 时 AT+CFUN? 读不到（None）不得当成 CFUN=0 强发 CFUN=1。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn no_airplane_toggle_unreadable_cfun_does_not_force_cfun1() {
        use crate::atclient::testutil::{attach_mock_modem, Reply};

        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let cfun1_calls = Arc::new(AtomicUsize::new(0));

        let _mock = attach_mock_modem(client.clone(), ctx_rx.clone(), {
            let cfun1_calls = Arc::clone(&cfun1_calls);
            move |cmd| match cmd {
                "AT+CFUN?" => Reply::Silent,
                "AT+CFUN=1" => {
                    cfun1_calls.fetch_add(1, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                _ if cmd.starts_with("AT^LTEFREQLOCK?") => {
                    Reply::Lines(vec!["^LTEFREQLOCK: 3,1,1,\"8\"".into(), "OK".into()])
                }
                _ => Reply::ok(&[]),
            }
        }).await;

        let steps = vec![LockStep { command: "AT^LTEFREQLOCK=3,1,1,\"8\"".into(), action: "LTE锁频段(类型3)".into() }];
        let out = apply_lock_transaction_with_timing(&ctx_rx, &client, "test.unreadable_cfun", &steps, false, scaled_timing(300, 300)).await;
        assert!(!out.success, "未核验到射频状态不算成功");
        assert_eq!(out.failed_at.as_deref(), Some("确认射频状态"));
        assert!(out.radio_recovered, "未切飞行模式且只是读不到 CFUN 时不应误报射频未恢复");
        assert_eq!(cfun1_calls.load(Ordering::SeqCst), 0, "读不到 CFUN 不得盲目强发 AT+CFUN=1");
        assert!(!out.steps_done.iter().any(|s| s.contains("回滚")), "不应进入回滚恢复射频");
    }

    /// Codex P2 回归：restore_radio 的 AT+CFUN=1 必须保留完整 restore_cfun_timeout（5s）
    /// 应答窗口，不能被 STEP_PRELUDE_BUDGET（2.2s）压成 2.8s 而漏掉 3.2s 才回的慢模组 OK。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_cfun_reply_window_survives_slow_delayed_ok() {
        use crate::atclient::testutil::{attach_mock_modem, Reply};

        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let cfun_state = Arc::new(AtomicU8::new(0));
        let cfun1_calls = Arc::new(AtomicUsize::new(0));

        let _mock = attach_mock_modem(client.clone(), ctx_rx.clone(), {
            let cfun_state = Arc::clone(&cfun_state);
            let cfun1_calls = Arc::clone(&cfun1_calls);
            move |cmd| match cmd {
                "AT+CFUN?" => Reply::Lines(vec![
                    format!("+CFUN: {}", cfun_state.load(Ordering::SeqCst)),
                    "OK".into(),
                ]),
                "AT+CFUN=1" => {
                    if cfun1_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        // 模组在 3.15s 完成射频恢复、3.2s 才回 OK：旧 2.8s 应答窗口会漏掉这次 OK。
                        let state = Arc::clone(&cfun_state);
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(3150)).await;
                            state.store(1, Ordering::SeqCst);
                        });
                        Reply::Delayed(Duration::from_millis(3200), vec!["OK".into()])
                    } else {
                        cfun_state.store(1, Ordering::SeqCst);
                        Reply::ok(&[])
                    }
                }
                _ => Reply::ok(&[]),
            }
        }).await;

        let tx = client.open_sms_transaction(&ctx_rx, "test.restore_window", Duration::from_secs(1)).await.unwrap();
        let mut out = LockApplyResult { radio_recovered: false, ..Default::default() };
        restore_radio(&client, &tx, &mut out, &LockTiming::default()).await;
        assert!(out.radio_recovered, "3.2s 延迟 OK 必须被完整 5s 恢复窗口等到并确认 CFUN=1");
        assert_eq!(cfun1_calls.load(Ordering::SeqCst), 1, "首次恢复 CFUN=1 即应等到慢应答，不得因 2.8s 截断而重发");
        assert!(out.steps_done.iter().any(|s| s == "回滚恢复射频"));
    }

    /// P1-1 回归：退出屏障 wait_active_transactions 必须等到后台事务（含回滚）完成才返回，
    /// 无活动事务时立即返回。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn quiesce_barrier_waits_for_detached_rf_rollback() {
        use crate::atclient::testutil::{attach_mock_modem, Reply};

        let (urc_tx, _urc_rx) = tokio::sync::mpsc::channel(8);
        let client = AtClient::new(crate::config::default_config().at, urc_tx);
        let (_ctx_tx, ctx_rx) = tokio::sync::watch::channel(false);
        let cfun_state = Arc::new(AtomicU8::new(1));

        let _mock = attach_mock_modem(client.clone(), ctx_rx.clone(), {
            let cfun_state = Arc::clone(&cfun_state);
            move |cmd| match cmd {
                "AT+CFUN?" => Reply::Lines(vec![format!("+CFUN: {}", cfun_state.load(Ordering::SeqCst)), "OK".into()]),
                "AT+CFUN=0" => {
                    cfun_state.store(0, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                "AT+CFUN=1" => {
                    cfun_state.store(1, Ordering::SeqCst);
                    Reply::ok(&[])
                }
                "AT+C5GREG?" => Reply::Lines(vec!["+C5GREG: 0,5".into(), "OK".into()]),
                "AT+CEREG?" => Reply::Lines(vec!["+CEREG: 0,1".into(), "OK".into()]),
                _ if cmd.starts_with("AT^LTEFREQLOCK?") => {
                    Reply::Lines(vec!["^LTEFREQLOCK: 3,1,1,\"8\"".into(), "OK".into()])
                }
                _ => Reply::ok(&[]),
            }
        }).await;

        // 注：活动计数是进程级共享状态，单测可能与其它 rf 测试并发运行，
        // 因此只断言屏障能等到本事务把模组从 CFUN=0 恢复回 1（不假设全局此刻无其它事务）。
        let steps = vec![LockStep { command: "AT^LTEFREQLOCK=3,1,1,\"8\"".into(), action: "LTE锁频段(类型3)".into() }];
        // 后台 detach 跑事务（模拟调用方已离开）；在模组处于 CFUN=0 窗口时等屏障。
        let client_c = client.clone();
        let ctx_c = ctx_rx.clone();
        let task = tokio::spawn(async move {
            apply_lock_transaction_with_timing(&ctx_c, &client_c, "test.quiesce", &steps, true, scaled_timing(700, 900)).await
        });
        let deadline = Instant::now() + Duration::from_secs(1);
        while cfun_state.load(Ordering::SeqCst) != 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(cfun_state.load(Ordering::SeqCst), 0, "测试前提是模组已进入 CFUN=0");
        wait_active_transactions(Duration::from_secs(3)).await;
        assert_eq!(cfun_state.load(Ordering::SeqCst), 1, "屏障返回时模组必须已恢复 CFUN=1");
        let out = task.await.unwrap();
        assert!(out.success && out.radio_recovered);
    }
}
