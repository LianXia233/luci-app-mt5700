# 外部 WebSocket RPC 接口文档（v1）

本文档描述 **luci-app-mt5700** 后端 `mt5700d` 提供的外部 RPC 服务：以 `axum` + 明文 WebSocket（`ws://`）承载，支持**统一 RPC 方法调用**与**轻量二进制状态同步帧（`Snapshot` / `Delta` + `rev`）**，面向外部程序、脚本与插件接入。

> [!IMPORTANT]
> LuCI 管理页面的内部 RPC 仍然只走 rpcd 进程内 `ubus` 对象 `mt5700d`（见 `root/usr/share/rpcd/ucode/mt5700.uc`）。本文档描述的外部 WebSocket RPC 是**独立、默认关闭**的附加监听，两者互不影响；关闭外部服务不会影响任何 LuCI 功能。

---

## 1. 配置与生命周期

### 1.1 UCI 配置项

配置位于 `/etc/config/mt5700d` 的 `config mt5700d 'config'` 段，也可在 LuCI 的 **调制解调器连接 → 配置 → RPC 服务**（`htdocs/luci-static/resources/mt5700d/config-connection.js`）中修改：

| UCI 键 | 类型 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- |
| `ws_rpc_enabled` | `0` / `1` | `0` | 外部 WebSocket RPC 总开关；默认关闭 |
| `ws_rpc_port` | 整数 `1~65535` | `6767` | 监听端口；可自定义，非法值记录告警并回落 `6767` |
| `ws_rpc_scope` | `local` / `lan` | `local` | 监听范围：`local` 仅绑定 `127.0.0.1`；`lan` 绑定 `0.0.0.0` |
| `websocket_auth_key` | 字符串 | 空字符串 | 外部 WebSocket 握手认证令牌；仅用于 `ws://`，与后端 ubus 对象认证配置（`ubus_auth_key`）完全独立。留空表示不校验外部连接（局域网监听时强烈建议设置）；可在 LuCI 手动输入或点击「随机生成」 |

> **认证解耦**：后端 ubus 对象（rpcd ucode 与 CLI 直调）使用独立 UCI 键 `ubus_auth_key`（由 ucode 注入），默认同样为空字符串（表示不校验额外密钥）。`websocket_auth_key` 只从同名键读取，不会回退读取 `ubus_auth_key`，也不会被 ubus 通道使用；修改任一密钥互不影响。

兼容说明：

- 历史键 `websocket_port` / `websocket_bind` / `websocket_allow_wan` 仍然被忽略，不再具有业务语义；新功能只认 `ws_rpc_*`。
- LuCI 配置页「**RPC 服务**」中，「LuCI 内部认证密钥」写入 `ubus_auth_key`，「WebSocket 认证密钥」写入 `websocket_auth_key`；后者除手动输入外提供「**随机生成**」按钮（`crypto.getRandomValues` 24 字节 → 32 字符 base64url），保存时去除首尾空白并持久化到 UCI。
- 配置值持久化在 UCI；LuCI 保存后经 `uci save + apply` 触发服务重载，进程按新配置重新绑定（旧监听随旧进程退出关闭）。
- 直接手工修改 UCI 后，请执行 `service mt5700d reload`（或 `/etc/init.d/mt5700d reload` / `restart`）使监听配置重新生效；仅执行 `mt5700d --reload-config` 不会重绑监听端口（该命令只重算 DNS）。

### 1.2 启动、停止与切换

- **启动**：`mt5700d` 在主进程 `main.rs` 中读取配置；当 `ws_rpc_enabled=1` 时绑定 `ws_rpc_scope` 对应地址与 `ws_rpc_port`，绑定成功后才启动 axum 服务与状态采集任务。
- **错误隔离**：端口占用、权限不足或地址非法等启动错误只写 `error` 日志（分类 `RPC`），**不会**导致主服务退出，LuCI 与 ubus RPC 继续正常工作。
- **停止**：收到 `SIGTERM` / `SIGINT`（`service mt5700d stop`、`restart`、卸载等）时触发 axum graceful shutdown，已建立连接收到关闭信号并退出，状态采集任务停止。
- **配置变更**：LuCI「保存」会自动重载服务；`reload` / `restart` 通过 `--kill-old` + procd 重启进程实现**先停止旧监听、再按新配置启动**，因此关闭开关、改端口、切换 `local ↔ lan` 都会立即生效，不会残留旧端口监听。

