// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! ubus 原生访问层（纯 Rust，仅 Linux）。
//!
//! 用 [`ubus`] crate（BSD-2-Clause，纯 Rust 实现，无 C 依赖）直连 ubusd 的
//! unix socket，替代 `ubus call` / `ubus listen` 外部命令，并为异步业务代码
//! 提供不阻塞 Tokio 的封装。
//!
//! # 三种使用方式
//!
//! - [`UbusClient`]：同步客户端，持有 `Connection<UnixStream>`，所有方法取 `&mut self`。
//!   适合已经在 `spawn_blocking` 里执行的代码。
//! - [`AsyncUbus`]：把同步客户端放进专用工作线程，业务侧 `await` 一个 oneshot 应答。
//!   工作线程空闲超时后自行退出，`Drop` 会 join，不留下悬挂任务。
//! - [`EventMonitor`]：独立线程跑 `ubus listen`，事件经 tokio mpsc 交给异步侧；
//!   断连后按 [`Backoff`] 重连，`Drop` 关闭 socket 唤醒阻塞读并 join。
//!
//! # 断连与重连
//!
//! IO 或超时错误会让客户端丢弃当前连接，**下一次**请求按 [`Backoff`] 重新连接。
//! 已经发出的请求不会自动重放：netifd 配置、fw4 reload 这类动作不幂等，
//! 重放可能把一次操作执行两次。重连只保证「后续请求能继续用」。
//!
//! # 平台
//!
//! `ubus` 依赖 unix domain socket，本模块仅在 `target_os = "linux"` 下编译；
//! Windows 宿主上整模块不参与编译（见 `system/mod.rs`）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use std::net::Shutdown;
use std::os::unix::net::UnixStream;

use ::ubus::{
    BlobIter, BlobMsgType, BlobTag, Connection, MethodSpec, ObjectSpec, UbusCmdType, UbusMsgHeader,
    UbusStatus,
    UbusError as RawUbusError,
};

/// 后端在 ubus 上注册的对象名（Task 7 暂定 `mt5700d`，见 spec 开放问题 1）。
pub const SERVICE_OBJECT: &str = "mt5700d";

