// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 网络接口选择与 sysfs 只读辅助。
//!
//! 本模块不修改 network/firewall 配置，也不直接执行 ifup/ifdown。
//! UCI 配置通过 [`crate::system::uci`] 读取；需要让 netifd 执行的动作由
//! 调用方经 ubus 发起。rtnetlink 状态查询与事件监听见 `route.rs`（仅 Linux）。
//!
//! 这里同时保留两类接口解析：
//! - 流量统计需要的多跳 `@别名` 解析与 WAN/LAN 物理网卡判定；
//! - init.d `resolve_ifaces` 的单跳设备名解析、USB 直绑接口反查和 v4/v6 选择。
//!
//! 所有纯文本函数都不依赖宿主路径，Windows 上也能运行同一套测试。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// `section -> option -> values`，由 `uci show <pkg>` 文本解析而来。
pub type UciShow = HashMap<String, HashMap<String, Vec<String>>>;

/// 模组 IPv4 接口的出厂默认逻辑名（不是物理网卡名）。
pub const DEFAULT_IFACE_4G: &str = "MT5700M";
/// 模组 IPv6 承载接口的出厂默认逻辑名。
pub const DEFAULT_IFACE_6G: &str = "MT5700Mv6";

const NET_CLASS_ROOT: &str = "/sys/class/net";
const MAX_ALIAS_HOPS: usize = 4;

/// 解析 `uci show` 取值：标量 `'eth2'`、列表 `'a' 'b'` 都还原成逐项 token。
pub fn uci_values(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = raw
        .split('\'')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, s)| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if out.is_empty() && !raw.contains('\'') {
        // 少数版本对标量值不带引号，按空白取首项即可。
        // 带引号的空值（`key=''`）不能走这条兜底，否则会取出字面量 "''"。
        if let Some(v) = raw.split_whitespace().next() {
            out.push(v.to_string());
        }
    }
    out
}

/// 解析整份 `uci show` 文本。
///
/// `network.foo=interface` 这类段声明也会插入空 section，使调用方能够区分
/// “段存在但暂时没有选项”和“段不存在”（等价于 `uci -q get network.foo`）。
pub fn parse_uci_show(text: &str) -> UciShow {
    let mut out = UciShow::new();
    for line in text.lines() {
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let mut parts = key.splitn(3, '.');
        let (Some(_pkg), Some(section)) = (parts.next(), parts.next()) else {
            continue;
        };
        let options = out.entry(section.to_string()).or_default();
        let Some(option) = parts.next() else {
            continue;
        };
        options.insert(option.to_string(), uci_values(raw));
    }
    out
}

/// 按 `uci show network` 中的声明顺序列出接口段。
///
/// Shell 原实现用 `uci show network | sed` 逐行枚举，再在循环中逐个 `uci get`。
/// 自动选择接口时“取第一个”依赖这个顺序，因此不能用 HashMap 的无序迭代替代。
pub fn interface_names_in_order(net_text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in net_text.lines() {
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        if raw.trim() != "interface" {
            continue;
        }
        let mut parts = key.splitn(3, '.');
        if parts.next() != Some("network") {
            continue;
        }
        let Some(section) = parts.next() else {
            continue;
        };
        if parts.next().is_some() || section.is_empty() {
            continue;
        }
        if !out.iter().any(|name| name == section) {
            out.push(section.to_string());
        }
    }
    out
}

/// 取某个 section 的标量/列表首值。
pub fn first_value<'a>(cfg: &'a UciShow, section: &str, option: &str) -> Option<&'a str> {
    cfg.get(section)?
        .get(option)?
        .first()
        .map(String::as_str)
}

/// 取接口的 `device`，兼容旧版 `ifname`。
pub fn configured_device<'a>(cfg: &'a UciShow, iface: &str) -> Option<&'a str> {
    first_value(cfg, iface, "device").or_else(|| first_value(cfg, iface, "ifname"))
}

