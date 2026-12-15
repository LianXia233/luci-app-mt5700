// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

'use strict';

/*
 * 外部 WebSocket RPC 服务静态契约门禁：
 *   - 默认配置：关闭 / 端口 6767 / 本机监听；
 *   - 配置页：总开关、监听范围（local/lan）、端口控件、校验与持久化；
 *   - 后端：固定头（msg_type/flags/rev）+ 载荷、axum ws、RwLock/broadcast/mpsc/Bytes；
 *   - 接口文档存在且覆盖关键协议约定。
 *
 * 运行：node tests/ws-rpc-config-test.js
 */

const assert = require('assert');
const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const read = (rel) => fs.readFileSync(path.join(root, rel), 'utf8');

const defaultCfg = read('root/etc/config/mt5700d');
const ui = read('htdocs/luci-static/resources/mt5700d/config-connection.js');
const configRs = read('src/rust/src/config.rs');
const wsRs = read('src/rust/src/ws_rpc.rs');
const mainRs = read('src/rust/src/main.rs');
const docs = read('docs/ws-rpc-api.md');

// 1) 默认配置持久化项
assert.match(defaultCfg, /option ws_rpc_enabled '0'/, '默认配置必须关闭外部 RPC');
assert.match(defaultCfg, /option ws_rpc_port '6767'/, '默认端口必须是 6767');
assert.match(defaultCfg, /option ws_rpc_scope 'local'/, '默认监听范围必须是 local');

// 2) 配置页控件与持久化
for (const key of ['ws_rpc_enabled', 'ws_rpc_port', 'ws_rpc_scope']) {
	assert.ok(ui.includes("'" + key + "'"), '配置页必须读写 ' + key);
}
assert.match(ui, /启用 RPC 服务监听/, '必须有总开关文案');
assert.match(ui, /本机（127\.0\.0\.1/, '必须有本机监听选项');
assert.match(ui, /局域网（0\.0\.0\.0/, '必须有局域网监听选项');
assert.match(ui, /syncRpcVisibility/, '总开关必须联动监听范围与端口显隐');
assert.match(ui, /rpcScopeGroup\.hidden = !on;\s*rpcPortGroup\.hidden = !on;/, '关闭时必须隐藏监听范围与端口');
assert.match(ui, /rpcPort\.min = 1; rpcPort\.max = 65535;/, '端口控件必须限制 1~65535');
assert.match(ui, /RPC 服务端口必须是 1~65535 的整数/, '必须校验端口范围');
assert.match(ui, /rpcEnable\.input\.checked = C\.get\('ws_rpc_enabled', '0'\) === '1'/, '回填默认关闭');
assert.match(ui, /rpcPort\.value = String\(C\.get\('ws_rpc_port', '6767'\)\)/, '端口回填默认 6767');
assert.match(ui, /rpcScope\.value = C\.get\('ws_rpc_scope', 'local'\) === 'lan' \? 'lan' : 'local'/, '监听范围回填默认 local');
assert.match(ui, /set\('ws_rpc_enabled', rpcEnable\.input\.checked \? '1' : '0'\)/, '保存总开关');
assert.match(ui, /set\('ws_rpc_scope', rpcScope\.value === 'lan' \? 'lan' : 'local'\)/, '保存监听范围');
assert.match(ui, /set\('ws_rpc_port', String\(parseInt\(rpcPort\.value, 10\) \|\| 6767\)\)/, '保存端口');

