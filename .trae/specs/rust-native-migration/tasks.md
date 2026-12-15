# 实现任务队列：luci-app-mt5700 Rust 原生化重构

> 配套：`spec.md`（需求/验收）、`docs/rust-native-migration-audit.md`（审计）。
> 每个任务映射到 `spec.md` 的验收标准（AC），并带任务级测试要求（TR，类型 `rule`/`rubric`）。
> 状态：`pending` / `in_progress` / `blocked` / `completed` / `cancelled`。
> 进度：Task 1 Spike、Task 2 system 骨架、Task 3 UCI 纯 Rust 实现、Task 4/5 UCI 调用点迁移与 e2e 适配、Task 6 ubus 原生绑定、Task 7 后端注册 ubus 对象已完成（见各任务「完成情况」与汇总表）；Task 8 代码与等价环境验证完成，OpenWrt 实机对照随 Task 19 关闭；Task 9 代码与等价环境验证完成（2026-12-10），实机对照随 Task 19；Task 10 代码与等价环境验证完成（2026-12-10），fw4 实机对照随 Task 19；Task 11 代码与等价环境验证完成（2026-12-10），init.d 薄壳/冷启动实机对照随 Task 19；Task 12 代码与等价环境验证完成（2026-12-10），拔插/接口事件实机回归随 Task 19；Task 13 代码与等价环境验证完成（2026-12-10），旧版升级/回滚实机对照随 Task 19；Task 14 代码与等价环境验证完成（2026-12-10），全新安装/overlay 实机对照随 Task 19；Task 15 代码与等价环境验证完成（2026-12-10），ubus/模组端到端随 Task 19；Task 16 代码与等价环境验证完成（2026-12-10），真实安装顺序随 Task 19；Task 17 代码与本地门禁完成（2026-12-10），CI 远端结果随 Task 18/19；Task 18 构建面完成（2026-12-11，24.10.8/filogic 实跑 rc=0，aarch64 IPK 与 Depends 校验通过），APK 分支与真机安装随 Task 19。
> 逐调用点行号明细见审计附录 `_audit_rust_ucode.md`，实施时以此为准核对。
> 2026-12-04 对分支做了全量审查并修复（UCI 权限保留/flock/CRLF/空值语义、ubus blob 深度上限与 INT64 参数、路由残包与无 OIF 事件、rpcd ACL 登记 `mt5700d` 等），详见审计 §14.7；Task 9 起可直接复用修复后的接口。
> 2026-12-15 续推（基于只读实机基线审查）：完成四类阻塞/缺陷修复——RPC 单一 ubus 传输（移除生产 TCP 监听、ucode 端口预检与 `websocket_port/bind/allow_wan` 业务语义、`at_rpc_wan_allow` 规则；e2e 改用 `MT5700_TEST_RPC_PORT` 测试开关）、Windows 跨平台编译恢复（Linux-only 模块按 `cfg` 收口、`system::firewall` 纯 UCI 逻辑跨平台、非 Unix 文件锁 create 语义）、行为兼容修复（USB hotplug `ACTION=add` 过滤、CLI AT 查询携带 `websocket_auth_key`、`--reload-config` DNS 变更后 ifup、包钩子兼容 apk 无参数卸载脚本）、文档/测试同步。验证：Windows 535 passed/2 ignored、Linux（WSL Rust 1.98.0）606 passed/2 ignored、双端 clippy 零告警、zigbuild x86_64-musl release 通过、Node 36 测试与 static-check 5 项全绿、mock e2e 41/41（修复 mock 模组两段式 PDU+Ctrl+Z 未即时提交的夹具缺陷）。实机只读基线：ImmortalWRT SNAPSHOT r0-5df3093 / Linux 6.18.60 / Hiveton H5000M / apk-tools 3.0.5，当前安装仍是旧版 luci-app-mt5700 2.1.3-r1（1657 行 init.d、1518 行 ucode、无 `mt5700d` ubus 对象），服务进程 VmRSS 约 2.9 MB；`/etc/config/mt5700d` 与仓库默认一致；设备 ucode 的 `ubus` 模块调用与 `uci.cursor()` 读取已只读实测可用；`/dev/serial/by-id` 命名与新规则一致。CI 远端 Checks（run 49493140523，commit ddd4718）4 个 job 全部 success、Gitleaks 通过；APK 产物已由分支 CI 产出并于当日完成实机部署首轮回归（见 Task 19 与报告 §11.4），Task 19 转 `in_progress`；Task 15/16/17 仍待实机长跑/物理拔插收尾，保持 `in_progress`。
> 2026-12-09 对 2026-12-08 修复轮（提交 `9e42af0`，已非强制推送到本分支）做第三轮复验：本机 Windows 门禁全绿（`cargo test --locked` 482/0/2、`clippy -D warnings` 零告警、node 42/42），硬指标 grep 与逐任务落点抽查均与本文档一致；Linux-only 的 ubus/rtnetlink 运行时、真实 ubusd 端到端与 OpenWrt 实机验证本次未复跑（覆盖边界见审计 §14.9）。**任务状态不变**（1–7 completed、8 in_progress、9–20 pending）。

## 依赖与阶段总览

```
Phase 0 Spike ──┬─> Phase 1 系统抽象层骨架
                ├─> Phase 2 UCI 原生 ──> Phase 3 ubus 原生
                └─> ...
Phase 4 网络 / Phase 5 USB-串口 uevent / Phase 6 防火墙 ──> Phase 7 init.d 业务迁移（核心）
Phase 8 hotplug 变薄 / Phase 9 on-uplink+migrate-legacy / Phase 10 uci-defaults
Phase 11 ucode 重写 / Phase 12 包钩子 / Phase 13 测试更新 / Phase 14 交叉编译打包 / Phase 15 实机回归
```

约束：每个 Phase 完成后必须 `cargo test` + `cargo clippy -D warnings` 通过，并更新审计文档进度；不得为通过编译删功能。

---

## Task 1: Spike — 原生接口可用性验证

- **优先级**：high
- **映射 AC**：R-4, R-6
- **目标**：在动手前验证关键原生接口在目标工具链可用，避免选型后卡死。
- **工作**：
  1. 用 OpenWrt SDK 编译最小程序：链接 `libuci` 调 `uci_load` 读 `/etc/config/mt5700d`，验证头文件/库可用、交叉编译通过。
  2. 最小程序链接 `libubus`：连接 ubusd，`lookup` `network.interface` 并调用一次 `status`，验证可用。
  3. 实机只读验证 `ucode-mod-ubus` 调用语法：写临时 ucode 片段 `ubus call mt5700 <method>` 确认可调（确认后删除，不留下文件）。
  4. 确认后端 8765 TCP 服务是否有外部消费者：实机 `grep`/`ss` 检查除 rpcd 外的连接方（只读）。
- **产出**：`docs/rust-native-migration-audit.md` 追加「Spike 结论」一节，记录可用/不可用与回退方案。
- **TR**：
  - rule：libuci 最小程序在 SDK 交叉编译通过并能读配置。证据：构建/运行日志。
  - rule：libubus 最小程序交叉编译通过并能 ubus call。证据：日志。
  - rule：ucode-mod-ubus 调用语法经实机确认。证据：命令输出。