/// 防火墙区域的成员逻辑接口，顺序稳定、去重。
///
/// 一个具名 zone 可能对应多个 section（异常配置或重复 zone），与 init.d 的
/// 遍历语义一致：合并所有 `name=<zone>` section 的 `network` 列表。
pub fn zone_ifaces(cfg: &UciShow, zone: &str) -> Vec<String> {
    let mut sections: Vec<&String> = cfg
        .iter()
        .filter(|(_, opts)| first_value_from_options(opts, "name") == Some(zone))
        .map(|(sec, _)| sec)
        .collect();
    sections.sort();

    let mut out = Vec::new();
    for sec in sections {
        if let Some(list) = cfg.get(sec).and_then(|o| o.get("network")) {
            for name in list {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
        }
    }
    out
}

fn first_value_from_options<'a>(
    opts: &'a HashMap<String, Vec<String>>,
    option: &str,
) -> Option<&'a str> {
    opts.get(option)?.first().map(String::as_str)
}

/// 逻辑接口 → 物理网卡；`@alias` 递归解析（最多 4 层，防配置成环）。
///
/// 这是流量统计使用的多跳版本。init.d 的 `iface_device_name` 只跟随一层，
/// 两者不能混用，否则异常配置下日志展示语义会变化。
pub fn resolve_netdev(iface: &str, net: &UciShow) -> Option<String> {
    let mut cur = iface.to_string();
    for _ in 0..MAX_ALIAS_HOPS {
        let dev = configured_device(net, &cur)?;
        if let Some(alias) = dev.strip_prefix('@') {
            if alias.is_empty() {
                return None;
            }
            cur = alias.to_string();
            continue;
        }
        return Some(dev.to_string());
    }
    None
}

/// init.d `iface_device_name` 的单跳 `@引用` 语义。
///
/// 配置缺失或引用后仍无设备时，回退到已探测到的 USB 模组网卡；
/// `usb` 由调用方传入，避免每个接口重复扫描 sysfs。
pub fn iface_device_name(iface: &str, net: &UciShow, usb: Option<&str>) -> String {
    let dev = configured_device(net, iface).unwrap_or("");
    let dev = if let Some(reference) = dev.strip_prefix('@') {
        configured_device(net, reference).unwrap_or("")
    } else {
        dev
    };
    if dev.is_empty() {
        usb.unwrap_or("").to_string()
    } else {
        dev.to_string()
    }
}

/// 设备是否被“非 LAN 区域”的 network 接口绑定（流量统计兜底判据）。
pub fn bound_outside_lan(net: &UciShow, netdev: &str, lan_ifaces: &[String]) -> bool {
    net.iter().any(|(section, opts)| {
        if lan_ifaces.contains(section) {
            return false;
        }
        opts.get("device")
            .or_else(|| opts.get("ifname"))
            .map(|v| v.iter().any(|d| d == netdev))
            .unwrap_or(false)
    })
}

/// 直接绑定指定物理网卡的接口，按 network 配置声明顺序返回。
///
/// 不跟随 `@别名`；这正是 `modem_direct_ifaces` 与 `alias_ifaces_of` 的区别。
pub fn direct_ifaces_for_device(net_text: &str, net: &UciShow, dev: &str) -> Vec<String> {
    interface_names_in_order(net_text)
        .into_iter()
        .filter(|section| configured_device(net, section) == Some(dev))
        .collect()
}

/// 经 `@<parent>` 引用 parent 的接口，按 network 配置声明顺序返回并去重。
pub fn alias_ifaces_of(net_text: &str, net: &UciShow, parent: &str) -> Vec<String> {
    let reference = format!("@{parent}");
    let mut out = Vec::new();
    for section in interface_names_in_order(net_text) {
        if configured_device(net, &section) == Some(reference.as_str())
            && !out.contains(&section)
        {
            out.push(section);
        }
    }
    out
}

/// `$iface` 是否登记在 `name='wan'` 的防火墙区域。
///
/// 防火墙里根本没有 wan 区域时放行（避免配置异常导致 DNS 完全不下发）；
/// 存在一个或多个 wan zone 时，只要任一 zone 的 network 列表包含该接口即通过。
pub fn iface_in_wan_zone(firewall: &UciShow, iface: &str) -> bool {
    let mut found_zone = false;
    for opts in firewall.values() {
        if first_value_from_options(opts, "name") != Some("wan") {
            continue;
        }
        found_zone = true;
        if opts
            .get("network")
            .map(|members| members.iter().any(|name| name == iface))
            .unwrap_or(false)
        {
            return true;
        }
    }
    !found_zone
}

