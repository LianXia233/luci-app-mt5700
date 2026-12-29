# Changelog

本文件记录 **`Debian` 分支**的变更。

> **与 `main` 分支的关系**：`main` 是 OpenWrt/LuCI 插件（产物为 ipk/apk），
> 变更记录见 `main` 分支的 `CHANGELOG.md`。自 v1.32.13 起，本分支与 `main` 版本号对齐；
> 历史 v2.x 记录保留在下方。
>
> **版本号来源**：后端 `src/rust/Cargo.toml` 的 `version` 即 deb 包版本（当前 `2.4.5`），
> 由 `debian/build-deb.sh` 单点读取；Release 标签统一用 `debian-v*` 前缀
> （当前发布：`debian-v2.4.5`，含 amd64 / arm64 两个 deb）。
>
> **详细说明**：逐版本的完整设计说明与实测记录见 `docs/release-notes/`。

## v2.4.5 (2026-12-30)

### 全量同步 main v2.4.5 并重新移植 Debian 独立层

沿用「先取 main 代码树，再重做 Debian 独立层」的做法，把 main v2.2.1 → v2.4.5 的全部更新移植到
Debian 分支（JSON 配置 / HTTP 服务 / 无 UCI / systemd / deb 打包）。

- **sync** 代码树整体切到 main v2.4.5：`htdocs/`、`webui/luci-static/resources/`、通用 Rust 模块
  （`atclient.rs` / `config.rs` / `main.rs` / `rpcserver.rs` / `schedule.rs` / `sms.rs` /
  `sms_store.rs` / `system/ubus.rs` / `ws_rpc.rs`）、`docs/`、`tests/` 与 `THIRD-PARTY-NOTICES.md`
  同步到主线最新；新增 `src/rust/src/rf.rs`（锁频原子事务）与 `src/rust/src/temp_ring.rs`
  （芯片温度内存环形缓存）；继续排除 OpenWrt 专属模块（`dns.rs` / `migrate.rs` / `modemif.rs` /
  `poststart.rs` / `ubus_rpc.rs` / `uplink.rs`）。
- **port(backend)** Debian 层继续提供 `configstore.rs`（JSON 配置）与 `httpserver.rs`（HTTP API +
  `/ws` + 静态 WebUI，crate 名 `at-webserver`），`httpserver.rs` 统一转调
  `RpcServer::dispatch_ws_call`，自动透传新增 `lock_freq` RPC 与全部主线 RPC，与主线上游同名同参。
  `Makefile` / `Cargo.toml` / `Cargo.lock` / `compat.js` / `MT5700_UI_VERSION` 统一升至 `2.4.5`。
- **port(service)** `debian/at-webserver.service` 的 `TimeoutStopSec` 由 `10` 提升至 `25`，
  与 main 的 `procd term_timeout=20000` 对齐：退出屏障 `rf::wait_active_transactions` 最多等待
  15s 让锁频事务补发 `CFUN=1` 并回读核验，留出余量避免 systemd `SIGKILL` 打断射频回滚。
- **port(frontend)** `debian/sync-webui.sh` 同步后的独立外壳版本戳升至 `debian-2.4.5`
  （`webui/luci.js`、`webui/app.js`、`webui/index.html`），`tests/debian-webui-test.js` 同步断言；
  文档站 `docs/index.html` 的 deb 安装命令与下载入口升级至 `debian-v2.4.5`。
- **port(tests)** 同步主线新增/更新的回归测试（`lock-freq-test.js` / `ui-review-responsive-test.js` /
  `dual-ui-mode-test.js` / `ws-rpc-config-test.js` / `mock-modem/*` 等）；`lock-freq-test.js`
  适配 Debian 无 `mt5700.uc` / `ubus_rpc.rs` / `init.d` 的事实，改为校验 `httpserver.rs` 统一分发、
  `rf.rs` 预算契约与 systemd `TimeoutStopSec`；`run-e2e.sh` / `shutdown-rf-test.js` 改用
  `at-webserver` 二进制与 `MT5700_CONFIG` 临时 JSON 夹具，并隔离 HTTP 测试端口。
- **docs** 新增 `docs/release-notes/debian-v2.4.5.md`，README 版本与安装示例同步 `2.4.5`。

## v2.2.1 (2026-12-19)

### 全量同步 main v2.2.1（自 v1.32.13 起 542+ 提交）并重新移植 Debian 层

沿用「先取 main 代码树，再重做 Debian 独立层」的做法，把 v1.32.13 之后主线全部更新移植到
Debian 分支（JSON 配置 / HTTP 服务 / 无 UCI / systemd / deb 打包）。

- **sync** 代码树整体切到 main v2.2.1（新增 `system/` 抽象层、`ws_rpc.rs`、`qqqr.rs`、
  `serialwatch.rs`、双前端资源目录 `mt5700d/`、`docs/ws-rpc-api.md` 等）；保留 `debian/`、
  `webui/` 外壳、`docs/release-notes/debian-*` 与 `tests/debian-webui-test.js`。
- **port(backend)** 移除 OpenWrt 专属模块（`dns.rs` / `migrate.rs` / `modemif.rs` /
  `poststart.rs` / `ubus_rpc.rs` / `uplink.rs`），Debian 层继续提供 `configstore.rs`
  （JSON 扁平键值）与 `httpserver.rs`（HTTP API + `/ws` + 静态 WebUI，crate 名 `at-webserver`）。
- **port(backend)** `httpserver.rs` 改为统一转调 `RpcServer::dispatch_ws_call`：`/api/at`、
  `/api/events`、`/api/logs`、`/api/netrate`、`/api/usb` 以及全部 `/api/rpc/mt5700/<method>`
  （含 `batch` / `sms` / `usage` / `usage_ctl` / `notify_test` / `qq_bind_status` / `qq_menu` /
  `qq_qr_start|poll|cancel` / `task_*`）与 main 的 ubus 对象同名同参；AT 应答自动带 `at_ms`。
  短信失败保持 HTTP 200 + `success:false`，任务不存在返回 404。新增 `/api/net/interfaces`
  与服务页 `/usr/bin/mt5700d` → `/usr/bin/at-webserver` 路径映射；`/api/rpc/service/list`
  同时返回 `mt5700d` 与 `at-webserver` 两键。
