// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require baseclass';
'require mt5700d/compat';
'require mt5700d/theme';
'require mt5700d/rpc';
/* global L, Mt5700d, AtTheme */
/**
 * LuCI 页面公共 UI 辅助：连接状态条、面板、字段、提示、加载态。
 * 统一各页面的交互语义：加载态、错误提示、确认弹窗、自动刷新。
 */

// 注入公共样式（at.css 与 ui.js 同目录）。
// uhttpd 给静态资源的 Last-Modified 为 1970，浏览器会长期复用缓存；LuCI 主题同样
// 采用「css?v=版本」的做法（aurora: main.css?v=1.3.1）。样式版本随包版本递增，
// 保证升级/修复样式后用户刷新即可生效。
var AT_CSS_VERSION = '1.15.1';
// 先落主题明暗结论（html.at-dark / at-light），再注入样式，避免首屏明暗闪烁
if (window.AtTheme) window.AtTheme.apply();
if (window.AtTheme) window.AtTheme.injectCss('/luci-static/resources/mt5700d/at.css?v=' + AT_CSS_VERSION);
// 后端未就绪提示条的样式不在这里：它与弹窗可读性修订统一放在 global.css，
// 由 mt5700.js 注入（该模块被所有视图 require），保证每个页面都有同一条提示条。