/// `dns_direct_ifaces`：USB 模组网卡 + 直绑接口 + WAN 区域归属。
///
/// `usb == None` 时与 Shell 的 `detect_usb_netdev || return 0` 一致，返回空。
pub fn dns_direct_ifaces(
    net_text: &str,
    net: &UciShow,
    firewall: &UciShow,
    usb: Option<&str>,
) -> Vec<String> {
    let Some(usb) = usb else {
        return Vec::new();
    };
    direct_ifaces_for_device(net_text, net, usb)
        .into_iter()
        .filter(|iface| iface_in_wan_zone(firewall, iface))
        .collect()
}

/// 接口逻辑名只允许 `[A-Za-z0-9_]`，防止拼进 UCI 路径。
pub fn valid_iface_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `resolve_ifaces` 的选择结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInterfaces {
    pub v4: String,
    /// 空字符串表示 `none`，不处理 IPv6。
    pub v6: String,
    /// 非法配置值回退 auto 时产生的警告，由调用方写入系统日志。
    pub warnings: Vec<String>,
}

/// 自动选择失败：USB 网卡尚未枚举，且默认 v4 接口段也不存在。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModemNotReady;

/// 按 init.d `resolve_ifaces` 的语义解析 v4/v6 承载接口。
///
/// `v4_setting` / `v6_setting` 为原始 UCI 值；空值按 `auto`。`v6=none`
/// 表示禁用。`net_text` 必须是同一份 `network` 配置的 `uci show` 文本，
/// 以保留接口段顺序；`usb` 是已经探测到的 USB 物理网卡。
pub fn resolve_ifaces(
    v4_setting: &str,
    v6_setting: &str,
    net_text: &str,
    net: &UciShow,
    firewall: &UciShow,
    usb: Option<&str>,
) -> Result<ResolvedInterfaces, ModemNotReady> {
    let mut warnings = Vec::new();
    let mut v4_setting = if v4_setting.is_empty() { "auto" } else { v4_setting }.to_string();
    let mut v6_setting = if v6_setting.is_empty() { "auto" } else { v6_setting }.to_string();

    if v4_setting != "auto" && !valid_iface_name(&v4_setting) {
        warnings.push(format!(
            "iface_v4='{v4_setting}' 不是合法的接口名，按自动扫描处理"
        ));
        v4_setting = "auto".to_string();
    }
    if v6_setting != "auto" && v6_setting != "none" && !valid_iface_name(&v6_setting) {
        warnings.push(format!(
            "iface_v6='{v6_setting}' 不是合法的接口名，按自动处理"
        ));
        v6_setting = "auto".to_string();
    }

    let v4_auto = v4_setting == "auto";
    let v4 = if v4_auto {
        let mut direct = dns_direct_ifaces(net_text, net, firewall, usb);
        if direct.is_empty() {
            if let Some(usb) = usb {
                direct = direct_ifaces_for_device(net_text, net, usb);
            }
        }
        if let Some(found) = direct.first() {
            found.clone()
        } else if usb.is_some() || net.contains_key(DEFAULT_IFACE_4G) {
            // USB 已枚举但还没有逻辑接口：等待创建默认接口。
            // USB 未枚举但默认段已存在：同样沿用默认名继续处理 v6。
            DEFAULT_IFACE_4G.to_string()
        } else {
            return Err(ModemNotReady);
        }
    } else {
        v4_setting.clone()
    };

    let v6 = match v6_setting.as_str() {
        "none" => String::new(),
        "auto" => {
            let aliases = alias_ifaces_of(net_text, net, &v4);
            if let Some(found) = aliases.first() {
                found.clone()
            } else if v4 == DEFAULT_IFACE_4G {
                DEFAULT_IFACE_6G.to_string()
            } else {
                format!("{v4}v6")
            }
        }
        _ => v6_setting,
    };

    Ok(ResolvedInterfaces { v4, v6, warnings })
}

