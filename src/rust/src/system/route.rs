// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! Linux rtnetlink 只读查询与链路/地址/路由事件。
//!
//! 直接使用 `NETLINK_ROUTE` 与稳定的 `ifinfomsg` / `ifaddrmsg` / `rtmsg`
//! ABI，只解析本模块需要的 NLA。未知或无法解析的属性按长度跳过，避免
//! 新内核增加 `IFLA_*` 后导致整张网卡表失败。
//!
//! # 线程模型
//!
//! 查询是阻塞 syscall，[`NetworkSnapshot::query`] 应在 `spawn_blocking`
//! 或专用线程中调用；[`RouteEventMonitor`] 自己持有事件线程，并通过 tokio
//! mpsc 投递有界事件。本模块不发任何 `RTM_NEW/SET/DEL`，配置变更仍由
//! 业务层经 ubus 交给 netifd/fw4。
//!
//! # 缺口恢复
//!
//! rtnetlink 没有可续传游标。遇到 `ENOBUFS`、`NLMSG_OVERRUN`、解析缺口、
//! socket 重连或消费队列满时，发出 [`RouteEvent::Resync`]。调用方必须重新
//! 全量查询；不能假设增量事件无丢失。

use std::collections::HashMap;
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use netlink_sys::{protocols::NETLINK_ROUTE, Socket, SocketAddr};

use crate::system::ubus::Backoff;

const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLMSG_OVERRUN: u16 = 4;

const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const RTM_GETLINK: u16 = 18;
const RTM_NEWADDR: u16 = 20;
const RTM_DELADDR: u16 = 21;
const RTM_GETADDR: u16 = 22;
const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;

const NLM_F_REQUEST: u16 = 0x01;
const NLM_F_DUMP: u16 = 0x0300; // ROOT | MATCH
const NLM_F_DUMP_INTR: u16 = 0x10;

const AF_INET: u8 = libc::AF_INET as u8;
const AF_INET6: u8 = libc::AF_INET6 as u8;

const IFF_UP: u32 = 1 << 0;
const IFF_RUNNING: u32 = 1 << 6;
const IFF_LOWER_UP: u32 = 1 << 16;

const IFLA_IFNAME: u16 = 3;
const IFLA_MTU: u16 = 4;
const IFLA_OPERSTATE: u16 = 16;

const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_GATEWAY: u16 = 5;
const RTA_PRIORITY: u16 = 6;
const RTA_MULTIPATH: u16 = 9;
const RTA_TABLE: u16 = 15;
const RTN_UNICAST: u8 = 1;
const RTN_BLACKHOLE: u8 = 6;

const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_POLL_TIMEOUT: Duration = Duration::from_millis(200);
const EVENT_QUEUE_CAPACITY: usize = 64;
const DUMP_RETRIES: usize = 2;
const RECV_BUFFER: usize = 64 * 1024;
const NLMSG_HDR_LEN: usize = 16;

/// rtnetlink 错误。
#[derive(Debug)]
pub enum RouteError {
    Io(std::io::Error),
    Protocol(String),
    Interrupted,
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RouteError::Io(err) => write!(f, "rtnetlink IO 错误: {err}"),
            RouteError::Protocol(msg) => write!(f, "rtnetlink 协议错误: {msg}"),
            RouteError::Interrupted => f.write_str("rtnetlink dump 被内核修改打断"),
        }
    }
}

impl std::error::Error for RouteError {}

impl From<std::io::Error> for RouteError {
    fn from(err: std::io::Error) -> Self {
        RouteError::Io(err)
    }
}

/// 一条网卡地址。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub index: u32,
    pub name: String,
    pub address: IpAddr,
    pub prefix_len: u8,
    pub scope: u8,
}

/// 一条网卡链路状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceLink {
    pub index: u32,
    pub name: String,
    pub up: bool,
    /// `IFF_RUNNING`：通常表示链路已就绪。
    pub running: bool,
    /// `IFF_LOWER_UP`：物理 carrier 正常。
    pub lower_up: bool,
    pub mtu: Option<u32>,
    pub oper_state: String,
}

/// 一条路由；仅保留接口选择与默认路由判定需要的字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteEntry {
    pub family: IpFamily,
    pub destination: IpAddr,
    pub prefix_len: u8,
    pub gateway: Option<IpAddr>,
    pub index: Option<u32>,
    pub device: Option<String>,
    pub table: u32,
    pub priority: Option<u32>,
    pub kind: String,
}

impl RouteEntry {
    pub fn is_default(&self) -> bool {
        self.prefix_len == 0
            && match self.family {
                IpFamily::V4 => self.destination == Ipv4Addr::UNSPECIFIED,
                IpFamily::V6 => self.destination == Ipv6Addr::UNSPECIFIED,
            }
            && self.kind == "unicast"
    }
}

/// IP 协议族。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IpFamily {
    V4,
    V6,
}

/// 一次全量网络快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkSnapshot {
    pub links: Vec<InterfaceLink>,
    pub addresses: Vec<InterfaceAddress>,
    pub routes: Vec<RouteEntry>,
}

impl NetworkSnapshot {
    /// 在 Tokio blocking 池中执行全量查询，避免阻塞 reactor。
    pub async fn query_async() -> Result<Self, String> {
        tokio::task::spawn_blocking(Self::query)
            .await
            .map_err(|err| format!("rtnetlink 查询任务失败: {err}"))?
            .map_err(|err| err.to_string())
    }