- **port(backend)** 无 UCI 适配：时区读 `/etc/timezone`；usage 手动 `netdev` + 环境变量
  `MT5700_NETDEV` + netdev 自动识别，持久化 `/var/lib/mt5700/usage.json`；`usage_ctl`
  兼容 `day`/`days`；QQ 绑定/扫码凭据、定时锁频、短信存储区、通知配置均写 JSON 配置；
  qqqr 落盘后收紧权限 0600；`derive_admin_url` 用 `http_port` + `ip route` 源地址；
  拨号就绪改为执行 `/etc/mt5700/on-uplink.sh`。
- **port(backend)** 保留 main 的外部 WebSocket RPC（`ws_rpc.rs`，`ws_rpc_enabled` 默认关闭、
  `127.0.0.1:6767/ws`、`ws_rpc_scope=local|lan`、`websocket_auth_key` 与 `ubus_auth_key`
  解耦）；`debian/config.json` 补 `ws_rpc_enabled/ws_rpc_port/ws_rpc_scope/ubus_auth_key` 并移除
  已废弃的 `websocket_port`。
- **port(frontend)** `htdocs` 资源整包同步到 `webui/`：资源目录 `at-webserver` → `mt5700d`，
  加载顺序加入 `qqqbind`，`RESOURCE_VERSION`/`index.html` 缓存戳升到 `2.2.1`；`luci.js`
  垫片移除 `websocket_*`→`http_*` 键映射（`websocket_auth_key` 现属外部 WS RPC，与 HTTP
  `auth_key` 独立），新增 `L.uci.load('network')` / `sections('network','interface')` 由
  `/api/net/interfaces` 合成接口列表；`debian/sync-webui.sh` 指向 `mt5700d`。
- **port(service)** 服务配置页继续托管 systemd（`service/list|set|delete`、`rc/init` 兼容），
  外部 WS RPC 与配套前端控件随 main 前端生效。
- **port(tests)** `tests/debian-webui-test.js` 更新到 2.2.1 资源目录/版本/垫片断言；
  `rust-version-test` / `license-metadata-test` 的 crate 名改为 `at-webserver`；
  `usage-source-test` 对 Debian 无 `dns.rs` 的情形改断言 `on-uplink.sh` 与 systemd 单元。
- **docs** 新增 `docs/release-notes/debian-v2.2.1.md`，README 更新为 2.2.1 状态。

## v1.32.13 (2026-11-24)

### 全量同步 main 1.32.13 并重新移植 Debian 层

先按维护者要求把 Debian 分支代码树直接同步到 `main` 1.32.13，再重新移植独立运行所需的
JSON 配置、HTTP/WebSocket 服务与 WebUI 外壳。

- **sync** 代码树（`src/rust`、`tests`、`htdocs`、`root`、`po`、构建脚本）整体切到 main 1.32.13，
  保留 `debian/`、`webui/` 与 v2 发布说明。
- **port(backend)** 恢复 `configstore.rs`（JSON 扁平键值配置）与 `httpserver.rs`（HTTP API +
  WebSocket + 静态 WebUI），接入当前 `RpcServer`、`UsageTracker`、`Notifier`。
- **port(backend)** 无 uci 环境适配：时区读 `/etc/timezone`、usage 承载网卡取配置 `netdev`/
  USB 自动探测、QQ 绑定与短信存储区写 JSON 配置、上行钩子改 `/etc/mt5700/on-uplink.sh`。
- **port(frontend)** `htdocs` 资源整包同步到 `webui/`；loader 支持 `config-*` 六件套、
  清洗模块别名、`?v=1.32.13` 缓存戳；shim 补 `_()`、`L.env`、`uci.sections`、
  `websocket_*`→`http_*` 映射与 `expect {'': …}` 语义。
- **fix(webui)** 看板娘随 `syncMascots(root)` 修复恢复；12 视图与 mascot 已用无头浏览器验证。
- **feat(service)** systemd 服务增加 `/etc/at-webserver` 与 `/var/lib/mt5700` 写权限（usage 持久化改到 `/var/lib/mt5700/usage.json`）；
  包内安装 `/usr/bin/at-webserver-rust` 兼容链接。
- **test(ci)** 新增 `debian/sync-webui.sh`、`tests/debian-webui-test.js`；Debian CI 增加
  static/Node/Rust/clippy 门禁、固定工具链与 `SHA256SUMS`。

## v2.3.1 (2026-11-06)

### 批次三：补齐推送/短信入口，收尾 debian 打包

`v2.3.0` 把 main 的后端与 WebUI 搬齐后，本分支仍有四处「功能在、入口无」的空档：
推送通道只能改配置文件、短信中心与存储区因为缺 HTTP 路由而不可用。本版把它们补齐，
并把 `debian/` 的旧路径文案与新键样例同步。

- **feat(service) 通知总开关**: 新增 `notify_enabled`（后端所有外发消息的闸门，关闭后
  信号巡检一并停止）与 `wechat_enabled`（企业微信通道独立开关）——两者此前只能改配置
- **feat(service) 定时推送卡**: `notify_timer_interval`（1~1440 分钟，默认 10）+ 8 个
  常用间隔快捷项；语义是「每 N 分钟推一次现状」，与事件驱动的实时通知互不影响
- **feat(service) 信号定时巡检卡**: `notify_poll_enabled` / `notify_poll_start` /
  `notify_poll_end` / `notify_poll_interval`（30~3600 秒）/ `notify_poll_delta`（1~30 dB）/
  `notify_poll_all`；跨零点时段（22:00~06:00）可用
- **feat(service) 信号类通知限频**: `notify_signal_min_interval`（0~10080 分钟，0 不限频），
  只约束事件驱动的信号通知，短信与来电保持实时
- **feat(service) QQ 推送卡**: `qq_enabled` / `qq_app_id` / `qq_app_secret` /
  `qq_target_type`（group / c2c / channel / bind）/ `qq_target_id` / `qq_bind_qq` /
  `qq_msg_format`（auto / markdown / text）/ `qq_max_per_minute`（0~60）；
  AppSecret 可留空改用环境变量 `QQ_BOT_APP_SECRET`
