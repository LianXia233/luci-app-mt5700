// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! init.d 业务动作的 Rust 入口（Task 11 的编排层）。
//!
//! 薄壳通过 `mt5700d --post-start` / `--ensure-interfaces` / `--on-uplink` /
//! `--on-downlink` / `--sync-serial-by-id` / `--stop-cleanup` 调本模块，
//! 所有 UCI、sysfs、ubus 操作都在同步阻塞函数里完成，由 `main` 用
//! `spawn_blocking` 承接。
//!
//! 与 Shell 的对应关系：
//! - `mt5700d_post_start` → [`post_start`]
//! - `ensure_interfaces` → [`ensure_interfaces`]
//! - `on_uplink` → [`on_uplink`]（含 120s 目录锁）
//! - `on_downlink` → [`on_downlink`]
//! - `sync_serial_by_id` → [`sync_serial`]
//! - `stop_service` 的规则/DNS 清理 → [`stop_cleanup`]

use std::path::Path;
use std::time::Duration;

use crate::dns;
use crate::log_info;
use crate::log_warn;
use crate::modemif::{self, IfaceOps, RetryPolicy};
#[cfg(target_os = "linux")]
use crate::modemif::UbusIfaceOps;
use crate::system::firewall;
#[cfg(test)]
use crate::system::network;
#[cfg(target_os = "linux")]
use crate::system::process;
use crate::system::serial;
#[cfg(target_os = "linux")]
use crate::system::ubus::UbusClient;
use crate::system::uci::Uci;
#[cfg(target_os = "linux")]
use crate::system::usbserial;
use crate::uplink::{self, UplinkLock};

/// ubus 不可用时的占位 netifd 操作：只报告失败，不拉起接口。
struct NullOps;

impl IfaceOps for NullOps {
	fn has_address(&mut self, iface: &str) -> Result<bool, String> {
		Err(format!("ubus 不可用，无法查询 {iface} 地址"))
	}

	fn up(&mut self, iface: &str) -> Result<(), String> {
		Err(format!("ubus 不可用，无法拉起 {iface}"))
	}
}

#[cfg(target_os = "linux")]
fn connect_ops() -> Box<dyn IfaceOps> {
	match UbusIfaceOps::connect() {
		Ok(ops) => Box::new(ops),
		Err(err) => {
			log_warn!("{err}；接口拉起与地址查询将跳过");
			Box::new(NullOps)
		}
	}
}

#[cfg(not(target_os = "linux"))]
fn connect_ops() -> Box<dyn IfaceOps> {
	Box::new(NullOps)
}

/// 调用 fw4 reload；非 Linux 无 ubus，返回明确错误（不静默假装成功）。
#[cfg(target_os = "linux")]
fn reload_firewall() -> Result<(), String> {
	firewall::reload_via_ubus()
}

#[cfg(not(target_os = "linux"))]
fn reload_firewall() -> Result<(), String> {
	Err("防火墙 reload 依赖 ubus，仅 Linux 可用".to_string())
}

/// 串口模式启动时按需绑定 MT5700 USB 串口（仅 Linux 有 sysfs/usbserial 驱动）。
#[cfg(target_os = "linux")]
fn bind_serial_if_needed(conn_type: &str) {
	if conn_type == "SERIAL" && !usbserial::tty_present(Path::new("/")) {
		match usbserial::bind_modem_serial() {
			Ok(report) => log_info!(
				"串口驱动绑定完成：driver={}，设备 {}",
				report.bound_driver.as_deref().unwrap_or("-"),
				report
					.devices
					.iter()
					.map(|(v, p)| format!("{v}:{p}"))
					.collect::<Vec<_>>()
					.join(",")
			),
			Err(err) => log_warn!("串口驱动绑定失败（继续使用已有节点）：{err}"),
		}
	}
}

#[cfg(not(target_os = "linux"))]
fn bind_serial_if_needed(_conn_type: &str) {}

