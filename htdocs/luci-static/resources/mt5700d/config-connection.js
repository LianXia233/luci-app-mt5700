// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
'require mt5700d/mt5700';
'require mt5700d/rpc';
'require mt5700d/config-common';
/* global L, E, Mt5700, MtConfigCommon */

/*
 * 配置模块：调制解调器连接 + RPC 服务。
 * 独立持有自己的控件、状态与读写逻辑；只写自己负责的 UCI 键，
 * 不触碰其它模块的配置项，避免相互覆盖。
 */
var MtConfigConnection = (function () {
	var C = MtConfigCommon;

	/* 生成 24 字节（192 bit）随机令牌，输出 URL 安全的 base64url（32 字符）。
	 * 仅用于外部 WebSocket 认证；手工输入与随机生成都写入 websocket_auth_key。 */
	function generateWsToken() {
		var bytes = new Uint8Array(24);
		if (typeof crypto !== 'undefined' && crypto.getRandomValues) {
			crypto.getRandomValues(bytes);
		} else {
			for (var i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
		}
		var bin = '';
		for (var j = 0; j < bytes.length; j++) bin += String.fromCharCode(bytes[j]);
		if (typeof btoa === 'function') {
			return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
		}
		var hex = '';
		for (var k = 0; k < bytes.length; k++) hex += ('0' + bytes[k].toString(16)).slice(-2);
		return hex;
	}

	function build(bodyEl, ctx) {
		C.ensureFormStyles();
		var state = ctx.data || {};
		var controls = {};
		var baseline = {};

		bodyEl.appendChild(E('div', { 'class': 'mt5700-cfg-title' }, '调制解调器连接'));
		var grid = E('div', { 'class': 'mt5700-cfg-grid' });
		bodyEl.appendChild(grid);

		var connTypeSel = Mt5700.select([
			{ label: 'PCUI 串口（默认，优先 /dev/ttyUSB1）', value: 'SERIAL' },
			{ label: '网络连接（TCP，备用）', value: 'NETWORK' }
		], 'SERIAL');
		grid.appendChild(Mt5700.formGroup('连接类型', connTypeSel));

		var hostInput = Mt5700.input('text', '192.168.8.1', '');
		grid.appendChild(Mt5700.formGroup('网络主机', hostInput));

		var netPortInput = Mt5700.input('number', '20249', '');
		netPortInput.min = 1; netPortInput.max = 65535;
		grid.appendChild(Mt5700.formGroup('网络端口', netPortInput, '模组 TCP 端口，默认 20249'));

		/* 串口：下拉（by-id / 内核编号 / 自定义分组） */
		var serialSel = Mt5700.select([], '');
		function fillSerial(current) {
			while (serialSel.firstChild) serialSel.removeChild(serialSel.firstChild);
			function add(v, label) { serialSel.appendChild(E('option', { value: v }, label || v)); }
			add('auto', '自动探测（优先 by-id / PCUI）');
			var byIds = state.byIdSerials || [];
			if (byIds.length) {
				var g1 = E('optgroup', { label: '稳定路径（推荐，不受插口变化影响）' });
				byIds.forEach(function (p) {
					var hint = /-if(03|12)(-|$)/.test(p) ? '（PCUI / AT 口）' : '';
					g1.appendChild(E('option', { value: p }, p + hint));
				});
				serialSel.appendChild(g1);
			}
			var bare = state.serials || [];
			if (bare.length) {
				var g2 = E('optgroup', { label: '内核编号（可能随插口变化）' });
				bare.forEach(function (p) {
					var hint = p === '/dev/ttyUSB1' ? '（常见 PCUI 编号）' : '';
					g2.appendChild(E('option', { value: p }, p + hint));
				});
				serialSel.appendChild(g2);
			}
			add('__custom__', '自定义路径…');
			if (current) {
				var exists = false;
				for (var i = 0; i < serialSel.options.length; i++) {
					if (serialSel.options[i].value === current) { exists = true; break; }
				}
				if (!exists && current !== '__custom__') add(current, current + '（当前配置）');
				serialSel.value = current;
			}
		}
		var serialCustom = Mt5700.input('text', '例如 /dev/ttyUSB2', '');
		var serialCustomGroup = Mt5700.formGroup('自定义串口路径', serialCustom, '仅在选择「自定义路径」时生效');
		serialCustomGroup.hidden = true;
		serialSel.addEventListener('change', function () {
			serialCustomGroup.hidden = serialSel.value !== '__custom__';
		});
		var serialGroup = Mt5700.formGroup('串口设备', serialSel,
			'优先选「稳定路径」分组：由 VID:PID 与接口描述符生成，换 USB 口或重启后路径不变。');
		serialGroup.classList.add('mt5700-cfg-span2');
		grid.appendChild(serialGroup);
		grid.appendChild(serialCustomGroup);

		var baudInput = Mt5700.input('number', '115200', '');
		grid.appendChild(Mt5700.formGroup('波特率', baudInput));

		var manageIface = C.mkCheck();
		grid.appendChild(Mt5700.formGroup('自动管理网络接口', manageIface.wrap,
			'开启：承载接口不存在时自动创建并设为开机自启；关闭：不创建、不修改任何接口与防火墙。'));

		var v4 = C.ifaceSelect([], 'auto', '自动扫描（推荐）', false, state.netIfaces);
		var v6 = C.ifaceSelect([], 'auto', '自动（跟随 IPv4 接口）', true, state.netIfaces);
		grid.appendChild(Mt5700.formGroup('IPv4 承载接口', v4.sel,
			'自动扫描：使用已挂在模组网口上的接口，没有则使用（并开启管理时创建）MT5700M。'));
		grid.appendChild(Mt5700.formGroup('IPv4 接口名', v4.custom, '仅「手动填写」时生效，只能是字母/数字/下划线'));
		grid.appendChild(Mt5700.formGroup('IPv6 承载接口', v6.sel,
			'自动：使用以「@IPv4 接口」为设备的接口，没有则为「IPv4 接口名 + v6」。'));
		grid.appendChild(Mt5700.formGroup('IPv6 接口名', v6.custom, '仅「手动填写」时生效，只能是字母/数字/下划线'));

		/* ---- RPC 服务（LuCI 内部走 ubus；外部 WebSocket 监听默认关闭，认证独立） ---- */
		bodyEl.appendChild(E('div', { 'class': 'mt5700-cfg-title' }, 'RPC 服务'));
		var grid2 = E('div', { 'class': 'mt5700-cfg-grid' });
		bodyEl.appendChild(grid2);

		/* ubus 内部认证：仅作用于 LuCI 的 rpcd ucode <-> 后端对象 mt5700d 通道 */
		var ubusAuthKey = Mt5700.input('text', '留空表示不校验', '');
		grid2.appendChild(Mt5700.formGroup('LuCI 内部认证密钥', ubusAuthKey,
			'仅用于 LuCI 内部 ubus 通道（ubus_auth_key，由 rpcd ucode 自动注入后端对象）；留空则不校验额外密钥，与外部 WebSocket 认证相互独立。'));

		var rpcEnable = C.mkCheck();
		grid2.appendChild(Mt5700.formGroup('启用 RPC 服务监听', rpcEnable.wrap,
			'默认关闭。开启后以 ws:// 提供外部 WebSocket RPC（状态同步与统一 RPC 方法），不影响 LuCI 内部 ubus 通信。'));
		var rpcScope = Mt5700.select([
			{ label: '本机（127.0.0.1，仅本机服务 / 插件可访问）', value: 'local' },
			{ label: '局域网（0.0.0.0，局域网设备可访问）', value: 'lan' }
		], 'local');
		var rpcPort = Mt5700.input('number', '6767', '');
		rpcPort.min = 1; rpcPort.max = 65535;
		var rpcScopeGroup = Mt5700.formGroup('监听范围', rpcScope,
			'本机仅绑定 127.0.0.1；局域网绑定 0.0.0.0，访问受系统防火墙约束，请同时设置认证密钥。');
		var rpcPortGroup = Mt5700.formGroup('监听端口', rpcPort,
			'默认 6767，可自定义 1~65535；端口被占用时仅服务启动失败并记录日志，不影响 LuCI。');
		grid2.appendChild(rpcScopeGroup);
		grid2.appendChild(rpcPortGroup);

		/* 外部 WebSocket 独立认证令牌：默认空字符串，支持手动输入与随机生成 */
		var authKey = Mt5700.input('text', '留空表示不校验外部连接', '');
		var authKeyGen = E('button', {
			'type': 'button',
			'class': 'mt5700-btn mt5700-btn-secondary',
			'title': '使用加密随机数生成 WebSocket 认证令牌'
		}, '随机生成');
		authKeyGen.addEventListener('click', function () {
			authKey.value = generateWsToken();
			if (typeof Event === 'function') {
				authKey.dispatchEvent(new Event('input', { bubbles: true }));
			}
		});
		function notifyCopy(message, type) {
			if (Mt5700 && typeof Mt5700.toast === 'function') {
				Mt5700.toast(message, type || 'info');
			}
		}
		function fallbackCopyToken() {
			authKey.focus();
			authKey.select();
			var copied = false;
			try {
				copied = document.execCommand('copy');
			} catch (e) {
				copied = false;
			}
			notifyCopy(copied ? '已复制 WebSocket 认证密钥' : '已选中密钥文本，请手动复制（Ctrl+C）', copied ? 'success' : 'warning');
		}
		var authKeyCopy = E('button', {
			'type': 'button',
			'class': 'mt5700-btn mt5700-btn-secondary',
			'title': '复制当前 WebSocket 认证密钥'
		}, '复制');
		authKeyCopy.addEventListener('click', function () {
			var val = String(authKey.value || '').trim();
			if (!val) {
				notifyCopy('认证密钥为空，留空将不校验外部连接；可先点击「随机生成」', 'warning');
				return;
			}
			if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
				navigator.clipboard.writeText(val).then(function () {
					notifyCopy('已复制 WebSocket 认证密钥', 'success');
				}, fallbackCopyToken);
			} else {
				fallbackCopyToken();
			}
		});
		var authKeyRow = E('div', { 'class': 'mt5700-cfg-row' });
		authKeyRow.appendChild(authKey);
		authKeyRow.appendChild(authKeyGen);
		authKeyRow.appendChild(authKeyCopy);
		grid2.appendChild(Mt5700.formGroup('WebSocket 认证密钥', authKeyRow,
			'仅用于外部 WebSocket RPC 握手（websocket_auth_key，建议用 Authorization: Bearer 或 ?token= 传入）；默认留空表示不校验外部连接。本机监听建议设置，局域网监听务必设置。'));

		var wsEndpointHint = E('div', { 'class': 'mt5700-hint' }, '');
		rpcPortGroup.appendChild(wsEndpointHint);
		function updateWsEndpointHint() {
			var port = parseInt(rpcPort.value, 10) || 6767;
			var hostHint = '127.0.0.1';
			if (rpcScope.value === 'lan') {
				var loc = (typeof window !== 'undefined' && window.location) ? window.location.hostname : '';
				hostHint = loc && loc !== 'localhost' ? loc : '<路由器局域网IP>';
			}
			wsEndpointHint.textContent = '连接示例：ws://' + hostHint + ':' + port + '/ws（推荐 Header 携带 Authorization: Bearer，勿把令牌拼进 URL；纯 RPC 调用可加 ?push=0 关闭状态推送；健康检查 GET http://' + hostHint + ':' + port + '/healthz）。';
		}
		rpcScope.addEventListener('change', updateWsEndpointHint);
		rpcPort.addEventListener('input', updateWsEndpointHint);
		rpcPort.addEventListener('change', updateWsEndpointHint);
		function syncRpcVisibility() {
			var on = rpcEnable.input.checked;
			rpcScopeGroup.hidden = !on;
			rpcPortGroup.hidden = !on;
			updateWsEndpointHint();
		}
		rpcEnable.input.addEventListener('change', syncRpcVisibility);

		function snap() {
			return {
				connection_type: connTypeSel.value,
				network_host: hostInput.value,
				network_port: netPortInput.value,
				serial_port: serialSel.value,
				serial_custom: serialCustom.value,
				serial_baudrate: baudInput.value,
				manage_interface: manageIface.input.checked ? '1' : '0',
				iface_v4: v4.sel.value + '|' + v4.custom.value,
				iface_v6: v6.sel.value + '|' + v6.custom.value,
				ubus_auth_key: ubusAuthKey.value,
				websocket_auth_key: authKey.value,
				ws_rpc_enabled: rpcEnable.input.checked ? '1' : '0',
				ws_rpc_scope: rpcScope.value,
				ws_rpc_port: String(rpcPort.value).trim()
			};
		}
		function load() {
			connTypeSel.value = String(C.get('connection_type', 'SERIAL'));
			hostInput.value = String(C.get('network_host', '192.168.8.1'));
			netPortInput.value = String(C.get('network_port', '20249'));
			fillSerial(String(C.get('serial_port', 'auto')));
			baudInput.value = String(C.get('serial_baudrate', '115200'));
			manageIface.input.checked = C.get('manage_interface', '1') !== '0';
			// 手动回填接口（ifaceSelect 创建时以 auto 初始化，这里设真实值并同步显隐）
			var cur4 = String(C.get('iface_v4', 'auto'));
			setIface(v4, cur4);
			var cur6 = String(C.get('iface_v6', 'auto'));
			setIface(v6, cur6);
			ubusAuthKey.value = String(C.get('ubus_auth_key', ''));
			authKey.value = String(C.get('websocket_auth_key', ''));
			rpcEnable.input.checked = C.get('ws_rpc_enabled', '0') === '1';
			rpcScope.value = C.get('ws_rpc_scope', 'local') === 'lan' ? 'lan' : 'local';
			rpcPort.value = String(C.get('ws_rpc_port', '6767'));
			syncRpcVisibility();
			baseline = snap();
		}
		function setIface(pair, cur) {
			var c = cur || 'auto';
			var exists = false;
			for (var i = 0; i < pair.sel.options.length; i++) {
				if (pair.sel.options[i].value === c) { exists = true; break; }
			}
			if (!exists) {
				pair.sel.appendChild(E('option', { value: c }, c + '（当前配置，接口暂不存在）'));
			}
			pair.sel.value = c;
			if (pair.custom.parentElement) pair.custom.parentElement.hidden = (c !== '__custom__');
		}
		function validate() {
			if (v4.value() == null || v6.value() == null) {
				return '承载接口名只能包含字母、数字和下划线';
			}
			if (rpcEnable.input.checked) {
				var rawPort = String(rpcPort.value).trim();
				var port = parseInt(rawPort, 10);
				if (!/^\d+$/.test(rawPort) || isNaN(port) || port < 1 || port > 65535) {
					return 'RPC 服务端口必须是 1~65535 的整数';
				}
			}
			return null;
		}
		function save(set) {
			set('connection_type', connTypeSel.value);
			set('network_host', hostInput.value.trim() || '192.168.8.1');
			set('network_port', String(parseInt(netPortInput.value, 10) || 20249));
			var sv = serialSel.value === '__custom__' ? (serialCustom.value.trim() || 'auto') : serialSel.value;
			set('serial_port', sv || 'auto');
			set('serial_baudrate', String(parseInt(baudInput.value, 10) || 115200));
			set('manage_interface', manageIface.input.checked ? '1' : '0');
			set('iface_v4', v4.value());
			set('iface_v6', v6.value());
			set('ubus_auth_key', ubusAuthKey.value.trim());
			set('websocket_auth_key', authKey.value.trim());
			set('ws_rpc_enabled', rpcEnable.input.checked ? '1' : '0');
			set('ws_rpc_scope', rpcScope.value === 'lan' ? 'lan' : 'local');
			set('ws_rpc_port', String(parseInt(rpcPort.value, 10) || 6767));
		}
		return {
			load: load,
			validate: validate,
			save: save,
			isDirty: function () {
				var now = snap();
				return JSON.stringify(now) !== JSON.stringify(baseline);
			}
		};
	}

	return {
		meta: {
			key: 'connection',
			title: '调制解调器连接',
			icon: 'op-device',
			desc: '连接类型、串口（含稳定 by-id 路径）、网络接口与 RPC 服务监听（含外部 WebSocket）'
		},
		build: build
	};
})();

var MtConfigConnectionClass = L.Class.extend(MtConfigConnection);
if (typeof window !== 'undefined') {
	window.MtConfigConnection = new MtConfigConnectionClass();
}
return MtConfigConnectionClass;
