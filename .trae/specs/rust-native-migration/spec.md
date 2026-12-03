# 规格说明：luci-app-mt5700 全量 Shell 依赖审计与 Rust 原生化重构

> Spec Mode 工件。语言：中文。配套审计：`docs/rust-native-migration-audit.md`。
> 本文件只定义「做什么 / 验收标准」，不定义「怎么做」（实现分解见 `tasks.md`）。

## 1. 问题与背景

`luci-app-mt5700`（ImmortalWrt/OpenWrt 上管理联发科 MT5700 系列 5G 模组的 LuCI 插件）当前的业务逻辑分散在三类载体：

1. 一个 1489 行的 `/etc/init.d/mt5700d` Shell 脚本，承载 USB 识别、串口 by-id 维护、UCI network/firewall 配置、接口/拨号/DNS 管理等核心系统业务；
2. Rust 后端通过 `spawn_blocking` 包裹的 `Command::new("uci")` 与 `std::fs` 做配置读写与系统交互；
3. Ucode RPC 层通过 `fs.popen` 反复 fork `nc`（连后端 TCP）、`uci`（读配置）、拼 `/bin/sh -c`（枚举 sysfs）。

这导致：频繁创建子进程、Shell 语义解析易错、async 运行时被阻塞调用拖累、热插拔仅靠事件触发一次而丢失/重复无法处理、可测试性差。目标是把**所有可迁移的业务逻辑**迁入原生 Rust + Tokio，让 Rust 成为唯一业务实现核心，同时正确遵循 OpenWrt 的系统生命周期与原生组件（UCI/ubus/netifd/procd/fw4）管理机制。

## 2. 用户与目标

**用户**： ImmortalWrt/OpenWrt 设备的最终用户（通过 LuCI 交互）、设备维护者、仓库维护者与后续贡献者。

**目标**：
- 业务逻辑全部由 Rust 实现，系统交互优先使用 Linux 原生接口与 OpenWrt 原生 API。
- 消除业务 Shell：不再通过 Shell 或 `sh -c` 执行业务逻辑，尽可能消除 `Command::new()` 对系统命令的依赖。
- 保留 OpenWrt 必要的系统集成入口（procd 生命周期、包管理器钩子、hotplug 最薄通知胶水）。
- 完整兼容现有功能、配置、RPC、用户数据和升级流程；禁止为 Rust 化削弱功能。

## 3. 非目标（不做）

- 不改变 LuCI 前端页面结构、交互行为与视觉风格（除非因后端接口契约被迫调整，且须兼容性验证）。
- 不改变 RPC 方法名、参数结构、返回值结构；不改变 UCI 配置结构、配置项名称与默认值。
- 不直接写 nftables 规则绕过 fw4；不绕过 netifd 直接修改其管理的网络状态。
- 不删除或弱化现有功能（短信收发、自动拨号、USB 网卡管理、IPv4/IPv6、防火墙、DNS、设备监控、计划任务、流量统计、QQ 推送、日志、旧版本迁移等）。
- 不重写 AT 串口独占调度机制（`at_queue`），只保证其在系统层重构后仍独占正确。
- 构建脚本、CI 脚本、测试夹具中的 Shell 不在消除范围（允许保留）。

## 4. 功能需求

### FR-1 统一 Rust 系统抽象层
建立 `src/system/`（或等价）统一模块，收敛底层系统操作，禁止各业务模块重复实现。至少覆盖：UCI、ubus、网络（rtnetlink）、uevent、sysfs、procfs、文件系统（含原子替换/备份回滚）、防火墙（UCI+fw4 协作）、进程、日志。

### FR-2 UCI 原生实现
所有外部 `uci` 命令调用迁移到纯 Rust 实现（`system/uci.rs`，语法/导出/增量语义对齐 libuci，不链接 C 库）。支持读/写/创建/删除 section、option、list，写入先落 `/tmp/.uci` 增量、`commit` 合并，支持 commit 与失败处理，配置结构与语义完全兼容。Rust 业务代码中不再出现 `Command::new("uci")`。

### FR-3 ubus 原生实现
审计现有 ubus 调用并迁移到 libubus（或等价原生 IPC）。后端注册 ubus 对象以承载 RPC（替换 TCP+nc 通道）；支持调用 netifd/procd/fw4；异步/超时/断连重连；不阻塞 Tokio 工作线程。

