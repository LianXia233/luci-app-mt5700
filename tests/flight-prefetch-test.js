'use strict';

/*
 * 首轮飞行模式 CFUN 预探针回归测试（PR #80 Codex P2）。
 *
 * 场景：状态页冷启动时 state.cfun 为 null，模组已在飞行模式（CFUN=0/4）。
 * 旧逻辑立即组批并带上 12 条 FLIGHT_SKIP_CMDS 射频命令，atCommand 又等
 * prefetchPending，导致飞行模式首屏要等整批跑完或 24s 超时才渲染。
 *
 * 现在要求：
 *   1. 先单探 AT+CFUN?（预算 5s）再组批，且 prefetchPending 同步就位，
 *      调用方不会趁预探未完成抢发单条射频查询；
 *   2. 预探结果写入 prefetch 供 updateNetworkInfo 消费（不重复发 CFUN，保留 at_ms）；
 *   3. 飞行模式 batch 不含 FLIGHT_SKIP_CMDS；正常模式 batch 不含重复 CFUN 但保留射频查询；
 *   4. 后续轮由在线切入 CFUN=4 时也立即剔除射频查询；预探 reject 不卡死预取链。
 *
 * 运行：node tests/flight-prefetch-test.js
 */

const fs = require('fs');
const path = require('path');

const file = path.join(__dirname, '..', 'htdocs', 'luci-static', 'resources', 'view', 'mt5700d', 'network_status.js');
const src = fs.readFileSync(file, 'utf8');

const start = src.indexOf('var ROUND_CMDS = [');
const end = src.indexOf('function loadDeviceInfo()', start);
if (start < 0 || end < 0 || end <= start) {
	console.error('FAIL  无法定位预取代码段');
	process.exit(1);
}
const snippet = src.slice(start, end);

let passed = 0;
let failed = 0;
function check(name, ok, detail) {
	if (ok) { passed++; console.log('PASS  ' + name); }
	else { failed++; console.log('FAIL  ' + name + (detail ? '  (' + detail + ')' : '')); }
}

const FLIGHT_SKIP = [
	'AT^MONSC', 'AT^HFREQINFO?', 'AT^MONSSC', 'AT^CASCELLINFO?',
	'AT^LENDC?', 'AT+C5GREG?', 'AT^TXPOWER?', 'AT^NTXPOWER?',
	'AT+CGPADDR', 'AT^TRANSMODE?', 'AT^DSFLOWQRY', 'AT^DHCP?', 'AT+CGREG?'
];

function deferred() {
	let resolve, reject;
	const promise = new Promise(function (res, rej) { resolve = res; reject = rej; });
	return { promise, resolve, reject };
}

function makeHarness(initialCfun, probeImpl) {
	const state = { cfun: initialCfun };
	const events = [];
	const singles = [];
	const batches = [];
	let offline = false;
	const client = {
		sendCommand: function (cmd, timeoutMs) {
			singles.push({ cmd: cmd, timeoutMs: timeoutMs });
			events.push('single:' + cmd);
			if (cmd === 'AT+CFUN?') return probeImpl(cmd);
			return Promise.resolve({ success: true, data: cmd + '-single', at_ms: 123 });
		},
		sendBatch: function (cmds) {
			batches.push(cmds.slice());
			events.push('batch:' + cmds.length);
			return Promise.resolve(cmds.map(function (c, i) {
				return { cmd: c, success: true, data: 'batch-' + c, at_ms: 1000 + i };
			}));
		}
	};
	const fn = new Function(
		'Mt5700d', 'state', 'isModemOffline', 'isFlightMode', 'parseCfunResult',
		'ttlFor', 'atTtlCache', 'tmQueryUseful',
		snippet + '\n;return { prefetchRound: prefetchRound, atCommand: atCommand, getPending: function () { return prefetchPending; } };'
	);
	const api = fn(
		{ client: client }, state,
		function () { return offline; },
		function () { return state.cfun === 0 || state.cfun === 4; },
		function (res) {
			if (!res || res.success !== true || !res.data) return null;
			const m = String(res.data).match(/\+CFUN:\s*(\d+)/);
			return m ? parseInt(m[1], 10) : null;
		},
		function () { return 0; }, {}, function () { return false; }
	);
	return { state, events, singles, batches, client, api, setOffline: function (v) { offline = v; } };
}

async function flush() { await new Promise(function (r) { setTimeout(r, 0); }); }

