// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 模组承载接口管理（Task 11 的接口域）。
//!
//! 对齐 init.d `resolve_ifaces` / `ensure_iface_created` / `ensure_modem_interface`：
//! 接口选择复用 [`crate::system::network`] 的纯逻辑，本模块只负责把结果落到
//! `network` UCI 配置，并通过 netifd ubus 对象拉起接口、查询地址。
//!
//! 所有函数都是同步阻塞实现（UCI 文件、ubus socket），必须在
//! `spawn_blocking` 内调用；异步路径只拿最终报告。

use std::time::Duration;

use crate::log_info;
use crate::log_warn;
use crate::system::firewall;
use crate::system::network::{self, ResolvedInterfaces};
#[cfg(target_os = "linux")]
use crate::system::ubus::UbusClient;
use crate::system::uci::Uci;

/// `mt5700d.config` 里与接口管理相关的开关。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfaceSettings {
	pub manage_interface: bool,
	pub iface_v4: String,
	pub iface_v6: String,
}

impl Default for IfaceSettings {
	fn default() -> Self {
		Self {
			manage_interface: true,
			iface_v4: "auto".to_string(),
			iface_v6: "auto".to_string(),
		}
	}
}

/// 从 UCI 读取接口开关；空值按 auto，`manage_interface` 只有明确 `0` 才关闭。
pub fn load_settings(uci: &mut Uci) -> Result<IfaceSettings, String> {
	let pkg = uci.show("mt5700d")?;
	let section = pkg
		.section("config")
		.ok_or_else(|| "mt5700d 配置缺少 config 段".to_string())?;
	let v4 = section
		.get_str("iface_v4")
		.filter(|v| !v.is_empty())
		.unwrap_or("auto")
		.to_string();
	let v6 = section
		.get_str("iface_v6")
		.filter(|v| !v.is_empty())
		.unwrap_or("auto")
		.to_string();
	let manage_interface = section.get_str("manage_interface") != Some("0");
	Ok(IfaceSettings {
		manage_interface,
		iface_v4: v4,
		iface_v6: v6,
	})
}

/// 按当前设置解析承载接口；模组网口尚未枚举时 `resolved=None`。
pub fn resolve(uci: &mut Uci, settings: &IfaceSettings) -> Result<ResolveReport, String> {
	let net_text = uci.show_text("network")?;
	let net = network::parse_uci_show(&net_text);
	let firewall_text = uci.show_text("firewall").unwrap_or_default();
	let firewall = network::parse_uci_show(&firewall_text);
	let usb = network::usb_netdev();
	let result = network::resolve_ifaces(
		&settings.iface_v4,
		&settings.iface_v6,
		&net_text,
		&net,
		&firewall,
		usb.as_deref(),
	);
	match result {
		Ok(resolved) => Ok(ResolveReport {
			resolved: Some(resolved),
			warnings: Vec::new(),
		}),
		Err(_) => Ok(ResolveReport {
			resolved: None,
			warnings: Vec::new(),
		}),
	}
}

/// 解析结果与告警，供调用方写日志。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveReport {
	pub resolved: Option<ResolvedInterfaces>,
	pub warnings: Vec<String>,
}

/// `ensure_iface_created` 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOutcome {
	/// 本次是否新建了接口段。
	pub created: bool,
	/// 已存在但补写的 device 值。
	pub filled_device: Option<String>,
	/// 创建/补写后的 proto（用于调用方校验）。
	pub proto: Option<String>,
}