// 3) 后端配置模型与默认值
assert.match(configRs, /pub const DEFAULT_WS_RPC_PORT: u16 = 6767;/);
assert.match(configRs, /pub enum WsRpcScope\s*\{\s*Local,\s*Lan,?\s*\}/);
assert.match(configRs, /"local" => WsRpcScope::Local|"lan" \| "all" \| "any" \| "0\.0\.0\.0" => WsRpcScope::Lan/);
assert.match(configRs, /WsRpcScope::Local => "127\.0\.0\.1",\s*WsRpcScope::Lan => "0\.0\.0\.0"/);
assert.match(configRs, /websocket: WebSocketConfig \{\s*enabled: false,\s*port: DEFAULT_WS_RPC_PORT,\s*scope: WsRpcScope::Local,/s);
assert.match(configRs, /values\.bool\("ws_rpc_enabled", false\)/);
assert.match(configRs, /values\.int\("ws_rpc_port", DEFAULT_WS_RPC_PORT as i64\)/);
assert.match(configRs, /values\.str\("ws_rpc_scope", "local"\)/);
// 历史键不得重新拥有业务语义
assert.ok(!/values\.int\("websocket_port"/.test(configRs), '历史 websocket_port 必须保持忽略');

// 4) 协议与异步实现契约
assert.match(wsRs, /axum::extract::ws/);
assert.match(wsRs, /tokio::sync::RwLock|sync::\{.*RwLock/);
assert.match(wsRs, /broadcast::channel/);
assert.match(wsRs, /mpsc::channel::<Outbound>\(OUTBOUND_QUEUE_CAPACITY\)/);
assert.match(wsRs, /try_send\(Outbound::Binary/);
assert.match(wsRs, /bytes::Bytes/);
assert.match(wsRs, /pub const MSG_SNAPSHOT: u8 = 0x01;/);
assert.match(wsRs, /pub const MSG_DELTA: u8 = 0x02;/);
assert.match(wsRs, /pub const MSG_REQUEST: u8 = 0x03;/);
assert.match(wsRs, /pub const MSG_RESPONSE: u8 = 0x04;/);
assert.match(wsRs, /pub const HEADER_LEN: usize = 10;/);
assert.match(wsRs, /pub msg_type: u8,\s*pub flags: u8,\s*pub rev: u64,\s*pub payload: Bytes,/, '固定头必须包含 msg_type/flags/rev 与载荷');
assert.match(wsRs, /buf\.put_u8\(self\.msg_type\);\s*buf\.put_u8\(self\.flags\);\s*buf\.put_u64\(self\.rev\);/, '固定头编码顺序');
assert.match(wsRs, /FLAG_RESYNC/);
assert.match(wsRs, /tracing::/);
assert.match(wsRs, /tracing_subscriber::registry/);
assert.match(wsRs, /with_graceful_shutdown/);
assert.match(wsRs, /StatusCode::UNAUTHORIZED/, '握手鉴权必须返回 401');
assert.ok(!/unsafe\s*\{/.test(wsRs), 'ws_rpc 不应出现 unsafe 块');

// 5) main 生命周期接线与默认关闭
assert.match(mainRs, /mod ws_rpc;/);
assert.match(mainRs, /crate::ws_rpc::init_tracing\(\)/);
assert.match(mainRs, /if cfg\.websocket\.enabled \{/);
assert.match(mainRs, /WsRpcServer::start\(handler, cfg\.websocket\.clone\(\), ctx_rx\.clone\(\)\)/);
assert.match(mainRs, /service\.shutdown\(\)\.await/);

// 6) 接口文档覆盖
assert.ok(docs.includes('ws://127.0.0.1:6767/ws'), '文档需给出默认连接地址');
assert.ok(docs.includes('Authorization: Bearer'), '文档需说明 Bearer 鉴权');
assert.ok(docs.includes('FLAG_RESYNC'), '文档需说明重同步标志');
assert.ok(docs.includes('SNAPSHOT') && docs.includes('DELTA'), '文档需说明帧类型');
assert.ok(docs.includes('msg_type') && docs.includes('flags') && docs.includes('rev'), '文档需说明固定头');
assert.ok(docs.includes('ws_rpc_enabled') && docs.includes('ws_rpc_port') && docs.includes('ws_rpc_scope'), '文档需说明 UCI 键');

console.log('外部 WebSocket RPC 配置/协议/文档契约检查通过');
