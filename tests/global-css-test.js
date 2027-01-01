'use strict';
/**
 * 全局样式可达性回归检查（弹窗可读性 + 后端未就绪提示条）
 *
 * 保护对象：这两项是**插件级组件**，不能只对「加载了 at.css」的页面生效。
 * 历史问题：提示条样式一度写在 at.css（由 ui.js 注入，11/12 页），
 * service.js 是唯一只 require mt5700 的视图，提示条在它那里退回
 * LuCI 原生 .alert-message（static、撑满、把内容整体下推）。
 *
 * 现状约定：两段样式统一放在 mt5700d/global.css，由 mt5700.js 注入；
 * 因为 12 个视图全部 require mt5700d/mt5700，所以注入一次即全覆盖。
 *
 * 覆盖：
 *   1) 每个视图都依赖 mt5700d/mt5700（→ 必然拿到 global.css）；
 *   2) mt5700.js 注入 global.css，且注入顺序在 mt5700.css 之后；
 *   3) global.css 含提示条与四套弹窗结构的选择器，且只调颜色不动版式；
 *   4) at.css / mt5700.css 不再重复定义这些选择器（防止又散回两处）；
 *   5) ui.js 的声音条不再依赖 at.css 注入；
 *   6) 相关文件保持 LF 行尾。
 *
 * 运行：node tests/global-css-test.js
 */

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const libDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'mt5700d');
const viewDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'view', 'mt5700d');

const read = function (p) { return fs.readFileSync(p, 'utf8'); };

const mtJs = read(path.join(libDir, 'mt5700.js'));
const uiJs = read(path.join(libDir, 'ui.js'));
const globalCss = read(path.join(libDir, 'global.css'));
const mtCss = read(path.join(libDir, 'mt5700.css'));
const atCss = read(path.join(libDir, 'at.css'));

const results = [];
function check(name, ok, detail) {
	results.push({ name: name, ok: !!ok, detail: detail || '' });
	console.log((ok ? '  ok   ' : '  FAIL ') + name + (ok || !detail ? '' : '  ← ' + detail));
}

/* ---------- 1) 视图依赖 ---------- */
const views = fs.readdirSync(viewDir).filter(function (f) { return f.endsWith('.js'); });
check('视图数量为 12（菜单路由一致）', views.length === 12, '实际 ' + views.length);

const needUi = [];
const missMt = [];
views.forEach(function (f) {
	const src = read(path.join(viewDir, f));
	if (!/'require mt5700d\/mt5700'/.test(src)) missMt.push(f);
	if (!/'require mt5700d\/ui'/.test(src)) needUi.push(f);
});
check('全部视图 require mt5700d/mt5700（global.css 可达）',
	missMt.length === 0, '缺: ' + missMt.join(', '));
check('视图普遍复用公共组件库（require ui）',
	needUi.length <= 1, '未引入 ui 的视图: ' + (needUi.join(', ') || '无'));

/* ---------- 2) 注入点与顺序 ---------- */
const iMt = mtJs.indexOf('mt5700.css?v=');
const iGl = mtJs.indexOf('global.css?v=');
check('mt5700.js 注入 global.css', iGl > 0);
check('global.css 在 mt5700.css 之后注入（作为最终修订层）',
	iMt > 0 && iGl > iMt, 'mt5700.css@' + iMt + ' global.css@' + iGl);
check('global.css 有独立版本号', /var GLOBAL_CSS_VERSION = '\d+\.\d+\.\d+';/.test(mtJs));
check('at.css 版本号已递增到 1.15.0 及以上',
	(function () {
		const m = uiJs.match(/var AT_CSS_VERSION = '(\d+)\.(\d+)\.(\d+)';/);
		if (!m) return false;
		const v = [+m[1], +m[2], +m[3]];
		return v[0] > 1 || (v[0] === 1 && (v[1] > 15 || (v[1] === 15 && v[2] >= 0)));
	})());

