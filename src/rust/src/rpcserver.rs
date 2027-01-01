// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! LuCI RPC 核心：核心业务逻辑（伪命令/扫频/命令分发/事件总线）均在此实现。
//!
//! 生产传输：后端在 ubus 上注册对象 `mt5700d`（见 [`crate::ubus_rpc`]），
//! rpcd ucode 插件 `mt5700.uc` 在进程内直调，不再监听 TCP 端口。
//! 本文件同时保留一套**仅由显式测试环境变量启用的回环 newline-JSON 传输**
//! （[`RpcServer::serve_test_loopback`]），供 mock-modem e2e 在无 ubusd 的宿主上
//! 验证 RPC 业务链路；生产路径不会启用它。
//!
//! 测试协议（每行一个 JSON 对象）：
//!   请求: {"id":1,"method":"at","params":{"cmd":"AT+CSQ","auth_key":"..."}}
//!   应答: {"id":1,"result":{"success":true,"data":"..."}}
//!   错误: {"id":1,"error":{"code":-1,"message":"..."}}
//!
//! `auth_key` 仅用于 ubus / 回环测试传输的 `ubus_auth_key` 校验；外部 WebSocket
//! 通道在握手阶段使用独立的 `websocket_auth_key`，分发时不经过这里的认证。
//!
//! 另支持方法：logs / task_status / task_cancel / task_list。
//! 事件不主动推送：前端通过 events(since) 拉取增量（LuCI RPC 为请求-响应模型）。

use crate::{log_debug, log_error, log_info, log_warn};
use crate::async_runtime::{TaskInfo, TaskManager};
use crate::atclient::AtClient;
use crate::schedconfig::{SCHED_QUERY_COMMAND, SCHED_RESPONSE_PREFIX, SCHED_SET_PREFIX, SchedConfigDto, dto_to_schedule, schedule_to_dto, write_schedule_uci};
use crate::schedule::Scheduler;
use crate::state::StateCache;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::io::AsyncRead;
use tokio::net::TcpStream;
use tokio::sync::Mutex as AsyncMutex;

/// 两次读取之间的空闲上限（不是单条请求的执行上限）。
///
/// 这个超时包住的是「读下一行请求」，而请求的**处理**发生在这之后，所以它本身
/// 不限制任何命令的执行时长。原先取 30s 太小：`purge` 要逐区
/// `AT+CPMS` → 等 500ms → `AT+CMGD=1,4`（每区最多 25s），`power` 要跑完整段
/// 射频重启，这些动作最坏都在 60s 以上；而 ucode 侧给它们的是 70s 硬超时。
/// 连接先断、ucode 等不到应答，用户看到的是「Rust 后端应答超时」，偏偏那次操作
/// 其实已经成功了 —— 同一台设备上「点清空，报超时，刷新发现已清空」就是这个。
/// 取 120s：大于所有 ucode 侧动作超时（最大 70s），保证先拿到后端的明确结论，
/// 又给「空闲半开连接」留了一个合理的回收点。
const RPC_READ_TIMEOUT: Duration = Duration::from_secs(120);
/// RPC 请求行长度上限（防异常长行撑爆内存）。
const MAX_RPC_LINE: usize = 8192;
const CELLSCAN_ABORT_TOKEN: &str = "abcd";
const DEFAULT_SCAN_TIMEOUT: Duration = Duration::from_secs(180);

/// 发给前端的命令应答，字段名与前端约定严格一致。
#[derive(Serialize)]
pub struct AtCommandResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// 失败原因分类，前端据此区分「模组没回」与「通道/后端本身不可用」。
    /// ucode 层（mt5700.uc）本来就把 `cause` 平移到顶层给前端，`at` 通道早先
    /// 漏了这一维：模组静默时后端报的是超时，前端却只能当成 AT ERROR。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

/// 从 `send_command_pri` 的错误串里识别超时类失败。
///
/// 排队超时（`at_queue`：「等待空闲通道超时（Ns）…」）、传输层连接超时、
/// 外层应答超时都属于「没等到响应」，与模组明确回了 ERROR 是两回事，
/// 前端要按「查询超时」呈现，不能写成「AT ERROR」。
fn at_failure_cause(err: &str) -> Option<String> {
    // 模组未连接（无 USB 模组 / 串口探测失败 / AT 通道重连中）单独归类：
    // 这不是“模组没回”或“AT ERROR”，前端据此进入「未检测到模组」形态并节流轮询，
    // 绝不能按普通失败累计熔断（那会把 rpcd worker 一起拖死）。
    if err.contains("未连接")
        || err.contains("没有找到任何候选串口")
        || err.contains("候选串口都没有正常应答")
    {
        Some("modem-offline".to_string())
    } else if err.contains("超时") {
        Some("timeout".to_string())
    } else {
        None
    }
}

/// 模组未连接时的统一快速失败应答。
///
/// 无模组 / 串口探测失败 / 重连退避期间，AT 命令不该再进入排队闸白等
/// （QUEUE_WAIT_TIMEOUT 8s + COMMAND_TIMEOUT 2s + 余量 3s）。status 页每 5s
/// 一轮 20 多条命令，逐条等满预算会把 rpcd worker 与 AT 队列一起占满，
/// 表现就是整个 LuCI 转圈甚至 ERR_CONNECTION_RESET。
fn modem_offline_response() -> AtCommandResponse {
    AtCommandResponse {
        success: false,
        data: None,
        error: Some("未检测到模组：USB 模组未连接，或 AT 通道正在重连".to_string()),
        cause: Some("modem-offline".to_string()),
    }
}

/// 短信存储用量 → 前端 JSON。
fn storage_json(s: &crate::sms::StorageInfo) -> serde_json::Value {
    serde_json::json!({
        "used": s.used,
        "total": s.total,
        "mem1": s.mem1,
        "mem2": s.mem2,
        "mem3": s.mem3,
    })
}

/// 扫频进行中的状态快照（供 cellscan 进度查询与并发保护）。
pub struct ScanState {
    pub running: bool,
    pub aborted: bool,
    pub lines: Vec<String>,
}

/// 事件总线：向所有订阅客户端广播。
/// 推送类型（urc_data/new_sms/incoming_call/pdcp_data/cellscan/raw_data）
/// 按序入队并分配单调递增 seq；前端轮询 events(since) 拉取增量。
#[derive(Clone)]
pub struct Hub {
    bus: Arc<EventBus>,
}

pub struct EventBus {
    seq: AtomicU64,
    events: Mutex<VecDeque<(u64, serde_json::Value)>>,
    max: usize,
}

impl EventBus {
    fn new(max: usize) -> EventBus {
        EventBus { seq: AtomicU64::new(0), events: Mutex::new(VecDeque::new()), max }
    }

    fn push(&self, value: serde_json::Value) {
        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        // seq 分配与入队必须同一临界区（理由同 RingLog::push）：锁外分配
        // 会让「后拿号的先入队」，since() 按 seq>since 过滤时客户端永久
        // 漏掉晚入队的小 seq 事件。
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        q.push_back((seq, value));
        while q.len() > self.max {
            q.pop_front();
        }
    }

    /// 返回 (当前最新 seq, 自 since 之后的事件列表)。
    fn since(&self, since: u64) -> (u64, Vec<serde_json::Value>) {
        let q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.seq.load(Ordering::Relaxed);
        let events = q.iter().filter(|(s, _)| *s > since).map(|(_, v)| v.clone()).collect();
        (seq, events)
    }
}

impl Hub {
    pub fn new() -> Hub {
        Hub { bus: Arc::new(EventBus::new(500)) }
    }

    /// 完整推送对象入队（调用方传入 {type,data}）。
    pub fn broadcast(&self, msg: &serde_json::Value) {
        self.bus.push(msg.clone());
    }

    pub fn broadcast_json(&self, type_: &str, data: serde_json::Value) {
        self.bus.push(serde_json::json!({ "type": type_, "data": data }));
    }
}

/// RPC 请求（每行一个 JSON）。
#[derive(Deserialize)]
struct RpcRequest {
    id: serde_json::Value,
    method: String,
    #[serde(default)]
    params: serde_json::Value,
}

/// 一条 RPC 调用失败（供 ubus 通道映射为 STATUS + 错误数据）。
#[derive(Debug, Clone)]
pub struct RpcCallError {
    /// 原 JSON-RPC 错误码（-32001 认证、-32602 参数等）。
    pub code: i32,
    pub message: String,
}

/// 将 JSON-RPC 风格的应答信封折叠为业务结果或结构化错误。
fn response_into_result(response: serde_json::Value) -> Result<serde_json::Value, RpcCallError> {
    if let Some(error) = response.get("error") {
        return Err(RpcCallError {
            code: error.get("code").and_then(|v| v.as_i64()).unwrap_or(-1) as i32,
            message: error
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("RPC 错误")
                .to_string(),
        });
    }
    Ok(response.get("result").cloned().unwrap_or(serde_json::Value::Null))
}

/// IMEI 写入被拒时统一返回的业务失败对象。
///
/// 单条 `at` 与批量 `batch` 必须给前端完全相同的字段（`cause` / `code` /
/// `error`），否则同一条非法命令在两个页面会走出不同的错误分支。TCP 与
/// ubus 两条通道也都复用这个形状。
fn imei_reject_result(err: &RpcCallError) -> serde_json::Value {
    serde_json::json!({
        "success": false,
        "cause": if err.code == -32003 { "imei-unchanged" } else { "imei-invalid" },
        "code": err.code,
        "error": err.message,
    })
}

pub struct RpcServer {
    client: Arc<AtClient>,
    /// ubus / 回环测试传输的认证密钥（UCI `ubus_auth_key`）。
    /// 外部 WebSocket 不使用该字段（握手使用独立的 `websocket_auth_key`）。
    auth_key: String,
    sched: Arc<Scheduler>,
    hub: Hub,
    scan: Arc<AsyncMutex<ScanState>>,
    scan_timeout: Duration,
    /// 异步状态缓存：只读状态查询优先命中内存，避免重复 AT 与排队阻塞。
    cache: Arc<StateCache>,
    /// 统一后台任务管理器。**目前只有扫频接入**（`spawn_with_timeout("cellscan", …)`，
    /// 因为只有它需要整体超时保护）；锁频与固件升级并不经由这里——锁频由
    /// `schedule` 自己的循环执行，固件升级走 ucode 的独立链路。
    /// 支持状态查询与取消，RPC handler 立即返回，不阻塞。
    tasks: Arc<TaskManager>,
    /// 通知器：notify_test 直发测试消息，验证推送通道链路。
    notify: Arc<crate::notify::Notifier>,
    /// 短信业务：列表/发送/删除/容量/存储/短信中心，全部实时走模组。
    sms: Arc<crate::sms::SmsService>,
    /// QQ 绑定进度（bind 模式时由绑定任务更新，qq_bind_status 读取；未设置则返回 idle）
    bind_status: Option<std::sync::Arc<crate::qqbind::BindStatus>>,
    /// QQ 扫码绑定会话（qq_qr_start / qq_qr_poll / qq_qr_cancel 共用的内存态）。
    /// 与 bind_status 是两条独立链路：扫码一次拿凭据 + openid，发消息模式只补 openid。
    qr_bind: std::sync::Arc<crate::qqqr::QrBind>,
    /// 使用量后台统计器：`usage` / `usage_ctl` 读写的都是它。
    usage: Arc<crate::usage::UsageTracker>,
    /// 短信本地归档：`store_stats` / `store_read` / `store_drop` 读写的都是它。
    /// 为 `None` 时（例如只跑单测的场合）归档动作返回「未启用」。
    archive: Option<std::sync::Arc<crate::sms_store::SmsArchive>>,
    ctx: tokio::sync::watch::Receiver<bool>,
}

