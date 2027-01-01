// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require baseclass';
'require mt5700d/compat';
'require mt5700d/theme';
'require mt5700d/tabmenu';
'require mt5700d/icons';
'require mt5700d/uimode';
/* global L, AtTheme */
/**
 * MT5700 LuCI 前端公共组件库：页面骨架、卡片/面板、表单控件、
 * 信号仪表与网络能力总评（木桶原理取最差项），以及实时速率折线图。
 */

// 注入新样式
// 2.46.11 → 2.46.12：常用命令改为 9 条 3×3 独占整行，卡片内边距与图标略放大。
// 2.46.12 → 2.46.13：短信中心 UI/移动端排版修订（隐藏主题操作条、满屏铺开、顶栏防挤压、空态与暗色时间戳）。
// 2.46.13 → 2.46.14：LuCI 实机审查收口（非 CBI 页移除默认底栏、移动两列页签面板、模式入口与提示条避让、卡片/立绘可读性、开关关闭态）。
// 2.46.14 → 2.46.15：极简模式观感与切换面板精修（FAB 高对比滑杆图标、双卡片模式选项、极简卡片层级与桌面激活页签覆盖）。
// uhttpd 对静态资源恒给 Last-Modified: 1970，样式表失效只能靠这个版本戳，
// 不递增的话老用户升级后仍是「代码已改、界面未变」。
var MT5700_CSS_VERSION = '2.46.23';
// 全局视觉修订层：弹窗文字可见性 + 后端未就绪提示条。
// 这两项是**插件级组件**，不属于某个页面；本模块被 12 个视图全部 require，
// 因此在这里注入即可一次覆盖所有页面（含只依赖 mt5700 的服务配置页）。
// 独立版本号：以后只调这两块样式时不必连带刷新体积更大的 mt5700.css。
var GLOBAL_CSS_VERSION = '1.1.3';
// 极简模式（Material Design 3）视觉层：只在 data-ui-mode="minimal" 时命中，
// 全部规则带 html[data-ui-mode="minimal"] 前缀，普通模式零影响。
var MT5700_MD3_CSS_VERSION = '1.5.2';
// 先落主题明暗结论（html.at-dark / at-light），再注入样式，避免首屏明暗闪烁
if (window.AtTheme) window.AtTheme.apply();
if (window.AtTheme) window.AtTheme.injectCss('/luci-static/resources/mt5700d/mt5700.css?v=' + MT5700_CSS_VERSION);
// 放在 mt5700.css 之后加载，作为最终修订层（同特异性时后者胜出）
if (window.AtTheme) window.AtTheme.injectCss('/luci-static/resources/mt5700d/global.css?v=' + GLOBAL_CSS_VERSION);
// 双 UI 视觉层最后注入：需要压过 mt5700.css 里带 !important 的弹窗/输入框覆盖。
// uimode.js 已在 require 阶段同步写好 <html data-ui-mode>，此处不会闪普通模式。
if (window.AtTheme) window.AtTheme.injectCss('/luci-static/resources/mt5700d/md3.css?v=' + MT5700_MD3_CSS_VERSION);

/*
 * 插件全局背景：三角网格铺底（网格明暗由 CSS html.at-dark 切换），两个角色每次
 * 刷新随机显示其一、随机落位。PC 与手机各用一套角色图，显示哪张由 CSS 断点决定
 * （不依赖 UA）；角色立绘分 light / dark 两套变体，随主题明暗选择
 * （mt5700d/theme.js 判定），运行时切换主题自动换图。
 * 网格层 fixed + pointer-events:none，应用内容经 .mt5700-app{z-index:1} 抬到其上。
 */
(function () {
	var base = '/luci-static/resources/mt5700d/bg/';
	var themeBound = false;      // AtTheme.onChange 只注册一次，避免反复挂载导致监听器堆积
	var viewportBound = false;   // 断点监听同样只注册一次
	var wallpaperOn = true;
	var wallpaperResolved = false;

	function variant() {
		return (window.AtTheme && typeof window.AtTheme.dark === 'function' && window.AtTheme.dark()) ? 'dark' : 'light';
	}

	/* 当前断点下**真正会被 CSS 显示**的角色图：mt5700.css 里 <=768px 只显示
	 * .mt-bg-mobile、>=769px 只显示 .mt-bg-pc。看不到的那张不设 src 就不发起
	 * 下载（桌面端省 93 KB、手机端省 107 KB），跨断点时再按需补图，
	 * 视觉与原来完全一致（隐藏的那张本来就是 display:none）。
	 * 无 matchMedia 的老引擎返回 null → 退回旧行为（两张都加载）。 */
	function visibleKind() {
		try {
			if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
				return window.matchMedia('(max-width: 768px)').matches ? 'mobile' : 'pc';
			}
		} catch (e) { /* 老引擎匹配不到就退回两张都加载 */ }
		return null;
	}

	/* 主题明暗或断点变化后重算角色图地址；隐藏的那张保持原 src（已下载的不重下） */
	function applyChars() {
		var layer = document.getElementById('mt5700-global-bg');
		if (!layer) return;
		var v = variant();
		var want = visibleKind();
		var imgs = layer.querySelectorAll('.mt-bg-char');
		for (var i = 0; i < imgs.length; i++) {
			var kind = imgs[i].getAttribute('data-kind');
			if (!kind) continue;
			if (want && kind !== want) continue;
			imgs[i].src = base + 'character-' + kind + '-' + v + '.webp';
		}
	}

	/* 跨过 768px 断点时补上另一张（首次可见才下载） */
	function bindViewport() {
		if (viewportBound || typeof window === 'undefined'
			|| typeof window.matchMedia !== 'function') return;
		viewportBound = true;
		try {
			var mq = window.matchMedia('(max-width: 768px)');
			if (mq.addEventListener) mq.addEventListener('change', applyChars);
			else if (mq.addListener) mq.addListener(applyChars); /* Safari<14 */
		} catch (e) { /* ignore */ }
	}

	/* 主题运行时切换（Aurora 顶部按钮等）→ 换对应明暗变体立绘。
	 * 回调按 id 现查 layer：极简模式卸载后自动空转，不会持有已移除节点的引用。 */
	function bindTheme() {
		if (themeBound || !window.AtTheme || typeof window.AtTheme.onChange !== 'function') return;
		themeBound = true;
		window.AtTheme.onChange(applyChars);
	}

	function mountGlobalBg() {
		if (document.getElementById('mt5700-global-bg')) return;
		bindTheme();
		bindViewport();
		var layer = document.createElement('div');
		layer.id = 'mt5700-global-bg';

		var mk = function (cls, kind) {
			var img = document.createElement('img');
			img.className = 'mt-bg-char ' + cls;
			img.alt = '';
			img.setAttribute('data-kind', kind);
			/* 不在这里写 src：先挂节点，再由 applyChars 只为当前断点那张下发地址 */
			layer.appendChild(img);
			return img;
		};
		mk('mt-bg-pc', 'pc');
		mk('mt-bg-mobile', 'mobile');

		/* 随机落位：一律右侧，仅垂直偏移 / 旋转 / 透明度随机，水平只做少量抖动。
		 * 层级由 CSS 保证：#mt5700-global-bg(z:0) 恒在 #maincontent(z:1) 之下，
		 * 角色只出现在文字与数据的下层，绝不遮挡正文。 */
		var rand = function (a, b) { return a + Math.random() * (b - a); };
		var chars = layer.querySelectorAll('.mt-bg-char');
		for (var i = 0; i < chars.length; i++) {
			var el = chars[i];
			el.style.right = rand(0, 3).toFixed(1) + 'vw';
			el.style.bottom = rand(-2, 2).toFixed(1) + 'vh';
			el.style.transform = 'rotate(' + rand(-5, 5).toFixed(1) + 'deg)';
			el.style.opacity = rand(0.82, 0.96).toFixed(2);
		}

		(document.body || document.documentElement).appendChild(layer);
		/* 节点已入 DOM，按当前断点只为可见的那张角色图下发 src */
		applyChars();
	}

	/* 极简模式判定：背景层与看板娘都靠它决定是否真正卸载 */
	function isMinimal() {
		try {
			return !!(window.AtUimode && typeof window.AtUimode.current === 'function'
				&& window.AtUimode.current() === 'minimal');
		} catch (e) { return false; }
	}

	/* 极简模式是**真卸载**：移除整个 layer 节点，webP 不再发起请求、不再占内存；
	 * 不是 display:none 假隐藏。切回普通模式时按需重建，主题回调无需重复注册。 */
	function syncGlobalBg() {
		if (!wallpaperResolved) return;
		var layer = document.getElementById('mt5700-global-bg');
		if (isMinimal() || !wallpaperOn) {
			if (layer && layer.parentNode) layer.parentNode.removeChild(layer);
			return;
		}
		mountGlobalBg();
	}

	function startGlobalBg() {
		/* 壁纸总开关：UCI mt5700d.config.wallpaper_enabled（服务配置页「界面」卡片），
		 * 缺省视为开启；uci 读取失败（异常/超时）也按开启兜底，避免配置问题弄丢背景。 */
		var boot = function (on) {
			wallpaperOn = (on !== false);
			wallpaperResolved = true;
			syncGlobalBg();
		};
		/* 模式切换监听只注册一次（AtUimode.onChange 内部去重）；注册时的立即回调
		 * 因 wallpaperResolved=false 自动跳过，等 UCI 结论到了再由 boot() 对齐。 */
		if (window.AtUimode && typeof window.AtUimode.onChange === 'function') {
			window.AtUimode.onChange(function () { syncGlobalBg(); });
		}
		try {
			if (window.L && L.uci && L.resolveDefault) {
				L.resolveDefault(L.uci.load('mt5700d')).then(function () {
					boot((L.uci.get('mt5700d', 'config', 'wallpaper_enabled') || '1') !== '0');
				}).catch(function () { boot(true); });
			} else {
				boot(true);
			}
		} catch (e) {
			boot(true);
		}
	}

	if (document.readyState === 'loading') {
		document.addEventListener('DOMContentLoaded', startGlobalBg);
	} else {
		startGlobalBg();
	}
})();