/// 确保接口存在并按 proto 补齐最小可用字段。
///
/// `iface4` 是 IPv4 承载接口名，`device` 是已解析出的模组网口（可能为空）。
/// 已存在接口只在缺 `device` 时补齐，不改其它字段；新建时按 proto 写入脚本
/// 约定的全部默认值（V6 用 `@<iface4>` 跟随 V4，`reqaddress=try` 等）。
pub fn ensure_iface_created(
	uci: &mut Uci,
	iface: &str,
	proto: &str,
	iface4: &str,
	device: Option<&str>,
) -> Result<CreateOutcome, String> {
	let exists = section_exists(uci, &format!("network.{iface}"))?;
	if exists {
		let cur_dev = uci
			.get(&format!("network.{iface}.device"))?
			.and_then(|v| v.as_single().map(str::to_string))
			.filter(|v| !v.is_empty());
		if cur_dev.is_some() {
			return Ok(CreateOutcome {
				created: false,
				filled_device: None,
				proto: section_option(uci, "network", iface, "proto")?,
			});
		}
		if proto == "dhcpv6" {
			let value = format!("@{iface4}");
			uci.set(&format!("network.{iface}.device"), &value)?;
			uci.set(&format!("network.{iface}.ifname"), &value)?;
			uci.commit("network")?;
			return Ok(CreateOutcome {
				created: false,
				filled_device: Some(value),
				proto: section_option(uci, "network", iface, "proto")?,
			});
		}
		if let Some(device) = device.filter(|v| !v.is_empty()) {
			uci.set(&format!("network.{iface}.device"), device)?;
			uci.commit("network")?;
			return Ok(CreateOutcome {
				created: false,
				filled_device: Some(device.to_string()),
				proto: section_option(uci, "network", iface, "proto")?,
			});
		}
		return Ok(CreateOutcome {
			created: false,
			filled_device: None,
			proto: section_option(uci, "network", iface, "proto")?,
		});
	}

	uci.add_section(&format!("network.{iface}"), "interface")?;
	uci.set(&format!("network.{iface}.proto"), proto)?;
	if proto == "dhcpv6" {
		let reference = format!("@{iface4}");
		uci.set(&format!("network.{iface}.device"), &reference)?;
		uci.set(&format!("network.{iface}.ifname"), &reference)?;
		uci.set(&format!("network.{iface}.reqaddress"), "try")?;
		uci.set(&format!("network.{iface}.reqprefix"), "auto")?;
		uci.set(&format!("network.{iface}.extendprefix"), "1")?;
		uci.set(&format!("network.{iface}.defaultroute"), "1")?;
	} else if let Some(device) = device.filter(|v| !v.is_empty()) {
		uci.set(&format!("network.{iface}.device"), device)?;
	}
	uci.set(&format!("network.{iface}.auto"), "1")?;
	uci.commit("network")?;
	Ok(CreateOutcome {
		created: true,
		filled_device: None,
		proto: section_option(uci, "network", iface, "proto")?,
	})
}

/// 把接口的 `auto` 置 1；返回实际改动的接口名。一次 commit。
pub fn ensure_auto(uci: &mut Uci, ifaces: &[&str]) -> Result<Vec<String>, String> {
	let mut changed = Vec::new();
	for iface in ifaces {
		if iface.is_empty() {
			continue;
		}
		if !section_exists(uci, &format!("network.{iface}"))? {
			continue;
		}
		if section_option(uci, "network", iface, "auto")?.as_deref() != Some("1") {
			uci.set(&format!("network.{iface}.auto"), "1")?;
			changed.push(iface.to_string());
		}
	}
	if !changed.is_empty() {
		uci.commit("network")?;
	}
	Ok(changed)
}

/// netifd 操作抽象：生产用 ubus，测试可注入假实现。
pub trait IfaceOps {
	fn has_address(&mut self, iface: &str) -> Result<bool, String>;
	fn up(&mut self, iface: &str) -> Result<(), String>;
}

/// 生产实现，持有已连接的 ubus 客户端（ubus 仅 Linux 可用）。
#[cfg(target_os = "linux")]
pub struct UbusIfaceOps {
	client: UbusClient,
}

#[cfg(target_os = "linux")]
impl UbusIfaceOps {
	pub fn connect() -> Result<Self, String> {
		UbusClient::connect()
			.map(|client| Self { client })
			.map_err(|e| format!("连接 ubusd 失败: {e}"))
	}
}

#[cfg(target_os = "linux")]
impl IfaceOps for UbusIfaceOps {
	fn has_address(&mut self, iface: &str) -> Result<bool, String> {
		crate::system::route::netifd_interface_has_address(&mut self.client, iface)
			.map_err(|e| format!("查询 {iface} 状态失败: {e}"))
	}

