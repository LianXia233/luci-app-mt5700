// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 默认 DNS 下发（Task 11 的 DNS 域）。
//!
//! 对齐 init.d 的 `dns_push_enabled` / `dns_conf` / DNS 写入与清理逻辑：
//! - 目标接口按「模组 USB 网卡 + WAN 区域」反查，不写死接口名；
//! - IPv4 每次拨号都覆盖写入；IPv6 只在本次拨号确认拿到地址时写，没拿到
//!   就清掉上一次的 IPv6 DNS，无法判定时保持现状；
//! - `dns_exclusive` 默认 true，对应 `peerdns=0`（忽略运营商 DNS）。
//!
//! 模块只改 UCI 与返回改动列表，`ifup` 触发生效由调用方（uplink 编排）执行。

use crate::system::network::{self, ResolvedInterfaces};
use crate::system::uci::{Uci, Value};

pub const DEFAULT_DNS_V4_1: &str = "119.29.29.29";
pub const DEFAULT_DNS_V4_2: &str = "223.5.5.5";
pub const DEFAULT_DNS_V6_1: &str = "2402:4e00::";
pub const DEFAULT_DNS_V6_2: &str = "2400:3200::1";

/// `mt5700d.config` 里与 DNS 相关的设置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsSettings {
	pub enabled: bool,
	pub exclusive: bool,
	pub manage_interface: bool,
	pub v4: Vec<String>,
	pub v6: Vec<String>,
}

impl Default for DnsSettings {
	fn default() -> Self {
		Self {
			enabled: true,
			exclusive: true,
			manage_interface: true,
			v4: vec![DEFAULT_DNS_V4_1.to_string(), DEFAULT_DNS_V4_2.to_string()],
			v6: vec![DEFAULT_DNS_V6_1.to_string(), DEFAULT_DNS_V6_2.to_string()],
		}
	}
}

/// 读取 DNS 设置。`dns_v4_1` 等键存在但为空时尊重用户留空，不存在才用内置默认。
pub fn load_settings(uci: &mut Uci) -> Result<DnsSettings, String> {
	let pkg = uci.show("mt5700d")?;
	let section = pkg
		.section("config")
		.ok_or_else(|| "mt5700d 配置缺少 config 段".to_string())?;
	Ok(DnsSettings {
		enabled: section.get_str("dns_enable") != Some("0"),
		exclusive: section.get_str("dns_exclusive") != Some("0"),
		manage_interface: section.get_str("manage_interface") != Some("0"),
		v4: vec![
			dns_value(section, "dns_v4_1", DEFAULT_DNS_V4_1),
			dns_value(section, "dns_v4_2", DEFAULT_DNS_V4_2),
		],
		v6: vec![
			dns_value(section, "dns_v6_1", DEFAULT_DNS_V6_1),
			dns_value(section, "dns_v6_2", DEFAULT_DNS_V6_2),
		],
	})
}

fn dns_value(section: &crate::system::uci::Section, key: &str, default: &str) -> String {
	section
		.get_str(key)
		.map(str::to_string)
		.unwrap_or_else(|| default.to_string())
}

/// DNS 目标接口。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnsTargets {
	pub v4: Vec<String>,
	/// 空表示本次不处理 IPv6。
	pub v6: Vec<String>,
}

/// 按当前 `network`/`firewall` 反查 DNS 目标，找不到时回落到 resolve 结果。
pub fn resolve_targets(
	uci: &mut Uci,
	resolved: &ResolvedInterfaces,
) -> Result<DnsTargets, String> {
	let net_text = uci.show_text("network")?;
	let net = network::parse_uci_show(&net_text);
	let firewall = uci
		.show_text("firewall")
		.map(|text| network::parse_uci_show(&text))
		.unwrap_or_default();
	let usb = network::usb_netdev();

	let mut direct = network::dns_direct_ifaces(&net_text, &net, &firewall, usb.as_deref());
	if direct.is_empty() {
		direct.push(resolved.v4.clone());
	}

	let mut aliases = Vec::new();
	for reference in &direct {
		for iface in network::alias_ifaces_of(&net_text, &net, reference) {
			if aliases.contains(&iface) {
				continue;
			}
			if network::iface_in_wan_zone(&firewall, &iface) {
				aliases.push(iface);
			}
		}
	}
	let v6 = if resolved.v6.is_empty() {
		Vec::new()
	} else if aliases.is_empty() {
		vec![resolved.v6.clone()]
	} else {
		aliases
	};

	Ok(DnsTargets { v4: direct, v6 })
}

