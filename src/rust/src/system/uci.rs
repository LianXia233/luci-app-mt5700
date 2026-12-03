// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 基于 libuci 的原生 UCI 访问层，替代 `uci` 外部命令。
//!
//! # 为什么手写 FFI 而不是 `libuci-sys`
//!
//! `libuci-sys` 在构建期用 bindgen 0.58 生成绑定，遇到 `struct uci_option`
//! 的匿名 union 会直接 panic（`"... union_ ..." is not a valid Ident`），
//! 在现代 clang（本机 clang 19）与 CI 上必然失败，实测无法产出可用绑定。
//! 因此改为手写最小 `extern "C"` 声明：只依赖 libuci 稳定的 C ABI，
//! 不需要头文件、bindgen 或 CMake，交叉编译到 OpenWrt 时也不需要 libclang。
//!
//! 结构体布局不是猜的：下面每个 `#[repr(C)]` 定义都对齐
//! `offsetof` / `sizeof` 的实测值，并由 [`tests::ffi_layout_matches_uci_h`]
//! 在每次测试中断言，布局漂移会直接失败。
//!
//! # 为什么链接期链接而不是 `dlopen`
//!
//! 实机巡检显示设备上只有 `/lib/libuci.so.20250120`，**没有** `libuci.so`
//! 符号链接，按短名 `dlopen("libuci.so")` 会失败；而链接期链接写入的
//! `DT_NEEDED` 是 soname，动态加载器能正确解析。这也是 OpenWrt 包的常规做法。
//!
//! # 许可
//!
//! libuci 为 LGPL-2.1-only。本模块只做动态链接，不静态合并、不随产物分发
//! 该库（设备上使用系统自带的 `libuci.so`），因此不构成 GPL-3.0-only 下的
//! 组合分发。
//!
//! # 线程模型
//!
//! libuci 的 context 不是线程安全的。本类型持有裸指针，因而天然 `!Send` /
//! `!Sync`；异步调用方必须把调用放进 `spawn_blocking`，不要直接跨线程共享。

use std::path::Path;

/// UCI 选项值：标量或列表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
	Single(String),
	List(Vec<String>),
}

impl Value {
	/// 标量取值；列表返回 `None`。
	pub fn as_single(&self) -> Option<&str> {
		match self {
			Value::Single(s) => Some(s),
			Value::List(_) => None,
		}
	}

	/// 列表取值；标量返回只含一个元素的切片便于统一处理。
	pub fn as_list(&self) -> Vec<&str> {
		match self {
			Value::Single(s) => vec![s.as_str()],
			Value::List(v) => v.iter().map(|s| s.as_str()).collect(),
		}
	}
}

/// 一个配置段（section）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
	/// 段名。匿名段是 libuci 生成的内部名（如 `cfg0392ab`）。
	pub name: String,
	/// 段类型，如 `config` 或 `interface`。
	pub type_: String,
	/// 是否为匿名段（配置里写作 `config <type>` 而非 `config <type> '<name>'`）。
	pub anonymous: bool,
	/// 选项，按文件中出现顺序排列。
	pub options: Vec<(String, Value)>,
}

impl Section {
	pub fn get(&self, option: &str) -> Option<&Value> {
		self.options
			.iter()
			.find(|(k, _)| k == option)
			.map(|(_, v)| v)
	}

	/// 取标量选项。列表选项按 `None` 处理，避免把多值悄悄折成第一个值。
	pub fn get_str(&self, option: &str) -> Option<&str> {
		self.get(option).and_then(|v| v.as_single())
	}
}

/// 一个已加载的配置包（package），内容已复制出 libuci 的内存。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
	pub name: String,
	/// 段，按文件中出现顺序排列。
	pub sections: Vec<Section>,
}

impl Package {
	/// 按段名查找（匿名段用内部名）。
	pub fn section(&self, name: &str) -> Option<&Section> {
		self.sections.iter().find(|s| s.name == name)
	}

	/// 按段类型与序号查找，等价于 UCI 的 `@type[0]` 语法。
	///
	/// 序号为负时从末尾数：`-1` 表示最后一个同类型段。
	pub fn section_of_type(&self, type_: &str, index: i32) -> Option<&Section> {
		let mut items: Vec<&Section> = self.sections.iter().filter(|s| s.type_ == type_).collect();
		if index < 0 {
			items.reverse();
		}
		let idx = index.unsigned_abs() as usize;
		items.get(idx).copied()
	}
}

