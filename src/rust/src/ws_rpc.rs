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
//! - `GET /healthz`：无鉴权健康检查，除 `rev` 外还返回非敏感只读模组摘要
//!   （信号、频段/频率/带宽、芯片温度、SIM 状态、注册状态、在线客户端数）；
//!   仅通过 10s 节流标记缓存键活跃，绝不在请求线程下发 AT，也不暴露号码/IP/卡号。
//! - `/ws`：支持 `push=0` 纯 RPC 模式、连接级 `subscribe`/`unsubscribe`/`resync`
//!   方法，并内置协议 Ping 心跳与静默连接超时回收（防止半开连接占满名额）。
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
//! - CSWSH 防护：浏览器握手必带 `Origin` 头，须命中可信来源白名单（同主机 + 同源端口
//!   或 uhttpd LuCI 监听端口；拒绝 `null`、跨站域名、DNS 重绑定域名及其它同 IP 非可信端口
//!   来源，HTTP `403`）；无 `Origin` 的非浏览器客户端（Node `ws` 等）不受此检查影响。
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
use crate::system::uci::Uci;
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
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, watch, Notify, RwLock, Semaphore};
use tokio::task::JoinSet;

/// WebSocket 路径。
pub const WS_PATH: &str = "/ws";
/// 健康检查路径（HTTP GET，无鉴权，返回协议版本、`rev` 与只读模组摘要）。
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
/// 服务端协议 Ping 心跳间隔：周期发送 Ping，客户端自动回 Pong 以保活并刷新活跃时间。
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
/// 静默连接回收阈值：超过该时长未收到客户端任何帧（含 Pong）即断开并归还连接名额。
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(90);
/// `/healthz` 触发后台只读缓存预热的节流间隔（预热只标记活跃，不在请求线程下发 AT）。
pub const HEALTH_WARM_THROTTLE: Duration = Duration::from_secs(10);
/// `/healthz` 模组摘要依赖的非敏感只读缓存键（刻意排除 CNUM/IMEI/IMSI/IP 等敏感项）。
pub const HEALTH_WARM_COMMANDS: &[&str] = &[
    "AT^HCSQ?",
    "AT^HFREQINFO?",
    "AT^SIMSQ?",
    "AT^CHIPTEMP?",
    "AT+C5GREG?",
    "AT+CSQ?",
];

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

    /// 单次读锁原子取出 `(rev, 状态快照)`，保证健康摘要中的字段与同一 `rev` 对应。
    pub async fn snapshot_with_rev(&self) -> (u64, StatePayload) {
        let guard = self.inner.read().await;
        (guard.rev, guard.state.clone())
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
    /// 激活 `/healthz` 摘要所需的非敏感只读缓存键（只标记活跃，不在调用方下发 AT）。
    async fn warm_health_cache(&self);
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

    async fn warm_health_cache(&self) {
        for cmd in HEALTH_WARM_COMMANDS {
            self.warm_cache_value(cmd).await;
        }
    }
}

/* ----------------------------- 连接处理 ----------------------------- */

#[derive(Debug, Clone, Copy)]
struct SocketOptions {
    heartbeat_interval: Duration,
    heartbeat_timeout: Duration,
}

impl Default for SocketOptions {
    fn default() -> Self {
        Self {
            heartbeat_interval: HEARTBEAT_INTERVAL,
            heartbeat_timeout: HEARTBEAT_TIMEOUT,
        }
    }
}

#[derive(Clone)]
struct AppState {
    handler: Arc<dyn WsRpcHandler>,
    sync: Arc<StateSync>,
    auth_key: Arc<str>,
    clients: Arc<AtomicUsize>,
    refresh: Arc<Notify>,
    shutdown: watch::Receiver<bool>,
    last_health_warm: Arc<std::sync::Mutex<Option<Instant>>>,
    socket_options: SocketOptions,
    origin_policy: OriginPolicy,
}

/// 出站队列元素：业务帧与 Ping 预编码为 `Bytes`；关闭帧用于优雅收尾。
enum Outbound {
    Binary(Bytes),
    Ping(Bytes),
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

/// 可信浏览器来源策略：
/// - 同源：Origin 端口与请求 `Host` 端口（或本 WS 实际监听端口）相等；
/// - LuCI 入口跨端口：Origin 的 scheme+port 属于 uhttpd `listen_http`/`listen_https`
///   （外加默认 `http:80` / `https:443`），从而保留 LuCI 80 端口连 6767 WS 的端口差异，
///   同时拒绝同 IP 其它非 LuCI 端口/不同 scheme 的服务页面。
#[derive(Debug, Clone)]
struct OriginPolicy {
    ws_port: u16,
    http_ports: Vec<u16>,
    https_ports: Vec<u16>,
}

impl OriginPolicy {
    fn new(ws_port: u16) -> Self {
        Self { ws_port, http_ports: vec![80], https_ports: vec![443] }
    }

    fn from_lists(ws_port: u16, http: Vec<u16>, https: Vec<u16>) -> Self {
        let mut p = Self::new(ws_port);
        for v in http {
            if !p.http_ports.contains(&v) {
                p.http_ports.push(v);
            }
        }
        for v in https {
            if !p.https_ports.contains(&v) {
                p.https_ports.push(v);
            }
        }
        p
    }

    fn scheme_port_trusted(&self, scheme: &str, port: u16) -> bool {
        if scheme == "http" {
            self.http_ports.contains(&port)
        } else {
            self.https_ports.contains(&port)
        }
    }
}

/// 解析 `uhttpd` 的 `listen_*` 值（如 `"0.0.0.0:8080"` / `"[::]:8443"` / `"80"`）为端口列表。
fn parse_listen_ports<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<u16> {
    let mut out = Vec::new();
    for raw in values {
        let s = raw.trim();
        let port_str = s.rsplit_once(':').map(|(_, p)| p).unwrap_or(s);
        if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(port) = port_str.parse::<u16>() {
            if port != 0 && !out.contains(&port) {
                out.push(port);
            }
        }
    }
    out
}

/// 启动时从 UCI 读取 uhttpd 监听端口（在 `spawn_blocking` 中执行，纯内存/文件读不写配置）。
fn load_origin_policy(ws_port: u16) -> OriginPolicy {
    let Ok(mut uci) = Uci::new() else {
        return OriginPolicy::new(ws_port);
    };
    let mut read_ports = |key: &str| -> Vec<u16> {
        uci.get(key)
            .ok()
            .flatten()
            .map(|v| parse_listen_ports(v.as_list()))
            .unwrap_or_default()
    };
    let http = read_ports("uhttpd.main.listen_http");
    let https = read_ports("uhttpd.main.listen_https");
    OriginPolicy::from_lists(ws_port, http, https)
}

/// 从 `Origin` 的 authority 或 `Host` 头里解析 `(host, Option<port>)`（去 IPv6 方括号）。
/// 拒绝 userinfo（`@`）与非数字/超范围/为 0 的端口，避免畸形 authority 混淆比较。
fn authority_parts(authority: &str) -> Option<(String, Option<u16>)> {
    let parse_port = |p: &str| -> Option<u16> {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n = p.parse::<u16>().ok()?;
        if n == 0 { None } else { Some(n) }
    };
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let close = rest.find(']')?;
        let inner = &rest[..close];
        let after = &rest[close + 1..];
        if after.is_empty() {
            (inner.to_string(), None)
        } else {
            let p = after.strip_prefix(':')?;
            (inner.to_string(), Some(parse_port(p)?))
        }
    } else if let Some((h, p)) = authority.split_once(':') {
        (h.to_string(), Some(parse_port(p)?))
    } else {
        (authority.to_string(), None)
    };
    if host.is_empty() {
        return None;
    }
    Some((host, port))
}

