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
const rpcRs = read('src/rust/src/rpcserver.rs');
const wsRs = read('src/rust/src/ws_rpc.rs');
const mainRs = read('src/rust/src/main.rs');
const ucode = read('root/usr/share/rpcd/ucode/mt5700.uc');
const docs = read('docs/ws-rpc-api.md');

// 1) 默认配置持久化项
assert.match(defaultCfg, /option ws_rpc_enabled '0'/, '默认配置必须关闭外部 RPC');
assert.match(defaultCfg, /option ws_rpc_port '6767'/, '默认端口必须是 6767');
assert.match(defaultCfg, /option ws_rpc_scope 'local'/, '默认监听范围必须是 local');
assert.match(defaultCfg, /option websocket_auth_key ''/, '默认配置必须包含独立的 websocket_auth_key（空字符串）');
assert.match(defaultCfg, /option ubus_auth_key ''/, '默认配置必须包含独立的 ubus_auth_key（空字符串）');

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
assert.match(ui, /LuCI 内部认证密钥/, 'ubus 认证密钥必须有独立配置项');
assert.match(ui, /WebSocket 认证密钥/, 'WebSocket 认证密钥必须有独立配置项');
assert.match(ui, /authKey\.value = String\(C\.get\('websocket_auth_key', ''\)\)/, 'websocket_auth_key 回填默认空字符串');
assert.match(ui, /ubusAuthKey\.value = String\(C\.get\('ubus_auth_key', ''\)\)/, 'ubus_auth_key 回填默认空字符串');
assert.match(ui, /set\('websocket_auth_key', authKey\.value\.trim\(\)\)/, '保存 websocket_auth_key');
assert.match(ui, /set\('ubus_auth_key', ubusAuthKey\.value\.trim\(\)\)/, '保存 ubus_auth_key');
assert.match(ui, /随机生成/, 'WebSocket 认证密钥必须提供随机生成按钮');
assert.match(ui, /crypto\.getRandomValues/, '随机生成必须使用加密随机源');
assert.match(ui, /authKey\.value = generateWsToken\(\)/, '点击随机生成必须回填 WebSocket 认证密钥');

