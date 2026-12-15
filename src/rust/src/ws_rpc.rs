// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 外部 WebSocket RPC 服务（`axum` + `ws://` + 二进制状态同步帧）。
//!
//! # 定位
//!
//! LuCI 内部 RPC 仍走 rpcd 进程内 ubus 对象 `mt5700d`（见 [`crate::ubus_rpc`]）；
//! 本模块提供**独立、默认关闭**的外部服务监听，供外部程序 / 插件接入：
//! 既可以通过统一 RPC 方法调用后端能力（`at` / `sms` / `usage` …），也可以
//! 订阅轻量二进制状态同步帧（`Snapshot` / `Delta` + 单调递增 `rev`）。
//!
//! # 架构
//!
//! - [`StateSync`]：`tokio::sync::RwLock` 维护全量状态与 `rev`；状态变化时
//!   计算增量，预序列化为 `bytes::Bytes`（`Snapshot` 缓存与 `Delta` 帧各一份），
//!   通过 `broadcast` 扇出给所有连接，避免逐连接重复序列化/拷贝。
//! - 连接级背压：每个连接有容量固定的 `mpsc` 出站队列；`broadcast` 转发走
//!   `try_send`，队列满或广播滞后（`Lagged`）时丢弃 Delta 并标记重同步，
//!   随后补发带 `FLAG_RESYNC` 的 Snapshot。写出带超时，避免慢客户端无限堆积。
//! - 认证：使用外部 WebSocket 独立的 UCI `websocket_auth_key`（不与后端 ubus
//!   对象认证 `ubus_auth_key` 共用）；握手支持 `?token=` 或
//!   `Authorization: Bearer`；留空（默认）表示不校验，`lan` 监听启动时告警。
//!
//! # 帧格式（固定头 + 载荷）
//!
//! ```text
//! 0        1        2                          10
//! +--------+--------+--------------------------+-------------------+
//! |msg_type| flags  | rev (u64, big-endian)    | payload (JSON)    |
//! +--------+--------+--------------------------+-------------------+
//! ```
//!
//! 载荷编码固定为 UTF-8 JSON（`FLAG_JSON`）；接口文档见 `docs/ws-rpc-api.md`。

use crate::config::{WebSocketConfig, WsRpcScope};
use crate::rpcserver::RpcCallError;
use async_trait::async_trait;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use bytes::{BufMut, Bytes, BytesMut};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, watch, Notify, RwLock, Semaphore};
use tokio::task::JoinSet;

/// WebSocket 路径。
pub const WS_PATH: &str = "/ws";
/// 健康检查路径（HTTP GET，无鉴权，仅返回协议版本与当前 rev）。
pub const HEALTH_PATH: &str = "/healthz";
/// 协议版本（写入健康检查与 `ping` 结果）。
pub const PROTOCOL_VERSION: u8 = 1;
/// 固定头长度：`msg_type(1) + flags(1) + rev(8)`。
pub const HEADER_LEN: usize = 10;

/// 消息类型：服务端 → 客户端全量快照。
pub const MSG_SNAPSHOT: u8 = 0x01;
/// 消息类型：服务端 → 客户端增量。
pub const MSG_DELTA: u8 = 0x02;
/// 消息类型：客户端 → 服务端 RPC 请求。
pub const MSG_REQUEST: u8 = 0x03;
/// 消息类型：服务端 → 客户端 RPC 应答（含错误信封）。
pub const MSG_RESPONSE: u8 = 0x04;

/// 帧标志：载荷为 UTF-8 JSON（当前 v1 所有帧均置位）。
pub const FLAG_JSON: u8 = 0x01;
/// 帧标志：该 Snapshot 是强制重同步帧（建连初始帧、背压/滞后补发或客户端显式 resync）。
pub const FLAG_RESYNC: u8 = 0x02;

/// 单条入站消息上限（256 KiB）。
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
/// 单个连接出站有界队列容量（帧数）。
pub const OUTBOUND_QUEUE_CAPACITY: usize = 64;
/// 最大并发连接数。
pub const MAX_CLIENTS: usize = 32;
/// 单连接同时处理的 RPC 请求上限。
pub const MAX_INFLIGHT_PER_CLIENT: usize = 16;
/// 广播通道容量（状态变化突发时允许的滞后窗口）。
pub const BROADCAST_CAPACITY: usize = 256;
/// 状态采集周期。
pub const STATE_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// 单帧写出超时（慢客户端超过该值即断开，防止拖死连接）。
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// 单条 RPC 请求总超时（覆盖最长短信事务 70s）。
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// 有客户端在线时激活的核心状态缓存键（均由 [`crate::state_cfg`] 白名单定义）。
///
/// 只调用 [`crate::state::StateCache::activate`] 标记活跃，由既有后台缓存任务
/// 按各自周期刷新；不会在 WS 线程里直接阻塞串口。
pub const WARM_STATE_COMMANDS: &[&str] = &[
    "AT^HCSQ?",
    "AT+C5GREG?",
    "AT+CGACT?",
    "AT+CGPADDR",
    "AT^NDISSTATQRY?",
    "AT^DSFLOWQRY",
    "AT^CHIPTEMP?",
    "AT^SIMSQ?",
];

/* ----------------------------- 帧编解码 ----------------------------- */

/// 帧解析/编码错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// 数据长度不足固定头长度。
    TooShort(usize),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::TooShort(n) => {
                write!(f, "帧长度不足：{n} < {HEADER_LEN} 字节固定头")
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// 固定头 + 载荷组成的协议帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub msg_type: u8,
    pub flags: u8,
    pub rev: u64,
    pub payload: Bytes,
}

impl Frame {
    /// 编码为连续 `Bytes`（固定头 10 字节 + 载荷，可零拷贝分发）。
    pub fn to_bytes(&self) -> Bytes {
        let mut buf = BytesMut::with_capacity(HEADER_LEN + self.payload.len());
        buf.put_u8(self.msg_type);
        buf.put_u8(self.flags);
        buf.put_u64(self.rev);
        buf.put_slice(&self.payload);
        buf.freeze()
    }