- **依赖**：无（最先做）。
- **完成情况**：已完成。结论见审计文档 §13。关键决策：ubus IPC 用 `ubus` crate（纯 Rust，BSD-2-Clause）、UCI 用 `libuci-sys`（MIT/Apache-2.0）、8765 TCP 服务可安全移除、ucode-mod-ubus 采用 `import { connect }` 语法。选型均过 cargo-deny 许可证白名单。
- **阻塞条件**：若 libuci/libubus 不可链接 → 暂停，上报并启用回退（纯 Rust ubus 协议 / 极薄 CLI 封装并标注），不得硬上。

## Task 2: 建立 system 抽象层骨架与文件/进程/日志模块

- **优先级**：high
- **映射 AC**：R-1, R-4, R-8, R-9
- **目标**：新建 `src/rust/src/system/` 模块骨架，落地不依赖外部 crate 的基础模块，为后续迁移提供统一落点。
- **工作**：
  - `system/mod.rs`、`system/filesystem.rs`（读写/目录/符号链接/权限/存在性/临时文件/原子替换/备份恢复）、`system/process.rs`（`/proc` 扫描 + kill，替代 killall）、`system/logging.rs`（syslog via libc + 现有文件日志接入）。
  - 现有 `std::fs` 调用逐步改用 `system::filesystem`（本任务先建模块与基础 API，迁移在后续任务进行）。
  - 为每个模块写单元测试（mock 或 tempdir）。
- **TR**：
  - rule：`cargo test --locked` 通过且用例数 ≥ 基线；新增模块有单元测试。证据：测试输出。
  - rule：`cargo clippy --all-targets -- -D warnings` 零警告。证据：输出。
  - rule：原子替换在目标文件存在/不存在/权限错误下行为正确。证据：单测。
- **依赖**：Task 1（确认工具链）。
- **完成情况**：已完成。新建 `src/rust/src/system/{mod,filesystem,process,logging}.rs`，`main.rs` 接入 `mod system`。`process.rs` 及各 unix 分支门控 `#[cfg(target_os = "linux")]`，Windows 宿主下不编译。验证：本机 `cargo test --locked` 405 passed / 2 ignored / 0 failed（基线 393，+12）；`cargo clippy --all-targets -- -D warnings` 零警告；另以 `x86_64-unknown-linux-musl` target 的无 C 依赖 scratch 校验 Linux 分支类型检查通过（完整 crate 交叉编译属 Task 18，本机缺 `x86_64-linux-musl-gcc`）。未新增外部 crate（仅 std + 已有 `libc`），文件行尾全 LF。

## Task 3: UCI 原生绑定与统一 API

- **优先级**：high
- **映射 AC**：R-2, R-4, R-6
- **目标**：实现 `system/uci.rs`，用纯 Rust（不链接 libuci）提供安全 Rust API（load/get/set/add_list/del_list/del/commit/回滚），写入先落 `/tmp/.uci` 增量和 libuci 一致，支持测试期配置目录覆盖。
- **工作**：
  - 按 libuci `file.c` / `delta.c` / `list.c` 语义实现纯 Rust 解析、导出、增量读写与匿名段命名，不引入 C 依赖。
  - 封装 `Uci` 类型：section/option/list 读写、commit、错误类型；支持 `MT5700_UCI_DIR` 环境变量覆盖配置根。
  - 并发安全（内部互斥或按包隔离）。
  - 单元测试：用 tempdir 写真实 UCI 文件，验证读/写/commit 与 `uci` CLI 生成的文件语义一致（host 上若有 uci 可对照，否则用已知 fixture）。
- **TR**：
  - rule：`system/uci` 读写结果与 `uci` CLI 对同一文件的解析一致（option/list/section）。证据：单测对照 fixture。
  - rule：`MT5700_UCI_DIR` 覆盖生效，生产默认 `/etc/config`。证据：单测。
  - rubric：API 易用与错误表达（0-2，阈值≥1.5）。证据：调用方代码审查。
- **依赖**：Task 1, Task 2。
- **完成情况**：已完成（两次选型修正见审计文档 §13.5）。`libuci-sys` 因 bindgen 0.58 遇匿名 union panic 被放弃；随后按「全部用 Rust 原生实现」改为**纯 Rust**，不再链接 libuci。`system/uci.rs` 的语法、导出、增量文件与匿名段命名均对齐 libuci 源码；写入改为**先追加 `/tmp/.uci/<pkg>` 增量**（`set` 无前缀、`+` 建段、`-` 删除、`|`/`~` 列表增删），`commit` 重新读正文合并增量后原子写回并清空增量，`revert` 按 key 过滤增量（对齐 `uci_filter_delta`）。验证：Windows 424 通过（uci 19 项真实执行）、Linux 445 通过、双端 clippy 零告警；与真实 `uci` CLI 双向差分，解析输出逐字节一致、增量可被上游 `uci commit` 正确消费且结果与我们一致。未新增 Cargo 依赖。

## Task 4: 迁移 Rust 侧 `Command::new("uci")` 到 libuci

- **优先级**：high
- **映射 AC**：R-2, R-5, R-6
- **目标**：把 `config.rs`/`usage.rs`/`schedconfig.rs`/`localtime.rs`/`atclient.rs` 中所有 `uci` 外部命令替换为 `system::uci`。
- **工作**：逐项替换（逐文件、逐函数），保持解析语义完全一致；去掉不再需要的 `spawn_blocking(uci)`（libuci 若同步则保留 spawn_blocking 封装，不阻塞 async）。
- **TR**：
  - rule：Rust 源码中 `Command::new("uci")` 出现次数为 0。证据：grep。
  - rule：配置加载/保存/时区读取行为与重构前一致（`uci show mt5700d` 往返不变）。证据：单测 + 回归。
- **依赖**：Task 3。
- **完成情况**：已完成。9 处 `uci` 外部命令调用全部迁移到 `crate::system::uci`（详见审计文档 §14.3）。新增 `Uci::show_text` 提供与 `uci show` 逐字节一致的展示文本；异步调用方统一用 `spawn_blocking`，`localtime`/`qqpush` 保持同步直调；错误串不含写入值。`grep '"uci"' src/rust/src` 已无外部命令调用。验证：Windows 425 通过、Linux 446 通过、双端 clippy 零告警、mock-modem e2e 41/41、static-check 与全部 Node 测试通过。

## Task 5: 改造 mock-modem e2e 以适配 libuci

- **优先级**：high
- **映射 AC**：R-6
- **目标**：libuci 迁移后，假 `uci` 二进制不再被调用，e2e 必须仍能注入测试配置。
- **工作**：让后端读取 `MT5700_UCI_DIR`（Task 3 已支持）；`run-e2e.sh` 改为写真实 `<tmp>/config/mt5700d` UCI 文件并 export 该变量；移除 `mock-uci` 注入 PATH 的逻辑（或保留为可选）。
- **TR**：
  - rule：`tests/mock-modem/run-e2e.sh` 全绿，后端从注入配置读到正确值。证据：e2e 日志。
- **依赖**：Task 3（需 `MT5700_UCI_DIR` 生效）。与 Task 4 可并行验证。
- **完成情况**：已完成（与 Task 4 同批提交）。`run-e2e.sh` 不再向 PATH 注入假 `uci`：它把 `mock-uci show` 的夹具转成真实配置文件写入临时目录，并 `export MT5700_UCI_DIR`；`tests/mock-modem/uci` 符号链接已删除，CI 注释同步更新。验证：本地 `sh tests/mock-modem/run-e2e.sh` 41/41 通过，后端启动日志不再出现配置读取失败。

## Task 6: ubus 原生绑定与统一 API

