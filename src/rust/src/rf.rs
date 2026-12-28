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
//!
//! 整个 `CFUN=0 → 锁频 → CFUN=1 → 回读核验` 序列在同一通道独占事务内执行，
//! 使用最高优先级并禁止协作让出，后台巡检/状态查询不会插进 `CFUN=0` 窗口。

use crate::atclient::AtClient;
use crate::at_queue::SmsTransaction;
use crate::log_warn;
use crate::schedconfig::{lte_band_arfcn, nr_band_arfcn};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `AT+CFUN=1` 的应答预算。
///
/// 不能用默认的 2 秒：模组拉起射频、重新附着时这条命令的回话本身就会变慢，
/// 实测（mock 注入 3 秒延迟）2 秒预算会让整串在 `AT+CFUN=1` 上判超时，
/// 而射频已经被关闭着 —— 比不开更糟。
pub const CFUN_SET_TIMEOUT: Duration = Duration::from_secs(10);
/// `AT+CFUN=1` 之后确认「射频回来了、网也注册上了」的轮询上限。
pub const RF_RECOVER_BUDGET: Duration = Duration::from_secs(15);
/// 射频恢复轮询的间隔（同时也是两次查询之间的天然喘息）。
pub const RF_RECOVER_STEP: Duration = Duration::from_millis(1500);
/// `AT+CFUN=0` 与 `AT+CFUN=1` 之间必须保持的间隔（手册 6.1.2）。
pub const CFUN_SWITCH_GAP: Duration = Duration::from_millis(1100);
/// 锁频写命令的应答预算：比普通只读查询长，避免模组在射频切换期间被误判超时。
pub const LOCK_CMD_TIMEOUT: Duration = Duration::from_secs(5);
/// 获取通道独占事务的等待上限。
pub const LOCK_TX_WAIT: Duration = Duration::from_secs(10);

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