    /// 解码帧：载荷以 `Bytes::slice` 零拷贝切出。
    pub fn decode(data: Bytes) -> Result<Frame, FrameError> {
        if data.len() < HEADER_LEN {
            return Err(FrameError::TooShort(data.len()));
        }
        let msg_type = data[0];
        let flags = data[1];
        let mut rev_bytes = [0u8; 8];
        rev_bytes.copy_from_slice(&data[2..HEADER_LEN]);
        let rev = u64::from_be_bytes(rev_bytes);
        let payload = data.slice(HEADER_LEN..);
        Ok(Frame { msg_type, flags, rev, payload })
    }

    /// 不做完整解码，直接读取固定头中的 `rev`（用于广播去重/乱序判断）。
    pub fn peek_rev(data: &[u8]) -> Option<u64> {
        if data.len() < HEADER_LEN {
            return None;
        }
        let mut rev_bytes = [0u8; 8];
        rev_bytes.copy_from_slice(&data[2..HEADER_LEN]);
        Some(u64::from_be_bytes(rev_bytes))
    }
}

/* ----------------------------- 状态模型 ----------------------------- */

/// 使用量摘要（参与状态同步的稳定字段；刻意排除每秒跳动的 `now_ts`/`last_ts`）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageState {
    #[serde(default)]
    pub total_rx: u64,
    #[serde(default)]
    pub total_tx: u64,
    #[serde(default)]
    pub peak_rx: u64,
    #[serde(default)]
    pub peak_tx: u64,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub start_ts: i64,
    #[serde(default)]
    pub persist: bool,
    #[serde(default)]
    pub reset_day: u32,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub time_source: String,
}

impl From<&crate::usage::UsageSnapshot> for UsageState {
    fn from(s: &crate::usage::UsageSnapshot) -> Self {
        UsageState {
            total_rx: s.total_rx,
            total_tx: s.total_tx,
            peak_rx: s.peak_rx,
            peak_tx: s.peak_tx,
            device: s.device.clone(),
            start_ts: s.start_ts,
            persist: s.persist,
            reset_day: s.reset_day,
            source: s.source.clone(),
            time_source: s.time_source.clone(),
        }
    }
}

/// 状态全量快照载荷（Snapshot 帧的 JSON 对象）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StatePayload {
    /// AT 通道是否已连接模组。
    #[serde(default)]
    pub connected: bool,
    /// 事件总线当前序号（客户端可据此调用 `events` 拉取增量事件）。
    #[serde(default)]
    pub event_seq: u64,
    /// 状态缓存键值（指令大写 → 原始应答文本，多行以 `\r\n` 连接）。
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// 使用量摘要。
    #[serde(default)]
    pub usage: Option<UsageState>,
    /// 本次状态变化时刻（后端 `nettime::now_ms()`；未变化时不更新）。
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// 状态增量载荷（Delta 帧的 JSON 对象）：仅包含发生变化的字段。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeltaPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_seq: Option<u64>,
    /// `values` 增量：`Some(v)` 表示新增/更新，`None`（JSON `null`）表示删除。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Option<String>>,
    /// 外层 `None` 表示未变化；`Some(None)` 表示 usage 被清空（JSON `null`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Option<UsageState>>,
    /// 本次变化时刻。
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// 计算状态差分；无变化返回 `None`（不推进 `rev`、不广播）。
fn diff_state(old: &StatePayload, new: &StatePayload) -> Option<DeltaPayload> {
    let mut delta = DeltaPayload::default();
    let mut changed = false;
    if old.connected != new.connected {
        delta.connected = Some(new.connected);
        changed = true;
    }
    if old.event_seq != new.event_seq {
        delta.event_seq = Some(new.event_seq);
        changed = true;
    }
    if old.usage != new.usage {
        delta.usage = Some(new.usage.clone());
        changed = true;
    }
    if old.values != new.values {
        for (k, v) in &new.values {
            if old.values.get(k) != Some(v) {
                delta.values.insert(k.clone(), Some(v.clone()));
                changed = true;
            }
        }
        for k in old.values.keys() {
            if !new.values.contains_key(k) {
                delta.values.insert(k.clone(), None);
                changed = true;
            }
        }
    }
    if changed {
        Some(delta)
    } else {
        None
    }
}

fn serialize_json<T: Serialize>(value: &T) -> Bytes {
    match serde_json::to_vec(value) {
        Ok(bytes) => Bytes::from(bytes),
        Err(e) => {
            tracing::error!(target: "mt5700d::ws_rpc", error = %e, "状态载荷序列化失败，使用空对象占位");
            Bytes::from_static(b"{}")
        }
    }
}

/* ----------------------------- 状态同步中心 ----------------------------- */

struct StateInner {
    rev: u64,
    state: StatePayload,
    /// 预序列化的 Snapshot 载荷与整帧缓存，供新连接/重同步直接克隆 `Bytes`。
    snapshot_payload: Bytes,
    snapshot_frame: Bytes,
}

/// 全量状态与 `rev` 的唯一持有者，并向所有连接广播预编码的 Delta 帧。
pub struct StateSync {
    inner: RwLock<StateInner>,
    tx: broadcast::Sender<Bytes>,
}

impl StateSync {
    pub fn new() -> StateSync {
        let state = StatePayload::default();
        let payload = serialize_json(&state);
        let frame = Frame {
            msg_type: MSG_SNAPSHOT,
            flags: FLAG_JSON,
            rev: 0,
            payload: payload.clone(),
        }
        .to_bytes();
        let (tx, _rx) = broadcast::channel(BROADCAST_CAPACITY);
        StateSync {
            inner: RwLock::new(StateInner {
                rev: 0,
                state,
                snapshot_payload: payload,
                snapshot_frame: frame,
            }),
            tx,
        }
    }

    /// 订阅增量广播（每个连接在发送初始 Snapshot 前调用）。
    pub fn subscribe(&self) -> broadcast::Receiver<Bytes> {
        self.tx.subscribe()
    }

    pub async fn current_rev(&self) -> u64 {
        self.inner.read().await.rev
    }

    pub async fn snapshot_payload(&self) -> StatePayload {
        self.inner.read().await.state.clone()
    }

    /// 取 Snapshot 帧；`resync=true` 时置 `FLAG_RESYNC`（共享缓存载荷，仅重拼 10 字节头）。
    pub async fn snapshot_frame(&self, resync: bool) -> Bytes {
        let guard = self.inner.read().await;
        if !resync {
            return guard.snapshot_frame.clone();
        }
        Frame {
            msg_type: MSG_SNAPSHOT,
            flags: FLAG_JSON | FLAG_RESYNC,
            rev: guard.rev,
            payload: guard.snapshot_payload.clone(),
        }
        .to_bytes()
    }