/// 写入前的保守校验：拒绝 UCI 配置文件无法安全表达的字符。
///
/// 只拦 NUL（C 字符串截断）与 CR/LF（会把一个值拆成多行）。这里刻意不用
/// libuci 的 `uci_validate_text`：它判定的是「这个值是否需要加引号」，
/// 会放行换行，却会拒绝含引号的正常文本（如 `it's`），不适合当合法性闸门。
pub fn validate_text(value: &str) -> bool {
	!value.contains(['\0', '\n', '\r'])
}

// ---------------------------------------------------------------------------
// 真实实现：链接到系统 libuci
// ---------------------------------------------------------------------------

#[cfg(mt5700_uci)]
mod imp {
	use super::*;
	use std::ffi::{CStr, CString};
	use std::os::raw::{c_char, c_int, c_void};

	/// `UCI_OK`
	const UCI_OK: c_int = 0;
	/// `UCI_TYPE_LIST`
	const UCI_TYPE_LIST: c_int = 1;

	// 以下结构体只覆盖本模块实际读写的字段，偏移量全部经 offsetof 实测校验。
	#[repr(C)]
	#[derive(Clone, Copy)]
	#[allow(non_camel_case_types)]
	struct uci_list {
		next: *mut uci_list,
		prev: *mut uci_list,
	}

	#[repr(C)]
	#[allow(non_camel_case_types)]
	struct uci_element {
		list: uci_list,
		type_: c_int,
		name: *mut c_char,
	}

	#[repr(C)]
	#[derive(Clone, Copy)]
	#[allow(non_camel_case_types)]
	union uci_option_value {
		list: uci_list,
		string: *mut c_char,
	}

	#[repr(C)]
	#[allow(non_camel_case_types)]
	struct uci_option {
		e: uci_element,
		section: *mut uci_section,
		type_: c_int,
		v: uci_option_value,
	}

	#[repr(C)]
	#[allow(non_camel_case_types)]
	struct uci_section {
		e: uci_element,
		options: uci_list,
		package: *mut uci_package,
		anonymous: bool,
		type_: *mut c_char,
	}

	/// 只读到 `path` 为止；其后还有 libuci 的私有字段，本模块不使用。
	#[repr(C)]
	#[allow(non_camel_case_types)]
	struct uci_package {
		e: uci_element,
		sections: uci_list,
		ctx: *mut uci_context,
		has_delta: bool,
		path: *mut c_char,
	}

	#[repr(C)]
	#[allow(non_camel_case_types)]
	struct uci_ptr {
		target: c_int,
		flags: c_int,
		p: *mut uci_package,
		s: *mut uci_section,
		o: *mut uci_option,
		last: *mut uci_element,
		package: *const c_char,
		section: *const c_char,
		option: *const c_char,
		value: *const c_char,
	}

	#[repr(C)]
	struct uci_context {
		_private: [u8; 0],
	}

	extern "C" {
		fn uci_alloc_context() -> *mut uci_context;
		fn uci_free_context(ctx: *mut uci_context);
		fn uci_set_confdir(ctx: *mut uci_context, dir: *const c_char) -> c_int;
		fn uci_set_savedir(ctx: *mut uci_context, dir: *const c_char) -> c_int;
		fn uci_load(
			ctx: *mut uci_context,
			name: *const c_char,
			package: *mut *mut uci_package,
		) -> c_int;
		fn uci_unload(ctx: *mut uci_context, package: *mut uci_package) -> c_int;
		fn uci_lookup_ptr(
			ctx: *mut uci_context,
			ptr: *mut uci_ptr,
			s: *mut c_char,
			extended: bool,
		) -> c_int;
		fn uci_set(ctx: *mut uci_context, ptr: *mut uci_ptr) -> c_int;
		fn uci_add_list(ctx: *mut uci_context, ptr: *mut uci_ptr) -> c_int;
		fn uci_del_list(ctx: *mut uci_context, ptr: *mut uci_ptr) -> c_int;
		fn uci_delete(ctx: *mut uci_context, ptr: *mut uci_ptr) -> c_int;
		fn uci_revert(ctx: *mut uci_context, ptr: *mut uci_ptr) -> c_int;
		fn uci_commit(
			ctx: *mut uci_context,
			package: *mut *mut uci_package,
			overwrite: bool,
		) -> c_int;
		fn uci_get_errorstr(ctx: *mut uci_context, dest: *mut *mut c_char, prefix: *const c_char);
	}