impl RpcServer {
    #[allow(clippy::too_many_arguments)] // 依赖随模块增长而增长，拆分收益低于可读性的损失
    pub fn new(
        client: Arc<AtClient>,
        auth_key: String,
        sched: Arc<Scheduler>,
        ctx: tokio::sync::watch::Receiver<bool>,
        cache: Arc<StateCache>,
        tasks: Arc<TaskManager>,
        notify: Arc<crate::notify::Notifier>,
        usage: Arc<crate::usage::UsageTracker>,
        sms: Arc<crate::sms::SmsService>,
    ) -> RpcServer {
        RpcServer {
            client,
            auth_key,
            sched,
            hub: Hub::new(),
            scan: Arc::new(AsyncMutex::new(ScanState { running: false, aborted: false, lines: Vec::new() })),
            scan_timeout: DEFAULT_SCAN_TIMEOUT,
            cache,
            tasks,
            ctx,
            notify,
            bind_status: None,
            qr_bind: std::sync::Arc::new(crate::qqqr::QrBind::new()),
            usage,
            sms,
            archive: None,
        }
    }

    /// 注入 QQ 绑定进度句柄（main 在 spawn 绑定任务前调用）。
    pub fn set_bind_status(&mut self, s: std::sync::Arc<crate::qqbind::BindStatus>) {
        self.bind_status = Some(s);
    }

    /// 注入短信本地归档句柄（main 在建好归档目录后调用）。
    pub fn set_archive(&mut self, a: std::sync::Arc<crate::sms_store::SmsArchive>) {
        self.archive = Some(a);
    }

    pub fn hub(&self) -> Hub {
        self.hub.clone()
    }

    fn shallow_clone(&self) -> RpcServer {
        RpcServer {
            client: self.client.clone(),
            auth_key: self.auth_key.clone(),
            sched: self.sched.clone(),
            hub: self.hub.clone(),
            scan: self.scan.clone(),
            scan_timeout: self.scan_timeout,
            cache: self.cache.clone(),
            tasks: self.tasks.clone(),
            ctx: self.ctx.clone(),
            notify: self.notify.clone(),
            bind_status: self.bind_status.clone(),
            qr_bind: self.qr_bind.clone(),
            usage: self.usage.clone(),
            sms: self.sms.clone(),
            archive: self.archive.clone(),
        }
    }

    pub fn set_scan_timeout(&mut self, d: Duration) {
        if !d.is_zero() {
            self.scan_timeout = d;
        }
    }