### 1.3 网络与安全

- 协议为**明文 WebSocket（`ws://`）**，不提供服务端 TLS；请仅在本机或可信局域网启用，不要把端口映射到公网。
- 默认 `local` 仅监听 `127.0.0.1`，不经过路由器防火墙；`lan` 监听 `0.0.0.0`，能否从局域网访问还取决于 OpenWrt 防火墙区域策略。
- 设置 `websocket_auth_key` 后，握手必须携带令牌（见 §3.1）；未配置（默认空字符串）时不校验令牌、所有客户端均可连接，仅在监听 `lan` 时于启动日志输出 `warn` 告警。该令牌与 ubus 内部认证 `ubus_auth_key` 完全独立。
- 令牌比较使用常数时间实现；日志不会输出令牌内容或带 `token` 的完整 URL。

---

## 2. 连接与端点

| 端点 | 方法 | 说明 |
| :--- | :--- | :--- |
| `/ws` | `GET`（WebSocket Upgrade） | 主 RPC 与状态同步通道 |
| `/healthz` | `GET` | 健康检查，返回 `{"ok":true,"service":"mt5700d.ws-rpc","protocol":1,"rev":<当前 rev>}`，无需鉴权，仅暴露非敏感信息 |

连接地址示例：

```text
ws://127.0.0.1:6767/ws                       # 默认本机、无令牌
ws://127.0.0.1:6767/ws?token=<auth_key>      # 本机、带令牌
ws://192.168.88.1:6767/ws                    # scope=lan，需防火墙放行且建议带令牌
```

### 2.1 连接限制

| 限制 | 值 | 行为 |
| :--- | :---: | :--- |
| 单条 WebSocket 消息上限 | 256 KiB | 超限由 axum/tungstenite 拒绝并关闭连接 |
| 最大并发连接数 | 32 | 超出返回 HTTP `503 Service Unavailable` |
| 单连接同时处理的 RPC 请求 | 16 | 超出立即返回 `-32000` 错误信封，不排队堆积 |
| 单连接出站有界队列 | 64 帧 | 队列满时丢弃 Delta 并触发重同步（见 §6） |
| 单帧写出超时 | 10 秒 | 超时断开慢客户端，防止阻塞其他连接 |
| 单条 RPC 总超时 | 120 秒 | 超时返回 `-32000` 错误信封 |
| 状态采集周期 | 1 秒 | 仅状态变化时推进 `rev` 并广播 Delta |

---

## 3. 鉴权

### 3.1 握手鉴权

当 `websocket_auth_key` 非空时，以下任一方式提供令牌：

1. 查询参数：`ws://host:port/ws?token=<urlencode(auth_key)>`
2. HTTP 头（非浏览器客户端推荐）：`Authorization: Bearer <auth_key>`

令牌缺失或错误时，握手直接返回 HTTP `401 Unauthorized`，不会升级为 WebSocket。令牌为空字符串时所有连接均放行（未配置时的明确行为）。

鉴权只读取 `websocket_auth_key`：不会读取或回退到 ubus 内部认证密钥 `ubus_auth_key`；即使配置了 `ubus_auth_key`，未设置 `websocket_auth_key` 时外部连接仍无需令牌（反之亦然）。

> 查询参数可能出现在反向代理/抓包日志中；能设置请求头的客户端优先使用 `Authorization`。

### 3.2 与 RPC 方法的关系

WebSocket 连接完成握手鉴权后，调用 RPC 方法时**无需在 `params` 中携带 `auth_key`**；服务端直接执行与 ubus 相同的业务分发，但**不经过** ubus 对象的 `ubus_auth_key` 校验，因此外部 WebSocket 认证与 ubus 内部认证完全解耦。调用方即使传入 `auth_key` 字段也会在分发前被剥离，不会改变鉴权结果。

---

## 4. 帧格式

### 4.1 固定头（10 字节）

所有**二进制** WebSocket 消息都使用统一的「固定头 + 载荷」结构，整型为大端序（network byte order）：

