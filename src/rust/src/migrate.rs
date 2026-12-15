// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 旧版本遗留数据迁移（Task 13）。
//!
//! 对应原 `root/usr/libexec/mt5700d/migrate-legacy.sh`，幂等、尽力而为：
//! 1. preinst 备份的旧 UCI 配置覆盖新默认文件并替换旧路径；
//! 2. 没有 preinst 时，旧 `at-webserver` 配置直接改名；
//! 3. 短信归档目录、月用量 JSON 搬到新路径；
//! 4. 删除旧版本遗留的防火墙规则；
//! 5. 停用/删除旧 `at-webserver` 服务、二进制与 hotplug 入口。
//!
//! 全部是同步文件/进程操作，由 `mt5700d --migrate-legacy` 在
//! `spawn_blocking` 内执行；单步失败只记日志，不阻断安装/开机。

use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::time::Duration;

use crate::log_info;
use crate::log_warn;
#[cfg(target_os = "linux")]
use crate::system::process;
#[cfg(target_os = "linux")]
use crate::system::ubus::UbusClient;
use crate::system::uci::Uci;

const LEGACY_CONFIG: &str = "etc/config/at-webserver";
const CONFIG: &str = "etc/config/mt5700d";
const BACKUP_DIR: &str = "etc/mt5700d-migrate";
const BACKUP_CONFIG: &str = "etc/mt5700d-migrate/legacy-config";
const LEGACY_DATA_DIR: &str = "etc/at-webserver";
const SMS_DIR: &str = "etc/mt5700d/SMS";
const LEGACY_USAGE: &str = "etc/at-webserver-usage.json";
const USAGE: &str = "etc/mt5700d-usage.json";
const MARKER: &str = "etc/mt5700d/migrate-state";
const MARKER_VERSION: &str = "version=2";
const LEGACY_RULES: &[&str] = &["at_webserver_wan_block", "at_webserver_wan_allow"];

/// 包内已 ship 的默认配置；运行期只处理「被删/被清空」的异常，正常安装不重写。
const CONFIG_ROM: &str = "/rom/etc/config/mt5700d";
const DEFAULT_MIN: &str = "config mt5700d 'config'\n\toption enabled '1'\n";

/// 默认配置兜底：对应 `uci-defaults` 里原来的 `uci set mt5700d.config=config`。
///
/// 正常安装由包内 conffile 提供完整默认值，本函数只在配置被删/没有 `config`
/// 段时介入：优先从只读根恢复整份默认文件，再退回最小段，绝不覆盖已有配置。
pub fn init_defaults() -> Result<(), String> {
	let mut uci = Uci::new()?;
	// 测试/离线环境可把配置目录指到临时位置；生产走 /etc/config。
	let target = std::env::var_os("MT5700_UCI_DIR")
		.map(PathBuf::from)
		.unwrap_or_else(|| PathBuf::from("/etc/config"))
		.join("mt5700d");
	init_defaults_with(&mut uci, &target, Path::new(CONFIG_ROM))
}

fn init_defaults_with(uci: &mut Uci, target: &Path, rom: &Path) -> Result<(), String> {
	if !target.exists() {
		if let Some(parent) = target.parent() {
			std::fs::create_dir_all(parent)
				.map_err(|e| format!("创建 {} 失败: {e}", parent.display()))?;
		}
		if rom.is_file() {
			std::fs::copy(rom, target)
				.map_err(|e| format!("从 {} 恢复默认配置失败: {e}", rom.display()))?;
			log_info!("初始化: 已从只读根恢复默认配置");
		} else {
			std::fs::write(target, DEFAULT_MIN)
				.map_err(|e| format!("写入默认配置失败: {e}"))?;
			log_info!("初始化: 已写入最小默认配置（完整默认值随包提供）");
		}
		return Ok(());
	}

	if uci.show("mt5700d")?.section("config").is_some() {
		return Ok(());
	}
	uci.add_section("mt5700d.config", "config")?;
	uci.commit("mt5700d")?;
	log_info!("初始化: 已补建 mt5700d config 段");
	Ok(())
}

/// 生产入口。
pub fn run() -> Result<(), String> {
	let mut uci = Uci::new()?;
	run_at(Path::new("/"), &mut uci)
}

