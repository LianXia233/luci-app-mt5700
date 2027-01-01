'use strict';

/*
 * rpc.js 无模组（modem-offline）降级状态回归测试。
 *
 * 钉死四个关键行为：
 *   1. 后端返回 cause=modem-offline 时只置离线标记，不计入失败熔断/降级；
 *   2. 离线探测窗口内 sendCommand / sendBatch / lockFreq / sms 本地短路，
 *      不再逐条打到 rpcd，避免无模组时 20+ 命令/轮拖死 LuCI；
 *   3. probeModem 单探针（并发合并）成功后清除离线标记并通知订阅者；
 *   4. sendBatch 收到整批 modem-offline 或 items 内带 cause 时进入离线，
 *      不把整批失败误记为后端未就绪。
 */

const fs = require('fs');
const path = require('path');

const libDir = path.join(__dirname, '..', 'htdocs', 'luci-static', 'resources', 'mt5700d');

const mockCalls = {};
const mockImpl = {};
const sandbox = {
	L: {
		Class: { extend: function (o) { return o; } },
		view: { extend: function (o) { return o; } },
		rpc: {
			declare: function (opts) {
				return function () {
					const args = Array.prototype.slice.call(arguments);
					const m = opts.method;
					(mockCalls[m] = mockCalls[m] || []).push(args);
					const impl = mockImpl[m] || function () { return Promise.resolve({}); };
					return impl.apply(null, args);
				};
			}
		},
		uci: { load: function () { return Promise.resolve(); }, get: function () { return ''; } }
	}
};

function loadLib(name) {
	const code = fs.readFileSync(path.join(libDir, name), 'utf8');
	const cleaned = code.split('\n').filter(function (l) { return l.indexOf("'require ") !== 0; }).join('\n');
	const fn = new Function('Mt5700d', 'Parse', 'E', 'L', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval',
		cleaned + '\n;return { Mt5700d: Mt5700d, Parse: Parse };');
	return fn(undefined, {}, function () { return { appendChild: function () {} }; }, sandbox.L,
		setTimeout, clearTimeout, setInterval, clearInterval);
}

const results = [];
function check(name, cond, detail) {
	results.push({ name: name, ok: !!cond, detail: detail || '' });
	console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
}

function flush() { return new Promise(function (r) { setTimeout(r, 0); }); }

