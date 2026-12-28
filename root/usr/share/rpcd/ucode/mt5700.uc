// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';
/*
 * rpcd ucode 插件：mt5700。
 * OpenWrt ucode 语法：无 ===/模板字符串。
 * RPC 传输：进程内 ubus 直调后端对象 `mt5700d`（不 fork nc/sh、不写临时文件）。
 * UCI 读取：ucode-mod-uci 的 cursor；sysfs 读取：ucode fs 模块。
 * 参数在 req.args 上（不是 req 顶层）。
 */

const fs = require('fs');
const uci = require('uci');
const ubus = require('ubus');

/* 调用方没传 _rid 时的兜底自增号（同一秒内多次调用也能区分） */
let rpcFallbackSeq = 0;

function readRpcConfig() {
	const cursor = uci.cursor();
	/* RPC 已改走进程内 ubus（对象 mt5700d），不再读取/探测 TCP 端口；
	 * 后端 ubus 对象认证使用独立的 ubus_auth_key，与外部 WebSocket 的
	 * websocket_auth_key 解耦（互不读取、互不复用）。 */
	const authKey = cursor.get('mt5700d', 'config', 'ubus_auth_key') || '';
	return { authKey: authKey };
}

function getStr(obj, key) {
	if (obj == null) {
		return null;
	}
	let v = obj[key];
	if (v == null) {
		return null;
	}
	return v;
}

/*
 * 取布尔参数。
 *
 * 必须**同时**认 JSON 真布尔与字符串两种写法：`rpc.js` 的 `sms()` 走的是
 * `params.enable === true || …`，序列化出去就是 JSON 的 `true`；而 ubus 命令行、
 * 旧版前端、以及手写的调用方习惯传 `'1'` / `'true'`。
 *
 * 实测故障：这里原来写成
 *     params.enable = (getStr(a, 'enable') == '1' || getStr(a, 'enable') == 'true');
 * 只认字符串。前端传过来的 `true` 是布尔，跟 `'1'`/`'true'` 都不等，
 * 于是「打开短信功能」「打开 IMS」两种操作**全部被当成 false 下发** ——
 * 界面上看着点了开，模组那边执行的是关。配合 `args` 里 `enable` 的声明
 * （原本是 `''`，见 `sms` 方法的注释）又会让请求直接返回 `[2]`，
 * 排查时两条线索互相掩盖，非常难定位。
 */
function getBool(obj, key) {
	let v = getStr(obj, key);
	if (v == null || v == '' || v == '0' || v == 'false' || v == 'no' || v == 'off') {
		return false;
	}
	return true;
}

/*
 * 白名单校验客户端传入的 _rid。
 *
 * _rid 只用于日志关联与熔断标记，不再拼进临时文件或 shell 命令；
 * 但仍按原规则校验，避免旧前端或手工调用传入任意长串污染日志。
 * 只接受 [A-Za-z0-9_-]{1,64}；其余一律视为未提供，退回服务端生成的
 * 唯一号（时间戳 + 自增），功能不受影响。
 */
function safeRid(v) {
	if (v == null) {
		return null;
	}
	if (length(v) == 0 || length(v) > 64) {
		return null;
	}
	if (match(v, /^[A-Za-z0-9_-]+$/) == null) {
		return null;
	}
	return v;
}

/* 迷你 JSON 解析：ucode 无 s[i]、嵌套函数不提升，用 substr + 前置声明 */
function jsonParse(s) {
	let i = 0;
	let n = length(s);
	let parseVal;

	function ch() {
		if (i >= n) {
			return '';
		}
		return substr(s, i, 1);
	}

	function ws() {
		while (i < n) {
			let c = ch();
			if (c == ' ' || c == '\n' || c == '\r' || c == '\t') {
				i++;
			} else {
				break;
			}
		}
	}

	function parseStr() {
		i++;
		let out = '';
		while (i < n) {
			let c = ch();
			if (c == '\\') {
				i++;
				let e = ch();
				if (e == 'n') { out += '\n'; }
				else if (e == 't') { out += '\t'; }
				else if (e == 'r') { out += '\r'; }
				else if (e == 'b') { out += chr(8); }
				else if (e == 'f') { out += chr(12); }
				else if (e == '"') { out += '"'; }
				else if (e == '\\') { out += '\\'; }
				else if (e == '/') { out += '/'; }
				/*
				 * \uXXXX —— 必须真正还原成字符，不能一个字母一个字母往外吐。
				 *
				 * 为什么这条不是「锦上添花」：AT 终端的应答里会出现 ESC(0x1B)、
				 * Ctrl+Z(0x1A) 这类控制字符，serde_json 序列化时一定会写成
				 * \u001b / \u001a。旧实现的 else 分支把它们拆成 'u','0','0','1','b'
				 * 五个字符，于是 ucode 交给 rpcd、rpcd 再交给前端的那份
				 * data 里，本来一个字节的控制字符变成了五个可见字符：
				 *   - 页面显示的应答与实际下发/回传的内容不一致；
				 *   - 任何拿应答再做判断的逻辑（例如把 \u001a 当作提交结束符）
				 *     一律失配。
				 * 必须用 uchr() 而不是 chr()：chr 是字节级的，值 >255 直接截断成
				 * 0xFF（实机验证 chr(hex("4e2d")) 得到单字节 0xFF），一旦序列化方
				 * 改成对非 ASCII 也走 \u 转义就会静默产出乱码；uchr 编 UTF-8。
				 * serde_json 默认只对 <0x20 的控制字符写 \u00XX，但这里不依赖
				 * 序列化方的这个行为。只处理 BMP 内的四位数（JSON 里 \uXXXX 就是
				 * 四位十六进制）；代理对（\uD8xx）在本插件的应答里不会出现。
				 */
				else if (e == 'u') {
					let hexs = substr(s, i + 1, 4);
					if (length(hexs) == 4 && match(hexs, /^[0-9A-Fa-f]{4}$/) != null) {
						out += uchr(hex(hexs));
						i += 4;
					} else {
						out += e;
					}
				}
				else { out += e; }
				i++;
			} else if (c == '"') {
				i++;
				return out;
			} else {
				out += c;
				i++;
			}
		}
		return out;
	}

	function parseNum() {
		let start = i;
		if (ch() == '-') { i++; }
		while (i < n) {
			let c = ch();
			if ((c >= '0' && c <= '9') || c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-') {
				i++;
			} else {
				break;
			}
		}
		let raw = substr(s, start, i - start);
		/* 后端会给出浮点（RSRP/SINR/温度等，见 urc.rs 的 parse_db）。
		 * int() 会把 12.3 截成 12，页面看到的信号值与后端不一致。
		 * 含小数点/指数的走算术转换（ucode 的 * 会 ucv_to_number，保留 double）；
		 * 纯整数仍走 int()，避免 double 在 >2^53 的字节计数器上丢精度。 */
		if (match(raw, /[.eE]/)) {
			return raw * 1;
		}
		return int(raw);
	}

	function parseArr() {
		i++;
		let arr = [];
		ws();
		if (ch() == ']') { i++; return arr; }
		while (i < n) {
			// 本固件 ucode 的数组没有 push 方法（调用会抛
			// "left-hand side is not a function"），只能按下标追加。
			arr[length(arr)] = parseVal();
			ws();
			if (ch() == ',') { i++; ws(); continue; }
			if (ch() == ']') { i++; break; }
			break;
		}
		return arr;
	}

	function parseObj() {
		i++;
		let obj = {};
		ws();
		if (ch() == '}') { i++; return obj; }
		while (i < n) {
			ws();
			if (ch() != '"') { break; }
			let k = parseStr();
			ws();
			if (ch() == ':') { i++; }
			let v = parseVal();
			obj[k] = v;
			ws();
			if (ch() == ',') { i++; continue; }
			if (ch() == '}') { i++; break; }
			break;
		}
		return obj;
	}

	parseVal = function () {
		ws();
		let c = ch();
		if (c == '{') { return parseObj(); }
		if (c == '[') { return parseArr(); }
		if (c == '"') { return parseStr(); }
		if (c == 't') { i += 4; return true; }
		if (c == 'f') { i += 5; return false; }
		if (c == 'n') { i += 4; return null; }
		return parseNum();
	};

	return parseVal();
}


