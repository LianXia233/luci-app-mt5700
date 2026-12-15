// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! `NETLINK_KOBJECT_UEVENT` 内核事件监听（Linux）。
//!
//! 目标：USB 串口/网卡热插拔不再依赖 `/etc/hotplug.d` 的一次性 Shell 触发，
//! 由常驻后端直接接收内核 uevent，配合启动全量扫描与周期补偿扫描，覆盖
//! 「服务启动前事件已发生」「事件队列溢出丢失」「hotplug 派发延迟」三类缺口。
//!
//! # 线程模型
//!
//! 内核 uevent 是 netlink 多播组，只能阻塞读取。监听器自己持有线程，通过
//! tokio mpsc 投递有界事件；线程内按固定 poll 间隔检查停止标志，`Drop` 时
//! 最迟 200ms 退出。业务侧（`serialwatch`）只做去抖与补偿扫描，不在 reactor
//! 线程上读 socket。
//!
//! # 缺口语义
//!
//! 与 rtnetlink 一样，uevent 没有可续传游标：`ENOBUFS`、socket 重连、消费者
//! 队列满、连续畸形报文都视为「可能丢事件」，上抛 [`UeventEvent::Resync`]，
//! 调用方必须做一次全量扫描。单条无法解析的报文只计数，连续超过阈值才升级为
//! Resync，避免一条坏事件造成无谓的全量扫描。

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::io;
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use netlink_sys::{protocols::NETLINK_KOBJECT_UEVENT, Socket, SocketAddr};

use crate::system::ubus::Backoff;

const STOP_POLL_TIMEOUT: Duration = Duration::from_millis(200);
const EVENT_QUEUE_CAPACITY: usize = 64;
const RECV_BUFFER: usize = 64 * 1024;
/// 单条 uevent 的字段上限：正常报文 ~10 个字段，限制只防畸形包无限解析。
const MAX_FIELDS: usize = 128;
/// 连续多少条畸形报文升级为 Resync。
const MAX_CONSECUTIVE_PARSE_ERRORS: usize = 8;
/// 监听层去重窗口：同一 (action, devpath) 在窗口内只投递一次。热插拔时内核
/// 会为同一设备连续发 usb_device / usb_interface / tty 多类事件，业务侧还会
/// 再做一次 800ms 去抖；这里只压掉真正重复的同一事件。
const DEDUPE_WINDOW: Duration = Duration::from_millis(1000);
const DEDUPE_CAPACITY: usize = 256;
/// 接收缓冲区目标值（尽力而为）：默认 208 KiB 在高频枚举时容易溢出。
const TARGET_RCVBUF: usize = 1024 * 1024;

/// 一条内核 uevent。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uevent {
    /// `add` / `remove` / `change` / `bind` / `unbind`。
    pub action: String,
    /// 设备在 sysfs 中的路径，如 `/devices/.../2-1:2.3/ttyUSB1`。
    pub devpath: String,
    /// `usb` / `usb-serial` / `tty` / `block` ...
    pub subsystem: String,
    /// `usb_device` / `usb_interface` / `usb-serial` ...
    pub devtype: String,
    /// 设备节点，如 `/dev/ttyUSB1`（部分事件不带 `/dev/` 前缀）。
    pub devname: String,
    /// USB 设备事件里的 `VID/PID/BCD` 组合（`PRODUCT=3466/3301/100`）。
    pub product: String,
    pub vid: String,
    pub pid: String,
    pub serial: String,
    /// USB 接口事件里的接口描述字符串。
    pub interface: String,
    /// 绑定的内核驱动名（`option` / `usbserial` / `cdc_acm` ...）。
    pub driver: String,
}

impl Uevent {
    /// 解析一条 netlink 数据报。
    ///
    /// 格式：`<action>@<devpath>\0KEY=VALUE\0...`。首段是唯一不带 `=` 的段；
    /// 值里允许出现 `=`（只按第一个 `=` 切分）。空包、缺少首段、首段没有 `@`
    /// 一律返回 `None`。
    pub fn parse(datagram: &[u8]) -> Option<Self> {
        if datagram.is_empty() {
            return None;
        }
        let mut tokens = datagram.split(|b| *b == 0).filter(|s| !s.is_empty());
        let header = tokens.next()?;
        let header = String::from_utf8_lossy(header);
        let (action, devpath) = header.split_once('@')?;
        if action.is_empty() || !devpath.starts_with('/') {
            return None;
        }
        let mut event = Uevent {
            action: action.to_string(),
            devpath: devpath.to_string(),
            ..Uevent::default()
        };
        for token in tokens.take(MAX_FIELDS) {
            let raw = String::from_utf8_lossy(token);
            let Some((key, value)) = raw.split_once('=') else {
                continue;
            };
            // 内核只发大写键；未知键静默忽略，避免新内核字段导致整条事件失败。
            match key {
                "ACTION" => event.action = value.to_string(),
                "DEVPATH" => event.devpath = value.to_string(),
                "SUBSYSTEM" => event.subsystem = value.to_string(),
                "DEVTYPE" => event.devtype = value.to_string(),
                "DEVNAME" => event.devname = value.to_string(),
                "PRODUCT" => event.product = value.to_string(),
                "VID" => event.vid = value.to_string(),
                "PID" => event.pid = value.to_string(),
                "SERIAL" => event.serial = value.to_string(),
                "INTERFACE" => event.interface = value.to_string(),
                "DRIVER" => event.driver = value.to_string(),
                _ => {}
            }
        }
        Some(event)
    }

