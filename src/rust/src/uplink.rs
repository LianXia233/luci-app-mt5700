// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 拨号就绪 / 断开编排与 uplink 互斥锁（Task 11 的拨号协同域）。
//!
//! 对齐 init.d `on_uplink` / `on_uplink_locked` / `on_downlink` /
//! `ensure_interfaces` 与 `acquire_uplink_lock`：
//! - uplink 用目录的原子创建做互斥，持锁者崩溃留下的陈锁（120s）可抢占；
//! - manage_interface=0 时只 `ifup` 已存在的选定接口，不改任何配置；
//! - 正常路径建接口 → 下发 DNS → 登记防火墙区域 → 仅对没地址的接口 ifup；
//!   区域有改动时由调用方 reload fw4。
//!
//! 核心函数全部同步，必须在 `spawn_blocking` 内执行；测试用假 `IfaceOps`。

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::dns::{self, DnsSettings};
use crate::log_info;
use crate::log_warn;
use crate::modemif::{self, IfaceOps, IfaceSettings};
use crate::system::uci::Uci;

pub const UPLINK_LOCK_DIR: &str = "/tmp/mt5700-uplink.lock";
pub const UPLINK_LOCK_STALE: Duration = Duration::from_secs(120);

/// 目录锁：`Drop` 时递归删除锁目录。
pub struct UplinkLock {
	path: PathBuf,
}

impl UplinkLock {
	/// 尝试取锁；已有会话持锁且未超时返回 `Ok(None)`。
	pub fn acquire(path: impl AsRef<Path>, stale: Duration) -> Result<Option<Self>, String> {
		let path = path.as_ref().to_path_buf();
		if std::fs::create_dir(&path).is_ok() {
			write_timestamp(&path)?;
			return Ok(Some(Self { path }));
		}

		let now = unix_secs();
		let old = std::fs::read_to_string(path.join("ts"))
			.ok()
			.and_then(|raw| raw.trim().parse::<u64>().ok())
			.unwrap_or(0);
		if now.saturating_sub(old) < stale.as_secs() {
			return Ok(None);
		}
		// 陈锁：持锁进程被杀 / 掉电会留下目录，超过阈值直接抢占。
		let _ = std::fs::remove_dir_all(&path);
		std::fs::create_dir(&path).map_err(|e| format!("重建 uplink 锁失败: {e}"))?;
		write_timestamp(&path)?;
		Ok(Some(Self { path }))
	}

	/// 生产默认路径与 120s 阈值。
	pub fn acquire_default() -> Result<Option<Self>, String> {
		Self::acquire(UPLINK_LOCK_DIR, UPLINK_LOCK_STALE)
	}

}

impl Drop for UplinkLock {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.path);
	}
}

fn unix_secs() -> u64 {
	// 锁的陈旧判断属于系统时间语义，统一走 nettime，避免本地时钟漂移。
	crate::nettime::now_ts().max(0) as u64
}

fn write_timestamp(path: &Path) -> Result<(), String> {
	std::fs::write(path.join("ts"), unix_secs().to_string())
		.map_err(|e| format!("写 uplink 锁时间戳失败: {e}"))
}

/// `on_uplink` 的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UplinkReport {
	pub manage_off: bool,
	pub modem_not_ready: bool,
	pub created: Vec<String>,
	pub dns_v4_changed: Vec<String>,
	pub dns_v6_changed: Vec<String>,
	pub dns_v6_cleared: Vec<String>,
	pub dns_unknown_ipv6: bool,
	pub zone_changed: bool,
	/// 实际调用 ifup 的接口。
	pub ifup: Vec<String>,
}

