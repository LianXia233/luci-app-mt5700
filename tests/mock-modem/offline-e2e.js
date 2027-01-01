'use strict';
/**
 * offline-e2e.js：无模组（后端无可用 AT 链路）快速失败端到端验证（零依赖）。
 *
 * 场景：Rust 后端运行中，但 USB 模组未插入 / AT 通道不可用
 *       （这里把 network_port 指向无人监听的端口，后端重连循环持续退避）。
 * 验证：
 *   1) events 返回 modem_connected=false，仍保持 {seq,events} 结构；
 *   2) 单条 at 立即返回 success:false + cause:'modem-offline'，不进入排队/超时；
 *   3) batch（24 条）整批立即失败，绝不逐条执行 24 次排队；
 *   4) 连续多轮 at / batch 总耗时仍在预算内（无模组不拖死 rpcd/LuCI 的关键）；
 *   5) 伪命令（AT+CONNECT? / AT+SCHED?）仍由后端本地应答，不依赖模组；
 *   6) SIGTERM 正常退出（退出码 0）。
 *
 * 用法：node offline-e2e.js <mt5700d 二进制路径> [authKey]
 * 前置：MT5700_UCI_DIR 指向 run-e2e.sh 已生成的临时 UCI 目录（脚本会另建隔离副本）。
 */

const fs = require('fs');
const net = require('net');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');

const BIN = process.argv[2];
const AUTH_KEY = process.argv[3] || 'test-key-123';
const DEAD_PORT = 20359;   /* 无人监听：模拟无模组/AT 通道不可用 */
const RPC_PORT = 18767;

function sleep(ms) { return new Promise(r => setTimeout(r, ms)); }

function waitPort(port, timeoutMs) {
	const deadline = Date.now() + timeoutMs;
	return new Promise(function (resolve, reject) {
		(function tryOnce() {
			const s = net.connect(port, '127.0.0.1');
			s.once('connect', function () { s.end(); resolve(); });
			s.once('error', function () {
				s.destroy();
				if (Date.now() >= deadline) reject(new Error('端口 ' + port + ' 等待超时'));
				else setTimeout(tryOnce, 150);
			});
		})();
	});
}

