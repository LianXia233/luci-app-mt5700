// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 防火墙协作：UCI 里维护 zone 登记与规则，经 ubus 触发 fw4 reload。
//!
//! 本模块只改 OpenWrt 的 `firewall` 配置包，**不直接写 nftables**：fw4 才是
//! 规则表的唯一所有者，绕过它下发规则会在下次 reload 时被清掉。需要生效时
//! 调用 `firewall.reload`（fw4 注册的 ubus 方法），由 fw4 自己重编译规则集。
//!
//! 语义逐条对齐 `root/etc/init.d/mt5700d` 的 `ensure_firewall_zone` /
//! `apply_firewall_rules` / `fw_clean_rules`：
//!
//! - 上行区域优先级：名字 `wan` → 带 `masq=1` 且已登记现成上行口 → 任意 `masq=1`；
//! - 找不到时补建 `lan` / `wan` 区域与 `lan → wan` 转发，但不动既有的 masq 设置；
//! - 只把「`network` 包里真实存在」的接口追加进区域 `network` 列表；
//! - 规则先按固定名单清理，再按配置开关重建，字段顺序与脚本一致。
//!
//! 与脚本的一处有意差异：脚本用 `uci show | sed` 只匹配匿名段，具名 zone /
//! rule 会被漏掉（具名 `lan` zone 甚至会触发重复建区）。这里按段类型遍历，
//! 同时覆盖具名与匿名段；对标准 OpenWrt 配置行为完全一致。

use std::time::Duration;

use crate::log_info;
use crate::log_warn;
use crate::system::ubus::UbusClient;
use crate::system::uci::{Package, Section, Uci};

/// 需要清理的历史与现役规则名，顺序照抄 `FW_RULE_NAMES`。
pub const RULE_NAMES: [&str; 8] = [
	"mt5700d_wan_block",
	"mt5700d_wan_allow",
	"at_module_restrict",
	"at_module_restrict_self",
	"at_module_wan_block",
	"at_module_wan_allow",
	"at_rpc_wan_allow",
	"at_rpc_wan_block",
];

/// 默认模组接口名（与 init.d 的 `DEFAULT_IFACE_4G` / `DEFAULT_IFACE_6G` 一致）。
pub const DEFAULT_IFACE_4G: &str = "MT5700M";
pub const DEFAULT_IFACE_6G: &str = "MT5700Mv6";

const DEFAULT_MODULE_HOST: &str = "192.168.8.1";
const DEFAULT_MODULE_PORT: &str = "20249";
const DEFAULT_RPC_PORT: &str = "8765";

/// `apply_firewall_rules` 读取的配置项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleOptions {
	/// `network_allow_wan`：是否对 WAN 放行模组管理口。
	pub module_allow_wan: bool,
	/// `network_restrict_access`：是否只允许路由器本身访问模组。
	pub restrict_module: bool,
	/// `network_host`：模组管理地址。
	pub module_host: String,
	/// `network_port`：模组管理端口。
	pub module_port: String,
	/// `websocket_allow_wan`：是否放行内网访问 RPC 端口。
	pub rpc_allow_wan: bool,
	/// `websocket_port`：RPC 端口。
	pub rpc_port: String,
}

impl Default for RuleOptions {
	fn default() -> Self {
		Self {
			module_allow_wan: false,
			restrict_module: false,
			module_host: DEFAULT_MODULE_HOST.to_string(),
			module_port: DEFAULT_MODULE_PORT.to_string(),
			rpc_allow_wan: false,
			rpc_port: DEFAULT_RPC_PORT.to_string(),
		}
	}
}

/// 从 `mt5700d.config` 读取规则开关，缺省值与 `config_get` / `config_get_bool` 一致。
pub fn load_rule_options(uci: &mut Uci) -> Result<RuleOptions, String> {
	let pkg = uci.show("mt5700d")?;
	let section = pkg
		.section("config")
		.ok_or_else(|| "mt5700d 配置缺少 config 段".to_string())?;
	let defaults = RuleOptions::default();
	Ok(RuleOptions {
		module_allow_wan: config_bool(section, "network_allow_wan", false),
		restrict_module: config_bool(section, "network_restrict_access", false),
		module_host: config_str(section, "network_host", &defaults.module_host),
		module_port: config_str(section, "network_port", &defaults.module_port),
		rpc_allow_wan: config_bool(section, "websocket_allow_wan", false),
		rpc_port: config_str(section, "websocket_port", &defaults.rpc_port),
	})
}