/// 拨号就绪：建接口、下发 DNS、登记区域、拉起没地址的接口。
///
/// `has6` 为本次是否确认拿到 IPv6；`None` 表示无法判定，IPv6 DNS 保持现状。
pub fn on_uplink<O: IfaceOps + ?Sized>(
	uci: &mut Uci,
	iface_settings: &IfaceSettings,
	dns_settings: &DnsSettings,
	has6: Option<bool>,
	ops: &mut O,
) -> Result<UplinkReport, String> {
	let report = modemif::resolve(uci, iface_settings)?;
	let Some(resolved) = report.resolved else {
		log_info!("on_uplink: 模组网口尚未枚举，跳过本次");
		return Ok(UplinkReport {
			modem_not_ready: true,
			..UplinkReport::default()
		});
	};
	let iface4 = resolved.v4.clone();
	let iface6 = resolved.v6.clone();
	let mut out = UplinkReport::default();

	if !iface_settings.manage_interface {
		for iface in [&iface4, &iface6] {
			if iface.is_empty() || !exists(uci, &format!("network.{iface}"))? {
				continue;
			}
			if !has_address(ops, iface) {
				ops.up(iface)?;
				out.ifup.push(iface.clone());
			}
		}
		out.manage_off = true;
		return Ok(out);
	}

	let device = modemif::modem_device_name(uci, &iface4)?;
	let v4 = modemif::ensure_iface_created(uci, &iface4, "dhcp", &iface4, device.as_deref())?;
	if v4.created {
		out.created.push(iface4.clone());
	}
	if !iface6.is_empty() {
		let v6 = modemif::ensure_iface_created(uci, &iface6, "dhcpv6", &iface4, device.as_deref())?;
		if v6.created {
			out.created.push(iface6.clone());
		}
	}

	let dns_report = dns::apply_default_dns(uci, dns_settings, &resolved, has6)?;
	out.dns_v4_changed = dns_report.v4_changed;
	out.dns_v6_changed = dns_report.v6_changed;
	out.dns_v6_cleared = dns_report.v6_cleared;
	out.dns_unknown_ipv6 = dns_report.unknown_ipv6;
	for iface in &out.dns_v4_changed {
		log_info!("已向 {iface} 下发默认 DNS");
	}
	if out.dns_unknown_ipv6 {
		log_info!("AT 通道暂不可用，无法判定是否获取 IPv6：保留 IPv6 接口现有 DNS 配置");
	}

	let zone = crate::system::firewall::ensure_uplink_zone(uci, &iface4, &iface6)?;
	out.zone_changed = zone.changed;

	// DNS 改动过的接口若已在稳态（有地址），重启一次让 netifd 重写 resolv.conf。
	let mut restart = Vec::new();
	for iface in out
		.dns_v4_changed
		.iter()
		.chain(out.dns_v6_changed.iter())
		.chain(out.dns_v6_cleared.iter())
	{
		if !restart.contains(iface) {
			restart.push(iface.clone());
		}
	}
	for iface in &restart {
		if has_address(ops, iface) {
			ops.up(iface)?;
			record_ifup(&mut out, iface);
		}
	}
	for iface in [&iface4, &iface6] {
		if iface.is_empty() || !exists(uci, &format!("network.{iface}"))? {
			continue;
		}
		if has_address(ops, iface) {
			continue;
		}
		ops.up(iface)?;
		record_ifup(&mut out, iface);
	}
	Ok(out)
}

fn record_ifup(report: &mut UplinkReport, iface: &str) {
	if !report.ifup.iter().any(|i| i == iface) {
		report.ifup.push(iface.to_string());
	}
}

/// 链路断开：只撤 IPv6 DNS（IPv4 是兜底，不动）。
pub fn on_downlink(uci: &mut Uci, iface_settings: &IfaceSettings) -> Result<Vec<String>, String> {
	if !iface_settings.manage_interface {
		return Ok(Vec::new());
	}
	let report = modemif::resolve(uci, iface_settings)?;
	let Some(resolved) = report.resolved else {
		return Ok(Vec::new());
	};
	if resolved.v6.is_empty() {
		return Ok(Vec::new());
	}
	let cleared = if dns::iface_clear_v6_dns(uci, &resolved.v6)? {
		log_info!(
			"链路断开，已撤掉 {} 的 IPv6 DNS（IPv4 DNS 保留，等下次拨号按实际情况重新下发）",
			resolved.v6
		);
		vec![resolved.v6]
	} else {
		Vec::new()
	};
	Ok(cleared)
}

fn exists(uci: &mut Uci, key: &str) -> Result<bool, String> {
	uci.get(key).map(|value| value.is_some())
}

fn has_address<O: IfaceOps + ?Sized>(ops: &mut O, iface: &str) -> bool {
	match ops.has_address(iface) {
		Ok(value) => value,
		Err(err) => {
			log_warn!("查询 {iface} 地址失败（按未取到处理）：{err}");
			false
		}
	}
}

