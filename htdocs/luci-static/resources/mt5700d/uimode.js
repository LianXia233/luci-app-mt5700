// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require baseclass';
/* global L */
/**
 * mt5700d/uimode.js —— 全局 UI Mode Manager
 * ---------------------------------------------------------------------------
 * 普通模式（normal）与极简模式（minimal）共用的唯一状态源。
 *
 * 设计约束（对应本次双 UI 重构需求）：
 *   - 状态写在 <html data-ui-mode="normal|minimal">，CSS 一次命中全页；
 *     弹窗挂在 document.body 下，同样是该属性的后代，自动跟随当前模式。
 *   - 切换只改属性 + 重绘图标，不重建页面 / 业务组件 / 轮询 / 定时器；
 *     不触碰 AT 指令、短信、拨号、USB、网络配置与后台服务。
 *   - 配置沿用现有 UCI：mt5700d.config.ui_mode（read/write 权限已在
 *     root/usr/share/rpcd/acl.d/luci-app-mt5700.json 中，无需改 ACL、无需新后端）。
 *     写入通过 ACL 已授权的 ubus file read/write 直接更新 /etc/config/mt5700d
 *     中首个 config 段的 ui_mode 行（其余字节与行尾格式原样保留），并回读校验。
 *     注意：不能走 uci commit —— init.d 的 procd_add_reload_trigger "mt5700d"
 *     监听 config.change，任何 uci commit 都会触发后端全量重启；直接 file.write
 *     不发 config.change、不产会话 delta、不调 apply，后端 PID 完全不变。
 *   - 默认 normal；非法值 / 读取失败一律安全回退 normal。
 *   - 刷新 / 跨页面 / 重新登录后保持一致：每次模块求值都从 UCI 重新校准；
 *     sessionStorage 只保存「上次已确认的模式」作为首屏同步提示值，避免
 *     异步读 UCI 期间闪一下普通模式，权威值始终以 UCI 为准。
 *   - 模块级单例：boot() 幂等，document 上的点击委托只注册一次，
 *     onChange 去重，避免重复初始化与重复注册事件。
 */