/// 对齐 `config_get_bool`：只认明确真/假值，未知值回退默认。
fn config_bool(section: &Section, option: &str, default: bool) -> bool {
	match section.get_str(option) {
		Some("1" | "on" | "true" | "yes" | "enabled") => true,
		Some("0" | "off" | "false" | "no" | "disabled") => false,
		_ => default,
	}
}

/// 对齐 `config_get`：标量缺失/类型不符时回退默认。
fn config_str(section: &Section, option: &str, default: &str) -> String {
	section.get_str(option).unwrap_or(default).to_string()
}

/// 上行区域目标与改动摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForwardingStatus {
	/// 已存在 `dest=<zone>` 的 forwarding，无需改动。
	Existing,
	/// 刚补建 `src=lan`、`dest=<zone>` 的 forwarding。
	Added,
	/// 补建失败；其余步骤继续，错误只作为警告返回。
	Failed(String),
}

/// `ensure_uplink_zone` 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneReport {
	/// 区域段的内部名（可继续拼 `firewall.<name>.<option>`）。
	pub zone: String,
	/// 区域的 `name` 选项值；未命名时为 `(未命名)`。
	pub zone_name: String,
	/// 是否新建了区域（为真时 forwarding 必然被检查过）。
	pub created: bool,
	/// 转发补建结果；仅在 `created` 时为 `Some`。
	pub forwarding: Option<ForwardingStatus>,
	/// 本次新登记进区域的接口。
	pub added_ifaces: Vec<String>,
	/// 目标区域没有开 masq；只警告，不擅自修改。
	pub masq_off: bool,
	/// 是否有任何 UCI 改动被提交。
	pub changed: bool,
}

/// `apply_rules` 的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesReport {
	/// 清理掉的旧规则条数。
	pub removed: usize,
	/// 新建的规则名，按创建顺序。
	pub added: Vec<String>,
}

/// 启动流程的组合结果，供 Task 11 的业务层记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupReport {
	pub zone: ZoneReport,
	pub rules: RulesReport,
	/// fw4 reload 失败原因；规则已落盘，下次 reload 仍会生效。
	pub reload_error: Option<String>,
}

/// 读取 `firewall` 包内所有 zone 段（含具名段）。
fn zones(pkg: &Package) -> Vec<&Section> {
	pkg.sections.iter().filter(|s| s.type_ == "zone").collect()
}

/// 现成上行口名：`wan|wan6|wwan|wwan6` 精确匹配，`pppoe*|lte*|rmnet*|usb*` 前缀匹配。
fn is_uplink_iface(name: &str) -> bool {
	matches!(name, "wan" | "wan6" | "wwan" | "wwan6")
		|| ["pppoe", "lte", "rmnet", "usb"]
			.iter()
			.any(|prefix| name.starts_with(prefix))
}

/// 找出承载 NAT 的上行区域，返回段内部名。
///
/// 顺序与 `fw_find_uplink_zone` 一致：名字 `wan` 优先；否则 `masq=1` 且登记了
/// 现成上行口；最后退到任意 `masq=1`。找不到返回 `None`。
pub fn find_uplink_zone(pkg: &Package) -> Option<String> {
	let all = zones(pkg);

	if let Some(zone) = all.iter().find(|z| z.get_str("name") == Some("wan")) {
		return Some(zone.name.clone());
	}

	for zone in &all {
		if zone.get_str("masq") != Some("1") {
			continue;
		}
		let Some(network) = zone.get("network") else {
			continue;
		};
		if network.as_list().iter().any(|n| is_uplink_iface(n)) {
			return Some(zone.name.clone());
		}
	}

	all.iter()
		.find(|z| z.get_str("masq") == Some("1"))
		.map(|z| z.name.clone())
}

/// 是否存在名为 `name` 的区域。
pub fn has_zone(pkg: &Package, name: &str) -> bool {
	zones(pkg).iter().any(|z| z.get_str("name") == Some(name))
}

/// 把 `iface` 追加进区域 `zone` 的 `network` 列表。
///
/// 返回 `true` 表示有改动。接口不在 `network` 包内时跳过（等价脚本的
/// `uci -q get network.$iface` 失败即返回），空接口名同样跳过。
fn zone_add_iface(uci: &mut Uci, zone: &str, iface: &str) -> Result<bool, String> {
	if iface.is_empty() {
		return Ok(false);
	}
	// `uci -q get` 对「包不存在 / 段不存在」都返回非零，这里同样视为不存在。
	let iface_exists = uci
		.get(&format!("network.{iface}"))
		.map(|v| v.is_some())
		.unwrap_or(false);
	if !iface_exists {
		return Ok(false);
	}

	let key = format!("firewall.{zone}.network");
	if let Some(value) = uci.get(&key)? {
		if value.as_list().contains(&iface) {
			return Ok(false);
		}
	}
	uci.add_list(&key, iface)?;
	Ok(true)
}