	/// UCI 上下文句柄。一次操作创建一个，语义与 `uci` 命令行一致。
	pub struct Uci {
		ctx: *mut uci_context,
	}

	// 裸指针字段让编译器自动推导出 !Send / !Sync（不能跨线程共享）。
	impl Uci {
		/// 创建上下文；若设置了 `MT5700_UCI_DIR`，配置根改为该目录。
		///
		/// 覆盖目录不存在时会被创建（含 `delta` 子目录）。生产环境不设置该变量，
		/// 走 libuci 默认的 `/etc/config` 与 `/tmp/.uci`。
		pub fn new() -> Result<Self, String> {
			let dir = std::env::var_os("MT5700_UCI_DIR").map(std::path::PathBuf::from);
			Self::open(dir.as_deref())
		}

		/// 同上，但由调用方显式给出配置根。测试用它避免污染进程级环境变量。
		pub(crate) fn open(dir: Option<&Path>) -> Result<Self, String> {
			let ctx = unsafe { uci_alloc_context() };
			if ctx.is_null() {
				return Err("uci_alloc_context 返回空指针".to_string());
			}
			let this = Uci { ctx };
			if let Some(dir) = dir {
				this.apply_confdir(dir)?;
			}
			Ok(this)
		}

		fn apply_confdir(&self, dir: &Path) -> Result<(), String> {
			let confdir = dir.to_path_buf();
			let savedir = dir.join("delta");
			std::fs::create_dir_all(&confdir)
				.map_err(|e| format!("创建 UCI 配置目录 {} 失败: {e}", confdir.display()))?;
			std::fs::create_dir_all(&savedir)
				.map_err(|e| format!("创建 UCI 增量目录 {} 失败: {e}", savedir.display()))?;

			let c_conf = cstring_path(&confdir)?;
			let c_saved = cstring_path(&savedir)?;
			unsafe {
				if uci_set_confdir(self.ctx, c_conf.as_ptr()) != UCI_OK {
					return Err(self.error("设置 UCI 配置目录失败"));
				}
				if uci_set_savedir(self.ctx, c_saved.as_ptr()) != UCI_OK {
					return Err(self.error("设置 UCI 增量目录失败"));
				}
			}
			Ok(())
		}

		/// 读取整个配置包（等价于 `uci show <package>`）。
		pub fn show(&self, package: &str) -> Result<Package, String> {
			let name = CString::new(package).map_err(|_| "包名含 NUL".to_string())?;
			let mut pkg: *mut uci_package = std::ptr::null_mut();
			let rc = unsafe { uci_load(self.ctx, name.as_ptr(), &mut pkg) };
			if rc != UCI_OK || pkg.is_null() {
				return Err(self.error(&format!("读取配置包 {package} 失败")));
			}
			let parsed = unsafe { walk_package(pkg, package) };
			unsafe {
				uci_unload(self.ctx, pkg);
			}
			Ok(parsed)
		}

		/// 读取单个键（`pkg.section.option` 或 `pkg.@type[0].option`）。
		///
		/// 不存在时返回 `Ok(None)`；语法错误或包不存在返回 `Err`。
		pub fn get(&self, key: &str) -> Result<Option<Value>, String> {
			let mut buf = Vec::new();
			let ptr = self.lookup(key, &mut buf)?;
			if ptr.o.is_null() {
				return Ok(None);
			}
			Ok(Some(unsafe { option_value(ptr.o) }))
		}

		/// 设置标量选项，不存在则创建。只写增量，需再调用 [`Uci::commit`]。
		pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
			let cval = CString::new(value).map_err(|_| format!("{key} 的值含 NUL"))?;
			if !validate_text(value) {
				return Err(format!("{key} 的值含换行等 UCI 无法表达的字符"));
			}
			let mut buf = Vec::new();
			let mut ptr = self.lookup(key, &mut buf)?;
			ptr.value = cval.as_ptr();
			let rc = unsafe { uci_set(self.ctx, &mut ptr) };
			if rc != UCI_OK {
				return Err(self.error(&format!("设置 {key} 失败")));
			}
			Ok(())
		}

