'use strict';
/**
 * shutdown-rf-test.js：进程级「SIGTERM / 升级 restart 落在 CFUN=0 窗口」射频恢复验证（零依赖）。
 *
 * 背景（PR #69 复审 P1-1）：锁频事务在独立 tokio::spawn 中运行，服务收到 SIGTERM 时：
 *   1) AtClient::run 若立刻 teardown，串口 transport 被关闭，回滚命令无处可发；
 *   2) main.rs 常规后台任务收尾 5s 超时后直接退出，锁频托管任务不在收尾列表里；
 *   3) procd 默认 term_timeout 仅 5s，回滚未完就可能被 SIGKILL。
 * 本脚本在真实后端 + 真实 mock 模组链路上验证：
 *   - 后端已下发 AT+CFUN=0、第一次 AT+CFUN=1 正被注入静默时发送 SIGTERM；
 *   - 后端在退出前完成恢复（补发 CFUN=1 并回读确认）并以退出码 0 正常退出；
 *   - 进程退出后独立直连 mock 回读 AT+CFUN? 必须为 +CFUN: 1（未把模组留在飞行模式）。
 *
 * 用法：node shutdown-rf-test.js <mt5700d 二进制路径> [authKey]
 * 前置：MT5700_UCI_DIR 指向 run-e2e.sh 已生成的临时 UCI 目录（脚本会另建隔离副本）。
 */

const fs = require('fs');
const net = require('net');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');

const BIN = process.argv[2];
const AUTH_KEY = process.argv[3] || 'test-key-123';
const MOCK_PORT = 20349;
const RPC_PORT = 18766;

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

/** 直连 mock socket 发一条只读 AT（独立 socket，应答只回写到本 socket，不干扰后端通道）。 */
function mockDirect(cmd, timeoutMs) {
	return new Promise(function (resolve) {
		const s = net.connect(MOCK_PORT, '127.0.0.1');
		let buf = '';
		const timer = setTimeout(function () { s.destroy(); resolve(buf); }, timeoutMs || 1500);
		s.on('connect', function () { s.write(cmd + '\r'); });
		s.on('data', function (d) {
			buf += d.toString();
			if (/\r?\nOK\r?\n/.test('\n' + buf) || buf.indexOf('OK') >= 0) {
				clearTimeout(timer);
				s.end();
				resolve(buf);
			}
		});
		s.on('error', function () { clearTimeout(timer); resolve(buf); });
	});
}