/*
 * RPC 传输已改为 rpcd 进程内的 ubus 调用（ucode `ubus` 模块），
 * 不再 fork nc/sh、不再写临时文件；耗时预算由后端各方法自身的
 * 排队 + 执行 + 余量控制（见 src/rust/src/ubus_rpc.rs）。
 */

/*
 * 短信提交的历史超时档位，仅用于说明后端预算；
 * ubus 调用本身不接受超时参数。
 */
const SMS_RPC_TIMEOUT_SEC = 52;

/*
 * 手动锁频原子事务说明预算：28s（仅作后端预算说明，ubus 调用由连接超时控制）。
 *
 * ucode `ubus.connect()` 默认连接超时为 30s（conn.call 第 4 参数是返回模式，
 * 不是超时；这里复用默认 ubus.connect() 连接），uhttpd 默认 script_timeout 为 60s。
 * 后端 rf.rs 把锁频事务压进「正常 13s + 恢复保留 13s = 26s」目标预算，ubus_rpc
 * 外层给 28s；因此绝不能把 lock_freq 放到 70s 档位（会被 30s ubus 超时提前掐断，
 * 并误报「后端无应答」触发 15s 熔断）。若极端异常导致外层超时，后端独立任务
 * 仍会继续跑完射频回滚，前端只需稍后回读 AT+CFUN? 确认。
 */
const LOCK_FREQ_RPC_TIMEOUT_SEC = 28;

/*
 * 语义化短信接口（method=sms）的历史超时档位，按动作分档。
 *
 * ubus 传输本身不再接受超时；这些值只作为后端预算的说明保留。
 *   send / purge / power
 *                  72s —— 后端 SMS_QUEUE_WAIT(10) + SMS_SEND_TOTAL_BUDGET(60) = 70s，
 *                        这里给 72s 留 2s 余量（旧值 70s 与后端相等，会在同一瞬间
 *                        掐断，后端的权威结论可能来不及送达）。
 *                        长短信要连续提交多片，总预算是**整个事务**的而不是每片的，
 *                        所以这里给的是总预算的量级；短信提交慢一点没关系，
 *                        被掐断才会出现「其实发出去了却报失败」。
 *   list / capacity / set_storage / get_smsc / set_smsc
 *                  40s —— 排队(10) + SMS_LIST_TIMEOUT(25) + 余量。
 *                        AT+CMGL=4 要吐出全部 PDU，几十条时远不止普通查询的 2s。
 *   delete         40s —— 排队(10) + 每个槽位一句 AT+CMGD(2) + 收尾回读(2)。
 *                        模组不收槽位列表，删除是一条一句（实机同理），耗时与
 *                        槽位数成正比；界面按 8 个槽位一批下发（sms_center.js 的
 *                        SMS_DELETE_CHUNK），最坏 10+16+2=28s，留 12s 余量。
 *                        旧 nc 通道默认 12s，删两条分段短信就会超时并打开
 *                        共享熔断；改 ubus 后由后端按此预算收尾。
 *   session_*      15s —— 纯内存操作，走默认预算。
 */
const SMS_ACTION_TIMEOUT = {
	'send': 72,
	'purge': 72,
	'delete': 40,
	'list': 40,
	'capacity': 40,
	'set_storage': 40,
	'get_smsc': 40,
	'set_smsc': 40,
	'power': 72,
	'set_ims': 40,
	'get_ims': 40,
	/* 归档三个动作只做本地文件读写，不下发任何 AT，预算给短一点 */
	'store_stats': 20,
	'store_read': 20,
	'store_drop': 20
};

/*
 * 「后端不可用」共享熔断标记。
 *
 * 为什么必须做（实测暴露的严重问题）：
 *   单个请求的耗时由后端预算封顶，但封不住**并发风暴**。实测把后端
 *   SIGSTOP 冻结后打开 LuCI 5G 页面：
 *   10 个页面 × 每页十几个 RPC（loadAll / refreshAll 各自成批），
 *   每个请求都各等满 15s，rpcd 的 ucode worker 被迅速占满，
 *   最终 uhttpd（-t 60）先超时，浏览器报 "XHR request timed out"、
 *   后续页面直接 ERR_CONNECTION_RESET —— 依然表现为「整个 LuCI 不可用」。
 *
 *   因此需要跨请求共享的熔断状态：一旦某次请求确认「后端无应答」，
 *   后续请求在 15s 内直接快速失败返回，不再各自消耗 15s，
 *   把 worker 从占用中释放出来，页面才能正常渲染降级提示。
 *
 * 实现：写一个带时间戳的小文件。ucode 的 fs 没有共享内存，
 * 但 /tmp 下的普通文件对所有 rpcd worker 可见，且读写都是毫秒级。
 * 不用 uci/ubus 是为了避免再引入一次 IPC 往返（那时候更要快）。
 */