```text
字节偏移   长度   字段        说明
--------  ----   ---------   -------------------------------------------------
0         1      msg_type    消息类型（见 §4.2）
1         1      flags       标志位（见 §4.3）
2         8      rev         状态修订号 u64（见 §6）
10        N      payload     载荷字节；编码由 flags 指示，v1 为 UTF-8 JSON
```

- 空载荷允许（`payload` 长度为 0）。
- 接收到的二进制消息长度小于 10 字节时，服务端返回 `-32600` 错误信封（不关闭连接）。
- 当前 v1 所有帧都置 `FLAG_JSON`，载荷为 UTF-8 JSON；`flags` 为未来切换 `rmp-serde` / `postcard` / `prost` 等编码预留，客户端遇到未知 `flags` 位应忽略。

### 4.2 消息类型（`msg_type`）

| 值 | 名称 | 方向 | 说明 |
| :---: | :--- | :---: | :--- |
| `0x01` | `SNAPSHOT` | 服务端 → 客户端 | 全量状态快照；建连首帧、重同步或 `resync` 请求触发 |
| `0x02` | `DELTA` | 服务端 → 客户端 | 状态增量；每次状态变化推进 `rev` 后广播 |
| `0x03` | `REQUEST` | 客户端 → 服务端 | RPC 请求 |
| `0x04` | `RESPONSE` | 服务端 → 客户端 | RPC 应答（成功或 `error` 信封） |

### 4.3 标志位（`flags`）

| 位 | 值 | 名称 | 说明 |
| :---: | :---: | :--- | :--- |
| bit 0 | `0x01` | `FLAG_JSON` | 载荷为 UTF-8 JSON（v1 全部帧置位） |
| bit 1 | `0x02` | `FLAG_RESYNC` | 仅用于 `SNAPSHOT`：该快照为强制重同步帧（建连初始、背压/滞后补发或显式 `resync`） |
| bit 2–7 | — | 保留 | 必须置 0；接收方应忽略未知位 |

### 4.4 文本帧（调试便捷方式）

为便于手工调试（如浏览器控制台或 `wscat`），客户端发送的 WebSocket **文本帧**会被当作 RPC 请求 JSON（即 `REQUEST` 的载荷）解析。服务端的**所有响应与状态推送始终为二进制帧**，不会发送文本帧。生产客户端应优先发送标准二进制 `REQUEST` 帧。

---

## 5. 载荷定义（JSON）

### 5.1 状态全量快照（`SNAPSHOT` 载荷）

```json
{
  "connected": true,
  "event_seq": 42,
  "values": {
    "AT^HCSQ?": "\"NR\",77,236,31\r\nOK",
    "AT+CSQ?": "+CSQ: 23,99\r\nOK",
    "AT+CGPADDR": "+CGPADDR: 1,10.12.34.56\r\nOK"
  },
  "usage": {
    "total_rx": 123456,
    "total_tx": 654321,
    "peak_rx": 2048,
    "peak_tx": 1024,
    "device": "eth2",
    "start_ts": 1765780000,
    "persist": true,
    "reset_day": 1,
    "source": "netdev",
    "time_source": "NTP"
  },
  "updated_at_ms": 1765789200000
}
```

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `connected` | bool | AT 通道是否已连接模组 |
| `event_seq` | u64 | 事件总线当前序号；客户端可据此调用 `events` 方法拉取事件增量 |
| `values` | object | 状态缓存键值：指令大写 → 原始应答文本（多行以 `\r\n` 连接）。仅包含当前已有非空缓存条目的白名单指令 |
| `usage` | object \| null | 使用量摘要（刻意排除每秒跳动的 `now_ts` / `last_ts`，避免无意义推送） |
| `updated_at_ms` | i64 | 本次状态发生变化的后端权威时刻（`nettime::now_ms()`，NTP 优先、设备时钟回退） |

状态采集说明：

