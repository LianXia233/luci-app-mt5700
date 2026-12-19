#!/usr/bin/env node
'use strict';

/*
 * ucode-rpc-transport-test.js：rpcd ucode 的传输层静态门禁（Task 15/17）。
 *
 * 钉住三条硬约束：
 *   1) 不再出现 fs.popen / /bin/sh -c / nc / timeout 探测；
 *   2) 单条与 batch 都走 ubus.call('mt5700d', ...)；
 *   3) UCI/sysfs 读取走 ucode 原生模块，不回落命令行。
 *
 * 用法：node tests/ucode-rpc-transport-test.js
 */

const assert = require('assert');
const fs = require('fs');
const path = require('path');

const src = fs.readFileSync(
	path.join(__dirname, '..', 'root', 'usr', 'share', 'rpcd', 'ucode', 'mt5700.uc'),
	'utf8');

assert(/require\('ubus'\)/.test(src), '必须 require ubus 模块');
assert(/ubus\.connect\(\)/.test(src), '必须使用 ubus.connect()');
assert(/conn\.call\('mt5700d', method, args\)/.test(src), '单条 RPC 必须直调 mt5700d 对象');

for (const forbidden of ['fs.popen(', '/bin/sh -c', 'findNcBin(', 'findTimeoutBin(', 'rpcSendLines(', '/proc/net/tcp', 'tcpHasListen', 'websocket_port', 'not-listening']) {
	assert(!src.includes(forbidden), '不允许残留旧传输实现: ' + forbidden);
}

assert(/ubusInvoke\('batch'/.test(src), 'batch 必须走 ubus 的 batch 方法');
assert(/args\['auth_key'\] = authKey/.test(src), '必须继续注入 auth_key');
assert(/cursor\.get\('mt5700d', 'config', 'ubus_auth_key'\)/.test(src), 'ubus 认证必须读取独立的 ubus_auth_key');
assert(!/cursor\.get\('mt5700d', 'config', 'websocket_auth_key'\)/.test(src), 'ucode 不得复用外部 WebSocket 的 websocket_auth_key');
assert(/uci\.cursor\(\)\.get_all/.test(src), 'UCI 读取必须走 cursor.get_all');
assert(/fs\.lsdir\('/.test(src), 'sysfs 枚举必须走 fs.lsdir');
assert(!/uciValueTokens|uciShowText|networkDevices\(netText\)/.test(src), '不得恢复 uci show 文本解析');

assert(!/noReplyReply\([^)]/.test(src), 'noReplyReply 不得再携带 TCP 端口参数');

console.log('ucode RPC transport: 13 项静态契约通过');