const BACKEND_DOWN_FLAG = '/tmp/mt5700-backend-down';
const BACKEND_DOWN_TTL = 15;

/* 记录「后端无应答」，供后续请求快速失败 */
function noteBackendDown() {
	try {
		let f = fs.open(BACKEND_DOWN_FLAG, 'w');
		if (f) {
			f.write(sprintf('%d', time()));
			f.close();
		}
	} catch (e) {
		/* 写不了标记不影响主流程，只是退化为每个请求各自超时 */
	}
}

/* 清除标记（后端恢复应答时调用） */
function clearBackendDown() {
	try {
		fs.unlink(BACKEND_DOWN_FLAG);
	} catch (e) {
		/* 不存在即已清除 */
	}
}

/*
 * 检查是否处于「后端已知不可用」窗口内。
 * 返回剩余秒数（0 表示不在熔断窗口）。
 */
function backendDownRemain() {
	let f;
	try {
		f = fs.open(BACKEND_DOWN_FLAG, 'r');
	} catch (e) {
		return 0;
	}
	if (!f) {
		return 0;
	}
	let s = f.read(32);
	f.close();
	let at = int(s);
	if (at == null || at <= 0) {
		clearBackendDown();
		return 0;
	}
	let elapsed = time() - at;
	if (elapsed < 0 || elapsed >= BACKEND_DOWN_TTL) {
		clearBackendDown();
		return 0;
	}
	return BACKEND_DOWN_TTL - elapsed;
}

/*
 * 在候选路径里找第一个真实可执行的文件。
 * 沿用原有 fs.open(path,'r') 探测法：本固件的 fs 可用键不含 stat 的
 * 便捷封装语义，直接 fopen 是既有且验证可用的做法。
 */
/*
 * 在 /sys/class/net 里找第一个挂在 USB 总线上的网卡。
 * 直接枚举目录并 readlink，不再起 sh 子进程。
 *
 * 不能拿 `/sys/class/net/<name>/device` 的 readlink 结果找 "usb"：sysfs 里
 * 该链接指向的是相对路径（实机 eth2 -> ../../../2-1:2.0），不含 "usb" 字样，
 * 只有旧实现 `readlink -f` 展开成绝对路径后才出现 /usb2/。改为读
 * `device/subsystem`：USB 网卡指向 `.../bus/usb`，平台网卡指向
 * `.../bus/platform`，与链接相对/绝对形式无关。
 */
function detectUsbNetdev() {
	let list;
	try {
		list = fs.lsdir('/sys/class/net');
	} catch (e) {
		return null;
	}
	if (list == null) {
		return null;
	}
	for (let i = 0; i < length(list); i++) {
		let name = list[i];
		if (name == null || name == '' || name == 'lo' || substr(name, 0, 3) == 'br-') {
			continue;
		}
		let bus;
		try {
			bus = fs.readlink('/sys/class/net/' + name + '/device/subsystem');
		} catch (e) {
			continue;
		}
		if (bus != null && index(bus, 'usb') >= 0) {
			return name;
		}
	}
	return null;
}

/* 读取单个字节计数器；失败返回 null（不做静默补 0，避免算出假速率） */
function readCounter(path) {
	let f;
	try {
		f = fs.open(path, 'r');
	} catch (e) {
		return null;
	}
	if (!f) {
		return null;
	}
	/* 计数最大 20 位（u64 上限约 1.8e19），多读几个字符不影响 int() 解析，
	 * 但能防止读到一个非计数器文件（例如误配成 fifo/块设备）时无限读取。 */
	let s = f.read(24);
	f.close();
	if (s == null) {
		return null;
	}
	let v = int(s);
	if (v == null) {
		return null;
	}
	return v;
}

/* 网卡计数器是否可读；不可用的物理绑定不能直接用于流量采样。
 * 注意顺序：ucode 不做函数声明提升（先声明后使用，与 JS 不同），
 * readCounter 必须写在本题之上，否则 netrate 运行时报
 * “access to undeclared variable readCounter”，整条 RPC 直接失败。 */
function netdevUsable(dev) {
	if (dev == null || dev == '') {
		return false;
	}
	return readCounter('/sys/class/net/' + dev + '/statistics/rx_bytes') != null;
}

/* 把 UCI 选项的标量/列表统一成 token 数组。 */
function optionTokens(v) {
	if (v == null) {
		return [];
	}
	if (type(v) == 'array') {
		return v;
	}
	return split(trim(v), ' ');
}

/* 取某个 UCI section 在 get_all() 结果里的逻辑名。
 * ucode-mod-uci 的 section 对象带 `.name`；匿名 section 退化为表键。 */
function sectionName(key, sec) {
	let n = sec['.name'];
	if (n != null && n != '') {
		return n;
	}
	return key;
}

/* 取指定区域（wan / lan）绑定的逻辑接口名，空格分隔。
 * 直接遍历 firewall 的 zone section，不再解析 `uci show` 文本。 */
function zoneIfaces(zone) {
	let all;
	try {
		all = uci.cursor().get_all('firewall');
	} catch (e) {
		return '';
	}
	let out = '';
	if (all == null) {
		return out;
	}
	for (let key in all) {
		let sec = all[key];
		if (sec == null || type(sec) != 'object') continue;
		if (sec['.type'] != 'zone' || sec['name'] != zone) continue;
		let vals = optionTokens(sec['network']);
		for (let j = 0; j < length(vals); j++) {
			if (vals[j] != '' && index(' ' + out, ' ' + vals[j] + ' ') < 0) {
				out = out + vals[j] + ' ';
			}
		}
	}
	return out;
}

/* 建立 network section -> device/ifname 首值的映射。 */
function networkDevices() {
	let all;
	try {
		all = uci.cursor().get_all('network');
	} catch (e) {
		return {};
	}
	let out = {};
	if (all == null) {
		return out;
	}
	for (let key in all) {
		let sec = all[key];
		if (sec == null || type(sec) != 'object') continue;
		let name = sectionName(key, sec);
		let vals = optionTokens(sec['device']);
		if (length(vals) == 0 || vals[0] == '') {
			vals = optionTokens(sec['ifname']);
		}
		if (length(vals) == 0 || vals[0] == '') continue;
		out[name] = vals[0];
	}
	return out;
}