	fn up(&mut self, iface: &str) -> Result<(), String> {
		if !network::valid_iface_name(iface) {
			return Err(format!("非法接口名: {iface}"));
		}
		self.client
			.call(&format!("network.interface.{iface}"), "up", None)
			.map(|_| ())
			.map_err(|e| format!("ifup {iface} 失败: {e}"))
	}
}

/// `ensure_modem_interface` 的重试预算（对齐脚本 18 次 × 10s）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
	pub times: usize,
	pub interval: Duration,
}

impl Default for RetryPolicy {
	fn default() -> Self {
		Self {
			times: 18,
			interval: Duration::from_secs(10),
		}
	}
}

/// 接口对齐报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnsureReport {
	/// 是否因 manage_interface=0 跳过。
	pub skipped_manage_off: bool,
	/// 是否因模组网口未枚举跳过。
	pub skipped_modem_not_ready: bool,
	pub iface4: String,
	pub iface6: String,
	pub created: Vec<String>,
	pub filled: Vec<String>,
	pub auto_changed: Vec<String>,
	pub proto_warnings: Vec<String>,
	/// IPv4 是否在预算内拿到地址。
	pub got_v4: bool,
	/// 尝试 ifup 的次数（含 v6 不计）。
	pub v4_attempts: usize,
	pub v6_has_address: Option<bool>,
	/// 区域登记结果；manage=0 或跳过时为 None。
	pub zone: Option<firewall::ZoneReport>,
}

impl EnsureReport {
	fn skipped(manage_off: bool, not_ready: bool) -> Self {
		Self {
			skipped_manage_off: manage_off,
			skipped_modem_not_ready: not_ready,
			..Self::default()
		}
	}
}