/// 判断 netifd `interface.<iface> status` 是否已经拿到 v4/v6 地址。
///
/// 不能用 `up=true` 代替：DHCP 请求中或失败重试时接口仍可能是 up。
/// Shell 判据是多行 JSON 去换行后，地址数组中至少有一个对象；这里直接按
/// 结构化 JSON 判定，避免美化输出与正则跨行问题。
pub fn netifd_has_address(status: &serde_json::Value) -> bool {
    ["ipv4-address", "ipv6-address"].iter().any(|field| {
        status
            .get(*field)
            .and_then(serde_json::Value::as_array)
            .map(|addresses| addresses.iter().any(|entry| entry.is_object()))
            .unwrap_or(false)
    })
}

/// 解析 `ifstatus`/ubus 返回文本并判断是否有地址；非法 JSON 返回错误。
pub fn parse_netifd_has_address(text: &str) -> Result<bool, serde_json::Error> {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|status| netifd_has_address(&status))
}

/// 在指定 `/sys/class/net` 根目录下探测 USB 模组网卡。
///
/// 只排除 `lo` 与 `br-*`，不写死 eth0/eth1/usb0；按名称排序后取第一个
/// 设备真实路径包含 `usb` 的网卡，与 init.d 的遍历口径一致。
pub fn detect_usb_netdev_at(root: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != "lo" && !name.starts_with("br-"))
        .collect();
    names.sort();
    names.into_iter().find(|name| {
        std::fs::canonicalize(root.join(name).join("device"))
            .map(|path| path.to_string_lossy().contains("usb"))
            .unwrap_or(false)
    })
}

/// 生产环境的 USB 网卡探测入口。
pub fn usb_netdev() -> Option<String> {
    detect_usb_netdev_at(&PathBuf::from(NET_CLASS_ROOT))
}

/// 拒绝路径穿越；Linux 网卡名可含点、冒号和连字符，不能简单套用 UCI
/// 逻辑接口名的 `[A-Za-z0-9_]` 规则。
pub fn valid_netdev_name(dev: &str) -> bool {
    !dev.is_empty()
        && dev != "."
        && dev != ".."
        && !dev.contains(['/', '\0'])
        && !Path::new(dev).is_absolute()
}

/// 网卡是否存在且指定计数器可读。
pub fn netdev_counter_usable_at(root: &Path, dev: &str) -> bool {
    valid_netdev_name(dev) && root.join(dev).join("statistics/rx_bytes").exists()
}

/// 读取 `/sys/class/net/<dev>/statistics/<field>` 的 u64 计数值。
pub fn read_netdev_counter_at(root: &Path, dev: &str, field: &str) -> Option<u64> {
    // field 只允许内部固定的 rx_bytes/tx_bytes；设备名拒绝路径分隔符，
    // 避免 UCI 异常值把读取带到 /sys/class/net 之外。
    if !valid_netdev_name(dev)
        || field.is_empty()
        || !field.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    let raw = std::fs::read_to_string(root.join(dev).join("statistics").join(field)).ok()?;
    raw.trim().parse::<u64>().ok()
}

/// 生产环境的计数器根目录。
pub fn net_class_root() -> PathBuf {
    PathBuf::from(NET_CLASS_ROOT)
}

/// 供流量统计复用的 LAN 设备集合。
pub fn lan_devices(net: &UciShow, lan_ifaces: &[String]) -> HashSet<String> {
    lan_ifaces
        .iter()
        .filter_map(|iface| resolve_netdev(iface, net))
        .collect()
}

/// 设备侧读取 `network` / `firewall` 配置。
///
/// 返回 `(show_text, parsed)`，使调用方仍能按 `uci show` 的声明顺序选择
/// 第一个接口。这里直接解析 show 文本而不是 package 的内部匿名段名：
/// `interface_names_in_order` 与 `configured_device` 必须共同使用
/// `@interface[N]` 这一套 UCI 扩展键。读取失败时返回错误，而不是把
/// “UCI 不存在/解析失败”伪装成空配置。
pub fn load_network_config() -> Result<(String, UciShow), String> {
    let mut uci = crate::system::uci::Uci::new()?;
    let text = uci.show_text("network")?;
    let parsed = parse_uci_show(&text);
    Ok((text, parsed))
}

pub fn load_firewall_config() -> Result<UciShow, String> {
    let mut uci = crate::system::uci::Uci::new()?;
    let text = uci.show_text("firewall")?;
    Ok(parse_uci_show(&text))
}