/* 逻辑接口 -> 物理网卡；@别名最多跟 4 层，防配置成环。 */
function resolveNetdev(iface, devs) {
	let cur = iface;
	for (let i = 0; i < 4; i++) {
		let v = devs[cur];
		if (v == null || v == '') return null;
		if (substr(v, 0, 1) == '@') {
			cur = substr(v, 1);
			continue;
		}
		return v;
	}
	return null;
}

/* LAN 侧网卡判定：硬排除 br-lan 及 VLAN 子接口、lo，以及 LAN 区域绑定的网卡。 */
function isLanSide(dev, lanTokens) {
	if (dev == null || dev == '' || dev == 'lo' || dev == 'br-lan') return true;
	if (substr(dev, 0, 7) == 'br-lan.') return true;
	if (index(' ' + lanTokens + ' ', ' ' + dev + ' ') >= 0) return true;
	return false;
}

/* 网卡是否被「非 LAN 区域」的 network 接口绑定：
 * 候选全无时给 USB 网卡做 WAN 侧归属校验。 */
function boundOutsideLan(dev, devs, lanIfaces) {
	let ks = keys(devs);
	let lanList = split(trim(lanIfaces), ' ');
	for (let i = 0; i < length(ks); i++) {
		let skip = false;
		for (let j = 0; j < length(lanList); j++) {
			if (lanList[j] == ks[i]) {
				skip = true;
				break;
			}
		}
		if (skip) continue;
		if (devs[ks[i]] == dev) return true;
	}
	return false;
}

/* 统计来源：netdev（默认，sysfs）/ modem（模组 AT^DSFLOWQRY）。
 * 非法值一律回落 netdev，避免误配导致口径漂移。 */
function usageSource() {
	let v;
	try {
		v = uci.cursor().get('mt5700d', 'config', 'usage_source');
	} catch (e) {
		return 'netdev';
	}
	if (v != null && trim(v) == 'modem') return 'modem';
	return 'netdev';
}

/*
 * 选出流量统计用的唯一物理网卡（与 src/rust/src/usage.rs 同语义）。
 * 全程不写死任何网卡名，自动识别「模组创建的 WAN 口 / 物理网口」：
 *   1) WAN 区域成员（交集）USB 模组网口 -> 采用；
 *   2) 模组网口未命中时，取 WAN 区域里第一个非 LAN 侧的可用物理网口；
 *   3) 候选全无时，仍只接受「非 LAN 归属的 USB 网卡」；
 *   4) 全部失败返回 null —— 停止统计，绝不回退 LAN / br-lan。
 * 取数直接遍历 ucode-mod-uci 的 cursor（firewall/network 各一次），
 * 不起 `uci` 子进程。
 */
function detectWanDevice() {
	let wanIfaces = zoneIfaces('wan');
	let lanIfaces = zoneIfaces('lan');
	if (trim(wanIfaces) == '') {
		wanIfaces = 'MT5700M MT5700Mv6 wan wan6 ';
	}
	let devs = networkDevices();

	let lanTokens = '';
	let lanList = split(trim(lanIfaces), ' ');
	for (let i = 0; i < length(lanList); i++) {
		let d = resolveNetdev(lanList[i], devs);
		if (d != null) lanTokens = lanTokens + d + ' ';
	}

	let candidates = '';
	let wanList = split(trim(wanIfaces), ' ');
	for (let i = 0; i < length(wanList); i++) {
		let d = resolveNetdev(wanList[i], devs);
		if (d == null || isLanSide(d, lanTokens)) continue;
		if (!netdevUsable(d)) continue;
		if (index(' ' + candidates, ' ' + d + ' ') >= 0) continue;
		candidates = candidates + d + ' ';
	}

	let usb = null;
	try {
		usb = detectUsbNetdev();
	} catch (e) {
		usb = null;
	}

	/* 1) 模组创建的 WAN 口 */
	if (usb != null && index(' ' + candidates, ' ' + usb + ' ') >= 0) return usb;
	/* 2) 默认 WAN 口所在的物理网卡：设备上没有模组专用 WAN 口可用时，
	 * 按 network.wan 反查出的物理网卡统计，仍绝不回退 LAN。
	 * 仅当 wan 逻辑接口确实属于 WAN 区域时才采用。 */
	if (index(' ' + trim(wanIfaces) + ' ', ' wan ') >= 0) {
		let defaultWan = resolveNetdev('wan', devs);
		if (defaultWan != null && !isLanSide(defaultWan, lanTokens)
			&& netdevUsable(defaultWan)) return defaultWan;
	}
	/* 3) WAN 区域内的其它物理网口。
	 * 实机 ucode 的 split('', ' ') 返回 [''] 而不是 []，必须跳过空项，
	 * 否则候选全无时会返回空串、直接吞掉下面第 3 级 USB 回落。 */
	let list = split(trim(candidates), ' ');
	for (let i = 0; i < length(list); i++) {
		if (list[i] != '') return list[i];
	}
	/* 4) 候选全无：只认非 LAN 归属的 USB 网卡 */
	if (usb != null && !isLanSide(usb, lanTokens) && netdevUsable(usb)
		&& boundOutsideLan(usb, devs, lanIfaces)) return usb;
	return null;
}

/*
 * 取模组与路由器之间的 USB 链路速率（自动识别，不硬编码设备路径/产品名）。
 *
 * 原理：扫描 /sys/bus/usb/devices 下每个 USB 设备，跳过 xHCI 根集线器
 * （idVendor = 1d6b），剩下的真实 USB 设备即模组（本机实测为 2-1，
 * TDTECH MT5700M-CN，speed=5000 = USB 3.0 5 Gbps）。
 * 全程只读 sysfs，不发 AT、不起子进程。
 */

/* 读 sysfs 小文件；不存在/不可读时返回空串。 */
function readSysText(path) {
	try {
		let s = fs.readfile(path);
		if (s == null) return '';
		return trim(s);
	} catch (e) {
		return '';
	}
}

/*
 * 取模组与路由器之间的 USB 链路速率。
 * 直接枚举 /sys/bus/usb/devices 并读 product/idVendor/speed/version，
 * 跳过 xHCI 根集线器（idVendor = 1d6b），不再起 sh 子进程。
 */
