# 外部 WebSocket RPC 接口文档（v1）

本文档描述 **luci-app-mt5700** 后端 `mt5700d` 提供的外部 WebSocket RPC 服务：基于 `axum`（`ws` 特性）的明文 WebSocket（`ws://`），支持**统一 RPC 方法调用**与**轻量二进制状态同步帧（`SNAPSHOT` / `DELTA` + `rev`）**，面向外部程序、脚本与插件接入。当前线上协议版本 `protocol = 1`。

> [!IMPORTANT]
> **三条通道不要混淆**：
> 1. **LuCI 前端 RPC**：浏览器调用 rpcd ucode 对象 `mt5700`（`root/usr/share/rpcd/ucode/mt5700.uc`），ucode 做参数预检/类型转换并注入 `ubus_auth_key`，再经进程内 ubus 调用后端对象 `mt5700d`。
> 2. **后端 ubus 对象**：`mt5700d`（`src/rust/src/ubus_rpc.rs`），调用 `RpcServer::dispatch_call`，会校验 `ubus_auth_key`，并按 `RPC_METHODS` 策略约束 ubus blob 字段类型。
> 3. **外部 WebSocket RPC（本文档）**：`ws_rpc.rs` → `RpcServer::dispatch_ws_call` → **`handle_method` 直调**。它**不经过 rpcd ucode 包装，也不经过 ubus 参数策略和 `ubus_auth_key` 校验**。因此方法集合与 `handle_method` 完全一致，但入参容错、字段默认值、错误信封位置（`error` 还是 `result`）与 LuCI 页面看到的 `mt5700` 对象应答**并不相同**，差异详见 §7.5。

---

## 1. 配置与生命周期

### 1.1 UCI 配置项

配置位于 `/etc/config/mt5700d` 的 `config mt5700d 'config'` 段（默认内容见 `root/etc/config/mt5700d`），也可在 LuCI **5G 模组管理 → 服务配置**（菜单路径 `admin/modem/5g/config`）中打开「**调制解调器连接**」卡片配置抽屉，在「**RPC 服务**」区块修改（`htdocs/luci-static/resources/mt5700d/config-connection.js`）。

| UCI 键 | 类型 | 默认值 | 后端解析与实际行为 |
| :--- | :--- | :---: | :--- |
| `ws_rpc_enabled` | `0` / `1` | `0` | 外部 WebSocket RPC 总开关；默认关闭。`values.bool` 接受 `1/true/yes/on`（去首尾空白、区分大小写）为真，`0/false/no/off` 为假 |
| `ws_rpc_port` | 整数 `1~65535` | `6767` | 监听端口；非整数、越界（`0` 或 `>65535`）记录 `warn` 告警并回落 `6767` |
| `ws_rpc_scope` | `local` / `lan` | `local` | 监听范围：解析前 `trim().to_ascii_lowercase()`；`lan` 及别名 `all` / `any` / `0.0.0.0` 解析为 `Lan`（绑定 `0.0.0.0`），其余值（含 `local`）解析为 `Local`（绑定 `127.0.0.1`）。v2.4.0 起 `is_known_uci` 统一识别 `local`/`lan`/`all`/`any`/`0.0.0.0`（不区分大小写、忽略首尾空白）为合法取值，别名不再误打「非法已回落」`warn` 日志；只有真正未知的值（如 `wan`、空串）才告警并回落 `local` |
| `websocket_auth_key` | 字符串 | 空字符串 | 外部 WebSocket 握手认证令牌；仅用于 `ws://` 握手，与 `ubus_auth_key` 完全独立。留空表示不校验。Rust 后端**按原样读取、不去首尾空白**（LuCI 保存时会 `trim()`），比对区分大小写 |

补充说明：

- **认证解耦**：`ubus_auth_key` 仅用于后端 ubus 对象 `mt5700d`（rpcd ucode 与 CLI 直调），由 `mt5700.uc` 读取并作为 `auth_key` 注入 ubus 参数；默认空字符串表示不校验。`websocket_auth_key` 只从同名键读取，不回退到 `ubus_auth_key`，也不会被 ubus 通道使用。
- **配置页控件联动**：「启用 RPC 服务监听」关闭时会隐藏「监听范围」与「监听端口」；仅当开关开启时校验端口必须是 `1~65535` 的数字（保存时同样只在开启态报错，端口值最终按 `parseInt(...) || 6767` 写入）。「LuCI 内部认证密钥」写入 `ubus_auth_key`，「WebSocket 认证密钥」写入 `websocket_auth_key`，两者保存时都去首尾空白。密钥旁「**随机生成**」按钮用 `crypto.getRandomValues` 生成 24 字节（192 bit）随机数并编码为 32 字符 base64url（非加密环境回退 `Math.random` 或 hex）；v2.4.0 起新增「**复制**」按钮（优先 `navigator.clipboard.writeText`，不可用时回退选中文本并 `execCommand('copy')`），并在「监听端口」下方显示实时联动的连接示例提示（含 `/ws` 地址、`Bearer` 建议、`?push=0` 与 `/healthz` 地址）。
- **历史键忽略**：`websocket_port` / `websocket_bind` / `websocket_allow_wan` 已被忽略，不再具有监听或防火墙业务语义；新功能只认 `ws_rpc_*` 与 `websocket_auth_key`。
- **`WebSocketConfig.scan_timeout` 名字易误导**：它读取的是 UCI `cellscan_timeout`（默认 180 秒、下限 10 秒），控制的是 `AT^CELLSCAN` 全网扫频时长，与 WebSocket 监听、心跳或 RPC 超时无关。

### 1.2 配置保存、启动、重载与停止

- **LuCI 抽屉保存链路**：`config-drawer.js` 的 `doSave()` 先调用 `Mt5700d.uci.uciSave('mt5700d')`（内部依次执行 `L.uci.save` 与 `L.uci.apply(10)`；init.d 注册了 `procd_add_reload_trigger "mt5700d"`），保存成功回调 `onSaved` 再触发 `service.js` 的 `reloadService()`——后者通过 `ubus service delete` 删除 procd 服务并执行 `rc init start`（失败回退 `ubus service set`）重启后端。因此**保存并应用后后端进程会重启**，按新配置重新绑定监听。
- **手工修改 UCI**：执行 `service mt5700d reload`（`init.d` 的 `reload_service()` 会 `uci commit`、删除 procd 实例、`--kill-old` 清理旧进程、重新 `start_service`，最后再调用一次 `--reload-config`）或 `service mt5700d restart` 即可生效。单独运行 `/usr/bin/mt5700d --reload-config` **只重算 DNS，不会重读 WS 监听配置、不会重绑端口**。
- **启动顺序**：`main.rs` 启动时初始化 tracing 桥接；当 `ws_rpc_enabled` 为真时调用 `WsRpcServer::start`：
  1. 解析并绑定 IPv4 地址 `scope.bind_addr():port`（只绑定 IPv4，不监听 IPv6）；
  2. 若 `scope=lan` 且 `websocket_auth_key` 为空，输出未认证局域网监听 `warn` 日志；
  3. 创建 `StateSync`（初始 `rev=0`），立即以 `warm=false` 采集一次基线状态并写入 `StateSync`（生产环境下 `usage` 从 `None` 变为 `Some`，基线写入通常会将 `rev` 推进到 `1`）；
  4. 启动状态采集任务 `collect_loop` 与 `axum::serve`（带 graceful shutdown）。
- **启动错误隔离**：端口占用、权限不足或地址解析失败时 `WsRpcServer::start` 返回 `Err`，`main.rs` 只记录 `error` 日志（分类 `RPC`，文案 `外部 WebSocket RPC 启动失败（不影响 LuCI）`），**主服务不退出**，LuCI、ubus 与其他后台任务照常运行。运行期 axum 服务异常退出也只记录日志，不会终止整个 `mt5700d`。
- **停止与关闭**：收到 `SIGTERM` / `SIGINT`（`service mt5700d stop` 等）时 `main.rs` 通过 `ctx_tx` 广播关闭信号。每个连接的处理循环收到 `ctx.changed()` 后退出 `select!`，立即 `abort_all()` 中止该连接尚未完成的 RPC 请求任务，尝试入队 `Close` 帧并关闭底层 sink（等待写出任务最多 2 秒）。`WsRpcServer::shutdown()` 对 axum 任务与状态采集任务整体最多等待 3 秒；`main.rs` 对全部后台收尾（含 WS 服务）整体设有 5 秒超时，最后落 `服务已停止` 日志。

### 1.3 网络与安全

- 协议为**明文 WebSocket（`ws://`）**，不提供服务端 TLS；请仅在本机或可信局域网启用，不要把端口映射到公网。若需跨不可信网络访问，应在前面自行架设带 TLS 的反向代理并注意配置 `Authorization` 头透传。
- 默认 `local` 仅绑定 `127.0.0.1`，不经过路由器防火墙入站链；`lan` 绑定 `0.0.0.0`，能否从局域网访问还取决于 OpenWrt 防火墙区域策略（仓库不会为 `ws_rpc_port` 自动放行 WAN/防火墙端口）。
- `websocket_auth_key` 非空时握手必须携带匹配令牌；为空时不校验任何令牌（即使客户端带了错误 token 也放行），并在 `lan` 监听启动时输出 `warn` 告警。该令牌与 `ubus_auth_key` 完全独立。
- **CSWSH（跨站 WebSocket 劫持）防护**：握手若携带 `Origin` 头，必须命中可信来源白名单（同主机 + 同源端口或 uhttpd LuCI 监听端口，见 §3.1），不通过返回 HTTP `403`（在令牌校验与连接数占用之前）。因此即便 `websocket_auth_key` 留空，外部恶意网页、DNS 重绑定域名或同 IP 其它非 LuCI 端口上的网页也无法借浏览器跨源连入执行 `at`/`sms` 等调用；不发送 `Origin` 的非浏览器客户端不受影响。
- 令牌比较先检查长度、再逐字节异或累积比较（不提前按首字符差异返回）；日志不会输出令牌内容或带 `token` 查询参数的完整 URL，鉴权失败日志只记录固定的「WebSocket 握手被拒绝：认证令牌无效」，Origin 拦截日志不回显外部传入头值。

---

## 2. 连接与端点

路由在 `ws_rpc.rs` 中精确注册（无通配、无尾斜杠等价路由）：

| 端点 | 方法 | 说明 |
| :--- | :--- | :--- |
| `/ws` | `GET`（WebSocket Upgrade） | 主 RPC 与状态同步通道。支持查询参数 `token`（鉴权令牌，优先级高于 `Bearer` 头）与 `push`（`0`/`false`/`off`/`no`，不区分大小写与首尾空白，表示初始关闭状态推送的纯 RPC 模式，其余值或缺省为开启推送）。携带 `Origin` 头时须通过可信来源白名单校验（否则返回 HTTP `403`，见 §3.1）。缺少 Upgrade 等必要握手头时由 axum 提取器拒绝（非 101 响应）；请求其他未注册路径或 `/ws/` 返回 HTTP `404` |
| `/healthz` | `GET` | 健康检查与模组只读摘要：返回 `200 OK`、`content-type: application/json; charset=utf-8`，JSON 含 `ok`/`service`/`protocol`/`rev`/`clients`/`modem`（详见 §2.2）。**无需鉴权**，不占用 32 个 WS 连接名额，也不下发同步 AT |

连接地址示例：

```text
ws://127.0.0.1:6767/ws                       # 默认本机、未设 websocket_auth_key
ws://127.0.0.1:6767/ws?token=<auth_key>      # 本机、查询参数带令牌（需 URL 编码）
ws://192.168.88.1:6767/ws                    # scope=lan，需防火墙放行且强烈建议带令牌
ws://127.0.0.1:6767/ws?push=0                 # 纯 RPC 模式：不主动发 SNAPSHOT/DELTA，可随时用 subscribe 开启
```

### 2.1 连接与队列限制

