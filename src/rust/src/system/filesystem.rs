// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 文件系统原语：读写、目录、符号链接、权限、存在性、原子替换、备份恢复。
//!
//! 全部基于 `std::fs`，不引入额外 crate。原子替换参照
//! [`crate::sms_store`] 的 `write_atomic`（同目录临时文件 + rename），
//! 失败时清理临时文件，保证目标要么是旧内容要么是新内容，不会留下半写文件。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 读文件为字符串；文件不存在或读失败返回错误。
pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

/// 读文件为字节切片。
pub fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// 非原子写入：直接覆盖目标。仅用于临时文件或不要求一致性的场景；
/// 配置/状态文件一律用 [`atomic_write`]。
pub fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, data)
}

/// 原子替换目标文件内容：先在同目录写临时文件，`fsync` 后 rename 覆盖。
///
/// 保证：失败时目标保持原内容不变，临时文件被清理；成功时目标为新内容。
/// 目标已存在时**保留其权限位**（对齐 libuci 提交配置前保留原 mode 的行为），
/// 防止 rename 用新建文件的 0644 覆盖用户收紧过的 0600。
/// 父目录必须已存在且可写。
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = unique_tmp_path(path);
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        // 尽力刷盘；失败不致命（rename 仍是原子的，只是断电窗口略大）。
        let _ = f.sync_all();
        #[cfg(unix)]
        {
            if let Ok(meta) = std::fs::metadata(path) {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o7777;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode));
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        }),
        // 写失败同样要清理临时文件，避免磁盘满时在配置目录里堆积 .tmp。
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// 原地写回已存在的文件（不 rename、不换 inode）。
///
/// UCI 提交必须与 libuci 的 flock 协议共用同一个 inode：若用「临时文件 +
/// rename」，锁仍挂在旧 inode 上，后来者锁旧 inode、写新 inode，互斥就失效了。
/// 这里先把新内容完整写入，再 `set_len` 截掉旧文件尾部；失败时尽力用
/// `rollback` 恢复原内容，避免故障态留下半写配置。权限位天然保留。
pub fn write_in_place(path: &Path, data: &[u8], rollback: Option<&[u8]>) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).open(path)?;
        f.seek(SeekFrom::Start(0))?;
        f.write_all(data)?;
        f.set_len(data.len() as u64)?;
        let _ = f.sync_all();
        Ok(())
    })();
    if result.is_err() {
        if let Some(old) = rollback {
            let _ = std::fs::write(path, old);
        }
    }
    result
}

/// 把已存在的文件截断为 0（不删除、不换 inode），对齐 libuci 对增量文件
/// `ftruncate(0)` 的清理语义；删除会让其它进程已打开的锁 fd 指向 unlinked inode。
pub fn truncate_in_place(path: &Path) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.set_len(0)?;
    let _ = f.sync_all();
    Ok(())
}

/// 配置文件的 advisory 排它锁（`flock(2)`）。
///
/// unix 上打开文件并持 `LOCK_EX` 到 `Drop`；非 unix 平台是不持锁的占位实现
/// （锁协议只用于与真实 uci/LuCI 进程并发，那些路径只在 Linux 上存在）。
/// `rename` 替换 inode 后锁仍挂在旧 inode 上，这是「flock + rename」协议的
/// 固有窄窗口，libuci 同样如此；关键是双方都按同一协议锁同一文件。
#[derive(Debug)]
pub struct FileLock {
    #[cfg(unix)]
    file: std::fs::File,
}

impl FileLock {
    /// 打开 `path` 并加排它锁；`create` 为真且文件不存在时创建。
    pub fn exclusive(path: &Path, create: bool) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true).write(true).create(create);
            let file = opts.open(path)?;
            // SAFETY: flock 只作用于本进程刚打开的 fd；失败时 fd 随 file drop 关闭。
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self { file })
        }
        #[cfg(not(unix))]
        {
            // 非 unix 没有 flock，但仍要模拟 `create=true` 的文件创建语义：
            // Uci::commit 会无条件 truncate 增量文件，若不创建会报 NotFound。
            if create {
                std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(path)?;
            }
            let _ = path;
            Ok(Self {})
        }
    }

    /// 尝试加排它锁（`LOCK_NB`），已被占用时返回 `WouldBlock`。测试与
    /// 「锁是否存在」探测用。
    pub fn try_exclusive(path: &Path, create: bool) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true).write(true).create(create);
            let file = opts.open(path)?;
            // SAFETY: 同 [`FileLock::exclusive`]。
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self { file })
        }
        #[cfg(not(unix))]
        {
            // 非 unix 没有 flock，但仍要模拟 `create=true` 的文件创建语义：
            // Uci::commit 会无条件 truncate 增量文件，若不创建会报 NotFound。
            if create {
                std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(path)?;
            }
            let _ = path;
            Ok(Self {})
        }
    }
}