		/// 向列表追加一项；若当前是标量，libuci 会先把它转成单元素列表。
		pub fn add_list(&self, key: &str, value: &str) -> Result<(), String> {
			let cval = CString::new(value).map_err(|_| format!("{key} 的值含 NUL"))?;
			let mut buf = Vec::new();
			let mut ptr = self.lookup(key, &mut buf)?;
			ptr.value = cval.as_ptr();
			let rc = unsafe { uci_add_list(self.ctx, &mut ptr) };
			if rc != UCI_OK {
				return Err(self.error(&format!("向 {key} 追加列表项失败")));
			}
			Ok(())
		}

		/// 从列表中移除一项。
		pub fn del_list(&self, key: &str, value: &str) -> Result<(), String> {
			let cval = CString::new(value).map_err(|_| format!("{key} 的值含 NUL"))?;
			let mut buf = Vec::new();
			let mut ptr = self.lookup(key, &mut buf)?;
			ptr.value = cval.as_ptr();
			let rc = unsafe { uci_del_list(self.ctx, &mut ptr) };
			if rc != UCI_OK {
				return Err(self.error(&format!("从 {key} 移除列表项失败")));
			}
			Ok(())
		}

		/// 删除选项或整个段。
		pub fn delete(&self, key: &str) -> Result<(), String> {
			let mut buf = Vec::new();
			let mut ptr = self.lookup(key, &mut buf)?;
			if ptr.s.is_null() {
				return Err(format!("{key} 不存在，无法删除"));
			}
			let rc = unsafe { uci_delete(self.ctx, &mut ptr) };
			if rc != UCI_OK {
				return Err(self.error(&format!("删除 {key} 失败")));
			}
			Ok(())
		}

		/// 提交增量到配置文件。
		///
		/// 不重新 `uci_load`：同一个 context 里包可能已被 `set` / `get` 隐式加载，
		/// 再次 load 会得到 `Duplicate entry`。这里沿用 `uci` CLI 的做法，用
		/// `uci_lookup_ptr(str = NULL)` 复用已有包指针再提交。
		pub fn commit(&self, package: &str) -> Result<(), String> {
			let name = CString::new(package).map_err(|_| "包名含 NUL".to_string())?;
			let mut ptr: uci_ptr = unsafe { std::mem::zeroed() };
			ptr.package = name.as_ptr();
			let rc = unsafe { uci_lookup_ptr(self.ctx, &mut ptr, std::ptr::null_mut(), true) };
			if rc != UCI_OK || ptr.p.is_null() {
				return Err(self.error(&format!("提交前查找 {package} 失败")));
			}
			let rc = unsafe { uci_commit(self.ctx, &mut ptr.p, false) };
			if rc != UCI_OK {
				return Err(self.error(&format!("提交 {package} 失败")));
			}
			Ok(())
		}

		/// 撤销未提交的改动（等价于 `uci revert`）。
		pub fn revert(&self, key: &str) -> Result<(), String> {
			let mut buf = Vec::new();
			let mut ptr = self.lookup(key, &mut buf)?;
			let rc = unsafe { uci_revert(self.ctx, &mut ptr) };
			if rc != UCI_OK {
				return Err(self.error(&format!("撤销 {key} 失败")));
			}
			Ok(())
		}

		/// `uci_lookup_ptr` 的封装。
		///
		/// `buf` 必须比返回的 `uci_ptr` 活得久：libuci 会把 `buf` 原地切成多段，
		/// `ptr` 里的 package / section / option 指针都指向它。
		fn lookup(&self, key: &str, buf: &mut Vec<u8>) -> Result<uci_ptr, String> {
			buf.extend_from_slice(key.as_bytes());
			buf.push(0);
			let mut ptr: uci_ptr = unsafe { std::mem::zeroed() };
			let rc = unsafe {
				uci_lookup_ptr(self.ctx, &mut ptr, buf.as_mut_ptr() as *mut c_char, true)
			};
			if rc != UCI_OK {
				return Err(self.error(&format!("解析 {key} 失败")));
			}
			Ok(ptr)
		}