var AtUimode = (function () {
	var api = {};

	var DEFAULT = 'normal';
	var VALID = ['normal', 'minimal'];
	var ATTR = 'data-ui-mode';
	var DECORATED = 'data-mt-uimode-decorated';
	var STORAGE_KEY = 'mt5700d:ui-mode-hint';
	var UCI_PACKAGE = 'mt5700d';
	var UCI_SECTION = 'config';
	var UCI_OPTION = 'ui_mode';
	var CONFIG_FILE = '/etc/config/mt5700d';
	var EVENT = 'mt5700:uimodechange';

	var current = DEFAULT;
	var listeners = [];
	var booted = false;
	var delegateBound = false;
	var bootPromise = null;
	var panelOpen = false;

	/* 启动竞态：用户可能在首次 L.uci.load() 返回前就点了切换。
	 * 这一格记住「用户显式选过、但 boot 还没校准完」的模式，boot 的权威校准
	 * 看到它就放手，否则旧配置会把刚切过去的界面顶回去（而保存却已成功）。 */
	var pendingSelection = null;
	var bootSettled = false;
	/* 串行持久化队列 + 最新请求序号：快速连点时按点击顺序落盘，最终值一定是最后一次选择；
	 * 过期请求的回调不得覆盖最新模式或把状态栏改回旧结论。 */
	var saveQueue = Promise.resolve();
	var latestSeq = 0;
	var confirmedMode = DEFAULT;

	/* ================= 纯函数（可单测） ================= */

	api.modes = VALID.slice();
	api.defaultMode = DEFAULT;
	api.option = { package: UCI_PACKAGE, section: UCI_SECTION, option: UCI_OPTION };

	api.isValid = function (v) {
		return v === 'normal' || v === 'minimal';
	};

	/* 严格校验：只允许 normal / minimal，其它（含空、大小写差异、对象）回退 normal */
	api.normalize = function (v) {
		return api.isValid(v) ? v : DEFAULT;
	};

	api.label = function (v) {
		return api.normalize(v) === 'minimal' ? '极简模式' : '普通模式';
	};

	/**
	 * 纯函数：只改首个 config 段里的 option ui_mode，其余内容（含其它段同名项、
	 * 缩进、空行、CRLF/LF、末尾换行）逐字节保留。mode 已严格限制为 normal|minimal。
	 */
	api.replaceUiModeOption = function (text, mode) {
		var m = api.normalize(mode);
		var src = String(text == null ? '' : text);
		var lines = src.split(/\r\n|\n|\r/);
		var sepMatch = src.match(/\r\n|\n/);
		var sep = sepMatch ? sepMatch[0] : '\n';
		/* 保留末尾空行对应的换行结构：split 后 pop 回尾部空串拼接等价于原换行 */
		var start = -1;
		var end = lines.length;
		for (var i = 0; i < lines.length; i++) {
			if (/^[ \t]*config[ \t]/.test(lines[i])) {
				if (start < 0) { start = i; }
				else { end = i; break; }
			}
		}
		var lineRe = /^([ \t]*)option[ \t]+ui_mode\b[^\r\n]*$/;
		if (start >= 0) {
			var found = false;
			for (var j = start + 1; j < end; j++) {
				if (lineRe.test(lines[j])) {
					if (!found) {
						lines[j] = lines[j].replace(lineRe, '$1option ui_mode \'' + m + '\'');
						found = true;
					} else {
						lines.splice(j, 1);
						j--; end--;
					}
				}
			}
			if (!found) lines.splice(start + 1, 0, '\toption ui_mode \'' + m + '\'');
		} else {
			lines.unshift("config mt5700d 'config'", "\toption ui_mode '" + m + "'");
		}
		return lines.join(sep);
	};

	api.extractUiMode = function (text) {
		var src = String(text == null ? '' : text);
		var lines = src.split(/\r\n|\n|\r/);
		var inFirst = false;
		for (var i = 0; i < lines.length; i++) {
			if (/^[ \t]*config[ \t]/.test(lines[i])) {
				if (!inFirst) { inFirst = true; continue; }
				break;
			}
			if (inFirst) {
				var mm = lines[i].match(/^[ \t]*option[ \t]+ui_mode[ \t]+['"]?([^'"]*?)['"]?[ \t]*$/);
				if (mm) return mm[1];
			}
		}
		return null;
	};

	api.current = function () { return current; };

	/* ================= 环境小工具 ================= */

	function docEl() {
		try {
			return (typeof document !== 'undefined' && document.documentElement)
				? document.documentElement : null;
		} catch (e) { return null; }
	}

	function readHint() {
		try {
			if (typeof window !== 'undefined' && window.sessionStorage) {
				return window.sessionStorage.getItem(STORAGE_KEY);
			}
		} catch (e) { /* 隐私模式 / 禁用存储 */ }
		return null;
	}

	function writeHint(v) {
		try {
			if (typeof window !== 'undefined' && window.sessionStorage) {
				window.sessionStorage.setItem(STORAGE_KEY, v);
			}
		} catch (e) { /* 静默：hint 只是加速首屏，失败不影响功能 */ }
	}

	function notify(mode) {
		for (var i = 0; i < listeners.length; i++) {
			try { listeners[i](mode); } catch (e) { /* 单个回调异常不阻断 */ }
		}
		if (typeof document !== 'undefined' && document.documentElement
			&& typeof window !== 'undefined' && window.CustomEvent) {
			try {
				document.documentElement.dispatchEvent(new window.CustomEvent(EVENT, {
					detail: { mode: mode }, bubbles: false
				}));
			} catch (e) { /* 老引擎降级为仅 listeners */ }
		}
	}

	/* 同步所有由 decorate() 标记的弹窗 / 浮层节点上的模式标记 */
	function syncDecorated(mode) {
		if (typeof document === 'undefined' || !document.querySelectorAll) return;
		var nodes = document.querySelectorAll('[' + DECORATED + ']');
		for (var i = 0; i < nodes.length; i++) {
			try { nodes[i].setAttribute(ATTR, mode); } catch (e) { /* ignore */ }
		}
	}

	/* 同步所有模式切换控件的选中态（无实例监听器，不会泄漏） */
	function syncSwitches(mode) {
		if (typeof document === 'undefined' || !document.querySelectorAll) return;
		var btns = document.querySelectorAll('[data-mt-uimode-value]');
		for (var i = 0; i < btns.length; i++) {
			var v = btns[i].getAttribute('data-mt-uimode-value');
			var on = (v === mode);
			try {
				btns[i].setAttribute('aria-pressed', on ? 'true' : 'false');
				btns[i].classList.toggle('is-active', on);
			} catch (e) { /* ignore */ }
		}
	}

	/* 只改外观状态，不写 UCI、不重建任何业务组件 */
	function applyDom(mode) {
		var root = docEl();
		if (root) {
			try {
				root.setAttribute(ATTR, mode);
				root.setAttribute('data-ui-mode-ready', '1');
			} catch (e) { /* 极老引擎降级 */ }
		}
		writeHint(mode);
		syncDecorated(mode);
		syncSwitches(mode);
		/* 模式已变，面板里的上一次操作结果随之失效，清空避免显示过期结论
		 * （例如点了「普通」后又从别处切回极简，状态行仍写着「已保存：普通模式」）。 */
		try {
			var statusBox = document.getElementById(STATUS_ID);
			if (statusBox) {
				statusBox.className = 'mt-uimode-status';
				statusBox.textContent = '';
			}
		} catch (e) { /* 面板未挂载时跳过 */ }
		/* 图标按模式重绘：只替换 <svg> 内部图元 */
		try {
			if (typeof window !== 'undefined' && window.AtIcons
				&& typeof window.AtIcons.refresh === 'function') {
				window.AtIcons.refresh();
			}
		} catch (e) { /* ignore */ }
		notify(mode);
		return mode;
	}

	/* ================= UCI 读写（沿用现有 ACL 与权限机制，不新增后端） ================= */

	function uciAvailable() {
		try {
			return !!(typeof L !== 'undefined' && L.uci
				&& typeof L.uci.load === 'function'
				&& typeof L.uci.get === 'function');
		} catch (e) { return false; }
	}

	/* 读取失败 / 未配置 → null → normalize 回退 normal */
	function loadFromUci() {
		return new Promise(function (resolve) {
			if (!uciAvailable()) { resolve(null); return; }
			try {
				Promise.resolve(L.uci.load(UCI_PACKAGE)).then(function () {
					resolve(L.uci.get(UCI_PACKAGE, UCI_SECTION, UCI_OPTION));
				}, function () { resolve(null); });
			} catch (e) { resolve(null); }
		});
	}
	api.loadFromUci = loadFromUci;

	/* 直接经 ubus file read/write 写 /etc/config/mt5700d（ACL 已授权 read/write），
	 * 不触发 procd config.change reload 触发器，也不写会话 delta。 */
	var fileRpcCache = null;
	function fileRpc() {
		if (fileRpcCache) return fileRpcCache;
		if (typeof L === 'undefined' || !L.rpc || typeof L.rpc.declare !== 'function') return null;
		try {
			fileRpcCache = {
				read: L.rpc.declare({ object: 'file', method: 'read', params: ['path'], reject: true }),
				write: L.rpc.declare({ object: 'file', method: 'write', params: ['path', 'data'], reject: true })
			};
			return fileRpcCache;
		} catch (e) { return null; }
	}

	function rvFailed(rv) {
		if (typeof rv === 'number') return rv !== 0;
		if (rv && typeof rv === 'object' && typeof rv.code === 'number') return rv.code !== 0;
		return false;
	}

	function errText(err, fallback) {
		return (err && (err.message || err.code)) || fallback || '配置写入失败';
	}

	function readConfigFile(rpc) {
		return Promise.resolve(rpc.read(CONFIG_FILE)).then(function (res) {
			if (!res || typeof res.data !== 'string') throw new Error('读取 /etc/config/mt5700d 失败');
			return res.data;
		});
	}

	function refreshLocalUci() {
		try {
			if (uciAvailable()) {
				if (typeof L.uci.unload === 'function') L.uci.unload(UCI_PACKAGE);
				return Promise.resolve(L.uci.load(UCI_PACKAGE)).then(function () { return null; }, function () { return null; });
			}
		} catch (e) { /* 缓存刷新失败不影响已落盘结果 */ }
		return Promise.resolve(null);
	}

	/**
	 * 写入配置：读文件 → 仅改 ui_mode 行 → 写回 → 回读校验 → 刷新 LuCI 本地缓存。
	 * 全程无 uci commit / apply、无会话 delta，不触发后端重启或配置更改弹窗。
	 */
	function persist(mode) {
		var rpc = fileRpc();
		if (!rpc) {
			return Promise.resolve({ ok: false, error: '当前环境不支持文件写入 RPC' });
		}
		var nextText = '';
		return readConfigFile(rpc).then(function (curText) {
			nextText = api.replaceUiModeOption(curText, mode);
			return rpc.write(CONFIG_FILE, nextText);
		}).then(function (rv) {
			if (rvFailed(rv)) throw new Error('file write 返回状态码 ' + rv);
			return readConfigFile(rpc);
		}).then(function (verifyText) {
			var onDisk = api.extractUiMode(verifyText);
			if (onDisk !== mode) {
				throw new Error('写入后回读不一致（当前为 ' + String(onDisk) + '）');
			}
			return refreshLocalUci().then(function () { return { ok: true, error: '', mode: mode }; });
		}, function (err) {
			return refreshLocalUci().then(function () {
				return { ok: false, error: errText(err), actual: confirmedMode };
			});
		});
	}
	api.persist = persist;

	/* ================= 启动：单例、幂等 ================= */

	api.boot = function () {
		if (booted) return bootPromise;
		booted = true;
		bindDelegate();

		/* 1) 同步首屏：用上次已确认的模式，避免异步读 UCI 期间闪烁。
		 * 若 set() 已经先于 boot() 落过选择，则以那次选择为准，不要用 hint 盖掉。 */
		current = pendingSelection || api.normalize(readHint());
		applyDom(current);

		/* 2) UCI 为权威：加载完成后校准（非法值 / 读取失败均回退 normal）。
		 * 但「用户在等待期间手动切过」时不能校准 —— 那是比磁盘配置更新的一次
		 * 显式意图，覆盖它会让界面停在旧模式、而保存结果却是新的。DOM 已由
		 * set() 应用过，这里只需接管 current，不再重复 applyDom（避免把刚写上的
		 * 「正在保存」状态行清掉）。 */
		bootPromise = loadFromUci().then(function (raw) {
			bootSettled = true;
			var authoritative = api.normalize(raw);
			confirmedMode = authoritative;
			if (pendingSelection) {
				current = pendingSelection;
				pendingSelection = null;
				return current;
			}
			if (authoritative !== current) {
				current = authoritative;
				applyDom(current);
			}
			return current;
		});
		return bootPromise;
	};
	api.ready = function () { return bootPromise || api.boot(); };

	/* ================= 模式切换 ================= */

	/**
	 * 切换模式：立即更新前端（免刷新），随后持久化。
	 * 持久化失败时回滚到设备上的真实模式并明确报错，绝不显示「保存成功」。
	 * 返回 Promise<{ ok, changed, mode, error? }>，永不 reject。
	 */
	api.set = function (mode, opts) {
		var next = api.normalize(mode);
		var o = opts || {};
		if (next === current && !o.force) {
			return Promise.resolve({ ok: true, changed: false, mode: current, persisted: true });
		}
		current = next;
		applyDom(next);

		/* 抢在 boot 校准之前：这次点击晚于磁盘配置，必须以它为准 */
		if (!bootSettled) pendingSelection = next;

		/* 显式跳过持久化（供单测 / 预览使用） */
		if (o.skipPersist) {
			return Promise.resolve({ ok: true, changed: true, mode: next, persisted: false });
		}

		var seq = ++latestSeq;
		setStatusText('正在切换并保存…', false);

		/* 串行排队写 UCI：保证设备端落盘顺序与点击顺序一致，最终磁盘值即最后一次选择 */
		var task = saveQueue.then(function () {
			return api.ready().then(function () {
				return persist(next);
			}).then(function (res) {
				if (res.ok) {
					confirmedMode = next;
					if (seq === latestSeq) reportStatus({ ok: true, persisted: true, mode: next });
					return { ok: true, changed: true, mode: next, persisted: true };
				}
				pendingSelection = null;
				if (seq === latestSeq) {
					/* 最新一次写入失败：回滚前端到设备已确认的真实模式 */
					var target = res.actual && api.isValid(res.actual) ? api.normalize(res.actual) : confirmedMode;
					current = target;
					applyDom(target);
					confirmedMode = target;
					reportStatus({ ok: false, mode: target });
					notifyError('界面模式保存失败：' + (res.error || '未知错误') + '；已恢复为' + api.label(target) + '。');
					return { ok: false, changed: false, mode: target, error: res.error };
				}
				/* 过期请求失败但后面已有更新选择：只清理失败项，不回滚用户刚选的新界面 */
				notifyError('界面模式保存失败：' + (res.error || '未知错误') + '。');
				return { ok: false, changed: true, mode: current, error: res.error };
			}, function (err) {
				if (seq === latestSeq) {
					current = confirmedMode;
					applyDom(confirmedMode);
					reportStatus({ ok: false, mode: confirmedMode });
				}
				return { ok: false, changed: false, mode: current, error: errText(err, '未知错误') };
			});
		});
		saveQueue = task.then(function () {}, function () {});
		return task;
	};

	function setStatusText(text, isError) {
		try {
			var box = document.getElementById(STATUS_ID);
			if (box) {
				box.className = text ? ('mt-uimode-status ' + (isError ? 'is-error' : 'is-ok')) : 'mt-uimode-status';
				box.textContent = text || '';
			}
		} catch (e) { /* ignore */ }
	}

	function notifyError(msg) {
		try {
			if (typeof window !== 'undefined' && window.Mt5700 && typeof window.Mt5700.error === 'function') {
				window.Mt5700.error(msg);
			} else if (typeof console !== 'undefined' && console.warn) {
				console.warn('[AtUimode] ' + msg);
			}
		} catch (e) { /* ignore */ }
	}

	api.toggle = function () {
		return api.set(current === 'minimal' ? 'normal' : 'minimal');
	};

	/* ================= 订阅（去重，避免重复注册） ================= */

	api.onChange = function (fn) {
		if (typeof fn === 'function' && listeners.indexOf(fn) < 0) {
			listeners.push(fn);
			try { fn(current); } catch (e) { /* ignore */ }
		}
		return function () {
			var i = listeners.indexOf(fn);
			if (i >= 0) listeners.splice(i, 1);
		};
	};

	/**
	 * 给弹窗 / 浮层根节点打上当前模式标记。
	 * 弹窗业务代码（Mt5700.confirm / Ui.promptModal / smsModal / toast / loading）
	 * 完全不改动，只在创建后调用本函数即可「自动读取当前模式」。
	 */
	api.decorate = function (el) {
		if (!el || typeof el.setAttribute !== 'function') return el;
		try {
			el.setAttribute(DECORATED, '1');
			el.setAttribute(ATTR, current);
		} catch (e) { /* ignore */ }
		return el;
	};

	/* ================= 切换控件 =================
	 * 采用 document 上的单次事件委托，控件本身不注册监听器；
	 * 页面销毁后不会残留闭包，切页 / 刷新都不会重复注册。
	 */

	function E(tag, attrs, text) {
		var el = document.createElement(tag);
		if (attrs) {
			for (var k in attrs) {
				if (k === 'class') el.className = attrs[k];
				else if (k === 'style') el.style.cssText = attrs[k];
				else el.setAttribute(k, attrs[k]);
			}
		}
		if (text != null) el.textContent = String(text);
		return el;
	}

	function bindDelegate() {
		if (delegateBound || typeof document === 'undefined') return;
		delegateBound = true;

		/* 单次委托：模式按钮、设置入口开合、面板关闭、面板外点击收起全在这里处理。
		 * 控件自身不注册监听器，因此切页 / 重复渲染都不会累积监听器或闭包。 */
		document.addEventListener('click', function (ev) {
			var t = ev.target;
			if (!t || typeof t.closest !== 'function') return;

			var btn = t.closest('[data-mt-uimode-value]');
			if (btn) {
				if (btn.disabled) return;
				api.set(btn.getAttribute('data-mt-uimode-value')).then(reportStatus);
				return;
			}
			if (t.closest('[data-mt-uimode-toggle]')) {
				api.togglePanel();
				return;
			}
			if (t.closest('[data-mt-uimode-close]')) {
				api.closePanel();
				return;
			}
			/* 面板外点击只管收起，不阻断事件，不影响页面其它交互 */
			if (panelOpen && !t.closest('.mt-uimode-panel')) api.closePanel();
		}, true);

		document.addEventListener('keydown', function (ev) {
			if (ev && ev.key === 'Escape' && panelOpen) api.closePanel();
		});
	}

	/* FAB 固定使用滑杆线性图标（不带 data-mt-icon，避免模式切换重绘成螺母图标） */
	function fabSlidersSvg(size) {
		try {
			var ns = 'http://www.w3.org/2000/svg';
			var svg = document.createElementNS(ns, 'svg');
			svg.setAttribute('viewBox', '0 0 24 24');
			svg.setAttribute('width', String(size || 22));
			svg.setAttribute('height', String(size || 22));
			svg.setAttribute('fill', 'none');
			svg.setAttribute('stroke', 'currentColor');
			svg.setAttribute('stroke-width', '2');
			svg.setAttribute('stroke-linecap', 'round');
			svg.setAttribute('stroke-linejoin', 'round');
			svg.setAttribute('aria-hidden', 'true');
			svg.setAttribute('class', 'mt-uimode-fab-icon');
			svg.innerHTML = '<path d="M3 5h4M11 5h10M3 12h10M17 12h4M3 19h8M15 19h6"/><circle cx="9" cy="5" r="2"/><circle cx="15" cy="12" r="2"/><circle cx="13" cy="19" r="2"/>';
			return svg;
		} catch (e) { return null; }
	}

	api.createSwitch = function () {
		if (typeof document === 'undefined') return null;
		var wrap = E('div', {
			'class': 'mt-uimode-switch',
			'data-mt-uimode-switch': '1',
			'role': 'group',
			'aria-label': '界面模式切换'
		});
		function makeOpt(val, title, sub, hint) {
			var b = E('button', {
				'type': 'button',
				'class': 'mt-uimode-btn',
				'data-mt-uimode-value': val,
				'aria-pressed': 'false',
				'title': hint
			});
			b.appendChild(E('span', { 'class': 'mt-uimode-btn-title' }, title));
			b.appendChild(E('span', { 'class': 'mt-uimode-btn-sub' }, sub));
			return b;
		}
		wrap.appendChild(makeOpt('normal', '普通', '毛玻璃与立绘', '普通模式：完整仪表盘与玻璃拟态视觉'));
		wrap.appendChild(makeOpt('minimal', '极简', '轻量低负载', '极简模式：扁平轻量、无立绘装饰的清爽视觉'));
		syncSwitches(current);
		return wrap;
	};

	/* ================= 设置入口（齿轮按钮 + 模式面板） =================
	 * 位置：右下角固定按钮，挂在 document.body。
	 *   - 极简模式不显示 hero 栏，入口仍可用（不会被一起隐藏）；
	 *   - 不占页面布局位置，普通模式的卡片栅格 / 宽度 / 间距完全不变；
	 *   - mountSettings() 幂等，12 个视图共用同一个节点，视图重渲染不会重复插入。
	 */

	var SETTINGS_ID = 'mt-uimode-settings';
	var PANEL_ID = 'mt-uimode-panel';
	var STATUS_ID = 'mt-uimode-status';

	/* 图标优先走 Icon Manager（普通/极简各一套）；未就绪时用内联 SVG 兜底，
	 * 不用 Emoji 冒充功能图标。 */
	function uiIcon(name, size) {
		try {
			if (typeof window !== 'undefined' && window.AtIcons
				&& typeof window.AtIcons.build === 'function') {
				var svg = window.AtIcons.build(name, { w: size, h: size });
				if (svg) return svg;
			}
		} catch (e) { /* 降级到内联图元 */ }
		try {
			var ns = 'http://www.w3.org/2000/svg';
			var fb = document.createElementNS(ns, 'svg');
			fb.setAttribute('viewBox', '0 0 24 24');
			fb.setAttribute('width', String(size || 24));
			fb.setAttribute('height', String(size || 24));
			fb.setAttribute('fill', 'none');
			fb.setAttribute('stroke', 'currentColor');
			fb.setAttribute('stroke-width', '2');
			fb.setAttribute('stroke-linecap', 'round');
			fb.setAttribute('stroke-linejoin', 'round');
			fb.setAttribute('aria-hidden', 'true');
			fb.innerHTML = (name === 'op-close')
				? '<path d="M6 6l12 12M18 6 6 18"/>'
				: '<circle cx="12" cy="12" r="3.2"/><path d="M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M6 6l1.6 1.6M16.4 16.4 18 18M18 6l-1.6 1.6M7.6 16.4 6 18"/>';
			return fb;
		} catch (e) { return null; }
	}

	function byId(id) {
		try { return document.getElementById(id); } catch (e) { return null; }
	}

	api.isPanelOpen = function () { return panelOpen; };

	api.openPanel = function () {
		var p = byId(PANEL_ID);
		if (!p) return false;
		panelOpen = true;
		try {
			p.classList.add('is-open');
			p.removeAttribute('aria-hidden');
		} catch (e) { /* ignore */ }
		var fab = document.querySelector('[data-mt-uimode-toggle]');
		if (fab) fab.setAttribute('aria-expanded', 'true');
		return true;
	};

	api.closePanel = function () {
		var p = byId(PANEL_ID);
		panelOpen = false;
		if (p) {
			try {
				p.classList.remove('is-open');
				p.setAttribute('aria-hidden', 'true');
			} catch (e) { /* ignore */ }
		}
		var fab = document.querySelector('[data-mt-uimode-toggle]');
		if (fab) fab.setAttribute('aria-expanded', 'false');
	};

	api.togglePanel = function () {
		return panelOpen ? api.closePanel() : api.openPanel();
	};

	/* 面板内的保存结果反馈：成功才说「已保存到设备」，失败明确说已恢复原模式 */
	function reportStatus(res) {
		var ok = !!(res && res.ok);
		var persisted = !!(res && res.persisted);
		var modeLabel = api.label(res && res.mode ? res.mode : current);
		var cls = 'mt-uimode-status';
		var text;
		if (!ok) {
			cls += ' is-error';
			text = '保存失败，已恢复为' + modeLabel;
		} else if (!persisted) {
			cls += ' is-ok';
			text = '已切换为' + modeLabel + '（本次未写入设备）';
		} else {
			cls += ' is-ok';
			text = modeLabel + '已生效，已保存到设备';
		}
		try {
			var box = document.getElementById(STATUS_ID);
			if (box) { box.className = cls; box.textContent = text; }
		} catch (e) { /* ignore */ }
	}
	api.reportStatus = reportStatus;

	api.createSettings = function () {
		if (typeof document === 'undefined' || !document.createElement) return null;

		var root = E('div', { 'id': SETTINGS_ID, 'class': 'mt-uimode-settings' });

		var fab = E('button', {
			'type': 'button',
			'class': 'mt-uimode-fab',
			'data-mt-uimode-toggle': '1',
			'aria-expanded': 'false',
			'aria-controls': PANEL_ID,
			'aria-label': '界面设置',
			'title': '界面设置（界面模式切换）'
		});
		var gear = fabSlidersSvg(22);
		if (gear) fab.appendChild(gear);

		var panel = E('div', {
			'id': PANEL_ID,
			'class': 'mt-uimode-panel',
			'role': 'dialog',
			'aria-label': '界面设置',
			'aria-hidden': 'true'
		});

		var head = E('div', { 'class': 'mt-uimode-panel-head' });
		head.appendChild(E('span', { 'class': 'mt-uimode-panel-title' }, '界面设置'));
		var close = E('button', {
			'type': 'button',
			'class': 'mt-uimode-close',
			'data-mt-uimode-close': '1',
			'aria-label': '关闭设置'
		});
		var closeIcon = uiIcon('op-close', 18);
		if (closeIcon) close.appendChild(closeIcon);
		head.appendChild(close);
		panel.appendChild(head);

		var field = E('div', { 'class': 'mt-uimode-field' });
		field.appendChild(E('div', { 'class': 'mt-uimode-field-label' }, '界面模式'));
		var sw = api.createSwitch();
		if (sw) field.appendChild(sw);
		panel.appendChild(field);

		panel.appendChild(E('p', { 'class': 'mt-uimode-hint' },
			'点选即生效并自动保存到设备，无需刷新页面，也不会重启后端服务。'));

		panel.appendChild(E('div', {
			'id': STATUS_ID,
			'class': 'mt-uimode-status',
			'aria-live': 'polite'
		}));

		root.appendChild(panel);
		root.appendChild(fab);
		return root;
	};

	api.mountSettings = function () {
		if (typeof document === 'undefined' || !document.body) return null;
		var exist = byId(SETTINGS_ID);
		if (exist) {
			syncSwitches(current);
			return exist;
		}
		var root = api.createSettings();
		if (!root) return null;
		try {
			document.body.appendChild(root);
		} catch (e) {
			return null;
		}
		syncSwitches(current);
		return root;
	};
	api.unmountSettings = function () {
		var root = byId(SETTINGS_ID);
		if (root && root.parentNode) root.parentNode.removeChild(root);
		panelOpen = false;
	};

	/* ================= 模块求值即启动 =================
	 * 此时 <html> 已存在；先同步落属性，再异步用 UCI 校准，避免首屏明暗/模式闪烁。
	 */
	api.boot();

	return api;
})();

var AtUimodeClass = L.Class.extend(AtUimode);
if (typeof window !== 'undefined') {
	window.AtUimode = new AtUimodeClass();
}
return AtUimodeClass;