async function main() {
	if (!BIN || !fs.existsSync(BIN)) throw new Error('后端二进制不存在: ' + BIN);
	const baseUci = process.env.MT5700_UCI_DIR;
	if (!baseUci || !fs.existsSync(path.join(baseUci, 'mt5700d'))) {
		throw new Error('缺少 MT5700_UCI_DIR（应由 run-e2e.sh 导出）');
	}

	const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'mt5700-shutdown-rf-'));
	let uciText = fs.readFileSync(path.join(baseUci, 'mt5700d'), 'utf8');
	uciText = uciText.replace(/^(\s*option\s+network_port\s+')[^']*(')/m, function (_, a, b) { return a + String(MOCK_PORT) + b; });
	fs.writeFileSync(path.join(tmpRoot, 'mt5700d'), uciText, 'utf8');
	if (fs.existsSync(path.join(baseUci, 'system'))) {
		fs.copyFileSync(path.join(baseUci, 'system'), path.join(tmpRoot, 'system'));
	}

	const logDir = process.env.TMPDIR || '/tmp';
	const mOut = fs.openSync(path.join(logDir, 'mt5700-shutdown-mock.log'), 'w');
	const rOut = fs.openSync(path.join(logDir, 'mt5700-shutdown-daemon.log'), 'w');
	let mockProc = null;
	let daemonProc = null;
	let failed = 0;
	function check(name, cond, detail) {
		console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
		if (!cond) failed++;
	}

	try {
		mockProc = spawn(process.execPath, [path.join(__dirname, 'mock-modem.js'), String(MOCK_PORT)], { stdio: ['ignore', mOut, mOut] });
		await waitPort(MOCK_PORT, 8000);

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

		/* 等 AT 通道初始化就绪 */
		let ready = false;
		for (let i = 0; i < 40 && !ready; i++) {
			const r = await rpc('at', { cmd: 'ATI', auth_key: AUTH_KEY }, 3000);
			ready = !!(r && r.result && r.result.success);
			if (!ready) await sleep(250);
		}
		check('退出恢复测试：后端 AT 通道就绪', ready);

		/* 注入 1 次 CFUN=1 静默：覆盖「SIGTERM 落在切换间隔（恢复第 1 次补发吃静默、第 2 次成功）」
		 * 与「SIGTERM 落在首次 CFUN=1 等待中（该次静默已被消耗，恢复第 1 次补发即成功）」两种时序，
		 * 两种情形都必须退出前恢复 CFUN=1 且退出码为 0。 */
		await rpc('at', { cmd: 'AT+TESTCFUN1SILENCE=1', auth_key: AUTH_KEY }, 3000);

		/* 发起锁频事务（不 await）。直接旁路查 AT+CFUN? 读到 CFUN=0 确认已进入飞行模式窗口，
		 * 再稍候 300ms 后发送 SIGTERM。 */
		const lockPromise = rpc('lock_freq', {
			kind: 'lte', type: 3, mobility: 1, bands: '8',
			arfcns: '', scs_types: '', pcis: '', toggle_airplane: true,
			auth_key: AUTH_KEY
		}, 30000);
		lockPromise.catch(function () {});

		let enteredWindow = false;
		for (let i = 0; i < 300 && !enteredWindow; i++) {
			const raw = await mockDirect('AT+CFUN?', 1000);
			if (/\+CFUN:\s*0/.test(raw)) {
				enteredWindow = true;
				break;
			}
			await sleep(30);
		}
		if (enteredWindow) await sleep(400);
		check('构造 CFUN=0 窗口：模组已进入飞行模式（CFUN=0）', enteredWindow);

		/* 在 CFUN=0 窗口内发送 SIGTERM（模拟 /etc/init.d/mt5700d stop 或升级 restart） */
		const t0 = Date.now();
		daemonProc.kill('SIGTERM');
		const exitInfo = await Promise.race([
			daemonExit,
			sleep(22000).then(function () { return { timeout: true }; })
		]);
		const elapsed = Date.now() - t0;

		check('SIGTERM 后进程在 term_timeout 预算内正常退出（非 SIGKILL/超时）',
			!exitInfo.timeout && exitInfo.code === 0 && exitInfo.signal === null,
			JSON.stringify({ exit: exitInfo, elapsedMs: elapsed }));

		/* 进程已完全退出，直连 mock 权威回读 CFUN 状态 */
		const cfunRaw = await mockDirect('AT+CFUN?');
		const cfunMatch = /\+CFUN:\s*(\d+)/.exec(cfunRaw);
		const cfunState = cfunMatch ? parseInt(cfunMatch[1], 10) : -1;
		check('进程退出前已完成射频回滚，模组未停留在 CFUN=0',
			cfunState === 1, 'CFUN=' + cfunState + ' raw=' + cfunRaw.replace(/\r?\n/g, ' '));

		try { sock.destroy(); } catch (e) {}
	} finally {
		if (daemonProc && daemonProc.exitCode === null) { try { daemonProc.kill('SIGKILL'); } catch (e) {} }
		if (mockProc && mockProc.exitCode === null) { try { mockProc.kill('SIGKILL'); } catch (e) {} }
		try { fs.closeSync(mOut); } catch (e) {}
		try { fs.closeSync(rOut); } catch (e) {}
		try { fs.rmSync(tmpRoot, { recursive: true, force: true }); } catch (e) {}
	}

	process.exit(failed ? 1 : 0);
}

main().catch(function (err) {
	console.error('FAIL  shutdown-rf-test 异常：' + (err && err.stack ? err.stack : err));
	process.exit(1);
});