/// 启动期对齐模组接口：创建、auto=1、登记区域、按预算重试 ifup。
pub fn ensure_modem_interface<O: IfaceOps + ?Sized>(
	uci: &mut Uci,
	settings: &IfaceSettings,
	ops: &mut O,
	policy: RetryPolicy,
) -> Result<EnsureReport, String> {
	if !settings.manage_interface {
		log_info!("接口管理已关闭（manage_interface=0）：不创建、不修改模组接口与防火墙");
		return Ok(EnsureReport::skipped(true, false));
	}

	let report = resolve(uci, settings)?;
	for warning in &report.warnings {
		log_warn!("{warning}");
	}
	let Some(resolved) = report.resolved else {
		log_info!("模组网口尚未枚举，暂不创建承载接口（网口出现后由 hotplug / 拨号就绪回调处理）");
		return Ok(EnsureReport::skipped(false, true));
	};

	let iface4 = resolved.v4;
	let iface6 = resolved.v6;
	log_info!("承载接口：IPv4={iface4} IPv6={}", if iface6.is_empty() { "（不处理）" } else { &iface6 });

	let device = modem_device_name(uci, &iface4)?;
	let mut created = Vec::new();
	let mut filled = Vec::new();

	let v4 = ensure_iface_created(uci, &iface4, "dhcp", &iface4, device.as_deref())?;
	if v4.created {
		log_info!("机型未预置 {iface4} 接口，已自动创建（proto=dhcp）");
		created.push(iface4.clone());
	}
	if let Some(value) = v4.filled_device {
		log_info!("{iface4} 已补上 device={value}");
		filled.push(iface4.clone());
	}

	if !iface6.is_empty() {
		let v6 = ensure_iface_created(uci, &iface6, "dhcpv6", &iface4, device.as_deref())?;
		if v6.created {
			log_info!("机型未预置 {iface6} 接口，已自动创建（proto=dhcpv6）");
			created.push(iface6.clone());
		}
		if let Some(value) = v6.filled_device {
			log_info!("{iface6} 已补上 device={value}");
			filled.push(iface6.clone());
		}
	}

	let auto_changed = ensure_auto(uci, &[iface4.as_str(), iface6.as_str()])?;
	if !auto_changed.is_empty() {
		log_info!("已设置 {} 为开机自启（auto=1）", auto_changed.join("/"));
	}

	let mut proto_warnings = Vec::new();
	for iface in [iface4.as_str(), iface6.as_str()] {
		if iface.is_empty() || !section_exists(uci, &format!("network.{iface}"))? {
			continue;
		}
		if let Some(proto) = section_option(uci, "network", iface, "proto")? {
			if !matches!(proto.as_str(), "dhcp" | "dhcpv6" | "static" | "none") {
				let warning = format!("{iface} 的 proto={proto} 非 dhcp 系，自动拨号后可能取不到地址");
				log_warn!("警告：{warning}");
				proto_warnings.push(warning);
			}
		}
	}

	let zone = if section_exists(uci, &format!("network.{iface4}"))? {
		Some(firewall::ensure_uplink_zone(uci, &iface4, &iface6)?)
	} else {
		log_warn!("警告：{iface4} 创建失败（uci 未生效），跳过拉起");
		None
	};

	let mut got_v4 = false;
	let mut v4_attempts = 0;
	if zone.is_some() {
		for attempt in 1..=policy.times.max(1) {
			match ops.has_address(&iface4) {
				Ok(true) => {
					log_info!("{iface4} 已取到地址（第 {attempt} 次检查）");
					got_v4 = true;
					break;
				}
				Ok(false) => {}
				Err(err) => log_warn!("查询 {iface4} 地址失败（按未取到处理）：{err}"),
			}
			v4_attempts += 1;
			if let Err(err) = ops.up(&iface4) {
				log_warn!("{err}");
			}
			if !iface6.is_empty() && section_exists(uci, &format!("network.{iface6}"))? {
				if let Err(err) = ops.up(&iface6) {
					log_warn!("{err}");
				}
			}
			if attempt < policy.times.max(1) {
				std::thread::sleep(policy.interval);
			}
		}
		if !got_v4 {
			log_warn!(
				"警告：{iface4} 在 {}s 内未取到地址。请检查「模组是否已驻网」；hotplug 与后端周期对账会继续处理",
				policy.interval.as_secs().saturating_mul(policy.times as u64)
			);
		}
	}

	let v6_has_address = if !iface6.is_empty() && section_exists(uci, &format!("network.{iface6}"))? {
		match ops.has_address(&iface6) {
			Ok(true) => {
				log_info!("{iface6} 已获取 IPv6 地址");
				Some(true)
			}
			Ok(false) => {
				log_info!("{iface6} 暂未获取 IPv6 地址（按实际网络状况获取，不影响 IPv4 使用）");
				Some(false)
			}
			Err(err) => {
				log_warn!("查询 {iface6} 地址失败：{err}");
				None
			}
		}
	} else {
		None
	};

	Ok(EnsureReport {
		skipped_manage_off: false,
		skipped_modem_not_ready: false,
		iface4,
		iface6,
		created,
		filled,
		auto_changed,
		proto_warnings,
		got_v4,
		v4_attempts,
		v6_has_address,
		zone,
	})
}