/// 确保存在 `dest=<zone>` 的 forwarding；不存在时补建 `src=lan`。
fn ensure_forwarding(uci: &mut Uci, dest: &str) -> Result<ForwardingStatus, String> {
	let pkg = uci.show("firewall")?;
	let existing = pkg
		.sections
		.iter()
		.filter(|s| s.type_ == "forwarding")
		.any(|s| s.get_str("dest") == Some(dest));
	if existing {
		return Ok(ForwardingStatus::Existing);
	}

	let name = uci.add_anonymous("firewall", "forwarding")?;
	uci.set(&format!("firewall.{name}.src"), "lan")?;
	uci.set(&format!("firewall.{name}.dest"), dest)?;
	Ok(ForwardingStatus::Added)
}

/// 把模组接口登记到承载 NAT 的上行区域。
///
/// 找不到区域时按脚本补建 `lan` / `wan` 与 `lan → wan` 转发；找到时只登记接口，
/// 不动既有 masq/forward 定义。所有改动在函数内 commit。
pub fn ensure_uplink_zone(
	uci: &mut Uci,
	iface4: &str,
	iface6: &str,
) -> Result<ZoneReport, String> {
	let pkg = uci.show("firewall")?;
	let found = find_uplink_zone(&pkg);
	let mut created = false;
	let mut changed = false;

	let zone = match found {
		Some(zone) => zone,
		None => {
			// 补 lan 区域：只有 wan 而没有 lan 时，内网流量无从转发。
			if !has_zone(&pkg, "lan") {
				let lan = uci.add_anonymous("firewall", "zone")?;
				uci.set(&format!("firewall.{lan}.name"), "lan")?;
				uci.set(&format!("firewall.{lan}.input"), "ACCEPT")?;
				uci.set(&format!("firewall.{lan}.output"), "ACCEPT")?;
				uci.set(&format!("firewall.{lan}.forward"), "ACCEPT")?;
				if uci
					.get("network.lan")
					.map(|v| v.is_some())
					.unwrap_or(false)
				{
					uci.set(&format!("firewall.{lan}.network"), "lan")?;
				}
			}

			let wan = uci.add_anonymous("firewall", "zone")?;
			uci.set(&format!("firewall.{wan}.name"), "wan")?;
			uci.set(&format!("firewall.{wan}.input"), "REJECT")?;
			uci.set(&format!("firewall.{wan}.output"), "ACCEPT")?;
			uci.set(&format!("firewall.{wan}.forward"), "DROP")?;
			uci.set(&format!("firewall.{wan}.masq"), "1")?;
			uci.set(&format!("firewall.{wan}.mtu_fix"), "1")?;
			uci.commit("firewall")?;
			created = true;
			changed = true;
			wan
		}
	};

	let zone_name = uci
		.get(&format!("firewall.{zone}.name"))?
		.and_then(|v| v.as_single().map(str::to_string))
		.filter(|v| !v.is_empty())
		.unwrap_or_else(|| "(未命名)".to_string());

	let mut report = ZoneReport {
		zone: zone.clone(),
		zone_name: zone_name.clone(),
		created,
		forwarding: None,
		added_ifaces: Vec::new(),
		masq_off: false,
		changed: false,
	};

	if created {
		let status = ensure_forwarding(uci, &zone_name);
		report.forwarding = Some(match status {
			Ok(status) => status,
			Err(err) => ForwardingStatus::Failed(err),
		});
	} else if uci
		.get(&format!("firewall.{zone}.masq"))?
		.and_then(|v| v.as_single().map(str::to_string))
		.as_deref()
		!= Some("1")
	{
		report.masq_off = true;
	}

	for iface in [iface4, iface6] {
		if zone_add_iface(uci, &zone, iface)? {
			report.added_ifaces.push(iface.to_string());
			changed = true;
		}
	}

	if changed {
		uci.commit("firewall")?;
		report.changed = true;
	}
	Ok(report)
}

/// 按 `RULE_NAMES` 删除旧规则并 commit。返回删除条数。
pub fn clean_rules(uci: &mut Uci) -> Result<usize, String> {
	let pkg = uci.show("firewall")?;
	let targets: Vec<String> = pkg
		.sections
		.iter()
		.filter(|s| s.type_ == "rule")
		.filter(|s| {
			s.get_str("name")
				.is_some_and(|name| RULE_NAMES.contains(&name))
		})
		.map(|s| s.name.clone())
		.collect();

	for name in &targets {
		uci.delete(&format!("firewall.{name}"))?;
	}
	uci.commit("firewall")?;
	Ok(targets.len())
}