    /// 仅测试用回环 RPC 传输（固定 127.0.0.1），由 `MT5700_TEST_RPC_PORT`
    /// 显式启用；生产环境不会调用，RPC 只走 ubus 对象 `mt5700d`。
    pub async fn serve_test_loopback(&self, port: u16) -> Result<(), String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("监听测试 RPC 端口 127.0.0.1:{port} 失败: {e}"))?;
        log_info!("测试用回环 RPC 监听 127.0.0.1:{port}");

        let mut ctx_c = self.ctx.clone();
        loop {
            tokio::select! {
                _ = ctx_c.changed() => return Ok(()),
                accepted = listener.accept() => {
                    let (stream, addr) = match accepted {
                        Ok(v) => v,
                        Err(e) => {
                            log_warn!("接受连接失败: {}", e);
                            continue;
                        }
                    };
                    let conn_server = self.shallow_clone();
                    tokio::spawn(async move {
                        if let Err(e) = conn_server.handle_connection(stream).await {
                            log_debug!("RPC 连接结束: {} ({})", addr, e);
                        }
                    });
                }
            }
        }
    }

    async fn handle_connection(&self, stream: TcpStream) -> Result<(), String> {
        let (read_half, mut write_half) = tokio::io::split(stream);
        let mut reader = BufReader::new(read_half);
        let mut ctx_c = self.ctx.clone();
        loop {
            let line = tokio::select! {
                _ = ctx_c.changed() => break,
                r = tokio::time::timeout(RPC_READ_TIMEOUT, read_line_limited(&mut reader, MAX_RPC_LINE)) => {
                    match r {
                        Ok(Ok(Some(line))) => line,
                        Ok(Ok(None)) => break,
                        _ => break,
                    }
                }
            };
            if line.1 {
                log_warn!("RPC 请求行过长 ({} bytes)，断开连接", line.0.len());
                break;
            }
            let line = line.0;
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let resp = self.handle_request(line).await;
            let payload = match serde_json::to_string(&resp) {
                Ok(p) => p,
                Err(e) => {
                    log_error!("序列化 RPC 应答失败: {}", e);
                    continue;
                }
            };
            let _ = tokio::time::timeout(Duration::from_secs(5), write_half.write_all(format!("{payload}\n").as_bytes())).await;
            let _ = write_half.flush().await;
        }
        Ok(())
    }

    async fn handle_request(&self, line: &str) -> serde_json::Value {
        let req: RpcRequest = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => {
                return serde_json::json!({ "id": null, "error": { "code": -32700, "message": format!("无效的 RPC 请求: {e}") } });
            }
        };
        self.authorize(&req).await
    }

    /// 认证通过后分发；TCP 与 ubus 两条通道共用。
    async fn authorize(&self, req: &RpcRequest) -> serde_json::Value {
        let key = req.params.get("auth_key").and_then(|v| v.as_str()).unwrap_or("");
        if !self.auth_key.is_empty() && key != self.auth_key {
            log_warn!("RPC 请求被拒绝: 密钥错误 (method={})", req.method);
            return serde_json::json!({ "id": req.id, "error": { "code": -32001, "message": "认证失败" } });
        }
        self.handle_method(req).await
    }

    /// 处理一条 ubus RPC 调用：认证 + 分发，返回业务 `result` 或结构化错误。
    ///
    /// ubus 没有 JSON-RPC id，因此不复用外层 `{"id":...}` 信封。
    /// 仅 Linux 生产路径（`ubus_rpc`）使用；外部 WebSocket 走 [`Self::dispatch_ws_call`]，
    /// 不经过这里的 `auth_key` 校验。
    #[cfg(target_os = "linux")]
    pub async fn dispatch_call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError> {
        let req = RpcRequest {
            id: serde_json::Value::Null,
            method: method.to_string(),
            params,
        };
        let response = self.authorize(&req).await;
        response_into_result(response)
    }

    /// WebSocket 通道专用分发：握手已按独立的 `websocket_auth_key` 校验，
    /// 这里直接执行业务分发，不再经过 ubus 对象的 `auth_key`（`ubus_auth_key`）
    /// 校验，确保外部 WebSocket 认证与 ubus 内部认证完全解耦。
    pub async fn dispatch_ws_call(
        &self,
        method: &str,
        mut params: serde_json::Value,
    ) -> Result<serde_json::Value, RpcCallError> {
        if !params.is_object() {
            params = serde_json::json!({});
        }
        // `auth_key` 是 ubus 内部认证参数，不属于外部 WebSocket 协议；即使传入也剥离。
        if let Some(obj) = params.as_object_mut() {
            obj.remove("auth_key");
        }
        let req = RpcRequest {
            id: serde_json::Value::Null,
            method: method.to_string(),
            params,
        };
        let response = self.handle_method(&req).await;
        response_into_result(response)
    }

    /// 外部 WebSocket 状态同步读取：AT 通道连接状态。
    pub fn at_connected(&self) -> bool {
        self.client.connected()
    }

    /// 外部 WebSocket 状态同步读取：缓存状态键值快照（不触发新的 AT）。
    pub async fn cache_values(&self) -> std::collections::BTreeMap<String, String> {
        self.cache.snapshot().await
    }

    /// 仅在外部客户端在线时激活核心状态缓存，由后台缓存任务按规则周期刷新，
    /// 避免在 WS/采集上下文中直接阻塞串口，也避免无消费者时白白下发 AT。
    pub async fn warm_cache_value(&self, cmd: &str) {
        let _ = self.cache.activate(cmd).await;
    }

    /// 外部 WebSocket 状态同步读取：使用量摘要原始快照。
    pub async fn usage_snapshot(&self) -> crate::usage::UsageSnapshot {
        self.usage.snapshot().await
    }

    /// 外部 WebSocket 状态同步读取：事件总线当前序号。
    pub fn event_seq(&self) -> u64 {
        self.hub.bus.seq.load(Ordering::Relaxed)
    }

    async fn handle_method(&self, req: &RpcRequest) -> serde_json::Value {
        let id = req.id.clone();
        match req.method.as_str() {
            "at" => {
                let cmd = req.params.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
                if cmd.is_empty() {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "缺少参数 cmd" } });
                }
                let result = match self.handle_at_command(cmd).await {
                    Ok(result) => result,
                    // 与其它业务方法一致：IMEI 拒绝是业务失败，放在 result 里，
                    // 而不是 JSON-RPC error 信封（旧实现用 error 会让 ucode
                    // 丢掉 cause，前端只能显示笼统的“RPC 错误”）。
                    Err(err) => imei_reject_result(&err),
                };
                serde_json::json!({ "id": id, "result": result })
            }
            "events" => {
                let since = req.params.get("since").and_then(|v| v.as_u64()).unwrap_or(0);
                let (seq, events) = self.hub.bus.since(since);
                // modem_connected 让前端探活/事件轮询顺带获知模组链路是否在，
                // 用于无模组时进入节流降级并在恢复后立即退出（不改变既有字段）。
                serde_json::json!({
                    "id": id,
                    "result": {
                        "seq": seq,
                        "events": events,
                        "modem_connected": self.client.connected(),
                    }
                })
            }
            // 短信业务：列表/发送/删除/容量/存储/短信中心/前台优先会话。
            //
            // 与 `at` 通道的关键差别：这里的每个动作都是**一次真实的模组交互**，
            // 不经过状态缓存，也不返回任何历史快照；多步骤动作（发送分片、批量
            // 删除）在后端一次事务里跑完，期间其它 AT 命令拿不到通道。
            "sms" => {
                let action = req.params.get("action").and_then(|v| v.as_str()).unwrap_or("");
                self.handle_sms(&id, action, &req.params).await
            }
            // 手动锁频原子事务：一次 RPC 内完成 CFUN=0 → 锁频 → CFUN=1 → 回读核验，
            // 全程独占 AT 通道，失败强制回滚射频（Issue #68）。
            "lock_freq" => self.handle_lock_freq(&id, &req.params).await,
            // 通知通道测试（LuCI「发送测试通知」按钮）：绕过事件链路直发一条测试消息。
            // channel 分两组语义：
            //   qq / wechat —— 只测**通道连通性**（固定文案，不走事件链路）；
            //   sms / call  —— 测**某一类的完整链路**，构造同形状事件走 notify()，
            //                  收到的文本与真实短信/来电一致（含实时直发与文案模板）。
            // signal / memory_full 也交给类型化分支：它们不受支持，但理由必须说清楚
            // （信号指标是真实读数，造假的「RSRP -xx dBm」只会误导），而不是笼统的
            // 「未知通道」——后者会让人以为是拼错了名字，反复试。
            "notify_test" => {
                let channel = req.params.get("channel").and_then(|v| v.as_str()).unwrap_or("qq").to_string();
                let kind = match channel.as_str() {
                    "sms" => Some(crate::notify::NotifyKind::Sms),
                    "call" => Some(crate::notify::NotifyKind::Call),
                    "signal" => Some(crate::notify::NotifyKind::Signal),
                    "memory_full" => Some(crate::notify::NotifyKind::MemoryFull),
                    _ => None,
                };
                let result = match kind {
                    Some(k) => self.notify.notify_test_event(k).await,
                    None => self.notify.notify_test(&channel).await,
                };
                match result {
                    Ok(()) => serde_json::json!({ "id": id, "result": { "success": true, "channel": channel } }),
                    Err(e) => serde_json::json!({ "id": id, "result": { "success": false, "channel": channel, "error": e } }),
                }
            }
            // QQ 绑定进度（LuCI bind 模式轮询展示状态与倒计时）。
            "qq_bind_status" => {
                let s = self
                    .bind_status
                    .as_ref()
                    .map(|b| b.snapshot())
                    .unwrap_or_default();
                // waiting 状态计算倒计时剩余秒数；其余状态不适用
                let left = if s.state == "waiting" {
                    s.started
                        .map(|t| {
                            let elapsed = t.elapsed().as_secs();
                            crate::qqbind::BIND_WINDOW_SECS.saturating_sub(elapsed)
                        })
                        .unwrap_or(crate::qqbind::BIND_WINDOW_SECS)
                } else {
                    0
                };
                serde_json::json!({ "id": id, "result": {
                    "state": if s.state.is_empty() { "idle" } else { s.state.as_str() },
                    "left": left,
                    "target_type": s.target.as_ref().map(|t| t.target_type.as_str()).unwrap_or(""),
                    "target_id": s.target.as_ref().map(|t| t.target_id.as_str()).unwrap_or(""),
                    "error": s.error,
                } })
            }
            // QQ 扫码绑定（LuCI 通知卡片「扫码绑定」）：协议细节、UCI 落盘与热替换
            // 全部在 qqqr 模块内，这里只取参数并包一层 {"id","result"}。
            "qq_qr_start" => {
                let source = req.params.get("source").and_then(|v| v.as_str()).unwrap_or("mt5700d");
                let result = self.qr_bind.rpc_start(source).await;
                serde_json::json!({ "id": id, "result": result })
            }
            "qq_qr_poll" => {
                let result = self.qr_bind.rpc_poll(&self.notify).await;
                serde_json::json!({ "id": id, "result": result })
            }
            "qq_qr_cancel" => {
                let result = self.qr_bind.rpc_cancel();
                serde_json::json!({ "id": id, "result": result })
            }
            // QQ 自定义菜单（LuCI「配置 QQ 菜单」按钮）：set=覆盖配置默认菜单，
            // get=查询当前菜单。菜单仅 C2C 场景生效，见 qqpush 模块文档。
            "qq_menu" => {
                let action = req.params.get("action").and_then(|v| v.as_str()).unwrap_or("set").to_string();
                match self.notify.qq_menu(&action).await {
                    Ok(mut result) => {
                        result["success"] = serde_json::json!(true);
                        serde_json::json!({ "id": id, "result": result })
                    }
                    Err(e) => serde_json::json!({ "id": id, "result": { "success": false, "action": action, "error": e } }),
                }
            }
            // 后端运行日志（含被级别过滤掉的 info）：拨号对齐、串口探测、接口拉起协作、
            // URC 分发等过程都在这里，是 syslog 看不到的部分（稳态级别是 Warn）。
            // categories 一并下发：前端按它分栏渲染类别筛选按钮，于是后端新增一个
            // 类别时界面自动多出一项，不必两边同时改（标签文案仍由前端持有，便于翻译）。
            "logs" => {
                let since = req.params.get("since").and_then(|v| v.as_u64()).unwrap_or(0);
                let limit = req
                    .params
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300)
                    .min(1200) as usize;
                // cats：可选的类别过滤，字符串（"sms,at"）或数组（["sms","at"]）都收。
                // 过滤在 limit 之前生效，语义见 ringlog::snapshot_cats。
                // 三种情形必须分开：没传 / 空串 / 空数组 → None（不过滤）；
                // 传了内容但全是非法键 → Some(空列表)，即「筛过了但零命中」。
                // 把后者当成「不过滤」，拼错类别键的人会拿到全部日志还以为筛对了。
                let cats: Option<Vec<String>> = match req.params.get("cats") {
                    Some(serde_json::Value::String(s)) => {
                        if s.trim().is_empty() {
                            None
                        } else {
                            Some(crate::logger::parse_cat_filter(s))
                        }
                    }
                    // 数组形式先用逗号拼回一条再解析：去重与非法键丢弃都只由
                    // `parse_cat_filter` 一处负责，避免两种入参形态语义不一致。
                    Some(serde_json::Value::Array(items)) if !items.is_empty() => {
                        let joined = items
                            .iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(",");
                        Some(crate::logger::parse_cat_filter(&joined))
                    }
                    _ => None,
                };
                let (seq, entries) = crate::logger::snapshot_cats(since, limit, cats.as_deref());
                let (file_on, file_path, file_cap) = crate::logger::plugin_file_info();
                serde_json::json!({
                    "id": id,
                    "result": {
                        "seq": seq,
                        "entries": entries,
                        "categories": crate::logcat::table(),
                        // 插件日志文件的落点与上限，给日志页做「业务日志写在哪」的提示；
                        // 关掉时 path 为空串，前端据此不显示这一行
                        "plugin_file": { "enabled": file_on, "path": file_path, "max_bytes": file_cap }
                    }
                })
            }
            // 使用量统计快照：由后端常驻采样累加，与前端是否打开无关。
            "usage" => {
                let snap = self.usage.snapshot().await;
                serde_json::json!({ "id": id, "result": snap })
            }
            // 实时速率计数器：与 usage 共用同一套来源口径。
            // netdev 由 ucode 直读 sysfs；modem 来源下 ucode 转发到这里，
            // 返回 AT^DSFLOWQRY 的 DS 累计值，前端按采样差算速率。
            "netrate" => {
                match self.usage.counters().await {
                    Some((device, rx, tx)) => serde_json::json!({
                        "id": id,
                        "result": { "success": true, "device": device, "rx_bytes": rx, "tx_bytes": tx }
                    }),
                    None => serde_json::json!({
                        "id": id,
                        "result": {
                            "success": false,
                            "device": "",
                            "error": "未识别到 WAN 区域网卡，已停止统计（不回退 LAN/br-lan）"
                        }
                    }),
                }
            }
            // 使用量控制：reset（清零，含落盘文件）/ persist_on / persist_off /
            // set_reset_day（改自动清零日 = 每月几号）/ set_source（切换统计来源）。
            "usage_ctl" => {
                let action = req.params.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let result = match action {
                    "reset" => Some(self.usage.reset().await),
                    "persist_on" => Some(self.usage.set_persist(true).await),
                    "persist_off" => Some(self.usage.set_persist(false).await),
                    // 每月几号清零：日期语义（大小月/闰年）由 crate::monthly 负责
                    "set_reset_day" => {
                        let day = req.params.get("day").and_then(|v| v.as_u64()).unwrap_or(0);
                        if let Err(e) = self.usage.set_reset_day(day as u32).await {
                            return serde_json::json!({ "id": id, "error": { "code": -32003, "message": e } });
                        }
                        // set_reset_day 内部已热更新内存值，snapshot 读到的就是新的清零日
                        Some(self.usage.snapshot().await)
                    }
                    // 统计来源：只接受 netdev / modem，归一化与 UCI 写入在 usage 模块
                    "set_source" => {
                        let source = req.params.get("source").and_then(|v| v.as_str()).unwrap_or("");
                        if let Err(e) = self.usage.set_source(source).await {
                            return serde_json::json!({ "id": id, "error": { "code": -32003, "message": e } });
                        }
                        Some(self.usage.snapshot().await)
                    }
                    _ => None,
                };
                match result {
                    Some(snap) => serde_json::json!({ "id": id, "result": snap }),
                    None => serde_json::json!({ "id": id, "error": { "code": -32602, "message": format!("未知的 usage_ctl 动作: {action}") } }),
                }
            }
            // 后台任务管理（异步化新增）：查询状态 / 取消 / 列表。
            // 不改变既有 at/events/logs 接口，前端仍通过 AT^CELLSCAN 伪命令触发扫频。
            "task_status" => {
                let tid = req.params.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if tid.is_empty() {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "缺少参数 id" } });
                }
                match self.tasks.status(tid).await {
                    Some(info) => serde_json::json!({ "id": id, "result": { "id": info.id, "kind": info.kind, "state": info.state.as_str(), "progress": info.progress, "error": info.error, "result": info.result, "created_at": info.created_at, "started_at": info.started_at, "finished_at": info.finished_at } }),
                    None => serde_json::json!({ "id": id, "error": { "code": -32002, "message": format!("任务不存在: {tid}") } }),
                }
            }
            "task_cancel" => {
                let tid = req.params.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if tid.is_empty() {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "缺少参数 id" } });
                }
                let cancelled = self.tasks.cancel(tid).await;
                if cancelled {
                    serde_json::json!({ "id": id, "result": { "cancelled": true, "id": tid } })
                } else {
                    serde_json::json!({ "id": id, "error": { "code": -32002, "message": format!("任务不存在: {tid}") } })
                }
            }
            "task_list" => {
                let list = self.tasks.list().await;
                let items: Vec<serde_json::Value> = list
                    .into_iter()
                    .map(|info: TaskInfo| serde_json::json!({
                        "id": info.id,
                        "kind": info.kind,
                        "state": info.state.as_str(),
                        "progress": info.progress,
                        "error": info.error,
                        "result": info.result,
                        "created_at": info.created_at,
                        "started_at": info.started_at,
                        "finished_at": info.finished_at,
                    }))
                    .collect();
                serde_json::json!({ "id": id, "result": { "tasks": items } })
            }
            // 批量 AT：与 ucode 旧实现的 batch 方法等价，一次调用顺序执行多条命令。
            // 每条命令仍走同一个 at handler（含 IMEI 校验与 AT 队列），互不影响。
            "batch" => {
                let list = req.params.get("cmds").and_then(|v| v.as_array());
                let Some(list) = list else {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "缺少参数 cmds（需为命令数组）" } });
                };
                if list.is_empty() {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "缺少参数 cmds（需为命令数组）" } });
                }
                if list.len() > 32 {
                    return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "一次最多 32 条命令" } });
                }
                // 无模组时整批直接快速失败：绝不能逐条执行 32 次、每次都进排队闸。
                // 返回 success:false + cause:modem-offline，与单条 at 同一语义；
                // ucode batch 会把非 success 的 reply 原样透传给前端。
                if !self.client.connected() {
                    log_debug!(Cat::At, "模组未连接，批量查询快速失败（{} 条）", list.len());
                    return serde_json::json!({
                        "id": id,
                        "result": {
                            "success": false,
                            "error": "未检测到模组：USB 模组未连接，或 AT 通道正在重连",
                            "cause": "modem-offline",
                        }
                    });
                }
                let mut items: Vec<serde_json::Value> = Vec::with_capacity(list.len());
                for cmd in list {
                    let Some(cmd) = cmd.as_str() else {
                        return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "cmds 中存在非字符串项" } });
                    };
                    if cmd.is_empty() {
                        return serde_json::json!({ "id": id, "error": { "code": -32602, "message": "cmds 中存在空命令" } });
                    }
                    let mut item = match self.handle_at_command(cmd).await {
                        Ok(result) => result,
                        Err(err) => imei_reject_result(&err),
                    };
                    item["cmd"] = serde_json::Value::String(cmd.to_string());
                    items.push(item);
                }
                serde_json::json!({ "id": id, "result": { "success": true, "items": items } })
            }
            // USB 模组信息：旧 rpcd 对象直接扫描 sysfs；Task 9 会把设备发现统一到
            // system::uevent，这里先保持返回字段与判定顺序不变。
            "usb" => {
                let info = Self::usb_module_info().await;
                serde_json::json!({ "id": id, "result": info })
            }
            _ => serde_json::json!({ "id": id, "error": { "code": -32601, "message": format!("未知方法: {}", req.method) } }),
        }
    }

    /// `at` 命令执行（含 IMEI 写入防护），返回业务 result。
    /// 抽成独立方法供 `at` 与 `batch` 复用，避免 async 递归。
    async fn handle_at_command(&self, cmd: &str) -> Result<serde_json::Value, RpcCallError> {
        // IMEI 写入防护：AT^PHYNUM=IMEI,<imei> 是「修改IMEI」功能的写入通道。
        // 前端已做格式 + Luhn 校验，这里在后端再兜一层（防绕过 UI 直调 RPC）。
        if let Err(reason) = validate_imei_write(cmd) {
            log_warn!(Cat::At, "拒绝 IMEI 写入（{}）: {:?}", reason, cmd);
            return Err(RpcCallError {
                code: -32002,
                message: format!("IMEI 校验失败：{reason}"),
            });
        }
        // 新旧一致检查：写入前回读当前 IMEI，相同则拒发（写同值只会白耗一次
        // NVRAM 写入）。回读失败时不拦截，交由结构校验与模组自身兜底。
        if let Some(new_imei) = imei_write_target(cmd) {
            let cur = self.run_command("AT+CGSN").await;
            if cur.success {
                if let Some(actual) = extract_imei15(cur.data.as_deref().unwrap_or("")) {
                    if actual == new_imei {
                        log_warn!(Cat::At, "拒绝 IMEI 写入（新 IMEI 与当前 IMEI 相同）: {:?}", cmd);
                        return Err(RpcCallError {
                            code: -32003,
                            message: "新 IMEI 与当前 IMEI 相同，无需修改".to_string(),
                        });
                    }
                }
            }
        }
        let resp = self.run_command(cmd).await;
        /* at_ms：后端权威时刻（nettime::now_ms，NTP 优先）。
         * 前端某些页面要把「命令发出/应答到达」当业务时间展示（终端回显、
         * 网络拒绝时间、信号采样横轴）。这些时刻不能取浏览器时钟 ——
         * 手机时区设错或系统时间偏了就会显示成毫无意义的点。统一从这里取，
         * 与日志/通知/清零判定共用同一个插件时间源。 */
        let mut result = serde_json::json!({
            "success": resp.success,
            "data": resp.data,
            "error": resp.error,
            "at_ms": crate::nettime::now_ms(),
        });
        /* 仅失败应答带 cause：skip_serializing_if 只作用于 serde 序列化，
         * json! 手工拼接必须自己判空，否则成功应答也会多出 cause:null。 */
        if let Some(cause) = resp.cause {
            result["cause"] = serde_json::Value::String(cause);
        }
        Ok(result)
    }

    /// USB 模组信息（sysfs 只读扫描）。
    ///
    /// 与旧 `mt5700.uc::usbCall` 同口径：遍历 USB 设备，跳过根集线器
    /// （idVendor=1d6b），取第一个有 `product` 的设备，返回
    /// `success/speed_mbps/product/version`。扫描是阻塞文件 IO，必须放进
    /// `spawn_blocking`；Task 9 会把它收敛到统一的设备发现模块。
    #[cfg(target_os = "linux")]
    async fn usb_module_info() -> serde_json::Value {
        match tokio::task::spawn_blocking(Self::scan_usb_module).await {
            Ok(value) => value,
            Err(_) => serde_json::json!({ "success": false, "error": "USB 扫描任务已结束" }),
        }
    }

    #[cfg(not(target_os = "linux"))]
    async fn usb_module_info() -> serde_json::Value {
        serde_json::json!({ "success": false, "error": "USB 信息仅在 Linux 上可用" })
    }

    #[cfg(target_os = "linux")]
    fn scan_usb_module() -> serde_json::Value {
        Self::scan_usb_module_at(std::path::Path::new("/sys/bus/usb/devices"))
    }

    /// 与 ucode `usbCall` 的 shell glob 同序：设备目录按名字排序后取第一个
    /// 有 `product` 且非根集线器的设备。`read_dir` 不保证顺序，多 USB 外设时
    /// 不排序会随机命中 U 盘/读卡器，与旧 ucode 通道返回不同的产品名。
    ///
    /// 抽成接受根目录的纯函数，便于跨平台单测（sysfs 只在 Linux 存在）。
    #[cfg(any(target_os = "linux", test))]
    fn scan_usb_module_at(root: &std::path::Path) -> serde_json::Value {
        use std::fs;
        let Ok(entries) = fs::read_dir(root) else {
            return serde_json::json!({ "success": false, "error": "无法读取 USB 信息" });
        };
        let mut dirs: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            let Ok(product) = fs::read_to_string(dir.join("product")) else {
                continue;
            };
            let product = product.trim();
            if product.is_empty() {
                continue;
            }
            let vendor = fs::read_to_string(dir.join("idVendor")).unwrap_or_default();
            if vendor.trim() == "1d6b" {
                continue;
            }
            let speed = fs::read_to_string(dir.join("speed")).unwrap_or_default();
            let version = fs::read_to_string(dir.join("version")).unwrap_or_default();
            let speed_mbps = speed.trim().parse::<u64>().unwrap_or(0);
            return serde_json::json!({
                "success": true,
                "speed_mbps": speed_mbps,
                "product": product,
                "version": version.trim(),
            });
        }
        serde_json::json!({ "success": false, "error": "未检测到 USB 模组设备" })
    }

    /// 手动锁频/解锁：一次 RPC 交一个语义化动作，由 [`crate::rf`] 在独占事务里跑完。
    ///
    /// 参数均为数据而非命令片段，不存在 AT 注入面；`type=3` 的 `<forbidFlag>`
    /// 由 [`crate::rf::build_command`] 统一强制为 1，防止旧前端绕过规则。
    async fn handle_lock_freq(&self, id: &serde_json::Value, params: &serde_json::Value) -> serde_json::Value {
        let kind = params.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        if kind != "lte" && kind != "nr" {
            return serde_json::json!({ "id": id, "result": {
                "success": false,
                "failedAt": "校验参数",
                "failedDetail": "kind 只能是 lte 或 nr",
                "stepsDone": [],
                "radioRecovered": true,
                "registered": null,
                "commands": []
            }});
        }
        let get_i64 = |key: &str, default: i64| params.get(key).and_then(|v| v.as_i64()).unwrap_or(default);
        let get_str = |key: &str| params.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let toggle_airplane = params.get("toggle_airplane").and_then(|v| v.as_bool()).unwrap_or(true);
        let step = match crate::rf::build_command(
            kind,
            get_i64("type", 0),
            get_i64("mobility", 1),
            &get_str("bands"),
            &get_str("arfcns"),
            &get_str("scs_types"),
            &get_str("pcis"),
        ) {
            Some((command, action)) => crate::rf::LockStep { command, action },
            None => {
                let mut res = crate::rf::LockApplyResult {
                    radio_recovered: true, // 参数阶段直接返回，尚未下发任何射频开关命令
                    ..Default::default()
                };
                res.fail("生成锁频命令", "频段为空或参数不合法，未下发任何 AT 命令");
                return serde_json::json!({ "id": id, "result": res });
            }
        };
        let res = crate::rf::apply_lock_transaction(
            &self.ctx,
            &self.client,
            "manual.lock_freq",
            &[step],
            toggle_airplane,
        ).await;
        if res.success {
            // 手动设置生效后暂不让当前时段的定时锁频覆盖回去。
            self.sched.note_manual_lock().await;
        }
        serde_json::json!({ "id": id, "result": res })
    }

    /// 短信业务入口。所有动作都实时下发 AT，不含任何缓存分支。
    async fn handle_sms(
        &self,
        id: &serde_json::Value,
        action: &str,
        params: &serde_json::Value,
    ) -> serde_json::Value {
        use crate::sms::SendRequest;

        fn ok(id: &serde_json::Value, result: serde_json::Value) -> serde_json::Value {
            serde_json::json!({ "id": id, "result": result })
        }
        fn err(id: &serde_json::Value, msg: impl Into<String>) -> serde_json::Value {
            serde_json::json!({ "id": id, "error": { "code": -32010, "message": msg.into() } })
        }

        // 会话租约：进入短信中心 / 执行短信操作前登记，页面退出或超时自动解除。
        // 它是「后台轮询暂停」的开关 —— 不登记就不会暂停，避免了误伤其它页面。
        match action {
            "session_open" => {
                let ttl = params.get("ttl_ms").and_then(|v| v.as_u64());
                let id2 = self.sms.session_open(ttl).await;
                return ok(id, serde_json::json!({ "session_id": id2, "ttl_ms": ttl.unwrap_or(crate::sms::SMS_MODE_LEASE.as_millis() as u64) }));
            }
            "session_renew" => {
                let sid = params.get("session_id").and_then(|v| v.as_u64()).unwrap_or(0);
                let ttl = params.get("ttl_ms").and_then(|v| v.as_u64());
                let renewed = self.sms.session_renew(sid, ttl).await;
                return ok(id, serde_json::json!({ "renewed": renewed, "sessions": self.sms.session_count().await }));
            }
            "session_release" => {
                let sid = params.get("session_id").and_then(|v| v.as_u64()).unwrap_or(0);
                self.sms.session_release(sid).await;
                return ok(id, serde_json::json!({ "released": true, "sessions": self.sms.session_count().await }));
            }
            _ => {}
        }

        // ============= 短信本地归档 =============
        //
        // 这三个动作只做文件读写，**不占用 AT 通道、不开短信事务** ——
        // 因此必须放在事务段之前，否则浏览归档会把模组通道堵住。
        match action {
            "store_stats" => {
                let Some(a) = self.archive.as_ref().cloned() else {
                    return err(id, "短信本地归档未启用");
                };
                // 归档统计要遍历目录并解密每个会话文件，是阻塞 IO：
                // 必须离开 async 执行线程，否则浏览归档会卡住 AT 轮询与 WS 推送。
                let st = match tokio::task::spawn_blocking(move || a.stats()).await {
                    Ok(st) => st,
                    Err(e) => return err(id, format!("归档统计任务失败: {e}")),
                };
                let conversations: Vec<serde_json::Value> = st
                    .conversations
                    .iter()
                    .map(|c| {
                        serde_json::json!({
                            "number": c.number,
                            "count": c.count,
                            "bytes": c.bytes,
                            "updatedAtMs": c.updated_at_ms,
                    "lastContent": c.last_content,
                        })
                    })
                    .collect();
                return ok(id, serde_json::json!({
                    "dir": st.dir,
                    "totalBytes": st.total_bytes,
                    "maxBytes": st.max_bytes,
                    "conversations": conversations,
                }));
            }
            "store_read" => {
                let Some(a) = self.archive.as_ref().cloned() else {
                    return err(id, "短信本地归档未启用");
                };
                let number = params
                    .get("number")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if number.is_empty() {
                    return err(id, "缺少参数 number");
                }
                // 读 + 解密是阻塞 IO，同样交给 spawn_blocking（理由同 store_stats）
                let read = match tokio::task::spawn_blocking(move || a.read(&number)).await {
                    Ok(r) => r,
                    Err(e) => return err(id, format!("归档读取任务失败: {e}")),
                };
                return match read {
                    Ok(recs) => {
                        let entries: Vec<serde_json::Value> = recs
                            .iter()
                            .map(|r| {
                                serde_json::json!({
                                    "fingerprint": r.fingerprint,
                                    "direction": r.direction,
                                    "number": r.number,
                                    "content": r.content,
                                    "time": r.time,
                                    "timeApprox": r.time_approx,
                                    "index": r.index,
                                    "archivedAtMs": r.archived_at_ms,
                                })
                            })
                            .collect();
                        ok(id, serde_json::json!({ "entries": entries }))
                    }
                    Err(e) => err(id, e),
                };
            }
            "store_drop" => {
                let Some(a) = self.archive.as_ref().cloned() else {
                    return err(id, "短信本地归档未启用");
                };
                let number = params
                    .get("number")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let all = params.get("all").and_then(|v| v.as_bool()).unwrap_or(false);

                let mut fingerprints = Vec::new();
                let indices: Vec<u32> = params
                    .get("indices")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_u64()).map(|v| v as u32).collect())
                    .unwrap_or_default();

                /*
                 * `items: [{ direction, content, time }]` 只传原始字段，
                 * 指纹由**后端**按 `方向|号码|时间|正文` 计算 ——
                 * 前端因此不必自己实现一次 SHA-256，两处口径也不会走偏。
                 */
                if let Some(items) = params.get("items").and_then(|v| v.as_array()) {
                    for it in items {
                        let d = it.get("direction").and_then(|v| v.as_str()).unwrap_or("");
                        let c = it.get("content").and_then(|v| v.as_str()).unwrap_or("");
                        let t = it.get("time").and_then(|v| v.as_str());
                        let n = it.get("number").and_then(|v| v.as_str()).unwrap_or(&number);
                        fingerprints.push(crate::sms_store::fingerprint(d, n, t, c));
                    }
                }

                /*
                 * 只给了号码、没给任何命中线索 → 整个会话的归档一起删。
                 * 界面上「清空该会话」走这条路；按条删除则走下面的 remove_records。
                 */
                if !all && fingerprints.is_empty() && indices.is_empty() && number.is_empty() {
                    return err(id, "缺少参数：需要 number，或 all=true");
                }

                // purge / 删除 / 淘汰全是阻塞文件 IO，整体放进一个 spawn_blocking：
                // 既不让闪存慢写卡住 runtime，也保证「删 + 重算总量」在同一线程内连续完成。
                let sel = crate::sms_store::RecordSelector { fingerprints, indices };
                let outcome = tokio::task::spawn_blocking(move || {
                    if all {
                        match a.purge() {
                            Ok((n, freed)) => Ok(serde_json::json!({
                                "scope": "all",
                                "dropped": n,
                                "freedBytes": freed,
                                "totalBytes": a.total_bytes(),
                                "maxBytes": a.max_bytes(),
                            })),
                            Err(e) => Err(e),
                        }
                    } else if sel.fingerprints.is_empty() && sel.indices.is_empty() {
                        match a.drop_conversation(&number) {
                            Ok(freed) => Ok(serde_json::json!({
                                "scope": "conversation",
                                "dropped": 1,
                                "freedBytes": freed,
                                "totalBytes": a.total_bytes(),
                                "maxBytes": a.max_bytes(),
                            })),
                            Err(e) => Err(e),
                        }
                    } else {
                        match a.remove_records(&number, &sel) {
                            Ok((removed, touched)) => Ok(serde_json::json!({
                                "scope": "records",
                                "dropped": removed,
                                "touched": touched,
                                "totalBytes": a.total_bytes(),
                                "maxBytes": a.max_bytes(),
                            })),
                            Err(e) => Err(e),
                        }
                    }
                })
                .await;
                return match outcome {
                    Ok(Ok(v)) => ok(id, v),
                    Ok(Err(e)) => err(id, e),
                    Err(e) => err(id, format!("归档删除任务失败: {e}")),
                };
            }
            _ => {}
        }

        // 以下都是「短信事务」级操作：全程独占通道，且享有最高优先级。
        let result = match action {
            "list" => match self.sms.list().await {
                Ok(r) => {
                    let entries: Vec<serde_json::Value> = r
                        .entries
                        .iter()
                        .map(|e| {
                            serde_json::json!({
                                "index": e.index,
                                "stat": e.stat,
                                "direction": e.direction,
                                "number": e.number,
                                "content": e.content,
                                "time": e.time,
                                "timeApprox": e.time_approx,
                                "concat": e.concat.as_ref().map(|c| serde_json::json!({
                                    "reference": c.reference,
                                    "partsCount": c.parts_count,
                                    "partNumber": c.part_number,
                                })),
                                "error": e.error,
                            })
                        })
                        .collect();
                    ok(id, serde_json::json!({
                        "entries": entries,
                        "fetchedAt": r.fetched_at_ms,
                        "totalLines": r.total_lines,
                        /* 容量随列表一起回：前端要区分「一条都没有」与「有短信但一条都没
                         * 解析出来」，只靠 entries 长度做不到。多读一次 `AT+CPMS?`
                         * 会再占一次通道，这里复用 list 已付出的那次查询结果。 */
                        "storage": r.storage.as_ref().map(storage_json),
                    }))
                }
                Err(e) => err(id, e),
            },
            "send" => {
                let destination = params.get("destination").and_then(|v| v.as_str()).unwrap_or("");
                let message = params.get("message").and_then(|v| v.as_str()).unwrap_or("");
                let smsc = params
                    .get("smsc")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let dedup = params
                    .get("dedup_key")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                match self.sms.send(SendRequest { destination: destination.to_string(), message: message.to_string(), smsc, dedup_key: dedup }).await {
                    Ok(r) => ok(id, serde_json::json!({
                        "outcome": r.outcome.as_str(),
                        "encoding": r.encoding,
                        "message": r.message,
                        "parts": r.parts.iter().map(|p| serde_json::json!({
                            "partNumber": p.part_number,
                            "partsCount": p.parts_count,
                            "outcome": p.outcome.as_str(),
                            "detail": p.detail,
                        })).collect::<Vec<_>>(),
                        "storage": r.storage.as_ref().map(storage_json),
                    })),
                    Err(e) => err(id, e),
                }
            }
            "delete" => {
                let indices: Vec<u32> = params
                    .get("indices")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_u64()).map(|v| v as u32).collect())
                    .unwrap_or_default();
                match self.sms.delete(indices).await {
                    Ok(r) => ok(id, serde_json::json!({
                        "requested": r.requested,
                        "deleted": r.deleted,
                        "failed": r.failed,
                        "storage": r.storage.as_ref().map(storage_json),
                    })),
                    Err(e) => err(id, e),
                }
            }
            "purge" => match self.sms.purge_all().await {
                Ok(r) => ok(id, serde_json::json!({
                    "requested": r.requested,
                    "deleted": r.deleted,
                    "errors": r.errors,
                    "storage": r.storage.as_ref().map(storage_json),
                })),
                Err(e) => err(id, e),
            },
            "capacity" => match self.sms.capacity().await {
                Ok(s) => ok(id, serde_json::json!({
                    "storage": storage_json(&s),
                    /* 模组告知过「存储已满」且尚未回落。注意：**当前界面并不读这个键**
                     * （sms_center / sms_settings 的容量提示只看 storage 里的 used/total），
                     * 保留给直连 RPC 的调用方；要界面提示得前端一并接。 */
                    "memFull": self.sms.memory_full(),
                })),
                Err(e) => err(id, e),
            },
            "set_storage" => {
                let mem = params.get("mem").and_then(|v| v.as_str()).unwrap_or("");
                match self.sms.set_storage(mem).await {
                    Ok(s) => ok(id, serde_json::json!({ "storage": storage_json(&s) })),
                    Err(e) => err(id, e),
                }
            }
            "get_smsc" => match self.sms.get_smsc().await {
                Ok(n) => ok(id, serde_json::json!({ "smsc": n })),
                Err(e) => err(id, e),
            },
            // 短信功能开关（读 CEUS → 必要时 CEUS/CFUN 重启 → IMSSWITCH → 可选 CSCA）
            // 与 IMS 开关。两者都是「会改变模组状态」的操作，同样必须独占通道跑完。
            "power" => {
                let enable = match params.get("enable").and_then(|v| v.as_bool()) {
                    // 类型不对就报错：这里 default 成 false 等于「点开启、得到关闭」，
                    // 而关闭与开启做的是完全不同的事（关 IMS vs 重启射频）。
                    Some(v) => v,
                    None => return err(id, "enable 必须为布尔值（true/false）"),
                };
                let smsc = params
                    .get("smsc")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                match self.sms.power_set(enable, smsc).await {
                    Ok(r) => ok(id, serde_json::json!({
                        "enabled": r.enabled,
                        "stepsDone": r.steps_done,
                        "failedAt": r.failed_at,
                        "failedDetail": r.failed_detail,
                        "smsc": r.smsc,
                        "storage": r.storage.as_ref().map(storage_json),
                    })),
                    Err(e) => err(id, e),
                }
            }
            "set_ims" => {
                let enable = match params.get("enable").and_then(|v| v.as_bool()) {
                    Some(v) => v,
                    None => return err(id, "enable 必须为布尔值（true/false）"),
                };
                match self.sms.ims_set(enable).await {
                    Ok(()) => ok(id, serde_json::json!({ "enabled": enable })),
                    Err(e) => err(id, e),
                }
            }
            "get_ims" => match self.sms.ims_state().await {
                Ok(v) => ok(id, serde_json::json!({ "enabled": v })),
                Err(e) => err(id, e),
            },
            "set_smsc" => {
                let number = params.get("smsc").and_then(|v| v.as_str()).unwrap_or("");
                match self.sms.set_smsc(number).await {
                    Ok(n) => ok(id, serde_json::json!({ "smsc": n })),
                    Err(e) => err(id, e),
                }
            }
            other => err(id, format!("未知短信动作: {other}")),
        };
        result
    }

    /// 把前端发来的字符串当作 AT 命令执行并整理成应答。
    pub async fn run_command(&self, command: &str) -> AtCommandResponse {
        log_debug!(Cat::At, "前端请求: {}", command.trim());

        // AT+CONNECT? 不是真的 AT 命令，用来让前端知道当前走网络还是串口。
        if command.trim() == "AT+CONNECT?" {
            let kind = if self.client.connection_type() == "SERIAL" { "1" } else { "0" };
            return ok_response(&format!("+CONNECT: {kind}\r\nOK"));
        }

        // AT+SCHED? / AT+SCHED= 同样不是真命令，用来读写定时锁频配置。
        if let Some(resp) = self.handle_schedule_command(command).await {
            return resp;
        }

        // 模组链路未建立时立即失败，不进 AT 排队闸、不耗 8s+2s 预算。
        // AT^CELLSCAN=STATE 是纯本地状态查询，模组离线时仍允许读取。
        if !self.client.connected() && !Self::is_cell_scan_state(command) {
            log_debug!(Cat::At, "模组未连接，快速失败: {}", command.trim());
            return modem_offline_response();
        }

        // 扫频要跑几分钟，单独走异步通路。
        if let Some(resp) = self.handle_cell_scan_command(command).await {
            return resp;
        }

        if self.scan_in_progress().await {
            return err_response("正在扫频，模组暂时无法响应其它命令，请先取消扫频");
        }

        let command = normalize_syscfgex(command);

        // 状态缓存优先：白名单内的只读查询命中内存即毫秒级返回，下发 AT 的去重、
        // 刷新与断线失效都由缓存负责。miss / 非白名单 / 抓取失败一律走 live 路径，
        // 保证终端页手动执行同一条查询也能拿到真实结果。
        if let Ok(Some(text)) = self.cache.resolve(&command).await {
            log_debug!(Cat::At, "缓存命中: {}", command.trim());
            return ok_response(&text);
        }

        // 短信提交单独给足预算：`AT+CMGS=<长度>` 后面带 PDU 时，要把 TPDU 交给网络侧，
        // 回 `+CMGS` 的耗时取决于信号与基站排队，弱信号下好几秒甚至十几秒。
        // 其余命令仍按 2 秒算 —— 不能因为短信把整页的失败检测一起拖慢。
        //
        // 判据复用 [atclient::is_single_shot_cmgs]，与读循环里「不能被 `> ` 提前结束」
        // 是同一个判断：字面 `\r`（业务路径与厂商形态）与真 CR（终端页手敲）都算。
        // 只报长度的那一半（`AT+CMGS=14`，两种分隔符都没有）仍走短超时，它只等提示符。
        let is_sms_submit = crate::atclient::is_single_shot_cmgs(&command);
        // 终端页/旧前端手发的 CFUN 开关同样不能沿用 2 秒预算：
        // 模组拉起射频时回话变慢，2 秒会误判失败并掩盖射频已关闭的事实。
        let trimmed = command.trim();
        let is_cfun_set = trimmed.eq_ignore_ascii_case("AT+CFUN=0")
            || trimmed.eq_ignore_ascii_case("AT+CFUN=1")
            || trimmed.eq_ignore_ascii_case("AT+CFUN=1,0");
        let cmd_timeout = if is_sms_submit {
            crate::atclient::SMS_SUBMIT_TIMEOUT
        } else if is_cfun_set {
            crate::rf::CFUN_SET_TIMEOUT
        } else {
            crate::atclient::COMMAND_TIMEOUT
        };
        if is_sms_submit {
            // 用 {:?} 而不是 {}：这条命令里可能同时出现字面 `\r`（两个字符）与真实
            // 控制字符（两段式的 Ctrl+Z），只有转义形式能区分「发出去了什么」。
            // 稳态日志级别是 Warn，所以这行不会刷满 prolog；排查时用 -verbose。
            log_info!(Cat::Sms, "短信提交：等待模组回执，预算 {}s，原始串 {:?}", cmd_timeout.as_secs(), command);
        }

        // 外层超时 = 排队预算 + 应答预算 + 余量。
        // 排队预算单独给足，避免初始化/重连期间用户的终端命令被外层提前掐断，
        // 从而出现「模组无响应」的假失败（终端页只有 ATI 有回复的根因）。
        let result = tokio::time::timeout(
            crate::atclient::QUEUE_WAIT_TIMEOUT + cmd_timeout + Duration::from_secs(3),
            // 用户主动的 AT 操作属于 High 优先级，可越过后台刷新的 Low/Background。
            self.client.send_command_pri(
                &self.ctx,
                crate::at_queue::AtPriority::High,
                &command,
                cmd_timeout,
                None,
            ),
        )
        .await;

        match result {
            Ok(Ok(resp)) => {
                let text = resp.text();
                if resp.has_error() {
                    /* 模组明确回了 ERROR：属于真实的 AT 失败，不是没等到响应 */
                    return AtCommandResponse { success: false, data: None, error: Some(text), cause: None };
                }
                AtCommandResponse { success: true, data: Some(text), error: None, cause: None }
            }
            Ok(Err(e)) => {
                log_debug!(Cat::At, "AT 命令失败: {} -> {}", command.trim(), e);
                let cause = at_failure_cause(&e);
                AtCommandResponse { success: false, data: None, error: Some(e), cause }
            }
            /* 外层预算（排队 + 应答 + 余量）耗尽：模组静默/正在重连，前端要按超时呈现 */
            Err(_) => AtCommandResponse {
                success: false,
                data: None,
                error: Some("命令执行超时".into()),
                cause: Some("timeout".into()),
            },
        }
    }

    async fn handle_schedule_command(&self, command: &str) -> Option<AtCommandResponse> {
        let trimmed = command.trim();

        if trimmed == SCHED_QUERY_COMMAND {
            let mut dto = schedule_to_dto(&self.sched.config().await);
            dto.status = Some(self.sched.status().await);
            let payload = match serde_json::to_string(&dto) {
                Ok(p) => p,
                Err(e) => return Some(err_response(&format!("序列化定时锁频配置失败: {e}"))),
            };
            return Some(AtCommandResponse {
                success: true,
                data: Some(format!("{SCHED_RESPONSE_PREFIX}{payload}\r\nOK")),
                error: None,
                cause: None,
            });
        }

        if let Some(rest) = trimmed.strip_prefix(SCHED_SET_PREFIX) {
            let dto: SchedConfigDto = match serde_json::from_str(rest.trim()) {
                Ok(d) => d,
                Err(e) => return Some(err_response(&format!("定时锁频配置不是有效的 JSON: {e}"))),
            };
            if let Err(e) = dto.validate() {
                return Some(err_response(&e));
            }
            if let Err(e) = write_schedule_uci(&dto).await {
                return Some(err_response(&e));
            }
            self.sched.set_config(dto_to_schedule(&dto)).await;
            log_info!(Cat::Schedule,
                "定时锁频配置已由 WebUI 更新: 启用={} 夜间={} 日间={}",
                dto.enabled,
                dto.night.enabled,
                dto.day.enabled
            );
            return Some(AtCommandResponse {
                success: true,
                data: Some(format!("{SCHED_RESPONSE_PREFIX}OK\r\nOK")),
                error: None,
                cause: None,
            });
        }

        None
    }

    // ============= 小区扫频 =============

    fn is_cell_scan(command: &str) -> bool {
        command.trim().to_uppercase().starts_with("AT^CELLSCAN")
    }

    fn is_cell_scan_abort(command: &str) -> bool {
        command.trim().eq_ignore_ascii_case("AT^CELLSCAN=ABORT")
    }

    fn is_cell_scan_state(command: &str) -> bool {
        command.trim().eq_ignore_ascii_case("AT^CELLSCAN=STATE")
    }

    async fn handle_cell_scan_command(&self, command: &str) -> Option<AtCommandResponse> {
        if Self::is_cell_scan_state(command) {
            return Some(self.cell_scan_state().await);
        }
        if Self::is_cell_scan_abort(command) {
            return Some(self.abort_cell_scan().await);
        }
        if Self::is_cell_scan(command) {
            return Some(self.start_cell_scan(command).await);
        }
        None
    }

    async fn cell_scan_state(&self) -> AtCommandResponse {
        let scan = self.scan.lock().await;
        let (running, count) = (scan.running, scan.lines.len());
        drop(scan);
        if !running {
            return ok_response("^CELLSCAN: IDLE\r\nOK");
        }
        ok_response(&format!("^CELLSCAN: RUNNING,{count}\r\nOK"))
    }

    async fn start_cell_scan(&self, command: &str) -> AtCommandResponse {
        let mut scan = self.scan.lock().await;
        if scan.running {
            return err_response("扫频正在进行中，请先取消");
        }
        scan.running = true;
        scan.aborted = false;
        scan.lines.clear();
        drop(scan);

        // 后台异步执行扫频，让 RPC 读循环空出来接收打断命令。
        // 同时登记进 TaskManager，可获得 task_id / 状态 / 取消（AT^CELLSCAN=ABORT
        // 撤下 AT 打断字符串，取消则经由 CancellationToken 让任务体自行收尾）。
        let client = self.client.clone();
        let hub = self.hub.clone();
        let tasks = self.tasks.clone();
        let scan_state = self.scan.clone();
        // scan_timeout 恒为正：new() 取 DEFAULT，set_scan_timeout() 显式忽略零值，
        // 唯一外部来源 main.rs 传 config.scan_timeout，而 config 已按下限 10s 夹取。
        let timeout = self.scan_timeout;
        let ctx = self.ctx.clone();
        let command = command.trim().to_string();
        let tid = tasks
            .spawn_with_timeout("cellscan", timeout, move |cancel: tokio::sync::watch::Receiver<bool>| async move {
                run_cell_scan(client, hub, scan_state, ctx, cancel, command, timeout).await
            })
            .await;

        // 立刻应答，让前端的命令队列不被这条几分钟的命令堵住。
        ok_response(&format!("^CELLSCAN: STARTED {tid}\r\nOK"))
    }

    async fn scan_in_progress(&self) -> bool {
        self.scan.lock().await.running
    }

    async fn abort_cell_scan(&self) -> AtCommandResponse {
        // 全程持锁：扫频若在"判断还在跑"和"写打断字符串"之间正好结束，
        // abcd 就会插进下一条命令的数据流里。
        let mut scan = self.scan.lock().await;
        if !scan.running {
            return err_response("当前没有正在进行的扫频");
        }
        match self.client.interrupt(CELLSCAN_ABORT_TOKEN).await {
            Ok(()) => {
                scan.aborted = true;
                log_info!(Cat::Scan, "已下发扫频打断字符串");
                ok_response("OK")
            }
            Err(e) => err_response(&format!("打断扫频失败: {e}")),
        }
    }
}