- 服务启用后每 1 秒采集一次；**没有外部客户端连接时不会主动激活额外 AT 查询**，只读取已有缓存与 `connected`/`usage`/`event_seq`。
- 有客户端在线时，会通过 `StateCache::activate` 激活以下核心白名单指令，由后端既有后台缓存任务按各自周期刷新（不在 WS 任务中直接阻塞串口）：
  `AT^HCSQ?`、`AT+C5GREG?`、`AT+CGACT?`、`AT+CGPADDR`、`AT^NDISSTATQRY?`、`AT^DSFLOWQRY`、`AT^CHIPTEMP?`、`AT^SIMSQ?`。
- 需要任意其他 AT 查询时，直接调用 `at` / `batch` RPC 方法即可（与 LuCI 共用同一 AT 调度队列与安全限制）。

### 5.2 状态增量（`DELTA` 载荷）

仅包含发生变化的字段；未出现字段表示未变化：

```json
{
  "connected": false,
  "event_seq": 43,
  "values": {
    "AT^HCSQ?": "\"LTE\",45,180,25\r\nOK",
    "AT+CSQ?": null
  },
  "usage": null,
  "updated_at_ms": 1765789201000
}
```

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `connected` | bool（可省略） | 变化后的连接状态 |
| `event_seq` | u64（可省略） | 变化后的事件序号 |
| `values` | object（可省略） | 变化项：值为字符串表示新增/更新；值为 `null` 表示删除该键 |
| `usage` | object \| null（可省略） | 字段缺省=未变化；`null`=使用量摘要被清空；对象=新摘要 |
| `updated_at_ms` | i64 | 本次变化的后端权威时刻 |

### 5.3 RPC 请求（`REQUEST` 载荷）

```json
{
  "id": 1,
  "method": "at",
  "params": { "cmd": "AT+CSQ" }
}
```

- `id`：任意 JSON 值（数字/字符串/`null`），服务端原样回显，用于并发请求关联；缺省视为 `null`。
- `method`：方法名（见 §7）；缺失或空串返回 `-32600`。
- `params`：方法参数对象；缺省为 `null`（服务端按空对象处理）。请求帧头中的 `rev` 字段保留给客户端上报其当前状态版本，服务端不强制校验。

### 5.4 RPC 应答（`RESPONSE` 载荷）

成功：

```json
{
  "id": 1,
  "result": {
    "success": true,
    "data": "+CSQ: 23,99\r\nOK",
    "error": null,
    "at_ms": 1765789200000
  }
}
```

失败（业务错误与协议错误统一使用 `error` 信封）：

```json
{
  "id": 1,
  "error": {
    "code": -32602,
    "message": "缺少参数 cmd"
  }
}
```

- `RESPONSE` 帧头的 `rev` 为该应答生成时服务端的最新状态 `rev`。
- `result` 的结构与 LuCI/ubus RPC 完全一致（见 §7）；个别业务方法在 `result` 内自带 `success:false`（例如短信动作失败），需同时检查 `error` 信封与 `result.success`。

---

## 6. 版本号（`rev`）、顺序与重同步

### 6.1 语义

- `rev` 是状态修订号，**单调递增**（初始 `0`；每次状态确实变化时 +1）。只有状态内容变化才推进 `rev`；采集到相同状态不推进、不广播。
- `SNAPSHOT` 与 `DELTA` 帧头的 `rev` 表示**应用该帧之后**的完整状态版本。
- 同一连接内，服务端按 `rev` 递增顺序发送状态帧；由于出站队列满或广播滞后可能**丢弃中间 Delta**，此时服务端保证后续补发一张带 `FLAG_RESYNC` 的最新 `SNAPSHOT`。

### 6.2 客户端处理规则

1. 收到 `SNAPSHOT`：**无条件替换**本地状态为载荷内容，设置 `local_rev = frame.rev`；若 `flags & FLAG_RESYNC` 说明这是重同步快照。
2. 收到 `DELTA`：
   - `frame.rev <= local_rev`：重复/过期帧，忽略；
   - `frame.rev == local_rev + 1`：按 §5.2 应用增量（`values` 中 `null` 删除键），更新 `local_rev`；
   - `frame.rev > local_rev + 1`：检测到缺口（正常连接不会出现，除非客户端自行丢弃/过滤了帧），发送 `resync` 请求或重新连接以获取新快照。