var Ui = (function () {
	var api = {};





	// 所有按钮都经由此卡口创建。cls 接收视图传入的 cbi-button-* 变体，
	// 通过映射附加 at-btn-* 系列类：外观完全由 at.css 决定，不受 LuCI 主题影响。
	api.button = function (label, cls, onClick) {
		var map = {
			'cbi-button-positive': 'at-btn-primary',
			'cbi-button-negative': 'at-btn-danger',
			'cbi-button-neutral': 'at-btn-neutral',
			'cbi-button-action': 'at-btn-action'
		};
		var extra = (cls || '').split(/\s+/).map(function (c) { return map[c] || ''; }).join(' ');
		var btn = E('button', { 'class': 'at-btn ' + extra + ' ' + (cls || '') }, label);
		btn.addEventListener('click', onClick);
		return btn;
	};






	/**
	 * 开关（checkbox 拨杆），带回滚约定（Codex P2：模组拒绝 AT 指令时必须还原勾选状态）。
	 *
	 * - onChange 返回 Promise 时，以 resolve 值判定成败：false 代表模组拒绝、
	 *   超时或请求异常，此时统一把 checkbox 恢复到操作前的状态；
	 * - handler 内部只负责「发指令 + 提示」，不再各自写回滚，避免漏写；
	 * - 返回 undefined 的老式 handler 不触发回滚，保持向后兼容。
	 */
	api.switch = function (onChange) {
		var wrap = E('div', { 'class': 'mt5700-switch' });
		var input = E('input', { type: 'checkbox' });
		input.addEventListener('change', function () {
			var checked = input.checked;
			var result;
			try {
				result = onChange(checked, input);
			} catch (e) {
				input.checked = !checked;
				return;
			}
			if (!result || typeof result.then !== 'function') return;
			result.then(function (ok) {
				if (ok === false) input.checked = !checked;
			}).catch(function () {
				input.checked = !checked;
			});
		});
		wrap.appendChild(input);
		return wrap;
	};

	api.promptModal = function (title, fields, onOk) {
		var mask = E('div', { 'class': 'at-modal-mask' });
		var box = E('div', { 'class': 'at-modal at-modal-wide' });
		var h = E('h4', { 'class': 'at-modal-title' }, title);
		var body = E('div', { 'class': 'at-modal-body' });
		var inputs = {};
		for (var i = 0; i < fields.length; i++) {
			var f = fields[i];
			var row = E('div', { 'class': 'at-field' });
			row.appendChild(E('div', { 'class': 'at-field-label' }, f.label));
			var ctrl = E('div', { 'class': 'at-field-control' });
			var input;
			if (f.type === 'select') {
				input = document.createElement('select');
				input.className = 'cbi-input-select';
				for (var j = 0; j < f.options.length; j++) {
					var opt = document.createElement('option');
					opt.value = String(f.options[j].value);
					opt.textContent = f.options[j].label;
					if (String(f.options[j].value) === String(f.value)) opt.selected = true;
					input.appendChild(opt);
				}
			} else {
				input = document.createElement('input');
				input.type = f.type === 'password' ? 'password' : 'text';
				input.className = 'cbi-input-text';
				if (f.value != null) input.value = String(f.value);
				if (f.placeholder) input.placeholder = f.placeholder;
			}
			ctrl.appendChild(input);
			if (f.hint) ctrl.appendChild(E('div', { 'class': 'at-field-hint' }, f.hint));
			row.appendChild(ctrl);
			body.appendChild(row);
			inputs[f.key] = input;
		}
		var actions = E('div', { 'class': 'at-modal-actions' });
		var cancel = api.button('取消', 'cbi-button-neutral', function () {
			if (mask.parentNode) mask.parentNode.removeChild(mask);
		});
		var ok = api.button('确定', 'cbi-button-positive', function () {
			var values = {};
			for (var key in inputs) values[key] = inputs[key].value;
			if (mask.parentNode) mask.parentNode.removeChild(mask);
			if (onOk) onOk(values);
		});
		actions.appendChild(cancel);
		actions.appendChild(ok);
		box.appendChild(h);
		box.appendChild(body);
		box.appendChild(actions);
		mask.appendChild(box);
		mask.addEventListener('click', function (e) {
			if (e.target !== mask) return;
			/* AGENTS 硬约束：点遮罩不关闭输入弹窗（已填的 PIN/PDP 等不能因误触丢），
			 * 只轻微抖动提示，参数与 config-drawer 的 nudge 一致。 */
			if (typeof box.animate === 'function') {
				box.animate([
					{ transform: 'translateX(0)' },
					{ transform: 'translateX(-4px)' },
					{ transform: 'translateX(4px)' },
					{ transform: 'translateX(0)' }
				], { duration: 220, easing: 'ease-in-out' });
			}
		});
		document.body.appendChild(mask);
		return mask;
	};

	/* ---------- 连接状态条 ---------- */


	/* ---------- 后端降级提示（统一入口） ---------- */

	/* ---------- 悬浮提示条：统一 fixed 堆栈（脱离文档流、多条不重叠、挂 document.body 避免祖先 transform 影响 fixed） ---------- */
	var noticeStackEl = null;
	var noticeStackEventsBound = false;

	function ensureNoticeStack() {
		if (typeof document === 'undefined' || !document.body) return null;
		if (!noticeStackEl) {
			noticeStackEl = E('div', {
				'id': 'mt5700-notice-stack',
				'class': 'mt5700-notice-stack'
			});
		}
		if (!noticeStackEl.parentNode) document.body.appendChild(noticeStackEl);
		if (!noticeStackEventsBound && typeof window !== 'undefined' && window.addEventListener) {
			noticeStackEventsBound = true;
			window.addEventListener('resize', function () { placeNotice(); }, { passive: true });
		}
		return noticeStackEl;
	}

	/**
	 * 把提示条堆栈放到吸顶头部与可见页签栏共同下沿之下，并按视口剩余高度限制卡片高度。
	 * 不能只看吸顶 header：Vantage / Argon 的页签条在 header 下方再占一行。
	 */
	function placeNotice(el) {
		var stack = ensureNoticeStack();
		if (!stack) return;
		var top = 12;
		var vw = window.innerWidth || 0;
		var vh = window.innerHeight || 0;
		var candidates = [];

		if (typeof document.querySelectorAll === 'function' && typeof window !== 'undefined') {
			var heads = document.querySelectorAll('header, .main-header, .main-header-inner, #topbar, .navbar');
			for (var i = 0; i < heads.length; i++) {
				if (!window.getComputedStyle) break;
				var hcs = window.getComputedStyle(heads[i]);
				if (hcs.position !== 'fixed' && hcs.position !== 'sticky') continue;
				if (typeof heads[i].getBoundingClientRect !== 'function') continue;
				var hr = heads[i].getBoundingClientRect();
				if (hr.top <= 4 && hr.height >= 16 && hr.height <= vh * 0.4 && hr.width >= vw * 0.55) {
					candidates.push(Math.round(hr.bottom));
				}
			}

			var strips = document.querySelectorAll('#tabmenu, nav#vt-tabs, .vt-tabs, ul.tabs, ul.cbi-tabmenu, .at-tabmenu-float');
			for (var j = 0; j < strips.length; j++) {
				if (!window.getComputedStyle) break;
				var scs = window.getComputedStyle(strips[j]);
				if (scs.display === 'none' || scs.visibility === 'hidden') continue;
				if (typeof strips[j].getBoundingClientRect !== 'function') continue;
				var sr = strips[j].getBoundingClientRect();
				if (sr.width > 0 && sr.height > 0 && sr.bottom > 0) {
					candidates.push(Math.round(sr.bottom));
				}
			}
		}

		for (var k = 0; k < candidates.length; k++) {
			top = Math.max(top, candidates[k] + 10);
		}
		/* 横屏等极矮视口下给操作按钮留出可见空间，不推出屏幕底部 */
		if (vh > 0 && top > vh - 120) top = Math.max(8, vh - 120);
		stack.style.top = top + 'px';

		if (el && el.style && typeof el.style.setProperty === 'function') {
			var maxH = Math.max(96, vh - top - 16);
			el.style.setProperty('max-height', maxH + 'px', 'important');
		} else if (typeof stack.querySelectorAll === 'function') {
			var banners = stack.querySelectorAll('.mt5700-float-notice');
			var maxHAll = Math.max(96, vh - top - 16);
			for (var b = 0; b < banners.length; b++) {
				banners[b].style.setProperty('max-height', maxHAll + 'px', 'important');
			}
		}
	}

	/* 共享提示条文案统一走 trNoticeText（调用 Mt5700.tr / LuCI _），
	 * 保证非中文 locale 下标题、aria-label、title 与按钮文字均可本地化。 */
	function trNoticeText(s) {
		if (typeof s !== 'string' || s === '') return s;
		if (typeof window !== 'undefined' && window.Mt5700
			&& typeof window.Mt5700.tr === 'function') {
			try { return window.Mt5700.tr(s); } catch (e0) { /* fallback */ }
		}
		if (typeof _ === 'function') {
			try { return _(s); } catch (e1) { /* fallback */ }
		}
		return s;
	}

	/* 提示条复制：优先复用 Mt5700.copyText（含非 HTTPS 的 execCommand 降级），
	 * 不可用时退回 navigator.clipboard；按钮文字短暂反馈结果。 */
	function copyNoticeText(text, btn) {
		var value = String(text == null ? '' : text);
		var resetTimer = btn ? (btn.__mt5700CopyTimer || null) : null;
		function feedback(label) {
			if (!btn) return;
			var orig = btn.getAttribute('data-label') || btn.textContent || trNoticeText('复制');
			btn.setAttribute('data-label', orig);
			btn.textContent = label;
			if (btn.__mt5700CopyTimer) clearTimeout(btn.__mt5700CopyTimer);
			btn.__mt5700CopyTimer = setTimeout(function () {
				btn.textContent = orig;
				btn.__mt5700CopyTimer = null;
			}, 1500);
		}
		if (resetTimer) clearTimeout(resetTimer);
		if (typeof window !== 'undefined' && window.Mt5700
			&& typeof window.Mt5700.copyText === 'function') {
			window.Mt5700.copyText(value, function () { feedback(trNoticeText('已复制')); }, function () { feedback(trNoticeText('复制失败')); });
			return;
		}
		try {
			if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
				navigator.clipboard.writeText(value).then(function () { feedback(trNoticeText('已复制')); }, function () { feedback(trNoticeText('复制失败')); });
				return;
			}
		} catch (e) { /* ignore */ }
		feedback(trNoticeText('复制失败'));
	}

	function noticeIconSvg(danger) {
		return danger
			? '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><circle cx="10" cy="10" r="8" fill="currentColor" opacity=".14"/><path d="M10 5.8v5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="10" cy="13.8" r="1" fill="currentColor"/></svg>'
			: '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><path d="M10 2.4 18 16.4H2L10 2.4Z" fill="currentColor" opacity=".15" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M10 7.2v4.2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><circle cx="10" cy="13.8" r=".95" fill="currentColor"/></svg>';
	}

	function buildNoticeBanner(extraClass, role, live, title, textValue, copyText, onCopyText, danger) {
		var icon = E('span', { 'class': 'mt5700-float-notice-icon', 'aria-hidden': 'true' });
		icon.innerHTML = noticeIconSvg(danger);
		var titleEl = E('strong', { 'class': 'mt5700-float-notice-title' }, trNoticeText(title));
		var copyBtn = E('button', {
			'class': 'mt5700-float-notice-copy',
			'type': 'button',
			'aria-label': trNoticeText('复制提示内容'),
			'title': trNoticeText('复制提示内容')
		}, trNoticeText('复制'));
		var dismiss = E('button', {
			'class': 'mt5700-float-notice-x',
			'type': 'button',
			'aria-label': trNoticeText('关闭提示'),
			'title': trNoticeText('关闭提示')
		}, '×');
		var actions = E('div', { 'class': 'mt5700-float-notice-actions' }, [copyBtn, dismiss]);
		var head = E('div', { 'class': 'mt5700-float-notice-head' }, [icon, titleEl, actions]);
		var textEl = E('span', { 'class': 'mt5700-float-notice-text' }, textValue);
		var body = E('div', { 'class': 'mt5700-float-notice-body' }, [textEl]);
		var banner = E('div', {
			'class': 'alert-message warning mt5700-float-notice' + (extraClass ? ' ' + extraClass : ''),
			'role': role,
			'aria-live': live
		}, [head, body]);

		copyBtn.addEventListener('click', function (ev) {
			if (ev && ev.stopPropagation) ev.stopPropagation();
			copyNoticeText(onCopyText ? onCopyText() : copyText, copyBtn);
		});
		return { banner: banner, textEl: textEl, dismiss: dismiss };
	}

	function attachNotice(banner) {
		var stack = ensureNoticeStack();
		if (!stack) return;
		if (banner.parentNode !== stack) stack.appendChild(banner);
		placeNotice(banner);
		syncFloatNoticeFlag();
	}

	function detachNotice(banner) {
		if (banner && banner.parentNode) banner.parentNode.removeChild(banner);
		syncFloatNoticeFlag();
	}

	/* 页面存在提示条时给 <body> 加标记：PC toast 移到底部居中，移动端本就在底部；
	 * 同时通知 toast 堆栈立即重算位置，避免两条通知互相遮挡。 */
	function syncFloatNoticeFlag() {
		try {
			if (typeof document === 'undefined' || !document.body || !document.body.classList) return;
			var list = (typeof document.querySelectorAll === 'function')
				? document.querySelectorAll('.mt5700-float-notice') : [];
			var count = (list && typeof list.length === 'number') ? list.length : 0;
			if (count > 0) document.body.classList.add('mt5700-has-float-notice');
			else document.body.classList.remove('mt5700-has-float-notice');
			if (typeof window !== 'undefined' && window.Mt5700 && typeof window.Mt5700.syncToastPosition === 'function') {
				window.Mt5700.syncToastPosition();
			}
		} catch (e) { /* 测试桩/老环境缺 DOM 能力时忽略 */ }
	}

	/**
	 * 在视口右上角显示「后端未就绪」悬浮提示条，并在真正恢复后自动移除 + 重新加载数据。
	 * 视觉脱离文档流（由 fixed 堆栈承载），出现/消失都不会挤压或推移网页内容。
	 *
	 * @param {HTMLElement} body   页面根节点（用于跟踪本页提示条引用）
	 * @param {Function}    onReady 后端恢复后要执行的数据加载函数
	 * @returns {HTMLElement|null} 提示条元素
	 */
	api.degradedNotice = function (body, onReady) {
		if (!body || !Mt5700d || !Mt5700d.client) return null;

		/* 幂等：同一页面只创建一套 DOM 和回调；被手动关闭后再度降级可复用原节点 */
		if (body.__mt5700dDegradedBanner) {
			return body.__mt5700dDegradedBanner;
		}

		var err = Mt5700d.client.error || Mt5700d.client.backendDownError
			|| '正在等待 mt5700d 服务启动，页面会在恢复后自动刷新。';
		var built = buildNoticeBanner('', 'status', 'polite', '模组后端未就绪', err, err, null, false);
		var banner = built.banner;
		built.dismiss.addEventListener('click', function () {
			detachNotice(banner);
		});
		attachNotice(banner);
		body.__mt5700dDegradedBanner = banner;

		/* 一次注册、长期生效：依据「后端是否真的可用」决定去留。
		 * connect() 乐观放行，不能在刚 connected 时立刻移除，否则提示条会闪烁。 */
		var onState = function (state) {
			var genuinelyUp = (state === 'connected' && !Mt5700d.client.backendKnownDown
				&& Mt5700d.client.circuitOpenUntil <= Date.now());
			if (genuinelyUp) {
				detachNotice(banner);
				if (body.__mt5700dDegradedBanner === banner) body.__mt5700dDegradedBanner = null;
				if (typeof onReady === 'function') onReady();
			} else if ((state === 'degraded' || state === 'error') && !banner.parentNode) {
				attachNotice(banner);
			}
		};
		Mt5700d.client.onConnectionStateChange(onState);

		api.onLeave(function () {
			Mt5700d.client.offConnectionStateChange(onState);
			detachNotice(banner);
			if (body.__mt5700dDegradedBanner === banner) body.__mt5700dDegradedBanner = null;
		});

		return banner;
	};

	/**
	 * 模组未连接 / 未插模组提示条。
	 * 与「后端未就绪」互斥：后端真正可用且模组离线时显示，恢复后自动移除。
	 */
	api.modemNotice = function (body) {
		if (!body || !Mt5700d || !Mt5700d.client
			|| typeof Mt5700d.client.onModemStateChange !== 'function') return null;
		if (body.__mt5700dModemBanner) return body.__mt5700dModemBanner;

		var err = Mt5700d.client.modemOfflineError
			|| '未检测到模组：USB 模组未连接，或 AT 通道正在重连';
		function stripModemPrefix(s) {
			return String(s == null ? '' : s).replace(/^未检测到模组[：:]\s*/, '');
		}
		var built = buildNoticeBanner('mt5700-modem-notice', 'alert', 'assertive',
			'未检测到模组', stripModemPrefix(err), '', function () {
				return '未检测到模组：' + (built.textEl.textContent || stripModemPrefix(err));
			}, true);
		var banner = built.banner;
		var msgEl = built.textEl;

		function isBackendDown() {
			try {
				var c = Mt5700d.client;
				if (!c) return true;
				if (c.state !== 'connected') return true;
				if (c.backendKnownDown) return true;
				if (c.circuitOpenUntil && c.circuitOpenUntil > Date.now()) return true;
			} catch (e) { return true; }
			return false;
		}
		var onConn = null;
		var onModem = function (offline, message) {
			if (offline && !isBackendDown()) {
				var next = stripModemPrefix(message || err);
				if (msgEl.textContent !== next) msgEl.textContent = next;
				attachNotice(banner);
			} else {
				detachNotice(banner);
			}
		};
		built.dismiss.addEventListener('click', function () { detachNotice(banner); });
		body.__mt5700dModemBanner = banner;
		Mt5700d.client.onModemStateChange(onModem);
		if (typeof Mt5700d.client.onConnectionStateChange === 'function') {
			onConn = function () {
				if (isBackendDown()) {
					detachNotice(banner);
					return;
				}
				var off = !!(typeof Mt5700d.client.isModemOffline === 'function'
					&& Mt5700d.client.isModemOffline());
				var txt = (off && typeof Mt5700d.client.modemOfflineText === 'function')
					? Mt5700d.client.modemOfflineText() : err;
				onModem(off, txt);
			};
			Mt5700d.client.onConnectionStateChange(onConn);
		}

		api.onLeave(function () {
			if (onConn && typeof Mt5700d.client.offConnectionStateChange === 'function') {
				Mt5700d.client.offConnectionStateChange(onConn);
			}
			Mt5700d.client.offModemStateChange(onModem);
			detachNotice(banner);
			if (body.__mt5700dModemBanner === banner) body.__mt5700dModemBanner = null;
		});

		return banner;
	};

	/**
	 * 各页面启动时的统一入口：连接 → 降级则提示 → 否则加载数据。
	 *
	 * 因为 connect() 采用「乐观放行 + 后台探活」，这里要处理两种情况：
	 *   a) 调用时刻已经是 degraded（例如重连过程中再次进入页面）-> 立刻提示；
	 *   b) 调用时刻还是 connected，但探活随后失败 -> 由 state 回调异步提示。
	 *
	 * 实现要点：**监听必须在 onReady 之前注册**。
	 * 若先加载数据、后挂监听，探活 12s 后才报 degraded 时，
	 * 数据请求早已失败并被各自的 catch 吞掉，页面拿到不到任何提示
	 * （实测就是这样：页面不卡了，但用户看不到「后端未就绪」）。
	 *
	 * degradedNotice 内部已做成幂等且自管理去留，
	 * 因此这里只需在「曾进入降级」时调用一次即可，无需守卫重复调用。
	 *
	 * 用法：Ui.startup(body, function () { loadAll(); });
	 */
	api.startup = function (body, onReady) {
		/* 先挂监听，再启动：保证任何时刻进入 degraded 都能被捕获。
		 * onConnectionStateChange 注册时会立刻回调一次当前状态，
		 * 因此场景 a 无需额外分支。 */
		var onState = function (state) {
			if (state === 'degraded' || state === 'error') {
				api.degradedNotice(body, onReady);
			}
		};
		Mt5700d.client.onConnectionStateChange(onState);

		/* 无模组提示：与后端未就绪提示并行管理；客户端没有该接口时自动跳过 */
		if (typeof Mt5700d.client.onModemStateChange === 'function') api.modemNotice(body);

		/* 页面离场注销：ATClient 是单例，不摘的话每进一次页面就多一个
		 * 捕获 body/onReady 的闭包，切页次数多了会一直积累。 */
		api.onLeave(function () { Mt5700d.client.offConnectionStateChange(onState); });

		return Mt5700d.client.connect().then(function () {
			if (Mt5700d.client.state === 'degraded') {
				api.degradedNotice(body, onReady);
				return;
			}
			if (typeof onReady === 'function') onReady();
		}).catch(function (err) {
			/* connect 自身已保证不 reject；这里是最后一道兜底，保证页面不白屏 */
			console.warn('启动流程异常', err);
			if (typeof onReady === 'function') {
				try { onReady(); } catch (e) { /* ignore */ }
			}
		});
	};

	/* ---------- 常用 AT 辅助 ---------- */

	api.sleep = function (ms) {
		return new Promise(function (resolve) { window.setTimeout(resolve, ms); });
	};

	// 发命令前固定等待 100ms，保证命令之间的发送间隔
	api.sendCmd = function (command) {
		return api.sleep(100).then(function () { return Mt5700d.client.sendCommand(command); });
	};

	// 错误文本还原：把 CME ERROR 等原始错误码转成可读中文提示
	api.atErrorText = function (res, fallback) {
		if (!res || res.success) return fallback;
		var msg = res.error || fallback;
		if (typeof msg === 'string' && msg.indexOf('CME ERROR') >= 0) {
			var code = msg.match(/CME ERROR:\s*(\d+)/);
			if (code) {
				var map = {
					'1': '未指定的错误', '3': '操作不允许', '4': '操作不支持', '10': '模组忙',
					'11': 'PIN 未输入或错误', '13': 'SIM 故障', '14': 'SIM 已满', '21': '无效字符',
					'22': '无效索引', '100': '未知错误', '513': 'SIM 锁定', '515': 'SIM 错误',
					'516': '内存满', '517': '无效内存索引', '518': '内存错误'
				};
				return map[code[1]] || msg;
			}
		}
		return msg;
	};

	// 飞行模式：CFUN=0 开启（关射频），CFUN=1 关闭。返回是否成功。
	api.setFlightMode = function (on) {
		return api.sendCmd('AT+CFUN=' + (on ? '0' : '1')).then(function (res) { return !!res.success; });
	};


	/* ---------- 通用渲染 ---------- */



	/* ---------- 自动刷新 ---------- */

	// 自动刷新开关 + 间隔选择。返回 { el, setEnabled, setInterval, getInterval, isEnabled }
	api.autoRefresh = function (onChange) {
		var wrap = E('div', { 'class': 'at-autorefresh' });
		var enabled = true;
		var interval = 5;
		var chk = document.createElement('input');
		chk.type = 'checkbox';
		chk.checked = true;
		var label = E('label', { 'class': 'at-autorefresh-label' }, '自动刷新 ');
		label.insertBefore(chk, label.firstChild);
		var sel = document.createElement('select');
		sel.className = 'cbi-input-select';
		sel.style.width = '90px';
		[3, 5, 10, 15, 30, 60].forEach(function (s) {
			var opt = document.createElement('option');
			opt.value = String(s);
			opt.textContent = s + ' 秒';
			if (s === interval) opt.selected = true;
			sel.appendChild(opt);
		});
		sel.addEventListener('change', function () {
			interval = parseInt(sel.value, 10);
			if (onChange) onChange(enabled, interval);
		});
		chk.addEventListener('change', function () {
			enabled = chk.checked;
			if (onChange) onChange(enabled, interval);
		});
		label.appendChild(sel);
		wrap.appendChild(label);
		return {
			el: wrap,
			setEnabled: function (v) { enabled = v; chk.checked = v; },
			setInterval: function (s) { interval = s; sel.value = String(s); },
			getInterval: function () { return interval; },
			isEnabled: function () { return enabled; }
		};
	};

	/* ---------- 定时器/订阅生命周期（切页自动清理） ---------- */

	var _hooks = [];

	function _installHashHook() {
		if (_installHashHook._done) return;
		_installHashHook._done = true;
		window.addEventListener('hashchange', function () {
			/*
			 * 同步快照，延后执行。
			 *
			 * 快照必须在本 tick 内取：此刻路由派发刚起步、目标视图尚未 load/render，
			 * _hooks 里只可能是离场视图的钩子。若连快照一起推迟到回调里，凡是
			 * load() 能纯微任务走完的视图（无网络边界，例如命中本地缓存）会抢先
			 * 注册完毕，新页的钩子就会被 old 一并捕获并立刻执行 —— 后果是刚进页面
			 * 就把本页的轮询/监听摘掉，以及误调 closeSession() 之类的离场清理。
			 *
			 * 执行仍延后一拍，保留「等路由派发完成再清理」的原有意图：
			 * 清理回调里常要摘 document/window 监听器、释放会话租约，晚一点跑可以
			 * 避开与 LuCI 自身 DOM 更新的竞争。
			 */
			var leaving = _hooks;
			_hooks = [];
			setTimeout(function () {
				leaving.forEach(function (fn) { try { fn(); } catch (e) { /* ignore */ } });
			}, 0);
		});
	}

	/**
	 * set interval，路由切换（hashchange）时自动 clear。
	 * 返回定时器 id。
	 */
	api.interval = function (ms, fn) {
		_installHashHook();
		var id = setInterval(fn, ms);
		_hooks.push(function () { clearInterval(id); });
		return id;
	};

	/**
	 * 注册「离开本页」回调：路由切换（hashchange）时执行。
	 * LuCI view 没有 dispose 钩子；用于退订推送、释放会话/租约、
	 * 摘除挂在 document/window 上的监听器等 interval 覆盖不到的清理。
	 */
	api.onLeave = function (fn) {
		_installHashHook();
		_hooks.push(fn);
	};


	return api;
})();

var UiClass = L.Class.extend(Ui);
if (typeof window !== 'undefined') {
	window.Ui = new UiClass();
}
return UiClass;