/// 解析 Origin 为 `(scheme, host, port)`，其中 `scheme` 已转小写，缺省端口补 `80`/`443`。
fn origin_parts(origin: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = origin.trim().split_once("://")?;
    let scheme_lower = if scheme.eq_ignore_ascii_case("http") {
        "http".to_string()
    } else if scheme.eq_ignore_ascii_case("https") {
        "https".to_string()
    } else {
        return None;
    };
    // Origin 规范不含 path；一旦出现路径段，截掉再取 authority。
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = authority_parts(authority)?;
    let port = port.unwrap_or(if scheme_lower == "http" { 80 } else { 443 });
    Some((scheme_lower, host, port))
}

fn host_parts(host: &str) -> Option<(String, Option<u16>)> {
    authority_parts(host.trim())
}

/// 归一化可接受的主机标识：仅允许 `localhost` 或 IP 字面量（拒绝任意域名以防 DNS 重绑定），
/// 并把回环地址（`localhost` / `127.x` / `::1`）归一到 `127.0.0.1` 便于等价比较。
fn canonical_loopback_or_ip(host: &str) -> Option<String> {
    if host.eq_ignore_ascii_case("localhost") {
        return Some("127.0.0.1".to_string());
    }
    match host.parse::<std::net::IpAddr>().ok()? {
        std::net::IpAddr::V4(v4) if v4.is_loopback() => Some("127.0.0.1".to_string()),
        std::net::IpAddr::V6(v6) if v6.is_loopback() => Some("127.0.0.1".to_string()),
        ip => Some(ip.to_string()),
    }
}

/// 浏览器 WebSocket 无法自定义 `Authorization` 头，CSWSH 防线放在可信 `Origin` 白名单上：
/// - 无 `Origin`：非浏览器客户端（Node `ws`、tungstenite、curl 等），放行；
/// - 有 `Origin`：必须是 `http(s)://` 且主机为 `localhost` 或 IP 字面量，归一化后与 `Host` 主机一致，
///   且满足以下二者之一：
///   1) 同源：`Origin` 端口与 `Host` 端口（未写端口时用本 WS 监听端口）相同（兼容反代同端口入口）；
///   2) LuCI Web 入口：`scheme + port` 命中 uhttpd 监听端口（含默认 `http:80`、`https:443`），
///      保留 LuCI（如 80 端口）访问 WS（6767 端口）的端口差异，同时拒绝同 IP 其它任意端口服务页面。
fn origin_allowed(origin: Option<&str>, host: Option<&str>, policy: &OriginPolicy) -> bool {
    let Some(origin) = origin else { return true };
    let Some((scheme, oh_raw, oport)) = origin_parts(origin) else { return false };
    let Some(oh) = canonical_loopback_or_ip(&oh_raw) else { return false };
    let Some((hh_raw, hport_opt)) = host.and_then(host_parts) else { return false };
    let Some(hh) = canonical_loopback_or_ip(&hh_raw) else { return false };
    if oh != hh {
        return false;
    }
    let hport = hport_opt.unwrap_or(policy.ws_port);
    oport == hport || policy.scheme_port_trusted(&scheme, oport)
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
    let origin = headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok());
    let host_hdr = headers.get(axum::http::header::HOST).and_then(|v| v.to_str().ok());
    if !origin_allowed(origin, host_hdr, &state.origin_policy) {
        // 日志只输出是否携带 Origin，不回显外部传入的完整头值。
        tracing::warn!(target: "mt5700d::ws_rpc", "WebSocket 握手被拒绝：跨站 Origin 不被允许");
        return (StatusCode::FORBIDDEN, "forbidden origin\n").into_response();
    }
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
    // `push=0|false|off|no` 初始关闭状态推送（纯 RPC 模式），其余/缺省保持推送。
    let push_initially = !params
        .get("push")
        .map(|v| v.trim().to_ascii_lowercase())
        .is_some_and(|v| matches!(v.as_str(), "0" | "false" | "off" | "no"));
    let guard = ClientGuard(state.clients.clone());
    state.refresh.notify_one();
    let state2 = state.clone();
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            let _guard = guard;
            handle_socket(socket, state2, push_initially).await;
        })
        .into_response()
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// 在行集合中查找首个 `prefix_upper`（大写、含 `:`）所在行，返回前缀后的正文。
/// `str::to_ascii_uppercase` 保持字节长度不变，因此索引可直接切片回原行。
fn find_at_prefix<'a>(text: &'a str, prefix_upper: &str) -> Option<&'a str> {
    for line in text.lines() {
        let upper = line.to_ascii_uppercase();
        if let Some(pos) = upper.find(prefix_upper) {
            return Some(line[pos + prefix_upper.len()..].trim());
        }
    }
    None
}