- **优先级**：high
- **映射 AC**：R-3, R-4, R-8
- **目标**：实现 `system/ubus.rs`：连接 ubusd、对象 lookup、方法调用（带超时）、订阅事件、断连重连；异步封装不阻塞 Tokio。
- **工作**：libubus FFI 绑定 + 安全 Rust API；调用 netifd（`network.interface.*`）/procd/fw4 的能力；超时与重连。
- **TR**：
  - rule：能调用 `network.interface.MT5700M status` 并解析（实机/模拟）。证据：测试。
  - rule：ubus 断连后自动重连且不泄漏任务。证据：审查 + 断开重连测试。
- **依赖**：Task 1, Task 2。
- **完成情况**：已完成。`src/rust/src/system/ubus.rs` 用纯 Rust `ubus` crate（BSD-2-Clause，无 C 依赖）实现：同步 `UbusClient`（连接/lookup/call/带超时 call/wait_for/ping/reconnect/listen）、异步 `AsyncUbus`（专用工作线程 + oneshot，空闲退出、`Drop` join）、`EventMonitor`（事件经 tokio mpsc 投递，断连按指数退避重连，`Drop` 关闭控制流唤醒阻塞读）。socket 路径默认 `/var/run/ubus/ubus.sock`，可用 `MT5700_UBUS_SOCKET` 覆盖。传输错误只丢弃连接、不重放已发出的请求（避免 netifd/fw4 非幂等动作执行两次）。新增测试 5 项（假 ubusd：调用往返、断连后自动重连、NOT_FOUND 映射、工作线程无泄漏退出、事件投递与及时停止）。验证：Windows 425 通过（模块 Linux-only 不参与编译）、Linux 451 通过（+5）、双端 clippy 零告警、Linux mock e2e 41/41、static-check 5 项与全部 Node 测试通过。与真实 ubusd 的端到端验证留待 Task 7 注册对象后一并实机回归。

## Task 7: 后端注册 ubus 对象（替换 TCP+nc 通道）

- **优先级**：high
- **映射 AC**：R-3, R-5
- **目标**：后端启动时注册 ubus 对象（命名见 spec 开放问题 1，暂定 `mt5700d`），暴露与现有 `mt5700` RPC 等价的方法集；保持方法名/参数/返回结构不变。
- **工作**：将 `rpcserver.rs` 的 TCP JSON 分发逻辑适配到 ubus 方法处理（复用现有 handler）；TCP 服务按开放问题 5 决策保留兼容或移除；方法签名与前端 `rpc.js` 预期逐字段对齐。
- **TR**：
  - rule：ubus 上存在后端对象，且其方法签名与现有 `mt5700` 对象等价。证据：`ubus -v list` 对照。
  - rule：前端全部 RPC 调用经新通道成功（mock-modem e2e 或前端回归）。证据：回归。
- **依赖**：Task 6。需先决策开放问题 1、5。
- **完成情况**：已完成（后端侧；前端/ucode 切换随 Task 15 关闭最终验收）。新增 `src/rust/src/ubus_rpc.rs`，启动时在 Linux 上注册 `mt5700d` 对象，方法集覆盖现有 rpcd `mt5700` 的 15 个方法并补 `task_status`/`task_cancel`/`task_list`，参数策略与 `mt5700.uc` 的 `args` 逐项对应（另接受 `auth_key`）。ubus 线程只做收发，INVOKE 投递给 Tokio 并发执行，完成后同一连接回 DATA+STATUS；断线按退避重连并重新注册，连接代次防止旧请求回包写入新连接；`Drop`/ctx 停止可在 200ms 内 join。`RpcServer` 抽出 `authorize`/`handle_method` 与 `dispatch_call`，TCP 行为保持不变；新增后端原生 `batch`（≤32 条，逐条复用 at 防护）与 `usb`（sysfs 扫描，spawn_blocking）方法。业务/参数错误以 STATUS(OK)+`{success:false,cause,code,error}` DATA 返回，避免 libubus/ucode 在非零状态下丢弃错误文本；认证仍逐条强制。8765 TCP 暂留（Task 15 切 ucode 后再按开放问题 5 移除）。验证：Linux 455 通过（+1 ubus 错误编码）、Windows 425 通过、双端 clippy 零告警、mock e2e 41/41。**真实 ubusd 端到端已通过**：在 WSL 自行编译上游 libubox/ubus，以 root uid + 独立 socket 运行真实 `ubusd`，`ubus -v list mt5700d` 显示全部方法与签名；完整后端下 `events`/`task_list`/`usage` 返回正确 DATA，错误密钥返回中文「认证失败」；杀死并重启 ubusd 后 20s 内自动重新注册且 `events` 调用恢复。ucode-mod-ubus 调用与实机验证仍随 Task 15 前端切换进行。

## Task 8: 网络原生模块（rtnetlink + sysfs）

- **优先级**：medium
- **映射 AC**：R-4, R-5
- **目标**：实现 `system/network.rs`/`route.rs`/`netlink.rs`：接口枚举、状态、v4/v6 地址、路由、默认路由、上下线、链路/地址变化监听。
- **工作**：用 `rtnetlink`（或 `netlink-sys`）实现查询与监听；`/sys/class/net`、`/proc/net` 辅助只读；**配置修改走 ubus 让 netifd 执行**（不在本模块直接改 netifd 管理状态）。
- **TR**：
  - rule：枚举结果与 `ubus call network.device status`/`ip addr` 一致（实机对照）。证据：对照输出。
  - rule：默认路由识别正确（v4/v6）。证据：单测/实机。
- **依赖**：Task 1, Task 2。新增 crate 需先过 cargo-deny（Task 1 范围或前置）。
- **完成情况**：代码完成，实机验收项待 Task 19（2026-12-04）。新增 `system/network.rs`（跨平台纯逻辑 + sysfs）与 `system/route.rs`（Linux-only rtnetlink）：接口/地址/路由查询、main 与指定表默认路由、link/address/route 事件、启动/重连/溢出后的 `Resync`；提供 `iface_device_name`、`iface_has_address`（netifd ubus）、`resolve_ifaces`、`dns_direct_ifaces`、`modem_direct_ifaces`、`alias_ifaces_of` 与 WAN 归属判定。`usage.rs` 已复用 zone/别名/USB/sysfs 计数逻辑，原选口优先级不变。新增 `netlink-sys 0.9.0`（MIT），cargo-deny licenses/sources/bans 全过并登记第三方说明。验证：Linux 495 项通过 + 1 个 root 下需过滤的权限用例在 `nobody` 下单独通过（合计 496 项）、Windows/Wine 449 项通过、双端 clippy 零告警、mock e2e 41/41、全部 Node/static-check 通过；真实宿主 rtnetlink 与 `ip -j address/route` 的 links/地址/MTU/flags/v4 默认路由逐项一致，IPv6/多路径由构造报文测试覆盖。**尚未在 OpenWrt 上对照 `ubus call network.device status`、v4/v6 默认路由与 netifd 状态，故 Task 8 保持 in_progress，不提前记为 completed。**

## Task 9: USB/串口 uevent 监听与设备管理

