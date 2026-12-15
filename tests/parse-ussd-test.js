'use strict';

/*
 * parse.js USSD GSM7 解码回归测试。
 *
 * 钉死 unpackGsm7 必须走 GSM7 字母表 + 0x1B 扩展表，与短信正文同口径。
 * 旧实现直接 String.fromCharCode(septet)，只对字母/数字/空格碰巧正确：
 *   '@ £ $ ¥' 及扩展字符 '{ } [ ] ~ ^ | \ €' 全部解错。
 * USSD 余额/菜单应答常含这些字符，故接收侧解码必须正确。
 *
 * 向量按 GSM 03.38 默认字母表手工打包（septet 低位在前）：
 *   '$'=2 '1'=49 '0'=48 → "$10" = 82 18 0C
 *   '{' = ESC(27) + 0x28(40) → 1B 14
 *   '€' = ESC(27) + 0x65(101) → 9B 32
 *   '*'=42 '1'=49 '2'=50 '3'=51 '#'=35 → "*123#" = AA 98 6C 36 02
 */

const fs = require('fs');
const path = require('path');
const libDir = path.join(__dirname, '..', 'htdocs', 'luci-static', 'resources', 'mt5700d');
const sandbox = {
	L: {
		Class: { extend: function (o) { return o; } },
		view: { extend: function (o) { return o; } },
		rpc: { declare: function () { return function () { return Promise.resolve({}); }; } },
		uci: { load: function () { return Promise.resolve(); }, get: function () { return ''; } }
	}
};
function loadParse() {
	const code = fs.readFileSync(path.join(libDir, 'parse.js'), 'utf8');
	const cleaned = code.split('\n').filter(function (l) { return l.indexOf("'require ") !== 0; }).join('\n');
	const fn = new Function('Mt5700d', 'Parse', 'E', 'L', cleaned);
	const mod = fn(undefined, {}, function () { return { appendChild: function () {} }; }, sandbox.L);
	return mod.Parse || mod;
}

let results = [];
function check(name, cond, detail) {
	results.push({ name: name, ok: !!cond });
	console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
}

function main() {
	const Parse = loadParse();
	check('parseUssd 可用', typeof Parse.parseUssd === 'function');

	// 默认 dcs（缺省 15）走 GSM7
	let r = Parse.parseUssd('+CUSD: 0,"82180C"');
	check('GSM7 货币符 $10 正确解码', r && r.text === '$10', r && JSON.stringify(r.text));
	r = Parse.parseUssd('+CUSD: 0,"1B14"');
	check('GSM7 扩展字符 { 正确解码', r && r.text === '{', r && JSON.stringify(r.text));
	r = Parse.parseUssd('+CUSD: 0,"9B32"');
	check('GSM7 扩展字符 € 正确解码', r && r.text === '€', r && JSON.stringify(r.text));
	r = Parse.parseUssd('+CUSD: 0,"AA986C3602"');
	check('USSD 代码 *123# 正确解码', r && r.text === '*123#', r && JSON.stringify(r.text));

	// 纯字母数字（旧实现也碰巧正确，回归保护）
	// 'O'=79 'K'=75 → septets [79,75]: b0=79|((75&1)<<7)=79|128=207=0xCF; b1=75>>1=37=0x25
	r = Parse.parseUssd('+CUSD: 0,"CF25"');
	check('GSM7 字母 OK 正确解码', r && r.text === 'OK', r && JSON.stringify(r.text));

	// 发送侧：buildUssdCommand 只接受 [0-9*#+]，这些字符 Unicode==GSM7 码位，
	// 朴素打包恰好正确；验证命令格式与往返。
	const cmd = Parse.buildUssdCommand('*123#');
	check('buildUssdCommand 生成 AT+CUSD', cmd && /^AT\+CUSD=1,"[0-9A-F]+",15$/.test(cmd.command), cmd && cmd.command);
	if (cmd && cmd.command) {
		const hex = cmd.command.match(/"([0-9A-F]+)"/)[1];
		const back = Parse.parseUssd('+CUSD: 0,"' + hex + '"');
		check('USSD 代码发送→接收往返一致', back && back.text === '*123#', back && JSON.stringify(back.text));
	}

	// 显式 dcs=72 → UCS2（'A'=0x0041）
	r = Parse.parseUssd('+CUSD: 0,"0041",72');
	check('dcs=72 走 UCS2 解出 A', r && r.text === 'A', r && JSON.stringify(r.text));

	const failed = results.filter(function (x) { return !x.ok; });
	console.log('\n' + (results.length - failed.length) + '/' + results.length + ' passed');
	if (failed.length) { process.exitCode = 1; }
}

main();