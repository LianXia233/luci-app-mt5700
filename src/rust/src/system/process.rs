// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 进程原语（Linux-only）：基于 `/proc` 扫描 + `libc::kill`，
//! 替代 `killall`/`pgrep` 外部命令，避免：
//! - `pgrep -f` 把包裹它的 shell 自己数进去（见规则 5w）；
//! - `killall` 按名字误杀同名的无关进程。
//!
//! 只在 `target_os = "linux"` 编译；其它平台本模块不存在。

use std::path::{Path, PathBuf};

/// 从 `/proc/<pid>` 读到的进程信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: i32,
    /// `/proc/<pid>/comm` 内容（进程名，内核可能截断到 15 字符）。
    pub comm: String,
    /// `/proc/<pid>/cmdline` 用空格还原后的命令行（可能为空）。
    pub cmdline: String,
}

/// 列出当前所有进程（遍历 `/proc` 下的数字目录）。
pub fn list_processes() -> std::io::Result<Vec<ProcInfo>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(pid) = name.parse::<i32>() else {
            continue;
        };
        let dir = Path::new("/proc").join(&*name);
        let comm = read_comm(&dir).unwrap_or_default();
        let cmdline = read_cmdline(&dir).unwrap_or_default();
        out.push(ProcInfo { pid, comm, cmdline });
    }
    Ok(out)
}

/// 按进程名（`comm` 精确匹配）查找 pid 列表，排除当前进程自身。
pub fn find_by_name(name: &str) -> std::io::Result<Vec<i32>> {
    let self_pid = std::process::id() as i32;
    let procs = list_processes()?;
    Ok(procs
        .into_iter()
        .filter(|p| p.pid != self_pid && p.comm == name)
        .map(|p| p.pid)
        .collect())
}

/// 向指定 pid 发信号（`signal` 为 0 时仅检测进程是否存在、不发送信号）。
pub fn kill(pid: i32, signal: i32) -> std::io::Result<()> {
    let rc = unsafe { libc::kill(pid, signal) };
    if rc < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// 按名字找到所有匹配进程并发送信号，返回成功发送的数量。排除自身。
pub fn kill_by_name(name: &str, signal: i32) -> std::io::Result<usize> {
    let pids = find_by_name(name)?;
    let mut sent = 0;
    for pid in pids {
        if kill(pid, signal).is_ok() {
            sent += 1;
        }
    }
    Ok(sent)
}


/// 按可执行文件路径精确匹配并发送信号，返回成功发送的数量。
///
/// 对齐 init.d `kill_prog_processes`：读 `/proc/<pid>/exe` 的实际目标，而不是
/// `comm`——脚本自身的 comm 也是 `mt5700d`，按名字杀会连执行它的 shell 一起
/// 命中（`killall` 的经典陷阱）。升级覆盖二进制后旧进程的链接会带
/// ` (deleted)` 后缀，比较前去掉，否则会漏杀仍在跑旧 inode 的实例。
///
/// 排除当前进程自身；`/proc` 读取失败或单个 pid 不可读时跳过，不中断扫描。
pub fn kill_by_exe(exe_path: &str, signal: i32) -> std::io::Result<usize> {
    let self_pid = std::process::id() as i32;
    let mut sent = 0;
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        let name = entry.file_name();
        let Ok(pid) = name.to_string_lossy().parse::<i32>() else {
            continue;
        };
        if pid == self_pid {
            continue;
        }
        let Ok(target) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
            continue;
        };
        let target = target.to_string_lossy();
        let target = target.strip_suffix(" (deleted)").unwrap_or(&target);
        if target == exe_path && kill(pid, signal).is_ok() {
            sent += 1;
        }
    }
    Ok(sent)
}

fn read_comm(proc_dir: &Path) -> std::io::Result<String> {
    let raw = std::fs::read_to_string(proc_dir.join("comm"))?;
    Ok(raw.trim_end_matches('\n').to_string())
}

fn read_cmdline(proc_dir: &Path) -> std::io::Result<String> {
    let raw = std::fs::read(proc_dir.join("cmdline"))?;
    // cmdline 以 NUL 分隔各参数，末尾也可能有 NUL；还原成空格分隔。
    let parts: Vec<&str> = raw
        .split(|&b| b == 0)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(parts.join(" "))
}

#[allow(dead_code)]
fn _proc_path(pid: i32) -> PathBuf {
    Path::new("/proc").join(pid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_includes_self() {
        let self_pid = std::process::id() as i32;
        let procs = list_processes().unwrap();
        assert!(procs.iter().any(|p| p.pid == self_pid));
    }

    #[test]
    fn find_by_name_self_is_excluded() {
        let self_pid = std::process::id() as i32;
        let procs = list_processes().unwrap();
        let me = procs.iter().find(|p| p.pid == self_pid).unwrap();
        let found = find_by_name(&me.comm).unwrap();
        // 自身必须被排除
        assert!(!found.contains(&self_pid));
    }

    #[test]
    fn find_by_name_nonexistent_returns_empty() {
        let found = find_by_name("mt5700d-definitely-not-running-xyz").unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn kill_zero_checks_existence() {
        let self_pid = std::process::id() as i32;
        // 信号 0：自身存在 → Ok
        assert!(kill(self_pid, 0).is_ok());
        // 不存在的 pid → Err(NotFound) 或 Err(Permission)，总之是 Err
        assert!(kill(999_999_999, 0).is_err());
    }

    #[test]
    fn kill_by_exe_skips_self() {
        // 当前测试进程的 exe 就是测试二进制；函数必须排除自身，返回 0 且仍存活。
        let exe = std::fs::read_link("/proc/self/exe")
            .expect("read self exe")
            .to_string_lossy()
            .to_string();
        assert_eq!(kill_by_exe(&exe, 0).unwrap(), 0);
    }

    #[test]
    fn kill_by_exe_compares_stripped_deleted_suffix() {
        assert_eq!(
            "/usr/bin/mt5700d (deleted)".strip_suffix(" (deleted)"),
            Some("/usr/bin/mt5700d")
        );
    }
}