/* ---------- 3) global.css 内容 ---------- */
check('含提示条根类 .mt5700-float-notice', globalCss.indexOf('.mt5700-float-notice {') > 0);
check('提示条堆栈为 fixed 悬浮且子项不脱离 flex 流（不吃文档流也不互相重叠）',
	/#mt5700-notice-stack \{[\s\S]*?position: fixed;[\s\S]*?display: flex;[\s\S]*?flex-direction: column;/.test(globalCss)
	&& /\.mt5700-float-notice \{[\s\S]*?position: relative !important;/.test(globalCss));
check('提示条宽度受视口约束', /width: min\(480px, calc\(100vw - 40px\)\);/.test(globalCss));
check('提示条含关闭按钮样式', globalCss.indexOf('.mt5700-float-notice-x') > 0);
check('提示条含暗色主题变体', globalCss.indexOf('html.at-dark .mt5700-float-notice') > 0);
check('提示条含 reduced-motion 兜底', /prefers-reduced-motion[\s\S]{0,80}mt5700-float-notice/.test(globalCss));

['.mt5700-modal', '.at-modal', '.cbi-modal', '.modal-body'].forEach(function (sel) {
	check('弹窗覆盖 ' + sel, globalCss.indexOf(sel) > 0);
});
check('弹窗段只改颜色（无 width/height/padding/margin 声明）',
	!/\.(mt5700|at|cbi)?-?modal[^{]*\{[^}]*(?<!-)(width|height|padding|margin|border-radius|box-shadow):/i.test(
		globalCss.split('全局弹窗文字可见性')[1] || ''),
	'弹窗段出现盒模型属性');

/* ---------- 4) 不再重复定义 ---------- */
check('at.css 不再定义 .mt5700-float-notice 规则',
	!/\.mt5700-float-notice[\s-]*\{/.test(atCss));
check('mt5700.css 不再定义弹窗墨色变量',
	mtCss.indexOf('--mt5700-modal-ink') < 0);
check('at.css 留了迁移指引注释', atCss.indexOf('global.css') > 0);

/* ---------- 5) ui.js 侧 ---------- */
check('ui.js 提示条仍使用全局类名', uiJs.indexOf('mt5700-float-notice') > 0);
check('ui.js 不再单独注入提示条样式（只注入 at.css）',
	(uiJs.match(/injectCss\(/g) || []).length === 1);
check('service.js 接入统一启动入口（提示条全页一致）',
	/'require mt5700d\/ui'/.test(read(path.join(viewDir, 'service.js')))
	&& /Ui\.startup\(/.test(read(path.join(viewDir, 'service.js'))));

/* ---------- 6) 行尾 ---------- */
[['global.css', globalCss], ['mt5700.css', mtCss], ['at.css', atCss],
 ['mt5700.js', mtJs], ['ui.js', uiJs]].forEach(function (pair) {
	check(pair[0] + ': LF 行尾', pair[1].indexOf('\r\n') < 0);
});

/* ---------- 7) 日志徽章暗色覆盖（夜间可读性回归） ----------
 * 历史问题：logcat 分类徽章有完整 21 条 .at-dark 提亮，但级别/方向/来源徽章
 * 漏写，暗底上 10~11px 字对比度不足 3:1，夜间看不清。这里逐个选择器断言
 * 亮色定义与 .at-dark 定义成对出现，防止再次只加半套。 */
[
	'.mt5700-logrow-info .mt5700-loglv',
	'.mt5700-logrow-warn .mt5700-loglv',
	'.mt5700-logrow-err  .mt5700-loglv',
	'.mt5700-logrow-dbg  .mt5700-loglv',
	'.mt5700-logdir-tx', '.mt5700-logdir-rx', '.mt5700-logdir-req',
	'.mt5700-logsrc', '.mt5700-logscroll-btn'
].forEach(function (sel) {
	const norm = function (s) { return s.replace(/\s+/g, ' '); };
	const hasDark = mtCss.split('\n').some(function (ln) {
		return norm(ln).indexOf('.at-dark ' + norm(sel)) >= 0 && ln.indexOf('{') >= 0;
	});
	check('暗色覆盖 ' + norm(sel), hasDark, '缺 .at-dark 规则');
});
check('暗色 --mt5700-text-muted 已提亮到 #8fa3b8',
	/at-dark[\s\S]{0,900}--mt5700-text-muted:\s*#8fa3b8/i.test(mtCss));
/* 视图注入的局部样式同样要有暗色分支（这些出过问题） */
[['modem_settings.js', '.mt-sys-srv-note'], ['modem_settings.js', '.mt5700-btn-warn'],
 ['modem_settings.js', '.mt5700-radio-card-badge'], ['dial.js', '.mt-pdp-cid']].forEach(function (pair) {
	const src = read(path.join(viewDir, pair[0]));
	/* 选择器可能带中间层级（如 html.at-dark .mt-sys-acq-cards .mt5700-radio-card-badge），
	 * 只要求 at-dark 规则里出现目标类名即可 */
	const darkRules = src.split('\n').filter(function (ln) { return ln.indexOf('at-dark ') >= 0; }).join('\n');
	check(pair[0] + ' 暗色分支 ' + pair[1],
		darkRules.indexOf(pair[1]) >= 0, '缺 html.at-dark 覆盖');
});

/* ---------- 汇总 ---------- */
const failed = results.filter(function (r) { return !r.ok; });
console.log('\n' + (failed.length ? 'FAILED ' + failed.length : 'ALL ' + results.length + ' PASSED'));
process.exit(failed.length ? 1 : 0);