/// 一次 DNS 应用的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnsReport {
	/// IPv4 DNS 有改动的接口。
	pub v4_changed: Vec<String>,
	/// IPv6 DNS 有改动的接口。
	pub v6_changed: Vec<String>,
	/// IPv6 DNS 被清除的接口。
	pub v6_cleared: Vec<String>,
	/// 本应处理 IPv6 但调用方无法判定；已保持现状。
	pub unknown_ipv6: bool,
}

/// 覆盖式写入接口 `dns` 列表与 `peerdns`，返回是否有改动。
///
/// 目标列表比较用结构化值，避免 Shell 版「换行转空格 + 尾随空格」的字符串
/// 比较在单元素/多元素之间产生假差异。
/// 写入 `dns` 列表（仅在有差异时写），不 commit，返回是否有改动。
fn write_dns_list_staged(uci: &mut Uci, iface: &str, wanted: &[String]) -> Result<bool, String> {
	let current: Vec<String> = current_list(uci, "network", iface, "dns")?;
	if current == wanted {
		return Ok(false);
	}
	// 空 set 等价删除（libuci 的 list.c 空值分支）。先清空再逐条 add_list，
	// 保证顺序与目标完全一致。
	uci.set(&format!("network.{iface}.dns"), "")?;
	for server in wanted {
		uci.add_list(&format!("network.{iface}.dns"), server)?;
	}
	Ok(true)
}

fn set_dns_staged(
	uci: &mut Uci,
	iface: &str,
	servers: &[String],
	exclusive: bool,
) -> Result<bool, String> {
	if !section_exists(uci, &format!("network.{iface}"))? {
		return Ok(false);
	}
	let wanted: Vec<String> = servers
		.iter()
		.map(|s| s.as_str())
		.filter(|s| !s.is_empty())
		.map(str::to_string)
		.collect();
	let peerdns = if exclusive { "0" } else { "1" };
	let current_peerdns = section_option(uci, "network", iface, "peerdns")?;
	let mut changed = write_dns_list_staged(uci, iface, &wanted)?;
	if current_peerdns.as_deref() != Some(peerdns) {
		uci.set(&format!("network.{iface}.peerdns"), peerdns)?;
		changed = true;
	}
	Ok(changed)
}

fn clear_dns_staged(uci: &mut Uci, iface: &str) -> Result<bool, String> {
	if !section_exists(uci, &format!("network.{iface}"))? {
		return Ok(false);
	}
	let mut changed = false;
	if section_option(uci, "network", iface, "dns")?.is_some() {
		uci.set(&format!("network.{iface}.dns"), "")?;
		changed = true;
	}
	if section_option(uci, "network", iface, "peerdns")?.is_some() {
		uci.set(&format!("network.{iface}.peerdns"), "")?;
		changed = true;
	}
	Ok(changed)
}

fn clear_v6_dns_staged(uci: &mut Uci, iface: &str) -> Result<bool, String> {
	if !section_exists(uci, &format!("network.{iface}"))? {
		return Ok(false);
	}
	// `dns` 在 OpenWrt UCI 中是 v4/v6 混合列表：只撤 IPv6 条目，保留 IPv4 兜底 DNS
	// 与 `peerdns`（不清掉 exclusive 模式下的 peerdns=0），避免无 v6 链路误伤 IPv4。
	let current = current_list(uci, "network", iface, "dns")?;
	let keep: Vec<String> = current
		.iter()
		.filter(|s| s.parse::<std::net::Ipv6Addr>().is_err())
		.cloned()
		.collect();
	write_dns_list_staged(uci, iface, &keep)
}

/// 只撤接口 `dns` 列表中的 IPv6 地址，保留 IPv4 DNS 与 `peerdns`。
pub fn iface_clear_v6_dns(uci: &mut Uci, iface: &str) -> Result<bool, String> {
	let changed = clear_v6_dns_staged(uci, iface)?;
	if changed {
		uci.commit("network")?;
	}
	Ok(changed)
}

