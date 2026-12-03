// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! syslog 门面：unix 上通过 `libc::syslog` 直接写入系统日志，
//! 非 unix（如 Windows 本地开发）走 no-op，保证跨平台编译与测试。
//!
//! 与现有 [`crate::logger`] 的关系：后者负责环形缓冲 + 插件文件 +
//! stderr（经 procd/logd 间接进 syslog）的分级分流；本模块提供
//! "直接写 syslog" 的能力，供需要绕过分级、确保落进 logread 的场景
//! （如迁移后替代 Shell 侧的 `logger` 调用）使用。两者互补，不重复。

#[cfg(unix)]
use std::ffi::CString;

/// syslog 优先级。数值与 syslog(3) 一致。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Priority {
    Error = 3,
    Warning = 4,
    Info = 6,
    Debug = 7,
}

/// 写一条 syslog。非 unix 平台为 no-op。
pub fn syslog(priority: Priority, msg: &str) {
    #[cfg(unix)]
    {
        write_syslog(priority as libc::c_int, msg);
    }
    #[cfg(not(unix))]
    {
        let _ = (priority, msg);
    }
}

#[cfg(unix)]
fn write_syslog(priority: libc::c_int, msg: &str) {
    let c_msg = match CString::new(msg) {
        Ok(c) => c,
        Err(_) => return, // 含 NUL，无法写 syslog；直接丢弃
    };
    let fmt = b"%s\0";
    unsafe {
        libc::syslog(
            priority,
            fmt.as_ptr() as *const libc::c_char,
            c_msg.as_ptr(),
        );
    }
}

/// 打开 syslog 连接并设置标识/选项/设施。非 unix 为 no-op。
///
/// - `ident`：日志前缀（通常是进程名）。
/// - `option`：`libc::LOG_PID` 等的位或。
/// - `facility`：`libc::LOG_DAEMON` 等。
pub fn openlog(ident: &str, option: i32, facility: i32) {
    #[cfg(unix)]
    {
        let c_ident = match CString::new(ident) {
            Ok(c) => c,
            Err(_) => return,
        };
        unsafe {
            libc::openlog(c_ident.as_ptr(), option as libc::c_int, facility as libc::c_int);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (ident, option, facility);
    }
}

/// 关闭 syslog 连接。非 unix 为 no-op。
pub fn closelog() {
    #[cfg(unix)]
    {
        unsafe { libc::closelog() };
    }
}

/// RAII 守卫：构造时 `openlog`，丢弃时 `closelog`。
pub struct SyslogGuard;

impl SyslogGuard {
    pub fn new(ident: &str, option: i32, facility: i32) -> Self {
        openlog(ident, option, facility);
        Self
    }
}

impl Drop for SyslogGuard {
    fn drop(&mut self) {
        closelog();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 跨平台：API 不 panic（非 unix 走 no-op；unix 调用 libc 但无返回值可断）。
    #[test]
    fn syslog_does_not_panic() {
        syslog(Priority::Debug, "mt5700d system::logging test");
        syslog(Priority::Info, "info line");
        syslog(Priority::Warning, "warn line");
        syslog(Priority::Error, "err line");
    }

    #[test]
    fn syslog_with_nul_is_dropped_not_panic() {
        // 含 NUL 的消息在 unix 上会被 CString 拒绝而丢弃，不应 panic
        syslog(Priority::Info, "a\0b");
    }

    #[test]
    fn open_close_guard_no_panic() {
        let _g = SyslogGuard::new("mt5700d-test", 0, 0);
        syslog(Priority::Info, "under guard");
        drop(_g);
        // 再次调用也应安全
        syslog(Priority::Info, "after drop");
    }

    #[test]
    fn priority_values_match_syslog_constants() {
        assert_eq!(Priority::Error as i32, 3);
        assert_eq!(Priority::Warning as i32, 4);
        assert_eq!(Priority::Info as i32, 6);
        assert_eq!(Priority::Debug as i32, 7);
    }
}