- **feat(httpserver) 短信路由**: 新增 `POST /api/rpc/mt5700/sms` —— 此前 `rpcserver.rs`
  的 `handle_sms` 是私有 `async fn`，HTTP 层拿不到，短信中心与存储区一律报错；
  新增公开转发 `RpcServer::sms_action`（把 TCP 的 `{id, result|error}` 信封拆平），
  失败按前端 `rpc.js` 约定平铺成 `{"success": false, "error": "..."}` 且保持 200
  （用 5xx 会被前端熔断器误判成「后端不可用」）
- **refactor(webui)**: 删除 `at-webserver/smsEncode.js`（main v1.25 起已删除，编码并入
  `rpc.js`），`app.js` 预加载顺序由 10 项收敛为 9 项
- **fix(service) 署名与统一启动入口**: 补回 `.mt5700-author` 页脚（作者署名 + 主仓库链接，
  按仓库「作者署名保护规则」必须保留，此前 Debian 化时丢失），并把 `Ui.startup(page, null)`
  接入与其余 11 个视图一致的统一启动入口
- **test**: 移植 main 的 11 个纯前端单测到 `tests/`（仅把资源根 `htdocs` 改写为 `webui`）：
  合计 **238 项断言全部通过**（见下「验证」）
- **chore(debian)**: `install.sh` 卸载文案的旧路径 `/etc/at-webserver-usage.json` 改为
  实际的 `/etc/mt5700/usage.json`；`debian/config.json` 补 20 个新键示例（推送、巡检、QQ、
  `usage_source`、`sms_storage`），QQ 凭据一律留空占位
- **chore(version)**: `2.3.0` → `2.3.1`。`debian-v2.3.0` 已在批次二中间状态由 CI 建出并
  保持不动，本版让 CI 重新生成 `debian-v2.3.1` 指向内容定稿的这一笔

#### 两个新键的入口取舍（未新增卡片，说明理由）

- **`usage_source`（流量统计来源）**：状态页「统计来源」下拉已通过
  `/api/rpc/mt5700/usage_ctl` 的 `set_source` 即时换源（后端同时写回配置），
  无需重启，因此在服务页重复放一个入口只会造成「两处都能改、且一处要重启」的割裂
- **`sms_storage`（短信存储区）**：由短信设置页经 `mt5700.sms` 的存储区动作写回
  （后端同步 `config.json`），随本版开放 `/api/rpc/mt5700/sms` 一并可用；
  它属于「模组侧动作 + 配置」，单独做一个配置输入框反而会与模组实际存储区不一致

#### 验证

- `cargo check` 0 error 0 warning；`cargo test` **297 passed / 2 ignored / 0 failed**
- `node --check` 全部改动 JS 通过；静态断言 **49/49**；三个 mock-modem 单测 29/29、45/45、26/26
- 移植的 11 个单测全绿：`apn-channel` 12、`ca-status` 17、`cellular-icon` 38、`global-css` 29、
  `parse-ndis` 4、`parse-regression` 43、`pdp-addr` 10、`signal-chart` 29、`switch-rollback` 6、
  `theme` 44、`ui-lifecycle` 6
- 服务页渲染证据（stub DOM 实跑 `load()` + `render()`）：8 张卡片 / 35 个表单标签，
  「自动推送总开关」「企业微信推送」「定时推送」「信号定时巡检」「QQ 推送」全部命中
- 改动文件全 LF + UTF-8；脱敏扫描无真实凭据（QQ 凭据键在样例中均为空值）
- **未验证**：deb 安装与 systemd 启停、真实 AT 串口、QQ 真实收发、浏览器实机渲染
  （本机无模组、无 systemd、无 9000 端口服务实例）
- **未移植**（main 侧依赖本分支已删除的内容，非功能缺口）：`author-attribution-test`
  （依赖仓库根 `AGENTS.md`）、`push-rate-test`（依赖 `root/etc/config/at-webserver`）、
  `tabmenu-test`（依赖 `root/usr/share/luci/menu.d/*.json`）；另 `netrate-interface` /
  `ucode-json` / `ucode-decl-order` / `usage-source` / `dual-ui-mode` / `hfreq-multicarrier`
  测的是 OpenWrt 的 ubus/ucode/UCI 层，本分支无对应实现

## v2.3.0 (2026-11-06)

### 同步 main 分支 v1.24.3 → v1.32.5：后端 + 前端两批内容搬运

**同步口径**：仍采用「纯内容搬运」（不产生与 `main` 的 merge 血缘提交），同步点只在
本文件记录。批次一 = Rust 后端（提交 `6696299`），批次二 = WebUI 全量映射
（提交 `0091170`）。本分支的 deb 打包体系（`debian/`、`build-deb.yml`）与
`service.js` / `rpc.js` 独立实现按既有约定保留。

#### 批次一：Rust 后端（31 文件，+14673 / -688）