    /// 是否与 USB 串口/网卡拓扑相关。
    ///
    /// 判定刻意放宽到整个 `usb` 子系统：任何 USB 设备的增删都可能改变
    /// `/dev` 下的 tty 节点与 by-id 链接（复合设备里串口/网卡同时存在）。
    /// 周期补偿扫描仍会兜住漏判，因此宁可多重扫一次，也不漏掉事件。
    pub fn is_serial_relevant(&self) -> bool {
        let dev = self.devname.strip_prefix("/dev/").unwrap_or(&self.devname);
        dev.starts_with("ttyUSB")
            || dev.starts_with("ttyACM")
            || matches!(self.subsystem.as_str(), "usb" | "usb-serial" | "tty")
            || matches!(self.devtype.as_str(), "usb_device" | "usb_interface")
    }

    fn dedupe_key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.action.hash(&mut hasher);
        self.devpath.hash(&mut hasher);
        self.subsystem.hash(&mut hasher);
        self.devname.hash(&mut hasher);
        hasher.finish()
    }
}

/// 监听器上抛的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UeventEvent {
    /// 一条内核事件。`Uevent` 字段较多，装箱避免整个枚举被撑大。
    Event(Box<Uevent>),
    /// 增量可能已丢失或刚重连：必须先做一次全量扫描。
    Resync { reason: String },
}

/// 事件去重器：同一 key 在 `window` 内只放行一次。
///
/// 用 `Instant` 而不是墙上时间：去重是间隔测量，NTP 校正不应影响判定。
pub struct UeventDeduper {
    window: Duration,
    capacity: usize,
    seen: VecDeque<(Instant, u64)>,
}

impl UeventDeduper {
    pub fn new(window: Duration, capacity: usize) -> Self {
        Self {
            window,
            capacity: capacity.max(1),
            seen: VecDeque::new(),
        }
    }

    fn should_emit_at(&mut self, event: &Uevent, now: Instant) -> bool {
        self.prune(now);
        let key = event.dedupe_key();
        if self.seen.iter().any(|(_, k)| *k == key) {
            return false;
        }
        if self.seen.len() >= self.capacity {
            self.seen.pop_front();
        }
        self.seen.push_back((now, key));
        true
    }

    /// 按当前时刻判定是否投递；重复事件返回 false。
    pub fn should_emit(&mut self, event: &Uevent) -> bool {
        self.should_emit_at(event, Instant::now())
    }

    fn prune(&mut self, now: Instant) {
        while let Some((at, _)) = self.seen.front() {
            if now.saturating_duration_since(*at) >= self.window {
                self.seen.pop_front();
            } else {
                break;
            }
        }
    }
}