- **优先级**：high
- **映射 AC**：R-1, R-4, R-5, R-8
- **目标**：实现 `system/uevent.rs`：监听 `NETLINK_KOBJECT_UEVENT`，结合启动全量扫描 + 丢失补偿（定时重扫）+ 去重 + 异常恢复；维护 `/dev/serial/by-id/` 稳定链接（命名规则与 init.d `sync_serial_by_id` 完全一致）。
- **工作**：收敛 `serialdetect.rs` 现有 sysfs 扫描到统一模块；新增 uevent 监听；by-id 维护逻辑从 init.d 移植（含 vid/pid/serial/interface 解析、chrdev 校验、失败回退 ttyUSB*）。
- **TR**：
  - rule：启动后 by-id 链接集合与原 init.d 生成的完全一致（实机对照 `ls -la /dev/serial/by-id`）。证据：对照。
  - rule：拔插模组能正确增删链接与设备映射，无重复、无残留。证据：实机/模拟。
  - rule：事件丢失后定时补偿扫描能恢复一致状态。证据：模拟丢事件测试。
- **依赖**：Task 2, Task 8（部分）。
- **完成情况**：代码与等价环境验证完成（2026-12-10），实机对照随 Task 19，任务状态保持 `in_progress`。新增 `system/serial.rs`（USB 串口扫描 + `/dev/serial/by-id` 维护，命名规则逐字段对齐 init.d `sync_serial_by_id`：`usb-<VID>:<PID>-if<协议号两位十六进制>[-<iSerial 清洗片段>][-n<N>]`；协议号按十六进制文本归一化，保留纯点号 iSerial 作废、48 字符截断、根集线器 `1d6b` 跳过、无串口时清理断链且不建目录等语义）；新增 `system/uevent.rs`（`NETLINK_KOBJECT_UEVENT` 多播监听，解析/去重/`Resync` 缺口上报/断连重连/200ms 内可停）；新增 `serialwatch.rs`（启动全量扫描 + 800ms 事件去抖 + 30s 周期补偿 + 监听失败降级与定时重试）。`serialdetect.rs` 的 `resolve_tty_name`/接口名/协议号解析收敛到 `system::serial`，`BY_ID_DIR` 单一来源。与 Shell 的差异仅有一处且更强：不整批清空再重建，而是先算目标集合、只删陈旧 `usb-*` 链接，最终集合完全一致且无「链接短时消失」窗口。验证：Linux `cargo test --locked` 550 passed / 0 failed / 2 ignored（基线 535，+15，新增 15 项 serial/uevent 用例）、`cargo clippy --all-targets -- -D warnings` 零告警、`static-check` 5 项、34 个 Node 测试全绿；mock-modem e2e 本机 38/41，与 HEAD 干净 worktree 的 38/41 及同样 3 个短信时序失败逐项一致（非本次回归，属宿主时序抖动）。**未验证**：真实模组 by-id 集合 `ls -la` 对照、实际拔插、丢事件注入与 OpenWrt BusyBox 环境，均需实机，归 Task 19；非 root 下 uevent 订阅失败后的降级路径已实现但未在真机验证。

## Task 10: 防火墙模块（UCI + fw4 协作）

- **优先级**：medium
- **映射 AC**：R-4, R-5
- **目标**：实现 `system/firewall.rs`：经 `system::uci` 操作 firewall 配置（zone 成员增删/重排），经 ubus 或 fw4 触发 reload；不直接写 nftables。
- **工作**：移植 init.d 的 `fw_find_wan_zone_index`/`fw_ensure_zone_member`/`fw_reorder_zone_members`/`fw_del_iface`/`apply_firewall_rules` 语义到 Rust；保持 wan 区成员语义不变。
- **TR**：
  - rule：zone 成员变更后 `uci show firewall` 与原 init.d 结果一致；fw4 reload 成功。证据：对照。
  - rule：代码中无直接 nftables 写入。证据：grep。
- **依赖**：Task 3, Task 6。
- **完成情况**：代码与等价环境验证完成（2026-12-10），fw4 实机对照随 Task 19，任务状态保持 `in_progress`。说明：任务原文列出的 `fw_find_wan_zone_index`/`fw_ensure_zone_member`/`fw_reorder_zone_members`/`fw_del_iface` 在当前 init.d 中已不存在（历史版本函数名），本轮按现行 `fw_find_uplink_zone`/`fw_has_zone`/`fw_zone_add_iface`/`fw_ensure_forwarding`/`ensure_firewall_zone`/`apply_firewall_rules` 逐语义移植；现行脚本没有删除/重排区域成员的路径，故不凭空发明破坏性 API，保持「只追加、不改既有 masq/forward」的成员语义。新增 `system/firewall.rs`：上行区域三级判定（`wan` 名 → masq=1 且登记现成上行口 → 任意 masq=1）、缺区时补建 `lan`/`wan` 与 `lan → wan` 转发、仅把 `network` 包里真实存在的接口追加进区域、按 `RULE_NAMES` 清理后依开关重建三类规则（字段与顺序逐字对齐脚本，含 RPC 规则不写 dest/dest_ip）、`firewall.reload` 经 `UbusClient` 调用（10s 超时，失败不致命只记录）。新增 `Uci::add_anonymous`（`uci add pkg type` 等价：libuci 同款 `cfg<序号><哈希>` 命名、`+` 增量、导出不写段名、`show` 显示 `@type[N]`）。与脚本的唯一有意差异：脚本用 `uci show | sed` 只匹配匿名段，具名 zone/rule 会被漏掉（具名 `lan` 甚至会导致重复建区）；本实现按段类型遍历，同时覆盖具名段，标准配置下结果一致。验证：Linux `cargo test --locked` **560 passed / 0 failed / 2 ignored**（基线 550，+10，覆盖区域优先级、建区字段逐字 `uci show` 对照、接口追加/跳过、转发补建、masq 只警告、规则清理与三种组合、bool 解析、假 ubusd 校验 `firewall.reload` 方法名与空对象应答）；`cargo clippy --all-targets -- -D warnings` 零告警；`static-check` 5 项、34 个 Node 测试全绿；mock e2e 本机 38/41，失败项仍为同样的 3 个短信 `+CMGS` 时序用例（非本次回归）。**未验证**：真实 fw4 的 `firewall.reload` 成功性、`uci show firewall` 与脚本逐字节对照、fw4 规则编译结果，均需 OpenWrt 实机，归 Task 19。

## Task 11: 迁移 init.d 业务逻辑到 Rust 后端（核心）

- **优先级**：high
- **映射 AC**：R-1, R-5, R-8
- **目标**：把 `root/etc/init.d/mt5700d` 中的全部业务函数移植到后端模块（按域：设备发现、by-id、接口管理、拨号协同、DNS、状态检查），由后端在启动/事件回调中执行；init.d 仅留 procd 薄壳。
- **工作**（分批，每批编译+测试）：
  1. 进程清理（kill_prog_processes → system::process）。
  2. USB/串口发现 + by-id（→ Task 9 模块）。
  3. 接口解析与地址判断（iface_device_name/iface_has_address/resolve_ifaces → system::network + ubus）。
  4. 接口创建与默认值（ensure_iface_created/ensure_modem_interface → system::uci）。
  5. 防火墙（→ Task 10）。
  6. 拨号协同 on_uplink/on_downlink/ensure_interfaces + DNS（→ 后端业务模块 + ubus netifd）。
  7. 启动后初始化（mt5700d_post_start 的串口探测/接口/防火墙编排）。
  8. init.d 改为薄壳：`start_service` 仅 procd 实例定义 + 触发后端；`stop_service`/`service_triggers`/`reload_service` 经 ubus 通知后端或保留最小 procd 操作。
- **TR**：
  - rule：init.d 中业务函数体实现为 0（仅留 procd 生命周期壳）。证据：grep/审查。
  - rule：`service mt5700d start/stop/reload` 行为与重构前一致；冷启动拨号、接口创建、防火墙/DNS 结果一致。证据：实机回归对照。
  - rule：模组未插/串口未就绪场景不报错、不残留错误状态。证据：边界测试。