async fn run_cell_scan(
    client: Arc<AtClient>,
    hub: Hub,
    scan_state: Arc<AsyncMutex<ScanState>>,
    ctx: tokio::sync::watch::Receiver<bool>,
    mut cancel: tokio::sync::watch::Receiver<bool>,
    command: String,
    timeout: Duration,
) -> Result<String, String> {
    log_info!(Cat::Scan, "开始扫频: {} (超时 {}s)", command, timeout.as_secs());

    // 扫频前断开蜂窝数据：模组在数据业务激活时拒绝 ^CELLSCAN（+CME ERROR: operation not allowed）。
    // scan_active 置位让 autodial_watchdog 暂停对账，避免它把「扫频导致的未就绪」误判为故障抢先重拨、
    // 与下方恢复逻辑争用 CID。prior 快照记录断连前的真实状态，结束后无条件恢复。
    client.set_scan_active(true);
    let prior = client.prepare_scan_data_plane(&ctx).await;

    let scan_state_stream = scan_state.clone();
    let hub_stream = hub.clone();
    let mut ctx_scan = ctx.clone();
    let long =
        client.send_long_command(
            &ctx,
            &command,
            timeout,
            Some(Box::new(move |line: String| {
                let line = line.trim().to_string();
                if !line.starts_with("^CELLSCAN:") {
                    return;
                }
                // 同步闭包内不能 await，也不能 blocking_lock（会在运行时 panic）。
                // 用 try_lock：拿不到锁就跳过本次推送，下一条 ^CELLSCAN 行会再触发。
                let Ok(mut scan) = scan_state_stream.try_lock() else {
                    return;
                };
                scan.lines.push(line.clone());
                let count = scan.lines.len();
                drop(scan);
                hub_stream.broadcast_json(
                    "cellscan",
                    serde_json::json!({ "state": "running", "cell": line, "count": count }),
                );
            })),
        );
    let outer = tokio::time::timeout(timeout + Duration::from_secs(10), long);
    let mut outer = std::pin::pin!(outer);

    let result = tokio::select! {
        r = &mut outer => r,
        // 任务取消（task_cancel）：撤下 AT 打断字符串，让模组尽早停止扫频。
        _ = cancel.changed() => {
            log_warn!(Cat::Scan, "扫频被取消，下发打断字符串");
            let _ = client.interrupt(CELLSCAN_ABORT_TOKEN).await;
            // 等待底层长命令收尾，尽量拿到已扫到的小区。
            outer.await
        }
        // 全局关闭：同样打断，避免扫频卡住优雅退出。
        _ = ctx_scan.changed() => {
            log_warn!(Cat::Scan, "服务退出，扫频中断");
            let _ = client.interrupt(CELLSCAN_ABORT_TOKEN).await;
            outer.await
        }
    };

    // running 必须无条件复位：万一出了意外还留着 true，
    // 之后所有 AT 命令都会被"正在扫频"挡住，只能重启服务才能恢复。
    // run_cell_scan 本身是异步任务，直接用 async lock（禁止 blocking_lock）。
    let mut scan = scan_state.lock().await;
    let lines = scan.lines.clone();
    let aborted = scan.aborted;
    scan.running = false;
    scan.aborted = false;
    scan.lines.clear();
    drop(scan);

    // 扫频结束（成功/失败/超时/取消均必经此处）：先复位扫频标志，再无条件恢复数据面。
    // 恢复失败仅记 WRN 日志，由 autodial_watchdog 周期对账兜底，不会长期断网。
    client.set_scan_active(false);
    client.restore_scan_data_plane(&ctx, &prior).await;

    let count = lines.len();
    match result {
        Ok(Ok(resp)) if !resp.has_error() => {
            let state = if aborted { "aborted" } else { "done" };
            log_info!(Cat::Scan, "扫频结束({}): 共 {} 个小区", state, count);
            hub.broadcast_json("cellscan", serde_json::json!({ "state": state, "lines": lines, "count": count }));
            Ok(format!("{state}:{}", count))
        }
        Ok(Ok(resp)) => {
            let text = resp.text();
            log_warn!(Cat::Scan, "扫频被模组拒绝: {}", text);
            hub.broadcast_json(
                "cellscan",
                serde_json::json!({ "state": "error", "error": text, "lines": lines, "count": count }),
            );
            Err(text)
        }
        Ok(Err(e)) => {
            log_warn!(Cat::Scan, "扫频失败: {}", e);
            hub.broadcast_json(
                "cellscan",
                serde_json::json!({ "state": "error", "error": e, "lines": lines, "count": count }),
            );
            Err(e)
        }
        Err(_) => {
            log_warn!(Cat::Scan, "扫频超时");
            hub.broadcast_json(
                "cellscan",
                serde_json::json!({ "state": "error", "error": "扫频超时", "lines": lines, "count": count }),
            );
            Err("扫频超时".to_string())
        }
    }
}