/// 带版本标记与配置回滚的编排入口；`root` 仅测试注入。
fn run_at(root: &Path, uci: &mut Uci) -> Result<(), String> {
	let marker = root.join(MARKER);
	if marker
		.is_file()
		&& std::fs::read_to_string(&marker)
			.is_ok_and(|text| text.lines().any(|line| line.trim() == MARKER_VERSION))
	{
		log_info!("迁移: 已完成过 {MARKER_VERSION}，跳过");
		return Ok(());
	}

	// 只快照会被改写的两个配置路径；失败时原样放回，避免半迁移状态。
	let config = root.join(CONFIG);
	let legacy = root.join(LEGACY_CONFIG);
	let config_before = std::fs::read(&config).ok();
	let legacy_before = std::fs::read(&legacy).ok();
	let had_backup = root.join(BACKUP_CONFIG).is_file();

	let result = (|| -> Result<(), String> {
		migrate_files(root)?;
		migrate_firewall(uci)?;
		cleanup_legacy_service(root);
		Ok(())
	})();
	if let Err(err) = result {
		restore(&config, config_before.as_deref());
		restore(&legacy, legacy_before.as_deref());
		log_warn!("迁移: 失败并已回滚配置：{err}");
		return Err(err);
	}

	// 整体成功后才删旧备份与旧配置，失败路径仍可人工恢复。
	let _ = std::fs::remove_dir_all(root.join(BACKUP_DIR));
	if had_backup && root.join(CONFIG).exists() {
		let _ = std::fs::remove_file(root.join(LEGACY_CONFIG));
	}
	if let Some(parent) = marker.parent() {
		let _ = std::fs::create_dir_all(parent);
	}
	if let Err(err) = std::fs::write(&marker, format!("{MARKER_VERSION}\n")) {
		log_warn!("迁移: 写入版本标记失败（下次会重跑）：{err}");
	}
	log_info!("旧版本遗留数据迁移完成（{MARKER_VERSION}）");
	Ok(())
}

fn restore(path: &Path, before: Option<&[u8]>) {
	if let Some(bytes) = before {
		let _ = std::fs::write(path, bytes);
	} else {
		let _ = std::fs::remove_file(path);
	}
}

/// 文件类迁移（配置、短信、用量）。`root` 为测试注入的根，生产为 `/`。
fn migrate_files(root: &Path) -> Result<(), String> {
	let backup = root.join(BACKUP_CONFIG);
	let config = root.join(CONFIG);
	let legacy = root.join(LEGACY_CONFIG);

	// 1a. preinst 已保存旧配置：必须覆盖解包后的新默认文件。
	if backup.is_file() {
		copy_and_transform(&backup, &config)
			.map_err(|err| format!("恢复 preinst 备份配置失败: {err}"))?;
		log_info!("迁移: 已用 preinst 保存的旧配置恢复 /etc/config/mt5700d");
	}

	// 1b. 没有 preinst 的路径：目标不存在时直接改名。
	if legacy.is_file() && !config.exists() {
		if let Some(parent) = config.parent() {
			let _ = std::fs::create_dir_all(parent);
		}
		match std::fs::rename(&legacy, &config) {
			Ok(()) => {
				transform_config(&config)
					.map_err(|err| format!("替换旧配置路径失败: {err}"))?;
				log_info!("迁移: 已将 UCI 配置迁移到 /etc/config/mt5700d");
			}
			Err(err) => return Err(format!("改名旧 UCI 配置失败: {err}")),
		}
	}

	// 2. 短信归档：只搬目录，不改内容；读端同时认新旧魔数。
	let old_sms = root.join(LEGACY_DATA_DIR).join("SMS");
	let new_sms = root.join(SMS_DIR);
	if old_sms.is_dir() && !new_sms.exists() {
		if let Some(parent) = new_sms.parent() {
			let _ = std::fs::create_dir_all(parent);
		}
		match std::fs::rename(&old_sms, &new_sms) {
			Ok(()) => log_info!("迁移: 已迁移旧短信归档到 /etc/mt5700d/SMS（旧格式仍可读取）"),
			Err(err) => log_warn!("迁移: 迁移旧短信归档失败: {err}"),
		}
	}

	// 3. 月用量。
	let old_usage = root.join(LEGACY_USAGE);
	let usage = root.join(USAGE);
	if old_usage.is_file() && !usage.exists() {
		if let Some(parent) = usage.parent() {
			let _ = std::fs::create_dir_all(parent);
		}
		if let Err(err) = std::fs::rename(&old_usage, &usage) {
			log_warn!("迁移: 迁移月用量失败: {err}");
		}
	}

	// 旧目录只有在为空时才删，避免误删用户后来放进去的文件。
	let _ = std::fs::remove_dir(root.join(LEGACY_DATA_DIR));
	Ok(())
}

fn copy_and_transform(from: &Path, to: &Path) -> std::io::Result<()> {
	if let Some(parent) = to.parent() {
		std::fs::create_dir_all(parent)?;
	}
	std::fs::copy(from, to)?;
	transform_config(to).map_err(std::io::Error::other)
}

