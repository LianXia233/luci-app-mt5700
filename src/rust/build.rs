// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 构建脚本：定位 libuci，决定是否启用原生 UCI 后端。
//!
//! 只在 Linux 目标上动作；其它平台直接返回，不产生任何链接参数。
//!
//! 查找顺序：
//! 1. `UCI_DIR`（OpenWrt SDK 下为 `$(STAGING_DIR)/usr`，本地开发可指向自建前缀）；
//! 2. `/usr/local`、`/usr` 下是否存在 `lib/libuci.so`。
//!
//! 找到时输出链接参数并定义 `cfg(mt5700_uci)`；找不到时不链接，`system::uci`
//! 编译为返回「不可用」的桩，保证 Windows / 无 libuci 的宿主仍能编译与跑测试。
//!
//! 注意：这里只做**动态链接**。libuci 是 LGPL-2.1-only，不能静态合并进
//! GPL-3.0-only 的产物；设备上使用系统自带的 `libuci.so`。

use std::path::{Path, PathBuf};

fn main() {
	println!("cargo:rerun-if-env-changed=UCI_DIR");
	println!("cargo:rerun-if-changed=build.rs");

	if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
		return;
	}

	let Some(prefix) = locate() else {
		println!(
			"cargo:warning=未找到 libuci.so：system::uci 将编译为不可用桩。\
			 设备 / SDK 构建请设置 UCI_DIR=$(STAGING_DIR)/usr"
		);
		return;
	};

	println!(
		"cargo:rustc-link-search=native={}",
		prefix.join("lib").display()
	);
	println!("cargo:rustc-link-lib=dylib=uci");
	println!("cargo:rustc-cfg=mt5700_uci");
}

/// 返回含 `lib/libuci.so` 的前缀目录。
fn locate() -> Option<PathBuf> {
	if let Ok(dir) = std::env::var("UCI_DIR") {
		let dir = dir.trim();
		if dir.is_empty() {
			return None;
		}
		let prefix = PathBuf::from(dir);
		assert!(
			has_libuci(&prefix),
			"UCI_DIR={dir} 下未找到 lib/libuci.so（这是构建期配置错误，不做静默回退）"
		);
		return Some(prefix);
	}

	["/usr/local", "/usr"]
		.into_iter()
		.map(PathBuf::from)
		.find(|p| has_libuci(p))
}

fn has_libuci(prefix: &Path) -> bool {
	prefix.join("lib").join("libuci.so").exists()
}
