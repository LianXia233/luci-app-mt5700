'use strict';
/**
 * Issue #68 锁频回归测试（零依赖，CI 自动纳入 tests/*-test.js）
 *
 * 覆盖：
 *   1) 锁 Band(type=3) 强制 forbidFlag=1，不允许重选和切换的硬锁 0 不得下发；
 *   2) 锁频点/锁小区(type=1/2) 仍尊重 mobility 0/1；
 *   3) rpc.js / mt5700.uc 的 lock_freq 参数声明顺序一致（防止按位置绑定错位）；
 *   4) 前端锁频视图不再分步发 CFUN，且默认软锁、锁 Band 隐藏移动性下拉；
 *   5) Codex P1 回滚预算契约：正常阶段受截止时间约束、恢复独享保留预算，
 *      内部总预算 < ubus_rpc 外层 < 前端 < ucode 默认 ubus 30s < uhttpd 60s。
 *
 * 运行：node tests/lock-freq-test.js
 */

const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const libDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'mt5700d');

const sandbox = {
	window: {}, Mt5700d: undefined, Parse: undefined,
	L: {
		Class: { extend: function (o) { return o; } },
		view: { extend: function (o) { return o; } },
		rpc: { declare: function () { return function () { return Promise.resolve({}); }; } },
		uci: { load: function () { return Promise.resolve(); }, get: function () { return ''; } }
	}
};
sandbox.window = sandbox;

function loadLib(name) {
	const code = fs.readFileSync(path.join(libDir, name), 'utf8')
		.split('\n')
		.filter(function (l) { return l.indexOf("'require ") !== 0; })
		.join('\n');
	const fn = new Function('Mt5700d', 'Parse', 'E', 'L', code + '\n;return { Mt5700d: Mt5700d, Parse: Parse };');
	return fn(sandbox.Mt5700d, sandbox.Parse, function () { return { appendChild: function () {} }; }, sandbox.L);
}

let passed = 0;
let failed = 0;
function check(name, cond, detail) {
	if (cond) passed++; else failed++;
	console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
}