#[cfg(unix)]
impl Drop for FileLock {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        // SAFETY: 解锁自己持有的 fd；失败时关闭 fd 也会释放锁。
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

/// 路径存在（文件或目录）。
pub fn exists(path: &Path) -> bool {
    path.exists()
}

/// 递归创建目录（含所有不存在的父目录）。
pub fn create_dir_all(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// 删除文件。
pub fn remove_file(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

/// 递归删除目录。
pub fn remove_dir_all(path: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(path)
}

/// 创建符号链接 `link -> original`。仅 unix 可用；非 unix 返回 `Unsupported`。
pub fn symlink(original: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(original, link)
    }
    #[cfg(not(unix))]
    {
        let _ = (original, link);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "symlink is only supported on unix",
        ))
    }
}

/// 读取符号链接指向的目标。
pub fn read_link(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::read_link(path)
}

/// 设置文件/目录的 unix 权限位（`chmod`）。仅 unix；非 unix 返回 `Unsupported`。
#[cfg(unix)]
pub fn chmod(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(path, perms)
}

/// 设置文件/目录的 unix 权限位（`chmod`）。仅 unix；非 unix 返回 `Unsupported`。
#[cfg(not(unix))]
pub fn chmod(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "chmod is only supported on unix",
    ))
}

/// 切换只读位（跨平台）。unix 上会保留其它位，仅翻转 owner-write 位。
pub fn set_readonly(path: &Path, readonly: bool) -> std::io::Result<()> {
    let meta = std::fs::metadata(path)?;
    let mut perms = meta.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = perms.mode();
        let new_mode = if readonly {
            mode & !0o222
        } else {
            mode | 0o200
        };
        perms = std::fs::Permissions::from_mode(new_mode);
    }
    #[cfg(not(unix))]
    {
        perms.set_readonly(readonly);
    }
    std::fs::set_permissions(path, perms)
}

/// 备份文件到 `<path>.bak`（覆盖已有的备份），返回备份路径。
pub fn backup(path: &Path) -> std::io::Result<PathBuf> {
    let bak = backup_path(path);
    std::fs::copy(path, &bak)?;
    Ok(bak)
}

/// 从备份恢复：原子覆盖原文件。恢复前校验备份存在。
pub fn restore(backup: &Path, original: &Path) -> std::io::Result<()> {
    let data = std::fs::read(backup)?;
    atomic_write(original, &data)
}