### FR-4 网络接口管理
迁移所有 `ip`/`ifconfig`/`ubus status` 解析类逻辑。使用 rtnetlink + `/sys/class/net` + `/proc/net` 支持接口枚举、状态查询、IPv4/IPv6 地址、路由与默认路由识别、上下线检测、状态变化监听。**配置修改一律经 ubus 让 netifd 执行**，不绕过 netifd。

### FR-5 USB 与串口设备管理
迁移 USB 识别与串口发现。具备：启动全量扫描 + 运行期 `NETLINK_KOBJECT_UEVENT` 监听 + 事件丢失补偿（定时重扫）+ 设备去重 + 异常恢复。维护 `/dev/serial/by-id/` 稳定路径，命名规则与现有 init.d 完全一致。支持热插拔、异常断开、重连、设备启动未就绪。

### FR-6 文件系统操作
能由 Rust 标准库实现的文件操作全部迁入统一模块：读写、目录创建、删除、符号链接、权限、存在性、临时文件、原子替换、配置备份/恢复。重要配置与用户数据须保证原子性与失败恢复。

### FR-7 防火墙
审计现有防火墙操作，使用 UCI + fw4 原生管理流程。严禁直接覆盖 nftables 规则或破坏 fw4 管理的规则集。若需直接 nftables Netlink，必须明确规则归属、生命周期与 fw4 协作方式并经验证。

### FR-8 日志
统一 Rust 后端日志接口，兼容 OpenWrt syslog/procd 日志体系；保留现有日志级别与关键诊断信息；支持错误上下文与模块级日志；不阻塞异步任务。

### FR-9 现有 Shell 文件迁移
逐个迁移：`/etc/init.d/mt5700d`（仅留 procd 薄壳）、`/etc/hotplug.d/usb/99-mt5700d`（改 Rust uevent 监听 + 最薄胶水）、`/etc/hotplug.d/iface/99-mt5700d`（改 Rust rtnetlink/ubus 订阅 + 最薄胶水）、`on-uplink.sh`（移除，后端直调）、`migrate-legacy.sh`（迁 Rust，幂等+回滚+版本标记）、`uci-defaults`（业务迁 Rust，入口留薄壳）。

### FR-10 包管理器钩子
按生命周期保留必要入口：preinst 仅做二进制未就位时的最小准备；postinst 在二进制可用后调用 Rust 初始化/迁移；prerm/postrm 兼容现有数据；不得因安装失败导致设备网络不可用。

### FR-11 Rust 与 Ucode 外部命令清理
逐项审计 `config.rs`/`usage.rs`/`schedconfig.rs`/`qqpush.rs`/`localtime.rs`/`qqbind.rs`/`atclient.rs` 等的 `Command` 调用，能原生实现的全部迁移。Ucode 中 `fs.popen(nc)`→ubus、`fs.popen(uci)`→ucode-mod-uci、`/bin/sh -c` sysfs 枚举→ucode fs/rtnl。保留 Ucode 作为 rpcd 的 RPC/Session/ACL 入口，不破坏现有 RPC 接口。

### FR-12 Rust + Tokio 架构整合
建立统一系统事件管理架构：统一 Tokio 任务/状态/错误/IPC/事件分发；避免重复扫描与重复执行；避免阻塞 Runtime；系统调用超时控制；外部事件去重；服务重启后状态恢复。AT 串口独占调度完整保留。

### FR-13 测试与验收
建立可重复测试：Rust 完整编译、OpenWrt SDK 交叉编译、目标架构兼容、依赖库兼容、APK/IPK 打包；系统功能测试（服务启停重启、USB 插拔、串口识别、AT 通信、自动拨号、断网恢复、v4/v6/默认路由变化、UCI 读写、ubus 通信、防火墙、DNS、旧版升级、数据迁移、卸载）；重构前后 RPC/UCI/AT/拨号/网络行为回归对照。

## 5. 非功能需求

- **兼容性**：现有 LuCI 页面/RPC/UCI/设备识别/AT 调度/短信/拨号/网络/防火墙/DNS/监控/计划/流量/通知/日志/迁移行为保持不变（FR-3 等要求已固化）。
- **性能与稳定**：不引入不必要常驻进程；避免频繁创建子进程；减少重复 sysfs/procfs 扫描；避免任务泄漏、监听器重复注册、无限重试、高频日志；对设备断连/ubus 断连/网络异常提供恢复；长期运行稳定。
- **资源约束**：考虑 OpenWrt 设备内存/存储限制。
- **可回滚**：所有修改保持可编译、可测试、可回滚。
- **CI 门禁持续满足**：`cargo test --locked`（基线不下降）、`cargo clippy -D warnings`（零警告）、`sh -n`+`shellcheck -S error`、Node 静态检查与测试、mock-modem e2e、`cargo-deny` 许可证审计。
- **行尾**：所有改动文件 LF。
- **脱敏**：不引入任何真实凭据/隐私到仓库；推送前过 gitleaks。