| 限制项 | 常量 / 值 | 触发后的实际行为 |
| :--- | :---: | :--- |
| 单条入站 WebSocket 消息上限 | `256 KiB`（`262144` 字节） | `ws.max_message_size` 与 `ws.max_frame_size` **同时设为 256 KiB**（单帧也不得超过 256 KiB）；超限由 axum/tungstenite 以消息过大关闭连接 |
| 最大并发连接数 | `32` | 鉴权通过后先原子占位，超过 32 返回 HTTP `503 Service Unavailable`（响应体 `too many clients\n`），不升级连接。未通过鉴权优先返回 `401`，不会占用名额；名额由 RAII `ClientGuard` 在升级失败或连接结束时归还 |
| 单连接同时在途的 RPC 请求 | `16` | 连接内 `tokio::sync::Semaphore(16)`。除连接级同步控制方法（`resync` / `subscribe` / `unsubscribe`）外的合法请求（含 `ping` / `state`）都要先抢 permit；超限立即返回 `-32000` 错误信封（`并发请求已达上限（16），请稍后重试`），不排队堆积。`resync`/`subscribe`/`unsubscribe` 和解析阶段错误不占名额 |
| 单连接出站有界队列 | `64` 帧（`mpsc`） | 广播转发的 `DELTA` 走 `try_send`：队列满时丢弃当前 Delta 并置 `resync_pending`（见 §6.3）。首帧/重同步快照与错误帧经 `send_binary` **最多等 5 秒入队**（超时丢弃该帧，极端满队列下读循环最多阻塞 5 秒）；后台任务应答帧同样最多等 5 秒入队（超时直接放弃该应答） |
| 单帧写出超时 | `10 秒` | 独占 `sink` 的写出任务每次 `sink.send` 超时即断开慢客户端；队列关闭或收到 `Close` 项时关闭连接 |
| 单条业务 RPC 总超时 | `120 秒` | 仅包住 `handler.ws_call`（业务方法分发）；超时返回 `-32000`（`请求超时（120s）`）。`ping` / `state` / `resync` / `subscribe` / `unsubscribe` 不走该 120 秒计时器。超时只取消本次等待与回调任务，底层已下发的非幂等 AT 操作不会因此回滚 |
| 状态采集周期 | `1 秒` + 事件唤醒 | `collect_loop` 每 1 秒采集一次；**每当有新客户端握手通过、计入在线数时**会 `refresh.notify_one()` 立即唤醒一轮采集（`warm=true`，预热 8 个核心缓存键），不必干等 1 秒 |
| 重同步补发重试间隔 | `50 毫秒` | 仅当 `resync_pending = true` **且当前连接推送已开启**（`push_enabled`）时启用定时分支，反复 `try_send` 最新快照直到队列腾出空间 |
| 协议 Ping 心跳间隔 | `30 秒`（`HEARTBEAT_INTERVAL`） | 连接循环每 30 秒向出站队列 `try_send` 一个协议层 `Ping`（载荷固定为 ASCII `mt5700d`，队列满则跳过本次）；标准 WS 客户端库会自动回 `Pong` |
| 静默连接回收阈值 | `90 秒`（`HEARTBEAT_TIMEOUT`） | 以连接内最近一次收到客户端**任意帧**（Binary/Text/Ping/Pong/Close 等 `stream.next()` 产出）的时刻 `last_activity` 计；心跳 tick 触发时若空闲已超过 90 秒，记 `debug` 日志并退出循环主动断开，由 `ClientGuard` 归还 32 连接名额。正常回 Pong 的客户端不会被误断 |
| `/healthz` 缓存预热节流 | `10 秒`（`HEALTH_WARM_THROTTLE`） | `/healthz` 只在距上次触发预热超过 10 秒时调用一次 `warm_health_cache()`（激活 6 个只读缓存键），防止监控高频轮询反复刷新标记 |
| 广播通道容量 | `256` 帧 | 单订阅者落后超过 256 帧收到 `RecvError::Lagged(n)` 时进入 `resync_pending` 重同步流程 |
| 事件总线环形容量 | `500` 条事件 | `events` 方法读取的事件总线只保留最近 500 条事件（与状态 `rev` 无关） |


### 2.2 `/healthz` 返回的模组只读摘要

`/healthz` 保持原有 4 个顶层字段不变（`ok`、`service`、`protocol`、`rev` 含义与兼容写法完全不变），另增 `clients` 与 `modem` 两个顶层字段。响应示例（数值仅为示意）：

```json
{
  "ok": true,
  "service": "mt5700d.ws-rpc",
  "protocol": 1,
  "rev": 42,
  "clients": 0,
  "modem": {
    "connected": true,
    "signal": {
      "mode": "NR",
      "rssi": null,
      "rsrp": -83.0,
      "rsrq": -10.5,
      "sinr": 12.4,
      "rscp": null,
      "ecio": null
    },
    "network": {
      "rat": "NR",
      "band": 78,
      "band_label": "n78",
      "dl_freq_mhz": 3540.0,
      "dl_bw_mhz": 100.0,
      "carriers": [
        { "band": 78, "band_label": "n78", "dl_freq_mhz": 3540.0, "dl_bw_mhz": 100.0 },
        { "band": 3, "band_label": "n3", "dl_freq_mhz": 1840.0, "dl_bw_mhz": 20.0 }
      ]
    },
    "temperature_c": 42.5,
    "sim": {
      "status": 12,
      "label": "卡就绪，短信与电话本可用",
      "present": true,
      "ready": true
    },
    "registration": {
      "stat": 1,
      "registered": true,
      "roaming": false,
      "label": "已注册（本地网络）"
    }
  }
}
```

字段规则（**所有列出的子字段键恒在**，无数据或解析失败时为 JSON `null`，方便监控脚本固定路径取值；注意 `ok` 只代表 WS 服务进程健康，`modem.connected` 才表示 AT 通道与模组已连接）：

| JSON 路径 | 类型 | 来源缓存键与解析规则 |
| :--- | :--- | :--- |
| `clients` | 整数 | 当前已建立（含握手中占位）的外部 WebSocket 连接数（0~32），调用 `/healthz` 本身不计入 |
| `modem.connected` | 布尔 | 最近一次 `StateSync` 快照的 `connected`（AT 通道是否连接模组） |
| `modem.signal.mode` | 字符串\|null | 缓存 `AT^HCSQ?`：取 `^HCSQ:` 后第 1 段去引号；`NR*`/`LTE*`/`WCDMA*`/`GSM*` 归一为 `"NR"`/`"LTE"`/`"WCDMA"`/`"GSM"`，无服务时可能为 `"NOSERVICE"` |
| `modem.signal.rsrp` / `rsrq` / `sinr` / `rssi` / `rscp` / `ecio` | 数值\|null | 缓存 `AT^HCSQ?`，单位分别为 dBm / dB / dB / dBm / dBm / dB，换算公式与前端 `parseHCSQ` 一致：`rsrp = raw==0 ? -140 : raw>=97 ? -44 : -140+raw`；`rsrq = raw==0 ? -19.5 : raw>=34 ? -3 : -19.5+0.5*raw`；`sinr = raw==0 ? -20 : raw>=251 ? 30 : clamp(-20+0.2*raw, -20, 30)`（保留 1 位小数）；`rssi = raw==0 ? -120 : raw>=96 ? -25 : -121+raw`；`ecio` 同式 `-32+0.5*raw` 封顶 0。字段下标：NR 取 `(1,2,3)` 填 `rsrp/sinr/rsrq`；LTE 取 `(1,2,3,4)` 填 `rssi/rsrp/sinr/rsrq`；WCDMA 取 `(1,2,3)` 填 `rssi/rscp/ecio`；GSM 取 `(1)` 填 `rssi`。原始值仅接受 `0..=254`（`255` 为不可测哨兵，忽略为 `null`）。若 HCSQ 未给出有效 `rssi`，回退缓存 `AT+CSQ?` 首字段（`0..=31` → `-113+2*n` dBm） |
| `modem.network.rat` | 字符串\|null | 缓存 `AT^HFREQINFO?` 共享头 `<n>,<sysmode>` 的 `<sysmode>` 映射：`1→GSM`、`3→WCDMA`、`6→LTE`、`7→NR`（其他码原样字符串）；缺失时回退 `signal.mode`（非空且非 `"NOSERVICE"`） |
| `modem.network.band` / `band_label` / `dl_freq_mhz` / `dl_bw_mhz` | 数值/字符串\|null | 取首个有效载波组的频段与下行频率/带宽（单位 MHz，kHz÷1000 后四舍五入保留 3 位小数；带宽 `<=0` 为 `null`）。载波有效要求组内频段 `>0` 且下行频率 `>0`（未注册时常为 0，此时不进入 `carriers`，主频段字段为 `null`）。`band_label`：NR 为 `n<band>`、LTE 为 `B<band>`、其他制式为频段十进制字符串 |
| `modem.network.carriers` | 数组 | 所有有效载波组列表（每项含 `band`、`band_label`、`dl_freq_mhz`、`dl_bw_mhz`），用于 CA 多载波查看；解析格式要求行字段数 `len >= 9` 且 `(len-2)` 是 7 的倍数（共享 2 字段 + 每载波 7 字段 `<band>,<dl_fcn>,<dl_freq>,<dl_bw>,<ul_fcn>,<ul_freq>,<ul_bw>`） |
| `modem.temperature_c` | 数值\|null | 缓存 `AT^CHIPTEMP?` 经 `temp_ring::parse_chip_temp_max` 计算的最热一颗有效传感器温度（℃）：原始值单位为 0.1℃，跳过 `65535` 哨兵与超出 `-40..150℃` 的值 |
| `modem.sim.status` / `label` | 整数/字符串\|null | 缓存 `AT^SIMSQ?` 第 2 个逗号字段 `<status>`。`label` 映射（与前端 `SIM_STATUS` 一致）：`0 卡不在位`、`1 卡已插入`、`2 卡被 PIN/PUK 锁定`、`3 SIMLOCK 锁定`、`10 卡文件初始化中`、`11 卡初始化完成，可接入网络`、`12 卡就绪，短信与电话本可用`、`98 卡已失效（PUK 锁死或物理损坏）`、`99 卡已移除`、`100 卡初始化失败`，未知码为 `"状态 <code>"` |
| `modem.sim.present` / `ready` | 布尔 | `present`：状态码存在且不为 `0` 或 `99` 时为真；`ready`：`status` 为 `11` 或 `12` 时为真。`status` 未知时两者均为 `false` |
| `modem.registration.stat` / `label` | 整数/字符串\|null | 按优先级只读已有缓存 `AT+C5GREG?` → `AT+CEREG?` → `AT+CREG?` 中首个可解析的 `<n>,<stat>` 的 `stat`。`label`：`0 未注册，正在搜索`、`1 已注册（本地网络）`、`2 未注册，正在搜索（但允许紧急呼叫）`、`3 注册被拒绝`、`4 未知`、`5 已注册（漫游）`，其他码为 `等待状态中` |
| `modem.registration.registered` / `roaming` | 布尔 | `registered`：`stat` 为 `1` 或 `5` 时为真；`roaming`：`stat` 为 `5` 时为真 |

**只读与非敏感边界（重要）**：

- `/healthz` **只读内存快照**：处理器通过 `StateSync::snapshot_with_rev()` 单次读锁同时取出 `rev` 与 `StatePayload`，因此返回的 `rev` 与 `modem` 一定对应同一份快照；它**不会**调用 `ws_state` 临时采集，也**不会**在 HTTP 请求任务里同步下发任何 AT。
- **无 WS 订阅时也不易全是 `null`**：请求处理器按 10 秒节流调用 `RpcServer.warm_health_cache()`，对 6 个白名单只读键（`AT^HCSQ?`、`AT+CSQ?`、`AT^HFREQINFO?`、`AT^SIMSQ?`、`AT^CHIPTEMP?`、`AT+C5GREG?`）执行 `StateCache::activate`——该操作只在内存里把缓存键标记为活跃并回拨抓取时间，由既有后台缓存任务在下一轮扫描（约 1 秒内，且 AT 串口空闲时）抓取数据。`collect_loop` 每 1 秒把非空缓存快照汇入 `StateSync`。因此**冷启动或无 WS 客户端后的第一次 `/healthz` 可能部分字段还是 `null`，间隔几秒再查即可拿到最新值**。
- **隐私红线**：摘要绝不输出 `values` 原始大表、IP 地址（不读 `AT+CGPADDR` 等）、IMEI/IMSI/ICCID、本机号码（不读也不预热 `AT+CNUM`）、短信内容或原始小区 TAC/CI。SIM 卡只提供状态码与状态文案。由于 `/healthz` 无需鉴权且返回这些信息，设为 `lan` 监听时请自行评估局域网内的可见性。

---

## 3. 鉴权

### 3.1 握手鉴权与令牌优先级

当 `websocket_auth_key` 非空时，服务端在 `ws_handler` 中按**严格优先级**提取令牌（`extract_token`）：

1. **先查 URL 查询参数 `token`**：只要查询串中存在 `token` 键（哪怕值是空字符串），就直接使用该值，**不再读取 `Authorization` 头**。查询参数会按标准 URL 规则解码（`%XX` 解码、`+` 解码为空格），因此手工构造的令牌若含 `+`、`&`、`=` 等字符务必正确百分号编码；LuCI 随机生成的 base64url 令牌不含这些字符。若查询串格式非法导致 `Query<HashMap<String, String>>` 提取失败，axum 直接返回 HTTP `400 Bad Request`。
2. **仅当查询串没有 `token` 键时，才读取 HTTP 头 `Authorization`**：先 `trim()` 头值整体，要求长度大于 7 且前 7 个字符不区分大小写等于 `"bearer "`，再对前缀后的内容做一次 `trim()` 作为令牌。

判定规则（`token_allowed`）：

- 服务端配置的 `websocket_auth_key` 为空字符串 → **一律放行**（客户端传不传、传什么 token 都不校验）。
- `websocket_auth_key` 非空且客户端令牌完全匹配 → 放行升级。
- 令牌缺失或不匹配 → 返回 HTTP `401 Unauthorized`（响应体 `unauthorized\n`），不会升级为 WebSocket。鉴权发生在并发连接数检查**之前**，因此未授权请求拿到的是 `401` 而不是 `503`。

鉴权只读取 `websocket_auth_key`：不会读取或回退到 `ubus_auth_key`；即使配置了 `ubus_auth_key` 而未设置 `websocket_auth_key`，外部 WS 连接仍无需令牌（反之亦然）。

#### 浏览器 Origin 检查（`origin_allowed`）

令牌检查**之前**先检查 `Origin` 与 `Host` 头（不通过返回 HTTP `403 Forbidden`，响应体 `forbidden origin\n`，不升级 WS、不占连接名额、不读取 token）：