		/// 取 libuci 最近一次错误文本。`uci_get_errorstr` 用 malloc 分配，需自行释放。
		fn error(&self, prefix: &str) -> String {
			let mut out: *mut c_char = std::ptr::null_mut();
			let c_prefix = CString::new(prefix).unwrap_or_default();
			unsafe {
				uci_get_errorstr(self.ctx, &mut out, c_prefix.as_ptr());
			}
			if out.is_null() {
				return prefix.to_string();
			}
			let msg = unsafe { CStr::from_ptr(out) }
				.to_string_lossy()
				.into_owned();
			unsafe {
				libc::free(out as *mut c_void);
			}
			msg
		}
	}

	impl Drop for Uci {
		fn drop(&mut self) {
			if !self.ctx.is_null() {
				unsafe {
					uci_free_context(self.ctx);
				}
			}
		}
	}

	fn cstring_path(path: &Path) -> Result<CString, String> {
		use std::os::unix::ffi::OsStrExt;
		CString::new(path.as_os_str().as_bytes())
			.map_err(|_| format!("路径 {} 含 NUL", path.display()))
	}

	/// 读 C 字符串；空指针按空串处理。
	unsafe fn as_string(p: *const c_char) -> String {
		if p.is_null() {
			String::new()
		} else {
			CStr::from_ptr(p).to_string_lossy().into_owned()
		}
	}

	/// 把 `*mut uci_option` 转成 [`Value`]。
	unsafe fn option_value(opt: *mut uci_option) -> Value {
		if (*opt).type_ == UCI_TYPE_LIST {
			let head = std::ptr::addr_of_mut!((*opt).v.list);
			let mut cur = (*opt).v.list.next;
			let mut items = Vec::new();
			while cur != head {
				let elem = cur as *mut uci_element;
				items.push(as_string((*elem).name));
				cur = (*cur).next;
			}
			Value::List(items)
		} else {
			Value::Single(as_string((*opt).v.string))
		}
	}

	/// 遍历 `uci_package.sections` 链表。
	///
	/// `uci_element` 的 `list` 是首字段，因此链表节点地址可直接转成
	/// `*mut uci_section` / `*mut uci_option`（libuci 的 `uci_foreach_element` 同款做法）。
	unsafe fn walk_package(pkg: *mut uci_package, name: &str) -> Package {
		let mut sections = Vec::new();
		let head = std::ptr::addr_of_mut!((*pkg).sections);
		let mut cur = (*pkg).sections.next;
		while cur != head {
			let sec = cur as *mut uci_section;

			let mut options = Vec::new();
			let opt_head = std::ptr::addr_of_mut!((*sec).options);
			let mut opt_cur = (*sec).options.next;
			while opt_cur != opt_head {
				let opt = opt_cur as *mut uci_option;
				options.push((as_string((*opt).e.name), option_value(opt)));
				opt_cur = (*opt_cur).next;
			}

			sections.push(Section {
				name: as_string((*sec).e.name),
				type_: as_string((*sec).type_),
				anonymous: (*sec).anonymous,
				options,
			});
			cur = (*cur).next;
		}
		Package {
			name: name.to_string(),
			sections,
		}
	}

	#[cfg(test)]
	mod tests {
		use super::*;
		use crate::system::test_support::TempDir;
		use std::mem::{offset_of, size_of};

		/// 布局断言：数值取自 `cc` 编译的 offsetof/sizeof 探针（LP64）。
		#[test]
		fn ffi_layout_matches_uci_h() {
			assert_eq!(size_of::<usize>(), 8, "下列常量只对 LP64 成立");
			assert_eq!(size_of::<uci_list>(), 16);
			assert_eq!(
				(
					size_of::<uci_element>(),
					offset_of!(uci_element, type_),
					offset_of!(uci_element, name)
				),
				(32, 16, 24)
			);
			assert_eq!(
				(
					size_of::<uci_section>(),
					offset_of!(uci_section, e),
					offset_of!(uci_section, options),
					offset_of!(uci_section, package),
					offset_of!(uci_section, anonymous),
					offset_of!(uci_section, type_)
				),
				(72, 0, 32, 48, 56, 64)
			);
			assert_eq!(
				(
					size_of::<uci_option>(),
					offset_of!(uci_option, e),
					offset_of!(uci_option, section),
					offset_of!(uci_option, type_),
					offset_of!(uci_option, v)
				),
				(64, 0, 32, 40, 48)
			);
			// uci_package 只声明到 path 为止，故只断言前缀字段偏移。
			assert_eq!(
				(
					offset_of!(uci_package, e),
					offset_of!(uci_package, sections),
					offset_of!(uci_package, ctx),
					offset_of!(uci_package, has_delta),
					offset_of!(uci_package, path)
				),
				(0, 32, 48, 56, 64)
			);
			assert_eq!(
				(
					size_of::<uci_ptr>(),
					offset_of!(uci_ptr, target),
					offset_of!(uci_ptr, flags),
					offset_of!(uci_ptr, p),
					offset_of!(uci_ptr, s),
					offset_of!(uci_ptr, o),
					offset_of!(uci_ptr, last),
					offset_of!(uci_ptr, package),
					offset_of!(uci_ptr, section),
					offset_of!(uci_ptr, option),
					offset_of!(uci_ptr, value)
				),
				(72, 0, 4, 8, 16, 24, 32, 40, 48, 56, 64)
			);
		}

		fn confdir(files: &[(&str, &str)]) -> (TempDir, std::path::PathBuf) {
			let t = TempDir::new().unwrap();
			let dir = t.join("config");
			std::fs::create_dir_all(&dir).unwrap();
			for (name, body) in files {
				std::fs::write(dir.join(name), body).unwrap();
			}
			(t, dir)
		}

		fn read_back(dir: &Path) -> String {
			std::fs::read_to_string(dir.join("mt5700d")).unwrap_or_default()
		}

		/// 注意：这是 UCI **文件格式**，list 必须一行一项；
	/// `list names 'a' 'b'` 是 `uci show` 的显示形式，写进文件会报
	/// `Parse error (too many arguments)`。
	const SAMPLE: &str = "\
config config 'main'
\toption port '8765'
\tlist names 'a'
\tlist names 'b'

config schedule 'night'
\toption enabled '1'
";

		#[test]
		fn show_reads_sections_options_and_lists() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			let pkg = uci.show("mt5700d").unwrap();

			assert_eq!(pkg.sections.len(), 2);
			let main = pkg.section("main").unwrap();
			assert_eq!(main.type_, "config");
			assert!(!main.anonymous);
			assert_eq!(main.get_str("port"), Some("8765"));
			assert_eq!(
				main.get("names"),
				Some(&Value::List(vec!["a".to_string(), "b".to_string()]))
			);
			assert_eq!(pkg.section("night").unwrap().get_str("enabled"), Some("1"));
		}

		#[test]
		fn show_missing_package_is_error() {
			let (_t, dir) = confdir(&[]);
			let uci = Uci::open(Some(&dir)).unwrap();
			assert!(uci.show("no_such_pkg").is_err());
		}

		#[test]
		fn get_scalar_and_extended_syntax() {
			let (_t, dir) = confdir(&[(
				"system",
				"config system 'system'\n\toption timezone 'CST-8'\n",
			)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			assert_eq!(
				uci.get("system.system.timezone").unwrap(),
				Some(Value::Single("CST-8".to_string()))
			);
			// @type[0] 扩展语法
			assert_eq!(
				uci.get("system.@system[0].timezone").unwrap(),
				Some(Value::Single("CST-8".to_string()))
			);
			assert_eq!(uci.get("system.system.nope").unwrap(), None);
		}

		#[test]
		fn set_persists_after_commit() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			{
				let uci = Uci::open(Some(&dir)).unwrap();
				uci.set("mt5700d.main.port", "9999").unwrap();
				// 未提交前磁盘文件不变
				assert!(read_back(&dir).contains("8765"));
				uci.commit("mt5700d").unwrap();
			}
			let text = read_back(&dir);
			assert!(text.contains("9999"), "提交后应写入新值: {text}");
			assert!(!text.contains("8765"));

			// 新上下文重新读到新值（等价于另起一个 uci 进程）
			let uci = Uci::open(Some(&dir)).unwrap();
			assert_eq!(
				uci.get("mt5700d.main.port").unwrap(),
				Some(Value::Single("9999".to_string()))
			);
		}

		#[test]
		fn set_creates_new_option() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			uci.set("mt5700d.main.brand_new", "1").unwrap();
			uci.commit("mt5700d").unwrap();
			assert!(read_back(&dir).contains("brand_new"));
		}

		#[test]
		fn add_and_del_list() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			uci.add_list("mt5700d.main.names", "c").unwrap();
			uci.commit("mt5700d").unwrap();
			assert_eq!(
				uci.get("mt5700d.main.names").unwrap(),
				Some(Value::List(vec!["a".into(), "b".into(), "c".into()]))
			);

			uci.del_list("mt5700d.main.names", "a").unwrap();
			uci.commit("mt5700d").unwrap();
			assert_eq!(
				uci.get("mt5700d.main.names").unwrap(),
				Some(Value::List(vec!["b".into(), "c".into()]))
			);
		}

		#[test]
		fn delete_removes_option() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			uci.delete("mt5700d.main.port").unwrap();
			uci.commit("mt5700d").unwrap();
			assert!(!read_back(&dir).contains("port"));
			assert_eq!(uci.get("mt5700d.main.port").unwrap(), None);
		}

		#[test]
		fn revert_discards_uncommitted_change() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			uci.set("mt5700d.main.port", "7777").unwrap();
			uci.revert("mt5700d").unwrap();
			assert_eq!(
				uci.get("mt5700d.main.port").unwrap(),
				Some(Value::Single("8765".to_string())),
				"revert 后应回到磁盘上的值"
			);
			assert!(read_back(&dir).contains("8765"));
		}

		#[test]
		fn quoting_roundtrip() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			let tricky = "it's a \"quoted\" value";
			uci.set("mt5700d.main.note", tricky).unwrap();
			uci.commit("mt5700d").unwrap();
			let uci = Uci::open(Some(&dir)).unwrap();
			assert_eq!(
				uci.get("mt5700d.main.note").unwrap(),
				Some(Value::Single(tricky.to_string()))
			);
		}

		#[test]
		fn set_rejects_newline() {
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let uci = Uci::open(Some(&dir)).unwrap();
			assert!(uci.set("mt5700d.main.bad", "a\nb").is_err());
			assert!(!validate_text("a\nb"));
			assert!(validate_text("a b"));
		}

		#[test]
		fn env_override_points_context_at_temp_dir() {
			// MT5700_UCI_DIR 是进程级环境变量，本用例独占该变量。
			static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
			let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			std::env::set_var("MT5700_UCI_DIR", &dir);
			let got = Uci::new().and_then(|u| u.show("mt5700d"));
			std::env::remove_var("MT5700_UCI_DIR");

			let pkg = got.unwrap();
			assert_eq!(pkg.section("main").unwrap().get_str("port"), Some("8765"));
			assert!(dir.join("delta").is_dir(), "覆盖时也应建好增量目录");
		}
	}
}

