//! 全局同步 HTTP 客户端（ureq 3）单例。
//!
//! - 单例 [`ureq::Agent`]：连接池 + keep-alive（扫码轮询 2s 一次等高频场景
//!   不再反复做 TLS 握手），统一 10s 全局超时（等价 ureq 2 每请求 `.timeout()`）；
//! - `http_status_as_error(false)`：非 2xx 以 `Ok(resp)` 返回，调用方自行检查
//!   `resp.status()`——QQ/企业微信的业务错误码在响应体里，需要读错误响应；
//! - TLS：`rustls-no-provider` + 进程级默认 [`rustls::crypto::ring`] provider
//!   （纯 Rust + 汇编，无 C/cmake 依赖，交叉编译 Cortex-A53 与既有约束一致），
//!   tokio-tungstenite 的 wss 握手共用同一 provider。

use std::sync::OnceLock;
use std::time::Duration;

/// 全局共享 Agent。所有同步 HTTP 调用走这里，保证连接复用与超时口径一致。
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build()
            .into()
    })
}

/// 安装进程级 rustls ring provider。必须在首个 TLS 连接（含 tokio-tungstenite
/// 的 wss）之前调用；重复调用安全。失败（已被其他 provider 占用）仅静默忽略，
/// 后续 rustls 会用已装的默认 provider。
pub fn install_tls_provider() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        // ring 无 PQC 支持（deprecation 提示），但它是当前依赖图里唯一
        // 纯 Rust + 汇编的 provider；aws-lc-rs 带 C/cmake 构建依赖，不采用。
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}