- **feat(sms)**: 新增 `sms.rs` / `sms_store.rs` —— 短信列表/发送/删除/容量/短信中心全部实时走模组，另有本地归档（`store_stats` / `store_read` / `store_drop`）
- **feat(qqpush)**: 新增 `qqpush.rs` / `qqbind.rs` —— QQ 机器人推送与扫码绑定；UCI 写回改由 `configstore` 落 `config.json`，管理页地址由 `ip route` + 配置端口推导（不依赖 OpenWrt 网络体系）
- **feat(notify)**: 新增 `signalgrade.rs` / `signalwatch.rs` / `timerpush.rs` —— 信号等级、信号定时巡检、定时实际情况推送
- **feat(config)**: `config.rs` 取主线全量（新增全部配置字段、默认值与单测）；取数入口由 `uci show at-webserver` 换成 `configstore::read_map()` + `UciReader::from_map`，删除 `uci_values()` / `unquote_uci()`。本分支独有的 `HttpConfig`（`http_port` / `http_bind` / `web_root` / `auth_key`）原样保留
- **feat(httpserver)**: 本分支独有的 HTTP API 层整文件保留，两处适配 —— `notify_test` 增加可选 `channel`；`RESTART_KEYS` 补齐通知模板、定时推送、信号巡检、企业微信、QQ、短信存储区、`usage_source` 等约 40 个键
- **refactor(usage)**: 去掉主线的 UCI WAN 区解析与 12 条相关用例（本分支无 UCI），改为 sysfs 网卡探测 + 配置键 `usage_source`（`netdev` / `modem`）；持久化文件迁至 `/etc/mt5700/usage.json`
- **refactor(nettime)**: 取主线 NTP 改进，但 `Tz` 继续 `chrono::Local`（Debian 自带 tzdata，不需要解析 POSIX TZ 串）；不引入主线的 `localtime.rs`，其余模块统一到 `nettime`
- **fix(state_cfg)**: 状态缓存白名单按主线收敛为 23 条，并恢复 4 条回归用例 —— 本分支旧版保留的 `AT+CGDCONT?` / `AT+CGMR` / `AT^FOTASTATE?` 属「写后读 / 状态机 / 升级后回读」，缓存会让界面读到旧值
- **feat(rpcserver)**: 取主线版（TCP newline-JSON 通道）并接入短信/使用量/归档句柄；`Cargo.toml` 补 `tokio-tungstenite` 与 `futures-util`

#### 批次二：WebUI 全量映射（178 文件，+13756 / -4638）

- **feat(webui) 资源映射**：`main` 的 `htdocs/luci-static/resources/**` 共 **176 个文件**全部映射到 `webui/luci-static/resources/**`（12 个视图 + 公共模块 + `bg/` 6 张 WebP + `icons/minimal` / `icons/normal` 92 个 SVG + 双头像 PNG），无遗漏、无主线独有文件残留
- **feat(webui) 新增公共模块**：`theme.js`（明暗主题）、`uimode.js`（极简 MD3 模式）、`icons.js`、`tabmenu.js`（窄屏 Tab 悬浮菜单）、`global.css`、`md3.css`
- **refactor(webui) 模块加载器**：`app.js` 的 `evalModule` 由 `new Function('L', code)` 升级为 LuCI 风格 loader —— 解析 `'require xxx'` 头、内置模块注册表、按名注入依赖，适配主线视图顶层的裸标识符写法（`view.extend` / `rpc.` / `uci.` / `fs.` / `ui.`）；预加载顺序扩为 10 项（`theme` 必须早于 `mt5700`）
- **feat(luci.js)**: 垫片补 `fs` 与 `ui` 内置模块导出；`mt5700.sms` / `usage` / `usage_ctl` 映射到 `/api/rpc/mt5700/*`
- **保留本分支版**：`view/at-webserver/service.js`（systemd 服务管理，主线走 init.d `ubus service.list` / `rc.init`，本分支无等价物，继续走 `/api/service/status|restart`）
- **feat(httpserver)**: `usage_ctl` 补 `set_source` 分支；`/api/at` 应答补 `cause` 字段（区分「模组没回」与「通道不可用」）
- **未复活**：`Makefile`、`root/`、`po/`、`scripts/` 等 Debian 分支刻意删除的 OpenWrt 内容一律未引入

#### 版本与缓存口径

- **chore(version)**: `src/rust/Cargo.toml` 提至 `2.3.0`，`debian/build-deb.sh` 单点读取即生效（`sed` 取 `version` 首个匹配）
- **chore(webui) 缓存戳递增**：`MT5700_CSS_VERSION` `2.46.8` → `2.47.0`（`mt5700.css` 本次改动 6000+ 行）、`AT_CSS_VERSION` `1.15.1` → `1.15.2`（`at.css` 改动 128 行）
- **chore(webui) 不引入主线 UI 版本常量**：`main` 的 `MT5700_UI_VERSION = 1.32.5` 属 LuCI 资源加载器的 `resource_version` 机制，本分支无该加载器，`compat.js` 恢复为本分支版（只保留 `String.prototype.format` 垫片）

#### 验证

- **test(backend)**: `cargo check` 0 error 0 warning（`cargo clean -p at-webserver` 后全量重建）；`cargo test` **297 passed / 2 ignored / 0 failed**
- **test(webui)**: `node --check` 24 个 JS 全部通过；静态断言 51 项 PASS（含 22 个公共模块真实求值冒烟）
- **chore(format)**: 本次改动文件全部 LF + UTF-8（按字节校验）
- **未验证项**（本机无法覆盖，见 `docs/release-notes/v2.3.0.md`）：deb 安装与 systemd 启停、真实 AT 串口交互、QQ 真实收发、浏览器实机 12 视图渲染
- **已知缺口（待后续批次）**：`main` 的 `service.js` 承载 QQ 推送、定时推送、信号巡检等设置入口，本分支 `service.js` 为独立实现，这些入口尚未接入；`usage_source` / `sms_storage` 在 `main` 上也无前端入口，需本分支另行设计

## v2.1.0 (2026-10-17)

### 同步 main 分支 v1.24.x：NTP 时间源 + 日志大小封顶 + 全局时间统一