- **请求不带 `Origin` 头**：放行（Node `ws`、Python `websockets`、tungstenite 等非浏览器客户端默认不发 `Origin`）。
- **请求带 `Origin` 头**（浏览器 `new WebSocket()` 必带）：必须**全部满足**以下规则（`OriginPolicy`）：
  1. 形如 `http://` 或 `https://`（不区分大小写）；`Origin: null`（本地文件 / 沙箱 iframe）、`file://`、`ftp://` 等均拒绝；
  2. Origin 的主机部分（去端口、IPv6 去 `[]`、拒绝含 `@` 的 userinfo、非纯数字/为 0/超 `u16` 范围的端口）是 **`localhost` 或 IP 字面量**——任意域名（包括解析到 `127.0.0.1` 的域名）一律拒绝，防 DNS 重绑定；请求 `Host` 头的主机部分同样须通过本条，且与 Origin 主机归一化后相等（`localhost` 与 `127.x.x.x` / `[::1]` 等价归一为 `127.0.0.1`）；
  3. 来源的 `scheme + port` 还须命中以下两个来源类别之一（端口默认补 `http:80` / `https:443`）：
     - **同源（含反向代理同端口）**：Origin 的端口等于请求 `Host` 头的端口（`Host` 未显式写端口时取本 WS 实际监听端口）。例如面板/反代在 `https://192.168.1.1:8443`、代理到 `ws://127.0.0.1:6767` 且透传 `Host` 时，`Origin: https://192.168.1.1:8443` 与 `Host: 192.168.1.1:8443` 匹配放行；
     - **LuCI Web 入口跨端口白名单**：`(scheme, port)` 命中启动时从 `uhttpd.main.listen_http`（对应 `http`）与 `uhttpd.main.listen_https`（对应 `https`）读取的监听端口列表，外加固定默认 `http:80` 与 `https:443`（读取失败或无配置时仍保证默认端口）。这保留了 LuCI 在 `80`/`443` 端口、WS 在 `6767` 端口的**预期端口差异**，同时要求 `http` 与 `https` 各自匹配自己的端口列表（不允许 `https://ip:80` 混用）。

  拒绝同 IP 其它端口/服务的跨源页面（例如 `http://127.0.0.1:3000` 本机开发服务页面或 `http://192.168.1.1:9999` 其它 Web 服务），即使其 IP 与 WS 相同也不会放行。

示例（默认 uhttpd 端口、WS 端口 `6767`）：
- LuCI `Origin: http://192.168.1.1`（80 端口）连 `ws://192.168.1.1:6767/ws` → **放行**；
- 同源面板 `Origin: http://192.168.1.1:6767` 连 `ws://192.168.1.1:6767/ws` → **放行**；
- 同机其它端口服务 `Origin: http://127.0.0.1:3000` 或 `Origin: http://192.168.1.1:9999` 连 WS → **`403`**；
- 任意网页 `Origin: https://evil.example` 连 `ws://127.0.0.1:6767/ws` 或 `ws://192.168.1.1:6767/ws` → **`403`**；
- `Origin: http://evil.example:6767` + `Host: evil.example:6767`（DNS 重绑定）→ **`403`**。

以上鉴权只作用于 `/ws` 升级握手；`GET /healthz` 从不鉴权（不受 `websocket_auth_key` 影响），也不检查 32 个 WS 连接上限。

> 查询参数可能出现在反向代理、浏览器历史或抓包日志中；支持自定义请求头的非浏览器客户端优先使用 `Authorization: Bearer <auth_key>`，不要在 URL 同时塞一个错误的 `token` 去覆盖正确的请求头。

### 3.2 与 RPC 方法调用的关系

握手鉴权通过后，调用任何业务方法都**无需在 `params` 中携带 `auth_key`**：

- `dispatch_ws_call` 首先把 `params` 中非 JSON 对象的值（`null`、字符串、数字、数组等）统一替换为 `{}`，再删除对象中的 `auth_key` 字段。
- 随后直接构造 `RpcRequest` 调用 `handle_method`，**不调用 `authorize`**，因此不校验 `ubus_auth_key`。WS 业务调用**不会返回 `-32001` 认证错误码**；鉴权失败只会发生在握手阶段（HTTP `401`）。

---

## 4. 帧格式

### 4.1 固定头（10 字节）

所有**二进制** WebSocket 消息都使用「10 字节固定头 + 载荷」结构，整数为大端序（network byte order，等价 Rust `>BBQ` / Python `struct.Struct(">BBQ")`）：

```text
字节偏移   长度   字段        说明
--------  ----   ---------   -------------------------------------------------
0         1      msg_type    消息类型（见 §4.2）
1         1      flags       标志位（见 §4.3）
2         8      rev         状态修订号 u64，大端（见 §6）
10        N      payload     载荷字节；编码由 flags 指示，v1 为 UTF-8 JSON
```

- 帧解码只检查 `data.len() >= 10`，`payload` 长度为 0 在帧层面是合法的；但 RPC 空载荷随后无法解析为 JSON，会返回 `-32700`。
- 接收到的二进制消息长度小于 10 字节时，服务端返回 `id:null`、`-32600` 错误信封（消息为 `帧长度不足：N < 10 字节固定头`），**不关闭连接**。
- 服务端处理客户端二进制 `REQUEST` 时**不检查 `frame.flags` 也不校验 `frame.rev`**（直接取 `payload` 分发）。客户端仍应规范地置 `flags = 0x01`（`FLAG_JSON`），`rev` 可填本地当前状态 `localRev`（仅作客户端侧记录，服务端忽略）。
- v1 服务端发出的所有帧都置 `FLAG_JSON`；客户端收到未知 `flags` 位应按忽略处理，不要因保留位非 0 中断连接。

### 4.2 消息类型（`msg_type`）

| 值 | 名称 | 方向 | 说明 |
| :---: | :--- | :---: | :--- |
| `0x01` | `SNAPSHOT` | 服务端 → 客户端 | 全量状态快照；推送开启时的建连首帧、背压/广播滞后补发、显式 `resync` 或 `subscribe` 触发 |
| `0x02` | `DELTA` | 服务端 → 客户端 | 状态增量；状态内容变化推进 `rev` 后广播 |
| `0x03` | `REQUEST` | 客户端 → 服务端 | RPC 请求；客户端二进制帧**唯一接受**的类型 |
| `0x04` | `RESPONSE` | 服务端 → 客户端 | RPC 应答（`result` 或 `error` 信封） |

客户端发送的二进制帧若 `msg_type != 0x03`（包括误发 `0x01`/`0x02`/`0x04`），服务端返回 `id:null`、`-32600` 错误信封（`不支持的客户端消息类型：0xXX（仅接受 REQUEST）`），连接保持。

### 4.3 标志位（`flags`）

| 位 | 值 | 名称 | 说明 |
| :---: | :---: | :--- | :--- |
| bit 0 | `0x01` | `FLAG_JSON` | 载荷为 UTF-8 JSON（v1 服务端发出的全部帧均置位） |
| bit 1 | `0x02` | `FLAG_RESYNC` | 仅用于 `SNAPSHOT`：重同步标记。当前服务端实际发送的所有 `SNAPSHOT`（初始首帧、背压/滞后补发、显式 `resync`、`subscribe`）都调用 `snapshot_frame(true)`，因此 **`flags` 恒为 `0x03`** |
| bit 2–7 | — | 保留 | 服务端发送帧中为 0；服务端接收时忽略，客户端应忽略未知位 |

### 4.4 文本帧与其他 WebSocket 控制帧

为便于手工调试（如浏览器控制台或 `wscat`），客户端发送的 WebSocket **文本帧（Text）**会被直接当作 JSON 请求载荷解析（等价于 `REQUEST` 的 `payload`，不包 10 字节头）。服务端的**所有应用层响应与状态推送始终为二进制帧**，不会发送文本帧响应。

- 收到 `Close` 或底层流结束（`None` / 读取错误）→ 退出连接循环并关闭连接。
- 收到 `Ping` / `Pong` → 应用层分支忽略载荷，但会和其他入站帧一样刷新 `last_activity`（计入 90 秒静默超时统计）。
- 服务端每 30 秒主动发送协议层 `Ping`（载荷 `mt5700d`），走 `Outbound::Ping` 并经 10 秒写出超时发送（v2.4.0 新增）。标准客户端库（tungstenite、`websockets` 等）会自动回复 `Pong`，从而自然维持 `last_activity`；如果客户端库不自动回 Pong 也不发业务请求，超过 90 秒未发任何帧会被服务端判定为半开/静默连接而断开（释放 32 连接名额）。

---

## 5. 载荷定义（JSON）

### 5.1 状态全量快照（`SNAPSHOT` 载荷）

载荷对应 Rust `StatePayload`（所有字段都有 `#[serde(default)]`，序列化时全部输出，不省略）：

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

| 字段 | JSON 类型 | 说明 |
| :--- | :--- | :--- |
| `connected` | bool | AT 通道是否已连接模组（`client.connected()`） |
| `event_seq` | u64 | 事件总线当前序号（与 `rev` 是两套独立编号；客户端可用它调用 `events(since)` 拉取事件增量） |
| `values` | object | `StateCache` 当前非空缓存快照：`trim().to_uppercase()` 后的大写指令名 → 多行应答以 `\r\n` 拼接的文本（不含命令回显）。键按字典序序列化（`BTreeMap`）。**不只是 8 个预热键**：凡在 23 条白名单内、已被预热或被查询并留有非空缓存行的指令都可能出现；模组断开触发 `cache.clear()` 后这些键会被删除 |
| `usage` | object \| null | 状态同步专用摘要 `UsageState`（见下表）。生产路径 `ws_state` 永远构造 `Some(...)`，因此线上 Snapshot 中恒为对象；协议类型允许 `null` |
| `updated_at_ms` | i64 | 最近一次**实际状态变化**的后端权威时刻（`nettime::now_ms()`，NTP 优先、回退设备时钟）；尚未发生过基线变化时为 `0` |

`UsageState` 固定包含 10 个字段（相比 `usage` RPC 的完整 `UsageSnapshot`，刻意排除了每次采样都可能变化的 `now_ts` 与 `last_ts`，避免每秒无意义推进 `rev`）：

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `total_rx` / `total_tx` | u64 | 本次统计累计下行 / 上行字节数 |
| `peak_rx` / `peak_tx` | u64 | 峰值速率统计字段（与 `UsageTracker` 口径一致） |
| `device` | string | 当前统计设备/来源标签（如 WAN 物理网卡名或模组来源标签） |
| `start_ts` | i64 | 本轮累计起始 epoch 秒 |
| `persist` | bool | 是否持久化落盘 |
| `reset_day` | u32 | 每月自动清零日（1~31） |
| `source` | string | 统计来源：`netdev` 或 `modem` |
| `time_source` | string | 时刻来源标签（如 `NTP` / `设备时钟`） |

**状态采集与缓存预热规则**：

- `collect_loop` 每 1 秒（或新连接唤醒时）执行一次 `ws_state(warm)`，`warm` 取当前在线客户端数是否大于 0（`clients > 0`）。
- `warm = true` 时，对以下 **8 个核心预热指令**调用 `StateCache::activate`：只做内存标记（更新 `last_read`；若条目不存在则插入 `lines` 为空、`fetched_at` 回拨 `2×interval` 的占位条目，使后台下一轮循环立即刷新，空 `lines` 不会进入 `snapshot()`），由后端**既有缓存刷新任务**按各自周期下发 AT，WS 采集任务绝不直接阻塞串口：
  `AT^HCSQ?`、`AT+C5GREG?`、`AT+CGACT?`、`AT+CGPADDR`、`AT^NDISSTATQRY?`、`AT^DSFLOWQRY`、`AT^CHIPTEMP?`、`AT^SIMSQ?`。
- 完整缓存白名单共 **23 条只读指令**（定义在 `src/rust/src/state_cfg.rs`，`freshness` 全部为 `2`，即读取时缓存年龄 `<= interval × 2` 直接命中内存），任何 `at` 调用命中这些指令或 LuCI 状态查询都会写入同一缓存并反映到 `values`。后台刷新任务每 1 秒扫描一次，仅对满足活跃条件 `last_read.elapsed() <= interval × active` 的条目下发周期刷新：

  | 缓存指令（键为大写） | `interval` | `active` | 活跃窗口 `interval × active` | WS 在线自动预热 |
  | :--- | :---: | :---: | :---: | :---: |
  | `AT^HCSQ?` | 1s | 4 | 4s | ✅ |
  | `AT+CSQ?` | 1s | 4 | 4s | — |
  | `AT+C5GREG?` | 2s | 4 | 8s | ✅ |
  | `AT+CEREG?` | 2s | 4 | 8s | — |
  | `AT+CREG?` | 2s | 4 | 8s | — |
  | `AT+CGREG?` | 2s | 4 | 8s | — |
  | `AT^MONSC` | 3s | 4 | 12s | — |
  | `AT^MONSSC` | 3s | 4 | 12s | — |
  | `AT^CASCELLINFO?` | 3s | 4 | 12s | — |
  | `AT^HFREQINFO?` | 3s | 4 | 12s | — |
  | `AT^LENDC?` | 3s | 4 | 12s | — |
  | `AT^TXPOWER?` | 3s | 4 | 12s | — |
  | `AT^NTXPOWER?` | 3s | 4 | 12s | — |
  | `AT^NDISSTATQRY?` | 2s | 4 | 8s | ✅ |
  | `AT+CGACT?` | 2s | 4 | 8s | ✅ |
  | `AT+CGPADDR` | 2s | 4 | 8s | ✅ |
  | `AT^DHCP?` | 2s | 4 | 8s | — |
  | `AT^DHCPV6?` | 2s | 4 | 8s | — |
  | `AT^IPV6CAP?` | 2s | 4 | 8s | — |
  | `AT^DSFLOWQRY` | 2s | 4 | 8s | ✅ |
  | `AT^CHIPTEMP?` | 5s | 3 | 15s | ✅ |
  | `AT^SIMSQ?` | 30s | 2 | 60s | ✅ |
  | `AT+CNUM?` | 30s | 2 | 60s | — |