    /// 写入新状态：无变化直接返回 `None`；变化时推进 `rev`、更新缓存并广播 Delta。
    pub async fn update(&self, mut new_state: StatePayload) -> Option<u64> {
        let mut guard = self.inner.write().await;
        let mut delta = diff_state(&guard.state, &new_state)?;
        let rev = guard.rev.wrapping_add(1).max(1);
        new_state.updated_at_ms = crate::nettime::now_ms();
        delta.updated_at_ms = new_state.updated_at_ms;

        let snapshot_payload = serialize_json(&new_state);
        let snapshot_frame = Frame {
            msg_type: MSG_SNAPSHOT,
            flags: FLAG_JSON,
            rev,
            payload: snapshot_payload.clone(),
        }
        .to_bytes();
        let delta_frame = Frame {
            msg_type: MSG_DELTA,
            flags: FLAG_JSON,
            rev,
            payload: serialize_json(&delta),
        }
        .to_bytes();

        guard.rev = rev;
        guard.state = new_state;
        guard.snapshot_payload = snapshot_payload;
        guard.snapshot_frame = snapshot_frame;
        drop(guard);

        // 没有订阅者时 send 返回 Err，属正常情况，静默忽略。
        let _ = self.tx.send(delta_frame);
        Some(rev)
    }
}

impl Default for StateSync {
    fn default() -> Self {
        Self::new()
    }
}

/* ----------------------------- 背压 / 重同步门控 ----------------------------- */

/// 连接级广播门控状态（纯状态机，便于单测覆盖丢弃与重同步路径）。
#[derive(Debug)]
struct DeltaGate {
    last_rev: u64,
    resync_pending: bool,
    dropped: u64,
}

impl DeltaGate {
    fn new(initial_rev: u64) -> Self {
        DeltaGate {
            last_rev: initial_rev,
            resync_pending: false,
            dropped: 0,
        }
    }

    /// 该 Delta 是否可以入队：丢弃旧于已发送版本的帧；重同步期间丢弃全部 Delta。
    fn delta_allowed(&mut self, rev: u64) -> bool {
        if self.resync_pending {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        rev > self.last_rev
    }

    /// 入队成功后推进已发送版本。
    fn mark_sent(&mut self, rev: u64) {
        if rev > self.last_rev {
            self.last_rev = rev;
        }
    }

    /// 出站队列满：丢弃当前 Delta，等待补发重同步 Snapshot。
    fn mark_overflow(&mut self) {
        self.resync_pending = true;
        self.dropped = self.dropped.saturating_add(1);
    }

    /// 广播通道滞后：丢弃已丢失区间并等待重同步 Snapshot。
    fn mark_lagged(&mut self, n: u64) {
        self.resync_pending = true;
        self.dropped = self.dropped.saturating_add(n);
    }

    fn resync_pending(&self) -> bool {
        self.resync_pending
    }

    /// 重同步 Snapshot 入队成功后清除标记。
    fn mark_resynced(&mut self, rev: u64) {
        if rev > self.last_rev {
            self.last_rev = rev;
        }
        self.resync_pending = false;
    }

    fn dropped(&self) -> u64 {
        self.dropped
    }
}

/* ----------------------------- RPC 后端抽象 ----------------------------- */

/// WebSocket 服务依赖的业务后端接口（生产由 [`crate::rpcserver::RpcServer`] 实现）。
#[async_trait]
pub trait WsRpcHandler: Send + Sync {
    /// 调用统一 RPC 方法（复用同一业务分发，但不经过 ubus auth_key 校验）。
    async fn ws_call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError>;
    /// 采集当前状态快照；`warm=true` 时激活核心状态缓存键（不阻塞串口）。
    async fn ws_state(&self, warm: bool) -> StatePayload;
}

#[async_trait]
impl WsRpcHandler for crate::rpcserver::RpcServer {
    async fn ws_call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError> {
        self.dispatch_ws_call(method, params).await
    }

    async fn ws_state(&self, warm: bool) -> StatePayload {
        if warm {
            for cmd in WARM_STATE_COMMANDS {
                self.warm_cache_value(cmd).await;
            }
        }
        let values = self.cache_values().await;
        let usage = self.usage_snapshot().await;
        StatePayload {
            connected: self.at_connected(),
            event_seq: self.event_seq(),
            values,
            usage: Some(UsageState::from(&usage)),
            updated_at_ms: 0,
        }
    }
}

/* ----------------------------- 连接处理 ----------------------------- */

#[derive(Clone)]
struct AppState {
    handler: Arc<dyn WsRpcHandler>,
    sync: Arc<StateSync>,
    auth_key: Arc<str>,
    clients: Arc<AtomicUsize>,
    refresh: Arc<Notify>,
    shutdown: watch::Receiver<bool>,
}

/// 出站队列元素：业务帧预编码为 `Bytes`；关闭帧用于优雅收尾。
enum Outbound {
    Binary(Bytes),
    Close,
}

/// 客户端请求 JSON。
#[derive(Debug, Deserialize)]
struct RpcRequestPayload {
    #[serde(default)]
    id: serde_json::Value,
    method: String,
    #[serde(default)]
    params: serde_json::Value,
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    code: i32,
    message: String,
}

fn encode_response(
    rev: u64,
    id: &serde_json::Value,
    result: Result<serde_json::Value, ErrorEnvelope>,
) -> Bytes {
    let payload = match result {
        Ok(value) => serde_json::json!({ "id": id, "result": value }),
        Err(e) => serde_json::json!({ "id": id, "error": { "code": e.code, "message": e.message } }),
    };
    Frame {
        msg_type: MSG_RESPONSE,
        flags: FLAG_JSON,
        rev,
        payload: serialize_json(&payload),
    }
    .to_bytes()
}

async fn send_binary(tx: &mpsc::Sender<Outbound>, bytes: Bytes) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(5), tx.send(Outbound::Binary(bytes))).await,
        Ok(Ok(()))
    )
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_token(params: &HashMap<String, String>, headers: &HeaderMap) -> Option<String> {
    if let Some(token) = params.get("token") {
        return Some(token.clone());
    }
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    let trimmed = raw.trim();
    if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
        return Some(trimmed[7..].trim().to_string());
    }
    None
}