pub fn ok_response(data: &str) -> AtCommandResponse {
    AtCommandResponse { success: true, data: Some(data.to_string()), error: None, cause: None }
}

pub fn err_response(msg: &str) -> AtCommandResponse {
    AtCommandResponse {
        success: false,
        data: None,
        error: Some(msg.to_string()),
        cause: at_failure_cause(msg),
    }
}

/// 修补前端发来的 AT^SYSCFGEX：把频段参数重新加上引号，并补齐末尾两个空参数。
fn normalize_syscfgex(command: &str) -> String {
    if !command.starts_with("AT^SYSCFGEX") {
        return command.to_string();
    }
    let cleaned = command.replace(['\r', '\n'], "").replace("OK", "");
    if cleaned.contains(",\"\",\"\"") {
        let parts: Vec<&str> = cleaned.split(',').collect();
        if parts.len() >= 5 {
            let bands = parts[4].trim_matches('"');
            let head = parts[..4].join(",");
            return format!("{head},\"{bands}\",\"\",\"\"");
        }
    }
    cleaned
}

/// 按行读取，单行最多 max 字节。超限时标记 overlong 并排空该行剩余数据。
/// 返回 None 表示 EOF；Some((line, overlong)) 表示读到一行。
async fn read_line_limited<R>(reader: &mut BufReader<R>, max: usize) -> std::io::Result<Option<(String, bool)>>
where
    R: AsyncRead + Unpin,
{
    let mut raw: Vec<u8> = Vec::new();
    {
        let mut limited = (&mut *reader).take(max as u64);
        let n = limited.read_until(b'\n', &mut raw).await?;
        if n == 0 && raw.is_empty() {
            return Ok(None);
        }
    }
    let mut overlong = false;
    if raw.last() != Some(&b'\n') {
        // take 用尽仍未见换行：本行超长，排空剩余。
        // 排空也必须有上限：调用方拿到 overlong 后会直接断连，但恶意对端
        // 仍可在 RPC_READ_TIMEOUT 窗口内灌入数百 MB 无换行数据，无界 read_until
        // 会把 drain Vec 撑爆内存。这里只丢弃有限字节（调用方随即关闭连接）。
        if raw.len() >= max {
            overlong = true;
            let mut drain = Vec::new();
            let _ = (&mut *reader).take(max as u64).read_until(b'\n', &mut drain).await;
        }
    } else {
        raw.pop();
        if raw.last() == Some(&b'\r') {
            raw.pop();
        }
    }
    Ok(Some((String::from_utf8_lossy(&raw).into_owned(), overlong)))
}