// 3) 后端配置模型与默认值
assert.match(configRs, /pub const DEFAULT_WS_RPC_PORT: u16 = 6767;/);
assert.match(configRs, /pub enum WsRpcScope\s*\{\s*Local,\s*Lan,?\s*\}/);
assert.match(configRs, /"local" => WsRpcScope::Local|"lan" \| "all" \| "any" \| "0\.0\.0\.0" => WsRpcScope::Lan/);
assert.match(configRs, /WsRpcScope::Local => "127\.0\.0\.1",\s*WsRpcScope::Lan => "0\.0\.0\.0"/);
assert.match(configRs, /websocket: WebSocketConfig \{\s*enabled: false,\s*port: DEFAULT_WS_RPC_PORT,\s*scope: WsRpcScope::Local,/s);
assert.match(configRs, /values\.bool\("ws_rpc_enabled", false\)/);
assert.match(configRs, /values\.int\("ws_rpc_port", DEFAULT_WS_RPC_PORT as i64\)/);
assert.match(configRs, /values\.str\("ws_rpc_scope", "local"\)/);
// 认证密钥完全解耦：ubus 用 ubus_auth_key，外部 WS 用 websocket_auth_key
assert.match(configRs, /pub ubus_auth_key: String,/);
assert.match(configRs, /cfg\.ubus_auth_key = values\.str\("ubus_auth_key", ""\)/);
assert.match(configRs, /cfg\.websocket\.auth_key = values\.str\("websocket_auth_key", ""\)/);
assert.ok(!/cfg\.ubus_auth_key = [^;]*websocket_auth_key/.test(configRs), 'ubus_auth_key 不得回退读取 websocket_auth_key');
assert.ok(!/cfg\.websocket\.auth_key = [^;]*ubus_auth_key/.test(configRs), 'websocket_auth_key 不得回退读取 ubus_auth_key');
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

// 4.1) WebSocket 认证与 ubus 对象认证解耦
const wsCallBody = rpcRs.slice(rpcRs.indexOf('pub async fn dispatch_ws_call'), rpcRs.indexOf('pub fn at_connected'));
assert.ok(wsCallBody.length > 0, '必须存在 dispatch_ws_call');
assert.match(wsCallBody, /obj\.remove\("auth_key"\)/, 'WebSocket 分发必须剥离 ubus auth_key');
assert.ok(!wsCallBody.includes('insert("auth_key"'), 'WebSocket 分发不得注入 ubus 认证密钥');
assert.ok(!/cfg\.ubus_auth_key|values\.str\("ubus_auth_key"/.test(wsRs), 'ws_rpc 不得依赖 ubus 认证配置');
assert.match(ucode, /cursor\.get\('mt5700d', 'config', 'ubus_auth_key'\)/, 'ucode 必须读取独立的 ubus_auth_key');
assert.ok(!/cursor\.get\('mt5700d', 'config', 'websocket_auth_key'\)/.test(ucode), 'ucode 不得读取外部 WebSocket 密钥');

// 5) main 生命周期接线与默认关闭
assert.match(mainRs, /mod ws_rpc;/);
assert.match(mainRs, /crate::ws_rpc::init_tracing\(\)/);
assert.match(mainRs, /if cfg\.websocket\.enabled \{/);
assert.match(mainRs, /WsRpcServer::start\(handler, cfg\.websocket\.clone\(\), ctx_rx\.clone\(\)\)/);
assert.match(mainRs, /service\.shutdown\(\)\.await/);
const rpcNew = mainRs.slice(mainRs.indexOf('RpcServer::new('), mainRs.indexOf('RpcServer::new(') + 200);
assert.match(rpcNew, /cfg\.ubus_auth_key\.clone\(\)/, 'RpcServer 必须使用独立的 ubus_auth_key');
assert.ok(!/cfg\.websocket\.auth_key/.test(rpcNew), 'ubus RpcServer 不得复用 websocket_auth_key');

// 6) 接口文档覆盖
assert.ok(docs.includes('ws://127.0.0.1:6767/ws'), '文档需给出默认连接地址');
assert.ok(docs.includes('Authorization: Bearer'), '文档需说明 Bearer 鉴权');
assert.ok(docs.includes('FLAG_RESYNC'), '文档需说明重同步标志');
assert.ok(docs.includes('SNAPSHOT') && docs.includes('DELTA'), '文档需说明帧类型');
assert.ok(docs.includes('msg_type') && docs.includes('flags') && docs.includes('rev'), '文档需说明固定头');
assert.ok(docs.includes('ws_rpc_enabled') && docs.includes('ws_rpc_port') && docs.includes('ws_rpc_scope'), '文档需说明 UCI 键');
assert.ok(docs.includes('ubus_auth_key'), '文档需说明独立的 ubus 认证密钥');
assert.ok(docs.includes('随机生成'), '文档需说明配置页随机生成');

// 7) v2.4.0 增量契约：/healthz 模组摘要、心跳与订阅控制、scope 别名告警修复、配置页增强（只增不减）
assert.match(configRs, /pub fn is_known_uci\(raw: &str\) -> bool/, 'WsRpcScope 必须提供 is_known_uci 判定合法别名');
assert.match(configRs, /if !WsRpcScope::is_known_uci\(&raw_scope\)/, 'ws_rpc_scope 告警必须复用 is_known_uci，避免别名误报');
assert.match(ui, /authKeyRow\.appendChild\(authKeyCopy\)/, '配置页必须提供密钥复制按钮');
assert.match(ui, /function updateWsEndpointHint\(\)/, '配置页必须提供连接地址预览提示');
assert.match(wsRs, /pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs\(30\);/, '必须定义 30s 协议 Ping 心跳间隔');
assert.match(wsRs, /pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs\(90\);/, '必须定义 90s 静默连接超时');
assert.match(wsRs, /pub const HEALTH_WARM_THROTTLE: Duration = Duration::from_secs\(10\);/, 'healthz 缓存预热必须 10s 节流');
assert.match(wsRs, /Outbound::Ping\(bytes\) => Message::Ping\(bytes\)/, 'writer 必须把 Outbound::Ping 映射为协议 Ping 帧');
assert.match(wsRs, /fn build_modem_health\(s: &StatePayload\) -> serde_json::Value/, '必须提供 build_modem_health 摘要构造函数');
assert.match(wsRs, /crate::temp_ring::parse_chip_temp_max/, 'healthz 温度必须复用 temp_ring 最高有效温度解析');
assert.match(wsRs, /state\.sync\.snapshot_with_rev\(\)\.await/, 'healthz 必须原子读取同一快照的 rev 与状态');
const resyncBlock = wsRs.slice(wsRs.indexOf('if req.method == "resync"'), wsRs.indexOf('if req.method == "subscribe"'));
assert.ok(resyncBlock.includes('gate.mark_resynced(rev);'), '显式 resync 成功入队快照后必须同步 DeltaGate');
assert.ok(wsRs.includes('req.method == "subscribe"') && wsRs.includes('req.method == "unsubscribe"'), '必须实现 subscribe/unsubscribe 连接级方法');
assert.ok(wsRs.includes('params\n        .get("push")') || wsRs.includes('params.get("push")'), '握手必须解析 push 查询参数');
assert.ok(docs.includes('"temperature_c"') && docs.includes('"band_label"') && docs.includes('"clients"'), '文档需说明 healthz 模组摘要字段');
assert.ok(docs.includes('?push=0') && docs.includes('unsubscribe') && docs.includes('HEARTBEAT_TIMEOUT'), '文档需说明 push 开关、订阅方法与心跳超时');

// 8) CSWSH / Origin 防护契约（握手可信 Origin 白名单与文档同步）
assert.match(wsRs, /fn origin_allowed\(origin: Option<&str>, host: Option<&str>, policy: &OriginPolicy\) -> bool/, '必须提供带 OriginPolicy 的 origin_allowed 判定');
assert.match(wsRs, /if !origin_allowed\(origin, host_hdr, &state\.origin_policy\)/, 'ws_handler 必须执行带策略的 Origin 校验');
assert.match(wsRs, /fn scheme_port_trusted\(&self, scheme: &str, port: u16\) -> bool/, 'OriginPolicy 必须校验 scheme 与端口配对');
assert.match(wsRs, /uhttpd\.main\.listen_http/, '必须读取 uhttpd listen_http 构造 LuCI 来源端口白名单');
assert.match(wsRs, /uhttpd\.main\.listen_https/, '必须读取 uhttpd listen_https 构造 LuCI HTTPS 端口白名单');
assert.match(wsRs, /StatusCode::FORBIDDEN, "forbidden origin\\n"/, 'Origin 拒绝必须返回 HTTP 403');
assert.ok(docs.includes('403') && docs.includes('forbidden origin') && docs.includes('Origin') && docs.includes('listen_http'), '文档需说明可信 Origin 白名单与 uhttpd 端口规则');

console.log('外部 WebSocket RPC 配置/协议/文档契约检查通过');
