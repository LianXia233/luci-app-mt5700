'use strict';
/**
 * PC / 移动端 LuCI UI 审查收口回归测试（零依赖）
 *
 * 保护 2026-12-29 实机巡检发现并修复的几类问题：
 *   1) 12 个非 CBI Map 视图必须显式关闭 LuCI 默认页脚三件套，防止悬浮底栏遮挡卡片或误触全局 UCI apply；
 *   2) 移动端页签气泡为两列网格、齿轮入口在弹窗遮罩下层且不留在底部 Dock 位置；
 *   3) 短信弹窗遮罩层级不低于普通弹窗；开关关闭态轨道有可见底色与内描边；
 *   4) placeNotice 同时参考页签条下沿，窄屏不再压移动页签触发器；global.css 覆盖 notice 动画位移；
 *   5) 配置抽屉移动端按钮/标题预留空间，配置分组标题与嵌套卡片分层；
 *   6) CSS 版本戳递增，CSS 花括号配平、LF 行尾。
 */

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const libDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'mt5700d');
const viewDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'view', 'mt5700d');
const read = (p) => fs.readFileSync(p, 'utf8');

const mtCss = read(path.join(libDir, 'mt5700.css'));
const globalCss = read(path.join(libDir, 'global.css'));
const mtJs = read(path.join(libDir, 'mt5700.js'));
const uiJs = read(path.join(libDir, 'ui.js'));
const commonJs = read(path.join(libDir, 'config-common.js'));
const drawerJs = read(path.join(libDir, 'config-drawer.js'));

let failed = false;
function check(name, ok, detail) {
	console.log((ok ? '  ok   ' : '  FAIL ') + name + (ok || !detail ? '' : '  ← ' + detail));
	if (!ok) failed = true;
}

/* ---------- 1) 非 CBI 视图不渲染默认 CBI 页脚 ---------- */
const views = fs.readdirSync(viewDir).filter((f) => f.endsWith('.js')).sort();
check('菜单/视图数量保持 12', views.length === 12, '实际 ' + views.length);
views.forEach((f) => {
	const src = read(path.join(viewDir, f));
	const idx = src.indexOf('return L.view.extend({');
	const head = idx >= 0 ? src.slice(idx, idx + 520) : '';
	check(f + ' 显式关闭 handleSave / handleSaveApply / handleReset',
		/handleSave:\s*null/.test(head)
			&& /handleSaveApply:\s*null/.test(head)
			&& /handleReset:\s*null/.test(head));
	check(f + ' 不使用 CBI Map（不应出现原生表单保存语义）', !/form\.Map|new\s+L\.form\.Map/.test(src));
});

