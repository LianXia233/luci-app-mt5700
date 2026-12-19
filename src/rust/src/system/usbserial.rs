// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! MT5700 USB 串口驱动绑定（Linux-only）。
//!
//! 对齐 init.d `bind_modem_serial`：不依赖 `lsusb`，直接读 sysfs 的
//! `idVendor`/`idProduct`，只固定 MT5700 的 VID（`3466`），PID 随
//! `AT^SETMODE` 切换 USB 组合而变化，因此透传不写死。依次尝试
//! `option` / `option1` / `generic` 三个 usb-serial 驱动的 `new_id`，
//! 每次写入后等待节点出现；全部失败时返回报告，由调用方记日志。
//!
//! 本模块全部是同步 sysfs/进程操作，必须在 `spawn_blocking` 内调用；
//! `modprobe` 是模块加载的唯一可行方式（内核没有等价的用户态写接口），
//! 只在绑定流程里执行一次，失败忽略，继续尝试已加载的驱动。

use std::io;
use std::path::Path;
use std::time::Duration;

/// MT5700 的 USB vendor id；PID 随 USB 模式变化，不能固定。
pub const MT5700_VENDOR_ID: &str = "3466";

/// 尝试过的驱动与结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindAttempt {
	pub driver: String,
	pub wrote: bool,
	pub tty_appeared: bool,
}

/// 一次绑定流程的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BindReport {
	/// 扫描到的 `(vid, pid)`，按 sysfs 顺序。
	pub devices: Vec<(String, String)>,
	/// 每次驱动尝试。
	pub attempts: Vec<BindAttempt>,
	/// 成功绑定的驱动名；`None` 表示没有节点出现。
	pub bound_driver: Option<String>,
}

/// 生产入口：从真实 `/sys` 扫描并按 1s 间隔等待节点。
pub fn bind_modem_serial() -> io::Result<BindReport> {
	bind_modem_serial_at(
		Path::new("/"),
		MT5700_VENDOR_ID,
		Duration::from_secs(1),
		true,
	)
}

/// 可测试入口：`root` 为 sysfs/dev 的根（生产为 `/`）。
///
/// `settle` 是每次写 `new_id` 后的等待时间；测试传 0 避免拖慢。
/// `load_modules` 为真时先尝试 `modprobe usbserial` / `option`。
pub fn bind_modem_serial_at(
	root: &Path,
	vendor: &str,
	settle: Duration,
	load_modules: bool,
) -> io::Result<BindReport> {
	if load_modules {
		load_module("usbserial");
		load_module("option");
	}

	let mut report = BindReport::default();
	let devices_dir = root.join("sys/bus/usb/devices");
	let entries = match std::fs::read_dir(&devices_dir) {
		Ok(entries) => entries,
		Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(report),
		Err(err) => return Err(err),
	};

	for entry in entries {
		let entry = entry?;
		let dir = entry.path();
		let vid = match read_trimmed(&dir.join("idVendor")) {
			Some(v) => v,
			None => continue,
		};
		let pid = match read_trimmed(&dir.join("idProduct")) {
			Some(v) => v,
			None => continue,
		};
		if vid != vendor {
			continue;
		}
		report.devices.push((vid.clone(), pid.clone()));

		for driver in ["option", "option1", "generic"] {
			let new_id = root
				.join("sys/bus/usb-serial/drivers")
				.join(driver)
				.join("new_id");
			if !writable(&new_id) {
				continue;
			}
			let wrote = write_new_id(&new_id, &vid, &pid).is_ok();
			if !wrote {
				report.attempts.push(BindAttempt {
					driver: driver.to_string(),
					wrote: false,
					tty_appeared: false,
				});
				continue;
			}
			if !settle.is_zero() {
				std::thread::sleep(settle);
			}
			let appeared = tty_present(root);
			report.attempts.push(BindAttempt {
				driver: driver.to_string(),
				wrote: true,
				tty_appeared: appeared,
			});
			if appeared {
				report.bound_driver = Some(driver.to_string());
				return Ok(report);
			}
		}
	}
	Ok(report)
}

/// 是否已有 USB 串口节点（`/dev/ttyUSB*` 或 `/dev/ttyACM*`）。
pub fn tty_present(root: &Path) -> bool {
	let dev = root.join("dev");
	let Ok(entries) = std::fs::read_dir(dev) else {
		return false;
	};
	entries.flatten().any(|entry| {
		let name = entry.file_name();
		let name = name.to_string_lossy();
		name.starts_with("ttyUSB") || name.starts_with("ttyACM")
	})
}

fn read_trimmed(path: &Path) -> Option<String> {
	let value = std::fs::read_to_string(path).ok()?;
	let value = value.trim().to_string();
	if value.is_empty() {
		None
	} else {
		Some(value)
	}
}

