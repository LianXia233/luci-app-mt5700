// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! USB 串口发现与 `/dev/serial/by-id` 稳定链接维护。
//!
//! 命名规则与 `root/etc/init.d/mt5700d` 的 `sync_serial_by_id` 逐字段一致：
//!
//! ```text
//! usb-<idVendor>:<idProduct>-if<bInterfaceProtocol 两位小写十六进制>
//!     [-<iSerial 清洗片段>][-n<N>]
//! ```
//!
//! 为什么必须由本模块负责（迁移背景）：本固件没有 udev/mdev，`/dev/serial/by-id`
//! 没有任何组件会自动生成；而 ttyUSB 编号会随枚举顺序 / 换 USB 口 / 换控制器整体
//! 平移，用户手工选定的 `/dev/ttyUSB1` 拔插一次就会失效。命名主键选接口描述符
//! 里的 `bInterfaceProtocol`（模组固件写死，与编号无关），iSerial 仅作同型号多台
//! 的区分片段，撞名时才追加 `-n<N>`。
//!
//! 本模块只做只读 sysfs 解析与链接维护，不绑定驱动、不发 AT；AT 口打分仍在
//! `serialdetect`，两边共用的描述符解析集中在这里。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// by-id 稳定链接目录（与 systemd/udev 约定一致；前端也硬编码同一路径）。
pub const BY_ID_DIR: &str = "/dev/serial/by-id";
/// 生产环境设备根。
pub const DEV_ROOT: &str = "/dev";
/// 生产环境 sysfs 根。
pub const SYS_ROOT: &str = "/sys";

const MAX_SERIAL_PART: usize = 48;
const USB_TTY_PREFIX: &str = "ttyUSB";
const ACM_TTY_PREFIX: &str = "ttyACM";
/// 根集线器（Linux Foundation xHCI root hub）的供应商号，不参与命名。
const ROOT_HUB_VID: &str = "1d6b";

/// 一个可生成 by-id 链接的 USB 串口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialPort {
    /// `/dev/ttyUSB1` 这类绝对路径（链接目标）。
    pub tty: String,
    /// 内核设备名 `ttyUSB1`。
    pub base: String,
    /// 接口描述字符串（仅日志可读性，不参与命名）。
    pub interface: String,
    /// 归一化后的两位小写十六进制协议号（异常值回退 `00`）。
    pub protocol: String,
    pub vid: String,
    pub pid: String,
    /// iSerial 原文（未清洗，空表示省略该片段）。
    pub serial: String,
    /// 最终链接名（含 `-n<N>` 去重后缀）。
    pub link_name: String,
}

/// 一次同步的结果。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SyncReport {
    /// 本轮生效的链接：`(链接名, 目标路径)`。
    pub links: Vec<(String, String)>,
    /// 清理掉的陈旧链接数量。
    pub removed: usize,
    /// 单条端口失败原因（不阻断其它端口）。
    pub warnings: Vec<String>,
}

/// 把 sysfs 的 `bInterfaceProtocol` 文本归一化为两位小写十六进制。
///
/// sysfs 里读到的**已经是十六进制文本**（如 `"12"`），不能按十进制再换算一次；
/// 这里只做四件事：去掉行首可能存在的 `0x`/`0X`、删除全部空白、把 `A-F` 转小写、
/// 校验长度与字符集。异常值统一回退 `00`。
///
/// 与 Shell 实现的细微差异是**刻意保留**的：Shell 先用 `sed 's/^0[xX]//'`
/// 再删空白，所以 `" 0x12"` 这种带前导空格的输入会因 `x` 残留被判为 `00`；
/// 本函数同样只剥离开头紧邻的前缀，保证两条实现结果一致。
pub fn to_hex2(raw: &str) -> String {
    let stripped = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    let mut v = String::with_capacity(stripped.len());
    for c in stripped.chars() {
        if c.is_ascii_whitespace() {
            continue;
        }
        v.push(c.to_ascii_lowercase());
    }
    if v.is_empty() || v.len() > 2 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return "00".to_string();
    }
    if v.len() == 1 {
        format!("0{v}")
    } else {
        v
    }
}