    /// 获取当前网络命名空间的链路、v4/v6 地址与路由。
    ///
    /// 必须在可阻塞线程中调用；不会修改网络状态。
    pub fn query() -> Result<Self, RouteError> {
        let links = dump_links()?;
        let names: HashMap<u32, String> = links
            .iter()
            .map(|link| (link.index, link.name.clone()))
            .collect();
        let addresses = dump_addresses(&names)?;
        let routes = dump_routes(&names)?;
        Ok(Self {
            links,
            addresses,
            routes,
        })
    }

    /// 指定网卡是否至少有一个内核地址。
    ///
    /// 不等价于 netifd 的 `ipv4-address` 数组；DHCP 地址已配置但 netifd
    /// 尚未更新状态时，两者可能短暂不同。
    pub fn interface_has_address(&self, name: &str) -> bool {
        self.addresses.iter().any(|address| address.name == name)
    }

    /// 返回 main 表（254）中优先级最高（metric 最小）的默认路由；
    /// 策略路由表请用 [`Self::default_route_in_table`]。
    pub fn default_route(&self, family: IpFamily) -> Option<&RouteEntry> {
        self.default_route_in_table(family, 254)
    }

    pub fn default_route_in_table(
        &self,
        family: IpFamily,
        table: u32,
    ) -> Option<&RouteEntry> {
        self.routes
            .iter()
            .filter(|route| {
                route.family == family && route.table == table && route.is_default()
            })
            .min_by_key(|route| (route.priority.unwrap_or(0), route.index.unwrap_or(u32::MAX)))
    }
}

/// 路由事件类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteEventKind {
    LinkNew,
    LinkDel,
    AddressNew,
    AddressDel,
    RouteNew,
    RouteDel,
}

/// 监听器输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteEvent {
    Update {
        kind: RouteEventKind,
        index: u32,
        name: Option<String>,
    },
    /// 事件可能已丢失或刚重连；必须重新全量查询。
    Resync { reason: String },
}

/// rtnetlink 多播监听器。
pub struct RouteEventMonitor {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl RouteEventMonitor {
    /// 订阅 link/address/route 多播组。
    ///
    /// socket 在返回前创建并绑定；权限不足等错误同步返回。线程启动后先
    /// 发送一次 `Resync("startup snapshot required")`。
    pub fn spawn(
    ) -> Result<(Self, tokio::sync::mpsc::Receiver<RouteEvent>), RouteError> {
        let socket = event_socket()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = tokio::sync::mpsc::channel(EVENT_QUEUE_CAPACITY);
        let thread_stop = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("rtnetlink-events".to_string())
            .spawn(move || event_loop(socket, &thread_stop, tx))
            .map_err(RouteError::from)?;
        Ok((
            Self {
                stop,
                join: Some(join),
            },
            rx,
        ))
    }