fn transform_config(path: &Path) -> Result<(), String> {
	let text = std::fs::read_to_string(path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
	let text = text
		.replace("at-webserver", "mt5700d")
		.replace("at-notifications.log", "mt5700d-notifications.log");
	std::fs::write(path, text).map_err(|e| format!("写入 {} 失败: {e}", path.display()))
}

/// 删除旧版本规则；只按规则名匹配，不碰用户自建规则。
fn migrate_firewall(uci: &mut Uci) -> Result<(), String> {
	let Ok(pkg) = uci.show("firewall") else {
		return Ok(());
	};
	let mut removed = Vec::new();
	for section in pkg.sections.iter().filter(|s| s.type_ == "rule") {
		if let Some(name) = section.get_str("name") {
			if LEGACY_RULES.contains(&name)
				&& uci.delete(&format!("firewall.{}", section.name)).is_ok()
			{
				removed.push(name.to_string());
			}
		}
	}
	if !removed.is_empty() {
		uci.commit("firewall")?;
		log_info!("迁移: 已删除旧防火墙规则 {}", removed.join("/"));
	}
	Ok(())
}

/// 停旧服务并删文件；测试根只做文件删除，不碰宿主机 ubus/进程。
fn cleanup_legacy_service(root: &Path) {
	#[cfg(target_os = "linux")]
	if root == Path::new("/") {
		if let Ok(mut client) = UbusClient::connect() {
			let _ = client.call("service", "delete", Some(r#"{"name":"at-webserver"}"#));
		}
		if let Ok(count) = process::kill_by_name("at-webserver-rust", libc::SIGTERM) {
			if count > 0 {
				log_info!("迁移: 已停止旧进程 at-webserver-rust（{count} 个）");
			}
		}
		std::thread::sleep(Duration::from_secs(1));
	}

	let files = [
		"usr/bin/at-webserver-rust",
		"etc/init.d/at-webserver",
		"etc/rc.d/S99at-webserver",
		"etc/rc.d/K10at-webserver",
		"etc/hotplug.d/iface/99-at-webserver",
		"etc/hotplug.d/usb/99-at-webserver",
		"var/run/at-webserver-rust.pid",
	];
	for file in files {
		let _ = std::fs::remove_file(root.join(file));
	}
	let _ = std::fs::remove_dir_all(root.join("usr/libexec/at-webserver"));
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;

	fn run_with_uci(root: &Path) {
		let mut uci = Uci::open(Some(root)).unwrap();
		run_at(root, &mut uci).unwrap();
	}

	fn write(root: &Path, rel: &str, body: &str) {
		let path = root.join(rel);
		if let Some(parent) = path.parent() {
			std::fs::create_dir_all(parent).unwrap();
		}
		std::fs::write(path, body).unwrap();
	}

	#[test]
	fn backup_config_overwrites_default_and_transforms_paths() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), BACKUP_CONFIG, "config mt5700d 'config'\n\toption log '/var/log/at-webserver/x.log'\n\toption n 'at-notifications.log'\n");
		write(tmp.path(), CONFIG, "config mt5700d 'config'\n");
		write(tmp.path(), LEGACY_CONFIG, "old\n");
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		run_at(tmp.path(), &mut uci).unwrap();
		let text = std::fs::read_to_string(tmp.join(CONFIG)).unwrap();
		assert!(text.contains("mt5700d"));
		assert!(text.contains("mt5700d-notifications.log"));
		assert!(!text.contains("at-webserver"));
		assert!(!tmp.join(BACKUP_DIR).exists());
		assert!(!tmp.join(LEGACY_CONFIG).exists());
	}

	#[test]
	fn legacy_config_renamed_only_when_target_missing() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), LEGACY_CONFIG, "config mt5700d 'config'\n\toption log 'at-webserver'\n");
		run_with_uci(tmp.path());
		let text = std::fs::read_to_string(tmp.join(CONFIG)).unwrap();
		assert!(text.contains("mt5700d"));
		assert!(!tmp.join(LEGACY_CONFIG).exists());

		let tmp2 = TempDir::new().unwrap();
		write(tmp2.path(), LEGACY_CONFIG, "old\n");
		write(tmp2.path(), CONFIG, "new\n");
		run_with_uci(tmp2.path());
		assert!(tmp2.join(LEGACY_CONFIG).exists(), "目标存在时不得覆盖");
	}

	#[test]
	fn sms_and_usage_move_once() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), "etc/at-webserver/SMS/1.txt", "hello");
		write(tmp.path(), LEGACY_USAGE, "{\"rx\":1}");
		run_with_uci(tmp.path());
		assert_eq!(
			std::fs::read_to_string(tmp.join("etc/mt5700d/SMS/1.txt")).unwrap(),
			"hello"
		);
		assert!(tmp.join(USAGE).exists());
		assert!(!tmp.join(LEGACY_DATA_DIR).exists());

		run_with_uci(tmp.path());
		assert_eq!(
			std::fs::read_to_string(tmp.join("etc/mt5700d/SMS/1.txt")).unwrap(),
			"hello",
			"重复执行不得覆盖已迁移数据"
		);
	}

	#[test]
	fn init_defaults_keeps_existing_config() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), "mt5700d", "config mt5700d 'config'\n\toption enabled '1'\n");
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		init_defaults_with(&mut uci, &tmp.join("mt5700d"), &tmp.join("missing-rom")).unwrap();
		assert_eq!(
			std::fs::read_to_string(tmp.join("mt5700d")).unwrap(),
			"config mt5700d 'config'\n\toption enabled '1'\n"
		);
	}

	#[test]
	fn init_defaults_restores_from_rom_or_minimal() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), "rom/etc/config/mt5700d", "config mt5700d 'config'\n\toption enabled '0'\n");
		let target = tmp.path().join("etc/config/mt5700d");
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		init_defaults_with(&mut uci, &target, &tmp.join("rom/etc/config/mt5700d")).unwrap();
		assert!(std::fs::read_to_string(&target).unwrap().contains("enabled '0'"));

		let tmp2 = TempDir::new().unwrap();
		let target2 = tmp2.path().join("etc/config/mt5700d");
		let mut uci2 = Uci::open(Some(tmp2.path())).unwrap();
		init_defaults_with(&mut uci2, &target2, &tmp2.join("missing-rom")).unwrap();
		assert!(std::fs::read_to_string(&target2).unwrap().contains("enabled '1'"));
	}

	#[test]
	fn init_defaults_adds_missing_config_section_without_touching_others() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), "mt5700d", "config other 'x'\n\toption a '1'\n");
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		init_defaults_with(&mut uci, &tmp.join("mt5700d"), &tmp.join("missing-rom")).unwrap();
		let text = std::fs::read_to_string(tmp.join("mt5700d")).unwrap();
		assert!(text.contains("config other 'x'"), "不得丢弃既有段: {text}");
		let mut check = Uci::open(Some(tmp.path())).unwrap();
		assert!(check.show("mt5700d").unwrap().section("config").is_some());
	}

	#[test]
	fn marker_prevents_rerun() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), MARKER, "version=2\n");
		write(tmp.path(), LEGACY_CONFIG, "old\n");
		write(tmp.path(), CONFIG, "keep\n");
		run_with_uci(tmp.path());
		assert_eq!(std::fs::read_to_string(tmp.join(CONFIG)).unwrap(), "keep\n");
		assert!(tmp.join(LEGACY_CONFIG).exists(), "有标记时不得再迁移");
	}

	#[test]
	fn failed_transform_rolls_back_target_config() {
		let tmp = TempDir::new().unwrap();
		write(tmp.path(), CONFIG, "orig\n");
		write(tmp.path(), BACKUP_CONFIG, "x");
		// 非 UTF-8 内容让 transform_config 失败，run_at 必须恢复原文件。
		std::fs::write(tmp.join(BACKUP_CONFIG), [0xff, 0xfe]).unwrap();
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		assert!(run_at(tmp.path(), &mut uci).is_err());
		assert_eq!(std::fs::read_to_string(tmp.join(CONFIG)).unwrap(), "orig\n");
		assert!(!tmp.join(MARKER).exists());
	}

	#[test]
	fn firewall_rules_are_removed_by_name_only() {
		let tmp = TempDir::new().unwrap();
		std::fs::create_dir_all(tmp.join("delta")).unwrap();
		std::fs::write(
			tmp.join("firewall"),
			"config rule 'keep'\n\toption name 'user_rule'\n\nconfig rule 'old1'\n\toption name 'at_webserver_wan_block'\n\nconfig rule 'old2'\n\toption name 'at_webserver_wan_allow'\n",
		)
		.unwrap();
		let mut uci = Uci::open(Some(tmp.path())).unwrap();
		migrate_firewall(&mut uci).unwrap();
		let text = std::fs::read_to_string(tmp.join("firewall")).unwrap();
		assert!(text.contains("user_rule"));
		assert!(!text.contains("at_webserver_wan_block"));
		assert!(!text.contains("at_webserver_wan_allow"));
	}

	#[test]
	fn legacy_service_files_are_removed() {
		let tmp = TempDir::new().unwrap();
		for file in [
			"usr/bin/at-webserver-rust",
			"etc/init.d/at-webserver",
			"etc/hotplug.d/usb/99-at-webserver",
		] {
			write(tmp.path(), file, "x");
		}
		write(tmp.path(), "usr/libexec/at-webserver/run.sh", "x");
		cleanup_legacy_service(tmp.path());
		assert!(!tmp.join("usr/bin/at-webserver-rust").exists());
		assert!(!tmp.join("etc/init.d/at-webserver").exists());
		assert!(!tmp.join("usr/libexec/at-webserver").exists());
	}
}
