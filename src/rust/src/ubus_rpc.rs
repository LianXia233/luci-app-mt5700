// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 把 [`RpcServer`] 注册为 ubus 对象 `mt5700d`（仅 Linux）。
//!
//! # 线程模型
//!
//! ubus 连接是同步阻塞 IO，放在专用的 `ubus-rpc` 线程里。该线程只负责：
//!
//! 1. 接收 INVOKE，立即把请求投递给 Tokio 运行时（不等待业务完成）；
//! 2. 从应答通道取出已完成的请求，通过同一连接回 DATA + STATUS。
//!
//! 业务 handler 全部在 Tokio 任务里执行，AT 队列/短信长事务不会卡住收包，
//! 因此多个 ubus 调用可以并发到达、按各自耗时完成（与 TCP 每连接独立任务一致）。
//!
//! # 生命周期
//!
//! 连接断开时丢弃当前连接并按指数退避重连、重新注册对象。退出标志由
//! `watch` 通道通知；线程用 `poll` 等待可读，每 200 ms 检查一次退出，
//! 不会在阻塞 read 上无法结束。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokio::sync::mpsc;

use crate::rpcserver::RpcServer;
use crate::system::ubus::{
    blob_params, json_reply, rpc_method_specs, Backoff, OwnedRequest, UbusError, UbusServer,
};
use crate::{log_debug, log_info, log_warn};

/// 轮询间隔：决定服务停止时线程最多多久能退出。
const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// 重连尝试之间的最长退避。
const RECONNECT_MAX_DELAY: Duration = Duration::from_secs(5);
/// 同时在途的 ubus 调用上限。旧 TCP 通道靠 ucode 的熔断与 `nc` 硬超时限流，
/// ubus 通道必须自带上限：AT 事务卡住时不能无限堆积 Tokio 任务与无界应答。
const MAX_INFLIGHT: usize = 32;
/// 与 ucode `mt5700.uc` 的调用预算对齐：普通 15s / 批量 18s / 短信 72s。
/// 后端单条普通 AT 外层预算 13s、语义短信 send/purge/power 外层 70s，
/// 通道必须比后端大，让后端先出权威结论（旧值 12s/50s 会提前掐断）。
/// 注意 ucode `conn.call` 的底层超时来自 `ubus.connect()` 连接参数（默认 30s），
/// 因此手动锁频不能照搬短信的 72s：它必须把内部事务预算压进 30s 窗口。
/// 长耗时操作（如扫频）应走 `task_*` 异步接口，不能让 ubus 调用无限挂起。
const RPC_TIMEOUT: Duration = Duration::from_secs(15);
const BATCH_TIMEOUT: Duration = Duration::from_secs(18);
const SMS_TIMEOUT: Duration = Duration::from_secs(72);
/// 手动锁频原子事务外层预算 28s：略大于内部目标总预算 [`crate::rf::LOCK_TOTAL_BUDGET`]
/// （26s = 正常 13s + 恢复保留 13s），让后端先出权威结论；同时小于 ucode
/// `ubus.connect()` 默认 30s 超时与 uhttpd 默认 60s `script_timeout`。
/// 即使极端异常导致本外层 28s 超时先触发，`rf::apply_lock_transaction` 内部
/// 托管任务也只会 detach 而不会被中止，`restore_radio` 仍会跑完把模组恢复回 CFUN=1。
const LOCK_TIMEOUT: Duration = Duration::from_secs(28);

fn call_timeout(method: &str) -> Duration {
    match method {
        "sms" => SMS_TIMEOUT,
        "lock_freq" => LOCK_TIMEOUT,
        "batch" => BATCH_TIMEOUT,
        _ => RPC_TIMEOUT,
    }
}

/// 在途计数（用原子量而非 Semaphore，便于在同步收包线程里直接「满了就拒绝」，
/// 不把请求先排队成无限堆积的任务）。
#[derive(Default)]
struct Inflight(Arc<std::sync::atomic::AtomicUsize>);

impl Inflight {
    /// 尝试占用一个名额；已满返回 `false`。
    fn try_enter(&self) -> bool {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_INFLIGHT).then_some(n + 1)
            })
            .is_ok()
    }

    /// 返回一个 RAII 名额，任务结束/被取消时自动释放。
    fn guard(&self) -> InflightGuard {
        InflightGuard(Arc::clone(&self.0))
    }
}