- 当最后一个 WS 客户端断开（`clients == 0`）后，`warm` 变为 `false`，不再刷新 8 个核心键的 `last_read`；它们会在各自活跃窗口到期后停止后台周期刷新，但**已有非空缓存值仍保留在 `values` 中**（直到被其他读取更新或模组断连清空）。
- 模组未连接时后台缓存刷新跳过（并触发清空）；长命令（如扫频）或短信租约生效期间后台刷新也会避让跳过并沿用旧缓存，因此 `values` 在忙时可能保持上一轮的值。
- 需要任意其他 AT 查询或强制实时结果时，直接调用 `at` / `batch` RPC（非白名单或缓存未命中/抓取失败会走 live AT 通道；`at` 的白名单缓存策略见 §7.2）。

### 5.2 状态增量（`DELTA` 载荷）

对应 Rust `DeltaPayload`：未变化的字段通过 `skip_serializing_if` **直接不输出**（不是输出 `null`）。示例：

```json
{
  "connected": true,
  "event_seq": 43,
  "values": {
    "AT^HCSQ?": "\"LTE\",45,180,25\r\nOK",
    "AT+CSQ?": null
  },
  "updated_at_ms": 1765789201000
}
```

| 字段 | JSON 类型 | 省略 / 取值语义 |
| :--- | :--- | :--- |
| `connected` | bool（可省略） | 仅在与旧值不同时出现，表示新连接状态 |
| `event_seq` | u64（可省略） | 仅在变化时出现，表示新事件序号 |
| `values` | object（可省略） | **为空 map 时整个 `values` 键省略**；非空时值为字符串表示新增/更新，值为 JSON `null` 表示该键已从缓存删除（例如断连 `cache.clear()`） |
| `usage` | object \| null（可省略） | 未变化时**省略该键**；变化时为新的 `UsageState` 对象。`DeltaPayload` 协议支持 `Some(None)` → `null`，但生产 `ws_state` 恒为 `Some(UsageState)`，所以线上不会出现 `usage: null`；客户端仍建议兼容 `null` |
| `updated_at_ms` | i64（总是输出） | 本次变化的后端权威时刻（`nettime::now_ms()`） |

### 5.3 RPC 请求（`REQUEST` 载荷）

```json
{
  "id": 1,
  "method": "at",
  "params": { "cmd": "AT+CSQ" }
}
```

服务端将载荷反序列化为 Rust 结构 `RpcRequestPayload`：

- `id`：可选任意 JSON 值（数字、字符串、对象、`null` 等），`#[serde(default)]` 缺省为 `null`，服务端在应答中原样回显。**并发请求的应答顺序不保证与请求顺序一致，客户端必须按 `id` 关联**，不要使用自增 id 复用导致旧响应串线。
- `method`：**必须是 JSON 字符串，且不能为空串**。注意区分两类错误：
  - 字段缺失、`method` 不是字符串（如数字/对象）或整个 JSON 不是对象、JSON 语法错误：serde 结构体反序列化失败，返回 **`-32700`**，`id` 固定回 `null`（即使原 JSON 里有 `id` 也取不到），`message` 以 `请求 JSON 解析失败：` 开头。
  - `method` 是字符串但为空串 `""`：返回 **`-32600`**，`id` 回显请求 `id`，`message` 为 `缺少 method`。
  - `method` 仅为空白字符（如 `" "`）不属于空串，会进入业务分发并因找不到方法返回 `-32601`。
- `params`：可选任意 JSON 值，缺省为 `null`；进入业务分发时非对象一律按空对象 `{}` 处理（不会因 `params` 是数组而单独报参数类型错误，后续按该方法的参数缺失规则报错）。
- 二进制请求帧头中的 `flags` 与 `rev` 服务端均忽略（建议仍按 §4.1 规范填写）。

### 5.4 RPC 应答（`RESPONSE` 载荷）

成功应答（`msg_type = 0x04`、`flags = 0x01`）：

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

失败应答（协议错误与走错误信封的业务错误，统一格式）：

```json
{
  "id": 1,
  "error": {
    "code": -32602,
    "message": "缺少参数 cmd"
  }
}
```

- 应答帧头 `rev`：普通请求与 `ping`/`state` 在生成应答时取 `state.sync.current_rev()`（即**生成应答那一刻**的全局最新 `rev`，不是请求发出时的 `rev`）；显式 `resync` 的应答帧头 `rev` 取所附快照的 `rev`（同一数值）；`subscribe` 应答取所附 `SNAPSHOT` 的 `rev`；`unsubscribe` 应答取生成应答时的 `current_rev()`。`id` 为请求的 `id`。
- 信封互斥：`result` 与 `error` 二选一出现，不会同时存在；`error` 对象只有 `code`（整数）和 `message`（字符串）两个字段。
- **`result` 的内容取决于具体方法，不要假设所有 `result` 都有 `success` 字段**：
  - `ping` → `pong` 字段；`state` → `StatePayload`；`resync` → `resync`/`rev`；`subscribe`/`unsubscribe` → `subscribed`/`rev`；`events`/`logs` → `seq` 等；`usage`/`usage_ctl` → `UsageSnapshot` 直接对象；`qq_qr_poll` 等 → 各自结构。
  - 带 `success` 字段的业务结果（`at`、`batch`、`notify_test`、`qq_qr_start`、`qq_menu` 等）业务失败可能放在 `result` 内（`success:false`），而 `sms` 业务失败统一走外层 `error` 信封（`-32010`），**没有任何 `result.success` 字段**。必须先看外层 `error`，再看具体方法的 `result` 约定。

---

## 6. 版本号（`rev`）、顺序与重同步

### 6.1 `rev` 语义

- `rev` 是 `StateSync` 持有的状态修订号：初始 `0`，每次采集结果与旧状态在 `connected` / `event_seq` / `values` / `usage` 任一字段上存在差异（`diff_state` 返回 `Some`）时推进为 `guard.rev.wrapping_add(1).max(1)`（正常情况下即 +1），并更新 `updated_at_ms` 与预编码快照。内容未变化时不推进 `rev`、不广播 `DELTA`。
- `rev` **只反映 `StateSync` 的状态快照版本**，与 `events` 总线的 `seq` 无关（`event_seq` 变化本身会推进 `rev`，但 RPC 请求完成、`at` 返回、日志增加都不会推进 `rev`）。
- 所有 `DELTA` 帧由 `StateSync` 在更新锁释放前生成并预编码为 `bytes::Bytes`（通过 `broadcast` 共享），再按到达各连接广播分支的先后顺序入队；同一连接的广播消费分支保证按 `rev` 递增顺序 `try_send`（`DeltaGate` 还会过滤 `rev <= last_sent_rev` 的旧帧）。

### 6.2 客户端处理规则

1. **建连首帧**（仅推送开启时）：默认（URL 无 `push=0` 等参数）升级成功后，服务端先调用 `state.sync.subscribe()` 订阅广播，再发送一张 `flags = 0x03`（`FLAG_JSON | FLAG_RESYNC`）的 `SNAPSHOT` 首帧——它在 `handle_socket` 启动时第一个入队，通常最先到达；客户端最稳妥的做法仍是收到任何 `SNAPSHOT` 都按全量覆盖处理。**若 URL 带 `push=0`（或 `false`/`off`/`no`）**：服务端不发送首帧 `SNAPSHOT`，也不会主动推送 `DELTA`，连接上的第一帧通常是业务 `RESPONSE`（见 §6.4）。
2. 收到 `SNAPSHOT`：**无条件用载荷替换本地全量状态**，设置 `local_rev = frame.rev`（它是重同步帧，可直接消除本地与服务的任何偏差）。
3. 收到 `DELTA`：
   - `frame.rev <= local_rev`：重复、过期或在重同步边界内已覆盖的帧，**直接忽略**；
   - `frame.rev == local_rev + 1`：按 §5.2 应用增量（只覆盖出现的字段，`values` 中值为 `null` 的键执行删除），随后更新 `local_rev = frame.rev` 与 `state.updated_at_ms`；
   - `frame.rev > local_rev + 1`：检测到版本缺口（例如客户端自己丢包、跳过了帧或处理异常），不要继续盲目应用后续 Delta，发送显式 `resync` 请求（或断开重连）等待 `SNAPSHOT`。
4. 客户端可随时发送 `{"id":..., "method":"resync"}`：
   - 服务端在**连接读循环中同步处理**（早于 16 并发信号量检查，不受在途数限制，也不走 120s `ws_call` 超时）；
   - 先按顺序 `send_binary` 入队一张当前最新状态的 `SNAPSHOT`（`flags = 0x03`），再入队 `RESPONSE`，载荷为 `{"id":<请求id>,"result":{"resync":true,"rev":<snapshot_rev>}}`（该应答帧头 `rev` 同样为 `snapshot_rev`）；
   - **v2.4.0 起同步门控**：快照成功 `send_binary` 入队后会调用 `gate.mark_resynced(rev)`——清除 `resync_pending` 并把 `last_sent_rev` 对齐到快照 `rev`（避免显式 `resync` 后后台又重复补发一张重同步快照）。重同步前已排在快照前面的旧 `DELTA` 仍在队列 FIFO 中先于快照发出，按 `frame.rev <= local_rev` 忽略即可；队列中快照之后只会有 `rev > snapshot_rev` 的新增量。

### 6.3 背压、丢弃与重同步实现

服务端每个连接有独立的容量 64 `mpsc` 出站队列，`handle_socket` 的 `tokio::select!` 同时处理广播接收、50ms 重同步 tick 与客户端入站消息：

- 收到 `DELTA` 广播：经 `DeltaGate.delta_allowed`（`resync_pending` 时丢弃并计数；`rev <= last_sent_rev` 时丢弃）后调用 `tx.try_send`。
  - `try_send` 成功：`gate.mark_sent(rev)` 推进已入队版本号（注意：标记发生在**入队**而非客户端实际收妥时）。
  - `Full`：调用 `gate.mark_overflow()`，置 `resync_pending = true` 并计入 `dropped`。
  - `Closed`：退出连接循环。
- 广播 `brx.recv()` 返回 `Err(Lagged(n))`：调用 `gate.mark_lagged(n)`，同样置 `resync_pending = true` 并累计丢失帧数，同时记录一条 `warn` 日志（`dropped=n`）。
- `resync_pending` 期间到达的所有 `DELTA` 都被丢弃（只计数）。`select!` 中的 50ms 周期分支（条件含 `push_enabled`）在队列有空位时 `try_send` 一张最新 `SNAPSHOT`（带 `FLAG_RESYNC`）：
  - 成功：调用 `gate.mark_resynced(rev)` 清除 `resync_pending` 并把 `last_rev` 推进到该快照 `rev`，之后恢复正常 `DELTA` 转发；
  - `Full`：继续等下一次 tick 重试，不会为慢客户端无限堆积内存。
- 当连接处于纯 RPC / 退订状态（`push_enabled == false`）时：广播接收分支收到后立即 `continue`（不入队、也不推进/溢出 `gate`），50ms 重同步补发分支因 `push_enabled` 条件不满足而跳过；只有客户端显式调用 `resync` 或 `subscribe` 才会单发快照。
- 队列中尚未被读写的消息与写出端之间隔着独占 writer 任务：单次 `sink.send` 有 10 秒超时，写不动即断开连接，避免单个慢客户端拖垮全局广播。状态载荷与增量帧在 `StateSync` 中只序列化一次为共享 `Bytes`（`resync` 帧与初始帧只重拼 10 字节头），不在每个连接重复序列化 JSON。

### 6.4 纯 RPC 模式（`?push=0`）与动态订阅开关（v2.4.0 新增）

适合只调 RPC 方法、不想处理 `SNAPSHOT`/`DELTA` 穿插帧的脚本客户端：

- **URL 参数**：`ws://<host>:<port>/ws?push=0`（`push` 值去空白转小写后为 `0`、`false`、`off`、`no` 之一即视为关闭初始推送；其他值或缺省均为开启）。若同时需要 `token` 鉴权，写成 `/ws?token=<编码后的令牌>&push=0`（顺序不限）。注意 `push=0` 连接仍计入 `clients` 并发连接数，`collect_loop` 的 `warm` 判断仍按连接数 >0 预热核心 8 键。
- **运行中切换**：在连接上直接发送普通 `REQUEST` 帧调用连接级方法 `unsubscribe` 或 `subscribe`（与 `resync` 一样在连接读循环同步执行，不占 16 信号量、不走 120s 业务超时）：
  1. `unsubscribe`：立即把 `push_enabled` 置 `false`，然后回复 `RESPONSE`（`result: {"subscribed":false,"rev":<当前rev>}`）。收到该应答后，服务端不会再主动发送 `DELTA`。
  2. `subscribe`：立即把 `push_enabled` 置 `true`，**先 `send_binary` 一张最新 `SNAPSHOT`（`flags = 0x03`）并调用 `gate.mark_resynced(rev)`，再回复 `RESPONSE`**（`result: {"subscribed":true,"rev":<快照rev>}`）。因此重新开启推送的客户端一定先拿到全量对齐快照，不会因退订期间漏掉的增量而出现版本缺口。
  - 注意 `subscribe` 的快照、`RESPONSE` 与之前已入队帧之间共享同一 64 容量队列，发送快照时队列若持续满超过 5 秒，`send_binary` 会超时放弃该快照，但随后仍会发 `RESPONSE`（与显式 `resync` 的既有队列语义一致）。极端满队列场景下若发现收到 `subscribed:true` 却没收到对应快照，可再发一次 `resync` 或 `subscribe`。
- 这两个方法都不改变其他连接；服务端重启后默认回到 URL `push` 参数指定的状态。

---

## 7. 统一 RPC 方法

外部 WS 除 5 个连接级方法（`ping`、`state`、`resync`、`subscribe`、`unsubscribe`）外，业务方法调用链为 `dispatch_ws_call` → `handle_method`。因此**业务方法全集就是 `handle_method` 中的 18 个分支**，多传或改调 ucode 独有方法会返回 `-32601`。以下参数与返回均以 WS 直调后端的行为为准。