/// 解析缓存中的 `AT^HCSQ?`（可选 `AT+CSQ?` 补 RSSI）为非敏感信号对象。
fn build_signal_health(s: &StatePayload) -> serde_json::Value {
    let mut mode: Option<String> = None;
    let (mut rssi, mut rsrp, mut rsrq, mut sinr, mut rscp, mut ecio) =
        (None, None, None, None, None, None);
    if let Some(text) = s.values.get("AT^HCSQ?") {
        if let Some(body) = find_at_prefix(text, "^HCSQ:") {
            let parts: Vec<&str> = body.split(',').map(str::trim).collect();
            let raw_mode = parts.first().map(|m| m.trim_matches('"')).unwrap_or("");
            let norm_mode = match raw_mode {
                m if m.starts_with("NR") => "NR",
                m if m.starts_with("LTE") => "LTE",
                m if m.starts_with("WCDMA") => "WCDMA",
                m if m.starts_with("GSM") => "GSM",
                other => other,
            };
            if !norm_mode.is_empty() {
                mode = Some(norm_mode.to_string());
            }
            // 0..=254 有效；255 为模组不可测哨兵，负数/越界一律忽略。
            let pick = |idx: usize| -> Option<f64> {
                parts
                    .get(idx)?
                    .split_whitespace()
                    .next()?
                    .parse::<i64>()
                    .ok()
                    .filter(|v| (0..=254).contains(v))
                    .map(|v| v as f64)
            };
            // 换算公式对齐 htdocs/luci-static/resources/mt5700d/rpc.js parseHCSQ。
            let conv_rsrp = |raw: f64| -> f64 {
                if raw == 0.0 {
                    -140.0
                } else if raw >= 97.0 {
                    -44.0
                } else {
                    -140.0 + raw
                }
            };
            let conv_rsrq = |raw: f64| -> f64 {
                let v = if raw == 0.0 {
                    -19.5
                } else if raw >= 34.0 {
                    -3.0
                } else {
                    -19.5 + raw * 0.5
                };
                (v * 10.0).round() / 10.0
            };
            let conv_sinr = |raw: f64| -> f64 {
                let v = if raw == 0.0 {
                    -20.0
                } else if raw >= 251.0 {
                    30.0
                } else {
                    (-20.0 + raw * 0.2).clamp(-20.0, 30.0)
                };
                (v * 10.0).round() / 10.0
            };
            let conv_rssi = |raw: f64| -> f64 {
                if raw == 0.0 {
                    -120.0
                } else if raw >= 96.0 {
                    -25.0
                } else {
                    -121.0 + raw
                }
            };
            let conv_ecio = |raw: f64| -> f64 {
                let v = if raw == 0.0 {
                    -32.0
                } else if raw >= 65.0 {
                    0.0
                } else {
                    -32.0 + raw * 0.5
                };
                (v * 10.0).round() / 10.0
            };
            match norm_mode {
                "NR" => {
                    rsrp = pick(1).map(conv_rsrp);
                    sinr = pick(2).map(conv_sinr);
                    rsrq = pick(3).map(conv_rsrq);
                }
                "LTE" => {
                    rssi = pick(1).map(conv_rssi);
                    rsrp = pick(2).map(conv_rsrp);
                    sinr = pick(3).map(conv_sinr);
                    rsrq = pick(4).map(conv_rsrq);
                }
                "WCDMA" => {
                    rssi = pick(1).map(conv_rssi);
                    rscp = pick(2).map(conv_rssi);
                    ecio = pick(3).map(conv_ecio);
                }
                "GSM" => {
                    rssi = pick(1).map(conv_rssi);
                }
                _ => {}
            }
        }
    }
    if rssi.is_none() {
        if let Some(text) = s.values.get("AT+CSQ?") {
            if let Some(body) = find_at_prefix(text, "+CSQ:") {
                if let Some(n) = body
                    .split(',')
                    .next()
                    .and_then(|t| t.trim().parse::<i64>().ok())
                    .filter(|v| (0..=31).contains(v))
                {
                    rssi = Some(-113.0 + 2.0 * n as f64);
                }
            }
        }
    }
    serde_json::json!({
        "mode": mode,
        "rssi": rssi,
        "rsrp": rsrp,
        "rsrq": rsrq,
        "sinr": sinr,
        "rscp": rscp,
        "ecio": ecio,
    })
}

fn hfreq_sysmode_label(code: &str) -> String {
    match code.trim().trim_matches('"') {
        "1" => "GSM".to_string(),
        "3" => "WCDMA".to_string(),
        "6" => "LTE".to_string(),
        "7" => "NR".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => String::new(),
    }
}

fn band_label_for(rat: &str, band: Option<u32>) -> Option<String> {
    band.map(|b| match rat {
        "NR" => format!("n{b}"),
        "LTE" => format!("B{b}"),
        _ => b.to_string(),
    })
}

/// 解析缓存中的 `AT^HFREQINFO?`（含 CA 多载波）为频段/下行频率/带宽摘要。
fn build_network_health(s: &StatePayload, signal_mode: Option<&str>) -> serde_json::Value {
    struct Carrier {
        band: Option<u32>,
        label: Option<String>,
        dl_freq_mhz: Option<f64>,
        dl_bw_mhz: Option<f64>,
    }
    let mut rat: Option<String> = None;
    let mut carriers: Vec<Carrier> = Vec::new();
    if let Some(text) = s.values.get("AT^HFREQINFO?") {
        for line in text.lines() {
            let upper = line.to_ascii_uppercase();
            let Some(pos) = upper.find("^HFREQINFO:") else {
                continue;
            };
            let body = line[pos + "^HFREQINFO:".len()..].trim();
            let parts: Vec<&str> = body.split(',').map(str::trim).collect();
            // 共享头 `<n>,<sysmode>` 之后每 7 字段一组载波。
            if parts.len() < 9 || !(parts.len() - 2).is_multiple_of(7) {
                continue;
            }
            let line_rat = hfreq_sysmode_label(parts[1]);
            if rat.as_deref().unwrap_or("").is_empty() && !line_rat.is_empty() {
                rat = Some(line_rat.clone());
            }
            for off in (2..parts.len()).step_by(7) {
                let band = parts[off].parse::<u32>().ok().filter(|b| *b > 0);
                let dl_freq_khz = parts[off + 2]
                    .split_whitespace()
                    .next()
                    .and_then(|t| t.parse::<f64>().ok())
                    .filter(|v| *v > 0.0);
                let Some(freq_khz) = dl_freq_khz else {
                    continue;
                };
                let dl_bw_khz = parts[off + 3]
                    .split_whitespace()
                    .next()
                    .and_then(|t| t.parse::<f64>().ok())
                    .filter(|v| *v > 0.0);
                carriers.push(Carrier {
                    band,
                    label: band_label_for(&line_rat, band),
                    dl_freq_mhz: Some(round3(freq_khz / 1000.0)),
                    dl_bw_mhz: dl_bw_khz.map(|bw| round3(bw / 1000.0)),
                });
            }
        }
    }
    let rat = rat.or_else(|| {
        signal_mode
            .filter(|m| !m.is_empty() && *m != "NOSERVICE")
            .map(str::to_string)
    });
    let carriers_json: Vec<serde_json::Value> = carriers
        .iter()
        .map(|c| {
            serde_json::json!({
                "band": c.band,
                "band_label": c.label,
                "dl_freq_mhz": c.dl_freq_mhz,
                "dl_bw_mhz": c.dl_bw_mhz,
            })
        })
        .collect();
    let first = carriers.first();
    serde_json::json!({
        "rat": rat,
        "band": first.and_then(|c| c.band),
        "band_label": first.and_then(|c| c.label.clone()),
        "dl_freq_mhz": first.and_then(|c| c.dl_freq_mhz),
        "dl_bw_mhz": first.and_then(|c| c.dl_bw_mhz),
        "carriers": carriers_json,
    })
}