function usbCall(req) {
	let list;
	try {
		list = fs.lsdir('/sys/bus/usb/devices');
	} catch (e) {
		return { success: false, error: '无法读取 USB 信息: ' + e.message };
	}
	if (list == null) {
		return { success: false, error: '无法读取 USB 信息' };
	}
	for (let name in list) {
		if (name == null || name == '') continue;
		let base = '/sys/bus/usb/devices/' + name;
		let product = readSysText(base + '/product');
		if (product == '') continue;
		if (readSysText(base + '/idVendor') == '1d6b') continue;
		let speed = readSysText(base + '/speed');
		if (speed == '') continue;
		return {
			success: true,
			speed_mbps: int(speed) || 0,
			product: product,
			version: readSysText(base + '/version')
		};
	}
	return { success: false, error: '未检测到 USB 模组设备' };
}

/*
 * 后端的 { id, error:{ message, ... } } 应答 → ucode 插件交给前端的扁平错误对象。
 *
 * 为什么要单独成函数：错误对象里的 cause 等字段是「分层预算」这套设计的判据
 * （前端据它区分超时 / 端口未监听 / 熔断，见 rpc.js 的 noteCommandFailure），
 * 而旧实现只把 message 搬出来，其余字段全丢，前端只能一律按「模组 ERROR」处理。
 * 这里把它们平移到顶层，与业务结果形态（resp.cause / resp.error）保持同一套读法。
 *
 * 只搬标量：嵌套对象/数组不进错误对象，避免前端拿到形状不确定的字段。
 *
 * 注意顺序：ucode 不做函数声明提升，本函数必须写在 rpcCall 之上 ——
 * 它只会在后端出错时被调用，一旦顺序反了，故障态下这条 catch 分支自己先抛
 * ReferenceError，前端看到的就不是结构化错误而是 “Unknown error”。
 */
function backendErrorShape(err, msg) {
	let out = { success: false, cause: 'backend-error' };
	let ks = keys(err);
	for (let i = 0; i < length(ks); i++) {
		let k = ks[i];
		if (k == 'message') {
			continue;
		}
		let v = err[k];
		if (v == null || type(v) == 'object' || type(v) == 'array') {
			continue;
		}
		out[k] = v;
	}
	out.error = msg;
	return out;
}

/*
 * timeoutSec 仅为兼容既有调用点保留；ubus 传输不接受超时参数，
 * 单请求耗时由后端方法的排队 + 执行预算控制。
 */

/*
 * 一次批量里最多允许几条命令。
 *
 * 上限不是为了省内存，而是限制「一条卡住、整批晚到」的最坏影响面：
 * 后端 batch 仍是单通道串行处理，某条超时会把整批的应答一起往后推。
 * 32 条足够覆盖 status 页一轮的全部查询，又不会把单次等待放大到分钟级。
 */
const BATCH_MAX_CMDS = 32;

/*
 * RPC 门禁：配置读取、熔断窗口、请求 id。
 *
 * 抽成独立函数的原因：批量接口（batch）必须与单条接口（at）走**完全相同**的门禁。
 * 否则后端挂掉时批量路径会绕开熔断，一次批量把 rpcd worker 占住十几秒，
 * 又回到「整个 LuCI 转圈」的老问题。
 *
 * 返回 { authKey, rid, err }；err 非 null 即为应直接返回给前端的错误对象。
 *
 * 不再做 TCP 端口预检：RPC 只走 ubus 对象 mt5700d，端口监听与
 * ubus 对象注册是两套独立生命周期（此前端口换绑/未监听会误判后端不在，
 * 而真正要探测的对象早已可用）。ubus 调用返回 null/抛异常即由 noReplyReply
 * 打开熔断窗口。
 */
function rpcGate(params) {
	const rpcCfg = readRpcConfig();
	const authKey = rpcCfg.authKey;

	/*
	 * 熔断窗口内直接快速失败，不再消耗 15s。
	 *
	 * 这是「单个请求超时」之外的第二道保护，用于对抗并发风暴：
	 * 第一个请求确认后端无应答后会写下标记，之后 15s 内的所有请求
	 * （可能是同一页面的几十个并发 RPC）都是在毫秒级返回，
	 * rpcd worker 不会被长时间占满，页面能正常渲染降级提示。
	 */
	let downRemain = backendDownRemain();
	if (downRemain > 0) {
		return { err: {
			success: false,
			error: 'Rust 后端无应答，已暂停请求（约 ' + downRemain + 's 后自动恢复）',
			cause: 'circuit-open'
		} };
	}

	/* _rid 只做日志关联；没传时用「时间戳 + 自增」生成。 */
	let rid = safeRid(getStr(params, '_rid'));
	if (rid == null) {
		rid = sprintf('%d-%d', time(), rpcFallbackSeq++);
	}
	return { authKey: authKey, rid: rid, err: null };
}

/*
 * 无应答的文案。
 *
 * ubus 调用返回 null 或抛异常时，说明后端对象不可达（服务未运行、
 * 尚未注册对象或进程刚崩溃）。写熔断标记，让同一页面的并发请求
 * 在 15s 内直接快速失败。
 */
function noReplyReply() {
	noteBackendDown();
	return {
		success: false,
		error: 'Rust 后端无应答（服务未运行或 ubus 对象 mt5700d 未注册）',
		cause: 'no-reply'
	};
}

/*
 * 通过 rpcd 进程内的 ubus 连接调用后端对象。
 *
 * 传输层由 ucode `ubus` 模块直接完成，不再 fork nc/sh、不再写 /tmp
 * 请求文件，也不再需要 8KB 行上限预检（ubus blob 上限 256KB 由后端
 * 自行校验）。auth_key 使用独立的 ubus_auth_key，后端校验逻辑不变。
 *
 * 返回后端业务结果对象；连接失败/对象未注册时返回 null，由调用方
 * 统一转成 no-reply 错误并打开熔断。
 */
let ubusConn = null;

function ubusConnect() {
	if (ubusConn != null) {
		return ubusConn;
	}
	try {
		ubusConn = ubus.connect();
	} catch (e) {
		ubusConn = null;
	}
	return ubusConn;
}