3. 客户端可随时发送 `{"method":"resync"}`：服务端会入队一张带 `FLAG_RESYNC` 的 `SNAPSHOT`，再返回 `{"resync":true,"rev":<snapshot_rev>}` 应答。
4. 连接建立后服务端发送的第一帧一定是带 `FLAG_RESYNC` 的 `SNAPSHOT`（初始 `rev` 可能为 `0`，表示尚无状态变化）。

### 6.3 背压、丢弃与重同步实现

服务端每个连接：

- 有独立的**有界 `tokio::mpsc` 出站队列**（容量 64 帧）；广播转发使用 `try_send`，不会为慢客户端无限堆积内存。
- 队列满时丢弃当前 `Delta` 并标记 `resync_pending`，之后的 `Delta` 继续丢弃，直到队列腾出空间后补发最新 `SNAPSHOT`（带 `FLAG_RESYNC`）。
- 广播订阅返回 `Lagged(n)`（`broadcast` 容量 256）时同样进入重同步流程。
- 所有状态帧在 [`StateSync`](../src/rust/src/ws_rpc.rs) 中**只序列化一次**为 `bytes::Bytes`（快照载荷/快照帧缓存 + 增量帧），通过 `broadcast` 共享给所有连接，连接间仅做引用计数复制与 `try_send`，不做重复 JSON 序列化。
- 写出任务带 10 秒超时，彻底无响应的客户端会被断开，避免长期占用连接名额。

---

## 7. 统一 RPC 方法

除 3 个连接级控制方法外，其余方法复用 `RpcServer` 的统一分发，**方法名、参数、返回结构、错误码与 LuCI/ubus 通道一致**（见 `src/rust/src/rpcserver.rs` 的 `handle_method` 与 `dispatch_ws_call`）。

### 7.1 控制方法

| 方法 | `params` | `result` |
| :--- | :--- | :--- |
| `ping` | `{}` | `{"pong":true,"protocol":1,"server_time_ms":<i64>}` |
| `state` | `{}` | 当前 `StatePayload` 对象（与 `SNAPSHOT` 载荷同结构） |
| `resync` | `{}` | 先推送带 `FLAG_RESYNC` 的 `SNAPSHOT`，再返回 `{"resync":true,"rev":<u64>}` |

### 7.2 业务方法一览

| 方法 | 主要参数 | 返回摘要 |
| :--- | :--- | :--- |
| `at` | `cmd` | `{success, data?, error?, cause?, at_ms}`；IMEI 写入有本地校验与同值拦截 |
| `batch` | `cmds: string[]`（≤32） | `{success:true, items:[{cmd, success, data?, error?, cause?, at_ms}]}` |
| `sms` | `action` + 动作参数，见 §7.3 | 动作对应的结果对象；错误可能位于 `error` 信封或 `result.error` |
| `events` | `since?: u64` | `{seq, events:[{type, data, ...}]}`，事件总线增量 |
| `logs` | `since?`, `limit?`, `cats?` | `{seq, entries, categories, plugin_file}`，与日志页同源 |
| `usage` | `{}` | 使用量快照 `UsageSnapshot`（含 `total_rx/total_tx/.../source/time_source`） |
| `usage_ctl` | `action`: `reset` / `persist_on` / `persist_off` / `set_reset_day` / `set_source`；`day?`、`source?` | 操作后的使用量快照或错误 |
| `netrate` | `{}`（`device` 参数向后兼容但当前忽略） | `{success, device, rx_bytes, tx_bytes}` 或 `{success:false, device:"", error}` |
| `usb` | `{}` | `{success, speed_mbps, product, version}` 或失败错误 |
| `task_status` | `id` | 后台任务状态（`id/kind/state/progress/error/result/created_at/started_at/finished_at`） |
| `task_cancel` | `id` | `{cancelled:true, id}` 或任务不存在错误 |
| `task_list` | `{}` | `{tasks:[...]}` |
| `notify_test` | `channel`: `qq` / `wechat` / `sms` / `call` / `signal` / `memory_full` | `{success, channel, error?}` |
| `qq_bind_status` | `{}` | `{state, left, target_type, target_id, error}` |
| `qq_qr_start` | `source?` | 扫码绑定启动结果 |
| `qq_qr_poll` | `{}` | 扫码绑定轮询结果 |
| `qq_qr_cancel` | `{}` | 取消结果 |
| `qq_menu` | `action`: `set` / `get` | `{success, ...}` |