    pub fn stop(&mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for RouteEventMonitor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn query_socket() -> Result<Socket, RouteError> {
    let mut socket = Socket::new(NETLINK_ROUTE)?;
    socket.bind_auto()?;
    let timeout = libc::timeval {
        tv_sec: QUERY_TIMEOUT.as_secs() as libc::time_t,
        tv_usec: 0,
    };
    let rc = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &timeout as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(RouteError::Io(std::io::Error::last_os_error()));
    }
    Ok(socket)
}

fn event_socket() -> Result<Socket, RouteError> {
    let mut socket = Socket::new(NETLINK_ROUTE)?;
    let groups = libc::RTNLGRP_LINK
        | libc::RTNLGRP_IPV4_IFADDR
        | libc::RTNLGRP_IPV6_IFADDR
        | libc::RTNLGRP_IPV4_ROUTE
        | libc::RTNLGRP_IPV6_ROUTE;
    socket.bind(&SocketAddr::new(0, groups))?;
    Ok(socket)
}

fn next_sequence() -> u32 {
    static SEQ: AtomicU32 = AtomicU32::new(1);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn native_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_ne_bytes([bytes[offset], bytes[offset + 1]])
}

fn native_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn push_u16(buffer: &mut Vec<u8>, value: u16) {
    buffer.extend_from_slice(&value.to_ne_bytes());
}

fn push_u32(buffer: &mut Vec<u8>, value: u32) {
    buffer.extend_from_slice(&value.to_ne_bytes());
}

/// 构造 RTM_GETLINK/GETADDR/GETROUTE dump 请求。
fn dump_request(message_type: u16, family: u8, sequence: u32) -> Vec<u8> {
    let mut payload = Vec::new();
    match message_type {
        RTM_GETLINK => {
            // ifinfomsg: ifi_family, __ifi_pad, ifi_type, ifi_index,
            // ifi_flags, ifi_change。
            payload.push(libc::AF_UNSPEC as u8);
            payload.push(0);
            push_u16(&mut payload, 0);
            push_u32(&mut payload, 0);
            push_u32(&mut payload, 0);
            push_u32(&mut payload, 0);
        }
        RTM_GETADDR => {
            // ifaddrmsg: family, prefixlen, flags, scope, index。
            payload.push(family);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            push_u32(&mut payload, 0);
        }
        RTM_GETROUTE => {
            // rtmsg: family, dst_len, src_len, tos, table, protocol,
            // scope, type, flags。
            payload.push(family);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            payload.push(0);
            push_u32(&mut payload, 0);
        }
        _ => unreachable!("内部只构造三种 RTM_GET dump"),
    }

    let length = (NLMSG_HDR_LEN + payload.len()) as u32;
    let mut packet = Vec::with_capacity(length as usize);
    push_u32(&mut packet, length);
    push_u16(&mut packet, message_type);
    push_u16(&mut packet, NLM_F_REQUEST | NLM_F_DUMP);
    push_u32(&mut packet, sequence);
    push_u32(&mut packet, 0); // nlmsg_pid：0 表示由内核分配
    packet.extend_from_slice(&payload);
    packet
}

fn dump_messages(message_type: u16, family: u8) -> Result<Vec<Vec<u8>>, RouteError> {
    for _ in 0..=DUMP_RETRIES {
        match dump_once(message_type, family) {
            Ok(messages) => return Ok(messages),
            Err(RouteError::Interrupted) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(RouteError::Interrupted)
}

/// 返回匹配本次请求的业务消息 payload（去掉 nlmsg 头）。
fn dump_once(message_type: u16, family: u8) -> Result<Vec<Vec<u8>>, RouteError> {
    let socket = query_socket()?;
    let sequence = next_sequence();
    let request = dump_request(message_type, family, sequence);
    socket.send(&request, 0)?;

    let mut out = Vec::new();
    let mut receive = vec![0u8; RECV_BUFFER];
    loop {
        let len = socket.recv(&mut &mut receive[..], 0)?;
        let mut offset = 0usize;
        while offset + NLMSG_HDR_LEN <= len {
            let packet_len = native_u32(&receive, offset) as usize;
            if packet_len < NLMSG_HDR_LEN || offset + packet_len > len {
                return Err(RouteError::Protocol(format!(
                    "非法 netlink 报文长度 {packet_len}，数据报 {len}"
                )));
            }
            let kind = native_u16(&receive, offset + 4);
            let flags = native_u16(&receive, offset + 6);
            let seq = native_u32(&receive, offset + 8);
            let payload = &receive[offset + NLMSG_HDR_LEN..offset + packet_len];
            offset += align4(packet_len);

            if seq != sequence {
                continue;
            }
            if flags & NLM_F_DUMP_INTR != 0 {
                return Err(RouteError::Interrupted);
            }
            match kind {
                NLMSG_DONE => return Ok(out),
                NLMSG_ERROR => {
                    let code = nlmsg_error_code(payload)?;
                    if code != 0 {
                        // unsigned_abs 而非 abs：errno 取反时 i32::MIN 会让 abs 溢出 panic。
                        return Err(RouteError::Io(std::io::Error::from_raw_os_error(
                            code.unsigned_abs() as i32,
                        )));
                    }
                    return Ok(out);
                }
                NLMSG_OVERRUN => {
                    return Err(RouteError::Protocol("dump overrun".to_string()));
                }
                // RTM_GET* dump 的每个对象以对应的 RTM_NEW* 返回。
                _ if kind == message_type - 2 => out.push(payload.to_vec()),
                _ => {}
            }
        }
    }
}

fn native_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_ne_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// 读取 NLMSG_ERROR payload 首部的错误码（负 errno，0 表示 ACK）。
///
/// payload 不足 4 字节时无法读出完整 i32，直接判协议错误——旧实现用
/// `payload.first()` 只保证非空就调 `native_i32` 读 4 字节，1~3 字节的
/// 畸形报文会越界 panic（release 下 panic=abort 直接崩掉常驻进程）。
fn nlmsg_error_code(payload: &[u8]) -> Result<i32, RouteError> {
    if payload.len() < 4 {
        return Err(RouteError::Protocol(format!(
            "NLMSG_ERROR payload 仅 {} 字节，不足 4 字节错误码",
            payload.len()
        )));
    }
    Ok(native_i32(payload, 0))
}

fn align4(len: usize) -> usize {
    (len + 3) & !3
}

fn dump_links() -> Result<Vec<InterfaceLink>, RouteError> {
    let mut out = Vec::new();
    for payload in dump_messages(RTM_GETLINK, libc::AF_UNSPEC as u8)? {
        if payload.len() < 16 {
            continue;
        }
        let index = native_u32(&payload, 4);
        if index == 0 {
            continue;
        }
        let flags = native_u32(&payload, 8);
        let mut name = ifname_from_index(index).unwrap_or_default();
        let mut mtu = None;
        let mut oper_state = "unknown".to_string();
        for_each_nla(&payload[16..], |kind, value| match kind {
            IFLA_IFNAME => {
                if let Some(text) = c_string(value) {
                    name = text;
                }
            }
            IFLA_MTU if value.len() >= 4 => mtu = Some(native_u32(value, 0)),
            IFLA_OPERSTATE if !value.is_empty() => oper_state = oper_state_name(value[0]).into(),
            _ => {}
        });
        out.push(InterfaceLink {
            index,
            name,
            up: flags & IFF_UP != 0,
            running: flags & IFF_RUNNING != 0,
            lower_up: flags & IFF_LOWER_UP != 0,
            mtu,
            oper_state,
        });
    }
    out.sort_by_key(|link| link.index);
    Ok(out)
}

fn dump_addresses(names: &HashMap<u32, String>) -> Result<Vec<InterfaceAddress>, RouteError> {
    let mut out = Vec::new();
    for (family, ip_family) in [(AF_INET, IpFamily::V4), (AF_INET6, IpFamily::V6)] {
        for payload in dump_messages(RTM_GETADDR, family)? {
            if payload.len() < 8 {
                continue;
            }
            let prefix_len = payload[1];
            let scope = payload[3];
            let index = native_u32(&payload, 4);
            if index == 0 {
                continue;
            }
            let mut address = None;
            for_each_nla(&payload[8..], |kind, value| match kind {
                // IFA_LOCAL 是本机实际地址；IPv4 的 IFA_ADDRESS 也常是
                // 本机地址。优先 Local，缺失时回退 Address。
                IFA_LOCAL => address = parse_ip(value, ip_family).or(address),
                IFA_ADDRESS if address.is_none() => address = parse_ip(value, ip_family),
                _ => {}
            });
            let Some(address) = address else {
                continue;
            };
            out.push(InterfaceAddress {
                index,
                name: names
                    .get(&index)
                    .cloned()
                    .unwrap_or_else(|| ifname_from_index(index).unwrap_or_default()),
                address,
                prefix_len,
                scope,
            });
        }
    }
    out.sort_by(|a, b| {
        (a.index, a.prefix_len, a.address.to_string())
            .cmp(&(b.index, b.prefix_len, b.address.to_string()))
    });
    Ok(out)
}

fn dump_routes(names: &HashMap<u32, String>) -> Result<Vec<RouteEntry>, RouteError> {
    let mut out = Vec::new();
    for (family, ip_family) in [(AF_INET, IpFamily::V4), (AF_INET6, IpFamily::V6)] {
        for payload in dump_messages(RTM_GETROUTE, family)? {
            out.extend(parse_route(&payload, ip_family, names));
        }
    }
    out.sort_by(|a, b| {
        (a.family, a.table, a.prefix_len, a.priority, a.index)
            .cmp(&(b.family, b.table, b.prefix_len, b.priority, b.index))
    });
    Ok(out)
}

fn parse_route(
    payload: &[u8],
    family: IpFamily,
    names: &HashMap<u32, String>,
) -> Vec<RouteEntry> {
    if payload.len() < 12 {
        return Vec::new();
    }
    let prefix_len = payload[1];
    let table_header = u32::from(payload[4]);
    let kind = payload[7];
    let unspecified = match family {
        IpFamily::V4 => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpFamily::V6 => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let mut base = RouteEntry {
        family,
        destination: unspecified,
        prefix_len,
        gateway: None,
        index: None,
        device: None,
        table: table_header,
        priority: None,
        kind: route_kind_name(kind).to_string(),
    };
    let mut multipath: Vec<&[u8]> = Vec::new();

    for_each_nla(&payload[12..], |kind, value| match kind {
        RTA_DST => {
            if let Some(ip) = parse_ip(value, family) {
                base.destination = ip;
            }
        }
        RTA_GATEWAY => base.gateway = parse_ip(value, family),
        RTA_OIF if value.len() >= 4 => {
            base.index = Some(native_u32(value, 0));
            base.device = base.index.and_then(|idx| names.get(&idx).cloned());
        }
        RTA_PRIORITY if value.len() >= 4 => base.priority = Some(native_u32(value, 0)),
        RTA_TABLE if value.len() >= 4 => base.table = native_u32(value, 0),
        RTA_MULTIPATH => multipath.push(value),
        _ => {}
    });

    if multipath.is_empty() {
        return vec![base];
    }

    let mut entries = Vec::new();
    for group in multipath {
        // RTA_MULTIPATH 是一个或多个 rtnexthop；每个 rtnexthop 自带长度，
        // 头 8 字节之后才是 gateway 等 NLA。
        let mut offset = 0usize;
        while offset + 8 <= group.len() {
            let hop_len = native_u16(group, offset) as usize;
            if hop_len < 8 || offset + hop_len > group.len() {
                break;
            }
            let index = native_u32(group, offset + 4);
            let mut entry = base.clone();
            entry.index = Some(index);
            entry.device = names.get(&index).cloned();
            for_each_nla(&group[offset + 8..offset + hop_len], |kind, value| {
                if kind == RTA_GATEWAY {
                    entry.gateway = parse_ip(value, family);
                }
            });
            entries.push(entry);
            offset += align4(hop_len);
        }
    }
    if entries.is_empty() {
        vec![base]
    } else {
        entries
    }
}

fn parse_ip(value: &[u8], family: IpFamily) -> Option<IpAddr> {
    match family {
        IpFamily::V4 if value.len() >= 4 => {
            Some(IpAddr::V4(Ipv4Addr::new(value[0], value[1], value[2], value[3])))
        }
        IpFamily::V6 if value.len() >= 16 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&value[..16]);
            Some(IpAddr::V6(Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

fn c_string(value: &[u8]) -> Option<String> {
    let end = value.iter().position(|byte| *byte == 0).unwrap_or(value.len());
    std::str::from_utf8(&value[..end]).ok().map(str::to_string)
}

fn oper_state_name(state: u8) -> &'static str {
    match state {
        0 => "unknown",
        1 => "notpresent",
        2 => "down",
        3 => "lowerlayerdown",
        4 => "testing",
        5 => "dormant",
        6 => "up",
        _ => "other",
    }
}

fn route_kind_name(kind: u8) -> &'static str {
    match kind {
        RTN_UNICAST => "unicast",
        2 => "local",
        3 => "broadcast",
        4 => "anycast",
        5 => "multicast",
        6 => "blackhole",
        7 => "unreachable",
        8 => "prohibit",
        9 => "throw",
        10 => "nat",
        11 => "xresolve",
        _ => "other",
    }
}

/// 遍历 NLA；长度非法时停止剩余解析。未知类型直接跳过。
fn for_each_nla<'a>(mut bytes: &'a [u8], mut f: impl FnMut(u16, &'a [u8])) {
    while bytes.len() >= 4 {
        let length = native_u16(bytes, 0) as usize;
        let kind = native_u16(bytes, 2) & 0x3fff;
        if length < 4 || length > bytes.len() {
            return;
        }
        f(kind, &bytes[4..length]);
        let aligned = align4(length);
        if aligned > bytes.len() {
            return;
        }
        bytes = &bytes[aligned..];
    }
}

/// 通过 `if_indextoname` 解析接口名；不依赖额外 crate。
pub fn ifname_from_index(index: u32) -> Option<String> {
    let mut buffer = [0u8; libc::IF_NAMESIZE];
    let ptr = unsafe { libc::if_indextoname(index, buffer.as_mut_ptr().cast::<libc::c_char>()) };
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(str::to_string)
}

fn event_loop(
    initial_socket: Socket,
    stop: &AtomicBool,
    tx: tokio::sync::mpsc::Sender<RouteEvent>,
) {
    let mut backoff = Backoff::new(Duration::from_millis(100), Duration::from_secs(5));
    let mut socket = Some(initial_socket);
    let mut pending_resync = Some("startup snapshot required".to_string());

    // 接收缓冲整场复用：事件循环每秒可能被唤醒多次，避免每次 poll 后
    // 都分配/释放 64 KiB。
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
                    pending_resync = Some("netlink socket reconnected".to_string());
                }
                Err(err) => {
                    pending_resync = Some(format!("netlink reconnect failed: {err}"));
                    continue;
                }
            }
        }

        if let Some(reason) = pending_resync.clone() {
            match tx.try_send(RouteEvent::Resync { reason }) {
                Ok(()) => {
                    pending_resync = None;
                    backoff.reset();
                }
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                    // 等消费方腾出位置；暂停读取期间即使内核溢出，也已经有
                    // 一个待投递的全量重同步覆盖可能丢失的增量。
                    sleep_stop(stop, Duration::from_millis(100));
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
        let rc = unsafe {
            libc::poll(fds.as_mut_ptr(), 1, STOP_POLL_TIMEOUT.as_millis() as i32)
        };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            socket = None;
            pending_resync = Some(format!("poll failed: {err}; full snapshot required"));
            continue;
        }
        if rc == 0 {
            continue;
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            socket = None;
            pending_resync = Some("netlink socket error; reopen and resync required".to_string());
            continue;
        }
        if fds[0].revents & libc::POLLIN == 0 {
            continue;
        }

        let len = match current.recv(&mut &mut buffer[..], 0) {
            Ok(len) => len,
            Err(err) => {
                if err.raw_os_error() == Some(libc::ENOBUFS) {
                    pending_resync = Some(
                        "ENOBUFS: kernel event queue overflow; full snapshot required".to_string(),
                    );
                } else {
                    socket = None;
                    pending_resync =
                        Some(format!("recv failed: {err}; reopen and resync required"));
                }
                continue;
            }
        };

        let (parsed, resync_reason) = parse_event_datagram(&buffer, len);
        if let Some(reason) = resync_reason {
            pending_resync = Some(reason);
        }
        for (event_kind, index) in parsed {
            let event = RouteEvent::Update {
                kind: event_kind,
                index,
                name: ifname_from_index(index),
            };
            if tx.try_send(event).is_err() {
                pending_resync =
                    Some("consumer queue full; updates coalesced into resync".to_string());
                break;
            }
            if pending_resync.is_some() {
                break;
            }
        }
    }
}

/// 解析一个事件数据报：返回按序要上抛的 `(事件种类, ifindex)` 列表，
/// 以及检测到缺口时应置位的 Resync 原因（`None` 表示无缺口）。
///
/// 纯函数，畸形/截断输入的语义在这里集中并可单测：无效包长、内核溢出、
/// 尾部残缺都按缺口处理（增量可能已丢，必须全量重查）。
fn parse_event_datagram(
    buffer: &[u8],
    len: usize,
) -> (Vec<(RouteEventKind, u32)>, Option<String>) {
    let mut events = Vec::new();
    let mut resync = None;
    let mut offset = 0usize;
    while offset + NLMSG_HDR_LEN <= len {
        let packet_len = native_u32(buffer, offset) as usize;
        if packet_len < NLMSG_HDR_LEN || offset + packet_len > len {
            resync = Some("invalid event datagram; full snapshot required".to_string());
            break;
        }
        let kind = native_u16(buffer, offset + 4);
        let payload = &buffer[offset + NLMSG_HDR_LEN..offset + packet_len];
        offset += align4(packet_len);
        if kind == NLMSG_OVERRUN {
            resync = Some("NLMSG_OVERRUN: event gap; full snapshot required".to_string());
            break;
        }
        let event_kind = match kind {
            RTM_NEWLINK => Some(RouteEventKind::LinkNew),
            RTM_DELLINK => Some(RouteEventKind::LinkDel),
            RTM_NEWADDR => Some(RouteEventKind::AddressNew),
            RTM_DELADDR => Some(RouteEventKind::AddressDel),
            RTM_NEWROUTE => Some(RouteEventKind::RouteNew),
            RTM_DELROUTE => Some(RouteEventKind::RouteDel),
            _ => None,
        };
        let Some(event_kind) = event_kind else {
            continue;
        };
        let index = match event_kind {
            RouteEventKind::LinkNew | RouteEventKind::LinkDel => {
                payload.get(4..8).map(|bytes| native_u32(bytes, 0)).unwrap_or(0)
            }
            RouteEventKind::AddressNew | RouteEventKind::AddressDel => {
                payload.get(4..8).map(|bytes| native_u32(bytes, 0)).unwrap_or(0)
            }
            RouteEventKind::RouteNew | RouteEventKind::RouteDel => {
                route_event_index(payload).unwrap_or(0)
            }
        };
        // link/addr 事件必然带 ifindex，index==0 只能是解析异常，丢弃。
        // 路由事件不同：blackhole/throw 等不绑定 oif 的合法路由就是
        // index==0，静默丢掉会漏掉「默认路由变成 blackhole」这类变化，
        // 原样上抛让消费方决定是否重查。
        if index == 0
            && !matches!(
                event_kind,
                RouteEventKind::RouteNew | RouteEventKind::RouteDel
            )
        {
            continue;
        }
        events.push((event_kind, index));
    }
    // 尾部残缺（<16 字节的截断尾巴）说明数据报被损坏，可能有整条事件
    // 没解析到，按缺口处理要求全量重查。
    if len > offset && resync.is_none() {
        resync = Some("truncated netlink datagram tail; full snapshot required".to_string());
    }
    (events, resync)
}

fn route_event_index(payload: &[u8]) -> Option<u32> {
    if payload.len() < 12 {
        return None;
    }
    let mut index = None;
    for_each_nla(&payload[12..], |kind, value| {
        if kind == RTA_OIF && value.len() >= 4 && index.is_none() {
            index = Some(native_u32(value, 0));
        } else if kind == RTA_MULTIPATH && index.is_none() && value.len() >= 8 {
            index = Some(native_u32(value, 4));
        }
    });
    index
}

/// 经 ubus 查询 netifd 的逻辑接口状态，判断是否已拿到 v4/v6 地址。
///
/// 与 [`NetworkSnapshot::interface_has_address`] 的内核视图不同，这里严格
/// 对齐 init.d `iface_has_address`：只看 `ipv4-address` / `ipv6-address`
/// 数组。接口不存在（ubus `NOT_FOUND`）返回 `Ok(false)`；ubus 不可用、
/// 超时或应答损坏返回 `Err`，避免把 IPC 故障误报成“未取到地址”。
pub fn netifd_interface_has_address(
    client: &mut crate::system::ubus::UbusClient,
    iface: &str,
) -> Result<bool, crate::system::ubus::UbusError> {
    if !crate::system::network::valid_iface_name(iface) {
        return Err(crate::system::ubus::UbusError::Invalid(format!(
            "非法网络接口名: {iface}"
        )));
    }
    let object = format!("network.interface.{iface}");
    // 与原 `ifstatus <iface>` / `ubus call ... status` 一致：不带参数。
    // 某些 netifd 版本对方法参数策略较严，额外传 interface 反而可能被拒。
    match client.call(&object, "status", None) {
        Ok(text) => crate::system::network::parse_netifd_has_address(&text)
            .map_err(|err| crate::system::ubus::UbusError::Invalid(err.to_string())),
        Err(crate::system::ubus::UbusError::NotFound) => Ok(false),
        Err(err) => Err(err),
    }
}

fn sleep_stop(stop: &AtomicBool, mut duration: Duration) {
    while !stop.load(Ordering::Acquire) && !duration.is_zero() {
        let step = duration.min(STOP_POLL_TIMEOUT);
        thread::sleep(step);
        duration = duration.saturating_sub(step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(family: IpFamily, destination: IpAddr, prefix: u8, kind: &str) -> RouteEntry {
        RouteEntry {
            family,
            destination,
            prefix_len: prefix,
            gateway: None,
            index: Some(2),
            device: Some("eth2".to_string()),
            table: 254,
            priority: Some(10),
            kind: kind.to_string(),
        }
    }

    #[test]
    fn default_route_requires_zero_prefix_and_unspecified_destination() {
        let v4 = route(IpFamily::V4, Ipv4Addr::UNSPECIFIED.into(), 0, "unicast");
        let v6 = route(IpFamily::V6, Ipv6Addr::UNSPECIFIED.into(), 0, "unicast");
        assert!(v4.is_default());
        assert!(v6.is_default());
        assert!(!route(IpFamily::V4, Ipv4Addr::new(0, 0, 0, 1).into(), 0, "unicast").is_default());
        assert!(!route(IpFamily::V4, Ipv4Addr::UNSPECIFIED.into(), 0, "local").is_default());
        assert!(!route(IpFamily::V6, Ipv6Addr::UNSPECIFIED.into(), 64, "unicast").is_default());
    }

    #[test]
    fn snapshot_default_route_filters_family_and_table() {
        let mut snapshot = NetworkSnapshot::default();
        let mut mgmt = route(IpFamily::V4, Ipv4Addr::UNSPECIFIED.into(), 0, "unicast");
        mgmt.table = 100;
        let main = route(IpFamily::V4, Ipv4Addr::UNSPECIFIED.into(), 0, "unicast");
        // 查询结果按 table 升序排列；默认出口查询必须跳过 100 的管理表。
        snapshot.routes = vec![main.clone(), mgmt];
        assert_eq!(snapshot.default_route(IpFamily::V4), Some(&main));
        assert!(snapshot.default_route(IpFamily::V6).is_none());
        assert_eq!(
            snapshot.default_route_in_table(IpFamily::V4, 100).map(|r| r.table),
            Some(100)
        );
    }

    #[test]
    fn nla_iterator_skips_unknown_and_malformed_trailing_data() {
        let mut bytes = Vec::new();
        // 8 字节 NLA：len=8, type=999（未知），4 字节值。
        push_u16(&mut bytes, 8);
        push_u16(&mut bytes, 999);
        push_u32(&mut bytes, 123);
        // 5 字节 NLA：len=5, type=3，值包含结尾 NUL；按 8 字节对齐。
        push_u16(&mut bytes, 5);
        push_u16(&mut bytes, IFLA_IFNAME);
        bytes.extend_from_slice(b"x\0\0\0");
        let mut seen = Vec::new();
        for_each_nla(&bytes, |kind, value| seen.push((kind, value.to_vec())));
        assert_eq!(seen.len(), 2);
        assert_eq!(c_string(&seen[1].1).as_deref(), Some("x"));
    }

    fn nla(kind: u16, value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        push_u16(&mut out, (4 + value.len()) as u16);
        push_u16(&mut out, kind);
        out.extend_from_slice(value);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    fn rtmsg_v6_default() -> Vec<u8> {
        let mut payload = vec![0u8; 12];
        payload[0] = AF_INET6;
        payload[4] = 254; // RT_TABLE_MAIN
        payload[5] = 3; // RT_PROTO_BOOT
        payload[7] = RTN_UNICAST;
        let gateway = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).octets();
        payload.extend(nla(RTA_GATEWAY, &gateway));
        payload.extend(nla(RTA_OIF, &3u32.to_ne_bytes()));
        payload
    }

    #[test]
    fn parses_ipv6_default_route_and_skips_unknown_nla() {
        let mut payload = rtmsg_v6_default();
        // 在最前面插入一个未知属性，验证不会影响后续 Gateway/OIF。
        let mut with_unknown = payload[..12].to_vec();
        with_unknown.extend(nla(0x2fff, &[1, 2, 3, 4]));
        with_unknown.extend(&payload[12..]);
        payload = with_unknown;
        let mut names = HashMap::new();
        names.insert(3, "usb0".to_string());
        let routes = parse_route(&payload, IpFamily::V6, &names);
        assert_eq!(routes.len(), 1);
        let route = &routes[0];
        assert!(route.is_default(), "route={route:?} payload_len={}", payload.len());
        assert_eq!(route.gateway, Some("2001:db8::1".parse().unwrap()));
        assert_eq!(route.index, Some(3));
        assert_eq!(route.device.as_deref(), Some("usb0"));
        assert_eq!(route.table, 254);
    }

    #[test]
    fn parses_multipath_default_route_nexthops() {
        let mut payload = vec![0u8; 12];
        payload[0] = AF_INET;
        payload[4] = 254;
        payload[7] = RTN_UNICAST;

        // rtnexthop：len=8+gateway NLA(20)，flags/hops=0，ifindex=4。
        let gateway = Ipv4Addr::new(10, 0, 0, 1).octets();
        let gateway_nla = nla(RTA_GATEWAY, &gateway);
        let hop_len = 8 + gateway_nla.len();
        let mut hop = Vec::new();
        push_u16(&mut hop, hop_len as u16);
        hop.push(0); // flags
        hop.push(0); // hops
        push_u32(&mut hop, 4);
        hop.extend(gateway_nla);
        let multipath = nla(RTA_MULTIPATH, &hop);
        payload.extend(multipath);

        let mut names = HashMap::new();
        names.insert(4, "eth2".to_string());
        let routes = parse_route(&payload, IpFamily::V4, &names);
        assert_eq!(routes.len(), 1);
        assert!(routes[0].is_default());
        assert_eq!(routes[0].gateway, Some(Ipv4Addr::new(10, 0, 0, 1).into()));
        assert_eq!(routes[0].index, Some(4));
        assert_eq!(routes[0].device.as_deref(), Some("eth2"));
    }

    #[test]
    fn aligns_netlink_length_to_four_bytes() {
        assert_eq!(align4(16), 16);
        assert_eq!(align4(17), 20);
        assert_eq!(align4(20), 20);
    }

    fn query_or_skip() -> Option<NetworkSnapshot> {
        match NetworkSnapshot::query() {
            Ok(snapshot) => Some(snapshot),
            Err(RouteError::Io(err))
                if matches!(err.raw_os_error(), Some(libc::EPERM | libc::EACCES)) =>
            {
                eprintln!("跳过：当前环境不允许 rtnetlink: {err}");
                None
            }
            Err(err) => panic!("rtnetlink query failed: {err}"),
        }
    }

    #[test]
    fn realtime_query_smoke_when_netlink_is_available() {
        let Some(snapshot) = query_or_skip() else {
            return;
        };
        assert!(
            snapshot.links.iter().any(|link| link.name == "lo"),
            "links={:#?}",
            snapshot.links
        );
        assert!(
            snapshot.addresses.iter().any(|address| address.name == "lo"),
            "addresses={:#?}",
            snapshot.addresses
        );
        let v4 = snapshot.default_route(IpFamily::V4);
        eprintln!("rtnetlink v4 default route: {v4:?}");
    }

    #[test]
    fn realtime_matches_ip_json_when_ip_is_available() {
        let Some(snapshot) = query_or_skip() else {
            return;
        };
        let Ok(output) = std::process::Command::new("ip").args(["-j", "address"]).output() else {
            eprintln!("跳过：本机没有 ip 命令");
            return;
        };
        if !output.status.success() {
            eprintln!("跳过：ip -j address 失败");
            return;
        }
        let ip: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let expected_links = ip.as_array().unwrap();
        assert_eq!(snapshot.links.len(), expected_links.len(), "links={:#?}", snapshot.links);
        for expected in expected_links {
            let index = expected["ifindex"].as_u64().unwrap() as u32;
            let name = expected["ifname"].as_str().unwrap();
            let actual = snapshot.links.iter().find(|link| link.index == index).unwrap();
            assert_eq!(actual.name, name);
            assert_eq!(actual.mtu, expected["mtu"].as_u64().map(|v| v as u32), "{name}");
            let expected_up = expected["flags"].as_array().unwrap().iter().any(|f| f == "UP");
            assert_eq!(actual.up, expected_up, "{name}");
            let expected_lower = expected["flags"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f == "LOWER_UP");
            assert_eq!(actual.lower_up, expected_lower, "{name}");
            let expected_addrs = expected["addr_info"].as_array().unwrap();
            for expected_addr in expected_addrs {
                let family = match expected_addr["family"].as_str() {
                    Some("inet") => IpFamily::V4,
                    Some("inet6") => IpFamily::V6,
                    _ => continue,
                };
                let ip_text = expected_addr["local"].as_str().unwrap();
                let address: IpAddr = ip_text.parse().unwrap();
                let prefix = expected_addr["prefixlen"].as_u64().unwrap() as u8;
                assert!(
                    snapshot.addresses.iter().any(|item| {
                        item.index == index
                            && item.address == address
                            && item.prefix_len == prefix
                    }),
                    "缺少 {name} {ip_text}/{prefix} ({family:?})"
                );
            }
        }

        // `ip -j route` 的 default 与 rtnetlink main 表对照；容器/主机可能
        // 没有默认路由，因此逐字段比较“存在性 + 网关 + 设备”。
        for (family, args) in [
            (IpFamily::V4, vec!["-j", "route", "show", "table", "main"]),
            (IpFamily::V6, vec!["-6", "-j", "route", "show", "table", "main"]),
        ] {
            let Ok(output) = std::process::Command::new("ip").args(&args).output() else {
                continue;
            };
            if !output.status.success() {
                continue;
            }
            let Ok(routes) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
                continue;
            };
            let has_default = routes.as_array().unwrap().iter().any(|r| r["dst"] == "default");
            let actual_default = snapshot.default_route(family);
            assert_eq!(actual_default.is_some(), has_default, "{family:?} default mismatch");
            if let (Some(actual), Some(expected)) = (
                actual_default,
                routes.as_array().unwrap().iter().find(|r| r["dst"] == "default"),
            ) {
                if let Some(gateway) = expected["gateway"].as_str() {
                    assert_eq!(actual.gateway.map(|ip| ip.to_string()).as_deref(), Some(gateway));
                }
                if let Some(dev) = expected["dev"].as_str() {
                    assert_eq!(actual.device.as_deref(), Some(dev));
                }
            }
        }
    }

    #[tokio::test]
    async fn event_monitor_delivers_initial_resync_and_stops() {
        let result = RouteEventMonitor::spawn();
        let Ok((mut monitor, mut rx)) = result else {
            eprintln!("跳过：当前环境不允许订阅 rtnetlink 多播");
            return;
        };
        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
        match first {
            Ok(Some(RouteEvent::Resync { .. })) => {}
            other => panic!("expected initial resync, got {other:?}"),
        }
        monitor.stop();
        assert!(monitor.join.is_none());
    }

    /// 组一个 netlink 报文：16 字节 nlmsghdr + payload。
    fn nlmsg(kind: u16, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        push_u32(&mut out, (16 + payload.len()) as u32);
        push_u16(&mut out, kind);
        push_u16(&mut out, 0); // flags
        push_u32(&mut out, 1); // seq
        push_u32(&mut out, 0); // pid
        out.extend_from_slice(payload);
        out
    }

    /// ifinfomsg：16 字节固定头，ifindex 在偏移 4。
    fn ifinfomsg(index: u32) -> Vec<u8> {
        let mut out = vec![0u8; 16];
        out[4..8].copy_from_slice(&index.to_ne_bytes());
        out
    }

    #[test]
    fn event_datagram_with_truncated_tail_requires_resync() {
        let mut data = nlmsg(RTM_NEWLINK, &ifinfomsg(3));
        // 追加 7 字节截断尾巴（不足 nlmsghdr 长度）
        data.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef, 1, 2, 3]);
        let (events, resync) = parse_event_datagram(&data, data.len());
        assert_eq!(events, vec![(RouteEventKind::LinkNew, 3)]);
        assert!(resync.is_some(), "尾部残包必须按缺口处理: {resync:?}");
    }

    #[test]
    fn route_event_without_oif_is_delivered_with_index_zero() {
        // blackhole 路由：只有 rtmsg，没有 RTA_OIF/RTA_MULTIPATH。
        let mut payload = vec![0u8; 12];
        payload[0] = AF_INET;
        payload[4] = 254; // table main
        payload[7] = RTN_BLACKHOLE;
        let data = nlmsg(RTM_NEWROUTE, &payload);
        let (events, resync) = parse_event_datagram(&data, data.len());
        assert_eq!(events, vec![(RouteEventKind::RouteNew, 0)]);
        assert!(resync.is_none(), "合法的 blackhole 事件不是缺口: {resync:?}");

        // 对照：link/addr 的 index==0 仍应丢弃（解析异常）。
        let bad = nlmsg(RTM_NEWADDR, &[0u8; 12]);
        let (events, resync) = parse_event_datagram(&bad, bad.len());
        assert!(events.is_empty());
        assert!(resync.is_none());
    }

    #[test]
    fn event_datagram_invalid_length_requires_resync() {
        // 报文头声明长度超出数据报实际长度
        let mut data = nlmsg(RTM_NEWLINK, &ifinfomsg(2));
        data[0] = 0xff;
        data[3] = 0xff; // packet_len = 0x00ff00ff > len
        let (events, resync) = parse_event_datagram(&data, data.len());
        assert!(events.is_empty());
        assert!(resync.is_some());
    }

    #[test]
    fn nlmsg_error_short_payload_is_protocol_error_not_panic() {
        // 1~3 字节不足以读出 i32 错误码：必须判协议错误，绝不越界 panic。
        for n in 0..4usize {
            let payload = vec![0u8; n];
            assert!(
                matches!(nlmsg_error_code(&payload), Err(RouteError::Protocol(_))),
                "len={n} 应判协议错误"
            );
        }
    }

    #[test]
    fn nlmsg_error_code_reads_ack_and_errno() {
        assert_eq!(nlmsg_error_code(&0i32.to_ne_bytes()).unwrap(), 0);
        assert_eq!(nlmsg_error_code(&(-2i32).to_ne_bytes()).unwrap(), -2);
        // errno 取绝对值用 unsigned_abs：i32::MIN 也不会溢出 panic。
        let min = nlmsg_error_code(&i32::MIN.to_ne_bytes()).unwrap();
        assert_eq!(min, i32::MIN);
        assert_eq!(min.unsigned_abs(), 2147483648u32);
        assert_eq!((-2i32).unsigned_abs() as i32, 2);
    }
}