/// 供调用方在区域有改动时触发 fw4 reload（fw4 经 ubus，仅 Linux 可用）。
#[cfg(target_os = "linux")]
pub fn reload_if_changed(report: &UplinkReport) -> Result<(), String> {
	if report.zone_changed {
		crate::system::firewall::reload_via_ubus()
	} else {
		Ok(())
	}
}

#[cfg(not(target_os = "linux"))]
pub fn reload_if_changed(_report: &UplinkReport) -> Result<(), String> {
	Err("防火墙 reload 依赖 ubus，仅 Linux 可用".to_string())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;
	use std::path::PathBuf;

	fn confdir(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
		let tmp = TempDir::new().unwrap();
		let dir = tmp.join("config");
		std::fs::create_dir_all(&dir).unwrap();
		for (name, body) in files {
			std::fs::write(dir.join(name), body).unwrap();
		}
		(tmp, dir)
	}

	const CONFIG: &str = "\
config mt5700d 'config'
\toption manage_interface '1'
\toption iface_v4 'MT5700M'
\toption iface_v6 'MT5700Mv6'
\toption dns_enable '1'
\toption dns_exclusive '1'
";

	struct FakeOps {
		address: Vec<bool>,
		index: usize,
		ups: Vec<String>,
	}

	impl FakeOps {
		fn new(address: Vec<bool>) -> Self {
			Self {
				address,
				index: 0,
				ups: Vec::new(),
			}
		}
	}

	impl IfaceOps for FakeOps {
		fn has_address(&mut self, _iface: &str) -> Result<bool, String> {
			let value = self.address.get(self.index).copied().unwrap_or(false);
			self.index += 1;
			Ok(value)
		}
		fn up(&mut self, iface: &str) -> Result<(), String> {
			self.ups.push(iface.to_string());
			Ok(())
		}
	}

	fn network_with_both() -> &'static str {
		"config interface 'MT5700M'\n\toption proto 'dhcp'\n\toption device 'eth2'\n\tlist dns '119.29.29.29'\n\tlist dns '223.5.5.5'\n\toption peerdns '0'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n\toption device '@MT5700M'\n\tlist dns '2402:4e00::'\n\tlist dns '2400:3200::1'\n\toption peerdns '0'\n"
	}

	#[test]
	fn lock_is_exclusive_and_released_on_drop() {
		let tmp = TempDir::new().unwrap();
		let path = tmp.join("lock");
		let first = UplinkLock::acquire(&path, UPLINK_LOCK_STALE).unwrap().expect("first");
		assert!(path.join("ts").exists());
		assert!(
			UplinkLock::acquire(&path, UPLINK_LOCK_STALE).unwrap().is_none(),
			"持锁期间第二次必须失败"
		);
		drop(first);
		assert!(!path.exists(), "Drop 必须删除锁目录");
		assert!(UplinkLock::acquire(&path, UPLINK_LOCK_STALE).unwrap().is_some());
	}

	#[test]
	fn stale_lock_is_taken_over() {
		let tmp = TempDir::new().unwrap();
		let path = tmp.join("lock");
		std::fs::create_dir_all(&path).unwrap();
		std::fs::write(path.join("ts"), "0").unwrap();
		let lock = UplinkLock::acquire(&path, UPLINK_LOCK_STALE)
			.unwrap()
			.expect("stale lock takeover");
		assert!(path.join("ts").exists());
		drop(lock);
	}

	#[test]
	fn fresh_lock_with_garbage_timestamp_is_treated_as_stale() {
		let tmp = TempDir::new().unwrap();
		let path = tmp.join("lock");
		std::fs::create_dir_all(&path).unwrap();
		std::fs::write(path.join("ts"), "not-a-number").unwrap();
		assert!(UplinkLock::acquire(&path, UPLINK_LOCK_STALE).unwrap().is_some());
	}

	#[test]
	fn on_uplink_creates_dns_and_ups_missing_interfaces() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", "config interface 'lan'\n\toption device 'br-lan'\n"),
			("firewall", ""),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let dns = dns::load_settings(&mut uci).unwrap();
		let mut ops = FakeOps::new(vec![false, false]);
		let report = on_uplink(&mut uci, &iface, &dns, Some(true), &mut ops).unwrap();
		assert_eq!(report.created, vec!["MT5700M".to_string(), "MT5700Mv6".to_string()]);
		assert!(report.zone_changed);
		assert_eq!(report.ifup, vec!["MT5700M".to_string(), "MT5700Mv6".to_string()]);
		assert_eq!(report.dns_v4_changed, vec!["MT5700M".to_string()]);
		assert_eq!(report.dns_v6_changed, vec!["MT5700Mv6".to_string()]);

		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'"), "{text}");
		assert!(text.contains("list dns '2402:4e00::'"), "{text}");
		let firewall = std::fs::read_to_string(dir.join("firewall")).unwrap();
		assert!(firewall.contains("option name 'wan'"), "{firewall}");
	}

	#[test]
	fn on_uplink_manage_off_only_ups_existing_without_address() {
		let (_tmp, dir) = confdir(&[
			(
				"mt5700d",
				"config mt5700d 'config'\n\toption manage_interface '0'\n\toption iface_v4 'MT5700M'\n\toption iface_v6 'none'\n",
			),
			("network", "config interface 'MT5700M'\n\toption proto 'dhcp'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let dns = dns::load_settings(&mut uci).unwrap();
		let mut ops = FakeOps::new(vec![false, true]);
		let report = on_uplink(&mut uci, &iface, &dns, None, &mut ops).unwrap();
		assert!(report.manage_off);
		assert_eq!(report.ifup, vec!["MT5700M".to_string()]);
		assert!(!report.zone_changed);
		assert_eq!(std::fs::read_to_string(dir.join("network")).unwrap(), "config interface 'MT5700M'\n\toption proto 'dhcp'\n");
	}

	#[test]
	fn on_uplink_with_address_does_not_ifup() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", network_with_both()),
			("firewall", "config zone 'wan'\n\toption name 'wan'\n\toption masq '1'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let dns = dns::load_settings(&mut uci).unwrap();
		// DNS 已有目标值，无需重启。
		let mut ops = FakeOps::new(vec![true, true]);
		let report = on_uplink(&mut uci, &iface, &dns, Some(true), &mut ops).unwrap();
		assert!(report.ifup.is_empty());
		assert!(!report.zone_changed);
	}

	#[test]
	fn on_downlink_clears_only_v6_dns() {
		let (_tmp, dir) = confdir(&[
			(
				"mt5700d",
				CONFIG,
			),
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\tlist dns '119.29.29.29'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n\tlist dns '2402:4e00::'\n",
			),
			("firewall", "config zone 'wan'\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let cleared = on_downlink(&mut uci, &iface).unwrap();
		assert_eq!(cleared, vec!["MT5700Mv6".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'"), "IPv4 DNS 不得清: {text}");
		assert!(!text.contains("2402:4e00::"), "{text}");
	}

	#[test]
	fn on_downlink_on_mixed_interface_keeps_v4_dns_and_peerdns() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcp'\n\toption peerdns '0'\n\
\tlist dns '119.29.29.29'\n\tlist dns '223.5.5.5'\n\tlist dns '2402:4e00::'\n",
			),
			("firewall", "config zone 'wan'\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let cleared = on_downlink(&mut uci, &iface).unwrap();
		assert_eq!(cleared, vec!["MT5700Mv6".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'"), "混合接口上的 IPv4 DNS 不得被误清: {text}");
		assert!(text.contains("list dns '223.5.5.5'"), "{text}");
		assert!(!text.contains("2402:4e00"), "IPv6 DNS 应撤掉: {text}");
		assert!(text.contains("option peerdns '0'"), "peerdns 不应被恢复成默认 1: {text}");
	}

	#[test]
	fn ensure_interfaces_only_creates_without_ifup() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", "config interface 'lan'\n\toption device 'br-lan'\n"),
			("firewall", ""),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let iface = modemif::load_settings(&mut uci).unwrap();
		let report = modemif::ensure_interfaces_only(&mut uci, &iface).unwrap();
		assert_eq!(report.created.len(), 2);
		assert_eq!(report.v4_attempts, 0);
		assert!(!report.got_v4);
	}
}
