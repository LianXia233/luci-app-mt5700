// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 纯 Rust 实现的 UCI 访问层，替代 `uci` 外部命令与 libuci 绑定。
//!
//! # 为什么不绑定 libuci
//!
//! libuci 是 C 库（`LGPL-2.1-only`），绑定它需要 SDK staging 提供 `libuci.so`、
//! 在 CI 上现编 C 依赖，且 Windows 上完全无法运行单测。这里按 libuci 的
//! `file.c` / `delta.c` / `list.c` 语义用 Rust 重写，做到：
//!
//! - 零 C 依赖：不链接 libuci，不需要头文件、bindgen 或 CMake；
//! - 全平台可测：Windows 与 Linux 跑同一套单测；
//! - 行为对齐：文件语法、导出格式、匿名段命名、`/tmp/.uci` 增量读取都照抄 libuci。
//!
//! # 写入模型（与 libuci 一致）
//!
//! 每次 `set` / `add_list` / `del_list` / `delete` 都先按 libuci `uci_delta_save`
//! 的格式把一行增量追加到 `<savedir>/<package>`（生产环境即 `/tmp/.uci/<package>`），
//! 再更新内存缓存；`commit` 重新读正文、合并增量、**原地覆写同一个 inode**，
//! 最后把增量文件截断到 0。这样未提交改动对其他 UCI 消费者（LuCI、其他进程）
//! 可见，语义与 `uci` 命令行一致。
//!
//! 与 libuci 的差异仅一点：增量文件里解析失败的行（进程崩溃留下的半行）直接
//! 丢弃并继续，不会让整个配置包不可读；libuci 会报错拒载。
//!
//! # 并发（对齐 libuci 的锁协议）
//!
//! `commit` / `revert` / 追加增量期间对配置文件与增量文件持 `flock` 排它锁
//! （libuci `uci_file_commit` 同样对这两个文件加锁），避免与真实 `uci`、LuCI
//! 的并发写互相覆盖。
//!
//! **关键约束：不能 rename 替换配置文件。** 锁是挂在 inode 上的 advisory 锁；
//! 若 commit 用「临时文件 + rename」，持锁的 fd 会留在旧 inode 上，而后续写入
//! 都按路径落到新 inode，等待锁的一方与新来的进程不再互斥，可能互相吞掉改动。
//! 因此这里用 `write_in_place` 在锁保护的原 inode 上写回，并在失败时用原文回滚；
//! 增量文件同理用 `truncate_in_place` 截断而不是删除。
//!
//! # 线程模型
//!
//! 内部有可变缓存，所有方法取 `&mut self`；异步调用方请放进 `spawn_blocking`。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::system::filesystem;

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
	/// 段名。匿名段使用 libuci 同款生成名（`cfg` + 计数器 + 内容哈希）。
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

/// 一个已加载的配置包（package）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
	pub name: String,
	/// 段，按文件中出现顺序排列。
	pub sections: Vec<Section>,
}

impl Package {
	/// 按段名查找（匿名段用生成名）。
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
			return items.get(index.unsigned_abs().saturating_sub(1) as usize).copied();
		}
		items.get(index as usize).copied()
	}
}

/// 写入前的保守校验：拒绝 UCI 配置文件无法安全表达的字符。
///
/// 只拦 NUL（字符串截断）与 CR/LF（会把一个值拆成多行）。
pub fn validate_text(value: &str) -> bool {
	!value.contains(['\0', '\n', '\r'])
}