### 7.1 连接级控制方法

| 方法 | `params` | `result` | 备注 |
| :--- | :--- | :--- | :--- |
| `ping` | `{}`（忽略） | `{"pong":true,"protocol":1,"server_time_ms":<i64>}` | 应用层存活与后端权威时间检查；占用 1 个在途信号量名额，不受 120s `ws_call` 超时限制 |
| `state` | `{}`（忽略） | 当前缓存的 `StatePayload`（结构与 `SNAPSHOT` 载荷相同） | 返回的是 `StateSync` 内存中最近一次已发布的状态快照，**不是临时重新全量采集的状态**；`updated_at_ms` 为上次状态变化时刻。占用 1 个信号量名额 |
| `resync` | `{}`（忽略） | `{"resync":true,"rev":<u64>}` | 见 §6.2；先收到一张 `FLAG_RESYNC` 的 `SNAPSHOT`，再收到该 `RESPONSE`；同步 `gate.mark_resynced`；不占信号量名额；即使 `push=0`/退订态也可调用 |
| `subscribe` | `{}`（忽略） | `{"subscribed":true,"rev":<u64>}` | 开启本连接推送；先收到一张 `FLAG_RESYNC` 的 `SNAPSHOT`（并同步 `gate.mark_resynced`），再收到该 `RESPONSE`；`rev` 为快照版本；不占信号量名额 |
| `unsubscribe` | `{}`（忽略） | `{"subscribed":false,"rev":<u64>}` | 关闭本连接推送（等价于运行中切到纯 RPC 模式）；只收到该 `RESPONSE`（无前置快照），此后不再主动收 `DELTA`；不占信号量名额 |

### 7.2 业务方法一览与详细参数

| 方法 | 主要参数（WS JSON） | `result` 摘要（未特别说明的成功结构） |
| :--- | :--- | :--- |
| `at` | `cmd`（非空字符串，必填） | `{success, data, error, at_ms, cause?}`；IMEI 拒绝返回不含 `at_ms` 的 `{success:false, cause, code, error}` |
| `batch` | `cmds`: 非空字符串数组（1~32 条） | `{success:true, items:[{...at 结果, cmd}]}`；整批参数非法走 `-32602` |
| `sms` | `action` + 动作参数，见 §7.3 | 动作专属对象（**无 `success` 字段**）；失败统一走 `error` 信封 `-32010` |
| `events` | `since?: u64`（默认 0） | `{seq, events:[...]}`，事件总线增量（最多回看最近 500 条） |
| `logs` | `since?`, `limit?`, `cats?` | `{seq, entries, categories, plugin_file:{enabled, path, max_bytes}}` |
| `usage` | `{}` | 完整 `UsageSnapshot`（12 个字段，含 `now_ts`/`last_ts`） |
| `usage_ctl` | `action` + `day?` / `source?` | 操作后的完整 `UsageSnapshot` 或 `error` 信封 |
| `netrate` | `{}`（`device` 被忽略） | `{success:true, device, rx_bytes, tx_bytes}` 或 `{success:false, device:"", error}` |
| `usb` | `{}` | Linux 上 `{success:true, speed_mbps, product, version}` 或 `{success:false, error}` |
| `task_status` | `id`（非空字符串） | `{id, kind, state, progress, error, result, created_at, started_at, finished_at}` |
| `task_cancel` | `id`（非空字符串） | `{cancelled:true, id}` 或 `error` 信封 |
| `task_list` | `{}` | `{tasks:[...]}`（任务对象字段同 `task_status`，顺序不保证） |
| `notify_test` | `channel?`（缺省 `"qq"`） | `{success:true, channel}` 或 `{success:false, channel, error}`（均在 `result`） |
| `qq_bind_status` | `{}` | `{state, left, target_type, target_id, error}`（`error` 为字符串） |
| `qq_qr_start` | `source?`（默认 `"mt5700d"`） | `{success:true, url, qr:{size, rows}}` 或 `{success:false, error}`（在 `result`） |
| `qq_qr_poll` | `{}` | `{success, state, ...}`（详见下文，均在 `result`） |
| `qq_qr_cancel` | `{}` | `{success:true}`（在 `result`） |
| `qq_menu` | `action?`（默认 `"set"`） | 成功在 `result` 内带 `success:true`；失败 `{success:false, action, error}`（在 `result`） |

#### `at` 与 `batch` 细节

- **`at` 参数校验**：`cmd` 取 `params.cmd` 的字符串值（`as_str`），非字符串或空串一律返回 `-32602` `缺少参数 cmd`；注意 `cmd` 前后空白校验不提前剥离（`cmd.is_empty()` 只看原始字符串长度）。
- **内置伪命令（`run_command` 拦截，不下发模组）**：
  - `AT+CONNECT?`（`trim()` 后匹配）：返回 `success:true, data:"\\+CONNECT: 0\\r\\nOK"`（网络通道）或 `+CONNECT: 1`（串口通道）。
  - `AT+SCHED?`（`SCHED_QUERY_COMMAND`）：返回 `data: "+SCHED: <定时锁频JSON>\\r\\nOK"`（含调度状态 `status`）。
  - `AT+SCHED=<JSON>`（`SCHED_SET_PREFIX`）：解析并校验 `SchedConfigDto` JSON，写 UCI 并热更新调度器；成功返回 `data: "+SCHED: OK\r\nOK"`，JSON 或校验失败返回 `success:false, error:<原因>`。
  - `AT^CELLSCAN` 前缀（大小写按 `trim().to_uppercase().starts_with("AT^CELLSCAN")` 识别）：
    - `AT^CELLSCAN=STATE`：返回 `data: "^CELLSCAN: RUNNING,<行数>\r\nOK"` 或 `^CELLSCAN: IDLE\r\nOK`。
    - `AT^CELLSCAN=ABORT`（忽略大小写）：向模组下发打断串 `abcd`；未在扫频返回 `success:false`。
    - 其他 `AT^CELLSCAN...`：启动后台异步扫频任务（登记进 `TaskManager`，`kind="cellscan"`，超时为 `cellscan_timeout`），立即返回 `data: "^CELLSCAN: STARTED <task_id>\r\nOK"`；已在扫频则返回 `success:false`。扫频进度事件通过 `events` 总线（`type:"cellscan"` 等）获取，也可轮询 `task_status(id=<task_id>)`。
  - 扫频进行中调用其他非扫频 AT：直接返回 `success:false, data:null, error:"正在扫频，模组暂时无法响应其它命令，请先取消扫频", at_ms:<...>`（无 `cause`）。
- **缓存与 live 路径**：
  - `AT^SYSCFGEX...`（原始字符串以此开头）会先做参数引号与末尾空参数规整（`normalize_syscfgex`）。
  - 属于 23 条缓存白名单的指令会先尝试 `StateCache::resolve`：新鲜命中直接返回缓存文本（`success:true, data:<缓存文本>`），不占用串口；长命令进行中若有旧缓存也会返回旧缓存。`resolve` 返回 `None`（非白名单）或 `Err`（抓取失败/未连接等）时都会回退到 live AT 下发。
  - live 路径以 `AtPriority::High` 优先级进入 AT 互斥队列：普通命令应答预算 `COMMAND_TIMEOUT = 2s`、单段含 PDU 的短信提交 `AT+CMGS=...`（`is_single_shot_cmgs`）预算 `SMS_SUBMIT_TIMEOUT = 40s`、排队预算 `QUEUE_WAIT_TIMEOUT = 8s`，外层超时为「排队预算 + 应答预算 + 3s 余量」（普通 13s / CMGS 提交 51s）。
- **普通 `at` 结果字段**（`handle_at_command`）：
  - `success`（bool）、`data`（string 或 `null`，字段恒在）、`error`（string 或 `null`，字段恒在）、`at_ms`（i64，后端 `nettime::now_ms()`）恒在；
  - `cause` **仅在超时时可选出现**（`error` 文案包含「超时」或外层超时兜底时为 `"timeout"`；模组明确回 `ERROR` 时通常不带 `cause` 键，而不是 `cause:null`）。
- **IMEI 写入防护（`AT^PHYNUM=IMEI,<imei>`）**：按 `\r`/`\n` 拆段逐段检查（防止多行拼接绕过），必须是 15 位 ASCII 数字且通过 Luhn 校验；写前还会尝试回读 `AT+CGSN` 比对当前 IMEI（回读失败不拦截）。拒绝结果放在 **`result`** 而非 `error` 信封，字段固定为 `{success:false, cause, code, error}`（**不含 `data` 和 `at_ms`**）：
  - 格式或 Luhn 不通过：`code: -32002`、`cause: "imei-invalid"`、`error: "IMEI 校验失败：<原因>"`；
  - 与当前 IMEI 相同：`code: -32003`、`cause: "imei-unchanged"`、`error: "新 IMEI 与当前 IMEI 相同，无需修改"`。
- **`batch` 细节**：`cmds` 缺失、非数组、空数组返回 `-32602`（`缺少参数 cmds（需为命令数组）`）；超过 32 条返回 `一次最多 32 条命令`。**后端在循环里边校验边顺序执行**：遇到第 k 项是非字符串（`cmds 中存在非字符串项`）或空串（`cmds 中存在空命令`）时，前 `k-1` 条已经执行完！客户端调用前应自行保证全部元素合法，避免半批副作用。执行时逐项复用 `handle_at_command`（含 IMEI 防护与伪命令）并附加 `cmd` 字段；即使部分条目失败，整批 `result.success` 仍为 `true`，单条成败看各项的 `success`。短信批量提交不应使用 `batch`（多步交互请用 `sms` 动作）。

#### `events` 与 `logs` 细节

- **`events`**：`since` 仅接受非负整数（`as_u64()`，负数、字符串、浮点都会回退为默认 `0`）。返回 `{seq, events}`：`seq` 为当前总线最新序号，`events` 为 `seq` 严格大于 `since` 的已缓存事件对象数组（每个对象保留事件源原始字段，通常含 `type`、`data`）。总线环形缓冲上限 **500** 条：若客户端落后超过 500 条，溢出事件会直接缺失且接口不另报丢帧标志，重要状态请结合 `state` / 主动 `at` 查询兜底。
- **`logs`**：
  - `since`（u64，默认 0）与 `limit`（u64，默认 300，最大截断到 **1200**）。
  - `cats` 支持字符串（如 `"sms,at"`）或字符串数组（如 `["sms","at"]`）。未传、空串（含纯空白串）或空数组 → 不做类别过滤；若传了非空内容但解析后没有任何合法类别键，则按「已过滤但零命中」返回空列表，**不会退化成返回全部日志**。WS 直调 JSON 支持数组形式；注意 ubus 通道因 `RPC_METHODS` 把 `cats` 声明为 `STRING`，数组形式经 ubus 传输会被策略丢弃。
  - `categories` 为后端日志类别表，`plugin_file` 为 `{enabled: bool, path: string, max_bytes: u64}`（未开启插件日志文件时 `path` 为空串）。

#### `usage` / `usage_ctl` / `netrate` 细节

- **`usage`** 与 **`usage_ctl`** 成功时返回完整 `UsageSnapshot`（12 个字段）：`UsageState` 的 10 个字段 + `now_ts`（i64，后端当前 epoch 秒）+ `last_ts`（i64，上次采样时刻 epoch 秒）。
- **`usage_ctl` 动作**：
  - `action` 仅认精确字符串 `reset`、`persist_on`、`persist_off`、`set_reset_day`、`set_source`；缺失或未知一律返回 `-32602` 错误信封，消息为 `未知的 usage_ctl 动作: <action>`（区别于 ucode 包装返回的 `{success:false, error}`）。
  - `set_reset_day`：`day` 取非负整数（缺省/非法为 `0`），后端用 `normalize_day` **夹取到 1~31**（`0` 会夹成 `1`，`99` 夹成 `31`），**越界本身不报参数错**；写 UCI（`mt5700d.config.usage_reset_day`）失败才返回 `-32003` 错误信封，message 为底层写入错误文本。
  - `set_source`：`source` 经 `normalize_usage_source(raw.trim())` 归一化——只有精确等于 `"modem"` 才选模组来源，**其他任何值都静默归一化为 `"netdev"`**（不会报非法来源错误）；写 UCI 失败或在 `modem` 来源下状态缓存未初始化时返回 `-32003`。切换后累计总量保留，自动重新建立计数器基线。
  - `reset`：清零当前累计（含落盘状态）并返回新快照。
- **`netrate`**：忽略 `device` 参数，直接调用 `usage.counters()`：按当前 `source`（`netdev` 读 WAN 区域模组物理网卡计数器，或 `modem` 经状态缓存读取 `AT^DSFLOWQRY` 解析 DS 累计值）返回 `{success:true, device, rx_bytes, tx_bytes}`。返回 `None` 时固定返回 `{success:false, device:"", error:"未识别到 WAN 区域网卡，已停止统计（不回退 LAN/br-lan）"}`（注意模组来源取数失败也复用这条固定文案）。

#### `usb`、`task_*`、`notify_test` 与 `qq_*` 细节