## 6. 约束与依赖

- 目标固件：ImmortalWrt SNAPSHOT（Linux 6.18，aarch64），BusyBox 1.38.0，已装 ucode 模块含 ubus/uci/rtnl/uloop，**无 socket 模块**。
- OpenWrt 原生组件协作必须经 ubus/netlink，不得绕过 netifd/fw4/procd。
- UCI 访问改为**纯 Rust 实现**（`system/uci.rs`，不链接 `libuci`，不需要 SDK 头文件/链接库）；ubus 使用纯 Rust crate。二者均无 C 库链接需求。
- 新增 Rust crate 必须通过 cargo-deny 许可证审查（GPL-3.0-only 兼容）并登记第三方名单。
- 设备访问仅只读（用户授权 192.168.88.1 root 只读信息获取）；实机部署/写入不在本阶段。
- 令牌仅当前任务内使用，不落盘、不提交、不回显。

## 7. 假设

- UCI 与 ubus 均不需要 C 库链接（UCI 纯 Rust 重写，ubus 用纯 Rust crate）；交叉编译只依赖 Rust 工具链。
- ucode-mod-ubus 可用于从 ucode 调用后端注册的 ubus 对象（已确认模块存在；具体调用语法待验证）。
- 现有 377 项 Rust 测试基线可在重构后保持不下降。

## 8. 开放问题（待澄清，影响实现方向）

1. ubus IPC 命名：**已决策（Task 7）**——后端注册新对象 `mt5700d`，现有 rpcd ucode 的 `mt5700` 对象在 Task 15 改调它；对外 LuCI RPC 方法契约不变。
2. 后端是否接受 `MT5700_UCI_DIR` 环境变量覆盖配置根，用于 e2e/单测？**已实现（Task 3/5）**。
3. 默认配置承载：ship `/etc/config/mt5700d` 默认文件 + uci-defaults 兜底，还是后端 `init-defaults` 子命令？（倾向 ship 默认文件，Task 14 决策）
4. hotplug 脚本完全删除还是保留最薄补扫触发器？（倾向保留 1-2 行最简胶水，Task 12 决策）
5. 后端 8765 TCP RPC 服务是否完全移除？**已决策（Task 7）**——Task 7/15 期间暂时保留，避免 ucode 切换前前端断链；Task 15 完成全量 RPC 切换与回归后删除监听及相关配置项，最终清理随 Task 17。
6. libubus 封装：**已决策（Task 6）**——使用纯 Rust `ubus` crate；同步连接置于专用线程，异步业务通过 Tokio 任务与 mpsc/oneshot 交互，不阻塞 reactor。

## 9. 验收标准

> 类型：`rule`（客观可验证二元）或 `rubric`（评价性维度）。

### R-1 业务 Shell 迁移
- **rule**：`root/etc/init.d/mt5700d` 中不再包含 USB 识别、串口发现、UCI network/firewall 配置、接口管理、DNS、拨号协同的业务实现；仅保留 procd `start_service`/`stop_service`/`service_triggers` 生命周期薄壳。证据：grep init.d 不再出现业务函数体实现（`sync_serial_by_id`/`ensure_*`/`fw_*`/`on_uplink` 等迁入 Rust）。
- **rule**：`on-uplink.sh` 被移除，且无代码路径再 `Command`/`exec` 调用它。证据：全仓库 grep `on-uplink` 仅余文档/历史注释。
- **rule**：`migrate-legacy.sh` 的迁移逻辑迁入 Rust 并保持幂等、版本标记防重复、失败回滚；原脚本可移除或仅留兼容转发。证据：构造旧配置迁移前后 `uci show` 与原脚本结果 diff 为空。
- **rule**：`uci-defaults` 默认配置生成业务迁入 Rust（或 ship 默认配置文件）；入口仅留薄壳。证据：缺失配置时生成的默认值与当前逐字段一致。

### R-2 Rust 外部命令清理
- **rule**：Rust 源码（`src/rust/src/**.rs`）中不再出现 `Command::new("uci")`、`Command::new("ubus")`、`Command::new("ip")` 等系统业务命令；`sh -c`/`/bin/sh`/`/bin/ash` 在业务路径为零。证据：grep 计数为 0（允许构建/测试夹具）。
- **rule**：所有 `std::fs`/阻塞 syscall 不在 async 路径裸调用（要么迁原生异步，要么 `spawn_blocking`，符合 AGENTS.md）。证据：clippy 零警告 + 代码审查。

