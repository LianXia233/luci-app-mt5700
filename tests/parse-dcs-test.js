'use strict';

/*
 * parse.js TP-DCS 解码回归测试。
 *
 * 钉死前端 dcsEncoding 与后端 pdu.rs::resolve_encoding 的逐组一致性，
 * 以及 udLen（用户数据长度）与正文解码必须共用同一个字符集判定。
 *
 * 曾真实发生的缺陷：
 *   1. C/D 组前端用 bit3 选字符集，后端用 bit2 → 同一条 PDU 两处解出不同结果；
 *   2. E 组前端按 bit3 条件判定，后端恒 UCS2；
 *   3. F 组前端恒按 GSM7，后端 bit3 置位时是 8bit；
 *   4. udLen 另用一套 (dcs & 0x0C) 位运算，与正文的 dcsEncoding 不一致，
 *      在 C/D/E/F 组会按错误长度切用户数据，导致正文乱码或截断。
 *
 * 后端是带单测的出厂解码器，前端预览必须与它同口径。
 * 测试通过公开入口 api.decodeIncomingPdu 构造 DELIVER PDU 验证解码结果。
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
	// parse.js 末尾自带 `return ParseClass;`，函数直接返回 api 对象本身。
	const mod = fn(undefined, {}, function () { return { appendChild: function () {} }; }, sandbox.L);
	return mod.Parse || mod;
}

let results = [];
function check(name, cond, detail) {
	results.push({ name: name, ok: !!cond });
	console.log((cond ? 'PASS' : 'FAIL') + '  ' + name + (detail ? '  (' + detail + ')' : ''));
}

/*
 * 构造一条 DELIVER PDU（MTI=0，无 UDH、无 TP-VP）：
 *   00              SMSC 长度 0
 *   00              首字节（DELIVER）
 *   02 91 00        OA：长度 2、国际 ton、号码字节 00（号码内容不影响本测试）
 *   00              PID
 *   <dcs>           待测 DCS
 *   00000000000000  TP-SCTS（7 字节，DELIVER 恒有；内容不影响字符集测试）
 *   <udl><ud>       用户数据长度与内容
 */
function deliver(dcsHex, udlHex, udHex) {
	return '000002910000' + dcsHex + '00000000000000' + udlHex + udHex;
}

function main() {
	const Parse = loadParse();
	check('decodeIncomingPdu 可用', typeof Parse.decodeIncomingPdu === 'function');

	// 通用组（与后端一致，原本就正确，回归保护）
	// GSM7：UDL=1 septet，UD=0x41 → 'A'
	let r = Parse.decodeIncomingPdu(deliver('00', '01', '41'));
	check('DCS=0x00 通用组 GSM7 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));
	// 8bit：UDL=1 字节，UD=0x41 → 'A'（后端 0x04 → 8bit）
	r = Parse.decodeIncomingPdu(deliver('04', '01', '41'));
	check('DCS=0x04 通用组 8bit 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));
	// UCS2：UDL=2 字节，UD=0x0041 → 'A'（后端 0x08 → UCS2）
	r = Parse.decodeIncomingPdu(deliver('08', '02', '0041'));
	check('DCS=0x08 通用组 UCS2 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));

	// C/D 组：后端 bit2 选字符集。D4（bit2 置位）→ UCS2。
	// 旧前端按 bit3 判成 GSM7，会把 0x0041 解成 '@…' 而非 'A'。
	r = Parse.decodeIncomingPdu(deliver('D4', '02', '0041'));
	check('DCS=0xD4 消息等待组 bit2→UCS2 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));
	// D0（bit2 清零）→ GSM7
	r = Parse.decodeIncomingPdu(deliver('D0', '01', '41'));
	check('DCS=0xD0 消息等待组 bit2=0→GSM7 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));

	// E 组：后端恒 UCS2。E0 旧前端按 bit3 判成 GSM7。
	r = Parse.decodeIncomingPdu(deliver('E0', '02', '0041'));
	check('DCS=0xE0 消息等待存储组恒 UCS2 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));

	// F 组：后端 bit3 选字符集。F0 → GSM7，F8 → 8bit。
	r = Parse.decodeIncomingPdu(deliver('F0', '01', '41'));
	check('DCS=0xF0 数据编码组 bit3=0→GSM7 解出 A', r && r.content === 'A', r && JSON.stringify(r.content));
	// F8 → 8bit：UD=0x80 按 8bit 是 U+0080；旧前端恒 GSM7 会解成 '@'（septet 0x00）。
	r = Parse.decodeIncomingPdu(deliver('F8', '01', '80'));
	check('DCS=0xF8 数据编码组 bit3=1→8bit 解出 U+0080', r && r.content === '\u0080', r && JSON.stringify(r.content));

	// udLen 同口径回归：UCS2 的 UDL 是字节数（=2×字符数）。
	// 若 udLen 仍按旧的 (dcs&0x0C) 位运算，D4/E0 会被当成 8bit/GSM7 长度而错切。
	// 两个 UCS2 字符 'AB' = 0x00410042，UDL=4。
	r = Parse.decodeIncomingPdu(deliver('08', '04', '00410042'));
	check('UCS2 多字符 udLen=2×字符数 解出 AB', r && r.content === 'AB', r && JSON.stringify(r.content));
	r = Parse.decodeIncomingPdu(deliver('E0', '04', '00410042'));
	check('E 组 UCS2 多字符 udLen 同口径 解出 AB', r && r.content === 'AB', r && JSON.stringify(r.content));

	/*
	 * SCTS 时区对齐：与后端 pdu.rs::decode_timestamp 同口径。
	 * 短信中心本地时间 2025-08-25 12:00:00，SCTS 字节（半字节交换）：
	 *   年25=52 月08=80 日25=52 时12=21 分00=00 秒00=00 时区=<tz>
	 * 真正时刻 = 本地字段按 UTC 解释 − 时区偏移。
	 */
	function deliverScts(tzHex) {
		return '000002910000' + '00' + '528052210000' + tzHex + '01' + '41';
	}
	// +08:00 = 32 刻钟 → tz 字节 0x23（十位3在低半字节、个位2在高半字节）
	r = Parse.decodeIncomingPdu(deliverScts('23'));
	check('SCTS +08:00 还原 UTC 04:00',
		r && r.date && r.date.getTime() === Date.UTC(2025, 7, 25, 4, 0, 0),
		r && r.date && r.date.toISOString());
	// 偏移 0 → 本地字段即 UTC
	r = Parse.decodeIncomingPdu(deliverScts('00'));
	check('SCTS 偏移0 本地即 UTC 12:00',
		r && r.date && r.date.getTime() === Date.UTC(2025, 7, 25, 12, 0, 0),
		r && r.date && r.date.toISOString());
	// −08:00（后端符号位约定 bit7）→ tz 字节 0xA3，UTC = 12:00 + 8h = 20:00
	r = Parse.decodeIncomingPdu(deliverScts('A3'));
	check('SCTS -08:00(bit7符号) 还原 UTC 20:00',
		r && r.date && r.date.getTime() === Date.UTC(2025, 7, 25, 20, 0, 0),
		r && r.date && r.date.toISOString());

	const failed = results.filter(function (x) { return !x.ok; });
	console.log('\n' + (results.length - failed.length) + '/' + results.length + ' passed');
	if (failed.length) { process.exitCode = 1; }
}

main();