- **`usb`**：Linux 下在 `spawn_blocking` 中扫描 `/sys/bus/usb/devices`（按目录名排序保证确定性），跳过根集线器 `idVendor == "1d6b"`，取第一个有非空 `product` 的设备，返回 `speed_mbps`（u64 整数，读取失败为 0）、`product`、`version`（均去首尾空白）。失败对象只有 `success:false` 和 `error`（如 `无法读取 USB 信息`、`未检测到 USB 模组设备`）。
- **`task_status` / `task_cancel` / `task_list`**：
  - 任务对象字段：`id`（string）、`kind`（当前接入任务管理器的只有 `"cellscan"`）、`state`（`pending` / `running` / `completed` / `failed` / `cancelled` / `timeout`）、`progress`（u8 整数）、`error`（string 或 `null`）、`result`（string 或 `null`）、`created_at`（i64 epoch 毫秒）、`started_at` / `finished_at`（i64 或 `null`）。
  - `id` 缺失、非字符串或空串 → `-32602` `缺少参数 id`。
  - `task_status` 查不到 id → `-32002` `任务不存在: <id>`。
  - `task_cancel` 只有在任务处于 `pending` / `running` 时成功置为 `cancelled` 并返回 `{cancelled:true, id}`；**任务不存在或已处于终态（completed/failed/cancelled/timeout）都会返回 `-32002` 且消息统一写成 `任务不存在: <id>`**。取消是协作式的（触发 CancellationToken）。
  - 后台每 60 秒清理一次「结束超过 3600 秒」的任务记录；清理后再查也会得到 `-32002`。
- **`notify_test`**：
  - `channel` 缺省或非字符串默认取 `"qq"`（不像 ucode 层会强制报错 `缺少参数 channel`）。所有结果都放在 `result` 中，通过 `result.success` 判断。
  - `"qq"` / `"wechat"`：走通道连通性测试（固定测试文案；QQ 检查启用/凭据/目标 ID，企业微信检查开关与 WebHook）。
  - `"sms"` / `"call"`：走完整事件推送链路合成测试（检查自动推送总开关、对应类型开关、至少一个已启用通道等；绕过频率/时段门控直发）。
  - `"signal"` / `"memory_full"`：明确不支持伪造测试推送，返回 `{success:false, channel, error:"…不支持测试推送…"}`。
  - 其他字符串：`notify_test` 返回 `{success:false, channel, error:"未知通道: <channel>"}`。
- **QQ 相关**：
  - `qq_bind_status`：`state` 为 `idle` / `waiting` / `success` / `failed`（空状态回退 `"idle"`）；`left` 仅在 `waiting` 时按 `600` 秒窗口（`BIND_WINDOW_SECS = 600`）减去已耗时计算剩余秒数，其余状态为 `0`；`target_type` / `target_id` 未绑定时为空串，`error` 为字符串。
  - `qq_qr_start`：`source` 在 WS 通道**原样传入后端**（缺省 `"mt5700d"`；没有 ucode 层的 `[A-Za-z0-9._-]{1,32}` 预过滤，后端内部会对 URL 参数编码）。成功返回 `{success:true, url, qr:{size, rows}}`（`qr` 为 ASCII 二维码行列信息，不是 PNG 图片），失败 `{success:false, error}`。
  - `qq_qr_poll`：均在 `result` 返回（不产 `error` 信封）：

    | 场景 | `result` 结构 |
    | :--- | :--- |
    | 扫码完成 | `{success:true, state:"success", app_id, target_id:<openid>, saved:bool, save_error:string}`（首次完成才落盘并热替换 QQ 通道，重复轮询不带新 secret；`saved:false` 时原因见 `save_error`） |
    | 等待扫码 | `{success:true, state:"pending"}` |
    | 二维码过期 | `{success:true, state:"expired", hint:"二维码已过期，请重新生成"}` |
    | 未开始或已取消 | `{success:true, state:"idle"}` |
    | 终态失败（应答残缺/解密失败） | `{success:false, state:"failed", retryable:false, error}`（调用方应立即停止轮询，重新 `qq_qr_start`） |
    | 传输/网络层错误 | `{success:false, state:"failed", retryable:true, error}`（会话仍是 pending，可退避后重试轮询） |

  - `qq_qr_cancel`：仅清理内存会话态（后端未完成的外部任务自行过期），返回 `{success:true}`。
  - `qq_menu`：`action` 缺省 `"set"`；匹配前 `trim()`，只认 `set`（覆盖默认菜单）和 `get`（读取当前菜单）。成功：`set` 返回 `{success:true, action:"set", version}`，`get` 返回 `{success:true, action:"get", menu}`；失败（含 QQ 通道未启用、未知 `action`）返回 `{success:false, action:<原始传入action>, error}`，同样位于 `result` 内。

### 7.3 `sms` 动作详解

调用形式：`{"id":..., "method":"sms", "params":{"action":"<动作>", ...动作参数}}`。

通用规则：

- **`sms` 所有业务失败都通过外层 `error` 信封返回，`code` 固定为 `-32010`**（`{"id":...,"error":{"code":-32010,"message":"<具体原因>"}}`）。`handle_sms` **从不返回 `{success:false, ...}`，成功结果对象也不含 `success` 字段**。
- 缺失 `action` 或非字符串时 `action` 取空串 `""`，落入未知分支返回 `-32010`，`message` 为 `未知短信动作: `（或 `未知短信动作: <传入值>`），而不是 `-32602`。
- 除会话租约与本地归档外，以下「模组操作」动作都在后端作为一次完整短信事务执行（全程独占 AT 通道、高优先级，不被普通后台轮询插入），**不使用状态缓存**。
- 下文出现的 `storage` 对象结构统一为 `{used: u64, total: u64, mem1: string, mem2: string, mem3: string}` 或 `null`（未获取到容量时）。

#### A. 会话租约（控制后台轮询暂停，不占 AT 事务）

| `action` | 参数 | `result` 结构 | 说明 |
| :--- | :--- | :--- | :--- |
| `session_open` | `ttl_ms?: u64` | `{session_id: u64, ttl_ms: u64}` | 默认租期 `30000` ms（`SMS_MODE_LEASE`）。后端实际租期会按 `.max(5000)` 保证**最少 5 秒**；但返回的 `ttl_ms` 字段是入参原值（未传时为 `30000`），传入小于 5000 的值时返回字段不会反映钳制后的值 |
| `session_renew` | `session_id?: u64`、`ttl_ms?: u64` | `{renewed: bool, sessions: u64}` | `session_id` 非 u64 时按 `0` 处理；`renewed` 表示是否续租成功（id 不存在时 `false`）；`sessions` 为当前活跃会话数 |
| `session_release` | `session_id?: u64` | `{released: true, sessions: u64}` | 释放指定租约（无论原 id 是否存在都返回 `released:true`），`sessions` 为释放后的会话数 |

> 短信租约失效/释放后后台轮询恢复；`atclient` 侧对短信模式租约同样设有 30s 兜底清扫，外部客户端异常断开 WS 后租约也会到期自动失效（后端不会因为你断开一条 WS 连接而主动替你逐个释放租约，所以短租约 + 定期 renew 或结束时显式 release 最稳妥）。

#### B. 本地短信归档（文件读写，`spawn_blocking` 执行，**不占 AT 通道**）

若本地归档未注入（正常 `main.rs` 已注入默认归档，异常裁剪环境下才可能为 `None`），三个动作都返回 `-32010`（`短信本地归档未启用`）。

- **`store_stats`**：无额外参数。
  返回 `{dir, totalBytes, maxBytes, conversations:[{number, count, bytes, updatedAtMs, lastContent}]}`。
- **`store_read`**：需要 `number`（非空字符串；缺失或空串返回 `-32010` `缺少参数 number`）。
  返回 `{entries:[{fingerprint, direction, number, content, time, timeApprox, index, archivedAtMs}]}`（字段名保持驼峰原样）。
- **`store_drop`**：按以下优先级执行删除（阻塞文件 I/O 与重算总量在同一个 `spawn_blocking` 内完成）：

  | 条件 | 删除范围 `scope` | 返回结构与说明 |
  | :--- | :--- | :--- |
  | `all === true`（JSON 布尔） | `"all"` | 清空全部归档：`{scope:"all", dropped:<条数>, freedBytes, totalBytes, maxBytes}` |
  | 非 `all`，且按参数计算出的 `fingerprints` 与 `indices` 都为空，但 `number` 非空 | `"conversation"` | 删除该号码整个会话：`{scope:"conversation", dropped:1, freedBytes, totalBytes, maxBytes}` |
  | 非 `all`，且 `items` 指纹或 `indices` 非空 | `"records"` | 按选中记录删除：`{scope:"records", dropped:<移除条数>, touched:<触及会话数>, totalBytes, maxBytes}`（注意此分支**没有 `freedBytes`**） |
  | 非 `all`、无 `items`/`indices` 命中线索且 `number` 为空 | — | 返回 `-32010`：`缺少参数：需要 number，或 all=true` |

  `items` 元素结构：`{direction: string, content: string, time?: string, number?: string}`（`number` 缺省回退外层 `number` 参数；指纹由后端按 `方向|号码|时间|正文` 计算，客户端**不要自己传 `fingerprint` 字段**）。`indices` 为非负整数数组（非整数项会被 `filter_map` 过滤）。

#### C. 模组短信操作（实时 AT、独占短信事务）

| `action` | 参数（缺省行为） | 成功 `result` 结构 |
| :--- | :--- | :--- |
| `list` | 无 | `{entries:[{index, stat, direction, number, content, time, timeApprox, concat, error}], fetchedAt, totalLines, storage}`；`index` 为 u32 或 `null`（头行槽位解析失败时）；`time` 为 string 或 `null`；`concat` 为 `null` 或 `{reference:u32, partsCount:u32, partNumber:u32}`；`error` 为单条解析错误原因（string 或 `null`）；`fetchedAt` 为后端抓取时刻（epoch ms） |
| `send` | `destination`（string，默认 `""`）、`message`（string，默认 `""`）、`smsc?`（string）、`dedup_key?`（string） | `{outcome, encoding, message, parts:[{partNumber, partsCount, outcome, detail}], storage}`；`outcome` 为 `"accepted"`（模组 `+CMGS` 明确确认）/ `"rejected"`（模组 ERROR/+CMS/+CME 明确拒绝）/ `"unknown"`（超时或无响应，**不确定是否已发出，切勿盲目重发**）。模组明确拒绝也会作为 `Ok` 结果放进 `result` 返回（`outcome:"rejected"`）；只有 `SmsService::send` 返回 `Err`（如前置号码/SMSC 校验失败、短信事务/存储设置失败）才走外层 `-32010` 错误信封 |
| `delete` | `indices?: u32[]`（非数组/缺省为 `[]`，非整数项过滤） | `{requested, deleted, failed, storage}`；`failed` 为**未删成功的索引号数组**（`Vec<u32>`，不是计数）。**注意：`mem` 参数在后端 WS `handle_sms` 的 `delete` 分支完全不被读取**，删除目标是当前已选存储区中的格位序号 |
| `purge` | 无 | `{requested, deleted, errors, storage}`；`errors` 为字符串错误列表（清空全存储区时的失败明细） |
| `capacity` | 无 | `{storage, memFull}`；`memFull` 为布尔值（模组是否上报过存储满且尚未回落） |
| `set_storage` | `mem`（string，默认 `""`） | `{storage}`；设置当前读/写存储区（如 `"ME"`/`"SM"`，具体合法性由 `SmsService` 校验） |
| `get_smsc` | 无 | `{smsc}`（string） |
| `set_smsc` | `smsc`（string，默认 `""`） | `{smsc}` |
| `power` | **`enable` 必须为 JSON 布尔值**（`true`/`false`，数字 `1/0` 或字符串都会被拒）；`smsc?: string` | `{enabled, stepsDone, failedAt, failedDetail, smsc, storage}`；`power` 开关包含短信功能/射频等状态联动，`failedAt`/`failedDetail` 用于反映分步执行未完成的位置（请同时查看 `enabled` 与这些字段，不要只看 RPC 无 `error`） |
| `set_ims` | **`enable` 必须为 JSON 布尔值** | `{enabled: bool}` |
| `get_ims` | 无 | `{enabled: bool}` |

- `power` 与 `set_ims` 对 `enable` 使用严格的 `params.get("enable").and_then(|v| v.as_bool())`：未传、传字符串 `"true"`/`"1"` 或整数 `1` 都会立即返回 `-32010` 错误信封，message 为 `enable 必须为布尔值（true/false）`（**不要照搬 LuCI ucode 层 `getBool` 接受字符串/数字的习惯**）。
- `power` 的分步执行未全部完成信息体现在正常 `result` 的 `failedAt` / `failedDetail` / `enabled` 中（`failedAt`/`failedDetail` 失败时有值，后端还会 best-effort 补回射频状态），开启与关闭走的步骤不同（关闭只关 IMS `AT^IMSSWITCH=0,0,0`，不动射频/CEUS/短信内容）；只有参数/SMSC 前置校验失败、无法进入短信事务等 `Err` 才走外层 `-32010` 错误信封。

### 7.4 错误码总表（WS 通道）

以下仅指二进制 `RESPONSE` 帧的 `error` 信封（`code` 为 i32 整数）。HTTP 握手阶段的 `400` / `401` / `404` / `503` 发生在 WebSocket 建立之前，不是 `RESPONSE` 帧。