/// 解析 `AT^SIMSQ?`（标签映射与前端 parse.js SIM_STATUS 一致，绝不读号码/卡号）。
fn build_sim_health(s: &StatePayload) -> serde_json::Value {
    let status = s
        .values
        .get("AT^SIMSQ?")
        .and_then(|text| find_at_prefix(text, "^SIMSQ:"))
        .and_then(|body| {
            body.split(',')
                .nth(1)
                .and_then(|t| t.split_whitespace().next())
                .and_then(|t| t.parse::<u32>().ok())
        });
    let label = status.map(|st| match st {
        0 => "卡不在位".to_string(),
        1 => "卡已插入".to_string(),
        2 => "卡被 PIN/PUK 锁定".to_string(),
        3 => "SIMLOCK 锁定".to_string(),
        10 => "卡文件初始化中".to_string(),
        11 => "卡初始化完成，可接入网络".to_string(),
        12 => "卡就绪，短信与电话本可用".to_string(),
        98 => "卡已失效（PUK 锁死或物理损坏）".to_string(),
        99 => "卡已移除".to_string(),
        100 => "卡初始化失败".to_string(),
        other => format!("状态 {other}"),
    });
    serde_json::json!({
        "status": status,
        "label": label,
        "present": status.is_some_and(|st| st != 0 && st != 99),
        "ready": matches!(status, Some(11 | 12)),
    })
}

/// 解析网络注册状态（优先 `C5GREG` 已有缓存，回退 `CEREG` / `CREG` 缓存）。
fn build_registration_health(s: &StatePayload) -> serde_json::Value {
    let stat = [
        ("AT+C5GREG?", "+C5GREG:"),
        ("AT+CEREG?", "+CEREG:"),
        ("AT+CREG?", "+CREG:"),
    ]
    .into_iter()
    .filter_map(|(key, prefix)| s.values.get(key).and_then(|t| find_at_prefix(t, prefix)))
    .find_map(|body| {
        body.split(',')
            .nth(1)
            .and_then(|t| t.split_whitespace().next())
            .and_then(|t| t.parse::<u32>().ok())
    });
    let label = stat.map(|st| match st {
        0 => "未注册，正在搜索",
        1 => "已注册（本地网络）",
        2 => "未注册，正在搜索（但允许紧急呼叫）",
        3 => "注册被拒绝",
        4 => "未知",
        5 => "已注册（漫游）",
        _ => "等待状态中",
    });
    serde_json::json!({
        "stat": stat,
        "registered": matches!(stat, Some(1 | 5)),
        "roaming": stat == Some(5),
        "label": label,
    })
}

/// 从内存状态快照构造只读、非敏感模组摘要；所有字段恒在，无数据为 `null`。
/// 刻意不读 `AT+CNUM`（号码）、IMEI/IMSI/ICCID、IP、短信内容与原始小区标识。
fn build_modem_health(s: &StatePayload) -> serde_json::Value {
    let signal = build_signal_health(s);
    let network = build_network_health(s, signal.get("mode").and_then(|v| v.as_str()));
    let temperature_c = s
        .values
        .get("AT^CHIPTEMP?")
        .and_then(|text| crate::temp_ring::parse_chip_temp_max(text));
    serde_json::json!({
        "connected": s.connected,
        "signal": signal,
        "network": network,
        "temperature_c": temperature_c,
        "sim": build_sim_health(s),
        "registration": build_registration_health(s),
    })
}

async fn health_handler(State(state): State<AppState>) -> Response {
    // 节流激活只读缓存键（纯内存标记，绝不在当前任务下发 AT），避免无 WS 订阅时摘要一直为 null。
    let need_warm = match state.last_health_warm.lock() {
        Ok(mut guard) => {
            let due = guard.as_ref().is_none_or(|t| t.elapsed() >= HEALTH_WARM_THROTTLE);
            if due {
                *guard = Some(Instant::now());
            }
            due
        }
        Err(_) => false,
    };
    if need_warm {
        state.handler.warm_health_cache().await;
    }

    let (rev, snapshot) = state.sync.snapshot_with_rev().await;
    let body = serde_json::json!({
        "ok": true,
        "service": "mt5700d.ws-rpc",
        "protocol": PROTOCOL_VERSION,
        "rev": rev,
        "clients": state.clients.load(Ordering::Relaxed),
        "modem": build_modem_health(&snapshot),
    })
    .to_string();
    (
        StatusCode::OK,
        [("content-type", "application/json; charset=utf-8")],
        body,
    )
        .into_response()
}