- **feat(nettime)**: 新增 `src/rust/src/nettime.rs`（与 main 分支同名模块，**时区实现按 Debian 调整**）—— 依次尝试 `ntp.tencent.com` → `ntp.aliyun.com` → `time.cloudflare.com`（NTPv4 / UDP 123），取到即记录「NTP − 设备时钟」偏移并本地计时；**成功后 20 分钟再同步**，失败按 `3 秒 ×10 → 1 分钟 ×10 → 20 分钟` 三级退避，任何一次成功都清零连续失败计数
- **note(nettime) 时区仍读设备**：main 分支跑在 OpenWrt 上**没有 tzdata**，需要自己解析 POSIX TZ 串；**Debian 自带 tzdata**，本分支的 `Tz` 直接就是 `chrono::Local`（读 `/etc/localtime` + `TZ` 环境变量），NTP 只负责校正 UTC 时刻 —— 两者正交，不再重复实现一套时区解析
- **fix(logs) 日志不再无限增长**：新增 `src/rust/src/ringlog.rs`（与 main 同款）。通知日志文件（默认 `/tmp/at-notifications.log`）原来是纯 append、**没有任何上限**；现在写入前按上限（默认 **256 KiB**，配置键 `log_file_max_bytes` 可调）先按行边界裁掉最旧的一半再追加，**绝不切出半行**
- **refactor(logs) 内存环形缓存双上限**：`logger.rs` 的缓冲改用 `RingLog` —— **条数 1200 + 总字节 512 KiB** 同时生效（只限条数不够：一条超长 URC/短信正文照样能撑大内存）；序列化结构 `seq/ts/level/msg` 不变，WebUI 无需适配
- **refactor(time) 全局时间统一走 nettime**：日志时间戳（`logger`）、任务创建时间（`async_runtime`）、短信 PDU 时间兜底（`pdu`）、通知与 URC 时间（`notify` / `urc`）、定时锁频（`schedule`）、HTTP 日志兜底时间戳（`httpserver`）全部改为 `nettime`，消除「日志一个时间、通知另一个时间」的两条时间线
- **fix(atclient) 间隔测量改用单调时钟**：「长命令结束于何时」原本用 `SystemTime`（墙上时间）算差值，NTP 校正会让差值失真；改为基于 `Instant` 的进程单调毫秒 `mono_ms()`
- **ci(debian) 陈旧提交跳过**：与 main 分支 v1.24.3 同款修复 —— build job 先用 `git ls-remote` 比对分支 HEAD，非最新提交则跳过依赖安装/构建/校验/打包/归档，release job 同步跳过。并发策略仍按 `github.sha` 分组且 `cancel-in-progress: false`（一次发布会同时产生分支 push 与 tag push 两个同 sha 的 run，必须串行避免 Release 竞态）
- **note(config)**: `debian/config.json` 新增 `log_file_max_bytes`（默认 `262144`，小于 4096 的取值回落默认）
- **test**: `cargo test` **53 passed / 0 failed，零警告**（新增 nettime 10 条 + ringlog 8 条；另含一条**源码级回归用例**：除 `nettime.rs` 外任何源文件出现 `chrono::Local::` / `Utc::now()` / `SystemTime::now()` 即失败）
- **docs**: 新增 `docs/release-notes/v2.1.0.md`

## v2.2.0 (2026-10-17)

### 同步 main 分支 v1.24.3：WebUI 整包同步 + 流量使用量统计后端

**背景**：`main` 自分叉（`eba64994`）以来 WebUI 漂移约 1.4 万行（v1.15 Soft Anime 重构 + v1.16~v1.24 全量特性），本分支停留在分叉时的旧版界面。本次以**逐文件决策矩阵**整包同步，仅保留两处本分支独立实现。

- **feat(webui) 整包同步 main v1.24.3**：`at.css` / `mt5700.css` / `mt5700.js` / `parse.js` / `ui.js` / `compat.js` / `smsEncode.js` / `mascot.png`（新增）+ 11 个视图共 **20 个文件**取主线版；`service.js` 保留本分支版（systemd 服务管理）；`rpc.js` 仅 `loadConfig` 一节适配重贴（主线读 UCI `websocket_port/bind/auth_key`，本分支同源部署取当前站点地址）
- **feat(usage) 流量使用量统计（从 main 同步）**：新增 `src/rust/src/usage.rs` + `monthly.rs` —— 常驻 1 秒采样 sysfs `/sys/class/net/<dev>/statistics`（**全程不下发 AT 命令，不占 AT 通道**）；负增量只重置基线不计入流量；双文件落盘（`/tmp/mt5700-usage.json` 易失 + `/etc/at-webserver-usage.json` 持久化，落盘节流 5 秒）；峰值速率按 1 秒粒度；自动清零按自然月语义（目标日 00:00 本地时区，大小月/闰年夹取到月末，跨年）由 `monthly` 模块负责
- **feat(config)**: `Config` 新增 `usage_reset_day`（默认 1，合法区间 1~31，非法回落默认）；`debian/config.json` 同步新增 `"usage_reset_day": "1"`；网卡探测顺序为环境变量 `AT_WEBSERVER_NETDEV` → USB 网卡 → `eth2` 兜底（去掉 uci 依赖）
- **feat(httpserver) 新增三个路由**：`POST /api/rpc/mt5700/usage`（快照）、`/api/rpc/mt5700/usage_ctl`（`reset` / `persist_on` / `persist_off` / `set_reset_day`，未知动作 400）、`/api/rpc/mt5700/notify_test`（固定文案直发企业微信 WebHook，WebHook 为空显式报错）；`UsageTracker` 与 `Notifier` 接入 `HttpServer`，`main.rs` spawn 常驻采样任务并加入优雅收尾
- **fix(webui) `service.js` 适配主线 API 面**：主线已将 `formatDuration` 从 `mt5700.js` 移至 `rpc.js` 的 `AtWs` 门面，`Mt5700.formatDuration` 调用改为 `AtWs.formatDuration`（不改将抛 TypeError 整页渲染失败）
- **fix(httpserver) `usage_ctl` 参数双键兼容**：前端 `rpcUsageCtl` 声明 `params: ['action', 'days']` 且按位置传参，垫片序列化为 `{"action", "days"}`；后端原只读 `day` 键，导致 `set_reset_day` 恒收到 0 而保存失败。改为 `day` 优先、`days` 回落，两个键都认
- **fix(css) 补回主线丢失的移动端 Hero 规则**：主线 `mt5700.css` 的 768px 媒体查询里 `.mt5700-hero-card`（`flex-direction: column-reverse` 等）与 `.mt5700-hero-title { font-size: 20px }` 两条规则被删只剩空白行；按本分支既有适配补回（桌面侧英雄卡尺寸主线已全部覆盖，`hero-art` 主线演进为 auto + `!important` 更新，保留主线版）
- **feat(webui) service.js 推送测试**：通知卡新增「推送测试」按钮，调 `/api/rpc/mt5700/notify_test` 用**已保存**的 WebHook 配置发固定文案；地址为空时前端先行提示
- **test**: `cargo test` **73 passed / 0 failed，零警告**（含 usage 10 条新增）；WebUI 无头冒烟 **12/12 视图渲染零 JS 错误**；端到端验证 `AtWs.usageCtl('set_reset_day', 15)` 经垫片序列化 → 后端双键兼容 → `reset_day=15` 闭环
- **docs**: 新增 `docs/release-notes/v2.2.0.md`；README「前端同步机制」补 v2.2.0 同步决策矩阵

