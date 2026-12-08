'use strict';

/*
 * rpc.js 命令队列与事件轮询回归测试。
 *
 * 钉死三个曾真实发生过的缺陷：
 *   1. sms_busy 退避重试若重入 sendCommand，会排到当前未完结的队列环节
 *      之后，互相等待 → 整条命令队列永久死锁（后续所有命令无响应）。
 *      修复后重试直接调内部 exec，不重入队列。
 *   2. pollEvents 无在途守卫时，响应乱序到达会把 eventSeq 拉回旧值，
 *      重放已处理过的事件。
 *   3. 轮询超时若一律不降级，后端真冻住时页面永远停在 connected；
 *      若一律降级，偶发超时又会造成重连风暴。正确语义是连续 3 次才降级。
 *
 * 用注入式假时钟驱动 setTimeout/setInterval，使 2s 重试与 6s 轮询超时
 * 可以确定性推进，测试无需真实等待。
 */

const fs = require('fs');
const path = require('path');

const libDir = path.join(__dirname, '..', 'htdocs', 'luci-static', 'resources', 'mt5700d');

/* ---------- 假时钟 ---------- */
function makeClock() {
	let now = 0, seq = 0;
	const timers = {};
	return {
		setTimeout: function (fn, ms) { const id = ++seq; timers[id] = { at: now + (ms || 0), fn: fn, interval: 0 }; return id; },
		clearTimeout: function (id) { delete timers[id]; },
		setInterval: function (fn, ms) { const id = ++seq; timers[id] = { at: now + (ms || 0), fn: fn, interval: ms || 0 }; return id; },
		clearInterval: function (id) { delete timers[id]; },
		pending: function () { return Object.keys(timers).length; },
		advance: function (ms) {
			const target = now + ms;
			for (;;) {
				let nextId = null, nextAt = Infinity;
				for (const id in timers) {
					if (timers[id].at <= target && timers[id].at < nextAt) { nextAt = timers[id].at; nextId = id; }
				}
				if (nextId === null) break;
				now = nextAt;
				const t = timers[nextId];
				if (t.interval) { t.at = now + t.interval; } else { delete timers[nextId]; }
				t.fn();
			}
			now = target;
		}
	};
}
const clock = makeClock();
const flush = function () { return new Promise(function (r) { setImmediate(r); }); };

/* ---------- 沙箱与可控 RPC mock ---------- */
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
	/* 注入假时钟：rpc.js 内部的 setTimeout/clearTimeout/setInterval/clearInterval
	 * 全部走可控时钟，Promise 仍是真实微任务。 */
	const fn = new Function('Mt5700d', 'Parse', 'E', 'L', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval',
		cleaned + '\n;return { Mt5700d: Mt5700d, Parse: Parse };');
	return fn(undefined, {}, function () { return { appendChild: function () {} }; }, sandbox.L,
		clock.setTimeout, clock.clearTimeout, clock.setInterval, clock.clearInterval);
}

let results = [];
function check(name, cond, detail) {
	results.push({ name: name, ok: !!cond, detail: detail || '' });
	console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
}