/// 从（可能含前导杂散字符或多段 CR/LF 的）命令里取出 IMEI 写入目标。
///
/// 模组按 CR/LF 切分 AT 命令行、且容忍行首空白/杂散字符，因此必须逐段
/// trim 后匹配写入前缀——旧实现直接 `cmd.strip_prefix` 会被 `"\rAT^PHYNUM=IMEI,…"`
/// 或前导空格绕过（strip_prefix 失配即放行）。非写入命令返回 None。
fn imei_write_target(cmd: &str) -> Option<&str> {
    for segment in cmd.split(['\r', '\n']) {
        if let Some(rest) = segment.trim().strip_prefix("AT^PHYNUM=IMEI,") {
            return Some(rest.trim());
        }
    }
    None
}

/// IMEI 写入指令（`AT^PHYNUM=IMEI,<imei>`）的结构校验：
/// `<imei>` 必须是 15 位纯数字，且末位校验位通过 Luhn 算法
/// （左起第 2、4…14 位翻倍、超 9 减 9，全部求和被 10 整除）。
/// 非 IMEI 写入指令一律放行；返回 Err(原因) 时 RPC 层拒绝下发模组。
///
/// 逐段校验：命令里任何一段是非法 IMEI 写入都拒绝，防止前导字符或
/// `AT+CSQ\rAT^PHYNUM=IMEI,…` 这类多段拼接绕过单段 strip_prefix。
fn validate_imei_write(cmd: &str) -> Result<(), String> {
    for segment in cmd.split(['\r', '\n']) {
        let Some(rest) = segment.trim().strip_prefix("AT^PHYNUM=IMEI,") else {
            continue;
        };
        let imei = rest.trim();
        if imei.len() != 15 || !imei.bytes().all(|b| b.is_ascii_digit()) {
            return Err("须为 15 位数字".into());
        }
        // 全为数字已确认，`b - b'0'` 不会下溢
        let mut sum: u32 = 0;
        for (i, b) in imei.bytes().enumerate() {
            let mut d = (b - b'0') as u32;
            if i % 2 == 1 {
                d *= 2;
                if d > 9 {
                    d -= 9;
                }
            }
            sum += d;
        }
        if !sum.is_multiple_of(10) {
            return Err("末位校验位未通过 Luhn 校验".into());
        }
    }
    Ok(())
}