> 与 ubus 一致，`at` 的 IMEI 写入失败等业务拒绝放在 `result` 内（含 `success:false`、`cause`、`code`、`error`），而参数缺失或未知方法走 `RESPONSE.error` JSON-RPC 风格错误信封。

### 7.3 `sms` 动作

`action` 支持：

- 会话租约：`session_open`（`ttl_ms?`）、`session_renew`（`session_id`, `ttl_ms?`）、`session_release`（`session_id`）
- 本地归档：`store_stats`、`store_read`（`number`）、`store_drop`（`number` / `all`）
- 模组操作：`list`、`send`（`destination`, `message`, `smsc?`, `dedup_key?`）、`delete`（`indices`、`mem?`）、`purge`、`capacity`、`set_storage`（`mem`）、`get_smsc`、`set_smsc`（`smsc`）、`get_ims`、`set_ims`（`enable`）、`power`

### 7.4 错误码

| 错误码 | 含义 |
| :---: | :--- |
| `-32700` | 请求 JSON 解析失败 |
| `-32600` | 非法请求（不支持的帧类型、帧长度不足、缺少 `method` 等） |
| `-32601` | 未知方法 |
| `-32602` | 缺少/非法参数（如 `at` 缺少 `cmd`、`batch` 超过 32 条） |
| `-32603` | 服务端内部错误（如状态序列化失败） |
| `-32000` | 服务端繁忙/超时（连接内并发请求超限、请求总超时） |
| `-32001` | 认证失败（握手已拦截；直调分发兜底） |
| `-32002` | 业务拒绝（IMEI 非法/与当前相同、任务不存在等） |
| `-32003` | 参数值被拒绝（IMEI 校验、使用量配置非法等） |
| `-32010` | 短信动作错误 |

---

## 8. 客户端示例

### 8.1 Node.js（`ws`）

```js
const WebSocket = require('ws');

const ws = new WebSocket('ws://127.0.0.1:6767/ws?token=REPLACE_ME');

function encodeFrame(msgType, flags, rev, payload) {
  const body = Buffer.from(JSON.stringify(payload));
  const head = Buffer.alloc(10);
  head.writeUInt8(msgType, 0);
  head.writeUInt8(flags, 1);
  head.writeBigUInt64BE(BigInt(rev), 2);
  return Buffer.concat([head, body]);
}
function decodeFrame(buf) {
  return {
    msgType: buf.readUInt8(0),
    flags: buf.readUInt8(1),
    rev: Number(buf.readBigUInt64BE(2)),
    payload: JSON.parse(buf.subarray(10).toString('utf8')),
  };
}

let localRev = 0;
let state = {};

ws.on('open', () => {
  // 发送 RPC 请求（二进制 REQUEST 帧）
  ws.send(encodeFrame(0x03, 0x01, localRev, { id: 1, method: 'at', params: { cmd: 'AT+CSQ' } }));
});

ws.on('message', (data) => {
  if (!Buffer.isBuffer(data)) return; // 服务端只发送二进制帧
  const frame = decodeFrame(data);
  if (frame.msgType === 0x01) {            // SNAPSHOT
    state = frame.payload;
    localRev = frame.rev;
    console.log('snapshot', localRev, state);
  } else if (frame.msgType === 0x02) {     // DELTA
    if (frame.rev <= localRev) return;
    if (frame.rev !== localRev + 1) {
      ws.send(encodeFrame(0x03, 0x01, localRev, { id: 2, method: 'resync' }));
      return;
    }
    const d = frame.payload;
    if ('connected' in d) state.connected = d.connected;
    if ('event_seq' in d) state.event_seq = d.event_seq;
    if ('usage' in d) state.usage = d.usage;
    if (d.values) {
      for (const [k, v] of Object.entries(d.values)) {
        if (v === null) delete state.values[k];
        else state.values[k] = v;
      }
    }
    state.updated_at_ms = d.updated_at_ms;
    localRev = frame.rev;
    console.log('delta', localRev, d);
  } else if (frame.msgType === 0x04) {     // RESPONSE
    console.log('response', frame.payload);
  }
});
```