| 错误码 | 产生位置与精确触发条件 | `message` 特征 | `id` 回显 |
| :---: | :--- | :--- | :--- |
| `-32700` | JSON 语法错误；载荷不是 JSON 对象；缺少 `method`；`method` 非字符串 | `请求 JSON 解析失败：<serde 错误>` | 恒为 `null` |
| `-32600` | ① 二进制帧短于 10 字节；② 二进制帧 `msg_type != 0x03`；③ `method == ""` | ① `帧长度不足：N < 10 字节固定头`；② `不支持的客户端消息类型：0xXX（仅接受 REQUEST）`；③ `缺少 method` | ①② 为 `null`；③ 为请求 `id` |
| `-32601` | 业务分发未知方法（WS 18 个业务方法与 `ping`/`state` 之外） | `未知方法: <method>` | 请求 `id` |
| `-32602` | 业务参数缺失或类型/数量不符：`at` 缺/空 `cmd`；`batch` 的 `cmds` 缺失/非数组/空/超 32/含非字符串或空串；`task_status`/`task_cancel` 的 `id` 缺失/非字符串/空串；未知 `usage_ctl` `action` | `缺少参数 cmd` 等（见 §7.2 各分支原文） | 请求 `id` |
| `-32603` | 内部序列化失败兜底（仅 `state` 方法把 `StatePayload` 转 JSON `Value` 失败的分支；正常几乎不可达） | `状态序列化失败：<原因>` | 请求 `id` |
| `-32000` | ① 单连接在途业务请求超过 16 个（信号量 `try_acquire_owned` 失败）；② 业务方法执行超过 120 秒 | ① `并发请求已达上限（16），请稍后重试`；② `请求超时（120s）` | 请求 `id` |
| `-32001` | `ubus_auth_key` 认证失败专用码（仅 ubus `dispatch_call` / 测试回环通道产生） | `认证失败` | **WS 通道不会返回此码**：WS 握手已用 `websocket_auth_key` 拦截，分发又不走 `authorize` |
| `-32002` | `task_status` 任务不存在；`task_cancel` 任务不存在或已处终态 | `任务不存在: <id>` | 请求 `id` |
| `-32003` | `usage_ctl` 的 `set_reset_day` 写 UCI 失败、`set_source` 写 UCI 失败或缓存未初始化 | 底层错误文本 | 请求 `id` |
| `-32010` | `sms` 动作全部失败（参数校验、归档 I/O、模组 AT 失败、未知 `action`、非布尔 `enable` 等） | 各动作具体错误文本 | 请求 `id` |

> **不在 `RESPONSE.error` 中的常见业务失败**（客户端必须额外检查 `result`）：
> - `at` / `batch` 条目的普通 AT 失败：`result.success = false`（附 `error`、`at_ms`，超时附 `cause:"timeout"`）。
> - `at` / `batch` 的 IMEI 拒绝：`result` 内 `{success:false, cause:"imei-invalid"|"imei-unchanged", code:-32002|-32003, error}`（虽然 `code` 字段写了 `-32002`/`-32003`，但它是 `result` 的普通字段，不是错误信封）。
> - `notify_test`、`qq_qr_start`、`qq_qr_poll`、`qq_menu` 的业务失败：都在 `result` 内带 `success:false`（外加各自的 `error` 等字段），**不会转成外层 `error` 信封**。

### 7.5 与 LuCI / ubus 通道的行为差异速查

| 对比项 | 外部 WebSocket（本文档） | 后端 ubus 对象 `mt5700d`（直连 `ubus call`） | LuCI 前端用的 rpcd ucode 对象 `mt5700` |
| :--- | :--- | :--- | :--- |
| 调用入口 | `dispatch_ws_call` → `handle_method` | `dispatch_call` → `authorize` → `handle_method` | `mt5700.uc` 各方法 `call` → ucode 预检/组参 → ubus `mt5700d` |
| 鉴权 | 握手 `websocket_auth_key`（`?token=` 或 `Bearer`） | 每次调用 `params.auth_key` 比对 `ubus_auth_key` | ucode 自动注入 `ubus_auth_key`；LuCI 登录态由 rpcd 会话/ACL 控制 |
| 业务方法数量 | 18 个业务方法 + `ping`/`state`/`resync`/`subscribe`/`unsubscribe` | `RPC_METHODS` 声明的 18 个方法 | ucode 仅导出其中一部分包装方法（不含 `task_status` / `task_cancel` / `task_list` 等直连方法；见 `mt5700.uc` `return { mt5700: {...} }`） |
| 错误呈现 | 参数/内部/SMS 错误为 `error:{code,message}` 信封；IMEI 与部分 QQ/通知失败在 `result` 内 | 后端 `RpcCallError` 被折叠成扁平 `{success:false, cause:"backend-error", code, error}`（ubus STATUS 仍为 OK），无 JSON-RPC `error` 信封 | ucode 预检失败直接返回 `{success:false, error}`；ubus 失败经 `rpcCall` 原样透传扁平对象（还可能附加 `cause:"no-reply"` / `"circuit-open"` 等 ucode 侧降级错误） |
| 参数类型容错 | JSON 原类型（如 `power.enable` 严格布尔，`session_id` 必须整数） | 受 `RPC_METHODS` blob 类型声明约束（声明 `STRING` 的字段传数组会被 ubus 策略丢弃/拒绝） | ucode 用 `getStr`/`getBool`/`int` 做宽松转换（例如 `enable` 字符串/数字都尝试转换），并提前补齐默认值（如 `qq_qr_start.source` 过滤非法字符） |
| `netrate` | 总是转发后端 `usage.counters()`（受 `usage_source` 影响，忽略 `device`） | 同左（转发后端） | `netdev` 来源时由 ucode 自己直接读 WAN sysfs（会校验显式 `device` 参数），仅 `modem` 来源转发后端 |
| 超时预算 | 业务统一 `120s`（WS 外层；`ping`/`state`/`resync`/`subscribe`/`unsubscribe` 除外） | `sms` 72s、`batch` 18s、其余 15s | 由 ubus 后端预算与 rpcd/ucode 调用链决定，前端另有页面侧超时/熔断 |

---

## 8. 客户端示例

### 8.1 Node.js（`ws`）

下面示例使用 `Authorization: Bearer` 请求头鉴权（避免 token 出现在 URL），演示标准二进制 `REQUEST` 帧、按 `id` 关联并发响应、快照覆盖与 Delta 连续应用：

```js
const WebSocket = require('ws');

const TOKEN = process.env.MT5700_WS_TOKEN || '';
const ws = new WebSocket('ws://127.0.0.1:6767/ws', {
  headers: TOKEN ? { Authorization: `Bearer ${TOKEN}` } : {},
});

const MSG_SNAPSHOT = 0x01, MSG_DELTA = 0x02, MSG_REQUEST = 0x03, MSG_RESPONSE = 0x04;
const FLAG_JSON = 0x01;

function encodeRequest(id, method, params = {}, rev = 0) {
  const body = Buffer.from(JSON.stringify({ id, method, params }), 'utf8');
  const head = Buffer.alloc(10);
  head.writeUInt8(MSG_REQUEST, 0);
  head.writeUInt8(FLAG_JSON, 1);
  head.writeBigUInt64BE(BigInt(rev), 2);
  return Buffer.concat([head, body]);
}

function decodeFrame(buf) {
  if (buf.length < 10) throw new Error(`binary frame too short: ${buf.length}`);
  return {
    msgType: buf.readUInt8(0),
    flags: buf.readUInt8(1),
    rev: Number(buf.readBigUInt64BE(2)), // 若 rev 超 2^53 可改用 BigInt 处理
    payload: JSON.parse(buf.subarray(10).toString('utf8')),
  };
}

let localRev = 0;
let state = null;
let nextId = 1;
const pending = new Map();

function call(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    ws.send(encodeRequest(id, method, params, localRev), (err) => {
      if (err) {
        pending.delete(id);
        reject(err);
      }
    });
  });
}

function applySnapshot(payload, rev) {
  state = payload;
  localRev = rev;
}

function applyDelta(d, rev) {
  if ('connected' in d) state.connected = d.connected;
  if ('event_seq' in d) state.event_seq = d.event_seq;
  if ('usage' in d) state.usage = d.usage;
  if (d.values) {
    for (const [k, v] of Object.entries(d.values)) {
      if (v === null) delete state.values[k];
      else state.values[k] = v;
    }
  }
  if ('updated_at_ms' in d) state.updated_at_ms = d.updated_at_ms;
  localRev = rev;
}

ws.on('open', async () => {
  try {
    // 建连后可直接并发发送请求；状态帧与 RESPONSE 可能交错到达
    const [pong, csq] = await Promise.all([
      call('ping'),
      call('at', { cmd: 'AT+CSQ' }),
    ]);
    console.log('ping =>', pong);
    console.log('at =>', csq);
  } catch (e) {
    console.error(e);
  }
});

ws.on('message', (data, isBinary) => {
  if (!isBinary) return; // 服务端应用帧恒为二进制
  const buf = Buffer.isBuffer(data) ? data : Buffer.from(data);
  const frame = decodeFrame(buf);

  if (frame.msgType === MSG_SNAPSHOT) {
    applySnapshot(frame.payload, frame.rev);
    console.log('snapshot rev=', localRev, 'resync=', !!(frame.flags & 0x02));
  } else if (frame.msgType === MSG_DELTA) {
    if (!state || frame.rev <= localRev) return;
    if (frame.rev !== localRev + 1) {
      // 检测到缺口：显式 resync（返回的 SNAPSHOT 会覆盖状态）
      call('resync').catch(console.error);
      return;
    }
    applyDelta(frame.payload, frame.rev);
  } else if (frame.msgType === MSG_RESPONSE) {
    const p = pending.get(frame.payload.id);
    if (!p) return;
    pending.delete(frame.payload.id);
    if (frame.payload.error) p.reject(Object.assign(new Error(frame.payload.error.message), frame.payload.error));
    else p.resolve(frame.payload.result); // 业务是否成功还需按方法检查 result.success / sms 已走 error 信封
  }
});

ws.on('close', () => {
  for (const p of pending.values()) p.reject(new Error('WebSocket closed'));
  pending.clear();
});
```

> 上面示例未给 `call` 加客户端超时。生产环境建议给每个 `call` 加约 **130 秒**超时（大于服务端 120s 业务超时 + 5s 入队余量），避免极端慢队列下应答被服务端放弃入队后 Promise 永久悬挂；超时后清理 `pending` 并视情况重连。

### 8.2 Python（`websockets`）

注意服务端会主动穿插推送 `SNAPSHOT` / `DELTA`，因此收到二进制帧后**不能假定下一条一定是你的 `RESPONSE`**，应按 `msg_type` 与 `id` 过滤：

```python
import asyncio
import json
import os
import struct
import websockets

HEADER = struct.Struct(">BBQ")  # msg_type, flags, rev（大端）
MSG_SNAPSHOT, MSG_DELTA, MSG_REQUEST, MSG_RESPONSE = 1, 2, 3, 4

def encode_request(req_id, method, params=None, rev=0):
    body = json.dumps({"id": req_id, "method": method, "params": params or {}},
                      ensure_ascii=False).encode("utf-8")
    return HEADER.pack(MSG_REQUEST, 0x01, rev) + body

def decode(raw: bytes):
    msg_type, flags, rev = HEADER.unpack_from(raw, 0)
    return msg_type, flags, rev, json.loads(raw[HEADER.size:].decode("utf-8"))

async def wait_response(ws, req_id):
    while True:
        raw = await ws.recv()
        if isinstance(raw, str):
            continue  # 服务端不会发文本响应，防御性跳过
        msg_type, flags, rev, payload = decode(raw)
        if msg_type == MSG_SNAPSHOT:
            # 全量覆盖本地状态；生产代码在此更新 local_rev 与本地 state
            print("snapshot rev =", rev)
        elif msg_type == MSG_DELTA:
            # 生产代码在此按 local_rev / local_rev + 1 规则应用增量
            pass
        elif msg_type == MSG_RESPONSE and payload.get("id") == req_id:
            return payload

async def main():
    token = os.environ.get("MT5700_WS_TOKEN", "")
    uri = "ws://127.0.0.1:6767/ws" + (f"?token={token}" if token else "")
    async with websockets.connect(uri, max_size=256 * 1024, open_timeout=10) as ws:
        # 等待首帧快照（若期间收到其他二进制帧可一并按 msg_type 处理）
        while True:
            raw = await ws.recv()
            if not isinstance(raw, str):
                msg_type, _, rev, payload = decode(raw)
                if msg_type == MSG_SNAPSHOT:
                    print("initial snapshot rev =", rev)
                    break

        await ws.send(encode_request(1, "ping", {}, rev))
        resp = await wait_response(ws, 1)
        print("ping response:", resp)

        await ws.send(encode_request(2, "at", {"cmd": "AT+CSQ"}, rev))
        resp = await wait_response(ws, 2)
        print("at response:", resp.get("result") or resp.get("error"))

asyncio.run(main())
```

若使用 `websockets` 的同步客户端或希望用请求头传令牌，可把令牌放在连接请求头 `Authorization: Bearer <auth_key>`（不同 `websockets` 主版本参数名为 `additional_headers` 或 `extra_headers`），效果与 `?token=` 相同（注意不要同时提供错误的 `token` 查询参数）。

### 8.3 健康检查与排障

```sh
# 本机健康检查与模组摘要（无需鉴权，完整字段说明见 §2.2）
curl -s http://127.0.0.1:6767/healthz
# {"clients":0,"modem":{"connected":true,"network":{"band":78,"band_label":"n78","carriers":[...],"dl_bw_mhz":100.0,"dl_freq_mhz":3540.0,"rat":"NR"},...},"ok":true,"protocol":1,"rev":3,"service":"mt5700d.ws-rpc"}

# 只看信号、频段、温度和 SIM 是否就绪（OpenWrt 若装有 jq）
curl -s http://127.0.0.1:6767/healthz | jq '{connected: .modem.connected, signal: .modem.signal, band: .modem.network.band_label, temp: .modem.temperature_c, sim: .modem.sim.label}' 

# 检查监听绑定地址与端口（scope=local 应只看到 127.0.0.1:6767）
netstat -ltnp 2>/dev/null | grep 6767 || ss -ltnp | grep 6767

# 查看 RPC 分类日志（鉴权拒绝、连接数满、广播滞后、WS 启动/停止都在此分类）
logread -e mt5700d
```