### R-3 Ucode 外部命令清理
- **rule**：`mt5700.uc` 中 `fs.popen(nc ...)` 调用为 0；`fs.popen(uci ...)` 为 0；`/bin/sh -c` 业务枚举为 0。证据：grep 计数为 0。
- **rule**：ucode→后端 IPC 改为 ubus（ucode-mod-ubus），且 `mt5700` RPC 全部方法名、参数、返回结构与重构前一致。证据：前端 e2e/回归用例通过 + 方法签名 diff 为空。

### R-4 原生接口落地
- **rule**：UCI 读写经纯 Rust 实现（语义已与 libuci 双向差分验证，不链接 C 库）；网络查询经 rtnetlink/sysfs；USB/串口热插拔经 NETLINK_KOBJECT_UEVENT；配置修改经 ubus 让 netifd/fw4 执行。证据：代码审查 + 对应模块单元测试。
- **rule**：不直接写 nftables 规则；防火墙变更走 UCI + fw4 reload。证据：grep 无 nft 直接操作（除经 fw4 触发）。

### R-5 兼容性
- **rule**：`uci show mt5700d` 配置结构、项名、默认值与重构前一致。证据：diff 为空。
- **rule**：`network.MT5700M`/`MT5700Mv6`、防火墙 wan 区成员、DNS 配置行为一致。证据：回归对照。
- **rule**：AT 串口独占调度（`at_queue`）未被破坏，无多模块并发操作同一串口。证据：现有相关测试通过 + 审查。
- **rule**：服务启停重启、USB 插拔、拨号、断网恢复行为一致。证据：实机/模拟回归。

### R-6 测试与构建
- **rule**：`cargo test --locked` 通过且用例数不低于基线（377）；`cargo clippy --all-targets -- -D warnings` 零警告。证据：CI/本地输出。
- **rule**：OpenWrt SDK 交叉编译成功，APK/IPK 打包成功，产物可安装。证据：构建日志。
- **rule**：mock-modem e2e 在 libuci 迁移后仍通过（已改造配置注入方式）。证据：e2e 日志。
- **rule**：`cargo-deny check license+sources` 通过，新增依赖已登记第三方名单与许可证审计。证据：CI 输出。

### R-7 最终审计与文档
- **rule**：完成后生成 `docs/rust-native-migration-report.md`，含重构前后 Shell 文件数、外部命令调用数、已迁移/保留清单、保留原因、原生 API 使用情况、未完成项、编译/功能测试结果、已知问题。证据：文件存在且内容完整。
- **rule**：最终全仓库扫描无未说明的业务 Shell / `sh -c` / 业务 `fs.popen` 残留。证据：扫描报告。

### R-8 稳定性
- **rubric**（维度：长期运行稳定性，0-2，阈值 ≥1.5）：设备断连/ubus 断连/网络异常有恢复机制；无任务泄漏、无监听器重复注册、无无限重试、无高频日志。证据：代码审查 + 长跑日志。
- **rubric**（维度：子进程消除程度，0-2，阈值 ≥1.5）：业务路径子进程调用显著下降并接近零，仅保留经 ubus/netlink 的原生协作。证据：最终审计计数。

### R-9 纪律
- **rule**：未为通过编译删除功能；未使用 TODO/占位/空实现冒充完成；未随意修改 RPC/UCI/接口名。证据：代码审查。
- **rule**：改动文件行尾均为 LF；推送前过 gitleaks 无有效命中。证据：行尾统计 + gitleaks 输出。

## 10. 验收覆盖映射

（每个 FR 至少被一条 AC 覆盖；在 `tasks.md` 中逐项映射到实现任务与测试要求。）

| FR | 覆盖 AC |
|---|---|
| FR-1 | R-4, R-8 |
| FR-2 | R-2, R-4, R-6 |
| FR-3 | R-3, R-4 |
| FR-4 | R-4, R-5 |
| FR-5 | R-1, R-4, R-5, R-8 |
| FR-6 | R-2, R-4 |
| FR-7 | R-4, R-5 |
| FR-8 | R-8 |
| FR-9 | R-1, R-5 |
| FR-10 | R-5 |
| FR-11 | R-2, R-3 |
| FR-12 | R-8, R-5 |
| FR-13 | R-6, R-7 |