/// 只保证接口存在并置 auto=1，不做 ifup（安装/升级路径）。
pub fn ensure_interfaces_only(uci: &mut Uci, settings: &IfaceSettings) -> Result<EnsureReport, String> {
	if !settings.manage_interface {
		log_info!("接口管理已关闭（manage_interface=0），跳过创建模组接口");
		return Ok(EnsureReport::skipped(true, false));
	}
	let report = resolve(uci, settings)?;
	let Some(resolved) = report.resolved else {
		log_info!("模组网口尚未枚举，暂不创建承载接口");
		return Ok(EnsureReport::skipped(false, true));
	};
	let iface4 = resolved.v4;
	let iface6 = resolved.v6;
	let device = modem_device_name(uci, &iface4)?;
	let mut created = Vec::new();
	let mut filled = Vec::new();
	let v4 = ensure_iface_created(uci, &iface4, "dhcp", &iface4, device.as_deref())?;
	if v4.created {
		created.push(iface4.clone());
	}
	if v4.filled_device.is_some() {
		filled.push(iface4.clone());
	}
	if !iface6.is_empty() {
		let v6 = ensure_iface_created(uci, &iface6, "dhcpv6", &iface4, device.as_deref())?;
		if v6.created {
			created.push(iface6.clone());
		}
		if v6.filled_device.is_some() {
			filled.push(iface6.clone());
		}
	}
	let auto_changed = ensure_auto(uci, &[iface4.as_str(), iface6.as_str()])?;
	let zone = firewall::ensure_uplink_zone(uci, &iface4, &iface6)?;
	Ok(EnsureReport {
		skipped_manage_off: false,
		skipped_modem_not_ready: false,
		iface4,
		iface6,
		created,
		filled,
		auto_changed,
		proto_warnings: Vec::new(),
		got_v4: false,
		v4_attempts: 0,
		v6_has_address: None,
		zone: Some(zone),
	})
}

pub(crate) fn modem_device_name(uci: &mut Uci, iface4: &str) -> Result<Option<String>, String> {
	let direct = section_option(uci, "network", iface4, "device")?
		.or(section_option(uci, "network", iface4, "ifname")?);
	if let Some(device) = direct.filter(|v| !v.is_empty()) {
		if let Some(reference) = device.strip_prefix('@') {
			let target = section_option(uci, "network", reference, "device")?
				.or(section_option(uci, "network", reference, "ifname")?);
			if let Some(target) = target.filter(|v| !v.is_empty()) {
				return Ok(Some(target));
			}
		} else {
			return Ok(Some(device));
		}
	}
	Ok(network::usb_netdev())
}

fn section_exists(uci: &mut Uci, key: &str) -> Result<bool, String> {
	uci.get(key).map(|value| value.is_some())
}