async function main() {
	/* 1. 冷启动即飞行模式：CFUN 未完成前不发 batch，也不抢发单条 MONSC */
	const d1 = deferred();
	const h1 = makeHarness(null, function () { return d1.promise; });
	const pr1 = h1.api.prefetchRound();
	// 模拟 refreshAll 同步起跑的任务：紧接 prefetchRound 调用 atCommand
	const earlyMonsc = h1.api.atCommand('AT^MONSC');
	await flush();
	check('CFUN 预探未完成时不发送批量，也不抢发单条射频查询',
		h1.singles.length === 1 && h1.singles[0].cmd === 'AT+CFUN?' && h1.batches.length === 0,
		JSON.stringify({ singles: h1.singles, batches: h1.batches }));
	check('AT+CFUN? 预探预算为 5000ms（不沿用默认 16s）', h1.singles[0].timeoutMs === 5000);

	d1.resolve({ success: true, data: '+CFUN: 0\r\nOK', at_ms: 555 });
	const monscRes = await earlyMonsc;
	await pr1;
	const batchProbeCmd = h1.batches.length ? h1.batches[0][0] : null;
	const batchProbeRes = batchProbeCmd ? await h1.api.atCommand(batchProbeCmd) : null;
	const cfunRes = await h1.api.atCommand('AT+CFUN?');
	check('飞行模式首轮状态更新为 cfun=0', h1.state.cfun === 0);
	check('飞行模式 batch 不含任何 FLIGHT_SKIP_CMDS 射频命令',
		h1.batches.length === 1 && h1.batches[0].every(function (c) { return FLIGHT_SKIP.indexOf(c) < 0; }),
		JSON.stringify(h1.batches));
	check('batch 不含重复 AT+CFUN?，且 CFUN 预探结果从 prefetch 消费（不二次下发、保留 at_ms）',
		h1.batches[0].indexOf('AT+CFUN?') < 0 && h1.singles.length === 1
		&& cfunRes.at_ms === 555 && cfunRes.success === true);
	check('飞行模式下直接请求 FLIGHT_SKIP 命令也不向模组下发射频查询',
		monscRes && monscRes.cause === 'flight-mode' && h1.singles.every(function (s) { return s.cmd !== 'AT^MONSC'; }));
	check('非射频 batch 结果被 atCommand 正常消费且保留 at_ms',
		batchProbeRes && batchProbeRes.data === 'batch-' + batchProbeCmd && batchProbeRes.at_ms >= 1000, JSON.stringify(batchProbeRes));
	check('预取完成后 prefetchPending 已清理', h1.api.getPending() === null);

	/* 2. 正常在线模式：预探 CFUN=1 后 batch 保留射频查询 */
	const h2 = makeHarness(null, function () {
		return Promise.resolve({ success: true, data: '+CFUN: 1\r\nOK', at_ms: 700 });
	});
	await h2.api.prefetchRound();
	const monsc2 = await h2.api.atCommand('AT^MONSC');
	check('正常模式 batch 保留射频遥测命令且不重复下发 CFUN',
		h2.batches.length === 1 && h2.batches[0].indexOf('AT^MONSC') >= 0
		&& h2.batches[0].indexOf('AT+CFUN?') < 0 && h2.state.cfun === 1);
	check('正常模式预取 AT^MONSC 返回批量数据',
		monsc2 && monsc2.data === 'batch-AT^MONSC', JSON.stringify(monsc2));

	/* 3. 已知在线后，本轮切入 CFUN=4：预探先读到 4，立即剔除射频查询 */
	const h3 = makeHarness(1, function () {
		return Promise.resolve({ success: true, data: '+CFUN: 4\r\nOK', at_ms: 800 });
	});
	await h3.api.prefetchRound();
	check('后续轮切入飞行模式（CFUN=4）同样先探针再剔除射频命令',
		h3.state.cfun === 4 && h3.batches.length === 1
		&& h3.batches[0].every(function (c) { return FLIGHT_SKIP.indexOf(c) < 0; }));

	/* 4. CFUN 预探 reject：promise 链容错、不卡死 prefetchPending */
	const h4 = makeHarness(null, function () { return Promise.reject(new Error('probe timeout')); });
	await h4.api.prefetchRound();
	check('CFUN 预探异常被捕获且 prefetchPending 正确复位', h4.api.getPending() === null);

	console.log('\n' + passed + ' passed, ' + failed + ' failed');
	process.exit(failed ? 1 : 0);
}

main().catch(function (e) { console.error(e); process.exit(1); });