/// `<path>.bak` 路径。
pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// 生成同目录下唯一临时文件路径。
fn unique_tmp_path(target: &Path) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!(".mt5700d-{}-{}.tmp", n, nanos);
    match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name),
        _ => PathBuf::from(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_support::TempDir;
    use std::fs;

    #[test]
    fn read_write_roundtrip() {
        let t = TempDir::new().unwrap();
        let p = t.join("a.txt");
        write(&p, b"hello").unwrap();
        assert_eq!(read_bytes(&p).unwrap(), b"hello");
        assert_eq!(read_to_string(&p).unwrap(), "hello");
        assert!(exists(&p));
    }

    #[test]
    fn atomic_write_creates_when_absent() {
        let t = TempDir::new().unwrap();
        let p = t.join("new.dat");
        assert!(!exists(&p));
        atomic_write(&p, b"data").unwrap();
        assert_eq!(read_bytes(&p).unwrap(), b"data");
        // 没有遗留临时文件
        let entries: Vec<_> = fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["new.dat".to_string()]);
    }

    #[test]
    fn atomic_write_replaces_when_present() {
        let t = TempDir::new().unwrap();
        let p = t.join("cfg.json");
        atomic_write(&p, b"old").unwrap();
        atomic_write(&p, b"new").unwrap();
        assert_eq!(read_bytes(&p).unwrap(), b"new");
    }

    #[test]
    fn atomic_write_no_temp_left_on_success() {
        let t = TempDir::new().unwrap();
        let p = t.join("only");
        atomic_write(&p, b"x").unwrap();
        let mut names: Vec<String> = fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["only".to_string()]);
    }

    #[test]
    fn atomic_write_fails_when_parent_missing_and_leaves_no_temp() {
        let t = TempDir::new().unwrap();
        let p = t.join("nope/sub/file");
        let err = atomic_write(&p, b"x").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        // 父目录根本没建，目标和临时文件都不应存在
        assert!(!exists(&p));
        let tmp_dir = t.join("nope");
        assert!(!exists(&tmp_dir));
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_target_on_permission_error() {
        let t = TempDir::new().unwrap();
        let p = t.join("protected.conf");
        atomic_write(&p, b"original").unwrap();
        // 把目录置为只读，临时文件创建会失败
        chmod(t.path(), 0o555).unwrap();
        let err = atomic_write(&p, b"hacked").unwrap_err();
        // 恢复目录权限以便清理
        chmod(t.path(), 0o755).unwrap();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        // 目标内容未被破坏
        assert_eq!(read_bytes(&p).unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_target_mode() {
        use std::os::unix::fs::PermissionsExt;
        let t = TempDir::new().unwrap();
        let p = t.join("cfg.conf");
        write(&p, b"v1").unwrap();
        chmod(&p, 0o600).unwrap();
        atomic_write(&p, b"v2").unwrap();
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        // 新文件没有原 mode 可保留，落默认 0644（受 umask 影响，只验证可读）
        let fresh = t.join("fresh.conf");
        atomic_write(&fresh, b"v").unwrap();
        assert_eq!(read_bytes(&fresh).unwrap(), b"v");
    }

    #[cfg(unix)]
    #[test]
    fn file_lock_excludes_and_releases() {
        let t = TempDir::new().unwrap();
        let p = t.join("locked.conf");
        write(&p, b"x").unwrap();
        let first = FileLock::exclusive(&p, false).unwrap();
        // 同进程不同 fd 上的第二个排它锁必须失败（否则锁协议无效）
        let second = FileLock::try_exclusive(&p, false);
        assert!(second.is_err(), "持锁期间再次加锁应失败");
        assert_eq!(second.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        drop(first);
        let third = FileLock::try_exclusive(&p, false).unwrap();
        drop(third);
    }

    #[cfg(not(unix))]
    #[test]
    fn file_lock_is_noop_without_unix() {
        let t = TempDir::new().unwrap();
        let p = t.join("locked.conf");
        let _first = FileLock::exclusive(&p, true).unwrap();
        let _second = FileLock::try_exclusive(&p, false).unwrap();
    }

    #[test]
    fn create_remove_dir() {
        let t = TempDir::new().unwrap();
        let d = t.join("a/b/c");
        create_dir_all(&d).unwrap();
        assert!(exists(&d));
        remove_dir_all(t.path()).unwrap();
        assert!(!exists(t.path()));
        // TempDir::drop 会再次 remove，已不存在应不报错（忽略错误）
    }

    #[cfg(unix)]
    #[test]
    fn symlink_roundtrip() {
        let t = TempDir::new().unwrap();
        let target = t.join("real");
        write(&target, b"v").unwrap();
        let link = t.join("link");
        symlink(&target, &link).unwrap();
        assert_eq!(read_link(&link).unwrap(), target);
        assert_eq!(read_bytes(&link).unwrap(), b"v");
    }

    #[cfg(not(unix))]
    #[test]
    fn symlink_unsupported_on_non_unix() {
        let t = TempDir::new().unwrap();
        let err = symlink(&t.join("a"), &t.join("b")).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
    }

    #[cfg(unix)]
    #[test]
    fn chmod_and_set_readonly() {
        let t = TempDir::new().unwrap();
        let p = t.join("f");
        write(&p, b"x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        chmod(&p, 0o640).unwrap();
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o640);
        set_readonly(&p, true).unwrap();
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o222, 0);
        set_readonly(&p, false).unwrap();
        assert_ne!(fs::metadata(&p).unwrap().permissions().mode() & 0o200, 0);
    }

    #[test]
    fn backup_and_restore() {
        let t = TempDir::new().unwrap();
        let p = t.join("cfg");
        write(&p, b"v1").unwrap();
        let bak = backup(&p).unwrap();
        assert_eq!(bak, backup_path(&p));
        assert_eq!(read_bytes(&bak).unwrap(), b"v1");
        // 改坏原文件再恢复
        write(&p, b"corrupted").unwrap();
        restore(&bak, &p).unwrap();
        assert_eq!(read_bytes(&p).unwrap(), b"v1");
    }
}