function ubusInvoke(method, params, authKey) {
	let conn = ubusConnect();
	if (conn == null) {
		return null;
	}
	let args = {};
	if (params != null) {
		let ks = keys(params);
		for (let i = 0; i < length(ks); i++) {
			args[ks[i]] = params[ks[i]];
		}
	}
	if (authKey != '') {
		args['auth_key'] = authKey;
	}
	try {
		let reply = conn.call('mt5700d', method, args);
		if (reply == null) {
			ubusConn = null;
			return null;
		}
		clearBackendDown();
		return reply;
	} catch (e) {
		/* 连接失效（ubusd 重启/对象重建）后下次调用重新 connect */
		ubusConn = null;
		return null;
	}
}

function rpcCall(method, params, timeoutSec) {
	const gate = rpcGate(params);
	if (gate.err != null) {
		return gate.err;
	}

	/* timeoutSec 参数保留以兼容既有调用点；ubus 传输不接受超时，
	 * 实际预算由后端方法自己的排队 + 执行上限决定。 */
	let args = (params == null) ? {} : params;
	if (getStr(args, '_rid') == null) {
		args['_rid'] = gate.rid;
	}
	let reply = ubusInvoke(method, args, gate.authKey);
	if (reply == null) {
		return noReplyReply();
	}
	return reply;
}

/* 取网络接口累计字节数（只读，不累加任何东西）。
 *
 * 实时速率由前端按「两次采样差 / 时间差」计算；累计使用量由 Rust 后端
 * 常驻采样统计（src/rust/src/usage.rs），与本方法无关。
 *
 * 统计口径与后端一致，由 `usage_source` 手动切换：
 *   netdev（默认） -> 自动识别 WAN 区域模组物理网口，直读 sysfs，零 AT 负担；
 *   modem          -> 转发到 Rust 后端，取 AT^DSFLOWQRY 的 DS 累计值。
 * 两种情况都排除 br-lan / lo / LAN 区域网卡，取不到即 success:false，绝不回退 LAN。
 *
 * 本函数必须放在 rpcCall() 之后：ucode 不做函数声明提升，放在前面会在
 * 运行时报 "access to undeclared variable rpcCall"（见 AGENTS 声明顺序守卫）。
 */
function netrateCall(req) {
	let a = req.args;
	let dev = getStr(a, 'device');
	/* device 会拼进 sysfs 只读路径：只接受接口名字符（明确排除 '/'，
	 * 阻断 ../ 穿越）；非法值忽略并回落自动探测，不报错。 */
	if (dev != null && dev != '' && match(dev, /^[A-Za-z0-9._@:-]+$/) == null) {
		dev = null;
	}

	/* 模组来源：交给后端取 DS 累计值，保证速率与「本次使用量」同口径。
	 * 后端走已有的 2s 状态缓存，不会额外挤占 AT 通道。 */
	if (usageSource() == 'modem') {
		return rpcCall('netrate', {
			device: dev == null ? '' : dev,
			_rid: getStr(a, '_rid')
		});
	}

	let wan = detectWanDevice();
	/* 显式入参必须与自动识别结果一致：br-lan / lo / LAN 侧网卡一律拒绝，
	 * 防止旧前端或手工 RPC 把局域网桥接流量算成蜂窝流量。 */
	if (dev != null && dev != '' && dev != wan) {
		dev = null;
	}
	if (dev == null || dev == '') {
		dev = wan;
	}
	if (dev == null || dev == '') {
		return { success: false, device: '', error: '未识别到 WAN 区域网卡，已停止统计（不回退 LAN/br-lan）' };
	}

	const base = '/sys/class/net/' + dev;
	const rx = readCounter(base + '/statistics/rx_bytes');
	const tx = readCounter(base + '/statistics/tx_bytes');
	if (rx == null && tx == null) {
		return { success: false, device: dev, error: '读不到 WAN 接口计数器，设备可能不存在或未 up' };
	}
	return {
		success: true,
		device: dev,
		rx_bytes: rx == null ? 0 : rx,
		tx_bytes: tx == null ? 0 : tx
	};
}

