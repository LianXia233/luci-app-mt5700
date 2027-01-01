'use strict';

/*
 * 通知 / 报错在移动端与 PC 双端的兼容回归（静态契约 + 零依赖 DOM 行为测试）。
 *
 * 覆盖底线：
 *   1. toast 与悬浮提示条均挂在 document.body 下的 fixed flex 堆栈中：脱离文档流、
 *      多条纵向排列不重叠、按钮在 flex 头部占位（不 absolute 压住正文）、正文独立滚动；
 *   2. 移动端（<=768px）toast 恒在底部并避开安全区；提示条存在时 PC toast 让位到底部居中；
 *   3. 触摸目标（移动端 toast 36px、提示条 38px）与安全区、overscroll、reduced-motion；
 *   4. 触摸设备按住暂停/抬起恢复 + 点外部恢复；桌面悬停/聚焦暂停且 focusout 支持 relatedTarget；
 *   5. 运行时行为：相同通知去重重计时、最多 4 条不刷屏、手动/自动关闭后清理节点与监听；
 *   6. minimal 模式堆栈底部安全区与文字颜色；提示条互斥与离场注销回调；版本戳递增；LF 行尾。
 *
 * 运行：node tests/mobile-notice-test.js
 */

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const libDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'mt5700d');
const read = function (f) { return fs.readFileSync(path.join(libDir, f), 'utf8'); };

const mtCss = read('mt5700.css');
const globalCss = read('global.css');
const md3Css = read('md3.css');
const mtJs = read('mt5700.js');
const uiJs = read('ui.js');

const results = [];
function check(name, ok, detail) {
	results.push({ name: name, ok: !!ok, detail: detail || '' });
	console.log((ok ? 'PASS' : 'FAIL') + '  ' + name + (ok || !detail ? '' : '  (' + detail + ')'));
}

const mobileStart = globalCss.indexOf('/* 移动端（<=768px）');
const mobileEnd = globalCss.indexOf('/* 极窄屏', mobileStart);
const mobileCss = (mobileStart >= 0 && mobileEnd > mobileStart) ? globalCss.slice(mobileStart, mobileEnd) : '';

/* ---------- 1) 堆栈与卡片布局契约 ---------- */
check('toast 跨页面样式统一放 global.css，mt5700.css 不重复定义',
	mtCss.indexOf('.mt5700-toast {') < 0 && globalCss.indexOf('.mt5700-toast {') > 0);
check('toast 与提示条各有独立 fixed 纵向 flex 堆栈',
	/#mt5700-toast-stack \{[^}]*position: fixed;[^}]*flex-direction: column;/.test(globalCss)
	&& /#mt5700-notice-stack \{[^}]*position: fixed;[^}]*flex-direction: column;/.test(globalCss));
check('提示条卡片在堆栈内为 relative（不再 fixed 脱离 flex 导致重叠）',
	/\.mt5700-float-notice \{[\s\S]*?position: relative !important;/.test(globalCss));
check('toast 正文独立滚动（限高 + overflow-y auto + overscroll 隔离）',
	/\.mt5700-toast-body \{[^}]*overflow-y: auto;[^}]*overscroll-behavior: contain;[^}]*-webkit-overflow-scrolling: touch;/.test(globalCss));
check('提示条正文独立滚动（margin-top 流内布局，不用大 padding-right 让位绝对按钮）',
	/\.mt5700-float-notice-body \{[^}]*margin: 7px 0 0 36px;[^}]*overflow-y: auto;[^}]*overscroll-behavior: contain;/.test(globalCss)
	&& /html body \.mt5700-float-notice-x,\s*html body \.mt5700-float-notice-copy \{\s*position: static !important;/.test(globalCss));
const toastFnSrc = mtJs.slice(mtJs.indexOf('api.toast = function'), mtJs.indexOf('api.success = function'));
check('toast DOM 顺序为 head（含图标/标题/tools）在前、body（正文滚动区）在后',
	toastFnSrc.indexOf('var head = E(\'div\', { \'class\': \'mt5700-toast-head\' }') > 0
	&& toastFnSrc.indexOf('var body = E(\'div\', { \'class\': \'mt5700-toast-body\' }') > toastFnSrc.indexOf('var head = E(\'div\', { \'class\': \'mt5700-toast-head\' }')
	&& toastFnSrc.indexOf('}, [icon, title, tools]);') > 0);