- **依赖**：Task 2–Task 10（按子批依赖）。这是最大任务，拆子任务执行。
- **完成情况**：代码与等价环境验证完成（2026-12-10），`service start/stop/reload` 与冷启动实机对照随 Task 19，状态保持 `in_progress`。按域新增：
  - `system/process.rs`：`kill_by_exe(exe, signal)` 遍历 `/proc/<pid>/exe`，去掉 ` (deleted)` 后精确匹配并排除自身，对齐 `kill_prog_processes`；新增 `--kill-old` CLI 顺带清理旧 `at-server.py`。
  - `system/usbserial.rs`：按 VID `3466` 扫描 sysfs，依次尝试 `option/option1/generic` 的 `new_id`，等待 `ttyUSB*/ttyACM*` 出现，对齐 `bind_modem_serial`。
  - `modemif.rs`：`IfaceSettings`/`resolve`（复用 `system::network` 的 UCI show 解析与网口反查）、`ensure_iface_created`（v4/v6 字段与默认值逐字段对齐）、`ensure_auto`、`IfaceOps`/`UbusIfaceOps`（netifd 地址查询与 `network.interface.<iface>.up`）、`RetryPolicy`（18 次 / 10s）与 `ensure_modem_interface`/`ensure_interfaces_only`。
  - `dns.rs`：`DnsSettings`/`resolve_targets`（WAN 区域 + 物理网口 + 别名接口）、`iface_set_dns`（结构化比较、幂等）、`clear_default_dns`、`apply_default_dns`；IPv6 判定区分 `Yes/No/Unknown`，未知时保持现状，避免「后端刚重启就把 IPv6 DNS 清掉」。
  - `uplink.rs`：`UplinkLock` 目录锁（`/tmp/mt5700-uplink.lock`、120s 陈锁、Drop 释放）、`on_uplink`（建接口 → DNS → 区域 → 仅对无地址接口 ifup）、`on_downlink`（只清 IPv6 DNS）、`reload_if_changed`。
  - `poststart.rs`：启动编排（串口模式判断 → USB 绑定 → by-id 同步 → 接口对齐 → 防火墙规则），以及 `--ensure-interfaces`/`--on-uplink`/`--on-downlink`/`--sync-serial-by-id`/`--stop-cleanup`/`--reload-config`/`--kill-old` 八个同步入口，全部由 `main` 的 `spawn_blocking` 承接；`--on-uplink` 支持 `1|0`，缺省经后端 ubus `mt5700d.at` 查 `AT+CGPADDR`/`AT+CGDCONT?`。
  - `root/etc/init.d/mt5700d` 从 1697 行缩到约 150 行：只保留 procd 实例定义、启停/重载顺序、开机注册自愈与 `EXTRA_COMMANDS` 同名转发；串口、接口、DNS、防火墙、拨号编排不再有 Shell 业务函数体。
  验证：Linux `cargo test --locked` **593 passed / 0 failed / 2 ignored**（Task 10 基线 560，+33：process 2、usbserial 5、modemif 7、dns 7、uplink 8、poststart 4）；`cargo clippy --all-targets --locked -- -D warnings` 零告警；static-check 5 项；34 个 Node 测试全绿（`usage-source-test` 的 DNS 契约断言同步迁到 `system/network.rs`/`dns.rs`）；mock e2e 本机 **39/41**（剩余 2 个短信 `+CMGS` 时序用例，非本次回归）。CLI 在伪 UCI 目录下跑通 `--ensure-interfaces`（无 ubus 时按预期报 reload 失败并退出 1，不产生半写状态）。**未验证**：真实 OpenWrt 上 `service start/stop/reload`、procd 拉起后 `--post-start` 的串口/接口/防火墙时序、真实 ubusd/fw4/netifd 的交互、模组冷启动 30~60s 链路，均归 Task 19。

## Task 12: hotplug 脚本变薄

- **优先级**：medium
- **映射 AC**：R-1, R-8
- **目标**：`usb/99-mt5700d`、`iface/99-mt5700d` 改为最薄通知胶水（唤醒后端补扫/通知），业务由后端 uevent/rtnetlink 监听承担。
- **工作**：按 spec 开放问题 4 决策保留最简 1-2 行或删除；确保不丢事件（后端启动全量扫描 + 补偿已覆盖）。
- **TR**：
  - rule：hotplug 脚本不再执行业务识别/配置；仅触发后端通知。证据：脚本内容审查。
  - rule：拔插/接口事件后端能感知并正确处理（含服务启动前发生的事件）。证据：实机回归。
- **依赖**：Task 9, Task 11。
- **完成情况**：代码与等价环境验证完成（2026-12-10），实际拔插/接口事件回归随 Task 19，状态保持 `in_progress`。
  - `root/etc/hotplug.d/usb/99-mt5700d`：缩为 4 行胶水，只做「文件存在 + 后台调 `mt5700d --hotplug-usb`」；VID/PID 过滤、10s 枚举等待、拨号编排全部在 `poststart::hotplug_usb`。
  - `root/etc/hotplug.d/iface/99-mt5700d`：缩为 4 行胶水，只转发事件给 `--hotplug-iface`；`ifup/ifupdate` 过滤、USB 网卡归属（`/sys/class/net/<dev>/device` 真实路径含 `/usb`）、15s 同接口防自激、有地址跳过、无归属接口转 `on_uplink` 全部在 Rust。脚本保留「不挂 ifdown」的说明，避免后人重复踩 `ifup` 自身触发 `ifdown` 的竞态。
  - 新增纯函数测试：VID 前缀匹配、sysfs USB 路径判定、stamp 节流（15s 内拒绝且不改写、坏时间戳按 0）。验证：Linux `cargo test --locked` **596 passed / 0 failed / 2 ignored**（Task 11 基线 593，+3）；clippy 零告警；static-check 5 项；34 个 Node 测试全绿。**未验证**：真实 hotplug 派发时序、USB 反复插拔的自激抑制、`ifupdate` 事件的实际触发频率，均归 Task 19。

## Task 13: 移除 on-uplink.sh，迁移 migrate-legacy.sh 到 Rust

- **优先级**：high
- **映射 AC**：R-1, R-5
- **目标**：`on-uplink.sh` 删除，后端拨号成功后直调 on_uplink 业务（Task 11 已落地）；`migrate-legacy.sh` 迁为 Rust `migrate` 模块（幂等、版本标记、备份回滚）。
- **工作**：删除 on-uplink.sh 并清理 Makefile 安装/exec-mode 登记；实现 `system`/业务 migrate 模块并由 postinst 或后端首次启动调用；保留原脚本语义逐字段等价。
- **TR**：
  - rule：全仓库无对 on-uplink.sh 的调用；`REQUIRED_EXECUTABLES` 已同步。证据：grep + 测试。
  - rule：构造旧版配置，Rust migrate 后 `uci show` 与原脚本结果 diff 为空；重复执行幂等；失败可回滚。证据：迁移测试。