/// 启动后台初始化，对齐 `mt5700d_post_start`。
pub fn post_start() -> Result<(), String> {
	let mut uci = Uci::new()?;
	let conn_type = uci
		.get("mt5700d.config.connection_type")?
		.and_then(|v| v.as_single().map(str::to_string))
		.unwrap_or_else(|| "SERIAL".to_string());

	bind_serial_if_needed(&conn_type);

	match serial::sync_by_id() {
		Ok(report) => log_info!(
			"/dev/serial/by-id 已同步：{} 个链接（删除 {}，告警 {}）",
			report.links.len(),
			report.removed,
			report.warnings.len()
		),
		Err(err) => log_warn!("维护 /dev/serial/by-id 失败：{err}"),
	}

	let settings = modemif::load_settings(&mut uci)?;
	let mut ops = connect_ops();
	let report = modemif::ensure_modem_interface(
		&mut uci,
		&settings,
		ops.as_mut(),
		RetryPolicy::default(),
	)?;
	if let Some(zone) = &report.zone {
		log_info!(
			"防火墙上行区域：{}（新建={}，本次登记={}）",
			zone.zone_name,
			zone.created,
			zone.added_ifaces.join("/")
		);
	}

	// 规则即使在模组未就绪时也要建：默认拒绝 WAN 访问管理口是安全兜底。
	let options = firewall::load_rule_options(&mut uci)?;
	let rules = firewall::apply_rules(&mut uci, &options)?;
	log_info!(
		"防火墙规则已应用：清理 {} 条，新增 {}",
		rules.removed,
		rules.added.join("/")
	);
	if let Err(err) = reload_firewall() {
		log_warn!("防火墙规则已落盘，但 reload 失败：{err}");
	}
	Ok(())
}

/// 安装/升级路径，对齐 `ensure_interfaces`：只建接口，不 ifup。
pub fn ensure_interfaces() -> Result<(), String> {
	let mut uci = Uci::new()?;
	let settings = modemif::load_settings(&mut uci)?;
	let report = modemif::ensure_interfaces_only(&mut uci, &settings)?;
	if report.zone.as_ref().is_some_and(|zone| zone.changed) {
		reload_firewall().map_err(|e| format!("接口已登记但防火墙 reload 失败: {e}"))?;
	}
	Ok(())
}

/// 拨号就绪，对齐 `on_uplink [1|0]`；持锁执行，已有会话则跳过。
pub fn on_uplink(flag: Option<&str>) -> Result<(), String> {
	let has6 = match flag {
		Some("1") => Some(true),
		Some("0") => Some(false),
		_ => query_has6(),
	};
	on_uplink_known(has6)
}

/// 调用方已自行判定 IPv6 时使用，避免后端再经 ubus 绕一圈查 AT。
pub fn on_uplink_known(has6: Option<bool>) -> Result<(), String> {
	let _lock = match UplinkLock::acquire_default()? {
		Some(lock) => lock,
		None => {
			log_info!("on_uplink: 已有一次在执行，跳过本次并发调用");
			return Ok(());
		}
	};

	let mut uci = Uci::new()?;
	let iface_settings = modemif::load_settings(&mut uci)?;
	let dns_settings = dns::load_settings(&mut uci)?;
	let mut ops = connect_ops();
	let report = uplink::on_uplink(
		&mut uci,
		&iface_settings,
		&dns_settings,
		has6,
		ops.as_mut(),
	)?;
	uplink::reload_if_changed(&report)?;
	Ok(())
}

/// USB hotplug：只负责「等枚举稳定后补一次拨号编排」，过滤在 Rust 做。
///
/// 必须同时过滤 `ACTION`：旧 Shell 胶水只处理 `add`，Rust 化时漏掉会让
/// `remove` / `bind` / `unbind` 事件也白等 10 秒并触发一次无意义的 on_uplink。
/// 手动直接执行（未设置 ACTION）仍放行，保持排障入口可用。
pub fn hotplug_usb() -> Result<(), String> {
	let action = std::env::var("ACTION").unwrap_or_default();
	let product = std::env::var("PRODUCT").unwrap_or_default();
	if !usb_hotplug_matches(&action, &product) {
		return Ok(());
	}
	log_info!("hotplug: 检测到 MT5700 USB 设备（ACTION={action}, PRODUCT={product}），10s 后拉起模组接口");
	// 同步等待枚举/驱动绑定/DHCP 客户端就绪；整段在 spawn_blocking 内。
	std::thread::sleep(Duration::from_secs(10));
	on_uplink(None)
}