/// `AT+CEREG?` 应答 → 是否已注册（1=本地、5=漫游）。
///
/// 返回 None 表示「答不上来 / 看不懂」，调用方据此**不再等注册**，
/// 而不是当成未注册死等到超时上限。
pub fn parse_reg_state(text: &str) -> Option<bool> {
    for line in text.replace('\r', "").lines() {
        let line = line.trim();
        let Some(payload) = line.strip_prefix("+CEREG:") else {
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

/// 校验频段与频点是否匹配已知范围；表里没有的频段直接放行。
fn validate_pairs(bands: &[String], arfcns: &[String], table: &HashMap<i64, (i64, i64)>, kind: &str) -> bool {
    for (i, band_s) in bands.iter().enumerate() {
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
        3 => Some((
            format!("{cmd}=3,{flag},{num},{bands_q}"),
            format!("{label}锁频段(类型3)"),
        )),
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
async fn step(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    command: &str,
    timeout: Duration,
) -> (bool, String) {
    match client.run_in_transaction(ctx, tx, command, timeout).await {
        Ok(resp) if resp.ok() && !resp.has_error() => (true, String::new()),
        Ok(resp) => (false, compact_detail(&resp.text())),
        Err(e) => (false, compact_detail(&e)),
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

/// 轮询 `AT+CFUN?` 与 `AT+CEREG?` / `AT+C5GREG?`，返回（射频是否回到 1，注册状态）。
async fn wait_for_rf(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
) -> (bool, Option<bool>) {
    let started = Instant::now();
    let mut back;
    let mut reg: Option<bool> = None;
    let mut reg_unsupported = false;
    loop {
        back = if let Ok(resp) = client.run_in_transaction(ctx, tx, "AT+CFUN?", crate::atclient::COMMAND_TIMEOUT).await {
            parse_cfun_state(&resp.text()) == Some(1)
        } else {
            false
        };
        if back && !reg_unsupported {
            for cmd in ["AT+CEREG?", "AT+C5GREG?"] {
                if let Ok(resp) = client.run_in_transaction(ctx, tx, cmd, crate::atclient::COMMAND_TIMEOUT).await {
                    match parse_reg_state(&resp.text()) {
                        Some(ok) => {
                            reg = Some(ok);
                            if ok {
                                return (true, reg);
                            }
                            break;
                        }
                        // 模组答 OK 但不含 +CxREG 行：视为不支持注册查询，不再空等预算。
                        None if resp.ok() && !resp.has_error() => {
                            reg_unsupported = true;
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        if reg_unsupported || started.elapsed() >= RF_RECOVER_BUDGET {
            break;
        }
        if !gap(ctx, RF_RECOVER_STEP).await {
            break;
        }
    }
    (back, reg)
}

/// 强制恢复射频：补发 `AT+CFUN=1`（最多两次）并回读确认，写回结果对象。
async fn restore_radio(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    tx: &SmsTransaction,
    out: &mut LockApplyResult,
) {
    for attempt in 0..2 {
        if attempt > 0 && !gap(ctx, CFUN_SWITCH_GAP).await {
            break;
        }
        let (ok, detail) = step(ctx, client, tx, "AT+CFUN=1", CFUN_SET_TIMEOUT).await;
        if ok {
            out.steps_done.push("回滚恢复射频".into());
            break;
        }
        log_warn!("锁频事务恢复射频第 {} 次失败：{}", attempt + 1, detail);
    }
    match client.run_in_transaction(ctx, tx, "AT+CFUN?", crate::atclient::COMMAND_TIMEOUT).await {
        Ok(resp) if parse_cfun_state(&resp.text()) == Some(1) => {
            out.radio_recovered = true;
        }
        Ok(resp) => {
            let d = compact_detail(&resp.text());
            log_warn!("锁频事务补发 CFUN=1 后回读仍非 1：{}", d);
            out.failed_detail = Some(format!(
                "{}（已补发 AT+CFUN=1 但回读 +CFUN: {}，请手动执行 AT+CFUN=1）",
                out.failed_detail.as_deref().unwrap_or("恢复射频失败"),
                d
            ));
        }
        Err(e) => {
            log_warn!("锁频事务补发 CFUN=1 后无法回读：{}", e);
            out.failed_detail = Some(format!(
                "{}（已补发 AT+CFUN=1 但回读失败：{}，请手动执行 AT+CFUN=1）",
                out.failed_detail.as_deref().unwrap_or("恢复射频失败"),
                compact_detail(&e)
            ));
        }
    }
}

/// 在一次独占事务里完成 `CFUN=0 → 锁频 → CFUN=1 → 回读核验`，失败强制回滚射频。
///
/// `toggle_airplane=false` 时不主动开关射频，但仍会回读确认当前 `CFUN` 状态，
/// 若发现射频处于 0 则尝试恢复，避免锁频写入 NV 后仍停留在飞行模式。
pub async fn apply_lock_transaction(
    ctx: &tokio::sync::watch::Receiver<bool>,
    client: &Arc<AtClient>,
    label: &str,
    steps: &[LockStep],
    toggle_airplane: bool,
) -> LockApplyResult {
    let mut out = LockApplyResult {
        commands: steps.iter().map(|s| s.command.clone()).collect(),
        ..Default::default()
    };
    if steps.is_empty() {
        out.fail("生成锁频命令", "没有可下发的锁频/解锁命令");
        return out;
    }

    let tx = match client.open_sms_transaction(ctx, label, LOCK_TX_WAIT).await {
        Ok(tx) => tx,
        Err(e) => {
            out.fail("获取 AT 通道", e);
            return out;
        }
    };
    // 整个锁频序列不可被协作让出拆开：后台 AT 不得插进 CFUN=0 窗口。
    let _atomic = tx.atomic_section();

    let mut failed = false;

    if toggle_airplane {
        // CFUN=0 即使回话丢失也可能已被模组执行：后续任何失败都靠 wait_for_rf + restore_radio 兜底。
        let (ok, detail) = step(ctx, client, &tx, "AT+CFUN=0", CFUN_SET_TIMEOUT).await;
        if ok {
            out.steps_done.push("进入飞行模式".into());
        } else {
            out.fail("进入飞行模式", format!("{detail}（已视为射频关闭，将尝试回滚）"));
            failed = true;
        }
        if !gap(ctx, CFUN_SWITCH_GAP).await {
            out.fail("射频切换间隔", "收到关闭信号，中断锁频事务");
            failed = true;
        }
    }

    if !failed {
        for s in steps {
            let (ok, detail) = step(ctx, client, &tx, &s.command, LOCK_CMD_TIMEOUT).await;
            if ok {
                out.steps_done.push(s.action.clone());
            } else {
                out.fail(&s.action, detail);
                failed = true;
                break;
            }
            // 手册 6.1.2：多条锁频命令之间留喘息，也给后续 CFUN=1 留足间隔。
            if !gap(ctx, CFUN_SWITCH_GAP).await {
                out.fail("锁频命令间隔", "收到关闭信号，中断锁频事务");
                failed = true;
                break;
            }
        }
    }

    if !failed && toggle_airplane {
        // 恢复射频最多两次：第一次超时/忙拒绝时模组可能仍在处理，补一次即可覆盖。
        let mut cfun1_ok = false;
        let mut last_detail = String::new();
        for attempt in 0..2 {
            if attempt > 0 && !gap(ctx, CFUN_SWITCH_GAP).await {
                break;
            }
            let (ok, detail) = step(ctx, client, &tx, "AT+CFUN=1", CFUN_SET_TIMEOUT).await;
            if ok {
                cfun1_ok = true;
                out.steps_done.push("退出飞行模式".into());
                break;
            }
            last_detail = detail;
            log_warn!("锁频事务退出飞行模式第 {} 次失败：{}", attempt + 1, last_detail);
        }
        if !cfun1_ok {
            out.fail("退出飞行模式", last_detail);
            failed = true;
        }
    }

    // 射频确认与注册观察：无论前面是否失败，都要尽可能确认模组没有停在 CFUN=0。
    let (back, reg) = wait_for_rf(ctx, client, &tx).await;
    out.registered = reg;
    if toggle_airplane {
        out.radio_recovered = back;
        if !back && !failed {
            out.fail("确认射频状态", "回读 AT+CFUN? 不是 1，射频未恢复");
            failed = true;
        }
    } else if !back {
        // 未切飞行模式却读到 CFUN=0：说明模组此前就在飞行模式，锁频不会生效。
        out.fail("确认射频状态", "当前 AT+CFUN? 为 0，锁频无法生效");
        failed = true;
    }

    // 锁频回读核验：只在命令与射频都正常时做，避免误报失败。
    if !failed {
        for (cmd, expected) in steps.iter().filter_map(|s| expected_lock_type(&s.command).map(|t| (&s.command, t))) {
            let query = if cmd.starts_with("AT^LTEFREQLOCK") {
                "AT^LTEFREQLOCK?"
            } else {
                "AT^NRFREQLOCK?"
            };
            match client.run_in_transaction(ctx, &tx, query, crate::atclient::COMMAND_TIMEOUT).await {
                Ok(resp) => {
                    if query_lock_type(&resp.text()) != Some(expected) {
                        out.fail("回读锁频状态", format!("{query} 回读与期望类型 {expected} 不一致"));
                        failed = true;
                        break;
                    }
                }
                Err(e) => {
                    out.fail("回读锁频状态", compact_detail(&e));
                    failed = true;
                    break;
                }
            }
        }
    }

    // 只要下发过 CFUN=0（或发现射频停在 0），失败就必须补发 CFUN=1 并回读确认。
    if failed && !out.radio_recovered {
        restore_radio(ctx, client, &tx, &mut out).await;
    }

    out.success = !failed && (!toggle_airplane || out.radio_recovered);
    if out.success {
        out.steps_done.push("锁频状态核验通过".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