/// 对象方法参数策略。
///
/// 与 `root/usr/share/rpcd/ucode/mt5700.uc` 的 `args` 声明逐项对应；
/// 另外接受 `auth_key`（旧通道由 ucode 注入，直连 ubus 的调用方需要它）。
/// 未声明的字段会被 `ubus call` 的 JSON 编码器跳过，因此新增参数时必须同步本表。
pub const RPC_METHODS: &[(&str, &[(&str, ::ubus::BlobMsgType)])] = &[
    ("at", &[("cmd", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("batch", &[("cmds", ::ubus::BlobMsgType::ARRAY), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("lock_freq", &[
        ("kind", ::ubus::BlobMsgType::STRING),
        ("type", ::ubus::BlobMsgType::INT32),
        ("mobility", ::ubus::BlobMsgType::INT32),
        ("bands", ::ubus::BlobMsgType::STRING),
        ("arfcns", ::ubus::BlobMsgType::STRING),
        ("scs_types", ::ubus::BlobMsgType::STRING),
        ("pcis", ::ubus::BlobMsgType::STRING),
        ("toggle_airplane", ::ubus::BlobMsgType::BOOL),
        ("_rid", ::ubus::BlobMsgType::STRING),
        ("auth_key", ::ubus::BlobMsgType::STRING),
    ]),
    ("sms", &[
        ("action", ::ubus::BlobMsgType::STRING),
        ("destination", ::ubus::BlobMsgType::STRING),
        ("message", ::ubus::BlobMsgType::STRING),
        ("smsc", ::ubus::BlobMsgType::STRING),
        ("mem", ::ubus::BlobMsgType::STRING),
        ("indices", ::ubus::BlobMsgType::ARRAY),
        // u64（会话 id 与租期毫秒），必须声明 INT64：声明 INT32 会让超过
        // 2^31 的值在 ubusd 策略校验或编码截断处出问题。调用方（ucode 通道）
        // 需按 INT64 编码。
        ("session_id", ::ubus::BlobMsgType::INT64),
        ("ttl_ms", ::ubus::BlobMsgType::INT64),
        ("dedup_key", ::ubus::BlobMsgType::STRING),
        ("enable", ::ubus::BlobMsgType::BOOL),
        ("number", ::ubus::BlobMsgType::STRING),
        ("items", ::ubus::BlobMsgType::ARRAY),
        ("all", ::ubus::BlobMsgType::BOOL),
        ("_rid", ::ubus::BlobMsgType::STRING),
        ("auth_key", ::ubus::BlobMsgType::STRING),
    ]),
    // since 是日志/事件的 seq 游标（u64），长期运行会超过 INT32 上限。
    ("events", &[("since", ::ubus::BlobMsgType::INT64), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("notify_test", &[("channel", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("qq_bind_status", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("qq_qr_start", &[("source", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("qq_qr_poll", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("qq_qr_cancel", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("qq_menu", &[("action", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("netrate", &[("device", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("usage", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("usage_ctl", &[
        ("action", ::ubus::BlobMsgType::STRING),
        ("day", ::ubus::BlobMsgType::INT32),
        ("source", ::ubus::BlobMsgType::STRING),
        ("_rid", ::ubus::BlobMsgType::STRING),
        ("auth_key", ::ubus::BlobMsgType::STRING),
    ]),
    ("logs", &[
        ("since", ::ubus::BlobMsgType::INT64),
        ("limit", ::ubus::BlobMsgType::INT32),
        ("cats", ::ubus::BlobMsgType::STRING),
        ("_rid", ::ubus::BlobMsgType::STRING),
        ("auth_key", ::ubus::BlobMsgType::STRING),
    ]),
    ("usb", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("task_status", &[("id", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("task_cancel", &[("id", ::ubus::BlobMsgType::STRING), ("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
    ("task_list", &[("_rid", ::ubus::BlobMsgType::STRING), ("auth_key", ::ubus::BlobMsgType::STRING)]),
];

/// 构造 [`ObjectSpec`]（方法名与策略的生命周期需由调用方持有）。
pub fn service_object_spec<'a>(methods: &'a [MethodSpec<'a>]) -> ObjectSpec<'a> {
    ObjectSpec {
        path: Some(SERVICE_OBJECT),
        methods,
    }
}

/// 后端 RPC 方法的 ubus 签名表。
pub fn rpc_method_specs() -> Vec<MethodSpec<'static>> {
    RPC_METHODS
        .iter()
        .map(|(name, policy)| MethodSpec { name, policy })
        .collect()
}

/// 把 JSON 值编码成 ubus blob 应答。
///
/// 空对象/`null` 编码为空 blob；ubus 调用方会得到 `{}`。
pub fn json_reply(value: &serde_json::Value) -> Result<Vec<u8>, UbusError> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    ::ubus::to_blob(value).map_err(UbusError::from)
}

/// 把收到的 ubus blob 参数解码为 JSON。
///
/// 解码前先做深度预算扫描（见 [`check_blob_depth`]），恶意或损坏的深层
/// 嵌套直接拒绝，避免递归反序列化在解析线程上栈溢出。
/// 单条 ubus 请求/应答的 blob 大小上限。真实调用最多是批量 32 条 AT 或一条
/// 长短信 PDU，256 KiB 有充足余量；超限直接拒绝，避免畸形报文让深度扫描与
/// 反序列化长时间占用线程。
pub const MAX_BLOB_BYTES: usize = 256 * 1024;

pub fn blob_params(data: &[u8]) -> Result<serde_json::Value, UbusError> {
    if data.is_empty() {
        return Ok(serde_json::json!({}));
    }
    if data.len() > MAX_BLOB_BYTES {
        return Err(UbusError::Invalid(format!(
            "ubus 参数超过 {MAX_BLOB_BYTES} 字节上限"
        )));
    }
    check_blob_depth(data, 1)?;
    let table = ::ubus::BlobTable(data);
    serde_json::to_value(table).map_err(|e| UbusError::Invalid(e.to_string()))
}

/// blob 嵌套深度上限。真实调用方最深不过两三层；超限视为畸形输入。
const MAX_BLOB_DEPTH: u32 = 32;

/// 按与 crate 序列化相同的帧遍历规则做一次只读深度扫描，把栈溢出风险
/// 挡在递归反序列化之外。步进复用 `BlobTag::size() + align_padding`，
/// 与 crate 内部 `next_blob` 一致（尾部残缺按帧边界截断，交给反序列化报错）。
fn check_blob_depth(mut data: &[u8], depth: u32) -> Result<(), UbusError> {
    if depth > MAX_BLOB_DEPTH {
        return Err(UbusError::Invalid(format!(
            "blob 嵌套超过 {MAX_BLOB_DEPTH} 层"
        )));
    }
    while !data.is_empty() {
        let blob = ::ubus::Blob::from_bytes(data).map_err(UbusError::from)?;
        let (_, payload) = blob.into_named_payload().map_err(UbusError::from)?;
        let raw: &[u8] = payload.into();
        if matches!(BlobMsgType::from(blob.tag.id()), BlobMsgType::TABLE | BlobMsgType::ARRAY) {
            check_blob_depth(raw, depth + 1)?;
        }
        let advance = blob.tag.size() + BlobTag::align_padding(blob.tag.size());
        // 步进公式依赖 ubus 0.99.0 的 BlobTag 布局（版本已在 Cargo.toml
        // 精确锁定，升级前必须重新核对）。万一上游布局变化导致步进为 0，
        // 宁可拒绝报文也不能在 while 里死循环。
        if advance == 0 {
            return Err(UbusError::Invalid("blob 步进为 0，报文格式不受支持".to_string()));
        }
        data = &data[advance.min(data.len())..];
    }
    Ok(())
}

/// 服务端收到的一条完整请求（所有权独立于接收缓冲区）。
#[derive(Debug, Clone)]
pub struct OwnedRequest {
    pub header: UbusMsgHeader,
    pub method: String,
    pub data: Vec<u8>,
    pub no_reply: bool,
}

/// 已注册 `mt5700d` 对象的服务端连接。
pub struct UbusServer {
    conn: Connection<UnixStream>,
    object_id: u32,
    path: PathBuf,
}

impl UbusServer {
    /// 连接 ubusd 并注册服务对象。
    pub fn register(path: impl AsRef<Path>, methods: &[MethodSpec<'_>]) -> Result<Self, UbusError> {
        let path = path.as_ref().to_path_buf();
        let mut client = UbusClient::connect_path(&path)?;
        let specs = ObjectSpec {
            path: Some(SERVICE_OBJECT),
            methods,
        };
        let registered = client.conn.add_object(&specs)?;
        Ok(Self {
            conn: client.conn,
            object_id: registered.id,
            path,
        })
    }

    pub fn object_id(&self) -> u32 {
        self.object_id
    }

    /// 设置读超时；超时按传输错误处理，调用方应重连。
    pub fn set_read_timeout(&mut self, timeout: Duration) -> Result<(), UbusError> {
        self.conn.set_timeout(Some(timeout))?;
        Ok(())
    }

    /// 等待 socket 可读（`poll`），避免工作线程在阻塞 read 上无法检查退出标志。
    ///
    /// 返回 `true` 表示有数据可读；`false` 表示等待超时。
    pub fn wait_readable(&self, timeout: Duration) -> Result<bool, UbusError> {
        use std::os::unix::io::AsRawFd;
        let mut fd = libc::pollfd {
            fd: self.conn.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX).max(1);
        let rc = unsafe { libc::poll(&mut fd, 1, ms) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(map_io(err));
        }
        if rc == 0 {
            return Ok(false);
        }
        // 先看 POLLIN 再判断挂断：对端关闭（FIN）后缓冲区里仍可能有完整帧，
        // 反序会把最后一条消息误判成传输错误丢弃。
        if fd.revents & libc::POLLIN != 0 {
            return Ok(true);
        }
        if fd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(UbusError::Io("ubus socket 已断开".to_string()));
        }
        Ok(false)
    }

    /// 读取下一条发给本对象的 INVOKE；PING 自动应答，其它消息忽略。
    ///
    /// 与 `dispatch_one` 不同，本方法**不会**提前回 STATUS：异步业务完成后
    /// 由 [`Self::reply_data`] / [`Self::reply_status`] 回包。
    pub fn recv_request(&mut self) -> Result<Option<OwnedRequest>, UbusError> {
        use ::ubus::UbusMsgAttr;
        let message = self.conn.next_message()?;
        match message.header.cmd_type {
            UbusCmdType::PING => {
                let header = message.header;
                self.conn
                    .reply_status(header, self.object_id, UbusStatus::OK)?;
                Ok(None)
            }
            UbusCmdType::INVOKE => {
                let mut obj_id = None;
                let mut method = None;
                let mut data: &[u8] = &[];
                let mut no_reply = false;
                for attr in BlobIter::<UbusMsgAttr>::new(message.blob.data) {
                    match attr {
                        UbusMsgAttr::ObjId(id) => obj_id = Some(id),
                        UbusMsgAttr::Method(m) => method = Some(m),
                        UbusMsgAttr::Data(d) => data = d,
                        UbusMsgAttr::NoReply(v) => no_reply = v,
                        _ => {}
                    }
                }
                if obj_id != Some(self.object_id) {
                    return Ok(None);
                }
                // 尽早把借用自连接缓冲区的内容全部转成所有权：下面可能要再调用
                // self.conn 回错误 STATUS，借用不能跨越这个点。
                let header = message.header;
                let method_owned = method.map(|m| m.to_string());
                let data_owned = data.to_vec();
                // 入口先挡一道：畸形大报文既不占满内存，也不让深度扫描与
                // 反序列化白跑；与 blob_params 里的上限是同一道约束。
                if data_owned.len() > MAX_BLOB_BYTES {
                    if !no_reply {
                        self.conn.reply_status(
                            header,
                            self.object_id,
                            UbusStatus::INVALID_ARGUMENT,
                        )?;
                    }
                    return Ok(None);
                }
                let Some(method) = method_owned else {
                    self.conn.reply_status(
                        header,
                        self.object_id,
                        UbusStatus::INVALID_ARGUMENT,
                    )?;
                    return Ok(None);
                };
                Ok(Some(OwnedRequest {
                    header,
                    method,
                    data: data_owned,
                    no_reply,
                }))
            }
            // 服务端连接不订阅事件；NOTIFY/REMOVE_OBJECT 等直接忽略。
            _ => Ok(None),
        }
    }

    /// 回一段 DATA。
    pub fn reply_data(&mut self, header: UbusMsgHeader, data: &[u8]) -> Result<(), UbusError> {
        self.conn
            .reply_data(header, self.object_id, data)
            .map_err(UbusError::from)
    }

    /// 回最终 STATUS。
    pub fn reply_status(
        &mut self,
        header: UbusMsgHeader,
        status: UbusStatus,
    ) -> Result<(), UbusError> {
        self.conn
            .reply_status(header, self.object_id, status)
            .map_err(UbusError::from)
    }

    /// 断线后重连并重新注册对象。
    pub fn reconnect(&mut self, methods: &[MethodSpec<'_>]) -> Result<(), UbusError> {
        self.conn.reconnect(&self.path)?;
        let specs = ObjectSpec {
            path: Some(SERVICE_OBJECT),
            methods,
        };
        let registered = self.conn.add_object(&specs)?;
        self.object_id = registered.id;
        Ok(())
    }
}


/// ubusd 的标准 socket 路径。
pub const DEFAULT_SOCKET: &str = "/var/run/ubus/ubus.sock";
/// 旧版固件使用的 socket 路径（作为存在性探测的回退）。
pub const LEGACY_SOCKET: &str = "/var/run/ubus.sock";
/// 覆盖 socket 路径的环境变量（测试与多实例场景）。
pub const SOCKET_ENV: &str = "MT5700_UBUS_SOCKET";
/// 单次 ubus 调用的默认超时。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// 建立连接时的握手超时。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// 工作线程空闲多久后醒来检查退出信号。
const WORKER_IDLE: Duration = Duration::from_secs(30);
/// 一次请求失败后，最多尝试几次重新连接。
const RECONNECT_ATTEMPTS: u32 = 3;

/// ubus 访问错误。
///
/// 保留状态码是为了让调用方区分「对象不存在」「权限不足」等语义；
/// `is_transport_error` 用于判断是否应丢弃连接并重连。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UbusError {
    /// socket 连接或读写失败。
    Io(String),
    /// 请求在截止时间前没有完成。
    Timeout,
    /// ubusd 返回的状态码（非 `NOT_FOUND`）。
    Status(i32),
    /// 对象或方法不存在。
    NotFound,
    /// 报文无法解析。
    Invalid(String),
    /// 通道已关闭（工作线程退出）。
    Closed,
}

impl UbusError {
    /// 是否为链路层错误：连接已不可用，应丢弃并重连。
    ///
    /// 超时也归入此类：连接可能仍然可用，但请求状态未知，重连比继续用更安全。
    pub fn is_transport_error(&self) -> bool {
        matches!(self, UbusError::Io(_) | UbusError::Timeout | UbusError::Closed)
    }
}

impl std::fmt::Display for UbusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UbusError::Io(msg) => write!(f, "ubus IO 错误: {msg}"),
            UbusError::Timeout => f.write_str("ubus 请求超时"),
            UbusError::Status(code) => write!(
                f,
                "ubus 状态错误: {code} ({})",
                UbusStatus::from(*code).as_str()
            ),
            UbusError::NotFound => f.write_str("ubus 对象或方法不存在"),
            UbusError::Invalid(msg) => write!(f, "ubus 数据错误: {msg}"),
            UbusError::Closed => f.write_str("ubus 通道已关闭"),
        }
    }
}

impl std::error::Error for UbusError {}

/// 允许业务侧继续用 `Result<T, String>`：`?` 可直接把 [`UbusError`] 转成错误串。
impl From<UbusError> for String {
    fn from(err: UbusError) -> Self {
        err.to_string()
    }
}

impl From<RawUbusError> for UbusError {
    fn from(err: RawUbusError) -> Self {
        match err {
            RawUbusError::Status(code) if code == UbusStatus::NOT_FOUND.value() => {
                UbusError::NotFound
            }
            RawUbusError::Status(code) => UbusError::Status(code),
            RawUbusError::Timeout => UbusError::Timeout,
            RawUbusError::IO(e) => UbusError::Io(e.to_string()),
            other => UbusError::Invalid(other.to_string()),
        }
    }
}

fn map_io(err: std::io::Error) -> UbusError {
    UbusError::Io(err.to_string())
}

/// 返回 ubusd socket 路径。
///
/// 优先级：`MT5700_UBUS_SOCKET` 环境变量 > 存在的默认/旧版路径 > 默认路径。
pub fn socket_path() -> PathBuf {
    if let Some(value) = std::env::var_os(SOCKET_ENV) {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    for candidate in [DEFAULT_SOCKET, LEGACY_SOCKET] {
        let path = Path::new(candidate);
        if path.exists() {
            return path.to_path_buf();
        }
    }
    PathBuf::from(DEFAULT_SOCKET)
}

/// 指数退避：首次间隔 `initial`，每次翻倍，封顶 `max`。
#[derive(Debug, Clone)]
pub struct Backoff {
    initial: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    pub fn new(initial: Duration, max: Duration) -> Self {
        let initial = initial.max(Duration::from_millis(1));
        let max = max.max(initial);
        Self {
            initial,
            max,
            next: initial,
        }
    }

    /// 当前应当等待的时长；取走后再翻倍。
    pub fn next_delay(&mut self) -> Duration {
        let delay = self.next;
        self.next = self.next.saturating_mul(2).min(self.max);
        delay
    }

    /// 连接恢复后重置到初始间隔。
    pub fn reset(&mut self) {
        self.next = self.initial;
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new(Duration::from_millis(100), Duration::from_secs(2))
    }
}

/// 一条 ubus 事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UbusEvent {
    /// 事件类型，如 `interface.up`、`ubus.object.add`。
    pub kind: String,
    /// 事件负载的紧凑 JSON（无负载时为 `{}`）。
    pub data: String,
}

impl UbusEvent {
    /// 把负载解析成 JSON 值，供业务侧按字段取值。
    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.data).ok()
    }
}

fn stream_to_json(attrs: BlobIter<::ubus::Blob<'_>>) -> String {
    serde_json::to_string(&attrs.as_table()).unwrap_or_else(|_| "{}".to_string())
}

/// 同步 ubus 客户端。
///
/// 内部是阻塞 IO，异步上下文请用 [`AsyncUbus`]，或在 `spawn_blocking` 中调用。
pub struct UbusClient {
    conn: Connection<UnixStream>,
    path: PathBuf,
}

impl UbusClient {
    /// 连接默认 socket（可通过 [`SOCKET_ENV`] 覆盖）。
    pub fn connect() -> Result<Self, UbusError> {
        Self::connect_path(socket_path())
    }

    /// 连接指定 socket。
    pub fn connect_path(path: impl AsRef<Path>) -> Result<Self, UbusError> {
        let path = path.as_ref().to_path_buf();
        let stream = UnixStream::connect(&path).map_err(map_io)?;
        // 握手阶段必须有超时，否则 ubusd 不响应时会永久阻塞。
        stream
            .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
            .map_err(map_io)?;
        stream
            .set_write_timeout(Some(HANDSHAKE_TIMEOUT))
            .map_err(map_io)?;
        let mut conn = Connection::new(stream)?;
        conn.set_timeout(Some(DEFAULT_TIMEOUT))?;
        Ok(Self { conn, path })
    }

    /// 当前连接使用的 socket 路径。
    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// 修改后续请求的超时。
    pub fn set_timeout(&mut self, timeout: Duration) -> Result<(), UbusError> {
        self.conn.set_timeout(Some(timeout))?;
        Ok(())
    }

    /// 对象 lookup，返回对象 ID。
    pub fn lookup(&mut self, obj: &str) -> Result<u32, UbusError> {
        let id = self.conn.lookup_id(obj)?;
        if id == 0 {
            return Err(UbusError::NotFound);
        }
        Ok(id)
    }

    /// 调用对象方法，返回紧凑 JSON 应答（无参数时传 `None`）。
    pub fn call(
        &mut self,
        obj: &str,
        method: &str,
        args: Option<&str>,
    ) -> Result<String, UbusError> {
        self.conn
            .call(obj, method, args.unwrap_or(""))
            .map_err(UbusError::from)
    }

    /// 用临时超时调用，结束后恢复原超时。
    pub fn call_with_timeout(
        &mut self,
        obj: &str,
        method: &str,
        args: Option<&str>,
        timeout: Duration,
    ) -> Result<String, UbusError> {
        let previous = self.conn.timeout();
        self.conn.set_timeout(Some(timeout))?;
        let result = self.call(obj, method, args);
        let _ = self.conn.set_timeout(previous);
        result
    }

    /// 等待对象在总线上出现，返回对象 ID。
    pub fn wait_for(&mut self, obj: &str, timeout: Duration) -> Result<u32, UbusError> {
        self.conn
            .wait_for(obj, Some(timeout))
            .map_err(UbusError::from)
    }

    /// 发送 PING 并等待 STATUS(OK)，用于健康检查。
    pub fn ping(&mut self) -> Result<(), UbusError> {
        self.conn.ping().map_err(UbusError::from)
    }

    /// 重建连接并重新握手。
    pub fn reconnect(&mut self) -> Result<(), UbusError> {
        self.conn.reconnect(&self.path).map_err(UbusError::from)
    }

    /// 订阅事件，直到 `handler` 返回 `false`。
    ///
    /// `handler(kind, json)` 由调用线程同步执行，不要在里做长时间阻塞操作。
    pub fn listen<F>(&mut self, pattern: &str, mut handler: F) -> Result<(), UbusError>
    where
        F: FnMut(&str, &str) -> bool,
    {
        self.conn
            .listen_events(pattern, |kind, attrs| {
                let json = stream_to_json(attrs);
                handler(kind, &json)
            })
            .map_err(UbusError::from)
    }
}

/// 异步 ubus 客户端：同步连接放在专用工作线程里，业务侧只 `await` 应答。
///
/// - 不阻塞 Tokio reactor（工作线程是普通 `std::thread`）。
/// - 空闲 [`WORKER_IDLE`] 后退出循环，`Drop` 或 [`AsyncUbus::shutdown`] 会 join。
/// - 传输错误丢弃连接，下一次请求自动重连（见模块文档）。
pub struct AsyncUbus {
    tx: Option<Sender<Request>>,
    join: Option<JoinHandle<()>>,
    path: PathBuf,
}

enum Request {
    Call {
        obj: String,
        method: String,
        args: Option<String>,
        timeout: Duration,
        reply: tokio::sync::oneshot::Sender<Result<String, UbusError>>,
    },
    Lookup {
        obj: String,
        reply: tokio::sync::oneshot::Sender<Result<u32, UbusError>>,
    },
    Shutdown,
}

impl AsyncUbus {
    /// 连接默认 socket 并启动工作线程。
    pub fn spawn() -> Result<Self, UbusError> {
        Self::with_socket(socket_path())
    }

    /// 连接指定 socket 并启动工作线程。
    pub fn with_socket(path: impl Into<PathBuf>) -> Result<Self, UbusError> {
        let path = path.into();
        let (tx, rx) = mpsc::channel();
        let worker_path = path.clone();
        let join = thread::Builder::new()
            .name("ubus-worker".to_string())
            .spawn(move || worker_loop(&worker_path, rx))
            .map_err(map_io)?;
        Ok(Self {
            tx: Some(tx),
            join: Some(join),
            path,
        })
    }

    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// 调用对象方法，返回紧凑 JSON 应答。
    pub async fn call(
        &self,
        obj: &str,
        method: &str,
        args: Option<&str>,
    ) -> Result<String, UbusError> {
        self.call_with_timeout(obj, method, args, DEFAULT_TIMEOUT)
            .await
    }

    /// 用指定超时调用对象方法。
    pub async fn call_with_timeout(
        &self,
        obj: &str,
        method: &str,
        args: Option<&str>,
        timeout: Duration,
    ) -> Result<String, UbusError> {
        let (reply, wait) = tokio::sync::oneshot::channel();
        let request = Request::Call {
            obj: obj.to_string(),
            method: method.to_string(),
            args: args.map(|s| s.to_string()),
            timeout,
            reply,
        };
        self.send(request)?;
        wait.await.map_err(|_| UbusError::Closed)?
    }

    /// 对象 lookup，返回对象 ID。
    pub async fn lookup(&self, obj: &str) -> Result<u32, UbusError> {
        let (reply, wait) = tokio::sync::oneshot::channel();
        let request = Request::Lookup {
            obj: obj.to_string(),
            reply,
        };
        self.send(request)?;
        wait.await.map_err(|_| UbusError::Closed)?
    }

    fn send(&self, request: Request) -> Result<(), UbusError> {
        self.tx
            .as_ref()
            .ok_or(UbusError::Closed)?
            .send(request)
            .map_err(|_| UbusError::Closed)
    }

    /// 停止工作线程并等待退出。
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Request::Shutdown);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for AsyncUbus {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(path: &Path, rx: Receiver<Request>) {
    let mut client: Option<UbusClient> = None;
    let mut backoff = Backoff::default();
    loop {
        match rx.recv_timeout(WORKER_IDLE) {
            Ok(Request::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => continue,
            Ok(Request::Call {
                obj,
                method,
                args,
                timeout,
                reply,
            }) => {
                let result = ensure_client(&mut client, path, &mut backoff).and_then(|conn| {
                    conn.call_with_timeout(&obj, &method, args.as_deref(), timeout)
                });
                if matches!(&result, Err(err) if err.is_transport_error()) {
                    client = None;
                }
                let _ = reply.send(result);
            }
            Ok(Request::Lookup { obj, reply }) => {
                let result = ensure_client(&mut client, path, &mut backoff)
                    .and_then(|conn| conn.lookup(&obj));
                if matches!(&result, Err(err) if err.is_transport_error()) {
                    client = None;
                }
                let _ = reply.send(result);
            }
        }
    }
}

/// 取一个可用连接；没有就按退避重连，最多 [`RECONNECT_ATTEMPTS`] 次。
fn ensure_client<'a>(
    client: &'a mut Option<UbusClient>,
    path: &Path,
    backoff: &mut Backoff,
) -> Result<&'a mut UbusClient, UbusError> {
    if client.is_none() {
        let mut last = UbusError::Closed;
        for attempt in 0..RECONNECT_ATTEMPTS {
            if attempt > 0 {
                thread::sleep(backoff.next_delay());
            }
            match UbusClient::connect_path(path) {
                Ok(conn) => {
                    backoff.reset();
                    *client = Some(conn);
                    break;
                }
                Err(err) => last = err,
            }
        }
        if client.is_none() {
            return Err(last);
        }
    }
    Ok(client.as_mut().expect("client 已在上面初始化"))
}

/// 事件监听线程：断连重连，事件经 tokio mpsc 交给异步侧。
pub struct EventMonitor {
    stop: Arc<AtomicBool>,
    control: Arc<Mutex<Option<UnixStream>>>,
    join: Option<JoinHandle<()>>,
}

impl EventMonitor {
    /// 订阅默认 socket 上的事件。
    pub fn spawn(
        pattern: &str,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<UbusEvent>), UbusError> {
        Self::spawn_at(socket_path(), pattern)
    }

    /// 订阅指定 socket 上的事件。
    ///
    /// 返回前会先做一次连接与握手，把「ubusd 不可达」同步暴露给调用方；
    /// 之后的断连由监听线程按退避自行重连。
    pub fn spawn_at(
        path: impl AsRef<Path>,
        pattern: &str,
    ) -> Result<(Self, tokio::sync::mpsc::UnboundedReceiver<UbusEvent>), UbusError> {
        let path = path.as_ref().to_path_buf();
        let probe = UnixStream::connect(&path).map_err(map_io)?;
        probe
            .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
            .map_err(map_io)?;
        probe
            .set_write_timeout(Some(HANDSHAKE_TIMEOUT))
            .map_err(map_io)?;
        Connection::new(probe)?;

        let stop = Arc::new(AtomicBool::new(false));
        let control: Arc<Mutex<Option<UnixStream>>> = Arc::new(Mutex::new(None));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let thread_stop = Arc::clone(&stop);
        let thread_control = Arc::clone(&control);
        let pattern = pattern.to_string();
        let join = thread::Builder::new()
            .name("ubus-events".to_string())
            .spawn(move || listen_loop(&path, &pattern, &thread_stop, &thread_control, tx))
            .map_err(map_io)?;
        Ok((
            Self {
                stop,
                control,
                join: Some(join),
            },
            rx,
        ))
    }

    /// 停止监听并等待线程退出。
    pub fn stop(&mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        // 关闭控制流：监听线程阻塞在 read 上，shutdown 会把它唤醒。
        if let Ok(mut slot) = self.control.lock() {
            if let Some(stream) = slot.take() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for EventMonitor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn listen_loop(
    path: &Path,
    pattern: &str,
    stop: &AtomicBool,
    control: &Mutex<Option<UnixStream>>,
    tx: tokio::sync::mpsc::UnboundedSender<UbusEvent>,
) {
    let mut backoff = Backoff::default();
    while !stop.load(Ordering::Acquire) {
        let stream = match UnixStream::connect(path) {
            Ok(stream) => stream,
            Err(_) => {
                sleep_backoff(stop, &mut backoff);
                continue;
            }
        };
        let _ = stream.set_read_timeout(None);
        let ctl = match stream.try_clone() {
            Ok(ctl) => ctl,
            Err(_) => {
                sleep_backoff(stop, &mut backoff);
                continue;
            }
        };
        if let Ok(mut slot) = control.lock() {
            *slot = Some(ctl);
            // Drop 可能在本线程注册控制流之前就已执行：那时它拿不到 socket 去 shutdown，
            // 必须在注册的同一临界区里复查停止标志，否则会永久阻塞在下面的 listen 上。
            if stop.load(Ordering::Acquire) {
                if let Some(stream) = slot.take() {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                return;
            }
        }
        let mut conn = match Connection::new(stream) {
            Ok(conn) => conn,
            Err(_) => {
                clear_control(control);
                sleep_backoff(stop, &mut backoff);
                continue;
            }
        };
        backoff.reset();
        // 订阅成功后会一直阻塞读，直到断连或 socket 被 shutdown。
        let _ = conn.listen_events(pattern, |kind, attrs| {
            let event = UbusEvent {
                kind: kind.to_string(),
                data: stream_to_json(attrs),
            };
            let _ = tx.send(event);
            true
        });
        clear_control(control);
        if stop.load(Ordering::Acquire) {
            break;
        }
        sleep_backoff(stop, &mut backoff);
    }
}

fn clear_control(control: &Mutex<Option<UnixStream>>) {
    if let Ok(mut slot) = control.lock() {
        slot.take();
    }
}

/// 退避睡眠，按 50ms 切片检查停止标志，保证 Drop 能及时返回。
fn sleep_backoff(stop: &AtomicBool, backoff: &mut Backoff) {
    let mut left = backoff.next_delay();
    while !stop.load(Ordering::Acquire) && !left.is_zero() {
        let step = left.min(Duration::from_millis(50));
        thread::sleep(step);
        left = left.saturating_sub(step);
    }
}

// ---------------------------------------------------------------------------
// 测试：用 UnixListener + UnixStream::pair 风格的假 ubusd 验证协议与重连。
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use ::ubus::{
        BlobAttrId, BlobBuilder, BlobTag, UbusCmdType, UbusMsgHeader, UbusMsgVersion,
    };
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;
    use std::time::Instant;

    /// 最小 HELLO 帧：8 字节头 + 4 字节空 blob tag。
    const TEST_HELLO: &[u8] = &[
        0x00, 0x00, 0x00, 0x00, 0x2e, 0xb8, 0x63, 0xdb, 0x00, 0x00, 0x00, 0x04,
    ];

    fn read_msg(stream: &mut UnixStream) -> Option<(UbusMsgHeader, Vec<u8>)> {
        let mut prefix = [0u8; UbusMsgHeader::SIZE + BlobTag::SIZE];
        stream.read_exact(&mut prefix).ok()?;
        let header = UbusMsgHeader::from_bytes(
            prefix[..UbusMsgHeader::SIZE].try_into().expect("header 长度固定"),
        );
        let tag = BlobTag::from_bytes(
            prefix[UbusMsgHeader::SIZE..]
                .try_into()
                .expect("tag 长度固定"),
        );
        let mut body = vec![0u8; tag.inner_len()];
        stream.read_exact(&mut body).ok()?;
        Some((header, body))
    }

    fn write_msg(stream: &mut UnixStream, header: UbusMsgHeader, attrs: &[u8]) {
        let total = BlobTag::SIZE + attrs.len();
        let tag = BlobTag::new(0, total, false).expect("tag");
        let _ = stream.write_all(&header.to_bytes());
        let _ = stream.write_all(&tag.to_bytes());
        let _ = stream.write_all(attrs);
    }

    fn header(cmd: UbusCmdType, seq: ::ubus::BEu16, peer: u32) -> UbusMsgHeader {
        UbusMsgHeader {
            version: UbusMsgVersion::CURRENT,
            cmd_type: cmd,
            sequence: seq,
            peer: peer.into(),
        }
    }

    fn write_status(stream: &mut UnixStream, seq: ::ubus::BEu16, peer: u32, status: i32) {
        let mut buf = [0u8; 32];
        let mut builder = BlobBuilder::from_bytes(&mut buf);
        builder
            .push_u32(BlobAttrId::STATUS.value(), status as u32)
            .expect("status attr");
        let len = builder.len();
        write_msg(stream, header(UbusCmdType::STATUS, seq, peer), &buf[..len]);
    }

    #[derive(serde::Serialize)]
    struct FakeEvent {
        up: bool,
    }

    /// 假 ubusd 事件流：探测连接 -> 注册事件对象 -> 推送一条 `interface.up`。
    ///
    /// 推送后一直读到客户端关闭连接，用来验证监听线程能被 `stop` 及时唤醒。
    fn spawn_fake_event(listener: UnixListener) -> JoinHandle<()> {
        thread::spawn(move || {
            // 连接 1：`EventMonitor::spawn_at` 的探测连接，发 HELLO 后等它关闭。
            if let Ok((mut probe, _)) = listener.accept() {
                let _ = probe.write_all(TEST_HELLO);
                let mut scratch = [0u8; 64];
                let _ = probe.read(&mut scratch);
            }
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = stream.write_all(TEST_HELLO);

            // ADD_OBJECT（匿名订阅者对象）：必须回 OBJID，否则客户端直接报错。
            let Some((add, _)) = read_msg(&mut stream) else {
                return;
            };
            let mut buf = [0u8; 32];
            let mut builder = BlobBuilder::from_bytes(&mut buf);
            builder
                .push_u32(BlobAttrId::OBJID.value(), 500)
                .expect("objid attr");
            let len = builder.len();
            write_msg(
                &mut stream,
                header(UbusCmdType::DATA, add.sequence, 0),
                &buf[..len],
            );
            write_status(&mut stream, add.sequence, 0, 0);

            // INVOKE 到 system event 对象注册 pattern。
            let Some((reg, _)) = read_msg(&mut stream) else {
                return;
            };
            write_status(&mut stream, reg.sequence, 1, 0);

            // 推送事件到订阅者对象 500。
            let payload = ::ubus::to_blob(&FakeEvent { up: true }).expect("event blob");
            let mut event_buf = [0u8; 128];
            let mut event_builder = BlobBuilder::from_bytes(&mut event_buf);
            event_builder
                .push_u32(BlobAttrId::OBJID.value(), 500)
                .expect("event objid");
            event_builder
                .push_str(BlobAttrId::METHOD.value(), "interface.up")
                .expect("event method");
            event_builder
                .push_slice(BlobAttrId::DATA.value(), &payload)
                .expect("event data");
            let event_len = event_builder.len();
            write_msg(
                &mut stream,
                header(UbusCmdType::INVOKE, 88u16.into(), 1),
                &event_buf[..event_len],
            );

            // 客户端会回 STATUS 确认事件；之后一直读到连接关闭。
            while read_msg(&mut stream).is_some() {}
            let _ = stream.shutdown(Shutdown::Both);
        })
    }

    /// 假 ubusd：按顺序服务 `connections` 个连接，每个连接最多处理 `requests` 条请求。
    ///
    /// 请求数用尽后主动关闭连接，用来模拟 ubusd 断开；`lookup_status` 非 0 时
    /// LOOKUP 直接返回该状态码（用于验证 NOT_FOUND 映射）。
    fn spawn_fake(
        listener: UnixListener,
        connections: usize,
        requests: usize,
        lookup_status: i32,
    ) -> JoinHandle<()> {
        thread::spawn(move || {
            for _ in 0..connections {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = stream.write_all(TEST_HELLO);
                for _ in 0..requests {
                    let Some((hdr, _body)) = read_msg(&mut stream) else {
                        break;
                    };
                    match hdr.cmd_type {
                        UbusCmdType::LOOKUP if lookup_status != 0 => {
                            write_status(&mut stream, hdr.sequence, 0, lookup_status);
                        }
                        UbusCmdType::LOOKUP => {
                            let mut buf = [0u8; 32];
                            let mut builder = BlobBuilder::from_bytes(&mut buf);
                            builder
                                .push_u32(BlobAttrId::OBJID.value(), 7)
                                .expect("objid attr");
                            let len = builder.len();
                            write_msg(
                                &mut stream,
                                header(UbusCmdType::DATA, hdr.sequence, 7),
                                &buf[..len],
                            );
                            write_status(&mut stream, hdr.sequence, 7, 0);
                        }
                        UbusCmdType::INVOKE => {
                            // 带一个 IPv4 地址，供 netifd 地址判定测试复用；
                            // 其他调用只检查 up=true，不受额外字段影响。
                            let status = serde_json::json!({
                                "up": true,
                                "ipv4-address": [{"address": "10.0.0.2", "mask": 24}]
                            });
                            let payload = ::ubus::json_to_blob(&status.to_string()).expect("blob");
                            let mut buf = [0u8; 256];
                            let mut builder = BlobBuilder::from_bytes(&mut buf);
                            builder
                                .push_slice(BlobAttrId::DATA.value(), &payload)
                                .expect("data attr");
                            let len = builder.len();
                            write_msg(
                                &mut stream,
                                header(UbusCmdType::DATA, hdr.sequence, 7),
                                &buf[..len],
                            );
                            write_status(&mut stream, hdr.sequence, 7, 0);
                        }
                        _ => write_status(&mut stream, hdr.sequence, 0, 0),
                    }
                }
                let _ = stream.shutdown(Shutdown::Both);
            }
        })
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
    }

    fn temp_socket() -> (crate::system::test_support::TempDir, PathBuf, UnixListener) {
        let dir = crate::system::test_support::TempDir::new().expect("tempdir");
        let path = dir.join("ubus.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        (dir, path, listener)
    }

    #[test]
    fn backoff_grows_and_caps() {
        let mut backoff = Backoff::new(Duration::from_millis(10), Duration::from_millis(40));
        assert_eq!(backoff.next_delay(), Duration::from_millis(10));
        assert_eq!(backoff.next_delay(), Duration::from_millis(20));
        assert_eq!(backoff.next_delay(), Duration::from_millis(40));
        assert_eq!(backoff.next_delay(), Duration::from_millis(40));
        backoff.reset();
        assert_eq!(backoff.next_delay(), Duration::from_millis(10));
    }

    #[test]
    fn call_roundtrip_and_auto_reconnect() {
        let (_dir, path, listener) = temp_socket();
        // 第一个连接只处理一次调用的两条请求（lookup + invoke）后主动关闭。
        let server = spawn_fake(listener, 2, 2, 0);
        let client = AsyncUbus::with_socket(&path).expect("spawn worker");
        let rt = runtime();

        let json = rt
            .block_on(client.call("network.interface.MT5700M", "status", None))
            .expect("first call");
        assert!(json.contains("\"up\":true"), "unexpected json: {json}");

        // 连接已被服务端关闭：本次调用失败，客户端丢弃连接。
        let err = rt
            .block_on(client.call("network.interface.MT5700M", "status", None))
            .expect_err("connection closed");
        assert!(
            err.is_transport_error(),
            "expected transport error, got {err:?}"
        );

        // 下一次调用自动重连到第二个连接。
        let json = rt
            .block_on(client.call("network.interface.MT5700M", "status", None))
            .expect("reconnected call");
        assert!(json.contains("\"up\":true"), "unexpected json: {json}");

        drop(client);
        server.join().expect("fake server");
    }

    #[test]
    fn lookup_missing_maps_to_not_found() {
        let (_dir, path, listener) = temp_socket();
        let server = spawn_fake(listener, 1, 1, UbusStatus::NOT_FOUND.value());
        let mut client = UbusClient::connect_path(&path).expect("connect");
        assert_eq!(client.lookup("absent"), Err(UbusError::NotFound));
        drop(client);
        server.join().expect("fake server");
    }

    #[test]
    fn netifd_address_check_uses_ubus_status_and_not_found() {
        let (_dir, path, listener) = temp_socket();
        let server = spawn_fake(listener, 1, 2, 0);
        let mut client = UbusClient::connect_path(&path).expect("connect");
        assert!(
            crate::system::route::netifd_interface_has_address(&mut client, "MT5700M")
                .expect("status")
        );
        drop(client);
        server.join().expect("fake server");

        // NOT_FOUND 必须映射为“接口不存在/无地址”，而不是 IPC 故障。
        let (_dir, path, listener) = temp_socket();
        let server = spawn_fake(listener, 1, 1, UbusStatus::NOT_FOUND.value());
        let mut client = UbusClient::connect_path(&path).expect("connect");
        assert!(
            !crate::system::route::netifd_interface_has_address(&mut client, "missing")
                .expect("not found means no address")
        );
        drop(client);
        server.join().expect("fake server");

        // 名称校验发生在连接/请求之前；非法路径不能拼进 ubus 对象名。
        let (_dir, path, listener) = temp_socket();
        let server = spawn_fake(listener, 1, 0, 0);
        let mut client = UbusClient::connect_path(&path).expect("connect");
        assert!(matches!(
            crate::system::route::netifd_interface_has_address(&mut client, "../bad"),
            Err(UbusError::Invalid(_))
        ));
        drop(client);
        server.join().expect("fake server");
    }

    #[test]
    fn worker_reports_and_joins_without_leak() {
        let dir = crate::system::test_support::TempDir::new().expect("tempdir");
        let path = dir.join("missing.sock");
        let client = AsyncUbus::with_socket(&path).expect("spawn worker");
        let rt = runtime();
        let err = rt
            .block_on(client.call("network.interface", "status", None))
            .expect_err("no ubusd");
        assert!(err.is_transport_error(), "expected transport error: {err:?}");

        let started = Instant::now();
        drop(client);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "worker 未及时退出: {:?}",
            started.elapsed()
        );
    }

#[test]
    fn blob_params_roundtrip_nested_values() {
        let args = serde_json::json!({
            "cmd": "AT+CSQ",
            "since": 12u64,
            "enable": true,
            "indices": [1, 2, 3],
            "nested": { "action": "list" },
            "nothing": null,
        });
        let encoded = ::ubus::json_to_blob(&args.to_string()).expect("encode args");
        let decoded = blob_params(&encoded).expect("decode args");
        assert_eq!(decoded["cmd"], "AT+CSQ");
        assert_eq!(decoded["since"], 12);
        assert_eq!(decoded["enable"], true);
        assert_eq!(decoded["indices"], serde_json::json!([1, 2, 3]));
        assert_eq!(decoded["nested"]["action"], "list");
        // null 在 blob 里没有对应类型，编码时会被跳过；缺失与 null 对业务等价。
        assert!(decoded.get("nothing").is_none());

        let reply = serde_json::json!({ "success": true, "items": [{"cmd": "AT+CSQ"}] });
        let bytes = json_reply(&reply).expect("encode reply");
        let back = blob_params(&bytes).expect("decode reply");
        assert_eq!(back, reply);

        let empty = blob_params(&[]).expect("empty args");
        assert_eq!(empty, serde_json::json!({}));
    }

    #[test]
    fn blob_params_rejects_over_deep_nesting() {
        // 正常深度放行
        let mut value = serde_json::json!({ "leaf": 1 });
        for _ in 0..8 {
            value = serde_json::json!({ "wrap": value });
        }
        let encoded = ::ubus::json_to_blob(&value.to_string()).expect("encode");
        blob_params(&encoded).expect("浅层嵌套应正常解码");

        // 超过深度上限：构造一个 40 层的嵌套 TABLE，必须被深度预算扫描拒绝，
        // 而不是把栈溢出风险留给递归反序列化。
        let mut value = serde_json::json!({ "leaf": 1 });
        for _ in 0..40 {
            value = serde_json::json!({ "wrap": value });
        }
        let encoded = ::ubus::json_to_blob(&value.to_string()).expect("encode");
        let err = blob_params(&encoded).expect_err("超限嵌套必须报错");
        assert!(
            err.to_string().contains("层"),
            "应是深度上限错误: {err}"
        );
    }

    #[test]
    fn server_receives_invoke_and_replies_data() {
        let (_dir, path, listener) = temp_socket();

        let fake = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream.write_all(TEST_HELLO).expect("hello");

            // ADD_OBJECT：回 OBJID + STATUS。
            let (add_hdr, _) = read_msg(&mut stream).expect("add object");
            let mut buf = [0u8; 32];
            let mut builder = BlobBuilder::from_bytes(&mut buf);
            builder
                .push_u32(BlobAttrId::OBJID.value(), 4242)
                .unwrap();
            let len = builder.len();
            write_msg(
                &mut stream,
                header(UbusCmdType::DATA, add_hdr.sequence, 0),
                &buf[..len],
            );
            write_status(&mut stream, add_hdr.sequence, 0, 0);

            // 直接向已注册对象发一条 INVOKE（绕过 lookup，模拟 ubusd 转发）。
            let args = ::ubus::json_to_blob(r#"{"since":7}"#).expect("args blob");
            let mut inv_buf = [0u8; 128];
            let mut ib = BlobBuilder::from_bytes(&mut inv_buf);
            ib.push_u32(BlobAttrId::OBJID.value(), 4242).unwrap();
            ib.push_str(BlobAttrId::METHOD.value(), "events").unwrap();
            ib.push_slice(BlobAttrId::DATA.value(), &args).unwrap();
            let inv_len = ib.len();
            let invoke_hdr = header(UbusCmdType::INVOKE, 77u16.into(), 1);
            write_msg(&mut stream, invoke_hdr, &inv_buf[..inv_len]);

            // 读服务端 DATA 与 STATUS。
            let (data_hdr, data_body) = read_msg(&mut stream).expect("data reply");
            assert_eq!(data_hdr.cmd_type, UbusCmdType::DATA);
            let mut payload = &[][..];
            for attr in BlobIter::<::ubus::UbusMsgAttr>::new(&data_body) {
                if let ::ubus::UbusMsgAttr::Data(d) = attr {
                    payload = d;
                }
            }
            let json = blob_params(payload).expect("reply json");
            assert_eq!(json["seq"], 9);
            assert_eq!(json["events"], serde_json::json!([]));
            let (status_hdr, _) = read_msg(&mut stream).expect("status reply");
            assert_eq!(status_hdr.cmd_type, UbusCmdType::STATUS);
        });

        let methods = rpc_method_specs();
        let mut server = UbusServer::register(&path, &methods).expect("register");
        assert_eq!(server.object_id(), 4242);

        let req = server
            .recv_request()
            .expect("recv")
            .expect("expected invoke");
        assert_eq!(req.method, "events");
        assert_eq!(blob_params(&req.data).expect("params")["since"], 7);

        let reply = json_reply(&serde_json::json!({ "seq": 9, "events": [] })).expect("reply");
        server
            .reply_data(req.header, &reply)
            .expect("reply data");
        server
            .reply_status(req.header, UbusStatus::OK)
            .expect("reply status");
        drop(server);
        fake.join().expect("fake server");
    }

    #[test]
    fn rpc_method_table_covers_existing_rpc_methods() {
        let names: Vec<&str> = rpc_method_specs().iter().map(|m| m.name).collect();
        for expected in [
            "at",
            "batch",
            "sms",
            "events",
            "notify_test",
            "qq_bind_status",
            "qq_qr_start",
            "qq_qr_poll",
            "qq_qr_cancel",
            "qq_menu",
            "netrate",
            "usage",
            "usage_ctl",
            "logs",
            "usb",
            "task_status",
            "task_cancel",
            "task_list",
        ] {
            assert!(names.contains(&expected), "缺少方法 {expected}");
        }
    }

    #[test]
    fn event_monitor_receives_event_and_stops_promptly() {
        let (_dir, path, listener) = temp_socket();
        let server = spawn_fake_event(listener);
        let (mut monitor, mut events) =
            EventMonitor::spawn_at(&path, "interface.*").expect("spawn monitor");
        let rt = runtime();
        let event = rt
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(5), events.recv()).await
            })
            .expect("等待事件超时")
            .expect("事件通道关闭");
        assert_eq!(event.kind, "interface.up");
        let json = event.json().expect("事件负载应为 JSON");
        assert_eq!(json["up"], true, "unexpected event: {}", event.data);

        // 监听线程仍在阻塞读，stop 必须能把它唤醒并 join 返回。
        let started = Instant::now();
        monitor.stop();
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "监听线程未及时退出: {:?}",
            started.elapsed()
        );
        server.join().expect("fake server");
    }
}