/// 新建一条匿名规则并按给定字段顺序写入。
fn add_rule(uci: &mut Uci, fields: &[(&str, &str)]) -> Result<String, String> {
	let name = uci.add_anonymous("firewall", "rule")?;
	for (key, value) in fields {
		uci.set(&format!("firewall.{name}.{key}"), value)?;
	}
	Ok(fields[0].1.to_string())
}

/// 先清理旧规则，再按开关重建，最后 commit。
///
/// 字段与创建顺序照抄 `apply_firewall_rules`：
/// 1. `at_rpc_wan_allow`：只写 `src=lan`，不写 `dest/dest_ip`（fw4 会把它落到
///    input 链，目标天然是路由器本机；`dest_ip` 只接受字面 IP/CIDR）；
/// 2. `at_module_wan_allow` / `at_module_wan_block`：`src=wan, dest=*, dest_ip=管理口`；
/// 3. `at_module_restrict`：`src=*, dest=*`，REJECT 覆盖所有区域的转发。
pub fn apply_rules(uci: &mut Uci, options: &RuleOptions) -> Result<RulesReport, String> {
	let removed = clean_rules(uci)?;
	let mut added = Vec::new();

	if options.rpc_allow_wan {
		added.push(add_rule(
			uci,
			&[
				("name", "at_rpc_wan_allow"),
				("src", "lan"),
				("dest_port", &options.rpc_port),
				("proto", "tcp"),
				("target", "ACCEPT"),
				("enabled", "1"),
			],
		)?);
	}

	if options.module_allow_wan {
		added.push(add_rule(
			uci,
			&[
				("name", "at_module_wan_allow"),
				("src", "wan"),
				("dest", "*"),
				("dest_ip", &options.module_host),
				("dest_port", &options.module_port),
				("proto", "tcp"),
				("target", "ACCEPT"),
				("enabled", "1"),
			],
		)?);
	} else {
		added.push(add_rule(
			uci,
			&[
				("name", "at_module_wan_block"),
				("src", "wan"),
				("dest", "*"),
				("dest_ip", &options.module_host),
				("dest_port", &options.module_port),
				("proto", "tcp"),
				("target", "REJECT"),
				("enabled", "1"),
			],
		)?);
	}

	if options.restrict_module {
		added.push(add_rule(
			uci,
			&[
				("name", "at_module_restrict"),
				("src", "*"),
				("dest", "*"),
				("dest_ip", &options.module_host),
				("dest_port", &options.module_port),
				("proto", "tcp"),
				("target", "REJECT"),
				("enabled", "1"),
			],
		)?);
	}

	uci.commit("firewall")?;
	Ok(RulesReport { removed, added })
}

/// 调 fw4 的 `firewall.reload`。失败时返回带上下文的错误，调用方决定是否致命
/// （脚本里 reload 失败只忽略）。
pub fn reload_via_ubus_with(
	client: &mut UbusClient,
	timeout: Duration,
) -> Result<(), String> {
	client
		.call_with_timeout("firewall", "reload", None, timeout)
		.map(|_| ())
		.map_err(|e| format!("调用 firewall.reload 失败: {e}"))
}

/// 连接默认 ubusd 并 reload，超时 10 秒（对齐 `timeout 10 /etc/init.d/firewall reload`）。
pub fn reload_via_ubus() -> Result<(), String> {
	let mut client =
		UbusClient::connect().map_err(|e| format!("连接 ubusd 失败: {e}"))?;
	reload_via_ubus_with(&mut client, Duration::from_secs(10))
}

/// 启动流程：读配置 → 登记区域 → 重建规则 → reload。
///
/// 这是 `post_start` 里 `ensure_firewall_zone` + `apply_firewall_rules` 的等价组合。
/// 任何一步的 UCI 错误都向上返回；reload 失败不致命，记入 `reload_error` 并打警告。
pub fn apply_startup(iface4: &str, iface6: &str) -> Result<StartupReport, String> {
	let mut uci = Uci::new()?;
	let options = load_rule_options(&mut uci)?;
	let zone = ensure_uplink_zone(&mut uci, iface4, iface6)?;
	if zone.created {
		log_info!("未找到带 NAT 的上行防火墙区域，已创建 {} 区域", zone.zone_name);
	}
	if let Some(ForwardingStatus::Added) = zone.forwarding {
		log_info!("已补上 lan → {} 转发", zone.zone_name);
	}
	if let Some(ForwardingStatus::Failed(err)) = &zone.forwarding {
		log_warn!("警告：lan → {} 转发补建失败（{}），内网可能仍无法上网", zone.zone_name, err);
	}
	if zone.masq_off {
		log_warn!(
			"注意：上行区域 {} 未开启 masq；若内网无法上网，请确认是否需要源地址转换",
			zone.zone_name
		);
	}
	for iface in &zone.added_ifaces {
		log_info!("已将 {} 登记到防火墙区域 {}", iface, zone.zone_name);
	}

	let rules = apply_rules(&mut uci, &options)?;
	let reload_error = match reload_via_ubus() {
		Ok(()) => None,
		Err(err) => {
			log_warn!("防火墙规则已落盘，但 reload 失败：{err}");
			Some(err)
		}
	};
	Ok(StartupReport {
		zone,
		rules,
		reload_error,
	})
}

