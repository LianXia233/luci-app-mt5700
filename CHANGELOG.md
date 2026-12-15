# 📑 更新日志（Changelog）

<div align="center">

**luci-app-mt5700** —— MT5700M 5G 模组的 OpenWrt / ImmortalWrt 全功能管理套件  
*12 个原生 LuCI 高性能视图 + Rust / Tokio 常驻高并发后端 · 单包融合交付*

<p align="center">
  <a href="https://github.com/LianXia233/luci-app-mt5700/releases"><img src="https://img.shields.io/badge/Release-v2.1.3-2563eb?style=flat-square&logo=github" alt="Latest Version" /></a>
  <img src="https://img.shields.io/badge/%E7%89%88%E6%9C%AC%E6%80%BB%E6%95%B0-92%20Releases-16a34a?style=flat-square" alt="Total Versions" />
  <img src="https://img.shields.io/badge/%E8%BF%AD%E4%BB%A3%E5%91%A8%E6%9C%9F-70%20Days-0891b2?style=flat-square" alt="Timespan" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--only-ea580c?style=flat-square" alt="License" /></a>
</p>

</div>

---

> [!TIP]
> **最新正式版：[v2.1.3](https://github.com/LianXia233/luci-app-mt5700/releases/tag/v2.1.3)（2026-11-27）**  
> **夜间模式配置抽屉可读性修复（#63）**：`config-drawer.js` 改用 `--mt5700-float-bg` 兜底并显式适配 `html.at-dark` 背景与文字、`color:inherit` 关闭按钮及暗色错误提示/取消按钮对比度，解决普通模式夜间主题下配置抽屉「浅底浅字」看不见的问题。升级后请按 `Ctrl + F5` 强制刷新浏览器缓存。

### 🧭 阶段速览与导航

<div align="center">

[🚀 v1.32 工程收口](#-v132-系列--工程化收口) &nbsp;•&nbsp;
[🎨 v1.30–v1.31 双UI与审查](#-v130--v131--双-ui-模式与全量审查) &nbsp;•&nbsp;
[💬 v1.26–v1.29 短信与通道](#-v126--v129--短信重构与-at-通道治理) &nbsp;•&nbsp;
[📊 v1.20–v1.25 流量与信号](#-v120--v125--流量统计与信号可视化)

[🌟 v1.15–v1.19 视觉重构](#-v115--v119--视觉与交互重构) &nbsp;•&nbsp;
[🔔 v1.14 推送体系](#-v114-系列--推送与通知体系) &nbsp;•&nbsp;
[⚓ v1.12–v1.13 起步与稳定](#-v112--v113--起步与稳定性)

</div>

### 🏷️ 改动类型统计与图例

| 标识 | 类型 | 累计 | 范畴说明 |
| :---: | :--- | :---: | :--- |
| `🐛 修复` | 缺陷修复 | 40 | 功能缺陷修正、协议口径纠偏、边界异常与断言对齐 |
| `🎨 界面` | 视觉交互 | 29 | 布局排版、响应式适配、交互动效、夜间模式与主题资产 |
| `✨ 新增` | 功能演进 | 26 | 新增视图、新配置项、新遥测指标与 AT 命令支持 |
| `♻️ 重构` | 架构收敛 | 14 | 代码清理、并发安全治理、生命周期规范与职责解耦 |
| `🔧 工程` | 基建运维 | 8 | CI/CD 流水线构建、权限门禁、自动化测试套件扩充 |
| `⚡ 性能` | 性能调优 | 4 | 缓存机制、RPC 批量合并、减少非必要线程阻塞与耗时 |
| `🛡️ 安全` | 安全加固 | 3 | 注入风险防御、高危操作分级确认、第三方依赖审计 |

---

## 🔧 未发布（Unreleased）

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| 未发布 | 2026-11-27 | `🎨 界面` `♻️ 重构` | **重构 GitHub Pages 文档站（`docs/`）**：剥离 `cdn.tailwindcss.com` 运行时编译依赖，拆分为独立 `docs/index.html` + `docs/assets/style.css` + `docs/assets/app.js`；补齐站内日间/夜间模式一键切换、外观透光度调节与纯享壁纸模式；交互控制台更新为真实 MT5700M 9 条高频只读 AT 指令、HiDPI 速率波形、7 通道点击高亮、扫频/短信页内弹窗（替代 `alert`/`prompt`）；实机图赏支持分类筛选与键盘 Lightbox 浏览；下载矩阵补齐 `aarch64_generic` 并修正 Debian 链接指向 `debian-v1.32.13` |
| 未发布 | 2026-12-15 | 重构 / 工程 / 修复 | **Rust 原生迁移续推：RPC 单一 ubus 传输、跨平台编译修复与实机只读基线（feat/rust-native-migration）**：① RPC 唯一化：移除生产 TCP 监听（原 127.0.0.1:8765）、ucode `/proc/net/tcp` 端口预检与 `websocket_port`/`websocket_bind`/`websocket_allow_wan` 业务语义，后端仅注册 ubus 对象 `mt5700d` 供 rpcd 进程内直调；前端配置页去掉失效的端口/监听范围字段，仅保留由 ucode 注入的 `websocket_auth_key`；`at_rpc_wan_allow` 放行规则不再创建，历史规则仍由清理列表删除；旧 UCI 键忽略并保持无害。mock-modem e2e 改用显式测试开关 `MT5700_TEST_RPC_PORT`（固定回环，生产默认不监听）。② 跨平台：修复 Windows 构建失败——`poststart`/`modemif`/`migrate`/`uplink`/`firewall` 按平台拆分 Linux-only 依赖，`system::firewall` 改为跨平台纯 UCI 逻辑（仅 ubus reload 限 Linux），非 Unix 文件锁模拟 create 语义修复无 delta 提交失败；Windows `cargo test` 恢复全绿（535 passed / 2 ignored）。③ 兼容性修复：USB hotplug 补回 `ACTION=add` 过滤（避免 remove/bind/unbind 空等 10 秒并误触发 on_uplink）；CLI 直连 `mt5700d.at` 查询 IPv6 时补带 `websocket_auth_key`（配置密钥后 `--on-uplink`/`--reload-config` 不再永远未知）；`--reload-config` 为已取到地址且 DNS 改动的接口补一次 ifup（对齐旧 `apply_dns_restart`）；包钩子 `prerm`/`postrm` 兼容 apk 无参数 `pre-deinstall`/`post-deinstall`（opkg `$1=remove/upgrade` 语义不变）。④ 实机只读基线（ImmortalWRT SNAPSHOT r0-5df3093 / Linux 6.18.60 / Hiveton H5000M / apk-tools 3.0.5）：确认设备当前仍运行旧版 2.1.3-r1（1657 行 init.d / 1518 行 ucode、无 `mt5700d` ubus 对象）、mt5700d 服务运行中（VmRSS 约 2.9 MB、7 线程）、配置与仓库默认逐字节一致、ucode 的 `ubus`/`uci` 模块经只读实测可用、`/dev/serial/by-id` 命名符合新规则；写入/安装类回归仍需授权，Task 19 保持 blocked。⑤ 测试夹具修复：mock 模组在 `awaitingPdu` 输入态收到 `0x1A` 时立即截取 PDU 提交并回 `+CMGS: 1\r\nOK\r\n`（后端对以 Ctrl+Z 结尾的命令按 AT 约定不追加 CR，旧夹具只按 `\r` 切行导致 PDU 滞留到下一命令），两段式重试与 `sms send` 两个 e2e 用例恢复通过。验证：Windows `cargo test --locked` 535 passed/0 failed/2 ignored、Linux（WSL Rust 1.98.0）606 passed/0 failed/2 ignored（权限用例以 nobody 复跑）、双端 `clippy --all-targets -D warnings` 零告警、x86_64-unknown-linux-musl release 经 zigbuild 构建并通过 WSL 启动冒烟、Node 36 个测试文件全绿、static-check 5 项全过、mock e2e **41/41**；CI 远端 Checks（run 49493140523，commit ddd4718）4 个 job 全部 success（Rust 单元测试、静态检查与单元测试、mock 模组端到端、第三方依赖许可证审计），Gitleaks 通过。未验证：APK 实机安装/升级、真实 OpenWrt ubusd/fw4/netifd 运行期回归 |
| 未发布 | 2026-12-15 | 修复 / 测试 / 文档 | **实机部署与 Task 19 首轮回归（feat/rust-native-migration）**：获授权写入后以分支 CI（`build-openwrt.yml` preview 通道，产物 tag `preview-9b97a12`，`aarch64_cortex-a53` APK）在 Hiveton H5000M / ImmortalWRT SNAPSHOT 实机完成安装、升级重装、启停、卸载与重装。实机发现并修复两处回归：① `mt5700.uc` 的 `detectUsbNetdev` 用 `readlink('/sys/class/net/<n>/device')` 找 "usb"，但实机 sysfs 返回相对链接 `../../../2-1:2.0` 不含 "usb"（旧 Shell 用 `readlink -f` 展开后才有 `/usb2/`），导致 `detectWanDevice` 回落到平台 WAN 口 `eth1`、`netrate` 读到 0 字节；改为读 `device/subsystem` 指向 `bus/usb` 并补真实实现单测（`d1895d3`）；② 卸载 apk 后 rpcd 仍缓存 `mt5700` ucode 对象，`postrm` 补 `/etc/init.d/rpcd reload`（`9b97a12`）。实机验证：安装/升级/重装、`mt5700d` ubus 对象与 `at`/`batch`/`sms`/`usage`/`netrate`/`logs`/`usb`/`task_list` 经 rpcd 与直调均正常、无 8765 监听、`--on-uplink`/`--reload-config`/`--sync-serial-by-id`/`ensure_interfaces` 正常、`websocket_auth_key` 鉴权（错密钥拒绝，ucode 注入密钥与 CLI 携带密钥通过）、USB hotplug `remove`/`bind` 0s 忽略与 `add` 10s 拉起、网口 hotplug 过滤、旧配置与防火墙规则保留、`migrate-state=version=2`、旧脚本与 `at-webserver` 清理、卸载停服清 rc.d 链接且保留配置、重装恢复、IPv4 连通正常、RSS 约 2.9 MB/10 线程。**未完成**：物理 USB 拨插（远程无法插拔）与 24h 长跑观察；Task 19 转 `in_progress` |
| 未发布 | 2026-12-08 | `🐛 修复` `♻️ 重构` `🛡️ 安全` `⚡ 性能` `🔧 工程` | **全量代码审查修复（feat/rust-native-migration）**：① AT 通道——命令队列重试不再重入致死锁、事件轮询在途守卫防 seq 回退重放、探活连续 3 次超时才降级、超时预算三层对齐（前端>通道>后端）；② 短信——PDU 的 DCS 字符集前端逐组对齐后端、udLen 与正文同口径、SCTS 时区字节不再丢弃、归档三态保护（损坏不覆盖）+写锁+唯一临时名独占创建、归档读写移入 `spawn_blocking`；③ 配置/调度——UCI 匿名段命名对齐 libuci（先合并再按位置编号、仅哈希类型）、包名路径穿越拦截、流量清零作废基线防复活、重连静默期不消费代次变化、SINR=0 不再误判无读数；④ 运行时——ringlog/EventBus 序号入队锁内自增防漏行、`on_uplink` mkdir 原子锁+陈锁抢占、iface hotplug 修正 ACTION 为 `ifup/ifupdate` 并加 15s 限频防自激；⑤ 安全——通知/QQ 推送 URL 凭据与 openid 日志脱敏、DMZ 主机 IPv4 四段 0~255 范围校验、USSD GSM7 走字母表+0x1B 扩展表；⑥ ucode/构建——`parseNum` 保留浮点、RPC 临时文件 `wx`+0600 独占创建、8KB 行长预检、CI shebang 门禁覆盖 `#!/bin/sh /etc/rc.common`；⑦ 前端——网络状态手写表格 XSS 转义、短信中心删除后刷新、PIN/SIM 切换回滚、日志滚动/展开保持、FOTA 防重复+定时器收尾、探活只取增量事件。新增 `rpc-queue`/`parse-dcs`/`parse-ussd` 回归测试，补全 `sms-center-render` 桩；`cargo test` 482 通过、`clippy -D warnings` 零告警、node 42 文件全绿 |
| 未发布 | 2026-12-09 | `🔧 工程` | **修复轮推送与第三轮复验（feat/rust-native-migration）**：2026-12-08 审查修复（39 文件 +2429/−389）经用户确认通过 GitHub Git Data API（blobs→tree→commit→ref，**非强制**）推送，提交 `9e42af0`（父 `677bf78`、树 `856a5e9`、作者 LianXia233 保留），远程头独立 GET 复核一致。本机 Windows 宿主复跑门禁全绿——`cargo test --locked` **482 通过/0 失败/2 忽略**、`clippy --all-targets --locked -D warnings` **零告警**、node **42 文件全绿**；grep 硬指标核对：Rust 侧 `Command::new("uci")` 归零、Cargo.toml 无 libuci（纯 Rust，`ubus 0.99.0`/`netlink-sys 0.9.0`）、`RPC_METHODS` 18 方法（15+task×3，游标 INT64）、前端 `mt5700.uc` 仍 6 处 `popen`（Task 15 未切）、生产侧外部命令实为零（`ip`×2 仅在 `#[test]` 差分对照）、`SystemTime::now()` 仅在豁免文件。逐任务落点抽查与待办反向印证一致（uevent/firewall 模块缺失、init.d 仍 49 函数、on-uplink/migrate-legacy 仍在）。**覆盖边界**：482 为 Windows 口径，Linux-only 的 ubus/rtnetlink 仅静态核对源码，真实 ubusd 端到端/OpenWrt 实机/uci CLI 差分/Linux 测试计数/mock e2e 本次未复跑。详见审计 §14.9。迁移进度不变（Task 1–7 完成、8 进行中、9–20 待办） |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 10：防火墙模块（UCI + fw4 协作，feat/rust-native-migration）**：新增 `system/firewall.rs`，只改 `firewall` UCI 配置包并经 ubus 调 `firewall.reload`，不直接写 nftables——上行区域三级判定（`wan` 名 → masq=1 且登记现成上行口 → 任意 masq=1）、缺区补建 `lan`/`wan` 与 `lan → wan` 转发、仅登记 `network` 包里真实存在的接口、`masq≠1` 只警告不改写；规则先按 `RULE_NAMES` 清理再按开关重建 `at_rpc_wan_allow`（仅 `src=lan`）/`at_module_wan_allow|block`/`at_module_restrict`，字段与顺序逐字对齐 init.d。新增 `Uci::add_anonymous`（`uci add` 等价：libuci 同款匿名段名、`+` 增量、导出不写段名、`show` 为 `@type[N]`）。与脚本唯一有意差异：按段类型遍历，兼容具名 zone/rule（脚本的 `sed` 只认匿名段，具名 `lan` 会重复建区）。验证：Linux `cargo test --locked` **560 通过/0 失败/2 忽略**（基线 550，+10）、`clippy -D warnings` 零告警、static-check 5 项、34 个 Node 测试全绿；mock e2e 本机 38/41，仍为同样 3 个短信 `+CMGS` 时序抖动（非回归）。**未验证**：真实 fw4 reload 成功性、`uci show firewall` 逐字节对照、规则编译结果，归 Task 19 实机 |
| 未发布 | 2026-12-11 | `📝 文档` `🧪 审计` | **Task 19/20：实机状态与最终审计报告（feat/rust-native-migration）**：新增 `docs/rust-native-migration-report.md`（10 节）与 `docs/rust-native-migration-scan.txt`、可复跑脚本 `scripts/audit-shell-deps.sh`。设备端脚本 1946 行 → 267 行（业务逻辑 0 行），`fs.popen` 13 → 0、`/bin/sh -c` 2 → 0、`nc` fork 6 → 0、`/tmp` 请求文件 3 → 0，生产路径外部命令仅 `modprobe`；Rust 606 passed/2 ignored、Node 36 个与 static-check 5 项全绿。**Task 19 标 `blocked`**：无设备写权限且宿主无 qemu，未伪造实机结论，验收清单见报告 §9 |
| 未发布 | 2026-12-11 | `🔧 工程` `📦 构建` | **Task 18：aarch64 SDK 交叉编译与打包（feat/rust-native-migration）**：24.10.8/mediatek-filogic 实跑 `make package/luci-app-mt5700/compile` rc=0，产出 `luci-app-mt5700_2.1.3-r1_aarch64_cortex-a53.ipk`（2.68 MB），包内 `usr/bin/mt5700d` 为 aarch64 静态 ELF（3.08 MB）；`Depends` 由 `libc` 扩为 `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci`（均为系统既有组件，UCI/ubus 仍是纯 Rust，无新增链接库）；`sdk-build.sh` 拷贝排除 `src/rust/target`、产物定位限定 `usr/bin/mt5700d`、新增 `MT5700_SDK_DIR`；`src/Makefile` 的 `CARGO_TARGET_DIR` 移出 `src/` 并加 `--locked`。验证：rc=0、ARCH.txt `MATCH=yes`、36 个 Node 测试与 static-check 5 项全绿。**未验证**：25.12 APK 产物、CI 四矩阵远端、真机安装启动（Task 19） |
| 未发布 | 2026-12-10 | `🧪 测试` `🔧 工程` | **Task 17：迁移后测试与门禁同步（feat/rust-native-migration）**：`netrate-interface-test` 改用 uci cursor 桩，`hfreq` 改断 ubus 透传；新增 `ucode-rpc-transport-test`（禁 `fs.popen`/`sh -c`、ubus 直调、UCI cursor/lsdir）与 `package-hooks-test`（四钩子生命周期）；`AGENTS.md` 增加 rpcd ucode 约束；`REQUIRED_EXECUTABLES` 无已删入口。验证：36 个 Node 测试全绿、static-check 5 项、`sh -n` 四钩子、Rust 606 基线、clippy 零告警；无新增依赖。**未验证**：CI 的 shellcheck/cargo-deny/e2e 远端结果 |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 16：包管理器生命周期钩子收口（feat/rust-native-migration）**：preinst 保持仅复制旧配置；postinst 在二进制就位后 `--migrate-legacy` → `--init-defaults` → 合并 `.apk-new`/`.opkg-new` → enable/restart → 直接 `--ensure-interfaces`；新增 prerm/postrm，仅在 remove 时停服务、disable 并清 rc.d 链接，升级不停服、不删用户配置/迁移标记/日志。验证：`sh -n` 四钩子通过、新增 package-hooks 契约测试、35 个 Node 测试全绿、static-check 5 项。**未验证**：真实 opkg/apk 升级/卸载顺序，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 15：rpcd ucode RPC 改走进程内 ubus（feat/rust-native-migration）**：`mt5700.uc` 删除 `fs.popen(nc/uci/sh)`、nc/timeout 探测与 `/tmp` 请求文件，单条与 batch 均经 `ubus.call('mt5700d', …)`；UCI 读取改 `ucode-mod-uci` cursor，WAN/USB 枚举改 `fs.lsdir`/`readlink`，健康检查保留 `/proc/net/tcp` 预检与 15s 熔断；RPC 方法名、参数与返回字段不变。验证：TR grep 三项均为 0、static-check 5 项、34 个 Node 测试全绿、mock e2e 见 Task 19 实机回归。**未验证**：目标固件 ubus 模块与 rpcd 进程内连接，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 14：uci-defaults 默认配置兜底迁入 Rust（feat/rust-native-migration）**：默认值仍由包内 `/etc/config/mt5700d` 单一提供，新增 `mt5700d --init-defaults`：已有配置且含 `config` 段原样保留，文件被删优先从 `/rom/etc/config/mt5700d` 恢复整份默认、否则写最小段，存在但缺段时追加且不丢其它段；`uci-defaults` 删除 `uci get/set/commit` 业务，只保留调用与 enable/断言。验证：`cargo test` **606 通过/0 失败/2 忽略**（+3）、clippy 零告警、static-check 5 项、34 个 Node 测试全绿、伪 UCI 目录 CLI 实测。**未验证**：真实全新安装/overlay 异常，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 13：移除 on-uplink.sh、migrate-legacy 迁 Rust（feat/rust-native-migration）**：拨号成功后由 `atclient` 直接查 `AT+CGPADDR`/`AT+CGDCONT?` 判定 IPv6，再同进程 `spawn_blocking` 调 `poststart::on_uplink_known`，不再执行任何钩子脚本；新增 `migrate.rs`（7 测试）移植旧配置恢复/改名、短信归档与用量搬迁、旧防火墙规则清理、旧 `at-webserver` 服务/进程/文件清理，并加 `/etc/mt5700d/migrate-state` 版本标记与失败配置回滚；删除两个 libexec 脚本，Makefile/uci-defaults/sdk-build/exec-mode/README 同步。验证：`cargo test` **603 通过/0 失败/2 忽略**（+7）、clippy 零告警、static-check 5 项、34 个 Node 测试全绿、mock e2e 38/41（3 个短信时序，非回归）。**未验证**：真实旧版升级/中断回滚，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `🔧 工程` | **Task 12：hotplug 脚本变薄（feat/rust-native-migration）**：`usb/99-mt5700d` 与 `iface/99-mt5700d` 缩为 4 行转发胶水，只调 `mt5700d --hotplug-usb`/`--hotplug-iface`；VID/PID 过滤、10s 枚举等待、USB 网卡归属、15s 防自激、有地址跳过与 ifup 决策全部迁入 `poststart.rs`，新增 3 个纯函数单测。验证：`cargo test` **596 通过/0 失败/2 忽略**（+3）、clippy 零告警、static-check 5 项、34 个 Node 测试全绿、`sh -n` 通过。**未验证**：真实 hotplug 派发时序与反复拔插，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `⚡ 性能` `🔧 工程` | **Task 11：init.d 业务逻辑迁移（feat/rust-native-migration）**：init.d 由 1697 行缩到约 150 行，只保留 procd 生命周期、`EXTRA_COMMANDS` 同名转发与开机注册自愈；串口绑定（`system/usbserial.rs`）、接口解析/创建/ifup 预算（`modemif.rs`）、默认 DNS 与 IPv6 判定（`dns.rs`）、拨号协同与目录锁（`uplink.rs`）、启动编排与七个 CLI 动作（`poststart.rs`）、按 exe 清理旧进程（`system/process.rs::kill_by_exe` + `--kill-old`）全部迁入 Rust。`--on-uplink` 缺省时经后端 ubus `mt5700d.at` 查 `AT+CGPADDR`/`AT+CGDCONT?`，`Unknown` 保持 IPv6 DNS 现状；`--stop-cleanup` 清规则并撤默认 DNS；`--reload-config` 只重算 DNS 不 ifup。验证：`cargo test --locked` **593 通过/0 失败/2 忽略**（基线 560，+33）、`clippy -D warnings` 零告警、static-check 5 项、34 个 Node 测试全绿、mock e2e **39/41**（剩余 2 个短信时序用例，非回归）；`sh -n` 通过。**未验证**：真实 OpenWrt 的 `service start/stop/reload`、`--post-start` 冷启动时序、真实 ubusd/netifd/fw4，归 Task 19 |
| 未发布 | 2026-12-10 | `♻️ 重构` `⚡ 性能` `🔧 工程` | **Task 9：USB/串口 uevent 监听与 by-id 设备管理（feat/rust-native-migration）**：新增 `system/serial.rs` 统一 USB 串口扫描与 `/dev/serial/by-id` 维护（命名逐字段对齐 init.d `sync_serial_by_id`：`usb-VID:PID-if<协议号>[-iSerial][-n<N>]`，协议号按十六进制文本归一化、纯点号 iSerial 作废、48 字符截断、根 hub 跳过、无串口清理断链且不建目录；改为只删陈旧链接，消除整批重建的链接空窗）；新增 `system/uevent.rs`（`NETLINK_KOBJECT_UEVENT` 多播监听、解析/1s 去重/`Resync` 缺口上报/断连重连/200ms 可停）；新增 `serialwatch.rs`（启动全量扫描 + 800ms 去抖 + 30s 补偿扫描 + 监听失败降级重试，同步动作全部 `spawn_blocking`）；`serialdetect.rs` 的 sysfs 描述符解析收敛到 `system::serial`。验证：Linux `cargo test --locked` **550 通过/0 失败/2 忽略**（基线 535，+15）、`clippy -D warnings` 零告警、static-check 5 项、34 个 Node 测试全绿；mock e2e 本机 38/41，与 HEAD 干净 worktree 同项同数（3 个短信时序抖动，非回归）。**未验证**：真实模组 by-id 对照/拔插/丢事件注入，归 Task 19 实机 |
| 未发布 | 2026-12-04 | `♻️ 重构` `🔧 工程` | **Rust 原生迁移基础阶段（Task 1–8，feat/rust-native-migration）**：① Spike 验证原生接口可用性，确定纯 Rust 路线（UCI 不链接 libuci、ubus 用 `ubus` crate、rpcd 走 ucode 进程内 ubus 模块）；② 新增 `system` 抽象层（filesystem/process/logging，Linux 与 Windows 双端可编译）；③ 纯 Rust UCI 实现（解析/导出/增量文件/flock/匿名段命名对齐 libuci，`MT5700_UCI_DIR` 可重定向配置根），9 处外部 `uci` 调用全部迁移，mock-modem e2e 改为写真实 UCI 文件；④ 纯 Rust ubus 客户端与事件监听（超时、断连重连、NOT_FOUND 映射），后端注册 ubus 对象 `mt5700d`（15 个 RPC 方法 + `task_status`/`task_cancel`/`task_list`）供 rpcd 进程内直调；⑤ 原生网络栈：rtnetlink（`netlink-sys`）查询接口/地址/路由与 link/address/route 事件，sysfs 兜底与 WAN 归属判定。详见 `docs/rust-native-migration-audit.md` §13–§14。验证：随 Task 9–20 一并复跑（Linux 606 passed/2 ignored、Windows 535 passed/2 ignored、Node 36 测试与 static-check 5 项全绿、mock e2e 41/41） |

---

## 🚀 v2.1.3 · 夜间模式配置抽屉可读性修复

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| v2.1.3 | 2026-11-27 | `🐛 修复` `🎨 界面` | **修复普通模式夜间配置抽屉文字看不见（#63）**：`config-drawer.js` 此前将抽屉背景兜底写为未定义的 `--at-panel-bg`（在普通模式下回落为浅灰 `#f7f7fa`），而文字继承了 `at.css` / `mt5700.css` 在 `html.at-dark` 下的浅色 `--at-text` / `--mt5700-text`，导致暗色主题下出现「浅底浅字」无法辨认。改用 `--mt5700-float-bg` 兜底并补充 `html.at-dark .mt5700-drawer` 暗色背景/文字、`color:inherit` 关闭按钮及暗色错误提示/取消按钮对比度，同步更新 `tests/config-drawer-test.js` 回归断言 |

---

## 🚀 v2.1.2 · AT 命令库与终端命令区重构

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| v2.1.2 | 2026-11-27 | `✨ 新增` `🎨 界面` | **AT 终端命令库扩展**：维护者确认的 9 条常用只读命令（信号强度 / 版本 / SIM 状态 / ICCID / IMSI / 网络注册 / 基站信息 / 网络时间 / IMEI）直接展示为带图标、命令预览与「只读」标识的大卡片；其余低频命令按手册章节归为设备与身份、SIM 与电话本、网络与注册、信号与小区、拨号与地址、时钟与短信、诊断与日志 8 组，收纳进可折叠面板，支持命令名 / 指令 / 用途关键字过滤；重启协议栈、飞行模式、模组重启、流量清零 4 条写操作独立成组并标红，确认文案升级为「谨慎操作」。移除原「已保存的命令 / 来自本机浏览器 localStorage」卡片，常用命令区独占整行按 3×3 对齐，卡片内边距与图标适度放大，输入行只保留发送 / 清空 |
| v2.1.2 | 2026-11-27 | `🔧 工程` | 命令语法逐条对照 V200R001C20 手册核对，收录规则两条：无需额外参数、应答能在后端 2 秒预算内完整返回。`AT+COPS=?` 与 `AT+COPN` 实测超时（后者更隐蔽：被中途截断的半截列表仍报 `success:true`）故不收录。新增 `tests/terminal-command-test.js`（66 项源码断言）与 `tests/terminal-render-test.js`（19 项 DOM 行为断言），锁定命令规模、语法形态、危险标识、搜索过滤、发送中禁用、暗色 hover 与三档响应式；`MT5700_CSS_VERSION` 2.46.10 → 2.46.12 确保样式表真正失效 |

---

## 🚀 v2.1.1 · 时间口径收敛与夜间模式可读性

> 前端业务时间统一改为消费后端 `nettime` 的权威时刻，手机时区或系统时间设错时不再与日志、通知对不上；同时修掉「半套暗色规则」导致的夜间小字看不清。协议向后兼容，老前端忽略 `at_ms` 即可。

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| v2.1.1 | 2026-11-27 | `🐛 修复` | **时间口径收敛**：后端 `at` 应答与 `raw_data` URC 上报注入 `at_ms`（`nettime::now_ms()`，NTP 优先、设备时钟回退）；前端新增 `serverClock(atMs)` 统一格式化后端 epoch，无有效值显示占位、不回退浏览器时钟。趋势图横轴、终端命令历史、REJINFO 上报打戳、REJINFO 卡片展示 4 处业务时间改用权威时刻，手机时区/系统时间设错时仍与日志、通知同源；协议向后兼容，老前端忽略 `at_ms` 即可。失败应答与批量接口同样透传 `at_ms`（`sendBatch` 逐条、status 页预取缓存两个分支都保留），避免 AT 报错条目显示「时间未知」、趋势图横轴退化成序号占位 |
| v2.1.1 | 2026-11-27 | `🎨 界面` | **夜间模式可读性**：补齐日志级别/方向/来源徽章与 `logscroll-btn` 的 `.at-dark` 提亮规则，`--mt5700-text-muted` 暗色值由 `#64748b` 提亮到 `#8fa3b8`（暗底对比度约 3.6:1 → 6.6:1），模组设置页/拨号页局部样式补 `html.at-dark` 分支，信号档位标签不透明度 0.5 → 0.85。此前 logcat 分类徽章已有 21 条暗色规则但这几组漏写，10~11px 小字对比度仅约 2~3:1。`MT5700_CSS_VERSION` 2.46.9 → 2.46.10，确保升级后浏览器重新拉取样式表（`uhttpd` 静态资源恒给 `Last-Modified: 1970`，不递增版本戳会「代码已改、界面未变」） |
| v2.1.1 | 2026-11-27 | `🔧 工程` | 新增 `tests/server-time-test.js`（24 项断言）锁定后端 `at_ms` 注入、前端透传链（含失败应答与批量/预取路径）、4 处违规点禁用浏览器时钟；`global-css-test.js` 第 7 节逐个断言徽章暗色规则成对出现；`usage-source-test.js` 的 `MT5700_CSS_VERSION` 基线同步到 2.46.10；`AGENTS.md` 新增第七章「时间口径规则」固化唯一墙上时间入口与三类时间分流。`checks.yml` 的 Rust 作业显示名改回「Rust 单元测试」，与 `main` 分支保护要求的必需检查 context 对齐（名称不一致曾使 PR 恒为 `blocked`，四项 CI 全绿也合不了） |

---

## 🚀 v2.1.0 · QQ 机器人扫码绑定

> 用手机 QQ 扫码一次搞定「取凭据 + 绑 openid」，替代原先「去开放平台抄 AppID/AppSecret → 再给机器人发一条消息」的两步流程。本版同时修掉扫码链路在 5G 弱网、LuCI 26 与升级重启场景下实机暴露的全部缺陷。

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| v2.1.0 | 2026-11-27 | `✨ 新增` `🛡️ 安全` `🐛 修复` | QQ 通知卡片新增「扫码绑定」：扫码一次取回 AppID/AppSecret/openid；后端建任务/出码/轮询，AES-256-GCM 本地解密后直写 UCI，前端只拿 AppID 与 openid。修复保存覆盖 AppSecret、错误串回显明文密钥、并发出死码、终态失败空转、弱网 6 秒放弃、LuCI 26 模块工厂与保存误报 NO_DATA、升级后 reload 不换进程等问题 |

> **扫码绑定链路**：`POST /lite/create_bind_task`（32B 随机密钥）→ 二维码指向官方 `connect.html`（`task_id` + `_wv=2`）→ 每 2s `POST /lite/poll_bind_result` → `status=2` 时用 AES-256-GCM（`IV(12)‖CT‖TAG(16)`）本地解密 → `uci set/commit` 写入 `qq_app_id / qq_app_secret / qq_target_type / qq_target_id` → 热替换 QQ 通道，无需重启。协议字段与超时对齐 `@tencent-connect/qqbot-connector@1.2.0`。
>
> **实机结论（ImmortalWRT SNAPSHOT / aarch64）**：二维码有效期实测约 150s；扫码 → 凭据落盘 → 测试推送成功；配置文件权限收紧为 0600；扫码后按「保存」不会覆盖新密钥。

---

## 🚀 v1.32 系列 · 工程化收口

> 聚焦性能调优、日志重构、流量口径修正与 CI 门禁加固。用户可见的变化集中在状态页大幅提速、暗色模式与移动端自适应导航。

*📅 2026-11-05 → 2026-11-24 · 包含 14 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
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

## 🎨 v1.30 – v1.31 · 双 UI 模式与全量审查

> 引入 Material Design 3 极简设计语言并重绘全套矢量图标；同时对 Rust 后端 21k 行与前端 24k 行开展三轮全量代码审查，消除潜在并发漏洞。

*📅 2026-10-24 → 2026-11-05 · 包含 15 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.31.1](docs/release-notes/v1.31.1.md) | 2026-11-05 | `🐛 修复` | HFREQINFO 同行多组 NR 载波只解析第一组（Issue #38）；辅载波缺失区分未上报 / 查询失败 / 不适用（#39） |
| [v1.31.0](docs/release-notes/v1.31.0.md) | 2026-11-05 | `✨ 新增` `♻️ 重构` | 全局双 UI 模式：新增 MD3 极简视觉层与独立重绘图标体系，两模式共用同一套业务逻辑 |
| [v1.30.12](docs/release-notes/v1.30.12.md) | 2026-11-05 | `🐛 修复` `🎨 界面` | 邻区扫描与 PDP 上下文两张多列表格在移动端紧凑堆叠；移除空态双角色立绘 |
| [v1.30.11](docs/release-notes/v1.30.11.md) | 2026-11-03 | `✨ 新增` | 模组设置新增 LTE 载波聚合（CA）开关，NR / LTE CA 均可读写状态 |
| [v1.30.10](docs/release-notes/v1.30.10.md) | 2026-11-03 | `🐛 修复` | 流量统计改用模组物理绑定选网卡，不再被 USB 扫描与逻辑接口配置带偏 |
| [v1.30.9](docs/release-notes/v1.30.9.md) | 2026-10-31 | `♻️ 重构` `🎨 界面` | 前端审查整理；定时锁频页重排；定时任务彻底脱离前端（到点唤醒 + 重连补下发） |
| [v1.30.8](docs/release-notes/v1.30.8.md) | 2026-10-30 | `♻️ 重构` | 冗余代码清理：死代码删除、生命周期收敛、重复逻辑合并（含 ARFCN 频段表与 _dispose 钩子） |
| [v1.30.7](docs/release-notes/v1.30.7.md) | 2026-10-29 | `🐛 修复` | 网络切换提醒防刷屏：信号类通知最小间隔 + QQ 通道节流 |
| `v1.30.6` | 2026-10-29 | `🐛 修复` | 恢复被误删除的「修改 IMEI」按钮 |
| [v1.30.5](docs/release-notes/v1.30.5.md) | 2026-10-25 | `🐛 修复` `🎨 界面` | 夜间模式兼容：主题明暗检测 + 暗色样式收口（Issue #26） |
| `v1.30.4` | 2026-10-25 | `🐛 修复` | FOTA 升级流程对照《FOTA 升级指南》V200R001C20 逐条核对修正 |
| `v1.30.3` | 2026-10-25 | `♻️ 重构` | 样式表基础层与实机统一，改用包安装替换热更新 |
| `v1.30.2` | 2026-10-24 | `🎨 界面` | 空态伙伴立绘、插件全局壁纸（网格 + 随机角色）与壁纸开关 |
| `v1.30.1` | 2026-10-24 | `🎨 界面` | 调制方式与空间流卡片 SVG 重绘、移动端适配、英雄栏高度收紧 |
| `v1.30.0` | 2026-10-24 | `🐛 修复` | 三轮全量审查修复：AT 通道并发、rpcd 参数契约、fw4 规则解析、温度汇总口径 |

---

## 💬 v1.26 – v1.29 · 短信重构与 AT 通道治理

> 短信中心演进为即时通讯（IM）级聊天界面，创新引入 AT 通道分级预算机制攻克阻塞卡顿；建立高精度 NTP 时间对齐。

*📅 2026-10-22 → 2026-10-23 · 包含 6 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.29.0](docs/release-notes/v1.29.0.md) | 2026-10-23 | `🐛 修复` `⚡ 性能` | 修短信中心打开后其它页面卡死（Issue #23）：AT 通道分级预算 + 租约瘦身 + 空态立绘更新 |
| [v1.28.0](docs/release-notes/v1.28.0.md) | 2026-10-23 | `✨ 新增` `🎨 界面` | 推送前缀统一、三类正文排版重做、QQ 推送富文本化并拆出独立 qqpush 模块 |
| [v1.27.0](docs/release-notes/v1.27.0.md) | 2026-10-23 | `🎨 界面` `♻️ 重构` | 全局视觉收口（看板娘防遮挡 + 弹窗重做）、运行日志按类别细分、发出时刻改用 NTP |
| [v1.26.2](docs/release-notes/v1.26.2.md) | 2026-10-23 | `✨ 新增` `🎨 界面` | 短信中心重做成 IM 界面，并补上「发出去的短信」这条一直缺失的记录链 |
| [v1.26.1](docs/release-notes/v1.26.1.md) | 2026-10-22 | `🐛 修复` | 短信收发链路逐条对照实机实现与厂商四份文档复核：修 5 处、补 1 处超时 |
| [v1.26.0](docs/release-notes/v1.26.0.md) | 2026-10-22 | `♻️ 重构` `🛡️ 安全` | 短信模块深度重构：最高优先级调度、事务级互斥；升级 rustls-webpki 修 RUSTSEC-2026-0382 |

---

## 📊 v1.20 – v1.25 · 流量统计与信号可视化

> 连通流量统计、签约速率获取、实时信号趋势图与网络拓扑卡片；补齐精准时区口径与定时自动清零策略。

*📅 2026-10-16 → 2026-10-22 · 包含 15 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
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

## 🌟 v1.15 – v1.19 · 视觉与交互重构

> 全新落地 Soft Anime 自绘设计系统与高精度矢量仪表遥测，彻底摆脱传统模板粗糙质感；修缮核心链路安全。

*📅 2026-10-15 → 2026-10-16 · 包含 9 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
| :--- | :---: | :--- | :--- |
| [v1.19.1](docs/release-notes/v1.19.1.md) | 2026-10-16 | `🐛 修复` | 修复手机端信号趋势需要长按才能看数据 |
| [v1.19.0](docs/release-notes/v1.19.0.md) | 2026-10-16 | `♻️ 重构` `🎨 界面` | 信号趋势图表全面重做 |
| [v1.18.3](docs/release-notes/v1.18.3.md) | 2026-10-16 | `🐛 修复` | 修复移动端看板娘头像被压成椭圆 |
| [v1.18.2](docs/release-notes/v1.18.2.md) | 2026-10-16 | `🐛 修复` | 修复移动端英雄区看板娘排版（压缩产物中样式被反超） |
| [v1.18.1](docs/release-notes/v1.18.1.md) | 2026-10-16 | `🐛 修复` | 修复深度网络诊断上行发射功率无数据 + 移动端英雄区排版 |
| `v1.18.0` | 2026-10-16 | `✨ 新增` | 拨号页：常用运营商 APN 预设按四大运营商实际接入点重做 |
| `v1.17.0` | 2026-10-16 | `♻️ 重构` | 代码审计清理：移除死代码 / 冗余代码 / 孤立代码 |
| `v1.16.0` | 2026-10-16 | `♻️ 重构` | LuCI 原生化改造：移除独立夜间模式与英雄栏动态 SVG |
| [v1.15.0](docs/release-notes/v1.15.0.md) | 2026-10-15 | `♻️ 重构` `🛡️ 安全` | Soft Anime 设计系统 + 高精度矢量遥测；CA 多分量波、PCI 进制、RPC 注入修复、承载接口可选 |

---

## 🔔 v1.14 系列 · 推送与通知体系

> 落地官方 QQ 机器人 API v2、信号定时巡检、模组异常告警与可定制文案模板；通知系统由「可用」升华为「高度可配置与可靠」。

*📅 2026-10-02 → 2026-10-12 · 包含 22 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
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

## ⚓ v1.12 – v1.13 · 起步与稳定性

> 毛玻璃 UI 首版交付、运行日志三视图成型、上行防火墙自动登记与 CI 架构门禁 —— 奠定高可靠管理地基。

*📅 2026-09-15 → 2026-10-02 · 包含 10 个迭代版本*

| 版本 | 发布日期 | 分类 | 主要改进与变更摘要 |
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

### 📝 维护约定与说明

> [!NOTE]
> 1. **主干摘要口径**：表格仅收录每个版本的**核心主干变更**；若单个版本包含多项并列改动，优先突出对用户影响面最大的改动项。
> 2. **独立发布说明**：凡版本号带有超链接者，均对应 [`docs/release-notes/`](docs/release-notes/) 目录下的独立深度发布说明；其余版本未建独立说明文件。
> 3. **历史明细追溯**：重写（2026-11-17）前的逐条明细（约 2352 行 / 392 KB）完整保留于 Git 历史记录中，可通过 `git log -p --follow CHANGELOG.md` 随时回溯。
> 4. **版本一致性约束**：每次发版提升版本号时，本表首行版本必须与顶层 `Makefile` 的 `PKG_VERSION`、`compat.js` 的 `MT5700_UI_VERSION`、`Cargo.toml` 的 `version` 以及 `docs/release-notes/v<版本>.md` 严格对齐（详见 `AGENTS.md` 规范）。