/// 一次读取并解析接口选择所需的 UCI 配置与 USB 网卡。
///
/// 必须在阻塞线程中调用。`network` 读取失败直接返回；`firewall` 缺失时
/// 按“没有 wan 区域则放行”的 Shell 语义使用空配置。
pub fn load_interface_context() -> Result<InterfaceContext, String> {
    let (net_text, net) = load_network_config()?;
    let firewall = load_firewall_config().unwrap_or_default();
    let usb = usb_netdev();
    Ok(InterfaceContext {
        net_text,
        net,
        firewall,
        usb,
    })
}

/// 接口选择的设备侧输入快照。
#[derive(Debug)]
pub struct InterfaceContext {
    pub net_text: String,
    pub net: UciShow,
    pub firewall: UciShow,
    pub usb: Option<String>,
}

impl InterfaceContext {
    /// 使用 `mt5700d.config.iface_v4/v6` 的当前值解析接口。
    pub fn resolve_defaults(&self) -> Result<ResolvedInterfaces, String> {
        let mut uci = crate::system::uci::Uci::new()?;
        let v4 = uci
            .get("mt5700d.config.iface_v4")?
            .and_then(|value| value.as_single().map(str::to_string))
            .unwrap_or_default();
        let v6 = uci
            .get("mt5700d.config.iface_v6")?
            .and_then(|value| value.as_single().map(str::to_string))
            .unwrap_or_default();
        resolve_ifaces(
            &v4,
            &v6,
            &self.net_text,
            &self.net,
            &self.firewall,
            self.usb.as_deref(),
        )
        .map_err(|_| "模组网口尚未枚举，且默认 MT5700M 接口不存在".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: &str = "network.lan=interface\n\
        network.lan.device='br-lan'\n\
        network.wan=interface\n\
        network.wan.device='eth1'\n\
        network.wan6=interface\n\
        network.wan6.device='@wan'\n\
        network.MT5700M=interface\n\
        network.MT5700M.device='eth2'\n\
        network.MT5700Mv6=interface\n\
        network.MT5700Mv6.device='@MT5700M'\n";

    const FW: &str = "firewall.@zone[0]=zone\n\
        firewall.@zone[0].name='lan'\n\
        firewall.@zone[0].network='lan'\n\
        firewall.@zone[1]=zone\n\
        firewall.@zone[1].name='wan'\n\
        firewall.@zone[1].network='MT5700M' 'MT5700Mv6' 'wan' 'wan6'\n";

    #[test]
    fn parses_section_declarations_and_lists() {
        let cfg = parse_uci_show(NET);
        assert!(cfg.contains_key("wan6"));
        assert_eq!(configured_device(&cfg, "wan6"), Some("@wan"));
        let fw = parse_uci_show(FW);
        assert_eq!(
            fw["@zone[1]"]["network"],
            vec!["MT5700M", "MT5700Mv6", "wan", "wan6"]
        );
    }

    #[test]
    fn interface_order_is_preserved_and_deduplicated() {
        assert_eq!(
            interface_names_in_order(NET),
            vec!["lan", "wan", "wan6", "MT5700M", "MT5700Mv6"]
        );
    }

    #[test]
    fn alias_resolution_supports_multiple_hops_and_bounds_cycles() {
        let cfg = parse_uci_show(
            "network.a.device='@b'\nnetwork.b.device='@c'\nnetwork.c.device='eth9'\n\
             network.x.device='@y'\nnetwork.y.device='@x'\n",
        );
        assert_eq!(resolve_netdev("a", &cfg).as_deref(), Some("eth9"));
        assert_eq!(resolve_netdev("x", &cfg), None);
    }

    #[test]
    fn iface_device_name_follows_only_one_alias_and_falls_back_to_usb() {
        let cfg = parse_uci_show(NET);
        assert_eq!(iface_device_name("MT5700M", &cfg, Some("eth2")), "eth2");
        assert_eq!(iface_device_name("MT5700Mv6", &cfg, Some("eth2")), "eth2");
        assert_eq!(iface_device_name("missing", &cfg, Some("usb0")), "usb0");
    }

    #[test]
    fn direct_and_alias_interface_reverse_lookups_follow_shell_order() {
        let cfg = parse_uci_show(NET);
        assert_eq!(
            direct_ifaces_for_device(NET, &cfg, "eth2"),
            vec!["MT5700M"]
        );
        assert_eq!(
            alias_ifaces_of(NET, &cfg, "MT5700M"),
            vec!["MT5700Mv6"]
        );
        assert_eq!(alias_ifaces_of(NET, &cfg, "wan"), vec!["wan6"]);
    }

    #[test]
    fn wan_zone_membership_allows_when_zone_absent() {
        let fw = parse_uci_show(FW);
        assert!(iface_in_wan_zone(&fw, "MT5700M"));
        assert!(!iface_in_wan_zone(&fw, "lan"));
        assert!(iface_in_wan_zone(&UciShow::new(), "anything"));
    }

    #[test]
    fn quoted_empty_value_is_empty_not_literal_quote_pair() {
        // `uci show` 对空选项输出 `key=''`；解析结果必须是空，而不是字面量 "''"。
        assert_eq!(uci_values("''"), Vec::<String>::new());
        assert_eq!(uci_values("eth5"), vec!["eth5".to_string()]);
        assert_eq!(
            uci_values("'MT5700M' 'MT5700Mv6'"),
            vec!["MT5700M".to_string(), "MT5700Mv6".to_string()]
        );
    }

    #[test]
    fn empty_device_falls_back_to_ifname_like_shell() {
        // init.d shell 把空 device 视为未设置并回退 ifname，usage 选口路径
        // 与其保持同一口径；这是审查补充的边界用例，锁定该行为。
        let cfg = parse_uci_show("network.wan.device=''\nnetwork.wan.ifname='eth5'\n");
        assert_eq!(configured_device(&cfg, "wan"), Some("eth5"));

        let cfg = parse_uci_show("network.wan.device='eth6'\nnetwork.wan.ifname='eth5'\n");
        assert_eq!(configured_device(&cfg, "wan"), Some("eth6"));

        let cfg = parse_uci_show("network.wan.ifname='eth5'\n");
        assert_eq!(configured_device(&cfg, "wan"), Some("eth5"));
    }

    #[test]
    fn dns_direct_ifaces_require_usb_direct_binding_and_wan_membership() {
        let cfg = parse_uci_show(NET);
        let fw = parse_uci_show(FW);
        assert_eq!(
            dns_direct_ifaces(NET, &cfg, &fw, Some("eth2")),
            vec!["MT5700M"]
        );
        assert!(dns_direct_ifaces(NET, &cfg, &fw, None).is_empty());

        let lan_only = parse_uci_show(
            "firewall.@zone[0].name='wan'\nfirewall.@zone[0].network='wan'\n",
        );
        assert!(dns_direct_ifaces(NET, &cfg, &lan_only, Some("eth2")).is_empty());
    }

    #[test]
    fn resolve_auto_uses_dns_selection_then_defaults_and_alias_v6() {
        let net = parse_uci_show(NET);
        let fw = parse_uci_show(FW);
        let resolved = resolve_ifaces("auto", "auto", NET, &net, &fw, Some("eth2")).unwrap();
        assert_eq!(resolved.v4, "MT5700M");
        assert_eq!(resolved.v6, "MT5700Mv6");

        let custom = "network.wan=interface\nnetwork.wan.device='usb0'\n\
                      network.wan6=interface\nnetwork.wan6.device='@wan'\n";
        let custom_cfg = parse_uci_show(custom);
        let resolved = resolve_ifaces("auto", "auto", custom, &custom_cfg, &fw, Some("usb0"))
            .unwrap();
        assert_eq!(resolved.v4, "wan");
        assert_eq!(resolved.v6, "wan6");
    }

    #[test]
    fn resolve_v6_none_and_custom_v4_suffix() {
        let net = parse_uci_show(NET);
        let fw = parse_uci_show(FW);
        let resolved = resolve_ifaces("wan", "none", NET, &net, &fw, Some("eth1")).unwrap();
        assert_eq!(resolved.v4, "wan");
        assert_eq!(resolved.v6, "");

        let resolved = resolve_ifaces("wan", "auto", NET, &net, &fw, Some("eth1")).unwrap();
        // network.wan6 通过 '@wan' 引用 wan，优先于 "<v4>v6" 拼接规则。
        assert_eq!(resolved.v6, "wan6");

        let no_alias = "network.wan=interface\nnetwork.wan.device='eth1'\n";
        let no_alias_cfg = parse_uci_show(no_alias);
        let resolved = resolve_ifaces("wan", "auto", no_alias, &no_alias_cfg, &fw, Some("eth1"))
            .unwrap();
        assert_eq!(resolved.v6, "wanv6");
    }

    #[test]
    fn resolve_without_usb_requires_existing_default_v4_section() {
        let net = parse_uci_show(NET);
        let fw = parse_uci_show(FW);
        assert!(resolve_ifaces("auto", "auto", NET, &net, &fw, None).is_ok());

        let empty = UciShow::new();
        assert_eq!(
            resolve_ifaces("auto", "auto", "", &empty, &fw, None),
            Err(ModemNotReady)
        );
        // 显式指定接口不依赖 USB 是否已枚举。
        assert!(resolve_ifaces("wan", "auto", "", &empty, &fw, None).is_ok());
    }

    #[test]
    fn invalid_names_fall_back_to_auto_with_warning() {
        let net = parse_uci_show(NET);
        let fw = parse_uci_show(FW);
        let resolved = resolve_ifaces("bad/name", "none", NET, &net, &fw, Some("eth2")).unwrap();
        assert_eq!(resolved.v4, "MT5700M");
        assert_eq!(resolved.v6, "");
        assert_eq!(resolved.warnings.len(), 1);

        let resolved = resolve_ifaces("MT5700M", "bad/name", NET, &net, &fw, Some("eth2")).unwrap();
        assert_eq!(resolved.v6, "MT5700Mv6");
        assert_eq!(resolved.warnings.len(), 1);
    }

    #[test]
    fn netifd_address_requires_object_not_just_up() {
        assert!(!parse_netifd_has_address(r#"{"up":true}"#).unwrap());
        assert!(!parse_netifd_has_address(
            r#"{"up":true,"ipv4-address":[],"ipv6-address":null}"#
        )
        .unwrap());
        assert!(!parse_netifd_has_address(
            r#"{"ipv4-address":["10.0.0.2"],"ipv6-address":[null]}"#
        )
        .unwrap(), "只有对象元素才符合原 Shell 的 '[{{' 判据");
        assert!(parse_netifd_has_address(
            r#"{"up":true,"ipv4-address":[{"address":"10.0.0.2","mask":24}]}"#
        )
        .unwrap());
        assert!(parse_netifd_has_address(
            "{\n \"ipv6-address\": [\n  {\"address\":\"2001:db8::2\",\"mask\":64}\n ]\n}"
        )
        .unwrap());
        assert!(parse_netifd_has_address("not-json").is_err());
    }

    #[test]
    fn sysfs_counter_reader_rejects_path_traversal() {
        let root = Path::new("/definitely/not/a/real/net/root");
        assert!(read_netdev_counter_at(root, "eth0", "../etc/passwd").is_none());
        assert!(read_netdev_counter_at(root, "../../etc", "rx_bytes").is_none());
    }

    #[test]
    fn uci_show_text_keeps_anonymous_zone_and_interface_lookup_keys() {
        let dir = crate::system::test_support::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("delta")).unwrap();
        std::fs::write(
            dir.join("network"),
            "config interface 'lan'\n\toption device 'br-lan'\n\
             config interface 'MT5700M'\n\toption device 'eth2'\n\
             config interface 'MT5700Mv6'\n\toption device '@MT5700M'\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("firewall"),
            "config zone\n\toption name 'wan'\n\tlist network 'MT5700M'\n\
             list network 'MT5700Mv6'\n",
        )
        .unwrap();

        let mut uci = crate::system::uci::Uci::open(Some(dir.path())).unwrap();
        let net_text = uci.show_text("network").unwrap();
        let net = parse_uci_show(&net_text);
        assert_eq!(interface_names_in_order(&net_text), vec!["lan", "MT5700M", "MT5700Mv6"]);
        assert_eq!(configured_device(&net, "MT5700Mv6"), Some("@MT5700M"));

        let fw_text = uci.show_text("firewall").unwrap();
        let fw = parse_uci_show(&fw_text);
        assert!(iface_in_wan_zone(&fw, "MT5700M"));
        assert!(!iface_in_wan_zone(&fw, "lan"));
    }
}