常见现象对照：

| 现象 | 优先排查原因 |
| :--- | :--- |
| 连接返回 `401` | `websocket_auth_key` 已配置但客户端没带令牌、令牌不一致，或 URL 里多余/错误的 `?token=` 覆盖了正确的 `Authorization` 头 |
| 连接返回 `403`（`forbidden origin`） | 请求携带了不在可信白名单的浏览器 `Origin` 头：非 `http(s)`（含 `null`）、域名/DNS 重绑定、与 `Host` 主机不一致，或虽同主机 IP 但既非同源端口、也不属于 uhttpd LuCI 监听端口（如 `127.0.0.1:3000`）；网页脚本请从 LuCI 页面或同源入口接入，非浏览器客户端省略自定义 `Origin` 头 |
| 连接返回 `503` | 当前已有 32 个 WS 连接（含正在升级的连接）；v2.4.0 起超过 90 秒无任何入站帧（含 Pong）的静默连接会被自动回收，若仍频繁满员请检查是否有客户端绕过代理循环重连或持有 32 个空闲长连接 |
| `/healthz` 的 `modem` 部分字段为 `null` | 模组未连接（看 `modem.connected`）、缓存尚未拉到首轮数据（无 WS 订阅时 `/healthz` 10s 节流激活缓存，冷态首次查询后可隔几秒再查），或该指标原始值为 `255`/`0` 频率/无效温度哨兵 |
| 长时间不读写后 WS 被断开 | v2.4.0 起服务端有 90 秒静默超时：请确保客户端库自动回协议 `Pong`（`websockets`/tungstenite 默认支持），或定期收发业务 `ping` / 协议 Ping |
| 连上后只收到 `SNAPSHOT`、状态很久不变 | 属正常现象：只有 `connected`/`event_seq`/`values`/`usage` 发生变化才推进 `rev`；模组离线或短信事务占用期间缓存刷新会跳过，旧值保持不变 |
| 业务返回 `-32000` | 单连接在途超过 16 条，或单业务调用超过 120 秒（扫频请用 `AT^CELLSCAN` 异步伪命令而非长轮询等待）；降低并发或改用 `task_status` 查询 |
| 手工改 UCI 后端口没变 | 只执行了 `--reload-config`（仅重算 DNS）；需执行 `service mt5700d reload` 重启后端进程 |

---

## 9. 实现说明与代码位置

| 文件 | 职责与对应本文档章节 |
| :--- | :--- |
| `src/rust/src/ws_rpc.rs` | 协议常量与 10 字节帧编解码（`Frame`）、`StatePayload`/`DeltaPayload`/`UsageState` 与 `diff_state`、`StateSync`（`RwLock` + `broadcast` + 预编码 `Bytes` 缓存、`snapshot_with_rev`）、`DeltaGate` 背压/重同步状态机、`WsRpcHandler`（`ws_call`/`ws_state`/`warm_health_cache`）与 `ws_state` 采集、握手鉴权（`extract_token`/`token_allowed`）/`push` 参数解析/连接数限制/axum 路由、`/healthz` 摘要纯函数解析（`build_modem_health` 等，复用 `temp_ring::parse_chip_temp_max`）与 10s 预热节流、协议 Ping 心跳与 90s 静默连接回收（`SocketOptions`）、连接级 `subscribe`/`unsubscribe` 与 `resync` 门控同步、16 并发信号量/120s 超时、优雅关闭、`tracing` → 统一 logger 桥接（`LoggerBridgeLayer`） |
| `src/rust/src/config.rs` | `WebSocketConfig`（`enabled`/`port`/`scope`/`auth_key`/`scan_timeout`）、`WsRpcScope`（`from_uci` 与 `is_known_uci` 大小写/别名解析、`bind_addr`）、`ws_rpc_*`/`websocket_auth_key`/`ubus_auth_key` UCI 读取与端口回落/告警逻辑 |
| `src/rust/src/main.rs` | `ws_rpc::init_tracing()`、构造 `RpcServer`（使用 `ubus_auth_key`）、`ws_rpc_enabled` 时拉起 `WsRpcServer`（绑定失败仅记日志）、主 `ctx_tx` 关闭信号与 5s 收尾超时内 `service.shutdown()`、启动配置摘要日志 |
| `src/rust/src/rpcserver.rs` | `dispatch_ws_call`（非对象 `params` 归一化为 `{}`、剥离 `auth_key`、直调 `handle_method`、`response_into_result` 提取 `result`/`error`）；`handle_method` 全部 18 个业务分支；`at` 的伪命令/缓存/live 超时/IMEI 防护与 `at_ms` 注入；`handle_sms` 全部 18 个动作；`Hub`/`EventBus`（500 条环形缓冲）；`WARM` 缓存读取辅助方法（`at_connected`/`cache_values`/`warm_cache_value`/`usage_snapshot`/`event_seq`） |
| `src/rust/src/temp_ring.rs` | `parse_chip_temp_max`：从 `AT^CHIPTEMP?` 提取最热有效传感器温度（供 `/healthz` `temperature_c` 复用，并独立用于温度环形缓存共享） |
| `src/rust/src/state.rs`、`src/rust/src/state_cfg.rs` | 23 条缓存白名单与刷新周期/`active` 系数；`activate`（仅标记与空占位，不下发 AT）、`snapshot`（只取非空行条目）、模组断开 `clear` 与后台刷新避让（长命令/短信租约） |
| `src/rust/src/ubus_rpc.rs`、`src/rust/src/system/ubus.rs` | 对照用内部 ubus 通道：对象名 `mt5700d`、`RPC_METHODS` blob 字段类型策略、`ubus_auth_key` 认证入口 `dispatch_call`、15s/18s/72s ubus 调用预算与扁平错误对象映射 |
| `root/usr/share/rpcd/ucode/mt5700.uc` | 对照用 LuCI ucode 代理：导出 rpcd 对象 `mt5700`，读取 `ubus_auth_key` 并注入 ubus 调用，做参数预检/`getBool` 转换/`netrate` 分流——**不在 WS 调用链上** |
| `htdocs/luci-static/resources/mt5700d/config-connection.js` | 「RPC 服务」区块控件：`ubus_auth_key` / `websocket_auth_key`（含 24 字节 base64url 随机生成与「复制」按钮）/ `ws_rpc_enabled` / `ws_rpc_scope` / `ws_rpc_port` 的显隐联动、实时连接示例提示、校验与保存 |
| `htdocs/luci-static/resources/mt5700d/config-drawer.js`、`htdocs/luci-static/resources/view/mt5700d/service.js`、`htdocs/luci-static/resources/mt5700d/rpc.js` | 抽屉保存 `uciSave`（`L.uci.save` + `L.uci.apply`）与 `onSaved` 触发 `reloadService()`（procd service delete + `rc init start` 重启） |
| `root/etc/config/mt5700d`、`root/etc/init.d/mt5700d` | 默认 UCI 值与注释；`start_service`/`stop_service`/`reload_service`、`--kill-old` 清理与 `service_triggers()`（`procd_add_reload_trigger "mt5700d"`） |
| `tests/ws-rpc-config-test.js` | 静态契约门禁：校验默认 UCI、配置页控件与文本、认证解耦正则、协议常量/有界队列/tracing 接线以及本文档关键约定是否齐全 |
| `docs/ws-rpc-api.md` | 本文档 |

技术要点：

- **框架与依赖**：`axum 0.8`（`ws` 特性）+ `tokio` + `futures-util` + `bytes 1` + `tokio-tungstenite 0.29` + `tracing` / `tracing-subscriber`（`registry` 特性）。只引入纯 Rust WS 实现，不配置 TLS 服务端。
- **状态同步与背压**：`tokio::sync::RwLock` 串行保护 `StateInner`（`rev`、全量状态、预编码快照载荷与整帧 `Bytes`）；`broadcast`（容量 256）扇出预编码 `DELTA` 帧；每连接 `mpsc`（容量 64）+ `try_send` + `DeltaGate` 保证溢出/滞后只补发最新 `SNAPSHOT` 而不无限积压。
- **编码与扩展位**：v1 载荷统一使用 `serde_json` 序列化为 UTF-8 JSON 并以 `FLAG_JSON` 标识；固定 10 字节头与 4 种消息类型不变的前提下，保留扩展位用于未来其他二进制载荷编码（当前代码未实现 msgpack/postcard 解析，客户端不要自行发送非 JSON 载荷）。
- **日志桥接**：`init_tracing()` 安装全局 `LoggerBridgeLayer`，只接收 `target` 以 `mt5700d` 开头的 `tracing` 事件，按级别映射到项目 logger 的 `Debug/Info/Warn/Error` 并归入 `logcat::Category::Rpc` 分类；`hyper`/`axum` 内部 target 不会写入业务日志。
- **分配器**：项目未引入 `mimalloc` / `jemalloc` 等自定义分配器，保持系统默认分配器，不额外增加 C 依赖。
- **异步与非阻塞**：监听绑定、握手、`/healthz` 只读摘要与节流缓存激活、状态采集循环、广播扇出、连接级订阅控制、请求并发任务（`JoinSet` + `Semaphore`）与写出全部运行在 Tokio 上；`StateCache::activate` 只写内存标记，AT 刷新由既有 `StateCache::run` 后台任务串行下发。USB sysfs 扫描通过 `tokio::task::spawn_blocking` 移出 reactor 线程；归档 I/O 同样使用 `spawn_blocking`。

---

## 10. 版本变更与文档核对记录

协议版本 `protocol` 仍为 `1`；除 2026-12-15 的核对更新只修正文档外，2026-12-23（v2.4.0）条目为**向后兼容的功能扩展与门控对齐**（包版本升至 `2.4.0`，旧客户端无需改动）。

| 协议版本 | 日期 | 说明 |
| :---: | :---: | :--- |
| v1 | 2026-12-15 | 初版：`/ws` 二进制帧协议（`Snapshot` / `Delta` / `Request` / `Response`，固定头 10 字节）、统一 RPC 分发、认证、有界队列背压与重同步、`/healthz` |
| v1 | 2026-12-15（后续修订） | 认证密钥解耦：外部 WS 独立使用 `websocket_auth_key`（`ws_rpc_*` 配置），后端 ubus 对象独立使用 `ubus_auth_key`，`dispatch_ws_call` 剥离 `auth_key` 且跳过 ubus `auth_key` 校验 |
| v1 | 2026-12-23（本次核对更新） | 按当前仓库代码（`6944ba9` / v2.3.0）全面校准：① 明确 WS 直调 `handle_method`，新增与 ubus、ucode 对象 `mt5700` 的差异表（§7.5）；② 修正 `sms` 错误一律为 `-32010` 信封、`power`/`set_ims` 严格布尔 `enable`、`delete` 不读 `mem`、补齐 `store_drop` 三种 scope/`items`/`indices` 与 `sms` 全部返回字段；③ 修正 `at`/`batch` 字段恒在性、`cause` 条件输出与 IMEI 拒绝不含 `at_ms` 的结构，补充伪命令与超时预算；④ 修正 `-32700`（`method` 缺失/非字符串属反序列化失败、`id:null`）与 `-32600` 的区分，明确 `-32001` 在 WS 不会出现及 `-32003` 的真实触发条件；⑤ 明确 `token` 查询参数优先于 `Bearer` 头、别名 `ws_rpc_scope`（该版记录的误导性告警已在 v2.4.0 修复）、LuCI 保存后的真实重启链路（`uciSave` + `reloadService`）及菜单路径（5G 模组管理 → 服务配置 → 调制解调器连接）；⑥ 补充 23 条缓存白名单全表、生产 `usage` 恒非空、新连接立即唤醒采集、首帧 `flags=0x03`、队列 5s 入队超时、显式 `resync` 不受信号量限制（当时不更新 `DeltaGate`，已在 v2.4.0 改为同步门控）、`task_cancel` 终态也报「任务不存在」等细节；⑦ 修正 Node/Python 示例以正确处理并发响应与状态推送帧交错 |
| v1 | 2026-12-23（v2.4.0 功能更新） | 包版本升级至 `2.4.0`，`protocol` 保持 `1`，向后兼容新增与完善：① `/healthz` 保留原 4 字段，新增顶层 `clients` 与 `modem`（`connected`/`signal`/`network`（含 CA `carriers`）/`temperature_c`/`sim`/`registration`），全部非敏感只读，通过 10s 节流 `warm_health_cache` 标记 6 个白名单缓存键活跃而绝不在请求线程下发 AT，不输出号码/IP/IMEI/ICCID/短信（§2.2）；② 新增协议层 Ping 心跳（30s，`HEARTBEAT_INTERVAL`）与静默连接超时回收（90s，`HEARTBEAT_TIMEOUT`），防止半开 TCP 永久占用 32 连接名额（§2.1、§4.4）；③ 支持 `/ws?push=0`（兼容 `false`/`off`/`no`）纯 RPC 模式与连接级 `subscribe`/`unsubscribe` 方法（读循环同步处理、不占信号量；`subscribe` 先发全量 `SNAPSHOT` 再发应答）（§6.4、§7.1）；④ 显式 `resync` 成功入队快照后同步调用 `gate.mark_resynced(rev)`，消除多余重同步补发；⑤ 修复 `ws_rpc_scope` 合法别名（`all`/`any`/`0.0.0.0`）误打「非法已回落 local」告警日志的问题（`WsRpcScope::is_known_uci`）；⑥ LuCI 配置页密钥新增「复制」按钮与实时连接示例提示；⑦ 补充 Rust 单元与集成测试（`healthz` HTTP/节流/脱敏、信号与频段与 SIM 解析、心跳保活与静默回收、`push=0`/`subscribe`/`unsubscribe` 往返）。 |