struct InflightGuard(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for InflightGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// 已完成、等待 ubus 线程回包的应答。
struct Reply {
    /// 连接代次：断线重连后，旧连接上的任务应答必须丢弃。
    generation: u64,
    header: ::ubus::UbusMsgHeader,
    outcome: Result<serde_json::Value, crate::rpcserver::RpcCallError>,
}

/// 连续失败时的日志节流：非 OpenWrt 宿主（CI / e2e / 开发机）没有 ubusd，
/// 注册会按 200 ms → 5 s 周期反复失败；每次都打 warn 会把日志刷成噪声，
/// 还会污染 `logs` RPC 的返回内容。只有「恢复后再次失败」才重新打一条 warn。
#[derive(Default)]
struct FailureLog {
    logged: bool,
}

impl FailureLog {
    /// 记录一次失败，返回是否应打 warn；连续失败降为 debug。
    fn failure(&mut self) -> bool {
        if self.logged {
            false
        } else {
            self.logged = true;
            true
        }
    }

    /// 成功注册/连接恢复后复位。
    fn recovered(&mut self) {
        self.logged = false;
    }
}

/// ubus RPC 服务句柄；`Drop` 通知线程退出并 join。
pub struct UbusRpcService {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl UbusRpcService {
    /// 启动 ubus RPC 服务。ubusd 尚不可达时不视为致命错误：
    /// 后台线程会持续重试，直到 ctx 结束。
    pub fn spawn(rpc: Arc<RpcServer>, mut ctx: tokio::sync::watch::Receiver<bool>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        // 必须在进入 std::thread 之前取 Handle：新线程没有 Tokio 运行时上下文。
        let runtime = tokio::runtime::Handle::current();
        let join = thread::Builder::new()
            .name("ubus-rpc".to_string())
            .spawn(move || {
                let (reply_tx, mut reply_rx) = mpsc::unbounded_channel::<Reply>();
                let mut backoff = Backoff::new(Duration::from_millis(200), RECONNECT_MAX_DELAY);
                let mut generation = 0u64;
                let mut failure_log = FailureLog::default();
                let inflight = Inflight::default();
                loop {
                    if *ctx.borrow_and_update() {
                        break;
                    }
                    if thread_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let methods = rpc_method_specs();
                    match UbusServer::register(crate::system::ubus::socket_path(), &methods) {
                        Ok(mut server) => {
                            generation = generation.wrapping_add(1);
                            failure_log.recovered();
                            log_info!("ubus RPC: 已注册对象 {}", crate::system::ubus::SERVICE_OBJECT);
                            match serve_connection(
                                &mut server,
                                ConnectionCtx {
                                    generation,
                                    rpc: &rpc,
                                    runtime: &runtime,
                                    ctx: &ctx,
                                    stop: &thread_stop,
                                    reply_tx: reply_tx.clone(),
                                    reply_rx: &mut reply_rx,
                                    inflight: &inflight,
                                },
                            ) {
                                Ok(()) => break,
                                Err(err) => {
                                    if failure_log.failure() {
                                        log_warn!("ubus RPC 连接中断: {err}，将自动重连");
                                    } else {
                                        log_debug!("ubus RPC 连接仍不可用，继续重连: {err}");
                                    }
                                }
                            }
                            // 成功注册过说明 ubusd 可达，断线后的首次重连不必再等
                            // 多个失败周期；下一次注册失败会继续退避。
                            backoff.reset();
                        }
                        Err(err) => {
                            if failure_log.failure() {
                                log_warn!("ubus RPC 注册失败: {err}，稍后重试");
                            } else {
                                log_debug!("ubus RPC 注册仍失败，继续重试: {err}");
                            }
                        }
                    }
                    wait_reconnect(&thread_stop, &mut ctx, &mut backoff);
                }
                log_info!("ubus RPC 线程已退出");
            })
            .expect("spawn ubus-rpc 线程");
        Self {
            stop,
            join: Some(join),
        }
    }

    /// 停止服务并等待线程结束。
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for UbusRpcService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 一条连接的运行上下文（避免在多个函数间传递过长参数列表）。
struct ConnectionCtx<'a> {
    generation: u64,
    rpc: &'a Arc<RpcServer>,
    runtime: &'a tokio::runtime::Handle,
    ctx: &'a tokio::sync::watch::Receiver<bool>,
    stop: &'a AtomicBool,
    reply_tx: mpsc::UnboundedSender<Reply>,
    reply_rx: &'a mut mpsc::UnboundedReceiver<Reply>,
    inflight: &'a Inflight,
}

/// 在一条已注册连接上循环收包与回包。
///
/// 返回 `Ok(())` 表示收到退出信号；`Err` 表示连接错误，需要重连。
fn serve_connection(
    server: &mut UbusServer,
    cx: ConnectionCtx<'_>,
) -> Result<(), UbusError> {
    loop {
        if cx.stop.load(Ordering::Acquire) || *cx.ctx.borrow() {
            return Ok(());
        }
        // 先回已完成的请求，避免业务很快时应答在通道里积压。
        while let Ok(reply) = cx.reply_rx.try_recv() {
            // 上一条连接上的旧请求即使现在才完成，也不能写到新连接：
            // header.sequence/peer 只对原连接有意义。
            if reply.generation == cx.generation {
                send_reply(server, reply)?;
            }
        }
        let readable = server.wait_readable(POLL_INTERVAL)?;
        if !readable {
            continue;
        }
        let Some(req) = server.recv_request()? else {
            continue;
        };
        let header = req.header;
        let no_reply = req.no_reply;
        let reply_tx = if no_reply {
            None
        } else {
            Some(cx.reply_tx.clone())
        };
        let accepted = dispatch(
            cx.rpc,
            cx.runtime,
            cx.generation,
            req,
            reply_tx,
            cx.inflight,
        );
        if !accepted && !no_reply {
            // 满负载时立即回结构化错误，而不是让调用方无限等待。
            send_reply(
                server,
                Reply {
                    generation: cx.generation,
                    header,
                    outcome: Err(crate::rpcserver::RpcCallError {
                        code: -32000,
                        message: "ubus 服务繁忙，请稍后重试".to_string(),
                    }),
                },
            )?;
        }
    }
}

/// 把一条请求交给 Tokio；任务结束后把结果送回 ubus 线程。
///
/// 返回 `false` 表示在途已满、请求被拒绝（调用方直接回结构化错误）。
/// 业务侧有超时预算，超时只丢弃应答、不重试业务（AT 队列自身有超时，
/// 重放一次非幂等的 AT 写入比超时更危险）。
fn dispatch(
    rpc: &Arc<RpcServer>,
    runtime: &tokio::runtime::Handle,
    generation: u64,
    req: OwnedRequest,
    reply_tx: Option<mpsc::UnboundedSender<Reply>>,
    inflight: &Inflight,
) -> bool {
    if !inflight.try_enter() {
        return false;
    }
    let guard = inflight.guard();
    let rpc = Arc::clone(rpc);
    let timeout = call_timeout(&req.method);
    runtime.spawn(async move {
        let _guard = guard; // 名额随任务生命周期释放（含任务被取消）
        let header = req.header;
        let method = req.method.clone();
        let outcome = match blob_params(&req.data) {
            Ok(params) => match tokio::time::timeout(timeout, rpc.dispatch_call(&method, params)).await {
                Ok(result) => result,
                Err(_) => {
                    log_debug!("ubus RPC 调用超时 (method={method}, budget={timeout:?})");
                    Err(crate::rpcserver::RpcCallError {
                        code: -32000,
                        message: format!("RPC 调用超时（{method}）"),
                    })
                }
            },
            Err(err) => Err(crate::rpcserver::RpcCallError {
                code: -32700,
                message: format!("解析 ubus 参数失败: {err}"),
            }),
        };
        if let Some(tx) = reply_tx {
            let _ = tx.send(Reply {
                generation,
                header,
                outcome,
            });
        }
    });
    true
}

/// 编码并发送一条应答。
fn send_reply(server: &mut UbusServer, reply: Reply) -> Result<(), UbusError> {
    match reply.outcome {
        Ok(value) => {
            let data = json_reply(&value)?;
            server.reply_data(reply.header, &data)?;
            server.reply_status(reply.header, ::ubus::UbusStatus::OK)?;
        }
        Err(err) => {
            log_debug!("ubus RPC 调用失败 (code={}): {}", err.code, err.message);
            // 不用非零 STATUS：libubus/ucode 在错误状态下可能丢弃 DATA，
            // 前端就只剩一句笼统的“调用失败”。改为 STATUS(OK) + 与 TCP
            // JSON-RPC 错误等价的扁平对象，ucode 侧可直接沿用 shapeReply 的
            // 错误搬运逻辑；认证仍然在 dispatch_call 内强制执行。
            let payload = serde_json::json!({
                "success": false,
                "cause": "backend-error",
                "code": err.code,
                "error": err.message,
            });
            let data = json_reply(&payload)?;
            server.reply_data(reply.header, &data)?;
            server.reply_status(reply.header, ::ubus::UbusStatus::OK)?;
        }
    }
    Ok(())
}

/// 断线后的可中断等待：ctx 结束或 stop 置位立即返回。
fn wait_reconnect(
    stop: &AtomicBool,
    ctx: &mut tokio::sync::watch::Receiver<bool>,
    backoff: &mut Backoff,
) {
    let delay = backoff.next_delay().min(RECONNECT_MAX_DELAY);
    let mut left = delay;
    while !left.is_zero() {
        if stop.load(Ordering::Acquire) || *ctx.borrow_and_update() {
            return;
        }
        let step = left.min(Duration::from_millis(100));
        thread::sleep(step);
        left = left.saturating_sub(step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `send_reply` 需要真实连接才能验证写入；这里只验证错误对象的 JSON 形状，
    /// 把「ubus 非零状态会丢掉错误文本」的决策固定成可回归断言。
    #[test]
    fn error_payload_keeps_message_and_code() {
        let err = crate::rpcserver::RpcCallError {
            code: -32001,
            message: "认证失败".to_string(),
        };
        let payload = serde_json::json!({
            "success": false,
            "cause": "backend-error",
            "code": err.code,
            "error": err.message,
        });
        assert_eq!(payload["success"], false);
        assert_eq!(payload["cause"], "backend-error");
        assert_eq!(payload["code"], -32001);
        assert_eq!(payload["error"], "认证失败");

        // 该 JSON 必须能编码成 ubus blob（字符串中文不丢失）。
        let bytes = json_reply(&payload).expect("encode");
        let back = blob_params(&bytes).expect("decode");
        assert_eq!(back, payload);
    }

    #[test]
    fn failure_log_only_warns_once_until_recovered() {
        let mut log = FailureLog::default();
        assert!(log.failure(), "首次失败应打 warn");
        assert!(!log.failure(), "连续失败应降为 debug");
        assert!(!log.failure());
        log.recovered();
        assert!(log.failure(), "恢复后再次失败应重新打 warn");
    }

    #[test]
    fn timeout_budget_matches_ucode_channel() {
        // 与 mt5700.uc 的 RPCCALL_TIMEOUT_SEC / BATCH_RPC_TIMEOUT_SEC /
        // SMS_ACTION_TIMEOUT 最坏档对齐，避免两条通道给出不同的超时体验。
        assert_eq!(call_timeout("at"), Duration::from_secs(15));
        assert_eq!(call_timeout("batch"), Duration::from_secs(18));
        assert_eq!(call_timeout("sms"), Duration::from_secs(72));
        assert_eq!(call_timeout("lock_freq"), LOCK_TIMEOUT);
        assert!(call_timeout("lock_freq") > crate::rf::LOCK_TOTAL_BUDGET,
            "ubus 外层预算必须大于内部目标预算，让后端先出权威结论");
        assert!(call_timeout("lock_freq") < Duration::from_secs(30),
            "必须小于 ucode ubus.connect() 默认 30s 超时（也远小于 uhttpd 60s script_timeout）");
        assert_eq!(call_timeout("task_status"), Duration::from_secs(15));
    }

    #[test]
    fn inflight_limit_rejects_and_releases() {
        let inflight = Inflight::default();
        let mut guards = Vec::new();
        for _ in 0..MAX_INFLIGHT {
            assert!(inflight.try_enter());
            guards.push(inflight.guard());
        }
        assert!(!inflight.try_enter(), "达到上限后必须拒绝新请求");
        drop(guards);
        assert!(inflight.try_enter(), "名额释放后应重新接受请求");
        drop(inflight.guard());
    }
}