/* ---------- 2) 移动导航与悬浮入口 ---------- */
check('移动页签面板为两列 grid 且项可收缩不横向溢出',
	/body\.at-tabmenu-mobile \.at-tabmenu-panel\s*\{[^}]*display:\s*grid\s*!important;[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/.test(mtCss)
	&& /body\.at-tabmenu-mobile \.at-tabmenu-panel-item\s*\{[^}]*min-width:\s*0/.test(mtCss));
check('移动页签面板 [hidden] 优先级保留（两列 display:grid 不会破坏收起）',
	/body\.at-tabmenu-mobile \.at-tabmenu-panel\[hidden\]\s*\{\s*display:\s*none\s*!important;/.test(mtCss));
check('模式入口 z-index 降到弹窗遮罩下且在移动端顶部页签行对齐',
	/#mt-uimode-settings\s*\{\s*z-index:\s*45;/.test(mtCss)
	&& /#mt-uimode-settings\s*,[\s\S]{0,200}top:\s*64px\s*!important;[\s\S]{0,120}bottom:\s*auto\s*!important;/.test(mtCss));
check('SMS 弹窗遮罩抬到 9400（高于主题下拉与模式入口）',
	/body \.at-modal-mask\.mt5700-sms-prompt,\s*body \.mt5700-sms-modal-mask\s*\{\s*z-index:\s*9400\s*!important;/.test(mtCss));

/* ---------- 3) 可读性与开关关闭态 ---------- */
check('普通模式卡片底色不透明度提升到 0.82 且极简模式不受影响',
	/html:not\(\[data-ui-mode="minimal"\]\)\s*\{[^}]*--mt5700-card-bg:\s*rgba\(255,\s*255,\s*255,\s*0\.82\)\s*!important;/.test(mtCss));
check('立绘保留但透明度受控（PC 0.58 / 手机 0.42）',
	/html:not\(\[data-ui-mode="minimal"\]\) #mt5700-global-bg \.mt-bg-pc\s*\{\s*opacity:\s*0\.58\s*!important;/.test(mtCss)
	&& /#mt5700-global-bg \.mt-bg-mobile\s*\{\s*opacity:\s*0\.42\s*!important;/.test(mtCss));
check('开关关闭态轨道有独立底色与内描边',
	/\.mt5700-switch input\[type="checkbox"\]:not\(:checked\)\s*\{[^}]*background:[^}]*!important;[^}]*box-shadow:\s*inset/.test(mtCss));
check('移动端表单输入 16px 防聚焦缩放且覆盖抽屉输入',
	/font-size:\s*16px\s*!important;/.test(mtCss) && /body \.mt5700-drawer-body input\[type="number"\]/.test(mtCss));

/* ---------- 4) 提示条 ---------- */
check('placeNotice 同时测量页签条下沿并处理极矮视口',
	/ui\.js/.test('ui.js') && uiJs.indexOf("'#tabmenu, nav#vt-tabs, .vt-tabs, ul.tabs, ul.cbi-tabmenu, .at-tabmenu-float'") > 0
	&& /Math\.max\(top,\s*candidates\[k\]\s*\+\s*10\)/.test(uiJs)
	&& /top\s*>\s*vh\s*-\s*120/.test(uiJs));
check('提示条由 fixed 堆栈承载且动画不带横向 -50% 位移，窄屏左右 12px 贴边',
	/#mt5700-notice-stack\s*\{[^}]*position:\s*fixed;[^}]*display:\s*flex;/.test(globalCss)
	&& /@keyframes mt5700-notice-drop\s*\{\s*from\s*\{[^}]*translateY\(-8px\)/.test(globalCss)
	&& /@media \(max-width:\s*768px\)\s*\{[\s\S]*?#mt5700-notice-stack\s*\{\s*left:\s*12px\s*!important;\s*right:\s*12px\s*!important;/.test(globalCss));
check('提示条宽度受视口约束（min(480px, 100vw - 40px)）',
	globalCss.indexOf('width: min(480px, calc(100vw - 40px));') > 0);

/* ---------- 5) 配置抽屉与版本/行尾 ---------- */
check('配置抽屉移动端取消按钮有边界底色、按钮最小高 46px、标题预留 46px',
	/\.mt5700-drawer-foot \.mt5700-btn\{flex:1 1 0;min-height:46px/.test(drawerJs)
	&& /\.mt5700-drawer-foot \.mt5700-btn-ghost\{background:/.test(drawerJs)
	&& /\.mt5700-drawer-head h3\{margin:0;font-size:17px;font-weight:700;padding-right:46px/.test(drawerJs));
check('配置分组标题有强调边、嵌套 cfg-box 有独立层次',
	/\.mt5700-cfg-title\{[^}]*border-left:3px solid/.test(commonJs)
	&& /\.mt5700-cfg-box \.mt5700-cfg-box\{/.test(commonJs)
	&& /html\.at-dark \.mt5700-cfg-title/.test(commonJs));
check('MT5700_CSS_VERSION 已递增到 2.46.23', /var MT5700_CSS_VERSION = '2\.46\.23';/.test(mtJs));
check('极简手机顶栏一体收口：外层白底圆角条 + 透明触发器 + 同中心线滑杆按钮',
	mtCss.indexOf('html[data-ui-mode="minimal"] body.at-tabmenu-mobile nav#vt-tabs.vt-tabs') > 0
	&& /body\.at-tabmenu-mobile #mt-uimode-settings \.mt-uimode-fab\[aria-expanded="true"\][\s\S]{0,260}rgba\(124, 58, 237, 0\.12\)/.test(mtCss));
check('GLOBAL_CSS_VERSION 已递增到 1.1.3', /var GLOBAL_CSS_VERSION = '1\.1\.3';/.test(mtJs));

const uimodeSrc = fs.readFileSync(path.join(libDir, 'uimode.js'), 'utf8')
	.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
check('界面模式持久化用 file read/write 直写文件并回读校验（不经 uci commit 防后端重启）',
	uimodeSrc.indexOf("object: 'file'") > 0 && uimodeSrc.indexOf("method: 'write'") > 0
	&& uimodeSrc.indexOf("method: 'commit'") < 0
	&& uimodeSrc.indexOf('L.uci.save') < 0 && uimodeSrc.indexOf('L.uci.apply') < 0);
check('FAB 固定滑杆线性图标且带展开态高对比配色（修复白底白图标）',
	uimodeSrc.indexOf('fabSlidersSvg') > 0 && uimodeSrc.indexOf('mt-uimode-fab-icon') > 0
	&& /html\[data-ui-mode="minimal"\] body #mt-uimode-settings \.mt-uimode-fab\[aria-expanded="true"\][\s\S]{0,200}color: #4c1d95 !important/.test(mtCss));
check('设置面板双卡片选项含标题与副标题',
	uimodeSrc.indexOf('mt-uimode-btn-title') > 0 && uimodeSrc.indexOf('mt-uimode-btn-sub') > 0
	&& /#mt-uimode-panel \.mt-uimode-switch \{[\s\S]{0,120}grid-template-columns: repeat\(2/.test(mtCss));
check('极简模式覆盖 Vantage 桌面激活页签 aria-current 样式',
	/html\[data-ui-mode="minimal"\] body nav#vt-tabs \.vt-pagetabs > a\.vt-tab\[aria-current\][\s\S]{0,220}color: #5b21b6 !important/.test(mtCss));

/* ---------- 6) 网络设置页排版收口（v2.46.18） ---------- */
const netJs = read(path.join(viewDir, 'network_settings.js'));
check('邻区扫描操作按钮收进卡片头部（card extra）',
	/Mt5700\.card\('邻区扫描'[\s\S]{0,80},\s*neighActions\)/.test(netJs));
check('页面底部不再有整行操作条（autoRow 已移除）',
	netJs.indexOf('autoRow') < 0 && netJs.indexOf("Mt5700.panelActions(scanBtn)") < 0);
check('锁频类型 + 移动性限制双列容器（PC 并排 / 窄屏单列）',
	/mt5700-lock-inline/.test(netJs) && /\.mt5700-lock-inline\s*\{[\s\S]*?grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/.test(mtCss));
check('移动端锁频行两列网格且删除键独占整行',
	/@media \(max-width:\s*768px\)[\s\S]*?\.mt5700-lock-item\s*\{[\s\S]*?grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)[\s\S]*?\.mt5700-lock-item > \.mt5700-btn\s*\{[\s\S]*?grid-column:\s*1 \/ -1/.test(mtCss));
check('移动端下拉 44px 触控高度',
	/select\.mt5700-select\s*\{\s*height:\s*44px !important;\s*min-height:\s*44px !important;/.test(mtCss));
check('移动页签浮层条目 44px 触控高度',
	/body\.at-tabmenu-mobile \.at-tabmenu-panel-item\s*\{\s*min-height:\s*44px;/.test(mtCss));
check('卡片头部内层操作容器 flex 化（Codex P2 修复）',
	/\.mt5700-card-extra-actions\s*\{[\s\S]*?display:\s*flex/.test(mtCss)
	&& /@media \(max-width:\s*768px\)[\s\S]*?\.mt5700-card-extra-actions \.mt5700-btn\s*\{\s*flex:\s*1 1 auto;\s*min-height:\s*44px;/.test(mtCss));
check('5G 选项改键值行排版（optRow，无原始值行）',
	/Mt5700\.optRow/.test(netJs) && /mt5700-opt-row/.test(mtJs) && /\.mt5700-opt-row\s*\{[\s\S]*?justify-content:\s*space-between/.test(mtCss)
	&& netJs.indexOf("rawValue('AT^C5GOPTION'") < 0);

[['mt5700.css', mtCss], ['global.css', globalCss], ['mt5700.js', mtJs], ['ui.js', uiJs],
 ['config-common.js', commonJs], ['config-drawer.js', drawerJs]].forEach(([name, text]) => {
	const open = (text.match(/\{/g) || []).length;
	const close = (text.match(/\}/g) || []).length;
	check(name + ' 花括号配平且 LF 行尾', open === close && text.indexOf('\r\n') < 0,
		'open=' + open + ' close=' + close);
});

console.log('');
if (failed) {
	console.error('FAILED');
	process.exit(1);
}
console.log('ALL PASSED');