/// 从 AT 应答文本中提取第一个恰好连续 15 位的数字串（即 IMEI）。
/// 无匹配（如应答异常或为 16 位 IMEISV）时返回 None，调用方应放行不拦。
fn extract_imei15(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut run_start: Option<usize> = None;
    // 追加一个非数字哨兵，保证以数字结尾的串也能在循环内收尾
    for (i, b) in bytes.iter().copied().chain(std::iter::once(b' ')).enumerate() {
        if b.is_ascii_digit() {
            if run_start.is_none() {
                run_start = Some(i);
            }
        } else if let Some(s) = run_start {
            if i - s == 15 {
                return Some(text[s..i].to_string());
            }
            run_start = None;
        }
    }
    None
}

#[cfg(test)]
mod imei_write_guard_tests {
    use super::{extract_imei15, imei_write_target, validate_imei_write};

    #[test]
    fn 非写入指令不受影响() {
        assert!(validate_imei_write("AT+CSQ").is_ok());
        assert!(validate_imei_write("AT+CGSN").is_ok());
        assert!(validate_imei_write("AT^PHYNUM?").is_ok());
        assert!(validate_imei_write("AT^PHYNUM=IMEI").is_ok()); // 无逗号参数，不构成写入
    }

    #[test]
    fn 合法_imei_通过() {
        assert!(validate_imei_write("AT^PHYNUM=IMEI,490154203237518").is_ok());
        assert!(validate_imei_write("AT^PHYNUM=IMEI,862234051234567").is_ok());
        assert!(validate_imei_write("AT^PHYNUM=IMEI, 490154203237518 ").is_ok()); // 容忍首尾空白
    }