/// 应用默认 DNS。`has6`：`Some(true)` 本次确认有 IPv6，`Some(false)` 确认没有，
/// `None` 无法判定（保持现状）。
/// 整个批量过程只在末尾 commit 一次 `network`，避免逐接口多次写闪存及暴露中间配置。
pub fn apply_default_dns(
	uci: &mut Uci,
	settings: &DnsSettings,
	resolved: &ResolvedInterfaces,
	has6: Option<bool>,
) -> Result<DnsReport, String> {
	if !settings.enabled {
		// 必须如实返回被清理的接口报告：poststart::reload_config 依赖报告重启对应
		// 接口，丢弃报告会导致 UCI 已清但运行中的 netifd 仍沿用旧 DNS。
		return clear_default_dns(uci, settings, resolved);
	}
	if !settings.manage_interface {
		return Ok(DnsReport::default());
	}

	let targets = resolve_targets(uci, resolved)?;
	let mut report = DnsReport::default();
	let mut dirty = false;

	for iface in &targets.v4 {
		// 共享双栈接口（iface_v4 与 iface_v6 指向同一接口）：合并下发 v4+v6，
		// 不能先写纯 v4 再被纯 v6 覆盖，或清 IPv6 时把 IPv4 一起删掉。
		let changed = if targets.v6.contains(iface) && has6 == Some(true) {
			let mut combined = settings.v4.clone();
			for s in &settings.v6 {
				if !s.is_empty() && !combined.contains(s) {
					combined.push(s.clone());
				}
			}
			set_dns_staged(uci, iface, &combined, settings.exclusive)?
		} else if targets.v6.contains(iface) && has6.is_none() {
			let mut combined = settings.v4.clone();
			for item in current_list(uci, "network", iface, "dns")? {
				if item.parse::<std::net::Ipv6Addr>().is_ok() && !combined.contains(&item) {
					combined.push(item);
				}
			}
			set_dns_staged(uci, iface, &combined, settings.exclusive)?
		} else {
			set_dns_staged(uci, iface, &settings.v4, settings.exclusive)?
		};
		if changed {
			report.v4_changed.push(iface.clone());
			dirty = true;
		}
	}
	if targets.v6.is_empty() {
		if dirty {
			uci.commit("network")?;
		}
		return Ok(report);
	}
	let Some(has6) = has6 else {
		report.unknown_ipv6 = true;
		if dirty {
			uci.commit("network")?;
		}
		return Ok(report);
	};
	if has6 {
		for iface in &targets.v6 {
			if targets.v4.contains(iface) {
				continue;
			}
			if set_dns_staged(uci, iface, &settings.v6, settings.exclusive)? {
				report.v6_changed.push(iface.clone());
				dirty = true;
			}
		}
	} else {
		for iface in &targets.v6 {
			if targets.v4.contains(iface) {
				// 共享接口已在上方写成纯 v4 列表（IPv6 已随重写移除），由 v4_changed 驱动重载。
				continue;
			}
			if clear_v6_dns_staged(uci, iface)? {
				report.v6_cleared.push(iface.clone());
				dirty = true;
			}
		}
	}
	if dirty {
		uci.commit("network")?;
	}
	Ok(report)
}

/// 撤掉本插件下发过的 DNS：目标接口 + resolve 结果兜底（整段清理 v4/v6 与 peerdns）。
pub fn clear_default_dns(
	uci: &mut Uci,
	settings: &DnsSettings,
	resolved: &ResolvedInterfaces,
) -> Result<DnsReport, String> {
	if !settings.manage_interface {
		return Ok(DnsReport::default());
	}
	let mut targets = resolve_targets(uci, resolved)?;
	for iface in [&resolved.v4, &resolved.v6] {
		if !iface.is_empty() && !targets.v4.contains(iface) && !targets.v6.contains(iface) {
			targets.v4.push(iface.clone());
		}
	}
	let mut report = DnsReport::default();
	let mut seen = std::collections::HashSet::new();
	let mut dirty = false;
	for iface in targets.v4.iter().chain(targets.v6.iter()) {
		if !seen.insert(iface.as_str()) {
			continue;
		}
		if clear_dns_staged(uci, iface)? {
			report.v6_cleared.push(iface.clone());
			dirty = true;
		}
	}
	if dirty {
		uci.commit("network")?;
	}
	Ok(report)
}

/// 本次拨号是否确实拿到 IPv6。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv6State {
	Yes,
	No,
	Unknown,
}

