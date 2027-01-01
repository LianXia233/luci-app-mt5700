'use strict';

/*
 * 通知 / 报错在移动端与 PC 双端的兼容回归（静态 + 场景约束）。
 *
 * 钉死本次「双端兼容」的几条底线，防止后续改样式时只改一端：
 *   1. 移动端 toast（<=768px）改到底部浮层、限高内部滚动、避开安全区，
 *      与顶部悬浮提示条错开，不再盖住提示条的复制/关闭按钮；
 *   2. 移动端 toast 按钮放大到 32px 触摸目标，提示条按钮 36px，
 *      正文与按钮之间留出足够间隙（padding-right 96px）不贴边；
 *   3. 页面存在提示条（body.mt5700-has-float-notice）时，PC / 横屏的 toast
 *      也避到下方，避免两条 fixed 通知重叠；
 *   4. 触摸设备（hover: none）不靠 mouseenter/focus 暂停计时，改为点击通知外
 *      恢复，避免 toast 停在屏幕上永不消失；
 *   5. minimal 模式底部 toast 同样避开安全区；
 *   6. 无模组提示条与「后端未就绪」提示条互斥，且离场注销连接回调；
 *   7. 极矮视口下提示条最低高度 84px 而不是 120px。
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

/* ---------- 1) 移动端 toast：底部浮层 + 限高滚动 + 安全区 ---------- */
const _mtStart = mtCss.indexOf('@media (max-width: 768px) {\n  .mt5700-toast {');
const _mtEnd = _mtStart >= 0 ? mtCss.indexOf('body.mt5700-has-float-notice .mt5700-toast', _mtStart) : -1;
const mobileToast = (_mtStart >= 0 && _mtEnd > _mtStart) ? mtCss.slice(_mtStart, _mtEnd) : '';
check('移动端 toast 媒体查询存在', mobileToast.length > 0);
check('移动端 toast 顶部取消、改到底部', /\.mt5700-toast \{[\s\S]*top: auto;[\s\S]*bottom: calc\(14px \+ env\(safe-area-inset-bottom, 0px\)\);/.test(mobileToast));
check('移动端 toast 限高内部滚动（不再占满屏幕）', /max-height: min\(46vh, 360px\);/.test(mobileToast));
check('移动端 toast 左右留边不溢出', /max-width: calc\(100vw - 20px\);/.test(mobileToast));
check('移动端 toast 底部进入/退出动画', /mt5700-toast-in-bottom/.test(mobileToast) && /mt5700-toast-out-bottom/.test(mobileToast));
check('移动端 toast 按钮 32px 触摸目标', /\.mt5700-toast-btn \{[\s\S]*height: 32px;/.test(mobileToast) && /\.mt5700-toast-close \{[\s\S]*width: 32px;/.test(mobileToast));
check('toast 内部滚动带 overscroll 隔离', /overscroll-behavior: contain;/.test(mtCss) && /-webkit-overflow-scrolling: touch;/.test(mtCss));
check('长 toast 滚动时按钮保持可见（tools sticky）', /\.mt5700-toast-tools \{[\s\S]*position: sticky;[\s\S]*top: 0;/.test(mtCss));
check('toast 遵循 reduced-motion', /@media \(prefers-reduced-motion: reduce\) \{\s*\.mt5700-toast, \.mt5700-toast-hide \{ animation: none; \}/.test(mtCss));

/* ---------- 2) 提示条存在时 toast 避让（PC / 横屏） ---------- */
check('body 带提示条标记时 toast 移到底部',
	/body\.mt5700-has-float-notice \.mt5700-toast \{[\s\S]*top: auto;[\s\S]*bottom: calc\(20px \+ env\(safe-area-inset-bottom, 0px\)\);/.test(mtCss));
check('避让时使用底部动画',
	/body\.mt5700-has-float-notice \.mt5700-toast\.mt5700-toast-hide \{[\s\S]*animation-name: mt5700-toast-out-bottom;/.test(mtCss));
check('ui.js 维护提示条标记（有则加、无则删）',
	uiJs.indexOf("document.body.classList.add('mt5700-has-float-notice')") > 0
	&& uiJs.indexOf("document.body.classList.remove('mt5700-has-float-notice')") > 0
	&& uiJs.indexOf('function syncFloatNoticeFlag()') > 0);
check('降级提示条与无模组提示条都同步标记',
	(uiJs.match(/syncFloatNoticeFlag\(\);/g) || []).length >= 6);

/* ---------- 3) 移动端提示条：触摸目标 + 正文间隙 ---------- */
const mobileNotice = (globalCss.match(/@media \(max-width: 768px\) \{[\s\S]*?html body \.mt5700-float-notice \{[\s\S]*?\n\t\}/) || [''])[0];
check('移动端提示条贴边布局（保留 left/right 16px 约束）', /left: 16px !important;[\s\S]*right: 16px !important;/.test(mobileNotice));
check('移动端提示条正文与按钮留足间隙（padding-right 96px）', /padding: 10px 96px 12px 12px !important;/.test(mobileNotice));
check('移动端提示条关闭按钮 36px 触摸目标', /\.mt5700-float-notice-x \{[\s\S]*width: 36px !important;[\s\S]*height: 36px !important;/.test(globalCss));
check('移动端提示条复制按钮 36px 触摸目标', /\.mt5700-float-notice-copy \{[\s\S]*min-width: 42px !important;[\s\S]*height: 36px !important;/.test(globalCss));
check('提示条内部滚动带 overscroll 隔离', /\.mt5700-float-notice \{[\s\S]*overscroll-behavior: contain;/.test(globalCss));
check('提示条避开顶部安全区', /html body \.mt5700-float-notice \{[\s\S]*margin-top: env\(safe-area-inset-top, 0px\) !important;/.test(globalCss));

/* ---------- 4) minimal 模式底部 toast 安全区 ---------- */
check('minimal 桌面 toast 底部避开安全区',
	/bottom: calc\(var\(--md-sys-space-6\) \+ env\(safe-area-inset-bottom, 0px\)\) !important;/.test(md3Css));
check('minimal 手机 toast 底部避开安全区',
	/bottom: calc\(var\(--md-sys-space-4\) \+ env\(safe-area-inset-bottom, 0px\)\) !important;/.test(md3Css));

/* ---------- 5) 触摸设备计时器不卡死 ---------- */
const toastSrc = mtJs.slice(mtJs.indexOf('api.toast = function'), mtJs.indexOf('api.success = function'));
check('toast 区分触摸设备（hover: none）', /matchMedia\('\(hover: none\)'\)/.test(toastSrc));
check('触摸设备不在通知内靠 mouseenter/focus 永久暂停', /if \(noHover\) \{[\s\S]*touchstart[\s\S]*pointerdown/.test(toastSrc)
	&& /else \{[\s\S]*mouseenter[\s\S]*mouseleave[\s\S]*focusin[\s\S]*focusout/.test(toastSrc));
check('点击通知外恢复计时并清理监听', /docPointerHandler = function[\s\S]*resumeTimer\(\)/.test(toastSrc)
	&& /removeEventListener\('pointerdown', docPointerHandler\)/.test(toastSrc));
check('toast 复制按钮在 1200 字符内使用 trText（i18n 约定）',
	toastSrc.indexOf('trText(') > 0 && toastSrc.indexOf('trText(') < 1200);

/* ---------- 6) 无模组提示条与后端降级提示条互斥 ---------- */
const modemSrc = uiJs.slice(uiJs.indexOf('api.modemNotice = function'), uiJs.indexOf('api.startup = function'));
check('无模组提示条检查后端是否未就绪（避免叠条）', modemSrc.indexOf('function isBackendDown()') > 0
	&& /offline && !isBackendDown\(\)/.test(modemSrc));
check('无模组提示条随后端连接状态显示 / 隐藏', modemSrc.indexOf('onConnectionStateChange(onConn)') > 0);
check('离场注销连接回调（单例回调不堆积）', modemSrc.indexOf('offConnectionStateChange(onConn)') > 0);
check('无模组提示条仍注册/注销模组状态回调', modemSrc.indexOf('onModemStateChange(onModem)') > 0
	&& modemSrc.indexOf('offModemStateChange(onModem)') > 0);

/* ---------- 7) 极矮视口提示条最低高度 ---------- */
check('placeNotice 极矮视口最低高度 84px', /var maxH = Math\.max\(84, vh - top - 12\);/.test(uiJs));

/* ---------- 8) 版本戳已递增（改 CSS 必须升级缓存戳） ---------- */
check('MT5700_CSS_VERSION = 2.46.22', /var MT5700_CSS_VERSION = '2\.46\.22';/.test(mtJs));
check('GLOBAL_CSS_VERSION = 1.1.2', /var GLOBAL_CSS_VERSION = '1\.1\.2';/.test(mtJs));
check('MT5700_MD3_CSS_VERSION = 1.5.1', /var MT5700_MD3_CSS_VERSION = '1\.5\.1';/.test(mtJs));

/* ---------- 9) LF 行尾 ---------- */
[['mt5700.css', mtCss], ['global.css', globalCss], ['md3.css', md3Css], ['mt5700.js', mtJs], ['ui.js', uiJs]].forEach(function (pair) {
	check(pair[0] + ': LF 行尾', pair[1].indexOf('\r\n') < 0);
});

const failed = results.filter(function (r) { return !r.ok; });
console.log('\n' + (results.length - failed.length) + '/' + results.length + ' passed');
process.exit(failed.length ? 1 : 0);