    #[test]
    fn 非法_格式拒绝() {
        assert!(validate_imei_write("AT^PHYNUM=IMEI,12345").is_err()); // 位数不足
        assert!(validate_imei_write("AT^PHYNUM=IMEI,1234567890123456").is_err()); // 超长
        assert!(validate_imei_write("AT^PHYNUM=IMEI,12345678901234a").is_err()); // 含非数字
        assert!(validate_imei_write("AT^PHYNUM=IMEI,").is_err()); // 空
    }

    #[test]
    fn 校验位错拒绝() {
        // 490154203237518 合法，末位改成 9 即非法
        assert!(validate_imei_write("AT^PHYNUM=IMEI,490154203237519").is_err());
        assert!(validate_imei_write("AT^PHYNUM=IMEI,123456789012345").is_err());
        assert!(validate_imei_write("AT^PHYNUM=IMEI,862234051234560").is_err());
    }

    #[test]
    fn 提取_imei15_常规应答() {
        assert_eq!(extract_imei15("862234051234567\r\nOK").as_deref(), Some("862234051234567"));
        assert_eq!(extract_imei15("862234051234567").as_deref(), Some("862234051234567")); // 无行尾
        assert_eq!(extract_imei15("AT+CGSN\n490154203237518\nOK").as_deref(), Some("490154203237518"));
    }

    #[test]
    fn 提取_imei15_异常应答返回_none() {
        assert_eq!(extract_imei15("ERROR"), None);
        assert_eq!(extract_imei15(""), None);
        assert_eq!(extract_imei15("12345678901234"), None); // 14 位
        assert_eq!(extract_imei15("8622340512345678"), None); // 16 位 IMEISV，无恰好 15 位段
    }

    #[test]
    fn 前导杂散字符不得绕过校验() {
        // 模组容忍行首 CR/空白，旧 strip_prefix 失配即放行 → 非法 IMEI 被写入。
        assert!(validate_imei_write("\rAT^PHYNUM=IMEI,123456789012345").is_err());
        assert!(validate_imei_write(" AT^PHYNUM=IMEI,12345").is_err());
        assert!(validate_imei_write("\r\nAT^PHYNUM=IMEI,490154203237519").is_err());
        // 合法值即便带前导字符也应放行
        assert!(validate_imei_write("\rAT^PHYNUM=IMEI,490154203237518").is_ok());
    }

    #[test]
    fn 多段拼接中的非法写入也被拒() {
        assert!(validate_imei_write("AT+CSQ\rAT^PHYNUM=IMEI,123456789012345").is_err());
        assert!(validate_imei_write("AT+CSQ\nAT^PHYNUM=IMEI,490154203237518").is_ok());
    }

    #[test]
    fn 写入目标提取容忍前导与多段() {
        assert_eq!(imei_write_target("\rAT^PHYNUM=IMEI, 490154203237518 "), Some("490154203237518"));
        assert_eq!(imei_write_target("AT+CSQ\rAT^PHYNUM=IMEI,862234051234567"), Some("862234051234567"));
        assert_eq!(imei_write_target("AT+CSQ"), None);
        assert_eq!(imei_write_target("AT^PHYNUM=IMEI"), None);
    }
}

#[cfg(test)]
mod at_failure_cause_tests {
    use super::{at_failure_cause, err_response};

    #[test]
    fn 排队与连接超时归为_timeout() {
        // at_queue 的排队预算耗尽、transport 的连接超时，都是「没等到响应」
        assert_eq!(
            at_failure_cause("等待空闲通道超时（10s）：模组正忙或正在重连，请稍后重试").as_deref(),
            Some("timeout")
        );
        assert_eq!(at_failure_cause("连接超时").as_deref(), Some("timeout"));
        assert_eq!(at_failure_cause("命令执行超时").as_deref(), Some("timeout"));
    }

    #[test]
    fn 非超时失败不给_cause() {
        // 这些交给前端按「AT ERROR / 后端报错」呈现，不能谎报超时
        assert_eq!(at_failure_cause("串口已断开"), None);
        assert_eq!(at_failure_cause("正在扫频，模组暂时无法响应其它命令，请先取消扫频"), None);
        assert_eq!(at_failure_cause(""), None);
    }

    #[test]
    fn 模组未连接归为_modem_offline() {
        // 无模组 / 串口探测失败 / 重连中：前端据此进入「未检测到模组」形态，
        // 不能当成 timeout 或普通 AT ERROR 反复重试。
        assert_eq!(at_failure_cause("AT 通道未连接").as_deref(), Some("modem-offline"));
        assert_eq!(
            at_failure_cause("未检测到模组：USB 模组未连接，或 AT 通道正在重连").as_deref(),
            Some("modem-offline")
        );
        assert_eq!(
            at_failure_cause("没有找到任何候选串口（已尝试 /dev/serial/by-id 与 ttyUSB/ttyACM/ttyAP/ttyS/ttyAMA）")
                .as_deref(),
            Some("modem-offline")
        );
        assert_eq!(at_failure_cause("候选串口都没有正常应答 AT").as_deref(), Some("modem-offline"));
    }

    #[test]
    fn 无模组快速失败应答结构稳定() {
        let r = super::modem_offline_response();
        assert!(!r.success);
        assert_eq!(r.cause.as_deref(), Some("modem-offline"));
        assert!(r.error.as_deref().unwrap_or("").contains("未检测到模组"));
        assert!(r.data.is_none());
    }

    #[test]
    fn err_response_自动带上超时分类() {
        let r = err_response("扫频超时");
        assert_eq!(r.cause.as_deref(), Some("timeout"));
        assert!(!r.success);
        assert_eq!(err_response("当前没有正在进行的扫频").cause, None);
    }
}

#[cfg(test)]
mod usb_scan_tests {
    use super::RpcServer;
    use crate::system::test_support::TempDir;

    fn device(
        root: &std::path::Path,
        name: &str,
        vendor: &str,
        product: &str,
        speed: &str,
        version: &str,
    ) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("idVendor"), vendor).unwrap();
        std::fs::write(d.join("product"), product).unwrap();
        std::fs::write(d.join("speed"), speed).unwrap();
        std::fs::write(d.join("version"), version).unwrap();
    }

    #[test]
    fn 跳过根集线器并按设备名排序取第一个() {
        let t = TempDir::new().unwrap();
        let root = t.path();
        // 故意逆序创建：实现若不排序，read_dir 常按创建顺序先命中 "2-2"
        device(root, "2-2", "abcd", "Other USB Device", "480", "2.00");
        device(root, "2-1", "2c7c", "MT5700M-CN", "5000", "3.00");
        device(root, "1-1", "1d6b", "xHCI Host Controller", "5000", "3.00");

        let got = RpcServer::scan_usb_module_at(root);
        assert_eq!(got["success"], true);
        assert_eq!(got["product"], "MT5700M-CN");
        assert_eq!(got["speed_mbps"], 5000);
        assert_eq!(got["version"], "3.00");
    }

    #[test]
    fn 只有根集线器时明确报未检测到() {
        let t = TempDir::new().unwrap();
        let root = t.path();
        device(root, "1-1", "1d6b", "xHCI Host Controller", "5000", "3.00");
        let got = RpcServer::scan_usb_module_at(root);
        assert_eq!(got["success"], false);
    }
}

#[cfg(test)]
mod imei_reject_shape_tests {
    use super::{imei_reject_result, RpcCallError};
    use serde_json::json;

    #[test]
    fn 单条与批量共用同一套字段() {
        let invalid = imei_reject_result(&RpcCallError {
            code: -32002,
            message: "IMEI 校验失败：长度不对".to_string(),
        });
        assert_eq!(invalid, json!({
            "success": false,
            "cause": "imei-invalid",
            "code": -32002,
            "error": "IMEI 校验失败：长度不对",
        }));

        let unchanged = imei_reject_result(&RpcCallError {
            code: -32003,
            message: "新 IMEI 与当前 IMEI 相同，无需修改".to_string(),
        });
        assert_eq!(unchanged["cause"], "imei-unchanged");
        assert_eq!(unchanged["code"], -32003);
        assert_eq!(unchanged["success"], false);
        // 前端 rpc.js 读的是 cause / error / success，多出的 code 是被忽略的字段，
        // 但两条路径必须同时具备它，避免回归成「一处有一处没有」。
        assert_eq!(invalid.as_object().unwrap().keys().collect::<Vec<_>>(),
                   unchanged.as_object().unwrap().keys().collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod rpc_line_guard_tests {
    use super::read_line_limited;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn 超长行排空有上限不会吞掉全部输入() {
        let max = 16usize;
        let total = 100_000u64;
        let data = vec![b'x'; total as usize]; // 全程无换行
        let mut reader = BufReader::new(std::io::Cursor::new(data));
        let (line, overlong) = read_line_limited(&mut reader, max).await.unwrap().unwrap();
        assert!(overlong);
        assert_eq!(line.len(), max);
        // 旧实现无界 read_until 会把 10 万字节全部吞进 drain；修复后初次
        // take(max) + 排空 take(max) 至多触发一次缓冲填充，游标远小于 total。
        assert!(reader.get_ref().position() < total);
    }

    #[tokio::test]
    async fn 正常行读取并去掉_crlf() {
        let mut reader = BufReader::new(std::io::Cursor::new(b"AT+CSQ\r\n".to_vec()));
        let (line, overlong) = read_line_limited(&mut reader, 8192).await.unwrap().unwrap();
        assert_eq!(line, "AT+CSQ");
        assert!(!overlong);
    }

    #[tokio::test]
    async fn eof_返回_none() {
        let mut reader = BufReader::new(std::io::Cursor::new(Vec::new()));
        assert!(read_line_limited(&mut reader, 8192).await.unwrap().is_none());
    }
}

#[cfg(test)]
mod event_bus_seq_tests {
    use super::EventBus;
    use std::sync::Arc;

    #[test]
    fn concurrent_push_keeps_seq_order_and_loses_nothing() {
        // 回归：seq 曾在锁外分配，并发入队顺序与 seq 错位后，
        // 前端 events(since) 按 seq>since 过滤会永久漏掉晚入队的小 seq 事件。
        let bus = Arc::new(EventBus::new(10_000));
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let bus = Arc::clone(&bus);
                std::thread::spawn(move || {
                    for i in 0..200 {
                        bus.push(serde_json::json!({ "t": t, "i": i }));
                    }
                })
            })
            .collect();
        for h in threads {
            h.join().unwrap();
        }
        let (seq, all) = bus.since(0);
        assert_eq!(seq, 1600);
        assert_eq!(all.len(), 1600, "并发 push 不得丢事件");
        {
            // 作用域限定：std Mutex 不可重入，持锁期间再调 since() 会自死锁
            let q = bus.events.lock().unwrap_or_else(|e| e.into_inner());
            let items: Vec<&(u64, serde_json::Value)> = q.iter().collect();
            for w in items.windows(2) {
                assert!(w[1].0 > w[0].0, "入队顺序必须与 seq 一致: {} -> {}", w[0].0, w[1].0);
            }
        }
        let (_, tail) = bus.since(800);
        assert_eq!(tail.len(), 800, "增量拉取不重不漏");
    }
}