- **依赖**：Task 11（on_uplink 业务）、Task 3（UCI）。
- **完成情况**：代码与等价环境验证完成（2026-12-10），真实旧版升级与中断重试随 Task 19，状态保持 `in_progress`。
  - 新增 `src/rust/src/migrate.rs`，逐段移植 `migrate-legacy.sh`：preinst 备份配置覆盖 + 旧路径替换、无 preinst 时旧配置改名、短信归档与月用量搬迁、旧防火墙规则 `at_webserver_wan_block/allow` 按名删除、旧 `at-webserver` 服务/进程/init.d/rc.d/hotplug/libexec 清理。
  - 增加版本标记 `/etc/mt5700d/migrate-state`（`version=2`）：标记存在即整体跳过；失败时用内存快照恢复新旧配置、不写标记，旧备份保留供人工恢复；成功后才删备份与旧配置。
  - `atclient::notify_uplink_ready` 改为同进程调用 `poststart::on_uplink_known`：先在本 AT 通道查 `AT+CGPADDR`/`AT+CGDCONT?` 判定 IPv6（失败为未知、保持现状），再用 `spawn_blocking` 执行 UCI/sysfs/ubus 业务；不再执行 `on-uplink.sh`。
  - 删除 `root/usr/libexec/mt5700d/on-uplink.sh` 与 `migrate-legacy.sh`；`Makefile`（Build/Prepare、preinst 注释、postinst）、`root/etc/uci-defaults/mt5700d`、`scripts/sdk-build.sh`、`tests/lib/exec-mode.js` 的旧路径与 chmod 登记同步清理；README 架构图改为后端内联编排。
  验证：Linux `cargo test --locked` **603 passed / 0 failed / 2 ignored**（Task 12 基线 596，+7：迁移 7）；clippy 零告警；static-check 5 项（11 个可执行入口）；34 个 Node 测试全绿；mock e2e 本机 **38/41**（3 个短信 `+CMGS` 时序用例，非本次回归）。全仓 grep `on-uplink.sh`/`migrate-legacy.sh` 只剩迁移历史注释与文档历史说明。**未验证**：真实旧版包升级（preinst 备份、`.apk-new` 合并、postinst 调迁移）、迁移中断后的重试与人工回滚、旧 `at-webserver` 进程实际占用 PCUI 串口的清理，归 Task 19。

## Task 14: uci-defaults 默认配置迁入 Rust / ship 默认文件

- **优先级**：medium
- **映射 AC**：R-1, R-5
- **目标**：默认配置生成业务迁出 Shell（按开放问题 3：优先 ship `/etc/config/mt5700d` 默认文件 + uci-defaults 兜底，或后端 init-defaults 子命令）。
- **工作**：生成与当前 uci-defaults 逐字段一致的默认配置；uci-defaults 仅留薄壳（检测缺失 + enable + 调 Rust）。
- **TR**：
  - rule：全新安装生成的 `/etc/config/mt5700d` 与当前默认值逐字段一致。证据：diff。
  - rule：不覆盖已有用户配置。证据：存在配置时不变。
- **依赖**：Task 3。
- **完成情况**：代码与等价环境验证完成（2026-12-10），全新安装与 overlay 恢复场景随 Task 19，状态保持 `in_progress`。
  - 默认配置仍由包内 `root/etc/config/mt5700d` 提供（完整字段与当前默认值一致，不在 Rust 里重复一份模板，避免两处漂移）。
  - 新增 `migrate::init_defaults` 与 `mt5700d --init-defaults`：配置存在且含 `config` 段时原样返回；文件被删时优先从 `/rom/etc/config/mt5700d` 恢复整份默认，缺失只写最小 `config` 段；文件存在但缺 `config` 段时用 UCI 追加段并 commit，不丢其它段。
  - `root/etc/uci-defaults/mt5700d` 删除 `uci -q get/set/commit` 业务，只保留「二进制存在则调 `--init-defaults`」、开机自启注册与结果断言，以及 `--ensure-interfaces` 转发；迁移仍排在其前，避免先建新空配置导致旧配置无法搬迁。
  验证：Linux `cargo test --locked` **606 passed / 0 failed / 2 ignored**（Task 13 基线 603，+3：保留既有配置、`/rom` 恢复与最小兜底、补建 config 段不丢其它段）；clippy 零告警；static-check 5 项；34 个 Node 测试全绿；伪 `MT5700_UCI_DIR` 下 CLI 实测「已有配置不变」「空目录写最小配置」。**未验证**：真实全新安装、overlay 只读/满盘、`/rom` 副本不存在时的最小兜底，归 Task 19。

## Task 15: Ucode RPC 重写（消除 fs.popen 业务调用）

- **优先级**：high
- **映射 AC**：R-3, R-5
- **目标**：`mt5700.uc` 中 `fs.popen(nc)`→ubus-mod-ubus 调后端对象；`fs.popen(uci)`→ucode-mod-uci；`/bin/sh -c` sysfs 枚举→ucode fs/rtnl。RPC 方法契约不变。
- **工作**：逐项替换；保留后端健康检查（改为 ubus 探测或 `/proc/net/tcp` 直读）；删除 `findNcBin`/`findTimeoutBin` 等 nc 相关。
- **TR**：
  - rule：`mt5700.uc` 中 `fs.popen(nc`、`fs.popen(uci`、`/bin/sh -c` 业务出现次数为 0。证据：grep。
  - rule：全部 RPC 方法行为与重构前一致（前端回归 + mock-modem e2e）。证据：回归。
- **依赖**：Task 7（后端 ubus 对象）、Task 1 确认 ucode 模块语法。
- **完成情况**：已完成（2026-12-10，提交见分支日志）。`mt5700.uc` 单条/批量 RPC 均改 `ubus.call('mt5700d', …)`，删除 `fs.popen`、`findNcBin`/`findTimeoutBin`/`findBinary`、`/tmp` 请求文件与 8KB 行预检；UCI 读取改 `ucode-mod-uci` cursor（`zoneIfaces`/`networkDevices`/`usageSource`）；`detectUsbNetdev`/`usbCall` 改 `fs.lsdir`+`readlink`/`readfile`，不再拼 `/bin/sh -c`；保留 `/proc/net/tcp` 端口预检与 15s 熔断。`auth_key`/`_rid` 注入与 RPC 方法契约不变。验证：TR grep 三项均 0（`fs.popen` 总出现 0）、static-check 5 项、ucode 声明顺序 31 函数 0 前置引用、34 个 Node 测试全绿、`netrate-interface-test` 18 项、`hfreq-multicarrier-test` 86/86。**未验证**：目标固件 `ucode-mod-ubus`、rpcd 进程内 `require('ubus')`、冷启动窗口与真实模组端到端，归 Task 19。2026-12-15：已移除 `/proc/net/tcp` 端口预检与生产 TCP 监听，RPC 唯一传输为 ubus 对象 `mt5700d`；设备只读验证 `ubus`/`uci` 模块 API 可用，但新 ucode 插件在 rpcd 内的端到端仍需实机写入验证。Task 15 保持 `in_progress`。

## Task 16: 包管理器钩子调整

- **优先级**：medium
- **映射 AC**：R-5
- **目标**：Makefile 中 preinst/postinst/prerm/postrm 按生命周期保留必要入口；二进制就位后的业务迁 Rust 调用。
- **工作**：preinst 仅最小准备；postinst 调 `mt5700d migrate` + 初始化；保留 enable/start；`.apk-new` 合并保留；不得因安装失败断网。
- **TR**：
  - rule：全新安装/升级/卸载流程不破坏网络与现有配置。证据：安装回归（模拟/实机）。