return {
	mt5700: {
		at: {
			args: { cmd: '', _rid: '' },
			call: function (req) {
				let a = req.args;
				let cmd = getStr(a, 'cmd');
				if (cmd == null || cmd == '') {
					return { success: false, error: '缺少参数 cmd' };
				}
				/* 短信提交：命令里同时带长度与 PDU。分隔符有两种写法 ——
				 * 字面的 `\r`（两个字符，业务路径与厂商 WebUI 的形态）与真实 CR
				 * （裸 AT 终端页手敲）。只报长度的那半步两种都没有，仍走默认超时。 */
				const smsSubmit = match(cmd, /^AT\+CMGS=[0-9]+/) != null &&
					(index(cmd, '\\r') >= 0 || index(cmd, '\r') >= 0);
				return rpcCall('at', { cmd: cmd, _rid: getStr(a, '_rid') },
					smsSubmit ? SMS_RPC_TIMEOUT_SEC : null);
			}
		},

		/*
		 * 批量只读查询：一次 RPC 送达 N 条 AT 命令，按序执行、按序返回。
		 *
		 * 专治 status 页一轮几十条 AT 命令的往返开销：旧实现每条一次临时文件 +
		 * fork nc，现在整批一次 ubus 调用，由后端在同一 AT 通道内串行执行。
		 *
		 * 语义与逐条调用完全一致：AT 通道仍是单通道串行，互斥语义不变；
		 * 每条命令的 success/data/error/cause 原样透出并按 cmd 标注，
		 * 任何一条失败都不影响其余命令。
		 *
		 * 后端按整批预算返回；缺项由本层补 timeout 文案，与逐条超时结果一致。
		 *
		 * cmd 走字符串校验、不做拼接，杜绝 AT 注入；含 IMEI 写得动的命令
		 * 依旧由后端 run_command 内部的既有校验拦截，这里不额外放行。
		 */
		batch: {
			args: { cmds: [], _rid: '' },
			call: function (req) {
				let a = req.args;
				let list = (a == null) ? null : a['cmds'];
				if (type(list) != 'array' || length(list) == 0) {
					return { success: false, error: '缺少参数 cmds（需为命令数组）' };
				}
				if (length(list) > BATCH_MAX_CMDS) {
					return { success: false, error: '一次最多 ' + BATCH_MAX_CMDS + ' 条命令' };
				}
				let cmds = [];
				for (let i = 0; i < length(list); i++) {
					let c = list[i];
					if (type(c) != 'string' || c == '') {
						return { success: false, error: 'cmds 第 ' + (i + 1) + ' 项不是合法命令' };
					}
					cmds[length(cmds)] = c;
				}

				const gate = rpcGate(a);
				if (gate.err != null) {
					return gate.err;
				}

				let reply = ubusInvoke('batch', { cmds: cmds, _rid: gate.rid }, gate.authKey);
				if (reply == null) {
					return noReplyReply();
				}
				if (reply.success != true) {
					return reply;
				}

				let got = reply.items;
				let items = [];
				for (let i = 0; i < length(cmds); i++) {
					let one = (got != null && i < length(got)) ? got[i] : null;
					if (one == null) {
						one = { success: false, cause: 'timeout',
							error: 'Rust 后端未返回第 ' + (i + 1) + ' 条命令的结果' };
					}
					one.cmd = cmds[i];
					items[length(items)] = one;
				}
				return { success: true, items: items };
			}
		},
		/*
		 * 手动锁频原子事务（Issue #68）。
		 *
		 * 前端不再逐条发 AT+CFUN=0 / AT^xxFREQLOCK / AT+CFUN=1：
		 * 一次 RPC 交结构化参数，由后端在独占事务里跑完整序列，
		 * 10s CFUN 预算 + 回读确认 + 失败强制回滚，且对 type=3 强制 forbidFlag=1。
		 * 事务预算刻意压在 ucode 默认 ubus 连接超时（30s）之内（内部目标 26s /
		 * 外层 28s），避免被 ubus 连接超时先掐断并误开 15s 熔断。
		 * 参数由后端 rf::build_command 做纯数字白名单校验（is_digits，含 \r/引号一律拒绝），
		 * 参数只是数据而非命令片段，杜绝 AT 注入。
		 */
		lock_freq: {
			args: { kind: '', type: 0, mobility: 1, bands: '', arfcns: '', scs_types: '', pcis: '', toggle_airplane: true, _rid: '' },
			call: function (req) {
				let a = req.args;
				let kind = getStr(a, 'kind');
				if (kind != 'lte' && kind != 'nr') {
					return { success: false, error: 'kind 只能是 lte 或 nr' };
				}
				let mob = int(getStr(a, 'mobility'));
				if (mob == null || (mob != 0 && mob != 1)) mob = 1;
				let params = {
					kind: kind,
					type: int(getStr(a, 'type')) || 0,
					mobility: mob,
					bands: getStr(a, 'bands') || '',
					arfcns: getStr(a, 'arfcns') || '',
					scs_types: getStr(a, 'scs_types') || '',
					pcis: getStr(a, 'pcis') || '',
					_rid: getStr(a, '_rid')
				};
				/* 省略时留给后端默认 true；显式 false 必须按原值透传 */
				if (getStr(a, 'toggle_airplane') != null) {
					params.toggle_airplane = getBool(a, 'toggle_airplane');
				}
				return rpcCall('lock_freq', params, LOCK_FREQ_RPC_TIMEOUT_SEC);
			}
		},
		/*
		 * 语义化短信接口。
		 *
		 * 为什么不继续用 `at` 透传一串 AT+CMGF/CSCA/CMGS：那些命令是**多步**的，
		 * 每一步都是一次独立的 RPC，中间随时可能被后台巡检（信号、缓存、流量、
		 * 自动拨号对账）插进来，把「刚切到 PDU 模式 / 刚收到 > 提示符」的模组
		 * 上下文打乱。这里改成一次 RPC 交一个动作，由后端在**一次事务**里跑完
		 * 全部步骤，全程独占通道。
		 *
		 * action 走白名单，参数逐项取值后透传，不做命令拼接，杜绝 AT 注入。
		 */
		sms: {
			/*
			 * args 的**字面量类型**决定 rpcd 怎么校验入参，不是注释。
			 *
			 * 实测故障：`enable` 曾声明成 `''`（字符串），而 rpc.js 传的是布尔值
			 * （`params.enable === true || …`）；`indices` 声明成 `''`，而批量删除传的是数组。
			 * rpcd 对 ucode 插件会按声明的类型校验，类型不符直接返回
			 * `{"result":[2]}`（UBUS_STATUS_INVALID_ARGUMENT）——**插件函数压根不会被执行**，
			 * 于是 `list` / `capacity` / `send` / `session_open` 全部拿不到数据。
			 * 前端把 `result: 2` 当成后端应答，`send` 走了兜底分支报
			 * 「模组拒绝了这条短信」（那是 `r.message` 为 undefined 时的兜底文案），
			 * 看上去就像「模组拒收」。
			 * 因此这里必须按**实际传入的类型**声明：`enable` → 布尔，`indices` → 数组。
			 * 未提供的参数由 LuCI 省略（undefined 不进 JSON），不会触发校验。
			 */
			args: { action: '', destination: '', message: '', smsc: '', mem: '', indices: [], session_id: 0, ttl_ms: 0, dedup_key: '', enable: false, number: '', items: [], all: false, _rid: '' },
			call: function (req) {
				let a = req.args;
				let action = getStr(a, 'action');
				if (action == null || action == '') {
					return { success: false, error: '缺少参数 action' };
				}
			let known = ['list', 'send', 'delete', 'purge', 'capacity', 'set_storage',
				'get_smsc', 'set_smsc', 'power', 'set_ims', 'get_ims',
	'session_open', 'session_renew', 'session_release',
	'store_stats', 'store_read', 'store_drop'];
				if (index(known, action) < 0) {
					return { success: false, error: '不支持的短信动作: ' + action };
				}
				let params = { action: action, _rid: getStr(a, '_rid') };
				if (action == 'send') {
					params.destination = getStr(a, 'destination') || '';
					params.message = getStr(a, 'message') || '';
					let sc = getStr(a, 'smsc');
					if (sc != null && sc != '') params.smsc = sc;
					let dk = getStr(a, 'dedup_key');
					if (dk != null && dk != '') params.dedup_key = dk;
				} else if (action == 'delete') {
					params.indices = a.indices;
				} else if (action == 'set_storage') {
					params.mem = getStr(a, 'mem') || '';
				} else if (action == 'set_smsc') {
					params.smsc = getStr(a, 'smsc') || '';
				} else if (action == 'power' || action == 'set_ims') {
					params.enable = getBool(a, 'enable');
					if (action == 'power') {
						let sc = getStr(a, 'smsc');
						if (sc != null && sc != '') params.smsc = sc;
					}
				} else if (action == 'store_read' || action == 'store_drop') {
					params.number = getStr(a, 'number') || '';
					if (action == 'store_drop') {
						/* 指纹由后端计算，这里只透传原始字段 */
						params.items = a.items || [];
						params.indices = a.indices || [];
						params.all = getBool(a, 'all');
					}
				} else if (action == 'session_renew' || action == 'session_release') {
					params.session_id = int(getStr(a, 'session_id')) || 0;
					let ttl = int(getStr(a, 'ttl_ms'));
					if (ttl != null && ttl > 0) params.ttl_ms = ttl;
				} else if (action == 'session_open') {
					let ttl = int(getStr(a, 'ttl_ms'));
					if (ttl != null && ttl > 0) params.ttl_ms = ttl;
				}
				return rpcCall('sms', params, SMS_ACTION_TIMEOUT[action]);
			}
		},
		events: {
			args: { since: 0, _rid: '' },
			call: function (req) {
				let a = req.args;
				let since = 0;
				let s = getStr(a, 'since');
				if (s != null && s != '') {
					since = int(s) || 0;
				}
				if (since < 0) {
					since = 0;
				}
				return rpcCall('events', { since: since, _rid: getStr(a, '_rid') });
			}
		},
		notify_test: {
			args: { channel: '', _rid: '' },
			call: function (req) {
				let a = req.args;
				let ch = getStr(a, 'channel');
				if (ch == null || ch == '') {
					return { success: false, error: '缺少参数 channel' };
				}
				return rpcCall('notify_test', { channel: ch, _rid: getStr(a, '_rid') });
			}
		},
		qq_bind_status: {
			args: { _rid: '' },
			call: function (req) {
				return rpcCall('qq_bind_status', { _rid: getStr(req.args, '_rid') });
			}
		},
		qq_qr_start: {
			args: { source: '', _rid: '' },
			call: function (req) {
				/* source 会拼进二维码 URL 并展示在 QQ 授权页：只放安全字符。
				 * 中文/空格/超长一律回落默认标识（后端还会再编码一次，双保险，
				 * 这里挡的是「把任意串塞进链接」这种用法，不是转义）。 */
				let source = getStr(req.args, 'source');
				let allowed = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._-';
				let ok = (source != null && length(source) >= 1 && length(source) <= 32);
				if (ok) {
					for (let i = 0; i < length(source); i++) {
						if (index(allowed, substr(source, i, 1)) < 0) {
							ok = false;
							break;
						}
					}
				}
				if (!ok) {
					source = 'mt5700d';
				}
				/* 15s：后端单次 HTTP 预算 10s + TLS 握手，与默认 15s 通道预算一致 */
				return rpcCall('qq_qr_start', { source: source, _rid: getStr(req.args, '_rid') }, 15);
			}
		},
		qq_qr_poll: {
			args: { _rid: '' },
			call: function (req) {
				/* 与 qq_qr_start 同预算：单次轮询也是一发 HTTPS，用默认 15s 会让
				 * 「后端 10s 超时 + 握手」贴边，弱网下被 nc 提前掐断，前端表现为
				 * 一次随机的「网络中断」，白白触发退避。 */
				return rpcCall('qq_qr_poll', { _rid: getStr(req.args, '_rid') }, 15);
			}
		},
		qq_qr_cancel: {
			args: { _rid: '' },
			call: function (req) {
				return rpcCall('qq_qr_cancel', { _rid: getStr(req.args, '_rid') });
			}
		},
		qq_menu: {
			args: { action: 'set', _rid: '' },
			call: function (req) {
				let a = req.args;
				let action = getStr(a, 'action');
				if (action == null || action == '') {
					action = 'set';
				}
				return rpcCall('qq_menu', { action: action, _rid: getStr(a, '_rid') });
			}
		},
		netrate: {
			args: { device: '' },
			call: function (req) {
				return netrateCall(req);
			}
		},
		usage: {
			args: { _rid: '' },
			call: function (req) {
				return rpcCall('usage', { _rid: getStr(req.args, '_rid') });
			}
		},
		usage_ctl: {
			args: { action: '', day: 0, source: '', _rid: '' },
			call: function (req) {
				let a = req.args;
				let action = getStr(a, 'action');
				/* action 走白名单，不透传客户端原值；day / source 按动作带上 */
				if (action != 'reset' && action != 'persist_on' && action != 'persist_off'
					&& action != 'set_reset_day' && action != 'set_source') {
					return { success: false, error: '不支持的 usage_ctl 动作' };
				}
				let params = { action: action, _rid: getStr(a, '_rid') };
				if (action == 'set_reset_day') {
					/* 每月几号：1~31，越界交给后端夹取（大小月判定也在后端 monthly 模块） */
					params.day = int(getStr(a, 'day')) || 0;
				}
				if (action == 'set_source') {
					/* 来源走白名单：只认 netdev / modem，其它值后端也会回落 netdev */
					let source = getStr(a, 'source');
					if (source == 'modem') {
						params.source = 'modem';
					} else {
						params.source = 'netdev';
					}
				}
				return rpcCall('usage_ctl', params);
			}
		},
		usb: {
			args: { _rid: '' },
			call: function (req) {
				return usbCall(req);
			}
		},
		logs: {
			args: { since: 0, limit: 300, cats: '', _rid: '' },
			call: function (req) {
				let a = req.args;
				let since = int(getStr(a, 'since')) || 0;
				let limit = int(getStr(a, 'limit')) || 300;
				if (since < 0) {
					since = 0;
				}
				if (limit <= 0 || limit > 1200) {
					limit = 300;
				}
				let params = { since: since, limit: limit, _rid: getStr(a, '_rid') };
				/* cats：可选的类别过滤，逗号分隔的类别键（如 "sms,at"），留空=不过滤。
				 * 这里**不做白名单校验**：合法的类别表在后端 logcat.rs 里，抄一份到
				 * ucode 只会两边漂移；非法键后端会直接丢弃（结果是空列表，而不是
				 * 静默返回全部，拼错参数的人不会以为自己筛对了）。 */
				let cats = getStr(a, 'cats');
				if (cats != null && cats != '') {
					params.cats = sprintf('%s', cats);
				}
				return rpcCall('logs', params);
			}
		}
	}
};