/// 解析 `AT+CGPADDR` / `AT+CGDCONT?` 的原始文本，对齐 init.d `dial_has_ipv6`。
///
/// `cgdcont` 为 `None` 表示第二条查询失败：地址已确认存在时仍按「有」处理，
/// 不因少一条应答把正常的 IPv6 DNS 清掉。
pub fn dial_has_ipv6(cgpaddr: &str, cgdcont: Option<&str>) -> Ipv6State {
	let Some(cid) = cid_with_ipv6(cgpaddr) else {
		// 有应答但没有任何 CID 带 IPv6 地址 → 确认没有；完全没有 +CGPADDR 行
		// 视为无法判定（AT 通道可能不可用）。
		if cgpaddr.contains("+CGPADDR") {
			return Ipv6State::No;
		}
		return Ipv6State::Unknown;
	};
	let Some(text) = cgdcont else {
		return Ipv6State::Yes;
	};
	match pdp_type_for_cid(text, &cid) {
		Some(pdp) if !matches!(pdp.as_str(), "" | "IPV6" | "IPV4V6") => Ipv6State::No,
		_ => Ipv6State::Yes,
	}
}

fn cid_with_ipv6(text: &str) -> Option<String> {
	for line in text.lines() {
		let line = line.trim();
		let Some(rest) = line.strip_prefix("+CGPADDR:") else {
			continue;
		};
		let fields: Vec<String> = rest
			.split(',')
			.map(|field| field.trim().trim_matches('"').to_string())
			.collect();
		let cid: String = fields
			.first()
			.map(|f| f.chars().filter(|c| c.is_ascii_digit()).collect())
			.unwrap_or_default();
		if cid.is_empty() {
			continue;
		}
		for field in fields.iter().skip(1) {
			if field.is_empty() {
				continue;
			}
			// IPv6 地址一定含冒号；点分 IPv4 不含。
			if field.contains(':')
				&& field
					.chars()
					.all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
			{
				return Some(cid);
			}
		}
	}
	None
}

fn pdp_type_for_cid(text: &str, cid: &str) -> Option<String> {
	for line in text.lines() {
		let line = line.trim();
		let Some(rest) = line.strip_prefix("+CGDCONT:") else {
			continue;
		};
		let fields: Vec<String> = rest
			.split(',')
			.map(|field| field.trim().trim_matches('"').to_string())
			.collect();
		let got: String = fields
			.first()
			.map(|f| f.chars().filter(|c| c.is_ascii_digit()).collect())
			.unwrap_or_default();
		if got == cid {
			return fields.get(1).map(|s| s.to_ascii_uppercase());
		}
	}
	None
}

fn section_exists(uci: &mut Uci, key: &str) -> Result<bool, String> {
	uci.get(key).map(|value| value.is_some())
}

fn section_option(
	uci: &mut Uci,
	pkg: &str,
	section: &str,
	option: &str,
) -> Result<Option<String>, String> {
	uci.get(&format!("{pkg}.{section}.{option}")).map(|value| match value {
		Some(Value::Single(v)) => Some(v),
		Some(Value::List(items)) => items.first().cloned(),
		None => None,
	})
}