### 8.2 Python（`websockets`）

```python
import asyncio, json, struct
import websockets

HEADER = struct.Struct(">BBQ")  # msg_type, flags, rev

def encode(msg_type, rev, payload):
    return HEADER.pack(msg_type, 0x01, rev) + json.dumps(payload).encode()

async def main():
    uri = "ws://127.0.0.1:6767/ws?token=REPLACE_ME"
    async with websockets.connect(uri) as ws:
        raw = await ws.recv()
        msg_type, flags, rev = HEADER.unpack_from(raw)
        state = json.loads(raw[HEADER.size:])
        print("snapshot rev=", rev)
        await ws.send(encode(0x03, rev, {"id": 1, "method": "ping"}))
        resp = await ws.recv()
        print(json.loads(resp[HEADER.size:]))

asyncio.run(main())
```

### 8.3 健康检查与调试

```sh
curl http://127.0.0.1:6767/healthz
# {"ok":true,"protocol":1,"rev":3,"service":"mt5700d.ws-rpc"}
```

---

## 9. 实现说明与代码位置

| 文件 | 职责 |
| :--- | :--- |
| `src/rust/src/ws_rpc.rs` | 协议帧编解码、`StateSync`（`RwLock` + `broadcast` + `Bytes`）、连接级有界队列与重同步、axum 路由/鉴权/生命周期、tracing 桥接 |
| `src/rust/src/config.rs` | `WebSocketConfig` 扩展（`enabled` / `port` / `scope`）、默认值与非法值回落 |
| `src/rust/src/main.rs` | 启动时按配置拉起外部服务、关闭时 graceful shutdown、日志配置输出 |
| `src/rust/src/rpcserver.rs` | `dispatch_ws_call` 复用统一 RPC 分发；状态采集读取辅助方法 |
| `src/rust/src/state.rs` | `StateCache::activate`（激活白名单指令供后台刷新）与 `snapshot`（只读状态快照） |
| `htdocs/luci-static/resources/mt5700d/config-connection.js` | RPC 服务总开关、本机/局域网监听范围、端口输入与校验/持久化 |
| `root/etc/config/mt5700d` | 默认配置（默认关闭、端口 6767、local）与注释说明 |
| `docs/ws-rpc-api.md` | 本文档 |

技术要点：

- Web 框架：`axum 0.8`（`ws` 特性，底层 `tokio-tungstenite 0.29`）+ `tokio` + `futures-util` + `bytes`。
- 状态同步：`tokio::sync::RwLock` 维护全量状态与 `rev`；`broadcast` 扇出预编码 `Bytes` 增量帧；连接级有界 `mpsc` + `try_send` 背压，溢出/滞后自动补发 `SNAPSHOT` 重同步。
- 载荷编码：v1 使用 `serde` / `serde_json`（UTF-8 JSON），通过 `FLAG_JSON` 显式标识；`flags` 预留扩展位，后续可在不破坏固定头与消息类型的前提下增加 `rmp-serde` / `postcard` / `prost` 编码。
- 日志：`tracing` 事件经 `tracing-subscriber` 自定义 `Layer` 转发到项目统一 logger（分类 `rpc`），沿用环形缓冲 / 插件日志 / syslog 规则；未引入 `hyper`/`axum` 内部日志噪声。
- 分配器：项目当前没有 `mimalloc` / `jemalloc` 等自定义分配器机制，因此保持系统默认分配器，不额外引入 C 依赖。
- 异步化：绑定、鉴权、状态采集、RPC 分发、广播扇出与写出全部在 Tokio 异步任务中完成；激活状态缓存只做标记，实际 AT 刷新继续由既有后台缓存任务串行执行，避免阻塞串口或 WS 连接任务。

---

## 10. 版本变更

| 协议版本 | 日期 | 说明 |
| :---: | :---: | :--- |
| v1 | 2026-12-15 | 初版：`/ws` 二进制帧协议（`Snapshot` / `Delta` / `Request` / `Response`，固定头 10 字节）、统一 RPC 分发、认证、有界队列背压与重同步、`/healthz` |