/// 网口 hotplug：只处理 USB 网卡的 `ifup/ifupdate`，15s 内同接口只补一次。
pub fn hotplug_iface() -> Result<(), String> {
	let action = std::env::var("ACTION").unwrap_or_default();
	if action != "ifup" && action != "ifupdate" {
		return Ok(());
	}
	let device = std::env::var("DEVICE").unwrap_or_default();
	if device.is_empty() {
		return Ok(());
	}
	let link = Path::new("/sys/class/net").join(&device).join("device");
	let Ok(real) = std::fs::canonicalize(&link) else {
		return Ok(());
	};
	if !sysfs_is_usb(&real) {
		return Ok(());
	}
	let interface = std::env::var("INTERFACE").unwrap_or_default();
	let stamp = Path::new("/tmp").join(format!(
		"mt5700-hotplug-{}",
		if interface.is_empty() { &device } else { &interface }
	));
	let now = crate::nettime::now_ts().max(0) as u64;
	if !hotplug_throttle(&stamp, now, 15) {
		return Ok(());
	}
	log_info!("hotplug: 模组网口 {device}（ACTION={action}, INTERFACE={interface}）");

	if interface.is_empty() {
		return on_uplink(None);
	}
	let mut ops = connect_ops();
	if ops.has_address(&interface).unwrap_or(false) {
		return Ok(());
	}
	if let Err(err) = ops.up(&interface) {
		log_warn!("hotplug 拉起 {interface} 失败：{err}");
	}
	Ok(())
}

fn usb_hotplug_matches(action: &str, product: &str) -> bool {
	(action.is_empty() || action == "add") && usb_product_matches(product)
}

fn usb_product_matches(product: &str) -> bool {
	product
		.strip_prefix("3466/")
		.is_some_and(|rest| !rest.is_empty())
}

fn sysfs_is_usb(path: &Path) -> bool {
	path.to_string_lossy().contains("/usb")
}

fn hotplug_throttle(stamp: &Path, now: u64, gap: u64) -> bool {
	let last = std::fs::read_to_string(stamp)
		.ok()
		.and_then(|raw| raw.trim().parse::<u64>().ok())
		.unwrap_or(0);
	if now.saturating_sub(last) < gap {
		return false;
	}
	std::fs::write(stamp, now.to_string()).is_ok()
}