fn writable(path: &Path) -> bool {
	path.is_file()
		&& std::fs::OpenOptions::new()
			.write(true)
			.open(path)
			.is_ok()
}

fn write_new_id(path: &Path, vid: &str, pid: &str) -> io::Result<()> {
	use std::io::Write;
	let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
	// sysfs 的 new_id 只接受 "vendor product" 一行，末尾换行可选。
	write!(file, "{vid} {pid}")?;
	file.flush()
}

/// 加载内核模块；`modprobe` 不在 PATH 或模块已内置时忽略。
///
/// 这里用同步 `Command` 是刻意的：绑定流程整段已经运行在 `spawn_blocking`
/// 的阻塞线程里，且模块加载没有内核提供的等价写接口。失败不致命——驱动可能
/// 已经由内核自动加载，后续 `new_id` 写入仍会尝试。
fn load_module(name: &str) {
	let _ = std::process::Command::new("modprobe")
		.arg(name)
		.stdout(std::process::Stdio::null())
		.stderr(std::process::Stdio::null())
		.status();
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;
	use std::path::PathBuf;

	fn fake_root(devices: &[(&str, &str, &str)], drivers: &[&str], tty: bool) -> (TempDir, PathBuf) {
		let tmp = TempDir::new().unwrap();
		let root = tmp.path().to_path_buf();
		for &(dir, vid, pid) in devices {
			let path = root.join("sys/bus/usb/devices").join(dir);
			std::fs::create_dir_all(&path).unwrap();
			std::fs::write(path.join("idVendor"), format!("{vid}\n")).unwrap();
			std::fs::write(path.join("idProduct"), format!("{pid}\n")).unwrap();
		}
		for driver in drivers {
			let dir = root.join("sys/bus/usb-serial/drivers").join(driver);
			std::fs::create_dir_all(&dir).unwrap();
			std::fs::write(dir.join("new_id"), "").unwrap();
		}
		std::fs::create_dir_all(root.join("dev")).unwrap();
		if tty {
			std::fs::write(root.join("dev/ttyUSB0"), "").unwrap();
		}
		(tmp, root)
	}

	#[test]
	fn binds_first_writable_driver_and_stops_when_tty_appears() {
		let (_tmp, root) = fake_root(
			&[("2-1", "3466", "3301"), ("1-2", "1234", "5678")],
			&["option", "option1", "generic"],
			true,
		);
		let report = bind_modem_serial_at(&root, "3466", Duration::ZERO, false).unwrap();
		assert_eq!(
			report.devices,
			vec![("3466".to_string(), "3301".to_string())],
			"只处理 MT5700 的 VID"
		);
		assert_eq!(report.bound_driver.as_deref(), Some("option"));
		assert_eq!(report.attempts.len(), 1);
		assert!(report.attempts[0].wrote);
		assert!(report.attempts[0].tty_appeared);
		assert_eq!(
			std::fs::read_to_string(root.join("sys/bus/usb-serial/drivers/option/new_id")).unwrap(),
			"3466 3301"
		);
	}

	#[test]
	fn falls_through_all_drivers_when_no_tty() {
		let (_tmp, root) = fake_root(&[("2-1", "3466", "3301")], &["option", "option1", "generic"], false);
		let report = bind_modem_serial_at(&root, "3466", Duration::ZERO, false).unwrap();
		assert_eq!(report.attempts.len(), 3);
		assert!(report.attempts.iter().all(|a| a.wrote && !a.tty_appeared));
		assert_eq!(report.bound_driver, None);
	}

	#[test]
	fn missing_new_id_is_skipped_not_fatal() {
		let (_tmp, root) = fake_root(&[("2-1", "3466", "3301")], &[], false);
		let report = bind_modem_serial_at(&root, "3466", Duration::ZERO, false).unwrap();
		assert_eq!(report.devices.len(), 1);
		assert!(report.attempts.is_empty());
	}

	#[test]
	fn missing_sys_tree_is_empty_report() {
		let tmp = TempDir::new().unwrap();
		let report =
			bind_modem_serial_at(tmp.path(), "3466", Duration::ZERO, false).unwrap();
		assert_eq!(report, BindReport::default());
	}

	#[test]
	fn tty_present_matches_usb_and_acm_only() {
		let (_tmp, root) = fake_root(&[], &[], false);
		assert!(!tty_present(&root));
		std::fs::write(root.join("dev/ttyACM1"), "").unwrap();
		assert!(tty_present(&root));
		std::fs::write(root.join("dev/ttyS0"), "").unwrap();
		assert!(tty_present(&root));
	}
}