fn token_allowed(expected: &str, provided: Option<&str>) -> bool {
    if expected.is_empty() {
        return true;
    }
    match provided {
        Some(p) => ct_eq(expected.as_bytes(), p.as_bytes()),
        None => false,
    }
}

struct ClientGuard(Arc<AtomicUsize>);

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn ws_handler(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let token = extract_token(&params, &headers);
    if !token_allowed(&state.auth_key, token.as_deref()) {
        tracing::warn!(target: "mt5700d::ws_rpc", "WebSocket 握手被拒绝：认证令牌无效");
        return (StatusCode::UNAUTHORIZED, "unauthorized\n").into_response();
    }
    // 先占位（RAII guard 在 upgrade 失败/回调未执行时同样会归还名额）。
    let prev = state.clients.fetch_add(1, Ordering::AcqRel);
    if prev >= MAX_CLIENTS {
        state.clients.fetch_sub(1, Ordering::AcqRel);
        tracing::warn!(target: "mt5700d::ws_rpc", "WebSocket 连接被拒绝：并发连接已达上限 {}", MAX_CLIENTS);
        return (StatusCode::SERVICE_UNAVAILABLE, "too many clients\n").into_response();
    }
    let guard = ClientGuard(state.clients.clone());
    state.refresh.notify_one();
    let state2 = state.clone();
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            let _guard = guard;
            handle_socket(socket, state2).await;
        })
        .into_response()
}