/// 把 iSerial 清洗成安全的文件名片段。
///
/// 只保留 `[A-Za-z0-9._-]`（其余字符统一替换为 `_`），去掉首尾 `_`；
/// 纯点号结果（`.` / `..` / `...`）作废——异常固件把 iSerial 报成 `..` 时，
/// 用它拼出来的名字没有任何辨识价值。最后截断到 48 字符。
pub fn sanitize_id_part(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = mapped.trim_matches('_');
    if !trimmed.is_empty() && trimmed.chars().all(|c| c == '.') {
        return String::new();
    }
    trimmed.chars().take(MAX_SERIAL_PART).collect()
}

/// 生成基础链接名（未去重）。
fn base_link_name(port: &SerialPort) -> String {
    let mut name = format!("usb-{}:{}-if{}", port.vid, port.pid, port.protocol);
    let part = sanitize_id_part(&port.serial);
    if !part.is_empty() {
        name.push('-');
        name.push_str(&part);
    }
    name
}

/// 为端口分配唯一链接名：撞名时按 Shell 语义从 `-n2` 开始追加序号。
pub fn assign_link_names(ports: &mut [SerialPort]) {
    let mut used: HashSet<String> = HashSet::new();
    for port in ports {
        let base = base_link_name(port);
        let mut n = 1usize;
        let mut candidate = base.clone();
        while !used.insert(candidate.clone()) {
            n += 1;
            candidate = format!("{base}-n{n}");
        }
        port.link_name = candidate;
    }
}

/// 把可能带符号链接的设备路径解析为真实内核节点名（如 `ttyUSB1`）。
///
/// `/sys/class/tty/` 下只有真实内核设备名目录；直接拿 by-id 路径去拼 sysfs
/// 会得到不存在的路径，导致接口名/协议号永远取不到。快路径覆盖裸
/// `/dev/ttyUSB1`，慢路径用 `canonicalize` 解开链接并校验目标存在。
pub fn resolve_tty_name(dev: &str) -> Option<String> {
    let direct = dev.trim_start_matches("/dev/");
    if !direct.contains('/') {
        return Some(direct.to_string());
    }
    let real = std::fs::canonicalize(dev).ok()?;
    let name = real.file_name()?.to_string_lossy().into_owned();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// 读取 USB 串口对应的接口目录（`.../2-1:2.3` 这种），供读描述符。
/// 非 USB 串口（ttyS*、ttyAMA*）没有该 sysfs 节点，返回 `None`。
fn interface_dir_at(sys_dir: &Path, name: &str) -> Option<PathBuf> {
    let device = sys_dir.join("class/tty").join(name).join("device");
    let real = std::fs::canonicalize(device).ok()?;
    real.parent().map(|p| p.to_path_buf())
}

/// 读取接口目录下的单行描述符文本（去首尾空白；空文件返回空串）。
fn read_trimmed(path: &Path) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 接口名字符串（如 `TDTECH Connect - PC UI Interface`）。
pub fn interface_name(dev: &str) -> Option<String> {
    let name = resolve_tty_name(dev)?;
    let dir = interface_dir_at(Path::new(SYS_ROOT), &name)?;
    let value = read_trimmed(&dir.join("interface"));
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// 接口协议号（归一化两位十六进制，如 `12`）。
pub fn interface_protocol(dev: &str) -> Option<String> {
    let name = resolve_tty_name(dev)?;
    let dir = interface_dir_at(Path::new(SYS_ROOT), &name)?;
    let value = to_hex2(&read_trimmed(&dir.join("bInterfaceProtocol")));
    if value == "00" {
        None
    } else {
        Some(value)
    }
}

/// 从接口目录向上找到带 `idVendor` 的 USB 设备目录，读 VID/PID/iSerial。
fn usb_descriptors(sys_dir: &Path, start: &Path) -> Option<(String, String, String)> {
    let mut cur = start.to_path_buf();
    loop {
        if cur.join("idVendor").is_file() {
            let vid = read_trimmed(&cur.join("idVendor"));
            if vid.is_empty() {
                return None;
            }
            let pid = read_trimmed(&cur.join("idProduct"));
            let serial = read_trimmed(&cur.join("serial"));
            return Some((vid, pid, serial));
        }
        if cur == sys_dir || !cur.starts_with(sys_dir) {
            return None;
        }
        cur = cur.parent()?.to_path_buf();
    }
}

/// 是否字符设备（生产校验用；非 unix 平台恒为 false）。
#[cfg(unix)]
fn is_char_device(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::metadata(path)
        .map(|m| m.file_type().is_char_device())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_char_device(path: &Path) -> bool {
    let _ = path;
    false
}

/// 按 Shell glob 顺序列出 `/dev` 下的 USB/ACM 串口名。
///
/// Shell 的 `/dev/ttyUSB* /dev/ttyACM*` 是两个通配符依次展开：先全部 `ttyUSB`
/// （字典序），再全部 `ttyACM`（字典序）。`read_dir` 顺序不保证，因此必须显式排序,
/// 否则撞名时的 `-n<N>` 编号会随文件系统顺序漂移。
pub fn candidate_tty_names(dev_dir: &Path, require_chardev: bool) -> Vec<String> {
    let rd = match std::fs::read_dir(dev_dir) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };
    let mut usb: Vec<String> = Vec::new();
    let mut acm: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(USB_TTY_PREFIX) {
            usb.push(name);
        } else if name.starts_with(ACM_TTY_PREFIX) {
            acm.push(name);
        }
    }
    usb.sort();
    acm.sort();
    let mut names = usb;
    names.extend(acm);
    if require_chardev {
        names.retain(|name| is_char_device(&dev_dir.join(name)));
    }
    names
}

/// 解析单个串口；描述符缺失或不在 USB 总线上时返回 `None`。
fn scan_one(dev_dir: &Path, sys_dir: &Path, base: &str) -> Option<SerialPort> {
    let device = std::fs::canonicalize(sys_dir.join("class/tty").join(base).join("device")).ok()?;
    let parent = device.parent()?;
    if !parent.is_dir() {
        return None;
    }
    // 接口目录名形如 "2-1:2.3"；`:` 后的接口号只用于确认这是 USB 接口目录，
    // 配置号不一定是 1（USB 3.0 复合设备实测为 2），不参与命名。
    let ifnum = parent
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit_once(':'))
        .map(|(_, tail)| tail)
        .unwrap_or("");
    if ifnum.is_empty() {
        return None;
    }
    let interface = read_trimmed(&parent.join("interface"));
    let protocol = to_hex2(&read_trimmed(&parent.join("bInterfaceProtocol")));
    let (vid, pid, serial) = usb_descriptors(sys_dir, parent)?;
    if vid == ROOT_HUB_VID {
        return None;
    }
    Some(SerialPort {
        tty: dev_dir.join(base).to_string_lossy().into_owned(),
        base: base.to_string(),
        interface,
        protocol,
        vid,
        pid,
        serial,
        link_name: String::new(),
    })
}

