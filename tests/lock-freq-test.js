'use strict';
/**
 * Issue #68 锁频回归测试（零依赖，CI 自动纳入 tests/*-test.js）
 *
 * 覆盖：
 *   1) 锁 Band(type=3) 强制 forbidFlag=1，不允许重选和切换的硬锁 0 不得下发；
 *   2) 锁频点/锁小区(type=1/2) 仍尊重 mobility 0/1；
 *   3) rpc.js / mt5700.uc 的 lock_freq 参数声明顺序一致（防止按位置绑定错位）；
 *   4) 前端锁频视图不再分步发 CFUN，且默认软锁、锁 Band 隐藏移动性下拉。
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
} catch (e) {
	failed++;
	console.log('FAIL  加载/断言异常: ' + (e && e.stack ? e.stack : e));
}

console.log('===== 结果: ' + passed + '/' + (passed + failed) + ' 通过 =====');
process.exit(failed ? 1 : 0);