/// 清理旧后端进程，对齐 `kill_prog_processes` 与旧 Python 后端残留。
#[cfg(target_os = "linux")]
pub fn kill_old() -> Result<(), String> {
	let killed = process::kill_by_exe("/usr/bin/mt5700d", libc::SIGTERM)
		.map_err(|e| format!("按 exe 清理 mt5700d 失败: {e}"))?;
	let legacy = process::kill_by_name("at-server.py", libc::SIGTERM).unwrap_or(0);
	if killed + legacy > 0 {
		log_info!("已清理旧后端进程：mt5700d={killed}，at-server.py={legacy}");
	}
	Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn kill_old() -> Result<(), String> {
	Ok(())
}

/// 重载配置后按新 DNS 设置重算一次，不 ifup。
pub fn reload_config() -> Result<(), String> {
	let mut uci = Uci::new()?;
	let iface_settings = modemif::load_settings(&mut uci)?;
	let dns_settings = dns::load_settings(&mut uci)?;
	let report = modemif::resolve(&mut uci, &iface_settings)?;
	let Some(resolved) = report.resolved else {
		log_info!("模组网口尚未枚举，暂不重算默认 DNS");
		return Ok(());
	};
	let dns_report = dns::apply_default_dns(&mut uci, &dns_settings, &resolved, query_has6())?;
	if dns_report.unknown_ipv6 {
		log_info!("无法判定本次 IPv6，IPv6 DNS 保持原值");
	}
	// 与旧 apply_default_dns → apply_dns_restart 对齐：UCI 改动后 netifd 不会
	// 自动把新 dns 写进 resolv.conf，已取到地址的接口需要再 ifup 一次才生效。
	let mut restart: Vec<String> = Vec::new();
	for iface in dns_report
		.v4_changed
		.iter()
		.chain(dns_report.v6_changed.iter())
		.chain(dns_report.v6_cleared.iter())
	{
		if !restart.contains(iface) {
			restart.push(iface.clone());
		}
	}
	if !restart.is_empty() {
		let mut ops = connect_ops();
		for iface in &restart {
			if ops.has_address(iface).unwrap_or(false) {
				if let Err(err) = ops.up(iface) {
					log_warn!("重载后拉起 {iface} 应用新 DNS 失败：{err}");
				} else {
					log_info!("重载后已重启 {iface} 使默认 DNS 生效");
				}
			}
		}
	}
	Ok(())
}

/// 链路断开，对齐 `on_downlink`：只撤 IPv6 DNS。
pub fn on_downlink() -> Result<(), String> {
	let mut uci = Uci::new()?;
	let settings = modemif::load_settings(&mut uci)?;
	uplink::on_downlink(&mut uci, &settings)?;
	Ok(())
}

/// 手动/热插拔路径：重建 by-id 链接。
pub fn sync_serial() -> Result<(), String> {
	let report = serial::sync_by_id().map_err(|e| e.to_string())?;
	log_info!(
		"/dev/serial/by-id 已同步：{} 个链接（删除 {}，告警 {}）",
		report.links.len(),
		report.removed,
		report.warnings.len()
	);
	Ok(())
}

/// 停止前清理，对齐 `stop_service` 中的防火墙/DNS 部分。
pub fn stop_cleanup() -> Result<(), String> {
	let mut uci = Uci::new()?;
	let removed = firewall::clean_rules(&mut uci)?;
	if let Err(err) = reload_firewall() {
		log_warn!("防火墙规则已清理，但 reload 失败：{err}");
	}
	log_info!("已清理 {removed} 条防火墙规则");

	if let Ok(settings) = modemif::load_settings(&mut uci) {
		if let Ok(dns_settings) = dns::load_settings(&mut uci) {
			if let Ok(report) = modemif::resolve(&mut uci, &settings) {
				if let Some(resolved) = report.resolved {
					match dns::clear_default_dns(&mut uci, &dns_settings, &resolved) {
						Ok(dns_report) => {
							for iface in &dns_report.v6_cleared {
								log_info!("已清除 {iface} 的默认 DNS");
							}
						}
						Err(err) => log_warn!("停止时清理默认 DNS 失败：{err}"),
					}
				}
			}
		}
	}
	Ok(())
}

/// 通过后端自己的 ubus `at` 方法判定本次是否有 IPv6；失败返回 `None`。
#[cfg(target_os = "linux")]
fn query_has6() -> Option<bool> {
	let mut client = match UbusClient::connect() {
		Ok(client) => client,
		Err(err) => {
			log_warn!("连接 ubusd 失败，无法判定 IPv6：{err}");
			return None;
		}
	};
	// CLI 子进程直连后端 ubus 对象，使用独立的 ubus 内部认证密钥 ubus_auth_key
	//（与外部 WebSocket 的 websocket_auth_key 无关）；配置了密钥却不带时
	// on_uplink/reload-config 会一直拿不到 AT 应答，IPv6 DNS 永远停在「无法判定」。
	let auth_key = Uci::new()
		.ok()
		.and_then(|mut uci| {
			uci.get("mt5700d.config.ubus_auth_key")
				.ok()
				.flatten()
				.and_then(|v| v.as_single().map(str::to_string))
		})
		.unwrap_or_default();
	let cgpaddr = match at_query(&mut client, "AT+CGPADDR", &auth_key) {
		Ok(text) => text,
		Err(err) => {
			log_warn!("{err}，无法判定 IPv6");
			return None;
		}
	};
	// 第二条查询失败时 parser 按「地址已确认即有 v6」处理。
	let cgdcont = at_query(&mut client, "AT+CGDCONT?", &auth_key).ok();
	match dns::dial_has_ipv6(&cgpaddr, cgdcont.as_deref()) {
		dns::Ipv6State::Yes => Some(true),
		dns::Ipv6State::No => Some(false),
		dns::Ipv6State::Unknown => None,
	}
}

#[cfg(not(target_os = "linux"))]
fn query_has6() -> Option<bool> {
	None
}

#[cfg(target_os = "linux")]
fn at_query(client: &mut UbusClient, cmd: &str, auth_key: &str) -> Result<String, String> {
	let mut args = serde_json::json!({ "cmd": cmd });
	if !auth_key.is_empty() {
		args["auth_key"] = serde_json::Value::String(auth_key.to_string());
	}
	let args = args.to_string();
	let raw = client
		.call_with_timeout("mt5700d", "at", Some(&args), Duration::from_secs(5))
		.map_err(|e| format!("调用 mt5700d.at({cmd}) 失败: {e}"))?;
	let value: serde_json::Value =
		serde_json::from_str(&raw).map_err(|e| format!("解析 AT 应答失败: {e}"))?;
	value
		.get("data")
		.and_then(|v| v.as_str())
		.filter(|v| !v.is_empty())
		.map(str::to_string)
		.ok_or_else(|| format!("AT 应答缺少 data（{cmd}）"))
}

/// 当前 CLI 动作对应的入口，供 `main` 与 init.d 共享。
pub fn run_action(action: &str, flag: Option<&str>) -> Result<(), String> {
	match action {
		"post-start" => post_start(),
		"ensure-interfaces" => ensure_interfaces(),
		"on-uplink" => on_uplink(flag),
		"on-downlink" => on_downlink(),
		"sync-serial-by-id" => sync_serial(),
		"stop-cleanup" => stop_cleanup(),
		"reload-config" => reload_config(),
		"kill-old" => kill_old(),
		"hotplug-usb" => hotplug_usb(),
		"hotplug-iface" => hotplug_iface(),
		"migrate-legacy" => crate::migrate::run(),
		"init-defaults" => crate::migrate::init_defaults(),
		other => Err(format!("未知的 init.d 动作: {other}")),
	}
}

/// 供测试：接口状态 JSON 是否含地址。
#[cfg(test)]
pub fn status_has_address(text: &str) -> Result<bool, String> {
	network::parse_netifd_has_address(text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn unknown_action_is_rejected() {
		assert!(run_action("no-such", None).is_err());
	}

	#[test]
	fn at_payload_extracts_data_field() {
		let raw = r#"{"success":true,"data":"+CGPADDR: 1,10.0.0.1"}"#;
		let value: serde_json::Value = serde_json::from_str(raw).unwrap();
		assert_eq!(
			value.get("data").and_then(|v| v.as_str()),
			Some("+CGPADDR: 1,10.0.0.1")
		);
	}

	#[test]
	fn status_has_address_uses_netifd_arrays() {
		assert!(!status_has_address(r#"{"up":true}"#).unwrap());
		assert!(status_has_address(r#"{"up":true,"ipv4-address":[{}]}"#).unwrap());
	}

	#[test]
	fn usb_product_filter_only_accepts_mt5700_vendor() {
		assert!(usb_product_matches("3466/3301/100"));
		assert!(!usb_product_matches("3466/"));
		assert!(!usb_product_matches("0e8d/3301/100"));
	}

	#[test]
	fn usb_hotplug_requires_add_action() {
		assert!(usb_hotplug_matches("add", "3466/3301/100"));
		assert!(usb_hotplug_matches("", "3466/3301/100"), "手动执行允许无 ACTION");
		assert!(!usb_hotplug_matches("remove", "3466/3301/100"));
		assert!(!usb_hotplug_matches("bind", "3466/3301/100"));
		assert!(!usb_hotplug_matches("add", "0e8d/3301/100"));
	}

	#[test]
	fn sysfs_usb_judgement_uses_path_components() {
		assert!(sysfs_is_usb(Path::new(
			"/sys/devices/platform/usb@11200000/2-1/2-1:2.0"
		)));
		assert!(!sysfs_is_usb(Path::new(
			"/sys/devices/platform/soc/1c00000.pcie/pci0000:00"
		)));
	}

	#[test]
	fn hotplug_throttle_rewrites_stamp_only_after_gap() {
		let tmp = crate::system::test_support::TempDir::new().unwrap();
		let stamp = tmp.join("stamp");
		std::fs::write(&stamp, "100").unwrap();
		assert!(!hotplug_throttle(&stamp, 105, 15));
		assert!(hotplug_throttle(&stamp, 120, 15));
		assert_eq!(std::fs::read_to_string(&stamp).unwrap(), "120");
		std::fs::write(&stamp, "not-a-number").unwrap();
		assert!(hotplug_throttle(&stamp, 120, 15), "坏时间戳按 0 处理");
	}

	#[test]
	fn null_ops_reports_errors_instead_of_panicking() {
		let mut ops = NullOps;
		assert!(ops.has_address("MT5700M").is_err());
		assert!(ops.up("MT5700M").is_err());
	}
}