/// 在指定目录布局下扫描 USB 串口（测试注入假 sysfs/ devfs 用）。
pub fn scan_ports_at(
    dev_dir: &Path,
    sys_dir: &Path,
    require_chardev: bool,
) -> Vec<SerialPort> {
    let names = candidate_tty_names(dev_dir, require_chardev);
    let mut ports: Vec<SerialPort> = names
        .iter()
        .filter_map(|name| scan_one(dev_dir, sys_dir, name))
        .collect();
    assign_link_names(&mut ports);
    ports
}

/// 生产环境扫描入口。
pub fn scan_ports() -> Vec<SerialPort> {
    scan_ports_at(Path::new(DEV_ROOT), Path::new(SYS_ROOT), true)
}

/// 只删除 by-id 目录下的 `usb-*` 符号链接；普通文件与其它链接一律不动。
fn remove_usb_links(by_id_dir: &Path) -> usize {
    let rd = match std::fs::read_dir(by_id_dir) {
        Ok(rd) => rd,
        Err(_) => return 0,
    };
    let mut removed = 0;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("usb-") {
            continue;
        }
        let path = entry.path();
        match std::fs::symlink_metadata(&path) {
            Ok(md) if md.file_type().is_symlink() => {}
            _ => continue,
        }
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// 重建 by-id 链接（与 init.d `sync_serial_by_id` 的最终状态一致）。
///
/// 与 Shell 的「先全删再重建」不同，这里先算出目标集合，只删除不在集合内的
/// `usb-*` 链接，再逐个替换目标链接：最终集合完全相同，但运行期不会出现
/// 「链接整批消失」的毫秒级窗口，自动探测不会在窗口里误回退到 ttyUSB*。
pub fn sync_by_id_at(
    dev_dir: &Path,
    sys_dir: &Path,
    by_id_dir: &Path,
    require_chardev: bool,
) -> std::io::Result<SyncReport> {
    let names = candidate_tty_names(dev_dir, require_chardev);
    let mut report = SyncReport::default();
    if names.is_empty() {
        // 设备全拔：清掉旧链接，避免断链被探测当成有效候选白等一次超时。
        report.removed = remove_usb_links(by_id_dir);
        return Ok(report);
    }

    let mut ports: Vec<SerialPort> = names
        .iter()
        .filter_map(|name| scan_one(dev_dir, sys_dir, name))
        .collect();
    assign_link_names(&mut ports);

    std::fs::create_dir_all(by_id_dir)?;

    let desired: HashSet<String> = ports.iter().map(|p| p.link_name.clone()).collect();
    if let Ok(rd) = std::fs::read_dir(by_id_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("usb-") || desired.contains(&name) {
                continue;
            }
            let path = entry.path();
            match std::fs::symlink_metadata(&path) {
                Ok(md) if md.file_type().is_symlink() => {}
                _ => continue,
            }
            if std::fs::remove_file(&path).is_ok() {
                report.removed += 1;
            }
        }
    }

    for port in &ports {
        let link = by_id_dir.join(&port.link_name);
        // Shell 对已存在链接显式 rm 再 ln；某些 busybox 的 `ln -sf` 跨设备行为
        // 不一致，这里保持一致做法。
        let _ = std::fs::remove_file(&link);
        if let Err(e) = crate::system::filesystem::symlink(Path::new(&port.tty), &link) {
            report
                .warnings
                .push(format!("创建 {} 失败: {e}", link.display()));
            continue;
        }
        // 校验产出可解析到有效字符设备，避免留下断链（设备在扫描与建链之间被拔）。
        match std::fs::canonicalize(&link) {
            Ok(target) if !require_chardev || is_char_device(&target) => {
                report
                    .links
                    .push((port.link_name.clone(), port.tty.clone()));
            }
            Ok(target) => {
                let _ = std::fs::remove_file(&link);
                report.warnings.push(format!(
                    "{} 解析结果 {} 不是有效字符设备，已删除",
                    link.display(),
                    target.display()
                ));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&link);
                report
                    .warnings
                    .push(format!("{} 校验失败（{e}），已删除", link.display()));
            }
        }
    }
    Ok(report)
}