### 变更（CI 与仓库治理，承接自已发布 v2.1.0）

- **ci(debian)**: release job 的 `gh release create` 增加 `--target "${GITHUB_SHA}"` —— 此前未指定 target 时 gh 会把**新创建的 tag 建到默认分支 `main` 上**，导致 Debian 的发布 tag 指向 OpenWrt 代码（v2.1.0 发布时 `debian-v2.1.0` 即因此误建在 main 的提交上，已人工修正）。tag 已存在时 GitHub 忽略该参数直接挂到已有 tag，不影响存量发布。
- **ci(debian)**: **移除工作流的日志归档步骤，云编译不再产出 `ci-logs` 分支** ——
  原「日志归档」步骤（`if: always()` + `continue-on-error: true`）会在构建时把工具版本、
  产物清单与 deb 元数据写入 `logs/debian/debian-<arch>-<时间>.txt` 并推送到仓库的
  `ci-logs` 分支。移除后 Actions 不再向仓库写入任何内容，构建日志仅保留在 Actions
  运行日志中（保留期由 GitHub 侧控制）。编译 job 由 9 步缩为 **8 步**，发布 job 保持 7 步，
  步骤编号顺延为 1~15。`permissions: contents: write` 保留 —— 发布 Release 步骤仍需该权限。
  > 历史记录说明：v2.0.0 曾包含该步骤及其两处修复（`.gitignore` 的 `*.log` 冲突、
  > 首次创建分支的 `git fetch` 容错）。步骤移除后，这些修复不再有意义，故不再列入当前代码；
  > 相关说明保留在 v2.0.0 的历史条目中以备追溯。
- **chore(repo)**: 清理远端遗留的历史 `ci-logs` 分支 —— 该分支由上述已移除的步骤产生，
  现已一并从 `refs/heads/` 移除（删除远端分支不可逆，日志内容仅存于历史提交中）。
- **docs**: 新增 `docs/screenshots/v2.2.0/` —— 沙箱实测截图（socat 伪终端 + AT 模拟器挂真实二进制，12 视图全渲染 + 索引 README，commit `c3080f32fa`）；`docs/release-notes/v2.2.0.md` 补充「沙箱实测（模拟模组态）」小节，`README.md` 新增「沙箱实测截图」小节并内嵌总览图

## v2.0.1 (2026-10-10)

### 注释语义校正与来源表述清理

- **docs(comment)**: 前端与后端注释按代码实际行为逐条校正，并清除指向历史实现、外部工程与旧设计稿的来源性表述，使注释自足可读。
- **docs(webui-js)**: 清理 `webui/` 各 JS/CSS 中的对照字样 —— `等价迁移原 WebUI xxx.tsx`、`原 WebUI（Semi Design）`、`原前端`、`等价 atx.ts`、`等价原 AutoRefresh`、`等价 modem/*.ts`、`等价 Rust pdu.rs / Go pdu.go`、`carrier.ts / reject.ts / sim.ts 等价迁移`、`等价原 localStorage`、`node-pdu`、`等价 rpcd log.read` 等，并删除页面头部的「新 UI 视觉 + 基准 v1.3.4 功能」版本对照。
- **docs(webui-js)**: 按实际代码校正注释语义 —— `rpc.js` 的 `_dirty` 为布尔而非页数、`uciSave` 返回含 `changes` 字段、去掉已不存在的 OpenWrt ubus 状态码历史叙事、认证说明改为 auth_key + 401 弹窗；`mt5700.js` 的宽度分档改述为 len-md/len-lg/len-xl 三档、`BAR_COUNT` 明确为 5 档位映射 4 值；`ui.js` 的 `autoRefresh` 返回值补全 `getInterval/isEnabled`；`network_status.js` 头部由「三列等高 ~440px」修正为双列栅格 + 末卡跨行；`sms_settings.js` 的短信开关关闭步骤由「反向」修正为实际命令序列；`smsEncode.js` 标准引用补 3GPP 编号；`logs.js` 去掉对不存在的 `mt5700.uc` 的引用。
- **docs(rust)**: 后端注释依代码实际校正 —— `logger.rs` 输出流为 stderr（`eprintln!`）；`httpserver.rs` 补 `/ws` 每 30s ping、`/api/service/restart` 为延时退出而非「优雅退出」、认证边界涵盖 `/ws`；`state.rs` 修正长命令分支返回语义；`schedule.rs` 的 `registered` 实际下发 C5GREG / CEREG / CREG；`serialdetect.rs` 去掉版本叙事；`pdu.rs` 补充 `unpack_septets` 的 count 语义与 BCD 返回类型；`atclient.rs` 去掉历史叙事并修正钩子路径说明；`at_queue.rs` 的 pump 改为实际方法名 dispatch；`config.rs` / `configstore.rs` / `schedconfig.rs` 去掉对 UCI 的溯源表述。
- **scope**: 仅注释与文档 —— 前端逻辑、样式规则、AT 命令流与后端代码零改动。前后端均经「剥离注释放后逐字符比对」确认代码完全一致；后端另经 `cargo check` 通过。
- **docs**: README 版本号与安装示例同步至 v2.0.1；新增 `docs/release-notes/v2.0.1.md` 发布说明。

## v2.0.0 (2026-10-07)

首次以 Debian 独立版身份发布。相对 `main` 分支为**不兼容变更**（移除全部 OpenWrt 依赖），
业务功能（状态监测 / 拨号 / 短信 / 扫频 / 锁频 / FOTA / AT 终端 / 推送）与 `main` 保持一致。

### 架构：独立 WebUI + HTTP API 后端（不兼容变更）

- **feat!(backend)**: 新增 `src/rust/src/httpserver.rs`（981 行）—— HTTP API（`0.0.0.0:9000`）+
  WebSocket（`/ws` 事件推送）+ 静态 WebUI 托管，内含路由分发、文件白名单与
  `restart_required` 配置变更追踪。