async fn handle_socket(socket: WebSocket, state: AppState, push_initially: bool) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel::<Outbound>(OUTBOUND_QUEUE_CAPACITY);

    // 写出任务独占 sink：带超时，慢客户端超时即断连，避免阻塞读侧。
    let writer = tokio::spawn(async move {
        while let Some(item) = rx.recv().await {
            let msg = match item {
                Outbound::Binary(bytes) => Message::Binary(bytes),
                Outbound::Ping(bytes) => Message::Ping(bytes),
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
    let push_enabled = Arc::new(AtomicBool::new(push_initially));
    let mut initial_rev = state.sync.current_rev().await;
    let mut gate = DeltaGate::new(initial_rev);
    let mut ctx = state.shutdown.clone();
    let semaphore = Arc::new(Semaphore::new(MAX_INFLIGHT_PER_CLIENT));
    let mut req_tasks: JoinSet<()> = JoinSet::new();
    let mut resync_tick = tokio::time::interval(Duration::from_millis(50));
    resync_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    resync_tick.tick().await;

    let mut heartbeat_tick = tokio::time::interval(state.socket_options.heartbeat_interval);
    heartbeat_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    heartbeat_tick.tick().await;
    let mut last_activity = Instant::now();

    if push_initially {
        let initial = state.sync.snapshot_frame(true).await;
        initial_rev = Frame::peek_rev(&initial).unwrap_or(initial_rev);
        if send_binary(&tx, initial).await {
            gate.mark_resynced(initial_rev);
        }
    }

    loop {
        tokio::select! {
            _ = ctx.changed() => break,
            Some(_) = req_tasks.join_next(), if !req_tasks.is_empty() => {}
            frame = brx.recv() => {
                if !push_enabled.load(Ordering::Relaxed) {
                    continue;
                }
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
            _ = resync_tick.tick(), if gate.resync_pending() && push_enabled.load(Ordering::Relaxed) => {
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
            _ = heartbeat_tick.tick() => {
                // 超过阈值未收到任何客户端帧（含自动 Pong）：判定为半开/静默连接并回收名额。
                if last_activity.elapsed() > state.socket_options.heartbeat_timeout {
                    tracing::debug!(target: "mt5700d::ws_rpc", idle_ms = last_activity.elapsed().as_millis() as u64, "WebSocket 心跳超时，回收静默连接");
                    break;
                }
                match tx.try_send(Outbound::Ping(Bytes::from_static(b"mt5700d"))) {
                    Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                    Err(mpsc::error::TrySendError::Closed(_)) => break,
                }
            }
            msg = stream.next() => {
                last_activity = Instant::now();
                match msg {
                    Some(Ok(Message::Binary(data))) => {
                        handle_client_binary(&state, &tx, &semaphore, &mut req_tasks, &mut gate, &push_enabled, data).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        // 调试用文本帧：直接当作 JSON 请求载荷解析，响应仍走二进制 RESPONSE。
                        let payload = Bytes::copy_from_slice(text.as_str().as_bytes());
                        handle_client_request_payload(&state, &tx, &semaphore, &mut req_tasks, &mut gate, &push_enabled, payload).await;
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
    gate: &mut DeltaGate,
    push_enabled: &Arc<AtomicBool>,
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
            handle_client_request_payload(state, tx, semaphore, tasks, gate, push_enabled, frame.payload).await;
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
    gate: &mut DeltaGate,
    push_enabled: &Arc<AtomicBool>,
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
        if send_binary(tx, snap).await {
            gate.mark_resynced(rev);
        }
        let frame = encode_response(
            rev,
            &req.id,
            Ok(serde_json::json!({ "resync": true, "rev": rev })),
        );
        let _ = send_binary(tx, frame).await;
        return;
    }

    // 连接级订阅开关：同步在连接读循环处理，不占 RPC 并发信号量，不受 RPC 超时影响。
    if req.method == "subscribe" || req.method == "unsubscribe" {
        let enable = req.method == "subscribe";
        push_enabled.store(enable, Ordering::Relaxed);
        let rev = if enable {
            let snap = state.sync.snapshot_frame(true).await;
            let rev = Frame::peek_rev(&snap).unwrap_or(0);
            if send_binary(tx, snap).await {
                gate.mark_resynced(rev);
            }
            rev
        } else {
            state.sync.current_rev().await
        };
        let frame = encode_response(
            rev,
            &req.id,
            Ok(serde_json::json!({ "subscribed": enable, "rev": rev })),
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
        Self::start_with_options(handler, cfg, shutdown, SocketOptions::default()).await
    }

    async fn start_with_options(
        handler: Arc<dyn WsRpcHandler>,
        cfg: WebSocketConfig,
        shutdown: watch::Receiver<bool>,
        socket_options: SocketOptions,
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

        let bound_port = local_addr.port();
        let origin_policy = tokio::task::spawn_blocking(move || load_origin_policy(bound_port))
            .await
            .unwrap_or_else(|_| OriginPolicy::new(bound_port));
        let app_state = AppState {
            handler: handler.clone(),
            sync: sync.clone(),
            auth_key: Arc::from(cfg.auth_key.as_str()),
            clients: clients.clone(),
            refresh: refresh.clone(),
            shutdown: shutdown.clone(),
            last_health_warm: Arc::new(std::sync::Mutex::new(None)),
            socket_options,
            origin_policy,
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
    fn origin_guard_blocks_cswsh_and_dns_rebinding_but_allows_local_panels() {
        let policy = OriginPolicy::new(6767);
        // 非浏览器客户端（无 Origin）保持兼容
        assert!(origin_allowed(None, Some("127.0.0.1:6767"), &policy));
        // 同源（Origin 端口与 Host 端口或 WS 监听端口一致）放行，含 https 反代同端口
        assert!(origin_allowed(Some("http://192.168.1.1:6767"), Some("192.168.1.1:6767"), &policy));
        assert!(origin_allowed(Some("https://192.168.1.1"), Some("192.168.1.1:443"), &policy));
        // LuCI uhttpd 默认入口跨端口放行（http:80、https:443 → ws:6767），含回环别名等价
        assert!(origin_allowed(Some("http://192.168.1.1"), Some("192.168.1.1:6767"), &policy));
        assert!(origin_allowed(Some("http://192.168.1.1:80"), Some("192.168.1.1:6767"), &policy));
        assert!(origin_allowed(Some("https://192.168.1.1"), Some("192.168.1.1:6767"), &policy));
        assert!(origin_allowed(Some("http://localhost"), Some("127.0.0.1:6767"), &policy));
        assert!(origin_allowed(Some("http://[::1]:80"), Some("[::1]:6767"), &policy));
        assert!(origin_allowed(Some("http://[::1]"), Some("localhost:6767"), &policy));
        // 自定义 uhttpd 监听端口进入白名单，但 scheme 与端口列表严格配对
        let custom = OriginPolicy::from_lists(6767, vec![8080], vec![8443]);
        assert!(origin_allowed(Some("http://192.168.1.1:8080"), Some("192.168.1.1:6767"), &custom));
        assert!(origin_allowed(Some("https://192.168.1.1:8443"), Some("192.168.1.1:6767"), &custom));
        assert!(!origin_allowed(Some("https://192.168.1.1:8080"), Some("192.168.1.1:6767"), &custom), "https 不得套用 http 端口");

        // Codex P2：同 IP 非同源端口且非 LuCI 端口的来源（如本机 :3000 开发服务、同 IP :9999）拒绝
        assert!(!origin_allowed(Some("http://localhost:3000"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://127.0.0.1:8080"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://192.168.1.1:8080"), Some("192.168.1.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://192.168.1.1:9999"), Some("192.168.1.1:6767"), &policy));
        // scheme 与端口不配对（https://ip:80）拒绝
        assert!(!origin_allowed(Some("https://192.168.1.1:80"), Some("192.168.1.1:6767"), &policy));

        // 跨站网页、Origin: null、DNS 重绑定域名一律拒绝
        assert!(!origin_allowed(Some("https://evil.example"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("https://evil.example"), Some("192.168.1.1:6767"), &policy));
        assert!(!origin_allowed(Some("null"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("Origin: null"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("file://"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("ftp://127.0.0.1"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://evil.example:6767"), Some("evil.example:6767"), &policy));
        assert!(!origin_allowed(Some("http://192.168.1.2"), Some("192.168.1.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://127.0.0.1:bad"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://127.0.0.1:0"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://user@127.0.0.1"), Some("127.0.0.1:6767"), &policy));
        assert!(!origin_allowed(Some("http://127.0.0.1"), None, &policy));
        // Host 省略端口时按 WS 监听端口判同源：6767 同源与 80 LuCI 放行，其它端口拒绝
        assert!(origin_allowed(Some("http://127.0.0.1:6767"), Some("127.0.0.1"), &policy));
        assert!(origin_allowed(Some("http://127.0.0.1"), Some("127.0.0.1"), &policy));
        assert!(!origin_allowed(Some("http://127.0.0.1:8080"), Some("127.0.0.1"), &policy));
    }

    #[test]
    fn parse_uhttpd_listen_ports_extracts_valid_ports() {
        let vals = ["0.0.0.0:80", "0.0.0.0:8080", "[::]:8443", "9000", "bad", "0.0.0.0:0", "0.0.0.0:99999", "80"];
        assert_eq!(parse_listen_ports(vals), vec![80, 8080, 8443, 9000]);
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
        for cmd in HEALTH_WARM_COMMANDS {
            assert!(
                rules.iter().any(|r| r.key() == *cmd),
                "健康摘要预热指令 {cmd} 不在 StateCache 白名单中"
            );
        }
        for forbidden in ["AT+CNUM?", "AT+CGPADDR", "AT+CGSN", "AT+CIMI"] {
            assert!(!HEALTH_WARM_COMMANDS.contains(&forbidden), "健康摘要不得预热敏感项 {forbidden}");
        }
    }

    #[test]
    fn health_modem_summary_parses_fields_and_redacts_sensitive() {
        let mut s = StatePayload {
            connected: true,
            event_seq: 1,
            values: BTreeMap::from([
                ("AT^HCSQ?".to_string(), "^HCSQ: \"NR\",89,20,20\r\nOK".to_string()),
                (
                    "AT^HFREQINFO?".to_string(),
                    "^HFREQINFO: 2,7,78,643333,3540000,100000,651666,3576000,100000,3,221000,1840000,20000,193000,1925000,20000"
                        .to_string(),
                ),
                ("AT^SIMSQ?".to_string(), "^SIMSQ: 1,12\r\nOK".to_string()),
                (
                    "AT^CHIPTEMP?".to_string(),
                    "^CHIPTEMP: 350,412,65535,399,380,410,390,400,370,360,355,365\r\nOK".to_string(),
                ),
                ("AT+C5GREG?".to_string(), "+C5GREG: 1,5\r\nOK".to_string()),
                ("AT+CNUM?".to_string(), "+CNUM: \"\",\"+8613800138000\",145\r\nOK".to_string()),
                ("AT+CGPADDR".to_string(), "+CGPADDR: 1,\"10.23.45.67\"".to_string()),
            ]),
            usage: None,
            updated_at_ms: 100,
        };
        let m = build_modem_health(&s);
        assert_eq!(m["connected"], serde_json::json!(true));
        assert_eq!(m["signal"]["mode"], serde_json::json!("NR"));
        assert_eq!(m["signal"]["rsrp"], serde_json::json!(-51.0));
        assert_eq!(m["signal"]["sinr"], serde_json::json!(-16.0));
        assert_eq!(m["signal"]["rsrq"], serde_json::json!(-9.5));
        assert!(m["signal"]["rssi"].is_null());
        assert_eq!(m["network"]["rat"], serde_json::json!("NR"));
        assert_eq!(m["network"]["band"], serde_json::json!(78));
        assert_eq!(m["network"]["band_label"], serde_json::json!("n78"));
        assert_eq!(m["network"]["dl_freq_mhz"], serde_json::json!(3540.0));
        assert_eq!(m["network"]["dl_bw_mhz"], serde_json::json!(100.0));
        assert_eq!(m["network"]["carriers"].as_array().unwrap().len(), 2);
        assert_eq!(m["temperature_c"], serde_json::json!(41.2));
        assert_eq!(m["sim"]["status"], serde_json::json!(12));
        assert_eq!(m["sim"]["present"], serde_json::json!(true));
        assert_eq!(m["sim"]["ready"], serde_json::json!(true));
        assert_eq!(m["registration"]["stat"], serde_json::json!(5));
        assert_eq!(m["registration"]["roaming"], serde_json::json!(true));
        assert_eq!(m["registration"]["label"], serde_json::json!("已注册（漫游）"));

        // 脱敏红线：不含号码、IP 或原始 values 大表
        let serialized = serde_json::to_string(&m).unwrap();
        assert!(!serialized.contains("13800138000"), "摘要泄漏了手机号: {serialized}");
        assert!(!serialized.contains("10.23.45.67"), "摘要泄漏了 IP: {serialized}");
        assert!(m.get("values").is_none());

        // LTE 信号 + 频段 + SIM 未就绪 + 哨兵 255 / 无效温度
        s.values.insert("AT^HCSQ?".to_string(), "^HCSQ: \"LTE\",60,72,30,22".to_string());
        s.values.insert(
            "AT^HFREQINFO?".to_string(),
            "^HFREQINFO: 1,6,3,1300,1825000,20000,1300,1925000,20000".to_string(),
        );
        s.values.insert("AT^SIMSQ?".to_string(), "^SIMSQ: 0,2".to_string());
        s.values.insert("AT^CHIPTEMP?".to_string(), "^CHIPTEMP: 65535,65535".to_string());
        let m = build_modem_health(&s);
        assert_eq!(m["signal"]["rssi"], serde_json::json!(-61.0));
        assert_eq!(m["signal"]["rsrp"], serde_json::json!(-68.0));
        assert_eq!(m["signal"]["sinr"], serde_json::json!(-14.0));
        assert_eq!(m["signal"]["rsrq"], serde_json::json!(-8.5));
        assert_eq!(m["network"]["band_label"], serde_json::json!("B3"));
        assert_eq!(m["network"]["dl_freq_mhz"], serde_json::json!(1825.0));
        assert!(m["temperature_c"].is_null());
        assert_eq!(m["sim"]["status"], serde_json::json!(2));
        assert_eq!(m["sim"]["label"], serde_json::json!("卡被 PIN/PUK 锁定"));
        assert_eq!(m["sim"]["present"], serde_json::json!(true));
        assert_eq!(m["sim"]["ready"], serde_json::json!(false));

        // 255 不可测哨兵全为 null；WCDMA / CSQ 兜底 / 未注册 0 频率
        s.values.insert("AT^HCSQ?".to_string(), "^HCSQ: \"NR\",255,255,255".to_string());
        s.values.insert("AT+CSQ?".to_string(), "+CSQ: 12,99".to_string());
        s.values.insert(
            "AT^HFREQINFO?".to_string(),
            "^HFREQINFO: 1,6,3,1300,0,20000,1300,1900,20000".to_string(),
        );
        let m = build_modem_health(&s);
        assert!(m["signal"]["rsrp"].is_null());
        assert_eq!(m["signal"]["rssi"], serde_json::json!(-89.0));
        assert!(m["network"]["band"].is_null());
        assert_eq!(m["network"]["carriers"], serde_json::json!([]));

        s.values.remove("AT+CSQ?");
        s.values.remove("AT^HCSQ?");
        s.values.insert("AT+CEREG?".to_string(), "+CEREG: 1,1\r\nOK".to_string());
        s.values.remove("AT+C5GREG?");
        let m = build_modem_health(&s);
        assert_eq!(m["registration"]["registered"], serde_json::json!(true));
        assert_eq!(m["registration"]["roaming"], serde_json::json!(false));

        // 空快照：全部字段恒在且可空子字段为 null，不 panic
        let empty = build_modem_health(&StatePayload::default());
        assert_eq!(empty["connected"], serde_json::json!(false));
        assert!(empty["signal"]["mode"].is_null());
        assert!(empty["temperature_c"].is_null());
        assert!(empty["sim"]["status"].is_null());
        assert_eq!(empty["sim"]["ready"], serde_json::json!(false));
        assert!(empty["registration"]["stat"].is_null());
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
        warm_calls: AtomicUsize,
    }

    impl MockHandler {
        fn new() -> Arc<Self> {
            Arc::new(MockHandler {
                state: std::sync::Mutex::new(StatePayload::default()),
                warm_calls: AtomicUsize::new(0),
            })
        }

        fn set_connected(&self, connected: bool) {
            self.state.lock().unwrap().connected = connected;
        }

        fn warm_call_count(&self) -> usize {
            self.warm_calls.load(Ordering::Relaxed)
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

        async fn warm_health_cache(&self) {
            self.warm_calls.fetch_add(1, Ordering::Relaxed);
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
    async fn ws_server_rejects_cross_site_origin_and_allows_loopback_origin() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mock = MockHandler::new();
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        // 即便 websocket_auth_key 为空（匿名模式），CSWSH 也应被 Origin 拦截
        let server = WsRpcServer::start(mock, test_cfg(0, ""), shutdown_rx)
            .await
            .expect("服务应绑定成功");
        let addr = server.local_addr();

        let mut evil = format!("ws://{addr}{WS_PATH}").into_client_request().unwrap();
        evil.headers_mut().insert("Origin", "https://evil.example".parse().unwrap());
        match tokio_tungstenite::connect_async(evil).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => {
                assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            }
            Err(e) => panic!("跨站 Origin 预期 HTTP 403，实际错误: {e:?}"),
            Ok(_) => panic!("跨站 Origin 不应握手成功"),
        }

        let mut rebinding = format!("ws://{addr}{WS_PATH}").into_client_request().unwrap();
        rebinding.headers_mut().insert("Origin", format!("http://evil.example:{}", addr.port()).parse().unwrap());
        rebinding.headers_mut().insert("Host", format!("evil.example:{}", addr.port()).parse().unwrap());
        match tokio_tungstenite::connect_async(rebinding).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => {
                assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            }
            Err(e) => panic!("重绑定预期 HTTP 403，实际错误: {e:?}"),
            Ok(_) => panic!("DNS 重绑定域名不应握手成功"),
        }

        // 同 IP 非 LuCI 端口来源（如本机 :8080 其它 Web 服务）也必须 403
        let mut wrong_port = format!("ws://{addr}{WS_PATH}").into_client_request().unwrap();
        wrong_port.headers_mut().insert("Origin", "http://127.0.0.1:8080".parse().unwrap());
        match tokio_tungstenite::connect_async(wrong_port).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => {
                assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            }
            Err(e) => panic!("非可信端口 Origin 预期 HTTP 403，实际错误: {e:?}"),
            Ok(_) => panic!("非可信端口 Origin 不应握手成功"),
        }

        // LuCI 默认 http:80 跨端口来源正常放行（保留 LuCI-to-WS 端口差异）
        let mut good = format!("ws://{addr}{WS_PATH}").into_client_request().unwrap();
        good.headers_mut().insert("Origin", "http://localhost".parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(good)
            .await
            .expect("LuCI 默认 80 端口 Origin 应放行");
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

    async fn http_get_health(addr: SocketAddr) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("连接健康检查端口失败");
        let req = format!("GET {HEALTH_PATH} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.expect("读取健康检查响应失败");
        let text = String::from_utf8(buf).expect("响应应为 UTF-8");
        let (head, body) = text.split_once("\r\n\r\n").expect("HTTP 响应缺少头体分隔");
        let status: u16 = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let ct = head
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-type:"))
            .map(|l| l.to_ascii_lowercase())
            .unwrap_or_default();
        let json: serde_json::Value = serde_json::from_str(body).expect("健康检查正文应为 JSON");
        (status, ct, json)
    }

    #[tokio::test]
    async fn healthz_http_reports_modem_summary_and_throttles_warm() {
        let mock = MockHandler::new();
        {
            let mut st = mock.state.lock().unwrap();
            st.connected = true;
            st.values.insert("AT^HCSQ?".to_string(), "^HCSQ: \"LTE\",60,72,30,22".to_string());
            st.values.insert("AT^SIMSQ?".to_string(), "^SIMSQ: 1,12".to_string());
        }
        let (_tx, rx) = watch::channel(false);
        // 配置了 WS 认证令牌时，/healthz 仍按既有契约免鉴权访问。
        let server = WsRpcServer::start(mock.clone(), test_cfg(0, "s3cret"), rx)
            .await
            .expect("服务应启动成功");
        let addr = server.local_addr();

        let (status, ct, body) = http_get_health(addr).await;
        assert_eq!(status, 200);
        assert!(ct.contains("application/json"), "content-type 异常: {ct}");
        assert_eq!(body["ok"], serde_json::json!(true));
        assert_eq!(body["service"], serde_json::json!("mt5700d.ws-rpc"));
        assert_eq!(body["protocol"], serde_json::json!(1));
        assert!(body["rev"].is_u64());
        assert_eq!(body["clients"], serde_json::json!(0));
        assert_eq!(body["modem"]["connected"], serde_json::json!(true));
        assert_eq!(body["modem"]["signal"]["rsrp"], serde_json::json!(-68.0));
        assert_eq!(body["modem"]["sim"]["ready"], serde_json::json!(true));
        assert_eq!(mock.warm_call_count(), 1, "首次探测应触发一次缓存预热");

        // 10s 节流窗口内重复请求不重复标记缓存活跃
        let _ = http_get_health(addr).await;
        assert_eq!(mock.warm_call_count(), 1, "节流窗口内不应重复预热");

        // 建立 WS 连接后 clients 计数随之变化
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}?token=s3cret"))
            .await
            .unwrap();
        ws.next().await;
        let (_s, _c, body2) = http_get_health(addr).await;
        assert_eq!(body2["clients"], serde_json::json!(1));
        ws.close(None).await.unwrap();

        server.shutdown().await;
    }

    fn request_bytes(id: &str, method: &str, params: serde_json::Value) -> Bytes {
        Frame {
            msg_type: MSG_REQUEST,
            flags: FLAG_JSON,
            rev: 0,
            payload: serialize_json(&serde_json::json!({ "id": id, "method": method, "params": params })),
        }
        .to_bytes()
    }

    #[tokio::test]
    async fn ws_push0_subscribe_unsubscribe_roundtrip() {
        let mock = MockHandler::new();
        let (_tx, rx) = watch::channel(false);
        let server = WsRpcServer::start(mock.clone(), test_cfg(0, ""), rx)
            .await
            .expect("服务应启动成功");
        let addr = server.local_addr();

        // 纯 RPC 模式：首帧即 RPC 响应而非 SNAPSHOT
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}?push=0"))
            .await
            .unwrap();
        ws.send(TungMessage::Binary(request_bytes("p1", "ping", serde_json::json!({}))))
            .await
            .unwrap();
        let first = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(first.msg_type, MSG_RESPONSE, "push=0 首帧不应是状态推送");
        let body: serde_json::Value = serde_json::from_slice(&first.payload).unwrap();
        assert_eq!(body["id"], "p1");
        assert_eq!(body["result"]["pong"], serde_json::json!(true));

        // push=0 下状态变化不推送 Delta
        mock.set_connected(true);
        let no_push = tokio::time::timeout(Duration::from_millis(1300), ws.next()).await;
        assert!(no_push.is_err(), "push=0 模式下不应收到状态广播: {no_push:?}");

        // subscribe：先补发带 RESYNC 标记的 Snapshot，再回 subscribed=true 应答
        ws.send(TungMessage::Binary(request_bytes("s1", "subscribe", serde_json::json!({}))))
            .await
            .unwrap();
        let snap = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(snap.msg_type, MSG_SNAPSHOT);
        assert_eq!(snap.flags & FLAG_RESYNC, FLAG_RESYNC);
        let sub_resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        let sub_body: serde_json::Value = serde_json::from_slice(&sub_resp.payload).unwrap();
        assert_eq!(sub_body["id"], "s1");
        assert_eq!(sub_body["result"]["subscribed"], serde_json::json!(true));

        // 恢复推送后能收到新 Delta
        mock.set_connected(false);
        let delta = read_frame_of_type(&mut ws, MSG_DELTA).await;
        let dp: DeltaPayload = serde_json::from_slice(&delta.payload).unwrap();
        assert_eq!(dp.connected, Some(false));

        // unsubscribe：回执后不再收到 Delta
        ws.send(TungMessage::Binary(request_bytes("u1", "unsubscribe", serde_json::json!({}))))
            .await
            .unwrap();
        let un_resp = Frame::decode(read_binary(&mut ws).await).unwrap();
        let un_body: serde_json::Value = serde_json::from_slice(&un_resp.payload).unwrap();
        assert_eq!(un_body["id"], "u1");
        assert_eq!(un_body["result"]["subscribed"], serde_json::json!(false));
        mock.set_connected(true);
        let after_unsub = tokio::time::timeout(Duration::from_millis(1300), ws.next()).await;
        assert!(after_unsub.is_err(), "unsubscribe 后不应再收到状态广播: {after_unsub:?}");

        // resync 同步门控 rev：不再重复触发重同步快照
        ws.send(TungMessage::Binary(request_bytes("r1", "resync", serde_json::json!({}))))
            .await
            .unwrap();
        let rs = Frame::decode(read_binary(&mut ws).await).unwrap();
        assert_eq!(rs.msg_type, MSG_SNAPSHOT);
        let _ = read_binary(&mut ws).await;

        ws.close(None).await.ok();
        server.shutdown().await;
    }

    #[tokio::test]
    async fn ws_heartbeat_reclaims_silent_connection_and_keeps_live_client() {
        let mock = MockHandler::new();
        let (_tx, rx) = watch::channel(false);
        let options = SocketOptions {
            heartbeat_interval: Duration::from_millis(30),
            heartbeat_timeout: Duration::from_millis(100),
        };
        let server = WsRpcServer::start_with_options(mock, test_cfg(0, ""), rx, options)
            .await
            .expect("服务应启动成功");
        let addr = server.local_addr();

        // 活跃客户端：持续读取并自动回 Pong，跨越多个超时周期后仍存活
        let (mut live, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}?push=0"))
            .await
            .unwrap();
        let mut pings_seen = 0usize;
        let deadline = Instant::now() + Duration::from_millis(320);
        while Instant::now() < deadline {
            let msg = tokio::time::timeout(Duration::from_millis(300), live.next())
                .await
                .expect("活跃客户端读取超时")
                .expect("活跃客户端流提前结束")
                .expect("活跃客户端读取报错");
            if matches!(msg, TungMessage::Ping(_)) {
                pings_seen += 1;
            }
            assert!(!matches!(msg, TungMessage::Close(_)), "活跃客户端被意外关闭");
        }
        assert!(pings_seen >= 3, "应持续收到服务端协议 Ping，实际 {pings_seen}");

        // 静默客户端：建立后完全不读取（不触发自动 Pong 回写），超过阈值后被服务端回收
        let (mut silent, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{WS_PATH}?push=0"))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(320)).await;
        let drained = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match silent.next().await {
                    Some(Ok(TungMessage::Close(_))) | None | Some(Err(_)) => break true,
                    Some(Ok(_)) => continue,
                }
            }
        })
        .await
        .expect("静默客户端应被服务端主动断开");
        assert!(drained);

        drop(silent);
        drop(live);
        server.shutdown().await;
    }
}