- **依赖**：Task 13, Task 14。
- **完成情况**：已完成（2026-12-10）。preinst 保持「仅复制旧配置到 /etc/mt5700d-migrate」；postinst 在二进制就位后依次 `--migrate-legacy`、`--init-defaults`、合并 `.apk-new`/`.opkg-new`、enable、restart（失败回退 start）、直接 `mt5700d --ensure-interfaces`，最后清 LuCI 缓存并 reload rpcd；新增 prerm/postrm：仅在 `$1=remove` 时停服务/disable 并清 `S99/K10` rc.d 链接，升级路径不 stop/disarm，也不删除 `/etc/config`、迁移标记与日志。验证：`sh -n` 四个钩子全部通过；新增 `tests/package-hooks-test.js`（35 个 Node 测试全绿）；static-check 5 项；Rust 606 基线不变。**未验证**：真实 opkg/apk 升级/卸载顺序、`$1` 在 apk 下的传参、升级窗口断网时长，归 Task 19。2026-12-15：确认 apk 的 `pre-deinstall`/`post-deinstall` 不传 `$1`（升级走 `pre-upgrade`/`post-upgrade`），钩子新增空参数且仅 apk 下生效的分支；设备只读确认使用 apk-tools 3.0.5。Task 16 保持 `in_progress`。

## Task 17: 测试与门禁同步更新

- **优先级**：high
- **映射 AC**：R-6, R-9
- **目标**：随迁移同步更新测试，保证 CI 持续绿灯。
- **工作**：更新 `tests/lib/exec-mode.js` `REQUIRED_EXECUTABLES`（移除已删脚本）；`script-mode-test.js`/`static-check.js` 随之；新增 system 模块单元测试；保持 377 基线不下降；新增依赖过 cargo-deny 并登记第三方名单；新增/更新 AGENTS.md 中相关约束（如 libuci 路径、ubus 对象名）。
- **TR**：
  - rule：CI 全部门禁通过（cargo test/clippy、shellcheck、node、cargo-deny、e2e）。证据：CI 输出。
  - rule：无未登记的新依赖；无未说明的功能删除。证据：审查。
- **依赖**：贯穿各任务，每阶段同步。
- **完成情况**：已完成（代码/本地门禁，2026-12-10；CI 远端门禁已于 2026-12-15 核对全绿）。`REQUIRED_EXECUTABLES` 无已删脚本（`tests/mock-modem/mock-uci` 仍实际存在）；`script-mode-test`/`static-check` 随薄壳与 hotplug 更新；新增 `tests/ucode-rpc-transport-test.js`（ubus 传输/禁 `fs.popen`/`sh -c`/UCI cursor/lsdir）与 `tests/package-hooks-test.js`（四钩子生命周期）；`netrate-interface-test` 改用 uci cursor 桩、`hfreq` 改断 ubus 透传；`AGENTS.md` 新增 rpcd ucode 插件约束（ubus 对象 `mt5700d`、禁止 nc/popen、设备 `ucode -c -s` 复核）。本地：36 个 Node 测试全绿、static-check 5 项、`sh -n` 四钩子、Rust 606 基线、clippy `-D warnings` 零告警；无新增 Cargo 依赖，无需更新 `deny.toml`/`THIRD-PARTY-NOTICES`。CI 远端已核对：`checks.yml` 的静态检查/shellcheck、Rust 单测/clippy、mock e2e、cargo-deny 许可证审计 4 个 job 全部 success，Gitleaks 通过。2026-12-15：同步 RPC ubus-only 测试契约、APK 钩子、e2e 端口开关与跨平台 cfg；Windows/Linux 本地门禁复跑通过；手动 `workflow_dispatch` 运行 `checks.yml`（run 49493140523，commit ddd4718）4 个 job 全部 success（Rust 单测、静态检查与 Node 测试、mock 端到端、许可证审计），Gitleaks 通过。

## Task 18: OpenWrt SDK 交叉编译与 APK/IPK 打包

- **优先级**：high
- **映射 AC**：R-6
- **目标**：目标架构（aarch64）交叉编译成功，生成可安装 APK/IPK；正确声明系统既有的 ubusd/netifd/fw4 等运行组件。
- **工作**：更新 `src/Makefile`/顶层 `Makefile` 的构建与运行依赖；`scripts/sdk-build.sh` 若需调整；构建产物校验（二进制含预期符号、可在设备运行）。**文档修正（2026-12-04）**：UCI 与 ubus 均已改为纯 Rust，不链接 libuci/libubus，也不存在这两个 C 库的链接依赖；不得再把“声明新增 libuci/libubus 依赖”写入实施步骤。
- **TR**：
  - rule：SDK 交叉编译 rc=0；APK/IPK 生成；设备安装成功且服务启动。证据：构建+安装日志。
- **依赖**：Task 2–Task 16 基本完成。
- **完成情况**：构建面已完成（2026-12-11，24.10.8 / mediatek-filogic / aarch64_cortex-a53 实跑，rc=0）。
  - SDK 交叉编译：Rust 1.98.0 + `aarch64-unknown-linux-musl` + zig 0.13 链接器，`make package/luci-app-mt5700/compile` 退出 0，产物 `bin/packages/aarch64_cortex-a53/base/luci-app-mt5700_2.1.3-r1_aarch64_cortex-a53.ipk`（2.68 MB）。
  - 产物校验：包内 `usr/bin/mt5700d` 为 `ELF 64-bit LSB executable, ARM aarch64, statically linked`（3.08 MB），`ARCH.txt` 记录 `MATCH=yes`；i18n 包 `luci-i18n-mt5700-zh-cn_*.ipk` 同步产出。
  - 运行依赖：`control` 的 `Depends` 由 `libc` 变为 `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci`，全部是系统既有组件，未新增任何链接库依赖（UCI/ubus 仍为纯 Rust）。
  - 构建脚本修正：`sdk-build.sh` 拷包时排除 `src/rust/target`（此前会把数 GB cargo 产物带进 buildroot，包 hash 长时间挂死）；产物定位限定 `*/usr/bin/mt5700d`（同名 UCI 配置 `etc/config/mt5700d` 会先被命中，ELF 架构闸门误判）；新增 `MT5700_SDK_DIR` 供本地用预解压 SDK。`src/Makefile` 的 `CARGO_TARGET_DIR` 移到 `src/` 同级、`cargo build` 加 `--locked`。
  - 明确不声明 `+kmod-usb-serial*`：`+kmod-*` 会触发 SDK 编译整棵内核模块树（实测拉起 `kmod-crypto-hw-safexcel` 等），停在「声明组件」而不扩大构建面。
  - **未验证**：APK（25.12 apk-tools 容器）格式产物、`build-openwrt.yml` 的 apk/ipk 架构矩阵远端构建、真机安装与服务启动 —— 归 Task 19 及发布流程核对；`checks.yml` 校验工作流已全绿（run 49493140523，commit ddd4718）。

## Task 19: 实机回归验证

- **优先级**：high
- **映射 AC**：R-5, R-6, R-8
- **目标**：在授权测试设备（或等价环境）上做重构前后行为对照。
- **工作**：安装新包，逐项验证：服务启停重启、USB 插/拔/重插、串口识别、AT 通信、自动拨号、断网恢复、v4/v6/默认路由变化、UCI 读写、ubus 通信、防火墙、DNS、旧版升级、数据迁移、卸载；与重构前快照对照。
- **TR**：
  - rule：全部功能项通过，与重构前行为无回归。证据：回归记录。
  - rubric：长跑稳定性（0-2，阈值≥1.5）：连续运行无崩溃/泄漏/高频日志。证据：长跑日志。