- **feat!(backend)**: 新增 `src/rust/src/configstore.rs` —— JSON 扁平键值配置存储替代
  OpenWrt UCI；键名沿用原 UCI 语义，配置文件落在 `/etc/mt5700/config.json`。
- **refactor(backend)**: `config.rs` 由读 UCI 改为读文件；`schedconfig.rs` 配置热应用逻辑同步调整；
  `rpcserver.rs`（TCP newline-JSON RPC）保留，改为 e2e 测试与调试通道。
- **feat(backend)**: AT 通道仍由后端独占异步管理 —— 用户操作 High 优先级、后台刷新 Low 优先级
  串行下发，WebUI 加载与页面操作永不阻塞；`events`/`logs` 走增量拉取（`/api/events?since=`）。
- **feat!(webui)**: 新增 `webui/` 独立前端 —— `luci.js`（285 行）提供 `L.rpc` / `L.uci` / `L.fs` /
  `E` 的 LuCI 兼容垫片，`app.js`（221 行）承担 hash 路由与模块加载，`index.html` +
  `shell.css` 为外壳。**原 12 个视图与组件零修改复用**，故功能表现与 `main` 一致。
- **refactor!(webui)**: `view/at-webserver/service.js` 重写为 systemd 服务管理
  （`/api/service/status|restart` + `/dev` 串口扫描 + `/api/config/apply` 热应用），
  替代 `main` 的 init.d 方案。
- **refactor(webui)**: `at-webserver/rpc.js` 重写为 HTTP API 客户端 —— 含鉴权头注入与
  401 → `REQUIRE_AUTH_KEY` 流程，替代 `main` 的 `L.rpc.declare` + rpcd/ucode 代理链路。
  **此二文件为本分支独立实现，后续同步 `main` 前端时必须保留。**
- **feat(debian)**: 新增 `debian/at-webserver.service`（systemd 单元，`Restart=always`）、
  `debian/config.json`（默认配置）、`debian/on-uplink.sh`（拨号就绪钩子）、
  `debian/install.sh`（一键编译安装）。
- **refactor(debian)**: 移除 OpenWrt 专用体系 —— `Makefile`、`htdocs/`、`po/`（i18n）、
  `scripts/sdk-build.sh`、`.github/workflows/build-openwrt.yml`；业务功能全部保留在 `webui/`。
- **refactor(ops)**: 接口管理由 netifd/init.d/hotplug 改为 `on-uplink.sh` 钩子（DHCP 尽力而为），
  系统日志由 logread 改为 journalctl。
- **test**: `cargo test` 37/37 通过；冒烟测试覆盖静态资源、HTTP API、WebSocket、config 链路全绿。

### 前端：同步 main v1.14.3 ~ v1.14.9

`webui/luci-static/resources/**` 与 `main` 的 `htdocs/luci-static/resources/**` 保持同源，
本档为 7 个提交的字节级移植（13 个资源文件），逐项说明见 `docs/release-notes/v1.14.3.md` ~ `v1.14.9.md`。

- **refactor(ui)**: v1.14.3 —— 全页面移除「AT 服务在线」连接状态卡片（10 个视图删除
  `connBar` 容器与 `renderConnectionBar` 调用，`mt5700.js` / `ui.js` 改为空实现 stub 兜底）。
- **fix(status)**: v1.14.4 —— status 页底部栅格由 `auto-fit` 改为确定性 2 列，奇数末卡
  `grid-column: 1 / -1` 横跨全宽，消除换行空位与孤行；新增
  `webui/_layout-test/status-mock.html` 布局回归样张。
- **style(ui)**: v1.14.5 —— 全站英雄区紧凑化，12 项参数收紧，桌面端高度由约 170px 降至 130px。
- **feat(modem-settings)**: v1.14.6 —— 「系统控制」区分级操作条：重启（警戒级，1 次确认）/
  恢复出厂（危险级，3 次连续警告确认），命令下发路径未改。
- **style(modem-settings)**: v1.14.8 —— IMEI 卡片排版优化（**仅 UI 展示层**，四重验证流程与
  `AT^PHYNUM` 写入数据流零改动）。
- **style(modem-settings)**: v1.14.9 —— 「修改 IMEI」按钮复用 `mt-sysctl-item is-danger`，
  与系统控制区操作条视觉规格统一（`min-width: 128px` / `radius: 10px`）。
- **chore(build)**: v1.14.7 —— 「关闭前端 JS 压缩」诉求在本分支**天然满足**：无任何构建期压缩
  逻辑，WebUI 经 `cp -r` 直出并由 `serve_static()` 原样返回，浏览器所得始终为未压缩源码。
- **不移植项及依据**：`.github/workflows/`、`scripts/sdk-build.sh`、`Makefile` 属 OpenWrt 构建体系，
  本分支已移除 SDK 交叉编译与 apk/ipk 打包，无对应物。
- **fix(test)**: `tests/mock-modem` 下 3 个单测仍指向 `main` 已删除的 `htdocs/` 路径，在本分支
  必然读取失败；改指 `webui/` 后测试闭环恢复（73 项断言全通过）。
- **验证**：25 个 JS 语法校验通过；无头浏览器实测 6 个页面卡片均已移除、英雄区实测 130px、
  三按钮尺寸完全对齐、栅格奇数行末卡横跨双列；74 个文本文件全 LF。

### 打包与发布：GitHub Actions 云编译产出 deb

- **ci(debian)**: 新增 `.github/workflows/build-deb.yml` —— 编译 job 8 步
  （检出代码 / 环境准备 / 依赖安装 / 构建执行 / 产物校验·二进制 / 打包执行 /
  产物校验·deb 元数据闸门 / 产物归档）+ 发布 job 7 步，步骤名与输出全汉化。