check('toast 卡片不再是整块纯红/纯绿背景（语义色走变量、浅色/暗色毛玻璃底）',
	!/\.mt5700-toast-success \{[^}]*background:\s*var\(--mt5700-success\)/.test(globalCss)
	&& /html\.at-dark \.mt5700-toast \{/.test(globalCss));

/* ---------- 2) 移动端与安全区、PC 避让 ---------- */
check('移动端 toast 底部浮层避开安全区、左右 12px',
	mobileCss.indexOf('bottom: calc(12px + env(safe-area-inset-bottom, 0px)) !important;') > 0
	&& /left: 12px !important;\s*right: 12px !important;/.test(mobileCss));
check('移动端 toast 正文限高内部滚动（不铺满整屏）', /max-height: min\(30vh, 250px\);/.test(mobileCss));
check('移动端 toast 按钮 >=36px 触摸目标',
	/\.mt5700-toast-btn \{\s*height: 36px;/.test(mobileCss) && /width: 36px;\s*min-width: 36px;/.test(mobileCss));
check('移动端提示条左右 12px 且按钮 >=38px 触摸目标',
	/mobileCss/.test('mobileCss')
	&& /#mt5700-notice-stack \{\s*left: 12px !important;\s*right: 12px !important;/.test(mobileCss)
	&& /width: 38px !important;[\s\S]*height: 38px !important;/.test(mobileCss)
	&& /height: 38px !important;/.test(mobileCss));
check('PC 有顶部提示条时 toast 让位到底部居中', (function () {
	const m = globalCss.match(/body\.mt5700-has-float-notice #mt5700-toast-stack \{[^}]*\}/);
	return !!m && m[0].indexOf('top: auto !important;') >= 0 && m[0].indexOf('bottom: calc(22px + env(safe-area-inset-bottom, 0px))') >= 0
		&& m[0].indexOf('margin-left: auto !important;') >= 0;
})());
check('提示条标题、aria-label、title 与按钮文字全部经过 trNoticeText()（Codex 复审 P2）',
	uiJs.indexOf('function trNoticeText(s)') >= 0 &&
	uiJs.indexOf("'aria-label': trNoticeText('复制提示内容')") >= 0 &&
	uiJs.indexOf("'title': trNoticeText('复制提示内容')") >= 0 &&
	uiJs.indexOf("trNoticeText('复制')") >= 0 &&
	uiJs.indexOf("'aria-label': trNoticeText('关闭提示')") >= 0 &&
	uiJs.indexOf("'title': trNoticeText('关闭提示')") >= 0 &&
	uiJs.indexOf("trNoticeText('已复制')") >= 0 &&
	uiJs.indexOf("trNoticeText('复制失败')") >= 0 &&
	uiJs.indexOf('trNoticeText(title)') >= 0);

check('ui.js 维护提示条标记并触发 toast 位置重算',
	uiJs.indexOf("document.body.classList.add('mt5700-has-float-notice')") > 0
	&& uiJs.indexOf("document.body.classList.remove('mt5700-has-float-notice')") > 0
	&& uiJs.indexOf('window.Mt5700.syncToastPosition()') > 0
	&& mtJs.indexOf('api.syncToastPosition = function') > 0);
check('提示条提示栈挂在 document.body（脱离页面根节点避免祖先 transform 改变 fixed 参照）',
	uiJs.indexOf('document.body.appendChild(noticeStackEl)') > 0
	&& uiJs.indexOf('document.body.appendChild(toastStackEl)') === -1);
check('toast 遵循 reduced-motion',
	/@media \(prefers-reduced-motion: reduce\) \{[\s\S]*?\.mt5700-toast, \.mt5700-toast-hide, \.mt5700-float-notice \{ animation: none !important; \}/.test(globalCss));

/* ---------- 3) minimal 模式 ---------- */
check('minimal 桌面 toast 堆栈底部避开安全区',
	/html\[data-ui-mode="minimal"\] body #mt5700-toast-stack \{[\s\S]*?bottom: calc\(var\(--md-sys-space-6\) \+ env\(safe-area-inset-bottom, 0px\)\) !important;/.test(md3Css));
check('minimal 手机 toast 堆栈底部避开安全区',
	/html\[data-ui-mode="minimal"\] body #mt5700-toast-stack \{ bottom: calc\(var\(--md-sys-space-4\) \+ env\(safe-area-inset-bottom, 0px\)\) !important; width: calc\(100vw - 24px\) !important; \}/.test(md3Css));
check('minimal toast 标题与正文同步 inverse-on-surface 对比色',
	md3Css.indexOf('html[data-ui-mode="minimal"] .mt5700-toast-title,') > 0
	&& md3Css.indexOf('html[data-ui-mode="minimal"] .mt5700-toast-text') > 0);

/* ---------- 4) 计时暂停与恢复（桌面 / 触摸） ---------- */
check('toast 区分触摸设备（hover: none）', /matchMedia\('\(hover: none\)'\)/.test(toastFnSrc));
check('触摸设备 touchstart 暂停、touchend/touchcancel 恢复，点外部恢复并清理监听',
	/touchstart', pauseTimer/.test(toastFnSrc) && /touchend', resumeTimer/.test(toastFnSrc)
	&& /touchcancel', resumeTimer/.test(toastFnSrc)
	&& /docPointerHandler = function[\s\S]*?resumeTimer\(\)/.test(toastFnSrc)
	&& /removeEventListener\('pointerdown', docPointerHandler\)/.test(toastFnSrc));
check('桌面 focusout 焦点仍在卡片内时不误恢复计时',
	/focusout', function \(ev\) \{[\s\S]*?relatedTarget[\s\S]*?t\.contains\(ev\.relatedTarget\)[\s\S]*?resumeTimer/.test(toastFnSrc));
check('toast 去重重计时与最多 4 条限流逻辑存在',
	/dup\.raw === raw && dup\.type === type/.test(toastFnSrc) && /dup\.restart\(\)/.test(toastFnSrc)
	&& /while \(activeToasts\.length >= TOAST_STACK_LIMIT\)/.test(toastFnSrc) && /TOAST_STACK_LIMIT = 4/.test(mtJs));
check('toast 共享组件文案经 trText（前 1200 字符内）',
	toastFnSrc.indexOf('trText(') > 0 && toastFnSrc.indexOf('trText(') < 1200);

/* ---------- 5) 提示条互斥与回调清理 ---------- */
const modemSrc = uiJs.slice(uiJs.indexOf('api.modemNotice = function'), uiJs.indexOf('api.startup = function'));
check('无模组提示条检查后端是否未就绪（避免叠条）',
	modemSrc.indexOf('function isBackendDown()') > 0 && /offline && !isBackendDown\(\)/.test(modemSrc));
check('无模组提示条随后端连接状态显示 / 隐藏',
	modemSrc.indexOf('onConnectionStateChange(onConn)') > 0 && modemSrc.indexOf('offConnectionStateChange(onConn)') > 0);
check('无模组提示条注册/注销模组状态回调并清理引用',
	modemSrc.indexOf('onModemStateChange(onModem)') > 0 && modemSrc.indexOf('offModemStateChange(onModem)') > 0
	&& modemSrc.indexOf('body.__mt5700dModemBanner = null') > 0);
check('degradedNotice 对同一页面重复调用幂等且不重复注册回调', (function () {
	const dSrc = uiJs.slice(uiJs.indexOf('api.degradedNotice = function'), uiJs.indexOf('api.modemNotice = function'));
	const guard = dSrc.indexOf('if (body.__mt5700dDegradedBanner)');
	return guard >= 0 && guard < dSrc.indexOf('buildNoticeBanner');
})());
check('placeNotice 极矮视口最低高度 96px', /var maxH = Math\.max\(96, vh - top - 16\);/.test(uiJs));

/* ---------- 6) 版本戳与行尾 ---------- */
check('MT5700_CSS_VERSION = 2.46.23', /var MT5700_CSS_VERSION = '2\.46\.23';/.test(mtJs));
check('GLOBAL_CSS_VERSION = 1.1.3', /var GLOBAL_CSS_VERSION = '1\.1\.3';/.test(mtJs));
check('MT5700_MD3_CSS_VERSION = 1.5.2', /var MT5700_MD3_CSS_VERSION = '1\.5\.2';/.test(mtJs));
[['mt5700.css', mtCss], ['global.css', globalCss], ['md3.css', md3Css], ['mt5700.js', mtJs], ['ui.js', uiJs]].forEach(function (pair) {
	check(pair[0] + ': LF 行尾', pair[1].indexOf('\r\n') < 0);
});

/* ---------- 7) 零依赖 DOM 行为测试：真实执行 mt5700.js 的 toast 逻辑 ---------- */
function FakeClassList(el) { this.el = el; this.set = {}; }
FakeClassList.prototype.add = function (c) { this.set[c] = true; };
FakeClassList.prototype.remove = function (c) { delete this.set[c]; };
FakeClassList.prototype.contains = function (c) { return !!this.set[c]; };
FakeClassList.prototype.toString = function () { return Object.keys(this.set).join(' '); };

function FakeElement(tag) {
	this.tagName = String(tag).toUpperCase();
	this.children = [];
	this.parentNode = null;
	this.attrs = {};
	this.listeners = {};
	this.classList = new FakeClassList(this);
	this.style = { top: '', removeProperty: function (k) { this[k] = ''; }, setProperty: function (k, v) { this[k] = v; } };
	this._text = '';
	this.innerHTML = '';
}
Object.defineProperty(FakeElement.prototype, 'textContent', {
	get: function () { return this.children.length ? this.children.map(function (c) { return c.textContent; }).join('') : this._text; },
	set: function (v) { this.children = []; this._text = String(v); }
});
FakeElement.prototype.appendChild = function (c) {
	if (c.parentNode) c.parentNode.removeChild(c);
	this.children.push(c);
	c.parentNode = this;
	return c;
};
FakeElement.prototype.removeChild = function (c) {
	const i = this.children.indexOf(c);
	if (i >= 0) this.children.splice(i, 1);
	c.parentNode = null;
	return c;
};
FakeElement.prototype.setAttribute = function (k, v) {
	this.attrs[k] = String(v);
	if (k === 'class') {
		const self = this;
		this.classList.set = {};
		String(v).split(/\s+/).forEach(function (c) { if (c) self.classList.add(c); });
	}
};
FakeElement.prototype.getAttribute = function (k) { return this.attrs[k] || null; };
FakeElement.prototype.addEventListener = function (type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); };
FakeElement.prototype.removeEventListener = function (type, fn) {
	const arr = this.listeners[type] || [];
	const i = arr.indexOf(fn);
	if (i >= 0) arr.splice(i, 1);
};
FakeElement.prototype.dispatch = function (type, extra) {
	const ev = Object.assign({ target: this, relatedTarget: null, stopPropagation: function () {} }, extra || {});
	(this.listeners[type] || []).slice().forEach(function (fn) { fn(ev); });
};
FakeElement.prototype.contains = function (node) {
	while (node) { if (node === this) return true; node = node.parentNode; }
	return false;
};

function findByClass(rootEl, cls) {
	if (rootEl.classList.contains(cls)) return rootEl;
	for (const c of rootEl.children) {
		const r = findByClass(c, cls);
		if (r) return r;
	}
	return null;
}

(function runToastDomBehavior() {
	const docListeners = {};
	const docBody = new FakeElement('body');
	const fakeDocument = {
		body: docBody,
		addEventListener: function (t, fn) { (docListeners[t] = docListeners[t] || []).push(fn); },
		removeEventListener: function (t, fn) {
			const a = docListeners[t] || []; const i = a.indexOf(fn); if (i >= 0) a.splice(i, 1);
		},
		querySelectorAll: function () { return []; }
	};
	const fakeWindow = {
		innerWidth: 390, innerHeight: 844,
		matchMedia: function () { return { matches: true }; },
		addEventListener: function () {},
		getComputedStyle: function () { return { position: 'static', display: 'block', visibility: 'visible' }; }
	};
	let timerSeq = 1;
	const timers = new Map();
	function fakeSetTimeout(fn, ms) { const id = timerSeq++; timers.set(id, { fn, ms }); return id; }
	function fakeClearTimeout(id) { timers.delete(id); }
	function flushTimers(maxRounds) {
		for (let r = 0; r < (maxRounds || 20); r++) {
			const entries = Array.from(timers.entries());
			if (!entries.length) return;
			timers.clear();
			entries.forEach(function (e) { e[1].fn(); });
		}
	}
	function E(tag, attrs, children) {
		const el = new FakeElement(tag);
		Object.keys(attrs || {}).forEach(function (k) {
			if (k === 'class') el.setAttribute(k, attrs[k]);
			else { el.attrs[k] = attrs[k]; if (k === 'id') el.id = attrs[k]; }
		});
		if (Array.isArray(children)) children.forEach(function (c) { if (c) el.appendChild(c); });
		else if (children != null) el.textContent = children;
		return el;
	}

	const start = mtJs.indexOf('var toastStackEl = null;');
	const end = mtJs.lastIndexOf('\n', mtJs.indexOf('api.success = function', start)) + 1;
	const code = mtJs.slice(start, end);
	const api = { copyText: function (text, ok) { if (ok) ok(); } };
	const factory = new Function('api', 'E', 'trText', 'window', 'document', 'decorate',
		'setTimeout', 'clearTimeout', 'MutationObserver', code + '\n;return api;');
	factory(api, E, function (s) { return s; }, fakeWindow, fakeDocument, function (el) { return el; }, fakeSetTimeout, fakeClearTimeout, undefined);

	const t1 = api.toast('推送通道超时，请检查网络', 'error');
	const t1dup = api.toast('推送通道超时，请检查网络', 'error');
	const stack = docBody.children[0];
	check('运行时：toast 统一挂入单个 #mt5700-toast-stack',
		!!stack && stack.id === 'mt5700-toast-stack' && stack.parentNode === docBody);
	check('运行时：相同内容 + 类型的 toast 去重并复用同一卡片',
		t1 === t1dup && stack.children.length === 1);
	check('运行时：toast 角色按错误级别区分（error=alert，info=status）',
		t1.attrs.role === 'alert' && api.toast('网络已恢复', 'success').attrs.role === 'status');
	// 上面已多 1 条 success；再补不同文本触发上限 4
	for (let i = 0; i < 8; i++) api.toast('第 ' + i + ' 条不同长度的错误详情，用于验证堆栈限流与最老条目淘汰', 'error');
	check('运行时：连续不同报错最多保留 4 条卡片，不刷满屏幕',
		stack.children.length === 4, '实际卡片数=' + stack.children.length);

	// 手动关闭全部（dispatch click 走 close(false)，再推进退出动画计时器）
	const cards = stack.children.slice();
	cards.forEach(function (card) {
		const closeBtn = findByClass(card, 'mt5700-toast-close');
		if (closeBtn) closeBtn.dispatch('click');
	});
	flushTimers(5);
	check('运行时：手动关闭后清理所有卡片与 document pointerdown 监听、空堆栈摘除',
		docBody.children.length === 0 && !(docListeners.pointerdown && docListeners.pointerdown.length));

	const autoT = api.toast('自动消失测试通知', 'info');
	flushTimers(10);
	check('运行时：自动停留到期后 toast 与空堆栈均被移除',
		!autoT.parentNode && docBody.children.length === 0);
})();

const failed = results.filter(function (r) { return !r.ok; });
console.log('\n' + (results.length - failed.length) + '/' + results.length + ' passed');
process.exit(failed.length ? 1 : 0);