/// 停止流程：清理本插件规则并 reload。
pub fn cleanup_and_reload() -> Result<usize, String> {
	let mut uci = Uci::new()?;
	let removed = clean_rules(&mut uci)?;
	if let Err(err) = reload_via_ubus() {
		log_warn!("防火墙规则已清理，但 reload 失败：{err}");
	}
	Ok(removed)
}

/// 测试用：把防火墙配置正文解析成 `Package`。
#[cfg(test)]
trait ParsePackage {
	fn parse_package(&self) -> Package;
}

#[cfg(test)]
impl ParsePackage for str {
	fn parse_package(&self) -> Package {
		let tmp = crate::system::test_support::TempDir::new().unwrap();
		let dir = tmp.join("config");
		std::fs::create_dir_all(&dir).unwrap();
		std::fs::write(dir.join("firewall"), self).unwrap();
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.show("firewall").unwrap()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;
	use crate::system::uci::Value;
	use std::path::{Path, PathBuf};

	const EMPTY_FIREWALL: &str = "";
	const NETWORK_LAN: &str = "config interface 'lan'\n\toption proto 'static'\n";
	const NETWORK_BOTH: &str = "config interface 'lan'\n\toption proto 'static'\n\
\nconfig interface 'MT5700M'\n\toption proto 'dhcp'\n\
\nconfig interface 'MT5700Mv6'\n\toption proto 'dhcpv6'\n";

	fn confdir(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
		let tmp = crate::system::test_support::TempDir::new().unwrap();
		let dir = tmp.join("config");
		std::fs::create_dir_all(&dir).unwrap();
		for (name, body) in files {
			std::fs::write(dir.join(name), body).unwrap();
		}
		(tmp, dir)
	}

	fn read(dir: &Path, name: &str) -> String {
		std::fs::read_to_string(dir.join(name)).unwrap_or_default()
	}

	fn rule<'a>(pkg: &'a Package, name: &str) -> Option<&'a Section> {
		pkg.sections
			.iter()
			.find(|s| s.type_ == "rule" && s.get_str("name") == Some(name))
	}

	#[test]
	fn uplink_zone_prefers_name_then_upstream_then_any_masq() {
		// 1) 名字 wan 最高优先，即使没有 masq。
		let pkg = "\
config zone 'lan'\n\toption name 'lan'\n\tlist network 'lan'\n\
\nconfig zone 'up'\n\toption name 'up'\n\toption masq '1'\n\tlist network 'pppoe0'\n\
\nconfig zone 'realwan'\n\toption name 'wan'\n\toption masq '0'\n"
			.parse_package();
		assert_eq!(find_uplink_zone(&pkg).as_deref(), Some("realwan"));

		// 2) 没有 wan：masq=1 且登记现成上行口的优先。
		let pkg = "\
config zone 'lan'\n\toption name 'lan'\n\tlist network 'lan'\n\
\nconfig zone 'fallback'\n\toption name 'fallback'\n\toption masq '1'\n\tlist network 'br0'\n\
\nconfig zone 'up'\n\toption name 'up'\n\toption masq '1'\n\tlist network 'usb0'\n"
			.parse_package();
		assert_eq!(find_uplink_zone(&pkg).as_deref(), Some("up"));

		// 3) 只有任意 masq=1 时退到它。
		let pkg = "\
config zone 'a'\n\toption name 'a'\n\
\nconfig zone 'b'\n\toption name 'b'\n\toption masq '1'\n"
			.parse_package();
		assert_eq!(find_uplink_zone(&pkg).as_deref(), Some("b"));

		// 4) 一个都没有。
		let pkg = "config zone 'a'\n\toption name 'a'\n".parse_package();
		assert_eq!(find_uplink_zone(&pkg), None);
	}

	#[test]
	fn creates_lan_and_wan_zone_with_forwarding() {
		let (_tmp, dir) = confdir(&[("firewall", EMPTY_FIREWALL), ("network", NETWORK_BOTH)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let report = ensure_uplink_zone(&mut uci, "MT5700M", "MT5700Mv6").unwrap();

		assert!(report.created);
		assert_eq!(report.zone_name, "wan");
		assert_eq!(report.forwarding, Some(ForwardingStatus::Added));
		assert_eq!(
			report.added_ifaces,
			vec!["MT5700M".to_string(), "MT5700Mv6".to_string()]
		);
		assert!(report.changed);

		let show = uci.show_text("firewall").unwrap();
		let expected = "\
firewall.@zone[0]=zone
firewall.@zone[0].name='lan'
firewall.@zone[0].input='ACCEPT'
firewall.@zone[0].output='ACCEPT'
firewall.@zone[0].forward='ACCEPT'
firewall.@zone[0].network='lan'
firewall.@zone[1]=zone
firewall.@zone[1].name='wan'
firewall.@zone[1].input='REJECT'
firewall.@zone[1].output='ACCEPT'
firewall.@zone[1].forward='DROP'
firewall.@zone[1].masq='1'
firewall.@zone[1].mtu_fix='1'
firewall.@zone[1].network='MT5700M' 'MT5700Mv6'
firewall.@forwarding[0]=forwarding
firewall.@forwarding[0].src='lan'
firewall.@forwarding[0].dest='wan'
";
		assert_eq!(show, expected);

		// 落盘后的正文必须是匿名段（不出现段名）。
		let text = read(&dir, "firewall");
		assert!(!text.contains("config zone '"), "匿名段不得写段名: {text}");
		assert!(text.contains("config zone\n\toption name 'lan'"), "{text}");
	}

	#[test]
	fn existing_wan_zone_only_gets_missing_iface_and_no_commit() {
		let firewall = "\
config zone 'wan'
\toption name 'wan'
\toption masq '1'
\tlist network 'MT5700M'
";
		let (_tmp, dir) = confdir(&[("firewall", firewall), ("network", NETWORK_BOTH)]);
		let before = read(&dir, "firewall");
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let report = ensure_uplink_zone(&mut uci, "MT5700M", "MT5700Mv6").unwrap();

		assert!(!report.created);
		assert_eq!(report.zone_name, "wan");
		assert_eq!(report.added_ifaces, vec!["MT5700Mv6".to_string()]);
		assert!(report.changed);
		assert!(!report.masq_off);
		let after = read(&dir, "firewall");
		assert!(after.contains("list network 'MT5700M'\n\tlist network 'MT5700Mv6'"), "{after}");
		assert_ne!(before, after);

		// 再跑一次：接口都在列表里，不应再产生任何改动。
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let again = ensure_uplink_zone(&mut uci, "MT5700M", "MT5700Mv6").unwrap();
		assert!(again.added_ifaces.is_empty());
		assert!(!again.changed);
		assert_eq!(read(&dir, "firewall"), after);
	}

	#[test]
	fn existing_zone_without_masq_only_warns() {
		let firewall = "\
config zone 'wan'
\toption name 'wan'
\toption masq '0'
";
		let (_tmp, dir) = confdir(&[("firewall", firewall), ("network", NETWORK_LAN)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let report = ensure_uplink_zone(&mut uci, "MT5700M", "").unwrap();

		assert!(report.masq_off);
		assert!(report.added_ifaces.is_empty(), "network 里没有 MT5700M，应跳过");
		assert!(!report.changed);
		let text = read(&dir, "firewall");
		assert!(text.contains("option masq '0'"), "不得擅自改写 masq: {text}");
	}

	#[test]
	fn iface_absent_from_network_package_is_skipped() {
		let firewall = "config zone 'wan'\n\toption name 'wan'\n\toption masq '1'\n";
		let (_tmp, dir) = confdir(&[("firewall", firewall), ("network", NETWORK_LAN)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let report = ensure_uplink_zone(&mut uci, "MT5700M", "").unwrap();
		assert!(report.added_ifaces.is_empty());
		assert!(!report.changed);
	}

	#[test]
	fn clean_and_rebuild_rules_in_script_order() {
		let firewall = "\
config rule 'stale'
\toption name 'at_module_wan_block'
\toption src 'wan'
\nconfig rule 'keep'
\toption name 'someone_else'
";
		let config = "\
config mt5700d 'config'
\toption network_allow_wan '1'
\toption network_restrict_access '1'
\toption network_host '192.168.9.9'
\toption network_port '20888'
\toption websocket_allow_wan '1'
\toption websocket_port '9999'
";
		let (_tmp, dir) = confdir(&[("firewall", firewall), ("mt5700d", config)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let options = load_rule_options(&mut uci).unwrap();
		assert!(options.module_allow_wan);
		assert!(options.restrict_module);
		assert!(options.rpc_allow_wan);
		assert_eq!(options.module_host, "192.168.9.9");
		assert_eq!(options.module_port, "20888");
		assert_eq!(options.rpc_port, "9999");

		let report = apply_rules(&mut uci, &options).unwrap();
		assert_eq!(report.removed, 1);
		assert_eq!(
			report.added,
			vec![
				"at_rpc_wan_allow".to_string(),
				"at_module_wan_allow".to_string(),
				"at_module_restrict".to_string()
			]
		);

		let pkg = uci.show("firewall").unwrap();
		assert!(rule(&pkg, "at_module_wan_block").is_none());
		assert!(rule(&pkg, "someone_else").is_some(), "非本插件规则不得误删");

		let rpc = rule(&pkg, "at_rpc_wan_allow").expect("rpc 规则");
		assert_eq!(rpc.get_str("src"), Some("lan"));
		assert_eq!(rpc.get_str("dest_port"), Some("9999"));
		assert_eq!(rpc.get_str("proto"), Some("tcp"));
		assert_eq!(rpc.get_str("target"), Some("ACCEPT"));
		assert_eq!(rpc.get_str("enabled"), Some("1"));
		assert_eq!(rpc.get_str("dest"), None, "RPC 规则不写 dest");
		assert_eq!(rpc.get_str("dest_ip"), None, "RPC 规则不写 dest_ip");

		let allow = rule(&pkg, "at_module_wan_allow").expect("放行规则");
		assert_eq!(allow.get_str("src"), Some("wan"));
		assert_eq!(allow.get_str("dest"), Some("*"));
		assert_eq!(allow.get_str("dest_ip"), Some("192.168.9.9"));
		assert_eq!(allow.get_str("dest_port"), Some("20888"));
		assert_eq!(allow.get_str("target"), Some("ACCEPT"));

		let restrict = rule(&pkg, "at_module_restrict").expect("限制规则");
		assert_eq!(restrict.get_str("src"), Some("*"));
		assert_eq!(restrict.get_str("dest"), Some("*"));
		assert_eq!(restrict.get_str("target"), Some("REJECT"));
	}

	#[test]
	fn default_options_block_module_and_do_not_allow_rpc() {
		let (_tmp, dir) = confdir(&[
			("firewall", EMPTY_FIREWALL),
			("mt5700d", "config mt5700d 'config'\n"),
		]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let options = load_rule_options(&mut uci).unwrap();
		assert_eq!(options, RuleOptions::default());

		let report = apply_rules(&mut uci, &options).unwrap();
		assert_eq!(report.removed, 0);
		assert_eq!(report.added, vec!["at_module_wan_block".to_string()]);

		let pkg = uci.show("firewall").unwrap();
		assert!(rule(&pkg, "at_module_wan_allow").is_none());
		assert!(rule(&pkg, "at_rpc_wan_allow").is_none());
		assert!(rule(&pkg, "at_module_restrict").is_none());
		let block = rule(&pkg, "at_module_wan_block").expect("默认拒绝规则");
		assert_eq!(block.get_str("dest_ip"), Some("192.168.8.1"));
		assert_eq!(block.get_str("dest_port"), Some("20249"));
		assert_eq!(block.get_str("target"), Some("REJECT"));
	}

	#[test]
	fn config_bool_matches_openwrt_sets() {
		for value in ["1", "on", "true", "yes", "enabled"] {
			assert!(config_bool_value(value), "{value} 应为真");
		}
		for value in ["0", "off", "false", "no", "disabled", "2", "", "TRUE"] {
			assert!(!config_bool_value(value), "{value} 应为假");
		}
	}

	/// 构造只含一个选项的段，复用 `config_bool` 的取值路径。
	fn config_bool_value(value: &str) -> bool {
		let section = Section {
			name: "config".to_string(),
			type_: "mt5700d".to_string(),
			anonymous: false,
			options: vec![("flag".to_string(), Value::Single(value.to_string()))],
		};
		config_bool(&section, "flag", false)
	}

	#[test]
	fn reload_calls_firewall_object_method() {
		use ::ubus::{BlobAttrId, BlobBuilder, BlobTag, UbusCmdType, UbusMsgHeader, UbusMsgVersion};
		use std::io::{Read, Write};
		use std::os::unix::net::UnixListener;
		use std::time::Instant;

		const HELLO: &[u8] = &[
			0x00, 0x00, 0x00, 0x00, 0x2e, 0xb8, 0x63, 0xdb, 0x00, 0x00, 0x00, 0x04,
		];

		fn read_msg(
			stream: &mut std::os::unix::net::UnixStream,
		) -> Option<(UbusMsgHeader, Vec<u8>)> {
			let mut prefix = [0u8; UbusMsgHeader::SIZE + BlobTag::SIZE];
			stream.read_exact(&mut prefix).ok()?;
			let header = UbusMsgHeader::from_bytes(
				prefix[..UbusMsgHeader::SIZE].try_into().ok()?,
			);
			let tag = BlobTag::from_bytes(
				prefix[UbusMsgHeader::SIZE..].try_into().ok()?,
			);
			let mut attrs = vec![0u8; tag.inner_len()];
			stream.read_exact(&mut attrs).ok()?;
			Some((header, attrs))
		}

		fn write_msg(
			stream: &mut std::os::unix::net::UnixStream,
			header: UbusMsgHeader,
			attrs: &[u8],
		) {
			let tag = BlobTag::new(0, BlobTag::SIZE + attrs.len(), false).expect("tag");
			let _ = stream.write_all(&header.to_bytes());
			let _ = stream.write_all(&tag.to_bytes());
			let _ = stream.write_all(attrs);
		}

		/// STATUS 帧必须带 status 属性，空 blob 会被客户端判为无效。
		fn write_status(stream: &mut std::os::unix::net::UnixStream, seq: ::ubus::BEu16, peer: u32) {
			let mut buf = [0u8; 32];
			let mut builder = BlobBuilder::from_bytes(&mut buf);
			builder
				.push_u32(BlobAttrId::STATUS.value(), 0)
				.expect("status");
			let len = builder.len();
			write_msg(
				stream,
				UbusMsgHeader {
					version: UbusMsgVersion::CURRENT,
					cmd_type: UbusCmdType::STATUS,
					sequence: seq,
					peer: peer.into(),
				},
				&buf[..len],
			);
		}

		let tmp = TempDir::new().unwrap();
		let socket = tmp.join("ubus.sock");
		let listener = UnixListener::bind(&socket).expect("bind");
		let server = std::thread::spawn(move || {
			let (mut stream, _) = listener.accept().expect("accept");
			let _ = stream.write_all(HELLO);

			// LOOKUP firewall → OBJID 42
			let Some((lookup, _)) = read_msg(&mut stream) else {
				return;
			};
			let mut buf = [0u8; 32];
			let mut builder = BlobBuilder::from_bytes(&mut buf);
			builder
				.push_u32(BlobAttrId::OBJID.value(), 42)
				.expect("objid");
			let len = builder.len();
			write_msg(
				&mut stream,
				UbusMsgHeader {
					version: UbusMsgVersion::CURRENT,
					cmd_type: UbusCmdType::DATA,
					sequence: lookup.sequence,
					peer: 42u32.into(),
				},
				&buf[..len],
			);
			write_status(&mut stream, lookup.sequence, 0);

			// INVOKE firewall.reload：必须带 METHOD='reload'，参数为空。
			let Some((invoke, attrs)) = read_msg(&mut stream) else {
				return;
			};
			assert_eq!(invoke.cmd_type, UbusCmdType::INVOKE);
			let mut method = None;
			for attr in ::ubus::BlobIter::<::ubus::UbusMsgAttr>::new(&attrs) {
				if let ::ubus::UbusMsgAttr::Method(name) = attr {
					method = Some(name.to_string());
				}
			}
			assert_eq!(method.as_deref(), Some("reload"));

			// fw4 reload 无返回值，ubus 上表现为空对象 + STATUS OK。
			let payload = ::ubus::json_to_blob("{}").expect("empty object blob");
			let mut data_buf = [0u8; 64];
			let mut data_builder = BlobBuilder::from_bytes(&mut data_buf);
			data_builder
				.push_slice(BlobAttrId::DATA.value(), &payload)
				.expect("data attr");
			let data_len = data_builder.len();
			write_msg(
				&mut stream,
				UbusMsgHeader {
					version: UbusMsgVersion::CURRENT,
					cmd_type: UbusCmdType::DATA,
					sequence: invoke.sequence,
					peer: 42u32.into(),
				},
				&data_buf[..data_len],
			);
			write_status(&mut stream, invoke.sequence, 0);
			let _ = stream.write_all(&[]);
		});

		let mut client = UbusClient::connect_path(&socket).expect("connect");
		let started = Instant::now();
		reload_via_ubus_with(&mut client, Duration::from_secs(2)).expect("reload ok");
		assert!(started.elapsed() < Duration::from_secs(5));
		server.join().expect("fake ubusd");
	}
}

