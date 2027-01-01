# 📑 更新日志（Changelog）

<div align="center">

<strong>luci-app-mt5700</strong> · MT5700M 5G 模组的 OpenWrt / ImmortalWrt 全功能管理套件<br>
12 个原生 LuCI 视图 · Rust / Tokio 常驻后端 · 标准 + Deck 双前端单包交付

<p align="center">
  <a href="https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.9"><img src="https://img.shields.io/badge/Release-v2.4.9-2563eb?style=flat-square&logo=github" alt="Latest Release" /></a>
  <a href="https://github.com/LianXia233/luci-app-mt5700/blob/main/docs/ws-rpc-api.md"><img src="https://img.shields.io/badge/WS%20Protocol-1-7c3aed?style=flat-square" alt="WS Protocol" /></a>
  <a href="#recent-overview"><img src="https://img.shields.io/badge/%E8%BF%AD%E4%BB%A3%E8%B7%A8%E5%BA%A6-104%20Days%20(2026.09.15%20%E8%B5%B7)-0891b2?style=flat-square" alt="Timespan" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-ea580c?style=flat-square" alt="License" /></a>
</p>

</div>

---

> [!TIP]
> **最新正式版：[v2.4.9](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.9)（2027-01-02）**
>
> **状态页飞行模式与通知双端体验优化**：完整识别 `CFUN=0/4` 飞行模式与无模组状态并统一射频关闭占位；首轮 CFUN 预探针 + 同步门控杜绝飞行模式射频预取拖慢首屏；Rust 后端无模组快速失败与前端离线状态机；网络状态药丸与顶部徽标动态化；toast 与悬浮提示条重构为浅色/暗色毛玻璃卡片堆栈（PC 右上/让位底部居中、移动端底部安全区避让与限高滚动），零布局位移。WS 协议版本 `protocol` 保持 `1`，不涉及模组射频写逻辑与 IMEI 改动。
>
> [下载安装包（标准 / Deck 双前端）](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.9) · [阅读详细发布说明](docs/release-notes/v2.4.9.md) · [跳转至 v2.4.9 完整变更](#v2-4-9)

<a id="recent-overview"></a>
## 🧭 版本导航

### 近期版本（独立小节）

| 版本 | 发布日期 | 核心主题 | 发布说明 |
| :--- | :---: | :--- | :--- |
| **[v2.4.9](#v2-4-9)** | 2027-01-02 | 状态页飞行模式 / 无模组快速失败 / 通知双端毛玻璃堆栈重构 | [v2.4.9.md](docs/release-notes/v2.4.9.md) |
| **[v2.4.8](#v2-4-8)** | 2027-01-01 | 全量依赖升级与 HTTP 客户端迁移（ureq 3 / ring provider） | [v2.4.8.md](docs/release-notes/v2.4.8.md) |
| **[v2.4.7](#v2-4-7)** | 2026-12-31 | 网络设置页 PC / 移动端排版优化 | [v2.4.7.md](docs/release-notes/v2.4.7.md) |
| [v2.4.6](#v2-4-6) | 2027-01-01 | 模组设置页 IMEI 复制修复（HTTP 非安全上下文剪贴板降级） | [v2.4.6.md](docs/release-notes/v2.4.6.md) |
| **[v2.4.5](#v2-4-5)** | 2026-12-30 | 版本同步与双前端单包云编译产物更新 | [v2.4.5.md](docs/release-notes/v2.4.5.md) |
| **[v2.4.4](#v2-4-4)** | 2026-12-29 | 极简模式拓扑图标重绘（基站塔形与地球） | [v2.4.4.md](docs/release-notes/v2.4.4.md) |
| **[v2.4.3](#v2-4-3)** | 2026-12-29 | PC 与移动端 LuCI 界面与交互优化 | [v2.4.3.md](docs/release-notes/v2.4.3.md) |
| [v2.4.2](#v2-4-2) | 2026-12-28 | 锁频与射频事务稳定性 | [v2.4.2.md](docs/release-notes/v2.4.2.md) |
| [v2.4.1](#v2-4-1) | 2026-12-24 | 安全加固与稳定性补丁 | [v2.4.1.md](docs/release-notes/v2.4.1.md) |
| [v2.4.0](#v2-4-0) | 2026-12-23 | 外部 WebSocket 健康摘要与连接治理 | [v2.4.0.md](docs/release-notes/v2.4.0.md) |
| [v2.3.0](#v2-3-0) | 2026-12-23 | 芯片温度内存环形缓存共享 | [v2.3.0.md](docs/release-notes/v2.3.0.md) |
| [v2.2.1](#v2-2-1) | 2026-12-19 | 短信中心界面与移动端排版优化 | [v2.2.1.md](docs/release-notes/v2.2.1.md) |
| [v2.2.0](#v2-2-0) | 2026-12-16 | Rust 原生后端与外部 WebSocket RPC | [v2.2.0.md](docs/release-notes/v2.2.0.md) |
| [v2.1.3](#v2-1-3) | 2026-11-27 | 夜间模式配置抽屉可读性修复 | [v2.1.3.md](docs/release-notes/v2.1.3.md) |
| [v2.1.2](#v2-1-2) | 2026-11-27 | AT 命令库与终端命令区重构 | [v2.1.2.md](docs/release-notes/v2.1.2.md) |
| [v2.1.1](#v2-1-1) | 2026-11-27 | 时间口径收敛与夜间模式可读性 | [v2.1.1.md](docs/release-notes/v2.1.1.md) |
| [v2.1.0](#v2-1-0) | 2026-11-27 | QQ 机器人扫码绑定 | [v2.1.0.md](docs/release-notes/v2.1.0.md) |

### 历史阶段速览（汇总表）

| 阶段 | 时间跨度 | 迭代数量 | 阶段定位 |
| :--- | :---: | :---: | :--- |
| [v1.32 系列](#hist-v1-32) | 2026-11-05 → 2026-11-24 | 14 | 工程化收口 |
| [v1.30 – v1.31](#hist-v1-30-31) | 2026-10-24 → 2026-11-05 | 15 | 双 UI 模式与全量审查 |
| [v1.26 – v1.29](#hist-v1-26-29) | 2026-10-22 → 2026-10-23 | 6 | 短信重构与 AT 通道治理 |
| [v1.20 – v1.25](#hist-v1-20-25) | 2026-10-16 → 2026-10-22 | 15 | 流量统计与信号可视化 |
| [v1.15 – v1.19](#hist-v1-15-19) | 2026-10-15 → 2026-10-16 | 9 | 视觉与交互重构 |
| [v1.14 系列](#hist-v1-14) | 2026-10-02 → 2026-10-12 | 22 | 推送与通知体系 |
| [v1.12 – v1.13](#hist-v1-12-13) | 2026-09-15 → 2026-10-02 | 10 | 起步与稳定性 |

<p align="center"><a href="#maintenance">📝 维护约定与说明</a> · <a href="https://github.com/LianXia233/luci-app-mt5700/tags">全部 Git Tags</a> · <a href="https://github.com/LianXia233/luci-app-mt5700/blob/main/docs/release-notes/">手写发布说明目录</a></p>

### 🏷️ 改动类型图例

| 标识 | 类型 | 范畴说明 |
| :---: | :--- | :--- |
| `🐛 修复` | 缺陷修复 | 功能缺陷修正、协议口径纠偏、边界异常与断言对齐 |
| `✨ 新增` | 功能演进 | 新增视图、新配置项、新遥测指标与 AT 命令支持 |
| `🛡️ 安全` | 安全加固 | 注入与跨站防御、越权收敛、高危操作分级确认与依赖审计 |
| `🎨 界面` | 视觉交互 | 布局排版、响应式适配、交互动效、夜间模式与主题资产 |
| `⚡ 性能` | 性能调优 | 缓存机制、RPC 批量合并、减少非必要线程阻塞与耗时 |
| `♻️ 重构` | 架构收敛 | 代码清理、并发安全治理、生命周期规范与职责解耦 |
| `🔧 工程` | 基建与测试 | CI/CD 流水线、权限门禁、回归测试套件扩充与版本发布 |

> 近期独立版本正文按上述类型分节，同一要点同时涉及多个类型时归入其主要贡献类型；底部维护约定见 [维护约定与说明](#maintenance)。

---

<a id="v2-4-9"></a>
<a id="status-flight-offline"></a>
## ✨ v2.4.9 · 状态页飞行模式 / 无模组快速失败 / 通知双端毛玻璃堆栈重构（正式版）

**发布日期**：2027-01-02 · **源码标签**：[v2.4.9](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.9) · **版本对比**：[v2.4.8...v2.4.9](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.8...v2.4.9) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.9) · **手写说明**：[v2.4.9.md](docs/release-notes/v2.4.9.md) · **合并 PR**：[#80](https://github.com/LianXia233/luci-app-mt5700/pull/80)

> [!NOTE]
> v2.4.9 为正式版：整合 PR #80 全部改动（合并提交 `6181b79`，修复与发版提交 `e757919`、`00eda0a`）。WS 协议版本 `protocol` 保持 `1`，`events` 新增向后兼容的 `modem_connected` 字段；不触发模组射频写逻辑或 IMEI 修改。

- **作用范围**：`htdocs/luci-static/resources/view/mt5700d/network_status.js`、`htdocs/luci-static/resources/mt5700d/{rpc,ui,mt5700,compat}.js`、`htdocs/luci-static/resources/mt5700d/{mt5700,global,md3}.css`、`src/rust/src/rpcserver.rs`、`AGENTS.md` 与 po 模板；新增 `tests/modem-offline-test.js`、`tests/flight-prefetch-test.js`、`tests/mobile-notice-test.js`、`tests/mock-modem/offline-e2e.js`、`tests/mock-modem/render-status-shot.py`。

### 🐛 飞行模式下的状态判断与显示

- **问题**：`AT+CFUN=0/4`（射频关闭）时页面仍把缓存/空读数当作正常、搜索中或异常显示，信号强度卡片与网络状态卡片照常输出旧遥测，药丸仍写死「已连接」。
- **CFUN 探测**：`updateNetworkInfo` 每轮先发 `AT+CFUN?`（并加入 `ROUND_CMDS` 预取首条），`parseCfunResult` 解析 `+CFUN: <n>` 写入 `state.cfun`；`isFlightMode()` 判定 `0/4`，`isModemOffline()` 判定无模组，两者优先于 SIM 未就绪与 RSRP 分档。
- **信号卡片**：新增 `CELLULAR_LEVELS/LABELS` 的 `airplane` / `no-modem` 状态与飞机角标 SVG（`mt5700.js`）；飞行模式或离线时四格图标切飞机/斜线状态，`#sig-rsrp-display`、RSRP/RSRQ/SINR、制式角标、8 格 SSB 波束矩阵全部改为占位（`—` / 未检测到模组 / 飞行模式·射频已关闭），趋势采样跳过，避免把旧读数当实时值。
- **网络状态卡片 / 标签页 / 载波聚合**：新增 `clearRadioState()` 与 `renderRadioOffUI()` 清空旧无线遥测；`renderTabsUI()` 在射频关闭时把运营商、频段组合、网络制式、IP/IPv6、CA 状态、拓扑节点副标题、设备/SIM/APN 页签全部改为占位；`renderCarriersAdv()` 输出飞行/离线占位；载波聚合与分量载波遥测不再拿旧缓存冒充。
- **首轮 CFUN 预探针与防抢发门控（Codex PR #80 P2）**：`prefetchRound()` 组批前先调用 `probeCfunForPrefetch()` 单发 `AT+CFUN?`（5s 预算），同步登记 `prefetchPending` 后再按最新 `state.cfun` 挑选批量命令；预探结果写入 `prefetch['AT+CFUN?']`（含 `at_ms`）供 `updateNetworkInfo` 消费，不重复下发。首轮即飞行模式时不再把 12 条 `FLIGHT_SKIP_CMDS` 混进 batch、不再拖满整批超时；非首轮切入 `CFUN=4` 也在本轮组批前剔除射频命令。`atCommand` 另加飞行模式兜底：命中 `FLIGHT_SKIP_CMDS` 时本地返回 `cause:'flight-mode'`，不向模组下发。
- **AT ERROR 不误判后端故障**：`rpc.js` 的 `sendCommand` 仅对携带 `cause` 的通道层失败（timeout、no-reply 等）调用 `noteCommandFailure`；模组正常应答 `ERROR` 无 `cause`，不再累计熔断——避免飞行模式下几条 ERROR 把页面误判成「后端未就绪」并弹出降级提示。

### 🎨 网络状态药丸动态显示（不再写死「已连接」）

- 新增 `NET_STATUS_PILL` 映射与 `computeNetStatusKey()`（优先级：离线 → `no-modem`、`CFUN=0/4` → `airplane`、SIM 异常 → `sim-error`、注册检测中 → `init`、含「已注册」→ `connected`、被拒绝/未知 → `denied`、未注册 → `no-service`），`renderNetStatusPill()` 同步更新 `#net-status-text` 文本、`data-status` 与背景/前景/描边配色；初始 HTML 为「检测中...」。
- hero 顶部徽标同步状态：`renderHeroBadge()` 在无模组时显示红色「未检测到模组」、飞行模式显示灰色「飞行模式」、后端降级/断连显示橙色「后端未就绪」、正常恢复绿色「在线」；`network_status.js` 订阅 `onConnectionStateChange` 并在 `Ui.onLeave` 注销，防止单例回调堆积。

### 🎨 全局通知 / 报错双端重构（毛玻璃卡片 + 独立堆栈 + 零布局位移）

- **Toast 堆栈与卡片结构**（样式统一收敛到 `global.css`，从 `mt5700.css` 迁移不重复定义）：新增挂在 `document.body` 下的 `#mt5700-toast-stack` 固定纵向 flex 堆栈，多条通知不再叠在同一坐标；卡片改为「左侧语义色条 + 图标与标题/工具头部行 + 独立限高滚动正文」双层结构，告别整块纯红/纯绿大色块，复制/关闭按钮在 flex 头部内占位、绝不 absolute 压住正文；支持浅色/暗色毛玻璃与 `prefers-reduced-motion`。
- **去重、限流与计时可靠性**：相同内容 + 类型的 toast 去重并复用原卡片重计时；同时最多保留 4 条（超出立即淘汰最老条目）；长文本限高滚动，错误/警告基数 4.2s、常规 3.2s、最长 20s；桌面保留悬停/聚焦暂停并修复 `focusout` 焦点仍在卡片内部时误恢复计时；触摸设备改为 `touchstart` 按住暂停、`touchend`/`touchcancel` 抬起恢复并保留点击外部恢复，既不误触常驻也不永久停住；手动/自动关闭清理 document `pointerdown` 监听与空堆栈 DOM。
- **悬浮提示条堆栈化**（`ui.js` / `global.css`）：`degradedNotice` 与 `modemNotice` 统一挂载到 `document.body` 下的 `#mt5700-notice-stack` fixed 纵向堆栈（脱离文档流，且不受页面根容器 `transform` 影响 fixed 定位）；采用「图标 + 标题 + 流内复制/关闭按钮」头部行加正文滚动区，移除 `padding-right: 96px` 挤压正文的写法；同一页面重复调用幂等复用原节点与回调，手动关闭后复用同一节点。
- **双端定位与互相避让**：`placeNotice` 继续按吸顶头部与可见页签栏下沿计算堆栈 `top` 并按视口剩余高度设置 `max-height`（极矮视口最低 96px）；PC toast 默认右上堆栈，出现顶部提示条时给 `<body>` 标记 `mt5700-has-float-notice` 并自动让位到底部居中（避开右下角界面模式悬浮按钮）；移动端 toast 恒在底部安全区上方（`bottom: calc(12px + env(safe-area-inset-bottom, 0px))`，左右 12px），单条正文限高收紧至 `min(30vh, 250px)`、与提示条并存时收紧至 `min(24vh, 200px)`，且 `layoutToastStack()` 给整栈设置动态 `max-height`（以提示条下沿 + 12px 为顶界），极端多条长文本只在堆栈内滚动、绝不顶穿提示条。
- **移动端触控与 minimal 模式**：移动端 toast 按钮 ≥36px、提示条按钮 ≥38px；提示条移动端左右 12px 贴边；`md3.css` 极简模式同步适配新堆栈底部安全区、inverse-surface / inverse-on-surface 对比色与无横向偏移的进出场动画。
- **Release 说明精简**：`docs/release-notes/v2.4.9.md` 精简为核心亮点与升级提示，不再附带 24 行重复下载链接大表；`build-openwrt.yml` 发布说明改为精简架构速查表 + apk/opkg 安装命令（线上 v2.4.9 Release 正文已同步更新，纯文案维护不改包版本、不重编）。
- **`AGENTS.md` 新增「前端与 UI 双端兼容规范」**：强制后续所有前端 / UI 改动 PC 与移动端同步设计、实现与双端实测验收，明确触控尺寸、零位移、堆栈避让、缓存版本戳与测试门禁要求。
- **提示条与 toast 文案国际化**（Codex 复审 P2）：`ui.js` 提示条标题、复制/关闭按钮的 `aria-label`、`title`、按钮文字与“已复制/复制失败”反馈统一经 `trNoticeText()` 调用 `Mt5700.tr`（LuCI `_`），并将相关共享文案 msgid 同步收录进 `po/templates/luci-app-mt5700.pot` 与 `po/zh_Hans/luci-app-mt5700.po`。

### 🛡️ 无模组状态与防护（不拖死 LuCI）

- **后端快速失败**（`rpcserver.rs`）：`run_command` 在 `AT 通道未连接` 且非 `AT^CELLSCAN=STATE` 时直接返回 `{success:false, error:'未检测到模组：…', cause:'modem-offline'}`，不再进入 AT 队列等待超时；`batch` 在无模组时整批立即失败（不逐条排队 24 次）；新增 `modem_offline_response()`；`at_failure_cause()` 将「未连接 / 没有找到任何候选串口 / 候选串口都没有正常应答」统一归类为 `modem-offline`；`events` 响应增加 `modem_connected` 布尔字段（不改变既有 `seq/events` 结构）。
- **前端离线状态机**（`rpc.js`）：新增 `modemOffline`/`modemOfflineError`/`modemProbeAfter`、`noteModemOffline()` / `noteModemOnline()`（状态翻转时通知订阅者，**不**触发熔断/降级）、`probeModem()` 单探针（8s 探测窗口、并发合并、`AT+CFUN?` 5000ms 超时）；`sendCommand` / `sendBatch` / `lockFreq` / `sms` 在离线窗口内本地短路返回 `cause:'modem-offline'`，不向 rpcd 发请求；`healthCheck` / `pollEvents` 收到 `modem_connected=true` 自动恢复；新增 `onModemStateChange` / `offModemStateChange` 供页面订阅。
- **status 页降级形态**（`network_status.js`）：`refreshAll` 在连接态为 degraded/error/disconnected 时直接返回；离线时仅渲染占位并调用 `probeModem()`，探测窗口内 0 个 AT 请求、窗口到期单条探针，恢复后立即重刷；`Ui.startup` 接入后端探活、降级提示条与 `modemNotice`，首屏不再直接 `refreshAll()`；无模组时所有卡片（信号、网络拓扑、标签页、载波聚合、SSB）统一显示「未检测到模组」或占位。
- **兼容性**：`modem_connected` 为新增字段，旧版前端忽略无影响；`cause=modem-offline` 仅用于无模组语义，已有 `modem_offline` 相关 Rust 单元测试与 `offline-e2e.js` 端到端回归。

### 🔧 版本戳与测试

- `PKG_VERSION` / `MT5700_UI_VERSION` / `Cargo.toml` / `Cargo.lock` 升至 `2.4.9`；`MT5700_CSS_VERSION` 升至 `2.46.23`、`GLOBAL_CSS_VERSION` 升至 `1.1.3`、`MT5700_MD3_CSS_VERSION` 升至 `1.5.2`；`terminal-command-test.js`、`ui-review-responsive-test.js`、`usage-source-test.js` 版本断言同步。
- 新增 `tests/flight-prefetch-test.js`（12 项行为测试：CFUN 未完成前不组批不抢发单条、5s 预算、飞行模式 batch 剔除全部 `FLIGHT_SKIP`、预探结果保留 `at_ms` 供 `atCommand` 消费、后续轮切入 CFUN=4 同样剔除、预探 reject 容错清理 `prefetchPending`）；`mobile-notice-test.js` 扩展至 43 项（含零依赖 DOM 桩真实执行 `api.toast` 验证单堆栈挂载、去重、4 条限流、角色区分、关闭/自动消失清理监听与 DOM）；`global-css-test.js`、`ui-lifecycle-test.js`、`ui-review-responsive-test.js` 同步为全局 fixed 堆栈 + 页面零位移断言（不降低覆盖）。
- 保留 `tests/modem-offline-test.js`、`tests/mock-modem/offline-e2e.js`、`tests/mock-modem/render-status-shot.py` 等既有回归；全量 Node `*-test.js` 与 `static-check.js` 共 43 个脚本全部通过。实机前端热更新预览已完成 PC / 移动端通知与飞行模式（浏览器侧模拟 CFUN=0，模组不改飞行模式）截图验收；不改动模组写配置或 IMEI。

---

<a id="v2-4-8"></a>
## 🔧 v2.4.8 · 全量依赖升级与 HTTP 客户端迁移（正式版）

**发布日期**：2027-01-01 · **源码标签**：[v2.4.8](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.8) · **版本对比**：[v2.4.7...v2.4.8](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.7...v2.4.8) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.8) · **手写说明**：[v2.4.8.md](docs/release-notes/v2.4.8.md)

> [!NOTE]
> v2.4.8 为正式版：Rust 后端依赖全部升级到当前最新版本。`ureq 2 → 3.6.1` 大版本迁移已完成代码适配（新增 `src/http.rs` 全局单例 Agent：连接池 + keep-alive 复用、10s 全局超时、`http_status_as_error(false)` 保留业务错误码读取；TLS 显式 ring provider，维持纯 Rust 无 C/cmake 约束）；`tokio-tungstenite 0.30`、`aes-gcm 0.11`、`cargo update` 范围升级 64 包（tokio 1.55.1 / serde 1.0.230 / rustls 0.23.49 / webpki-roots 1.0.12 等）；`ubus =0.99.0` / `netlink-sys =0.9.0` 保持精确锁定。`clippy -D warnings` 0 告警、`cargo test --locked` 652 通过、CI 6 项全绿。WS 协议版本 `protocol` 保持 `1`，RPC 接口与对外请求语义不变，不涉及模组射频写逻辑变更。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.8.md](docs/release-notes/v2.4.8.md)。

### 🔧 工程与依赖

- **ureq 2 → 3.6.1**（[PR #78](https://github.com/LianXia233/luci-app-mt5700/pull/78)，提交 `88aa1b7`）：新增 `src/http.rs` 全局单例 `ureq::Agent`；`qqpush.rs` / `notify.rs` / `qqbind.rs` / `qqqr.rs` 六处调用点迁移到 v3 API（`.set()` → `.header()`、`send_string` → `send`、`into_string` → `body_mut().read_to_string()`、`Error::Status` → 非 2xx 正常响应统一处理）；`main` 启动安装进程级 ring default provider，与 `tokio-tungstenite` wss 握手共用。
- **tokio-tungstenite 0.29 → 0.30、aes-gcm 0.10 → 0.11**：`Nonce::from_slice` → `try_from` / `from`（aes-gcm 0.11 hybrid-array 口径）。
- **cargo update 范围升级 64 包**：tokio 1.53 → 1.55.1（`AsyncFd::new` 弃用按 CI `-D warnings` 显式 allow 并注释，替代 API 为 unsafe register）、serde 1.0.230、serde_json 1.0.158、rustls 0.23.49、webpki-roots 1.0.12、chrono 0.4.46、libc 0.2.192、axum 0.8.9 等。
- **锁定策略保持**：`ubus =0.99.0` / `netlink-sys =0.9.0` 精确锁定不动（blob 协议依赖，不接受静默升级）；npm `ws` 8.23.4 已是最新。
- **声明与门禁同步**：`THIRD-PARTY-NOTICES.md`（webpki-roots 1.0.9 → 1.0.12、tungstenite 0.29.x → 0.30.x、aes-gcm 0.10.x → 0.11.x）、`tests/license-metadata-test.js` webpki-roots 门禁。
- **文档补录**（[PR #79](https://github.com/LianXia233/luci-app-mt5700/pull/79)，提交 `eab4d95`）：按 `AGENTS.md` 更新日志同步约定补 `[未发布]` 条目（Codex PR #78 P1 建议），本版定稿归口为 v2.4.8 正式版小节。
- **版本一致性同步**（按 `AGENTS.md` 发版约定）：`Makefile` 的 `PKG_VERSION`、`compat.js` 的 `MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `Cargo.lock` 统一升至 `2.4.8`；文档徽标与下载入口同步（README、docs 站、banner）。

---

<a id="v2-4-7"></a>
## 🛠️ v2.4.7 · 网络设置页 PC / 移动端排版优化（正式版）

**发布日期**：2026-12-31 · **源码标签**：[v2.4.7](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.7) · **版本对比**：[v2.4.6...v2.4.7](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.6...v2.4.7) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.7) · **手写说明**：[v2.4.7.md](docs/release-notes/v2.4.7.md)

> [!NOTE]
> v2.4.7 为正式版：网络设置页 UI 与排版优化（PC / 移动端同步，含二级菜单与下拉列表），另含测试依赖 `ws` 的安全升级。WS 协议版本 `protocol` 保持 `1`，不涉及模组射频写逻辑或 AT/RPC 语义变更（锁频测试契约全部保持）。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.7.md](docs/release-notes/v2.4.7.md)。

### 🎨 界面与交互

- **网络设置页排版优化**（[PR #76](https://github.com/LianXia233/luci-app-mt5700/pull/76)，提交 `e5ef2eb` / `4ce1cb3` / `5a36929`）：「扫描邻区 + 自动刷新」移入邻区扫描卡片头部、「刷新锁频」紧贴锁频编辑器；锁频类型 + 移动性限制 PC 双列并排（`.mt5700-lock-inline`）；移动端锁频行两列网格、删除键独占整行、控件统一 44px 触控高度；二级菜单桌面页签胶囊悬浮/激活态、移动浮层条目 44px 触控高度；5G 选项改 `Mt5700.optRow` 键值行排版（共享组件）。
- **Codex P2 修复**（提交 `82f8978`）：`.mt5700-card-extra-actions` 嵌套容器 flex 化，修复移动端扫描按钮 `flex:1` 失效、控件纵向堆叠。

### 🔧 工程与依赖

- **测试依赖安全升级**（[PR #77](https://github.com/LianXia233/luci-app-mt5700/pull/77)）：`tests/mock-modem` 的 `ws` 8.23.2 → 8.23.4（修复 GHSA-8862-65x6-997w、GHSA-25qv-j4h4-x525 两个远程 DoS），`THIRD-PARTY-NOTICES.md` 同步。
- **版本一致性同步**：`MT5700_CSS_VERSION` 递增至 2.46.20，`PKG_VERSION` / `MT5700_UI_VERSION` / Cargo 统一升至 `2.4.7`；`tests/ui-review-responsive-test.js` 新增 6 条回归项，全套 40 个测试通过。

---

<a id="v2-4-6"></a>
## 🛠️ v2.4.6 · 模组设置页 IMEI 复制修复（正式版）

**发布日期**：2027-01-01 · **源码标签**：[v2.4.6](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.6) · **版本对比**：[v2.4.5...v2.4.6](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.5...v2.4.6) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.6) · **手写说明**：[v2.4.6.md](docs/release-notes/v2.4.6.md)

> [!NOTE]
> v2.4.6 为正式版：修复 LuCI 以 `http://<局域网 IP>` 访问（非安全上下文）时模组设置页「当前设备 IMEI」复制按钮无法复制到剪贴板的问题。WS 协议版本 `protocol` 保持 `1`，不涉及模组射频写逻辑或 IMEI 写入指令（AT^PHYNUM）变更。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.6.md](docs/release-notes/v2.4.6.md)。

### 🛠️ 界面与交互修复

- **IMEI 复制在 HTTP 非安全上下文失败**（修复提交 `a5c9231`）：原实现仅调用 `navigator.clipboard.writeText` 且无 `catch`——非安全上下文下该 API 为 `undefined` 落入提示分支、实际未写入剪贴板；部分浏览器拒绝授权时静默失败。
- **通用复制工具 `Mt5700.copyText`**：`mt5700.js` 新增 Clipboard API → 临时 textarea + `document.execCommand('copy')` 降级 → `onManual` 手动复制兜底的三级路径，供各视图复制入口统一复用；`modem_settings.js` 复制按钮接入，`config-connection.js` 既有降级逻辑保持不变。
- **版本一致性同步**（按 `AGENTS.md` 发版约定）：`Makefile` 的 `PKG_VERSION`、`compat.js` 的 `MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `src/rust/Cargo.lock` 统一升至 `2.4.6`，`tests/usage-source-test.js` 断言同步；新增 `docs/release-notes/v2.4.6.md`，同步 `CHANGELOG.md` 徽标/提示/版本导航、`README.md` 版本徽标与发布说明链接、`docs/images/readme-banner.svg` 版本字样、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播与默认版本戳。

---

<a id="deps-upgrade-2027-01"></a>
## [未发布] 全量依赖升级与 HTTP 客户端迁移（ureq 3，不涉及安装包版本）

- **作用范围**：仅 Rust 后端依赖与运行时 HTTP 实现（`src/rust/Cargo.toml`、`Cargo.lock`，新增 `src/http.rs`，`qqpush.rs` / `notify.rs` / `qqbind.rs` / `qqqr.rs` / `main.rs` / `serial_linux.rs`），不提升包版本、不改 LuCI 视图与打包产物。
- **运行时 HTTP 行为变更**（PR #78）：后端同步 HTTP 统一经全局单例 `ureq::Agent`（`src/http.rs`）发起 —— 连接池 + keep-alive 连接复用（QQ 扫码绑定 2s 轮询不再每次反复 TLS 握手）、全局 10s 超时（等价原每请求 `.timeout(10s)`）、`http_status_as_error(false)` 让非 2xx 以正常响应返回，保留读取 QQ / 企业微信业务错误码（如 304xxx）与 URL 脱敏逻辑。
- **依赖大版本迁移**：`ureq 2 → 3.6.1`（`rustls-no-provider` + `rustls-webpki-roots` + 显式 ring provider，避免 aws-lc-rs 的 C/cmake 构建依赖；`main` 启动时安装进程级 default provider，`tokio-tungstenite` 的 wss 握手共用）、`tokio-tungstenite 0.29 → 0.30`、`aes-gcm 0.10 → 0.11`（`Nonce::from_slice` → `try_from` / `from`）；`cargo update` 范围升级 64 包（tokio 1.55.1 / serde 1.0.230 / serde_json 1.0.158 / rustls 0.23.49 / webpki-roots 1.0.12 / chrono 0.4.46 / libc 0.2.192 等）。`tokio 1.55` 弃用 `AsyncFd::new`：替代 API 为 unsafe register，`serial_linux.rs` 显式 allow 并注释原因。`ubus =0.99.0` / `netlink-sys =0.9.0` 按既有策略保持精确锁定；npm `ws` 8.23.4 已是最新，无变化。
- **声明与门禁同步**：`THIRD-PARTY-NOTICES.md` 同步 webpki-roots `1.0.9 → 1.0.12`、tungstenite `0.29.x → 0.30.x`、aes-gcm `0.10.x → 0.11.x`；`tests/license-metadata-test.js` webpki-roots 门禁同步。
- **验证**：`cargo clippy --all-targets -- -D warnings` 0 告警、`cargo test --locked` 652 通过（1 个 `atomic_write_preserves_target_on_permission_error` 失败为 root 环境性既有问题，CI 非 root 全绿）、Node 测试 40/40、CI 6 项全绿（含 cargo-deny 许可证审计）。

---

<a id="pages-portal-refresh"></a>
## [未发布] 文档站门户视觉与移动端重构（不涉及安装包版本）

- **作用范围**：仅修改 GitHub Pages 文档站静态资源（`docs/index.html`、`docs/assets/style.css`、`docs/assets/app.js`，新增 `docs/.nojekyll`）及 `README.md` 门户说明，不修改 LuCI 视图、`Makefile`、Rust 后端或打包产物，安装包版本号保持 `2.4.2` 不变。
- **视觉与主题**：重构浅色毛玻璃与深色夜间双主题样式系统，吸顶导航、阅读进度条、章节高亮与平滑返回顶部；页面内新增图标统一改用内联 SVG，替换原有 Emoji 图标与 favicon。
- **壁纸与外观完整保留**：保留默认 CSS 渐变网格（`data-wp="0"`）与两张原远程壁纸（`data-wp="1"` / `"2"`），URL 未更换；保留卡片不透明度（45%–96%，默认 86%）与背景微虚化（0–12px）滑块、`localStorage` 外观偏好记忆与纯享壁纸模式（进入时若为渐变背景则自动切到壁纸 A，单击任意处或 ESC 退出）。
- **移动端修复**：修复旧版窄屏 CSS 直接隐藏 `#wpToggleBtn` 与 `#zenBtn` 导致手机无法切换壁纸和纯享模式的问题，改为保留紧凑图标按钮；演示标签栏在小屏改为横向可滚动 flex 并补齐 `ArrowLeft` / `ArrowRight` / `Home` / `End` 键盘操作与 ARIA 角色；确保 360px / 390px 视口无横向溢出。
- **交互与可访问性**：去除内联 `onclick`，改用显式事件绑定与 `data-close-modal`；图赏灯箱支持键盘左右切换与触屏滑动，卡片支持 Enter / 空格打开；安装命令复制增加非 HTTPS 环境的 `execCommand` 回退；GitHub Stars 拉取增加 `response.ok` 校验。
- **下载矩阵增强与版本一致性**：静态 HTML 中 `#navVersionBadge`、`#latestReleaseTag` 及全部 12 个 `releases/download/v2.4.2/...` 主包链接与 2 个 `debian-v1.32.13` 链接原样保留；运行时按当前静态版本号请求 GitHub Release 资产列表，按精确前缀补齐各架构标准/Deck 中文语言包（`ipk`/`apk`）及 `SHA256SUMS`、`ARCH-GUIDE.txt` 链接（带会话缓存），并提供 GitHub 直连 / ACG2 加速源切换；接口失败时静态链接照常可用。
- **合规与署名**：页脚完整保留 `© 2026 LianXia233 · 开发与维护`（含指向主仓库链接）、纯文本 `GPL-3.0-only` 与原封不动的「角色素材声明」段落；`README.md` 许可证标题与许可证段落未作改动。

<a id="v2-4-5"></a>
## 🔧 v2.4.5 · 版本同步与双前端单包云编译产物更新（正式版）

**发布日期**：2026-12-30 · **源码标签**：[v2.4.5](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.5) · **版本对比**：[v2.4.4...v2.4.5](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.4...v2.4.5) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.5) · **手写说明**：[v2.4.5.md](docs/release-notes/v2.4.5.md)

> [!NOTE]
> v2.4.5 为正式版：统一提升包版本、前端 UI 版本戳与 Rust crate 版本至 `2.4.5`，推送 `v2.4.5` 附注标签触发 `build-openwrt.yml` stable 云编译，产出标准 + Deck 双前端单包（`apk` / `ipk`）与中文语言包。WS 协议版本 `protocol` 保持 `1`，不涉及模组射频写逻辑或 IMEI 变更，无功能与行为改动。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.5.md](docs/release-notes/v2.4.5.md)。

### 🔧 工程与发版

- **正式发版 `v2.4.5`**: 按 `AGENTS.md` 发版版本一致性要求，同步所有版本引用并提交推送 `v2.4.5` 附注标签以触发云编译 CI。
  - `Makefile` 的 `PKG_VERSION`、`htdocs/luci-static/resources/mt5700d/compat.js` 的 `MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `src/rust/Cargo.lock` 统一升至 `2.4.5`，`tests/usage-source-test.js` 版本一致性断言同步更新。
  - 新增 `docs/release-notes/v2.4.5.md`，同步 `CHANGELOG.md` 徽标/提示/版本导航、`README.md` 版本徽标与发布说明链接、`docs/images/readme-banner.svg` 版本字样、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播与默认版本戳。
  - 删除已归口 `v2.4.3` 的过时「未发布变更（PC / 移动端 LuCI 响应式与视觉优化）」占位段落：其 4 条优化（非表单页底栏、移动端导航避让、提示条与弹窗层级、毛玻璃与表单可读性）均已在 `v2.4.3` 正式版发布，不再重复标注为未发布。

---

<a id="v2-4-4"></a>
## 🎨 v2.4.4 · 极简模式网络状态拓扑图标重绘（正式版）

**发布日期**：2026-12-29 · **源码标签**：[v2.4.4](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.4) · **版本对比**：[v2.4.3...v2.4.4](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.3...v2.4.4) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.4) · **手写说明**：[v2.4.4.md](docs/release-notes/v2.4.4.md)

> [!NOTE]
> v2.4.4 为正式版：收口 PR #74 极简模式网络状态卡「5G 基站」与「数据网络」两枚 SVG 图标重绘及配套底框对齐（合并提交 `8aaf205`）。连线点-线-点动效与副标题文案保持原样；WebSocket 协议版本 `protocol` 保持 `1`，不涉及模组射频写逻辑或 IMEI 变更。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.4.md](docs/release-notes/v2.4.4.md)。

### 🎨 界面与图标修复

- **极简「5G 基站」改用专用塔形 SVG**: `createCellularTowerSvg()` 极简分支不再借用 `op-cell`（六边形 + 圆点形似六角螺母），改为内联 `mt-minimal-tower-svg`：振子圆点 + 塔身横担 + 左右对称信号波弧，颜色由极简主色变量统一控制。
  - `op-cell` 语义为「小区信息」，仍被多处命令按钮共用，刻意不改其图元以免误伤；普通模式广播塔图标与信号状态着色保持不变。
- **极简「数据网络」地球图元**: `icons.js` 极简表 `st-internet` 由「圆 + 中心方块 + 四向准星」（形似靶心）改为地球经纬线（外圆 + 纵向椭圆 + 两条纬线），并重新导出 `icons/minimal/st-internet.svg`；普通模式图元未改。
- **拓扑三节点底框与链路对齐**: 追加 `.mt-net-flow` 五列网格与节点底框统一规则（PC 46px / 手机 42px，中间基站底框浅紫底紫边），手机两端 tile 实测等宽 42px、链路虚线宽 25px；连线 DOM 与流动/呼吸动画、频段副标题文案均保持原样。

### 🔧 工程与测试

- **正式发版 `v2.4.4`**: 包版本、前端版本、Rust crate 与文档站版本戳统一升至 2.4.4，推送 `v2.4.4` 附注标签触发 stable 云编译。
  - `Makefile` 的 `PKG_VERSION`、`MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `Cargo.lock` 统一升至 `2.4.4`，新增 `docs/release-notes/v2.4.4.md`，同步 CHANGELOG 徽标/提示/版本导航、`README.md` 版本徽标与发布说明链接、`docs/images/readme-banner.svg` 版本字样、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播与默认版本戳。
  - `MT5700_CSS_VERSION` 定为 `2.46.17`，`GLOBAL_CSS_VERSION=1.1.0`，同步 `tests/terminal-command-test.js`、`tests/usage-source-test.js`、`tests/ui-review-responsive-test.js` 版本断言与 `tests/usage-source-test.js` 的 UI 版本一致性断言。

---

<a id="v2-4-3"></a>
## 🐛 v2.4.3 · PC 与移动端 LuCI 界面与交互优化（正式版）

**发布日期**：2026-12-29 · **源码标签**：[v2.4.3](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.3) · **版本对比**：[v2.4.2...v2.4.3](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.2...v2.4.3) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.3) · **手写说明**：[v2.4.3.md](docs/release-notes/v2.4.3.md)

> [!NOTE]
> v2.4.3 为正式版：收口 PR #71 PC 与移动端 LuCI 界面审查优化与文档站门户视觉重构（`c0604c4` 起合入但未定版的改动一并归口至此）。WebSocket 协议版本 `protocol` 保持 `1`，对既有客户端向后兼容；不涉及模组射频写逻辑或 IMEI 变更。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.3.md](docs/release-notes/v2.4.3.md)。

### 🐛 界面与交互修复

- **去掉非表单页默认保存底栏**: 12 个自定义 `L.view.extend` 视图显式关闭继承来的 `handleSave` / `handleSaveApply` / `handleReset`，消除悬浮底栏遮挡卡片、日志筛选区与底部 Dock。
  - 这些视图不渲染 `.cbi-map`，LuCI `addFooter()` 仍会插入 sticky `.cbi-page-actions`，且继承的 `handleSave` 会调用全局 `uci.changes.apply()`，在非 CBI 页面属于多余行为与误应用其它暂存改动的风险。
  - 仅关闭默认页脚钩子，不改变各页自身业务按钮与表单提交逻辑，页脚作者署名完整保留。
- **移动端页签菜单与界面模式悬浮入口避让**: 手机页签气泡改为两列网格完整展示 12 项，界面模式齿轮移至页签行右侧并降低层级，不再压底部 Dock 或弹窗按钮。
  - `.at-tabmenu-panel` 两列网格后总高度约 276px，无需内部滚动即可点到最后一个「服务配置」页签；保留 `[hidden]` 的 `display:none !important`。
  - `#mt-uimode-settings` 手机端固定在 `top:64px; right:16px`、40×40 尺寸、`z-index:45`（含极简模式），面板改为视口内向下展开的固定浮层并限制 `max-height`。
- **弹窗遮罩层级与降级提示条定位收敛**: 新短信弹窗遮罩统一抬到 `9400`，降级提示条自动避让吸顶头部与页签条下沿，不再遮挡页签或偏移错位。
  - 原先 Vantage 下 SMS 弹窗遮罩计算层级约 1000，低于齿轮 1200，齿轮会叠在蓝色「确定」按钮上；现在弹窗打开时齿轮位于遮罩下方，按钮中心命中测试正常。
  - `ui.js` 的 `placeNotice()` 测量可见 fixed/sticky 头部与 `#tabmenu`、`nav#vt-tabs` 等页签容器下沿最大值加 10px；`global.css` 改为右侧宽 `min(420px, calc(100vw - 40px))` 卡片（窄屏左右 16px 自适应全宽），关闭带 `translateX(-50%)` 的入场动画并保持 fixed 脱离文档流。

### 🎨 可读性与文档站视觉

- **毛玻璃可读性、开关轨道与配置抽屉细节优化**: 普通毛玻璃卡片底色更实、立绘透底更柔和，关闭态开关轨道清晰可见，长配置抽屉分组层次与手机表单触控字号更合理。
  - 非极简模式卡片底色 `0.82`（hover `0.90`）、浮层 `0.96`，立绘透明度 PC `0.58` / 手机 `0.42`，保留立绘资产与白色毛玻璃审美；极简模式做独立轻量精修（见下条）。
  - 关闭态 `.mt5700-switch input:not(:checked)` 使用灰色半透明底加 inset 描边；抽屉分组标题左侧竖线强调、副标题行距 1.45、嵌套 `.mt5700-cfg-box` 分层，移动端取消按钮带柔和底色，常用输入控件在移动端统一 `16px` 字号防 iOS 聚焦缩放。
- **文档站门户视觉与移动端重构（原未发版改动归口）**: 文档站静态页面采用毛玻璃双主题与内联 SVG 图标，并修复窄屏壁纸切换按钮隐藏等问题（仅影响 GitHub Pages 文档站，不改插件运行时逻辑）。
  - 重构浅色毛玻璃与深色夜间双主题样式、吸顶导航、阅读进度条、章节高亮与平滑返回顶部；保留 CSS 渐变网格与两张远程壁纸及不透明度/微虚化滑块、`localStorage` 偏好记忆与纯享壁纸模式。
  - 360px / 390px 视口无横向溢出，演示标签栏小屏横向可滚动并补齐键盘与 ARIA 角色；灯箱支持键盘方向键、安装命令复制在非 HTTPS 下回退 `execCommand`；下载矩阵静态链接随本版更新至 `v2.4.3`，运行时按当前版本号补齐语言包与校验文件链接。
  - 文档站页脚保留 `© 2026 LianXia233 · 开发与维护`、`GPL-3.0-only` 与角色素材声明。

- **极简模式视觉与切换持久化精修**: 极简面板、悬浮滑杆按钮与 Vantage 激活页签视觉收口；切换改为直写配置文件，零后端重启、零会话暂存残留。
  - 持久化由 `L.uci.save`（会把整个会话 delta 暂存并触发顶栏 `1` 角标与「配置 / 更改」弹窗）改为 ubus `file` `read`/`write` 仅替换 `/etc/config/mt5700d` 首个 `config` 段的 `ui_mode` 行并回读校验；规避 `uci commit` 触发 `procd_add_reload_trigger "mt5700d"` 的后端全量重启。
  - 串行写队列 + 请求序号防快速连点乱序覆盖，失败按最新选择回滚并明确提示；按钮内联滑杆 SVG、展开态颜色对比修复、白底描边投影面板与双卡片副标题、桌面极简 `nav#vt-tabs` 激活态高亮与手机极简顶栏一体收口（白底细边圆角条 + 透明触发器 + 浅灰滑杆块中心对齐，暗色深紫灰配色）；`MT5700_CSS_VERSION` 由 `2.46.14` 升至 `2.46.16`（`tests/terminal-command-test.js` 等同步钉住）。
  - 新增纯函数单测与实机验收断言：切换/连点/刷新后 PID 与 incarnation 不变、ubus changes 恒空、配置文件除 `ui_mode` 外逐字节不变。

### 🔧 工程与测试

- **正式发版 `v2.4.3`**: 包版本、前端版本、Rust crate 与文档站版本戳统一升至 2.4.3，推送 `v2.4.3` 附注标签触发 stable 云编译。
  - `Makefile` 的 `PKG_VERSION`、`MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `Cargo.lock` 统一升至 `2.4.3`，新增 `docs/release-notes/v2.4.3.md`、CHANGELOG 正式版提示与 Release 徽标、`README.md` 版本徽标与发布说明链接、`docs/images/readme-banner.svg` 版本字样、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播与默认版本戳。
  - `MT5700_CSS_VERSION` 最终定为 `2.46.16`（PR #71 升 `2.46.14`，本版极简收口再升 `2.46.16`）、`GLOBAL_CSS_VERSION=1.1.0`，同步相关 CSS 版本断言并更新 `tests/dual-ui-mode-test.js`、`tests/ui-review-responsive-test.js`。
  - 推送 `v2.4.3` 附注标签触发 `build-openwrt.yml` stable 云编译。

---

<a id="v2-4-2"></a>
## 🐛 v2.4.2 · 锁频与射频事务稳定性（正式版）

**发布日期**：2026-12-28 · **源码标签**：[v2.4.2](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.2) · **版本对比**：[v2.4.1...v2.4.2](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.1...v2.4.2) · **Release**：[下载页](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.4.2) · **手写说明**：[v2.4.2.md](docs/release-notes/v2.4.2.md)

> [!NOTE]
> v2.4.2 为正式版：收口 Issue #68 锁 Band 无法恢复注网、PR #69 原子射频事务与 #69/#70 复审加固，以及恢复阶段完整 `AT+CFUN=1` 应答窗口修复。WebSocket 协议版本 `protocol` 保持 `1`，对既有客户端与调用方向后兼容。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.2.md](docs/release-notes/v2.4.2.md)。

### 🐛 缺陷修复

- **锁频无法注网修复（Issue #68）**: 锁 Band 在前端、后端与定时锁频三处统一强制软锁（允许频段内小区重选与切换），消除硬锁钉死单一小区导致射频重启后无法驻网的根因。
  - ① 锁 Band（`operatetype=3`）在前端 `Parse.buildLockCommand`、后端 `rf::build_command` 与定时锁频三处统一强制 `<forbidFlag>=1`（允许频段内小区重选/切换），消除 `3,0,...` 硬锁把模组钉死在单一小区、射频重启后无法重新驻留的首要根因；锁频表单默认软锁 `1`，`type=3` 隐藏移动性下拉并给出说明，解锁回读不再刷回硬锁。
  - ② 新增后端统一射频与锁频原子事务模块 `rf.rs`，复用短信链路已验证的 `CFUN_SET_TIMEOUT=10s`、`CFUN_SWITCH_GAP=1.1s`、`RF_RECOVER_BUDGET=15s` 与 `AT+CFUN?` / `AT+CEREG?` / `AT+C5GREG?` 回读，在单一 `GatePermit` 独占事务（`atomic_section`）里跑完 `CFUN=0 → 锁频 → CFUN=1 → 回读核验`，失败强制补发 `AT+CFUN=1` 并回读确认；`AT+CFUN=1` 直发命令同步用 10s 预算。
  - ③ 新增 `lock_freq` RPC 全链路（`rpc.js` / `mt5700.uc` / ACL / ubus 签名 / Rust handler），手动锁频、解锁与扫频一键锁小区不再由前端分步发 CFUN；成功才提示，失败如实展示 `failedAt` / `failedDetail` / `radioRecovered`；手动锁频成功后抑制当前时段定时覆盖；定时锁频复用同一事务且失败不再假成功、无服务自救失败不再重置退避。
  - ④ 同步 `sms.rs` 复用公共常量与解析函数，新增 `tests/lock-freq-test.js` 与 mock-modem 端到端故障注入（3s CFUN 延迟、首次 `+CME ERROR: 50`、锁频被拒强制回滚、事务期间并发 AT 不插队）。
  - ⑤ 按 Codex P1 收口回滚预算与取消安全：修复原先正常两次 `CFUN=1` 失败后仍轮询 `wait_for_rf` 再叠加回滚补发导致最坏耗时可达 80s+、被 `ubus_rpc` 72s 外层 `timeout` 直接 drop 掉 future 而中断 `restore_radio` 的风险；改为正常阶段受单调截止时间约束（13s 窗口）+ 恢复阶段独享不可挪用的 13s 保留预算，事务本体放入独立 `tokio::spawn` 任务（外层 RPC 超时 drop 仅 detach、不 abort 回滚），回滚与回读改用不可被关闭信号取消的独立 `watch`；预算链严格对齐为 `内部目标 26s < ubus_rpc 28s < 前端 28.5s < ucode ubus.connect() 默认 30s < uhttpd script_timeout 60s`（避免超过 30s 被 ucode 报成「后端无应答」并误开 15s 熔断），未触碰射频的早期失败 `radioRecovered` 如实为 `true`；新增外层 drop future 后仍完成回滚并释放通道的 Rust 单测、`CFUN=1` 首次静默超时 e2e 与预算顺序门禁。

- **锁频原子事务审查后续加固（PR #69 复审 9 项收口）**: 收口 PR #69 复审 9 项问题：强化进程退出射频恢复屏障、失败快速回滚与严格墙钟预算切片，并补齐参数防注入与状态解析边界。
  - ① P1 退出与升级安全：`read_loop` 改用每连接独立取消信号（不再直接吃全局 `ctx`，避免 SIGTERM 后读回路先停导致模组应答无人读取）并在真正 teardown 前才关闭，`AtClient::run` 在 teardown 前、`main.rs` 在 5s 后台收尾后分别等待活动射频事务完成（`rf::wait_active_transactions`），`init.d` 显式配置 `procd_set_param term_timeout 25000` 防 procd 默认 5s SIGKILL，确保 SIGTERM/restart/升级落在 `CFUN=0` 窗口也能补发 `AT+CFUN=1` 并回读确认。
  - ② P1 快速回滚：`failed=true` 时跳过 `wait_for_rf` 直接进 `restore_radio`，不再把正常窗口剩余时间耗在 CFUN=0 空轮询上（连带避免占满通道 >8s `QUEUE_WAIT_TIMEOUT` 触发前端 `failThreshold=3` 误熔断）。
  - ③ P2 严格预算切片：`step` / `query_cfun_state` / 回读全部套外层硬墙钟 `tokio::time::timeout`，把 `COMMAND_GAP` 与 `resync_if_suspect` 前导开销纳入片内，单调截止时间不再被前导叠加顶穿；恢复阶段 `AT+CFUN=1` 的应答窗口与外层墙钟解耦，保留完整 `restore_cfun_timeout`（5s）不被固定前导扣减压成 2.8s（Codex P2 复审修复），外层墙钟仍按 `reply_t + STEP_PRELUDE_BUDGET` 且受剩余恢复保留预算封顶，并补 3.2s 慢回包回归单测。
  - ④ P2 参数防注入：`build_command` 对 `bands`/`arfcns`/`pcis`/`scs` 统一 `is_digits` 纯数字白名单，非数字（含 `\r`、引号）一律回落纯解锁常量，兑现「无 AT 注入面」。
  - ⑤ P2/P3 状态与调度细节：`wait_for_rf` 返回 `Option<bool>` 区分「读不到(None)」与「读到非 1」，`toggle=false` 读不到 CFUN 时不强发 `CFUN=1` 只如实报未核验；`parse_reg_state` 支持 `+C5GREG:` 且优先查 `C5GREG?` 回退 `CEREG?`，不再单条失败即终止注册观察；模组重连 `note_reconnect` 同步清除 `manual_lock`（NV 锁频已被清空时恢复按当前时段下发）；修正 `handle_sms` 文档注释错位；CHANGELOG 未发版补丁从已发布的 v2.4.1 移入本节；新增 6 项 Rust 回归单测与进程级 SIGTERM 退出恢复 e2e（`shutdown-rf-test.js`）、锁频失败快速回滚与 AT 注入 e2e，Node 门禁同步钉住全部契约。

- **恢复补发 CFUN=1 保留完整应答窗口**: 恢复阶段 `AT+CFUN=1` 不再扣除固定前导开销，完整保留 5s 应答窗口以覆盖慢模组 3.2s 延迟回包。
  - `step` 拆分为应答窗口 `reply_budget` 与外层总墙钟 `timeout`——常规阶段仍从预算片内扣 `STEP_PRELUDE_BUDGET`，恢复阶段 `AT+CFUN=1` 不再扣除固定 2.2s 前导（避免 5s 窗口被压成 2.8s 漏掉慢模组 3.2s 延迟 OK），外层墙钟单独按 `min(reply_t + STEP_PRELUDE_BUDGET, 剩余恢复保留预算)` 封顶。
  - mock 新增 `Reply::Delayed` 延迟回包并补 3.2s 慢回包回归单测与 Node 契约断言。

### 🔧 工程与测试

- **正式发版 `v2.4.2`**: 包版本、前端版本、Rust crate 与文档站版本戳统一升至 2.4.2，推送 `v2.4.2` 附注标签触发 stable 云编译。
  - `Makefile` 的 `PKG_VERSION`、`MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `Cargo.lock` 统一升至 `2.4.2`，新增 `docs/release-notes/v2.4.2.md`、CHANGELOG 正式版提示与 Release 徽标、`README.md` 版本徽标与发布说明链接、`docs/images/readme-banner.svg` 版本字样、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播文案。
  - 推送 `v2.4.2` 附注标签触发 `build-openwrt.yml` stable 云编译。

---

<a id="v2-4-1"></a>
## 🛡️ v2.4.1 · 安全加固与稳定性补丁（正式版）

**发布日期**：2026-12-24 · **源码标签**：[v2.4.1](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.1) · **版本对比**：[v2.4.0...v2.4.1](https://github.com/LianXia233/luci-app-mt5700/compare/v2.4.0...v2.4.1) · **手写说明**：[v2.4.1.md](docs/release-notes/v2.4.1.md)

> [!NOTE]
> v2.4.1 为正式版：把 v2.4.0 之后以「未发版补丁」形式合入 `main` 的安全与稳定性修复统一定版发布，`protocol` 仍为 `1`，对 v2.4.0 客户端与调用方完全向后兼容。
>
> 原散落在 v2.4.0 段落下的 4 条未发版补丁（WS Origin 白名单收紧、配置抽屉排版修复、DNS 下发/撤下修复、CSWSH/DNS 重绑定防护）已在下方定版条目中完整覆盖，不再于 v2.4.0 重复保留。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.1.md](docs/release-notes/v2.4.1.md)。

### 🐛 缺陷修复

- **DNS 下发/撤下定版**: 修复双栈共享接口 DNS 互相覆盖与 IPv6 撤下误删 IPv4 兜底的问题，改为批量暂存后单次原子提交 UCI。
  - ① 修复共享双栈接口（`iface_v4` 与 `iface_v6` 配成同一接口、或同时落入 v4/v6 目标集）先写纯 IPv4 列表又被纯 IPv6 列表覆盖的问题——`has6=Some(true)` 合并下发 v4+v6，`has6=None` 保留既有 IPv6 并补齐 v4。
  - ② 新增 `iface_clear_v6_dns` 只移除 `dns` 列表中的 IPv6 字面量（用于 `has6=Some(false)` 与 `uplink::on_downlink`），不再误删同接口 IPv4 兜底 DNS 与 `peerdns=0`，并修复关闭 `dns_enable` 时报告被丢弃、`reload_config` 无法重载被清接口导致运行态旧 DNS 未撤下的问题（`apply_default_dns` 如实返回 `clear_default_dns` 报告）。
  - ③ 批量应用/撤下改为 staged 写入并去重目标，末尾统一单次 `uci.commit("network")`，消除逐接口多次写 `/etc/config/network` 闪存与中间态。

### 🛡️ 安全加固

- **外部 WS 握手 Origin 可信来源白名单（CSWSH / DNS 重绑定防护定版）**: WebSocket 握手新增严格的 Origin 可信来源白名单（同源端口或 uhttpd 监听端口且 scheme 配对），拦截跨站网页与 DNS 重绑定并返回 HTTP 403。
  - `/ws` 握手在令牌校验前先校验 `Origin`——要求 `http(s)` 且主机为 `localhost` 或 IP 字面量并与 `Host` 归一化一致（`localhost` 与回环等价），再要求满足以下任一条件：① 同源端口（`Origin` 端口等于 `Host` 端口，未写端口时取 WS 实际监听端口，兼容反代）。
  - ② `scheme + port` 命中启动时经 `spawn_blocking` 从 `uhttpd.main.listen_http`/`listen_https` 读出的监听端口（外加默认 `http:80`/`https:443`，严格按 http/https 配对）。拒绝 `Origin: null`、跨站网页、DNS 重绑定域名、同 IP 其它非 LuCI 端口（如 `http://127.0.0.1:3000`）与 `https://ip:80` 端口 scheme 混用，统一返回 HTTP `403`（不升级、不占 32 连接名额）；无 `Origin` 的非浏览器客户端（Node `ws` / Python `websockets`）用法不变。含 `origin_allowed`、`parse_listen_ports` 单测与跨端口 403 真实握手测试。
  - 拒绝示例补充：同 IP 上非 LuCI 端口的其它 Web 服务页面（如 `http://192.168.1.1:9999`）亦在拦截范围内。

- **短信库容器解码溢出防护**: 短信库容器解码改用减法比较长度，杜绝伪造 `u32::MAX` 长度在 32 位目标上整数回绕引发巨量内存分配与进程终止。
  - `sms_store` 容器解码由 `header_len + plain_len` 改为与 `buf.len() - header_len` 做减法比较，伪造 `plain_len: u32::MAX` 不再在 32 位目标上整数回绕并被当作合法长度，避免走到 GB 级 `Vec` 分配路径（发布档为 `panic = "abort"`，回绕即进程终止、短信库不可用）。
  - 新增 `u32::MAX` / `u32::MAX + 1` / 精确边界长度的回归测试。

### 🎨 界面交互

- **配置抽屉标题与错误提示排版定版**: 修复配置抽屉长标题被关闭按钮遮挡及校验报错文字挤压底部按钮的问题，错误提示独占整行且空态零占位。
  - `config-drawer.js` 注入样式中 `h3` 与副标题 `p` 补 `padding-right:46px` 与断词，避开 `right:14px`、宽 34px 的绝对定位关闭按钮，修复长标题被 `×` 压住。
  - 底部按钮行加 `flex-wrap:wrap`，错误提示 `.mt5700-drawer-err` 改为 `flex:0 0 100%` 独占整行并用 `:empty{display:none}` 保证空态零占位，修复校验报错时错误文字挤压「取消 / 保存」按钮。

### 🔧 工程与测试

- **正式发版 `v2.4.1`**: 全仓版本号与文档站下载矩阵统一升至 2.4.1，推送 `v2.4.1` 标签触发正式版云编译。
  - `Makefile` 的 `PKG_VERSION`、`MT5700_UI_VERSION`、`src/rust/Cargo.toml` 与 `Cargo.lock` 统一升至 `2.4.1`，新增 `docs/release-notes/v2.4.1.md`、CHANGELOG 正式版提示与 Release 徽标、`README.md` Version 徽标、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播文案。
  - 推送 `v2.4.1` 标签触发 `build-openwrt.yml` stable 云编译。

---

<a id="v2-4-0"></a>
## ✨ v2.4.0 · 外部 WebSocket 健康摘要与连接治理

**发布日期**：2026-12-23 · **源码标签**：[v2.4.0](https://github.com/LianXia233/luci-app-mt5700/tree/v2.4.0) · **版本对比**：[v2.3.0...v2.4.0](https://github.com/LianXia233/luci-app-mt5700/compare/v2.3.0...v2.4.0) · **手写说明**：[v2.4.0.md](docs/release-notes/v2.4.0.md)

> [!NOTE]
> v2.4.0 为正式版：集中增强外部 WebSocket 健康摘要与连接治理，协议版本 `protocol` 保持 `1`，全部改动向后兼容 v2.3.0 客户端。
>
> 发布前以「未发版补丁」合入的 WS Origin 收紧、配置抽屉修复与 DNS 修复已于次日随 v2.4.1 定版，请参见 [v2.4.1](#v2-4-1)。
>
> 详细手写发版说明见 [docs/release-notes/v2.4.0.md](docs/release-notes/v2.4.0.md)。

### 🐛 缺陷修复

- **作用域告警修复与配置页体验**: 修复监听范围合法别名被误报「非法回落」日志的问题，RPC 配置页新增密钥一键复制与实时联动的连接示例提示。
  - 修复 `WsRpcScope` 合法别名 `all`/`any`/`0.0.0.0` 被误打「非法已回落 local」`warn` 日志的问题（新增 `is_known_uci` 统一判定）；LuCI「RPC 服务」区块密钥旁新增「复制」按钮（`navigator.clipboard` 失败回退选区复制与提示）与随开关/范围/端口实时联动的连接示例提示。
  - 版本号升至 `2.4.0`（`PKG_VERSION`、`Cargo.toml`/`Cargo.lock`、`MT5700_UI_VERSION`），同步更新 `docs/ws-rpc-api.md` 与 Rust/Node 测试。

### ✨ 新增功能

- **`/healthz` 模组只读摘要**: `/healthz` 健康检查新增连接数与模组信号、频段、温度、SIM 及注册状态只读摘要，严格脱敏且不额外下发 AT 指令。
  - 保留原有 `ok`/`service`/`protocol`/`rev` 四字段，新增顶层 `clients`（当前 WS 连接数）与 `modem`（`connected`、`signal` 信号、`network` 频段/下行频率/带宽与 CA `carriers` 多载波、`temperature_c` 芯片最高有效温度、`sim` 状态码与文案、`registration` 网络注册状态）。
  - 所有子字段恒在、无数据为 `null`，复用 `temp_ring::parse_chip_temp_max` 与前端同口径信号换算。严格脱敏：不输出号码、IP、IMEI/IMSI/ICCID、短信与原始小区标识；经 `StateSync::snapshot_with_rev` 单次读锁保证 `rev` 与数据一致，并按 10s 节流调用 `warm_health_cache` 只标记 6 个白名单只读缓存键活跃，绝不在请求线程下发 AT。

### ⚡ 性能优化

- **WS 心跳与订阅控制完善**: 新增 30s Ping 心跳与 90s 半开连接回收、纯 RPC 免推送模式及连接级订阅/退订方法，闲置连接不再空耗连接名额。
  - 新增协议 Ping 心跳（30s，`HEARTBEAT_INTERVAL`）与 90s 静默连接回收（`HEARTBEAT_TIMEOUT`，以收到客户端任意帧刷新活跃时间，正常回 Pong 的客户端不受影响），自动释放半开连接占用的 32 连接名额。
  - 支持 `/ws?push=0`（兼容 `false`/`off`/`no`）纯 RPC 模式与连接级 `subscribe`/`unsubscribe` 方法（读循环同步处理，不占 16 信号量、不走 120s 超时；`subscribe` 先发全量 `FLAG_RESYNC` 快照再发应答）；显式 `resync` 入队快照后同步 `gate.mark_resynced(rev)` 清除冗余补发。

### 🔧 工程与测试

- **正式发版 `v2.4.0`**: 发布说明、版本徽标与下载链接统一升至 2.4.0 并推送 `v2.4.0` 标签触发 stable 云编译。
  - `docs/release-notes/v2.4.0.md`、CHANGELOG 正式版提示与 Release 徽章、`README.md` Version 徽标、`docs/index.html` 版本徽标与 12 处下载链接、`docs/assets/app.js` 轮播文案统一升至 `2.4.0`（资产后缀 `2.4.0-r1`）；推送 `v2.4.0` 标签触发 `build-openwrt.yml` stable 云编译。

---

<a id="v2-3-0"></a>
## 🌡️ v2.3.0 · 芯片温度内存环形缓存共享

**发布日期**：2026-12-23 · **源码标签**：[v2.3.0](https://github.com/LianXia233/luci-app-mt5700/tree/v2.3.0) · **版本对比**：[v2.2.1...v2.3.0](https://github.com/LianXia233/luci-app-mt5700/compare/v2.2.1...v2.3.0) · **手写说明**：[v2.3.0.md](docs/release-notes/v2.3.0.md)

> [!NOTE]
> v2.3.0 新增芯片温度内存环形缓存共享：外部风扇等插件无需占用 ubus 或 AT 通道即可同频只读模组结温，协议与既有 RPC 保持不变。
>
> 格式契约与推荐读取策略见 [docs/temp-ring-cache.md](docs/temp-ring-cache.md)，手写发版说明见 [docs/release-notes/v2.3.0.md](docs/release-notes/v2.3.0.md)。

### ✨ 新增功能

- **芯片温度内存环形缓存共享（90s / 1 分 30 秒周期）**: 后端每 90s 将芯片最高有效结温写入 32 槽位 tmpfs 内存环形缓存文件，供外部插件免 ubus/AT 通道只读温度。
  - `mt5700d` 新增 `temp_ring.rs` 常驻导出任务，每 90 秒经 `StateCache`（低优先级、AT 队列互斥）读取 `AT^CHIPTEMP?` 最高有效结温并压入 32 槽位 `VecDeque` 内存环形缓冲（48 分钟历史），以「同目录临时文件 + rename + 0644」原子写入 tmpfs `/var/run/mt5700d/chiptemp-ring`。
  - 失败/忙时仅保留旧样本重写、**不推进 `updated`**，供风扇插件同频只读、无数据显示「无数据」。同步任务纳入 `ctx` 取消与 5s 超时 `await`，同步 I/O 放入 `spawn_blocking`；版本号与下载矩阵升至 `2.3.0`，独立发布说明见 `docs/release-notes/v2.3.0.md`。
  - 独立导出目录位于 tmpfs `/var/run/mt5700d/chiptemp-ring`，外部插件只读该文件即可获取温度，免 ubus 调用与额外 AT 下发。
  - 环形缓冲 32 个样本按 90s 周期可覆盖 48 分钟历史；同步 `fs` 写入统一放入 `spawn_blocking`，时间戳统一 `nettime::now_ts()`。

---

<a id="v2-2-1"></a>
## 🎨 v2.2.1 · 短信中心界面与移动端排版优化

**发布日期**：2026-12-19 · **源码标签**：[v2.2.1](https://github.com/LianXia233/luci-app-mt5700/tree/v2.2.1) · **版本对比**：[v2.2.0...v2.2.1](https://github.com/LianXia233/luci-app-mt5700/compare/v2.2.0...v2.2.1) · **手写说明**：[v2.2.1.md](docs/release-notes/v2.2.1.md)

> [!NOTE]
> v2.2.1 为界面维护版本：集中修订短信中心在桌面、平板与手机端的排版、空态展示与夜间模式可读性，协议与后端行为不变。以下按主题归类整理。
>
> 手写发版说明见 [docs/release-notes/v2.2.1.md](docs/release-notes/v2.2.1.md)。

### 🎨 界面交互

- **短信中心 UI 与移动端排版优化**: 全面优化短信中心桌面与移动端排版：隐藏遮挡输入框的主题悬浮操作条、窄屏会话满屏适配、专属空态与夜间气泡对比度修复。
  - ① 桌面+手机一律隐藏主题 fixed 的「重置 / 保存 / 保存并应用」操作条与右侧悬浮工具条（此前桌面上直接压住输入框与发送键，发送键被完全盖住），CSS `body:has()` 之外补 JS 兜底并在离开时恢复。
  - ② ≤600px 用 `100vw` 负边距越过主题 maincontent 留白让会话窗真正满屏，≤820px 去掉 `.mt5700-app` 外套内边距，输入区/底部按钮补 `safe-area-inset-bottom`。
  - ③ 会话顶栏重排：标题/通道/状态徽章可收缩省略，徽章改长短两套文案按屏宽切换（窄屏显示「优先模式 · Ns」），返回键与搜索图标改内联 SVG，修复 360–390px 下「短信」被挤成竖排、徽章与「刷新 / 批量删除」重叠。
  - ④ 新增短信页专用空态（圆形图标底 + 主副文案 + 「＋ 新建短信」主按钮）、存储占用细条、会话激活左指示条、解析失败预览预警色。
  - ⑤ 修复解析失败会话（号码为空）在未选中时被误高亮为当前会话、点开后标题仍显示「请选择联系人」的问题（改为按 `selectedKey` 判定）。
  - ⑥ 修复夜间模式发出气泡时间戳（深灰字压蓝底）读不清、发出气泡改为渐变蓝并提升时间/删除键对比度；`MT5700_CSS_VERSION` 2.46.12 → 2.46.13，同步 `usage-source-test.js` / `terminal-command-test.js` 基线，并修正 `sms-center-render.js` 的 `classList` 桩（此前 add/remove/toggle 改错对象）。

- **版本号提升与发版**: 全仓版本号统一升至 2.2.1 并补齐独立发布说明与测试基线，推送标签触发正式版云编译。
  - 版本 2.2.0 → 2.2.1（`Makefile` `PKG_VERSION`、`compat.js` `MT5700_UI_VERSION`、`Cargo.toml` / `Cargo.lock`、`README` / `CHANGELOG` 徽章、`docs/index.html` 下载矩阵与 `docs/assets/app.js` 轮播文案同步），`tests/usage-source-test.js` 版本戳断言同步。
  - 新增 `docs/release-notes/v2.2.1.md` 发版说明；推送 `v2.2.1` 标签触发 `build-openwrt.yml` 正式版云编译。

---

<a id="v2-2-0"></a>
## 🚀 v2.2.0 · Rust 原生后端与外部 WebSocket RPC

**发布日期**：2026-12-16 · **源码标签**：[v2.2.0](https://github.com/LianXia233/luci-app-mt5700/tree/v2.2.0) · **版本对比**：[v2.1.3...v2.2.0](https://github.com/LianXia233/luci-app-mt5700/compare/v2.1.3...v2.2.0) · **手写说明**：[v2.2.0.md](docs/release-notes/v2.2.0.md)

> [!NOTE]
> v2.2.0 将 LuCI 插件主体迁移至 Rust/Tokio 原生后端，并补充供外部服务与插件接入的 WebSocket RPC。下方按主题归类，同主题内按日期倒序排列。
>
> 版本发布时 Task 19（实机长跑验收）状态为 `in_progress`：已完成 CI APK 首轮实机回归，剩余物理 USB 热插拔与 ≥24h 长跑验证；该状态为发版时点记录。
>
> 手写发版说明见 [docs/release-notes/v2.2.0.md](docs/release-notes/v2.2.0.md)。

### 🐛 缺陷修复

- **实机部署与 Task 19 首轮回归**: 在 H5000M 实机完成安装、升级、启停与卸载全流程回归，并修复 USB 网卡误判与 rpcd 缓存残留两项问题。
  - 分支 CI `build-openwrt.yml` preview 通道产出 `aarch64_cortex-a53` APK（`preview-9b97a12`），在 Hiveton H5000M / ImmortalWRT SNAPSHOT 实机完成安装、升级重装、启停、卸载与重装（备份至 `/root/mt5700-preinstall-20261215/`）。实机发现并修复：① `detectUsbNetdev` 误判 sysfs 相对 `device` 链接使 `netrate` 落到平台 WAN 口 `eth1`，改按 `device/subsystem=bus/usb` 判定并补真实实现单测（`d1895d3`）。
  - ② 卸载后 rpcd 缓存 `mt5700` 对象，`postrm` 补 `rpcd reload`（`9b97a12`）。
  - **实机通过**：`mt5700d` ubus 对象与 `at`/`batch`/`sms`/`usage`/`netrate`/`logs`/`usb`/`task_list`/`events`（rpcd 与直调）、无 8765 监听、`websocket_auth_key` 鉴权与 CLI 注入、`--on-uplink`/`--reload-config`/`--sync-serial-by-id`/`ensure_interfaces`、网口/`usb` hotplug 过滤（remove/bind 0s、add 10s 拉起）、旧配置与防火墙规则保留、`migrate-state=version=2`、卸载保留配置、IPv4 连通、RSS 约 2.9 MB/10 线程。
  - **未完成**：物理 USB 拨插与 ≥24h 长跑（Task 19 `in_progress`）。

- **全量代码审查修复**: 完成覆盖 AT 通道并发、短信归档安全、UCI 契约、运行时锁、日志脱敏与前端 XSS 的全量审查修复并补齐回归测试。
  - ① AT 通道：队列重试防重入死锁、事件轮询在途守卫防 seq 回放、探活 3 次超时降级、超时预算三层对齐。
  - ② 短信：PDU DCS 字符集前后端对齐、udLen 与正文同口径、SCTS 时区保留、归档三态保护+写锁+独占临时名+`spawn_blocking`。
  - ③ 配置/调度：UCI 匿名段命名对齐 libuci、包名路径穿越拦截、流量清零基线防复活、重连静默期与 SINR=0 判定修正。
  - ④ 运行时：ringlog/EventBus 序号锁内自增、`on_uplink` 原子锁+陈锁抢占、iface hotplug 限 `ifup/ifupdate` 并加 15s 限频。
  - ⑤ 安全：通知/QQ 凭据与 openid 日志脱敏、DMZ IPv4 校验、USSD GSM7 字母表+0x1B 扩展。
  - ⑥ ucode/构建：`parseNum` 保留浮点、RPC 临时文件 `wx`+0600、8KB 行长预检、CI shebang 门禁覆盖 rc.common。
  - ⑦ 前端：状态表格 XSS 转义、短信/日志/PIN/FOTA 交互修复与探活增量事件。新增 `rpc-queue`/`parse-dcs`/`parse-ussd` 等回归测试；验证：`cargo test` 482 passed、clippy 零告警、Node 42 文件全绿。

### ✨ 新增功能

- **外部 WebSocket RPC 服务（axum + 二进制状态同步）**: 新增基于 axum 的外部 WebSocket RPC 服务（默认端口 6767、默认关闭），复用 ubus 业务分发并以二进制帧同步状态快照与增量。
  - ① 配置页「调制解调器连接 → RPC 服务」新增总开关（默认关闭）、监听范围（本机 `127.0.0.1` / 局域网 `0.0.0.0`）与端口（默认 `6767`，1~65535 可自定义），持久化到 UCI `ws_rpc_enabled`/`ws_rpc_port`/`ws_rpc_scope`；保存/重载时随进程优雅重启完成启停与监听切换，绑定失败只记日志、不影响 LuCI。
  - ② 新增 `src/rust/src/ws_rpc.rs`：`axum 0.8`（`axum::extract::ws` / `tokio-tungstenite 0.29`）+ 明文 `ws://`，固定 10 字节头（`msg_type`/`flags`/`rev` 大端）+ JSON 载荷，定义 `SNAPSHOT`/`DELTA`/`REQUEST`/`RESPONSE` 与 `FLAG_JSON`/`FLAG_RESYNC`；`StateSync` 用 `tokio::sync::RwLock` 维护全量状态与 `rev`，`broadcast` 扇出预序列化 `bytes::Bytes` 增量帧，连接级有界 `mpsc`（64 帧）以 `try_send` 处理背压，溢出/广播滞后时丢弃并自动补发重同步快照，写出带 10s 超时；`tracing` 事件经 `tracing-subscriber` 自定义 Layer 桥接项目统一 logger；项目无自定义分配器机制，保持默认分配器。
  - ③ 统一 API：复用 `RpcServer::dispatch_ws_call`，除 `ping`/`state`/`resync` 控制方法外，方法名/参数/返回/错误码与 ubus 通道一致；握手使用 `websocket_auth_key`（`?token=` 或 `Authorization: Bearer`，失败返回 401；现已与 ubus 认证解耦，见同日后一条记录），限制 32 连接、256 KiB 消息、16 并发请求；`/healthz` 返回协议版本与 `rev`。
  - ④ 状态采集无客户端时不额外下发 AT，有客户端时仅激活核心白名单缓存键；新增 `docs/ws-rpc-api.md` 接口文档与 `tests/ws-rpc-config-test.js` 契约门禁，同步 README/AGENTS/THIRD-PARTY-NOTICES。
  - **验证**：Windows `cargo test --locked` 551 passed/2 ignored、Linux（WSL Rust 1.98）621 passed（另 1 项既有 root 权限测试在 root 环境不适用，非代码回归）+ 双端 clippy 零告警；WSL 真实后端启动冒烟（401 鉴权、Snapshot、ping/state、错误信封、`/healthz`、SIGTERM 后端口关闭）通过。
  - Node 37 项测试、static-check 5 项与 mock e2e 41/41 全绿；`cargo-deny` licenses/sources/bans 通过；`cargo zigbuild` x86_64-musl release 构建通过（3.89 MB，约 +0.42 MB）。

### 🎨 界面交互

- **重构 GitHub Pages 文档站（`docs/`）**: 文档站剥离 Tailwind CDN 运行时编译，拆分为原生 HTML/CSS/JS 并新增日夜间切换、实机图赏筛选与完整下载矩阵。
  - 剥离 `cdn.tailwindcss.com` 运行时编译依赖，拆分为独立 `docs/index.html` + `docs/assets/style.css` + `docs/assets/app.js`；补齐站内日间/夜间模式一键切换、外观透光度调节与纯享壁纸模式；交互控制台更新为真实 MT5700M 9 条高频只读 AT 指令、HiDPI 速率波形、7 通道点击高亮、扫频/短信页内弹窗（替代 `alert`/`prompt`）。
  - 实机图赏支持分类筛选与键盘 Lightbox 浏览；下载矩阵补齐 `aarch64_generic` 并修正 Debian 链接指向 `debian-v1.32.13`。

### ♻️ 架构重构

- **RPC 认证解耦与独立 WebSocket 令牌配置**: 新增独立的 WebSocket 认证密钥配置并与 ubus 内部认证密钥彻底解耦，支持配置页随机生成 192-bit 令牌。
  - ① 新增 UCI `ubus_auth_key`（默认空字符串）承载后端 ubus 对象内部认证，rpcd ucode 注入、`RpcServer`/CLI 校验均改读该键；`websocket_auth_key`（默认空字符串）仅用于外部 WebSocket 握手，二者互不复用、互不回退。`dispatch_ws_call` 改为直接执行统一业务分发并剥离 `auth_key`，外部 WS 认证不再经过 ubus 认证；两键留空均表示不校验（`lan` 监听且 WS 令牌为空时启动日志告警）。
  - ② 配置页「RPC 服务」新增独立「WebSocket 认证密钥」控件（手动输入 + 「随机生成」按钮，`crypto.getRandomValues` 生成 192-bit base64url 令牌）并保留「LuCI 内部认证密钥」控件；保存/回填持久化，默认值为空字符串。
  - ③ 同步 `docs/ws-rpc-api.md`、README、AGENTS 与契约测试；mock e2e 夹具分别配置两键以验证 loopback 认证仅使用 `ubus_auth_key`。
  - **验证**：Windows `cargo test --locked` 552 passed/2 ignored、Linux（WSL Rust 1.98）622 passed（另 1 项既有 root 权限测试在 root 环境不适用）且双端 clippy 零告警；`ws_rpc` 新增空令牌匿名连接集成测试通过；Node 37 项测试与 static-check 5 项全绿。
  - mock e2e 41/41（夹具两键取不同值，认证仅使用 `ubus_auth_key`）；`cargo zigbuild` x86_64-musl release 通过（3.90 MB）；`checks.yml` 全绿。
  - **实机部署**：分支 CI run `49513778531`（tag `preview-9615049`）产出 `aarch64_cortex-a53` APK 并安装至 Hiveton H5000M / ImmortalWRT SNAPSHOT（配置备份 `/root/mt5700-preinstall-20261215-1800/`）。
  - 配置差异仅 RPC 块，替换 `.apk-new` 后服务正常、`mt5700d` ubus 对象在册、无 8765 监听。实机以 `ubus_auth_key=ubus-key-123`/`websocket_auth_key=ws-key-456` 启用 `ws_rpc_scope=lan`：直调 `mt5700d.at` 无密钥被拒（-32001）、带 ubus 密钥成功、rpcd 代理成功。
  - 宿主 Node 实测无令牌/ubus 密钥/错误令牌均 401，`?token=ws-key-456` 与 Bearer 均成功收到 `SNAPSHOT`（flags 0x3）并完成 `ping`。
  - 清空 `websocket_auth_key` 后匿名 WS 可连且启动日志 warn，ubus 仍拒绝无密钥调用、`--on-uplink` rc=0；恢复默认配置（`ws_rpc_enabled=0`、`local`、两键空）后端口关闭，`at`/`netrate`（eth2）/`usage`/`logs`/`events` 正常，RSS 约 3.2 MB。

- **RPC 单一 ubus 传输、跨平台与兼容修复**: 移除生产 TCP 8765 监听及端口预检，RPC 统一走进程内 ubus，同时修复 Windows 宿主构建与多项包管理兼容问题。
  - ① 生产 TCP 监听（127.0.0.1:8765）、ucode `/proc/net/tcp` 端口预检及 `websocket_port`/`websocket_bind`/`websocket_allow_wan` 业务语义全部移除，RPC 仅走 rpcd 进程内 ubus 对象 `mt5700d`（旧 UCI 键忽略）；前端去掉端口/监听范围配置；不再生成 `at_rpc_wan_allow` 规则；e2e 改用测试专用 `MT5700_TEST_RPC_PORT`。
  - ② 修复 Windows 宿主构建失败：`poststart`/`modemif`/`migrate`/`uplink`/`firewall` 按平台拆分，`system::firewall` 改为跨平台纯 UCI 逻辑（仅 ubus reload 限 Linux），非 Unix 文件锁补 create 语义。
  - ③ 兼容修复：USB hotplug 补回 `ACTION=add` 过滤；CLI 查询 IPv6 携带 `websocket_auth_key`；`--reload-config` 在 DNS 变更后对已有地址接口补 ifup；`prerm`/`postrm` 兼容 apk 空参数卸载；修复 mock 模组未对 `PDU+Ctrl+Z` 即时提交的夹具缺陷。
  - **验证**：Windows 535 passed/2 ignored、Linux 606 passed/2 ignored、双端 clippy 零告警、x86_64-musl zigbuild 冒烟、Node 36 与 static-check 5 项全绿、mock e2e 41/41；`checks.yml` run 49493140523 四个 job 全 success，Gitleaks 通过。

- **Task 16：包管理器生命周期钩子**: 重构 `preinst`/`postinst`/`prerm`/`postrm` 生命周期钩子，升级不再停服或删配置，卸载严格按包管理器参数区分。
  - `preinst` 仅备份旧配置；`postinst` 按 `--migrate-legacy` → `--init-defaults` → 合并 `.apk-new`/`.opkg-new` → enable/restart → `--ensure-interfaces` 执行；新增 `prerm`/`postrm`，仅 remove 时停服、disable、清 rc.d 链接并 reload rpcd，升级不停服、不删配置/迁移标记/日志。
  - **验证**：`sh -n` 四钩子、`package-hooks-test`、Node 35 与 static-check 5 项；apk 安装/升级/卸载实机验证见 2026-12-15 条。

- **Task 15：rpcd ucode RPC 改走进程内 ubus**: rpcd ucode 插件彻底移除 shell/nc 子进程与临时文件，单条与批量调用统一改为进程内 `ubus.call`。
  - `mt5700.uc` 删除 `fs.popen(nc/uci/sh)`、nc/timeout 探测与 `/tmp` 请求文件，单条与 batch 统一 `ubus.call('mt5700d', …)`；UCI 读取改 `ucode-mod-uci` cursor，WAN/USB 枚举改 `fs.lsdir`/`readlink`，保留 15s 熔断；RPC 方法名、参数与返回字段不变。
  - **验证**：TR grep 三项归零、static-check 5 项、Node 34 测试全绿；后续去端口预检与实机 ubus 验证见 2026-12-15 条。

- **Task 14：默认配置兜底迁入 Rust**: 新增 `--init-defaults` 命令由 Rust 完成默认配置兜底与缺失段补齐，`uci-defaults` 仅保留调用。
  - 默认值仍由包内 `/etc/config/mt5700d` 提供，新增 `mt5700d --init-defaults`（已有配置且含 `config` 段则保留；文件缺失优先从 `/rom` 恢复整份默认，否则写最小段；缺段追加不丢其它段）；`uci-defaults` 仅保留调用与 enable 断言。
  - **验证**：`cargo test` 606 passed/2 ignored（+3）、clippy 零告警、static-check 5 项、Node 34 全绿、伪 UCI 目录 CLI 实测；实机覆盖见 Task 19。

- **Task 13：移除 on-uplink.sh、migrate-legacy 迁 Rust**: 删除 on-uplink 与旧配置迁移两个 shell 脚本，IPv6 判定、数据搬迁、旧规则清理与失败回滚全部迁入 Rust。
  - 拨号就绪后 `atclient` 直接查 `AT+CGPADDR`/`AT+CGDCONT?` 判 IPv6，再同进程 `spawn_blocking` 调 `poststart::on_uplink_known`；新增 `migrate.rs`（7 测试）移植配置恢复/改名、短信归档与用量搬迁、旧防火墙规则清理、旧 `at-webserver` 服务/进程/文件清理，加 `/etc/mt5700d/migrate-state` 版本标记与失败回滚。
  - 删除两个 libexec 脚本并同步构建/文档。
  - **验证**：`cargo test` 603 passed/2 ignored（+7）、clippy 零告警、Node 34 与 static-check 5 项全绿；实机旧版升级迁移见 2026-12-15 条。

- **Task 12：hotplug 脚本变薄**: USB 与网口 hotplug 脚本缩减为 4 行转发胶水，VID/PID 过滤、防自激与接口拉起决策全部迁入 Rust。
  - `usb/99-mt5700d` 与 `iface/99-mt5700d` 缩为 4 行转发胶水，只调 `mt5700d --hotplug-usb`/`--hotplug-iface`；VID/PID 过滤、10s 枚举等待、USB 网卡归属、15s 防自激、有地址跳过与 ifup 决策全部迁入 `poststart.rs`，新增 3 个单测。
  - **验证**：`cargo test` 596 passed/2 ignored（+3）、clippy 零告警、Node 34、static-check 5 项、`sh -n`；实机 hotplug 路径见 2026-12-15 条。

- **Task 11：init.d 业务逻辑迁移**: init.d 由 1697 行缩减至约 150 行纯 procd 生命周期骨架，串口绑定、DNS、启动编排与 7 个 CLI 动作迁入 Rust。
  - init.d 由 1697 行缩至约 150 行，仅保留 procd 生命周期、`EXTRA_COMMANDS` 同名转发与开机注册自愈；串口绑定、接口解析/创建/ifup 预算、默认 DNS 与 IPv6 判定、拨号协同与目录锁、启动编排与 7 个 CLI 动作、旧进程清理全部迁入 Rust。
  - **验证**：`cargo test --locked` 593 passed/2 ignored（+33）、clippy 零告警、Node 34 与 static-check 5 项全绿、`sh -n`；实机 `service` 与 CLI 验证见 2026-12-15 条。

- **Task 10：防火墙模块（UCI + fw4 协作）**: 新增 Rust 防火墙模块，仅修改 `firewall` UCI 并经 ubus 触发 `firewall.reload`，不直接改写 nftables。
  - 新增 `system/firewall.rs`，仅改 `firewall` UCI 包并经 ubus 调 `firewall.reload`，不直接写 nftables——上行区域三级判定、缺区补建 `lan`/`wan` 与转发、仅登记 `network` 包真实接口、按 `RULE_NAMES` 清理后按开关重建规则，字段与顺序对齐 init.d；新增 `Uci::add_anonymous`（libuci 同款匿名段命名/增量/导出语义）。
  - **验证**：`cargo test --locked` 560 passed/2 ignored（+10，含逐字 `uci show` 对照与假 ubusd 校验）、clippy 零告警、Node 34 与 static-check 5 项全绿；2026-12-15 起不再生成 `at_rpc_wan_allow` 规则。

- **Task 9：USB/串口 uevent 监听与 by-id 设备管理**: 新增 netlink uevent 监听、串口去抖扫描与 `/dev/serial/by-id` 稳定路径维护，只清理陈旧链接避免空窗。
  - 新增 `system/serial.rs`（USB 串口扫描与 `/dev/serial/by-id` 维护，命名逐字段对齐 init.d `sync_serial_by_id`，只删陈旧链接避免链接空窗）、`system/uevent.rs`（`NETLINK_KOBJECT_UEVENT` 多播、去重、`Resync`、断连重连、200ms 可停）与 `serialwatch.rs`（启动全扫 + 800ms 去抖 + 30s 补偿 + 降级重试）。
  - **验证**：`cargo test --locked` 550 passed/2 ignored（+15）、clippy 零告警、Node 34 与 static-check 5 项全绿；实机 by-id 4 链接验证见 2026-12-15 条。

- **Rust 原生迁移基础阶段（Task 1–8）**: 确立纯 Rust 原生路线（纯 Rust UCI/ubus 客户端、rtnetlink 与 system 抽象层），完成后端 RPC 对象与方法注册。
  - ① Spike 验证原生接口可行，确定纯 Rust 路线（UCI 不链接 libuci、ubus 用 `ubus` crate、rpcd 走 ucode 进程内 ubus）。
  - ② 新增 `system` 抽象层（filesystem/process/logging，双端可编译）。
  - ③ 纯 Rust UCI（解析/导出/增量文件/flock/匿名段命名对齐 libuci，`MT5700_UCI_DIR` 可重定向），9 处外部 `uci` 调用全部迁移。
  - ④ 纯 Rust ubus 客户端/事件监听，后端注册 `mt5700d` 对象（15 RPC 方法 + `task_status`/`task_cancel`/`task_list`）。
  - ⑤ rtnetlink 网络查询与事件、sysfs 兜底与 WAN 归属判定。
  - **验证**：随 Task 9–20 复跑（Linux 606 passed/2 ignored、Windows 535 passed/2 ignored、Node 36 与 static-check 5 项全绿、mock e2e 41/41）。

### 🔧 工程与测试

- **Release 正文精简为「全部软件包下载链接」表**: GitHub Release 正文精简为全部软件包下载表与资产指引，安装命令统一收敛至 `ARCH-GUIDE.txt`。
  - 按维护者要求，自动生成部分只保留 3 架构 × 8 包下载表及 `ARCH-GUIDE.txt` / `SHA256SUMS` 指引，移除「双前端单包」「安装（复制即用）」章节、A/B 命令块与折叠的 apk/ipk 命令；安装命令与切换步骤统一见资产 `ARCH-GUIDE.txt`，并同步 `docs/release-notes/v2.2.0.md` 中的引导句。
  - **验证**：本地按正式资产列表模拟生成正文 72 行；`v2.2.0` Release 正文已更新（72 行、26 资产不变）。

- **Release「安装（复制即用）」文案优化**: 安装文案改为三步引导并提供可直接复制的 apk/ipk 双前端命令，修正原先「仅改后缀」的误导提示。
  - `build-openwrt.yml` 的发布说明生成段改为三步引导（① 一条命令确认架构并附输出对照表 →。
  - ② 说明 A 标准 / B Deck 前端二选一 →。
  - ③ 按架构复制命令）；每个架构只露出 A/B 两段国内加速 apk 命令，GitHub 直连命令折叠进 `<details>`；每个架构末尾新增 ipk / opkg 折叠块，提供标准 / Deck 两套可直接复制的 `wget` + `opkg install` 命令（修正原先仅提示「把 .apk 换成 .ipk」但 URL 与包名格式不同的误导）；页脚补充安装后刷新 LuCI、签名提示与 `SHA256SUMS`/`ARCH-GUIDE.txt` 指引，并去掉重复的 `--simulate` 说明。同步重建 `v2.2.0` Release 正文（资产保持 26 个不变）。
  - **验证**：`bash -n` 发布说明脚本通过；本地按正式资产列表模拟生成的正文与手写摘要逐行一致（前 52 行），`v2.2.0` Release 更新后 363 行、26 资产，`Checks` 全绿。

- **CI 双前端单包发布（标准前端 / Deck 前端）**: 单次 CI 构建同时产出标准前端与 Deck 前端单包并强制校验后端二进制一致，产物矩阵扩展至 12 个主包与双套中文语言包。
  - ① `build-openwrt.yml` 新增 `resolve-deck` 作业，把 `LianXia233/luci-app-mt5700deck` 引用解析为固定提交 SHA（默认 `master`，`workflow_dispatch` 新增 `deck_ref` 输入），6 个矩阵 job 检出同一份前端源码到 `deck-src/`。
  - ② `scripts/sdk-build.sh` 在单次构建内先编标准包 `luci-app-mt5700`，从安装树（`.pkgdir`/ipkg）取出 `usr/bin/mt5700d` 注入 Deck 变体包 `luci-app-mt5700deck`（版本跟随后端 2.2.0-r1，前端取 deck 仓库 `htdocs/po/menu.d/acl.d`，后端取本仓库 etc/rpcd ucode/许可证），并强制比对两个包安装树内 `mt5700d` 的 sha256；`package-hooks.mk` 抽取两包共用的 conffiles/preinst/postinst/prerm/postrm；`packaging/deck/Makefile.in` 与来源说明 `DECK-FRONTEND-NOTICE.txt` 模板化生成。
  - ③ 产物白名单、架构闸门、Release 完整性门禁扩展为 12 个主包（3 架构 × apk/ipk × 双前端）+ 两套中文语言包；Release 说明与 `ARCH-GUIDE.txt` 增加双前端对照表、A/B 两套安装命令、切换步骤与「只装一个」警示。
  - ④ 同步 README、`docs/index.html`、`docs/release-notes/v2.2.0.md`、AGENTS。
  - **验证**：`Checks` run `49731796522`（main `89b9310`）静态检查/单元测试/Rust/mock e2e/许可证审计全绿。
  - `build-openwrt.yml` preview run `49731715262`（`0099203`）6 个矩阵构建 + 统一发布全 success，产出 26 个资产（12 个主包 + 12 个语言包 + `ARCH-GUIDE.txt` + `SHA256SUMS`），当次 resolve-deck 固定 Deck 前端为 `LianXia233/luci-app-mt5700deck@6442b9a`。
  - 随后 stable run `49733073309`（`5fc0fa4`）解析到 deck `master` 新提交 `1b421e4` 并成功重建正式版 `v2.2.0`（26 个资产、latest，Release 正文与 `ARCH-GUIDE.txt` 同步更新）。
  - 抽检 x86_64 与 aarch64_cortex-a53 的 ipk：`luci-app-mt5700` / `luci-app-mt5700deck` 内 `usr/bin/mt5700d` sha256 逐字节一致（x86_64 `919c27a7…`、aarch64_cortex-a53 `7b9e2dee…`），`Depends` 均为 `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci` 且不依赖另一前端主包，`conffiles`（`/etc/config/mt5700d`）与 postinst/preinst/prerm/postrm 脚本齐全、服务脚本权限 0755。
  - apk 同组合后端 sha 一致（x86_64 `2f81fe83…`，3884752 B）。同步修复 Release 说明在预览 tag 下无法匹配带 emoji 的 CHANGELOG 标题（`## 🚀 v2.2.0 · …`）导致正文回退为空的问题。

- **Task 20：Shell 依赖审计与最终报告**: 设备端脚本由 1946 行收敛至 267 行胶水层，业务逻辑外部命令清零并新增可复跑的 Shell 依赖审计脚本。
  - 新增可复跑脚本 `scripts/audit-shell-deps.sh`（迁移审计文档已清理）。
  - 设备端脚本 1946 行 → 267 行（业务逻辑 0），`fs.popen` 13→0、`/bin/sh -c` 2→0、`nc` fork 6→0、`/tmp` 请求文件 3→0，生产路径外部命令仅 `modprobe`（另 2 处 `ip` 仅测试用）；报告含实机验收清单，Task 19 当时因无写入授权标 `blocked`（2026-12-15 已转 `in_progress`）。

- **Task 18：交叉编译与打包**: 完成 OpenWrt 24.10.8 mediatek-filogic SDK 交叉编译与打包验证，运行依赖仅扩为系统组件。
  - 24.10.8/mediatek-filogic SDK 编译 rc=0，产出 `luci-app-mt5700_2.1.3-r1_aarch64_cortex-a53.ipk`（2.68 MB，包内 aarch64 静态 ELF 3.08 MB）；`Depends` 扩为 `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci`（均系统组件，无新增链接库）。
  - `sdk-build.sh` 排除 `src/rust/target`、限定产物路径、支持 `MT5700_SDK_DIR`，`cargo build` 加 `--locked`。
  - **验证**：rc=0、ARCH `MATCH=yes`、Node 36 与 static-check 5 项全绿；APK 与多架构矩阵由后续 CI preview 构建覆盖（见 2026-12-15 条）。

- **Task 17：测试与门禁同步**: 补充 ucode RPC 传输与包生命周期钩子测试，同步静态门禁与 AGENTS 约束。
  - `netrate-interface-test` 改 uci cursor 桩、`hfreq` 改 ubus 透传；新增 `ucode-rpc-transport-test`（ubus 直调、禁 `fs.popen`/`sh -c`）与 `package-hooks-test`（钩子生命周期）；`AGENTS.md` 补充 rpcd ucode 约束。
  - **验证**：Node 36 全绿、static-check 5 项、`sh -n` 钩子、Rust 606 基线与 clippy 零告警，无新增依赖；CI 全绿见 `checks.yml` run 49493140523。

- **依赖维护**: 同步测试工具依赖锁定元数据。
  - 同步测试工具依赖锁定元数据。

- **修复轮推送与第三轮复验**: 完成审查修复的非强制推送与第三轮复验，核对 Rust 侧外部命令调用归零与 RPC 方法数等硬指标。
  - 2026-12-08 审查修复（39 文件 +2429/−389）经用户确认以 GitHub Git Data API 非强制推送（`9e42af0`，父 `677bf78`、树 `856a5e9`）；Windows 宿主复跑 `cargo test` 482 passed/2 ignored、clippy 零告警、Node 42 文件全绿。
  - 硬指标核对：Rust `Command::new("uci")` 归零、无 libuci、`RPC_METHODS` 18 方法、生产外部命令为零（`ip`×2 仅 `#[test]`）；Linux-only 运行时与实机未复跑，详见审计 §14.9。

---

<a id="v2-1-3"></a>
## 🚀 v2.1.3 · 夜间模式配置抽屉可读性修复

**发布日期**：2026-11-27 · **源码标签**：[v2.1.3](https://github.com/LianXia233/luci-app-mt5700/tree/v2.1.3) · **版本对比**：[v2.1.2...v2.1.3](https://github.com/LianXia233/luci-app-mt5700/compare/v2.1.2...v2.1.3) · **手写说明**：[v2.1.3.md](docs/release-notes/v2.1.3.md)

> [!NOTE]
> 夜间模式配置抽屉可读性专项修复，无协议变更。手写发版说明见 [docs/release-notes/v2.1.3.md](docs/release-notes/v2.1.3.md)。

### 🐛 缺陷修复

- **修复普通模式夜间配置抽屉文字看不见（#63）**: 修复普通模式下夜间配置抽屉浅底浅字看不见的问题（#63），改用正确的浮层背景变量并补齐暗色对比度规则。
  - `config-drawer.js` 此前将抽屉背景兜底写为未定义的 `--at-panel-bg`（在普通模式下回落为浅灰 `#f7f7fa`），而文字继承了 `at.css` / `mt5700.css` 在 `html.at-dark` 下的浅色 `--at-text` / `--mt5700-text`，导致暗色主题下出现「浅底浅字」无法辨认。
  - 改用 `--mt5700-float-bg` 兜底并补充 `html.at-dark .mt5700-drawer` 暗色背景/文字、`color:inherit` 关闭按钮及暗色错误提示/取消按钮对比度，同步更新 `tests/config-drawer-test.js` 回归断言。

---

<a id="v2-1-2"></a>
## 🚀 v2.1.2 · AT 命令库与终端命令区重构

**发布日期**：2026-11-27 · **源码标签**：[v2.1.2](https://github.com/LianXia233/luci-app-mt5700/tree/v2.1.2) · **版本对比**：[v2.1.1...v2.1.2](https://github.com/LianXia233/luci-app-mt5700/compare/v2.1.1...v2.1.2) · **手写说明**：[v2.1.2.md](docs/release-notes/v2.1.2.md)

> [!NOTE]
> AT 终端命令库扩充与命令区交互重构，内置命令逐条对照 V200R001C20 手册核验。手写发版说明见 [docs/release-notes/v2.1.2.md](docs/release-notes/v2.1.2.md)。

### ✨ 新增功能

- **AT 终端命令库扩展**: 终端常用 9 条只读指令升级为图标卡片，其余低频命令按手册归为 8 组可搜索折叠面板，4 条写操作独立标红并升级确认。
  - 维护者确认的 9 条常用只读命令（信号强度 / 版本 / SIM 状态 / ICCID / IMSI / 网络注册 / 基站信息 / 网络时间 / IMEI）直接展示为带图标、命令预览与「只读」标识的大卡片；其余低频命令按手册章节归为设备与身份、SIM 与电话本、网络与注册、信号与小区、拨号与地址、时钟与短信、诊断与日志 8 组，收纳进可折叠面板，支持命令名 / 指令 / 用途关键字过滤。
  - 重启协议栈、飞行模式、模组重启、流量清零 4 条写操作独立成组并标红，确认文案升级为「谨慎操作」。移除原「已保存的命令 / 来自本机浏览器 localStorage」卡片，常用命令区独占整行按 3×3 对齐，卡片内边距与图标适度放大，输入行只保留发送 / 清空。

### 🔧 工程与测试

- **命令收录口径与终端测试门禁**: 内置命令逐条对照 V200R001C20 手册核验并排除实测超时指令，新增 66 项源码与 19 项 DOM 断言锁定终端行为。
  - 命令语法逐条对照 V200R001C20 手册核对，收录规则两条：无需额外参数、应答能在后端 2 秒预算内完整返回。`AT+COPS=?` 与 `AT+COPN` 实测超时（后者更隐蔽：被中途截断的半截列表仍报 `success:true`）故不收录。
  - 新增 `tests/terminal-command-test.js`（66 项源码断言）与 `tests/terminal-render-test.js`（19 项 DOM 行为断言），锁定命令规模、语法形态、危险标识、搜索过滤、发送中禁用、暗色 hover 与三档响应式；`MT5700_CSS_VERSION` 2.46.10 → 2.46.12 确保样式表真正失效。

---

<a id="v2-1-1"></a>
## 🚀 v2.1.1 · 时间口径收敛与夜间模式可读性

**发布日期**：2026-11-27 · **源码标签**：[v2.1.1](https://github.com/LianXia233/luci-app-mt5700/tree/v2.1.1) · **版本对比**：[v2.1.0...v2.1.1](https://github.com/LianXia233/luci-app-mt5700/compare/v2.1.0...v2.1.1) · **手写说明**：[v2.1.1.md](docs/release-notes/v2.1.1.md)

> [!NOTE]
> 前端业务时间统一改为消费后端 `nettime` 的权威时刻，手机时区或系统时间设错时不再与日志、通知对不上；同时补齐夜间模式可读性规则。协议向后兼容，老前端忽略 `at_ms` 即可。
>
> 手写发版说明见 [docs/release-notes/v2.1.1.md](docs/release-notes/v2.1.1.md)。

### 🐛 缺陷修复

- **时间口径收敛**: 后端 AT 应答与 URC 统一注入 `nettime` 权威时间戳 `at_ms`，前端业务时间改用它格式化，手机时区不准不再导致时间错位。
  - 后端 `at` 应答与 `raw_data` URC 上报注入 `at_ms`（`nettime::now_ms()`，NTP 优先、设备时钟回退）；前端新增 `serverClock(atMs)` 统一格式化后端 epoch，无有效值显示占位、不回退浏览器时钟。
  - 趋势图横轴、终端命令历史、REJINFO 上报打戳、REJINFO 卡片展示 4 处业务时间改用权威时刻，手机时区/系统时间设错时仍与日志、通知同源；协议向后兼容，老前端忽略 `at_ms` 即可。失败应答与批量接口同样透传 `at_ms`（`sendBatch` 逐条、status 页预取缓存两个分支都保留），避免 AT 报错条目显示「时间未知」、趋势图横轴退化成序号占位。

### 🎨 界面交互

- **夜间模式可读性**: 补齐日志徽章与按钮缺失的暗色提亮规则、提高弱化文字对比度，并递增 CSS 版本戳避免浏览器缓存旧样式。
  - 补齐日志级别/方向/来源徽章与 `logscroll-btn` 的 `.at-dark` 提亮规则，`--mt5700-text-muted` 暗色值由 `#64748b` 提亮到 `#8fa3b8`（暗底对比度约 3.6:1 → 6.6:1），模组设置页/拨号页局部样式补 `html.at-dark` 分支，信号档位标签不透明度 0.5 → 0.85。
  - 此前 logcat 分类徽章已有 21 条暗色规则但这几组漏写，10~11px 小字对比度仅约 2~3:1。`MT5700_CSS_VERSION` 2.46.9 → 2.46.10，确保升级后浏览器重新拉取样式表（`uhttpd` 静态资源恒给 `Last-Modified: 1970`，不递增版本戳会「代码已改、界面未变」）。

### 🔧 工程与测试

- **时间口径回归测试与 CI 必需检查对齐**: 新增 24 项时间口径断言并更新全局样式测试，修正 Rust CI 作业显示名以匹配 main 分支保护的必需检查 context。
  - 新增 `tests/server-time-test.js`（24 项断言）锁定后端 `at_ms` 注入、前端透传链（含失败应答与批量/预取路径）、4 处违规点禁用浏览器时钟；`global-css-test.js` 第 7 节逐个断言徽章暗色规则成对出现；`usage-source-test.js` 的 `MT5700_CSS_VERSION` 基线同步到 2.46.10。
  - `AGENTS.md` 新增第七章「时间口径规则」固化唯一墙上时间入口与三类时间分流。`checks.yml` 的 Rust 作业显示名改回「Rust 单元测试」，与 `main` 分支保护要求的必需检查 context 对齐（名称不一致曾使 PR 恒为 `blocked`，四项 CI 全绿也合不了）。

---

<a id="v2-1-0"></a>
## 🚀 v2.1.0 · QQ 机器人扫码绑定

**发布日期**：2026-11-27 · **源码标签**：[v2.1.0](https://github.com/LianXia233/luci-app-mt5700/tree/v2.1.0) · **版本对比**：[v1.32.13...v2.1.0](https://github.com/LianXia233/luci-app-mt5700/compare/v1.32.13...v2.1.0) · **手写说明**：[v2.1.0.md](docs/release-notes/v2.1.0.md)

> [!NOTE]
> 用手机 QQ 扫码一次完成「取凭据 + 绑 openid」，替代原先手动复制 AppID/AppSecret 再给机器人发消息的两步流程；同时修复扫码链路在 5G 弱网、LuCI 26 与升级重启场景下的缺陷。
>
> 手写发版说明见 [docs/release-notes/v2.1.0.md](docs/release-notes/v2.1.0.md)。

### ✨ 新增功能

- **QQ 机器人扫码绑定（取凭据 + 绑 openid）**: QQ 通知新增扫码一键绑定，后端 AES-256-GCM 本地解密后直写 UCI，前端不接触 AppSecret，并修复扫码链路多处稳定性问题。
  - QQ 通知卡片新增「扫码绑定」：扫码一次取回 AppID/AppSecret/openid；后端建任务/出码/轮询，AES-256-GCM 本地解密后直写 UCI，前端只拿 AppID 与 openid。修复保存覆盖 AppSecret、错误串回显明文密钥、并发出死码、终态失败空转、弱网 6 秒放弃、LuCI 26 模块工厂与保存误报 NO_DATA、升级后 reload 不换进程等问题。

### 链路流程与实机结论

- **扫码绑定协议链路**: 创建绑定任务并轮询结果后，使用 AES-256-GCM 本地解密凭据写入 UCI 并热替换 QQ 通道，无需重启服务。
  - `POST /lite/create_bind_task`（32B 随机密钥）→ 二维码指向官方 `connect.html`（`task_id` + `_wv=2`）→ 每 2s `POST /lite/poll_bind_result`。
  - `status=2` 时用 AES-256-GCM（`IV(12)‖CT‖TAG(16)`）本地解密，经 `uci set/commit` 写入 `qq_app_id` / `qq_app_secret` / `qq_target_type` / `qq_target_id` 后热替换 QQ 通道，无需重启。
  - 协议字段与超时对齐 `@tencent-connect/qqbot-connector@1.2.0`。

- **实机扫码验证结论**: 在 ImmortalWRT SNAPSHOT（aarch64）实测二维码约 150s 有效，扫码落盘与测试推送全部通过且密钥不被覆盖。
  - 二维码有效期实测约 150s；扫码 → 凭据落盘 → 测试推送成功。
  - 配置文件权限收紧为 `0600`；扫码后按「保存」不会覆盖新密钥。

---

<a id="hist-overview"></a>
<a id="hist-v1-32"></a>
## 🚀 v1.32 系列 · 工程化收口

> 聚焦性能调优、日志重构、流量口径修正与 CI 门禁加固。用户可见的变化集中在状态页大幅提速、暗色模式与移动端自适应导航。
>
> **时间跨度**：2026-11-05 → 2026-11-24 · 共 14 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.32.13](docs/release-notes/v1.32.13.md) | 2026-11-24 | `🔧 工程` `🛡️ 安全` `🎨 界面` | 正式恢复 i18n/CI/供应链/素材声明；合并 1.32.12 看板娘修复与 trText 修复 |
| [v1.32.12](docs/release-notes/v1.32.12.md) | 2026-11-24 | `🐛 修复` `🎨 界面` | 看板娘渲染修复：`syncMascots(root)` + `api.page(node)`，新增回归测试 |
| [v1.32.11](docs/release-notes/v1.32.11.md) | 2026-11-18 | `♻️ 重构` `🐛 修复` `✨ 新增` `🎨 界面` | Config 页面模块化解耦 + 响应式配置抽屉；通知系统并发修复、企业微信 Markdown 与通道限流同步、短信/来电实时豁免 |
| [v1.32.10](docs/release-notes/v1.32.10.md) | 2026-11-14 | `🔧 工程` | CI 权限门禁加固：BOM 假阴性、执行位清单与 git ls-files 过滤，纯测试与文档改动 |
| [v1.32.9](docs/release-notes/v1.32.9.md) | 2026-11-12 | `🎨 界面` `🔧 工程` | 页脚改为版权署名 + GPL-3.0-only 标识；发布产物每次只保留最新一个 |
| [v1.32.8](docs/release-notes/v1.32.8.md) | 2026-11-08 | `🐛 修复` | 后端自报版本改为构建期注入，与包版本单一来源，排障时日志可判版本 |
| [v1.32.7](docs/release-notes/v1.32.7.md) | 2026-11-08 | `⚡ 性能` `🎨 界面` | 状态页静态项缓存 + 一轮查询合并为单次批量 RPC；背景图只加载可见断点那一张 |
| [v1.32.6](docs/release-notes/v1.32.6.md) | 2026-11-08 | `✨ 新增` | 日志按 21 个类别细分，AT 收发原文与短信正文不再刷 syslog |
| [v1.32.5](docs/release-notes/v1.32.5.md) | 2026-11-06 | `🎨 界面` | 窄屏（≤768px）12 个页签收进可展开的悬浮菜单，桌面条保持不变 |
| [v1.32.4](docs/release-notes/v1.32.4.md) | 2026-11-06 | `🐛 修复` `🎨 界面` | 短信中心补齐夜间模式，修掉浅底浅字的对比度问题 |
| [v1.32.3](docs/release-notes/v1.32.3.md) | 2026-11-06 | `✨ 新增` | SIM 卡信息新增 QoS 等级（5QI / QCI）采集（Issue #43） |
| [v1.32.2](docs/release-notes/v1.32.2.md) | 2026-11-06 | `🐛 修复` | 辅站信号缺失原因两处漏判、AT 通道超时分类（PR #41 / #42 复审） |
| [v1.32.1](docs/release-notes/v1.32.1.md) | 2026-11-05 | `✨ 新增` `🐛 修复` | 流量图表跟随统计来源切换；无模组 WAN 口时回落默认 WAN 物理网卡 |
| [v1.32.0](docs/release-notes/v1.32.0.md) | 2026-11-05 | `🐛 修复` | 流量口径修正：只统计 WAN 区域模组物理网口，排除 br-lan，来源可手动切换 |

---

<a id="hist-v1-30-31"></a>
## 🎨 v1.30 – v1.31 · 双 UI 模式与全量审查

> 引入 Material Design 3 极简设计语言并重绘全套矢量图标；同时对 Rust 后端 21k 行与前端 24k 行开展三轮全量代码审查，消除潜在并发漏洞。
>
> **时间跨度**：2026-10-24 → 2026-11-05 · 共 15 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.31.1](docs/release-notes/v1.31.1.md) | 2026-11-05 | `🐛 修复` | HFREQINFO 同行多组 NR 载波只解析第一组（Issue #38）；辅载波缺失区分未上报 / 查询失败 / 不适用（#39） |
| [v1.31.0](docs/release-notes/v1.31.0.md) | 2026-11-05 | `✨ 新增` `♻️ 重构` | 全局双 UI 模式：新增 MD3 极简视觉层与独立重绘图标体系，两模式共用同一套业务逻辑 |
| [v1.30.12](docs/release-notes/v1.30.12.md) | 2026-11-05 | `🐛 修复` `🎨 界面` | 邻区扫描与 PDP 上下文两张多列表格在移动端紧凑堆叠；移除空态双角色立绘 |
| [v1.30.11](docs/release-notes/v1.30.11.md) | 2026-11-03 | `✨ 新增` | 模组设置新增 LTE 载波聚合（CA）开关，NR / LTE CA 均可读写状态 |
| [v1.30.10](docs/release-notes/v1.30.10.md) | 2026-11-03 | `🐛 修复` | 流量统计改用模组物理绑定选网卡，不再被 USB 扫描与逻辑接口配置带偏 |
| [v1.30.9](docs/release-notes/v1.30.9.md) | 2026-10-31 | `♻️ 重构` `🎨 界面` | 前端审查整理；定时锁频页重排；定时任务彻底脱离前端（到点唤醒 + 重连补下发） |
| [v1.30.8](docs/release-notes/v1.30.8.md) | 2026-10-30 | `♻️ 重构` | 冗余代码清理：死代码删除、生命周期收敛、重复逻辑合并（含 ARFCN 频段表与 _dispose 钩子） |
| [v1.30.7](docs/release-notes/v1.30.7.md) | 2026-10-29 | `🐛 修复` | 网络切换提醒防刷屏：信号类通知最小间隔 + QQ 通道节流 |
| [v1.30.6](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.6) | 2026-10-29 | `🐛 修复` | 恢复被误删除的「修改 IMEI」按钮 |
| [v1.30.5](docs/release-notes/v1.30.5.md) | 2026-10-25 | `🐛 修复` `🎨 界面` | 夜间模式兼容：主题明暗检测 + 暗色样式收口（Issue #26） |
| [v1.30.4](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.4) | 2026-10-25 | `🐛 修复` | FOTA 升级流程对照《FOTA 升级指南》V200R001C20 逐条核对修正 |
| [v1.30.3](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.3) | 2026-10-25 | `♻️ 重构` | 样式表基础层与实机统一，改用包安装替换热更新 |
| [v1.30.2](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.2) | 2026-10-24 | `🎨 界面` | 空态伙伴立绘、插件全局壁纸（网格 + 随机角色）与壁纸开关 |
| [v1.30.1](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.1) | 2026-10-24 | `🎨 界面` | 调制方式与空间流卡片 SVG 重绘、移动端适配、英雄栏高度收紧 |
| [v1.30.0](https://github.com/LianXia233/luci-app-mt5700/tree/v1.30.0) | 2026-10-24 | `🐛 修复` | 三轮全量审查修复：AT 通道并发、rpcd 参数契约、fw4 规则解析、温度汇总口径 |

---

<a id="hist-v1-26-29"></a>
## 💬 v1.26 – v1.29 · 短信重构与 AT 通道治理

> 短信中心演进为即时通讯（IM）级聊天界面，创新引入 AT 通道分级预算机制攻克阻塞卡顿；建立高精度 NTP 时间对齐。
>
> **时间跨度**：2026-10-22 → 2026-10-23 · 共 6 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.29.0](docs/release-notes/v1.29.0.md) | 2026-10-23 | `🐛 修复` `⚡ 性能` | 修短信中心打开后其它页面卡死（Issue #23）：AT 通道分级预算 + 租约瘦身 + 空态立绘更新 |
| [v1.28.0](docs/release-notes/v1.28.0.md) | 2026-10-23 | `✨ 新增` `🎨 界面` | 推送前缀统一、三类正文排版重做、QQ 推送富文本化并拆出独立 qqpush 模块 |
| [v1.27.0](docs/release-notes/v1.27.0.md) | 2026-10-23 | `🎨 界面` `♻️ 重构` | 全局视觉收口（看板娘防遮挡 + 弹窗重做）、运行日志按类别细分、发出时刻改用 NTP |
| [v1.26.2](docs/release-notes/v1.26.2.md) | 2026-10-23 | `✨ 新增` `🎨 界面` | 短信中心重做成 IM 界面，并补上「发出去的短信」这条一直缺失的记录链 |
| [v1.26.1](docs/release-notes/v1.26.1.md) | 2026-10-22 | `🐛 修复` | 短信收发链路逐条对照实机实现与厂商四份文档复核：修 5 处、补 1 处超时 |
| [v1.26.0](docs/release-notes/v1.26.0.md) | 2026-10-22 | `♻️ 重构` `🛡️ 安全` | 短信模块深度重构：最高优先级调度、事务级互斥；升级 rustls-webpki 修 RUSTSEC-2026-0382 |

---

<a id="hist-v1-20-25"></a>
## 📊 v1.20 – v1.25 · 流量统计与信号可视化

> 连通流量统计、签约速率获取、实时信号趋势图与网络拓扑卡片；补齐精准时区口径与定时自动清零策略。
>
> **时间跨度**：2026-10-16 → 2026-10-22 · 共 15 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.25.2](docs/release-notes/v1.25.2.md) | 2026-10-22 | `🐛 修复` | 修复短信「显示发送成功但实际发不出去」的真正成因（Issue #19） |
| [v1.25.1](docs/release-notes/v1.25.1.md) | 2026-10-22 | `🎨 界面` | 状态页三张卡片的内容底边齐平 |
| [v1.25.0](docs/release-notes/v1.25.0.md) | 2026-10-22 | `✨ 新增` `🎨 界面` | 网络状态卡片重做（SSB 波束矩阵 / 链路拓扑）；拨号成功后下发默认 DNS；服务配置页排版压缩 |
| [v1.24.5](docs/release-notes/v1.24.5.md) | 2026-10-21 | `🐛 修复` | 修复短信中心「显示发送成功但短信没发出去」（Issue #19） |
| [v1.24.4](docs/release-notes/v1.24.4.md) | 2026-10-21 | `🎨 界面` `🔧 工程` | LuCI Tab 菜单滚动位置保持 + 统一 SVG 图标；CI 不再向仓库写入构建日志 |
| [v1.24.3](docs/release-notes/v1.24.3.md) | 2026-10-17 | `🔧 工程` | 修复 CI：中间态 commit 不再触发完整构建 |
| [v1.24.2](docs/release-notes/v1.24.2.md) | 2026-10-17 | `✨ 新增` | NTP 取到即本地计时，20 分钟再同步；失败逐级退避 |
| [v1.24.1](docs/release-notes/v1.24.1.md) | 2026-10-17 | `♻️ 重构` | 全局时间统一走 nettime（NTP 优先 / 设备时钟回退），时区仍读设备 |
| [v1.24.0](docs/release-notes/v1.24.0.md) | 2026-10-17 | `✨ 新增` | 自动清零改为「每月几号」；新增 NTP 时间源；日志文件大小封顶 |
| [v1.23.1](docs/release-notes/v1.23.1.md) | 2026-10-17 | `🐛 修复` | 修复「自动清零」输入框数字被遮挡 + 前端冗余样式清理 |
| [v1.23.0](docs/release-notes/v1.23.0.md) | 2026-10-16 | `✨ 新增` | 使用量统计改为后端常驻累计，支持自动清零 |
| [v1.22.0](docs/release-notes/v1.22.0.md) | 2026-10-16 | `✨ 新增` `🐛 修复` | 签约速率改用厂商命令，4G 也能显示；修正制式角标写死 5G |
| [v1.21.1](docs/release-notes/v1.21.1.md) | 2026-10-16 | `🐛 修复` | 签约速率只取数据上网上下文，不取 IMS |
| [v1.21.0](docs/release-notes/v1.21.0.md) | 2026-10-16 | `✨ 新增` | SIM 卡信息显示「签约速率」 |
| [v1.20.0](docs/release-notes/v1.20.0.md) | 2026-10-16 | `✨ 新增` | 流量统计卡片新增「本次使用量」统计 |

---

<a id="hist-v1-15-19"></a>
## 🌟 v1.15 – v1.19 · 视觉与交互重构

> 全新落地 Soft Anime 自绘设计系统与高精度矢量仪表遥测，彻底摆脱传统模板粗糙质感；修缮核心链路安全。
>
> **时间跨度**：2026-10-15 → 2026-10-16 · 共 9 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.19.1](docs/release-notes/v1.19.1.md) | 2026-10-16 | `🐛 修复` | 修复手机端信号趋势需要长按才能看数据 |
| [v1.19.0](docs/release-notes/v1.19.0.md) | 2026-10-16 | `♻️ 重构` `🎨 界面` | 信号趋势图表全面重做 |
| [v1.18.3](docs/release-notes/v1.18.3.md) | 2026-10-16 | `🐛 修复` | 修复移动端看板娘头像被压成椭圆 |
| [v1.18.2](docs/release-notes/v1.18.2.md) | 2026-10-16 | `🐛 修复` | 修复移动端英雄区看板娘排版（压缩产物中样式被反超） |
| [v1.18.1](docs/release-notes/v1.18.1.md) | 2026-10-16 | `🐛 修复` | 修复深度网络诊断上行发射功率无数据 + 移动端英雄区排版 |
| [v1.18.0](https://github.com/LianXia233/luci-app-mt5700/tree/v1.18.0) | 2026-10-16 | `✨ 新增` | 拨号页：常用运营商 APN 预设按四大运营商实际接入点重做 |
| [v1.17.0](https://github.com/LianXia233/luci-app-mt5700/tree/v1.17.0) | 2026-10-16 | `♻️ 重构` | 代码审计清理：移除死代码 / 冗余代码 / 孤立代码 |
| [v1.16.0](https://github.com/LianXia233/luci-app-mt5700/tree/v1.16.0) | 2026-10-16 | `♻️ 重构` | LuCI 原生化改造：移除独立夜间模式与英雄栏动态 SVG |
| [v1.15.0](https://github.com/LianXia233/luci-app-mt5700/tree/v1.15.0) | 2026-10-15 | `♻️ 重构` `🛡️ 安全` | Soft Anime 设计系统 + 高精度矢量遥测；CA 多分量波、PCI 进制、RPC 注入修复、承载接口可选 |

---

<a id="hist-v1-14"></a>
## 🔔 v1.14 系列 · 推送与通知体系

> 落地官方 QQ 机器人 API v2、信号定时巡检、模组异常告警与可定制文案模板；通知系统由「可用」升华为「高度可配置与可靠」。
>
> **时间跨度**：2026-10-02 → 2026-10-12 · 共 22 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.14.21](docs/release-notes/v1.14.21.md) | 2026-10-12 | `🐛 修复` | 旧键迁移：出厂默认值不参与换算 |
| [v1.14.20](docs/release-notes/v1.14.20.md) | 2026-10-12 | `✨ 新增` | 推送频率（合并窗口）改为定时推送间隔（分钟）；定时推送读「现在」而非「刚才」 |
| [v1.14.19](docs/release-notes/v1.14.19.md) | 2026-10-12 | `✨ 新增` | 测试推送从「只测通道」扩展为「可按事件类型测」；存储满与批量汇总文案改喵系口吻 |
| [v1.14.18](docs/release-notes/v1.14.18.md) | 2026-10-12 | `✨ 新增` | 巡检推送显示具体频段与网络代际；短信中心会话改为聊天式单时间轴 |
| [v1.14.17](docs/release-notes/v1.14.17.md) | 2026-10-12 | `✨ 新增` `🐛 修复` | 时间口径统一为系统时区；巡检推送携带完整射频评估；会话内收发分区排列 |
| [v1.14.16](docs/release-notes/v1.14.16.md) | 2026-10-11 | `🐛 修复` | 信号定时巡检核心修复；新增自动推送总开关；短信 / 来电实时推送 |
| [v1.14.15](docs/release-notes/v1.14.15.md) | 2026-10-11 | `🐛 修复` | QQ 机器人推送「未接入任何推送数据」根因修复；合并窗口可配置、支持自定义文案模板 |
| [v1.14.14](docs/release-notes/v1.14.14.md) | 2026-10-10 | `✨ 新增` `🐛 修复` | 修互联网承载选择（APN / QCI / AMBR 显示错承载）；新增 QQ 机器人推送通道（官方 API v2） |
| [v1.14.13](docs/release-notes/v1.14.13.md) | 2026-10-10 | `🐛 修复` | 无模组场景解耦、/dev/serial/by-id 稳定路径与 AT 口判定修复 |
| [v1.14.12](docs/release-notes/v1.14.12.md) | 2026-10-10 | `🔧 工程` | 注释语义校正与来源表述清理 |
| [v1.14.11](docs/release-notes/v1.14.11.md) | 2026-10-10 | `♻️ 重构` | 前端样式代码全量审查与清理 |
| [v1.14.10](docs/release-notes/v1.14.10.md) | 2026-10-10 | `🐛 修复` `🎨 界面` | Argon 主题（2.4.x）兼容修复 |
| [v1.14.9](docs/release-notes/v1.14.9.md) | 2026-10-07 | `🎨 界面` | 「修改 IMEI」按钮与「系统控制」操作条样式对齐（仅前端展示层） |
| [v1.14.8](docs/release-notes/v1.14.8.md) | 2026-10-07 | `🎨 界面` | IMEI 卡片排版优化，取值改为带边框展示块并置顶（仅前端展示层） |
| [v1.14.7](docs/release-notes/v1.14.7.md) | 2026-10-07 | `🔧 工程` | CI 工作流细分化与汉化；关闭前端 JS 压缩 |
| [v1.14.6](docs/release-notes/v1.14.6.md) | 2026-10-07 | `✨ 新增` `🎨 界面` | 「系统控制」重构与高危操作分级确认：重启单次确认、恢复出厂连弹三次警告 |
| [v1.14.5](docs/release-notes/v1.14.5.md) | 2026-10-07 | `🎨 界面` | 全站英雄区卡片紧凑化排版 |
| [v1.14.4](docs/release-notes/v1.14.4.md) | 2026-10-07 | `🐛 修复` | status 页底部卡片栅格修复：消除空位与孤行 |
| [v1.14.3](docs/release-notes/v1.14.3.md) | 2026-10-07 | `♻️ 重构` | 全页面移除「AT 服务在线」连接状态卡片 |
| [v1.14.2](docs/release-notes/v1.14.2.md) | 2026-10-03 | `🎨 界面` | status 页统一双列布局 |
| [v1.14.1](docs/release-notes/v1.14.1.md) | 2026-10-03 | `🎨 界面` | status 页排版紧凑化与手机端溢出修复 |
| [v1.14.0](docs/release-notes/v1.14.0.md) | 2026-10-02 | `🔧 工程` | 清理历史 Release 重新编译发布，确保产物与 main 完全对应 |

---

<a id="hist-v1-12-13"></a>
## ⚓ v1.12 – v1.13 · 起步与稳定性

> 毛玻璃 UI 首版交付、运行日志三视图成型、上行防火墙自动登记与 CI 架构门禁 —— 奠定高可靠管理地基。
> 1. **主干摘要口径**：表格仅收录每个版本的**核心主干变更**；若单个版本包含多项并列改动，优先突出对用户影响面最大的改动项。
> 2. **独立发布说明**：凡版本号带有超链接者，均对应 [`docs/release-notes/`](docs/release-notes/) 目录下的独立深度发布说明；其余版本未建独立说明文件。
> 3. **历史明细追溯**：重写（2026-11-17）前的逐条明细（约 2352 行 / 392 KB）完整保留于 Git 历史记录中，可通过 `git log -p --follow CHANGELOG.md` 随时回溯。
> 4. **版本一致性约束**：每次发版提升版本号时，本表首行版本必须与顶层 `Makefile` 的 `PKG_VERSION`、`compat.js` 的 `MT5700_UI_VERSION`、`Cargo.toml` 的 `version` 以及 `docs/release-notes/v<版本>.md` 严格对齐（详见 `AGENTS.md` 规范）。
>
> **时间跨度**：2026-09-15 → 2026-10-02 · 共 10 个迭代版本（以下按版本号倒序排列）

| 版本 | 发布日期 | 分类 | 核心变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.13.0](docs/release-notes/v1.13.0.md) | 2026-10-02 | `✨ 新增` `🎨 界面` | 白色毛玻璃 UI 设计系统重构；USB 链路速率识别、CA 卡片重构、扫频自动断 / 恢复数据、IMEI 四重验证 |
| [v1.12.11](docs/release-notes/v1.12.11.md) | 2026-09-30 | `✨ 新增` `⚡ 性能` | 升级页可视化（状态横幅 / 语义配色 / 进度）；状态采集异步化，读缓存毫秒返回 |
| `v1.12.10` | 2026-09-20 | `🎨 界面` `✨ 新增` | 网络状态页视觉重构：4 联射频仪表盘、CA 频谱图、芯片热力矩阵与 I/Q 星座图 |
| [v1.12.9](docs/release-notes/v1.12.9.md) | 2026-09-19 | `🐛 修复` | 修 4G 下 SINR 读不出（^HCSQ LTE 分支解析）；修 ^MONSC 4G 字段整体错位 |
| [v1.12.8](docs/release-notes/v1.12.8.md) | 2026-09-19 | `🐛 修复` | 修「有 IP 但上不了网」：接口登记到上行防火墙区域（ensure_firewall_zone） |
| [v1.12.7](docs/release-notes/v1.12.7.md) | 2026-09-18 | `🐛 修复` `🎨 界面` | 日志页渲染中断修复；AT 命令区分方向；UI 全部自写样式脱离主题 |
| [v1.12.6](docs/release-notes/v1.12.6.md) | 2026-09-18 | `✨ 新增` | 日志页重构为三视图，补齐此前根本看不到的模组拨号与接口过程日志 |
| [v1.12.5](docs/release-notes/v1.12.5.md) | 2026-09-18 | `🐛 修复` | 修「架构看起来一致却装不上」：产物按 SDK 实际上报架构命名 + CI 架构闸门 |
| `v1.12.4` | 2026-09-16 | `🐛 修复` | 修服务从未 enable（rc.d 软链缺失），start_service 新增开机自启自愈 |
| `v1.12.3` | 2026-09-15 | `🐛 修复` | 修 init.d 执行位回退、stop_service 防火墙规则清理不完整 |

---

<a id="maintenance"></a>
## 📝 维护约定与说明

1. **版本小节与标题格式**：每个正式版使用独立的 `## <类型图标> vX.Y.Z · 版本主题` 二级标题，版本号与 `·` 之间的空格格式不可省略——`build-openwrt.yml` 依赖该格式定位版本段落，亦不可改动 `tests/lock-freq-test.js` 钉住的 `## 🐛 v2.4.2`、`## 🛡️ v2.4.1` 段首及其关键条目标题子串。
2. **近期版本列表规范**：近期版本正文按类型使用 `###` 分类小标题，条目采用顶格 `- **要点标题**: 首句摘要。` 加缩进子项 `- 细节说明` 的结构。首句须以中文句号 `。` 结尾且句内不含其他句号，确保无手写 `docs/release-notes/<tag>.md` 时 CI 能自动裁剪「分类小标题 + 每条首句」作为 Release 摘要。
3. **历史版本汇总口径**：`v1.32` 及更早的历史迭代采用紧凑汇总表，仅收录每个版本的核心主干变更；若单个版本包含多项并列改动，优先突出对用户影响面最大的改动项。表格版本号链接优先级：存在的 `docs/release-notes/<版本>.md` → 存在的 Git Tag 源码树（`/tree/<tag>`）→ 无对应文件或标签时保留纯文本代码格式，不虚构链接。
4. **未发版补丁归口**：在 `main` 上以「未发版补丁」形式合入的改动，定版发布时应完整并入对应正式版小节，并从未发版所属的旧版本段落中移除重复记录，避免同一改动跨版本重复出现。
5. **版本一致性约束**：每次发版提升版本号时，最新版本小节必须与顶层 `Makefile` 的 `PKG_VERSION`、`compat.js` 的 `MT5700_UI_VERSION`、`src/rust/Cargo.toml` 的 `version` 以及 `docs/release-notes/v<版本>.md` 严格对齐（详见 `AGENTS.md` 规范），并同步 README / 文档站徽标与下载链接。
6. **历史明细追溯**：2026-11-17 重写前的逐条明细（约 2352 行 / 392 KB）完整保留于 Git 历史中，可通过 `git log -p --follow CHANGELOG.md` 回溯；本次排版优化将近期长表格重构为分类要点列表，未删改实质技术结论与验证数据。
