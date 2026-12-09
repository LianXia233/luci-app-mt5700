// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 统一系统抽象层。
//!
//! 业务模块一律通过本层访问系统资源，禁止在各业务模块散落 `std::fs` /
//! `std::process::Command` / 阻塞 syscall 的裸调用（见 AGENTS.md）。
//! 子模块按平台条件编译：`process` 依赖 `/proc`，仅 Linux 可用。

#![allow(dead_code)] // 骨架阶段：API 已就绪，业务调用方在后续任务接入

pub mod filesystem;
pub mod logging;
pub mod network;
pub mod serial;
pub mod uci;

#[cfg(target_os = "linux")]
pub mod process;

#[cfg(target_os = "linux")]
pub mod route;

#[cfg(target_os = "linux")]
pub mod uevent;

#[cfg(target_os = "linux")]
pub mod ubus;

#[cfg(target_os = "linux")]
pub mod firewall;

#[cfg(target_os = "linux")]
pub mod usbserial;

#[cfg(test)]
pub mod test_support {
    //! 跨平台测试支撑：临时目录（不依赖 tempfile crate）。
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// 测试用临时目录：`Drop` 时递归删除。路径在系统 temp 下，唯一命名。
    pub struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        pub fn new() -> std::io::Result<Self> {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let unique = format!("mt5700d-test-{}-{}-{}", std::process::id(), n, nanos);
            let path = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&path)?;
            Ok(Self { path })
        }

        pub fn path(&self) -> &Path {
            &self.path
        }

        pub fn join(&self, p: impl AsRef<Path>) -> PathBuf {
            self.path.join(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