/// 包名白名单：仅字母/数字/下划线/连字符，与 libuci 的包文件名一致。
///
/// 包名会直接拼进 `/etc/config/<name>` 与 `/tmp/.uci/<name>` 路径，
/// 不校验则 `../../etc/passwd`、绝对路径、含 `.`/`/` 的名字可造成路径穿越。
fn valid_package_name(name: &str) -> bool {
	!name.is_empty()
		&& name.len() <= 64
		&& name
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// 生产环境的配置根（`MT5700_UCI_DIR` 可覆盖，见 [`Uci::new`]）。
pub const DEFAULT_CONFDIR: &str = "/etc/config";
const DEFAULT_SAVEDIR: &str = "/tmp/.uci";

/// UCI 上下文。一次操作创建一个，语义对齐 `uci` 命令行。
pub struct Uci {
	confdir: PathBuf,
	savedir: PathBuf,
	packages: HashMap<String, Loaded>,
}

struct Loaded {
	path: PathBuf,
	sections: Vec<Section>,
}

impl Uci {
	/// 创建上下文；若设置了 `MT5700_UCI_DIR`，配置根改为该目录。
	///
	/// 覆盖目录不存在时会被创建（含 `delta` 子目录）。生产环境不设置该变量，
	/// 走 `/etc/config` 与 `/tmp/.uci`。
	pub fn new() -> Result<Self, String> {
		let dir = std::env::var_os("MT5700_UCI_DIR").map(PathBuf::from);
		Self::open(dir.as_deref())
	}

	/// 同上，但由调用方显式给出配置根。测试用它避免污染进程级环境变量。
	pub fn open(dir: Option<&Path>) -> Result<Self, String> {
		match dir {
			Some(dir) => {
				let confdir = dir.to_path_buf();
				let savedir = dir.join("delta");
				filesystem::create_dir_all(&confdir)
					.map_err(|e| format!("创建 UCI 配置目录 {} 失败: {e}", confdir.display()))?;
				Self::ensure_savedir(&savedir)?;
				Ok(Self {
					confdir,
					savedir,
					packages: HashMap::new(),
				})
			}
			None => {
				let savedir = PathBuf::from(DEFAULT_SAVEDIR);
				// 只在上下文创建时初始化一次；`/tmp/.uci` 是 libuci/LuCI 共享目录，
				// 创建或 chmod 失败不应让**只读** UCI 访问整体失效，写入会在锁文件
				// 路径上明确报错。覆盖目录（测试/e2e）仍走上面的严格分支。
				let _ = Self::ensure_savedir(&savedir);
				Ok(Self {
					confdir: PathBuf::from(DEFAULT_CONFDIR),
					savedir,
					packages: HashMap::new(),
				})
			}
		}
	}

	/// 确保增量目录存在且仅属主可入。
	///
	/// 增量文件在 commit 前暂存原始选项值（可能含 AppSecret 等敏感项），
	/// 目录权限对齐 libuci 的 `UCI_DIRMODE`（0700），不能是 create_dir_all 的 0755。
	fn ensure_savedir(savedir: &Path) -> Result<(), String> {
		filesystem::create_dir_all(savedir)
			.map_err(|e| format!("创建 UCI 增量目录 {} 失败: {e}", savedir.display()))?;
		#[cfg(unix)]
		{
			let _ = filesystem::chmod(savedir, 0o700);
		}
		Ok(())
	}

	/// 读取整个配置包（等价于 `uci show <package>`）。
	pub fn show(&mut self, package: &str) -> Result<Package, String> {
		self.ensure_loaded(package, false)?;
		let loaded = self.packages.get(package).expect("刚加载过");
		Ok(Package {
			name: package.to_string(),
			sections: loaded.sections.clone(),
		})
	}

	/// 以 `uci show <package>` 的文本格式导出整包。
	///
	/// 输出逐行形如 `pkg.section=type` / `pkg.section.option='值'`，
	/// 列表写成 `pkg.section.option='a' 'b'`，引号转义与 `uci show` 相同。
	/// 包不存在时返回 `Err`；需要「静默为空」的调用方自行吞掉（对齐 `uci -q`）。
	pub fn show_text(&mut self, package: &str) -> Result<String, String> {
		let pkg = self.show(package)?;
		Ok(export_show(&pkg))
	}

	/// 读取单个键（`pkg.section.option` 或 `pkg.@type[0].option`）。
	///
	/// 不存在时返回 `Ok(None)`；语法错误或包不存在返回 `Err`。
	pub fn get(&mut self, key: &str) -> Result<Option<Value>, String> {
		let (pkg, section, option) = split_key(key)?;
		self.ensure_loaded(pkg, false)?;
		let loaded = self.packages.get(pkg).expect("刚加载过");

		let Some(si) = section_index(&loaded.sections, section)? else {
			return Ok(None);
		};
		let sec = &loaded.sections[si];
		let Some(option) = option else {
			return Ok(Some(Value::Single(sec.type_.clone())));
		};
		Ok(sec.get(option).cloned())
	}

	/// 设置标量选项（等价 `uci set pkg.section.option=v`）。需再调用 [`Uci::commit`]。
	///
	/// 段必须已存在（对齐 libuci：对不存在的段设选项返回 `UCI_ERR_INVAL`）；
	/// 新建段请用 [`Uci::add_section`]。空值等价于删除该选项（libuci `list.c`
	/// 的空值分支：`set x.y.z=` 即 `uci delete x.y.z`）。改动先追加到增量文件，
	/// 提交前对配置文件正文不可见。
	pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
		if !validate_text(value) {
			return Err(format!("{key} 的值含换行等 UCI 无法表达的字符"));
		}
		if value.is_empty() {
			return self.delete_quiet(key);
		}
		let (pkg, section, option) = split_key(key)?;
		let option = option.ok_or_else(|| format!("{key} 缺少选项名"))?;
		validate_selector(section)?;
		validate_selector(option)?;
		self.ensure_loaded(pkg, true)?;

		let name = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			let si = section_index(&loaded.sections, section)?
				.ok_or_else(|| format!("{key} 的段 {section} 不存在，需先用 add_section 创建"))?;
			set_option(&mut loaded.sections[si], option, Value::Single(value.to_string()));
			loaded.sections[si].name.clone()
		};
		self.append_delta(pkg, '\0', &name, Some(option), Some(value))
	}

	/// 新建具名段（等价 `uci set pkg.name=type`）。需再调用 [`Uci::commit`]。
	///
	/// 同名段已存在时对齐 libuci：类型相同视为幂等成功，类型不同报错。
	pub fn add_section(&mut self, key: &str, type_: &str) -> Result<(), String> {
		let (pkg, section) = split_section(key)?;
		validate_selector(section)?;
		if !validate_text(type_) {
			return Err(format!("{key} 的类型含 UCI 无法表达的字符"));
		}
		self.ensure_loaded(pkg, true)?;

		let existed = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			match section_index(&loaded.sections, section)? {
				Some(si) => {
					if loaded.sections[si].type_ != type_ {
						return Err(format!(
							"{key} 已存在且类型是 {}，与 {} 冲突",
							loaded.sections[si].type_, type_
						));
					}
					true
				}
				None => {
					loaded.sections.push(Section {
						name: section.to_string(),
						type_: type_.to_string(),
						anonymous: false,
						options: Vec::new(),
					});
					false
				}
			}
		};
		if existed {
			return Ok(());
		}
		// 建段增量是两段式 CHANGE 行，重放时按「设段类型」恢复。
		self.append_delta(pkg, '\0', section, None, Some(type_))
	}

	/// 新建匿名段（等价 `uci add pkg type`）。需再调用 [`Uci::commit`]。
	///
	/// 返回 libuci 同款生成名（`cfg` + 段序号 + 类型哈希），调用方可用它
	/// 继续 `set` 选项；导出配置时不写段名，`show` 时显示为 `@type[N]`。
	/// 名字按「追加到末尾」的位置生成：与 libuci 先解析正文、再 fixup 匿名段的
	/// 顺序一致，真实 `uci` 后续读写同一增量文件时不会因名字对不上而丢改动。
	pub fn add_anonymous(&mut self, package: &str, type_: &str) -> Result<String, String> {
		if !valid_package_name(package) {
			return Err(format!("非法的 UCI 包名 {package:?}"));
		}
		if !validate_text(type_) {
			return Err(format!("段类型 {type_:?} 含 UCI 无法表达的字符"));
		}
		self.ensure_loaded(package, true)?;

		let name = {
			let loaded = self.packages.get_mut(package).expect("刚加载过");
			let counter = loaded.sections.len() + 1;
			let mut name = anonymous_name(counter, type_);
			// 理论上位置唯一；对异常配置（同名匿名段被外部写坏）兜底避免覆盖。
			let mut bump = counter;
			while loaded.sections.iter().any(|s| s.name == name) {
				bump += 1;
				name = anonymous_name(bump, type_);
			}
			loaded.sections.push(Section {
				name: name.clone(),
				type_: type_.to_string(),
				anonymous: true,
				options: Vec::new(),
			});
			name
		};
		// `+` 是 libuci 的 ADD 命令：仅匿名段使用，具名段仍走无前缀的建段行。
		self.append_delta(package, '+', &name, None, Some(type_))?;
		Ok(name)
	}

	/// 向列表追加一项；若当前是标量，会先把它转成列表首项。
	pub fn add_list(&mut self, key: &str, value: &str) -> Result<(), String> {
		let (pkg, section, option) = split_key(key)?;
		let option = option.ok_or_else(|| format!("{key} 缺少选项名"))?;
		validate_selector(section)?;
		validate_selector(option)?;
		self.ensure_loaded(pkg, true)?;

		let name = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			let si = section_index(&loaded.sections, section)?
				.ok_or_else(|| format!("{key} 的段 {section} 不存在"))?;
			let sec = &mut loaded.sections[si];
			match sec.options.iter_mut().find(|(k, _)| *k == option) {
				Some((_, Value::List(items))) => items.push(value.to_string()),
				Some((_, slot)) => {
					let old = std::mem::replace(slot, Value::List(Vec::new()));
					let mut items: Vec<String> = old.as_list().into_iter().map(str::to_string).collect();
					items.push(value.to_string());
					*slot = Value::List(items);
				}
				None => sec
					.options
					.push((option.to_string(), Value::List(vec![value.to_string()]))),
			}
			sec.name.clone()
		};
		self.append_delta(pkg, '|', &name, Some(option), Some(value))
	}

	/// 从列表中移除一项。列表空了就删掉该选项（避免导出成空列表而静默丢失）。
	///
	/// 与 libuci 一致：目标是标量或不存在时静默返回，不产生增量记录。
	pub fn del_list(&mut self, key: &str, value: &str) -> Result<(), String> {
		let (pkg, section, option) = split_key(key)?;
		let option = option.ok_or_else(|| format!("{key} 缺少选项名"))?;
		validate_selector(section)?;
		validate_selector(option)?;
		self.ensure_loaded(pkg, true)?;

		let name = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			let Some(si) = section_index(&loaded.sections, section)? else {
				return Ok(());
			};
			let name = loaded.sections[si].name.clone();
			let Some(pos) = loaded.sections[si]
				.options
				.iter()
				.position(|(k, _)| *k == option)
			else {
				return Ok(());
			};
			let Value::List(items) = &mut loaded.sections[si].options[pos].1 else {
				return Ok(());
			};
			items.retain(|x| x != value);
			if items.is_empty() {
				loaded.sections[si].options.remove(pos);
			}
			name
		};
		self.append_delta(pkg, '~', &name, Some(option), Some(value))
	}

	/// 删除选项；只给到段时删除整个段。
	pub fn delete(&mut self, key: &str) -> Result<(), String> {
		let (pkg, section, option) = split_key(key)?;
		validate_selector(section)?;
		if let Some(option) = option {
			validate_selector(option)?;
		}
		self.ensure_loaded(pkg, true)?;

		let name = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			let Some(si) = section_index(&loaded.sections, section)? else {
				return Err(format!("{key} 不存在，无法删除"));
			};
			let name = loaded.sections[si].name.clone();
			match option {
				Some(option) => {
					let before = loaded.sections[si].options.len();
					loaded.sections[si]
						.options
						.retain(|(k, _)| *k != option);
					if loaded.sections[si].options.len() == before {
						return Err(format!("{key} 不存在，无法删除"));
					}
				}
				None => {
					loaded.sections.remove(si);
				}
			}
			name
		};
		self.append_delta(pkg, '-', &name, option, None)
	}

	/// [`Uci::set`] 的空值路径：静默删除选项（不存在时无事发生），
	/// 与 `uci -q delete` 的容错语义一致。
	fn delete_quiet(&mut self, key: &str) -> Result<(), String> {
		let (pkg, section, option) = split_key(key)?;
		let Some(option) = option else {
			return Err(format!("{key} 缺少选项名"));
		};
		validate_selector(section)?;
		validate_selector(option)?;
		self.ensure_loaded(pkg, true)?;

		let name = {
			let loaded = self.packages.get_mut(pkg).expect("刚加载过");
			let Some(si) = section_index(&loaded.sections, section)? else {
				return Ok(());
			};
			let name = loaded.sections[si].name.clone();
			delete_option(&mut loaded.sections[si], option);
			name
		};
		self.append_delta(pkg, '-', &name, Some(option), None)
	}

	/// 提交到配置文件：重新读正文、合并增量、原地写回，最后截断增量文件。
	///
	/// 必须重新读盘：其他进程（LuCI 等）可能在本进程加载后又追加了增量，
	/// 只写内存快照会把它们的改动覆盖掉。全程对配置文件与增量文件持
	/// `flock` 排它锁（对齐 libuci `uci_file_commit`），并**写回同一个 inode**：
	/// 不能用临时文件 + rename，否则锁留在旧 inode 上，并发写不再互斥。
	/// 写失败时用读到的原文回滚；权限位天然保留（如 qqqr 收紧后的 0600）。
	pub fn commit(&mut self, package: &str) -> Result<(), String> {
		self.ensure_loaded(package, false)?;
		let path = match self.packages.get(package) {
			Some(loaded) => loaded.path.clone(),
			None => self.confdir.join(package),
		};

		// 锁必须在「读正文」之前拿到，覆盖整个读-合并-写-清增量窗口。
		let _pkg_lock = filesystem::FileLock::exclusive(&path, true)
			.map_err(|e| format!("锁定 {} 失败: {e}", path.display()))?;
		let delta = self.delta_path(package);
		// 无条件锁增量文件（不存在则创建）：仅在「已存在」时加锁会与并发
		// 创建的增量文件赛跑，可能漏锁后把它整个删掉。提交结束会删除它。
		let _delta_lock = filesystem::FileLock::exclusive(&delta, true)
			.map_err(|e| format!("锁定增量文件 {} 失败: {e}", delta.display()))?;

		let text = match std::fs::read_to_string(&path) {
			Ok(text) => text,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
			Err(e) => return Err(format!("读取 {} 失败: {e}", path.display())),
		};
		let mut sections = parse_config(package, &text)?;
		apply_delta(&mut sections, package, &delta)?;

		let out = export(&sections);
		// 原地写回被锁住的同一个 inode（不用 rename）：锁与写入目标一致，
		// 才真的与 libuci / LuCI 互斥。权限位天然保留，失败时用原文回滚。
		filesystem::write_in_place(&path, out.as_bytes(), Some(text.as_bytes()))
			.map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;

		// 已合并进正文，截断增量文件（与 libuci `ftruncate(0)` 一致）。
		// 不删除：删除会让其它进程已打开的锁 fd 指向 unlinked inode，
		// 后续追加与并发提交就会各写各的文件。
		filesystem::truncate_in_place(&delta)
			.map_err(|e| format!("清空增量文件 {} 失败: {e}", delta.display()))?;
		if let Some(loaded) = self.packages.get_mut(package) {
			loaded.sections = sections;
		}
		Ok(())
	}

	/// 撤销未提交的改动：按 key 过滤增量文件，再重新从磁盘加载。
	///
	/// 行为对齐 libuci `uci_filter_delta`：`pkg` 清空整包增量，
	/// `pkg.section[.option]` 只删掉匹配的记录。段支持 `@type[N]` 写法，
	/// 会先解析成段的内部名再过滤（增量里记录的是内部名）。
	pub fn revert(&mut self, key: &str) -> Result<(), String> {
		let mut parts = key.split('.');
		let pkg = parts.next().unwrap_or("");
		if pkg.is_empty() {
			return Err(format!("{key} 不是合法的 UCI 键"));
		}
		let section = parts.next();
		let option = parts.next();
		if parts.next().is_some() {
			return Err(format!("{key} 不是合法的 UCI 键"));
		}

		// `@type[N]` 需要先解析成内部名：增量行里记录的是 cfgXXXX，不是选择器。
		let section = match section {
			Some(spec) if parse_type_index(spec).is_some() => {
				self.ensure_loaded(pkg, false)?;
				let loaded = self.packages.get(pkg).expect("刚加载过");
				match section_index(&loaded.sections, spec)? {
					Some(si) => Some(loaded.sections[si].name.clone()),
					// 选择器指向不存在的段时不能跳过过滤：否则增量仍留在磁盘上，
					// 重新加载后「撤销」看起来成功，实际改动还在，扫码绑定这类
					// 半写回滚会被悄悄放过。
					None => return Err(format!("{key} 的段选择器 {spec} 不存在")),
				}
			}
			other => other.map(str::to_string),
		};
		if section.is_some() || key.split('.').count() == 1 {
			self.filter_delta(pkg, section.as_deref(), option)?;
		}
		self.packages.remove(pkg);
		self.ensure_loaded(pkg, false).map(|_| ())
	}

	/// 增量文件路径：`<savedir>/<package>`。
	fn delta_path(&self, package: &str) -> PathBuf {
		self.savedir.join(package)
	}

	/// 追加一条增量记录，格式与 libuci `uci_delta_save` 一致。
	///
	/// `cmd` 为 `'\0'` 表示无前缀（`UCI_CMD_CHANGE`）；`value` 为 `None` 时
	/// 只写 `<pkg>.<section>[.<option>]`（libuci 仅在删除时这样写）。
	fn append_delta(
		&self,
		package: &str,
		cmd: char,
		section: &str,
		option: Option<&str>,
		value: Option<&str>,
	) -> Result<(), String> {
		// 增量目录已在 `Uci::open/new` 时创建并收紧过；这里不再每次 append
		// 都 create_dir_all + chmod（既省系统调用，也避免反复改动共享目录权限）。
		// 目录若真不存在，下面的打开/加锁会给出明确错误。
		let mut line = String::new();
		if cmd != '\0' {
			line.push(cmd);
		}
		line.push_str(package);
		line.push('.');
		line.push_str(section);
		if let Some(option) = option {
			line.push('.');
			line.push_str(option);
		}
		if let Some(value) = value {
			line.push_str("='");
			line.push_str(&escape(value));
			line.push('\'');
		}
		line.push('\n');

		let path = self.delta_path(package);
		use std::io::Write;
		// 单行 O_APPEND + flock：与真实 uci 的增量写入互不覆盖、互不交错。
		let _lock = filesystem::FileLock::exclusive(&path, true)
			.map_err(|e| format!("锁定增量文件 {} 失败: {e}", path.display()))?;
		let mut f = std::fs::OpenOptions::new()
			.create(true)
			.append(true)
			.open(&path)
			.map_err(|e| format!("打开增量文件 {} 失败: {e}", path.display()))?;
		f.write_all(line.as_bytes())
			.map_err(|e| format!("写入增量文件 {} 失败: {e}", path.display()))
	}

	/// 从增量文件里删除匹配 `(package, section, option)` 的记录，其余原样保留。
	///
	/// 重写期间持锁，避免与并发的追加/提交交错。
	fn filter_delta(
		&self,
		package: &str,
		section: Option<&str>,
		option: Option<&str>,
	) -> Result<(), String> {
		let path = self.delta_path(package);
		// 锁必须覆盖「读 - 过滤 - 重写」整个窗口：只在写时加锁会让并发追加
		// 的行在读到之后、加锁之前落地，随后被原地重写覆盖丢失。
		let _lock = match filesystem::FileLock::exclusive(&path, false) {
			Ok(lock) => lock,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
			Err(e) => return Err(format!("锁定增量文件 {} 失败: {e}", path.display())),
		};
		let text = match std::fs::read_to_string(&path) {
			Ok(text) => text,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
			Err(e) => return Err(format!("读取增量文件 {} 失败: {e}", path.display())),
		};

		let mut kept = String::new();
		for raw in text.lines() {
			let line = raw.trim();
			if line.is_empty() {
				continue;
			}
			let body = match line.chars().next() {
				Some(c) if "+-|~@^".contains(c) => &line[1..],
				_ => line,
			};
			let lhs = body.split_once('=').map_or(body, |(lhs, _)| lhs);
			let mut parts = lhs.split('.');
			let line_pkg = parts.next().unwrap_or("");
			let line_section = parts.next();
			let line_option = parts.next();
			let matches = line_pkg == package
				&& section.is_none_or(|s| line_section == Some(s))
				&& option.is_none_or(|o| line_option == Some(o));
			if !matches {
				kept.push_str(raw);
				kept.push('\n');
			}
		}

		if kept.is_empty() {
			// 同样不删除/不 rename：保持 inode 稳定，避免并发等待锁的一方
			// 拿到指向 unlinked inode 的 fd 后把新追加的行写到别处。
			return filesystem::truncate_in_place(&path)
				.map_err(|e| format!("清空增量文件 {} 失败: {e}", path.display()));
		}
		filesystem::write_in_place(&path, kept.as_bytes(), Some(text.as_bytes()))
			.map_err(|e| format!("重写增量文件 {} 失败: {e}", path.display()))
	}

	/// 确保包已载入缓存。`create` 为真时允许文件不存在（新建空包）。
	fn ensure_loaded(&mut self, name: &str, create: bool) -> Result<(), String> {
		if !valid_package_name(name) {
			return Err(format!("非法的 UCI 包名 {name:?}（仅允许字母、数字、_ 与 -）"));
		}
		if self.packages.contains_key(name) {
			return Ok(());
		}

		let path = self.confdir.join(name);
		let text = match std::fs::read_to_string(&path) {
			Ok(text) => text,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
				if !create {
					return Err(format!("读取配置包 {name} 失败: {} 不存在", path.display()));
				}
				String::new()
			}
			Err(e) => return Err(format!("读取 {} 失败: {e}", path.display())),
		};

		let mut sections = parse_config(name, &text)?;
		apply_delta(&mut sections, name, &self.delta_path(name))?;
		self.packages.insert(
			name.to_string(),
			Loaded {
				path,
				sections,
			},
		);
		Ok(())
	}
}