fn section_option(uci: &mut Uci, pkg: &str, section: &str, option: &str) -> Result<Option<String>, String> {
	uci.get(&format!("{pkg}.{section}.{option}"))
		.map(|value| value.and_then(|v| v.as_single().map(str::to_string)))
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
\toption iface_v4 'auto'
\toption iface_v6 'auto'
";

	struct FakeOps {
		addresses: Vec<Vec<bool>>,
		ups: Vec<String>,
		calls: usize,
	}

	impl FakeOps {
		fn new(addresses: Vec<Vec<bool>>) -> Self {
			Self {
				addresses,
				ups: Vec::new(),
				calls: 0,
			}
		}
	}

	impl IfaceOps for FakeOps {
		fn has_address(&mut self, _iface: &str) -> Result<bool, String> {
			let idx = self.calls.min(self.addresses.len().saturating_sub(1));
			let state = self.addresses.get(idx).and_then(|v| v.first()).copied().unwrap_or(false);
			self.calls += 1;
			Ok(state)
		}
		fn up(&mut self, iface: &str) -> Result<(), String> {
			self.ups.push(iface.to_string());
			Ok(())
		}
	}

	#[test]
	fn load_settings_defaults_and_off_switch() {
		let (_tmp, dir) = confdir(&[("mt5700d", CONFIG)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(load_settings(&mut uci).unwrap(), IfaceSettings::default());

		std::fs::write(dir.join("mt5700d"), "config mt5700d 'config'\n\toption manage_interface '0'\n").unwrap();
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		assert!(!settings.manage_interface);
		assert_eq!(settings.iface_v4, "auto");
	}

	#[test]
	fn creates_v4_and_v6_with_script_fields() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", "config interface 'lan'\n\toption device 'br-lan'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let v4 = ensure_iface_created(&mut uci, "MT5700M", "dhcp", "MT5700M", Some("eth2")).unwrap();
		assert!(v4.created);
		assert_eq!(v4.proto.as_deref(), Some("dhcp"));
		let v6 = ensure_iface_created(&mut uci, "MT5700Mv6", "dhcpv6", "MT5700M", Some("eth2")).unwrap();
		assert!(v6.created);

		let show = uci.show_text("network").unwrap();
		assert!(show.contains("network.MT5700M.proto='dhcp'"), "{show}");
		assert!(show.contains("network.MT5700M.device='eth2'"), "{show}");
		assert!(show.contains("network.MT5700M.auto='1'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.device='@MT5700M'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.ifname='@MT5700M'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.reqaddress='try'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.reqprefix='auto'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.extendprefix='1'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.defaultroute='1'"), "{show}");
		assert!(show.contains("network.MT5700Mv6.auto='1'"), "{show}");
	}

	#[test]
	fn existing_iface_only_fills_missing_device() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n",
			),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let v4 = ensure_iface_created(&mut uci, "MT5700M", "dhcp", "MT5700M", Some("eth2")).unwrap();
		assert!(!v4.created);
		assert_eq!(v4.filled_device.as_deref(), Some("eth2"));
		let v6 = ensure_iface_created(&mut uci, "MT5700Mv6", "dhcpv6", "MT5700M", Some("eth2")).unwrap();
		assert_eq!(v6.filled_device.as_deref(), Some("@MT5700M"));

		// 第二次调用不再改动任何字段。
		let before = std::fs::read_to_string(dir.join("network")).unwrap();
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let again = ensure_iface_created(&mut uci, "MT5700M", "dhcp", "MT5700M", Some("eth2")).unwrap();
		assert!(!again.created);
		assert_eq!(again.filled_device, None);
		assert_eq!(std::fs::read_to_string(dir.join("network")).unwrap(), before);
	}

	#[test]
	fn ensure_auto_commits_once() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", "config interface 'a'\n\toption proto 'dhcp'\n\nconfig interface 'b'\n\toption proto 'dhcpv6'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let changed = ensure_auto(&mut uci, &["a", "b", "missing"]).unwrap();
		assert_eq!(changed, vec!["a".to_string(), "b".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("option auto '1'"), "{text}");
	}

	#[test]
	fn retries_until_v4_address_and_calls_up_for_both() {
		let (_tmp, dir) = confdir(&[
			("mt5700d", CONFIG),
			("network", "config interface 'MT5700M'\n\toption proto 'dhcp'\n\toption device 'eth2'\n"),
			("firewall", ""),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = IfaceSettings {
			iface_v4: "MT5700M".to_string(),
			iface_v6: "none".to_string(),
			..IfaceSettings::default()
		};
		let mut ops = FakeOps::new(vec![vec![false], vec![false], vec![true]]);
		let report = ensure_modem_interface(
			&mut uci,
			&settings,
			&mut ops,
			RetryPolicy { times: 3, interval: Duration::ZERO },
		)
		.unwrap();
		assert!(!report.skipped_modem_not_ready);
		assert!(report.got_v4);
		assert_eq!(report.v4_attempts, 2);
		assert_eq!(ops.ups, vec!["MT5700M".to_string(), "MT5700M".to_string()]);
	}

	#[test]
	fn missing_device_waits_without_creating_interface() {
		let (_tmp, dir) = confdir(&[("mt5700d", CONFIG), ("network", "")]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = IfaceSettings::default();
		let mut ops = FakeOps::new(vec![vec![true]]);
		let report = ensure_modem_interface(
			&mut uci,
			&settings,
			&mut ops,
			RetryPolicy { times: 1, interval: Duration::ZERO },
		)
		.unwrap();
		assert!(report.skipped_modem_not_ready);
		assert!(report.created.is_empty());
	}

	#[test]
	fn manage_off_skips_everything() {
		let settings = IfaceSettings {
			manage_interface: false,
			..IfaceSettings::default()
		};
		let (_tmp, dir) = confdir(&[("mt5700d", CONFIG), ("network", "")]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let mut ops = FakeOps::new(vec![vec![false]]);
		let report = ensure_modem_interface(
			&mut uci,
			&settings,
			&mut ops,
			RetryPolicy { times: 1, interval: Duration::ZERO },
		)
		.unwrap();
		assert!(report.skipped_manage_off);
		assert!(ops.ups.is_empty());
	}
}