async function main() {
	const parse = loadLib('parse.js');
	loadLib('parse.js');
	const Parse = (parse && parse.Parse) || parse || {};
	const ws = loadLib('rpc.js');
	const Mt5700d = (ws && ws.Mt5700d) || ws;
	const client = Mt5700d.client;
	client.state = 'connected';
	client.connected = true;

	const OFFLINE_ERR = '未检测到模组：USB 模组未连接，或 AT 通道正在重连';

	/* ===== 1. 收到 modem-offline 不计熔断 ===== */
	mockImpl.at = function () { return Promise.resolve({ success: false, error: OFFLINE_ERR, cause: 'modem-offline' }); };
	let r1 = null;
	client.sendCommand('AT^HCSQ?').then(function (v) { r1 = v; });
	await flush();
	await flush();
	check('modem-offline 原样返回 cause/error', r1 && r1.success === false && r1.cause === 'modem-offline' && r1.error === OFFLINE_ERR,
		JSON.stringify(r1));
	check('进入无模组状态', client.isModemOffline() === true, 'modemOffline=' + client.modemOffline);
	check('modem-offline 不计入失败熔断', client.failStreak === 0 && client.circuitOpenUntil === 0 && client.backendKnownDown === false,
		'failStreak=' + client.failStreak + ' circuit=' + client.circuitOpenUntil + ' backendDown=' + client.backendKnownDown);
	check('modem-offline 不降级连接状态', client.state === 'connected', 'state=' + client.state);

	/* ===== 2. 探测窗口内本地短路 ===== */
	const atBefore = mockCalls.at.length;
	client.modemProbeAfter = Date.now() + 8000;
	let r2 = null;
	client.sendCommand('ATI').then(function (v) { r2 = v; });
	await flush();
	await flush();
	check('离线窗口内 sendCommand 本地短路且不发 RPC', r2 && r2.cause === 'modem-offline' && mockCalls.at.length === atBefore,
		'atCalls=' + (mockCalls.at.length - atBefore));

	const batchBefore = (mockCalls.batch || []).length;
	const b = await client.sendBatch(['ATI', 'AT+CGSN']);
	check('离线窗口内 sendBatch 直接返回 null 且不发 RPC', b === null && (mockCalls.batch || []).length === batchBefore,
		'batchCalls=' + ((mockCalls.batch || []).length - batchBefore));

	const probeBefore = mockCalls.at.length;
	const probed = await client.probeModem();
	check('离线窗口内 probeModem 不重复探活', probed === false && mockCalls.at.length === probeBefore,
		'atCalls=' + (mockCalls.at.length - probeBefore));

	/* ===== 3. probeModem 成功后恢复并通知订阅者 ===== */
	const seen = [];
	const cb = function (offline) { seen.push(offline); };
	client.onModemStateChange(cb);
	check('订阅时立即回调当前离线状态', seen.length === 1 && seen[0] === true, JSON.stringify(seen));
	client.modemProbeAfter = 0;
	mockImpl.at = function () { return Promise.resolve({ success: true, data: '+CFUN: 1\r\n\r\nOK\r\n' }); };
	const probed2 = await client.probeModem();
	check('探针成功清除离线标记', probed2 === true && client.isModemOffline() === false, 'probed=' + probed2);
	check('恢复后通知订阅者状态翻转', seen.length === 2 && seen[1] === false, JSON.stringify(seen));
	client.offModemStateChange(cb);

	let r3 = null;
	client.sendCommand('ATI').then(function (v) { r3 = v; });
	await flush();
	await flush();
	check('恢复后命令正常执行', r3 && r3.success === true, JSON.stringify(r3));

	/* ===== 4. 批量应答全部带 modem-offline ===== */
	mockImpl.batch = function () {
		return Promise.resolve({ success: true, items: [
			{ cmd: 'ATI', success: false, error: OFFLINE_ERR, cause: 'modem-offline' },
			{ cmd: 'AT+CGSN', success: false, error: OFFLINE_ERR, cause: 'modem-offline' }
		] });
	};
	client.modemOffline = false;
	client.modemOfflineError = '';
	client.modemProbeAfter = 0;
	const b2 = await client.sendBatch(['ATI', 'AT+CGSN']);
	check('batch items 带 modem-offline 时判离线并逐条透传 cause',
		Array.isArray(b2) && b2.length === 2 &&
		b2.every(function (it) { return it.success === false && it.cause === 'modem-offline'; }) &&
		client.isModemOffline() === true,
		'items=' + JSON.stringify(b2));
	check('batch 全部离线仍不计入失败熔断', client.failStreak === 0 && client.circuitOpenUntil === 0,
		'failStreak=' + client.failStreak);

	/* ===== 5. 单条批量失败（success:false + cause）同样判离线 ===== */
	mockImpl.batch = function () {
		return Promise.resolve({ success: false, error: OFFLINE_ERR, cause: 'modem-offline' });
	};
	client.modemOffline = false;
	client.modemProbeAfter = 0;
	const b3 = await client.sendBatch(['ATI']);
	check('batch 整体 modem-offline 判离线并返回 null', b3 === null && client.isModemOffline() === true,
		'offline=' + client.modemOffline);

	/* ===== 6. events.modem_connected=true 清除离线 ===== */
	client.modemOffline = true;
	client.modemOfflineError = OFFLINE_ERR;
	mockImpl.events = function () { return Promise.resolve({ seq: 1, events: [], modem_connected: true }); };
	const hc = await client.healthCheck();
	check('healthCheck 见 modem_connected=true 清除离线', hc.status === 'ok' && client.isModemOffline() === false,
		'status=' + hc.status + ' offline=' + client.modemOffline);

	/* ===== 6b. 模组回 ERROR（无 cause）不计入后端通道失败 ===== */
	{
		client.modemOffline = false;
		client.modemProbeAfter = 0;
		client.state = 'connected';
		client.connected = true;
		client.failStreak = 0;
		client.circuitOpenUntil = 0;
		client.backendKnownDown = false;
		mockImpl.at = function () { return Promise.resolve({ success: false, error: 'ERROR' }); };
		for (let i = 0; i < 4; i++) {
			const rr = await client.sendCommand('AT^XXXX');
			if (rr.success !== false || rr.error !== 'ERROR') break;
		}
		check('模组 ERROR（无 cause）不累加失败计数、不降级后端',
			client.failStreak === 0 && client.circuitOpenUntil === 0 && client.state === 'connected',
			'failStreak=' + client.failStreak + ' state=' + client.state);
	}

	/* ===== 7. events.modem_connected=false 不误判离线（保留首启探测窗口） ===== */
	client.modemOffline = false;
	mockImpl.events = function () { return Promise.resolve({ seq: 1, events: [], modem_connected: false }); };
	const hc2 = await client.healthCheck();
	check('modem_connected=false 不在探活时误报离线', hc2.status === 'ok' && client.isModemOffline() === false,
		'status=' + hc2.status + ' offline=' + client.modemOffline);

	const failed = results.filter(function (r) { return !r.ok; });
	console.log('\n===== 结果: ' + (results.length - failed.length) + '/' + results.length + ' 通过 =====');
	if (failed.length) {
		failed.forEach(function (r) { console.log('FAILED  ' + r.name + (r.detail ? '  ' + r.detail : '')); });
		process.exitCode = 1;
	}
}

main().catch(function (e) {
	console.error(e);
	process.exit(1);
});