try {
	const rpcLib = loadLib('rpc.js');
	const Mt5700d = (rpcLib && rpcLib.Mt5700d) || rpcLib;
	const parseLib = loadLib('parse.js');
	const Parse = (parseLib && parseLib.Parse) || parseLib;

	check('rpc.js 提供 lockFreq 原子事务入口', typeof Mt5700d.client.lockFreq === 'function');

	const band0 = Parse.buildLockCommand('nr', 3, 0, [{ band: 78 }]);
	const band1 = Parse.buildLockCommand('nr', 3, 1, [{ band: 78 }]);
	check('锁 Band 传 mobility=0 也强制 forbidFlag=1', band0 === 'AT^NRFREQLOCK=3,1,1,"78"', band0);
	check('锁 Band 传 mobility=1 保持 forbidFlag=1', band1 === 'AT^NRFREQLOCK=3,1,1,"78"', band1);

	const lteBand = Parse.buildLockCommand('lte', 3, 0, [{ band: 3 }, { band: 8 }]);
	check('LTE 锁 Band 同样强制 forbidFlag=1', lteBand === 'AT^LTEFREQLOCK=3,1,2,"3,8"', lteBand);

	const cellHard = Parse.buildLockCommand('lte', 2, 0, [{ band: 8, arfcn: '3450', pci: '256' }]);
	const cellSoft = Parse.buildLockCommand('lte', 2, 1, [{ band: 8, arfcn: '3450', pci: '256' }]);
	check('锁小区保留硬锁 forbidFlag=0', cellHard === 'AT^LTEFREQLOCK=2,0,1,"8","3450","256"', cellHard);
	check('锁小区允许软锁 forbidFlag=1', cellSoft === 'AT^LTEFREQLOCK=2,1,1,"8","3450","256"', cellSoft);

	const freqHard = Parse.buildLockCommand('nr', 1, 0, [{ band: 78, arfcn: '630000', scs: 1 }]);
	check('锁频点尊重 forbidFlag=0', freqHard === 'AT^NRFREQLOCK=1,0,1,"78","630000","1"', freqHard);

	let threw = false;
	try { Parse.buildLockCommand('lte', 1, 2, [{ band: 8, arfcn: '3450' }]); } catch (e) { threw = true; }
	check('非法 mobility 仍被拒绝', threw);
	check('type=0 生成解锁命令', Parse.buildLockCommand('lte', 0, 1, []) === 'AT^LTEFREQLOCK=0');

	/* 三处参数声明顺序必须一致，否则 LuCI 按位置绑定会静默错位 */
	const rpcJs = fs.readFileSync(path.join(libDir, 'rpc.js'), 'utf8');
	const ucode = fs.readFileSync(path.join(root, 'root', 'usr', 'share', 'rpcd', 'ucode', 'mt5700.uc'), 'utf8');
	const rpcParams = (rpcJs.match(/var rpcLockFreq = L\.rpc\.declare\(\{[\s\S]*?params:\s*\[([^\]]+)\]/) || [])[1] || '';
	const ucodeArgs = (ucode.match(/lock_freq:\s*\{[\s\S]*?args:\s*\{([^}]+)\}/) || [])[1] || '';
	const norm = function (s) { return s.split(',').map(function (x) { return x.trim().replace(/^['"]|['"]$/g, '').split(':')[0].trim(); }).filter(Boolean); };
	const expected = ['kind', 'type', 'mobility', 'bands', 'arfcns', 'scs_types', 'pcis', 'toggle_airplane'];
	check('rpc.js 的 lock_freq 参数顺序正确', JSON.stringify(norm(rpcParams)) === JSON.stringify(expected), norm(rpcParams).join(','));
	check('mt5700.uc 的 lock_freq 参数顺序与 rpc.js 一致', JSON.stringify(norm(ucodeArgs).slice(0, expected.length)) === JSON.stringify(expected), norm(ucodeArgs).join(','));

	const viewDir = path.join(root, 'htdocs', 'luci-static', 'resources', 'view', 'mt5700d');
	const view = fs.readFileSync(path.join(viewDir, 'network_settings.js'), 'utf8');
	const scan = fs.readFileSync(path.join(viewDir, 'scan.js'), 'utf8');
	check('网络设置默认软锁', /lteMobility:\s*1/.test(view) && /nrMobility:\s*1/.test(view));
	check('type=3 隐藏移动性下拉并给出说明', /type === 3[\s\S]{0,400}forbidFlag=1/.test(view));
	check('网络设置不再前端分步发 CFUN', view.indexOf('Ui.setFlightMode(') < 0);
	check('扫频页不再前端分步发 CFUN', scan.indexOf('Ui.setFlightMode(') < 0);
	check('两个视图都改用后端原子事务', view.indexOf('.lockFreq(') >= 0 && scan.indexOf('.lockFreq(') >= 0);

	/* Codex P1：回滚预算与取消安全契约 */
	const rfRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'rf.rs'), 'utf8');
	const ubusRpcRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'ubus_rpc.rs'), 'utf8');
	const secs = function (src, name) {
		const m = new RegExp('const ' + name + ':\\s*Duration\\s*=\\s*Duration::from_secs\\((\\d+)\\)').exec(src);
		return m ? parseInt(m[1], 10) : -1;
	};
	const totalBudget = secs(rfRs, 'LOCK_TOTAL_BUDGET');
	const recoverReserve = secs(rfRs, 'LOCK_RECOVER_RESERVE');
	const ubusLockTimeout = secs(ubusRpcRs, 'LOCK_TIMEOUT');
	const frontLockTimeout = parseInt((rpcJs.match(/var LOCK_FREQ_TIMEOUT_MS\s*=\s*(\d+)/) || [])[1] || '-1', 10);
	const ucodeLockTimeout = parseInt((ucode.match(/const LOCK_FREQ_RPC_TIMEOUT_SEC\s*=\s*(\d+)/) || [])[1] || '-1', 10);
	check('恢复保留预算内嵌于内部总预算且为正',
		recoverReserve > 0 && totalBudget > recoverReserve, 'total=' + totalBudget + 's reserve=' + recoverReserve + 's');
	check('预算顺序：内部总预算 < ubus_rpc 外层 < 前端 < ucode 默认 ubus 30s < uhttpd 60s',
		ubusLockTimeout > totalBudget && ubusLockTimeout * 1000 < frontLockTimeout && frontLockTimeout < 30000,
		JSON.stringify({ total: totalBudget, ubus: ubusLockTimeout, frontMs: frontLockTimeout }));
	check('mt5700.uc 锁频说明预算与 ubus_rpc 外层预算一致',
		ucodeLockTimeout === ubusLockTimeout, 'ucode=' + ucodeLockTimeout + ' ubus=' + ubusLockTimeout);
	check('锁频事务在独立 tokio::spawn 任务执行且 await JoinHandle（外层 drop 仅 detach）',
		/let handle = tokio::spawn\(async move \{[\s\S]*?run_lock_transaction[\s\S]*?\}\);\s*match handle\.await/.test(rfRs));
	check('restore_radio 使用不可被服务关闭信号取消的回滚 watch 并受保留预算约束',
		/let \(_recover_tx, recover_ctx\) = tokio::sync::watch::channel\(false\);[\s\S]*?timing\.restore_cfun_timeout/.test(rfRs));
	check('锁频未确认恢复时强制进入 restore_radio，而非只看 failed 标志',
		/if !out\.radio_recovered \{\s*restore_radio\(client, &tx, &mut out, timing\)\.await;\s*\}/.test(rfRs));

	/* PR #69 后续审查回归门禁：以下契约被改回视为回归 */
	const atClientRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'atclient.rs'), 'utf8');
	const mainRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'main.rs'), 'utf8');
	const scheduleRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'schedule.rs'), 'utf8');
	const rpcServerRs = fs.readFileSync(path.join(root, 'src', 'rust', 'src', 'rpcserver.rs'), 'utf8');
	const initd = fs.readFileSync(path.join(root, 'root', 'etc', 'init.d', 'mt5700d'), 'utf8');
	const changelog = fs.readFileSync(path.join(root, 'CHANGELOG.md'), 'utf8');

	check('P1-1：退出前等待活动射频事务屏障接入 main.rs 与 AtClient::run',
		mainRs.indexOf('rf::wait_active_transactions(') >= 0
			&& atClientRs.indexOf('crate::rf::wait_active_transactions(') >= 0);
	check('P1-1：init.d 显式配置 procd term_timeout >= 20s（防 SIGKILL 打断回滚）',
		(function () {
			const m = /procd_set_param\s+term_timeout\s+(\d+)/.exec(initd);
			return !!m && parseInt(m[1], 10) >= 20000;
		})());
	check('P1-2：failed=true 时跳过 wait_for_rf 直接回滚',
		/if !failed \{\s*let \(cfun_back, reg\) = wait_for_rf\(/.test(rfRs));
	check('P2-3：step 与 query_cfun_state 使用外层硬墙钟 timeout 防前导开销顶穿预算',
		rfRs.indexOf('tokio::time::timeout(timeout, client.run_in_transaction(ctx, tx, command, reply_budget))') >= 0
			&& rfRs.indexOf('tokio::time::timeout(t, client.run_in_transaction(ctx, tx, "AT+CFUN?", t))') >= 0);
	check('Codex P2：restore_radio 的 CFUN=1 保留完整 restore_cfun_timeout 应答窗口，外层墙钟另受保留预算约束',
		/let Some\(reply_t\) = budget\.timeout\(timing\.restore_cfun_timeout\)[\s\S]*?reply_t\.saturating_add\(STEP_PRELUDE_BUDGET\)\.min\(remaining_until\(deadline\)\)[\s\S]*?step\(&recover_ctx, client, tx, "AT\+CFUN=1", reply_t, wall_t\)/.test(rfRs));
	check('P2-4：bands/arfcns/pcis/scs 均经 is_digits 纯数字校验',
		rfRs.indexOf('fn is_digits(') >= 0
			&& rfRs.indexOf('!band_list.iter().all(|b| is_digits(b))') >= 0
			&& rfRs.indexOf('!pci_list.iter().all(|p| is_digits(p))') >= 0
			&& rfRs.indexOf('!scs.iter().all(|s| is_digits(s))') >= 0);
	check('P2-5 + P3：区分 CFUN 读不到(None)与读到 0，注册解析支持 C5GREG 且回退不误终止',
		rfRs.indexOf('cfun_back: Option<bool>') >= 0 && rfRs.indexOf('+C5GREG:') >= 0);
	check('P2-6：note_reconnect 清除 manual_lock',
		/async fn note_reconnect[\s\S]*?s\.manual_lock = false;/.test(scheduleRs));
	check('P3：handle_sms 紧邻自身文档注释（短信业务入口），不挂到 handle_lock_freq',
		/\/\/\/ 短信业务入口。所有动作都实时下发 AT，不含任何缓存分支。\s*async fn handle_sms\(/.test(rpcServerRs)
			&& !/\/\/\/ 短信业务入口[\s\S]{0,300}async fn handle_lock_freq/.test(rpcServerRs));
	check('v2.4.2 正式版小节位于 v2.4.1 之上且完整收录 2026-12-28 锁频修复，不回写到已发布小节',
		(function () {
			const v242Idx = changelog.indexOf('## 🐛 v2.4.2');
			const v241Idx = changelog.indexOf('## 🛡️ v2.4.1');
			if (!(v242Idx >= 0 && v241Idx > v242Idx) || changelog.slice(v241Idx).indexOf('2026-12-28') >= 0) return false;
			const sec = changelog.slice(v242Idx, v241Idx);
			return sec.indexOf('锁频无法注网修复（Issue #68') >= 0
				&& sec.indexOf('恢复补发 CFUN=1 保留完整应答窗口') >= 0;
		})());
} catch (e) {
	failed++;
	console.log('FAIL  加载/断言异常: ' + (e && e.stack ? e.stack : e));
}

console.log('===== 结果: ' + passed + '/' + (passed + failed) + ' 通过 =====');
process.exit(failed ? 1 : 0);