// ---------------------------------------------------------------------------
// 键解析与查找
// ---------------------------------------------------------------------------

/// 把 `pkg.section.option` 拆成三段。段名/选项名不允许含 `.`，与 libuci 一致。
fn split_key(key: &str) -> Result<(&str, &str, Option<&str>), String> {
	let mut it = key.split('.');
	let pkg = it.next().unwrap_or("");
	let section = it.next();
	let option = it.next();
	if pkg.is_empty() || section.is_none() || it.next().is_some() {
		return Err(format!("{key} 不是合法的 UCI 键（应为 pkg.section[.option]）"));
	}
	let section = section.expect("已判空");
	if section.is_empty() || option.is_some_and(str::is_empty) {
		return Err(format!("{key} 不是合法的 UCI 键"));
	}
	if !valid_package_name(pkg) {
		return Err(format!("非法的 UCI 包名 {pkg:?}（仅允许字母、数字、_ 与 -）"));
	}
	Ok((pkg, section, option))
}

/// 把 `pkg.section` 拆成两段（[`Uci::add_section`] 用）。
fn split_section(key: &str) -> Result<(&str, &str), String> {
	let mut it = key.split('.');
	let pkg = it.next().unwrap_or("");
	let section = it.next();
	if pkg.is_empty() || section.is_none() || it.next().is_some() {
		return Err(format!("{key} 不是合法的 UCI 键（应为 pkg.section）"));
	}
	let section = section.expect("已判空");
	if section.is_empty() {
		return Err(format!("{key} 不是合法的 UCI 键"));
	}
	if !valid_package_name(pkg) {
		return Err(format!("非法的 UCI 包名 {pkg:?}（仅允许字母、数字、_ 与 -）"));
	}
	Ok((pkg, section))
}

