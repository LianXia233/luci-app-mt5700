# luci-app-mt5700 全量 Shell 依赖审计报告

> 阶段：第一阶段（完整源码审计）。本报告是后续 Rust 原生化重构的依据，不含代码修改。
> 仓库：https://github.com/LianXia233/luci-app-mt5700
> 审计基准 commit：`69398b33a635d4db655f0b8b5159f9375c20fd8d`（main，2026-11-28）
> 审计日期：2026-12-03
> 方法：完整通读仓库源码 + 沿实际调用链追踪 + 实机只读巡检（SSH 登录授权测试设备，使用 root 执行只读命令，未做任何写入；具体地址不写入仓库）。
> 逐调用点行号明细（Rust 与 Ucode）见附录文件 `_audit_rust_ucode.md`（深度审计产出）。

---

## 0. 术语与判定口径

- **业务逻辑**：与模组识别、串口调度、拨号、网络接口/防火墙/DNS 管理、配置读写、迁移、通知、流量统计、RPC 直接相关的逻辑。构建脚本、CI、测试夹具不属于业务逻辑。
- **可完全迁移到 Rust 原生**：存在稳定的 Linux/OpenWrt 原生接口（libuci、libubus、netlink、sysfs/procfs、libc）可等价实现，且不破坏现有 RPC/UCI/行为语义。
- **允许保留的 Shell**：init.d/hotplug 的最薄生命周期入口胶水、包管理器钩子（二进制尚未就位时的最小准备）、构建脚本、CI、测试夹具。

---

## 1. 执行摘要

### 1.1 现状一句话

当前项目业务逻辑分布在三处：(1) 一个 **1489 行的 `/etc/init.d/mt5700d`** 承载了 USB 识别、串口 by-id 维护、UCI network/firewall 配置、拨号/接口管理、DNS 等核心业务；(2) **Rust 后端**通过 `spawn_blocking` 包裹的 `Command::new("uci")` 与 `tokio::fs` 做配置读写；(3) **Ucode RPC** 通过 `fs.popen` fork `nc` 连后端 TCP、fork `uci` 读配置、拼 `/bin/sh -c` 枚举 sysfs。

### 1.2 核心发现（决定迁移架构）

1. **ucode 无 socket 模块**（实机确认 `import("socket")` 报 "No module named 'socket'"，`/usr/lib/ucode/*.so` 无 socket.so）。当前每次 RPC 都 `fs.popen('nc 127.0.0.1 8765 < tmpfile')`。但 ucode **有 `ubus` 模块**（`ucode-mod-ubus`）。→ ucode→Rust 的原生 IPC 应改为 **Rust 注册 ubus 对象，ucode 经 ucode-mod-ubus 调用**，同时消除 `nc` 与 `sh -c`。RPC 方法名/参数/返回结构保持不变。
2. **后端当前不是 ubus 对象**：ubus 上只有 rpcd 注册的 `mt5700`（ucode 插件对象），Rust 后端是 TCP 服务（127.0.0.1:8765）。`network.interface.MT5700M`/`MT5700Mv6` 是 netifd 管理的。
3. **init.d 是最大 Shell 业务载体**，必须整体迁入 Rust；只保留 procd `start_service`/`stop_service` 的极薄胶水（`procd_open_instance` 等必须由 procd 机制发起，业务逻辑移入后端）。
4. **Rust 侧 `uci` 全部走 `Command::new("uci")`**（config.rs / usage.rs / schedconfig.rs / localtime.rs / atclient.rs 等），且靠 `spawn_blocking` 避免阻塞 Tokio——这是 AGENTS.md 明确点名的现状。→ 换 libuci FFI 后可真正异步/原生。
5. **mock-modem e2e 依赖假 `uci` 二进制**（`run-e2e.sh` 把 `mock-uci` 软链成 `uci` 注入 PATH）。Rust 改用 libuci 后该 mock 失效，e2e 必须改为「写真实 UCI 文件 + 后端支持配置目录覆盖（如 `UCI_CONFIG_DIR` 环境变量）」。
6. **测试门禁耦合**：`tests/lib/exec-mode.js` 的 `REQUIRED_EXECUTABLES` 登记了 init.d/hotplug/uci-defaults/on-uplink.sh/migrate-legacy.sh 的可执行位；删除/迁移任一脚本必须同步更新该清单与 `script-mode-test.js`/`static-check.js`，否则 CI 红灯。
7. **新增依赖受 cargo-deny 约束**（AGENTS.md §6）：引入的每个 crate 必须许可证兼容（GPL-3.0-only）并登记第三方名单，CI 会 `cargo-deny check license+sources`。

### 1.3 迁移可行性结论

- 全部**业务 Shell** 可迁移到 Rust：init.d 业务、hotplug 业务、on-uplink.sh、migrate-legacy.sh、uci-defaults 业务。
- Rust 侧全部 `Command::new("uci")` 可换 libuci；网络/路由可换 rtnetlink；USB/串口可换 netlink+sysfs；文件 IO 用 std/tokio::fs。
- Ucode 侧 `fs.popen(nc)`→ubus、`fs.popen(uci)`→ucode-mod-uci、`/bin/sh -c` sysfs 枚举→ucode fs API/rtnl。
- 保留：init.d/hotplug 最薄入口、preinst（二进制未就位时的最小准备）、构建/CI/测试 Shell。
- 不存在「无法迁移只能保留外部命令」的业务功能；唯一需要保留的外部进程调用是**经 ubus 与 netifd/procd/fw4 协作**（这是 OpenWrt 原生组件协作的正确方式，不是 Shell）。

### 1.4 重构前基线计数（用于最终报告对照）

| 指标 | 重构前数值 | 统计口径 |
|---|---|---|
| 业务 Shell 文件（`root/` 下） | 6 | init.d/mt5700d、hotplug.d/{usb,iface}/99-mt5700d、uci-defaults/mt5700d、usr/libexec/mt5700d/{on-uplink,migrate-legacy}.sh |
| 构建/测试 Shell（允许保留） | 4 | scripts/sdk-build.sh、tests/iface/interface-selection.sh、tests/mock-modem/{run-e2e,run-sim}.sh（不含 mock-uci 夹具） |
| Rust `Command::new` 调用点 | 10 | usage.rs×3、schedconfig.rs×2、config.rs×1、localtime.rs×1、qqpush.rs×1、qqbind.rs×1（均为 uci）、atclient.rs×1（on-uplink.sh） |
| Rust `spawn_blocking`（阻塞包裹） | 23 | 主要包裹 uci 调用与文件 IO |
| Ucode `fs.popen` 调用点 | 13 | nc RPC、uci 读取、/bin/sh -c sysfs 枚举 |
| Ucode `/bin/sh` / `sh -c` 出现 | 6 | detectUsbNetdev、usbCall 等 |
| Ucode `nc` 引用 | 32 | rpcSendLines/rpcGate 等 IPC 通道 |

> 计数为 grep 全仓库统计；最终报告将以同一口径给出重构后数值与消减比例。

---

## 2. 实机运行时环境（只读巡检证据）

设备：用户提供只读访问的 ImmortalWrt 测试设备（具体管理地址不写入仓库）。