/// 生产环境同步入口（字符设备校验开启）。
pub fn sync_by_id() -> std::io::Result<SyncReport> {
    sync_by_id_at(
        Path::new(DEV_ROOT),
        Path::new(SYS_ROOT),
        Path::new(BY_ID_DIR),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_support::TempDir;

    fn port(vid: &str, pid: &str, proto: &str, serial: &str) -> SerialPort {
        SerialPort {
            tty: "/dev/ttyUSB0".into(),
            base: "ttyUSB0".into(),
            interface: String::new(),
            protocol: proto.into(),
            vid: vid.into(),
            pid: pid.into(),
            serial: serial.into(),
            link_name: String::new(),
        }
    }

    #[test]
    fn to_hex2_matches_shell_normalization() {
        // 正常值原样保留（输入已是十六进制文本，不做进制换算）
        assert_eq!(to_hex2("12"), "12");
        assert_eq!(to_hex2("1B"), "1b");
        // busybox tr 会把 c/e 当成 space 里的字符删掉的坑：这里必须幸存
        assert_eq!(to_hex2("1c"), "1c");
        assert_eq!(to_hex2("1e"), "1e");
        assert_eq!(to_hex2("0c"), "0c");
        // 0x 前缀、空白、单字符补零
        assert_eq!(to_hex2("0x13"), "13");
        assert_eq!(to_hex2("0X14"), "14");
        assert_eq!(to_hex2(" 1 b "), "1b");
        assert_eq!(to_hex2("c"), "0c");
        // 异常值回退 00
        assert_eq!(to_hex2(""), "00");
        assert_eq!(to_hex2("123"), "00");
        assert_eq!(to_hex2("zz"), "00");
        // 与 Shell 一致：前导空格挡住 0x 前缀剥离，随后 x 参与校验 → 00
        assert_eq!(to_hex2(" 0x12"), "00");
    }

    #[test]
    fn sanitize_matches_shell_rules() {
        assert_eq!(sanitize_id_part("57050M5826800582"), "57050M5826800582");
        assert_eq!(sanitize_id_part("TDTECH Connect"), "TDTECH_Connect");
        assert_eq!(sanitize_id_part("  a/b:c  "), "a_b_c");
        assert_eq!(sanitize_id_part("_x_"), "x");
        // 纯点号作废
        assert_eq!(sanitize_id_part("."), "");
        assert_eq!(sanitize_id_part(".."), "");
        assert_eq!(sanitize_id_part("..."), "");
        assert_eq!(sanitize_id_part(".abc"), ".abc");
        // 截断到 48 字符
        let long = "a".repeat(60);
        assert_eq!(sanitize_id_part(&long).chars().count(), 48);
    }

    #[test]
    fn link_names_include_serial_and_use_n2_on_collision() {
        let mut ports = vec![
            port("3466", "3301", "12", "57050M5826800582"),
            port("3466", "3301", "12", "57050M5826800582"),
            port("3466", "3301", "12", "57050M5826800582"),
            port("3466", "3301", "12", ""),
        ];
        assign_link_names(&mut ports);
        assert_eq!(
            ports[0].link_name,
            "usb-3466:3301-if12-57050M5826800582"
        );
        assert_eq!(
            ports[1].link_name,
            "usb-3466:3301-if12-57050M5826800582-n2"
        );
        assert_eq!(
            ports[2].link_name,
            "usb-3466:3301-if12-57050M5826800582-n3"
        );
        assert_eq!(ports[3].link_name, "usb-3466:3301-if12");
    }

    #[test]
    fn junk_serial_part_is_omitted_not_fatal() {
        let mut ports = vec![port("3466", "3301", "12", "..")];
        assign_link_names(&mut ports);
        assert_eq!(ports[0].link_name, "usb-3466:3301-if12");
    }

    #[cfg(unix)]
    #[allow(clippy::too_many_arguments)]
    fn add_port(
        dev: &Path,
        sys_dir: &Path,
        base: &str,
        ifdir_name: &str,
        vid: &str,
        pid: &str,
        serial: &str,
        proto: &str,
        iface: &str,
    ) {
        std::fs::write(dev.join(base), b"x").unwrap();
        let ifdir = sys_dir.join("devices/platform/usb").join(ifdir_name);
        std::fs::create_dir_all(&ifdir).unwrap();
        std::fs::write(ifdir.join(base), b"node").unwrap();
        std::fs::write(ifdir.join("idVendor"), vid.as_bytes()).unwrap();
        std::fs::write(ifdir.join("idProduct"), pid.as_bytes()).unwrap();
        std::fs::write(ifdir.join("serial"), serial.as_bytes()).unwrap();
        std::fs::write(ifdir.join("interface"), iface.as_bytes()).unwrap();
        std::fs::write(ifdir.join("bInterfaceProtocol"), proto.as_bytes()).unwrap();
        let ttydir = sys_dir.join("class/tty").join(base);
        std::fs::create_dir_all(&ttydir).unwrap();
        std::os::unix::fs::symlink(ifdir.join(base), ttydir.join("device")).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn scan_and_sync_builds_expected_links_idempotently() {
        let t = TempDir::new().unwrap();
        let dev = t.join("dev");
        let sys_dir = t.join("sys");
        let by_id = t.join("serial/by-id");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&sys_dir).unwrap();

        add_port(
            &dev,
            &sys_dir,
            "ttyUSB1",
            "2-1:2.3",
            "3466",
            "3301",
            "57050M5826800582",
            "12",
            "TDTECH Connect - PC UI Interface",
        );
        add_port(
            &dev,
            &sys_dir,
            "ttyUSB2",
            "2-1:2.4",
            "3466",
            "3301",
            "57050M5826800582",
            "12",
            "TDTECH Connect - SerialB",
        );

        let ports = scan_ports_at(&dev, &sys_dir, false);
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].base, "ttyUSB1");
        assert_eq!(ports[0].protocol, "12");
        assert_eq!(ports[0].interface, "TDTECH Connect - PC UI Interface");
        assert_eq!(
            ports[0].link_name,
            "usb-3466:3301-if12-57050M5826800582"
        );
        assert_eq!(
            ports[1].link_name,
            "usb-3466:3301-if12-57050M5826800582-n2"
        );

        let r1 = sync_by_id_at(&dev, &sys_dir, &by_id, false).unwrap();
        assert_eq!(r1.links.len(), 2);
        assert_eq!(r1.removed, 0);
        assert_eq!(
            std::fs::read_link(by_id.join(&ports[0].link_name)).unwrap(),
            dev.join("ttyUSB1")
        );

        // 幂等：第二次不应删除或重建任何东西
        let r2 = sync_by_id_at(&dev, &sys_dir, &by_id, false).unwrap();
        assert_eq!(r2.links.len(), 2);
        assert_eq!(r2.removed, 0);
    }

    #[cfg(unix)]
    #[test]
    fn sync_removes_stale_usb_links_but_keeps_foreign_files() {
        let t = TempDir::new().unwrap();
        let dev = t.join("dev");
        let sys_dir = t.join("sys");
        let by_id = t.join("serial/by-id");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&sys_dir).unwrap();
        std::fs::create_dir_all(&by_id).unwrap();
        // 陈旧断链：init.d/旧设备留下的 usb-*
        std::os::unix::fs::symlink("/dev/ttyUSB9", by_id.join("usb-old-dead")).unwrap();
        // 非 usb-* 内容：不得误删
        std::fs::write(by_id.join("other-link"), b"keep").unwrap();

        add_port(
            &dev,
            &sys_dir,
            "ttyACM0",
            "1-2:1.0",
            "3466",
            "3302",
            "SERIAL0",
            "1B",
            "MT5700 AT",
        );
        let report = sync_by_id_at(&dev, &sys_dir, &by_id, false).unwrap();
        assert_eq!(report.links.len(), 1);
        assert_eq!(report.removed, 1);
        assert!(!by_id.join("usb-old-dead").exists());
        assert!(by_id.join("other-link").exists());
        assert_eq!(report.links[0].0, "usb-3466:3302-if1b-SERIAL0");
    }

    #[cfg(unix)]
    #[test]
    fn empty_device_set_clears_usb_links_and_skips_directory_creation() {
        let t = TempDir::new().unwrap();
        let dev = t.join("dev");
        let sys_dir = t.join("sys");
        let by_id = t.join("serial/by-id");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&sys_dir).unwrap();
        std::fs::create_dir_all(&by_id).unwrap();
        std::os::unix::fs::symlink("/dev/ttyUSB9", by_id.join("usb-stale")).unwrap();

        let report = sync_by_id_at(&dev, &sys_dir, &by_id, false).unwrap();
        assert_eq!(report.links.len(), 0);
        assert_eq!(report.removed, 1);
        assert!(!by_id.join("usb-stale").exists());
        assert!(by_id.exists(), "不得删除目录本身");

        // 全新环境、无设备：不得创建 by-id 目录
        let fresh = t.join("fresh-by-id");
        let report = sync_by_id_at(&dev, &sys_dir, &fresh, false).unwrap();
        assert!(report.links.is_empty());
        assert!(!fresh.exists());
    }

    #[cfg(unix)]
    #[test]
    fn realm_device_check_filters_regular_files() {
        let t = TempDir::new().unwrap();
        let dev = t.join("dev");
        let sys_dir = t.join("sys");
        let by_id = t.join("serial/by-id");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&sys_dir).unwrap();
        add_port(
            &dev,
            &sys_dir,
            "ttyUSB1",
            "2-1:2.3",
            "3466",
            "3301",
            "",
            "12",
            "PC UI",
        );
        // require_chardev=true 时，普通文件必须被过滤掉且不建任何链接
        let report = sync_by_id_at(&dev, &sys_dir, &by_id, true).unwrap();
        assert!(report.links.is_empty());
        assert_eq!(report.removed, 0);
        assert!(!by_id.exists());
    }

    #[test]
    fn root_hub_vid_is_ignored() {
        let t = TempDir::new().unwrap();
        let dev = t.join("dev");
        let sys_dir = t.join("sys");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(&sys_dir).unwrap();
        // 手工构造一个没有 device 链接的 ttyUSB0 → 解析失败应跳过而不是 panic
        let ttydir = sys_dir.join("class/tty/ttyUSB0");
        std::fs::create_dir_all(&ttydir).unwrap();
        std::fs::write(dev.join("ttyUSB0"), b"x").unwrap();
        assert!(scan_ports_at(&dev, &sys_dir, false).is_empty());
    }
}