async function main() {
	const parse = loadLib('parse.js');
	const Parse = (parse && parse.Parse) || parse || {};
	/* rpc.js 以 `return Mt5700dClass` 结尾，loadLib 直接拿到该对象 */
	const ws = loadLib('rpc.js');
	const Mt5700d = (ws && ws.Mt5700d) || ws;
	const client = Mt5700d.client;
	client.state = 'connected';
	client.connected = true;

	/* ===== 1. sms_busy 重试不得死锁，且保持 FIFO ===== */
	{
		let atCall = 0;
		mockImpl.at = function () {
			atCall++;
			if (atCall === 1) return Promise.resolve({ success: false, error: 'sms_busy: 短信事务占用通道', cause: 'sms-busy' });
			return Promise.resolve({ success: true, data: 'OK\r\n', at_ms: 1700000000000 });
		};
		let r1 = null, r2 = null;
		client.sendCommand('AT+CSQ').then(function (v) { r1 = v; });
		client.sendCommand('AT+CGSN').then(function (v) { r2 = v; });
		await flush();
		clock.advance(2000);   /* 触发 2s 退避重试 */
		await flush();
		clock.advance(1);
		await flush();
		check('sms_busy 重试后首条命令完成（队列无死锁）', r1 !== null && r1.success === true,
			'r1=' + JSON.stringify(r1));
		check('重试期间排队的后续命令不被阻塞', r2 !== null && r2.success === true,
			'r2=' + JSON.stringify(r2));
		check('重试复用同一命令且 FIFO 不乱', mockCalls.at.length === 3 &&
			mockCalls.at[0][0] === 'AT+CSQ' && mockCalls.at[1][0] === 'AT+CSQ' && mockCalls.at[2][0] === 'AT+CGSN',
			'calls=' + JSON.stringify(mockCalls.at.map(function (a) { return a[0]; })));
		check('sms_busy 重试成功不计入熔断', client.failStreak === 0 && client.circuitOpenUntil === 0,
			'failStreak=' + client.failStreak);
		check('成功应答透传后端 at_ms', r1 && r1.at_ms === 1700000000000, 'at_ms=' + (r1 && r1.at_ms));
	}

	/* ===== 2. 重试仍占用则如实报错，不无限重试 ===== */
	{
		mockCalls.at = [];
		mockImpl.at = function () { return Promise.resolve({ success: false, error: 'sms_busy: 仍占用' }); };
		let r = null;
		client.sendCommand('AT+CMGF=1').then(function (v) { r = v; });
		await flush();
		clock.advance(2000);
		await flush();
		check('重试一次后仍占用则如实返回错误', r !== null && r.success === false &&
			typeof r.error === 'string' && r.error.indexOf('sms_busy:') === 0, 'r=' + JSON.stringify(r));
		check('sms_busy 最多重试一次（共 2 次调用）', mockCalls.at.length === 2, 'calls=' + mockCalls.at.length);
	}

	/* ===== 3. pollEvents 在途守卫 ===== */
	{
		const evResolvers = [];
		mockImpl.events = function () { return new Promise(function (r) { evResolvers.push(r); }); };
		client.connected = true; client.state = 'connected';
		client.eventSeq = 0; client.firstPoll = false; client.pollInFlight = false;
		client.pollEvents();
		client.pollEvents();   /* 上一轮在途，本轮必须跳过 */
		check('在途守卫阻止并发轮询', evResolvers.length === 1, 'calls=' + evResolvers.length);
		evResolvers[0]({ seq: 7, events: [] });
		await flush();
		check('应答到达后在途标记复位', client.pollInFlight === false);
		client.pollEvents();
		check('复位后可发起下一轮', evResolvers.length === 2, 'calls=' + evResolvers.length);
		evResolvers[1]({ seq: 9, events: [] });
		await flush();
		check('eventSeq 跟进后端序号', client.eventSeq === 9, 'seq=' + client.eventSeq);
	}

	/* ===== 4. 轮询超时：连续 3 次才降级 ===== */
	{
		mockImpl.events = function () { return new Promise(function () {}); };  /* 永不resolve */
		client.connected = true; client.state = 'connected';
		client.pollTimeouts = 0; client.pollInFlight = false;
		client.reconnectTimer = null; client.reconnectAttempts = 0;

		client.pollEvents(); await flush(); clock.advance(6000); await flush();
		check('单次超时不降级', client.pollTimeouts === 1 && client.connected === true,
			'timeouts=' + client.pollTimeouts + ' connected=' + client.connected);
		client.pollEvents(); await flush(); clock.advance(6000); await flush();
		check('两次超时仍不降级', client.pollTimeouts === 2 && client.connected === true,
			'timeouts=' + client.pollTimeouts);
		client.pollEvents(); await flush(); clock.advance(6000); await flush();
		check('连续三次超时降级并断开', client.pollTimeouts === 3 && client.connected === false &&
			client.state === 'error', 'timeouts=' + client.pollTimeouts + ' state=' + client.state);
		check('降级后安排退避重连定时器', client.reconnectTimer !== null);
	}

	/* ===== 5. withTimeout 成功后清理定时器（无泄漏） ===== */
	{
		client.connected = true; client.state = 'connected';
		client.failStreak = 0; client.circuitOpenUntil = 0; client.backendKnownDown = false;
		if (client.reconnectTimer) { clock.clearTimeout(client.reconnectTimer); client.reconnectTimer = null; }
		mockImpl.at = function () { return Promise.resolve({ success: true, data: 'OK', at_ms: 1 }); };
		const before = clock.pending();
		let r = null;
		client.sendCommand('ATI').then(function (v) { r = v; });
		await flush();
		check('成功命令正常返回', r !== null && r.success === true);
		check('成功后不残留超时定时器', clock.pending() === before,
			'before=' + before + ' after=' + clock.pending());
	}
}

main().then(function () {
	const fails = results.filter(function (r) { return !r.ok; });
	console.log('\n===== 结果: ' + (results.length - fails.length) + '/' + results.length + ' 通过 =====');
	if (fails.length) {
		fails.forEach(function (f) { console.log('FAILED: ' + f.name + ' — ' + f.detail); });
		process.exit(1);
	}
	process.exit(0);
}).catch(function (e) {
	console.log('FAIL  单测执行  (' + String((e && e.stack) || e) + ')');
	process.exit(1);
});