async fn health_handler(State(state): State<AppState>) -> Response {
    let rev = state.sync.current_rev().await;
    let body = serde_json::json!({
        "ok": true,
        "service": "mt5700d.ws-rpc",
        "protocol": PROTOCOL_VERSION,
        "rev": rev,
    })
    .to_string();
    (
        StatusCode::OK,
        [("content-type", "application/json; charset=utf-8")],
        body,
    )
        .into_response()
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel::<Outbound>(OUTBOUND_QUEUE_CAPACITY);

    // 写出任务独占 sink：带超时，慢客户端超时即断连，避免阻塞读侧。
    let writer = tokio::spawn(async move {
        while let Some(item) = rx.recv().await {
            let msg = match item {
                Outbound::Binary(bytes) => Message::Binary(bytes),
                Outbound::Close => Message::Close(None),
            };
            match tokio::time::timeout(WRITE_TIMEOUT, sink.send(msg)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    tracing::debug!(target: "mt5700d::ws_rpc", error = %e, "WebSocket 写出失败，关闭连接");
                    break;
                }
                Err(_) => {
                    tracing::warn!(target: "mt5700d::ws_rpc", "WebSocket 写出超时（{}s），断开慢客户端", WRITE_TIMEOUT.as_secs());
                    break;
                }
            }
        }
        let _ = sink.close().await;
    });

    let mut brx = state.sync.subscribe();
    let initial = state.sync.snapshot_frame(true).await;
    let initial_rev = Frame::peek_rev(&initial).unwrap_or(0);
    let mut gate = DeltaGate::new(initial_rev);
    let mut ctx = state.shutdown.clone();
    let semaphore = Arc::new(Semaphore::new(MAX_INFLIGHT_PER_CLIENT));
    let mut req_tasks: JoinSet<()> = JoinSet::new();
    let mut resync_tick = tokio::time::interval(Duration::from_millis(50));
    resync_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    resync_tick.tick().await;

    let _ = send_binary(&tx, initial).await;

    loop {
        tokio::select! {
            _ = ctx.changed() => break,
            Some(_) = req_tasks.join_next(), if !req_tasks.is_empty() => {}
            frame = brx.recv() => {
                match frame {
                    Ok(bytes) => {
                        let rev = Frame::peek_rev(&bytes).unwrap_or(0);
                        if !gate.delta_allowed(rev) {
                            continue;
                        }
                        match tx.try_send(Outbound::Binary(bytes)) {
                            Ok(()) => gate.mark_sent(rev),
                            Err(mpsc::error::TrySendError::Full(_)) => gate.mark_overflow(),
                            Err(mpsc::error::TrySendError::Closed(_)) => break,
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        gate.mark_lagged(n);
                        tracing::warn!(target: "mt5700d::ws_rpc", dropped = n, "WebSocket 状态广播滞后，将补发重同步 Snapshot");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = resync_tick.tick(), if gate.resync_pending() => {
                let snap = state.sync.snapshot_frame(true).await;
                let rev = Frame::peek_rev(&snap).unwrap_or(0);
                match tx.try_send(Outbound::Binary(snap)) {
                    Ok(()) => {
                        tracing::debug!(target: "mt5700d::ws_rpc", rev, dropped = gate.dropped(), "WebSocket 已入队重同步 Snapshot");
                        gate.mark_resynced(rev);
                    }
                    Err(mpsc::error::TrySendError::Full(_)) => {}
                    Err(mpsc::error::TrySendError::Closed(_)) => break,
                }
            }
            msg = stream.next() => {
                match msg {
                    Some(Ok(Message::Binary(data))) => {
                        handle_client_binary(&state, &tx, &semaphore, &mut req_tasks, data).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        // 调试用文本帧：直接当作 JSON 请求载荷解析，响应仍走二进制 RESPONSE。
                        let payload = Bytes::copy_from_slice(text.as_str().as_bytes());
                        handle_client_request_payload(&state, &tx, &semaphore, &mut req_tasks, payload).await;
                    }
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(e)) => {
                        tracing::debug!(target: "mt5700d::ws_rpc", error = %e, "WebSocket 读取失败");
                        break;
                    }
                }
            }
        }
    }

    req_tasks.abort_all();
    let _ = tx.try_send(Outbound::Close);
    drop(tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

async fn send_error_now(
    state: &AppState,
    tx: &mpsc::Sender<Outbound>,
    id: serde_json::Value,
    code: i32,
    message: String,
) {
    let rev = state.sync.current_rev().await;
    let frame = encode_response(rev, &id, Err(ErrorEnvelope { code, message }));
    let _ = send_binary(tx, frame).await;
}

async fn handle_client_binary(
    state: &AppState,
    tx: &mpsc::Sender<Outbound>,
    semaphore: &Arc<Semaphore>,
    tasks: &mut JoinSet<()>,
    data: Bytes,
) {
    match Frame::decode(data) {
        Ok(frame) => {
            if frame.msg_type != MSG_REQUEST {
                send_error_now(
                    state,
                    tx,
                    serde_json::Value::Null,
                    -32600,
                    format!("不支持的客户端消息类型：0x{:02x}（仅接受 REQUEST）", frame.msg_type),
                )
                .await;
                return;
            }
            handle_client_request_payload(state, tx, semaphore, tasks, frame.payload).await;
        }
        Err(e) => {
            send_error_now(state, tx, serde_json::Value::Null, -32600, e.to_string()).await;
        }
    }
}

async fn handle_client_request_payload(
    state: &AppState,
    tx: &mpsc::Sender<Outbound>,
    semaphore: &Arc<Semaphore>,
    tasks: &mut JoinSet<()>,
    payload: Bytes,
) {
    let req: RpcRequestPayload = match serde_json::from_slice(&payload) {
        Ok(r) => r,
        Err(e) => {
            send_error_now(
                state,
                tx,
                serde_json::Value::Null,
                -32700,
                format!("请求 JSON 解析失败：{e}"),
            )
            .await;
            return;
        }
    };
    if req.method.is_empty() {
        send_error_now(state, tx, req.id, -32600, "缺少 method".to_string()).await;
        return;
    }

    if req.method == "resync" {
        let snap = state.sync.snapshot_frame(true).await;
        let rev = Frame::peek_rev(&snap).unwrap_or(0);
        let _ = send_binary(tx, snap).await;
        let frame = encode_response(
            rev,
            &req.id,
            Ok(serde_json::json!({ "resync": true, "rev": rev })),
        );
        let _ = send_binary(tx, frame).await;
        return;
    }

    let Ok(permit) = semaphore.clone().try_acquire_owned() else {
        send_error_now(
            state,
            tx,
            req.id,
            -32000,
            format!("并发请求已达上限（{}），请稍后重试", MAX_INFLIGHT_PER_CLIENT),
        )
        .await;
        return;
    };

    let handler = state.handler.clone();
    let sync = state.sync.clone();
    let tx2 = tx.clone();
    tasks.spawn(async move {
        let _permit = permit;
        let result: Result<serde_json::Value, ErrorEnvelope> = match req.method.as_str() {
            "ping" => Ok(serde_json::json!({
                "pong": true,
                "protocol": PROTOCOL_VERSION,
                "server_time_ms": crate::nettime::now_ms(),
            })),
            "state" => match serde_json::to_value(sync.snapshot_payload().await) {
                Ok(v) => Ok(v),
                Err(e) => Err(ErrorEnvelope {
                    code: -32603,
                    message: format!("状态序列化失败：{e}"),
                }),
            },
            method => match tokio::time::timeout(REQUEST_TIMEOUT, handler.ws_call(method, req.params)).await {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(e)) => Err(ErrorEnvelope { code: e.code, message: e.message }),
                Err(_) => Err(ErrorEnvelope {
                    code: -32000,
                    message: format!("请求超时（{}s）", REQUEST_TIMEOUT.as_secs()),
                }),
            },
        };
        let rev = sync.current_rev().await;
        let frame = encode_response(rev, &req.id, result);
        let _ = tokio::time::timeout(Duration::from_secs(5), tx2.send(Outbound::Binary(frame))).await;
    });
}

/* ----------------------------- 服务启动 / 停止 ----------------------------- */

async fn collect_loop(
    handler: Arc<dyn WsRpcHandler>,
    sync: Arc<StateSync>,
    clients: Arc<AtomicUsize>,
    refresh: Arc<Notify>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(STATE_POLL_INTERVAL) => {}
            _ = refresh.notified() => {}
        }
        if *stop.borrow() {
            break;
        }
        let warm = clients.load(Ordering::Relaxed) > 0;
        let state = handler.ws_state(warm).await;
        if let Some(rev) = sync.update(state).await {
            tracing::debug!(target: "mt5700d::ws_rpc", rev, warm, "状态同步已推进");
        }
    }
}

/// 外部 WebSocket RPC 服务句柄；`shutdown` 触发 graceful shutdown 并等待任务结束。
pub struct WsRpcServer {
    local_addr: SocketAddr,
    stop_tx: watch::Sender<bool>,
    join: tokio::task::JoinHandle<()>,
    collector: tokio::task::JoinHandle<()>,
}

impl WsRpcServer {
    /// 绑定端口、启动状态采集与 axum 服务。
    ///
    /// 绑定失败（端口占用/权限不足/地址非法）返回 `Err`，由调用方记录日志且
    /// 不影响原有 LuCI/ubus 服务。
    pub async fn start(
        handler: Arc<dyn WsRpcHandler>,
        cfg: WebSocketConfig,
        shutdown: watch::Receiver<bool>,
    ) -> Result<Self, String> {
        let addr_text = format!("{}:{}", cfg.scope.bind_addr(), cfg.port);
        let addr: SocketAddr = addr_text
            .parse()
            .map_err(|e| format!("非法的监听地址 {addr_text}：{e}"))?;
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format!("绑定 {addr_text} 失败：{e}"))?;
        let local_addr = listener.local_addr().unwrap_or(addr);

        if cfg.scope == WsRpcScope::Lan && cfg.auth_key.is_empty() {
            tracing::warn!(
                target: "mt5700d::ws_rpc",
                port = cfg.port,
                "外部 WebSocket RPC 监听局域网（0.0.0.0）但 websocket_auth_key 为空（未配置时不校验），任何局域网主机均可访问"
            );
        }

        let sync = Arc::new(StateSync::new());
        let clients = Arc::new(AtomicUsize::new(0));
        let refresh = Arc::new(Notify::new());
        // 启动即写入一次基线快照（rev 0 -> 1，或空状态无变化保持 0）。
        let initial = handler.ws_state(false).await;
        let _ = sync.update(initial).await;

        let app_state = AppState {
            handler: handler.clone(),
            sync: sync.clone(),
            auth_key: Arc::from(cfg.auth_key.as_str()),
            clients: clients.clone(),
            refresh: refresh.clone(),
            shutdown: shutdown.clone(),
        };
        let app = Router::new()
            .route(WS_PATH, get(ws_handler))
            .route(HEALTH_PATH, get(health_handler))
            .with_state(app_state);

        let (stop_tx, stop_rx) = watch::channel(false);
        let collector = tokio::spawn(collect_loop(
            handler,
            sync,
            clients,
            refresh,
            stop_rx.clone(),
        ));
        let mut shutdown_rx = shutdown;
        let mut server_stop = stop_rx;
        let join = tokio::spawn(async move {
            let graceful = async move {
                tokio::select! {
                    _ = server_stop.changed() => {}
                    _ = shutdown_rx.changed() => {}
                }
            };
            if let Err(e) = axum::serve(listener, app)
                .with_graceful_shutdown(graceful)
                .await
            {
                tracing::error!(target: "mt5700d::ws_rpc", error = %e, "外部 WebSocket RPC 服务异常退出");
            } else {
                tracing::info!(target: "mt5700d::ws_rpc", "外部 WebSocket RPC 服务已停止");
            }
        });

        tracing::info!(
            target: "mt5700d::ws_rpc",
            addr = %local_addr,
            scope = cfg.scope.as_str(),
            auth = !cfg.auth_key.is_empty(),
            "外部 WebSocket RPC 已启动（ws://{}{}）",
            local_addr,
            WS_PATH
        );
        Ok(WsRpcServer {
            local_addr,
            stop_tx,
            join,
            collector,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// 请求服务停止并等待 axum / 状态采集任务收尾（最多 3s）。
    pub async fn shutdown(self) {
        let _ = self.stop_tx.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            let _ = self.join.await;
            let _ = self.collector.await;
        })
        .await;
    }
}

/* ----------------------------- tracing 桥接 ----------------------------- */

#[derive(Default)]
struct EventVisitor {
    message: Option<String>,
    fields: Vec<String>,
}

impl EventVisitor {
    fn push_field(&mut self, name: &str, value: String) {
        if name == "message" {
            self.message = Some(value);
        } else {
            self.fields.push(format!("{name}={value}"));
        }
    }

    fn render(&self) -> String {
        let mut out = self.message.clone().unwrap_or_default();
        if !self.fields.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&self.fields.join(" "));
        }
        out
    }
}