/// 内核 uevent 多播监听器。
pub struct UeventMonitor {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl UeventMonitor {
    /// 创建 socket 并启动监听线程；权限不足（非 root）等错误同步返回。
    /// 线程启动后先投递一次 `Resync("startup scan required")`。
    pub fn spawn() -> io::Result<(Self, tokio::sync::mpsc::Receiver<UeventEvent>)> {
        let socket = event_socket()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = tokio::sync::mpsc::channel(EVENT_QUEUE_CAPACITY);
        let thread_stop = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("kobject-uevent".to_string())
            .spawn(move || event_loop(socket, &thread_stop, tx))
            .map_err(io::Error::other)?;
        Ok((
            Self {
                stop,
                join: Some(join),
            },
            rx,
        ))
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for UeventMonitor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn event_socket() -> io::Result<Socket> {
    let mut socket = Socket::new(NETLINK_KOBJECT_UEVENT)?;
    // 扩大接收缓冲：一次 USB 复合设备枚举可能连发十几条事件，默认缓冲在
    // 高负载下会 ENOBUFS。失败不致命（会走 Resync 全量扫描）。
    let size: libc::c_int = TARGET_RCVBUF as libc::c_int;
    unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            &size as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        );
    }
    // 组 1 = 内核 uevent；pid=0 由内核分配。
    socket.bind(&SocketAddr::new(0, 1))?;
    Ok(socket)
}

fn sleep_stop(stop: &AtomicBool, mut duration: Duration) {
    while !stop.load(Ordering::Acquire) && !duration.is_zero() {
        let step = duration.min(STOP_POLL_TIMEOUT);
        thread::sleep(step);
        duration = duration.saturating_sub(step);
    }
}

fn event_loop(
    initial_socket: Socket,
    stop: &AtomicBool,
    tx: tokio::sync::mpsc::Sender<UeventEvent>,
) {
    let mut backoff = Backoff::new(Duration::from_millis(100), Duration::from_secs(5));
    let mut socket = Some(initial_socket);
    let mut pending_resync = Some("startup scan required".to_string());
    let mut parse_errors = 0usize;
    let mut deduper = UeventDeduper::new(DEDUPE_WINDOW, DEDUPE_CAPACITY);
    let mut buffer = vec![0u8; RECV_BUFFER];

    while !stop.load(Ordering::Acquire) && !tx.is_closed() {
        if socket.is_none() {
            sleep_stop(stop, backoff.next_delay());
            if stop.load(Ordering::Acquire) {
                break;
            }
            match event_socket() {
                Ok(reopened) => {
                    socket = Some(reopened);
                    pending_resync = Some("uevent socket reconnected; full scan required".into());
                }
                Err(err) => {
                    pending_resync = Some(format!("uevent reconnect failed: {err}"));
                    continue;
                }
            }
        }

        if let Some(reason) = pending_resync.clone() {
            match tx.try_send(UeventEvent::Resync { reason }) {
                Ok(()) => {
                    pending_resync = None;
                    backoff.reset();
                }
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                    // 消费方还没腾出位置；暂停读取，待投递的全量重同步已覆盖增量丢失。
                    sleep_stop(stop, STOP_POLL_TIMEOUT);
                    continue;
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => break,
            }
        }

        let current = socket.as_ref().expect("上面已确保 socket 存在");
        let mut fds = [libc::pollfd {
            fd: current.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), 1, STOP_POLL_TIMEOUT.as_millis() as i32) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            socket = None;
            pending_resync = Some(format!("uevent poll failed: {err}; full scan required"));
            continue;
        }
        if rc == 0 {
            continue;
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            socket = None;
            pending_resync = Some("uevent socket error; reopen and resync required".into());
            continue;
        }
        if fds[0].revents & libc::POLLIN == 0 {
            continue;
        }

        let len = match current.recv(&mut &mut buffer[..], 0) {
            Ok(len) => len,
            Err(err) => {
                if err.raw_os_error() == Some(libc::ENOBUFS) {
                    pending_resync =
                        Some("ENOBUFS: uevent queue overflow; full scan required".into());
                } else {
                    socket = None;
                    pending_resync =
                        Some(format!("uevent recv failed: {err}; reopen and resync required"));
                }
                continue;
            }
        };

        let Some(event) = Uevent::parse(&buffer[..len]) else {
            parse_errors += 1;
            if parse_errors >= MAX_CONSECUTIVE_PARSE_ERRORS {
                parse_errors = 0;
                pending_resync =
                    Some("repeated malformed uevent datagrams; full scan required".into());
            }
            continue;
        };
        parse_errors = 0;
        if !deduper.should_emit(&event) {
            continue;
        }
        match tx.try_send(UeventEvent::Event(Box::new(event))) {
            Ok(()) => {}
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                pending_resync = Some("consumer queue full; events coalesced into resync".into());
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn datagram(parts: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in parts {
            out.extend_from_slice(part.as_bytes());
            out.push(0);
        }
        out
    }

    #[test]
    fn parse_tty_add_event() {
        let raw = datagram(&[
            "add@/devices/platform/soc/usb1/1-1/1-1:1.3/ttyUSB1",
            "ACTION=add",
            "DEVPATH=/devices/platform/soc/usb1/1-1/1-1:1.3/ttyUSB1",
            "SUBSYSTEM=tty",
            "DEVNAME=/dev/ttyUSB1",
            "MAJOR=188",
            "MINOR=1",
            "SEQNUM=1234",
        ]);
        let ev = Uevent::parse(&raw).expect("应解析成功");
        assert_eq!(ev.action, "add");
        assert_eq!(ev.subsystem, "tty");
        assert_eq!(ev.devname, "/dev/ttyUSB1");
        assert_eq!(
            ev.devpath,
            "/devices/platform/soc/usb1/1-1/1-1:1.3/ttyUSB1"
        );
        assert!(ev.is_serial_relevant());
    }

    #[test]
    fn parse_usb_interface_and_device_events() {
        let raw = datagram(&[
            "add@/devices/platform/soc/usb1/1-1/1-1:1.3",
            "ACTION=add",
            "DEVPATH=/devices/platform/soc/usb1/1-1/1-1:1.3",
            "SUBSYSTEM=usb",
            "DEVTYPE=usb_interface",
            "PRODUCT=3466/3301/100",
            "INTERFACE=TDTECH Connect - PC UI Interface",
            "DRIVER=option",
        ]);
        let ev = Uevent::parse(&raw).expect("应解析成功");
        assert_eq!(ev.product, "3466/3301/100");
        assert_eq!(ev.driver, "option");
        assert_eq!(ev.interface, "TDTECH Connect - PC UI Interface");
        assert!(ev.is_serial_relevant());

        let raw = datagram(&[
            "add@/devices/platform/soc/usb1/1-1",
            "ACTION=add",
            "SUBSYSTEM=usb",
            "DEVTYPE=usb_device",
            "VID=3466",
            "PID=3301",
            "SERIAL=57050M5826800582",
        ]);
        let ev = Uevent::parse(&raw).unwrap();
        assert_eq!(ev.vid, "3466");
        assert_eq!(ev.pid, "3301");
        assert_eq!(ev.serial, "57050M5826800582");
        assert!(ev.is_serial_relevant());
    }

    #[test]
    fn irrelevant_events_are_filtered() {
        let raw = datagram(&[
            "add@/devices/virtual/block/loop0",
            "ACTION=add",
            "SUBSYSTEM=block",
            "DEVTYPE=disk",
        ]);
        let ev = Uevent::parse(&raw).unwrap();
        assert!(!ev.is_serial_relevant());
    }

    #[test]
    fn malformed_datagrams_are_rejected() {
        assert!(Uevent::parse(b"").is_none());
        assert!(Uevent::parse(b"add/devices/no-at").is_none());
        assert!(Uevent::parse(b"@/devices/no-action").is_none());
        assert!(Uevent::parse(b"add@relative/path").is_none());
        // 首段合法、后续字段残缺：仍应解析出首段信息而不是整条丢弃
        let raw = datagram(&["remove@/devices/x", "ACTION", "SUBSYSTEM=usb"]);
        let ev = Uevent::parse(&raw).unwrap();
        assert_eq!(ev.action, "remove");
        assert_eq!(ev.subsystem, "usb");
    }

    #[test]
    fn deduper_suppresses_duplicates_within_window() {
        let mut deduper = UeventDeduper::new(Duration::from_millis(500), 8);
        let ev = Uevent::parse(&datagram(&[
            "add@/devices/x/ttyUSB0",
            "ACTION=add",
            "SUBSYSTEM=tty",
            "DEVNAME=/dev/ttyUSB0",
        ]))
        .unwrap();
        let t0 = Instant::now();
        assert!(deduper.should_emit_at(&ev, t0));
        assert!(!deduper.should_emit_at(&ev, t0 + Duration::from_millis(400)));
        // 窗口过后同一事件（真实的重新枚举）应再次放行
        assert!(deduper.should_emit_at(&ev, t0 + Duration::from_millis(600)));
        // 不同 devpath 不受影响
        let other = Uevent::parse(&datagram(&[
            "add@/devices/y/ttyUSB1",
            "ACTION=add",
            "SUBSYSTEM=tty",
            "DEVNAME=/dev/ttyUSB1",
        ]))
        .unwrap();
        assert!(deduper.should_emit_at(&other, t0 + Duration::from_millis(610)));
    }

    #[test]
    fn deduper_capacity_evicts_old_entries() {
        let mut deduper = UeventDeduper::new(Duration::from_secs(10), 2);
        let t0 = Instant::now();
        for i in 0..2 {
            let ev = Uevent::parse(&datagram(&[
                &format!("add@/devices/x{i}/ttyUSB{i}"),
                "ACTION=add",
                "SUBSYSTEM=tty",
            ]))
            .unwrap();
            assert!(deduper.should_emit_at(&ev, t0));
        }
        // 第三条把第一条挤出容量；第一条随即可以再次放行
        let ev2 = Uevent::parse(&datagram(&[
            "add@/devices/x2/ttyUSB2",
            "ACTION=add",
            "SUBSYSTEM=tty",
        ]))
        .unwrap();
        assert!(deduper.should_emit_at(&ev2, t0));
        let ev0 = Uevent::parse(&datagram(&[
            "add@/devices/x0/ttyUSB0",
            "ACTION=add",
            "SUBSYSTEM=tty",
        ]))
        .unwrap();
        assert!(deduper.should_emit_at(&ev0, t0));
    }
}