// ---------------------------------------------------------------------------
// 桩实现：未链接 libuci（Windows / 未安装 libuci 的宿主 / 未设 UCI_DIR 的构建）
// ---------------------------------------------------------------------------

#[cfg(not(mt5700_uci))]
mod imp {
	use super::*;

	const UNAVAILABLE: &str = "本构建未链接 libuci：请在 Linux 上安装 libuci 或设置 UCI_DIR 后重新构建";

	/// 占位句柄。所有方法都返回 [`UNAVAILABLE`] 错误，保持调用方接口一致。
	pub struct Uci {
		_private: (),
	}

	impl Uci {
		pub fn new() -> Result<Self, String> {
			Err(UNAVAILABLE.to_string())
		}

		pub(crate) fn open(_dir: Option<&Path>) -> Result<Self, String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn show(&self, _package: &str) -> Result<Package, String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn get(&self, _key: &str) -> Result<Option<Value>, String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn set(&self, _key: &str, _value: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn add_list(&self, _key: &str, _value: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn del_list(&self, _key: &str, _value: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn delete(&self, _key: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn commit(&self, _package: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}

		pub fn revert(&self, _key: &str) -> Result<(), String> {
			Err(UNAVAILABLE.to_string())
		}
	}
}

// Task 4 起由 config.rs / usage.rs 等调用方使用；在此之前整个模块尚未被业务代码引用。
#[allow(unused_imports)]
pub use imp::Uci;