fn current_list(uci: &mut Uci, pkg: &str, section: &str, option: &str) -> Result<Vec<String>, String> {
	Ok(match uci.get(&format!("{pkg}.{section}.{option}"))? {
		Some(value) => value
			.as_list()
			.into_iter()
			.filter(|item| !item.is_empty())
			.map(str::to_string)
			.collect(),
		None => Vec::new(),
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;
	use std::path::PathBuf;

	const CONFIG: &str = "\
config mt5700d 'config'
\toption dns_enable '1'
\toption dns_exclusive '1'
\toption manage_interface '1'
\toption iface_v4 'MT5700M'
\toption iface_v6 'MT5700Mv6'
";

	fn confdir(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
		let tmp = TempDir::new().unwrap();
		let dir = tmp.join("config");
		std::fs::create_dir_all(&dir).unwrap();
		for (name, body) in files {
			std::fs::write(dir.join(name), body).unwrap();
		}
		(tmp, dir)
	}

	#[test]
	fn loads_defaults_and_respects_empty_values() {
		let (_tmp, dir) = confdir(&[("mt5700d", CONFIG)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		assert!(settings.enabled);
		assert!(settings.exclusive);
		assert_eq!(settings.v4, vec![DEFAULT_DNS_V4_1, DEFAULT_DNS_V4_2]);

		std::fs::write(
			dir.join("mt5700d"),
			"config mt5700d 'config'\n\toption dns_v4_1 ''\n\toption dns_enable '0'\n\toption dns_exclusive '0'\n",
		)
		.unwrap();
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		assert!(!settings.enabled);
		assert!(!settings.exclusive);
		assert_eq!(settings.v4[0], "");
		assert_eq!(settings.v4[1], DEFAULT_DNS_V4_2);
	}

	#[test]
	fn set_dns_is_idempotent_and_overwrites_list() {
		let (_tmp, dir) = confdir(&[
			("network", "config interface 'MT5700M'\n\toption proto 'dhcp'\n\tlist dns '1.1.1.1'\n"),
			("mt5700d", CONFIG),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let servers = vec![DEFAULT_DNS_V4_1.to_string(), DEFAULT_DNS_V4_2.to_string()];
		assert!(set_dns_staged(&mut uci, "MT5700M", &servers, true).unwrap());
		uci.commit("network").unwrap();
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'"), "{text}");
		assert!(text.contains("list dns '223.5.5.5'"), "{text}");
		assert!(text.contains("option peerdns '0'"), "{text}");
		assert!(!text.contains("1.1.1.1"), "{text}");

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(!set_dns_staged(&mut uci, "MT5700M", &servers, true).unwrap(), "第二次应无改动");
	}

	#[test]
	fn clear_dns_removes_both_options() {
		let (_tmp, dir) = confdir(&[
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\tlist dns '2402:4e00::'\n\toption peerdns '0'\n",
			),
			("mt5700d", CONFIG),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(clear_dns_staged(&mut uci, "MT5700M").unwrap());
		uci.commit("network").unwrap();
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(!text.contains("dns"), "{text}");
		assert!(!text.contains("peerdns"), "{text}");
		assert!(!clear_dns_staged(&mut uci, "MT5700M").unwrap());
	}

	#[test]
	fn parses_cgpaddr_and_cgdcont_rules() {
		assert_eq!(
			dial_has_ipv6("+CGPADDR: 1,\"10.0.0.1\"", Some("+CGDCONT: 1,\"IPV4\",\"apn\",")),
			Ipv6State::No
		);
		assert_eq!(
			dial_has_ipv6(
				"+CGPADDR: 1,\"10.0.0.1\",\"2409:8d5a::1\"",
				Some("+CGDCONT: 1,\"IPV4V6\",\"apn\",")
			),
			Ipv6State::Yes
		);
		// 地址确认有 v6，但 PDP 类型写成 IPV4：按没有处理（PDP 只做否定）。
		assert_eq!(
			dial_has_ipv6(
				"+CGPADDR: 1,\"10.0.0.1\",\"2409:8d5a::1\"",
				Some("+CGDCONT: 1,\"IPV4\",\"apn\",")
			),
			Ipv6State::No
		);
		// 第二条查询失败：地址已确认，按有处理。
		assert_eq!(
			dial_has_ipv6("+CGPADDR: 1,\"2409:8d5a::1\"", None),
			Ipv6State::Yes
		);
		// 无 +CGPADDR 应答：无法判定。
		assert_eq!(dial_has_ipv6("", Some("")), Ipv6State::Unknown);
		// 有应答但只有 v4 上下文：确认没有。
		assert_eq!(dial_has_ipv6("+CGPADDR: 1,10.0.0.1", Some("")), Ipv6State::No);
	}

	#[test]
	fn apply_writes_v4_and_clears_v6_when_no_ipv6() {
		let (_tmp, dir) = confdir(&[
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n\tlist dns '2402:4e00::'\n",
			),
			("firewall", "config zone\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
			("mt5700d", CONFIG),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		let resolved = ResolvedInterfaces {
			v4: "MT5700M".to_string(),
			v6: "MT5700Mv6".to_string(),
			warnings: Vec::new(),
		};
		let report = apply_default_dns(&mut uci, &settings, &resolved, Some(false)).unwrap();
		assert_eq!(report.v4_changed, vec!["MT5700M".to_string()]);
		assert_eq!(report.v6_cleared, vec!["MT5700Mv6".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'"), "{text}");
		assert!(!text.contains("2402:4e00::"), "{text}");
	}

	#[test]
	fn unknown_ipv6_keeps_current_config() {
		let (_tmp, dir) = confdir(&[
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n\tlist dns '2402:4e00::'\n",
			),
			("firewall", "config zone\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
			("mt5700d", CONFIG),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		let resolved = ResolvedInterfaces {
			v4: "MT5700M".to_string(),
			v6: "MT5700Mv6".to_string(),
			warnings: Vec::new(),
		};
		let report = apply_default_dns(&mut uci, &settings, &resolved, None).unwrap();
		assert!(report.unknown_ipv6);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("2402:4e00::"), "无法判定时不得清 IPv6 DNS: {text}");
	}

	#[test]
	fn disabled_dns_clears_previous_values() {
		let (_tmp, dir) = confdir(&[
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\tlist dns '119.29.29.29'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n\tlist dns '2402:4e00::'\n",
			),
			("firewall", "config zone\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network 'MT5700Mv6'\n"),
			("mt5700d", "config mt5700d 'config'\n\toption dns_enable '0'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		let resolved = ResolvedInterfaces {
			v4: "MT5700M".to_string(),
			v6: "MT5700Mv6".to_string(),
			warnings: Vec::new(),
		};
		let report = apply_default_dns(&mut uci, &settings, &resolved, Some(true)).unwrap();
		assert!(report.v4_changed.is_empty());
		// 被清理的接口必须写进报告（poststart::reload_config 据此重启接口使清理生效）
		assert!(report.v6_cleared.contains(&"MT5700M".to_string()), "{report:?}");
		assert!(report.v6_cleared.contains(&"MT5700Mv6".to_string()), "{report:?}");
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(!text.contains("119.29.29.29"), "{text}");
		assert!(!text.contains("2402:4e00::"), "{text}");
	}

	#[test]
	fn shared_dual_stack_interface_merges_and_clears_only_v6() {
		// 单接口双栈：iface_v4 与 iface_v6 同为 MT5700M，无独立 v6 别名接口
		let (_tmp, dir) = confdir(&[
			(
				"network",
				"config interface 'MT5700M'\n\toption proto 'dhcp'\n\
\toption peerdns '0'\n\tlist dns '2001:4860:4860::8888'\n",
			),
			("firewall", "config zone 'wan'\n\toption name 'wan'\n\tlist network 'MT5700M'\n"),
			("mt5700d", CONFIG),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let settings = load_settings(&mut uci).unwrap();
		let resolved = ResolvedInterfaces {
			v4: "MT5700M".to_string(),
			v6: "MT5700M".to_string(),
			warnings: Vec::new(),
		};

		// 1) 本次有 IPv6：v4 与 v6 必须合并共存，不能被后写的纯 v6 列表覆盖
		let r1 = apply_default_dns(&mut uci, &settings, &resolved, Some(true)).unwrap();
		assert_eq!(r1.v4_changed, vec!["MT5700M".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		for dns in ["119.29.29.29", "223.5.5.5", "2402:4e00::", "2400:3200::1"] {
			assert!(text.contains(&format!("list dns '{dns}'")), "缺少 {dns}: {text}");
		}

		// 2) 本次无 IPv6：只撤 v6，保留全部 v4 与 peerdns=0
		let r2 = apply_default_dns(&mut uci, &settings, &resolved, Some(false)).unwrap();
		assert_eq!(r2.v4_changed, vec!["MT5700M".to_string()]);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("list dns '119.29.29.29'") && text.contains("list dns '223.5.5.5'"), "{text}");
		assert!(!text.contains("2402:4e00"), "IPv6 DNS 不应残留: {text}");
		assert!(text.contains("option peerdns '0'"), "{text}");

		// 3) 重复调用幂等：不再产生变更或重写
		let r3 = apply_default_dns(&mut uci, &settings, &resolved, Some(false)).unwrap();
		assert!(r3.v4_changed.is_empty() && r3.v6_changed.is_empty() && r3.v6_cleared.is_empty());

		// 4) 无法判定 IPv6（None）：既有 IPv6 条目保留且补齐 v4
		uci.set("network.MT5700M.dns", "2001:4860:4860::8888").unwrap();
		uci.commit("network").unwrap();
		let r4 = apply_default_dns(&mut uci, &settings, &resolved, None).unwrap();
		assert!(r4.unknown_ipv6);
		let text = std::fs::read_to_string(dir.join("network")).unwrap();
		assert!(text.contains("2001:4860:4860::8888") && text.contains("119.29.29.29"), "{text}");
	}
}