impl tracing::field::Visit for EventVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.push_field(field.name(), format!("{value:?}"));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.push_field(field.name(), value.to_string());
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.push_field(field.name(), value.to_string());
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.push_field(field.name(), value.to_string());
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.push_field(field.name(), value.to_string());
    }

    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.push_field(field.name(), value.to_string());
    }
}

struct LoggerBridgeLayer;

impl<S> tracing_subscriber::layer::Layer<S> for LoggerBridgeLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        // 只桥接本 crate 的 tracing 事件，避免 hyper/axum 内部日志污染业务日志。
        if !event.metadata().target().starts_with("mt5700d") {
            return;
        }
        let lv = match *event.metadata().level() {
            tracing::Level::TRACE | tracing::Level::DEBUG => crate::logger::Level::Debug,
            tracing::Level::INFO => crate::logger::Level::Info,
            tracing::Level::WARN => crate::logger::Level::Warn,
            tracing::Level::ERROR => crate::logger::Level::Error,
        };
        let mut visitor = EventVisitor::default();
        event.record(&mut visitor);
        crate::logger::emit(
            lv,
            crate::logcat::Category::Rpc,
            format_args!("{}", visitor.render()),
        );
    }
}

/// 安装全局 tracing subscriber：把 `mt5700d` 目标的事件转发到项目统一 logger
/// （环形缓冲 + 插件日志/syslog 规则不变）。重复调用无副作用。
pub fn init_tracing() {
    use tracing_subscriber::layer::SubscriberExt;
    let subscriber = tracing_subscriber::registry().with(LoggerBridgeLayer);
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/* ----------------------------- 单测 ----------------------------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout_is_fixed_10_bytes_big_endian() {
        let frame = Frame {
            msg_type: MSG_DELTA,
            flags: FLAG_JSON,
            rev: 0x0102_0304_0506_0708,
            payload: Bytes::from_static(br#"{"a":1}"#),
        };
        let bytes = frame.to_bytes();
        assert_eq!(bytes.len(), HEADER_LEN + 7);
        assert_eq!(bytes[0], MSG_DELTA);
        assert_eq!(bytes[1], FLAG_JSON);
        assert_eq!(&bytes[2..10], &[1, 2, 3, 4, 5, 6, 7, 8]);
        let decoded = Frame::decode(bytes.clone()).unwrap();
        assert_eq!(decoded, frame);
        assert_eq!(Frame::peek_rev(&bytes), Some(frame.rev));
    }

    #[test]
    fn frame_decode_rejects_short_and_handles_empty_payload() {
        assert_eq!(Frame::decode(Bytes::from_static(b"012345678")).unwrap_err(), FrameError::TooShort(9));
        assert_eq!(Frame::peek_rev(b"123"), None);
        let frame = Frame { msg_type: MSG_RESPONSE, flags: FLAG_JSON, rev: 1, payload: Bytes::new() };
        let decoded = Frame::decode(frame.to_bytes()).unwrap();
        assert!(decoded.payload.is_empty());
    }

    #[test]
    fn delta_diff_reports_only_changed_fields() {
        let old = StatePayload {
            connected: true,
            event_seq: 5,
            values: BTreeMap::from([
                ("AT^HCSQ?".to_string(), "old".to_string()),
                ("AT+CSQ?".to_string(), "keep".to_string()),
            ]),
            usage: Some(UsageState::default()),
            updated_at_ms: 1,
        };
        let new = StatePayload {
            connected: false,
            event_seq: 5,
            values: BTreeMap::from([
                ("AT^HCSQ?".to_string(), "new".to_string()),
                ("AT+CGACT?".to_string(), "1,1".to_string()),
            ]),
            usage: None,
            updated_at_ms: 999,
        };
        let delta = diff_state(&old, &new).expect("应产生增量");
        assert_eq!(delta.connected, Some(false));
        assert_eq!(delta.event_seq, None);
        assert_eq!(delta.values.get("AT^HCSQ?"), Some(&Some("new".to_string())));
        assert_eq!(delta.values.get("AT+CSQ?"), Some(&None));
        assert_eq!(delta.values.get("AT+CGACT?"), Some(&Some("1,1".to_string())));
        // Some(None) 序列化为 JSON null，供客户端清除该字段
        let json = serde_json::to_value(&delta).unwrap();
        assert_eq!(json["values"]["AT+CSQ?"], serde_json::Value::Null);
        assert_eq!(json["usage"], serde_json::Value::Null);
        // 忽略 updated_at_ms 的相同状态不产生增量
        assert_eq!(diff_state(&old, &old), None);
    }

    #[tokio::test]
    async fn state_sync_advances_rev_and_broadcasts_bytes() {
        let sync = StateSync::new();
        assert_eq!(sync.current_rev().await, 0);
        let mut rx = sync.subscribe();
        let base = sync.snapshot_payload().await;
        // 与初始状态相同：不推进 rev、不广播
        assert_eq!(sync.update(base.clone()).await, None);
        let mut next = base;
        next.connected = true;
        let rev = sync.update(next).await;
        assert_eq!(rev, Some(1));
        let delta = rx.recv().await.expect("应收到 Delta 帧");
        let frame = Frame::decode(delta).unwrap();
        assert_eq!(frame.msg_type, MSG_DELTA);
        assert_eq!(frame.flags, FLAG_JSON);
        assert_eq!(frame.rev, 1);
        let payload: serde_json::Value = serde_json::from_slice(&frame.payload).unwrap();
        assert_eq!(payload["connected"], serde_json::Value::Bool(true));
        let snap = Frame::decode(sync.snapshot_frame(true).await).unwrap();
        assert_eq!(snap.msg_type, MSG_SNAPSHOT);
        assert_eq!(snap.rev, 1);
        assert_eq!(snap.flags & FLAG_RESYNC, FLAG_RESYNC);
        assert_eq!(snap.flags & FLAG_JSON, FLAG_JSON);
    }

    #[tokio::test]
    async fn snapshot_frame_without_resync_omits_resync_flag() {
        let sync = StateSync::new();
        let snap = Frame::decode(sync.snapshot_frame(false).await).unwrap();
        assert_eq!(snap.msg_type, MSG_SNAPSHOT);
        assert_eq!(snap.flags, FLAG_JSON);
    }

    #[test]
    fn delta_gate_drops_overflow_and_requires_resync() {
        let mut gate = DeltaGate::new(10);
        assert!(!gate.delta_allowed(10), "重复/旧 rev 应丢弃");
        assert!(!gate.delta_allowed(9));
        assert!(gate.delta_allowed(11));
        gate.mark_sent(11);
        assert!(!gate.delta_allowed(11));
        gate.mark_overflow();
        assert!(gate.resync_pending());
        assert!(!gate.delta_allowed(12), "重同步未完成前不再接收 Delta");
        assert!(gate.dropped() >= 2);
        gate.mark_resynced(20);
        assert!(!gate.resync_pending());
        assert!(!gate.delta_allowed(19));
        assert!(gate.delta_allowed(21));
        gate.mark_lagged(5);
        assert!(gate.resync_pending());
        gate.mark_resynced(21);
        assert!(!gate.resync_pending());
    }

    #[test]
    fn auth_token_accepts_query_or_bearer_and_rejects_mismatch() {
        let mut params = HashMap::new();
        params.insert("token".to_string(), "secret".to_string());
        let headers = HeaderMap::new();
        assert_eq!(extract_token(&params, &headers).as_deref(), Some("secret"));
        assert!(token_allowed("secret", Some("secret")));
        assert!(!token_allowed("secret", Some("Secret")));
        assert!(!token_allowed("secret", None));
        assert!(token_allowed("", None), "空密钥表示不校验");

        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::AUTHORIZATION, "Bearer token-123".parse().unwrap());
        let empty = HashMap::new();
        assert_eq!(extract_token(&empty, &headers).as_deref(), Some("token-123"));
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }

    #[test]
    fn warm_commands_are_all_in_cache_whitelist() {
        let rules = crate::state_cfg::cache_rules();
        for cmd in WARM_STATE_COMMANDS {
            assert!(
                rules.iter().any(|r| r.key() == *cmd),
                "预热指令 {cmd} 不在 StateCache 白名单中"
            );
        }
        assert!(!WARM_STATE_COMMANDS.is_empty());
    }

    #[test]
    fn tracing_visitor_renders_message_and_fields() {
        let mut visitor = EventVisitor::default();
        visitor.push_field("message", "监听已启动".to_string());
        visitor.push_field("port", "6767".to_string());
        assert_eq!(visitor.render(), "监听已启动 port=6767");
        let mut only_fields = EventVisitor::default();
        only_fields.push_field("rev", "3".to_string());
        assert_eq!(only_fields.render(), "rev=3");
    }

    /* ---------------- 真实 axum / WebSocket 集成测试 ---------------- */

    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as TungMessage;

    struct MockHandler {
        state: std::sync::Mutex<StatePayload>,
    }

    impl MockHandler {
        fn new() -> Arc<Self> {
            Arc::new(MockHandler {
                state: std::sync::Mutex::new(StatePayload::default()),
            })
        }

        fn set_connected(&self, connected: bool) {
            self.state.lock().unwrap().connected = connected;
        }
    }

    #[async_trait]
    impl WsRpcHandler for MockHandler {
        async fn ws_call(
            &self,
            method: &str,
            params: serde_json::Value,
        ) -> Result<serde_json::Value, RpcCallError> {
            match method {
                "echo" => Ok(params),
                "fail" => Err(RpcCallError {
                    code: -32002,
                    message: "boom".to_string(),
                }),
                _ => Err(RpcCallError {
                    code: -32601,
                    message: format!("unknown method: {method}"),
                }),
            }
        }

        async fn ws_state(&self, _warm: bool) -> StatePayload {
            self.state.lock().unwrap().clone()
        }
    }

    fn test_cfg(port: u16, auth_key: &str) -> WebSocketConfig {
        WebSocketConfig {
            enabled: true,
            port,
            scope: WsRpcScope::Local,
            auth_key: auth_key.to_string(),
            scan_timeout: Duration::from_secs(180),
        }
    }

    async fn read_binary<S>(ws: &mut S) -> Bytes
    where
        S: futures_util::Stream<Item = Result<TungMessage, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(6), ws.next())
                .await
                .expect("等待 WebSocket 帧超时")
                .expect("WebSocket 流已结束")
                .expect("WebSocket 读取失败");
            match msg {
                TungMessage::Binary(bytes) => return bytes,
                TungMessage::Ping(_) | TungMessage::Pong(_) => continue,
                other => panic!("预期二进制帧，实际: {other:?}"),
            }
        }
    }

    async fn read_frame_of_type<S>(ws: &mut S, msg_type: u8) -> Frame
    where
        S: futures_util::Stream<Item = Result<TungMessage, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        loop {
            let frame = Frame::decode(read_binary(ws).await).unwrap();
            if frame.msg_type == msg_type {
                return frame;
            }
        }
    }

    #[tokio::test]
    async fn ws_server_handshake_snapshot_delta_and_rpc_roundtrip() {
        let mock = MockHandler::new();
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let server = WsRpcServer::start(mock.clone(), test_cfg(0, "s3cret"), shutdown_rx)
            .await
            .expect("服务应绑定成功");
        let addr = server.local_addr();
        assert_ne!(addr.port(), 0);

        // 未带令牌：握手被 401 拒绝
        assert!(
            tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}"))
                .await
                .is_err(),
            "缺少令牌的握手必须被拒绝"
        );
        // 错误令牌同样拒绝
        assert!(
            tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}?token=wrong"))
                .await
                .is_err(),
            "错误令牌的握手必须被拒绝"
        );

        // 正确令牌：连接成功并立即收到带 RESYNC 标志的 Snapshot
        let (ws, _) = tokio_tungstenite::connect_async(format!(
            "ws://{addr}{WS_PATH}?token=s3cret"
        ))
        .await
        .expect("带令牌握手应成功");
        let mut ws = ws;
        let snapshot = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(snapshot.msg_type, MSG_SNAPSHOT);
        assert_eq!(snapshot.flags & FLAG_JSON, FLAG_JSON);
        assert_eq!(snapshot.flags & FLAG_RESYNC, FLAG_RESYNC);
        let payload: StatePayload = serde_json::from_slice(&snapshot.payload).unwrap();
        assert!(!payload.connected);
        let rev0 = snapshot.rev;

        // 文本调试请求 → 二进制 RESPONSE
        ws.send(TungMessage::Text(
            serde_json::json!({ "id": 7, "method": "ping" }).to_string().into(),
        ))
        .await
        .unwrap();
        let resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(resp.msg_type, MSG_RESPONSE);
        let body: serde_json::Value = serde_json::from_slice(&resp.payload).unwrap();
        assert_eq!(body["id"], 7);
        assert_eq!(body["result"]["pong"], true);
        assert_eq!(body["result"]["protocol"], PROTOCOL_VERSION);

        // 二进制 REQUEST → RESPONSE（echo 与错误码透传）
        let echo_req = Frame {
            msg_type: MSG_REQUEST,
            flags: FLAG_JSON,
            rev: rev0,
            payload: serialize_json(&serde_json::json!({
                "id": "a",
                "method": "echo",
                "params": { "x": 1 }
            })),
        }
        .to_bytes();
        ws.send(TungMessage::Binary(echo_req)).await.unwrap();
        let resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&resp.payload).unwrap();
        assert_eq!(body["id"], "a");
        assert_eq!(body["result"], serde_json::json!({ "x": 1 }));

        let fail_req = Frame {
            msg_type: MSG_REQUEST,
            flags: FLAG_JSON,
            rev: rev0,
            payload: serialize_json(&serde_json::json!({
                "id": 9,
                "method": "fail"
            })),
        }
        .to_bytes();
        ws.send(TungMessage::Binary(fail_req)).await.unwrap();
        let resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&resp.payload).unwrap();
        assert_eq!(body["error"]["code"], -32002);
        assert_eq!(body["error"]["message"], "boom");

        // 畸形帧：返回 -32600 错误信封而不是断开连接
        ws.send(TungMessage::Binary(Bytes::from_static(b"short")))
            .await
            .unwrap();
        let resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&resp.payload).unwrap();
        assert_eq!(body["error"]["code"], -32600);

        // 状态变化 → 后台采集推进 rev 并广播 Delta
        mock.set_connected(true);
        let delta_frame = read_frame_of_type(&mut ws, MSG_DELTA).await;
        assert!(delta_frame.rev > rev0);
        assert_eq!(delta_frame.flags, FLAG_JSON);
        let delta: DeltaPayload = serde_json::from_slice(&delta_frame.payload).unwrap();
        assert_eq!(delta.connected, Some(true));
        assert!(delta.updated_at_ms > 0);

        // 显式 resync：先收到带 FLAG_RESYNC 的最新 Snapshot，再收到应答
        let resync_req = Frame {
            msg_type: MSG_REQUEST,
            flags: FLAG_JSON,
            rev: delta_frame.rev,
            payload: serialize_json(&serde_json::json!({ "id": 11, "method": "resync" })),
        }
        .to_bytes();
        ws.send(TungMessage::Binary(resync_req)).await.unwrap();
        let resync_snap = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(resync_snap.msg_type, MSG_SNAPSHOT);
        assert_eq!(resync_snap.flags & FLAG_RESYNC, FLAG_RESYNC);
        assert!(resync_snap.rev >= delta_frame.rev);
        let resync_resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(resync_resp.msg_type, MSG_RESPONSE);
        let body: serde_json::Value = serde_json::from_slice(&resync_resp.payload).unwrap();
        assert_eq!(body["id"], 11);
        assert_eq!(body["result"]["resync"], true);

        // 优雅停止后端口不再接受新连接
        server.shutdown().await;
        assert!(
            tokio::net::TcpStream::connect(addr).await.is_err(),
            "shutdown 后不应再接受连接"
        );
    }

    #[tokio::test]
    async fn ws_server_empty_auth_key_allows_anonymous_connection() {
        let mock = MockHandler::new();
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let server = WsRpcServer::start(mock.clone(), test_cfg(0, ""), shutdown_rx)
            .await
            .expect("服务应绑定成功");
        let addr = server.local_addr();
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}"))
            .await
            .expect("websocket_auth_key 为空时应允许匿名连接");
        let snapshot = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(snapshot.msg_type, MSG_SNAPSHOT);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn ws_server_reports_bind_error_when_port_in_use() {
        let blocker = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = blocker.local_addr().unwrap().port();
        let mock = MockHandler::new();
        let (_tx, rx) = watch::channel(false);
        let result = WsRpcServer::start(mock, test_cfg(port, ""), rx).await;
        match result {
            Ok(server) => {
                server.shutdown().await;
                panic!("端口已占用时启动必须失败");
            }
            Err(err) => assert!(err.contains("绑定"), "错误信息应说明绑定失败: {err}"),
        }
        drop(blocker);
    }
}