| 项 | 值 |
|---|---|
| 发行版 | ImmortalWrt SNAPSHOT r0-20f5b27 |
| 内核 / 架构 | Linux 6.18.60 / aarch64 Cortex-A53（mediatek/filogic） |
| BusyBox | v1.38.0（`/proc/sys/kernel/hotplug` = `/sbin/hotplug`） |
| 已装版本 | `luci-app-mt5700`，后端 `/usr/bin/mt5700d` → `mt5700d 2.1.3 (rustc stable)`，2.88 MB |
| 服务状态 | procd 托管，instance1 running，pid 7850，env `TZ=CST-8`，已配置 respawn |
| ubus 对象 | `mt5700`（rpcd ucode 插件注册）、`network.interface.MT5700M`、`network.interface.MT5700Mv6`；**无** `mt5700d` 后端对象 |
| ucode 模块 | `ucode` 本体 + `libucode20261009` + 模块：digest/fs/html/log/lua/lucihttp/math/**nl80211/rtnl/ubus/uci/uloop**；**无 socket 模块** |
| ucode socket 探测 | `ucode -e 'import("socket")'` → `Runtime error: No module named 'socket' could be found`（确认无原生 socket） |
| 串口 | `/dev/ttyUSB0..3`，`/dev/serial/by-id/` 下 4 个稳定链接（`usb-3466:3301-if12-... → ttyUSB1` 等），init.d 的 `sync_serial_by_id` 正常工作 |
| 网口 | `eth2` 是 USB 模组网口（`/sys/devices/platform/soc/11200000.usb/usb2/2-1/2-1:2.0`）；`MT5700M`(dhcp,eth2) / `MT5700Mv6`(dhcpv6,@MT5700M) 均 auto=1 且加入 wan 区 |
| nc | `/usr/bin/nc -> ../../bin/busybox`（busybox nc applet），当前 IPC 依赖它 |
| UCI 配置 | `uci show mt5700d` 完整存在（config section 含 connection/serial/iface/dns/notify/schedule/fastpath/qq 等全部项）；`/etc/config/mt5700d` 为标准 UCI 文本 |

> 巡检全程只读（`uname`/`uci show`/`ubus list`/`ls`/`cat`/`ps`/`logread`），未对设备做任何写入或服务操作。

---

## 3. 当前系统调用链与架构

```
[LuCI 前端 htdocs/]
      |  XHR/JSON-RPC (rpcd session + ACL)
      v
[rpcd] --加载--> [Ucode 插件 root/usr/share/rpcd/ucode/mt5700.uc]
      |              |
      |              |-- fs.popen("uci -q show ...")  ← 外部 uci 命令
      |              |-- fs.popen("/bin/sh -c '...'") ← Shell 枚举 sysfs
      |              |-- fs.popen("nc 127.0.0.1 8765 < tmp")  ← 每次 RPC fork nc
      v              v
[UCI /etc/config]   [Rust 后端 /usr/bin/mt5700d : TCP 127.0.0.1:8765 (rpcserver.rs)]
                          |
                          |-- spawn_blocking(Command::new("uci"))  ← 配置读写
                          |-- spawn_blocking(std::fs/tokio::fs)     ← /tmp、/sys、/proc
                          |-- tokio::net::TcpStream 连模组 (NETWORK 模式) / 串口 (SERIAL 模式)
                          |-- atclient → 拨号就绪后 Command 调 /usr/libexec/mt5700d/on-uplink.sh
                          v
                   [init.d /etc/init.d/mt5700d]  ← 1489 行业务 Shell
                          |  -- procd start_service → 启动后端
                          |  -- mt5700d_post_start → 串口探测/接口创建/防火墙/DNS
                          |  -- on_uplink/on_downlink/ensure_interfaces/reload_service
                          |  -- 直接 fork: uci / ubus / readlink / cat /sys / mkdir / ln -sf / logger / kill / sleep
                          v
                   [netifd / fw4 / procd]
```

旁路入口：
- `/etc/hotplug.d/usb/99-mt5700d`：add/remove 时 `exec init.d reload_service`（thin，已较薄）。
- `/etc/hotplug.d/iface/99-mt5700d`：ifup/ifdown 时按接口路由到 `init.d on_uplink/downlink/reload_service`。
- `/etc/uci-defaults/mt5700d`：首次安装写默认 UCI + enable 服务 + 调 init.d。
- 包钩子（Makefile）：preinst 备份+迁旧配置+停服务；postinst 迁旧+`.apk-new` 合并+enable+start；prerm/postrm 停服务+清理。
- `/usr/libexec/mt5700d/on-uplink.sh`：仅 `exec init.d on_uplink`，薄转发。
- `/usr/libexec/mt5700d/migrate-legacy.sh`：旧版本配置迁移（<1.x → 2.x），`logger/cp/sed/rm/mv/uci/ubus/sleep/killall`。

---

## 4. Shell 文件逐项审计

### 4.1 `/etc/init.d/mt5700d`（1489 行，业务 Shell 重灾区）

| 字段 | 内容 |
|---|---|
| 路径 | `root/etc/init.d/mt5700d` |
| 当前执行目的 | procd 服务生命周期入口 + **全部系统集成业务逻辑**：进程清理、USB 网口/串口发现、by-id 稳定符号链接维护、UCI network/firewall 配置、接口创建、拨号后协同、DNS、状态检查 |
| 调用的外部命令（按函数） | 见下；总计 `uci` 数十次、`ubus` 数次、`readlink`/`cat`/`mkdir`/`ln -sf`/`rm`/`logger`/`sed`/`tr`/`basename`/`dirname`/`kill`/`killall`/`sleep`/`grep`/`head`/`chmod`/`cat /etc/TZ` 等 |
| 是否业务逻辑 | **是，绝大部分** |
| 是否可完全迁移 Rust | **是**（除 procd 生命周期 `procd_open_instance` 等必须由 init.d 触发的最薄胶水） |
| 推荐接口 | libuci（UCI 读写）、libubus（netifd 状态/ubus call mt5700 at/`service` 事件）、rtnetlink/netlink（接口/地址/路由）、NETLINK_KOBJECT_UEVENT+sysfs（USB/串口）、`nix`/`libc`（readlink/read_dir/symlink/unlink/kill）、`tokio::fs` |
| 迁移风险 | 高：业务面广；by-id 命名规则、UCI 字段默认值、防火墙 zone 成员重排语义必须字节级一致；与 netifd 的时序竞态 |
| 兼容性要求 | `/dev/serial/by-id/` 链接命名规则、`network.MT5700M`/`MT5700Mv6` 结构与默认值、防火墙 wan 区成员、`/etc/config/mt5700d` 结构、`service mt5700d` CLI 行为、`reload_service` 幂等性 |
| 验收方式 | 重构前后对照：插/拔模组后 by-id 链接集合一致；`uci show network`/`firewall` diff 为空（除预期）；拨号后 v4/v6 地址与路由一致；`service mt5700d {start,stop,reload}` 行为一致 |

关键函数与命令依赖（逐函数摘要）：

- `kill_prog_processes()`（L38-52）：遍历 `/proc/[0-9]*`，`readlink $d/exe` 匹配 `/usr/bin/mt5700d` 后 `kill`。→ Rust：`read_dir("/proc")` + `read_link`/`fs::read` exe + `nix::sys::signal::kill`。
- `detect_usb_netdev()`（L120-135）：`ls /sys/class/net`，`basename`，`readlink -f $d/device` 匹配 `*usb*`。→ Rust：`read_dir("/sys/class/net")` + `fs::read_link` 递归。
- `iface_device_name()`（L138-160）：`uci -q get network.$iface.device/ifname`，处理 `@ref`。→ libuci。
- `iface_has_address()`（L163-175）：`ubus call network.interface.$iface status`，`tr`/`grep` 判断 ipv4/ipv6-address。→ libubus 调 netifd，直接解析 JSON。
- `sync_serial_by_id()`（L278-392）：`mkdir -p $BY_ID_DIR`；遍历 `/sys/class/tty/ttyUSB*`；`readlink -f` 取 device 路径；向上 `cat` `interface`/`bInterfaceProtocol`/`idVendor`/`idProduct`/`serial`；`sed` 解析接口号；`printf` 拼名；`ln -sf` 建链接；`readlink -f` 校验字符设备后 `rm`；`logger`。→ Rust：`read_dir` + `fs::read_to_string` + `std::os::unix::fs::symlink` + 校验 `stat` 是 chrdev。**注意**：`/dev/serial/by-id` 通常由 udev/eudev 生成；本 init.d 是固件无 udev 时的自维护实现，迁移必须保留等价行为。
- `resolve_ifaces()`/`dns_direct_ifaces()`/`modem_direct_ifaces()`/`alias_ifaces_of()`（L421-501）：`uci -q show network | sed` 枚举接口，`uci -q get` 取 device，`head -n1`。→ libuci 枚举。
- `ensure_enabled()`（L438-432 附近）：`uci -q set network.$iface.auto=1`。→ libuci。
- `start_service()`（L535-600）：`uci -q commit mt5700d`；`cat /etc/TZ`/`uci get system...timezone` 取 TZ；`killall -q at-server.py`；`procd_open_instance`/`procd_set_param command/env/respawn`/`procd_close_instance`。→ **保留 procd 胶水**（必须由 init.d 调 procd API），TZ 读取移 Rust（`fs::read_to_string("/etc/TZ")` 或 libuci 读 system）；`killall at-server.py` 是清理旧版残留，Rust 进程扫描可替代。
- `mt5700d_post_start()`（L603-633）：`sleep 1`，`ubus wait_for network.interface.$iface`，后台子 shell 跑串口探测 + 接口/防火墙初始化。→ Rust 后端启动后异步执行，用 tokio timer 替代 sleep，ubus 等待用 libubus。
- `bind_modem_serial()`（L639-675）：遍历 `/sys/bus/usb/devices/*/idVendor`，`cat` 取 vid/pid，匹配 `3466:*`，尝试 `echo $drv > .../driver_override` + `echo ... > bind`，`sleep 1` 重试。→ Rust sysfs 写（`fs::write`），注意这是**直接写 sysfs 绑定驱动**，需保留且谨慎。
- `ensure_iface_created()`（L706-745）：大量 `uci -q set network.$iface.{proto,device,ifname,auto,metric,defaultroute,dns,peerdns,reqaddress,reqprefix,extendroute...}`，`uci -q commit network`。→ libuci 批量写 + commit。
- 防火墙函数族 `fw_find_wan_zone_index`/`fw_zone_members_includes`/`fw_reorder_zone_members`/`fw_del_iface`/`fw_ensure_zone_member`/`apply_firewall_rules`（L748-1135）：`uci -q show firewall` 解析 zone 索引、`uci -q add_list`/`del_list network`、`uci reorder`、用 `mv`+临时文件重排、最后触发防火墙重载（`/etc/init.d/firewall reload` 或 fw4）。→ libuci 操作 firewall 配置 + 经 ubus 或 `fw4`/init.d 触发 reload（**不直接写 nftables**）。
- `on_uplink()`/`on_downlink()`/`ensure_interfaces()`/`stop_service()`/`reload_service()`/DNS 函数（L1136-1489）：`ifup`/`ifdown`？经 ubus 调 netifd；`ubus call mt5700 at` 查拨号状态 + `awk` 解析；`uci` 写 DNS。→ 全部 libubus/libuci。

> 结论：init.d 仅保留 `start_service`（procd 实例定义）/`stop_service`（procd 停止）/`service_triggers` 的极薄壳；所有业务函数迁入 Rust 后端，由后端在启动/事件回调中执行，或经 ubus 暴露给 thin 入口调用。

### 4.2 `/etc/hotplug.d/usb/99-mt5700d`（~30 行，已较薄）

| 字段 | 内容 |
|---|---|
| 当前目的 | USB add/remove 时通知后端重新扫描/恢复：`ACTION=add` → `service mt5700d reload_service`；`remove` → 同样触发 |
| 外部命令 | `service`（或直接 `init.d`）、`logger` |
| 是否业务逻辑 | 否（已是事件通知胶水）；但**当前只在事件发生时触发一次 reload，不监听内核 uevent**，存在「服务启动前事件丢失」「快速拔插去重」问题（任务明确要求修复） |
| 可迁移性 | 胶水可保留；**业务侧改为 Rust 直接监听 `NETLINK_KOBJECT_UEVENT`**，hotplug 脚本仅作「唤醒/补扫」兜底（或完全移除，由 Rust uevent + 启动全量扫描覆盖） |
| 推荐 | Rust `netlink` crate 监听 `NETLINK_KOBJECT_UEVENT`；hotplug 脚本保留为最简 `kill -HUP`/ubus 通知胶水（防 uevent 丢失时的补扫触发） |
| 风险/兼容 | 必须处理：服务启动前的事件（启动全量扫描补偿）、事件重复（去重）、事件丢失（定时补偿扫描）、快速拔插（防抖）、设备初始化延迟（重试） |

### 4.3 `/etc/hotplug.d/iface/99-mt5700d`（~70 行，较薄）

| 字段 | 内容 |
|---|---|
| 当前目的 | 接口 ifup/ifdown 时按 `INTERFACE` 路由：`MT5700M`/`MT5700Mv6` up → `init.d on_uplink`；down → `on_downlink`；其它接口变化 → `reload_service`（重算防火墙 zone 成员） |
| 外部命令 | `service`/`init.d`、`grep`、`logger` |
| 是否业务逻辑 | 路由判断属薄胶水；真正的 on_uplink/downlink/reload 业务在 init.d |
| 可迁移性 | 胶水保留；**业务侧改为 Rust 经 netlink(rtnetlink) 监听链路/地址变化 + 经 ubus 订阅 netifd 事件**，与 netifd 语义对齐 |
| 推荐 | Rust `rtnetlink` 监听 RTM_NEWLINK/RTM_NEWADDR/RTM_NEWROUTE；同时可经 ubus 订阅 `network.interface.*` 事件保证 netifd 语义一致。hotplug iface 脚本保留为最薄通知兜底 |
| 风险/兼容 | 必须区分：接口创建/删除/上下线、v4/v6 地址变化、默认路由变化、WAN 拨号状态变化；与 netifd 事件语义兼容，不能绕过 netifd 改其管理状态 |

### 4.4 `/etc/uci-defaults/mt5700d`（首次初始化）

| 字段 | 内容 |
|---|---|
| 当前目的 | 首次安装：若 `/etc/config/mt5700d` 不存在则生成默认配置（一大段 `uci set`/`uci commit`）；`chmod +x` init.d 与 on-uplink；`/etc/init.d/mt5700d enable`；启动前调 `migrate-legacy.sh` |
| 外部命令 | `uci`（大量 set/add_list/commit）、`chmod`、`/etc/init.d/mt5700d enable`、`migrate-legacy.sh` |
| 是否业务逻辑 | **是**（默认配置生成是业务语义），但属于「首次初始化」 |
| 可迁移性 | **默认配置生成迁入 Rust**（后端首次启动检测无配置时用 libuci 写默认值，或用 UCI 打包的默认 `/etc/config/mt5700d`）；`uci-defaults` 只保留极薄入口（OpenWrt 约定，首次启动会自动执行）：检测后调用 Rust 初始化，或仅做 enable |
| 推荐 | 优先方案：在包内 ship 一个默认 `/etc/config/mt5700d`（Makefile 安装），uci-defaults 仅在缺失时兜底；迁移逻辑由 postinst/后端完成。Rust 端提供 `mt5700d init-defaults` 子命令写默认配置 |
| 风险/兼容 | 默认值必须与当前 `uci-defaults` 逐字段一致；不能破坏已有用户配置（只在缺失时写） |

### 4.5 `/usr/libexec/mt5700d/on-uplink.sh`（20 行，薄转发）

| 字段 | 内容 |
|---|---|
| 当前目的 | 仅 `exec /etc/init.d/mt5700d on_uplink "$@"`，把拨号成功回调转发给 init.d |
| 外部命令 | 无（只 exec init.d） |
| 是否业务逻辑 | 否，纯转发胶水 |
| 可迁移性 | **可完全移除**：拨号成功后由 Rust 后端直接执行 on_uplink 业务（经 ubus 与 netifd 协作），不再经过 Shell 中转 |
| 风险/兼容 | 需确认无其它调用方依赖此脚本路径（grep 全仓库）；移除后更新 `REQUIRED_EXECUTABLES` 与打包 |

### 4.6 `/usr/libexec/mt5700d/migrate-legacy.sh`（101 行）

| 字段 | 内容 |
|---|---|
| 当前目的 | 旧版本（<1.x 纯 Shell 实现）→ 2.x 的配置迁移：识别旧 `/etc/config/mt5700d` 旧字段；备份原配置；`sed` 转换字段名；清理旧 init.d 服务、旧符号链接、旧文件；版本标记防重复；失败回滚；`killall` 旧进程 |
| 外部命令 | `logger`、`cp`、`sed`、`rm`、`mv`、`rmdir`、`uci`、`ubus`、`sleep`、`killall`、`[`/test |
| 是否业务逻辑 | **是** |
| 可迁移性 | **完全迁移 Rust**：libuci 读写 + `std::fs`（原子 rename、备份、回滚）+ 进程扫描替代 killall |
| 推荐 | Rust 实现 `migrate` 模块：检测版本标记 → 备份（原子 copy）→ 转换 → 写标记 → 失败回滚到备份；幂等（已有标记则跳过） |
| 风险/兼容 | 迁移语义必须与原脚本逐字段等价；升级中断后可安全重试（幂等+版本标记）；不能因迁移失败导致设备断网 |
| 验收 | 构造旧版配置 → 迁移后 `uci show` 与原脚本结果 diff 为空 |

### 4.7 包管理器钩子（Makefile 中定义，非独立文件）

| 钩子 | 当前内容 | 业务? | 处理 |
|---|---|---|---|
| `preinst` | 备份 `mt5700d-notifications.log`/`sms.json`/`plugin.log`；检测旧配置跑 `migrate-legacy.sh`；检测升级时停服务 + 清理旧模块残留 | 部分 | **保留**：执行 preinst 时新二进制尚未解压就位，无法调 Rust；只保留「备份 + 停服务 + 调用旧版 migrate 脚本（若存在）」的最小准备。迁移逻辑主体放 postinst（二进制就位后）或后端首次启动 |
| `postinst` | 跑 `migrate-legacy.sh`；`.apk-new` 配置合并（apk 特有）；`chmod` 脚本；`enable`；`start`（若原在运行或非升级） | 是 | 二进制已就位：改为调用 `mt5700d migrate` + `mt5700d init-defaults`（若需要）；保留 enable/start 的 procd 胶水；`.apk-new` 合并保留（apk 约定） |
| `prerm` | 停服务 | 否 | 保留（procd 停服务，必须由包管理器触发） |
| `postrm` | 升级时重启服务；清理 | 否 | 保留最小化 |

> 原则：钩子中 Rust 二进制可用时，业务迁 Rust；二进制不可用时（preinst）只做不依赖二进制的最小准备。

---

## 5. Rust 后端外部命令依赖审计

> 逐行明细见附录 `_audit_rust_ucode.md`。此处为文件级摘要。

### 5.1 `Command::new("uci")` 集群（核心待迁移）

| 文件 | 位置 | 目的 | 推荐替换 |
|---|---|---|---|
| `config.rs` | 启动配置加载 | `tokio::process::Command::new("uci")` 跑 `uci show mt5700d`，5s 超时，解析输出 | libuci 加载 `mt5700d` 包 |
| `usage.rs` | 流量统计配置/落盘 | `uci -q show`/`uci set`/`uci commit` usage_source 等 | libuci |
| `schedconfig.rs` | 定时配置落盘 | `uci set`/`uci commit`（注释明说「不经过 shell」但仍 fork uci） | libuci |
| `localtime.rs` | 系统时区 | 尝试 `/sbin/uci`、`/usr/bin/uci`、`uci` 读 `system.@system[0].timezone`/`zonename` | libuci 读 system 包 |
| `atclient.rs` | 拨号回调 | 拨号就绪后 `Command` 执行 `/usr/libexec/mt5700d/on-uplink.sh` | 后端直接调用 on_uplink 业务模块（见 4.5） |
| `qqpush.rs` | 通知 | `std::process::Command::new("uci")` 读 `network.lan.ipaddr`（取本机 LAN IP） | libuci 读 network 包 |
| `qqbind.rs` | QQ 绑定落盘 | `run_cmd()` 封装 `tokio::process::Command::new(prog)` 调 `uci set/commit`（`persist_uci` 写 `qq_target_type`/`qq_target_id`，绑定流程还会写 `qq_app_secret`） | libuci；**必须保留 `redact_args` 脱敏行为**——迁移后错误信息不得回显 `qq_app_secret` 等敏感值到页面/日志 |

> 10 处 `Command::new` 已全部确认：9 处为 `uci`，1 处为 `on-uplink.sh`。无其它外部二进制业务调用。

### 5.2 文件 IO / sysfs / procfs（当前用 `std::fs`/`tokio::fs` + `spawn_blocking`）

- `serialdetect.rs`：扫描 `/sys/class/tty`、`/sys/bus/usb/devices`、`/dev/serial/by-id`，读 `idVendor`/`idProduct`/`serial`/`interface`——**当前已是 Rust 直接读 sysfs**（不 fork lsusb/cat），但在 `spawn_blocking` 中。可保留逻辑，迁移到统一 `system::sysfs` 模块；热插拔改为 netlink uevent 驱动。
- `transport.rs`：串口/网络传输。
- `usage.rs`：读 `/proc/net/dev` 或 netdev 统计、`/tmp`/flash 用量文件——直接读文件，可迁 `system::procfs`。
- `signalwatch.rs`/`signalgrade.rs`：信号监控，读 AT/状态。
- `logcat.rs`/`logger.rs`/`ringlog.rs`：日志，写 `/tmp` 文件——`tokio::fs`，统一 `system::filesystem`。
- `state.rs`/`state_cfg.rs`：状态持久化。

> 注：AGENTS.md 明确「`std::process::Command`、`std::fs`、阻塞 syscall 若出现在 async 路径必须 `spawn_blocking`」。迁移到 libuci/netlink 后，这些变为真正异步或非阻塞，可去掉 `spawn_blocking` 包裹（但需保留对 libuci 同步调用的 `spawn_blocking`，除非用异步 FFI）。

### 5.3 其它外部进程

- `qqpush.rs`/`qqbind.rs`/`qqqr.rs`：QQ 推送/绑定，走 HTTP（`ureq`/`tokio`），**不应 fork 外部命令**；审计确认是否有 `Command` 调用（详见附录）。若有网络操作保持 HTTP 客户端即可。
- `notify.rs`（2046 行）/`timerpush.rs`/`schedule.rs`：通知与定时调度，应全 Rust。
- `rpcserver.rs`（1434 行）：当前是 TCP JSON 服务器（ucode 经 nc 连）。迁移目标：**新增 ubus 对象注册**（libubus），保留 TCP 可选兼容或移除；方法签名不变。
- `main.rs`：`spawn_blocking(localtime::init)`、`spawn_blocking(Notifier::new)`（内部 fork `uci get network.lan.ipaddr` + 建日志目录）、`UsageTracker::new`——这些随 libuci 迁移自然消除 fork。

### 5.4 必须保留的外部协作（非 Shell）

- 经 **ubus** 与 netifd（接口 up/down、状态查询）、procd（服务事件）、fw4（防火墙 reload）协作——这是 OpenWrt 原生组件协作的正确方式，不属于「Shell 依赖」。
- 模组 AT 通信：串口（`serialport`/`tokio_serial`）或 TCP（NETWORK 模式）——保持。

---

## 6. Ucode RPC 外部命令依赖审计

> 文件：`root/usr/share/rpcd/ucode/mt5700.uc`（1443 行）。逐行明细见附录。

| 位置 | 调用 | 目的 | 迁移方向 |
|---|---|---|---|
| `rpcSendLines`（~L1029-1054） | `fs.popen(ncBin + " 127.0.0.1 " + port + " < '" + tmp + "'")` | 每次 RPC 把 JSON 行写临时文件，fork busybox `nc` 发给后端 TCP，读响应 | **改为 ubus 调用**：后端注册 ubus 对象，ucode 用 `ucode-mod-ubus` 调 `ubus call mt5700d.<method>`。消除 nc、临时文件、sh 解释 |
| `rpcGate`/`tcpHasListen`（~L887-990） | 读 `/proc/net/tcp` 判断后端端口是否监听 | 后端未运行时快速失败，避免 fork nc 等超时 | ubus 方式下改为「ubus 探测对象是否存在/可调」，或保留 `/proc/net/tcp` 读法（ucode fs 可直接读，无需 sh） |
| `detectUsbNetdev`（~L414-438） | 拼 `/bin/sh -c '...readlink...case...echo...'` 走 `fs.popen` | 枚举 USB 网口 | 用 ucode **fs 模块**直接 `readdir`/`readlink` `/sys/class/net`；或用 `ucode-mod-rtnl` |
| `usbCall`（~L761-810） | 拼 `/bin/sh -c '...'` 枚举 sysfs 速度/version | 读 USB 设备 sysfs 属性 | ucode fs 直接读 sysfs 文件 |
| `uciShowText`（~L497-500） | `fs.popen('uci -q show ' + pkg)` | 读 `network`/`firewall` UCI 文本用于解析 zone/接口 | 用 **`ucode-mod-uci`** 原生读取（已装） |
| `usageSource`（~L614-617） | `fs.popen('uci -q get mt5700d.config.usage_source')` | 读单个配置项 | ucode-mod-uci |
| `findNcBin`/`findTimeoutBin`（~L403-411） | `fs.stat` 探测 `/usr/bin/nc`、`/bin/nc`、`/usr/bin/timeout` | 定位 busybox nc/timeout | 迁移到 ubus 后可删除 |

兼容性硬约束：**`mt5700` ubus 对象的全部 RPC 方法名、参数结构、返回值结构必须保持不变**（前端 `rpc.js` 与外部集成依赖）。仅改变传输（nc→ubus）与内部实现，方法契约不动。

**RPC 方法冻结清单（15 个，迁移后必须同名同参同返回）**：`at`、`batch`、`sms`、`events`、`notify_test`、`qq_bind_status`、`qq_qr_start`、`qq_qr_poll`、`qq_qr_cancel`、`qq_menu`、`netrate`、`usage`、`usage_ctl`、`usb`、`logs`。后端命令字还含 `schedule` 相关（`SCHED_QUERY_COMMAND` 等），同样冻结。逐方法参数/读写属性见附录 §B。

---

## 7. 构建 / CI / 测试中的 Shell（允许保留，仅登记）

| 文件 | 性质 | 处理 |
|---|---|---|
| `scripts/sdk-build.sh`（442 行） | OpenWrt SDK 交叉编译构建脚本 | 保留（构建脚本，非业务） |
| `src/Makefile` | cargo 编译 + 安装 | 保留；需随新增依赖（libuci/libubus 链接）更新 |
| 顶层 `Makefile` | APK/IPK 打包、钩子、文件安装 | 保留；需更新安装清单（移除 on-uplink.sh/migrate-legacy.sh 或保留 Rust 迁移入口）、新增 Rust 二进制依赖（libuci/libubus） |
| `.github/workflows/build-openwrt.yml` | CI 构建 | 保留 |
| `.github/workflows/checks.yml` | CI 门禁（cargo test/clippy、shellcheck、node、cargo-deny） | 保留；迁移过程中必须持续满足 |
| `.github/workflows/gitleaks.yml` | 凭据扫描 | 保留（与推送脱敏闸门呼应） |
| `tests/iface/interface-selection.sh` | 接口选择测试夹具 | 保留（测试 Shell 允许） |
| `tests/mock-modem/{run-e2e.sh,run-sim.sh,mock-uci}` | e2e 夹具 | 保留 Shell，但 **mock-uci 机制需改造**（见 §8） |

---

## 8. 测试夹具与代码耦合（迁移必须同步处理）

1. **`tests/lib/exec-mode.js` `REQUIRED_EXECUTABLES`**：登记了 init.d、两个 hotplug、uci-defaults、on-uplink.sh、migrate-legacy.sh 的可执行位（100755）。`static-check.js` 与 `script-mode-test.js` 会校验。迁移/删除任一脚本必须同步更新此清单，否则 CI 红灯。
2. **`tests/mock-modem/mock-uci` + `run-e2e.sh`**：e2e 把假 `uci` 注入 PATH，让后端读到测试配置。Rust 改用纯 Rust UCI 后不再 fork `uci`，mock 失效。**必须改造**：后端支持通过环境变量（`MT5700_UCI_DIR`）指定配置根目录，e2e 改为写真实 UCI 文件并设置该变量；或保留一个测试专用的 uci 抽象注入点。这是迁移的前置配套任务。**已于 Task 4/5 完成，见 §14.3。**
3. **`htdocs/.../view/mt5700d/service.js`**：硬编码 `BY_ID_DIR = '/dev/serial/by-id'`。Rust 接管 by-id 维护后路径与命名规则必须保持一致。
4. **AGENTS.md 硬约束**（迁移全程不可违反）：
   - `cargo test --locked` 基线 377 通过、2 ignored；新增模块须加单元测试。
   - `cargo clippy --all-targets -- -D warnings` 零警告。
   - async 路径禁止阻塞调用（迁移 libuci 后若其为同步 FFI，仍须 `spawn_blocking` 或封装异步）。
   - `cargo-deny`：新增 crate 须许可证兼容（GPL-3.0-only）并登记第三方名单、写许可证审计结论。
   - AT 串口独占调度（`at_queue`）语义不得破坏。

---

## 9. 推荐技术栈与原生接口选型

| 领域 | 现状 | 推荐原生接口 | 说明 |
|---|---|---|---|
| UCI 读写 | `Command::new("uci")` | **libuci FFI**（OpenWrt 自带 `libuci`，Rust 侧用 `bindgen` 生成或手写 `extern "C"` 绑定；或评估 `uci` crate） | 支持 section/option/list/get/set/add_list/del/commit；与现有 `/etc/config` 语义完全兼容；测试期支持配置目录覆盖 |
| ubus 调用/注册 | `Command::new("ubus")`（init.d）/ 无（后端） | **纯 Rust `ubus` crate**（v0.99.0，BSD-2-Clause），不引入 libubus FFI | 后端 `Connection::add_object` 注册 ubus 对象（替换 TCP/nc）；客户端 `call` 调 netifd/procd/fw4；Tokio 异步 IO 适配避免阻塞；Linux-only（`#[cfg(target_os = "linux")]`），详见 §13 |
| 网络接口/地址/路由 | init.d 经 `ubus call network.interface.* status` + `ip`? | **rtnetlink**（`rtnetlink` crate 或 `netlink-sys` 直连 `NETLINK_ROUTE`）+ ubus 订阅 netifd 事件 | 枚举接口、读 v4/v6 地址、路由、默认路由、上下线监听；**配置修改仍走 ubus 让 netifd 执行**，不绕过 netifd |
| USB/串口热插拔 | hotplug 脚本 + sysfs 扫描 | **`NETLINK_KOBJECT_UEVENT`**（`netlink` crate）+ sysfs 全量扫描 | 启动全量扫描 + 运行期事件监听 + 丢失补偿（定时重扫）+ 去重 + 异常恢复 |
| sysfs/procfs 读 | init.d `cat`/`readlink`；Rust `std::fs` | 统一 `system::sysfs`/`system::procfs` 模块（`std::fs`/`tokio::fs`） | 消除 Shell cat/readlink；Rust 侧已有直接读，收敛到统一模块 |
| 文件操作 | Shell `cp/mv/rm/mkdir/ln/chmod` | `std::fs`/`tokio::fs` + `nix`（symlink/chmod） | 原子替换用 `tempfile + rename`；配置备份/回滚 |
| 防火墙 | init.d `uci` 操作 firewall + 触发 reload | **libuci 操作 firewall 配置 + 经 ubus/`fw4` 触发 reload** | 严禁直接写 nftables 规则破坏 fw4 管理集 |
| 日志 | Shell `logger`；Rust 自写文件日志 | OpenWrt syslog（libc `syslog`）+ 现有文件日志保留 | 兼容 procd 日志捕获；不阻塞异步任务 |
| 进程管理 | Shell `kill`/`killall`/`pgrep` | `read_dir("/proc")` + `nix::sys::signal::kill` | 替代 killall（避免误杀） |
| ucode→后端 IPC | `fs.popen(nc)` | **ucode-mod-ubus**（已确认安装） | 后端注册 ubus 对象；方法契约不变 |
| ucode 读 UCI | `fs.popen(uci)` | **ucode-mod-uci**（已确认安装） | |
| ucode 枚举 sysfs | `fs.popen("/bin/sh -c ...")` | **ucode fs 模块**（readdir/readlink/readfile）+ ucode-mod-rtnl | |

依赖引入风险：`libuci` 是 C 库，OpenWrt SDK 交叉编译需确保头文件与链接库可用（设 `UCI_DIR=$(STAGING_DIR)/usr`，随 `uci` 包 dev 变体），链接性待 CI 验证（§13.4）；`ubus` / `rtnetlink` / `netlink` 是纯 Rust crate，已过 cargo-deny 许可证审查（§13.2），无需 C 链接。

---

## 10. 完整迁移清单（依赖 → 处理结果）

| # | 依赖 | 位置 | 类型 | 处理 | 目标阶段 |
|---|---|---|---|---|---|
| 1 | init.d 业务逻辑（USB/串口/接口/防火墙/DNS/拨号协同） | `root/etc/init.d/mt5700d` | 业务 Shell | 迁 Rust 后端；init.d 仅留 procd 薄壳 | 3 |
| 2 | hotplug usb 业务 | `root/etc/hotplug.d/usb/99-mt5700d` | 业务 Shell | 改 Rust netlink uevent 监听；脚本留最薄通知胶水 | 3 |
| 3 | hotplug iface 业务 | `root/etc/hotplug.d/iface/99-mt5700d` | 业务 Shell | 改 Rust rtnetlink + ubus 订阅；脚本留最薄胶水 | 3 |
| 4 | uci-defaults 默认配置生成 | `root/etc/uci-defaults/mt5700d` | 业务 Shell | 迁 Rust（ship 默认配置或后端 init-defaults 子命令）；入口留薄壳 | 3 |
| 5 | on-uplink.sh 转发 | `root/usr/libexec/mt5700d/on-uplink.sh` | 业务 Shell | 移除；后端直接执行 | 3 |
| 6 | migrate-legacy.sh 迁移 | `root/usr/libexec/mt5700d/migrate-legacy.sh` | 业务 Shell | 迁 Rust migrate 模块（幂等+回滚） | 3 |
| 7 | Rust `Command::new("uci")` | config/usage/schedconfig/localtime/atclient | Shell 子进程 | 换 libuci | 4 |
| 8 | Rust `on-uplink.sh` 调用 | atclient.rs | Shell 子进程 | 后端直调业务模块 | 4 |
| 9 | ucode `fs.popen(nc)` | mt5700.uc | Shell 子进程 | 换 ubus（后端注册 ubus 对象） | 4 |
| 10 | ucode `fs.popen(uci)` | mt5700.uc | Shell 子进程 | 换 ucode-mod-uci | 4 |
| 11 | ucode `/bin/sh -c` sysfs 枚举 | mt5700.uc | sh -c | 换 ucode fs/rtnl | 4 |
| 12 | init.d 中 `cat`/`readlink`/`mkdir`/`ln`/`rm`/`sed`/`tr`/`grep`/`kill`/`killall`/`sleep`/`logger`/`chmod` | init.d | 外部命令 | 随 init.d 业务迁移全部消除 | 3 |
| 13 | Rust `spawn_blocking(uci)` | config/localtime/usage 等 | 阻塞 | 换 libuci 后去 spawn_blocking（或保留 FFI 同步的 spawn_blocking） | 4 |
| 14 | 构建脚本 sdk-build.sh / Makefile / CI | scripts/, .github/ | 构建 Shell | 保留（允许） | — |
| 15 | 测试夹具 Shell | tests/ | 测试 Shell | 保留；mock-uci 机制改造 | 4 |
| 16 | 包钩子 preinst/postinst/prerm/postrm | Makefile | 生命周期 | 保留必要入口；二进制就位后业务迁 Rust | 3 |

---

## 11. 风险登记

| 风险 | 等级 | 缓解 |
|---|---|---|
| libuci/libubus FFI 在 OpenWrt SDK 交叉编译不可用（缺 dev 头/库） | 高 | 第一阶段先做「可用性 Spike」：用 SDK 编译最小 FFI 程序验证链接；不可行则退而用 ubus Unix socket 原生协议（纯 Rust 实现 ubus 协议）或保留极薄 uci/ubus CLI 封装并标注 |
| mock-modem e2e 因 libuci 失效 | 高 | 迁移 libuci 前先完成「配置目录覆盖」改造 + e2e 改写真实 UCI 文件，保证 e2e 持续绿灯 |
| 破坏现有 RPC/UCI 语义 | 高 | 以「重构前后 diff 为空」为验收；RPC 方法契约冻结；逐项回归 |
| netifd 时序竞态（直接改网络状态绕过 netifd） | 高 | 配置修改一律经 ubus 让 netifd 执行；只读查询用 rtnetlink |
| by-id 命名规则不一致导致前端/串口选错 | 中 | 迁移后与原 init.d 输出逐链接对照 |
| 新增 crate 无法过 cargo-deny（许可证） | 中 | 选型前先查许可证；优先 MIT/Apache-2.0/BSD；GPL 兼容 |
| ubus 对象注册与现有 rpcd `mt5700` 对象冲突/重复 | 中 | 后端注册新对象名（如 `mt5700d`），ucode 改调新对象；或复用现有对象由后端接管——需设计决策（见开放问题） |
| 迁移周期长、单会话无法完成 | 中 | 分阶段提交，每阶段编译+测试+更新文档；保留清晰阶段状态 |
| 推送凭据脱敏 | 中 | 每次 push 前跑 gitleaks；令牌不落盘/不回显 |

---

## 12. 开放问题（需决策确认，列入 spec 待澄清项）

1. **ubus IPC 命名**：后端注册为新对象 `mt5700d`，还是接管现有 rpcd `mt5700` 对象？前者清晰但前端/ucode 需改调用目标；后者需协调 rpcd 插件加载顺序。倾向：后端注册 `mt5700d`，ucode 内部改调 `mt5700d`，对外 `mt5700` RPC 方法契约不变。
2. **libuci 配置目录覆盖**：后端是否接受 `MT5700_UCI_DIR` 环境变量指向测试配置根？用于 e2e 与单元测试，不影响生产。
3. **默认配置承载**：ship `/etc/config/mt5700d` 默认文件（Makefile 安装）+ uci-defaults 兜底，还是纯后端 `init-defaults` 子命令？前者更符合 OpenWrt 习惯。
4. **hotplug 脚本去留**：Rust 监听 uevent 后，hotplug 脚本是完全删除还是保留为「uevent 丢失补扫」的最薄触发器？倾向保留最简胶水（1-2 行）防极端情况。
5. **TCP RPC 服务去留**：**已收敛（§13.1）** —— 实机只读确认 8765 无包外消费者（监听仅 `mt5700d`，连接全是 rpcd ucode→nc 产生的 `TIME_WAIT`，磁盘引用仅本包文件），迁移到 ubus 后可安全移除 TCP 服务。前端 `websocket_port` 兼容面归入 Task 11。
6. **ubus 封装方式**：**已收敛（§13.3）** —— 采用纯 Rust `ubus` crate（v0.99.0），不引入 libubus FFI；`Connection<T: IO>` 用 Tokio 异步 IO 适配，避免阻塞工作线程。

---

## 附录索引

- 逐调用点行号明细（Rust 与 Ucode 全部命中，含 15 个 RPC 方法逐方法参数/读写属性、popen B1–B5 分类、改造优先级）：[`docs/rust-native-migration-audit-appendix.md`](file:///C:/Users/LX233/Documents/Trae-CN/temp_20261203_01/luci-app-mt5700/docs/rust-native-migration-audit-appendix.md)。
- 实机巡检原始输出：本报告 §2 已摘录关键项（全程只读，未写入设备）。

---

## 13. Spike 结论（Task 1 可用性验证，2026-12-03）

> 验证方式：实机只读（SSH paramiko，密码仅走环境变量，不落盘不回显，未写入设备）+ 本机 cargo / cargo-deny 编译验证。OpenWrt SDK 交叉编译链接性留待 CI（本地无 SDK），见 §13.4。

### 13.1 实机只读验证（ImmortalWrt aarch64 测试设备）

**ucode→ubus 调用语法（已实证可用）**：

- `ucode-mod-ubus` 已安装且可加载：`require("ubus")` 返回 object。
- 正确调用范式（与设备上 `/usr/share/ucode/luci/dispatcher.uc` 一致）：
  ```
  import { connect } from "ubus";
  const u = connect();
  const r = u.call("network.interface", "status", { interface: "loopback" });
  // 实测返回 up=true proto=static
  ```
- 也可 `require("ubus").connect()` 后在返回的连接上 `.call()`；独立 `ucode -e` 下 `import` 形式最稳。rpcd 插件运行时可能注入全局 `ubus`（LuCI 控制器直接用 `ubus.call(...)`），实施时按 mt5700.uc 的加载上下文二选一。
- 对照：`ubus call mt5700 qq_bind_status`（CLI）返回合法 JSON，证明 ubusd + `mt5700` 对象 IPC 正常。
- 结论：后端注册 ubus 对象后，ucode 可用 `ucode-mod-ubus` 直接调用，**消除 nc / TCP / 临时文件可行**。

**8765 TCP 服务消费者（已确认无外部消费者）**：

- 监听方：仅 `mt5700d`（pid 7850），`127.0.0.1:8765 LISTEN`。
- 连接方：观测到的连接全是 `TIME_WAIT`，数量与本次测试发起的 `ubus call` 次数一一对应（每次经 rpcd ucode → nc → 8765 产生一条），无持久 ESTABLISHED 外部连接。
- 磁盘引用（`find` 遍历脚本/配置目录）：仅本包文件 —— `/usr/share/rpcd/ucode/mt5700.uc`、`/www/luci-static/resources/mt5700d/config-connection.js`（前端「RPC 端口」配置字段，默认 8765）、`/etc/config/mt5700d`（`websocket_port`，本包持有）。`utils/color.global.js` 命中的 8765 是压缩 JS 内的数字巧合，非端口引用。
- 结论：**8765 无包外消费者**，迁移到 ubus 后可安全移除 TCP 服务。前端 `websocket_port` 配置项与 `config-connection.js` 端口字段属于兼容面，迁移时保留 UCI 键（标注废弃）或一并清理，归入 Task 11 决策。

### 13.2 依赖选型与本地验证

| 领域 | 选型 | 版本 | crate 许可证 | 本地验证 |
|---|---|---|---|---|
| UCI FFI | `libuci-sys` | 1.0.5 | MIT OR Apache-2.0 | 全套 libuci FFI 函数（含 `uci_set_confdir` / `uci_set_savedir`，支持配置根覆盖，匹配 spec 的 `MT5700_UCI_DIR` 设想）；本机 Windows vendored 构建因捆绑 libubox 的旧 CMake 策略失败（非根本性问题，见 §13.3） |
| ubus | `ubus`（纯 Rust） | 0.99.0 | BSD-2-Clause | 纯 Rust 实现，含 `Connection::add_object` 注册服务端对象 + 客户端 `call` + serde blob 编解码；**已实证为 `aarch64-unknown-linux-musl` 目标编译通过**（`cargo check`） |

**cargo-deny 许可证审计**：用仓库 `deny.toml` 对两 crate 及其传递依赖运行 `cargo deny check licenses / sources / bans` —— `sources` 与 `bans` 全绿；`licenses` 仅因临时验证包自身未声明 license 报错，**所有第三方 crate 许可证均在白名单内**（MIT / Apache-2.0 / BSD-2-Clause 等）。本机 rsproxy 镜像被 cargo-deny 正确解析为官方 crates.io 索引，无误报。

### 13.3 关键决策与收敛

1. **ubus 改用纯 Rust `ubus` crate，不引入 libubus FFI**（更新 §9 原选型）：避免 libubus 的 C 库链接与 blobmsg FFI 复杂度；纯 Rust 交叉编译干净；`Connection<T: IO>` 泛型在 Tokio 下可用异步 IO 适配。开放问题 §12.6（libubus 异步封装）据此收敛为「用纯 Rust ubus crate + Tokio 异步适配」。
2. **`libuci-sys` 与 `ubus` 均门控为 Linux-only**：`ubus` 依赖 `std::os::unix::net`（Unix socket），Windows 不编译；`libuci-sys` 生产走 SDK `UCI_DIR=$(STAGING_DIR)/usr` 动态链接系统 libuci / libubox（不开 vendored / cmake）。在 `Cargo.toml` 用 `[target.'cfg(target_os = "linux")'.dependencies]` 声明，`system::uci` / `system::ubus` 模块加 `#[cfg(target_os = "linux")]`。这样 Windows 本地 `cargo test` 基线不破，uci / ubus 单测在 Linux CI 运行（符合 ubus / UCI 本就是 Linux 专属的事实）。
3. **libuci 与项目 GPL-3.0-only 的组合合规**：生产动态链接 OpenWrt 系统自带的 libuci.so（GPL-2.0 系核心系统库），适用 GPL-3.0 第 1 节系统库例外，是 OpenWrt 包链接 libuci 的标准做法；Rust 绑定 crate 本身为 MIT / Apache-2.0。本机 vendored 静态编译（含 GPL-2.0 C 源码）仅用于开发期，不随分发产物输出。需在 Task 3 落地时于第三方依赖审计中记录此结论（AGENTS.md §6）。

### 13.4 待 CI 验证（Task 1 残留项）

- `libuci-sys` 在 OpenWrt SDK 内的动态链接：设 `UCI_DIR=$(STAGING_DIR)/usr` 后能否交叉编译链接通过、运行时能否 `uci_load` 读 `/etc/config/mt5700d`。**本地无 SDK，无法验证**；将在 Task 3 首次把 `libuci-sys` 加入真实 crate 并推送后，由 `.github/workflows/build-openwrt.yml` 的 SDK 构建证明。若失败，回退方案：手写最小 `extern "C"` FFI（仍链接系统 libuci）或保留极薄 `uci` CLI 封装并标注（spec 已列为允许回退）。
- `ubus` 纯 Rust 实现与 ImmortalWrt ubusd 的 wire 协议兼容性：本机编译通过不等于协议层完全互通；Task 5 注册 ubus 对象后在实机验证 `ubus list` / `ubus call` 与 ucode 调用端到端打通。

### 13.5 Task 3 对选型的两次修正：从 `libuci-sys` 到纯 Rust

**第一次修正（放弃 `libuci-sys`）**：实测 1.0.5 在 bindgen 阶段直接 panic——`struct uci_option` 的匿名 union 无法被 bindgen 0.58 命名（`"..." is not a valid Ident`），现代 clang 上必然复现，CI 与 OpenWrt SDK 同样会失败。

**第二次修正（放弃手写 FFI，改为纯 Rust）**：按「全部用 Rust 原生实现」的要求，`system::uci` 不再链接 libuci。收益：

- 零 C 依赖：不需要 SDK staging 提供 `libuci.so`，不需要 libclang / CMake，交叉编译只依赖 Rust 工具链；
- 全平台可测：Windows 与 Linux 跑同一套单测（手写 FFI 时 Windows 只能编译到桩，uci 逻辑完全没有覆盖）；
- 无许可证组合问题：不链接、也不随产物分发 `LGPL-2.1-only` 的 libuci。

语义来源是 libuci 源码而不是猜测：语法与导出取自 `file.c`，增量格式取自 `delta.c`，匿名段命名取自 `list.c` 的 `cfg%02x%04x` + djbhash。

**差分验证**（WSL，用上游 `openwrt/uci` 现编的真实 `uci` CLI）：

- 解析：三个夹具（具名段、匿名段、列表、注释、单双引号、跨行值）的 `uci show` 输出与我们的解析结果 **逐字节相同**；
- 写回：我们 `commit` 生成的文件，经 libuci `uci export` 导出后与原始文件导出结果 **完全一致**。

因此 CI 不再需要任何 libuci 构建步骤，原计划的这条遗留项取消。

> 约定：本文其余章节（含 §9、§10 的迁移清单）中出现的「→ libuci」一律指「→ `system::uci` 纯 Rust 实现」，指 UCI 原生访问能力，不再指 C 库绑定。

## 14. 迁移进度记录

### 14.1 Task 2：system 抽象层骨架（已完成，2026-12-03）

新建 `src/rust/src/system/`，为后续迁移提供统一系统访问落点，消除业务模块散落的 `std::fs` / `Command` / 阻塞 syscall 裸调用：

- `mod.rs`：模块入口；`process` 门控 `#[cfg(target_os = "linux")]`；内置跨平台 `test_support::TempDir`（不依赖 tempfile crate，`Drop` 递归清理）。
- `filesystem.rs`：读写、目录、符号链接（仅 unix）、权限（`chmod` / `set_readonly`）、存在性、**原子替换**（同目录临时文件 + `rename`，失败时清理临时文件，保证目标非旧即新）、备份恢复。原子写语义对齐现有 `sms_store::write_atomic`。
- `process.rs`（Linux-only）：`/proc` 扫描列进程、按 `comm` 精确匹配查找（**排除自身**，规避 `pgrep -f` 把包裹 shell 数进去的陷阱，见规则 5w）、`libc::kill` 发信号（信号 0 仅探测存在性）。
- `logging.rs`：`libc::syslog` / `openlog` / `closelog` 门面 + `SyslogGuard` RAII；非 unix 为 no-op 以保证跨平台编译，与现有 `crate::logger`（环形缓冲 + 插件文件 + stderr→logd）互补不重复。
- `main.rs` 接入 `mod system`。

验证证据：

- 本机 `cargo test --locked`：**405 passed / 2 ignored / 0 failed**（基线 393，+12，新增 filesystem / logging 单测；process 单测 Linux-gated，在 Linux CI 运行）。
- `cargo clippy --all-targets -- -D warnings`：零警告。
- Linux 分支类型检查：以仅依赖 `libc` 的 scratch crate（无 C 依赖，规避本机缺 `x86_64-linux-musl-gcc`）用 `#[path]` 拉取三源文件，`cargo +stable-x86_64-pc-windows-gnu check --target x86_64-unknown-linux-musl` rc=0，证明 `process.rs` 全量及各 unix cfg 分支为 linux target 正确编译（含 `libc::syslog` 可变参数调用、`libc::kill`、`std::os::unix::fs` API）。完整 crate 交叉编译留待 Task 18 的 OpenWrt SDK。
- 未新增外部 crate（仅 std + 已有 `libc`）；全部新文件行尾 LF（Python 字节统计 CRLF=0 / loneCR=0）。

后续：Task 3 起各业务模块通过 `crate::system::*` 接入，具体迁移在对应任务进行。

### 14.2 Task 3：UCI 原生实现（已完成，2026-12-03）

新增 `src/rust/src/system/uci.rs`（纯 Rust，含测试），删除中间方案留下的 `build.rs`。

**对外 API**：`show` / `get`（支持 `@type[N]` 与负索引）/ `set` / `add_list` / `del_list` / `delete` / `commit` / `revert`，`MT5700_UCI_DIR` 覆盖配置根并隔离增量目录。

**实现要点**：

1. 解析按 libuci `file.c`：`config` / `option` / `list`、单引号与双引号、反斜杠转义、行内与整行注释、跨行引号值、`;` 分隔语句；多余参数报错（与 `uci` 严格模式一致）。
2. 导出按 libuci `uci_export(header = false)`：每个 `config` 前留空行、列表一项一行、`'` 转义为 `'\''`。
3. 匿名段按 `cfg%02x%04x` 命名（djbhash），与 libuci 同算法。
4. 写入模型与 `uci` 命令行一致：`set` / `add_list` / `del_list` / `delete` 先按 libuci `uci_delta_save` 的格式把一行增量追加到 `/tmp/.uci/<pkg>`（无前缀改值、`+` 建段、`-` 删除、`|` 列表加、`~` 列表删），再改内存缓存；未提交改动对其他 UCI 消费者可见。
5. `commit` 重新读正文、合并增量，再用 `system::filesystem::atomic_write`（临时文件 + rename + fsync）原子替换正文，unix 下 chmod 0644，最后删除空增量文件。重新读盘是必要的：LuCI 等进程可能在本进程加载后又追加了增量。
6. `revert` 按 key 过滤增量文件（对齐 libuci `uci_filter_delta`：`pkg` 清整包、`pkg.section[.option]` 只删匹配记录），再重新加载。

**验证证据**：

- Windows：`cargo test --locked` **424 通过 / 2 ignored**（此前基线 405；新增 uci 19 项全部在 Windows 真实执行，不再是桩）。
- Linux（WSL）：`cargo test --locked` **445 通过 / 2 ignored**。
- 两端 `cargo clippy --all-targets -- -D warnings` 零告警。
- 与真实 libuci 差分：解析输出与 `uci show` 逐字节一致；写回文件经 `uci export` 与原文件一致。
- 增量互通（双向）：把我们的 6 行增量（改值 / 建段 / 建选项 / `|` / `~` / `-`）交给上游 `uci -t <delta> commit` 消费，提交出的正文与我们的导出**逐字节相同**；反之，libuci 的 `uci set/add/delete` 生成的行（含 `-pkg.section` 无值删除、`+pkg.cfgXXXX='type'`）我们均可正确重放。
- 未新增 Cargo 依赖，`Cargo.lock` 未变。

### 14.3 Task 4：业务模块迁移到 `system::uci`（已完成，2026-12-03）

Rust 源码中已无任何 `uci` 外部命令调用（`grep '"uci"' src/rust/src` 只剩 `system/uci.rs` 的默认配置根常量）。逐点替换如下：

| 文件 | 原实现 | 现实现 |
| :--- | :--- | :--- |
| `config.rs::uci_values` | async `uci show mt5700d` + 5s 超时 | `spawn_blocking` + `Uci::show("mt5700d")`，只取 `config` 段的标量 |
| `usage.rs::uci_show` | 同步 `uci -q show <pkg>` | `Uci::show_text(pkg)`，失败静默为空（对齐 `-q`） |
| `usage.rs::uci_set_config` | async `uci set` + `uci commit` | `spawn_blocking` + `set` + `commit` |
| `qqbind.rs::persist_uci` | `run_cmd("uci", …)` ×2 + commit | `spawn_blocking` + 逐项 `set` + `commit` |
| `qqqr.rs::persist_credentials` | `run_cmd("uci", …)` 逐项 + 失败 `revert` + commit | `spawn_blocking` + 同样逐项写入，半途失败时 `revert("mt5700d")` 清理增量 |
| `schedconfig.rs::write_schedule_uci` | async `uci set` ×N + commit | `spawn_blocking` + 逐项 `set` + `commit` |
| `localtime.rs::read_uci_timezone` | 依次尝试 `/sbin/uci`、`/usr/bin/uci`、`uci` | `Uci::get("system.@system[0].timezone")`（不再依赖 PATH） |
| `qqpush.rs::derive_admin_url` | 同步 `uci get network.lan.ipaddr` | `Uci::get("network.lan.ipaddr")` |
| `sms.rs::persist_storage_uci` | `run_cmd("uci", …)` ×2 | `spawn_blocking` + `set` + `commit` |

**实现要点**：

1. 新增 `Uci::show_text(package)`：按 `uci show` 的展示格式导出（匿名段写成 `@type[index]`、列表写成 `'a' 'b'`、单引号转义 `'\''`），与真实 `uci show` 逐字节一致。`usage.rs` 的路由/防火墙解析原样复用该文本。
2. 异步调用方一律 `tokio::task::spawn_blocking`：UCI 是同步文件读写，不能直接跑在 reactor 线程上；注释里写明了这一理由。
3. 错误串只带键名与路径，不带写入值；`qqbind::redact_args` 仍保留给其余外部命令（如 `chmod`）。
4. 无行为变化：真实 libuci 的 `uci commit` 同样会丢弃配置文件注释（已用上游 `uci` 实测确认），因此本次迁移不会额外丢失注释。

**配套改造（Task 5）**：`tests/mock-modem/run-e2e.sh` 不再把 `mock-uci` 软链成 `uci` 注入 PATH；改为把 `mock-uci show` 的夹具输出转换成真实配置文件写到临时目录，并 `export MT5700_UCI_DIR`。`tests/mock-modem/uci` 符号链接已删除，CI 注释同步更新。

**验证证据**：

- Windows：`cargo test --locked` **425 通过 / 2 ignored**（基线 424，+1 为 `show_text` 用例）；`cargo clippy --all-targets -- -D warnings` 零告警。
- Linux（WSL）：`cargo test --locked` **446 通过 / 2 ignored**；clippy 零告警。
- `sh tests/mock-modem/run-e2e.sh`：**41/41 通过**，后端从 `MT5700_UCI_DIR` 注入的配置读到 127.0.0.1:20249。
- `node tests/static-check.js`：5 项全过；`tests/*-test.js` 全过；`sh -n` 与 `shellcheck -S error` 通过。
- 未新增 Cargo 依赖，`Cargo.lock` 未变。

### 14.4 Task 6：ubus 原生绑定（已完成，2026-12-04）

新增 `src/rust/src/system/ubus.rs`（仅 Linux 编译，纯 Rust，不链接 libubus）。

**对外 API**：

| 类型 | 能力 |
| :--- | :--- |
| `UbusClient` | `connect` / `connect_path` / `lookup` / `call` / `call_with_timeout` / `wait_for` / `ping` / `reconnect` / `listen`，全部同步 `&mut self` |
| `AsyncUbus` | `spawn` / `with_socket` / `call` / `call_with_timeout` / `lookup` / `shutdown`，`Drop` 自动 join |
| `EventMonitor` | `spawn` / `spawn_at` / `stop`，事件经 `tokio::sync::mpsc` 投递，`Drop` 自动停止 |
| `UbusError` | `Io` / `Timeout` / `Status` / `NotFound` / `Invalid` / `Closed`，`is_transport_error()` 判定是否重连 |
| `Backoff` | 指数退避（默认 100 ms → 2 s） |

**实现要点**：

1. **选型**：纯 Rust `ubus` crate 0.99（BSD-2-Clause，无 C 依赖），经 `[target.'cfg(target_os = "linux")'.dependencies]` 引入。Windows 宿主不编译该模块，本地测试基线不受影响；许可证已在 `deny.toml` 白名单内。
2. **socket 路径**：`MT5700_UBUS_SOCKET` 环境变量 > 存在的 `/var/run/ubus/ubus.sock` 或 `/var/run/ubus.sock` > 默认前者。握手阶段设 5 s 超时，避免 ubusd 不响应时永久阻塞。
3. **异步封装**：同步连接放在 `ubus-worker` 线程，业务侧 `await` 一个 oneshot 应答；工作线程空闲 30 s 退出循环；`Drop` / `shutdown` 发送停止消息并 join，不留悬挂任务。
4. **重连策略**：IO 或超时错误只丢弃连接，**下一次**请求按退避重连（最多 3 次）；已发出的请求不重放，避免 netifd 配置、fw4 reload 这类非幂等动作被执行两次。
5. **事件监听**：独立线程跑 `listen_events`，断连自动重连；控制流是连接 socket 的 `try_clone`，`Drop` 对其 `shutdown` 唤醒阻塞读。注册控制流与复查停止标志放在同一临界区，修掉了「停止信号早于注册」时 join 永久阻塞的问题。
6. **错误映射**：`UbusStatus::NOT_FOUND` 映射为 `UbusError::NotFound`；实现 `From<UbusError> for String`，业务模块可继续用 `Result<_, String>`。

**验证证据**：

- Linux（WSL）`cargo test --locked`：**451 通过 / 2 ignored**（基线 446，+5）；`cargo clippy --all-targets -- -D warnings` 零告警。
- Windows：`cargo test --locked` **425 通过 / 2 ignored**（模块 Linux-only，不参与编译）；clippy 零告警。
- 新增 5 项测试，假 ubusd 走真实 wire 协议（HELLO / LOOKUP / INVOKE / ADD_OBJECT / SUBSCRIBE / 事件 INVOKE）：
  - 调用往返并解析出 `{"up":true}`；
  - 服务端关闭连接后，下一次调用自动重连成功；
  - `NOT_FOUND` 正确映射；
  - 工作线程在无 ubusd 时报错并在 3 s 内 join 退出（无泄漏）；
  - 收到 `interface.up` 事件，且阻塞读中的监听线程能被 `stop` 立即唤醒。
- 排障记录：首版事件测试在 `stop` 早于监听线程注册控制流时会永久 join；改为「注册控制流与复查停止标志同临界区」，并让测试先收到真实事件再停止。
- `Cargo.lock` 仅新增 `ubus 0.99.0`（`serde` / `serde_json` / `thiserror` 原本已在依赖图中）。
- Linux mock e2e **41/41**；`node tests/static-check.js` 5 项全过；全部 `tests/*-test.js` 通过。

**后续**：Task 7 注册 `mt5700d` ubus 对象后，在实机用 `ubus list` / `ubus call` 验证与 ImmortalWrt ubusd 的 wire 协议互通（§13.4 遗留项）。

### 14.5 Task 7：后端注册 ubus 对象（已完成后端侧，2026-12-04）

新增 `src/rust/src/ubus_rpc.rs`（仅 Linux），把现有 `RpcServer` 暴露为 ubus 对象 `mt5700d`。

**对象与方法**：

- 覆盖 rpcd `mt5700` 的 15 个既有方法：`at` / `batch` / `sms` / `events` / `notify_test` / `qq_bind_status` / `qq_qr_start` / `qq_qr_poll` / `qq_qr_cancel` / `qq_menu` / `netrate` / `usage` / `usage_ctl` / `usb` / `logs`，另提供 `task_status` / `task_cancel` / `task_list`。
- `RPC_METHODS` 的参数策略逐项对应 `mt5700.uc` 的 `args` 声明，并额外接受 `auth_key`。未声明字段会被 libubus 的 JSON 编码器跳过，后续新增参数必须同步该表。
- `RpcServer` 拆出 `authorize` / `handle_method`；新增 Linux-only `dispatch_call` 返回 `result` 或 `RpcCallError`。TCP JSON-RPC 信封与错误码保持原样，唯一例外是 `at` / `batch` 的 IMEI 写入拒绝：由旧的 JSON-RPC `error` 信封改为 `result.success=false + cause`（`imei-invalid` / `imei-unchanged`），与其它业务失败形状一致；前端 `Ui.atErrorText` 读 `result.error`，已兼容。
- 后端新增原生 `batch`（最多 32 条，顺序执行，逐条复用 IMEI 校验与 AT 队列）与 `usb`（sysfs 扫描，`spawn_blocking`），不再依赖 ucode 实现。

**线程与可靠性**：

1. `ubus-rpc` 线程负责 socket 收发；INVOKE 解码为自有 `OwnedRequest` 后立即投递 Tokio，业务并发执行，长 AT/短信事务不阻塞其它调用与 PING。
2. 完成结果经 mpsc 回到该线程，由同一连接回 DATA + STATUS。连接代次 `generation` 在重连时递增，旧连接的迟到应答直接丢弃，避免无效序号写到新连接。
3. `poll` 每 200 ms 检查 ctx/停止标志，`Drop` 至多等待一个轮询周期后 join；ubusd 不可达只记日志并按 200 ms–5 s 退避重试，不影响 TCP 与其它后台任务。
4. 业务/参数/认证错误统一回 STATUS(OK) + `{success:false,cause:"backend-error",code,error}` DATA。原因：libubus/ucode 在非零 STATUS 下可能不返回 DATA，会丢掉最关键的中文错误文本。认证仍在每次调用时强制校验，并未因 STATUS(OK) 放松。

**兼容决策**（spec §8 已更新）：对象名 `mt5700d`；8765 TCP 在 Task 15 完成 ucode/前端切换前继续保留；Task 15 回归通过后再移除监听与相关配置。

**验证证据**：

- Windows `cargo test --locked` **425 通过 / 2 ignored**；Linux **455 通过 / 2 ignored**；双端 clippy 零告警。
- mock-modem e2e **41/41**，证明 TCP 通道与 `at` 重构无回归。
- **真实 ubusd**（WSL 编译上游 `openwrt/libubox` + `openwrt/ubus`，root uid + 独立 socket）：
  - `ubus -v list mt5700d` 列出全部 18 个方法及参数类型；
  - 完整后端下 `events` / `task_list` / `usage` 调用成功，返回结构与 TCP result 一致；
  - 错误密钥返回 `success:false`、`code:-32001`、`error:"认证失败"`；
  - 杀死 ubusd 并重启后，后端自动重连、重新注册，20 s 内 `events` 调用恢复。
- 协议层另有假 ubusd 测试覆盖 ADD_OBJECT、INVOKE、参数嵌套编解码、DATA/STATUS 回包与方法表完整性。

**遗留**：ucode-mod-ubus 的实际调用与 LuCI 前端全量回归在 Task 15 进行；ImmortalWrt 实机 ubusd 版本差异留到 Task 19 实机回归最终确认。

### 14.6 Task 8：网络原生模块（代码与等价环境验证完成，实机对照待 Task 19）

新增：

- `src/rust/src/system/network.rs`：跨平台 UCI 文本/接口顺序、WAN/LAN 区域归属、`@` 别名、USB 网卡与 sysfs 计数器、netifd 地址 JSON 判定。提供 `iface_device_name`（单层别名 + USB 回退）、`resolve_ifaces`、`direct_ifaces_for_device`（`modem_direct_ifaces`）、`alias_ifaces_of`、`dns_direct_ifaces`、`iface_in_wan_zone` 与 `load_interface_context`。
- `src/rust/src/system/route.rs`（Linux-only）：直接使用 `NETLINK_ROUTE` 与稳定的 `ifinfomsg` / `ifaddrmsg` / `rtmsg` ABI 做只读 dump 和多播事件订阅；不发 `RTM_NEW/SET/DEL`，不绕过 netifd 修改状态。提供 `NetworkSnapshot::{query,query_async}`、`default_route` / `default_route_in_table`、`RouteEventMonitor`，以及经 ubus 的 `netifd_interface_has_address`。
- `usage.rs` 删除重复的 UCI/zone/别名/USB/sysfs 实现，改为复用 `system::network`；原有 WAN 选口优先级、LAN 排除与计数器归零处理不变。

**关键决策与失败修正**：

1. 初版使用 `netlink-packet-route` 整包解析，在当前 5.15 宿主上被新内核 `IFLA_DEVLINK_PORT` 的长度变化触发“整条 link 消息解析失败”。改为只解析本任务需要的固定头与 NLA，未知/异常属性按长度跳过；不会因无关新属性丢失接口名、flags、MTU、地址或路由。
2. `RTM_GET*` dump 的对象以对应 `RTM_NEW*` 返回，消息过滤已按此修正；dump 序号、`NLM_F_DUMP_INTR`、`NLMSG_DONE/ERROR` 均校验，被并发修改打断时最多重试 2 次。
3. 默认路由的 `default_route` 明确限定 main 表（254），其他策略表用 `default_route_in_table`；支持省略 RTA_DST 的 `::/0` 与多路径 nexthop。
4. netifd 地址判断严格对齐原 Shell：只接受 `ipv4-address` / `ipv6-address` 数组中的对象元素，不以 `up=true` 或字符串/ null 代替；ubus `NOT_FOUND` 映射为“接口不存在、无地址”，超时/传输/JSON 错误仍返回失败，避免把 IPC 故障误报为未取址。
5. 事件流不声称“零丢失”：netlink 无续传游标。`ENOBUFS`、`NLMSG_OVERRUN`、解析缺口、socket 重连和消费者队列满都会产生 `Resync`，由调用方全量查询。队列上限 64；socket 失效后按 100 ms–5 s 退避重建；`poll` 每 200 ms 检查停止标志，`Drop` join。
6. UCI 直接读取沿用 `show_text`，确保匿名 firewall zone 与 `@interface[N]` 键和 `interface_names_in_order` 使用同一套名称；设备名用于 sysfs 前拒绝 `/`、NUL、`.`、`..`，UCI 逻辑接口名仍限制为 `[A-Za-z0-9_]`。
7. 仅新增 `netlink-sys 0.9.0`（MIT），传递依赖 `bytes` / `log` / `libc` 均已在图中；未引入第二套异步 executor，也不链接 `libnl` / `libmnl` / `libuci` / `libubus`。

**验证证据（2026-12-04，当前 Linux 容器 + Windows GNU/Wine）**：

- Linux：`cargo test --locked -- --skip atomic_write_preserves_target_on_permission_error` **495 passed / 0 failed / 2 ignored / 1 filtered**。被过滤的既有权限测试在 root 下会因 `CAP_DAC_OVERRIDE` 使只读目录仍可写；同一测试以 `nobody`（uid 65534）单独运行 **1 passed**。这不是本次网络改动引入的失败，也未通过删除/弱化断言处理。
- Windows：`x86_64-pc-windows-gnu` 测试二进制经 Wine 实际运行 **449 passed / 0 failed / 2 ignored**；`cargo clippy --target x86_64-pc-windows-gnu --all-targets -D warnings` 零告警。Linux clippy 同样零告警。
- 实时 rtnetlink 对照：当前宿主返回 `lo` / `eth0`、IPv4 地址与默认路由；`realtime_matches_ip_json_when_ip_is_available` 与 `ip -j address`、`ip -j route show table main` / `ip -6 -j route show table main` 比较接口数、ifindex/name、MTU、UP/LOWER_UP、地址/前缀、默认路由存在性、gateway 与 device，全部通过。当前宿主无 IPv6 默认路由；IPv6 `::/0`、未知 NLA 与多路径由构造二进制报文测试覆盖。
- 假 ubusd 按真实 wire 协议验证 netifd 地址对象、`NOT_FOUND` 与非法接口名；事件监听验证初始 `Resync` 与停止 join。
- `cargo deny --config ../../deny.toml check licenses sources bans`：**licenses ok / sources ok / bans ok**（仅有既存的未遇许可证白名单 warning）。
- mock-modem e2e **41/41**；`tests/static-check.js` 5 项、i18n 与全部 `tests/*-test.js` 通过；改动文件 LF=100%、CRLF/loneCR/NUL 均为 0。

**未关闭验收**：尚未在 ImmortalWrt/OpenWrt 实机上对照 `ubus call network.device status`、`ubus call network.interface.<iface> status`、v4/v6 默认路由及 USB 模组网口。当前只有等价 Linux 内核与假 ubusd 证据，因此 Task 8 在任务表中保持 `in_progress`，实机对照归入 Task 19；Task 9 可以复用这些 API，但不得把实机项描述为已完成。

### 14.7 分支全量审查与修复（2026-12-04）

对 `feat/rust-native-migration` 相对 `main` 的 11 个提交做了逐模块审查（UCI / ubus / 网络路由 / 调用点 / 构建门禁），并按审查结论完成修复。审查基线提醒：UCI 的 `flock` 与权限保留、blob 深度上限等此前只存在于工作区，本轮才随提交固化。

**UCI（`system/uci.rs`、`system/filesystem.rs`）**

1. `commit` 不再硬编码 `chmod 0644`，改由 `atomic_write` 保留目标原权限位；qqqr 扫码后收紧到 0600 的配置文件不会再被下一次提交放宽。`atomic_write` 的 `write_all`/rename 失败都会清理临时文件。
2. `commit`/`filter_delta`/`append_delta` 全程对正文与增量文件持 `flock`；`filter_delta` 的锁覆盖「读-过滤-重写」，修掉并发追加被覆盖的 TOCTOU。非 unix 平台是不持锁的占位实现。
3. `set pkg.sec.opt=` 空值按 libuci 语义等价删除；对不存在段设选项改为报错，新建段必须走 `add_section`（同名同类型幂等，异类型报错）。
4. 段/选项名按 `uci_validate_str` 限定 `[A-Za-z0-9_]`；CRLF 文件按空白正常解析。
5. 重名段与 libuci 一致：同类型合并、异类型报错（不再一律拒读）。
6. 增量目录按 `0700` 创建（提交前暂存可能含 AppSecret 的原始值）；解析失败的半行增量直接丢弃并继续，不再让整包不可读；`revert` 支持 `@type[N]`（先解析内部名再过滤）。
7. 已知与 libuci 的剩余差异：`commit` 直接删除增量文件（libuci 截断到 0）；两者对外可观察效果相同。

**ubus（`system/ubus.rs`）**

8. `blob_params` 反序列化前做深度预算扫描，超过 32 层直接拒绝，避免恶意嵌套在解析线程栈溢出；步进复用 crate 的 `tag.size()+align_padding`，`size>=4` 由 `BlobTag::is_valid` 保证，不会空转。
9. `wait_readable` 先判 `POLLIN` 再判挂断，对端 FIN 后缓冲区里剩余的完整帧不再被丢弃。
10. `session_id` / `ttl_ms` / `since` 由 `INT32` 改为 `INT64`，避免长期运行超过 2³¹ 时被截断（ucode 通道需按 INT64 编码）。

**路由（`system/route.rs`）**

11. 事件数据报解析抽成纯函数：尾部残缺（<16 字节）与无效包长都置 `Resync`；`blackhole`/`throw` 等无 `RTA_OIF` 的合法路由事件以 `index=0` 上抛，不再静默丢弃；link/addr 的 `index=0` 仍视为解析异常丢弃。
12. 事件循环的 64 KiB 接收缓冲改为整场复用；`Drop`/`shutdown` 用 `let _ = join.join()`，线程 panic 不再在 `Drop` 中二次 panic。

**调用点与配置**

13. `qqqr::harden_config_permissions` 不再 fork `chmod`/硬编码 `/etc/config`，改为按 `MT5700_UCI_DIR` 解析实际配置根并在 `spawn_blocking` 中调用 `system::filesystem::chmod`；`qqbind::run_cmd`/`redact_args` 随之删除（已无调用点）。
14. `rpcd` ACL 新增 `mt5700d`：read 段列全 18 个方法，write 段列 11 个写方法。Task 15 切换 ucode 前，rpcd 会话已可发现并调用该对象；对象内部的 `auth_key` 校验不变。

**测试与夹具**

15. 新增 UCI 用例：权限保留、增量目录 0700、空值删除、缺失段拒绝、`add_section` 幂等/冲突、CRLF、重名合并/冲突、非法名、`@type[N]` revert、半行增量容错；ubus 新增深度上限与 `since/session_id` 类型用例；route 新增残包/无效长度/no-OIF 事件用例；network 新增 `device=''` 回退 `ifname` 与 `key=''` 解析用例。
16. `tests/mock-modem/mock-uci` 删除已失效的 PATH 回退与时区分支（后端不再 fork `uci`）；`run-e2e.sh` 的夹具转换支持列表值（多值写成 `list` 行），避免静默截成标量。

**本轮验证（2026-12-04）**：Linux `495 passed / 2 ignored`（`nobody` 下权限用例 1 passed）、Windows/Wine `449 passed / 2 ignored`、双端 clippy 零告警、`cargo deny` licenses/sources/bans ok、`static-check` 5 项、31 个 Node 测试、shellcheck error 级、mock e2e **41/41** 全部通过。OpenWrt 实机项仍归 Task 19。

### 14.8 第二轮全量审查与修复（2026-12-08）

对 `24ab171` 之后相对 `main` 的全部变更做了第二次逐模块审查，把上一轮留下的阻断项与观察项全部收敛。**本节修正了 §14.7 第 1、7 条的做法**（`atomic_write` 保留权限、删除增量文件），原因见下；历史记录保留不改，便于追溯。

**P1：UCI 并发协议（阻断合入）**

1. `commit` 原先用 `atomic_write`（临时文件 + `rename`）替换配置文件，而 `flock` 挂在旧 inode 上：等待锁的一方锁旧 inode、读写按路径落到新 inode，与真实 `uci` / LuCI 不再互斥，可能互相吞掉改动。改为 `filesystem::write_in_place` 在锁保护的原 inode 上写回，失败时用读到的原文回滚；权限位天然保留（`commit_preserves_file_mode` 仍通过）。增量文件改为 `truncate_in_place` 截断到 0（与 libuci `ftruncate` 一致），不再删除——删除会让其它进程已打开的锁 fd 指向 unlinked inode。`filter_delta` 同样改为锁内原地重写/截断。`AGENTS.md` 已固化该约束。
2. 新增 `concurrent_commits_keep_both_changes`（双线程并发 set + commit，两个改动都必须保留）与 `commit_failure_rolls_back_original_text`（不允许出现半写文件）。单测里两处「增量文件应被删除」断言改为「应被截断为空」。

**P1：ubus 通道缺少旧通道的保护**

3. 旧 TCP 通道靠 ucode 的 `rpcGate` 提供 12s / 18s / 50s 硬超时、端口预检与 15s 熔断；直连 `mt5700d` 对象时这些全被绕过。`ubus_rpc::dispatch` 新增：在途上限 32（原子计数 + RAII 名额，满时立即回结构化错误而非排队堆积）、按方法对齐 ucode 的超时预算（普通 12s / `batch` 18s / `sms` 50s，超时只丢弃应答不重放非幂等 AT）、`MAX_BLOB_BYTES = 256 KiB` 参数上限（`recv_request` 复制前就拒绝，`blob_params` 二次校验）。长耗时扫频仍应走 `task_*` 异步接口。
4. `main.rs` 关闭流程的 `join` 改到 `spawn_blocking`，不再在 Tokio 工作线程上同步阻塞最多数百毫秒。

**P1：RPC 契约形状**

5. IMEI 写入拒绝从 JSON-RPC `error` 信封改为业务 `result` 后，单条 `at` 与批量 `batch` 的字段不一致（单条缺 `code`）。抽出 `imei_reject_result`，两条路径统一给出 `success=false / cause / code / error`；前端 `rpc.js` 读 `cause`/`error`/`success`，多出的 `code` 被忽略，无回归。新增形状一致性单测。

**P2 / P3：可观测性、夹具与工程一致性**

6. `usage::uci_show` 不再把 `show_text` 的失败完全吞掉：纯 Rust 解析器遇到未覆盖的 `network`/`firewall` 语法会整包报错，静默降级会让流量统计凭空消失且零日志；改为只记一次节流 debug（常驻采样循环每秒调用）。
7. ubus 连续重连失败日志降噪：首次 warn、后续 debug、恢复后复位；补 `FailureLog` 单测。
8. `revert("pkg.@type[N].opt")` 在段不存在时改为明确报错，不再「撤销成功但增量还在」；补回归单测。删除 `run_cmd/redact_args` 时丢失的 AppSecret 脱敏约束，补到 `set_errors_never_leak_secret_value`。
9. USB 扫描按设备名排序对齐 ucode `usbCall` 的 shell glob，抽出可跨平台单测的 `scan_usb_module_at`，补 2 个用例；多 USB 外设时两条通道不再随机返回不同产品名。
10. `run-e2e.sh` 补 `$UCI_ROOT/system` 时区夹具（`CST-8`）：旧 `mock-uci` 的 `-q get system.@system[0].timezone` 分支在改为原生读盘后失效，e2e 一直回退到宿主 libc 时区而不自知。
11. `ensure_savedir` 不再在每次 `append_delta` 时重复 `create_dir_all` + `chmod`；只在 `Uci::open/new` 初始化一次。生产默认 `/tmp/.uci` 是共享目录，初始化失败不阻断只读访问（写入会在锁文件上明确报错），覆盖目录（e2e/单测）仍严格返回错误。
12. `check_blob_depth` 增加「步进为 0 直接拒绝」保护，避免上游 blob 布局变化导致死循环；`ubus` / `netlink-sys` 在 `Cargo.toml` 精确锁定到许可证审计过的 `0.99.0` / `0.9.0`，升级前必须重核深度扫描步进公式与 `BlobTag::size()` 语义。
13. `build-openwrt.yml` 的 Rust 版本改为读取 `rust-toolchain.toml`（与 `checks.yml`、`scripts/sdk-build.sh` 单一来源一致）。

**文档性结论（不改代码，避免误读）**

- `config.rs::uci_values` 现在只取标量、跳过列表值：当前 `/etc/config/mt5700d` 全部为 `option`，无 `list`；这是**前提**，若将来引入列表配置项必须同步改读取逻辑。
- 后端 `batch` 是「一次顺序执行 N 条 AT」，ucode `batch` 是「一次投递 N 条 `at` 请求」，超时/部分到达语义不同；Task 15 接线时必须以 ucode 现有返回形状为准。
- `parse_config` 只覆盖 libuci `file.c` 语法的子集（`config`/`option`/`list`/`package` 头、单双引号、注释、`;` 多语句、CRLF）；遇到未覆盖语法会整包报错，已由第 6 条保证可观测，新增配置语法前必须补解析用例。
- ACL 的 `read.ubus` 是**方法白名单**而非「只读权限」：既有 `mt5700` 对象同样把 `at`/`sms`/`usage_ctl` 列在 read 段。新增 `mt5700d` 对象不扩大会话攻击面，但目前绕过 ucode 熔断；第 3 条已补服务端限流/超时，Task 15 切换前仍建议显式配置 `websocket_auth_key`。**不要**为了「收紧」把写方法挪进 write 段，那会让 ubus 调用直接失败。
- `system/route.rs` 与 `network.rs` 的高级 API 仍无业务调用点（Task 8/9/11 未接线），实机对照归 Task 19，不得描述为已验证。

**仍未关闭（需决策，不是代码缺陷）**：是否让未接线的 `mt5700d` 对象随本分支进入 `main`、TCP 8765 通道的去留（spec 开放问题 5）、Task 15 ucode 切换与 Task 19 实机回归。本轮**不**擅自改 ucode 主通道：那会替换当前稳定链路且无实机验证，属于迁移任务而非缺陷修复。

**验证**：本地 `node tests/static-check.js` 5 项、31 个 Node 测试、`git diff --check`、`sh -n` 全部通过。`Checks` 工作流以 `workflow_dispatch` 在 `c3eb872` 上手动触发（run `48020638317`），4 个作业全部 success：Rust 单元测试（`cargo test --locked` + `cargo clippy --all-targets -- -D warnings`）、静态检查与单元测试、mock 模组端到端、第三方依赖许可证审计（`cargo deny` licenses/sources/bans）；`Gitleaks` 推送扫描同样通过。注意 `checks.yml` 的 push 触发仅限 `main`，该特性分支的每次推送都需手动 dispatch 才会跑完整门禁。

### 14.9 修复轮推送与第三轮复验（2026-12-09）

**推送**：CHANGELOG「未发布」2026-12-08 行所载的逐模块审查修复（在 §14.8 第二轮 `c3eb872`/`677bf78` 之上的又一轮，共 39 文件 +2429/−389），经用户确认通过 GitHub Git Data API（blobs→tree→commit→ref，**非强制**）推送到 `feat/rust-native-migration`：提交 `9e42af0e43e78e4b3d566a7c6a1c209e2c192ba1`，父 `677bf78`，树 `856a5e9`，作者署名 LianXia233 保留。远程头已独立 GET 复核 == 新提交。推送所用临时令牌用后已删除。

**复验（本机 Windows 宿主实测，非引用历史记录）**：

- `cargo test --locked`：**482 passed / 0 failed / 2 ignored**（14.34s）。
- `cargo clippy --all-targets --locked -- -D warnings`：**0 告警 / 0 错误**。
- node 全套 42 文件：**42 PASS / 0 FAIL**。
- 硬指标 grep：Rust 侧 `Command::new("uci")` = **0**；`Cargo.toml` 无 libuci（`ubus = "=0.99.0"` / `netlink-sys = "=0.9.0"`）；`RPC_METHODS` **18 方法**（at/batch/sms/events/notify_test/qq_bind_status/qq_qr_start/qq_qr_poll/qq_qr_cancel/qq_menu/netrate/usage/usage_ctl/logs/usb = 15，+ task_status/task_cancel/task_list），`session_id/ttl_ms/since` 为 **INT64**；`mt5700.uc` 仍 **6 处 `popen`**（nc×1 / uci×2 / sh×3，Task 15 未切）；生产侧外部命令仅 `ip`×2 且均在 `#[test]` 差分对照内（**生产实为零**）；`SystemTime::now()` 仅在豁免文件 localtime.rs / nettime.rs。
- 逐任务落点：Task 1–8 源码齐全（`system/{filesystem,process,logging,uci,ubus,network,route}.rs`、`ubus_rpc.rs` 注册 `mt5700d`、`run-e2e.sh` 用 `MT5700_UCI_DIR` 且 uci 符号链接已删、mock-uci 仅做夹具源）；待办反向印证——`uevent.rs`/`firewall.rs` **不存在**（Task 9/10）、init.d 仍 **49 函数 / 1697 行**（Task 11）、`on-uplink.sh`/`migrate-legacy.sh` 仍在 `usr/libexec`（Task 13）。

**覆盖边界（诚实标注，不冒充已验）**：本机仅装 `x86_64-pc-windows-gnu` target，`system/mod.rs` 将 `process/route/ubus` 门控为 `cfg(target_os = "linux")`、`ubus_rpc.rs` 同理。故 482 为 **Windows 口径**，覆盖 uci/filesystem/logging/network 纯逻辑 + 业务模块 + 审查回归测试，**不含 Task 6/7 的 ubus 与 Task 8 的 rtnetlink 运行时**——这些仅做静态源码核对。文档记载的 Linux 测试计数（451/496 等）、真实 ubusd 端到端（WSL 自编译）、OpenWrt 实机对照、与真实 `uci` CLI 逐字节差分、mock-modem e2e 41/41 本次**均未复跑**（无相应环境）。未擅自安装 musl target 做交叉编译（完整交叉编译属 Task 18）。

**结论**：本机可验范围内文档声称与代码实际全部吻合；迁移进度不变（Task 1–7 completed、Task 8 in_progress、Task 9–20 pending）。前端主通道（Task 15）与 init.d 业务大头（Task 11）仍未动。本轮为**验证与文档记录，不改任何代码**。

### 14.10 Task 9：USB/串口 uevent 与 by-id 设备管理（2026-12-10）

**代码落点**

1. `src/rust/src/system/serial.rs`（新）：统一 USB 串口扫描与 `/dev/serial/by-id` 维护。命名规则逐字段对齐 init.d `sync_serial_by_id`：`usb-<idVendor>:<idProduct>-if<bInterfaceProtocol 两位小写十六进制>[-<清洗后的 iSerial>][-n<N>]`。保留 Shell 侧全部易错语义：协议号按**已是十六进制的文本**归一化（避免十进制换算与 busybox `tr '[:space:]'` 误删 `c/e` 的坑）、纯点号 iSerial 作废、`[A-Za-z0-9._-]` 之外统一替换为 `_`、首尾 `_` 修剪、48 字符截断、根集线器 `1d6b` 跳过、`/dev` 无任何 `ttyUSB*/ttyACM*` 时只清理 `usb-*` 断链且不创建目录。
2. `src/rust/src/system/uevent.rs`（新，Linux-only）：`NETLINK_KOBJECT_UEVENT` 多播监听。`Uevent::parse` 覆盖 `action@devpath\0KEY=VALUE` 格式（值内允许 `=`），`is_serial_relevant` 覆盖 `usb`/`usb-serial`/`tty` 子系统与 `ttyUSB*/ttyACM*` 节点；监听线程自带 200ms 停止轮询、断连指数退避重连、`ENOBUFS`/重连/消费队列满/连续畸形报文统一上抛 `Resync`；监听层 1s/256 条去重。单条事件装箱避免枚举过大。
3. `src/rust/src/serialwatch.rs`（新）：启动全量扫描 → 订阅 uevent → 800ms 事件去抖 → 同步；`Resync` 立即全量扫描；30s 周期补偿扫描兜底；两次同步最小间隔 2s；监听失败时降级为纯周期扫描并每 5 分钟重试拉起；同步动作全部 `spawn_blocking`，稳态只在链接集合变化时输出 info，避免刷 syslog。
4. `serialdetect.rs`：`resolve_tty_name`、接口名/协议号解析与 `BY_ID_DIR` 收敛到 `system::serial`，AT 口打分逻辑不变。
5. `main.rs`：Linux 下新增 `serialwatch` 后台任务并纳入 5s 优雅收尾列表。

**与 Shell 的行为差异（刻意且更稳）**：`sync_serial_by_id` 是「先删除全部 usb-* 再重建」，本实现先计算目标集合，只删除不在集合内的 `usb-*` 链接，再逐个替换目标链接。最终链接集合与命名完全一致，但运行期没有「链接整批消失」的毫秒级窗口，自动探测不会在窗口里误回退到裸 `ttyUSB*`。

**验证（本机 Linux 宿主实测）**

- `cargo test --locked`：**550 passed / 0 failed / 2 ignored**（基线 535，新增 15 项 serial/uevent 用例，含命名、协议号归一化、iSerial 清洗、撞名 `-n2`、陈旧链接清理、有无串口边界、事件解析/过滤/去重）。
- `cargo clippy --all-targets --locked -- -D warnings`：零告警。
- `node tests/static-check.js` 5 项通过；34 个纯 Node 测试全部通过。
- `sh tests/mock-modem/run-e2e.sh`：本机 38/41；另在 `HEAD` 干净 worktree 复跑同为 38/41，且失败项完全相同（3 个短信 `+CMGS` 时序用例，宿主调度抖动），**不是本次改动引入的回归**。

**未验证（不在本机声明为已验）**：真实模组启动后 `ls -la /dev/serial/by-id` 与 init.d 输出逐链接对照；实际拔插 USB、事件丢失注入、OpenWrt BusyBox 1.38 环境；非 root 下 uevent 订阅失败后的降级/重试路径。上述全部归 Task 19 实机回归。Task 9 在任务表中保持 `in_progress`，不提前记为 completed。

### 14.11 Task 10：防火墙模块与匿名段写入（2026-12-10）

**代码落点**

1. `src/rust/src/system/firewall.rs`（新，Linux-only）：只操作 `firewall` UCI 配置包，经 ubus 调 `firewall.reload`，不直接写 nftables。
   - `find_uplink_zone` 三级判定照抄 `fw_find_uplink_zone`：名字 `wan` 优先；否则 `masq=1` 且 `network` 列表含 `wan|wan6|wwan|wwan6|pppoe*|lte*|rmnet*|usb*`；最后退到任意 `masq=1`。
   - `ensure_uplink_zone` 对齐 `ensure_firewall_zone`：无区时补建匿名 `lan`（input/output/forward=ACCEPT，`network.lan` 存在时写标量 `network='lan'`）与匿名 `wan`（input=REJECT、output=ACCEPT、forward=DROP、masq=1、mtu_fix=1），先 commit 再补 `lan → wan` forwarding；已存在区只追加接口，`masq != 1` 时只置 `masq_off` 警告，不改写。
   - `zone_add_iface` 先查 `network.<iface>` 是否存在，再查区域 `network` 列表是否已含该接口；两个条件任一不满足都不写，空接口名同样跳过（`IFACE_6G=''` 场景）。
   - `apply_rules` 对齐 `apply_firewall_rules`：先按 `RULE_NAMES` 清理，再按开关创建 `at_rpc_wan_allow`（仅 `src=lan`，不写 `dest/dest_ip`）、`at_module_wan_allow|block`、`at_module_restrict`；字段与顺序逐字照抄，最后 commit。
   - `reload_via_ubus` 经 `UbusClient::call_with_timeout("firewall","reload",None,10s)`；失败返回明确错误，`apply_startup` 只记警告、不把它当致命错误（对齐脚本 `|| true`）。
   - `apply_startup` / `cleanup_and_reload` 是 Task 11 可直接接线的组合入口。
2. `src/rust/src/system/uci.rs`：新增 `Uci::add_anonymous(package, type)`。等价 `uci add`：按当前段数 +1 生成 libuci 同款 `cfg<两位十六进制序号><四位类型哈希>` 名；增量写 `+pkg.cfgXXXX=type`；导出正文不写段名，`show` 显示 `@type[N]`；名字按追加位置生成，真实 `uci` 后续读写同一增量文件时不会错位。同名冲突时向后递增兜底（仅防御被外部写坏的配置）。

**与脚本的差异（刻意）**

- 脚本用 `uci show | sed 's/^\(firewall\.@zone\[[0-9]*\]\)=zone$/\1/p'` 枚举区域，只认匿名段；具名 `zone 'lan'` 会被漏掉，`fw_has_zone lan` 返回假并再建一个匿名 `lan`，fw4 会因同名区域拒绝加载。本实现按段类型遍历，具名/匿名都覆盖；标准 OpenWrt 配置下与脚本输出一致，异常配置下更安全。
- 任务文档写的 `fw_find_wan_zone_index`/`fw_ensure_zone_member`/`fw_reorder_zone_members`/`fw_del_iface` 在当前 init.d 中不存在（历史版本函数）。现行脚本没有删除/重排成员的调用点，故未发明破坏性 API；成员语义保持「只追加、不改既有区域定义」。

**验证（本机 Linux 宿主实测）**

- `cargo test --locked`：**560 passed / 0 failed / 2 ignored**（Task 9 基线 550，新增 10 项：匿名段写入 1 项、防火墙 9 项）。防火墙用例覆盖区域优先级四级、空 firewall 建区后的 `uci show` 逐行对照与落盘匿名性、已有区域只补缺失接口且二次调用零改动、`masq=0` 只警告不改写、接口不在 `network` 包时跳过、旧规则清理与三类规则字段、默认开关只建 block 规则、`config_get_bool` 真假集合、假 ubusd 校验 `firewall.reload` 的 LOOKUP/INVOKE 方法名与空对象应答。
- `cargo clippy --all-targets --locked -- -D warnings`：零告警。
- `node tests/static-check.js` 5 项通过；34 个纯 Node 测试全部通过。
- `sh tests/mock-modem/run-e2e.sh`：本机 38/41，失败项与 Task 9 完全相同的 3 个短信 `+CMGS` 时序用例（本次未改 AT/短信路径）。

**未验证（归 Task 19 实机）**：真实 fw4 是否注册并成功执行 `firewall.reload`；`uci show firewall` 与 init.d 逐字节对照；fw4 对生成规则的编译/加载结果（含 `src='*'`、`dest='*'` 的接受度）；具名区域场景下 fw4 的实际行为。本机无 ubusd/fw4，假 ubusd 只证明客户端协议与方法名正确，不等于 fw4 语义已验证。Task 10 保持 `in_progress`。

### 14.12 Task 11：init.d 业务逻辑迁移（2026-12-10）

**结论**：`root/etc/init.d/mt5700d` 的业务函数体已清空，只保留 procd 生命周期与八个后端 CLI 转发；串口绑定、承载接口、默认 DNS、防火墙、拨号协同全部由 Rust 后端执行。本机等价环境验证完成，实机冷启动与 `service start/stop/reload` 回归归 Task 19。

**代码落点**

1. `src/rust/src/system/process.rs`：新增 `kill_by_exe`。按 `/proc/<pid>/exe` 精确匹配（读取时去掉 ` (deleted)` 后缀），排除当前进程；对应 `--kill-old` CLI，并在同一动作里清理旧 `at-server.py`。Shell 侧已删除 `kill_prog_processes` 的整段 `/proc` 遍历。
2. `src/rust/src/system/usbserial.rs`（新）：`bind_modem_serial_at` 扫 `sys/bus/usb/devices/*/idVendor|idProduct`，只固定 VID `3466`、PID 透传；按 `option/option1/generic` 顺序写 `new_id`，每次等待 `ttyUSB*/ttyACM*`；模块加载用同步 `Command::new("modprobe")`，整段在 `spawn_blocking` 内，模块加载无内核等价写接口。
3. `src/rust/src/modemif.rs`（新）：接口设置读取、接口解析、v4/v6 创建、`auto=1`、proto 校验、区域登记与 18×10s 的 `has_address`/`ifup` 预算。`UbusIfaceOps` 复用 `system::route::netifd_interface_has_address`（NotFound 视为无地址）与 `network.interface.<iface>.up`。
4. `src/rust/src/dns.rs`（新）：DNS 目标解析复用 `network::dns_direct_ifaces` 与别名/区域判定；写入按结构化列表比较，幂等；`dial_has_ipv6` 移植 `AT+CGPADDR`/`AT+CGDCONT?` 解析，`Unknown` 时调用方必须保持现状。
5. `src/rust/src/uplink.rs`（新）：目录锁（`create_dir` 原子性、120s 陈锁按 ts=0 处理、Drop 递归删除）、`on_uplink`/`on_downlink`/`ensure_interfaces`/`reload_if_changed`。`on_uplink` 对 DNS 改动且已有地址的接口补一次 ifup，模拟 Shell 的 `apply_dns_restart`；`on_downlink` 只清 v6。
6. `src/rust/src/poststart.rs`（新）：把八个动作串成同步入口；`post_start` 先串口绑定、再 by-id、再接口、最后规则并 reload（规则失败不致命，与 Shell `|| true` 一致）。`--on-uplink` 缺省参数时连后端 ubus `mt5700d.at` 判定 IPv6；连接失败返回 `Unknown`，不清 v6。
7. `src/main.rs`：CLI 动作在创建服务运行时之前拦截，初始化插件日志后 `spawn_blocking` 执行业务；动作名只认白名单，未知参数不会被误当服务参数。
8. `root/etc/init.d/mt5700d`：1697 → 约 150 行。保留 `START/STOP`、`USE_PROCD`、`EXTRA_COMMANDS`（含同名陷阱说明）、procd 实例、TZ 注入、`ensure_enabled`、启停/重载顺序；`start` 只 `--kill-old` + procd + 后台 `--post-start`；`stop` 只 `--kill-old` + `--stop-cleanup`；`reload` 重启实例后 `--reload-config`。

**与 Shell 的行为差异**

- `kill_prog_processes` 原来在 Shell 内逐 `/proc` 扫描；现在由 `--kill-old` 执行，匹配规则不变（含 deleted 后缀），额外清理旧 Python 后端。
- `reload_service` 原来直接调 `apply_default_dns`；现在走 `--reload-config`，只重算 DNS、不 ifup，语义一致。
- `ensure_interfaces` 的区域 reload 只在 `zone.changed` 时触发；Shell 的 `FW_ZONE_DIRTY` 也是同一条件。
- `post_start` 的防火墙 reload 仍是无条件（规则清理/重建后必须重载），与 Shell 相同。

**验证（本机 Linux 宿主）**

- `cargo test --locked`：**593 passed / 0 failed / 2 ignored**（基线 560，+33）。
- `cargo clippy --all-targets --locked -- -D warnings`：零告警（迁移过程中清掉了 `resolve_with_warnings`、`ensure_interfaces` 包装、未用 `path()` 等死代码；时间戳改走 `nettime::now_ts`，通过 wall-clock 禁令测试）。
- `node tests/static-check.js` 5 项；34 个 Node 测试全绿。`tests/usage-source-test.js` 的 DNS 契约断言从 init.d 函数名迁到 `system/network.rs`/`dns.rs`，并新增「init.d 不得再含 DNS 业务实现」反向断言。
- `sh -n root/etc/init.d/mt5700d` 通过；`sh tests/mock-modem/run-e2e.sh` 本机 **39/41**，失败项为 2 个短信 `+CMGS` 时序用例（Task 10 时 38/41、3 项；本次未改 AT/短信路径，非回归）。
- 伪 UCI 目录下执行 `mt5700d --ensure-interfaces`：接口/区域按预期写入；无 ubus 时返回明确 reload 失败并退出 1，不静默成功。

**未验证（归 Task 19 实机）**：真实 OpenWrt 上 `service mt5700d start/stop/reload` 的 procd 行为；`--post-start` 与后端启动的并发时序（串口绑定是否抢在 AT 自动探测之前）；真实 ubusd/netifd/fw4 的 `at`、`interface.up`、`firewall.reload`；模组冷启动 30~60s 内接口取址与 DNS 生效；无模组/串口未就绪时 `--post-start` 的 180s 重试预算是否拖住后台。Task 11 保持 `in_progress`。

### 14.13 Task 12：hotplug 脚本变薄（2026-12-10）

**结论**：两个 hotplug 脚本只保留「检测可执行文件 + 转发后端」的胶水，USB 归属、网卡归属、延迟、节流与 ifup 决策全部在 Rust；脚本中不再出现 `PRODUCT` 分支、`sleep`、`readlink /sys`、`ifstatus` 或 `ifup`。

**代码落点**

1. `root/etc/hotplug.d/usb/99-mt5700d`：4 行；`( "$PROG" --hotplug-usb ) &`，后台执行避免 10s 阻塞 hotplug 派发。
2. `root/etc/hotplug.d/iface/99-mt5700d`：4 行；同步转发 `--hotplug-iface`，保留「不挂 ifdown」的注释。
3. `src/rust/src/poststart.rs`：
   - `hotplug_usb`：读 `PRODUCT`，仅接受 `3466/` 前缀且 PID 非空；`thread::sleep(10s)` 后调 `on_uplink(None)`（整段在 `spawn_blocking` 内，同步等待有注释说明）。
   - `hotplug_iface`：读 `ACTION`/`DEVICE`/`INTERFACE`；只处理 `ifup|ifupdate`；`canonicalize(/sys/class/net/<dev>/device)` 后要求路径含 `/usb`；stamp 15s 节流；有 `INTERFACE` 时用 `UbusIfaceOps::has_address` 判断，无地址才 `up`；无归属接口转 `on_uplink(None)`。
   - 纯函数 `usb_product_matches` / `sysfs_is_usb` / `hotplug_throttle` 各配单测。
4. `src/main.rs` CLI 白名单新增 `hotplug-usb`、`hotplug-iface`。

**行为差异（刻意）**

- Shell 的 `ifstatus | grep` 改为 netifd ubus `status`（`route::netifd_interface_has_address`），NotFound 视为无地址；与 `on_uplink` 使用同一判据，避免两套 JSON 解析漂移。
- stamp 时间改走 `nettime::now_ts`，不再直接 `date +%s`；坏时间戳仍按 0。
- USB hotplug 的 10s 等待从「后台子 shell」移到后端 CLI 的阻塞线程，父脚本立即返回，派发语义不变。

**验证**：`cargo test --locked` **596 passed / 0 failed / 2 ignored**（+3）；clippy 零告警；`static-check` 5 项；34 个 Node 测试全绿；`sh -n` 两个脚本通过。**未验证**：真实 procd hotplug 的并发/超时行为、USB 反复插拔、`ifupdate` 触发频率、模组网口与普通 USB 网卡共存，归 Task 19。Task 12 保持 `in_progress`。

### 14.14 Task 13：移除 on-uplink.sh 与 migrate-legacy 迁 Rust（2026-12-10）

**结论**：拨号成功通知不再经过任何 Shell/子进程；旧版数据迁移全部在 `mt5700d --migrate-legacy` 内完成，带版本标记与失败回滚。两个 libexec 脚本已删除，构建与测试清单同步。

**代码落点**

1. `src/rust/src/migrate.rs`（新）：
   - `run`/`run_at`：版本标记 `/etc/mt5700d/migrate-state`（`version=2`）存在则跳过；迁移前快照 `etc/config/mt5700d` 与 `etc/config/at-webserver`，任一步返回错误时恢复快照并保留 preinst 备份，成功后才删除备份/旧配置并写标记。
   - `migrate_files`：preinst 备份覆盖并替换 `at-webserver`→`mt5700d`、`at-notifications.log`→`mt5700d-notifications.log`；无 preinst 且目标缺失时改名；短信 `etc/at-webserver/SMS`→`etc/mt5700d/SMS`；用量 JSON 改名；旧空目录才 `remove_dir`。
   - `migrate_firewall`：按 `name` 精确删除 `at_webserver_wan_block`/`at_webserver_wan_allow`，不碰用户规则；有删除才 commit。
   - `cleanup_legacy_service`：生产路径先 `ubus service delete at-webserver` + `process::kill_by_name("at-webserver-rust", SIGTERM)`，再删二进制、init.d、rc.d 链接、hotplug、libexec 与 pid；测试根只做文件删除，不碰宿主机。
2. `src/rust/src/atclient.rs`：删除 `tokio::process::Command` 执行钩子；`notify_uplink_ready(client, ctx)` 先经本 AT 通道查 `AT+CGPADDR`/`AT+CGDCONT?`，用 `dns::dial_has_ipv6` 得 `Yes/No/Unknown`，再 `spawn_blocking` 调 `poststart::on_uplink_known`。两处调用点（已处于期望状态、复核成功后）都传 `self, ctx`。
3. `src/rust/src/poststart.rs`：新增 `on_uplink_known(has6)` 与 `on_uplink(flag)` 分离——CLI 缺省才查 AT，后端已判定时直接执行，避免 ubus 自调用与重复查询。
4. `src/main.rs`：CLI 白名单新增 `migrate-legacy`。
5. 删除 `root/usr/libexec/mt5700d/on-uplink.sh`、`migrate-legacy.sh`；`Makefile` Build/Prepare 去掉 chmod、postinst 改调 `/usr/bin/mt5700d --migrate-legacy`、preinst 注释改为新入口；`uci-defaults` 同样改调二进制；`scripts/sdk-build.sh` 去掉 on-uplink chmod；`tests/lib/exec-mode.js` 移除两个登记项；README 架构图改为「后端内联编排」。

**与 Shell 的差异**

- 原脚本「尽力而为、每步失败都继续」；新实现把**配置恢复/改名失败**视为可回滚错误，其余（短信、用量、防火墙、旧文件）仍逐项记日志继续。这样不会因非关键项失败把用户配置卡在半迁移态。
- 版本标记是新加的：原脚本每次 postinst/uci-defaults 都重跑，只靠「目标存在则跳过」实现幂等；新实现首次成功后直接跳过，减少每次开机扫描。
- 旧服务停止不再执行 `/etc/init.d/at-webserver stop`（避免再依赖旧脚本），改为 procd service delete + 按进程名 SIGTERM + 删文件。

**验证**：`cargo test --locked` **603 passed / 0 failed / 2 ignored**（+7：备份恢复、目标存在不覆盖、短信/用量幂等、防火墙按名删除、旧文件清理、版本标记跳过、失败回滚）；clippy 零告警；static-check 5 项；34 个 Node 测试全绿；mock e2e 38/41（仍为 3 个短信时序用例，非回归）。全仓 grep 两个旧脚本名只剩历史注释/文档说明。**未验证**：真实旧版包升级路径（preinst 备份 → 解包 → postinst 调二进制）、apk `.apk-new` 合并、迁移中断重试/人工回滚、旧 `at-webserver` 实际占用串口的清理，归 Task 19。Task 13 保持 `in_progress`。

### 14.15 Task 14：uci-defaults 默认配置迁入 Rust（2026-12-10）

**结论**：默认配置仍以包内 `root/etc/config/mt5700d` 为单一来源（完整默认值随包安装），Rust 只负责异常兜底；`uci-defaults` 不再直接 `uci set/commit` 业务配置。

**代码落点**

1. `src/rust/src/migrate.rs`：新增 `init_defaults` / `init_defaults_with`：
   - 目标存在且含 `config` 段 → 直接返回，绝不覆盖用户配置。
   - 目标不存在 → 优先从 `/rom/etc/config/mt5700d` 复制整份默认；`/rom` 也没有时写最小 `config mt5700d 'config'` + `enabled=1`。
   - 目标存在但缺 `config` 段 → `Uci::add_section("mt5700d.config","config")` + commit，保留其它段。
   - `MT5700_UCI_DIR` 可覆盖目标目录，便于离线测试；生产默认 `/etc/config`。
2. `src/main.rs` / `src/poststart.rs`：CLI 白名单新增 `init-defaults`，同步入口转 `migrate::init_defaults`。
3. `root/etc/uci-defaults/mt5700d`：删除 `uci -q get mt5700d.config` 与 `uci -q set/commit` 兜底，改为「二进制存在则 `--init-defaults`」；二进制缺失时记日志并 `exit 1` 保留脚本重试。末尾 `ensure_interfaces` 由调 init.d 改为直接 `mt5700d --ensure-interfaces`。迁移调用仍排在初始化之前，避免先建新空配置导致旧 `at-webserver` 无法搬迁。

**与 Shell 的差异**

- 原 Shell 在配置缺失时只写 `mt5700d.config=config`，不会恢复完整默认；新实现先尝试 `/rom` 整份恢复，失败才退回同样的最小段。这是增强，不改变「已有配置不动」的语义。
- 原 Shell 用 `uci` 命令行；新实现走 Uci 模块，commit 不 rename（遵守既有约束）。
- `uci-defaults` 的 enable/断言/退出码逻辑保持原样，确保 enable 失败仍会保留脚本重试。

**验证**：`cargo test --locked` **606 passed / 0 failed / 2 ignored**（+3）；clippy 零告警；static-check 5 项；34 个 Node 测试全绿；伪 `MT5700_UCI_DIR` 下 `--init-defaults` 实测已有配置字节不变、空目录生成最小配置且退出 0。**未验证**：真实全新安装（conffile 是否落地）、overlay 只读/磁盘满、`/rom` 不存在、旧版升级后 `.apk-new` 与 init-defaults 的先后，归 Task 19。Task 14 保持 `in_progress`。

### 14.16 Task 15：rpcd ucode RPC 改走进程内 ubus（2026-12-10）

**结论**：`root/usr/share/rpcd/ucode/mt5700.uc` 不再 fork `nc`/`sh`、不再写 `/tmp` 请求文件；单条 RPC 与 batch 均经 ucode `ubus` 模块直调后端对象 `mt5700d`。RPC 方法名、参数、返回字段与旧 TCP 通道一致。

**代码落点**

1. `require('ubus')` + `ubusConnect()` / `ubusInvoke()`：
   - 连接惰性建立，调用失败或 `ubusd` 重启后置空，下次重新 `connect()`。
   - `auth_key` 仍按原约定从 `mt5700d.config.websocket_auth_key` 读取并注入参数；`_rid` 缺失时用门禁生成的唯一号补齐。
   - 返回值就是后端业务结果，不再经过 `shapeReply` / `jsonParse`。
2. `rpcCall`：只保留 `rpcGate`（熔断窗口、`/proc/net/tcp` 端口预检、rid）与一次 `ubusInvoke`；无应答统一 `noReplyReply` 并写熔断标记。`timeoutSec` 参数保留兼容调用点，实际预算由后端方法控制。
3. `batch`：把 `cmds` 数组直接交给后端 `mt5700d.batch`，逐项补 `cmd` 字段；缺项给 `cause:'timeout'` 的明确错误，不再解析 TCP 行。
4. UCI：`zoneIfaces` / `networkDevices` / `usageSource` 全部改 `uci.cursor()`；`get_all` 的 section 对象用 `.type`/`.name`/列表数组，删除 `uciShowText`/`uciValueTokens` 文本解析。
5. sysfs：`detectUsbNetdev` 用 `fs.lsdir('/sys/class/net')` + `fs.readlink`；`usbCall` 用 `fs.lsdir('/sys/bus/usb/devices')` + `fs.readfile`，删除 `findBinary`/`findTimeoutBin`/`findNcBin` 与全部 `/bin/sh -c` 拼接。
6. 健康检查保留 `/proc/net/tcp` 直读（端口未监听即快速失败），不改为额外 ubus 探测；熔断 TTL 仍 15s。

**与旧实现的差异**

- 传输层由「临时文件 + nc + busybox timeout」变为进程内 ubus：少一次 fork、少一次 `/tmp` 写入，也不再受 8KB 行上限约束（后端 blob 上限 256KB 仍在）。
- ubus 调用本身没有超时参数；单请求最坏耗时改由后端各方法的排队/执行预算封顶。并发风暴仍由 15s 熔断标记兜底。
- 前端契约不变：`success`/`error`/`cause`/`data` 等字段仍由后端原样透出；`no-nc` 这一历史错误码不再产生，前端现有 `cause` 分类继续兼容。

**验证**：`grep` 统计 `fs.popen(nc`、`fs.popen(uci`、`/bin/sh -c` 均为 0，`fs.popen` 总出现 0；`static-check` 5 项通过；`ucode-decl-order` 31 个顶层函数 0 处前置引用；34 个 Node 测试全绿（`netrate-interface-test` 改用 uci cursor 桩，18 项通过；`hfreq-multicarrier-test` 86/86）。**未验证**：目标固件 `ucode-mod-ubus` 是否随 `luci-base` 安装、rpcd 进程内 `require('ubus')` 的实机行为、ubus 对象注册前后的冷启动窗口、batch/短信在真实模组上的端到端结果，统一归 Task 19。

### 14.17 Task 16：包管理器生命周期钩子收口（2026-12-10）

**结论**：四个钩子按生命周期各司其职；preinst 不碰尚未解包的二进制，postinst 在二进制就位后完成 Rust 迁移/默认配置/接口核对，prerm/postrm 只在真正卸载时停服与清 rc.d，升级路径保持服务与用户配置不动。

**代码落点**

1. `preinst`：维持「清陈旧备份 → 复制 `/etc/config/at-webserver` 到 `/etc/mt5700d-migrate/legacy-config`」，异常并存时保留较新的 `mt5700d` 并留档旧文件；不调用 `mt5700d`（此刻新二进制还不存在）。
2. `postinst`：`--migrate-legacy` → `--init-defaults` → 合并 `/etc/init.d/mt5700d`、`/etc/uci-defaults/mt5700d` 的 `.apk-new`/`.opkg-new`/`-opkg` → `chmod 0755` → `enable` → `restart || start` → 直接 `/usr/bin/mt5700d --ensure-interfaces` → 清 LuCI 缓存 → `rpcd reload`。
3. 新增 `prerm`：`case "$1" in remove)` 才 `stop`；`upgrade` 路径不停服，避免升级窗口断网。
4. 新增 `postrm`：仅 `remove` 时 `disable` 并 `rm -f /etc/rc.d/S99mt5700d /etc/rc.d/K10mt5700d`；不删除 `/etc/config/mt5700d`、`/etc/mt5700d/migrate-state`、日志与短信归档。

**与旧实现的差异**

- `ensure_interfaces` 不再经 init.d 的 `EXTRA_COMMANDS` 转发，直接调 Rust CLI，少一层 procd/shell。
- 新增 `--init-defaults` 到 postinst：升级后即保证配置含 `config` 段，不必等下次 uci-defaults/开机。
- 旧实现没有 prerm/postrm：卸载后可能残留进程占串口/AT 通道，rc.d 链接也可能指向已删除脚本。新实现补上，但严格限定 remove。

**验证**：`sh -n` 对四个钩子全部通过；新增 `tests/package-hooks-test.js` 校验「preinst 不调二进制、postinst 调用顺序与直接 ensure、prerm/postrm 只处理 remove、不删配置/标记」；35 个 Node 测试全绿；static-check 5 项；Rust 606 基线不变。**未验证**：真实 opkg/apk 的 `$1` 传参（apk 是否传 `remove`/`upgrade`）、升级解包与 postinst 的时序、restart 失败时 procd 的实际状态、卸载时 init.d 已删除导致 `disable` 失败的兜底，归 Task 19。

### 14.18 Task 17：迁移后测试与门禁同步（2026-12-10）

**结论**：迁移期间测试随实现同步更新，没有靠删除用例掩盖回归；本地 36 个 Node 测试、static-check 5 项、Rust 606 基线、clippy `-D warnings` 全绿。CI 的 shellcheck/cargo-deny/e2e 仍待远端跑完后确认。

**测试变更**

1. `tests/netrate-interface-test.js`：删除 `fs.popen` 桩，新增 uci `cursor()` 桩（`get`/`get_all` 按 section 分组，带 `.name`/`.type`），18 项 WAN 选择断言保留。
2. `tests/hfreq-multicarrier-test.js`：ucode 透传断言从 `resp.result` 改为 `ubusInvoke(method, args, authKey)` + `return reply`；86/86 通过。
3. `tests/ucode-json-test.js`：抽取锚点从「共享工具」改为「RPC 传输已改为」，迷你 JSON 解析器与 `backendErrorShape` 单测继续通过（历史函数保留，当前 RPC 路径不再使用）。
4. 新增 `tests/ucode-rpc-transport-test.js`：静态断言 ubus 直调、禁 `fs.popen`/`/bin/sh -c`/`findNcBin`/`findTimeoutBin`/`rpcSendLines`、batch 走 ubus、`auth_key` 注入、UCI cursor 与 `fs.lsdir`。
5. 新增 `tests/package-hooks-test.js`：四个包钩子的生命周期契约（preinst 不调二进制、postinst 顺序、prerm/postrm 只 remove）。
6. `AGENTS.md` 新增「rpcd ucode 插件」约束：只允许 fs/uci/ubus，禁止 nc/popen/sh -c，ubus 对象名 `mt5700d`，设备复核 `ucode -c -s`。

**门禁审查**

- `REQUIRED_EXECUTABLES` 仍与实际文件一致：`root/usr/libexec` 已空，`tests/mock-modem/mock-uci` 仍存在；无已删脚本残留。
- 本次迁移未新增 Cargo 依赖，`deny.toml`、`THIRD-PARTY-NOTICES`、cargo-about 报告无需变更。
- 本机未安装 `shellcheck`/`cargo-deny`，对应 job 交由 CI；本地可跑的是 `sh -n`、`cargo test`、`cargo clippy`、Node/static-check。

**验证**：36 个 `tests/*-test.js` 全绿；static-check 5 项；ucode 声明顺序 31 函数 0 前置引用；Rust 606 passed / 0 failed / 2 ignored；clippy 零告警；四个包钩子 `sh -n` 通过。**未验证**：GitHub Actions 的 shellcheck/cargo-deny/e2e 结果与 Node 24 action 运行时，归 Task 18/19。

### 14.19 Task 18：aarch64 SDK 交叉编译与打包验证（2026-12-11）

**结论**：24.10.8 / mediatek-filogic / `aarch64_cortex-a53` 实跑 SDK 构建 rc=0，产出可安装 IPK，包内后端为 aarch64 静态 ELF，运行组件已按系统既有包声明。APK 分支与真机安装仍待验证。

**构建事实**

| 项 | 值 |
| --- | --- |
| SDK | `openwrt-sdk-24.10.8-mediatek-filogic_gcc-13.3.0_musl.Linux-x86_64` |
| Rust | 1.98.0 + `aarch64-unknown-linux-musl`（`--locked`） |
| 链接器 | zig 0.13.0（`zig cc -target aarch64-linux-musl`，过滤 `--fix-cortex-a53-843419`） |
| 产物 | `luci-app-mt5700_2.1.3-r1_aarch64_cortex-a53.ipk` 2.68 MB；i18n 包 1.2 KB |
| 包内二进制 | `usr/bin/mt5700d` 3.08 MB，`ELF 64-bit LSB executable, ARM aarch64, statically linked` |
| ARCH.txt | `MATCH=yes`，board=mediatek/filogic |

**Depends 变更**

`libc` → `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci`。都是设备侧既有组件，只落 control，不引入编译依赖；UCI/ubus 仍为纯 Rust 实现，未新增 libuci/libubus 链接。

刻意不写 `+kmod-usb-serial(-option)`：`+kmod-*` 会让 buildroot 在 SDK 里真的编译内核模块树（实测连带拉起 `kmod-crypto-hw-safexcel`、`kmod-crypto-lib-chacha20poly1305` 等），构建时间与失败面同时放大。串口驱动由固件自带，包内只做 `new_id` 绑定。

**构建链路修正**

1. `sdk-build.sh` 拷包改用 tar 并 `--exclude=src/rust/target`：本地/CI 工作区里那份 cargo 产物常为数 GB、十几万文件，`cp -r` 后 buildroot 的包 hash（`find|xargs|mkhash`）会长时间无输出挂住，看起来像「构建卡死」。
2. 产物定位由 `-name mt5700d` 改为 `-path '*/usr/bin/mt5700d'`：包内 `etc/config/mt5700d` 同名，先命中就会把文本配置当二进制做 ELF 判定，必然误报「宿主架构兜底」。
3. 新增 `MT5700_SDK_DIR`（预解压 SDK 根目录），本地无 `/builder` 时可跑完整构建；CI 仍走 `/builder`，行为不变。
4. `src/Makefile`：`CARGO_TARGET_DIR` 由 `src/target/<fmt>` 移到 `src/../target/<fmt>`，任何「整份拷贝 src/」的动作都不会把它带进包源码树；`cargo build` 增加 `--locked`。

**未验证**：25.12 的 APK 产物（需要 apk-tools 容器）、CI 四矩阵远端 job、真机 `opkg install` 后的服务启动与业务回归（Task 19）。

### 14.20 Task 19/20：实机回归状态与最终审计（2026-12-11）

**Task 19 `blocked`**：无授权测试设备的写入权限；本机 apt 源也没有 `qemu-user`/`qemu-user-static`，无 binfmt，无法在 x86 宿主执行 aarch64 包内二进制做等价验证。没有伪造实机结论，验收清单落在 `docs/rust-native-migration-report.md` §9（9 步，含安装/启停/RPC/拔插/拨号/fw4/升级/卸载/24h 长跑）。

**Task 20 完成**：`docs/rust-native-migration-report.md` + `docs/rust-native-migration-scan.txt` + `scripts/audit-shell-deps.sh`（可指定基线复跑）。

扫描口径（脚本内固化，避免“改规则制造假象”）：

- 设备端脚本按 `root/` 下 shebang 脚本计，行数用 `wc -l`，迁移前取基线提交 `69398b3` 的同一路径。
- ucode 外部进程只数真正 fork 的写法（`fs.popen`、`/bin/sh -c`、`popen…nc|ncBin`、`/tmp/mt5700-rpc`），注释里提到 nc 不计。
- Rust 外部命令用 `Command::new("…")` 全仓统计，并标注是否位于 `#[cfg(test)]`。

关键数字：设备端 1946 → 267 行；`fs.popen` 13 → 0；`/bin/sh -c` 2 → 0；`nc` fork 6 → 0；`/tmp/mt5700-rpc` 3 → 0；生产路径外部命令仅 `modprobe`（`ip` 的 2 处在 `#[cfg(test)]`）；Rust 39.5k 行 / 608 项测试（606 passed / 2 ignored）。


### 14.21 2026-12-15 续推：RPC 单一 ubus、跨平台与实机只读基线

**结论**：围绕「阻塞迁移的关键问题」完成一轮修复与验证，主要关闭了 Windows 编译失败、TCP/端口预检残留、热插拔 ACTION 过滤缺失、CLI 查询认证密钥缺失、reload DNS 不生效与 APK 无参数卸载钩子六个问题；实机只读基线同时确认设备为 apk 系统且仍运行旧版包。

**关键变更**

1. **RPC 去 TCP**：删除 `RpcServer::serve` 的生产调用与 `bind_is_loopback`；新增 `serve_test_loopback`，仅在 `MT5700_TEST_RPC_PORT` 显式设置时由 `main` 启用（固定 127.0.0.1）；`config.rs` 的 `WebSocketConfig` 移除 `port/allow_wan/bind`（旧键忽略）；`ucode` 侧 `rpcGate` 去掉 `/proc/net/tcp` 预检与 `websocket_port`，`noReplyReply` 不再携带端口；`system/firewall.rs` 不再生成 `at_rpc_wan_allow`（历史名仍清理）；前端 `config-connection.js` 去掉 RPC 端口/监听范围字段。
2. **跨平台**：`system/mod.rs` 解除 `firewall` 的 Linux-only 门控，`firewall.rs` 仅将 ubus reload 相关函数与测试限 Linux；`modemif.rs` 仅 `UbusIfaceOps` 限 Linux；`migrate.rs` 的 ubus/进程清理限 Linux；`poststart.rs` 为 `connect_ops`/`reload_firewall`/`bind_serial_if_needed`/`query_has6`/`kill_old` 提供 `cfg` 分支，并将 hotplug_iface 改为经 `connect_ops`；`filesystem.rs` 非 Unix `FileLock` 在 `create=true` 时创建文件。
3. **行为修正**：`hotplug_usb` 增加 `ACTION=add` 过滤；`query_has6` 读取 `websocket_auth_key` 注入 `mt5700d.at`；`reload_config` 对 DNS 改动且已有地址的接口执行 `ops.up`；`Makefile` 的 `prerm`/`postrm` 增加仅在 apk 下生效的空 `$1` 分支。
4. **测试与夹具**：`ucode-rpc-transport-test` 增加禁止 `/proc/net/tcp`/`tcpHasListen`/`websocket_port`/`not-listening` 断言；`netrate-interface-test` 抽取锚点随删除 `toHexUpper` 注释同步；`run-e2e.sh`、`simulate-push.js`、`e2e-test.js` 改用 `MT5700_TEST_RPC_PORT`；`mock-uci` 删除 `websocket_port`；`package-hooks-test` 覆盖 apk 空参数分支。
5. **mock 夹具修复（`ddd4718`）**：mock 模组此前只按 `\r` 切分命令，而后端按 AT 约定对以 Ctrl+Z(0x1A) 结尾的两段式 PDU 不追加 CR，导致 `PDU+0x1A` 滞留缓冲直到下一条命令的 CR 才被一起送出（日志可见 `PDU submit: ...<^Z>T+CPMS?`），两段式重试与 `sms send` 等不到 `+CMGS` 而超时。现改为在 `awaitingPdu` 输入态收到 `0x1A` 时立即截取 PDU 提交并回 `+CMGS: 1\r\nOK\r\n`；输入态收到无 Ctrl+Z 的数据仍复现实机静默。

**实机只读基线**：Hiveton H5000M / ImmortalWRT SNAPSHOT r0-5df3093 / Linux 6.18.60 / apk-tools 3.0.5；已装旧版 `luci-app-mt5700-2.1.3-r1`（1657 行 init.d、1518 行 ucode、无 `mt5700d` ubus 对象），进程 VmRSS 2916 kB；配置与仓库默认一致；ucode `ubus`/`uci` 模块经只读 `ucode -e` 实测可用；`/dev/serial/by-id` 命名符合新规则。写入/安装回归未获授权，Task 19 保持 blocked。

**验证**：Windows `cargo test --locked` 535 passed/2 ignored + clippy 零告警；Linux WSL Rust 1.98.0 `cargo test --locked` 605 passed/1 root-only fail（`nobody` 单独通过，合计 606 passed/2 ignored）+ clippy 零告警；`zigbuild` x86_64-musl release rc=0 + WSL 启动冒烟；Node 36 测试全绿、static-check 5 项全过；mock e2e **41/41**（修复 mock 模组 Ctrl+Z 即时提交夹具后全过）；实机只读采集成功；CI 远端 `checks.yml`（run `49493140523`，commit `ddd4718`）4 个 job 全部 success，Gitleaks 通过。**未验证**：APK 产物、真机安装/升级/卸载、真实 ubusd/fw4/netifd 集成。

**文档同步（2026-12-15）**：CHANGELOG 的未发布表补齐 Task 1–8 基础阶段条目（原生 system 骨架、纯 Rust UCI、ubus 客户端/服务端与 `mt5700d` 对象、rtnetlink 网络栈）；README 排错 FAQ 去除已失效的 `nc`/socket 排查步骤，改为检查 ubus 对象 `mt5700d`；报告 §1/§7 与 tasks.md（Task 17/18 及状态汇总）同步 mock e2e 41/41 与 CI run 49493140523 全绿结论。

### 14.22 2026-12-15 实机部署（Task 19 首轮）

**授权与产物**：获写入授权后，通过分支 CI `build-openwrt.yml` preview 通道产出 `aarch64_cortex-a53` APK（最终 `preview-9b97a12`，commit `9b97a12`），SHA256 与 Release `SHA256SUMS` 一致；备份旧配置与程序到设备 `/root/mt5700-preinstall-20261215/` 后安装。

**实机验证结论**：安装/升级重装/卸载/重装、服务启停、`mt5700d` ubus 对象注册、无 8765 监听、`at`/`batch`/`sms`/`usage`/`netrate`/`logs`/`usb`/`task_list`/`events` 经 rpcd 与直调、`websocket_auth_key` 鉴权（拒绝/注入/携带）、USB 与网口 hotplug 过滤、CLI 四个动作、旧配置与防火墙规则保留、`migrate-state=version=2`、旧脚本与 `at-webserver` 清理、卸载保留配置、重装恢复、IPv4 连通均通过；进程约 2.9 MB / 10 线程。明细见 `docs/rust-native-migration-report.md` §11.4。

**实机发现并修复**：
1. `mt5700.uc::detectUsbNetdev` 用 `readlink('/sys/class/net/<n>/device')` 查找 "usb"，而实机 sysfs 返回相对链接 `../../../2-1:2.0`，导致识别失败、`detectWanDevice` 回落到平台 WAN 口 `eth1`（`netrate` 读 0 字节）。改为读取 `device/subsystem` 是否指向 `bus/usb`，循环改下标访问，并在 `tests/netrate-interface-test.js` 增加真实实现回归（相对链接 + 平台网卡场景），提交 `d1895d3`。
2. 卸载 apk 后 rpcd 仍缓存 `mt5700` ucode 对象；`Makefile` 的 `postrm` 在 `remove` 与 apk 空参数分支补 `/etc/init.d/rpcd reload`，`package-hooks-test` 增加断言，提交 `9b97a12`。

**剩余未验证**：物理 USB 拔插（远程不可执行）、≥24h 长跑稳定性观察；Task 19 保持 `in_progress`。

### 14.23 2026-12-15 外部 WebSocket RPC 服务（新增功能）

**需求**：恢复并完善配置页「调制解调器连接」下的 RPC 服务监听能力，采用 `axum` + 明文 `ws://` + 轻量二进制状态同步帧（`Snapshot`/`Delta`/`rev`），面向外部服务与插件，默认关闭、默认端口 `6767`、默认本机监听，且不影响现有 LuCI/ubus。

**实现**：

1. **配置模型**（`config.rs`）：`WebSocketConfig` 新增 `enabled`/`port`/`scope`；UCI 新键 `ws_rpc_enabled`（默认 `0`）、`ws_rpc_port`（默认 `6767`，非法值告警回落）、`ws_rpc_scope`（`local` 默认 / `lan`，未知值回落 `local`）；历史 `websocket_port/bind/allow_wan` 继续忽略。`websocket_auth_key` 复用为外部握手令牌。
2. **配置页**（`config-connection.js`）与默认配置（`root/etc/config/mt5700d`）：总开关默认关闭，开启后显示「本机（127.0.0.1）/ 局域网（0.0.0.0）」与端口输入（1~65535 校验），读写上述 UCI 键；保存后经既有抽屉/`uciSave` 与 `reloadService` 重启进程生效。
3. **WS 服务**（`ws_rpc.rs`）：`axum 0.8` `ws` 特性 + `tokio` + `futures-util` + `bytes`；固定头 10 字节（`msg_type`/`flags`/`rev` 大端）+ JSON 载荷；`StateSync` 以 `tokio::sync::RwLock` 维护全量状态/`rev`，`broadcast` 扇出预编码 `Bytes` 增量帧；连接级有界 `mpsc`（64）`try_send` 背压，满/`Lagged` 时丢弃并补发 `FLAG_RESYNC` 快照；连接限制 32、消息 256 KiB、并发请求 16、写超时 10s、请求超时 120s；握手鉴权支持 `?token=` 与 `Authorization: Bearer`（401 拒绝）；`ping`/`state`/`resync` 之外复用 `RpcServer::dispatch_ws_call` 统一分发；`/healthz` 返回协议版本与 `rev`。
4. **状态采集**：每 1s 读取 `connected`/缓存值/用量摘要/事件序号，仅变化时推进 `rev` 并广播；无客户端时不额外激活 AT，有客户端时仅 `StateCache::activate` 核心白名单键，由既有后台缓存任务按周期刷新。
5. **生命周期**（`main.rs`）：`ws_rpc_enabled=1` 时启动，绑定失败只记 error 不影响主服务；退出走 `with_graceful_shutdown`，SIGTERM 后端口关闭。`tracing` 事件由自定义 `tracing_subscriber` Layer 转发项目 logger（分类 `rpc`）。
6. **文档与测试**：新增 `docs/ws-rpc-api.md`（配置、帧格式、方法表、错误码、客户端示例、背压/重同步规则）；新增 `tests/ws-rpc-config-test.js`；`ws_rpc.rs` 内置 14 项单测（含真实 axum WebSocket 握手/Snapshot/Delta/RPC/resync/端口冲突与鉴权）。
7. **依赖**：`axum 0.8.9`、`bytes 1.x`、`tracing 0.1.x`、`tracing-subscriber 0.3.x`，并将 `tokio-tungstenite` 0.24 升至 0.29 与 axum 对齐；均为纯 Rust、许可证落在现有白名单（已记入 `THIRD-PARTY-NOTICES.md`）。

**验证**：Windows `cargo test --locked` 551 passed/2 ignored、Linux（WSL Rust 1.98）621 passed（1 项既有 root 权限测试在 root 环境不适用）+ 双端 clippy 零告警；WSL 真实后端启动冒烟（无令牌 401、Bearer 握手、Snapshot 首帧、ping/state、畸形帧 `-32600`、`/healthz`、SIGTERM 停止且端口关闭）通过；Node 37 项测试全绿、static-check 5 项全过、mock e2e 41/41；`cargo-deny` licenses/sources/bans 通过；`cargo zigbuild` x86_64-musl release 构建通过（3.89 MB，较原 3.48 MB 增加约 0.42 MB）。

### 14.24 2026-12-15 RPC 认证解耦：独立 websocket_auth_key

**需求**：`websocket_auth_key` 不再与后端 ubus 对象认证复用；在 LuCI 中新增独立 `websocket_auth_key` 配置项（默认空字符串，支持手动输入与随机生成），同步配置读取/保存/界面展示与 WebSocket 认证校验逻辑，未配置时行为明确。

**实现**：

1. **配置模型**（`config.rs`、`root/etc/config/mt5700d`）：`Config` 新增 `ubus_auth_key`（UCI `ubus_auth_key`，默认空字符串）；`WebSocketConfig.auth_key` 只从 `websocket_auth_key` 读取（默认空字符串）；两者互不回退、互不复用。默认配置新增 `option ubus_auth_key ''`，`websocket_auth_key` 保持默认空字符串。
2. **认证链路**：`mt5700.uc::readRpcConfig` 读取 `ubus_auth_key` 注入 ubus 调用；`main.rs` 用 `cfg.ubus_auth_key` 构造 `RpcServer`（`authorize` 仅约束 ubus/回环测试通道）；`poststart::query_has6` 直连 ubus 也读取 `ubus_auth_key`；`RpcServer::dispatch_ws_call` 改为直接调用 `handle_method` 并剥离 `params.auth_key`，不再注入或校验 ubus auth_key，外部 WS 认证完全由握手阶段的 `websocket_auth_key` 决定。
3. **配置页**（`config-connection.js`）：RPC 服务下拆分为「LuCI 内部认证密钥」（`ubus_auth_key`）与独立「WebSocket 认证密钥」（`websocket_auth_key`）；后者默认空字符串、支持手动输入，并提供「随机生成」按钮（`crypto.getRandomValues` 24 字节 → base64url 32 字符，按钮点击回填并触发表单脏标记）；`snap`/`load`/`save` 同步读写两键并 trim 持久化。
4. **行为约定**：`websocket_auth_key` 非空时握手必须携带 `?token=` 或 `Authorization: Bearer`（错误/缺失返回 401）；为空（默认）时不校验外部连接、所有客户端放行，仅在 `ws_rpc_scope=lan` 且令牌为空时于启动日志输出 warn。日志仅标明“未设置/已设置”，不输出令牌内容。
5. **测试与文档**：`ws_rpc.rs` 新增空令牌匿名连接集成测试；`tests/ws-rpc-config-test.js` 增补独立键读取/默认值/随机生成/WS 剥离 `auth_key`/ucode 只读 `ubus_auth_key` 断言；`tests/ucode-rpc-transport-test.js` 增补 ucode 认证键断言；`tests/mock-modem/mock-uci` 为两键配置不同值（loopback e2e 仍以 `test-key-123` 通过，证明仅使用 `ubus_auth_key`）；同步 `docs/ws-rpc-api.md`、README、AGENTS 与历史记录说明。

**验证**：Windows `cargo test --locked` 552 passed/2 ignored（新增 `ws_server_empty_auth_key_allows_anonymous_connection`）、Linux（WSL Rust 1.98）622 passed（另 1 项既有 root 权限测试在 root 环境不适用）+ 双端 clippy 零告警；mock e2e 41/41（`mock-uci` 设 `websocket_auth_key='ws-test-key-456'`、`ubus_auth_key='test-key-123'`，loopback 请求仅带 `test-key-123` 仍通过）；Node 37 项测试全绿、static-check 5 项全过；`cargo zigbuild` x86_64-musl release 通过（3.90 MB）。

**实机验证（2026-12-15）**：分支 `build-openwrt.yml` run `49513778531`（`preview-9615049`）打包成功，下载并校验 `aarch64_cortex-a53-luci-app-mt5700-2.1.3-r1.apk` 与 i18n APK 后在 Hiveton H5000M / ImmortalWRT SNAPSHOT 上 `apk add --allow-untrusted --force-reinstall` 安装（配置备份 `/root/mt5700-preinstall-20261215-1800/mt5700d`）。`/etc/config/mt5700d` 与 `.apk-new` 差异仅 RPC 配置块（历史 `websocket_port/bind/allow_wan` 替换为 `ubus_auth_key`/`websocket_auth_key`/`ws_rpc_*` 默认项），应用新默认配置并重启后服务运行、`mt5700d` 对象注册、无 8765/6767 监听；已安装前端资源与 ucode 均为新版（独立配置项/随机生成与 `ubus_auth_key` 读取在册）。解耦实测：临时设置 `ubus_auth_key=ubus-key-123`、`websocket_auth_key=ws-key-456`、`ws_rpc_enabled=1`、`ws_rpc_scope=lan` 后，直调 `ubus call mt5700d at` 无密钥返回 `-32001 认证失败`，带 `ubus-key-123` 成功，rpcd `mt5700.at` 成功；从宿主机连接 `ws://192.168.88.1:6767/ws`：无令牌/携带 ubus 密钥/错误令牌均 401，`?token=ws-key-456` 与 `Authorization: Bearer ws-key-456` 均收到 `SNAPSHOT`（`flags=0x3`）并完成 `ping` 应答。再将 `websocket_auth_key` 置空并重启：启动日志输出 lan 空令牌告警，匿名 WS 可收到快照，而 ubus 直接调用仍需 `ubus_auth_key`、CLI `--on-uplink` rc=0，证明未配置时行为明确且两通道独立。验证后恢复默认配置（`ws_rpc_enabled=0`、`ws_rpc_scope=local`、两键空）并重启：`mt5700d` 运行、`mt5700`/`mt5700d` ubus 对象在册、无 8765/6767 监听，`at`/`netrate`（eth2）/`usage`/`logs`/`events` 正常，默认路由 `eth2` up，VmRSS 约 3.2 MB/10 线程；临时上传文件已清理。