async function main() {
	if (!BIN || !fs.existsSync(BIN)) throw new Error('后端二进制不存在: ' + BIN);
	const baseUci = process.env.MT5700_UCI_DIR;
	if (!baseUci || !fs.existsSync(path.join(baseUci, 'mt5700d'))) {
		throw new Error('缺少 MT5700_UCI_DIR（应由 run-e2e.sh 导出）');
	}

	const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'mt5700-offline-'));
	let uciText = fs.readFileSync(path.join(baseUci, 'mt5700d'), 'utf8');
	uciText = uciText.replace(/^(\s*option\s+network_port\s+')[^']*(')/m, function (_, a, b) { return a + String(DEAD_PORT) + b; });
	fs.writeFileSync(path.join(tmpRoot, 'mt5700d'), uciText, 'utf8');
	if (fs.existsSync(path.join(baseUci, 'system'))) {
		fs.copyFileSync(path.join(baseUci, 'system'), path.join(tmpRoot, 'system'));
	}

	const logDir = process.env.TMPDIR || '/tmp';
	const rOut = fs.openSync(path.join(logDir, 'mt5700-offline-daemon.log'), 'w');
	let daemonProc = null;
	let failed = 0;
	function check(name, cond, detail) {
		console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
		if (!cond) failed++;
	}

	try {
		daemonProc = spawn(BIN, [], {
			env: Object.assign({}, process.env, {
				MT5700_UCI_DIR: tmpRoot,
				MT5700_TEST_RPC_PORT: String(RPC_PORT),
				TZ: 'CST-8'
			}),
			stdio: ['ignore', rOut, rOut]
		});
		const daemonExit = new Promise(function (resolve) {
			daemonProc.once('exit', function (code, signal) { resolve({ code: code, signal: signal }); });
		});

		await waitPort(RPC_PORT, 10000);

		/* 后端 RPC 客户端（newline-JSON） */
		const sock = net.connect(RPC_PORT, '127.0.0.1');
		let rbuf = '';
		let nextId = 1;
		const pendings = new Map();
		sock.on('data', function (d) {
			rbuf += d.toString();
			let idx;
			while ((idx = rbuf.indexOf('\n')) >= 0) {
				const line = rbuf.slice(0, idx).trim();
				rbuf = rbuf.slice(idx + 1);
				if (!line) continue;
				try {
					const obj = JSON.parse(line);
					if (obj && obj.id !== undefined && pendings.has(String(obj.id))) {
						const p = pendings.get(String(obj.id));
						pendings.delete(String(obj.id));
						clearTimeout(p.timer);
						p.resolve(obj);
					}
				} catch (e) { /* 忽略非 JSON 行 */ }
			}
		});
		sock.on('error', function () {});
		function rpc(method, params, timeoutMs) {
			return new Promise(function (resolve) {
				const id = nextId++;
				const timer = setTimeout(function () {
					pendings.delete(String(id));
					resolve({ error: { message: 'RPC 超时' } });
				}, timeoutMs || 15000);
				pendings.set(String(id), { resolve: resolve, timer: timer });
				sock.write(JSON.stringify({ id: id, method: method, params: params || {} }) + '\n');
			});
		}
		function at(cmd) {
			return rpc('at', { cmd: cmd, auth_key: AUTH_KEY });
		}

		await sleep(400);   /* 让后端完成首次连接失败并进入重连退避 */

		/* 1. events 的 modem_connected 标记 */
		{
			const r = await rpc('events', { since: 0, auth_key: AUTH_KEY }, 5000);
			const res = r.result || {};
			check('events 结构保持 {seq,events,modem_connected}',
				typeof res.seq === 'number' && Array.isArray(res.events) && res.modem_connected === false,
				JSON.stringify({ seq: res.seq, events: Array.isArray(res.events), modem_connected: res.modem_connected }));
		}

		/* 2. 单条 at 快速返回 modem-offline */
		{
			const t0 = Date.now();
			const r = await at('AT^HCSQ?');
			const res = r.result || {};
			const elapsed = Date.now() - t0;
			check('无模组单条 AT 快速返回 modem-offline',
				res.success === false && res.cause === 'modem-offline' && !!res.error && elapsed < 1500,
				'elapsed=' + elapsed + 'ms cause=' + res.cause + ' error=' + res.error);
		}

		/* 3. batch 整批快速失败 */
		{
			const cmds = [];
			for (let i = 0; i < 24; i++) cmds.push(i === 0 ? 'ATI' : 'AT^HCSQ?');
			const t0 = Date.now();
			const r = await rpc('batch', { cmds: cmds, auth_key: AUTH_KEY }, 15000);
			const res = r.result || {};
			const elapsed = Date.now() - t0;
			check('无模组 batch(24 条) 整批快速失败（不逐条排队）',
				res.success === false && res.cause === 'modem-offline' && elapsed < 1500,
				'elapsed=' + elapsed + 'ms cause=' + res.cause);
		}

		/* 4. 连续多轮 at / batch 总耗时仍在预算内 */
		{
			const t0 = Date.now();
			let offlineCount = 0;
			const cmds = ['ATI', 'AT+CGSN', 'AT^HCSQ?', 'AT^MONSC', 'AT+CFUN?'];
			for (let i = 0; i < 10; i++) {
				const r = await at('ATI');
				if (r.result && r.result.cause === 'modem-offline') offlineCount++;
			}
			for (let i = 0; i < 3; i++) {
				const r = await rpc('batch', { cmds: cmds, auth_key: AUTH_KEY }, 15000);
				if (r.result && r.result.cause === 'modem-offline') offlineCount++;
			}
			const elapsed = Date.now() - t0;
			check('连续 10 条 AT + 3 次 batch 全部快速失败且总耗时 <4s',
				offlineCount === 13 && elapsed < 4000,
				'ok=' + offlineCount + '/13 elapsed=' + elapsed + 'ms');
		}

		/* 5. 伪命令不依赖模组，仍由后端本地应答 */
		{
			const r = await at('AT+CONNECT?');
			const d = String(r.result && r.result.data);
			check('伪命令 AT+CONNECT? 无模组仍正常应答',
				r.result && r.result.success === true && /\+\s*CONNECT:\s*0/.test(d),
				JSON.stringify(r.result || r.error));
		}
		{
			const r = await at('AT+SCHED?');
			const d = String(r.result && r.result.data);
			check('伪命令 AT+SCHED? 无模组仍正常应答',
				r.result && r.result.success === true && d.indexOf('enabled') >= 0,
				d.slice(0, 60));
		}

		/* 6. SIGTERM 正常退出 */
		{
			const t0 = Date.now();
			daemonProc.kill('SIGTERM');
			const exitInfo = await Promise.race([
				daemonExit,
				sleep(15000).then(function () { return { timeout: true }; })
			]);
			const elapsed = Date.now() - t0;
			check('无模组场景 SIGTERM 在预算内正常退出',
				!exitInfo.timeout && exitInfo.code === 0 && exitInfo.signal === null,
				JSON.stringify({ exit: exitInfo, elapsedMs: elapsed }));
		}

		sock.end();
	} finally {
		if (daemonProc && daemonProc.exitCode === null) daemonProc.kill('SIGKILL');
		try { fs.closeSync(rOut); } catch (e) { /* ignore */ }
		try { fs.rmSync(tmpRoot, { recursive: true, force: true }); } catch (e) { /* ignore */ }
	}

	console.log('===== 无模组快速失败测试: ' + (failed === 0 ? 'PASS' : 'FAIL(' + failed + ')') + ' =====');
	if (failed !== 0) process.exitCode = 1;
}

main().catch(function (e) {
	console.error(e);
	process.exit(1);
});
