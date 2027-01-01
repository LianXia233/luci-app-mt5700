// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

/*
 * network_status.js - MT5700 实时网络状态与硬件遥测
 * 柔和二次元风 · LuCI 插件界面重构
 * OpenWrt x LuCI x Soft Anime | 软萌配色 · 玻璃拟物 · 精致动态 SVG
 */
'use strict';
'require mt5700d/rpc';
'require mt5700d/parse';
'require mt5700d/ui';
'require mt5700d/mt5700';
'require mt5700d/icons';
'require mt5700d/uimode';
/* global L, Mt5700d, Parse, Mt5700 */

	/*
	 * 网络状态卡的信号发射塔图标（用户指定图形，1024×1024 视口）。
	 * 颜色统一走 currentColor，由 renderSignalUI 按真实网络状态动态切换，
	 * 与四格信号图标、状态药丸保持同一套配色，不再写死颜色。
	 */
	var BROADCAST_TOWER_PATHS = [
		'M531.131544 281.055965c11.863291-6.054469 20.424802-18.134507 20.424802-33.010584 0-19.601163-17.953885-35.279203-37.901843-35.279203s-37.901843 15.67804-37.901843 35.279203c0 14.883301 8.56151 26.956114 20.424802 33.010584-5.6282 21.168967-32.447041 122.050292-160.270031 602.896509-1.878475 7.557249 1.878475 17.007422 9.406824 20.786047l71.40372 32.027996c-0.180623 1.444981-0.288996 2.911636-0.288996 4.407191 0 20.020207 16.971298 36.254565 37.901843 36.254565 20.930545 0 37.901843-16.234358 37.901842-36.254565s-16.971298-36.254565-37.901842-36.254565c-6.206192 0-12.058364 1.437756-17.231395 3.966472-11.465922-5.519826-27.844777-13.402196-51.267914-24.68027 16.740101-9.992041 52.228826-31.168233 127.41117-76.034882 32.345892 19.44944 74.127508 44.570429 128.097537 77.017469l-50.588774 24.398499c-5.736573-2.969435-12.354585-4.674512-19.413315-4.674513-21.840883 0-39.549121 16.234358-39.549121 36.254565s17.708238 36.254565 39.549121 36.254565 39.549121-16.234358 39.549121-36.254565c0-1.076511-0.057799-2.138571-0.158948-3.186182 15.562442-7.261028 38.234188-17.838286 71.273672-33.249005 7.521124-3.778624 11.285299-13.228798 9.406824-20.786047-0.007225 0.01445-0.01445 0.007225-160.277256-602.889284z m-69.366297 263.875144c5.20193 3.576327 14.673779 10.100415 31.919623 21.963707-12.260661 8.503711-27.432958 19.02317-46.210482 32.035221 4.47944-16.949623 9.240651-34.925183 14.290859-53.998928z m16.111535-60.877035c4.255468 2.96221 9.789744 6.827534 17.000197 11.856066-7.246578 5.071882-15.446843 10.808455-24.709169 17.289194 2.499817-9.464623 5.071882-19.174893 7.708972-29.14526z m67.256625-23.307538l-31.486129 22.02873c-8.626535-6.032794-18.524652-12.961477-29.89665-20.916095 9.450174-35.683798 19.702311-74.423729 30.835887-116.494342 0 0 0.007225 0 30.546892 115.381707zM533.197866 567.183812c9.963142-6.856433 21.219541-14.60153 33.928146-23.350888 4.696187 17.729913 9.811419 37.049304 15.374595 58.095448-9.392374-6.618011-24.622471-17.354218-49.302741-34.74456z m37.901843 53.001891s-0.007225 0-57.452431 34.845708c-16.566703-10.049841-35.589874-21.588011-57.452431-34.845708 0 0 0.007225 0 57.452431-39.541896 14.97 10.302712 33.790873 23.249739 57.452431 39.541896z m-57.705303-66.960405c-9.385149-6.618011-19.81791-13.965738-31.413879-22.137103 0 0 0.007225-0.007225 31.673976-22.08653 8.886631 6.198967 19.341066 13.488895 31.673976 22.08653-0.007225 0.007225-0.007225 0.007225-31.934073 22.137103z m46.051534-38.407586c-5.837722-4.08207-14.413682-10.085965-27.021138-18.907572 5.555951-3.879773 11.733243-8.185815 18.582451-12.961476 2.62264 9.890893 5.433127 20.504276 8.438687 31.869048zM437.569046 636.326137c7.766771 4.674512 23.16304 13.944063 53.659357 32.302542l-74.105834 44.946124c5.960545-22.527249 12.737505-48.139531 20.446477-77.248666z m76.078232 45.798662c21.595236 13.004826 48.746423 29.347557 82.876866 49.895182 0 0-0.007225 0.007225-83.209212 49.237717-23.661558-14.110236-50.978918-30.409618-82.537295-49.237717 0 0 0-0.007225 82.869641-49.895182z m22.4261-13.49612c15.902012-9.572997 34.209917-20.598199 55.277735-33.277904 6.459064 24.412948 13.46722 50.884994 21.067819 79.58231-11.55262-7.008156-33.740299-20.460926-76.345554-46.304406z m-22.4261-432.34544c7.976293 0 13.965738 5.881071 13.965738 11.762142 0 7.83902-5.98222 13.720091-13.965738 13.720092s-13.965738-5.881071-13.965738-13.720092c0-5.881071 5.989445-11.762143 13.965738-11.762142zM378.006943 861.324076c4.428866-16.732876 13.228798-49.967431 30.705839-115.995823 8.94443 5.375328 30.416843 18.28623 81.995428 49.302741-28.928513 17.123021-65.782745 38.935004-112.701267 66.693082z m242.193209-116.985634c9.645246 36.427963 20.164705 76.179381 31.645077 119.5577-15.461293-9.218977-47.908334-28.581718-116.017498-69.207349 24.355149-14.529281 52.301075-31.211582 84.372421-50.350351z',
		'M454.554794 310.685293c5.649874 7.557249 16.949623 7.557249 22.599497 0 7.535574-7.557249 7.535574-17.000198 0-24.557446-11.299749-9.442949-16.949623-22.671747-16.949623-37.786245 0-28.336071 24.485197-51.007818 52.734569-51.007817 28.249372 0 50.84887 22.671747 50.84887 51.007817 0 15.114498-5.649874 28.336071-16.949623 39.671945-7.535574 5.664324-7.535574 17.000198-1.8857 22.671746 3.764175 3.778624 9.414049 5.671549 13.185449 5.671549 3.764175 0 7.535574-1.8857 11.299749-3.778624 16.949623-17.000198 28.249372-39.671944 28.249372-64.229391 0-47.229193-37.670646-85.015438-84.755341-85.015437s-86.633816 37.786244-86.633816 85.015437c0.007225 24.550222 11.306974 47.221968 28.256597 62.336466z',
		'M383.967488 354.041938c1.943499 1.878475 5.830497 3.749725 9.717495 3.749725 5.830497 0 11.660994-1.878475 13.604493-7.49945 5.830497-7.49945 3.886998-18.755849-3.886998-22.505573 0-1.878475-31.103209-22.505574-31.103209-78.765897 0-54.381847 29.15971-75.008946 31.103209-76.887421 7.773996-3.749725 9.717495-14.998899 3.886998-22.505574-3.886998-7.49945-15.547992-9.377925-23.321988-5.6282-1.943499 1.878475-46.651201 30.005024-46.651201 105.01397 0 73.152146 44.707702 105.02842 46.651201 105.02842z',
		'M281.279937 249.027968c0 109.240538 62.155843 152.553834 64.034318 154.439534 3.764175 1.8857 5.649874 3.764175 9.414049 3.764175 5.649874 0 11.299749-3.764175 15.063924-7.535574 3.764175-7.535574 1.8857-18.835323-5.649875-24.485198-1.8857-1.8857-48.970395-35.784946-48.970395-126.190162s47.084695-122.418762 48.970395-124.304462c7.535574-5.649874 9.414049-16.949623 5.649875-24.485197-5.649874-7.535574-16.949623-9.414049-24.485198-3.764175-1.87125 1.8857-64.027093 43.32052-64.027093 152.561059z',
		'M327.815539 421.211865s-68.376485-49.194367-68.376485-172.183897c0-124.882454 64.576186-170.290972 68.376485-172.183896 7.600598-3.785849 9.493523-15.136172 3.800299-22.707871-3.800299-7.571699-15.193972-9.457398-22.79457-5.678774-3.800299 3.785849-83.570457 56.766066-83.570457 200.563316 0 141.911551 79.770158 198.670392 83.570457 200.563317 1.90015 1.892925 5.700449 3.785849 9.493523 3.785849 5.700449 0 11.393673-3.785849 13.293822-7.571698 5.707674-7.557249 3.807524-18.914797-3.793074-24.586346zM620.178478 327.78664c-7.434426 3.749725-9.298451 14.998899-3.720826 22.505573 3.720825 5.6282 7.434426 7.49945 13.012051 7.49945 3.720825 0 7.434426-1.878475 9.298451-3.749725 1.8568 0 44.621003-31.876274 44.621003-105.01397 0-75.008946-42.764203-103.14272-44.621003-105.01397-7.434426-3.749725-16.732876-1.878475-22.310502 5.6282-5.577625 7.49945-3.720825 16.877374 3.720826 22.505574 1.8568 1.878475 29.744927 22.505574 29.744927 76.887421 0 56.245872-27.888127 76.880196-29.744927 78.751447z',
		'M656.555866 124.716281c1.8857 0 48.970395 33.899246 48.970395 124.304462 0 90.405215-47.084695 124.304462-48.970395 126.190162-7.535574 5.649874-9.414049 16.949623-3.764175 24.485198 1.8857 3.764175 7.535574 7.535574 13.185449 7.535574 3.764175 0 7.535574-1.8857 9.414049-3.764175 3.764175-1.8857 64.034318-45.198995 64.034318-154.439534s-62.155843-150.675359-64.034318-152.553834c-7.535574-5.649874-18.835323-3.764175-22.599498 3.764175-5.657099 7.528349-3.7714 18.828098 3.764175 24.477972z',
		'M712.722265 48.457427c-7.82457-3.785849-17.599865-1.892925-23.459262 5.678774-5.866622 7.571699-3.908673 18.922022 3.908673 22.707871 1.957949 1.892925 70.385008 47.301442 70.385008 172.183896 0 122.98953-66.476336 170.290972-70.385008 172.183897-7.82457 5.678774-9.775294 17.029097-3.908673 24.600796 3.908673 3.785849 9.775294 7.571699 13.683967 7.571698s7.82457-1.892925 11.733243-3.785849c1.957949-1.892925 84.0762-58.65899 84.076201-200.563317-0.007225-143.811701-82.125476-196.791917-86.034149-200.577766z',
	];

	/* 网络状态 → 图标配色（与 CELLULAR_UI 同源语义） */
	var TOWER_COLORS = {
		full: 'var(--mt5700-green)',
		strong: 'var(--mt5700-cyan)',
		medium: 'var(--mt5700-amber)',
		weak: 'var(--mt5700-danger)',
		none: 'var(--mt5700-text-muted)',
		searching: 'var(--mt5700-cyan)',
		connecting: 'var(--mt5700-accent)',
		disconnected: 'var(--mt5700-text-muted)',
		error: 'var(--mt5700-danger)',
		airplane: 'var(--mt5700-text-secondary)',
		'no-modem': 'var(--mt5700-text-muted)'
	};

	/* HTML 转义：凡是要拼进 innerHTML 的动态文本（模组 AT 上报、运营商名、
	 * APN、网卡名等）必须先过这里。模组/基站侧或用户配置的字符串可能含
	 * `<` `>` `"`，直接拼接会被注入脚本（XSS）。E()/api.table 走文本节点
	 * 天然安全，只有手写 innerHTML 的这几处需要显式转义。 */
	function esc(v) {
		return String(v == null ? '' : v)
			.replace(/&/g, '&amp;')
			.replace(/</g, '&lt;')
			.replace(/>/g, '&gt;')
			.replace(/"/g, '&quot;')
			.replace(/'/g, '&#39;');
	}

return L.view.extend({
		/* 自定义 DOM 页面（非 CBI Map）：禁用 LuCI 默认底栏，避免遮挡卡片并防止误触全局 UCI 应用 */
		handleSave: null,
		handleSaveApply: null,
		handleReset: null,
	render: function () {
		var page = Mt5700.page('MT5700 设备状态', '5G 蜂窝网络 · 射频链路与硬件遥测', 'network_status', '在线');
		var body = page._body;

		// 页面状态聚合（纯设备真实数据，未获取前严禁硬编码伪造）
		var state = {
			cell: {
				mcc: '', mnc: '', lac: '', cid: '', channel: '', pci: '',
				rsrp: null, rsrq: null, sinr: null, sysMode: ''
			},
			diag: { reg: null, tx: null, nrTx: [], endc: null, addrs: [] },
			secondaryNR: [],
			secondaryLTE: [],
			rawHfreq: [],
			hfreqSuccess: null,
			secondarySuccess: null,
			/* 辅站查询的 AT 终止状态（区分传输成功与 AT 命令实际结果，issue #39） */
			secondaryATStatus: { monssc: null, cascell: null },
			caStatus: {
				state: 'pending', // 'pending' | 'single' | 'ca' | 'none' | 'error' | 'expired'
				lastSuccessTime: 0
			},
			/* SSB 波束遥测（AT^NRSSBID?，手册 13.28）：只存真实上报，无效值一律 null */
			ssb: {
				ok: false,          // 命令是否成功且解析出结构
				queried: false,     // 是否至少查询过一次
				lastSuccessTime: 0,
				pci: null,
				beams: [null, null, null, null, null, null, null, null]
			},
			carriers: [],
			rtDown: 0,
			rtUp: 0,
			// 本次使用量（由设备侧累计并返回，页面刷新不失效；默认内存、可选落盘）
			usage: null,
			ambrDown: 0,
			ambrUp: 0,
			networkStatus: '检测中...',
			/* 功能模式（AT+CFUN?）：0/4 = 射频关闭（飞行模式），1 = 全功能；null = 尚未读取 */
			cfun: null,
			operator: '读取中...',
			apn: '',
			pdpType: '',
			apnCid: '',
			simStatus: '检测中...',
			deviceInterface: '',
			flow: {
				currentConnectTime: ''
			},
			temps: null,
			dhcpv4: { ipv4Address: '', gateway: '', primaryDNS: '', secondaryDNS: '' },
			dhcpv6: { ipv6Address: '' },
			mcs: { dlMod: '', ulMod: '', dlMcs: null, ulMcs: null, dlCw: null, ulCw: null, tm: '' },
			modemInfo: { manufacturer: '', model: '', fw: '', imei: '', imsi: '', iccid: '' },
			// 签约速率（Session-AMBR，来自 AT+C5GQOSRDP=1）
			subRate: null,
			/* QoS 等级（5QI / QCI，来自 AT+C5GQOSRDP=<数据 CID>；取不到为 null） */
			qos: null,
			dataBearer: null
		};


		// 信号趋势历史数据 (最多保留 30 个真实采样点，绝不伪造基线)
		var sigHistory = [];
		var MAX_SIG_POINTS = 30;
		// 图表可见序列开关（点选图例切换）与显示范围（点数）
		var chartSeries = { rsrp: true, sinr: true, rsrq: true };
		var chartRange = MAX_SIG_POINTS;
		// 三条曲线的配色（Soft-Anime 调色）
		var CHART_COLORS = { rsrp: '#38bdf8', sinr: '#10b981', rsrq: '#c084fc' };

		// 当前选中的趋势点（按时间戳记录，重绘后据此恢复常显的悬浮卡）
		var trendHoverTime = null;

		/* 收起信号趋势悬浮卡：触摸点选后常显，点图表外或再次点选同一点时收起 */
		function hideTrendHover() {
			var layer = document.getElementById('mt-trend-hover-layer');
			if (layer) layer.style.display = 'none';
			trendHoverTime = null;
		}

		// 流量趋势微型火花线数据（初始为真实空/0采样点，绝不伪造随机数）
		var SPARK_POINTS = 12;
		function zeroSparkSeries() {
			var a = [];
			for (var i = 0; i < SPARK_POINTS; i++) a.push(0);
			return a;
		}
		var sparkDown = zeroSparkSeries();
		var sparkUp = zeroSparkSeries();
		/* 火花线数据当前所属的统计来源：切源时必须整体换源，
		 * 不能把两套计数器的历史采样点混在一张图里。 */
		var sparkSource = null;

		// DOM 根容器
		var layout = E('div', { 'class': 'mt-anime-container' });
		body.appendChild(layout);

		/* ==========================================================================
		   1. 顶部 3 大核心状态卡片 (3 Primary Stat Cards Grid)
		   ========================================================================== */
		var statGrid = E('div', { 'class': 'mt-stat-grid' });
		layout.appendChild(statGrid);

		// ---------------- Card 1: 信号强度 ----------------
		var cardSig = E('div', { 'class': 'mt-card' }, [
			E('div', { 'class': 'mt-card-head' }, [
				E('div', { 'class': 'mt-card-title' }, [
					svgIcon('signal'),
					E('span', {}, '信号强度')
				]),
				E('span', { 'class': 'mt-pill-tag', 'id': 'sig-rat-tag' }, '—')
			]),
			E('div', { 'class': 'mt-sig-main-row' }, [
				E('div', { 'class': 'mt-sig-val-group' }, [
					E('div', { 'class': 'mt-sig-num-line' }, [
						E('span', { 'class': 'mt-sig-large-num', 'id': 'sig-rsrp-display' }, '-'),
						E('span', { 'class': 'mt-sig-unit' }, 'dBm')
					]),
					E('div', { 'class': 'mt-sig-quality-pill', 'id': 'sig-quality-pill', 'style': 'background:var(--mt5700-green-pale); color:var(--mt5700-green);' }, [
						E('span', { 'class': 'mt-beacon-dot' }),
						E('span', { 'id': 'sig-quality-text' }, '检测中...')
					])
				]),
				E('div', { 'class': 'mt-sig-cellular-box', 'id': 'sig-cellular-box' }, [
					Mt5700.cellularSignal()
				])
			]),
			E('div', { 'class': 'mt-sig-sub-metrics' }, [
				E('div', { 'class': 'mt-sub-metric-item' }, [
					E('span', { 'class': 'mt-sub-metric-label' }, 'RSRP'),
					E('span', { 'class': 'mt-sub-metric-val', 'id': 'sig-sub-rsrp' }, '-')
				]),
				E('div', { 'class': 'mt-sub-metric-item' }, [
					E('span', { 'class': 'mt-sub-metric-label' }, 'RSRQ'),
					E('span', { 'class': 'mt-sub-metric-val', 'id': 'sig-sub-rsrq' }, '-')
				]),
				E('div', { 'class': 'mt-sub-metric-item' }, [
					E('span', { 'class': 'mt-sub-metric-label' }, 'SINR'),
					E('span', { 'class': 'mt-sub-metric-val', 'id': 'sig-sub-sinr' }, '-')
				])
			]),
			/* SSB 波束电平矩阵：8 个波束的实测 RSRP(dBm)，取自 AT^NRSSBID? */
			buildSsbMatrix()
		]);
		statGrid.appendChild(cardSig);

		// ---------------- Card 2: 网络状态 ----------------
		var cardNet = E('div', { 'class': 'mt-card' }, [
			E('div', { 'class': 'mt-card-head' }, [
				E('div', { 'class': 'mt-card-title' }, [
					svgIcon('globe'),
					E('span', {}, '网络状态')
				]),
				E('span', { 'class': 'mt-pill-tag', 'id': 'net-status-pill', 'data-status': 'init', 'style': 'background:var(--mt5700-cyan-pale); color:var(--mt5700-cyan);' }, [
					E('span', { 'class': 'mt-beacon-dot' }),
					E('span', { 'id': 'net-status-text' }, '检测中...')
				])
			]),
			/* 链路拓扑：SIM 卡 → 蜂窝基站 → 数据网络。
			   三个节点与下方信息格全部取自既有 state（无新增接口、无新增命令）。 */
			E('div', { 'class': 'mt-net-flow' }, [
				E('div', { 'class': 'mt-net-node' }, [
					E('div', { 'class': 'mt-net-node-icon' }, [svgIcon('sim')]),
					E('span', { 'class': 'mt-net-node-title' }, 'SIM 卡'),
					E('span', { 'class': 'mt-net-node-sub', 'id': 'net-node-sim' }, '读取中...')
				]),
				netFlowLink(),
				E('div', { 'class': 'mt-net-node' }, [
					E('div', { 'class': 'mt-net-node-icon tower' }, [createCellularTowerSvg(40)]),
					E('span', { 'class': 'mt-net-node-title', 'id': 'net-node-tower-title' }, '蜂窝基站'),
					E('span', { 'class': 'mt-net-node-sub', 'id': 'net-node-band' }, '读取中...')
				]),
				netFlowLink(),
				E('div', { 'class': 'mt-net-node' }, [
					E('div', { 'class': 'mt-net-node-icon' }, [svgIcon('internet')]),
					E('span', { 'class': 'mt-net-node-title' }, '数据网络'),
					E('span', { 'class': 'mt-net-node-sub', 'id': 'net-node-stack' }, '读取中...')
				])
			]),
			E('div', { 'class': 'mt-net-info-grid' }, [
				netInfoCell('sim', '运营商', 'net-val-operator', '读取中...'),
				netInfoCell('bars', '网络类型', 'net-val-rat', '读取中...'),
				netInfoCell('band', '频段', 'net-val-band', '读取中...'),
				netInfoCell('layers', 'CA 状态', 'net-val-ca', '单载波'),
				netInfoCell('ip', 'IP 地址', 'net-val-ip', '读取中...'),
				netInfoCell('ipv6', 'IPv6 地址', 'net-val-ipv6', '—')
			])
		]);
		statGrid.appendChild(cardNet);

		// ---------------- Card 3: 流量统计 ----------------
		var cardTraffic = E('div', { 'class': 'mt-card' }, [
			E('div', { 'class': 'mt-card-head' }, [
				E('div', { 'class': 'mt-card-title' }, [
					svgIcon('activity'),
					E('span', {}, '流量统计')
				]),
				E('span', { 'class': 'mt-pill-tag' }, [
					E('span', { 'class': 'mt-beacon-dot' }),
					E('span', { 'id': 'traffic-source-tag' }, '实时 · 物理网卡')
				])
			]),
			E('div', { 'class': 'mt-traffic-rows' }, [
				// 下行
				E('div', { 'class': 'mt-traffic-item' }, [
					E('div', { 'class': 'mt-traffic-left' }, [
						E('div', { 'class': 'mt-traffic-icon dl' }, '↓'),
						E('div', { 'class': 'mt-traffic-details' }, [
							E('span', { 'class': 'mt-traffic-label' }, '下行速率'),
							E('span', { 'class': 'mt-traffic-val', 'id': 'traffic-dl-val' }, '0 B/s')
						])
					]),
					E('div', { 'class': 'mt-traffic-chart-mini', 'id': 'spark-dl-box',
						'title': '下行速率趋势 · 来源：物理网卡' })
				]),
				// 上行
				E('div', { 'class': 'mt-traffic-item' }, [
					E('div', { 'class': 'mt-traffic-left' }, [
						E('div', { 'class': 'mt-traffic-icon ul' }, '↑'),
						E('div', { 'class': 'mt-traffic-details' }, [
							E('span', { 'class': 'mt-traffic-label' }, '上行速率'),
							E('span', { 'class': 'mt-traffic-val', 'id': 'traffic-ul-val' }, '0 B/s')
						])
					]),
					E('div', { 'class': 'mt-traffic-chart-mini', 'id': 'spark-ul-box',
						'title': '上行速率趋势 · 来源：物理网卡' })
				])
			]),
			// 本次使用量（后端常驻统计：页面关闭/刷新都不影响；可选持久化、可自动清零）
			E('div', { 'class': 'mt-traffic-usage' }, [
				E('div', { 'class': 'mt-usage-head' }, [
					E('span', { 'class': 'mt-usage-title' }, '本次使用量'),
					E('div', { 'class': 'mt-usage-actions' }, [
						/* 时间源提示：NTP 不可达时才显示（后端回退设备时钟，日期可能不准） */
						E('span', { 'class': 'mt-usage-clock', 'id': 'usage-clock', 'style': 'display:none;' }),
						E('button', {
							'class': 'mt-usage-btn', 'id': 'usage-persist', 'type': 'button',
							'title': '开启后：使用量写入闪存，重启后依然保留（约每 10 分钟写一次）',
							'click': toggleUsagePersist
						}, '持久化'),
						E('button', {
							'class': 'mt-usage-btn danger', 'id': 'usage-reset', 'type': 'button',
							'title': '清零本次使用量（同时清空闪存里的记录文件）', 'click': resetUsage
						}, '清零')
					])
				]),
				E('div', { 'class': 'mt-usage-grid' }, [
					E('div', { 'class': 'mt-usage-cell' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '下行'),
						E('span', { 'class': 'mt-usage-val', 'id': 'usage-dl' }, '0 B')
					]),
					E('div', { 'class': 'mt-usage-cell' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '上行'),
						E('span', { 'class': 'mt-usage-val', 'id': 'usage-ul' }, '0 B')
					]),
					E('div', { 'class': 'mt-usage-cell' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '合计'),
						E('span', { 'class': 'mt-usage-val total', 'id': 'usage-total' }, '0 B')
					]),
					E('div', { 'class': 'mt-usage-cell' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '累计时长'),
						E('span', { 'class': 'mt-usage-val', 'id': 'usage-dur' }, '00:00:00')
					]),
					E('div', { 'class': 'mt-usage-cell wide' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '峰值速率'),
						E('span', { 'class': 'mt-usage-val', 'id': 'usage-peak' }, '↓0 B/s · ↑0 B/s')
					]),
				E('div', { 'class': 'mt-usage-cell wide auto source' }, [
					E('span', { 'class': 'mt-usage-lbl' }, '统计来源'),
					E('span', { 'class': 'mt-usage-auto' }, [
						E('select', {
							'class': 'mt-usage-source', 'id': 'usage-source',
							'title': '物理网卡：自动识别 WAN 区域模组网口，直读 sysfs 计数器，零 AT 负担；模组 AT：AT^DSFLOWQRY 上报的 DS 累计流量（2 秒粒度）',
							'change': setUsageSource
						}, [
							E('option', { 'value': 'netdev' }, '物理网卡'),
							E('option', { 'value': 'modem' }, '模组 AT')
						]),
						E('span', { 'class': 'mt-usage-unit mt-usage-source-hint', 'id': 'usage-source-hint' }, '')
					])
				]),
					E('div', { 'class': 'mt-usage-cell wide auto' }, [
						E('span', { 'class': 'mt-usage-lbl' }, '每月清零'),
						E('span', { 'class': 'mt-usage-auto' }, [
							E('input', {
								'class': 'mt-usage-days', 'id': 'usage-days', 'type': 'number',
								'min': '1', 'max': '31', 'step': '1', 'value': '1',
								'title': '每月几号自动清零（1~31 号）；31 号这类小月没有的日子，按当月最后一天清零'
							}),
							E('span', { 'class': 'mt-usage-unit' }, '号'),
							E('button', {
								'class': 'mt-usage-btn', 'id': 'usage-days-save', 'type': 'button',
								'title': '保存每月清零日（写入配置，重启后仍生效）',
								'click': saveUsageResetDay
							}, '保存')
						])
					])
				])
			])
		]);
		statGrid.appendChild(cardTraffic);

		/* ==========================================================================
		   2. 中部双列布局 (Tab 详情面板 + 实时信号趋势)
		   ========================================================================== */
		var midGrid = E('div', { 'class': 'mt-mid-grid' });
		layout.appendChild(midGrid);

		// ---------------- 左侧: 多 Tab 详情卡片 ----------------
		var tabCard = E('div', { 'class': 'mt-card' });
		var tabHeader = E('div', { 'class': 'mt-tab-header' });
		var tabButtons = [
			{ id: 'tab-net', title: '网络信息' },
			{ id: 'tab-dev', title: '设备信息' },
			{ id: 'tab-sim', title: 'SIM 卡信息' },
			{ id: 'tab-apn', title: 'APN 信息' }
		];
		var tabPanes = {};

		tabButtons.forEach(function (t, idx) {
			var btn = E('button', {
				'class': 'mt-tab-btn' + (idx === 0 ? ' active' : ''),
				'click': function () {
					for (var k in tabPanes) {
						tabPanes[k].style.display = 'none';
					}
					tabHeader.querySelectorAll('.mt-tab-btn').forEach(function (b) { b.classList.remove('active'); });
					tabPanes[t.id].style.display = 'block';
					btn.classList.add('active');
				}
			}, t.title);
			tabHeader.appendChild(btn);

			var pane = E('div', { 'id': t.id, 'class': 'mt-tab-pane', 'style': idx === 0 ? '' : 'display:none;' });
			tabPanes[t.id] = pane;
		});

		tabCard.appendChild(tabHeader);
		for (var k in tabPanes) {
			tabCard.appendChild(tabPanes[k]);
		}
		midGrid.appendChild(tabCard);

		// ---------------- 右侧: 信号趋势图表 ----------------
		/* 图例开关：点按钮切换对应曲线的显隐 */
		function makeLegendToggle(key, label, dashed) {
			var color = CHART_COLORS[key];
			var lineStyle = dashed
				? 'background:repeating-linear-gradient(90deg,' + color + ' 0 4px,transparent 4px 7px);'
				: 'background:' + color + ';';
			var chip = E('button', {
				'type': 'button',
				'class': 'mt-legend-item mt-legend-btn' + (chartSeries[key] ? ' active' : ''),
				'style': 'color:' + color + ';',
				'click': function () {
					chartSeries[key] = !chartSeries[key];
					chip.classList.toggle('active', chartSeries[key]);
					renderSignalTrendChart();
				}
			}, [
				E('span', { 'class': 'mt-legend-line', 'style': lineStyle }),
				E('span', {}, label)
			]);
			return chip;
		}

		/* 显示范围：最近 15 点 / 全部 30 点 */
		function makeRangeButton(points, label) {
			return E('button', {
				'type': 'button',
				'class': 'mt-range-btn' + (chartRange === points ? ' active' : ''),
				'data-points': String(points),
				'click': function () {
					chartRange = points;
					var all = document.querySelectorAll('.mt-range-btn');
					for (var i = 0; i < all.length; i++) {
						all[i].classList.toggle('active', Number(all[i].getAttribute('data-points')) === points);
					}
					renderSignalTrendChart();
				}
			}, label);
		}

		var chartCard = E('div', { 'class': 'mt-card mt-chart-card' }, [
			E('div', { 'class': 'mt-chart-head' }, [
				E('div', { 'class': 'mt-card-title' }, [
					svgIcon('trend'),
					E('span', {}, '信号趋势')
				]),
				E('div', { 'class': 'mt-chart-controls' }, [
					E('div', { 'class': 'mt-chart-legend' }, [
						makeLegendToggle('rsrp', 'RSRP', false),
						makeLegendToggle('sinr', 'SINR', false),
						makeLegendToggle('rsrq', 'RSRQ', true)
					]),
					E('div', { 'class': 'mt-chart-range', 'title': '显示最近多少个采样点' }, [
						makeRangeButton(15, '15点'),
						makeRangeButton(30, '30点')
					])
				])
			]),
			E('div', { 'class': 'mt-chart-readout', 'id': 'sig-trend-readout' }),
			E('div', { 'class': 'mt-chart-svg-box', 'id': 'sig-trend-chart-box' })
		]);
		midGrid.appendChild(chartCard);

		/* 点击/触摸图表以外的区域时收起趋势悬浮卡；离开本页时摘除，避免反复进出累积 */
		var onDocPointerDown = function (ev) {
			var b = document.getElementById('sig-trend-chart-box');
			if (b && !b.contains(ev.target)) hideTrendHover();
		};
		document.addEventListener('pointerdown', onDocPointerDown, true);
		Ui.onLeave(function () {
			document.removeEventListener('pointerdown', onDocPointerDown, true);
		});

		/* ==========================================================================
		   3. 底部折叠面板: 高级遥测与硬件诊断 (保留原有全量数据)
		   ========================================================================== */
		var accordionWrap = E('div');
		layout.appendChild(accordionWrap);

		var accordionContent = E('div', { 'class': 'mt-accordion-content', 'style': 'display:none;' });
		var accordionArrow = E('span', { 'style': 'transition:transform 0.25s ease; font-size:12px;' }, '▼');

		var accordionToggle = E('div', {
			'class': 'mt-accordion-toggle',
			'click': function () {
				var shown = accordionContent.style.display !== 'none';
				accordionContent.style.display = shown ? 'none' : 'flex';
				accordionArrow.style.transform = shown ? 'rotate(0deg)' : 'rotate(180deg)';
			}
		}, [
			E('div', { 'style': 'display:flex; align-items:center; gap:8px;' }, [
				E('span', { 'style': 'font-size:16px;' }, '⚙️'),
				E('span', {}, '高级遥测与硬件诊断 (载波聚合 · 芯片温度 · 深度诊断 · 星座图)')
			]),
			accordionArrow
		]);

		accordionWrap.appendChild(accordionToggle);
		accordionWrap.appendChild(accordionContent);

		// 折叠面板内部: 载波聚合 + 模组芯片温度
		var rowAdv1 = E('div', { 'class': 'mt-mid-grid' });
		accordionContent.appendChild(rowAdv1);

		var carrierCard = Mt5700.card('载波聚合 (Carrier Aggregation)', '当前活动物理分量波与频段分布');
		var carrierBox = E('div');
		carrierCard._body.appendChild(carrierBox);
		rowAdv1.appendChild(carrierCard);

		var tempBadge = E('span');
		var tempCard = Mt5700.card('模组芯片温度矩阵', '12 通道芯片结温（手册 17.1.1）', tempBadge);
		var tempBody = E('div');
		tempCard._body.appendChild(tempBody);
		rowAdv1.appendChild(tempCard);

		// 折叠面板内部: 深度诊断 + 调制方式空间流
		var rowAdv2 = E('div', { 'class': 'mt-mid-grid' });
		accordionContent.appendChild(rowAdv2);

		var diagCard = Mt5700.card('深度网络诊断', 'ENDC 双连接 · 5GC 核心网注册 · 发射功率');
		var diagBox = E('div');
		diagCard._body.appendChild(diagBox);
		rowAdv2.appendChild(diagCard);

		var mcsCard = Mt5700.card('调制方式与空间流', '上/下行 MCS · QAM 星座图与 MIMO 空间流');
		var mcsBody = E('div');
		mcsCard._body.appendChild(mcsBody);
		rowAdv2.appendChild(mcsCard);

		// 立即挂载高级遥测四大面板的初始视图
		renderCarriersAdv();
		renderTempAdv();
		renderDiagAdv();
		renderMcsAdv();

		/* ==========================================================================
		   4. 辅助渲染器与 SVG 构造函数
		   ========================================================================== */

		function svgIcon(name) {
			/* 图标改由全局 Icon Manager 提供：普通模式返回逐字保留的原 12 个
			 * 内联图元（st-* 表，stroke 2、24×24，视觉零变化），极简模式返回
			 * 重新绘制的 MD3 图元。data-mt-icon 让模式切换时只重绘内部图元。 */
			if (window.AtIcons && typeof window.AtIcons.build === 'function') {
				var icon = window.AtIcons.build('st-' + name, { className: 'mt-card-title-icon' });
				if (icon) return icon;
			}

			/* 兜底：Icon Manager 未就绪时沿用原有内联生成，图标绝不缺失 */
			var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
			svg.setAttribute('class', 'mt-card-title-icon');
			svg.setAttribute('viewBox', '0 0 24 24');
			svg.setAttribute('fill', 'none');
			svg.setAttribute('stroke', 'currentColor');
			svg.setAttribute('stroke-width', '2');
			svg.setAttribute('stroke-linecap', 'round');
			svg.setAttribute('stroke-linejoin', 'round');

			if (name === 'signal') {
				svg.innerHTML = '<path d="M2 20h20M6 16v4M10 12v8M14 8v12M18 4v16"/>';
			} else if (name === 'globe') {
				svg.innerHTML = '<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>';
			} else if (name === 'activity') {
				svg.innerHTML = '<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>';
			} else if (name === 'trend') {
				svg.innerHTML = '<polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/>';
			} else if (name === 'bars') {
				svg.innerHTML = '<path d="M4 20v-4M9 20v-8M14 20v-13M19 20v-17"/>';
			} else if (name === 'sim') {
				svg.innerHTML = '<rect x="3" y="3" width="18" height="18" rx="3.5"/><rect x="8.5" y="8.5" width="7" height="7" rx="1.2"/><path d="M12 3v3M12 18v3"/>';
			} else if (name === 'band') {
				svg.innerHTML = '<path d="M12 21V9"/><path d="M8.6 12.6a5 5 0 0 1 6.8 0"/><path d="M5.4 9.2a9.6 9.6 0 0 1 13.2 0"/>';
			} else if (name === 'layers') {
				svg.innerHTML = '<path d="M12 3 3 8l9 5 9-5-9-5z"/><path d="m3 13 9 5 9-5"/>';
			} else if (name === 'internet') {
				svg.innerHTML = '<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3a14 14 0 0 1 0 18 14 14 0 0 1 0-18z"/>';
			} else if (name === 'ip') {
				svg.innerHTML = '<path d="M9.5 15.5H7a3.5 3.5 0 0 1 0-7h2.5"/><path d="M14.5 8.5H17a3.5 3.5 0 0 1 0 7h-2.5"/><path d="M8.5 12h7"/>';
			} else if (name === 'ipv6') {
				svg.innerHTML = '<circle cx="12" cy="12" r="3"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4M5 5l2.8 2.8M16.2 16.2 19 19M19 5l-2.8 2.8M7.8 16.2 5 19"/>';
			} else if (name === 'beam') {
				/* 三条由一点发散的射线 + 源点，对应 SSB 波束扫描 */
				svg.innerHTML = '<circle cx="12" cy="20" r="1.6"/><path d="M12 18.4 5.5 5.5"/><path d="M12 18.4V4"/><path d="M12 18.4 18.5 5.5"/>';
			}
			return svg;
		}

		function createCellularTowerSvg(size) {
			var px = size || 72;
			var wrap = E('div', { 'class': 'mt-tower-svg-box' });
			/* 极简模式：不注入 1024×1024 复杂广播塔路径，改用轻量塔形线性图标
			 * （振子圆点 + 塔身横担 + 信号波弧），保留节点语义与低渲染开销。 */
			if (window.AtUimode && typeof window.AtUimode.current === 'function'
				&& window.AtUimode.current() === 'minimal') {
				/* 极简基站专用塔形 SVG：振子圆点 + 双横担塔身 + 左右对称信号波弧，
				 * 不再借用 op-cell 六边形（裸六边形圆点像螺母，也不像基站塔）。 */
				wrap.innerHTML = '<svg class="mt-minimal-tower-svg" viewBox="0 0 24 24" width="' + px + '" height="' + px
					+ '" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
					+ '<circle cx="12" cy="7.2" r="1.9"/>'
					+ '<path d="M10.4 9.5 8.2 21M13.6 9.5l2.2 11.5M9.3 14.2h5.4M8.7 17.6h6.6"/>'
					+ '<path d="M6.8 4.9a4.6 4.6 0 0 0 0 4.6M4.2 2.8a8.2 8.2 0 0 0 0 8.8"/>'
					+ '<path d="M17.2 4.9a4.6 4.6 0 0 1 0 4.6M19.8 2.8a8.2 8.2 0 0 1 0 8.8"/>'
					+ '</svg>';
				return wrap;
			}
			var svg = '<svg viewBox="0 0 1024 1024" width="' + px + '" height="' + px + '" fill="currentColor" aria-hidden="true">';
			for (var i = 0; i < BROADCAST_TOWER_PATHS.length; i++) {
				svg += '<path d="' + BROADCAST_TOWER_PATHS[i] + '"></path>';
			}
			svg += '</svg>';
			wrap.innerHTML = svg;
			return wrap;
		}

		/* ==========================================================================
		   SSB 波束电平（AT^NRSSBID?，手册 13.28 / PDF 第 378~381 页）
		   --------------------------------------------------------------------------
		   模组逐 SSB 上报服务小区 8 个波束的 Beam 测量结果（RSRP，单位 dBm）。
		   上报顺序不保证按 ID 升序，parseNRSSBID 已按 ID 归位到数组下标，此处只负责渲染。
		   无效值（SSB ID 0xFF / RSRP 0x7FFF）在解析层已置为 null，
		   这里一律显示「—」+「无信号」，绝不拿 0 或 -140 之类的假数占位。
		   ========================================================================== */

		/*
		 * 波束电平分级：比 SIGNAL_TIERS（4 档）更细，共 5 档。
		 * 单独一张表，不动 SIGNAL_TIERS —— 后者服务趋势图背景分区且有单测依赖。
		 * 「弱」与「无信号」必须一眼可辨：弱是橙色实心，无信号是灰色虚线且显示「—」。
		 */
		var SSB_TIERS = [
			{ label: '优', min: -80, max: 0, color: '#10b981' },
			{ label: '良', min: -90, max: -80, color: '#38bdf8' },
			{ label: '中', min: -100, max: -90, color: '#eab308' },
			{ label: '弱', min: -110, max: -100, color: '#f97316' },
			{ label: '差', min: -156, max: -110, color: '#ef4444' }
		];

		/* RSRP(dBm) → 波束档位；无测量值返回 null（不是返回最低档） */
		function ssbTierOf(rsrp) {
			if (rsrp === null || rsrp === undefined || rsrp === '' || isNaN(rsrp)) return null;
			var v = Number(rsrp);
			for (var i = 0; i < SSB_TIERS.length; i++) {
				if (v >= SSB_TIERS[i].min && v < SSB_TIERS[i].max) return SSB_TIERS[i];
			}
			return null;
		}

		/* 单个波束格子：上排「SSB n」+ 实测 dBm，下排色点 + 档位名 */
		function ssbCell(idx) {
			return E('div', { 'class': 'mt-ssb-cell', 'data-ssb': String(idx), 'data-state': 'none' }, [
				E('div', { 'class': 'mt-ssb-cell-top' }, [
					E('span', { 'class': 'mt-ssb-id' }, 'SSB ' + idx),
					E('span', { 'class': 'mt-ssb-val', 'id': 'ssb-val-' + idx }, '—')
				]),
				E('div', { 'class': 'mt-ssb-cell-bot' }, [
					E('i', { 'class': 'mt-ssb-dot' }),
					E('span', { 'class': 'mt-ssb-tier', 'id': 'ssb-tier-' + idx }, '无信号')
				])
			]);
		}

		function buildSsbMatrix() {
			var cells = [];
			for (var i = 0; i < 8; i++) cells.push(ssbCell(i));
			return E('div', { 'class': 'mt-ssb-panel' }, [
				E('div', { 'class': 'mt-ssb-head' }, [
					svgIcon('beam'),
					E('span', { 'class': 'mt-ssb-title' }, 'SSB 波束电平'),
					E('span', { 'class': 'mt-ssb-summary', 'id': 'ssb-summary' }, '读取中...')
				]),
				E('div', { 'class': 'mt-ssb-grid' }, cells)
			]);
		}

		/*
		 * 按 state.ssb 的真实上报刷新矩阵：
		 *   · 有值 → 显示「-63 dBm」+ 档位色点（优 / 良 / 中 / 弱 / 差）
		 *   · 无值 → 显示「—」+「无信号」，灰色虚线弱化，与弱信号明显区分
		 *   · 最强波束额外标注 data-best，纯由实测 RSRP 比较得出，不猜测“主用”
		 */
		function refreshSsbMatrix() {
			var grid = document.querySelector('.mt-ssb-grid');
			if (!grid) return;
			var ssb = state.ssb;
			var radioOff = (typeof isModemOffline === 'function' && isModemOffline())
				|| (typeof isFlightMode === 'function' && isFlightMode());
			if (radioOff) {
				for (var r = 0; r < 8; r++) {
					var rcell = grid.children[r];
					if (!rcell) continue;
					var rval = document.getElementById('ssb-val-' + r);
					var rtier = document.getElementById('ssb-tier-' + r);
					rcell.setAttribute('data-state', 'none');
					rcell.setAttribute('data-best', '0');
					if (rcell.style && typeof rcell.style.removeProperty === 'function') rcell.style.removeProperty('--ssb-color');
					if (rval) rval.textContent = '—';
					if (rtier) rtier.textContent = isModemOffline() ? '无模组' : '射频关闭';
				}
				var rsum = document.getElementById('ssb-summary');
				if (rsum) {
					rsum.textContent = isModemOffline() ? '未检测到模组' : '飞行模式 · 射频已关闭';
					rsum.removeAttribute('title');
				}
				return;
			}
			var beams = (ssb && ssb.beams) || [];
			var measured = 0;
			var bestIdx = -1;
			var bestVal = null;
			for (var i = 0; i < 8; i++) {
				var bv = (beams[i] === undefined) ? null : beams[i];
				if (bv === null || bv === undefined) continue;
				measured++;
				if (bestVal === null || bv > bestVal) { bestVal = bv; bestIdx = i; }
			}
			for (var k = 0; k < 8; k++) {
				var cell = grid.children[k];
				if (!cell) continue;
				var valEl = document.getElementById('ssb-val-' + k);
				var tierEl = document.getElementById('ssb-tier-' + k);
				var val = (beams[k] === undefined) ? null : beams[k];
				var tier = ssbTierOf(val);
				if (tier === null) {
					cell.setAttribute('data-state', 'none');
					cell.style.removeProperty('--ssb-color');
					if (valEl) valEl.textContent = '—';
					if (tierEl) tierEl.textContent = '无信号';
				} else {
					cell.setAttribute('data-state', 'ok');
					cell.style.setProperty('--ssb-color', tier.color);
					if (valEl) valEl.textContent = val + ' dBm';
					if (tierEl) tierEl.textContent = tier.label;
				}
				cell.setAttribute('data-best', (k === bestIdx) ? '1' : '0');
			}
			var summary = document.getElementById('ssb-summary');
			if (summary) {
				if (!ssb || !ssb.queried) summary.textContent = '读取中...';
				else if (!ssb.ok) summary.textContent = '未上报';
				else if (measured === 0) summary.textContent = '网侧未配置测量';
				else summary.textContent = '实测 ' + measured + '/8 · 最强 SSB ' + bestIdx;
				if (measured > 0) {
					summary.setAttribute('title',
						'服务小区 PCI ' + (ssb.pci == null ? '—' : ssb.pci) +
						' · 最强波束 SSB ' + bestIdx + ' = ' + bestVal + ' dBm');
				}
			}
		}


		/* 拓扑连线：两端圆点 + 中间虚线 */
		function netFlowLink() {
			return E('div', { 'class': 'mt-net-link' }, [
				E('span', { 'class': 'mt-net-link-dot' }),
				E('span', { 'class': 'mt-net-link-line' }),
				E('span', { 'class': 'mt-net-link-dot' })
			]);
		}

		/* 网络状态卡信息格：图标 + 标签 + 取值（id 与原实现保持一致） */
		function netInfoCell(icon, label, id, placeholder) {
			return E('div', { 'class': 'mt-net-info-cell' }, [
				E('span', { 'class': 'mt-net-ico' }, [svgIcon(icon)]),
				E('div', { 'class': 'mt-net-info-txt' }, [
					E('span', { 'class': 'mt-net-lbl' }, label),
					E('span', { 'class': 'mt-net-val', 'id': id }, placeholder)
				])
			]);
		}

		function renderMiniSparkline(targetId, data, color) {
			var box = document.getElementById(targetId);
			if (!box) return;
			var minV = Math.min.apply(null, data);
			var maxV = Math.max.apply(null, data);
			var range = (maxV - minV) || 1;
			var pts = [];
			var w = 100, h = 36;
			for (var i = 0; i < data.length; i++) {
				var x = (i / (data.length - 1)) * w;
				var y = h - 6 - ((data[i] - minV) / range) * (h - 12);
				pts.push(x.toFixed(1) + ' ' + y.toFixed(1));
			}
			var pathD = 'M ' + pts.join(' L ');
			var lastPt = pts[pts.length - 1].split(' ');
			var gradId = 'spark-grad-' + targetId;

			/* 极简模式：不创建渐变 defs / 面积填充 / 脉冲圆点，只保留折线与端点 */
			if (window.AtUimode && typeof window.AtUimode.current === 'function'
				&& window.AtUimode.current() === 'minimal') {
				box.innerHTML =
					'<svg viewBox="0 0 100 36" width="90" height="32">' +
					'  <path d="' + pathD + '" fill="none" stroke="' + color + '" stroke-width="2.2" stroke-linecap="round"/>' +
					'  <circle cx="' + lastPt[0] + '" cy="' + lastPt[1] + '" r="2.5" fill="' + color + '"/>' +
					'</svg>';
				return;
			}

			box.innerHTML =
				'<svg viewBox="0 0 100 36" width="90" height="32">' +
				'  <defs>' +
				'    <linearGradient id="' + gradId + '" x1="0" y1="0" x2="0" y2="1">' +
				'      <stop offset="0%" stop-color="' + color + '" stop-opacity="0.38"/>' +
				'      <stop offset="100%" stop-color="' + color + '" stop-opacity="0.0"/>' +
				'    </linearGradient>' +
				'  </defs>' +
				'  <path d="' + pathD + ' L 100 36 L 0 36 Z" fill="url(#' + gradId + ')"/>' +
				'  <path d="' + pathD + '" fill="none" stroke="' + color + '" stroke-width="2.2" stroke-linecap="round"/>' +
				'  <circle cx="' + lastPt[0] + '" cy="' + lastPt[1] + '" r="3" fill="' + color + '" class="mt-beacon-dot"/>' +
				'</svg>';
		}

		/* ==========================================================================
		   4.1 3GPP 频段与具体频率精确格式化 (如 N41 (2565 MHz · 100MHz))
		   ========================================================================== */
		function formatBandTag(sysMode, bandNum) {
			if (!bandNum) return '';
			var isNr = (sysMode === 'NR' || sysMode === '7' || sysMode === '5G');
			var prefix = isNr ? 'N' : 'B';
			var clean = String(bandNum).replace(/^[NBnb]/, '').trim();
			return prefix + clean;
		}

		function getCarrierFreq(c) {
			if (!c) return '';
			var freqKHz = c.dlFreqKHz || c.dlFreq || 0;
			if (freqKHz > 0) {
				var mhz = freqKHz / 1000;
				return (mhz % 1 === 0 ? mhz.toFixed(0) : mhz.toFixed(2)) + ' MHz';
			}
			if (c.band) {
				var stdName = Mt5700d.bandName(c.sysMode === 'NR' ? 'NR' : 'LTE', c.band);
				var m = stdName.match(/(\d+(?:\.\d+)?\s*MHz)/);
				if (m) return m[1];
			}
			return '';
		}

		function getCarrierBw(c) {
			if (!c) return '';
			var bwKHz = c.dlBwKHz || c.bandwidth || 0;
			if (bwKHz > 0) {
				var bwMHz = bwKHz >= 1000 ? (bwKHz / 1000) : bwKHz;
				return bwMHz + 'MHz';
			}
			return '';
		}

		function formatCarrierBand(c) {
			if (!c) return '';
			var tag = formatBandTag(c.sysMode, c.band);
			var freqStr = getCarrierFreq(c);
			var bwStr = getCarrierBw(c);

			var parts = [];
			if (freqStr) parts.push(freqStr);
			if (bwStr) parts.push(bwStr);

			if (parts.length > 0) {
				return tag + ' (' + parts.join(' · ') + ')';
			}
			return tag;
		}

		function getBandCombinationStr() {
			if (state.carriers && state.carriers.length > 0) {
				var tags = [];
				for (var ci = 0; ci < state.carriers.length; ci++) {
					var bStr = formatCarrierBand(state.carriers[ci]);
					if (bStr) tags.push(bStr);
				}
				if (tags.length > 0) return tags.join(' + ');
			}
			var caSt = state.caStatus || {};
			if (caSt.state === 'pending' && (!state.cell || !state.cell.channel)) {
				return '待刷新...';
			}
			if (caSt.state === 'error' && (!state.cell || !state.cell.channel)) {
				return '未知 (待刷新)';
			}
			// 回退到主小区信道/频段（真实解析，不伪造默认频点或固定带宽）
			var c = state.cell;
			if (c.channel) {
				var isNr = (c.sysMode === 'NR' || c.sysMode === '7' || c.sysMode === '5G' || !c.sysMode);
				var prefix = isNr ? 'N' : 'B';
				var bandNum = c.band || '';
				if (!bandNum) {
					/* 与载波聚合卡片用同一套映射（Parse.bandFromArfcn），不再维护内联区间 */
					var mapped = isNr ? getBandFromNrArfcn(c.channel) : getBandFromLteArfcn(c.channel);
					bandNum = mapped || ('CH ' + c.channel);
				}
				var resTag = prefix + bandNum;
				if (c.channel && bandNum !== 'CH ' + c.channel) {
					resTag += ' (ARFCN ' + c.channel + ')';
				}
				return resTag;
			}
			return '未驻网 / 无信号';
		}

		/* ==========================================================================
		   5. 状态刷新与视图更新逻辑
		   ========================================================================== */

		/*
		 * 四格信号图标对应的品质文案与配色（与图标状态同源，避免图标和文字各说各话）
		 */
		var CELLULAR_UI = {
			full: { text: '极佳 · 满格服务', color: 'var(--mt5700-green)', bg: 'var(--mt5700-green-pale)' },
			strong: { text: '良好 · 信号稳定', color: 'var(--mt5700-cyan)', bg: 'var(--mt5700-cyan-pale)' },
			medium: { text: '一般 · 信号稍弱', color: 'var(--mt5700-amber)', bg: 'rgba(245, 158, 11, 0.15)' },
			weak: { text: '较差 · 边缘覆盖', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.15)' },
			none: { text: '无信号', color: 'var(--mt5700-text-muted)', bg: 'rgba(148, 163, 184, 0.15)' },
			searching: { text: '正在搜索网络', color: 'var(--mt5700-cyan)', bg: 'var(--mt5700-cyan-pale)' },
			connecting: { text: '正在连接网络', color: 'var(--mt5700-accent)', bg: 'var(--mt5700-accent-pale)' },
			disconnected: { text: '网络已断开', color: 'var(--mt5700-text-muted)', bg: 'rgba(148, 163, 184, 0.15)' },
			error: { text: '信号读取异常', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.15)' },
			airplane: { text: '飞行模式 · 射频已关闭', color: 'var(--mt5700-text-secondary)', bg: 'rgba(148, 163, 184, 0.18)' },
			'no-modem': { text: '未检测到模组', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.14)' }
		};

		/* 模组链路是否离线（后端在跑但未探测到 USB 模组 / AT 通道重连中）。
		 * 数据源是 ATClient 的单例状态；测试沙箱没有 Mt5700d 时安全回落 false。 */
		function isModemOffline() {
			if (state.modemOffline) return true;
			try {
				return !!(typeof Mt5700d !== 'undefined' && Mt5700d.client
					&& typeof Mt5700d.client.isModemOffline === 'function'
					&& Mt5700d.client.isModemOffline());
			} catch (e) { return false; }
		}

		/* 是否处于飞行模式 / 射频关闭：CFUN=0（最低功能）或 CFUN=4（仅飞行模式）。
		 * CFUN 由每轮 AT+CFUN? 实时读取，未读到（null）不判飞行模式。 */
		function isFlightMode() {
			var v = state.cfun;
			if (v === null || v === undefined || v === '') return false;
			var n = Number(v);
			return n === 0 || n === 4;
		}

		/*
		 * 真实数据 → 四格信号图标状态。判定优先级（顺序即语义）：
		 *   0) 未检测到模组 → no-modem；飞行模式（CFUN=0/4）→ airplane：
		 *      射频关闭时旧读数 / 空读数都不代表信号质量，必须先于 RSRP 分档判断；
		 *   1) SIM 未就绪（明确非"正常"且非"检测中"）→ disconnected
		 *   2) **已有 RSRP 读数 → 直接按电平分档**：信号本身正常时绝不显示异常，
		 *      不受 HFREQINFO / HCSQ 等辅助遥测命令偶发失败的影响；
		 *   3) 注册状态：含"未注册" → searching；"注册被拒绝"/"未知" → error；
		 *      空 / 检测中 / 等待状态 → searching；
		 *   4) 已注册但尚无读数：仅当主载波查询明确失败才 → error，
		 *      否则 → connecting（首轮采集中）。
		 */
		function computeCellularState() {
			var c = state.cell || {};
			var raw = c.rsrp;
			var rsrp = (raw !== null && raw !== undefined && raw !== '' && !isNaN(raw)) ? Number(raw) : null;
			var reg = String(state.networkStatus || '');
			var sim = String(state.simStatus || '');

			if (isModemOffline()) return 'no-modem';
			if (isFlightMode()) return 'airplane';

			if (sim !== '' && sim.indexOf('检测中') < 0 && sim.indexOf('正常') < 0) return 'disconnected';

			if (rsrp !== null) {
				if (rsrp >= -80) return 'full';
				if (rsrp >= -95) return 'strong';
				if (rsrp >= -110) return 'medium';
				if (rsrp > -140) return 'weak';
				return 'none';
			}

			if (reg.indexOf('未注册') >= 0) return 'searching';
			if (reg.indexOf('注册被拒绝') >= 0 || reg.indexOf('未知') >= 0) return 'error';
			if (reg === '' || reg.indexOf('检测中') >= 0 || reg.indexOf('等待状态') >= 0) return 'searching';

			return state.hfreqSuccess === false ? 'error' : 'connecting';
		}

		/* 制式角标短文案：NR→5G、LTE→4G、WCDMA→3G、GSM→2G。
		 * 与 Mt5700.normRat 同口径，取不到就返回空，由调用方决定占位。 */
		function ratBadgeText(sysMode) {
			var s = String(sysMode || '').toUpperCase();
			if (!s) return '';
			if (s === 'NR' || s === '7' || s === '11' || s.indexOf('NR') === 0) return '5G';
			if (s.indexOf('LTE') === 0 || s === '6') return '4G';
			if (s.indexOf('WCDMA') === 0 || s === '3') return '3G';
			if (s.indexOf('GSM') === 0 || s === '1') return '2G';
			return s;
		}

		/* 数据承载协议栈文案（AT+CGDCONT 的 <PDP_type>）；取不到就如实显示 — ，不猜测 */
		function pdpStackText() {
			var t = String(state.pdpType || '').toUpperCase();
			if (t === 'IPV4V6') return 'IPv4 / IPv6';
			if (t === 'IP') return '仅 IPv4';
			if (t === 'IPV6') return '仅 IPv6';
			return t || '—';
		}

		function renderSignalUI() {
			var c = state.cell;
			var rsrp = c.rsrp;
			var rsrq = c.rsrq;
			var sinr = c.sinr;
			var radioOff = isModemOffline() || isFlightMode();

			var elRsrp = document.getElementById('sig-rsrp-display');
			if (elRsrp) elRsrp.textContent = radioOff ? '—' : ((rsrp != null && !isNaN(rsrp)) ? rsrp : '-');

			var elSubRsrp = document.getElementById('sig-sub-rsrp');
			if (elSubRsrp) elSubRsrp.textContent = radioOff ? '—' : ((rsrp != null && !isNaN(rsrp)) ? rsrp + ' dBm' : '-');

			var elSubRsrq = document.getElementById('sig-sub-rsrq');
			if (elSubRsrq) elSubRsrq.textContent = radioOff ? '—' : ((rsrq != null && !isNaN(rsrq)) ? rsrq + ' dB' : '-');

			var elSubSinr = document.getElementById('sig-sub-sinr');
			if (elSubSinr) elSubSinr.textContent = radioOff ? '—' : ((sinr != null && !isNaN(sinr)) ? sinr + ' dB' : '-');

			/* 信号图标状态与品质文案同源判定，保证图形与文字完全一致 */
			var sigState = computeCellularState();
			var sigUI = CELLULAR_UI[sigState] || CELLULAR_UI.searching;

			var elPill = document.getElementById('sig-quality-pill');
			var elText = document.getElementById('sig-quality-text');
			if (elPill && elText) {
				elPill.style.background = sigUI.bg;
				elPill.style.color = sigUI.color;
				elText.textContent = sigUI.text;
			}

			/* 制式角标与当前驻网制式同源：NR→5G、LTE→4G，不再写死 5G
			 * （原来写死 '5G'，4G 下也显示 5G，与真实制式不符）。 */
			var elRatTag = document.getElementById('sig-rat-tag');
			if (elRatTag) {
				if (radioOff) {
					elRatTag.textContent = '—';
				} else {
					var primCarrier = (state.carriers && state.carriers[0]) || {};
					var ratTxt = ratBadgeText(c.sysMode || primCarrier.sysMode);
					elRatTag.textContent = ratTxt || '—';
				}
			}

			/* 更新四格信号图标（状态取自真实数据） */
			var celBox = document.getElementById('sig-cellular-box');
			var celEl = celBox ? celBox.querySelector('.cellular') : null;
			if (celEl && typeof celEl.setCellularState === 'function') celEl.setCellularState(sigState);

			/* SSB 波束矩阵：按 AT^NRSSBID? 的真实上报刷新（未上报则显示「无信号」） */
			refreshSsbMatrix();

			/* 信号塔图标配色与状态同源（不再写死紫色） */
			var towerBox = document.querySelector('.mt-tower-svg-box');
			if (towerBox) towerBox.style.color = TOWER_COLORS[sigState] || TOWER_COLORS.searching;


			// 更新趋势历史（只记录设备真实采样；不再用合成数据伪造首屏曲线）
			/* 采样时刻取后端 nettime（本轮 HFREQINFO 应答的 at_ms），不用浏览器时钟：
			 * 手机时区设错 / 系统时间偏了时，横轴时间仍与日志/通知同源。
			 * 老后端无此字段时用序号占位，保证去重键唯一，且不冒充一个具体时刻。 */
			var sampleMs = (c.at_ms != null) ? c.at_ms : null;
			var timeStr = (sampleMs != null ? Mt5700d.serverClock(sampleMs) : null)
				|| ('—' + (sigHistory.length + 1));

			var hasRsrp = (rsrp != null && rsrp !== '' && !isNaN(rsrp));
			var numRsrq = (rsrq != null && rsrq !== '' && !isNaN(rsrq)) ? Number(rsrq) : null;
			var numSinr = (sinr != null && sinr !== '' && !isNaN(sinr)) ? Number(sinr) : null;

			/* 每轮轮询落一个点；缺读数写 null，由绘图按断点如实断开，
			   而不是把缺口连成一条并不存在的平滑线。
			   飞行模式 / 无模组时射频根本没有信号，不往趋势里灌空点或旧值。 */
			if (!radioOff) {
				var sample = {
					time: timeStr,
					rsrp: hasRsrp ? Number(rsrp) : null,
					rsrq: numRsrq,
					sinr: numSinr
				};
				var lastPt = sigHistory[sigHistory.length - 1];
				if (lastPt && lastPt.time === timeStr) {
					sigHistory[sigHistory.length - 1] = sample;   /* 同一秒内重复刷新则覆盖，避免重影 */
				} else {
					sigHistory.push(sample);
					if (sigHistory.length > MAX_SIG_POINTS) sigHistory.shift();
				}
			}
			renderSignalTrendChart();
		}

		/* ==========================================================================
		   信号趋势图（v1.19 重绘）
		   --------------------------------------------------------------------------
		   纯原生 SVG，双 Y 轴（RSRP 左 / SINR 右），避免不同量纲曲线挤在同一坐标系误读：
		     · 左轴 RSRP (dBm, -125 ~ -53)：主曲线 + 面积渐变
		     · 右轴 SINR (dB,  -5  ~ 35) ：副曲线
		     · RSRQ (dB, -20 ~ -3)       ：细虚线（量纲独立，仅作参考，不参与双轴刻度）
		   数据诚实：只画设备真实采样；缺读数写 null，曲线在该处如实断开，
		             绝不合成基线或把缺口连成并不存在的平滑线。
		   交互：图例可点选显隐曲线；范围可切 15/30 点；鼠标悬浮或触摸拖动查看任意点读数。
		   背景按 RSRP 质量分区着色（极佳 / 良好 / 一般 / 较差），一眼可判读链路质量。
		   曲线经 Catmull-Rom → 三次贝塞尔平滑，末端点带呼吸脉冲标记“当前”。
		   ========================================================================== */

		/*
		 * RSRP 质量分区（阈值与 computeCellularState 的分档保持一致）。
		 * 这张表驱动信号趋势图的背景分区与悬浮数据卡的「质量」字段——一处定义，
		 * 图表分区与真实评级不会各说各话。
		 * 注：卡片一底部的 SSB 波束矩阵用的是更细的 SSB_TIERS（优/良/中/弱/差），
		 *     那张表只服务波束电平，与本表互不干扰。
		 */
		/* 档位中文名（用于悬浮数据卡的“质量”字段；图内不再绘制档位文字） */
		var SIGNAL_TIERS = [
			{ label: '较差', min: -125, max: -110, color: '#ef4444' },
			{ label: '一般', min: -110, max: -95, color: '#f59e0b' },
			{ label: '良好', min: -95, max: -80, color: '#0ea5e9' },
			{ label: '极佳', min: -80, max: -53, color: '#10b981' }
		];

		/* RSRP → 质量分区下标；无有效读数返回 -1 */
		function signalTierIndex(rsrp) {
			if (rsrp === null || rsrp === undefined || rsrp === '' || isNaN(rsrp)) return -1;
			var v = Number(rsrp);
			for (var i = 0; i < SIGNAL_TIERS.length; i++) {
				if (v >= SIGNAL_TIERS[i].min && v < SIGNAL_TIERS[i].max) return i;
			}
			return v >= SIGNAL_TIERS[SIGNAL_TIERS.length - 1].max ? SIGNAL_TIERS.length - 1 : 0;
		}

		/* 折线点集 → 平滑路径（Catmull-Rom 转三次贝塞尔），y 超出绘图区时钳制 */
		function smoothPathPoints(pts, top, bottom) {
			if (!pts || !pts.length) return '';
			function clampY(y) { return Math.max(top, Math.min(bottom, y)); }
			var d = 'M ' + pts[0][0].toFixed(1) + ' ' + clampY(pts[0][1]).toFixed(1);
			for (var i = 0; i < pts.length - 1; i++) {
				var p0 = pts[i - 1] || pts[i];
				var p1 = pts[i];
				var p2 = pts[i + 1];
				var p3 = pts[i + 2] || p2;
				var c1x = p1[0] + (p2[0] - p0[0]) / 6;
				var c1y = clampY(p1[1] + (p2[1] - p0[1]) / 6);
				var c2x = p2[0] - (p3[0] - p1[0]) / 6;
				var c2y = clampY(p2[1] - (p3[1] - p1[1]) / 6);
				d += ' C ' + c1x.toFixed(1) + ' ' + c1y.toFixed(1) + ', ' +
					c2x.toFixed(1) + ' ' + c2y.toFixed(1) + ', ' +
					p2[0].toFixed(1) + ' ' + clampY(p2[1]).toFixed(1);
			}
			return d;
		}

		/* 线性映射：值域 [min, max] → 像素 [top, bottom]，越界钳制 */
		function chartScale(value, min, max, top, bottom) {
			var v = Number(value);
			if (!isFinite(v)) v = min;
			if (v < min) v = min;
			if (v > max) v = max;
			return top + (bottom - top) * (1 - (v - min) / (max - min));
		}

		/*
		 * 双轴刻度表：y 为绘图区内相对位置（0 = 顶部），rsrp / sinr 为该位置对应的刻度值。
		 * 值必须与 y 单调一致（自顶向下递减），否则轴标签会与实际位置不符。
		 */
		var CHART_TICKS = [
			{ y: 0, rsrp: -53, sinr: 35 },
			{ y: 0.25, rsrp: -71, sinr: 25 },
			{ y: 0.5, rsrp: -89, sinr: 15 },
			{ y: 0.75, rsrp: -107, sinr: 5 },
			{ y: 1, rsrp: -125, sinr: -5 }
		];

		/* 两位补零（时间格式化） */
		function pad2(n) { return (n < 10 ? '0' : '') + n; }

		/*
		 * 取窗口内某序列的连续分段（遇 null / NaN 断开）。
		 * 返回 [[[x, y], ...], ...]：缺口保持缺口，不会被人为连成一条并不存在的平滑线。
		 */
		function seriesSegments(items, key, min, max, top, bottom, padL, chartW) {
			var n = items.length;
			var segs = [];
			var cur = [];
			for (var i = 0; i < n; i++) {
				var v = items[i][key];
				var x = padL + (i / (n - 1)) * chartW;
				if (v === null || v === undefined || v === '' || isNaN(v)) {
					if (cur.length) { segs.push(cur); cur = []; }
				} else {
					cur.push([x, chartScale(Number(v), min, max, top, bottom)]);
				}
			}
			if (cur.length) segs.push(cur);
			return segs;
		}

		/* 顶部读数条：始终展示最新真实读数；被隐藏的序列弱化显示 */
		function updateChartReadout() {
			var el = document.getElementById('sig-trend-readout');
			if (!el) return;
			var last = null;
			for (var i = sigHistory.length - 1; i >= 0; i--) {
				var p = sigHistory[i];
				if (p.rsrp != null || p.sinr != null || p.rsrq != null) { last = p; break; }
			}
			var cells = [
				{ key: 'rsrp', label: 'RSRP', unit: 'dBm' },
				{ key: 'sinr', label: 'SINR', unit: 'dB' },
				{ key: 'rsrq', label: 'RSRQ', unit: 'dB' }
			];
			var html = '';
			for (var c = 0; c < cells.length; c++) {
				var cc = cells[c];
				var raw = last ? last[cc.key] : null;
				var valStr = (raw != null && !isNaN(raw)) ? raw : '—';
				html += '<span class="mt-readout-cell' + (chartSeries[cc.key] ? '' : ' off') + '">' +
					'<i class="mt-readout-dot" style="background:' + CHART_COLORS[cc.key] + '"></i>' +
					'<span class="mt-readout-label">' + cc.label + '</span>' +
					'<span class="mt-readout-val">' + valStr + '<em>' + cc.unit + '</em></span>' +
					'</span>';
			}
			html += '<span class="mt-readout-count">实时采样 · 每 5 秒 · ' + sigHistory.length + '/' + MAX_SIG_POINTS + ' 点</span>';
			el.innerHTML = html;
		}

		function renderSignalTrendChart() {
			var box = document.getElementById('sig-trend-chart-box');
			if (!box) return;

			// 顶部读数条始终跟随最新真实读数（即使历史点不足 2 个也更新）
			updateChartReadout();

			// 可见窗口：默认全部历史，可切到最近 15 点
			var view = sigHistory.length > chartRange ? sigHistory.slice(sigHistory.length - chartRange) : sigHistory;
			var n = view.length;
			if (n < 2) {
				box.innerHTML = '<div class="mt-chart-empty">正在采集实时信号趋势数据（至少需要 2 个真实采样点，每 5 秒一次）…</div>';
				return;
			}

			/*
			 * 尺寸自适应：SVG 按宽度等比缩放，窄屏改用更窄的 viewBox（380 宽）让缩放比接近 1:1，
			 * 否则 560 的 viewBox 在手机里会把图内文字压到无法辨认。窄屏额外加高，改善可读性。
			 */
			var boxW = box.clientWidth || 560;
			var narrow = boxW < 480;
			var w = narrow ? 380 : 560;
			var h = narrow ? 320 : 340;
			var padL = narrow ? 44 : 52, padR = narrow ? 44 : 52, padT = 26, padB = 34;
			var chartW = w - padL - padR;
			var chartH = h - padT - padB;
			var bottom = padT + chartH;
			var fsTick = narrow ? 11.5 : 11;
			var fsTime = narrow ? 11 : 11;
			var tipFs = 11.5;
			var tipFsTitle = narrow ? 12 : 11.5;

			var RSRP_MIN = -125, RSRP_MAX = -53;
			var SINR_MIN = -5, SINR_MAX = 35;
			var RSRQ_MIN = -20, RSRQ_MAX = -3;

			var xAt = function (i) { return padL + (i / (n - 1)) * chartW; };

			/* 序列元数据：颜色 / 量纲 / 轴值域，绘制与悬浮卡共用 */
			var seriesMeta = [
				{ key: 'rsrp', color: CHART_COLORS.rsrp, label: 'RSRP', unit: 'dBm', min: RSRP_MIN, max: RSRP_MAX },
				{ key: 'sinr', color: CHART_COLORS.sinr, label: 'SINR', unit: 'dB', min: SINR_MIN, max: SINR_MAX },
				{ key: 'rsrq', color: CHART_COLORS.rsrq, label: 'RSRQ', unit: 'dB', min: RSRQ_MIN, max: RSRQ_MAX }
			];
			var activeMeta = [];
			for (var sm = 0; sm < seriesMeta.length; sm++) {
				if (chartSeries[seriesMeta[sm].key]) activeMeta.push(seriesMeta[sm]);
			}

			/* 各序列的连续分段（缺口断开） */
			var segsByKey = {};
			for (var sk = 0; sk < seriesMeta.length; sk++) {
				var meta = seriesMeta[sk];
				segsByKey[meta.key] = seriesSegments(view, meta.key, meta.min, meta.max, padT, bottom, padL, chartW);
			}

			/* 末端有效采样点（脉冲点 / 端点标注用） */
			function lastValid(m) {
				for (var i = n - 1; i >= 0; i--) {
					var v = view[i][m.key];
					if (v != null && v !== '' && !isNaN(v)) return [xAt(i), chartScale(Number(v), m.min, m.max, padT, bottom)];
				}
				return null;
			}

			/* 极简模式：数据/曲线计算完全共用，只跳过纯视觉装饰层
			 * （渐变面积、质量分区背景带、末端脉冲点与 defs），减少 DOM 与持续动画。 */
			var minimalChart = !!(window.AtUimode && typeof window.AtUimode.current === 'function'
				&& window.AtUimode.current() === 'minimal');

			/* ---- 背景质量分区带（窄屏不标注档位文字，避免拥挤） ---- */
			var bands = '';
			for (var b = 0; b < SIGNAL_TIERS.length; b++) {
				var t = SIGNAL_TIERS[b];
				var y1 = chartScale(t.max, RSRP_MIN, RSRP_MAX, padT, bottom);
				var y2 = chartScale(t.min, RSRP_MIN, RSRP_MAX, padT, bottom);
				var bandH = Math.max(1, y2 - y1);
				bands += '<rect x="' + padL + '" y="' + y1.toFixed(1) + '" width="' + chartW +
					'" height="' + bandH.toFixed(1) + '" fill="' + t.color + '" opacity="0.045"/>';
				if (!narrow) {
					/* 档位标签：原来 opacity=0.5 在暗底把彩色字压到约 2~3:1，
					 * 9.5px 小字夜间看不清；提到 0.85 不改变"低饱和分区"的观感。 */
					bands += '<text x="' + (padL + chartW - 4) + '" y="' + (y1 + bandH / 2 + 3).toFixed(1) +
						'" font-size="9.5" font-family="sans-serif" fill="' + t.color + '" opacity="0.85" text-anchor="end">' + t.label + '</text>';
				}
			}

			/* ---- 水平网格 + 左右双轴刻度 ---- */
			var grid = '';
			var ticks = CHART_TICKS;
			for (var k = 0; k < ticks.length; k++) {
				var gy = padT + chartH * ticks[k].y;
				var dash = (ticks[k].y === 0 || ticks[k].y === 1) ? '' : ' stroke-dasharray="3 3"';
				grid += '<line x1="' + padL + '" y1="' + gy.toFixed(1) + '" x2="' + (w - padR) +
					'" y2="' + gy.toFixed(1) + '" stroke="var(--mt5700-border-subtle)"' + dash + '/>';
				grid += '<text x="' + (padL - 7) + '" y="' + (gy + 3).toFixed(1) +
					'" font-size="' + fsTick + '" font-family="monospace" fill="#0ea5e9" text-anchor="end">' + ticks[k].rsrp + '</text>';
				grid += '<text x="' + (w - padR + 7) + '" y="' + (gy + 3).toFixed(1) +
					'" font-size="' + fsTick + '" font-family="monospace" fill="#10b981" text-anchor="start">' + ticks[k].sinr + '</text>';
			}

			/* ---- 路径构建：分段平滑，缺口如实断开 ---- */
			function strokePathFor(key) {
				var segs = segsByKey[key], out = [];
				for (var i = 0; i < segs.length; i++) {
					if (segs[i].length >= 2) out.push(smoothPathPoints(segs[i], padT, bottom));
				}
				return out.join(' ');
			}
			function areaPathFor(key) {
				var segs = segsByKey[key], out = '';
				for (var i = 0; i < segs.length; i++) {
					var s = segs[i];
					if (s.length < 2) continue;
					out += smoothPathPoints(s, padT, bottom) + ' L ' + s[s.length - 1][0].toFixed(1) + ' ' + bottom.toFixed(1) +
						' L ' + s[0][0].toFixed(1) + ' ' + bottom.toFixed(1) + ' Z ';
				}
				return out;
			}
			/* 孤立采样点（两侧都是缺口）：补一个点，避免该采样在图上消失 */
			function isolatedDotsFor(m) {
				var segs = segsByKey[m.key], out = '';
				for (var i = 0; i < segs.length; i++) {
					if (segs[i].length === 1) {
						out += '<circle cx="' + segs[i][0][0].toFixed(1) + '" cy="' + segs[i][0][1].toFixed(1) + '" r="2" fill="' + m.color + '"/>';
					}
				}
				return out;
			}

			/* ---- 主曲线层（按图例可见性渲染） ---- */
			var seriesLayer = '';
			if (chartSeries.rsrp) {
				seriesLayer += (minimalChart ? '' : '<path d="' + areaPathFor('rsrp') + '" fill="url(#rsrp-area)"/>') +
					'<path d="' + strokePathFor('rsrp') + '" fill="none" stroke="' + CHART_COLORS.rsrp + '" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>' +
					isolatedDotsFor(seriesMeta[0]);
			}
			if (chartSeries.sinr) {
				seriesLayer += '<path d="' + strokePathFor('sinr') + '" fill="none" stroke="' + CHART_COLORS.sinr + '" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>' +
					isolatedDotsFor(seriesMeta[1]);
			}
			if (chartSeries.rsrq) {
				seriesLayer += '<path d="' + strokePathFor('rsrq') + '" fill="none" stroke="' + CHART_COLORS.rsrq + '" stroke-width="1.6" stroke-dasharray="5 4" stroke-linecap="round" opacity="0.9"/>' +
					isolatedDotsFor(seriesMeta[2]);
			}

			/* ---- 末端脉冲点：标记“当前”，呼吸动效来自 .mt-beacon-dot ---- */
			var endDots = '';
			for (var em = 0; em < activeMeta.length; em++) {
				var lp = lastValid(activeMeta[em]);
				if (!lp) continue;
				var er = activeMeta[em].key === 'rsrp' ? 3.6 : (activeMeta[em].key === 'sinr' ? 3.2 : 2.6);
				endDots += '<circle class="mt-beacon-dot" cx="' + lp[0].toFixed(1) + '" cy="' + lp[1].toFixed(1) +
					'" r="' + er + '" fill="' + activeMeta[em].color + '" stroke="#ffffff" stroke-width="1.3"/>';
			}

			/* ---- 时间横轴（一律保留到秒：同一分钟内多点时只写 时:分 会出现三条重复标签） ---- */
			var firstTime = view[0].time;
			var midTime = view[Math.floor(n / 2)].time;
			var lastTime = view[n - 1].time;

			/* ---- 悬浮卡：只列出当前可见序列，高度随可见数量自适应 ---- */
			var tipW = narrow ? 170 : 188;
			var rowH = 20;
			var tipH = 34 + activeMeta.length * rowH + 20;
			var tipRows = '';
			var hoverDots = '';
			for (var tm = 0; tm < activeMeta.length; tm++) {
				var mm = activeMeta[tm];
				var ry = 44 + tm * rowH;
				tipRows += '<circle cx="18" cy="' + (ry - 4) + '" r="4" fill="' + mm.color + '"/>' +
					'<text id="mt-tip-val-' + mm.key + '" x="30" y="' + ry + '" fill="#e2e8f0" font-size="' + tipFs + '" font-family="monospace">' + mm.label + ' —</text>';
				hoverDots += '<circle id="mt-hover-dot-' + mm.key + '" r="4.5" fill="' + mm.color + '" stroke="#ffffff" stroke-width="2"/>';
			}
			var tierY = 44 + activeMeta.length * rowH - 4;

			if (minimalChart) { bands = ''; endDots = ''; }
			var defsLayer = minimalChart ? '' :
				'  <defs>' +
				'    <linearGradient id="rsrp-area" x1="0" y1="0" x2="0" y2="1">' +
				'      <stop offset="0%" stop-color="' + CHART_COLORS.rsrp + '" stop-opacity="0.35"/>' +
				'      <stop offset="100%" stop-color="' + CHART_COLORS.rsrp + '" stop-opacity="0.02"/>' +
				'    </linearGradient>' +
				'  </defs>';

			box.innerHTML =
				'<svg id="mt-trend-svg" viewBox="0 0 ' + w + ' ' + h + '" width="100%" style="overflow:visible; display:block;">' +
				defsLayer +
				/* 质量分区背景 */
				bands +
				/* 网格与双轴刻度 */
				grid +
				/* 主/副曲线 */
				seriesLayer +
				/* 末端脉冲点 */
				endDots +
				/* 时间横轴 */
				'  <text x="' + padL + '" y="' + (h - 8) + '" font-size="' + fsTime + '" font-family="monospace" fill="var(--mt5700-text-muted)" text-anchor="start">' + firstTime + '</text>' +
				'  <text x="' + (w / 2) + '" y="' + (h - 8) + '" font-size="' + fsTime + '" font-family="monospace" fill="var(--mt5700-text-muted)" text-anchor="middle">' + midTime + '</text>' +
				'  <text x="' + (w - padR) + '" y="' + (h - 8) + '" font-size="' + fsTime + '" font-family="monospace" fill="var(--mt5700-text-muted)" text-anchor="end">' + lastTime + '</text>' +
				/* 悬浮层：十字准星 + 可见序列指示点 + 数据卡 */
				'  <g id="mt-trend-hover-layer" style="display:none; pointer-events:none;">' +
				'    <line id="mt-hover-crosshair" x1="0" y1="' + padT + '" x2="0" y2="' + bottom + '" stroke="#a78bfa" stroke-width="1.4" stroke-dasharray="3 3"/>' +
				hoverDots +
				'    <g id="mt-hover-tip-card" transform="translate(0, 0)">' +
				'      <rect x="0" y="0" width="' + tipW + '" height="' + tipH + '" rx="9" fill="rgba(15, 23, 42, 0.94)" stroke="rgba(167, 139, 250, 0.6)" stroke-width="1.2"/>' +
				'      <text id="mt-tip-val-time" x="14" y="22" fill="#f8fafc" font-size="' + tipFsTitle + '" font-weight="bold" font-family="sans-serif">时间: --:--:--</text>' +
				tipRows +
				'      <text id="mt-tip-val-tier" x="14" y="' + tierY + '" fill="#94a3b8" font-size="' + tipFs + '" font-family="monospace">质量: —</text>' +
				'    </g>' +
				'  </g>' +
				'  <rect id="mt-chart-hitbox" x="' + padL + '" y="' + padT + '" width="' + chartW + '" height="' + chartH + '" fill="transparent" style="cursor:crosshair; touch-action:none;"/>' +
				'</svg>';

			var hitbox = document.getElementById('mt-chart-hitbox');
			if (!hitbox) return;

			var dragging = false;

			function showIndex(idx) {
				idx = Math.max(0, Math.min(n - 1, idx));
				var item = view[idx];
				if (!item) return;
				trendHoverTime = item.time;

				var curX = xAt(idx);
				var layer = document.getElementById('mt-trend-hover-layer');
				if (layer) layer.style.display = 'block';

				var cross = document.getElementById('mt-hover-crosshair');
				if (cross) { cross.setAttribute('x1', curX.toFixed(1)); cross.setAttribute('x2', curX.toFixed(1)); }

				var topY = bottom;
				for (var m = 0; m < activeMeta.length; m++) {
					var meta = activeMeta[m];
					var v = item[meta.key];
					var dot = document.getElementById('mt-hover-dot-' + meta.key);
					var txt = document.getElementById('mt-tip-val-' + meta.key);
					if (v != null && v !== '' && !isNaN(v)) {
						var y = chartScale(Number(v), meta.min, meta.max, padT, bottom);
						if (dot) { dot.style.display = ''; dot.setAttribute('cx', curX.toFixed(1)); dot.setAttribute('cy', y.toFixed(1)); }
						if (txt) txt.textContent = meta.label + ': ' + v + ' ' + meta.unit;
						if (y < topY) topY = y;
					} else {
						if (dot) dot.style.display = 'none';
						if (txt) txt.textContent = meta.label + ': —';
					}
				}

				var tipX = curX + 12;
				if (tipX + tipW > w - 6) tipX = curX - tipW - 12;
				if (tipX < 4) tipX = 4;
				var tipY = topY - 16;
				if (tipY < padT) tipY = padT;
				if (tipY + tipH > h - 4) tipY = h - tipH - 4;
				var tipCard = document.getElementById('mt-hover-tip-card');
				if (tipCard) tipCard.setAttribute('transform', 'translate(' + tipX.toFixed(1) + ',' + tipY.toFixed(1) + ')');

				var elTime = document.getElementById('mt-tip-val-time');
				if (elTime) elTime.textContent = '时间: ' + item.time;
				var elT = document.getElementById('mt-tip-val-tier');
				var ti = signalTierIndex(item.rsrp);
				if (elT) elT.textContent = '质量: ' + (ti >= 0 ? SIGNAL_TIERS[ti].label : '—');
			}

			function indexAtClientX(clientX) {
				var rect = hitbox.getBoundingClientRect();
				var frac = (clientX - rect.left) / rect.width;
				if (frac < 0) frac = 0;
				if (frac > 1) frac = 1;
				return Math.max(0, Math.min(n - 1, Math.round(frac * (n - 1))));
			}

			/* 长按会弹系统菜单/选中文本，这里直接屏蔽，避免与取数交互冲突 */
			hitbox.addEventListener('contextmenu', function (e) { e.preventDefault(); });

			/* pointer 事件同时覆盖鼠标悬浮与触摸点选：
			   触摸单击 → 常显；拖动 → 移动；在原点再点一次 → 收起；点图表外 → 收起（见上方 document 监听）。 */
			hitbox.addEventListener('pointerdown', function (e) {
				var idx = indexAtClientX(e.clientX);
				var beforeTime = trendHoverTime;
				dragging = true;
				if (hitbox.setPointerCapture) {
					try { hitbox.setPointerCapture(e.pointerId); } catch (err) { /* 部分浏览器不支持捕获，忽略 */ }
				}
				if (e.pointerType === 'touch' && beforeTime !== null && view[idx] && view[idx].time === beforeTime) {
					hideTrendHover();
					dragging = false;
				} else {
					showIndex(idx);
				}
				e.preventDefault();
			});
			hitbox.addEventListener('pointermove', function (e) {
				if (e.pointerType === 'touch' && !dragging) return;
				showIndex(indexAtClientX(e.clientX));
			});
			hitbox.addEventListener('pointerup', function () {
				/* 触摸松开后保持常显，不再自动收起 */
				dragging = false;
			});
			hitbox.addEventListener('pointercancel', function () { dragging = false; });
			hitbox.addEventListener('pointerleave', function (e) {
				if (e.pointerType !== 'touch' && !dragging) hideTrendHover();
			});

			/* 每 5 秒重绘会重建 SVG：按时间戳恢复上一次选中的点，保证选中状态不闪没 */
			if (trendHoverTime !== null) {
				var ri = -1;
				for (var hi = 0; hi < n; hi++) {
					if (view[hi].time === trendHoverTime) { ri = hi; break; }
				}
				if (ri >= 0) showIndex(ri); else hideTrendHover();
			}
		}

		/* 字节量格式化，用于累计使用量。注意与 formatSpeedNumber 区别：
		   这里的换算单位是 B / KB / MB / GB（已是字节，不再乘 8）。 */
		/* 秒 → HH:MM:SS（用于采样时长；起止时间戳均来自设备侧，无浏览器时钟偏差） */
		function formatUsageDuration(sec) {
			var s = Math.floor(isFinite(sec) && sec > 0 ? sec : 0);
			return pad2(Math.floor(s / 3600)) + ':' + pad2(Math.floor((s % 3600) / 60)) + ':' + pad2(s % 60);
		}

		/* kbps → 人话（用于签约速率）：≥1000 显示 Mbps，否则 Kbps。
		 * 按十进制换算（102400 kbps = 102.4 Mbps），不做"凑整"处理——
		 * 模组上报的就是这个值，四舍五入成整数反而与实网不符。 */
		function formatKbps(kbps) {
			var v = Number(kbps);
			if (!isFinite(v) || v <= 0) return '—';
			if (v >= 1000) {
				var m = Math.round((v / 1000) * 10) / 10;
				return m + ' Mbps';
			}
			return Math.round(v) + ' Kbps';
		}

		/* QoS 等级文案（issue #43）：5G 下称 5QI，LTE 下称 QCI，
		 * 都由 AT+C5GQOSRDP 的第二个字段上报。
		 * 0 表示「由网络选择」，等价于模组没给出有效等级，按未上报处理；
		 * 取不到就如实说明，不用其它承载或别的 CID 的值来凑。 */
		function qosText() {
			var q = state.qos;
			if (!q || q.qci == null || q.qci === 0) return '模组未上报';
			return String(q.qci);
		}

		/* 签约速率文案：有值才显示，没有就如实说明模组未上报 */
		function subRateText() {
			var q = state.subRate;
			if (!q || (!q.dlAmbr && !q.ulAmbr)) return '模组未上报';
			var ul = formatKbps(q.ulAmbr);
			var dl = formatKbps(q.dlAmbr);
			if (q.dlAmbr && q.ulAmbr) return '↑ ' + ul + ' / ↓ ' + dl;
			return q.dlAmbr ? ('↓ ' + dl) : ('↑ ' + ul);
		}

		/* 清零本次使用量（后端一并清空闪存里的记录文件，持久化开着也清） */
		function resetUsage() {
			Mt5700d.usageCtl('reset').then(function (r) {
				if (r && r.success && r.usage) {
					state.usage = r.usage;
					renderSpeedUI();
				}
			});
		}

		/* 切换「持久化」：开启后使用量落盘闪存、重启后保留 */
		function toggleUsagePersist() {
			var on = !!(state.usage && state.usage.persist);
			Mt5700d.usageCtl(on ? 'persist_off' : 'persist_on').then(function (r) {
				if (r && r.success && r.usage) {
					state.usage = r.usage;
					renderSpeedUI();
				}
			});
		}

		/* 保存每月清零日（1~31 号，写 UCI，重启后仍生效）
		 * 后端按自然月判定：大小月、闰年、跨年由 Rust 的 monthly 模块处理，
		 * 31 号这类小月没有的日子按当月月末触发，不会整月漏清。 */
		function saveUsageResetDay() {
			var el = document.getElementById('usage-days');
			if (!el) return;
			var day = parseInt(el.value, 10);
			if (!isFinite(day) || day < 1) day = 1;
			if (day > 31) day = 31;
			Mt5700d.usageCtl('set_reset_day', day).then(function (r) {
				if (r && r.success && r.usage) {
					state.usage = r.usage;
					renderSpeedUI();
				}
			});
		}

		/* 切换统计来源：物理网卡 sysfs / 模组 AT^DSFLOWQRY。
		 * 后端写 UCI 并热更新；切换后 device 标签改变，累计值保留、自动重新基线。
		 * 失败时把控件回滚到当前实际来源，避免界面显示与后端不一致。 */
		function setUsageSource() {
			var el = document.getElementById('usage-source');
			if (!el) return;
			var source = (el.value === 'modem') ? 'modem' : 'netdev';
			Mt5700d.usageCtl('set_source', undefined, source).then(function (r) {
				if (r && r.success && r.usage) {
					state.usage = r.usage;
					/* 图表与速率立即换源：清空旧来源历史点、重置采样基线，
					 * 并马上按新来源采一次，避免旧来源的点继续画在图上。 */
					resetTrafficSeries(r.usage.source);
					sampleRate();
				} else {
					el.value = (state.usage && state.usage.source === 'modem') ? 'modem' : 'netdev';
				}
			}).catch(function () {
				el.value = (state.usage && state.usage.source === 'modem') ? 'modem' : 'netdev';
			});
		}

		function formatSpeedNumber(bytesPerSec) {
			var bits = bytesPerSec * 8;
			if (bits >= 1e9) return (bits / 1e9).toFixed(2) + ' Gbps';
			/* bits 已乘过 8，除以 1e6/1e3 得到的是比特率，单位必须是 Mbps/Kbps；
			 * 标成 MB/s、KB/s 会把速率虚高 8 倍。 */
			if (bits >= 1e6) return (bits / 1e6).toFixed(2) + ' Mbps';
			if (bits >= 1e3) return (bits / 1e3).toFixed(1) + ' Kbps';
			return Math.round(bits / 8) + ' B/s';
		}

		/* 火花线推进：只在速率采样产生新点时调用，与当前来源绑定。 */
		function pushTrafficSample(down, up) {
			sparkDown.push(down > 0 ? down : 0);
			if (sparkDown.length > SPARK_POINTS) sparkDown.shift();
			sparkUp.push(up > 0 ? up : 0);
			if (sparkUp.length > SPARK_POINTS) sparkUp.shift();
		}

		/* 统计来源切换：速率数值、火花线历史、采样基线整体换源。
		 * netdev 是 sysfs 接口累计、modem 是 DS 累计，绝对值与刷新粒度
		 * 都不同，混在一张图里会画出虚假尖峰。 */
		function resetTrafficSeries(source) {
			sparkSource = source === 'modem' ? 'modem' : 'netdev';
			sparkDown = zeroSparkSeries();
			sparkUp = zeroSparkSeries();
			state.rtDown = 0;
			state.rtUp = 0;
			rateSample = null;
			renderSpeedUI();
		}

		function renderSpeedUI() {
			var src = (state.usage && state.usage.source === 'modem') ? 'modem' : 'netdev';
			var srcLabel = src === 'modem' ? '模组 AT' : '物理网卡';
			var srcTag = document.getElementById('traffic-source-tag');
			if (srcTag) srcTag.textContent = '实时 · ' + srcLabel;
			var dlBox = document.getElementById('spark-dl-box');
			var ulBox = document.getElementById('spark-ul-box');
			if (dlBox) dlBox.title = '下行速率趋势 · 来源：' + srcLabel;
			if (ulBox) ulBox.title = '上行速率趋势 · 来源：' + srcLabel;

			var dlStr = formatSpeedNumber(state.rtDown);
			var ulStr = formatSpeedNumber(state.rtUp);

			var elDl = document.getElementById('traffic-dl-val');
			if (elDl) elDl.textContent = dlStr;

			var elUl = document.getElementById('traffic-ul-val');
			if (elUl) elUl.textContent = ulStr;

			// 火花线只渲染 pushTrafficSample() 采到的真实点（按当前来源），
			// 为 0 则如实画 0，严禁 Math.random 伪造；本函数被使用量轮询、
			// 清零 / 持久化按钮等多处复用，绝不能在这里重复推点。
			renderMiniSparkline('spark-dl-box', sparkDown, '#38bdf8');
			renderMiniSparkline('spark-ul-box', sparkUp, '#ec4899');

			/* 本次使用量（设备侧累计，来自 netrate 返回的 usage） */
			var u = state.usage;
			var uDl = document.getElementById('usage-dl');
			if (uDl) uDl.textContent = u ? Mt5700d.formatFlow(u.total_rx) : '0 B';
			var uUl = document.getElementById('usage-ul');
			if (uUl) uUl.textContent = u ? Mt5700d.formatFlow(u.total_tx) : '0 B';
			var uTot = document.getElementById('usage-total');
			if (uTot) uTot.textContent = u ? Mt5700d.formatFlow(u.total_rx + u.total_tx) : '0 B';
			var uPeak = document.getElementById('usage-peak');
			if (uPeak) uPeak.textContent = u
				? '↓' + formatSpeedNumber(u.peak_rx) + ' · ↑' + formatSpeedNumber(u.peak_tx)
				: '↓0 B/s · ↑0 B/s';
			var uDur = document.getElementById('usage-dur');
			if (uDur) {
				/* 时长用后端给的 now_ts 减 start_ts：统计由后端常驻做，
				 * 用浏览器时钟会在页面刚打开时算出一段假时长。 */
				var endTs = (u && u.now_ts) ? u.now_ts : ((u && u.last_ts) || 0);
				uDur.textContent = (u && u.start_ts && endTs >= u.start_ts)
					? formatUsageDuration(endTs - u.start_ts)
					: '00:00:00';
			}
			var elDays = document.getElementById('usage-days');
			if (elDays && u && u.reset_day && document.activeElement !== elDays) {
				elDays.value = String(u.reset_day);
			}
			/* 时刻来源：NTP 不可达时后端回退设备时钟，此时按日历清零的日期可能不准，
			 * 不做隐藏 —— 排障时「为什么没在 1 号清零」第一眼就该看到这个。 */
			var elClock = document.getElementById('usage-clock');
			if (elClock) {
				var src = (u && u.time_source) ? u.time_source : '';
				if (src && src !== 'NTP') {
					elClock.textContent = '时间源: ' + src;
					elClock.title = 'NTP 不可达，当前用设备时钟；设备断电无 RTC 时日期可能不准，清零日会相应偏移';
					elClock.style.display = '';
				} else {
					elClock.style.display = 'none';
				}
			}
			var uPersist = document.getElementById('usage-persist');
			if (uPersist) {
				if (u && u.persist) uPersist.classList.add('on');
				else uPersist.classList.remove('on');
			}
			/* 来源控件由每秒轮询同步；用户正在操作时别抢焦点 */
			var elSource = document.getElementById('usage-source');
			if (elSource && u && u.source && document.activeElement !== elSource) {
				elSource.value = (u.source === 'modem') ? 'modem' : 'netdev';
			}
			var elSourceHint = document.getElementById('usage-source-hint');
			if (elSourceHint) {
				elSourceHint.textContent = (u && u.source === 'modem')
					? (u.device ? '模组累计' : '缓存未就绪')
					: (u && u.device ? u.device : 'WAN 未就绪');
				elSourceHint.title = (u && u.source === 'modem')
					? '数据源：AT^DSFLOWQRY（经状态缓存，2 秒刷新）'
					: '数据源：WAN 区域模组物理网口的 sysfs 计数器';
			}
		}

		/* 网络状态卡右上角状态药丸：只跟真实状态走（不再写死「已连接」）。 */
		var NET_STATUS_PILL = {
			connected: { text: '已连接', color: 'var(--mt5700-green)', bg: 'var(--mt5700-green-pale)', border: 'rgba(16, 185, 129, 0.3)' },
			'no-service': { text: '未驻网', color: 'var(--mt5700-amber)', bg: 'rgba(245, 158, 11, 0.15)', border: 'rgba(245, 158, 11, 0.3)' },
			denied: { text: '注册被拒', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.15)', border: 'rgba(239, 68, 68, 0.3)' },
			'sim-error': { text: 'SIM 未就绪', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.15)', border: 'rgba(239, 68, 68, 0.3)' },
			airplane: { text: '飞行模式', color: 'var(--mt5700-text-secondary)', bg: 'rgba(148, 163, 184, 0.18)', border: 'rgba(148, 163, 184, 0.35)' },
			'no-modem': { text: '未检测到模组', color: 'var(--mt5700-danger)', bg: 'rgba(239, 68, 68, 0.15)', border: 'rgba(239, 68, 68, 0.3)' },
			init: { text: '检测中...', color: 'var(--mt5700-cyan)', bg: 'var(--mt5700-cyan-pale)', border: 'rgba(56, 189, 248, 0.3)' }
		};

		function computeNetStatusKey() {
			if (isModemOffline()) return 'no-modem';
			if (isFlightMode()) return 'airplane';
			var sim = String(state.simStatus || '');
			if (sim !== '' && sim.indexOf('检测中') < 0 && sim.indexOf('正常') < 0) return 'sim-error';
			var reg = String(state.networkStatus || '');
			if (reg === '' || reg.indexOf('检测中') >= 0 || reg.indexOf('等待状态') >= 0) return 'init';
			if (reg.indexOf('已注册') >= 0) return 'connected';
			if (reg.indexOf('注册被拒绝') >= 0 || reg.indexOf('未知') >= 0) return 'denied';
			if (reg.indexOf('未注册') >= 0) return 'no-service';
			return 'init';
		}

		function renderNetStatusPill() {
			var pill = document.getElementById('net-status-pill');
			var text = document.getElementById('net-status-text');
			if (!pill || !text) return;
			var key = computeNetStatusKey();
			var ui = NET_STATUS_PILL[key] || NET_STATUS_PILL.init;
			if (text.textContent !== ui.text) text.textContent = ui.text;
			pill.setAttribute('data-status', key);
			if (pill.style) {
				pill.style.background = ui.bg;
				pill.style.color = ui.color;
				pill.style.borderColor = ui.border;
			}
			renderHeroBadge(key);
		}

		/* hero 顶部徽标随模组/射频状态同步：无模组或飞行模式时不能再显示绿色的「在线」，
		 * 否则与下方卡片的「未检测到模组 / 飞行模式」自相矛盾。样式覆盖写在行内并带
		 * important，压过 mt5700.css 里 !important 的紫色胶囊与绿色圆点；恢复在线时
		 * 清掉行内覆盖，回到样式表默认外观。 */
		function renderHeroBadge(key) {
			if (typeof document === 'undefined') return;
			var badge = document.querySelector('.mt5700-hero-badge');
			if (!badge) return;
			var spans = badge.querySelectorAll('span');
			if (spans.length < 2) return;
			var dot = spans[0], label = spans[spans.length - 1];
			if (!key) key = computeNetStatusKey();
			if (key !== 'no-modem' && key !== 'airplane') {
				var connState = '';
				try { connState = (Mt5700d && Mt5700d.client && Mt5700d.client.state) || ''; } catch (e) { connState = ''; }
				if (connState === 'degraded' || connState === 'error' || connState === 'disconnected') key = 'backend-down';
			}
			if (key === 'backend-down') {
				if (label.textContent !== '后端未就绪') label.textContent = '后端未就绪';
				badge.style.setProperty('background', 'rgba(245, 158, 11, 0.16)', 'important');
				badge.style.setProperty('color', 'var(--mt5700-amber)', 'important');
				badge.style.setProperty('border-color', 'rgba(245, 158, 11, 0.35)', 'important');
				dot.style.setProperty('background', 'var(--mt5700-amber)', 'important');
				dot.style.setProperty('box-shadow', 'none', 'important');
			} else if (key === 'no-modem') {
				if (label.textContent !== '未检测到模组') label.textContent = '未检测到模组';
				badge.style.setProperty('background', 'rgba(239, 68, 68, 0.14)', 'important');
				badge.style.setProperty('color', 'var(--mt5700-danger)', 'important');
				badge.style.setProperty('border-color', 'rgba(239, 68, 68, 0.32)', 'important');
				dot.style.setProperty('background', 'var(--mt5700-danger)', 'important');
				dot.style.setProperty('box-shadow', 'none', 'important');
			} else if (key === 'airplane') {
				if (label.textContent !== '飞行模式') label.textContent = '飞行模式';
				badge.style.setProperty('background', 'rgba(148, 163, 184, 0.18)', 'important');
				badge.style.setProperty('color', 'var(--mt5700-text-secondary)', 'important');
				badge.style.setProperty('border-color', 'rgba(148, 163, 184, 0.32)', 'important');
				dot.style.setProperty('background', 'var(--mt5700-text-secondary)', 'important');
				dot.style.setProperty('box-shadow', 'none', 'important');
			} else {
				if (label.textContent !== '在线') label.textContent = '在线';
				badge.style.removeProperty('background');
				badge.style.removeProperty('color');
				badge.style.removeProperty('border-color');
				dot.style.removeProperty('background');
				dot.style.removeProperty('box-shadow');
			}
		}

		/*
		 * 射频关闭（飞行模式）或未检测到模组时，清空一切无线遥测展示源：
		 * 旧读数 / 缓存值不能继续冒充当前信号与驻网状态。清空后由各渲染函数
		 * 按 offline / flight 统一输出占位（— / 未检测到模组 / 飞行模式）。
		 */
		function clearRadioState() {
			var keepAtMs = (state.cell && state.cell.at_ms != null) ? state.cell.at_ms : null;
			state.cell = {
				mcc: '', mnc: '', lac: '', cid: '', channel: '', pci: '',
				rsrp: null, rsrq: null, sinr: null, sysMode: '', at_ms: keepAtMs
			};
			state.rawHfreq = [];
			state.carriers = [];
			state.hfreqSuccess = null;
			state.secondaryNR = [];
			state.secondaryLTE = [];
			state.secondarySuccess = null;
			state.secondaryATStatus = { monssc: null, cascell: null };
			state.caStatus = { state: 'none', lastSuccessTime: 0 };
			state.ssb.ok = false;
			state.ssb.queried = false;
			state.ssb.pci = null;
			state.ssb.beams = [null, null, null, null, null, null, null, null];
			state.networkStatus = '检测中...';
			state.operator = '';
			state.diag = { reg: null, tx: null, nrTx: [], endc: null, addrs: [] };
			state.dhcpv4 = { ipv4Address: '', gateway: '', primaryDNS: '', secondaryDNS: '' };
			state.dhcpv6 = { ipv6Address: '' };
			state.flow = { currentConnectTime: '' };
			state.mcs = { dlMod: '', ulMod: '', dlMcs: null, ulMcs: null, dlCw: null, ulCw: null, tm: '' };
		}

		function renderRadioOffUI() {
			clearRadioState();
			syncCarriers();
			renderSignalUI();
			renderTabsUI();
			renderCarriersAdv();
			refreshSsbMatrix();
			if (typeof renderDiagAdv === 'function') renderDiagAdv();
		}

		function renderTabsUI() {
			var c = state.cell;
			var prim = (state.carriers && state.carriers[0]) || {};
			var primRat = Mt5700.ratLabel(c.sysMode || prim.sysMode);
			var bandCombo = getBandCombinationStr();
			var duration = state.flow.currentConnectTime || '—';
			var offlineNow = isModemOffline();
			var flightNow = !offlineNow && isFlightMode();
			var radioOff = offlineNow || flightNow;
			var radioOffHint = offlineNow ? '未检测到模组' : '飞行模式 · 射频已关闭';

			/* 状态药丸按真实状态更新（连接/未驻网/飞行模式/无模组/检测中） */
			renderNetStatusPill();

			// 更新 Card 2 中的简要信息（严禁回退假运营商）
			var opEl = document.getElementById('net-val-operator');
			if (opEl) opEl.textContent = radioOff ? '—' : (state.operator || '—');

			var bandEl = document.getElementById('net-val-band');
			if (bandEl) bandEl.textContent = radioOff ? '—' : bandCombo;

			var caEl = document.getElementById('net-val-ca');
			if (caEl) {
				var caSt = state.caStatus || {};
				if (offlineNow) {
					caEl.textContent = '—';
				} else if (flightNow) {
					caEl.textContent = '已关闭';
				} else if (caSt.state === 'pending') {
					caEl.textContent = '待刷新...';
				} else if (caSt.state === 'error') {
					caEl.textContent = '未知 (待刷新)';
				} else if (caSt.state === 'expired') {
					caEl.textContent = '待刷新 (已过期)';
				} else if (caSt.state === 'none') {
					caEl.textContent = '未驻网';
				} else if (state.carriers && state.carriers.length > 1) {
					caEl.textContent = 'CA ' + state.carriers.length + 'CC 聚合';
				} else if (state.carriers && state.carriers.length === 1) {
					caEl.textContent = '单载波 (PCC)';
				} else if (state.cell && state.cell.channel) {
					caEl.textContent = '单载波 (PCC)';
				} else {
					caEl.textContent = '未驻网';
				}
			}

			var ipEl = document.getElementById('net-val-ip');
			if (ipEl) {
				var pdpIpv4 = (state.diag.addrs || []).filter(function (a) { return a.family === 'IPv4'; })[0];
				var curIp = state.dhcpv4.ipv4Address || (pdpIpv4 ? pdpIpv4.address : '—');
				ipEl.textContent = radioOff ? '—' : curIp;
			}

			/* 链路拓扑三节点的副标题与两个新增信息格（全部复用既有 state，不新增命令） */
			var nodeSim = document.getElementById('net-node-sim');
			if (nodeSim) {
				nodeSim.textContent = offlineNow ? '未检测到模组'
					: (flightNow ? (state.simStatus || '—') : (state.operator || '—'));
			}

			var nodeTower = document.getElementById('net-node-tower-title');
			if (nodeTower) {
				var ratShort = ratBadgeText(c.sysMode || prim.sysMode);
				nodeTower.textContent = (!radioOff && ratShort) ? (ratShort + ' 基站') : '蜂窝基站';
			}

			var nodeBand = document.getElementById('net-node-band');
			if (nodeBand) nodeBand.textContent = offlineNow ? '未检测到模组' : (flightNow ? '射频已关闭' : bandCombo);

			var nodeStack = document.getElementById('net-node-stack');
			if (nodeStack) nodeStack.textContent = radioOff ? '—' : pdpStackText();

			var ratCell = document.getElementById('net-val-rat');
			if (ratCell) {
				if (radioOff) {
					ratCell.textContent = '—';
				} else {
					var rawRat = String(c.sysMode || prim.sysMode || '').toUpperCase();
					var shortRat = ratBadgeText(c.sysMode || prim.sysMode);
					if (!shortRat) ratCell.textContent = '—';
					else if (rawRat === 'NR' || rawRat === 'LTE') ratCell.textContent = shortRat + ' ' + rawRat;
					else ratCell.textContent = shortRat;
				}
			}

			var ipv6Cell = document.getElementById('net-val-ipv6');
			if (ipv6Cell) {
				/* 变量名避开下方 APN 分组里已有的 pdpIpv6，避免同函数内重复声明 */
				var addrIpv6 = (state.diag.addrs || []).filter(function (a) { return a.family === 'IPv6'; })[0];
				ipv6Cell.textContent = radioOff ? '—' : (state.dhcpv6.ipv6Address || (addrIpv6 ? addrIpv6.address : '—'));
			}

			// Tab 1: 网络信息
			var dlModText = state.mcs.dlMod ? state.mcs.dlMod + ' (DL)' : '—';
			var ulModText = state.mcs.ulMod ? state.mcs.ulMod + ' (UL)' : '—';
			var mimoText = mimoSummary(state.mcs);

			tabPanes['tab-net'].innerHTML =
				'<table class="mt-info-table">' +
				'  <tr><td>网络制式</td><td>' + esc(c.sysMode ? primRat : '—') + '</td></tr>' +
				'  <tr><td>频段组合</td><td>' + esc(bandCombo) + '</td></tr>' +
				'  <tr><td>运营商</td><td>' + esc(state.operator || '—') + '</td></tr>' +
				'  <tr><td>连接时长</td><td>' + esc(duration) + '</td></tr>' +
				'  <tr><td>调制方式</td><td><span class="mt-pill-tag mt-pill-cyan">QAM</span> ' + esc(state.mcs.dlMod ? (dlModText + ' / ' + ulModText) : '— (模组未上报)') + '</td></tr>' +
				'  <tr><td>空间流 / 传输模式</td><td><span class="mt-pill-tag mt-pill-purple">MIMO</span> ' + esc(mimoText || '— (模组未上报)') + '</td></tr>' +
				'  <tr><td>物理小区 (PCI)</td><td>' + esc(c.pci != null && c.pci !== '' ? c.pci : '—') + '</td></tr>' +
				'  <tr><td>基站标识 (eNB/gNB)</td><td>' + esc(c.cid || '—') + (c.lac ? ' (TAC ' + esc(c.lac) + ')' : '') + '</td></tr>' +
				'</table>';

			// Tab 2: 设备信息（根据 ATI 真实模组上报，绝不写死 RM551E-GL）
			var avgT = '—';
			if (state.temps && state.temps.modem1) {
				avgT = state.temps.modem1 + ' ℃' + (state.temps.sub6GPA ? ' (基带 ' + state.temps.modem1 + '℃, PA ' + state.temps.sub6GPA + '℃)' : '');
			}
			/* 数据通信接口优先显示后端识别的物理网卡：state.usage.device 是后端按
			 * 「WAN 区域 ∩ USB 模组网口」识别、无模组口时回落到默认 WAN 口物理网卡
			 * 的结果（netdev 来源），每秒刷新且不依赖 netrate 是否成功；modem 来源
			 * 时该字段是 DS 来源标签，不能当网卡名用。之后才回落到速率采样值。 */
			var usageNetdev = (state.usage && state.usage.source !== 'modem'
				&& state.usage.device) ? state.usage.device : '';
			var sampledNetdev = (rateSample && rateSample.device) ? rateSample.device : '';
			var devIface = usageNetdev || state.deviceInterface || sampledNetdev || '—';
			var devIfaceTitle = usageNetdev
				? 'WAN 区域物理网卡：优先模组 USB 网口，未识别到时回落默认 WAN 口物理网卡，不绑定接口名'
				: ((state.deviceInterface || sampledNetdev)
					? '实时速率采样到的 WAN 网卡' : '暂未识别到 WAN 区域物理网卡');
			tabPanes['tab-dev'].innerHTML =
				'<table class="mt-info-table">' +
				'  <tr><td>模组型号</td><td>' + esc(state.modemInfo.model || '读取中...') + '</td></tr>' +
				'  <tr><td>制造厂商</td><td>' + esc(state.modemInfo.manufacturer || 'TD Tech Ltd.') + '</td></tr>' +
				'  <tr><td>固件版本</td><td>' + esc(state.modemInfo.fw || '—') + '</td></tr>' +
				'  <tr><td>模组 IMEI</td><td>' + esc(state.modemInfo.imei || '—') + '</td></tr>' +
				'  <tr><td>芯片温度概览</td><td>' + esc(avgT) + '</td></tr>' +
				'  <tr><td>数据通信接口</td><td title="' + esc(devIfaceTitle) + '">' + esc(devIface) + '</td></tr>' +
				'</table>';

			// Tab 3: SIM 卡信息 (完整真实显示 IMSI 与 ICCID，真实读取 AT+CPIN?)
			var simStat = offlineNow ? '未检测到模组' : (state.simStatus || '读取中...');
			var plmnStr = (c.mcc && c.mnc) ? (c.mcc + ' ' + c.mnc) : '—';
			var roamStr = flightNow ? '飞行模式（射频已关闭）' : (radioOff ? '—' : '未检测');
			if (!radioOff && state.diag && state.diag.reg) {
				roamStr = state.diag.reg.stat === 5 ? '已漫游' : (state.diag.reg.stat === 1 ? '非漫游 (本地网络)' : state.diag.reg.statText);
			} else if (!radioOff && state.networkStatus) {
				roamStr = state.networkStatus.indexOf('漫游') >= 0 ? '已漫游' : '非漫游 (本地网络)';
			}
			tabPanes['tab-sim'].innerHTML =
				'<table class="mt-info-table">' +
				'  <tr><td>SIM 卡状态</td><td>' + esc(simStat) + '</td></tr>' +
				'  <tr><td>运营商代码 (PLMN)</td><td>' + esc(plmnStr) + '</td></tr>' +
				'  <tr><td>网络注册与漫游</td><td>' + esc(roamStr) + '</td></tr>' +
				'  <tr><td>签约速率</td><td>' + esc(subRateText()) + '</td></tr>' +
				'  <tr><td title="来自 AT+C5GQOSRDP 数据承载的 5QI/QCI 字段，取不到时显示未上报">QoS 等级 (5QI / QCI)</td><td>' + esc(qosText()) + '</td></tr>' +
				'  <tr><td>IMSI</td><td>' + esc(state.modemInfo.imsi || '读取中...') + '</td></tr>' +
				'  <tr><td>ICCID</td><td>' + esc(state.modemInfo.iccid || '读取中...') + '</td></tr>' +
				'</table>';

			// Tab 4: APN 信息（读取 AT+CGDCONT 真实配置，绝不假写 cmiot5g）
			/* PDP 地址按 family 取值：parseCgpaddr 现在会返回双栈两条记录 */
			var pdpIpv4 = (state.diag.addrs || []).filter(function (a) { return a.family === 'IPv4'; })[0];
			var pdpIpv6 = (state.diag.addrs || []).filter(function (a) { return a.family === 'IPv6'; })[0];
			var ipv4 = state.dhcpv4.ipv4Address || (pdpIpv4 ? pdpIpv4.address : '—');
			var ipv6 = state.dhcpv6.ipv6Address || (pdpIpv6 ? pdpIpv6.address : '—');
			var gw = state.dhcpv4.gateway || '—';
			var dns = (state.dhcpv4.primaryDNS || '—') + (state.dhcpv4.secondaryDNS ? ' / ' + state.dhcpv4.secondaryDNS : '');
			var apnName = state.apn || '默认 (核心网自动分配)';
			var protoType = state.pdpType ? (state.pdpType === 'IPV4V6' ? 'IPv4 / IPv6 双栈' : (state.pdpType === 'IP' ? '仅 IPv4' : state.pdpType)) : 'IPv4 / IPv6 双栈';
			tabPanes['tab-apn'].innerHTML =
				'<table class="mt-info-table">' +
				'  <tr><td>APN 接入点</td><td>' + esc(apnName) + '</td></tr>' +
				'  <tr><td>数据通道 (CID)</td><td>' + (state.apnCid ? ('CID ' + esc(state.apnCid) + '（数据承载）') : '—') + '</td></tr>' +
				'  <tr><td>协议类型</td><td>' + esc(protoType) + '</td></tr>' +
				'  <tr><td>本机 IPv4</td><td>' + esc(ipv4) + '</td></tr>' +
				'  <tr><td>本机 IPv6</td><td>' + esc(ipv6) + '</td></tr>' +
				'  <tr><td>网关地址</td><td>' + esc(gw) + '</td></tr>' +
				'  <tr><td>DNS 服务器</td><td>' + esc(dns) + '</td></tr>' +
				'</table>';

			/* 射频关闭 / 无模组：四个页签统一输出真实占位，不保留过期驻网信息 */
			if (radioOff) {
				tabPanes['tab-net'].innerHTML =
					'<table class="mt-info-table">' +
					'  <tr><td>模组 / 射频状态</td><td>' + esc(radioOffHint) + '</td></tr>' +
					'  <tr><td>网络制式</td><td>—</td></tr>' +
					'  <tr><td>频段组合</td><td>—</td></tr>' +
					'  <tr><td>运营商</td><td>—</td></tr>' +
					'  <tr><td>数据连接</td><td>—</td></tr>' +
					'</table>';
				tabPanes['tab-apn'].innerHTML =
					'<table class="mt-info-table">' +
					'  <tr><td>数据连接</td><td>' + esc(radioOffHint) + '</td></tr>' +
					'  <tr><td>APN 接入点</td><td>—</td></tr>' +
					'  <tr><td>本机 IPv4</td><td>—</td></tr>' +
					'  <tr><td>本机 IPv6</td><td>—</td></tr>' +
					'</table>';
				if (offlineNow) {
					var offHtml =
						'<table class="mt-info-table">' +
						'  <tr><td>模组状态</td><td>未检测到模组</td></tr>' +
						'  <tr><td>说明</td><td>未发现可用的 USB 模组，或 AT 通道正在重连；插入模组后页面会自动恢复。</td></tr>' +
						'</table>';
					tabPanes['tab-dev'].innerHTML = offHtml;
					tabPanes['tab-sim'].innerHTML = offHtml;
				}
			}
		}

		/* ---------- 载波聚合渲染 (折叠面板内部，严格根据设备上报真实数据) ---------- */
		function renderCarriersAdv() {
			if (!carrierBox) return;
			carrierBox.innerHTML = '';
			if (isModemOffline()) {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(239,68,68,0.05); border-radius:10px; border:1px dashed rgba(239,68,68,0.28); font-size:12.5px; text-align:center; color:var(--mt5700-text-secondary);">' +
					'  <span class="mt-pill-tag" style="background:rgba(239,68,68,0.15); color:#ef4444; margin-right:8px;">未检测到模组</span> 未发现可用的 USB 模组，载波聚合信息暂不可用' +
					'</div>';
				return;
			}
			if (isFlightMode()) {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(148,163,184,0.06); border-radius:10px; border:1px dashed rgba(148,163,184,0.3); font-size:12.5px; text-align:center; color:var(--mt5700-text-secondary);">' +
					'  <span class="mt-pill-tag" style="background:rgba(148,163,184,0.18); color:var(--mt5700-text-secondary); margin-right:8px;">飞行模式</span> 射频已关闭，载波聚合与分量载波遥测暂停' +
					'</div>';
				return;
			}
			var list = state.carriers || [];
			var caSt = state.caStatus || { state: 'pending' };

			/* SCC 信号缺失原因文案（issue #39）：保持真实空值，补充可解释状态 */
			function getSignalReasonText(reason) {
				switch (reason) {
					case 'at-error': return '辅站查询失败（AT ERROR 或后端报错），模组未返回有效测量';
					case 'no-measurement': return '已取得载波频点/带宽，未取得独立信号测量';
					case 'timeout': return '辅站查询超时';
					case 'not-applicable': return '当前制式不适用该辅站查询';
					case 'unavailable': return 'AT 通道暂不可用（后端未就绪或已熔断），本轮未发起辅站查询';
					case 'not-queried': return '辅站查询本轮尚未执行，等待下一轮刷新';
					default: return '';
				}
			}

			// 1. 查询待刷新状态 (避免直接当作单载波)
			if (caSt.state === 'pending') {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(59,130,246,0.04); border-radius:10px; border:1px dashed rgba(59,130,246,0.25); font-size:12.5px; text-align:center; color:var(--mt5700-text-secondary);">' +
					'  <span class="mt-pill-tag mt-pill-cyan" style="margin-right:8px;">待刷新</span> 正在获取模组载波聚合配置与分量波遥测数据，请稍候...' +
					'</div>';
				return;
			}

			// 2. 查询失败状态 (避免直接当作单载波)
			if (caSt.state === 'error') {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(239,68,68,0.04); border-radius:10px; border:1px dashed rgba(239,68,68,0.25); font-size:12.5px; text-align:center; color:var(--mt5700-text-secondary);">' +
					'  <span class="mt-pill-tag" style="background:rgba(239,68,68,0.15); color:#ef4444; margin-right:8px;">未知</span> 模组载波信息读取异常（待下轮重试，未确认单/多载波）' +
					'</div>';
				return;
			}

			// 3. 数据过期状态
			if (caSt.state === 'expired') {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(234,179,8,0.04); border-radius:10px; border:1px dashed rgba(234,179,8,0.25); font-size:12.5px; text-align:center; color:var(--mt5700-text-secondary);">' +
					'  <span class="mt-pill-tag" style="background:rgba(234,179,8,0.15); color:#eab308; margin-right:8px;">待刷新</span> 载波遥测数据已过期（等待重新同步，未判定单载波）' +
					'</div>';
				return;
			}

			// 4. 未驻网
			if (!list.length) {
				carrierBox.innerHTML =
					'<div style="padding:14px 16px; background:rgba(128,128,128,0.04); border-radius:10px; border:1px dashed rgba(128,128,128,0.25); font-size:12.5px; text-align:center; color:var(--mt5700-text-muted);">' +
					'  模组未驻留蜂窝网络，暂无活动分量载波' +
					'</div>';
				return;
			}

			// 5. 渲染各分量载波卡片（区分 PCC 与 SCC，信号指标取值与单位严格与 AT 响应一致）
			var isCA = list.length > 1;
			var caHtml = '<div style="display:flex; flex-direction:column; gap:10px;">';

			if (isCA) {
				caHtml +=
					'<div style="display:flex; justify-content:space-between; align-items:center; padding:2px 4px 6px;">' +
					'  <div style="font-size:13px; font-weight:600; color:var(--mt5700-green); display:flex; align-items:center; gap:6px;">' +
					'    <span class="mt-beacon-dot" style="background:var(--mt5700-green);"></span>' +
					'    载波聚合已激活 · 共 ' + list.length + ' 个活动分量波 (PCC + ' + (list.length - 1) + ' 个 SCC)' +
					'  </div>' +
					'</div>';
			}

			list.forEach(function (c, i) {
				var isPcc = c.isPcc || (i === 0);
				var roleTitle = isPcc ? '主载波 (PCC)' : ('辅载波 (SCC' + (c.sccIndex || i) + ')');
				var tag = formatBandTag(c.sysMode, c.band);
				var freqStr = getCarrierFreq(c);
				var bwStr = getCarrierBw(c);
				var fcn = c.dlFcn || '—';
				var pciStr = c.pci != null ? String(c.pci) : '—';

				// 信号指标：严格与模组 AT 原始响应一致，未上报显示 '—'，绝不拿主载波值冒充辅载波
				var rsrpStr = (c.rsrp != null && !isNaN(c.rsrp)) ? (c.rsrp + ' dBm') : '—';
				var rsrqStr = (c.rsrq != null && !isNaN(c.rsrq)) ? (c.rsrq + ' dB') : '—';
				var sinrStr = (c.sinr != null && !isNaN(c.sinr)) ? (c.sinr + ' dB') : (c.rssi != null ? ('RSSI ' + c.rssi + ' dBm') : '—');
				var measExtra = c.measType && c.measType !== '—' && c.measType !== 'Serving' ? (' · ' + c.measType) : '';

				/* SCC 信号缺失原因说明（issue #39）：仅在 SCC 且全部信号为空时显示 */
				var sigReasonText = (!isPcc && c.signalReason && c.rsrp == null && c.rsrq == null && c.sinr == null && c.rssi == null)
					? getSignalReasonText(c.signalReason) : '';

				caHtml +=
					'<div class="mt-carrier-card-item" style="padding:12px 16px; background:var(--mt5700-subtle-bg); border-radius:10px; border:1px solid var(--mt5700-border-subtle); display:flex; justify-content:space-between; align-items:center; flex-wrap:wrap; gap:12px;">' +
					'  <div style="display:flex; align-items:center; gap:10px; min-width:240px;">' +
					'    <span class="mt-beacon-dot" style="background:' + (isPcc ? 'var(--mt5700-accent)' : 'var(--mt5700-green)') + ';"></span>' +
					'    <div>' +
					'      <div style="display:flex; align-items:center; gap:6px;">' +
					'        <strong style="color:var(--mt5700-text); font-size:13px;">' + roleTitle + '</strong>' +
					'        <span class="mt-pill-tag ' + (isPcc ? 'mt-pill-cyan' : 'mt-pill-purple') + '">' + esc(tag) + '</span>' +
					'      </div>' +
					'      <div style="font-size:12px; color:var(--mt5700-text-secondary); margin-top:3px;">' +
					'        ' + (freqStr ? ('中心频率: <span style="color:var(--mt5700-text); font-weight:600;">' + esc(freqStr) + '</span> · ') : '') +
					'        ' + (bwStr ? ('带宽: ' + esc(bwStr) + ' · ') : '') +
					'        频点: ' + esc(fcn) + ' · PCI: ' + esc(pciStr) + esc(measExtra) +
					'      </div>' +
					'    </div>' +
					'  </div>' +
					'  <div style="display:flex; align-items:center; gap:14px; flex-wrap:wrap;">' +
					'    <div style="text-align:right; min-width:68px;">' +
					'      <div style="font-size:11px; color:var(--mt5700-text-muted);">RSRP</div>' +
					'      <div style="font-family:monospace; font-size:13px; font-weight:700; color:' + (c.rsrp != null ? 'var(--mt5700-cyan)' : 'var(--mt5700-text-muted)') + ';">' + esc(rsrpStr) + '</div>' +
					'    </div>' +
					'    <div style="text-align:right; min-width:58px;">' +
					'      <div style="font-size:11px; color:var(--mt5700-text-muted);">RSRQ</div>' +
					'      <div style="font-family:monospace; font-size:13px; font-weight:700; color:' + (c.rsrq != null ? 'var(--mt5700-purple)' : 'var(--mt5700-text-muted)') + ';">' + esc(rsrqStr) + '</div>' +
					'    </div>' +
					'    <div style="text-align:right; min-width:58px;">' +
					'      <div style="font-size:11px; color:var(--mt5700-text-muted);">SINR</div>' +
					'      <div style="font-family:monospace; font-size:13px; font-weight:700; color:' + (c.sinr != null ? 'var(--mt5700-green)' : 'var(--mt5700-text-muted)') + ';">' + esc(sinrStr) + '</div>' +
					'    </div>' +
					(sigReasonText ? ('    <div style="font-size:10.5px; color:var(--mt5700-text-muted); text-align:right; min-width:180px; padding-top:3px; margin-top:2px; border-top:1px dashed rgba(128,128,128,0.15);">' + sigReasonText + '</div>') : '') +
					'  </div>' +
					'</div>';
			});

			if (!isCA) {
				caHtml +=
					'<div style="padding:10px 14px; background:rgba(139,92,246,0.04); border-radius:8px; border:1px solid rgba(139,92,246,0.15); font-size:12px; color:var(--mt5700-text-secondary); margin-top:2px;">' +
					'  <strong style="color:var(--mt5700-text);">当前处于单载波运行模式</strong> · 模组或基站当前未激活辅分量载波 (SCC) 聚合' +
					'</div>';
			}

			caHtml += '</div>';
			carrierBox.innerHTML = caHtml;
		}

		/* ---------- 芯片温度分档表（唯一实现） ----------
		 * 为什么是 6 档而不是 3 档：三档只有「正常 / 偏高 / 过热」，40℃ 与 52℃
		 * 会显示成同一个档，看不出季节性的缓慢升温；而散热判断恰恰需要这层分辨率。
		 *
		 * 这张表同时被三处消费，必须只此一份：
		 *   1) 温度格子的着色（tempLevel → CSS 变量）；
		 *   2) 卡片的整体定级（按最热通道取档，见 renderTempAdv）；
		 *   3) tests/mock-modem/temp-level-test.js —— 它按字面量正则从本文件抽取
		 *      阈值表与函数体，改了写法（例如换用箭头函数/对象常量）测试会直接
		 *      报「无法从源码抽取温度逻辑」而不是静默放过。
		 * 曾把它当零引用导出从 mt5700.js 删掉过，渲染侧退回三档内联阈值，
		 * mt5700.css 里的 temp-* 六档色从此无人写 —— 别再拆开。
		 */
		var TEMP_LEVELS = [
			{ level: 'high',   min: 77 },
			{ level: 'hot',    min: 69 },
			{ level: 'warm',   min: 61 },
			{ level: 'normal', min: 53 },
			{ level: 'cool',   min: 35 },
			{ level: 'cold',   min: -Infinity }
		];

		/* 温度值 → 档位（cold/cool/normal/warm/hot/high）；无效值返回 null。
		 * 0 与负值都视为「没读到」：0℃ 的基带结温是传感器未初始化的表现，
		 * 把它当真实读数会画出满格绿色的假温度。 */
		function tempLevel(value) {
			var v = parseFloat(value);
			if (isNaN(v) || v <= 0) return null;
			for (var i = 0; i < TEMP_LEVELS.length; i++) {
				if (v >= TEMP_LEVELS[i].min) return TEMP_LEVELS[i].level;
			}
			return null;
		}

		/* 档位 → 颜色变量。只用 mt5700.css 里**确实存在**的主题变量：
		 *   danger（红）/ amber（橙）/ green（绿）/ cyan（蓝）/ text-muted（灰）。
		 * 六档要挤进五个色，故 warm 与 hot 共用 amber，靠档位文案区分。
		 * --mt5700-orange / --mt5700-blue 都不在色板里，写
		 * var(--mt5700-orange, #xxx) 虽然能靠兜底色渲染，但暗色主题下那一格
		 * 不会跟着变 —— 不引入色板外的变量。 */
		function tempColor(level) {
			switch (level) {
				case 'high': return 'var(--mt5700-danger)';
				case 'hot':
				case 'warm': return 'var(--mt5700-amber)';
				case 'normal': return 'var(--mt5700-green)';
				case 'cool': return 'var(--mt5700-cyan)';
				case 'cold': return 'var(--mt5700-cyan)';
				default: return 'var(--mt5700-text-muted)';
			}
		}

		/* 档位 → 中文短语（卡片整体定级用） */
		function tempLevelText(level) {
			switch (level) {
				case 'high': return '过高';
				case 'hot': return '偏高';
				case 'warm': return '偏暖';
				case 'normal': return '正常';
				case 'cool': return '温和';
				case 'cold': return '低温';
				default: return '未知';
			}
		}

		/* 档位 → Mt5700.badge 的 kind */
		function tempBadgeKind(level) {
			switch (level) {
				case 'high': return 'danger';
				case 'hot': return 'warning';
				case 'warm': return 'warning';
				case 'cold': return 'neutral';
				default: return 'info';
			}
		}

		/* ---------- 芯片温度渲染 (折叠面板内部，严格根据设备 AT^CHIPTEMP 真实上报) ---------- */
		function renderTempAdv() {
			tempBody.innerHTML = '';
			var t = state.temps || {};
			/* 查询失败/未就绪时显示占位符，不能用 47/46/43.3 这类合成默认值
			 * 冒充实测结温 —— 用户会拿假温度去做散热判断。 */
			/* 手册 17.1.1：^CHIPTEMP 恒定上报 12 路传感器（sub3G/sub6G/MIMO/TCXO/
			 * peri1/peri2/ap1/ap2/modem1/modem2/bbp1/bbp2），全部展示，
			 * 只挑 7 路会把 bbp/peri 的偏高悄悄藏起来。 */
			var items = [
				{ label: 'Sub3G PA', value: t.sub3GPA },
				{ label: 'Sub6G PA', value: t.sub6GPA },
				{ label: 'MIMO PA', value: t.mimoPa },
				{ label: 'TCXO 晶振', value: t.tcxo },
				{ label: 'Peri1 外设', value: t.peri1 },
				{ label: 'Peri2 外设', value: t.peri2 },
				{ label: 'AP1 主控', value: t.ap1 },
				{ label: 'AP2 核心', value: t.ap2 },
				{ label: 'Modem1 基带', value: t.modem1 },
				{ label: 'Modem2 基带', value: t.modem2 },
				{ label: 'BBP1 基带处理', value: t.bbp1 },
				{ label: 'BBP2 基带处理', value: t.bbp2 }
			];
			var hasAnyTemp = items.some(function (it) { return it.value != null && !isNaN(parseFloat(it.value)); });
			if (!hasAnyTemp) {
				tempBody.innerHTML = '<div style="padding:16px; text-align:center; color:var(--mt5700-text-muted); font-size:12.5px;">暂无芯片温度遥测数据（模组未上报或查询超时）</div>';
				if (tempBadge) {
					tempBadge.innerHTML = '';
					tempBadge.appendChild(Mt5700.badge('温度未获取', 'neutral'));
				}
				return;
			}

			var maxC = 0, sumC = 0, nC = 0;
			items.forEach(function (it) {
				/* 汇总口径与 tempLevel 一致：v <= 0 是传感器未初始化，不是真实读数。
				 * 不排除的话，全 0 时徽章会写「最高 0 ℃ · 均温 0 ℃」而格子全是「—」，
				 * 部分 0 时均温也会被向下拉偏。 */
				var v = parseFloat(it.value);
				if (!isNaN(v) && v > 0) {
					if (v > maxC) maxC = v;
					sumC += v;
					nC++;
				}
			});
			var avgC = nC ? (sumC / nC).toFixed(1) : null;

			var grid = E('div', { 'class': 'mt-temp-grid' });
			items.forEach(function (it) {
				var lv = tempLevel(it.value);
				var has = lv != null;
				var v = has ? parseFloat(it.value) : 0;
				/* 格子着色与卡片定级共用同一张分档表，避免「格子黄、徽章绿」的自相矛盾 */
				var color = tempColor(lv);
				var pct = has ? Math.min(100, (v / 85) * 100) : 0;
				var cell = E('div', { 'class': 'mt-temp-cell temp-' + (lv || 'unknown'),
					'style': 'background:var(--mt5700-subtle-bg); padding:10px; border-radius:8px; text-align:center; border:1px solid var(--mt5700-border-subtle);' }, [
					E('div', { 'style': 'font-size:11px; color:var(--mt5700-text-muted); font-weight:600;' }, it.label),
					E('div', { 'style': 'font-size:15px; font-weight:800; font-family:monospace; color:' + color + '; margin:4px 0;' }, has ? (v + ' ℃') : '—'),
					E('div', { 'style': 'height:4px; background:rgba(0,0,0,0.08); border-radius:2px; overflow:hidden;' }, [
						E('div', { 'style': 'width:' + pct + '%; height:100%; background:' + color + '; border-radius:2px;' })
					])
				]);
				grid.appendChild(cell);
			});
			tempBody.appendChild(grid);

			if (tempBadge) {
				/* 定级与格子的着色同一口径（都走 tempLevel 六档表）。
				 * 早先这里恒写「温和」——那是已删除的 tempLevel 分级留下的死文案，
				 * 会让 90℃ 的 PA 也显示成温和。散热看的是最热的结温，
				 * 故按最高通道定级，同时给出均温参考。 */
				tempBadge.innerHTML = '';
				var worst = tempLevel(maxC);
				/* 一路有效读数都没有时不写 0——「最高 0 ℃」会被当成真实结温 */
				var maxShow = nC ? maxC : '—';
				tempBadge.appendChild(Mt5700.badge(
					'最高 ' + maxShow + ' ℃ · 均温 ' + (avgC === null ? '—' : avgC) + ' ℃ · ' + tempLevelText(worst),
					tempBadgeKind(worst)));
			}
		}

		/* ---------- 深度网络诊断渲染 (折叠面板内部，真实设备遥测) ---------- */
		function renderDiagAdv() {
			diagBox.innerHTML = '';
			var d = state.diag;
			/* 查询未完成/失败时如实显示占位符：把「没查到」画成「已注册 5G」
			 * 或「23 dBm 正常发射」，用户会拿着假状态去排障。 */
			var endcTag = d.endc ? (d.endc.established ? '已建立 (ENDC 启用)' : '未建立') : '—';
			var regVal = d.reg ? (d.reg.statText + (d.reg.act ? ' · ' + d.reg.act : '')) : (state.networkStatus || '—');
			var txVal = '—';
			/* 发射功率优先取 NR（AT^NTXPOWER?）：ENDC/SA 场景只有 NR 有上报，
			 * 无 NR 数据时再回退 GUL（AT^TXPOWER?，纯 LTE 场景）。 */
			var nrTx = (d.nrTx || []).filter(function (c) { return c.pusch != null || c.pucch != null; });
			if (nrTx.length === 1) {
				txVal = (nrTx[0].pusch != null ? nrTx[0].pusch + ' dBm' : '—') + ' / ' + (nrTx[0].pucch != null ? nrTx[0].pucch + ' dBm' : '—');
			} else if (nrTx.length > 1) {
				txVal = nrTx.map(function (c, i) {
					return '载波' + (i + 1) + ' ' + (c.pusch != null ? c.pusch : '—') + ' / ' + (c.pucch != null ? c.pucch : '—');
				}).join('；') + ' dBm';
			} else if (d.tx && (d.tx.pusch != null || d.tx.pucch != null)) {
				txVal = (d.tx.pusch != null ? d.tx.pusch + ' dBm' : '—') + ' / ' + (d.tx.pucch != null ? d.tx.pucch + ' dBm' : '—');
			}

			var rows = [
				['ENDC 双连接状态', endcTag],
				['5GC 分组网络注册', regVal],
				['TAC / 物理小区', (d.reg && d.reg.tac ? d.reg.tac : (state.cell.lac || '—')) + ' / ' + (state.cell.cid || '—')],
				['上行发射功率 (PUSCH / PUCCH)', txVal]
			];
			diagBox.appendChild(Mt5700.table(['诊断项目', '当前设备状态'], rows, { striped: true }));
		}

		/* ---------- 调制方式与空间流动态 SVG 渲染 (折叠面板内部，真实读取 AT^MCS) ---------- */

		/*
		 * 空间流文案。手册里没有「当前 rank / N 层 MIMO」这一项：
		 *   - AT^MCS（13.22）只给 direction、rat、MCS 表号与各码字 MCS；
		 *   - AT^TRANSMODE?（13.31）只给 LTE 的传输模式 TM1~TM10。
		 * 早先把 ^MCS 的 f1（制式标志 0=LTE/1=NR）当成层数显示，NR 下恒为
		 * 「1 层」、LTE 下为「0 层」，是假数据。现在只报两个真实量：
		 * LTE 传输模式 + 下行码字数（2 码字即两流空间复用）。
		 */
		function mimoSummary(m) {
			var parts = [];
			if (m.tm) parts.push(m.tm);
			if (m.dlCw != null) parts.push('下行 ' + m.dlCw + ' 码字');
			if (m.ulCw != null) parts.push('上行 ' + m.ulCw + ' 码字');
			return parts.join(' · ');
		}

		function renderMcsAdv() {
			mcsBody.innerHTML = '';
			var m = state.mcs;
			var dlMod = m.dlMod || '';
			var ulMod = m.ulMod || '';
			var mimoText = mimoSummary(m);

			var visualWrap = E('div', { 'class': 'mt-mcs-visual-grid' });

			// 1. 调制方式 (QAM 星座图动态矢量 SVG)
			var qamBox = E('div', { 'class': 'mt-mcs-box' });
			var qamTitle = E('div', { 'class': 'mt-mcs-header' }, [
				E('span', { 'class': 'mt-mcs-tag mt-tag-cyan' }, 'QAM 星座图'),
				E('span', { 'class': 'mt-mcs-desc' }, dlMod ? ('下行 ' + dlMod + (ulMod ? ' · 上行 ' + ulMod : '')) : '模组上报读取中...')
			]);
			qamBox.appendChild(qamTitle);
			qamBox.appendChild(Mt5700.constellationSvg(dlMod || 'QPSK'));
			visualWrap.appendChild(qamBox);

			// 2. 空间流 (按下行码字数绘制空间流，LTE 另标传输模式)
			var mimoBox = E('div', { 'class': 'mt-mcs-box' });
			var mimoTitle = E('div', { 'class': 'mt-mcs-header' }, [
				E('span', { 'class': 'mt-mcs-tag mt-tag-purple' }, '空间流 / 传输模式'),
				E('span', { 'class': 'mt-mcs-desc' }, mimoText || '模组上报读取中...')
			]);
			mimoBox.appendChild(mimoTitle);
			mimoBox.appendChild(Mt5700.mimoSvg(m.dlCw != null ? m.dlCw : 1));
			visualWrap.appendChild(mimoBox);

			mcsBody.appendChild(visualWrap);

			var rows = [
				['下行调制方式 (DL)', dlMod ? (dlMod + ' (MCS ' + (m.dlMcs != null ? m.dlMcs : '—') + ')') : '— (模组未上报)'],
				['上行调制方式 (UL)', ulMod ? (ulMod + ' (MCS ' + (m.ulMcs != null ? m.ulMcs : '—') + ')') : '— (模组未上报)'],
				['下行空间流数 (码字)', m.dlCw != null ? (m.dlCw + ' 码字空间复用') : '— (模组未上报)'],
				['上行空间流数 (码字)', m.ulCw != null ? (m.ulCw + ' 码字') : '— (模组未上报)'],
				['LTE 传输模式', m.tm || '— (仅 LTE 上报)']
			];
			mcsBody.appendChild(Mt5700.table(['链路参数', '当前工作状态'], rows, { striped: true }));
		}

		/* ==========================================================================
		   6. 周期轮询与数据刷新 (完全保持原有后端 RPC 接口不变)
		   ========================================================================== */

		/* 频点反推频段：映射表统一收敛在 Parse.bandFromArfcn（单一来源），
		 * 保留函数名与返回字符串的契约，供 syncCarriers 与下方测试切片使用 */
		function getBandFromNrArfcn(arfcn) {
			return Parse.bandFromArfcn('NR', arfcn);
		}

		function getBandFromLteArfcn(arfcn) {
			return Parse.bandFromArfcn('LTE', arfcn);
		}

		/*
		 * SCC 是否真的拿到了可用读数（issue #41 Codex review）。
		 *
		 * Parse.carrierSignalFor() 只要 ARFCN 命中就返回对象，测量字段是原样
		 * 拷贝的 —— 模组上报了辅小区却没带测量时，pci/rsrp/rsrq/sinr 全是 null。
		 * 所以「匹配上了」不等于「有读数」，判据必须和渲染层的破折号对齐：
		 * RSRP/RSRQ/SINR/RSSI 全空就按缺测处理，补上可解释的原因。
		 * HFREQINFO 分支同步透传 rssi，渲染层第三列才能用 RSSI 兜底显示。
		 */
		function hasUsableSignal(sig) {
			return !!sig && (sig.rsrp != null || sig.rsrq != null || sig.sinr != null || sig.rssi != null);
		}

		/*
		 * 计算 SCC 信号缺失的原因（issue #39）。
		 *
		 * 区分三个层次：
		 *   - 这一轮到底有没有发出请求（atStatus 为 null 表示还没查过）
		 *   - 传输层是快速失败、超时，还是拿到了响应
		 *   - AT 最终响应是 OK、ERROR、NONE，以及是否解析出可关联的独立测量
		 *
		 * 返回：
		 *   'at-error'       —— AT 命令返回 ERROR（模组拒绝或参数不支持）
		 *   'no-measurement' —— AT 命令成功（OK/NONE/空），但未返回可关联的独立测量
		 *   'timeout'        —— 请求已发出，在超时预算内无响应
		 *   'unavailable'    —— 请求根本没发出（后端未就绪 / 通道熔断，秒回失败）
		 *   'not-queried'    —— 本轮尚未执行辅站查询
		 *   'not-applicable' —— 该制式没有对应的辅站查询命令
		 *
		 * 绝不复制 PCC 读数或填 0；缺测就如实说明缺测原因。
		 */
		function computeSccSignalReason(atStatus, carrier) {
			var st = atStatus || {};
			var mode = (carrier && carrier.sysMode) || 'NR';
			/* ^MONSSC 只上报 NR 辅站，^CASCELLINFO? 只上报 LTE 辅站；
			 * 2G/3G 载波两者都不适用，不能说成「未返回测量」。 */
			if (mode !== 'NR' && mode !== 'LTE') return 'not-applicable';
			var status = mode === 'LTE' ? st.cascell : st.monssc;
			if (status === 'error') return 'at-error';
			if (status === 'timeout') return 'timeout';
			if (status === 'unavailable') return 'unavailable';
			if (status === null || status === undefined) return 'not-queried';
			return 'no-measurement';
		}

		function syncCarriers() {
			var now = Date.now();
			var rawHfreq = state.rawHfreq || [];
			var secNR = state.secondaryNR || [];
			var secLTE = state.secondaryLTE || [];
			var cell = state.cell || {};

		var merged = [];

			// 1. 主载波 (PCC) 组装
			if (rawHfreq.length > 0) {
				var p0 = rawHfreq[0];
				var p0Band = p0.band || cell.band || (p0.sysMode === 'NR' ? getBandFromNrArfcn(p0.dlFcn) : getBandFromLteArfcn(p0.dlFcn));
				merged.push({
					isPcc: true,
					carrierRole: 'PCC',
					sysMode: p0.sysMode || cell.sysMode || 'NR',
					band: p0Band,
					dlFcn: p0.dlFcn || cell.channel || '',
					dlFreqKHz: p0.dlFreqKHz || 0,
					dlBwKHz: p0.dlBwKHz || 0,
					pci: cell.pci != null && cell.pci !== '' ? cell.pci : null,
					rsrp: cell.rsrp != null ? cell.rsrp : null,
					rsrq: cell.rsrq != null ? cell.rsrq : null,
					sinr: cell.sinr != null ? cell.sinr : null,
					measType: 'Serving'
				});
			} else if (cell.channel) {
				var pccBand = cell.band || (cell.sysMode === 'NR' ? getBandFromNrArfcn(cell.channel) : getBandFromLteArfcn(cell.channel));
				merged.push({
					isPcc: true,
					carrierRole: 'PCC',
					sysMode: cell.sysMode || 'NR',
					band: pccBand,
					dlFcn: cell.channel,
					dlFreqKHz: (cell.sysMode === 'NR' && pccBand === '41') ? parseInt(cell.channel, 10) * 5 : 0,
					dlBwKHz: 0,
					pci: cell.pci != null && cell.pci !== '' ? cell.pci : null,
					rsrp: cell.rsrp != null ? cell.rsrp : null,
					rsrq: cell.rsrq != null ? cell.rsrq : null,
					sinr: cell.sinr != null ? cell.sinr : null,
					measType: 'Serving'
				});
			}

			// 2. 匹配与扩展辅载波 (SCC)
			var sccCounter = 1;
			for (var hi = 1; hi < rawHfreq.length; hi++) {
				var h = rawHfreq[hi];
				var sig = Parse.carrierSignalFor(h, secNR, secLTE);
				var hBand = h.band || (h.sysMode === 'NR' ? getBandFromNrArfcn(h.dlFcn) : getBandFromLteArfcn(h.dlFcn));
				var sigReason = null;
				/* 匹配到小区 ≠ 拿到读数：ARFCN 命中但测量全空时同样要给原因 */
				if (!hasUsableSignal(sig)) sigReason = computeSccSignalReason(state.secondaryATStatus, h);
				merged.push({
					isPcc: false,
					carrierRole: 'SCC',
					sccIndex: sccCounter++,
					sysMode: h.sysMode || 'NR',
					band: hBand,
					dlFcn: h.dlFcn || '',
					dlFreqKHz: h.dlFreqKHz || 0,
					dlBwKHz: h.dlBwKHz || 0,
					pci: sig ? sig.pci : null,
					rsrp: sig ? sig.rsrp : null,
					rsrq: sig ? sig.rsrq : null,
					sinr: sig ? sig.sinr : null,
					rssi: sig && sig.rssi != null ? sig.rssi : null,
					measType: sig ? sig.measType : null,
					signalReason: sigReason
				});
			}

			// 3. 找出 HFREQINFO 未覆盖但 MONSSC / CASCELLINFO 已上报的活动辅载波（确保辅载波不丢）
			var orphan = Parse.unmatchedSecondaries(rawHfreq, secNR, secLTE);
			if (orphan.nr && orphan.nr.length > 0) {
				orphan.nr.forEach(function (nCell) {
					var nBand = getBandFromNrArfcn(nCell.arfcn);
					var freqKHz = (nBand === '41') ? nCell.arfcn * 5 : 0;
					merged.push({
						isPcc: false,
						carrierRole: 'SCC',
						sccIndex: sccCounter++,
						sysMode: 'NR',
						band: nBand,
						dlFcn: String(nCell.arfcn),
						dlFreqKHz: freqKHz,
						dlBwKHz: 0,
						pci: nCell.pci != null ? nCell.pci : null,
						rsrp: nCell.rsrp != null ? nCell.rsrp : null,
						rsrq: nCell.rsrq != null ? nCell.rsrq : null,
						sinr: nCell.sinr != null ? nCell.sinr : null,
						measType: nCell.measType || 'SSB',
						signalReason: hasUsableSignal(nCell) ? null : computeSccSignalReason(state.secondaryATStatus, { sysMode: 'NR' })
					});
				});
			}

			if (orphan.lte && orphan.lte.length > 0) {
				orphan.lte.forEach(function (lCell) {
					var lBand = lCell.band ? String(lCell.band) : (getBandFromLteArfcn(lCell.dlArfcn) || '');
					var freqKHz = lCell.dlFreq ? Math.round(lCell.dlFreq * 1000) : 0;
					var bwKHz = lCell.dlBandwidth ? Math.round(lCell.dlBandwidth * 1000) : 0;
					merged.push({
						isPcc: false,
						carrierRole: 'SCC',
						sccIndex: sccCounter++,
						sysMode: 'LTE',
						band: lBand,
						dlFcn: lCell.dlArfcn != null ? String(lCell.dlArfcn) : '',
						dlFreqKHz: freqKHz,
						dlBwKHz: bwKHz,
						pci: lCell.pci != null ? lCell.pci : null,
						rsrp: lCell.rsrp != null ? lCell.rsrp : null,
						rsrq: lCell.rsrq != null ? lCell.rsrq : null,
						sinr: null,
						rssi: lCell.rssi != null ? lCell.rssi : null,
						signalReason: hasUsableSignal(lCell) ? null : computeSccSignalReason(state.secondaryATStatus, { sysMode: 'LTE' })
					});
				});
			}

		state.carriers = merged;

		/*
		 * 状态收口（唯一判据入口，杜绝"查询异常被当成单载波"）：
		 *   - primaryOk / secondaryOk：undefined 表示本轮尚未查询，不算失败；
		 *   - 主载波频点查询失败时，即便只解析出 1 个载波也不能下"单载波"结论，
		 *     因为此时根本无法确认有没有辅载波；
		 *   - 两次查询都成功却没有载波，说明模组明确未驻网 → 'none'；
		 *   - 其余情况按"是否已过期 / 是否曾成功过"落到 expired / error / pending。
		 */
		/* 只有明确的 true 才算成功：初值为 null（尚未查询），不能当成功用 */
		var primaryOk = state.hfreqSuccess === true;
		var secondaryOk = state.secondarySuccess === true;
		var stale = state.caStatus.lastSuccessTime > 0 && (now - state.caStatus.lastSuccessTime > 15000);

		if (merged.length > 1) {
			state.caStatus.state = 'ca';
			state.caStatus.lastSuccessTime = now;
		} else if (merged.length === 1 && primaryOk) {
			state.caStatus.state = 'single';
			state.caStatus.lastSuccessTime = now;
		} else if (merged.length === 0 && primaryOk && secondaryOk) {
			state.caStatus.state = 'none';
		} else {
			state.caStatus.state = stale ? 'expired' : (state.caStatus.lastSuccessTime > 0 ? 'error' : 'pending');
		}
	}

		/* 解析 AT+CFUN? 的功能模式；拿不到返回 null，不覆盖既有结论 */
		function parseCfunResult(res) {
			if (!res || res.success !== true || !res.data) return null;
			var m = String(res.data).match(/\+CFUN:\s*(\d+)/);
			if (!m) return null;
			var v = parseInt(m[1], 10);
			return isNaN(v) ? null : v;
		}

		function updateNetworkInfo() {
			var serving = null;

			/* 先读功能模式：飞行模式（CFUN=0/4）下射频已关，后续无线遥测都不再
			 * 具有意义；也避免旧读数被当成「正在搜索/已注册」继续展示。 */
			return atCommand('AT+CFUN?').then(function (cfunRes) {
				var cfun = parseCfunResult(cfunRes);
				if (cfun !== null) state.cfun = cfun;

				if (isModemOffline() || isFlightMode()) {
					renderRadioOffUI();
					return null;
				}

				return atCommand('AT^MONSC').then(function (monsc) {
					serving = (monsc.success && monsc.data) ? Mt5700d.parseMONSC(monsc.data) : null;
					return atCommand('AT^HFREQINFO?');
				}).then(function (hfreq) {
					state.hfreqSuccess = hfreq.success;
					/* 本轮信号采样的权威时刻取后端 nettime（应答自带 at_ms），
					 * 供趋势图横轴打点；不取浏览器时钟，避免手机时区/系统时间偏差。 */
					state.cell.at_ms = (hfreq && hfreq.at_ms != null) ? hfreq.at_ms : null;
					state.rawHfreq = (hfreq.success && hfreq.data) ? Mt5700d.parseHFREQINFO(hfreq.data) : [];
					if (serving) {
						state.cell.mcc = serving.mcc; state.cell.mnc = serving.mnc;
						state.cell.lac = serving.lac; state.cell.cid = serving.cid;
						state.cell.channel = serving.channel; state.cell.pci = serving.pci;
						if (serving.rsrp != null) state.cell.rsrp = serving.rsrp;
						if (serving.rsrq != null) state.cell.rsrq = serving.rsrq;
						if (serving.sinr != null) state.cell.sinr = serving.sinr;
						if (serving.sysMode) state.cell.sysMode = serving.sysMode;
					}
					var needHcsq = state.cell.rsrp == null || state.cell.rsrq == null || state.cell.sinr == null;
					if (!needHcsq) return null;
					return atCommand('AT^HCSQ?').then(function (hcsq) {
						var hcsqData = (hcsq.success && hcsq.data) ? Mt5700d.parseHCSQ(hcsq.data) : null;
						if (hcsqData) {
							if (state.cell.rsrp == null) state.cell.rsrp = hcsqData.rsrp;
							if (state.cell.rsrq == null) state.cell.rsrq = hcsqData.rsrq;
							if (state.cell.sinr == null) state.cell.sinr = hcsqData.sinr;
							if (!state.cell.sysMode && (hcsqData.networkMode === 'NR' || hcsqData.networkMode === 'LTE')) {
								state.cell.sysMode = hcsqData.networkMode;
							}
						}
						return null;
					});
				}).then(function () {
					syncCarriers();
					renderSignalUI();
					renderTabsUI();
					renderCarriersAdv();
				}).catch(function (e) {
					/*
					 * 这里无法判断是哪一步失败（MONSC / HFREQINFO / HCSQ / 渲染），
					 * 因此不再无条件把 hfreqSuccess 置 false —— 那样会让「信号正常、
					 * 只是辅助遥测偶发失败」的情况被误判成信号读取异常。
					 * HFREQINFO 自身的成败已在上一级 then 中如实记录。
					 */
					syncCarriers();
					renderCarriersAdv();
					renderTabsUI();
					console.warn('Network info update error:', e);
				});
			});
		}

		/*
		 * 把 sendCommand 的结果折算成 AT 终止状态（issue #41 / PR #42 Codex review）。
		 *
		 * 「传输失败」不等于「超时」，还要再分清是**谁**没响应。rpc.js 的 sendCommand
		 * 在 success:false 时带 cause，cause 一路来自三个层次：
		 *   timeout        —— 请求已发出但没等到响应：前端超时预算（rpc.js 的
		 *                     withTimeout 分支）、ucode 对后端的 nc 硬超时
		 *                     （mt5700.uc）、Rust 侧模组静默与排队预算耗尽
		 *                     （rpcserver.rs 的 at_failure_cause）
		 *   unavailable    —— 请求根本没发出，或后端本身不可用：
		 *                     not-connected、circuit-open、not-listening、no-nc、
		 *                     spawn-failed、no-reply
		 *   error          —— 模组回了 ERROR，或后端明确报了业务失败（cause 缺省）
		 * 原先一律记 'timeout'，后端掉线或通道熔断时页面会说「辅站查询超时」，
		 * 把通道故障误导成模组无响应，排障方向就带偏了。
		 */
		function atStatusFromResult(res) {
			if (res && res.success === true) return Parse.atStatusFromText(res.data);
			var cause = (res && res.cause) || '';
			if (cause === 'timeout') return 'timeout';
			if (cause === 'not-connected' || cause === 'circuit-open' || cause === 'not-listening'
				|| cause === 'no-nc' || cause === 'spawn-failed' || cause === 'no-reply') return 'unavailable';
			return 'error';
		}

		function loadSecondary() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCommand('AT^MONSSC').then(function (monssc) {
				state.secondaryNR = (monssc.success && monssc.data) ? Parse.parseMonsscAll(String(monssc.data)) : [];
				state.secondarySuccess = monssc.success;
				/* 记录 AT 终止状态：传输成功不等于 AT 命令成功（如 ERROR / NONE） */
				state.secondaryATStatus.monssc = atStatusFromResult(monssc);
				return atCommand('AT^CASCELLINFO?');
			}).then(function (cascell) {
				state.secondaryLTE = (cascell.success && cascell.data) ? Parse.parseCascellAll(String(cascell.data)) : [];
				if (cascell.success) state.secondarySuccess = true;
				state.secondaryATStatus.cascell = atStatusFromResult(cascell);
				syncCarriers();
				renderCarriersAdv();
				renderTabsUI();
			}).catch(function () {
				syncCarriers();
				renderCarriersAdv();
				renderTabsUI();
			});
		}

		function loadDiagnostics() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCommand('AT^LENDC?').then(function (lendc) {
				state.diag.endc = (lendc.success && lendc.data) ? Parse.parseLendc(lendc.data) : null;
				return atCommand('AT+C5GREG?');
			}).then(function (c5g) {
				state.diag.reg = (c5g.success && c5g.data) ? Parse.parseC5greg(c5g.data) : null;
				return atCommand('AT^TXPOWER?');
			}).then(function (txp) {
				state.diag.tx = (txp.success && txp.data) ? Parse.parseTxPower(txp.data) : null;
				/* NR 下 AT^TXPOWER? 恒返回 ERROR（该命令仅 GUL 有效），
				 * 必须再查 AT^NTXPOWER?（NR 各信道发射功率）才能拿到数据 */
				return atCommand('AT^NTXPOWER?');
			}).then(function (ntxp) {
				state.diag.nrTx = (ntxp.success && ntxp.data) ? Parse.parseNrTxPower(ntxp.data) : [];
				return atCommand('AT+CGPADDR');
			}).then(function (pdp) {
				state.diag.addrs = (pdp.success && pdp.data) ? Parse.parseCgpaddr(pdp.data) : [];
				renderDiagAdv();
			}).catch(function () {});
		}

		/*
		 * SSB 波束遥测（AT^NRSSBID?，手册 13.28）：
		 *   · 仅在 NR 连接态、且网侧配置了 Beam 测量时才会有有效值，其余情况模组
		 *     整包填无效值（SSB ID 0xFF / RSRP 0x7FFF），解析层已统一置 null；
		 *   · 单条回包较长，逐轮查询会挤占串口带宽，因此按轮次节流（每 3 轮 ≈ 15s）；
		 *   · 查询失败或网侧未配置时如实回落到「未上报 / 无信号」，不保留过期假象。
		 */
		var ssbPollTick = 0;
		var SSB_POLL_EVERY = 3;

		function loadSSB() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			ssbPollTick++;
			/* 已经拿到过数据就按节流间隔走；从未成功过则每轮都试，尽快给出真值 */
			if (ssbPollTick % SSB_POLL_EVERY !== 1 && state.ssb.lastSuccessTime > 0) {
				return Promise.resolve();
			}
			return atCommand('AT^NRSSBID?').then(function (res) {
				state.ssb.queried = true;
				var parsed = (res && res.success && res.data) ? Mt5700d.parseNRSSBID(res.data) : null;
				if (parsed && parsed.beams) {
					state.ssb.ok = true;
					state.ssb.lastSuccessTime = Date.now();
					state.ssb.pci = parsed.pci;
					state.ssb.beams = parsed.beams;
				} else {
					/* 命令通了但解析不出结构：本次视为无有效上报 */
					state.ssb.ok = false;
				}
				refreshSsbMatrix();
			}).catch(function () {
				state.ssb.queried = true;
				state.ssb.ok = false;
				refreshSsbMatrix();
			});
		}

		function getPSReg() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCommand('AT+CGREG?').then(function (res) {
				if (res.success && res.data) {
					var stat = null;
					Mt5700d.extractATDataMultiline(res.data, '+CGREG').forEach(function (row) {
						var p = row.split(',');
						if (p.length >= 2) stat = p[1].trim();
					});
					state.networkStatus = Mt5700d.psRegText(stat);
				}
			}).catch(function () {});
		}

		function getOperator() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCached('AT^EONS=2').then(function (res) {
				if (res.success && res.data) {
					var str = Mt5700d.extractATData(res.data, '^EONS');
					var code = str ? (str.split(',')[1] || '').trim().replace(/"/g, '') : '';
					state.operator = Mt5700d.operatorFromCode(code);
				}
			}).catch(function () {});
		}

		function getDHCP() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCommand('AT^DHCP?').then(function (v4) {
				if (v4.success && v4.data) {
					var str = Mt5700d.extractATData(v4.data, '^DHCP');
					if (str) {
						var d = str.split(',');
						if (d.length >= 6) {
							/* subnetMask/dhcpServer 模组有上报但页面不展示，不进 state */
							state.dhcpv4 = {
								ipv4Address: Mt5700d.hexToIP(d[0].trim()),
								gateway: Mt5700d.hexToIP(d[2].trim()),
								primaryDNS: Mt5700d.hexToIP(d[4].trim()), secondaryDNS: Mt5700d.hexToIP(d[5].trim())
							};
						}
					}
				}
				renderTabsUI();
			}).catch(function () {});
		}

		function getFlow() {
			if (isModemOffline() || isFlightMode()) return Promise.resolve();
			return atCommand('AT^DSFLOWQRY').then(function (res) {
				if (res.success && res.data) {
					var str = Mt5700d.extractATData(res.data, '^DSFLOWQRY');
					if (str) {
						var d = str.split(',');
						if (d.length >= 6) {
							/* ^DSFLOWQRY 共 6 项，页面只展示连续连接时长；
							 * 其余累计流量由接口计数器(netrate)与后端 usage 负责，不在此重复 */
							state.flow = {
								currentConnectTime: Mt5700d.formatDuration(parseInt(d[0].trim(), 16))
							};
						}
					}
				}
				renderTabsUI();
			}).catch(function () {});
		}

		function getTemp() {
			return atCommand('AT^CHIPTEMP?').then(function (res) {
				if (res.success && res.data) {
					var parsed = Parse.parseCHIPTEMP(res.data);
					if (parsed) {
						state.temps = parsed;
						renderTempAdv();
					}
				}
			}).catch(function () {});
		}

		/*
		 * ^MCS 按手册 13.22 只给「制式 + MCS 表号 + 各载波码字的 MCS」，EN-DC 下
		 * 一次应答含 LTE、NR 两行，因此按当前驻留制式挑对应的那一行；
		 * 空间流数量取主载波码字数（code1 合法即 2 码字 = 两流空间复用），
		 * LTE 再补一条手册 13.31 的 AT^TRANSMODE?（TM1~TM10，非 LTE 制式回 ERROR）。
		 */
		function pickMcsEntry(parsed) {
			var rat = String((state.cell && state.cell.sysMode) || '').toUpperCase();
			var want = rat.indexOf('NR') === 0 ? 'NR' : (rat.indexOf('LTE') === 0 ? 'LTE' : '');
			return Parse.mcsEntry(parsed, want);
		}

		/*
		 * AT^TRANSMODE? 只在 LTE / EN-DC 上有意义。
		 * 实机验证（^MONSC 报 NR 的 SA 组网）：该命令固定返回 ERROR，
		 * 且要耗掉 64~173ms 的串口往返；原逻辑此时把 state.mcs.tm 置 ''。
		 * 因此**已确认**为纯 NR SA 时直接跳过下发、同样置 ''，显示结果完全一致。
		 *
		 * 「已确认」是硬条件：首轮 getMCS 早于 loadDiagnostics（AT^LENDC? 还没发），
		 * 或该命令失败时，endc 都是 null —— 那是「不知道」而不是「不是 EN-DC」。
		 * 真 EN-DC 设备上把未知当 SA 会漏掉 TM 值（TM 会一直空到后续轮次），
		 * 所以未知一律照常下发，宁可多付一次往返。
		 */
		function tmQueryUseful() {
			if (state.mcs.tm) return true;
			var rat = String((state.cell && state.cell.sysMode) || '').toUpperCase();
			if (rat.indexOf('NR') !== 0) return true;
			var e = state.diag.endc;
			if (!e) return true;
			return !!e.established;
		}

		function getMCS() {
			return atCommand('AT^MCS=1').then(function (resDl) {
				if (resDl && resDl.success && resDl.data) {
					var e = pickMcsEntry(Parse.parseMCS(resDl.data));
					if (e && e.carriers[0].mcs != null) {
						state.mcs.dlMcs = e.carriers[0].mcs;
						state.mcs.dlMod = Parse.mcsModulation(e.carriers[0].mcs) || state.mcs.dlMod;
						state.mcs.dlCw = Parse.mcsCodewords(e);
					}
				}
				return atCommand('AT^MCS=0');
			}).then(function (resUl) {
				if (resUl && resUl.success && resUl.data) {
					var e = pickMcsEntry(Parse.parseMCS(resUl.data));
					if (e && e.carriers[0].mcs != null) {
						state.mcs.ulMcs = e.carriers[0].mcs;
						state.mcs.ulMod = Parse.mcsModulation(e.carriers[0].mcs) || state.mcs.ulMod;
						state.mcs.ulCw = Parse.mcsCodewords(e);
					}
				}
				if (!tmQueryUseful()) {
					state.mcs.tm = '';
					renderMcsAdv();
					renderTabsUI();
					return null;
				}
				return atCommand('AT^TRANSMODE?');
			}).then(function (resTm) {
				var tm = resTm && resTm.success ? Parse.parseTransMode(resTm.data) : null;
				state.mcs.tm = tm || '';
				renderMcsAdv();
				renderTabsUI();
			}).catch(function () {
				renderMcsAdv();
			});
		}

		/*
		 * 判断 APN 是否属于**非数据**专用承载（IMS / 紧急 / MMS / SUPL 等）。
		 * 这些上下文由模组为 IMS 等业务预留，不能拿来当「数据通道 APN」展示。
		 */
		function isNonDataApn(apn) {
			var a = String(apn || '').trim().toLowerCase();
			if (!a) return false;
			if (/^(ims|xcap|sos|emergency|mms|supl|dun|fota|cbs|ia)([.\-_]|$)/.test(a)) return true;
			/* 形如 ims.mnc000.mcc460.3gppnetwork.org 的完整域名形态 */
			if (/(^|[.\-_])ims([.\-_]|$)/.test(a)) return true;
			return false;
		}

		/*
		 * 从 AT+CGDCONT? 的原始响应里挑出**数据通道**上下文。
		 * 实机响应示例（含 IMS 专用承载 cid=5）：
		 *   +CGDCONT: 1,"IPV4V6","",...
		 *   +CGDCONT: 5,"IPV4V6","ims",...
		 * 规则：剔除 IMS/紧急等专用承载 → 优先 CID 1 → 命中即锁定，
		 * 保证数据通道 APN 为空（由核心网分配）时也不会被后面的 ims 顶掉。
		 */
		function pickDataContext(text) {
			var picked = null;
			var imsApn = '';
			var lines = String(text || '').split('\n');
			for (var i = 0; i < lines.length; i++) {
				var m = lines[i].trim().match(/\+CGDCONT:\s*(\d+),\s*"([^"]*)",\s*"([^"]*)"/);
				if (!m) continue;
				var cid = m[1];
				var ptype = m[2];
				var apn = m[3] || '';
				if (isNonDataApn(apn)) {
					if (!imsApn) imsApn = apn;
					continue;
				}
				/* CID 1 优先级最高；已锁定 CID 1 后不再被后续上下文覆盖 */
				if (!picked || (picked.cid !== '1' && cid === '1')) {
					picked = { cid: cid, ptype: ptype, apn: apn };
				}
			}
			return { data: picked, imsApn: imsApn };
		}

		/* 设备与 SIM 卡信息读取：实际获取模组 ATI, CGMM, CGSN, CPIN, CIMI, ICCID, CGMR, CGDCONT 上报 */
		/*
		 * 设备身份/签约类命令的短周期缓存（status 页专用，不外溢到其它页面）。
		 *
		 * 实机分解（v1.32.6，普通模式冷启动，60 组 XHR 计时，见 PR 说明）：
		 *   首轮 25 条 AT 命令串行 1749ms，其中
		 *   ATI / AT+CPIN? / AT+CIMI / AT^ICCID? / AT+CGMR / AT+CGDCONT? /
		 *   AT^DSAMBR= / AT+C5GQOSRDP= / AT^EONS=2 这 9 条静态信息占 856ms（66%）。
		 *   每条 60~175ms 全部是模组串口往返，而它们的取值只在换卡、改 APN、
		 *   升级固件时才变，5 秒一轮重复下发没有意义。
		 *
		 * 分档依据「值会变的时间尺度」：身份/固件/SIM 标识 60s，SIM 状态 15s，
		 * APN 与签约速率 15s，运营商 15s。只缓存**成功**的应答，失败的下轮照常重查，
		 * 因此不会把一次超时冻住。
		 *
		 * 本页对上述命令只读不写，不存在「写完读到旧值」；改 APN 在拨号页完成，
		 * 最迟 15s 后本页跟上，与原本 5s 的刷新间隔同一量级。
		 * AT+CGSN（IMEI）与 AT+CGMM 兜底不缓存：IMEI 取值路径保持每轮刷新，行为不变。
		 */
		var TTL_ID = 60000;    // 型号/厂商/固件/IMSI/ICCID：换卡或升级才变
		var TTL_SIM = 15000;   // SIM 状态：插拔卡要能及时看到
		var TTL_APN = 15000;   // APN 上下文与签约速率：拨号页改完这里跟上
		var TTL_OPER = 15000;  // 运营商名称：漫游切网时才变

		/* 命令 → 缓存时长（0 表示不缓存）。预取与本轮取数共用这一张表，
		 * 避免两处各写一遍导致「预取了却没人用」的浪费。 */
		var TTL_BY_CMD = {
			'ATI': TTL_ID, 'AT+CGMM': TTL_ID, 'AT+CIMI': TTL_ID,
			'AT^ICCID?': TTL_ID, 'AT+CGMR': TTL_ID,
			'AT+CPIN?': TTL_SIM,
			'AT+CGDCONT?': TTL_APN, 'AT^EONS=2': TTL_OPER
		};
		function ttlFor(cmd) {
			if (cmd.indexOf('AT^DSAMBR=') === 0 || cmd.indexOf('AT+C5GQOSRDP=') === 0) {
				return TTL_APN;
			}
			return TTL_BY_CMD[cmd] || 0;
		}

		var atTtlCache = {};
		function atCached(cmd) {
			var ttl = ttlFor(cmd);
			var hit = atTtlCache[cmd];
			if (ttl && hit && (Date.now() - hit.at) < ttl) {
				return Promise.resolve(hit.res);
			}
			return atCommand(cmd).then(function (res) {
				if (res && res.success) {
					atTtlCache[cmd] = { at: Date.now(), res: res };
				}
				return res;
			});
		}

		/*
		 * 本轮预取：把「一轮固定要问的只读命令」合成一次批量 RPC 取回。
		 *
		 * 依据（实机实测，普通模式冷启动）：单条 AT 调用里属于「桥」的开销
		 * （ucode 写临时文件 + fork nc + rpcd 往返）是 17ms，与命令本身无关；
		 * 一轮 24 条命令就白付 400ms 以上，另外任务之间的 Promise 串行空档
		 * 还要 400ms 左右。合批后这两笔都只剩一次。
		 *
		 * 安全边界：
		 *   - 只放**固定串**的只读查询；依赖本轮解析结果拼出来的
		 *     AT^DSAMBR=<cid> / AT+C5GQOSRDP=<cid> 不预取，仍走逐条路径。
		 *   - 批量整体失败（通道降级 / 熔断 / 超时）时 sendBatch 返回 null，
		 *     本函数静默放弃，所有命令自然退回逐条 sendCommand，行为与改动前一致。
		 *   - 已命中 TTL 缓存的命令不预取，避免白问一遍模组。
		 *   - 组批前先单探一次 AT+CFUN?，确认飞行模式后再跳过射频查询。
		 *   - AT^TRANSMODE? 在纯 NR SA 下本来就不下发，这里同步跳过。
		 */
		var ROUND_CMDS = [
			'AT+CFUN?', 'AT^MONSC', 'AT^HFREQINFO?', 'AT^MONSSC', 'AT^CASCELLINFO?',
			'ATI', 'AT+CPIN?', 'AT+CIMI', 'AT^ICCID?', 'AT+CGMR',
			'AT+CGDCONT?', 'AT+CGREG?', 'AT^EONS=2', 'AT^DHCP?', 'AT^DSFLOWQRY',
			'AT^CHIPTEMP?', 'AT^MCS=1', 'AT^MCS=0', 'AT^TRANSMODE?',
			'AT^LENDC?', 'AT+C5GREG?', 'AT^TXPOWER?', 'AT^NTXPOWER?', 'AT+CGPADDR'
		];
		var prefetch = {};
		/* 正在进行的预取。atCommand 命中不了 prefetch 时先等它落地再判断：
		 * refreshAll 是同步起跑的，不等的话首轮每个任务都会抢在批量返回前
		 * 各发一条单命令，同一批命令被问两遍、反而比不合批更慢。 */
		var prefetchPending = null;
		/* 飞行模式（射频关闭）下这些查询没有意义或会等超时，预取时直接跳过 */
		var FLIGHT_SKIP_CMDS = {
			'AT^MONSC': 1, 'AT^HFREQINFO?': 1, 'AT^MONSSC': 1, 'AT^CASCELLINFO?': 1,
			'AT^LENDC?': 1, 'AT+C5GREG?': 1, 'AT^TXPOWER?': 1, 'AT^NTXPOWER?': 1,
			'AT+CGPADDR': 1, 'AT^TRANSMODE?': 1, 'AT^DSFLOWQRY': 1, 'AT^DHCP?': 1,
			'AT+CGREG?': 1
		};
		/* 首轮 state.cfun 尚未知时，先用单条 AT+CFUN? 预探（5s 上限）再决定
		 * 批量命令列表：否则飞行模式首轮会把 FLIGHT_SKIP_CMDS 混进 batch，
		 * 所有调用方都在等 prefetchPending，只能拖满整批超时才渲染。
		 * 预探结果写入 prefetch 供 updateNetworkInfo 直接消费，不重复下发；
		 * 非首轮也先读 CFUN，可在本轮切入飞行模式时立即剔除射频命令。 */
		function probeCfunForPrefetch() {
			if (isModemOffline()) return Promise.resolve();
			return Mt5700d.client.sendCommand('AT+CFUN?', 5000).then(function (res) {
				var cfun = parseCfunResult(res);
				if (cfun !== null) state.cfun = cfun;
				if (res) {
					prefetch['AT+CFUN?'] = {
						success: res.success === true, data: res.data,
						error: res.error, cause: res.cause, at_ms: res.at_ms
					};
				}
			}).catch(function () {
				/* 预探失败不阻断本轮：保留上次 cfun 结论，批量/逐条路径自行容错 */
			});
		}
		function prefetchRound() {
			/* 同步创建并登记 prefetchPending，保证紧随其后的 tasks 不会
			 * 在 CFUN 预探尚未完成时抢发单条查询（否则同一批命令被问两遍）。 */
			var p = probeCfunForPrefetch().then(function () {
				var cmds = [];
				var flight = isFlightMode();
				for (var i = 0; i < ROUND_CMDS.length; i++) {
					var c = ROUND_CMDS[i];
					/* AT+CFUN? 已由预探针结果放入 prefetch，不再混入批量 */
					if (c === 'AT+CFUN?') continue;
					if (flight && FLIGHT_SKIP_CMDS[c]) continue;
					var ttl = ttlFor(c);
					var hit = atTtlCache[c];
					if (ttl && hit && (Date.now() - hit.at) < ttl) continue;
					if (c === 'AT^TRANSMODE?' && !tmQueryUseful()) continue;
					cmds.push(c);
				}
				if (cmds.length < 2) return;
				return Mt5700d.client.sendBatch(cmds).then(function (items) {
					if (!items) return;
					for (var j = 0; j < items.length; j++) {
						var it = items[j];
						if (!it || !it.cmd) continue;
						/* at_ms 必须一起存：预取是本页取数的主干路径，丢掉时刻会让
						 * 消费方（如 HFREQINFO 的 at_ms）拿到 null，趋势图横轴退化成
						 * 「—1」「—2」占位。与 sendCommand 路径保持同一份字段。 */
						if (it.success) {
							prefetch[it.cmd] = { success: true, data: it.data, at_ms: it.at_ms };
						} else {
							prefetch[it.cmd] = { success: false, error: it.error, cause: it.cause, at_ms: it.at_ms };
						}
					}
				});
			}).catch(function () {
				/* 预取失败不影响主流程：下面逐条发送会拿到同样的错误 */
			});
			var tracked = p.then(function () {
				if (prefetchPending === tracked) prefetchPending = null;
			}, function () {
				if (prefetchPending === tracked) prefetchPending = null;
			});
			prefetchPending = tracked;
			return tracked;
		}

		/* 本页所有 AT 查询的唯一入口：优先消费本轮预取结果，用掉即删，
		 * 保证下一轮不会把上一轮的旧值当成新数据。 */
		function flightSkipResult() {
			return { success: false, data: '', cause: 'flight-mode' };
		}
		function atCommand(cmd) {
			var hit = prefetch[cmd];
			if (hit) {
				delete prefetch[cmd];
				return Promise.resolve(hit);
			}
			/* 双保险：已确认飞行模式时，除预取本身外，任何调用方直接请求射频命令也不下发到模组 */
			if (isFlightMode() && FLIGHT_SKIP_CMDS[cmd]) {
				return Promise.resolve(flightSkipResult());
			}
			if (prefetchPending) {
				return prefetchPending.then(function () {
					var late = prefetch[cmd];
					if (late) {
						delete prefetch[cmd];
						return late;
					}
					if (isFlightMode() && FLIGHT_SKIP_CMDS[cmd]) return flightSkipResult();
					return Mt5700d.client.sendCommand(cmd);
				});
			}
			return Mt5700d.client.sendCommand(cmd);
		}

		function loadDeviceInfo() {
			return atCached('ATI').then(function (res) {
				if (res && res.success && res.data) {
					var s = String(res.data);
					var mModel = s.match(/Model:\s*([^\r\n]+)/i);
					if (mModel) state.modemInfo.model = mModel[1].trim();
					var mManuf = s.match(/Manufacturer:\s*([^\r\n]+)/i);
					if (mManuf) state.modemInfo.manufacturer = mManuf[1].trim();
					var mRev = s.match(/Revision:\s*([^\r\n]+)/i);
					if (mRev && !state.modemInfo.fw) state.modemInfo.fw = mRev[1].trim();
					var mImei = s.match(/IMEI:\s*([0-9A-Za-z]+)/i);
					if (mImei) state.modemInfo.imei = mImei[1].trim();
				}
				if (!state.modemInfo.model) {
					return atCommand('AT+CGMM').then(function (res2) {
						if (res2 && res2.success && res2.data) {
							var lines = String(res2.data).split('\n');
							for (var i = 0; i < lines.length; i++) {
								var l = lines[i].trim();
								if (l && l !== 'OK' && l.indexOf('ERROR') === -1) {
									state.modemInfo.model = l;
									break;
								}
							}
						}
					});
				}
			}).then(function () {
				return atCached('AT+CPIN?');
			}).then(function (res) {
				if (res && res.success && res.data) {
					var m = String(res.data).match(/\+CPIN:\s*([^\r\n]+)/);
					if (m) {
						var st = m[1].trim();
						state.simStatus = (st === 'READY') ? '正常 (READY)' : st;
					}
				}
				return atCommand('AT+CGSN');
			}).then(function (res) {
				if (res && res.success && res.data) {
					var m = String(res.data).match(/\b(\d{14,16})\b/);
					if (m) state.modemInfo.imei = m[1];
				}
				return atCached('AT+CIMI');
			}).then(function (res) {
				if (res && res.success && res.data) {
					var m = String(res.data).match(/\b(\d{14,16})\b/);
					if (m) state.modemInfo.imsi = m[1];
				}
				return atCached('AT^ICCID?');
			}).then(function (res) {
				if (res && res.success && res.data) {
					var m = String(res.data).match(/(?:\^ICCID:\s*)?([0-9A-Za-z]{18,24})/);
					if (m) state.modemInfo.iccid = m[1];
				}
				return atCached('AT+CGMR');
			}).then(function (res) {
				if (res && res.success && res.data) {
					var lines = String(res.data).split('\n');
					for (var i = 0; i < lines.length; i++) {
						var l = lines[i].trim();
						if (l && l !== 'OK' && l.indexOf('ERROR') === -1) {
							state.modemInfo.fw = l;
							break;
						}
					}
				}
				return atCached('AT+CGDCONT?');
			}).then(function (res) {
				if (res && res.success && res.data) {
					/* 只认数据通道：详见 pickDataContext 的说明 */
					var ctx = pickDataContext(res.data);
					if (ctx.data) {
						state.pdpType = ctx.data.ptype;
						state.apn = ctx.data.apn;
						state.apnCid = ctx.data.cid;
					}
				}
				/* 签约速率与 QoS 等级都只查**数据上网**那条上下文，绝不查 IMS。
				 * state.apnCid 来自 pickDataContext —— 它已剔除 IMS / 紧急 / MMS / SUPL
				 * 等专用承载 APN，所以这里拿到的必然是数据通道 CID；
				 * 万一没解析到，退回 CID 1（默认数据上下文，实机 +CGACT: 1,1 即上网承载）。
				 *
				 * 签约速率优先用厂商私有命令 AT^DSAMBR（手册 16.17「签约速率查询」），
				 * 它 4G/5G 下都能拿到真实的上下行签约速率（kbps）。
				 * 5QI/QCI 只有标准命令 AT+C5GQOSRDP 才报（issue #43），
				 * 该命令的 Session-AMBR 同时作为签约速率的兜底来源。 */
				var dataCid = state.apnCid || '1';
				return atCached('AT^DSAMBR=' + dataCid);
			}).then(function (res) {
				/* 签约速率优先取 AT^DSAMBR，但它不报 5QI/QCI，
				 * 所以无论这条是否成功都要再查一次 AT+C5GQOSRDP：
				 * 同一条数据承载上既读 QoS 等级，也作为签约速率的兜底来源。 */
				var q = (res && res.success && res.data) ? Parse.parseDsambr(res.data) : null;
				if (q && (q.dlAmbr || q.ulAmbr)) {
					q.source = 'dsambr';
					state.subRate = q;
				} else {
					state.subRate = null;
				}
				return atCached('AT+C5GQOSRDP=' + (state.apnCid || '1'));
			}).then(function (res) {
				var q2 = (res && res.success && res.data) ? Parse.parseC5gQosRdp(res.data) : null;
				/* 只认应答 CID 与请求的数据 CID 一致的结果（PR #45 Codex P2）：
				 * 5QI/QCI 1（会话语音）、5（IMS 信令）本身都是合法等级，
				 * 不能用「等级值像 IMS」来推断承载归属 —— 那样会误杀数据承载上
				 * 真实上报的等级；反过来，应答 CID 对不上时才说明拿到的不是
				 * 上网承载。qci 为 0 表示「由网络选择」，按未上报处理。 */
				var reqCid = parseInt(state.apnCid || '1', 10);
				var cidMatch = q2 && q2.cid != null && q2.cid === reqCid;
				state.qos = (cidMatch && q2.qci != null && q2.qci !== 0)
					? { qci: q2.qci } : null;
				/* 只有 DSAMBR 没给出签约速率时，才用这条的 Session-AMBR 兜底 */
				if (!state.subRate && cidMatch && (q2.ambrUl || q2.ambrDl)) {
					state.subRate = {
						dlAmbr: q2.ambrDl, ulAmbr: q2.ambrUl,
						apn: state.apn, cid: q2.cid, source: 'qosrdp'
					};
				}
				renderTabsUI();
			}).catch(function (e) {
				console.warn('loadDeviceInfo error:', e);
			});
		}

		// 实时网络速率采样 (每 1000ms 采样一次接口统计)
		var rateSample = null;

		/* 本次使用量由 Rust 后端常驻统计（见 src/rust/src/usage.rs），
		 * 前端关闭 / 刷新都不影响累计；这里只负责拉取快照展示。 */
		function sampleUsage() {
			return Mt5700d.usage().then(function (r) {
				if (r && r.success && r.usage) {
					var prevSource = state.usage && state.usage.source;
					state.usage = r.usage;
					/* 来源也可能由页面之外（UCI / 其它会话）切换，发现变化同样换源 */
					if (prevSource && prevSource !== r.usage.source) {
						resetTrafficSeries(r.usage.source);
						sampleRate();
						return;
					}
					renderSpeedUI();
				}
			});
		}

		function sampleRate() {
			return Mt5700d.netRate('').then(function (r) {
				/* 速率与火花线始终跟着当前统计来源走：netdev 直读 sysfs，
				 * modem 由 ucode 转发后端取 DS 累计值。来源一变就整体换源。 */
				var src = (state.usage && state.usage.source === 'modem') ? 'modem' : 'netdev';
				if (sparkSource !== src) resetTrafficSeries(src);
				if (!r.success) {
					rateSample = null;
					state.rtDown = 0;
					state.rtUp = 0;
					pushTrafficSample(0, 0);
					renderSpeedUI();
					return;
				}
				var now = Date.now();
				/* modem 来源的 device 是 DS 来源标签而非物理网卡，
				 * 不能写进「数据通信接口」用的 deviceInterface。 */
				if (r.device && src !== 'modem') state.deviceInterface = r.device;
				if (rateSample && rateSample.device === r.device && rateSample.source === src) {
					var dt = (now - rateSample.t) / 1000;
					if (dt >= 0.2) {
						var drx = r.rx_bytes - rateSample.rx;
						var dtx = r.tx_bytes - rateSample.tx;
						state.rtDown = drx >= 0 ? drx / dt : 0;
						state.rtUp = dtx >= 0 ? dtx / dt : 0;

						rateSample = { t: now, rx: r.rx_bytes, tx: r.tx_bytes,
							device: r.device, source: src };
						pushTrafficSample(state.rtDown, state.rtUp);
						renderSpeedUI();
						return;
					}
					return;
				}
				rateSample = { t: now, rx: r.rx_bytes, tx: r.tx_bytes,
					device: r.device, source: src };
				state.rtDown = 0;
				state.rtUp = 0;
				pushTrafficSample(0, 0);
				renderSpeedUI();
			}).catch(function () {});
		}

		/* 速率与使用量各一条轮询线：与全量刷新解耦，互不阻塞。
		 * 统一走 Ui.interval：离开本页（hashchange）时自动 clear，
		 * 不再依赖 beforeunload（LuCI 是 hash SPA，切页不触发它）。 */
		Ui.interval(1000, sampleRate);
		sampleRate();
		/* 使用量单独一条轮询线：与速率解耦，互不阻塞。
		 * 累计由后端常驻做，这里拉不到只影响展示，不影响统计本身。 */
		Ui.interval(1000, sampleUsage);
		sampleUsage();

		// 全量状态轮询刷新：纯串行执行，避免单通道 AT 串口并发阻塞冲突
		var refreshing = false;
		function refreshAll() {
			if (refreshing) return Promise.resolve();
			var client = Mt5700d.client || {};
			/* 后端未就绪 / 熔断中：什么都不发，等 Ui.startup 的恢复回调重新触发 */
			if (client.state === 'degraded' || client.state === 'error' || client.state === 'disconnected') {
				return Promise.resolve();
			}
			/* 无模组：不再每 5s 打 24 条命令，只渲染离线占位并按探测窗口单条探活。
			 * probeModem 自带 8s 节流，恢复后立即把整轮刷新接回来。 */
			if (typeof client.isModemOffline === 'function' && client.isModemOffline()) {
				renderRadioOffUI();
				if (typeof client.probeModem !== 'function') return Promise.resolve();
				return client.probeModem().then(function (online) {
					if (online && !refreshing) return refreshAll();
				});
			}
			refreshing = true;
			/* 先把本轮固定查询合成一次批量 RPC，再按原顺序跑各任务；
			 * 各任务取数时会优先消费预取结果，因此顺序语义不变。 */
			prefetchRound();

			var tasks = [
				updateNetworkInfo,
				loadSecondary,
				loadDeviceInfo,
				getPSReg,
				getOperator,
				getDHCP,
				getFlow,
				getTemp,
				getMCS,
				loadDiagnostics,
				loadSSB
			];

			return tasks.reduce(function (p, fn) {
				return p.then(function () {
					return Promise.resolve().then(fn).catch(function (e) {
						console.warn('Poll task error:', e);
					});
				});
			}, Promise.resolve()).then(function () {
				refreshing = false;
				renderTabsUI();
			}).catch(function () {
				refreshing = false;
			});
		}

		/* 首屏先画一版 SSB 矩阵（尚未查询 → 全部「无信号」）；真实数据到达后由 loadSSB 刷新 */
		refreshSsbMatrix();

		/* 后端连接状态变化时同步 hero 徽标：降级/断连时不能再显示绿色「在线」，
		 * 与页面上的降级提示条保持一致；离场时按同一引用注销，避免单例回调堆积。 */
		if (Mt5700d.client && typeof Mt5700d.client.onConnectionStateChange === 'function') {
			var onConnBadge = function () { renderHeroBadge(); };
			Mt5700d.client.onConnectionStateChange(onConnBadge);
			Ui.onLeave(function () {
				if (typeof Mt5700d.client.offConnectionStateChange === 'function') {
					Mt5700d.client.offConnectionStateChange(onConnBadge);
				}
			});
		}

		/* 统一启动入口：接入 connect() 探活与后端降级提示，后端恢复后自动重新拉取；
		 * 首次连接是乐观放行，onReady 立即执行，不影响首屏速度。 */
		Ui.startup(body, function () {
			refreshAll();
		});

		// 定时自动刷新 (每 5 秒刷新一次遥测数据)
		/* Ui.interval 的签名是 (ms, fn)：参数顺序写反会让 setInterval 把 5000
		 * 当回调、抛 TypeError，整个状态页在 render() 阶段就挂掉。 */
		Ui.interval(5000, function () {
			return refreshAll();
		});

		return page;
	}
});