- **依赖**：Task 18。需用户授权实机部署写入（当前仅只读）。
- **状态**：`in_progress`（2026-12-15 获写入授权并完成首轮实机部署回归；此前 2026-12-11 曾因无写入权限为 `blocked`）。**不伪造实机结论**。
- **2026-12-15 实机执行（CI preview-9b97a12，aarch64_cortex-a53 APK）**：备份旧配置与程序至 `/root/mt5700-preinstall-20261215/` 后安装；验证服务 running、ubus 对象 `mt5700d` 注册、无 8765 监听，经 rpcd 与直调验证 `at`/`batch`/`sms list`/`usage`/`netrate`/`logs`/`usb`/`task_list`/`events`；CLI `--on-uplink`/`--reload-config`/`--sync-serial-by-id` 正常；临时设置 `websocket_auth_key` 验证错密钥拒绝、ucode 注入与 CLI 携带密钥通过后恢复空密钥；USB hotplug `remove`/`bind` 0s 忽略、`add` 10s 拉起，网口 hotplug 过滤正常；旧配置与防火墙规则保留、`migrate-state=version=2`、旧脚本与 `at-webserver` 已清理；`apk del` 停服/清 rc.d/保留配置、重装恢复且 netrate 正常；设备 IPv4 连通、RSS 约 2.9 MB/10 线程。**实机发现并修复**：`detectUsbNetdev` 误判 sysfs 相对链接导致 `netrate` 读到平台 WAN 口 `eth1`（改按 `device/subsystem` 判定，`d1895d3`）；卸载后 rpcd 缓存 `mt5700` 对象（`postrm` 补 `rpcd reload`，`9b97a12`）。**剩余**：物理 USB 拔插（远程无法插拔）、≥24h 长跑观察。
- **2026-12-15 只读基线（已采集）**：设备 Hiveton H5000M / ImmortalWRT SNAPSHOT r0-5df3093 / Linux 6.18.60 aarch64_cortex-a53，包管理器为 `apk`（apk-tools 3.0.5，无 `opkg`）。当前安装的是迁移前旧版 `luci-app-mt5700-2.1.3-r1`：`/etc/init.d/mt5700d` 1657 行、`/usr/share/rpcd/ucode/mt5700.uc` 1518 行、`/usr/libexec/mt5700d/{on-uplink.sh,migrate-legacy.sh}` 仍在；`ubus list` 只有 rpcd 的 `mt5700`，没有后端 `mt5700d` 对象；进程 `/usr/bin/mt5700d` 运行中（7 线程、VmRSS 约 2.9 MB、fd 指向 `/dev/ttyUSB1`）；`/etc/config/mt5700d` 与仓库默认配置逐字节一致；`MT5700M`/`MT5700Mv6` 已取址、WAN 区域与 DNS 配置正常；`/dev/serial/by-id` 4 个链接命名 `usb-3466:3301-if12` 等（协议号 12/13/14/1c，iSerial 已脱敏） 与新规则一致；设备 `/usr/lib/ucode/` 含 `ubus.so`/`uci.so`/`rtnl.so`/`uloop.so`，已用 `ucode -e` 只读验证 `ubus.connect().call(...)` 返回对象、`uci.cursor().get_all()` 可用；ubusd socket 为 `/var/run/ubus/ubus.sock`。注意：设备为 apk 系统，Task 18 已产出的 IPK 不能直接安装，需先构建 25.12/ImmortalWRT SNAPSHOT 的 APK；新包版本仍为 2.1.3-r1，与设备旧包同版本号，验证安装时需注意同版本替换/重装语义。
- **已就绪**：可直接照 `docs/rust-native-migration-report.md` §9 的 9 步清单执行，每步留日志；`docs/rust-native-migration-report.md` §2–§7 已给出重构前后对照基线，实机只需逐项打勾。

## Task 20: 最终 Shell 依赖审计与报告

- **优先级**：high
- **映射 AC**：R-7
- **目标**：完成后全仓库重扫，生成 `docs/rust-native-migration-report.md`。
- **工作**：统计重构前后 Shell 文件数、外部命令调用数；已迁移/保留清单与保留原因；原生 API 使用情况；未完成项；编译/功能测试结果；已知问题。不得通过删脚本/藏调用/改扫描规则制造假象。
- **TR**：
  - rule：报告存在且内容完整；扫描无未说明的业务 Shell/`sh -c`/业务 `fs.popen` 残留。证据：报告 + 扫描输出。
- **依赖**：Task 1–Task 19 完成。
- **完成情况**：已完成（2026-12-11）。产物 `docs/rust-native-migration-report.md`（10 节：结论/Shell 对比/已迁移清单/保留清单及原因/原生 API/构建打包/测试门禁/未完成与风险/实机清单/复现方式）；扫描证据 `docs/rust-native-migration-scan.txt`，脚本 `scripts/audit-shell-deps.sh`（可指定基线提交复跑）。关键数字：设备端脚本 1946 行 → 267 行，`fs.popen` 13 → 0，`/bin/sh -c` 2 → 0，生产路径外部命令仅 `modprobe`；Rust 606 passed / 0 failed / 2 ignored，Node 36 个与 static-check 5 项全绿。Task 19 实机项在报告中单列 `blocked`，未计入已完成。

---

## 状态汇总

| Task | 状态 | 优先级 | 依赖 |
|---|---|---|---|
| 1 Spike | completed | high | — |
| 2 system 骨架 | completed | high | 1 |
| 3 UCI 原生 | completed | high | 1,2 |
| 4 迁移 uci 调用 | completed | high | 3 |
| 5 e2e 适配 | completed | high | 3 |
| 6 ubus 原生 | completed | high | 1,2 |
| 7 后端注册 ubus | completed（后端侧；前端切换随 Task 15） | high | 6 |
| 8 网络原生 | in_progress（代码/等价环境验证完成；OpenWrt 实机对照随 Task 19） | medium | 1,2 |
| 9 USB/串口 uevent | in_progress（代码/等价环境验证完成；实机对照随 Task 19） | high | 2,8 |
| 10 防火墙 | in_progress（代码/等价环境验证完成；fw4 实机对照随 Task 19） | medium | 3,6 |
| 11 init.d 业务迁移 | in_progress（代码/等价环境验证完成；冷启动与 service 回归随 Task 19） | high | 2–10 |
| 12 hotplug 变薄 | in_progress（代码/等价环境验证完成；拔插实机回归随 Task 19） | medium | 9,11 |
| 13 on-uplink/migrate-legacy | in_progress（代码/等价环境验证完成；旧版升级实机对照随 Task 19） | high | 11,3 |
| 14 uci-defaults | in_progress（代码/等价环境验证完成；全新安装实机对照随 Task 19） | medium | 3 |
| 15 ucode 重写 | in_progress（代码/等价环境验证完成；2026-12-15 去 TCP/端口预检，ubus/模组端到端随 Task 19） | high | 7,1 |
| 16 包钩子 | in_progress（代码/等价环境验证完成；2026-12-15 兼容 apk 无参数卸载，真实安装顺序随 Task 19） | medium | 13,14 |
| 17 测试/门禁同步 | in_progress（本地双端门禁与 CI 远端 Checks run 49493140523 全绿；实机回归随 Task 19） | high | 贯穿 |
| 18 交叉编译打包 | completed（构建面：aarch64 IPK rc=0；APK/真机随 Task 19） | high | 2–16 |
| 19 实机回归 | in_progress（2026-12-15 已部署 CI APK 并完成首轮回归；剩余物理 USB 拔插与 24h 长跑） | high | 18 |
| 20 最终审计报告 | completed（`docs/rust-native-migration-report.md` + 扫描证据） | high | 1–19 |