- **ci(debian)**: 架构矩阵两架构**均用官方原生 runner** —— `amd64` = `ubuntu-24.04`，
  `arm64` = `ubuntu-24.04-arm`（Cobalt 100 / Arm Neoverse N2，4 vCPU）。
  原生化的三项收益：无需注入交叉链接器与 `AR`（配置面更小、失败点更少）；产物不经交叉翻译层
  （可信度与兼容性更佳）；`ring`（ureq/rustls 的 TLS 后端）需 C 编译器与汇编器，原生 runner 自带 gcc。
  > **前置条件：仓库必须为 public。** `ubuntu-*-arm` 免费标签仅对公开仓库开放，转 private 后
  > 该标签不被调度，workflow 直接失败而不会静默降级。
- **ci(debian)**: 新增**双重架构闸门** —— 构建前校验 `uname -m` 与目标架构匹配
  （`amd64:x86_64` / `arm64:aarch64`），不匹配即 `exit 1`；构建后断言产物 ELF `Machine`
  与目标一致，防止误配静默产出错包。
- **ci(debian)**: 触发条件为 push 到 `Debian` 分支 / `debian-v*` 标签 / `workflow_dispatch`
  （可指定 deb 修订号）；标签前缀与 `main` 的 `v*` **空间隔离**；并发按 `github.sha` 串行
  （`cancel-in-progress: false`），消除分支推送与标签推送同 sha 时的 Release 竞争。
- **feat(debian)**: 新增 `debian/build-deb.sh`（357 行，CI 与本地共用同一脚本，避免两套逻辑漂移），
  10 个中文阶段：环境检查 / 版本 / 准备二进制 / 架构判定 / 依赖推导 / 组装文件树 /
  DEBIAN 元数据 / 元数据自检 / 构建 / 产物校验。三项关键设计：
  1. **版本单一来源** —— 取 `Cargo.toml` 的 `version`，修订号由 `--revision` 指定，
     upstream 中的 `-` 替换为 `~`，杜绝包版本与二进制版本不一致；
  2. **架构自 ELF 判定** —— 从 `readelf -h` 的 `Machine` 字段判定（统一小写后匹配
     `aarch64` / `x86-64`），**不信任 `dpkg --print-architecture`**：交叉编译下后者返回宿主架构，
     会产出 `Architecture: amd64` 却内含 aarch64 二进制的坏包，在 arm64 设备上被 dpkg 直接拒绝
     （实测发现并修复的缺陷）；本分支 CI 原生化后仍保留该判定以支撑本地交叉打包；
  3. **依赖动态推导** —— 读 `objdump -p` 的 `NEEDED` 映射为 Debian 包名并按首次出现顺序去重
     （`libc.so.6` / `libm.so.6` / `libpthread.so.0` 均映射 `libc6`），未识别库告警不静默丢弃。
- **feat(debian)**: 新增 `debian/ci-verify.sh` —— 本地模拟 CI 全套闸门（构建 / 架构校验 /
  打包 / 元数据校验），不开 Actions 也能验证产物。
- **feat(debian)**: 包内容布局 —— `/usr/bin/at-webserver`、`/usr/share/mt5700/webui/**`、
  `/etc/mt5700/config.json`（**conffile**，升级保留用户修改）、`/etc/mt5700/on-uplink.sh`、
  `/lib/systemd/system/at-webserver.service`、`/usr/share/doc/at-webserver/`。
  `postinst` 遵循 `deb-systemd-helper` 惯例且**启动失败不中断安装**（未接模组属预期状态）。
- **实测（Debian 13 x86_64，Rust 1.99.0）**：amd64 编译 1m12s / arm64 1m00s；两架构
  control 声明与包内二进制实际架构交叉校验一致；安装生命周期（安装 → 改 `config.json` →
  重装保留用户修改 → purge 全清除）通过；7 项静态资源与 `/api/service/status` 抽测正常。
  从 Release 下载官方产物实测 `dpkg -i` 安装、启动、资源 HTTP 200 均通过。

### 修复

- **fix(ci)**: 修复 deb 云编译两处工作流失败（首次 run `37623300688` 两架构同步骤中止）：
  1. `GITHUB_ENV` 写入格式非法 —— 原 `echo "$DEB" >> "$GITHUB_ENV"` 把相对路径裸值写入
     env 文件，GitHub 的 env 指令解析器要求 `KEY=value`，故报
     `Invalid format 'dist/at-webserver_2.0.0-1_amd64.deb'` 并 `exit 1`。该变量本就未被消费
     （后续用 `ls dist/*.deb` 重新定位），直接删除，从根上消除跨步骤依赖；
  2. 日志归档步骤（**该步骤已于「未发布」段落中整体移除，以下仅作历史追溯**）——
     仓库 `.gitignore` 含 `*.log` 导致 `git add` 被忽略而失败，
     改用 `.txt` 扩展名（并保留 `git add -f` 双保险）；`git fetch origin ci-logs` 在分支不存在时
     以非 0 退出，改用 `git ls-remote --exit-code --heads` 判存在后再 fetch；push 失败降级为警告；
     步骤级加 `continue-on-error: true`（日志属附带产物，不应阻断构建）。
- **fix(build)**: `build-deb.sh` 修正 `OUT_DIR` 相对路径在 `cd` 进临时构建树后失效
  （`dpkg-deb: unable to create ... No such file or directory`）—— 脚本启动时即绝对化。
- **fix(ci)**: 修正 Actions job 日志拉取的 401 —— 日志接口 302 重定向会丢失 `Authorization` 头，
  改用跟随重定向的 `curl -sL` 并加时间戳绕过缓存。

### 文档

- **docs**: 新增 `docs/release-notes/v1.14.3.md` ~ `v1.14.9.md`（前端移植逐项说明）与
  `v2.0.0-deb-packaging.md`（deb 打包设计说明）。
- **docs**: README 重写为 Debian 独立版说明 —— 新增「安装 deb 包」部署方式、本地打包、
  云编译章节、原生 runner 说明与前置条件、`amd64`/`arm64` 架构选择指南；
  目录结构补充 `build-deb.sh` / `ci-verify.sh` / `build-deb.yml`；
  「与 main 分支的差异」表新增「前端压缩」「二进制分发」「CI」三行；
  新增「前端同步机制」小节，明确 `rpc.js` 与 `service.js` 为独立实现、同步时不得覆盖。
- **docs**: 新增本 `CHANGELOG.md`。