var Mt5700 = (function () {
	var api = {};

	/*
	 * UI 文案统一翻译入口。
	 *
	 * LuCI 在浏览器里提供全局 `_()`；页面正文仍以中文为源串，po/ 目前只维护
	 * zh_Hans（identity）。这里把共享组件（页面标题、卡片、按钮、表单标签、
	 * 提示/空态/下拉选项）的文案统一过一遍 `_()`，后续新增语言只需补 po，
	 * 不必再逐个改 12 个视图。Node 单测/离线环境没有 `_` 时原样返回。
	 *
	 * 不翻译业务数据：短信正文、AT 原文、号码、后端错误串都不经过这里。
	 *
	 * 命名注意：不要缩成 `tr`。api.table 里有局部 `var tr = E('tr')`，
	 * `var` 是函数作用域，会把同名的翻译函数整个遮蔽掉，调用时表现为
	 * “tr is not a function”。这里固定用 trText，避免再被表格行变量撞名。
	 */
	function trText(s) {
		if (typeof s !== 'string' || s === '') return s;
		if (typeof _ === 'function') {
			try { return _(s); } catch (e) { return s; }
		}
		return s;
	}
	api.tr = trText;

	/* ================= 双 UI 模式：视觉层钩子（业务逻辑零改动） =================
	 * 全部判断只依赖全局 AtUimode 单例；未加载 / 异常一律按普通模式兜底，
	 * 保证普通模式在任何情况下都走原有代码路径。
	 */
	function isMinimal() {
		try {
			return !!(typeof window !== 'undefined' && window.AtUimode
				&& typeof window.AtUimode.current === 'function'
				&& window.AtUimode.current() === 'minimal');
		} catch (e) { return false; }
	}

	/* 弹窗 / 浮层创建后打上当前模式标记：所有弹窗自动读取当前模式 */
	function decorate(el) {
		try {
			if (typeof window !== 'undefined' && window.AtUimode
				&& typeof window.AtUimode.decorate === 'function') {
				window.AtUimode.decorate(el);
			}
		} catch (e) { /* ignore */ }
		return el;
	}

	/* 看板娘由统一的模式钩子管理：极简模式下**不创建 img 节点**（不请求
	 * mascot.png），切回普通模式再插入。只注册一次监听，切页不会累积闭包。
	 *
	 * root：可选的作用域。`api.page()` 里页面节点尚未挂到 document，
	 * 必须把 node 传进来才能在挂载前找到它自己的 `.mt5700-hero-art`；
	 * 否则 `document.querySelectorAll` 什么也找不到，看板娘永远不会插入。 */
	function syncMascots(root) {
		var scope = root || document;
		if (typeof document === 'undefined' || !scope.querySelectorAll
			|| typeof api.mascot !== 'function') return;
		var minimal = isMinimal();
		var arts = scope.querySelectorAll('.mt5700-hero-art');
		for (var i = 0; i < arts.length; i++) {
			var art = arts[i];
			var existing = art.querySelector('.mt-mascot-speech-wrap');
			if (minimal) {
				if (existing && existing.parentNode) existing.parentNode.removeChild(existing);
			} else if (!existing) {
				art.insertBefore(api.mascot().el, art.firstChild);
			}
		}
	}

	/* ---- hero 栏（页面标题卡）：极简模式真卸载 ----
	 * hero 是装饰性标题卡（徽标 + 大标题 + 副标题 + 插画），页面身份已由 LuCI
	 * 面包屑与菜单标题表达，极简模式下重复一遍只是占竖向空间。
	 * 因此这里**不创建节点**（不是 CSS 隐藏）：正文直接从页面顶部开始。
	 * 切回普通模式时按同一组参数原地重建、插回正文之前，普通模式 DOM 结构不变。
	 */
	function buildHero(args) {
		var a = args || {};
		var hero = E('div', { 'class': 'mt5700-hero-card' });
		var content = E('div', { 'class': 'mt5700-hero-content' });

		content.appendChild(E('div', { 'class': 'mt5700-hero-badge' }, [
			E('span', { 'class': 'mt5700-hero-badge-dot' }),
			E('span', {}, a.badge || 'MT5700 5G 模组')
		]));
		content.appendChild(E('h2', { 'class': 'mt5700-hero-title' }, a.title || ''));
		if (a.subtitle) {
			content.appendChild(E('p', { 'class': 'mt5700-hero-desc' }, a.subtitle));
		}
		hero.appendChild(content);
		hero.appendChild(E('div', { 'class': 'mt5700-hero-art' }));
		if (a.extraClass) hero.classList.add(a.extraClass);
		return hero;
	}

	function syncHero(page) {
		if (!page) return;
		if (isMinimal()) {
			if (page._hero && page._hero.parentNode === page) page.removeChild(page._hero);
			page._hero = null;
			return;
		}
		if (page._hero && page._hero.parentNode === page) return;
		var hero = buildHero(page._heroArgs);
		page._hero = hero;
		page.insertBefore(hero, page._body || null);
	}

	var modeBound = false;
	function bindMode() {
		if (modeBound) return;
		modeBound = true;
		try {
			if (typeof window !== 'undefined' && window.AtUimode
				&& typeof window.AtUimode.onChange === 'function') {
				window.AtUimode.onChange(function () {
					if (typeof document === 'undefined' || !document.querySelectorAll) return;
					var pages = document.querySelectorAll('.mt5700-page');
					for (var i = 0; i < pages.length; i++) syncHero(pages[i]);
					syncMascots();
				});
			}
		} catch (e) { /* ignore */ }
	}

	/* ================= 工具函数 ================= */

	// 创建 DOM 元素
	function E(tag, attrs, text) {
		var el = document.createElement(tag);
		if (attrs) {
			for (var k in attrs) {
				if (k === 'class' || k === 'className') {
					el.className = attrs[k];
				} else if (k === 'style') {
					el.style.cssText = attrs[k];
				} else if (k.startsWith('on')) {
					el.addEventListener(k.substring(2).toLowerCase(), attrs[k]);
				} else {
					el.setAttribute(k, attrs[k]);
				}
			}
		}
		// 文本内容：字符串走 textContent，DOM 节点/数组直接挂载
		if (text != null) {
			if (Array.isArray(text)) {
				for (var j = 0; j < text.length; j++) {
					if (text[j] != null) {
						if (typeof text[j] === 'object' && text[j].nodeType) {
							el.appendChild(text[j]);
						} else {
							el.appendChild(document.createTextNode(String(text[j])));
						}
					}
				}
			} else if (typeof text === 'object' && text.nodeType) {
				el.appendChild(text);
			} else {
				el.textContent = String(text);
			}
		}
		return el;
	}

	// SVG 创建
	function svgEl(tag, attrs) {
		var el = document.createElementNS('http://www.w3.org/2000/svg', tag);
		if (attrs) {
			for (var k in attrs) {
				el.setAttribute(k, attrs[k]);
			}
		}
		return el;
	}

	/* ---- 极简模式：轻量版数据可视化（同一数据语义，去掉装饰节点） ----
	 * 普通模式的 constellationSvg / mimoSvg 逐字保留，只在极简模式走这里。
	 * 不创建 defs 渐变 / 参考同心环 / 逐点光晕圆 / SMIL animateMotion /
	 * 脉冲动画 class；256QAM 场景 DOM 节点从 ~520 降到 ~260，且无持续动画。
	 * 颜色统一走 MD3 tokens（style 内的 CSS 变量），无硬编码装饰色。
	 */
	function minimalConstellationSvg(modType) {
		var W = 320, H = 190, CX = 160, CY = 100;
		var svg = svgEl('svg', {
			'class': 'mt-constellation-svg',
			viewBox: '0 0 ' + W + ' ' + H,
			fill: 'none',
			xmlns: 'http://www.w3.org/2000/svg'
		});
		var mod = String(modType || '').toUpperCase();
		var levels = [-48, -16, 16, 48], r = '2.4';
		if (mod.indexOf('QPSK') >= 0) { levels = [-36, 36]; r = '3.4'; }
		else if (mod.indexOf('256QAM') >= 0) {
			levels = [];
			for (var k = 0; k < 16; k++) levels.push(-60 + k * 8);
			r = '1.3';
		} else if (mod.indexOf('64QAM') >= 0) { levels = [-60, -36, -12, 12, 36, 60]; r = '2'; }

		svg.appendChild(svgEl('rect', {
			x: '2', y: '2', width: String(W - 4), height: String(H - 4), rx: '12',
			style: 'fill: var(--md-sys-color-surface-container-low, #f7f2f7); stroke: var(--md-sys-color-outline-variant, #cac4d0)'
		}));
		levels.forEach(function (lvx) {
			levels.forEach(function (lvy) {
				svg.appendChild(svgEl('circle', {
					cx: CX + lvx, cy: CY + lvy, r: r,
					style: 'fill: var(--md-sys-color-primary, #6750a4)'
				}));
			});
		});
		var label = svgEl('text', {
			x: '16', y: '26', 'font-size': '11', 'font-family': 'sans-serif',
			style: 'fill: var(--md-sys-color-on-surface-variant, #49454f)'
		});
		label.textContent = mod || '16QAM';
		svg.appendChild(label);
		return svg;
	}

	function minimalMimoSvg(rank) {
		var W = 320, H = 190;
		var svg = svgEl('svg', {
			'class': 'mt-mimo-svg',
			viewBox: '0 0 ' + W + ' ' + H,
			fill: 'none',
			xmlns: 'http://www.w3.org/2000/svg'
		});
		var numRank = parseInt(rank, 10) || 4;
		if (numRank < 1) numRank = 1;
		if (numRank > 4) numRank = 4;
		var antY = [56, 88, 120, 152];
		var ink = 'fill: var(--md-sys-color-on-surface-variant, #49454f)';

		svg.appendChild(svgEl('rect', {
			x: '2', y: '2', width: String(W - 4), height: String(H - 4), rx: '12',
			style: 'fill: var(--md-sys-color-surface-container-low, #f7f2f7); stroke: var(--md-sys-color-outline-variant, #cac4d0)'
		}));
		var ht = svgEl('text', { x: '46', y: '30', 'text-anchor': 'middle', 'font-size': '9', 'font-family': 'sans-serif', style: ink });
		ht.textContent = '基站 TX';
		svg.appendChild(ht);
		var hr = svgEl('text', { x: '274', y: '30', 'text-anchor': 'middle', 'font-size': '9', 'font-family': 'sans-serif', style: ink });
		hr.textContent = '模组 RX';
		svg.appendChild(hr);

		for (var i = 0; i < 4; i++) {
			var active = i < numRank;
			var dot = active
				? 'fill: var(--md-sys-color-primary, #6750a4)'
				: 'fill: var(--md-sys-color-outline, #79747e)';
			svg.appendChild(svgEl('circle', { cx: '44', cy: antY[i], r: '4.5', style: dot }));
			svg.appendChild(svgEl('circle', { cx: '276', cy: antY[i], r: '4.5', style: dot }));
			var t1 = svgEl('text', { x: '22', y: antY[i] + 3.5, 'font-size': '8.5', 'font-family': 'monospace', style: ink });
			t1.textContent = 'T' + (i + 1);
			svg.appendChild(t1);
			var t2 = svgEl('text', { x: '289', y: antY[i] + 3.5, 'font-size': '8.5', 'font-family': 'monospace', style: ink });
			t2.textContent = 'R' + (i + 1);
			svg.appendChild(t2);
			if (active) {
				svg.appendChild(svgEl('path', {
					d: 'M 56 ' + antY[i] + ' C 120 ' + (antY[i] - 18) + ', 200 ' + (antY[i] + 18) + ', 264 ' + antY[i],
					style: 'stroke: var(--md-sys-color-primary, #6750a4)',
					'stroke-width': '2.4', 'stroke-linecap': 'round', 'stroke-dasharray': '6 6'
				}));
			}
		}
		var label = svgEl('text', { x: '16', y: '178', 'font-size': '11', 'font-family': 'sans-serif', style: ink });
		label.textContent = 'MIMO ' + numRank + '×' + numRank;
		svg.appendChild(label);
		return svg;
	}

	/*
	 * QAM 星座图 (v2.41 重绘)
	 * 与空间流图共用 320×190 视窗，保证两图同比例、渲染后高度一致、样式对齐。
	 * 状态表达：按模组实际上报的调制方式绘制对应阶数的星座点阵
	 *   QPSK 2×2=4 点 / 16QAM 4×4=16 点 / 64QAM 6×6=36 点 / 256QAM 16×16=256 点，
	 * 点阵越密代表单符号承载比特越多；每种调制一个主题色，角标实时显示当前调制。
	 */
	api.constellationSvg = function (modType) {
		if (isMinimal()) return minimalConstellationSvg(modType);
		var W = 320, H = 190, CX = 160, CY = 100;
		var svg = svgEl('svg', {
			'class': 'mt-constellation-svg',
			viewBox: '0 0 ' + W + ' ' + H,
			fill: 'none',
			xmlns: 'http://www.w3.org/2000/svg'
		});

		var mod = String(modType || '').toUpperCase();

		/* 按调制阶数选点阵、点径与主题色 (点间距随阶数收敛，模拟真实判决域收缩) */
		var spec = { color: '#a78bfa', levels: [-48, -16, 16, 48], r: '2.4', glow: true };   // 16QAM
		if (mod.indexOf('QPSK') >= 0) {
			spec = { color: '#38bdf8', levels: [-36, 36], r: '3.4', glow: true };
		} else if (mod.indexOf('256QAM') >= 0) {
			/* 256QAM 必须画 16×16 = 256 个映射点，角标与图必须一致 */
			var lv256 = [];
			for (var k = 0; k < 16; k++) lv256.push(-60 + k * 8);
			spec = { color: '#34d399', levels: lv256, r: '1.3', glow: false };
		} else if (mod.indexOf('64QAM') >= 0) {
			spec = { color: '#f472b6', levels: [-60, -36, -12, 12, 36, 60], r: '2', glow: true };
		}

		var defs = svgEl('defs');
		defs.innerHTML =
			'<radialGradient id="mtqam-bg" cx="50%" cy="42%" r="82%">' +
			'<stop offset="0%" stop-color="#1d3050"/>' +
			'<stop offset="55%" stop-color="#131c30"/>' +
			'<stop offset="100%" stop-color="#0b1120"/>' +
			'</radialGradient>' +
			'<radialGradient id="mtqam-glow" cx="50%" cy="50%" r="50%">' +
			'<stop offset="0%" stop-color="' + spec.color + '" stop-opacity="0.5"/>' +
			'<stop offset="100%" stop-color="' + spec.color + '" stop-opacity="0"/>' +
			'</radialGradient>' +
			'<linearGradient id="mtqam-badge" x1="0" y1="0" x2="1" y2="1">' +
			'<stop offset="0%" stop-color="#8b5cf6"/><stop offset="100%" stop-color="#38bdf8"/>' +
			'</linearGradient>';
		svg.appendChild(defs);

		// 深空面板底
		svg.appendChild(svgEl('rect', { x: '2', y: '2', width: String(W - 4), height: String(H - 4), rx: '14', fill: 'url(#mtqam-bg)', stroke: 'rgba(167, 139, 250, 0.28)', 'stroke-width': '1' }));

		// 参考同心环 (SNR 越高可用判决域越大)
		[22, 44, 66].forEach(function (r) {
			svg.appendChild(svgEl('circle', { cx: CX, cy: CY, r: r, stroke: 'rgba(148, 163, 184, 0.15)', 'stroke-width': '1', 'stroke-dasharray': '3 5' }));
		});

		// I/Q 坐标轴与箭头
		svg.appendChild(svgEl('line', { x1: '20', y1: CY, x2: W - 18, y2: CY, stroke: 'rgba(255,255,255,0.22)', 'stroke-width': '1' }));
		svg.appendChild(svgEl('line', { x1: CX, y1: '18', x2: CX, y2: H - 14, stroke: 'rgba(255,255,255,0.22)', 'stroke-width': '1' }));
		svg.appendChild(svgEl('path', { d: 'M ' + (W - 25) + ' ' + (CY - 3.5) + ' L ' + (W - 18) + ' ' + CY + ' L ' + (W - 25) + ' ' + (CY + 3.5), stroke: 'rgba(255,255,255,0.4)', 'stroke-width': '1', fill: 'none' }));
		svg.appendChild(svgEl('path', { d: 'M ' + (CX - 3.5) + ' 25 L ' + CX + ' 18 L ' + (CX + 3.5) + ' 25', stroke: 'rgba(255,255,255,0.4)', 'stroke-width': '1', fill: 'none' }));
		var tI = svgEl('text', { x: W - 28, y: CY - 7, fill: '#94a3b8', 'font-size': '9.5', 'font-style': 'italic', 'font-family': 'sans-serif' });
		tI.textContent = 'I';
		svg.appendChild(tI);
		var tQ = svgEl('text', { x: CX + 7, y: '27', fill: '#94a3b8', 'font-size': '9.5', 'font-style': 'italic', 'font-family': 'sans-serif' });
		tQ.textContent = 'Q';
		svg.appendChild(tQ);

		// 星座点: 光晕 + 实点 (256QAM 点太多不再逐点光晕，避免 500+ 节点卡顿)
		var seq = 0;
		spec.levels.forEach(function (lvx) {
			spec.levels.forEach(function (lvy) {
				var px = CX + lvx, py = CY + lvy;
				if (spec.glow) {
					svg.appendChild(svgEl('circle', { cx: px, cy: py, r: '7', fill: 'url(#mtqam-glow)' }));
				}
				var dot = svgEl('circle', { cx: px, cy: py, r: spec.r, fill: spec.color, 'class': 'mt-anim-pulse' });
				if (spec.glow) dot.style.animationDelay = ((seq % 9) * 0.24) + 's';
				seq++;
				svg.appendChild(dot);
			});
		});

		// 左上角调制角标 (渐变胶囊，显示当前真实调制)
		var label = mod || '16QAM';
		var bw = 16 + label.length * 6.8;
		svg.appendChild(svgEl('rect', { x: '12', y: '10', width: bw, height: '20', rx: '10', fill: 'url(#mtqam-badge)', opacity: '0.95' }));
		var badge = svgEl('text', { x: 12 + bw / 2, y: '24', 'text-anchor': 'middle', fill: '#ffffff', 'font-size': '10', 'font-weight': 'bold', 'font-family': 'sans-serif' });
		badge.textContent = label;
		svg.appendChild(badge);

		return svg;
	};

	/*
	 * MIMO 空间流图 (v2.41 重绘)
	 * 与星座图共用 320×190 视窗、同款深空面板，保证样式对齐。
	 * 状态表达：按下行码字数点亮对应数量的空间流 (基站 TX → 模组 RX)，
	 * 流上叠加流动光点表示数据传输；未参与的天线位灰显，真实反映当前 MIMO 阶数。
	 */
	api.mimoSvg = function (rank) {
		if (isMinimal()) return minimalMimoSvg(rank);
		var W = 320, H = 190;
		var svg = svgEl('svg', {
			'class': 'mt-mimo-svg',
			viewBox: '0 0 ' + W + ' ' + H,
			fill: 'none',
			xmlns: 'http://www.w3.org/2000/svg'
		});

		var numRank = parseInt(rank, 10) || 4;
		if (numRank < 1) numRank = 1;
		if (numRank > 4) numRank = 4;
		var streamColors = ['#8b5cf6', '#38bdf8', '#f472b6', '#34d399'];

		var defs = svgEl('defs');
		defs.innerHTML =
			'<radialGradient id="mtmimo-bg" cx="50%" cy="42%" r="82%">' +
			'<stop offset="0%" stop-color="#2a2444"/>' +
			'<stop offset="55%" stop-color="#171326"/>' +
			'<stop offset="100%" stop-color="#0d0a18"/>' +
			'</radialGradient>' +
			'<linearGradient id="mtmimo-badge" x1="0" y1="0" x2="1" y2="1">' +
			'<stop offset="0%" stop-color="#8b5cf6"/><stop offset="100%" stop-color="#f472b6"/>' +
			'</linearGradient>';
		svg.appendChild(defs);

		// 与星座图同款深空面板底
		svg.appendChild(svgEl('rect', { x: '2', y: '2', width: String(W - 4), height: String(H - 4), rx: '14', fill: 'url(#mtmimo-bg)', stroke: 'rgba(167, 139, 250, 0.28)', 'stroke-width': '1' }));

		// 列标题: 基站发射 / 模组接收
		var ht = svgEl('text', { x: '46', y: '30', 'text-anchor': 'middle', fill: '#94a3b8', 'font-size': '9', 'font-family': 'sans-serif', 'letter-spacing': '1' });
		ht.textContent = '基站 TX';
		svg.appendChild(ht);
		var hr = svgEl('text', { x: '274', y: '30', 'text-anchor': 'middle', fill: '#94a3b8', 'font-size': '9', 'font-family': 'sans-serif', 'letter-spacing': '1' });
		hr.textContent = '模组 RX';
		svg.appendChild(hr);

		// 4 个天线位，未激活的灰显 (真实反映参与复用的流数)
		var antY = [56, 88, 120, 152];
		for (var i = 0; i < 4; i++) {
			var active = i < numRank;
			var dotFill = active ? streamColors[i] : 'rgba(148, 163, 184, 0.30)';
			var lineStroke = active ? streamColors[i] : 'rgba(148, 163, 184, 0.30)';
			var txtFill = active ? '#cbd5e1' : '#475569';

			svg.appendChild(svgEl('line', { x1: '38', y1: antY[i], x2: '56', y2: antY[i], stroke: lineStroke, 'stroke-width': '2', 'stroke-linecap': 'round' }));
			var tc = svgEl('circle', { cx: '44', cy: antY[i], r: active ? '4.5' : '3.2', fill: dotFill });
			if (active) tc.setAttribute('class', 'mt-anim-pulse');
			svg.appendChild(tc);
			var tt = svgEl('text', { x: '22', y: antY[i] + 3.5, fill: txtFill, 'font-size': '8.5', 'font-family': 'monospace' });
			tt.textContent = 'T' + (i + 1);
			svg.appendChild(tt);

			svg.appendChild(svgEl('line', { x1: '264', y1: antY[i], x2: '282', y2: antY[i], stroke: lineStroke, 'stroke-width': '2', 'stroke-linecap': 'round' }));
			var rc = svgEl('circle', { cx: '276', cy: antY[i], r: active ? '4.5' : '3.2', fill: dotFill });
			if (active) rc.setAttribute('class', 'mt-anim-pulse');
			svg.appendChild(rc);
			var rt = svgEl('text', { x: '289', y: antY[i] + 3.5, fill: txtFill, 'font-size': '8.5', 'font-family': 'monospace' });
			rt.textContent = 'R' + (i + 1);
			svg.appendChild(rt);
		}

		// 激活的空间流: 曲线 + 流动光点
		for (var s = 0; s < numRank; s++) {
			var y = antY[s];
			var d = 'M 56 ' + y + ' C 120 ' + (y - 18) + ', 200 ' + (y + 18) + ', 264 ' + y;
			var path = svgEl('path', {
				d: d,
				stroke: streamColors[s],
				'stroke-width': '2.4',
				'stroke-linecap': 'round',
				'stroke-dasharray': '7 5',
				opacity: '0.9',
				'class': 'mt-anim-stream'
			});
			path.setAttribute('id', 'mtmimo-path-' + s);
			svg.appendChild(path);

			/* 沿曲线流动的数据光点 (SMIL animateMotion) */
			var fly = svgEl('circle', { r: '2.8', fill: '#ffffff', opacity: '0.95' });
			var motion = svgEl('animateMotion', { dur: (2.1 + s * 0.4) + 's', repeatCount: 'indefinite' });
			motion.appendChild(svgEl('mpath', { href: '#mtmimo-path-' + s }));
			fly.appendChild(motion);
			svg.appendChild(fly);
		}

		// 左上角 Rank 角标 (与星座图角标同款式)
		var label = 'MIMO ' + numRank + '×' + numRank;
		var bw = 16 + label.length * 6.4;
		svg.appendChild(svgEl('rect', { x: '12', y: '10', width: bw, height: '20', rx: '10', fill: 'url(#mtmimo-badge)', opacity: '0.95' }));
		var badge = svgEl('text', { x: 12 + bw / 2, y: '24', 'text-anchor': 'middle', fill: '#ffffff', 'font-size': '10', 'font-weight': 'bold', 'font-family': 'sans-serif' });
		badge.textContent = label;
		svg.appendChild(badge);

		return svg;
	};

	/*
	 * 看板娘：保留头像本体（图片 + 悬浮动效），对话气泡功能已移除。
	 * 之前的气泡会挤占英雄栏标题并在窄屏下遮挡内容，按需求不再提供。
	 */
	api.mascot = function () {
		var wrap = E('div', { 'class': 'mt-mascot-speech-wrap' });

		/* 极简模式：返回空容器，连 img 节点都不创建 —— 不发起 mascot.png 请求。
		 * 普通模式下面这段原样保留，视觉零变化。 */
		if (isMinimal()) return { el: wrap };

		// 二次元蓝发猫耳看板娘头像图片，外圈带光环与悬浮动效
		var avatar = E('div', { 'class': 'mt-mascot-avatar' });
		var img = E('img', {
			'class': 'mt-mascot-img',
			'src': '/luci-static/resources/mt5700d/mascot.png?v=' + MT5700_CSS_VERSION,
			'alt': '可可的看板娘'
		});
		avatar.appendChild(img);
		wrap.appendChild(avatar);

		return { el: wrap };
	};

	/* ================= 四格动态信号图标 (cellular signal) =================
	 *
	 * 移植自 cellular-signal-preview.html：状态由 data-state 属性驱动，
	 * 颜色与动画全部交给 mt5700.css 的 .cellular[data-state=...] 规则。
	 *
	 * 状态语义（与 CSS 一一对应，页面必须按真实数据选择，不得凭空指定）：
	 *   none          无信号（0 格 + 斜杠）
	 *   weak/medium/strong/full   1 / 2 / 3 / 4 格
	 *   searching     正在搜索网络（信号格依次扫描）
	 *   connecting    正在连接网络（右上角圆点闪烁）
	 *   disconnected  网络已断开（0 格 + 斜杠）
	 *   error         连接错误（感叹号角标）
	 *   airplane      飞行模式 / 射频关闭（0 格弱化 + 飞机角标）
	 *   no-modem      未检测到模组（0 格 + 斜杠）
	 */
	var CELLULAR_LEVELS = {
		none: 0, weak: 1, medium: 2, strong: 3, full: 4,
		searching: 0, connecting: 0, disconnected: 0, error: 0,
		airplane: 0, 'no-modem': 0
	};

	var CELLULAR_LABELS = {
		none: '无信号', weak: '弱信号', medium: '中等信号', strong: '强信号', full: '信号满格',
		searching: '正在搜索网络', connecting: '正在连接网络',
		disconnected: '网络已断开', error: '网络连接错误',
		airplane: '飞行模式（射频已关闭）', 'no-modem': '未检测到模组'
	};


	api.cellularSignal = function () {
		var wrap = E('span', {
			'class': 'cellular',
			'data-state': 'searching',
			'role': 'img',
			'aria-label': CELLULAR_LABELS.searching
		});

		/* 模式判断自包含：tests/cellular-icon-test.js 以源码切片方式单独求值本函数，
		 * 其沙箱只有 document、没有模块级工具函数与 window，必须安全降级为普通模式。 */
		var minimal = (function () {
			try {
				return !!(typeof window !== 'undefined' && window.AtUimode
					&& typeof window.AtUimode.current === 'function'
					&& window.AtUimode.current() === 'minimal');
			} catch (e) { return false; }
		})();
		var svg = svgEl('svg', {
			viewBox: minimal ? '0 0 24 24' : '0 0 32 32',
			xmlns: 'http://www.w3.org/2000/svg',
			'aria-hidden': 'true'
		});

		if (minimal) {
			/* 极简模式重绘：MD3 signal_cellular_4_bar 造型 —— 4 段递增的
			 * 实心梯形/三角，24×24 viewBox。保留 .bar 类名与 setCellularState
			 * 状态逻辑（业务不变），只换图元几何。 */
			[
				'M2 20 H6.5 V15.5 Z',
				'M8 20 H12.5 V11 L8 15.5 Z',
				'M14 20 H18.5 V6.5 L14 11 Z',
				'M20 20 H22 V2 L20 4.5 Z'
			].forEach(function (d) {
				svg.appendChild(svgEl('path', { 'class': 'bar', d: d }));
			});
			var mSlash = svgEl('g', {
				'class': 'overlay slash', fill: 'none', stroke: 'currentColor',
				'stroke-width': '2', 'stroke-linecap': 'round'
			});
			mSlash.appendChild(svgEl('path', { d: 'M3 3 L21 21' }));
			svg.appendChild(mSlash);
			svg.appendChild(svgEl('circle', { 'class': 'overlay connecting-dot', cx: 20, cy: 4, r: 2.5, fill: 'currentColor' }));
			var mErr = svgEl('g', { 'class': 'overlay error-mark' });
			mErr.appendChild(svgEl('circle', { cx: 19, cy: 5, r: 5, fill: 'currentColor' }));
			mErr.appendChild(svgEl('path', {
				d: 'M19 2.5 V6 M19 8.5 V8.6',
				style: 'stroke: var(--md-sys-color-on-error, #ffffff)',
				'stroke-width': '1.6', 'stroke-linecap': 'round'
			}));
			svg.appendChild(mErr);
			/* 飞行模式角标：居中飞机剪影（24 视口） */
			var mPlane = svgEl('g', { 'class': 'overlay airplane-mark' });
			mPlane.appendChild(svgEl('path', {
				d: 'M21 16v-2l-8-5V3.5c0-.83-.67-1.5-1.5-1.5S10 2.67 10 3.5V9l-8 5v2l8-2.5V19l-2 1.5V22l3.5-1 3.5 1v-1.5L13 19v-5.5l8 2.5z',
				fill: 'currentColor'
			}));
			svg.appendChild(mPlane);
		} else {
			/* 普通模式：原 SVG 逐字保留 */
			/* 四格信号柱（高度递增） */
			[[3, 22, 5, 7], [10, 17, 5, 12], [17, 11, 5, 18], [24, 5, 5, 24]].forEach(function (b) {
				svg.appendChild(svgEl('rect', { 'class': 'bar', x: b[0], y: b[1], width: b[2], height: b[3], rx: 1 }));
			});

			/* 无信号 / 已断开：斜杠 */
			var slash = svgEl('g', {
				'class': 'overlay slash', fill: 'none', stroke: 'currentColor',
				'stroke-width': '2.4', 'stroke-linecap': 'round'
			});
			slash.appendChild(svgEl('path', { d: 'M5 5 L27 27' }));
			svg.appendChild(slash);

			/* 连接中：右上角圆点 */
			svg.appendChild(svgEl('circle', { 'class': 'overlay connecting-dot', cx: 26, cy: 5, r: 3, fill: 'currentColor' }));

			/* 错误：感叹号角标 */
			var errMark = svgEl('g', { 'class': 'overlay error-mark' });
			errMark.appendChild(svgEl('circle', { cx: 25, cy: 7, r: 6, fill: 'currentColor' }));
			errMark.appendChild(svgEl('path', { d: 'M25 3.8 V7.5 M25 10 V10.1', stroke: '#ffffff', 'stroke-width': '1.6', 'stroke-linecap': 'round' }));
			svg.appendChild(errMark);

			/* 飞行模式角标：居中飞机剪影（24 图标平移到 32 视口） */
			var planeMark = svgEl('g', { 'class': 'overlay airplane-mark', transform: 'translate(4 4)' });
			planeMark.appendChild(svgEl('path', {
				d: 'M21 16v-2l-8-5V3.5c0-.83-.67-1.5-1.5-1.5S10 2.67 10 3.5V9l-8 5v2l8-2.5V19l-2 1.5V22l3.5-1 3.5 1v-1.5L13 19v-5.5l8 2.5z',
				fill: 'currentColor'
			}));
			svg.appendChild(planeMark);
		}

		wrap.appendChild(svg);

		var bars = svg.querySelectorAll('.bar');

		/* 按状态更新格数与可访问标签；未知状态退到 searching，绝不静默留空 */
		wrap.setCellularState = function (state) {
			if (!Object.prototype.hasOwnProperty.call(CELLULAR_LEVELS, state)) state = 'searching';
			wrap.setAttribute('data-state', state);
			var level = CELLULAR_LEVELS[state];
			for (var i = 0; i < bars.length; i++) {
				if (i < level) bars[i].classList.add('active');
				else bars[i].classList.remove('active');
			}
			wrap.setAttribute('aria-label', CELLULAR_LABELS[state]);
			return state;
		};

		return wrap;
	};

	api.page = function (title, subtitle, pageKey, badgeText) {
		var node = E('div', { 'class': 'mt5700-page' });

		/* pageKey/badgeText 由各视图显式传入（路由映射见 menu.d）；
		 * hero 参数先存起来：极简模式不创建 hero，切回普通模式时按原样重建。 */
		node._heroArgs = { title: trText(title), subtitle: trText(subtitle), badge: trText(badgeText) };

		/* 全局界面设置入口（齿轮按钮 → 模式面板）：挂在 document.body 右下角。
		 * 1) 12 个视图的骨架都由 Mt5700.page 生成，这里调一次即可全页可用；
		 * 2) mountSettings() 幂等，切页 / 重渲染不会重复插入节点；
		 * 3) 入口不在 hero 内，极简模式不创建 hero 时照常可用；
		 * 4) 固定定位不参与文档流，普通模式的栅格与宽度完全不受影响。 */
		if (typeof window !== 'undefined' && window.AtUimode
			&& typeof window.AtUimode.mountSettings === 'function') {
			try { window.AtUimode.mountSettings(); } catch (e) { /* 入口失败不影响页面 */ }
		}

		var body = E('div', { 'class': 'mt5700-page-body' });
		node.appendChild(body);
		node._body = body;

		/* hero 按模式创建/移除；bindMode() 有单例守卫，多页不会重复注册事件 */
		bindMode();
		syncHero(node);
		syncMascots(node);

		return node;
	};

	/* ================= 卡片 ================= */

	api.card = function (title, subtitle, extra) {
		var card = E('div', { 'class': 'mt5700-card' });
		var header = E('div', { 'class': 'mt5700-card-header' });
		header.appendChild(E('h3', { 'class': 'mt5700-card-title' }, trText(title || '')));
		if (subtitle) header.appendChild(E('p', { 'class': 'mt5700-card-subtitle' }, trText(subtitle)));
		if (extra) {
			var ex = E('div', { 'class': 'mt5700-card-extra' });
			ex.appendChild(extra);
			header.appendChild(ex);
		}
		card.appendChild(header);
		var body = E('div', { 'class': 'mt5700-card-body' });
		card.appendChild(body);
		card._body = body;
		return card;
	};

	/* ================= 指标卡片 ================= */

	/*
	 * 单位白名单：显式枚举。
	 * 只有命中白名单才做「数字 + 单位」分段渲染，否则整段原样输出。
	 */
	var METRIC_UNITS = [
		'Mbps', 'Gbps', 'kbps', 'Kbps', 'Bps',
		'dBm', 'dB', 'MHz', 'GHz', 'kHz', 'Hz',
		'ms', 'us', 'ns', 's',
		'℃', '°C', '%',
		'MB', 'GB', 'KB', 'TB', 'B',
		'次', '个', '台'
	];

	api.metricValue = function (el, value) {
		var text = (value == null || value === '') ? '—' : String(value);
		/* 形如「102.40 Mbps」：数字 + 空格 + 白名单单位 */
		var m = /^([-+]?[\d.,]+)\s*(\S+)$/.exec(text);
		if (m && METRIC_UNITS.indexOf(m[2]) >= 0) {
			el.appendChild(document.createTextNode(m[1]));
			el.appendChild(E('span', { 'class': 'unit' }, m[2]));
			/* 数字位数多时同步降字号，避免超出卡片 */
			if (m[1].replace(/[.,]/g, '').length >= 7) el.classList.add('len-md');
			return el;
		}

		el.appendChild(document.createTextNode(text));

		/*
		 * 纯文本值的宽度分级：按「显示宽度」估算（CJK 记 1，ASCII 记 0.55）。
		 * 分档阈值经 176px 卡宽实测校准：≤6 全尺寸，>6 逐级降到 0.62em。
		 */
		var w = 0;
		for (var i = 0; i < text.length; i++) {
			w += /[\u2e80-\u9fff\uff00-\uffef]/.test(text.charAt(i)) ? 1 : 0.55;
		}
		if (w > 6 && w <= 9) el.classList.add('len-md');
		else if (w > 9 && w <= 12) el.classList.add('len-lg');
		else if (w > 12) el.classList.add('len-xl');
		return el;
	};

	api.metric = function (label, value, color) {
		var m = E('div', { 'class': 'mt5700-metric' });
		m.appendChild(E('div', { 'class': 'mt5700-metric-label', title: label || '' }, label));
		var v = E('div', { 'class': 'mt5700-metric-value', title: (value == null ? '' : String(value)) });
		api.metricValue(v, value);
		if (color) v.classList.add(color);
		m.appendChild(v);
		return m;
	};

	/*
	 * 制式代际档位。代际决定的是「理论峰值与调度效率」的量级差异，
	 * 与当前信号强弱无关。
	 *   NR   5G：Sub-6 单载波 100MHz 可跑数百 Mbps
	 *   LTE  4G：20MHz 典型 100~150Mbps，Cat 等级决定上限
	 *   WCDMA 3G：个位数到十余 Mbps
	 */
	var RAT_CAP = {
		'NR': { level: 'exc', label: '5G', note: '5G 制式，单载波带宽上限最高' },
		'LTE': { level: 'good', label: '4G', note: '4G 制式，理论峰值明显低于 5G' },
		'WCDMA': { level: 'poor', label: '3G', note: '3G 制式，仅够轻量上网' },
		'GSM': { level: 'bad', label: '2G', note: '2G 制式，无法承载数据业务' }
	};

	/* 制式名归一：^HFREQINFO 返回 6/7，^MONSC 返回 LTE/NR，页面 state 可能给任意形式 */
	function normRat(v) {
		if (v == null || v === '') return null;
		var s = String(v).trim().toUpperCase();
		if (s === '6' || s.indexOf('LTE') === 0) return 'LTE';
		if (s === '7' || s === '11' || s.indexOf('NR') === 0) return 'NR';
		if (s.indexOf('WCDMA') === 0 || s === '3') return 'WCDMA';
		if (s.indexOf('GSM') === 0 || s === '1') return 'GSM';
		return null;
	}
	/* 制式代号 → 可读标签（供页面展示与无障碍属性使用） */
	api.ratLabel = function (v) {
		var r = normRat(v);
		return r && RAT_CAP[r] ? RAT_CAP[r].label : (v ? String(v) : '—');
	};

	/* ================= 按钮 ================= */

	api.button = function (label, onClick, variant) {
		variant = variant || 'secondary';
		var btn = E('button', { 'class': 'mt5700-btn mt5700-btn-' + variant }, trText(label));
		if (onClick) btn.addEventListener('click', onClick);
		return btn;
	};

	api.primaryButton = function (label, onClick) {
		return api.button(label, onClick, 'primary');
	};


	api.dangerButton = function (label, onClick) {
		return api.button(label, onClick, 'danger');
	};

	api.ghostButton = function (label, onClick) {
		return api.button(label, onClick, 'ghost');
	};

	/* ================= 状态标签 ================= */

	api.badge = function (text, variant) {
		variant = variant || 'neutral';
		return E('span', { 'class': 'mt5700-badge mt5700-badge-' + variant }, trText(text));
	};


	/* ================= 模态框 ================= */

	api.confirm = function (message, onOk, okText) {
		var mask = E('div', { 'class': 'mt5700-modal-mask' });
		var box = E('div', { 'class': 'mt5700-modal' });
		var text = E('div', { 'class': 'mt5700-modal-body' }, trText(message));
		var actions = E('div', { 'class': 'mt5700-modal-footer' });
		var cancel = api.ghostButton('取消', function () {
			if (mask.parentNode) mask.parentNode.removeChild(mask);
		});
		var ok = api.primaryButton(okText || '确定', function () {
			if (mask.parentNode) mask.parentNode.removeChild(mask);
			if (onOk) onOk();
		});
		actions.appendChild(cancel);
		actions.appendChild(ok);
		box.appendChild(text);
		box.appendChild(actions);
		mask.appendChild(box);
		mask.addEventListener('click', function (e) {
			if (e.target !== mask) return;
			/* AGENTS 硬约束：点遮罩/弹窗外部绝不关闭（防误触丢配置），
			 * 只做轻微抖动提示边界，参数与 config-drawer 的 nudge 一致。 */
			if (typeof box.animate === 'function') {
				box.animate([
					{ transform: 'translateX(0)' },
					{ transform: 'translateX(-4px)' },
					{ transform: 'translateX(4px)' },
					{ transform: 'translateX(0)' }
				], { duration: 220, easing: 'ease-in-out' });
			}
		});
		/* 唯一新增：标记当前模式，弹窗业务逻辑与调用接口完全不变 */
		decorate(mask);
		document.body.appendChild(mask);
		return mask;
	};

	/* ================= Toast 通知 ================= */

	/* 全局 Toast：统一挂进 #mt5700-toast-stack 固定堆栈，多条通知纵向排列不重叠；
	 * 卡片采用「图标 + 标题/操作行 + 独立滚动正文」结构，正文与按钮不争抢横向宽度；
	 * 相同内容去重并重新计时，最多保留 4 条，长文本限高滚动且按钮始终可见。 */
	var toastStackEl = null;
	var toastStackEventsBound = false;
	var toastStackObserver = null;
	var toastStackSyncTimer = null;
	var activeToasts = [];
	var TOAST_STACK_LIMIT = 4;

	function syncToastStackPosition() {
		if (!toastStackEl || !toastStackEl.parentNode || typeof document === 'undefined') return;
		var vw = window.innerWidth || 0;
		var vh = window.innerHeight || 0;
		var mobile = vw > 0 && vw <= 768;
		var hasBanner = false;
		try { hasBanner = document.body.classList.contains('mt5700-has-float-notice'); } catch (e) { hasBanner = false; }

		/* 移动端或已有顶部提示条时，top 交还给 CSS 的 bottom 定位 */
		if (mobile || hasBanner) {
			if (toastStackEl.style && typeof toastStackEl.style.removeProperty === 'function') {
				toastStackEl.style.removeProperty('top');
			} else if (toastStackEl.style) {
				toastStackEl.style.top = '';
			}
			layoutToastStack();
			return;
		}

		var top = 16;
		if (typeof document.querySelectorAll === 'function') {
			var heads = document.querySelectorAll('header, .main-header, .main-header-inner, #topbar, .navbar');
			for (var i = 0; i < heads.length; i++) {
				if (!window.getComputedStyle) break;
				var hcs = window.getComputedStyle(heads[i]);
				if (hcs.position !== 'fixed' && hcs.position !== 'sticky') continue;
				if (typeof heads[i].getBoundingClientRect !== 'function') continue;
				var hr = heads[i].getBoundingClientRect();
				if (hr.top <= 4 && hr.height >= 16 && hr.height <= vh * 0.4 && hr.width >= vw * 0.55) {
					top = Math.max(top, Math.round(hr.bottom) + 10);
				}
			}
			var strips = document.querySelectorAll('#tabmenu, nav#vt-tabs, .vt-tabs, ul.cbi-tabmenu, .at-tabmenu-float');
			for (var j = 0; j < strips.length; j++) {
				if (!window.getComputedStyle) break;
				var scs = window.getComputedStyle(strips[j]);
				if (scs.display === 'none' || scs.visibility === 'hidden') continue;
				if (typeof strips[j].getBoundingClientRect !== 'function') continue;
				var sr = strips[j].getBoundingClientRect();
				if (sr.width > 0 && sr.height > 0 && sr.bottom > 0) top = Math.max(top, Math.round(sr.bottom) + 10);
			}
		}
		if (vh > 0 && top > vh - 120) top = Math.max(8, vh - 120);
		toastStackEl.style.top = top + 'px';
		layoutToastStack();
	}

	/* 给整栈加动态高度上限：提示条存在时栈顶不得越过提示条下沿；
	 * 极端多条长文本同时在场时仅在堆栈内部滚动，绝不向上穿过提示条。 */
	function layoutToastStack() {
		if (!toastStackEl || !toastStackEl.parentNode || typeof window === 'undefined') return;
		var vw = window.innerWidth || 0;
		var vh = window.innerHeight || 0;
		if (vh <= 0) return;
		var mobile = vw > 0 && vw <= 768;
		var hasBanner = false;
		try { hasBanner = document.body.classList.contains('mt5700-has-float-notice'); } catch (e) { hasBanner = false; }
		var topLimit = mobile ? 12 : (parseInt(toastStackEl.style.top, 10) || 16);
		if (hasBanner && typeof document.querySelector === 'function') {
			var ns = document.querySelector('#mt5700-notice-stack');
			if (ns && typeof ns.getBoundingClientRect === 'function') {
				var nr = ns.getBoundingClientRect();
				topLimit = Math.max(topLimit, Math.round(nr.bottom) + 12);
			}
		}
		var bottomGap = mobile ? 14 : 24;
		var maxH = Math.max(140, Math.round(vh - topLimit - bottomGap));
		toastStackEl.style.maxHeight = maxH + 'px';
		toastStackEl.style.overflowY = 'auto';
		toastStackEl.style.overflowX = 'hidden';
		toastStackEl.style.pointerEvents = (toastStackEl.scrollHeight > toastStackEl.clientHeight + 1) ? 'auto' : 'none';
	}

	function scheduleToastStackSync() {
		if (toastStackSyncTimer) clearTimeout(toastStackSyncTimer);
		toastStackSyncTimer = setTimeout(function () {
			toastStackSyncTimer = null;
			syncToastStackPosition();
		}, 40);
	}

	function ensureToastStack() {
		if (!toastStackEl) {
			toastStackEl = E('div', {
				'id': 'mt5700-toast-stack',
				'class': 'mt5700-toast-stack',
				'role': 'region',
				'aria-label': trText('通知')
			});
		}
		if (!toastStackEl.parentNode) document.body.appendChild(toastStackEl);
		syncToastStackPosition();
		if (!toastStackEventsBound && typeof window !== 'undefined' && window.addEventListener) {
			toastStackEventsBound = true;
			window.addEventListener('resize', scheduleToastStackSync, { passive: true });
			if (typeof MutationObserver === 'function' && document.body) {
				toastStackObserver = new MutationObserver(function (muts) {
					for (var k = 0; k < muts.length; k++) {
						var target = muts[k] && muts[k].target;
						if (target === toastStackEl || (target && typeof target.closest === 'function' && target.closest('#mt5700-toast-stack'))) continue;
						scheduleToastStackSync();
						return;
					}
				});
				toastStackObserver.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'style'] });
			}
		}
		return toastStackEl;
	}

	function toastIconSvg(type) {
		if (type === 'success') return '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><path d="M10 2.2a7.8 7.8 0 1 0 0 15.6 7.8 7.8 0 0 0 0-15.6Z" fill="currentColor" opacity=".14"/><path d="m6.7 10.2 2.2 2.2 4.5-4.6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';
		if (type === 'error') return '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><circle cx="10" cy="10" r="7.8" fill="currentColor" opacity=".14"/><path d="M10 6.2v4.6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="10" cy="13.8" r="1" fill="currentColor"/></svg>';
		if (type === 'warning') return '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><path d="M10 2.6 18 16.4H2L10 2.6Z" fill="currentColor" opacity=".16" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M10 7.4v4" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><circle cx="10" cy="13.8" r=".95" fill="currentColor"/></svg>';
		return '<svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><circle cx="10" cy="10" r="7.8" fill="currentColor" opacity=".14"/><path d="M10 9.2v4.8" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="10" cy="6.2" r="1" fill="currentColor"/></svg>';
	}

	api.toast = function (message, type) {
		type = type || 'info';
		if (type !== 'success' && type !== 'error' && type !== 'warning' && type !== 'info') type = 'info';
		var raw = String(message == null ? '' : message);
		var text = trText(raw);
		var isAlert = (type === 'error' || type === 'warning');
		var titles = {
			success: trText('操作成功'), error: trText('操作失败'),
			warning: trText('警告'), info: trText('提示')
		};
		var copyLabel = trText('复制');
		var closeLabel = trText('关闭通知');

		/* 停留时长：基础 3.2s（错误/警告 4.2s）+ 每字符 55ms，上限 20s */
		var base = isAlert ? 4200 : 3200;
		var duration = Math.min(20000, base + Math.round(raw.length * 55));

		/* 轮询类相同报错去重：不叠新卡，只重置停留时间并轻提示已有卡片 */
		for (var di = activeToasts.length - 1; di >= 0; di--) {
			var dup = activeToasts[di];
			if (!dup.closed && dup.raw === raw && dup.type === type) {
				dup.restart();
				if (typeof dup.el.animate === 'function') {
					try {
						dup.el.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.018)' }, { transform: 'scale(1)' }], { duration: 200, easing: 'ease-out' });
					} catch (e) { /* ignore */ }
				}
				return dup.el;
			}
		}
		/* 超出上限时立即移除最老的一条，避免连续报错刷满整屏 */
		while (activeToasts.length >= TOAST_STACK_LIMIT) {
			activeToasts[0].close(true);
		}

		var stack = ensureToastStack();
		var icon = E('span', { 'class': 'mt5700-toast-icon', 'aria-hidden': 'true' });
		icon.innerHTML = toastIconSvg(type);
		var title = E('span', { 'class': 'mt5700-toast-title' }, titles[type] || titles.info);
		var copyBtn = E('button', {
			'class': 'mt5700-toast-btn mt5700-toast-copy',
			'type': 'button',
			'title': trText('复制通知内容'),
			'aria-label': trText('复制通知内容')
		}, copyLabel);
		var closeBtn = E('button', {
			'class': 'mt5700-toast-btn mt5700-toast-close',
			'type': 'button',
			'title': closeLabel,
			'aria-label': closeLabel
		}, '×');
		var tools = E('div', { 'class': 'mt5700-toast-tools' }, [copyBtn, closeBtn]);
		var head = E('div', { 'class': 'mt5700-toast-head' }, [icon, title, tools]);
		var textEl = E('div', { 'class': 'mt5700-toast-text' }, text);
		var body = E('div', { 'class': 'mt5700-toast-body' }, [textEl]);
		var t = E('div', {
			'class': 'mt5700-toast mt5700-toast-' + type,
			'data-toast-type': type,
			'role': isAlert ? 'alert' : 'status',
			'aria-live': isAlert ? 'assertive' : 'polite'
		}, [head, body]);

		var timer = null;
		var hideTimer = null;
		var copyFeedbackTimer = null;
		var closed = false;
		var startedAt = 0;
		var remaining = 0;
		var docPointerHandler = null;
		var entry = { el: t, raw: raw, type: type, closed: false };

		function clearTimers() {
			if (timer) { clearTimeout(timer); timer = null; }
			if (copyFeedbackTimer) { clearTimeout(copyFeedbackTimer); copyFeedbackTimer = null; }
		}
		function removeFromActive() {
			var idx = activeToasts.indexOf(entry);
			if (idx >= 0) activeToasts.splice(idx, 1);
		}
		function removeStackIfEmpty() {
			if (!activeToasts.length && toastStackEl && toastStackEl.parentNode) {
				toastStackEl.parentNode.removeChild(toastStackEl);
			}
		}
		function close(immediate) {
			if (closed) return;
			closed = true;
			entry.closed = true;
			clearTimers();
			removeFromActive();
			if (docPointerHandler) {
				document.removeEventListener('pointerdown', docPointerHandler);
				docPointerHandler = null;
			}
			if (immediate) {
				if (t.parentNode) t.parentNode.removeChild(t);
				removeStackIfEmpty();
				layoutToastStack();
				return;
			}
			t.classList.add('mt5700-toast-hide');
			hideTimer = setTimeout(function () {
				if (t.parentNode) t.parentNode.removeChild(t);
				removeStackIfEmpty();
				layoutToastStack();
			}, 260);
		}
		function schedule(ms) {
			if (closed) return;
			if (timer) clearTimeout(timer);
			remaining = ms;
			startedAt = Date.now();
			timer = setTimeout(function () { close(false); }, ms);
		}
		function pauseTimer() {
			if (closed || !timer) return;
			clearTimeout(timer);
			timer = null;
			remaining = Math.max(600, remaining - (Date.now() - startedAt));
		}
		function resumeTimer() {
			if (closed || timer) return;
			schedule(remaining || duration);
		}
		entry.restart = function () {
			if (closed) return;
			schedule(duration);
		};
		entry.close = close;

		copyBtn.addEventListener('click', function (ev) {
			if (ev && ev.stopPropagation) ev.stopPropagation();
			pauseTimer();
			api.copyText(raw, function () {
				copyBtn.textContent = trText('已复制');
				if (copyFeedbackTimer) clearTimeout(copyFeedbackTimer);
				copyFeedbackTimer = setTimeout(function () { copyBtn.textContent = copyLabel; copyFeedbackTimer = null; }, 1500);
			}, function () {
				copyBtn.textContent = trText('复制失败');
				if (copyFeedbackTimer) clearTimeout(copyFeedbackTimer);
				copyFeedbackTimer = setTimeout(function () { copyBtn.textContent = copyLabel; copyFeedbackTimer = null; }, 1500);
			});
		});
		closeBtn.addEventListener('click', function (ev) {
			if (ev && ev.stopPropagation) ev.stopPropagation();
			close(false);
		});
		if (typeof t.addEventListener === 'function') {
			/* 触摸设备：手指按住时暂停、抬起后恢复计时，点击通知外也可恢复，
			 * 兼顾滚动长文本与「不永久停住」。桌面端保留悬停/聚焦暂停。 */
			var noHover = false;
			try {
				noHover = !!(typeof window.matchMedia === 'function'
					&& window.matchMedia('(hover: none)').matches);
			} catch (e) { noHover = false; }
			if (noHover) {
				t.addEventListener('touchstart', pauseTimer, { passive: true });
				t.addEventListener('touchend', resumeTimer, { passive: true });
				t.addEventListener('touchcancel', resumeTimer, { passive: true });
				docPointerHandler = function (ev) {
					if (ev && ev.target && typeof t.contains === 'function' && t.contains(ev.target)) return;
					resumeTimer();
				};
				document.addEventListener('pointerdown', docPointerHandler);
			} else {
				t.addEventListener('mouseenter', pauseTimer);
				t.addEventListener('mouseleave', resumeTimer);
				t.addEventListener('focusin', pauseTimer);
				t.addEventListener('focusout', function (ev) {
					if (ev && ev.relatedTarget && typeof t.contains === 'function' && t.contains(ev.relatedTarget)) return;
					resumeTimer();
				});
			}
		}

		decorate(t);
		stack.appendChild(t);
		activeToasts.push(entry);
		layoutToastStack();
		schedule(duration);
		return t;
	};

	api.success = function (m) { api.toast(m, 'success'); };
	api.error = function (m) { api.toast(m, 'error'); };
	api.warning = function (m) { api.toast(m, 'warning'); };
	api.info = function (m) { api.toast(m, 'info'); };

	/* 供 ui.js 在提示条显隐后立即重排 toast 堆栈 */
	api.syncToastPosition = function () {
		if (toastStackEl && toastStackEl.parentNode) syncToastStackPosition();
	};

	/* ================= 剪贴板 ================= */

	/*
	 * 通用文本复制（同步回调，供各视图复制按钮统一复用）。
	 * Clipboard API（navigator.clipboard）仅在安全上下文（HTTPS 或 localhost）
	 * 下暴露：LuCI 常以 http://<局域网 IP> 访问，属非安全上下文，该 API 为
	 * undefined，且部分浏览器在 HTTP 下即使暴露也会以 NotAllowedError 拒绝，
	 * 因此必须提供 execCommand 降级路径；两者都失败时回调 onManual(text)
	 * 由调用方提示用户手动复制。execCommand 依赖用户激活，须在点击处理
	 * 内同步调用，临时 textarea 需挂载于文档且不可 display:none（iOS Safari
	 * 约束），复制后立即移除。
	 */
	api.copyText = function (text, onOk, onManual) {
		var value = String(text == null ? '' : text);
		function legacyCopy() {
			var ta = document.createElement('textarea');
			ta.value = value;
			ta.setAttribute('readonly', '');
			ta.style.position = 'fixed';
			ta.style.left = '-9999px';
			ta.style.top = '0';
			ta.style.opacity = '0';
			document.body.appendChild(ta);
			var copied = false;
			try {
				ta.focus();
				ta.select();
				if (typeof ta.setSelectionRange === 'function') {
					ta.setSelectionRange(0, value.length);
				}
				copied = document.execCommand('copy');
			} catch (e) {
				copied = false;
			}
			if (ta.parentNode) ta.parentNode.removeChild(ta);
			return copied;
		}
		function finish(copied) {
			if (copied) {
				if (onOk) onOk();
			} else if (onManual) {
				onManual(value);
			}
		}
		if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
			navigator.clipboard.writeText(value).then(function () {
				finish(true);
			}, function () {
				finish(legacyCopy());
			});
		} else {
			finish(legacyCopy());
		}
	};

	/* ================= Loading / Error / Empty ================= */

	api.loading = function (text) {
		var el = E('div', { 'class': 'mt5700-loading' });
		var sp = E('div', { 'class': 'mt-anime-spinner-box' });
		var minimal = isMinimal();
		var svg = svgEl('svg', {
			'class': 'mt-anime-spinner-svg mt-anim-spin',
			viewBox: '0 0 50 50',
			width: '38',
			height: '38',
			fill: 'none',
			xmlns: 'http://www.w3.org/2000/svg'
		});
		if (minimal) {
			/* 极简模式重绘为 MD3 线性进度指示：单一轨道环 + 一段弧，
			 * 颜色走 MD3 tokens，去掉光晕底环与粉色装饰点。 */
			svg.appendChild(svgEl('circle', {
				cx: '25', cy: '25', r: '20',
				style: 'stroke: var(--md-sys-color-surface-container-highest, #e6e0e9)',
				'stroke-width': '4'
			}));
			svg.appendChild(svgEl('path', {
				d: 'M25 5 A20 20 0 0 1 45 25',
				style: 'stroke: var(--md-sys-color-primary, #6750a4)',
				'stroke-width': '4',
				'stroke-linecap': 'round'
			}));
		} else {
			/* 普通模式：原 SVG 逐字保留 */
			svg.appendChild(svgEl('circle', {
				cx: '25', cy: '25', r: '20',
				stroke: 'rgba(167, 139, 250, 0.25)',
				'stroke-width': '4'
			}));
			svg.appendChild(svgEl('path', {
				d: 'M25 5 A20 20 0 0 1 45 25',
				stroke: '#8b5cf6',
				'stroke-width': '4',
				'stroke-linecap': 'round'
			}));
			svg.appendChild(svgEl('circle', { cx: '25', cy: '5', r: '3.5', fill: '#f472b6' }));
		}
		sp.appendChild(svg);
		el.appendChild(sp);
		el.appendChild(E('div', { 'class': 'mt5700-loading-text' },
			trText(text || (minimal ? '正在加载…' : '正在全力加载中喵~ ♡'))));
		return decorate(el);
	};

	api.empty = function (text) {
		var el = E('div', { 'class': 'mt5700-empty' });
		el.appendChild(E('div', { 'class': 'mt5700-empty-text' },
			trText(text || (isMinimal() ? '暂无数据' : '暂无数据喵~'))));
		return decorate(el);
	};

	/* ================= 表格 ================= */

	api.table = function (headers, rows, options) {
		options = options || {};
		var wrapper = E('div', { 'class': 'mt5700-table-wrapper' });
		var table = E('table', { 'class': 'mt5700-table' });
		if (options.striped) table.classList.add('mt5700-table-striped');

		/*
		 * 手机端（<=600px）表格改为「卡片式堆叠」：隐藏表头，每个单元格
		 * 用 ::before 显示自己的列名。因此这里把表头文案写进每个 td 的
		 * data-label，CSS 侧用 content: attr(data-label) 读取。
		 * 桌面端 data-label 不显示，对既有布局零影响。
		 */
		var labelOf = function (i) {
			var h = headers[i];
			return (h == null) ? '' : trText(String(h));
		};

		/*
		 * 只有两列的键值表：手机端不适用「一行一卡」的堆叠（会把每项
		 * 拆成上下两行，项数多时反而更高），改由 .mt5700-table-kv
		 * 走「标签左 / 值右」的紧凑分栏行。
		 */
		if (headers.length === 2) table.classList.add('mt5700-table-kv');
		/* 调用方可追加专类（如邻区表 / PDP 表），供移动端紧凑堆叠等定向样式使用 */
		if (options.className) table.classList.add(options.className);

		// 表头
		var thead = E('thead');
		var tr = E('tr');
		headers.forEach(function (h) {
			tr.appendChild(E('th', {}, typeof h === 'string' ? trText(h) : h));
		});
		thead.appendChild(tr);
		table.appendChild(thead);

		// 表体
		var tbody = E('tbody');
		if (!rows || !rows.length) {
			var tr0 = E('tr');
			tr0.appendChild(E('td', { colspan: headers.length, 'class': 'mt5700-empty' }, trText('暂无数据')));
			tbody.appendChild(tr0);
		} else {
			rows.forEach(function (row) {
				var tr = E('tr');
				row.forEach(function (cell, ci) {
					var td;
					if (typeof cell === 'object' && cell.nodeType) {
						td = E('td');
						td.appendChild(cell);
					} else {
						/* 0 是合法数值（如 CID 计数、字节数），不能被 || 吞成「—」 */
						td = E('td', {}, (cell || cell === 0) ? cell : '—');
					}
					var lbl = labelOf(ci);
					if (lbl) td.setAttribute('data-label', lbl);
					tr.appendChild(td);
				});
				tbody.appendChild(tr);
			});
		}
		table.appendChild(tbody);
		wrapper.appendChild(table);
		return wrapper;
	};

	/* ================= 表单 ================= */

	api.formGroup = function (label, input, hint, required) {
		var group = E('div', { 'class': 'mt5700-form-group' });
		var lbl = E('label', { 'class': 'mt5700-label' + (required ? ' mt5700-label-required' : '') }, trText(label));
		group.appendChild(lbl);
		group.appendChild(input);
		if (hint) group.appendChild(E('div', { 'class': 'mt5700-hint' }, trText(hint)));
		return group;
	};

	api.input = function (type, placeholder, value) {
		var input = E('input', { 'class': 'mt5700-input', type: type || 'text' });
		if (placeholder) input.placeholder = trText(placeholder);
		if (value != null) input.value = value;
		return input;
	};

	api.select = function (options, value) {
		var sel = E('select', { 'class': 'mt5700-input mt5700-select' });
		options.forEach(function (opt) {
			var o = E('option', { value: opt.value }, trText(opt.label));
			if (opt.value === value) o.selected = true;
			sel.appendChild(o);
		});
		return sel;
	};

	/* ================= 面板操作区 ================= */

	api.panelActions = function () {
		var el = E('div', { 'class': 'mt5700-panel-actions' });
		for (var i = 0; i < arguments.length; i++) {
			el.appendChild(arguments[i]);
		}
		return el;
	};

	/* ================= 高级控件 ================= */

	/*
	 * 卡片式单选组
	 *
	 * 用途：把「用户看不懂的编码」变成「用户可以按影响面直接选」的选项。
	 * 与原生 <select> 的区别：每个选项都有独立标题与说明文案，说明始终可见，
	 * 不需要展开下拉才能比较。适合选项数量少（<=8）且每项都需要解释的场景。
	 *
	 * options: [{ value, label, desc, badge }]
	 *   value —— 真实下发值（如 "080302"），onChange 收到它
	 *   label —— 选项主标题（通俗中文）
	 *   desc  —— 选项说明，讲清「选了会怎样」
	 *   badge —— 可选角标，如「推荐」「仅搜索」
	 *
	 * 返回值为容器元素，额外挂载：
	 *   el.getValue()         取当前值
	 *   el.setValue(v, silent) 设当前值（silent=true 时不触发 onChange）
	 *   el.setDisabled(v, off) 单项禁用（用于「含 LTE 时不允许 CS_ONLY」这类互斥约束）
	 */
	api.radioCards = function (name, options, value, onChange) {
		var wrap = E('div', { 'class': 'mt5700-radio-cards' });
		var items = [];

		options.forEach(function (opt, idx) {
			var id = 'mt5700-rc-' + name + '-' + idx;
			var label = E('label', { 'class': 'mt5700-radio-card', 'for': id });
			var input = E('input', { type: 'radio', name: 'mt5700-rc-' + name, id: id, value: opt.value });
			var body = E('div', { 'class': 'mt5700-radio-card-body' });
			var head = E('div', { 'class': 'mt5700-radio-card-head' });
			head.appendChild(E('span', { 'class': 'mt5700-radio-card-title' }, opt.label));
			if (opt.badge) head.appendChild(E('span', { 'class': 'mt5700-radio-card-badge' }, opt.badge));
			body.appendChild(head);
			if (opt.desc) body.appendChild(E('div', { 'class': 'mt5700-radio-card-desc' }, opt.desc));
			if (opt.code) body.appendChild(E('code', { 'class': 'mt5700-radio-card-code' }, opt.code));
			label.appendChild(input);
			label.appendChild(E('span', { 'class': 'mt5700-radio-card-dot' }));
			label.appendChild(body);
			wrap.appendChild(label);
			items.push({ input: input, label: label, option: opt });
			input.addEventListener('change', function () {
				if (input.checked && typeof onChange === 'function') onChange(opt.value, opt);
			});
		});

		function apply(v) {
			items.forEach(function (it) { it.input.checked = (it.option.value === v); });
		}
		apply(value);

		wrap.getValue = function () {
			for (var i = 0; i < items.length; i++) if (items[i].input.checked) return items[i].option.value;
			return '';
		};
		wrap.setValue = function (v, silent) {
			apply(v);
			if (!silent && typeof onChange === 'function') {
				var hit = items.filter(function (it) { return it.option.value === v; })[0];
				if (hit) onChange(v, hit.option);
			}
		};
		/* 单项禁用：用于官方约束（如 srvdomain 含 LTE/NR 时不允许 0 或 3） */
		wrap.setDisabled = function (v, off) {
			items.forEach(function (it) {
				if (it.option.value !== v) return;
				it.input.disabled = !!off;
				it.label.classList.toggle('mt5700-radio-card-disabled', !!off);
				if (off && it.input.checked) it.input.checked = false;
			});
		};
		wrap.setAllDisabled = function (off) {
			items.forEach(function (it) {
				it.input.disabled = !!off;
				it.label.classList.toggle('mt5700-radio-card-disabled', !!off);
			});
		};
		return wrap;
	};

	/*
	 * 底层参数展示行
	 *
	 * 用途：界面用通俗文案，但底层编码仍要可见可审计（便于排障与对标 AT 手册）。
	 * 用等宽灰底呈现编码值，不参与编辑，用户不会误改。
	 */
	api.rawValue = function (label, value) {
		var row = E('div', { 'class': 'mt5700-raw-row' });
		row.appendChild(E('span', { 'class': 'mt5700-raw-label' }, label));
		var val = E('code', { 'class': 'mt5700-raw-value' }, (value === '' || value == null) ? '—' : String(value));
		row.appendChild(val);
		row.setValue = function (v) { val.textContent = (v === '' || v == null) ? '—' : String(v); };
		return row;
	};

	/*
	 * 选项键值行
	 *
	 * 用途：展示「长中文说明」的查询结果（如 5G 选项的三个制式语义值）。
	 * 与 metric 的区别：metric 是大数字大字号卡片，长句会被撑成视觉主角；
	 * 这里标签固定在左、语义值右对齐换行，行高可控，移动端同样紧凑。
	 */
	api.optRow = function (label, value) {
		var row = E('div', { 'class': 'mt5700-opt-row' });
		row.appendChild(E('span', { 'class': 'mt5700-opt-label' }, trText(label)));
		row.appendChild(E('span', { 'class': 'mt5700-opt-value' }, (value == null || value === '') ? '—' : trText(String(value))));
		return row;
	};

	/*
	 * 字段说明块
	 *
	 * 比 formGroup 的 hint 更结构化：支持一个主说明 + 若干条要点。
	 * 用于把一个技术字段的作用、影响面、注意事项讲清楚。
	 */
	api.fieldNote = function (summary, points) {
		var box = E('div', { 'class': 'mt5700-field-note' });
		if (summary) box.appendChild(E('div', { 'class': 'mt5700-field-note-summary' }, summary));
		if (points && points.length) {
			var ul = E('ul', { 'class': 'mt5700-field-note-list' });
			points.forEach(function (p) { ul.appendChild(E('li', {}, p)); });
			box.appendChild(ul);
		}
		return box;
	};


	/* ================= 未保存更改（暂存 / 保存并应用 / 撤销） ================= */

	/*
	 * OpenWrt 标准「保存并应用」语义的前端实现：
	 * - 页面修改不立即下发，先调用 staged.set(key, label, run) 暂存
	 * - 同一 key 重复修改自动覆盖（只应用最后一次）
	 * - 悬浮条实时显示未保存项数量，提供「保存并应用」「撤销更改」两个入口
	 * - 应用时逐项执行 run()（返回 Promise），成功/失败后回调刷新实际状态
	 */
	api.staged = function (options) {
		options = options || {};
		var items = []; // { key, label, run }
		var bar = E('div', { 'class': 'mt5700-applybar mt5700-applybar-hidden' });
		var text = E('span', { 'class': 'mt5700-applybar-text' });
		var actions = E('div', { 'class': 'mt5700-applybar-actions' });
		var revertBtn = api.ghostButton('撤销更改', doRevert);
		var applyBtn = api.primaryButton('保存并应用', doApply);
		actions.appendChild(revertBtn);
		actions.appendChild(applyBtn);
		bar.appendChild(text);
		bar.appendChild(actions);

		function refresh() {
			if (items.length) {
				text.textContent = '有 ' + items.length + ' 项未保存的更改';
				bar.classList.remove('mt5700-applybar-hidden');
			} else {
				bar.classList.add('mt5700-applybar-hidden');
			}
		}

		function doApply() {
			if (!items.length) return;
			var queue = items.slice();
			applyBtn.disabled = true;
			revertBtn.disabled = true;
			text.textContent = '正在应用更改（' + queue.length + ' 项）…';
			var chain = Promise.resolve();
			queue.forEach(function (it) {
				chain = chain.then(function () { return it.run(); });
			});
			return chain.then(function () {
				items = [];
				api.success('更改已应用');
			}).catch(function (err) {
				api.error((err && err.message) || '应用更改失败');
			}).then(function () {
				applyBtn.disabled = false;
				revertBtn.disabled = false;
				refresh();
				/* 成败都重新拉取，让界面与实际状态对齐 */
				if (options.onChanged) options.onChanged();
			});
		}

		function doRevert() {
			api.confirm('确定放弃全部未保存的更改？', function () {
				items = [];
				refresh();
				if (options.onChanged) options.onChanged();
			}, '放弃更改');
		}

		return {
			el: bar,
			/* key 相同的暂存项会被覆盖，避免重复下发同一配置 */
			set: function (key, label, run) {
				for (var i = 0; i < items.length; i++) {
					if (items[i].key === key) {
						items[i].label = label;
						items[i].run = run;
						refresh();
						return;
					}
				}
				items.push({ key: key, label: label, run: run });
				refresh();
			},
			remove: function (key) {
				items = items.filter(function (it) { return it.key !== key; });
				refresh();
			},
			clear: function () { items = []; refresh(); },
			count: function () { return items.length; }
		};
	};

	/* ================= 速率显示 (L3 浮动) ================= */

	/* 模块求值即绑定一次模式钩子（由 modeBound 守卫，避免重复注册事件） */
	bindMode();

	return api;
})();

// 导出
var Mt5700Class = L.Class.extend(Mt5700);
if (typeof window !== 'undefined') {
	window.Mt5700 = new Mt5700Class();
}
return Mt5700Class;