/// 写入路径的段/选项名校验：与 libuci `uci_validate_str` 一致，
/// 仅允许 `[A-Za-z0-9_]`；`@type[N]` 选择器除外（由 [`section_index`] 解析）。
fn validate_selector(name: &str) -> Result<(), String> {
	if parse_type_index(name).is_some() {
		return Ok(());
	}
	if !valid_plain_name(name) {
		return Err(format!(
			"{name:?} 不是合法的 UCI 名称（仅允许字母、数字与下划线）"
		));
	}
	Ok(())
}

fn valid_plain_name(name: &str) -> bool {
	!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// 解析 `@type[N]`，返回 (type, index)。
fn parse_type_index(spec: &str) -> Option<(&str, i32)> {
	let rest = spec.strip_prefix('@')?;
	let (ty, idx) = rest.split_once('[')?;
	let idx = idx.strip_suffix(']')?;
	Some((ty, idx.trim().parse().ok()?))
}

/// 找到段的索引。支持具名与 `@type[N]` 两种写法。
fn section_index(sections: &[Section], spec: &str) -> Result<Option<usize>, String> {
	if let Some((ty, index)) = parse_type_index(spec) {
		let mut items: Vec<usize> = sections
			.iter()
			.enumerate()
			.filter(|(_, s)| s.type_ == ty)
			.map(|(i, _)| i)
			.collect();
		if index < 0 {
			items.reverse();
			return Ok(items
				.get(index.unsigned_abs().saturating_sub(1) as usize)
				.copied());
		}
		return Ok(items.get(index as usize).copied());
	}
	if spec.contains('@') {
		return Err(format!("{spec} 不是合法的段选择器"));
	}
	Ok(sections.iter().position(|s| s.name == spec))
}

fn set_option(section: &mut Section, key: &str, value: Value) {
	match section.options.iter_mut().find(|(k, _)| k == key) {
		Some(slot) => slot.1 = value,
		None => section.options.push((key.to_string(), value)),
	}
}

fn delete_option(section: &mut Section, key: &str) {
	section.options.retain(|(k, _)| k != key);
}

// ---------------------------------------------------------------------------
// 配置文件解析
// ---------------------------------------------------------------------------

/// 解析一个 UCI 配置文件（语法取自 libuci `file.c`）。
fn parse_config(package: &str, text: &str) -> Result<Vec<Section>, String> {
	let mut p = Parser::new(text);
	let mut sections: Vec<Section> = Vec::new();

	loop {
		p.skip_blank();
		if p.eof() {
			break;
		}
		let line = p.line;
		let word = p.word()?;
		match word.as_str() {
			"package" | "p" => {
				// 单包文件中不会出现 package 头；出现时只消费参数，落点由调用方决定。
				let _ = p.arg(false)?;
			}
			"config" | "c" => {
				let type_ = p
					.arg(true)?
					.ok_or_else(|| format!("第 {line} 行: config 缺少类型"))?;
				check_name(&type_, line)?;
				let name = p.arg(false)?;
				p.assert_eol()?;
				if let Some(name) = &name {
					check_name(name, line)?;
				}
				sections.push(Section {
					name: name.clone().unwrap_or_default(),
					type_,
					anonymous: name.is_none(),
					options: Vec::new(),
				});
			}
			"option" | "o" => {
				let sec = sections
					.last_mut()
					.ok_or_else(|| format!("第 {line} 行: option 出现在第一个 config 之前"))?;
				let key = p
					.arg(true)?
					.ok_or_else(|| format!("第 {line} 行: option 缺少名称"))?;
				check_name(&key, line)?;
				let value = p
					.arg(true)?
					.ok_or_else(|| format!("第 {line} 行: option 缺少值"))?;
				p.assert_eol()?;
				set_option(sec, &key, Value::Single(value));
			}
			"list" | "l" => {
				let sec = sections
					.last_mut()
					.ok_or_else(|| format!("第 {line} 行: list 出现在第一个 config 之前"))?;
				let key = p
					.arg(true)?
					.ok_or_else(|| format!("第 {line} 行: list 缺少名称"))?;
				check_name(&key, line)?;
				let value = p
					.arg(true)?
					.ok_or_else(|| format!("第 {line} 行: list 缺少值"))?;
				p.assert_eol()?;
				match sec.options.iter_mut().find(|(k, _)| *k == key) {
					Some((_, Value::List(items))) => items.push(value),
					Some((_, slot)) => {
						let old = std::mem::replace(slot, Value::List(Vec::new()));
						let mut items: Vec<String> = old.as_list().into_iter().map(str::to_string).collect();
						items.push(value);
						*slot = Value::List(items);
					}
					None => sec.options.push((key, Value::List(vec![value]))),
				}
			}
			other => return Err(format!("第 {line} 行: 无效命令 {other}")),
		}
	}

	// 与 libuci file.c 一致：同名同类型的具名段合并为一个，类型不同报错。
	// 必须先合并再命名：libuci 的 n_section 只对「真正新增的段」递增，
	// 被合并掉的重复段不占计数。
	merge_duplicate_sections(&mut sections, package)?;
	// 匿名段名按合并后的位置生成（1-based，含具名段），与 libuci
	// `uci_fixup_section` 的 `++package->n_section` 一致。
	for (i, sec) in sections.iter_mut().enumerate() {
		if sec.anonymous {
			sec.name = anonymous_name(i + 1, &sec.type_);
		}
	}
	Ok(sections)
}

/// 合并同名段。libuci 默认行为：同名且同类型的段合并（后段选项接在前段之后），
/// 同名不同类型返回 `UCI_ERR_DUPLICATE`。
fn merge_duplicate_sections(sections: &mut Vec<Section>, package: &str) -> Result<(), String> {
	let mut i = 0;
	while i < sections.len() {
		let mut j = i + 1;
		while j < sections.len() {
			// 匿名段此时名字还是空串，不能拿空名互相匹配（否则所有匿名段会被并成一个）
			if sections[i].name.is_empty() || sections[j].name != sections[i].name {
				j += 1;
				continue;
			}
			if sections[j].type_ != sections[i].type_ {
				return Err(format!(
					"配置包 {package} 的段 {} 类型冲突（{} 与 {}）",
					sections[i].name, sections[i].type_, sections[j].type_
				));
			}
			let later = sections.remove(j);
			sections[i].options.extend(later.options);
		}
		i += 1;
	}
	Ok(())
}

fn check_name(name: &str, line: usize) -> Result<(), String> {
	// 与 libuci uci_validate_str 一致：段类型、段名、选项名仅允许
	// [A-Za-z0-9_]。更宽的名字真实 uci 也无法解析，不能写出它读不回的文件。
	if !valid_plain_name(name) {
		return Err(format!(
			"第 {line} 行: 名称 {name:?} 含非法字符（UCI 名称仅允许字母、数字与下划线）"
		));
	}
	Ok(())
}

struct Parser {
	chars: Vec<char>,
	pos: usize,
	line: usize,
}

impl Parser {
	fn new(text: &str) -> Self {
		Self {
			chars: text.chars().collect(),
			pos: 0,
			line: 1,
		}
	}

	fn eof(&self) -> bool {
		self.pos >= self.chars.len()
	}

	fn peek(&self) -> Option<char> {
		self.chars.get(self.pos).copied()
	}

	fn bump(&mut self) -> Option<char> {
		let c = self.peek()?;
		self.pos += 1;
		if c == '\n' {
			self.line += 1;
		}
		Some(c)
	}

	/// 跳过空行、缩进与注释（跨行）。
	fn skip_blank(&mut self) {
		loop {
			match self.peek() {
				Some(c) if c.is_whitespace() => {
					self.bump();
				}
				Some('#') => {
					while let Some(c) = self.bump() {
						if c == '\n' {
							break;
						}
					}
				}
				_ => return,
			}
		}
	}

	/// 读一个命令词（到空白、换行或行尾注释为止）。
	fn word(&mut self) -> Result<String, String> {
		let start = self.pos;
		while let Some(c) = self.peek() {
			if c.is_whitespace() || c == '#' || c == ';' {
				break;
			}
			self.bump();
		}
		if self.pos == start {
			return Err(format!("第 {} 行: 缺少命令", self.line));
		}
		Ok(self.chars[start..self.pos].iter().collect())
	}

	/// 解析一个参数（libuci `next_arg` 语义）。
	fn arg(&mut self, required: bool) -> Result<Option<String>, String> {
		self.skip_inline_ws();
		let mut out = String::new();
		let mut any = false;
		loop {
			match self.peek() {
				None => break,
				Some('\n') | Some('#') | Some(';') => break,
				Some('\'') => {
					any = true;
					self.bump();
					self.single_quoted(&mut out)?;
				}
				Some('"') => {
					any = true;
					self.bump();
					self.double_quoted(&mut out)?;
				}
				Some('\\') => {
					any = true;
					self.bump();
					match self.bump() {
						Some(c) => out.push(c),
						None => return Err(format!("第 {} 行: 反斜杠后缺少字符", self.line)),
					}
				}
				Some(c) if c == ' ' || c == '\t' || c == '\r' => break,
				Some(c) => {
					any = true;
					out.push(c);
					self.bump();
				}
			}
		}
		if !any {
			if required {
				return Err(format!("第 {} 行: 参数不足", self.line));
			}
			return Ok(None);
		}
		Ok(Some(out))
	}

	fn skip_inline_ws(&mut self) {
		// `\r` 也算空白：编辑器留下的 CRLF 文件要能正常解析（libuci 用 isspace）。
		while matches!(self.peek(), Some(' ') | Some('\t') | Some('\r')) {
			self.pos += 1;
		}
	}

	fn single_quoted(&mut self, out: &mut String) -> Result<(), String> {
		loop {
			match self.bump() {
				Some('\'') => return Ok(()),
				Some(c) => out.push(c),
				None => return Err(format!("第 {} 行: 单引号未闭合", self.line)),
			}
		}
	}

	fn double_quoted(&mut self, out: &mut String) -> Result<(), String> {
		loop {
			match self.bump() {
				Some('"') => return Ok(()),
				Some('\\') => match self.bump() {
					Some(c) => out.push(c),
					None => return Err(format!("第 {} 行: 双引号未闭合", self.line)),
				},
				Some(c) => out.push(c),
				None => return Err(format!("第 {} 行: 双引号未闭合", self.line)),
			}
		}
	}

	/// 语句结束后只允许注释、换行或另一个语句（`;`）。
	fn assert_eol(&mut self) -> Result<(), String> {
		self.skip_inline_ws();
		match self.peek() {
			None | Some('\n') | Some('\r') | Some('#') => Ok(()),
			Some(';') => {
				self.bump();
				Ok(())
			}
			Some(_) => Err(format!("第 {} 行: 参数过多", self.line)),
		}
	}
}

// ---------------------------------------------------------------------------
// 导出（写回配置文件）
// ---------------------------------------------------------------------------

/// 生成配置文件内容，格式与 libuci `uci_export(header = false)` 一致。
fn export(sections: &[Section]) -> String {
	let mut out = String::new();
	for sec in sections {
		out.push('\n');
		out.push_str("config ");
		out.push_str(&escape(&sec.type_));
		if !sec.anonymous {
			out.push_str(" '");
			out.push_str(&escape(&sec.name));
			out.push('\'');
		}
		out.push('\n');
		for (key, value) in &sec.options {
			match value {
				Value::Single(v) => {
					out.push_str("\toption ");
					out.push_str(&escape(key));
					out.push_str(" '");
					out.push_str(&escape(v));
					out.push_str("'\n");
				}
				Value::List(items) => {
					for item in items {
						out.push_str("\tlist ");
						out.push_str(&escape(key));
						out.push_str(" '");
						out.push_str(&escape(item));
						out.push_str("'\n");
					}
				}
			}
		}
	}
	out.push('\n');
	out
}

/// 生成 `uci show` 的输出文本（只读展示格式，不是配置文件格式）。
///
/// 匿名段按 libuci 的展示规则写成 `@type[index]`，而不是内部生成名；
/// 列表写成 `'a' 'b'`。这样输出与真实 `uci show` 逐字节一致。
fn export_show(pkg: &Package) -> String {
	let mut out = String::new();
	let mut anonymous_index: HashMap<&str, usize> = HashMap::new();
	for sec in &pkg.sections {
		let display = if sec.anonymous {
			let index = anonymous_index.entry(sec.type_.as_str()).or_insert(0);
			let name = format!("@{}[{}]", sec.type_, *index);
			*index += 1;
			name
		} else {
			sec.name.clone()
		};
		out.push_str(&pkg.name);
		out.push('.');
		out.push_str(&display);
		out.push('=');
		out.push_str(&sec.type_);
		out.push('\n');
		for (key, value) in &sec.options {
			out.push_str(&pkg.name);
			out.push('.');
			out.push_str(&display);
			out.push('.');
			out.push_str(key);
			out.push('=');
			match value {
				Value::Single(v) => {
					out.push('\'');
					out.push_str(&escape(v));
					out.push('\'');
				}
				Value::List(items) => {
					for (i, item) in items.iter().enumerate() {
						if i > 0 {
							out.push(' ');
						}
						out.push('\'');
						out.push_str(&escape(item));
						out.push('\'');
					}
				}
			}
			out.push('\n');
		}
	}
	out
}

/// libuci 的转义只有一条规则：`'` 写成 `'\''`，其余原样。
fn escape(s: &str) -> String {
	s.replace('\'', "'\\''")
}

// ---------------------------------------------------------------------------
// 增量文件（/tmp/.uci）读取
// ---------------------------------------------------------------------------

/// 把 `<savedir>/<package>` 里的增量记录应用到一个已解析的配置包上。
///
/// 行格式：`[命令字符]<pkg>.<section>[.<option>]=<值>`，命令字符取自
/// libuci `uci_command_char`：`+` 新增段、`-` 删除、`|` 列表加、`~` 列表删、
/// 无前缀为修改段类型或选项。删除行没有 `=` 与值。`@`（改名）与 `^`（重排）
/// 本项目不用，跳过并保持数据不变。
fn apply_delta(sections: &mut Vec<Section>, package: &str, path: &Path) -> Result<(), String> {
	let Ok(text) = std::fs::read_to_string(path) else {
		return Ok(());
	};
	for raw in text.lines() {
		let line = raw.trim();
		if line.is_empty() || line.starts_with('#') {
			continue;
		}
		let (cmd, body) = match line.chars().next() {
			Some(c) if "+-|~@^".contains(c) => (c, &line[1..]),
			_ => ('\0', line),
		};
		let (lhs, value) = match body.split_once('=') {
			Some((lhs, rhs)) => (lhs, Some(unquote(rhs))),
			None if cmd == '-' => (body, None),
			// 半行/残行（进程在 O_APPEND 中途崩溃）直接丢弃，不让整个
			// 配置包因增量文件损坏而不可读。
			None => continue,
		};
		let mut parts = lhs.split('.');
		let Some(pkg) = parts.next() else { continue };
		let Some(section) = parts.next() else { continue };
		let option = parts.next();
		if pkg != package {
			continue;
		}

		match cmd {
			'@' | '^' => continue,
			'-' => {
				let Ok(Some(si)) = section_index(sections, section) else {
					continue;
				};
				match option {
					Some(option) => delete_option(&mut sections[si], option),
					None => {
						sections.remove(si);
					}
				}
			}
			'|' => {
				let (Some(option), Some(value)) = (option, value) else {
					continue;
				};
				let Ok(Some(si)) = section_index(sections, section) else {
					continue;
				};
				let sec = &mut sections[si];
				match sec.options.iter_mut().find(|(k, _)| k == option) {
					Some((_, Value::List(items))) => items.push(value),
					Some(slot) => {
						let old = std::mem::replace(&mut slot.1, Value::List(Vec::new()));
						let mut items: Vec<String> = old.as_list().into_iter().map(str::to_string).collect();
						items.push(value);
						slot.1 = Value::List(items);
					}
					None => sec
						.options
						.push((option.to_string(), Value::List(vec![value]))),
				}
			}
			'~' => {
				let (Some(option), Some(value)) = (option, value) else {
					continue;
				};
				if let Ok(Some(si)) = section_index(sections, section) {
					if let Some((_, Value::List(items))) = sections[si]
						.options
						.iter_mut()
						.find(|(k, _)| k == option)
					{
						items.retain(|x| *x != value);
					}
				}
			}
			'+' => {
				let Some(value) = value else { continue };
				match option {
					// 带选项的 `+` 行：目标段必须已由前面的建段行创建。
					Some(option) => {
						if let Ok(Some(si)) = section_index(sections, section) {
							set_option(&mut sections[si], option, Value::Single(value));
						}
					}
					None => {
						if matches!(section_index(sections, section), Ok(None)) {
							// `uci add` 产生的匿名段：名字由增量行给出，导出时不写名字。
							sections.push(Section {
								name: section.to_string(),
								type_: value,
								anonymous: true,
								options: Vec::new(),
							});
						}
					}
				}
			}
			_ => {
				let Some(value) = value else { continue };
				match option {
					Some(option) => {
						// 选项级 CHANGE 行：段不存在说明建段行已被删或损坏，跳过。
						if let Ok(Some(si)) = section_index(sections, section) {
							set_option(&mut sections[si], option, Value::Single(value));
						}
					}
					None => match section_index(sections, section) {
						Ok(Some(si)) => sections[si].type_ = value,
						// `uci set pkg.name=type` 建的具名段。
						Ok(None) => sections.push(Section {
							name: section.to_string(),
							type_: value,
							anonymous: false,
							options: Vec::new(),
						}),
						Err(_) => continue,
					},
				}
			}
		}
	}
	Ok(())
}

/// 解析增量文件里的值：可能是裸串，也可能被单/双引号包裹。
fn unquote(raw: &str) -> String {
	let mut p = Parser::new(raw.trim_end_matches('\n'));
	p.arg(false).ok().flatten().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 匿名段命名（与 libuci `uci_fixup_section` 同算法）
// ---------------------------------------------------------------------------

/// 匿名段名，与 libuci `uci_fixup_section` 同算法：
/// `cfg` + 两位十六进制段序号 + 四位十六进制哈希。
///
/// 哈希**只取段类型**：libuci 在段刚创建、选项还没解析时就 fixup 名字，
/// 那时 options 为空。把选项键值也哈希进去会生成与真实 uci 不同的名字，
/// 导致 `uci get pkg.cfgXXXX` 这类引用对不上、增量 ADD 被静默跳过。
fn anonymous_name(counter: usize, type_: &str) -> String {
	let hash = djbhash(u32::MAX, type_);
	format!("cfg{counter:02x}{:04x}", hash % (1 << 16))
}

/// D. J. Bernstein 哈希，与 libuci `list.c` 的实现一致。
fn djbhash(mut hash: u32, s: &str) -> u32 {
	if hash == u32::MAX {
		hash = 5381;
	}
	for b in s.bytes() {
		hash = hash.wrapping_shl(5).wrapping_add(hash).wrapping_add(b as u32);
	}
	hash & 0x7FFF_FFFF
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::system::test_support::TempDir;

	const SAMPLE: &str = "\
config config 'main'
\toption port '8765'
\tlist names 'a'
\tlist names 'b'

config schedule 'night'
\toption enabled '1'
";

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

	fn delta_of(dir: &Path) -> String {
		std::fs::read_to_string(dir.join("delta").join("mt5700d")).unwrap_or_default()
	}

	#[test]
	fn show_reads_sections_options_and_lists() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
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
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(uci.show("no_such_pkg").is_err());
	}

	#[test]
	fn show_text_matches_uci_show_format() {
		let (_t, dir) = confdir(&[(
			"mt5700d",
			"config zone\n\toption name 'lan'\n\n\
			 config zone\n\toption name 'wan'\n\tlist network 'MT5700M'\n\tlist network \"wan's\"\n\n\
			 config mt5700d 'config'\n\toption port '8765'\n\tlist names 'a'\n\tlist names 'b'\n",
		)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let text = uci.show_text("mt5700d").unwrap();
		assert_eq!(
			text,
			"mt5700d.@zone[0]=zone\n\
			 mt5700d.@zone[0].name='lan'\n\
			 mt5700d.@zone[1]=zone\n\
			 mt5700d.@zone[1].name='wan'\n\
			 mt5700d.@zone[1].network='MT5700M' 'wan'\\''s'\n\
			 mt5700d.config=mt5700d\n\
			 mt5700d.config.port='8765'\n\
			 mt5700d.config.names='a' 'b'\n"
		);
	}

	#[test]
	fn get_scalar_and_extended_syntax() {
		let (_t, dir) = confdir(&[(
			"system",
			"config system 'system'\n\toption timezone 'CST-8'\n",
		)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("system.system.timezone").unwrap(),
			Some(Value::Single("CST-8".to_string()))
		);
		assert_eq!(
			uci.get("system.@system[0].timezone").unwrap(),
			Some(Value::Single("CST-8".to_string()))
		);
		assert_eq!(uci.get("system.@system[-1].timezone").unwrap(), Some(Value::Single("CST-8".to_string())));
		assert_eq!(uci.get("system.system.nope").unwrap(), None);
		assert_eq!(uci.get("system.nosuch.timezone").unwrap(), None);
	}

	#[test]
	fn set_persists_after_commit() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		{
			let mut uci = Uci::open(Some(&dir)).unwrap();
			uci.set("mt5700d.main.port", "9999").unwrap();
			assert!(read_back(&dir).contains("8765"), "未提交前磁盘文件不应变化");
			uci.commit("mt5700d").unwrap();
		}
		let text = read_back(&dir);
		assert!(text.contains("9999"), "提交后应写入新值: {text}");
		assert!(!text.contains("8765"));

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("9999".to_string()))
		);
	}

	#[test]
	fn set_creates_new_option_and_section() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.brand_new", "1").unwrap();
		// 新建段走 add_section（等价 `uci set mt5700d.fresh=config`），
		// libuci 不允许对不存在的段直接设选项。
		uci.add_section("mt5700d.fresh", "config").unwrap();
		uci.set("mt5700d.fresh.option_a", "x").unwrap();
		uci.commit("mt5700d").unwrap();
		let text = read_back(&dir);
		assert!(text.contains("brand_new"), "{text}");
		assert!(text.contains("config config 'fresh'"), "{text}");

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.fresh.option_a").unwrap(),
			Some(Value::Single("x".to_string()))
		);
	}

	#[test]
	fn set_on_missing_section_is_rejected() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(uci.set("mt5700d.nosuch.opt", "x").is_err());
		assert!(uci.add_list("mt5700d.nosuch.names", "x").is_err());
		// @type[N] 不存在同样拒绝
		assert!(uci.set("mt5700d.@schedule[7].x", "1").is_err());
		assert!(!delta_of(&dir).contains("nosuch"));
	}

	#[test]
	fn add_section_is_idempotent_for_same_type() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.add_section("mt5700d.main", "config").unwrap();
		assert!(uci.add_section("mt5700d.main", "other").is_err(), "类型冲突应报错");
		let delta = delta_of(&dir);
		assert_eq!(delta, "", "已存在的同名同类型段不应产生增量");
	}

	#[test]
	fn add_anonymous_generates_name_and_exports_without_name() {
		let (_t, dir) = confdir(&[("firewall", "config zone 'wan'\n\toption name 'wan'\n")]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		// 已有一个具名 zone 占位：新匿名段序号应为 2（libuci 按全部段计数）。
		let name = uci.add_anonymous("firewall", "rule").unwrap();
		assert_eq!(name.len(), 9, "cfg + 两位序号 + 四位哈希: {name}");
		assert!(name.starts_with("cfg02"), "{name}");
		assert!(uci.set(&format!("firewall.{name}.name"), "at_rpc_wan_allow").is_ok());
		uci.commit("firewall").unwrap();

		let text = std::fs::read_to_string(dir.join("firewall")).unwrap();
		assert!(
			text.contains("config rule\n\toption name 'at_rpc_wan_allow'"),
			"匿名段不得写段名: {text}"
		);
		let show = uci.show_text("firewall").unwrap();
		assert!(show.contains("firewall.@rule[0]=rule"), "{show}");
		assert!(
			show.contains("firewall.@rule[0].name='at_rpc_wan_allow'"),
			"{show}"
		);

		// 重新打开后匿名段仍可按键访问（名字来自导出时重建的 fixup 结果）。
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get(&format!("firewall.{name}.name")).unwrap(),
			Some(Value::Single("at_rpc_wan_allow".to_string()))
		);
	}

	#[test]
	fn empty_set_deletes_option_like_libuci() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "").unwrap();
		assert_eq!(uci.get("mt5700d.main.port").unwrap(), None);
		assert!(delta_of(&dir).contains("-mt5700d.main.port"));
		// 不存在的选项：静默成功（uci -q delete 语义）
		uci.set("mt5700d.main.never_existed", "").unwrap();
		uci.commit("mt5700d").unwrap();
		let text = read_back(&dir);
		assert!(!text.contains("port"), "{text}");
	}

	#[test]
	fn crlf_files_are_parsed() {
		let (_t, dir) = confdir(&[(
			"mt5700d",
			"config config 'main'\r\n\toption port '8765'\r\n\tlist names 'a'\r\n",
		)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("8765".to_string()))
		);
	}

	#[test]
	fn duplicate_named_sections_merge_or_conflict() {
		// 同名同类型 → 合并（libuci file.c 行为）
		let sections = parse_config(
			"t",
			"config config 'main'\n\toption a '1'\n\nconfig config 'main'\n\toption b '2'\n",
		)
		.unwrap();
		assert_eq!(sections.len(), 1);
		assert_eq!(sections[0].get_str("a"), Some("1"));
		assert_eq!(sections[0].get_str("b"), Some("2"));

		// 同名不同类型 → 报错
		let err = parse_config(
			"t",
			"config config 'main'\nconfig zone 'main'\n",
		)
		.unwrap_err();
		assert!(err.contains("类型冲突"), "{err}");
	}

	#[test]
	fn invalid_names_are_rejected() {
		assert!(parse_config("t", "config config 'my-name'\n").is_err());
		assert!(parse_config("t", "config config 'm'\n\toption a-b 'x'\n").is_err());
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(uci.set("mt5700d.main.a-b", "x").is_err());
		assert!(uci.set("mt5700d.main.合法", "x").is_err());
		assert!(uci.add_section("mt5700d.new-sec", "config").is_err());
	}

	#[cfg(unix)]
	#[test]
	fn commit_preserves_file_mode() {
		use std::os::unix::fs::PermissionsExt;
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let path = dir.join("mt5700d");
		std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "4321").unwrap();
		uci.commit("mt5700d").unwrap();
		let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
		assert_eq!(mode, 0o600, "commit 后必须保留 0600（含 AppSecret 的场景）");
	}

	#[cfg(unix)]
	#[test]
	fn delta_dir_is_private() {
		use std::os::unix::fs::PermissionsExt;
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "1").unwrap();
		let mode = std::fs::metadata(dir.join("delta")).unwrap().permissions().mode() & 0o777;
		assert_eq!(mode, 0o700, "增量目录在 commit 前暂存敏感值，仅属主可入");
	}

	#[test]
	fn revert_resolves_type_index_selector() {
		let (_t, dir) = confdir(&[(
			"mt5700d",
			"config zone\n\toption name 'lan'\n\nconfig zone\n\toption name 'wan'\n",
		)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.@zone[1].name", "wan2").unwrap();
		uci.revert("mt5700d.@zone[1].name").unwrap();
		let delta = delta_of(&dir);
		assert_eq!(delta, "", "@type[N] revert 应过滤掉对应内部名的增量: {delta}");
		assert_eq!(
			uci.get("mt5700d.@zone[1].name").unwrap(),
			Some(Value::Single("wan".to_string()))
		);
	}

	#[test]
	fn torn_delta_line_is_skipped() {
		let (t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let delta = t.join("config").join("delta");
		std::fs::create_dir_all(&delta).unwrap();
		std::fs::write(
			delta.join("mt5700d"),
			"mt5700d.main.po",
		)
		.unwrap(); // 进程崩溃留下的半行
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("8765".to_string())),
			"半行增量不应让整包不可读"
		);
		// 半行之后追加的有效增量仍要生效
		drop(uci);
		std::fs::write(
			delta.join("mt5700d"),
			"mt5700d.main.po\nmt5700d.main.port='1111'\n",
		)
		.unwrap();
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("1111".to_string()))
		);
	}

	#[test]
	fn add_and_del_list() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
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
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.delete("mt5700d.main.port").unwrap();
		uci.commit("mt5700d").unwrap();
		assert!(!read_back(&dir).contains("port"));
		assert_eq!(uci.get("mt5700d.main.port").unwrap(), None);
	}

	#[test]
	fn revert_discards_uncommitted_change() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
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
		let tricky = "it's a \"quoted\" value";
		{
			let mut uci = Uci::open(Some(&dir)).unwrap();
			uci.set("mt5700d.main.note", tricky).unwrap();
			uci.commit("mt5700d").unwrap();
		}
		// 落盘形态必须是 libuci 认可的 '\'' 转义
		let written = read_back(&dir);
		assert!(written.contains(r"it'\''s"), "{written}");

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.note").unwrap(),
			Some(Value::Single(tricky.to_string()))
		);
	}

	#[test]
	fn set_rejects_newline() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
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
		let got = Uci::new().and_then(|mut u| u.show("mt5700d"));
		std::env::remove_var("MT5700_UCI_DIR");

		let pkg = got.unwrap();
		assert_eq!(pkg.section("main").unwrap().get_str("port"), Some("8765"));
		assert!(dir.join("delta").is_dir(), "覆盖时也应建好增量目录");
	}

	#[test]
	fn comments_and_double_quotes_are_parsed() {
		// 注意 \\' 才是文件里的反斜杠；Rust 字面量里的 \' 只是单引号。
		let text = "# 注释\nconfig sys 'sys' # 行尾注释\n\toption a \"x y\"\n\toption b 'p'\\''q'\n";
		let sections = parse_config("t", text).unwrap();
		assert_eq!(sections.len(), 1);
		assert_eq!(sections[0].get_str("a"), Some("x y"));
		assert_eq!(sections[0].get_str("b"), Some("p'q"));
	}

	#[test]
	fn too_many_arguments_is_rejected() {
		// `uci show` 的显示形式不是文件格式，写进文件必须报错。
		let err = parse_config("t", "config a 'b'\n\tlist n 'a' 'b'\n").unwrap_err();
		assert!(err.contains("参数过多"), "{err}");
	}

	#[test]
	fn anonymous_section_gets_generated_name() {
		let text = "config interface\n\toption proto 'static'\n";
		let pkg = parse_config("t", text).unwrap();
		assert!(pkg[0].anonymous);
		assert!(pkg[0].name.starts_with("cfg"), "{}", pkg[0].name);
		assert_eq!(pkg[0].name.len(), 9);
		// 具名段导出时不带生成名，匿名段导出时不写名字
		let exported = export(&pkg);
		assert!(exported.contains("config interface\n"), "{exported}");
		assert!(!exported.contains("'cfg"), "{exported}");
	}

	#[test]
	fn anonymous_name_hashes_type_only_and_counts_all_sections() {
		// 同类型、不同选项的两个匿名段：哈希部分必须相同（libuci 只哈希类型），
		// 序号部分按「含具名段」的 1-based 位置递增。
		let text = "config interface 'wan'\n\toption proto 'dhcp'\n\
			config interface\n\toption proto 'static'\n\
			config interface\n\toption proto 'pppoe'\n";
		let pkg = parse_config("t", text).unwrap();
		assert_eq!(pkg.len(), 3);
		assert_eq!(pkg[0].name, "wan");
		let suffix = &pkg[1].name[5..];
		assert_eq!(&pkg[2].name[5..], suffix, "选项内容不得影响哈希");
		assert_eq!(&pkg[1].name[..5], "cfg02", "具名段也占序号");
		assert_eq!(&pkg[2].name[..5], "cfg03");
		assert_eq!(
			pkg[1].name,
			format!("cfg02{:04x}", djbhash(u32::MAX, "interface") % (1 << 16))
		);
	}

	#[test]
	fn duplicate_named_sections_merge_before_naming() {
		// 重复具名段被合并不占序号：后面的匿名段应是 cfg02 而不是 cfg03。
		let text = "config interface 'wan'\n\toption proto 'dhcp'\n\
			config interface 'wan'\n\toption mtu '1500'\n\
			config interface\n\toption proto 'static'\n";
		let pkg = parse_config("t", text).unwrap();
		assert_eq!(pkg.len(), 2);
		assert_eq!(pkg[0].get_str("mtu"), Some("1500"));
		assert!(pkg[1].name.starts_with("cfg02"), "{}", pkg[1].name);
	}

	#[test]
	fn package_name_rejects_path_traversal() {
		assert!(valid_package_name("mt5700d"));
		assert!(valid_package_name("wireless"));
		assert!(valid_package_name("my-pkg_2"));
		for bad in ["", "../etc/passwd", "..\\..\\x", "/etc/passwd", "a.b", "a/b", "a\\b", "a\0b"] {
			assert!(!valid_package_name(bad), "{bad:?} 应被拒绝");
		}
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert!(uci.show("../mt5700d").is_err());
		assert!(uci.get("../mt5700d.main.port").is_err());
		assert!(uci.set("../mt5700d.main.port", "1").is_err());
	}

	#[test]
	fn export_roundtrips_through_parser() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let pkg = uci.show("mt5700d").unwrap();
		let text = export(&pkg.sections);
		let again = parse_config("mt5700d", &text).unwrap();
		assert_eq!(pkg.sections, again);
	}

	#[test]
	fn delta_file_is_merged_on_load() {
		let (t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let delta = t.join("config").join("delta");
		std::fs::create_dir_all(&delta).unwrap();
		std::fs::write(
			delta.join("mt5700d"),
			"mt5700d.main.port='1111'\n|mt5700d.main.names='c'\n-mt5700d.night.enabled=\n",
		)
		.unwrap();

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("1111".to_string())),
			"增量文件里的改动必须对读取可见"
		);
		assert_eq!(
			uci.get("mt5700d.main.names").unwrap(),
			Some(Value::List(vec!["a".into(), "b".into(), "c".into()]))
		);
		assert_eq!(uci.get("mt5700d.night.enabled").unwrap(), None);

		// commit 把增量合并进正文后清空增量文件，且不丢其他进程的改动
		uci.commit("mt5700d").unwrap();
		assert!(read_back(&dir).contains("1111"));
		assert_eq!(delta_of(&dir), "", "commit 后增量文件应被截断为空");
	}

	#[test]
	fn changes_go_to_delta_before_commit() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "2222").unwrap();
		uci.add_section("mt5700d.fresh", "config").unwrap();
		uci.set("mt5700d.fresh.option_a", "x").unwrap();
		uci.add_list("mt5700d.main.names", "c").unwrap();
		uci.del_list("mt5700d.main.names", "a").unwrap();
		uci.delete("mt5700d.night.enabled").unwrap();

		let expected = concat!(
			"mt5700d.main.port='2222'\n",
			"mt5700d.fresh='config'\n",
			"mt5700d.fresh.option_a='x'\n",
			"|mt5700d.main.names='c'\n",
			"~mt5700d.main.names='a'\n",
			"-mt5700d.night.enabled\n",
		);
		assert_eq!(delta_of(&dir), expected);
		assert!(!read_back(&dir).contains("2222"), "提交前正文不应变化");

		uci.commit("mt5700d").unwrap();
		assert_eq!(delta_of(&dir), "", "提交后增量文件应被截断为空");
		let text = read_back(&dir);
		assert!(text.contains("2222"), "{text}");
		assert!(text.contains("config config 'fresh'"), "{text}");
		assert!(!text.contains("enabled"), "{text}");
	}

	#[test]
	fn revert_filters_matching_delta_records() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "3333").unwrap();
		uci.set("mt5700d.main.extra", "keep").unwrap();
		uci.revert("mt5700d.main.port").unwrap();

		let delta = delta_of(&dir);
		assert!(!delta.contains("port"), "{delta}");
		assert!(delta.contains("mt5700d.main.extra='keep'"), "{delta}");
		assert_eq!(
			uci.get("mt5700d.main.port").unwrap(),
			Some(Value::Single("8765".to_string()))
		);
		assert_eq!(
			uci.get("mt5700d.main.extra").unwrap(),
			Some(Value::Single("keep".to_string()))
		);
	}

	#[test]
	fn delta_remove_line_without_value_deletes_section() {
		let (t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let delta = t.join("config").join("delta");
		std::fs::create_dir_all(&delta).unwrap();
		std::fs::write(delta.join("mt5700d"), "-mt5700d.night\n").unwrap();

		let mut uci = Uci::open(Some(&dir)).unwrap();
		let pkg = uci.show("mt5700d").unwrap();
		assert!(pkg.section("night").is_none());
	}

	#[test]
	fn revert_rejects_unknown_type_index_selector() {
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		uci.set("mt5700d.main.port", "5555").unwrap();
		let err = uci.revert("mt5700d.@schedule[7].x").unwrap_err();
		assert!(err.contains("不存在"), "{err}");
		// 未匹配的选择器不能误删其它段的增量
		assert!(delta_of(&dir).contains("5555"), "revert 失败时增量应保留");
	}

	#[test]
	fn set_errors_never_leak_secret_value() {
		// qqqr 把明文 AppSecret 交给 Uci::set；旧 run_cmd/redact_args 删除后，
		// 这条约束必须由新写入路径继续保证：错误串会回到 LuCI 页面与日志。
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let mut uci = Uci::open(Some(&dir)).unwrap();
		let secret = "abc123SECRET";
		let err = uci
			.set("mt5700d.main.qq_app_secret", &format!("a\n{secret}"))
			.unwrap_err();
		assert!(!err.contains(secret), "{err}");
		let err = uci.set("mt5700d.nosuch.qq_app_secret", secret).unwrap_err();
		assert!(!err.contains(secret), "{err}");
	}

	#[cfg(unix)]
	#[test]
	fn concurrent_commits_keep_both_changes() {
		// 两个上下文各自追加增量、并发提交：正文与增量都必须走同一个 inode，
		// 否则后一次提交会把前一次的改动吞掉（rename 换 inode 时的旧锁问题）。
		use std::sync::{Arc, Barrier};
		let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
		let barrier = Arc::new(Barrier::new(3));
		let spawn_commit = |key: &'static str, barrier: Arc<Barrier>, dir: std::path::PathBuf| {
			std::thread::spawn(move || {
				let mut uci = Uci::open(Some(&dir)).unwrap();
				uci.set(&format!("mt5700d.main.{key}"), "1").unwrap();
				barrier.wait();
				uci.commit("mt5700d").unwrap();
			})
		};
		let a = spawn_commit("from_a", Arc::clone(&barrier), dir.clone());
		let b = spawn_commit("from_b", Arc::clone(&barrier), dir.clone());
		barrier.wait();
		a.join().unwrap();
		b.join().unwrap();

		let mut uci = Uci::open(Some(&dir)).unwrap();
		assert_eq!(
			uci.get("mt5700d.main.from_a").unwrap(),
			Some(Value::Single("1".to_string()))
		);
		assert_eq!(
			uci.get("mt5700d.main.from_b").unwrap(),
			Some(Value::Single("1".to_string()))
		);
		assert_eq!(delta_of(&dir), "", "提交后不应残留增量");
	}

	#[test]
	fn commit_failure_rolls_back_original_text() {
		// 配置文件被外部换成只读时写回失败，原文必须还在（不能留下半写文件）。
		// 非 unix 平台没有可靠的权限位语义，仅在 unix 上断言。
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			let (_t, dir) = confdir(&[("mt5700d", SAMPLE)]);
			let mut uci = Uci::open(Some(&dir)).unwrap();
			uci.set("mt5700d.main.port", "4321").unwrap();
			let path = dir.join("mt5700d");
			std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
			let result = uci.commit("mt5700d");
			std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
			// root 下 CAP_DAC_OVERRIDE 会让写成功，因此只验证「不出现半写文件」：
			// 成功时是完整新值，失败时是完整原文，二选一。
			let text = read_back(&dir);
			let ok_new = text.contains("4321") && !text.contains("8765");
			let ok_old = text.contains("8765") && !text.contains("4321");
			assert!(ok_new || ok_old, "提交结果既不是完整新值也不是完整原文: {text}");
			let _ = result;
		}
	}
}
