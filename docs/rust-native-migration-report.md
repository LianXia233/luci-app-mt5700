# luci-app-mt5700 Shell 依赖审计与迁移报告

> 范围：`feat/rust-native-migration` 分支，基线 `69398b3`（迁移前）→ 代码基线 `c06132a`（2026-12-15）。
> 配套：`docs/rust-native-migration-audit.md`（逐调用点审计）、`.trae/specs/rust-native-migration/tasks.md`（任务队列）、`docs/rust-native-migration-scan.txt`（可复现扫描输出）。
> 生成方式：`scripts/audit-shell-deps.sh`；本报告所有数字均来自该脚本输出或命令回显，未手工修饰。

## 1. 结论

1. **设备端业务 Shell 已清空到只剩 procd 与包管理器要求的骨架**：`root/` 下 6 个脚本、1946 行 → 4 个脚本、267 行（降 86%），其中真正的业务逻辑为 0 行。
2. **rpcd 前端不再 fork 任何外部进程**：`fs.popen` 13 → 0，`/bin/sh -c` 2 → 0，`nc` 通道与 `/tmp/mt5700-rpc-*` 临时文件全部删除；RPC 唯一传输为进程内 `ubus` 模块直调后端对象 `mt5700d`。2026-12-15 已删除生产 TCP 监听（原 8765）、ucode `/proc/net/tcp` 端口预检及 `websocket_port/bind/allow_wan` 业务语义（仅 e2e 通过显式 `MT5700_TEST_RPC_PORT` 启用回环测试传输）。
3. **UCI 与 ubus 都是纯 Rust 实现**，不链接 `libuci`/`libubus`，因此包 `Depends` 里没有任何新增 C 库；运行时只声明系统既有组件（`ubus`/`netifd`/`firewall4`/`ucode-mod-ubus`/`ucode-mod-uci`）。
4. **生产路径的外部命令只剩 1 个 `modprobe`**（内核模块加载没有等价用户态写接口），另有 2 处 `ip` 调用位于 `#[cfg(test)]` 内，仅测试对照用。
5. **构建与打包已验证**：aarch64 `aarch64_cortex-a53` SDK 交叉编译 rc=0，产出 2.68 MB IPK，包内 `usr/bin/mt5700d` 为 aarch64 静态 ELF；2026-12-15 另以 `zigbuild` 构建 `x86_64-unknown-linux-musl` release 并在 WSL 启动冒烟通过（rc=0，无 ubusd 时后台重试不崩溃、无 TCP 监听）。
6. **未完成**：2026-12-15 已获授权只读采集实机基线（见 §11）：设备为 Hiveton H5000M / ImmortalWRT SNAPSHOT r0-5df3093 / Linux 6.18.60 / **apk-tools 3.0.5**，当前仍运行迁移前旧版 `luci-app-mt5700-2.1.3-r1`；真机安装/启停/USB 拔插等写操作回归（Task 19）因无写入授权仍 `blocked`；25.12/ImmortalWRT APK 产物尚未构建验证。CI 远端门禁已核对：`checks.yml`（run `49493140523`，commit `ddd4718`）4 个 job 全部 success，Gitleaks 通过（见 §7、§11.3）。

## 2. Shell 依赖对比

### 2.1 设备端脚本

| 文件 | 迁移前 | 迁移后 | 现状 |
| --- | --- | --- | --- |
| `root/etc/init.d/mt5700d` | 1657 | 168 | procd 薄壳：`start_service` 只做 `--kill-old` + procd 实例 + 后台 `--post-start`；`stop_service` 只做 `--kill-old` + `--stop-cleanup` |
| `root/etc/uci-defaults/mt5700d` | 81 | 83 | 只调 `--migrate-legacy`、`--init-defaults`、`--ensure-interfaces` + enable 断言 |
| `root/etc/hotplug.d/usb/99-mt5700d` | 27 | 7 | 一行转发 `mt5700d --hotplug-usb` |
| `root/etc/hotplug.d/iface/99-mt5700d` | 48 | 9 | 一行转发 `mt5700d --hotplug-iface` |
| `root/usr/libexec/mt5700d/on-uplink.sh` | 21 | 已删除 | 逻辑并入 `atclient::notify_uplink_ready` → `on_uplink_known` |
| `root/usr/libexec/mt5700d/migrate-legacy.sh` | 112 | 已删除 | 逻辑并入 `migrate::run` |
| **合计** | **1946** | **267** | 业务逻辑 0 行 |

`root/etc/init.d/mt5700d` 剩余 168 行全是 OpenWrt 服务框架要求的部分：`START/STOP/USE_PROCD`、`EXTRA_COMMANDS`、`start_service`/`stop_service` 两个函数、`procd_open_instance` 参数（`command`/`respawn`/`env`）、以及 `service_triggers` 的 reload 触发。这些无法用二进制替代——procd 只认 shell 服务脚本。

### 2.2 rpcd ucode 插件的外部进程

| 指标 | 迁移前 | 迁移后 |
| --- | --- | --- |
| `fs.popen` 调用 | 13 | 0 |
| `/bin/sh -c` | 2 | 0 |
| fork `nc`（`popen … nc` / `ncBin`） | 6 | 0 |
| `/tmp/mt5700-rpc-*` 临时请求文件 | 3 | 0 |
| `require` 模块 | `fs`、`uci`（+拼接命令） | `fs`、`uci`、`ubus` |

### 2.3 Rust 侧外部命令

| 命令 | 处数 | 位置 | 说明 |
| --- | --- | --- | --- |
| `modprobe` | 1 | `system/usbserial.rs` | 绑定 `3466:3301` 前加载 `option`/`option1`/`generic`；内核没有等价的用户态加载接口 |
| `ip -j …` | 2 | `system/route.rs`（`#[cfg(test)]`，L1166/L1215） | 仅测试用 `ip` 的 JSON 输出对照 rtnetlink 结果，生产路径不执行 |

## 3. 已迁移清单

Rust 后端约 39.5k 行；`cargo test` 共 608 项：Linux 606 passed / 0 failed / 2 ignored（root 下权限用例需以 `nobody` 复跑，本次已单独通过），Windows 535 passed / 0 failed / 2 ignored（Linux-only 模块按 `cfg` 不参与宿主编译）。跨平台编译已在 2026-12-15 修复。

| 能力 | 实现位置 | 关键接口 |
| --- | --- | --- |
| UCI 读写 | `system/uci.rs`（2042 行 / 38 测试） | 自实现解析与写入，`MT5700_UCI_DIR` 可重定向；重复 `list` 行语义与 `uci` 一致 |
| ubus 客户端 | `system/ubus.rs`（1473 行 / 10 测试） | `connect`/`call`/`call_with_timeout`/`lookup`/`ping`/`reconnect`，`UbusError::NotFound` |
| ubus 服务端 | `ubus_rpc.rs`（443 行 / 4 测试） | 注册 `mt5700d` 对象，`RPC_METHODS` 覆盖 at/batch/sms/events/netrate/usage/logs/usb/task_* |
| 网络/地址/路由 | `system/route.rs`（1341 行 / 14 测试） | rtnetlink（`netlink-sys`）快照 + 事件队列 |
| 接口编排 | `modemif.rs`（703 行 / 7 测试） | 创建/`ifup` 预算/`RetryPolicy`，经 ubus 让 netifd 执行 |
| DNS | `dns.rs`（566 行 / 7 测试） | 下发/清除、IPv6 判定 |
| 防火墙 | `system/firewall.rs`（938 行 / 9 测试） | zone 登记、规则重建、`ubus call firewall reload` |
| USB/串口 | `system/uevent.rs`（530 行 / 6 测试）、`system/usbserial.rs`（262 行 / 5 测试）、`serialwatch.rs` | `NETLINK_KOBJECT_UEVENT` + sysfs `new_id` |
| 进程管理 | `system/process.rs`（181 行 / 6 测试） | `kill_by_exe`/`kill_by_name` |
| 启动编排 | `poststart.rs`（约 520 行 / 8 测试） | `--post-start`/`--ensure-interfaces`/hotplug（含 USB `ACTION=add` 过滤）/on-uplink/on-downlink/`--reload-config`（DNS 变更后 ifup） |
| 旧数据迁移 | `migrate.rs`（436 行 / 10 测试） | 配置搬迁、防火墙旧规则按名删除、`--init-defaults` |
| 拨号编排 | `uplink.rs`（435 行 / 8 测试） | 目录锁 + `on_uplink`/`on_downlink` |

## 4. 保留清单与原因

| 保留项 | 形式 | 为什么不能去掉 |
| --- | --- | --- |
| procd 服务脚本 | `root/etc/init.d/mt5700d`（168 行） | procd 只接受 shell 服务脚本；`USE_PROCD=1`、`procd_open_instance`、`service_triggers` 是框架契约 |
| hotplug 胶水 | `root/etc/hotplug.d/{usb,iface}/99-mt5700d`（7/9 行） | hotplug 机制只执行 `/etc/hotplug.d/` 下的脚本，脚本内一行转发到二进制 |
| uci-defaults | `root/etc/uci-defaults/mt5700d`（83 行） | 首次启动钩子由 `/etc/uci-defaults` 机制触发；内里只调二进制 |
| 包管理器钩子 | `Makefile` 内联 `preinst`/`postinst`/`prerm`/`postrm` | opkg/apk 只执行包内 `control` 脚本，且 `preinst` 必须在新文件解包前抢救旧配置 |
| `modprobe` | `system/usbserial.rs` | 内核模块加载无用户态写接口；`/sys/.../new_id` 只能绑定已加载的驱动 |
| 构建脚本 | `scripts/sdk-build.sh`（499 行） | 构建期工具，不上设备 |
| 测试脚本 | `tests/mock-modem/{run-e2e.sh,run-sim.sh,mock-uci}`、`tests/iface/interface-selection.sh` | 测试夹具，用 shell 模拟 `uci`/`ubus`/AT 端口 |

## 5. 原生 API 使用情况

- **UCI**：自实现（`system/uci.rs`），读写 `/etc/config/*` 与 `delta/` 增量，`commit` 用临时文件 + `rename` 之外的安全写入路径，不 fork `uci`。
- **ubus**：`ubus` crate（v0.99.0，BSD-2-Clause）直连 `ubusd` socket；服务端注册对象、客户端调 `network.interface.*`、`firewall`、`service` 事件。**不链接 `libubus`**。
- **netlink**：`netlink-sys` 走 `NETLINK_ROUTE`（链路/地址/路由快照与事件）与 `NETLINK_KOBJECT_UEVENT`（USB/串口热插拔）。
- **文件系统**：`tokio::fs` + `spawn_blocking`；async 路径无裸 `std::fs`/`Command`/`thread::sleep`（由 `AGENTS.md` 约束 + 测试守护）。
- **时间**：统一 `nettime::now_ts()`，`nettime::tests::no_direct_wall_clock_outside_time_modules` 防止业务模块直接读墙钟。

## 6. 构建与打包

| 项 | 结果 |
| --- | --- |
| SDK | `openwrt-sdk-24.10.8-mediatek-filogic_gcc-13.3.0_musl.Linux-x86_64` |
| 架构 | `ARCH_PACKAGES=aarch64_cortex-a53`，`ARCH.txt` 记 `MATCH=yes` |
| Rust | 1.98.0（`rust-toolchain.toml` 单一来源）+ `aarch64-unknown-linux-musl` + `--locked` |
| 链接 | zig 0.13.0 `cc -target aarch64-linux-musl`，过滤 `--fix-cortex-a53-843419`，`link-self-contained=no` |
| 结果 | `make package/luci-app-mt5700/compile` rc=0（`time: #129.01#31.19#331.44`） |
| 产物 | `luci-app-mt5700_2.1.3-r1_aarch64_cortex-a53.ipk` 2.68 MB；`luci-i18n-mt5700-zh-cn_*.ipk` 1.2 KB |
| 包内二进制 | `usr/bin/mt5700d` 3.08 MB，`ELF 64-bit LSB executable, ARM aarch64, statically linked` |
| `Depends` | `libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci` |

构建链路上修掉的两个真实缺陷（都会伪装成「构建卡死/产物错架构」）：

1. 拷包时把 `src/rust/target`（本地 2.4 GB、十几万文件）带进 buildroot，包 hash 的 `find|xargs|mkhash` 长时间无输出。
2. 产物定位用 `-name mt5700d` 会先命中 `etc/config/mt5700d`（同名 UCI 配置），把文本文件当二进制做 ELF 判定，误报「宿主架构兜底」。

## 7. 测试与门禁

| 门禁 | 结果（2026-12-15 复跑） |
| --- | --- |
| `cargo test --locked`（Linux / WSL Rust 1.98.0） | 608 项：**606 passed / 0 failed / 2 ignored**（root 下权限用例单独以 `nobody` 通过） |
| `cargo test --locked`（Windows） | **535 passed / 0 failed / 2 ignored**（修复平台 `cfg` 后恢复编译与测试） |
| `cargo clippy --all-targets -- -D warnings` | Windows 与 Linux 双端零告警 |
| Node 测试 | 36 个 `tests/*-test.js` 全绿 |
| `tests/static-check.js` | 5 项全过（JS 语法、JSON、LF/BOM、菜单路由、执行位） |
| 设备脚本 `sh -n` | init.d / uci-defaults / hotplug / sdk-build / audit / e2e / iface 测试脚本全过 |
| mock e2e | **41/41**（修复 mock 模组 Ctrl+Z 即时提交夹具缺陷后恢复全过，见 §8/§11） |
| SDK 交叉编译 | 24.10.8 aarch64 IPK rc=0；2026-12-15 `zigbuild` x86_64-musl release rc=0，WSL 启动冒烟通过 |
| 实机只读基线 | 已采集（见 §11）；写操作/安装回归未执行 |
| CI 远端 | `checks.yml` run `49493140523`（commit `ddd4718`）4 个 job 全部 success（Rust 单测、静态检查与 Node 测试、mock 端到端、许可证审计）；Gitleaks 通过 |

## 8. 未完成项与风险

1. **Task 19 写入/安装类实机回归仍 `blocked`**：已获授权只读采集基线（§11），但未授权在设备写入/安装；当前只有旧版包在跑，新二进制/新 ucode 的安装、启停、USB 拔插、fw4/netifd、升级与卸载回归尚未执行。
2. **设备包管理器是 apk，现有 IPK 不能直接安装**：实机为 ImmortalWRT SNAPSHOT（apk-tools 3.0.5）。Task 18 只本地验证了 24.10.8 的 IPK；25.12/ImmortalWRT 的 APK 产物与四矩阵 CI 尚未核对，需先构建并验证 APK 再谈实机部署。另：分支 `PKG_VERSION/RELEASE` 仍为 `2.1.3-r1`，与设备旧包同版本号，实机验证需注意同版本替换/强制重装语义。
3. **CI 远端结果已核对（2026-12-15）**：手动 `workflow_dispatch` 运行 `checks.yml`（run `49493140523`，commit `ddd4718`）4 个 job 全部 success：Rust 单元测试、静态检查与单元测试、mock 模组端到端、第三方依赖许可证审计；推送触发的 Gitleaks 通过。注意 `checks.yml` 的 push 触发仅限 `main`，特性分支后续每次推送仍需手动 dispatch 或开 PR 才会跑完整门禁。
4. **`tests/dual-ui-mode-test.js` 既有缺陷**：白名单段 `execSync` 未定义，异常被 `catch` 吞掉后 `changed=[]`，非 UI-only 分支假通过。非本次迁移引入，未修（修好后会因本分支的 Rust/init.d/hotplug 改动而失败，需要按分支用途重设白名单）。
5. **mock e2e 的 `+CMGS` 时序夹具缺陷已修复**：根因是 mock 模组只按 `\r` 切行，而后端对以 `Ctrl+Z`(0x1A) 结尾的两段式 PDU 按 AT 约定不追加 CR，导致 PDU 滞留缓冲直到下一条命令的 CR 才一起送出；mock 现于输入态收到 0x1A 时即时回执，本地复跑 **41/41**（此前 38~39/41 的短信时序失败均由此而来）。真实 AT 通道与短信事务仍需 Task 19 覆盖；e2e 通过 `MT5700_TEST_RPC_PORT` 测试开关走回环 TCP，未覆盖 ubus 传输层本身（ubus 传输由单测与 Task 7 的 WSL 真实 ubusd 端到端覆盖）。
6. **时区/热插拔/防火墙等真实系统集成未实测**：`fw4 firewall.reload`、netifd `up/has_address`、内核 uevent 订阅、`modprobe`/`new_id` 绑定只在等价/模拟环境验证过。
7. **`tests/mock-modem/simulate-push.js` 夹具已过时**：它仍通过假 `uci` 可执行文件/文本注入配置，而后端早已改为纯 Rust 读取真实 UCI 目录（`MT5700_UCI_DIR`）；该脚本不在 CI 中，本轮仅同步了测试 RPC 端口开关，未完成 UCI 目录改造。

## 9. 实机验收清单（Task 19 待执行）

已采集只读基线（§11）后，在获得写入授权的设备上按序执行，每步留日志：

1. 先产出适配设备的 APK（25.12/ImmortalWRT SNAPSHOT，`aarch64_cortex-a53`）。安装：`apk add --allow-untrusted ./<arch>-luci-app-mt5700-*.apk ./<arch>-luci-i18n-mt5700-*.apk`（若同版本号被跳过，使用 `--force-reinstall` 或先提升 `PKG_RELEASE`），确认 `Depends`（`libc, ubus, netifd, firewall4, ucode-mod-ubus, ucode-mod-uci`）可解析、无 `uninstallable arch`；opkg 系统用对应 IPK。
2. `uci show mt5700d`、`/etc/init.d/mt5700d enable && start`，确认 procd 实例起来、`ubus list | grep mt5700d` 有对象、无 127.0.0.1:8765 监听。
3. `ubus call mt5700d at '{"cmd":"ATI"}'` 与前端页面各调一次，确认 RPC 走 ubus 不再是 TCP/nc；再验证配置 `websocket_auth_key` 后 CLI `--on-uplink` 与前端仍正常。
4. USB 拔插三次，确认 `--hotplug-usb` 只在 `ACTION=add` 触发、`new_id` 绑定、`/dev/ttyUSB*` 与 by-id 链接稳定。
5. 自动拨号 → `ifstatus` 拿到 v4/v6 → 断网恢复 → 默认路由与 DNS 变化符合预期；改 DNS 后 `reload_service` 能更新 resolv.conf。
6. `fw4` 规则存在且 `ubus call firewall reload` 成功；旧规则 `at_webserver_wan_*` 与历史 `at_rpc_wan_allow` 已被清理，且不再生成 RPC 端口放行规则。
7. 旧版本升级：`/etc/config/at-webserver` 迁移到 `/etc/config/mt5700d`，`/etc/mt5700d/migrate-state` 为 `version=2`。
8. `apk del` / `opkg remove` 后确认停服、`disable`、`/etc/rc.d/S99mt5700d` 与 `K10` 链接被清，`/etc/config/mt5700d` 保留。
9. 连续运行 ≥24h，检查 RSS、日志速率、无 panic/重启循环（rubric ≥1.5）。

## 10. 复现方式

```sh
# Shell 依赖扫描（本报告 §2–§4 的数字来源）
sh scripts/audit-shell-deps.sh            # 默认基线 69398b3
sh scripts/audit-shell-deps.sh <BASE_REF>

# Rust 测试
cd src/rust && cargo test --locked

# Node 测试与静态检查
node tests/static-check.js
for f in tests/*-test.js; do node "$f"; done

# aarch64 打包（需要 OpenWrt SDK；CI 用 openwrt/sdk 镜像）
MT5700_SDK_DIR=/path/to/openwrt-sdk-aarch64 \
  SDK_BUILD_PHASE=build OUT_DIR=./out \
  sh scripts/sdk-build.sh aarch64_cortex-a53 aarch64-unknown-linux-musl 24.10.8
```


## 11. 2026-12-15 续推记录（审查发现、修复与实机只读基线）

### 11.1 审查发现并修复的问题

| 优先级 | 问题 | 修复 |
| --- | --- | --- |
| 阻塞 | Windows 宿主编译失败：`migrate`/`modemif`/`poststart`/`uplink` 无条件引用 Linux-only 模块，`system::firewall` 整模块被 `cfg(linux)` 门控 | `system::firewall` 改为跨平台纯 UCI 逻辑（仅 `reload_via_ubus*`/`apply_startup`/`cleanup_and_reload` 及 ubus reload 测试限 Linux）；`modemif::UbusIfaceOps`、`migrate` 的 ubus/进程清理、`poststart` 的 ubus/usbserial/process 调用按平台分支；非 Linux `reload_firewall`/`connect_ops`/`query_has6` 提供明确降级 |
| 阻塞 | 非 Unix `FileLock` 占位实现不创建增量文件，`Uci::commit` 在无 delta 时 `truncate_in_place` 报 NotFound（Windows `default_options_block_module_and_do_not_allow_rpc` 暴露） | 非 Unix 锁在 `create=true` 时按 Unix 语义创建增量文件 |
| 高 | spec 开放问题 5 未关闭：生产仍监听 TCP 8765，ucode 仍读 `websocket_port` 并做 `/proc/net/tcp` 预检；端口换绑/非回环监听时会误报「后端未运行」，且防火墙仍生成 `at_rpc_wan_allow` | 移除生产 TCP 监听与 `websocket_port/bind/allow_wan` 业务语义（旧 UCI 键忽略、配置解析保留 `auth_key`/`cellscan_timeout`）；ucode 删除 `tcpHasListen`/`toHexUpper`/端口预检，仅保留 15s 熔断；防火墙不再生成 `at_rpc_wan_allow` 并继续清理历史规则；前端配置页移除失效字段；e2e 改由显式 `MT5700_TEST_RPC_PORT` 启用固定回环测试传输 |
| 中 | USB hotplug 丢失原 `ACTION=add` 过滤，`remove/bind/unbind` 也会等 10 秒并触发 on_uplink | `poststart::hotplug_usb` 增加 `usb_hotplug_matches(action, product)`（允许空 ACTION 供手动执行）并补单测 |
| 中 | 配置 `websocket_auth_key` 后，CLI `--on-uplink`/`--reload-config`/`--hotplug-iface` 直连 `mt5700d.at` 未带密钥，IPv6 判定永远失败 | `poststart::query_has6` 从 UCI 读取 `websocket_auth_key` 并随 `at` 参数传入 |
| 中 | `--reload-config` 未复刻旧 `apply_dns_restart`：DNS 改动后已取址接口不 ifup，resolv.conf 可能不更新 | DNS 改动/清除列表去重后，对有地址接口调用 `ops.up`，失败记日志 |
| 中 | 设备使用 apk-tools 3.0.5，`pre-deinstall`/`post-deinstall` 不传 `$1`，`prerm`/`postrm` 的 `$1=remove` 分支在 apk 下永不命中 | 钩子新增空参数分支且仅当 `command -v apk` 时生效（opkg 语义不变），`package-hooks-test` 补断言；设备 apk 实际由 `default_prerm` 先停服/disable，本分支做幂等兜底 |
| 高 | mock e2e 两个短信用例超时（两段式第二步、`sms send`）：mock 只按 `\r` 切分命令，后端对以 Ctrl+Z 结尾的 PDU 不补 CR，提交滞留在缓冲区直到下一条命令的 CR 才被一起送出 | mock 在 `awaitingPdu` 输入态收到 `0x1A` 时立即截取 PDU 提交并回 `+CMGS: 1\r\nOK\r\n`，不依赖后续 CR；e2e 恢复 41/41 |
| 低 | `system/route.rs` 在 musl target 使用 `libc::time_t` 触发 deprecation 警告 | 改为 `as _`，Linux musl release/clippy 零告警 |

### 11.2 实机只读基线（仅只读命令）

| 项 | 只读采集结果 |
| --- | --- |
| 系统 | ImmortalWRT SNAPSHOT `r0-5df3093`，Linux 6.18.60，aarch64_cortex-a53，board `hiveton,h5000m` |
| 包管理器 | `apk-tools 3.0.5`（无 `opkg`）；已装 `luci-app-mt5700-2.1.3-r1`（Dec 6 构建，迁移前代码） |
| 现网脚本 | `/etc/init.d/mt5700d` 1657 行、`mt5700.uc` 1518 行、旧 `on-uplink.sh`/`migrate-legacy.sh` 仍在；`/etc/uci-defaults` 为空（已执行） |
| 服务进程 | `/usr/bin/mt5700d` pid 7426 运行中，7 线程，VmRSS 约 2916 kB；`service list` 显示 procd 实例正常、respawn_count=0 |
| ubus | 只有 rpcd 的 `mt5700` 对象，无 `mt5700d`（符合旧版）；socket `/var/run/ubus/ubus.sock` |
| 配置 | `/etc/config/mt5700d` 与仓库默认配置 `diff` 为空（含历史 `websocket_port '8765'` 等键） |
| 网络 | `MT5700M`（eth2）已取得 IPv4 地址与默认路由，DNS 为 `119.29.29.29`/`223.5.5.5`；`MT5700Mv6`（@MT5700M）存在；WAN zone 成员含 MT5700M/MT5700Mv6/wan/wan6 |
| 串口 | `/dev/ttyUSB0..3` 存在；`/dev/serial/by-id` 4 个链接：`usb-3466:3301-if12` 等（协议号 12/13/14/1c，iSerial 已脱敏），命名与新 `system/serial.rs` 规则一致 |
| ucode 模块 | `/usr/lib/ucode/` 含 `ubus.so`/`uci.so`/`rtnl.so`/`uloop.so`；`ucode -e` 只读实测 `require('ubus').connect().call(...)` 返回对象、`require('uci').cursor().get_all('mt5700d')` 返回 `{config}` |

### 11.3 本轮验证结果

- Windows：`cargo test --locked` 535 passed / 0 failed / 2 ignored；`cargo clippy --locked --all-targets -- -D warnings` 零告警。
- Linux（WSL Debian，Rust 1.98.0）：`cargo test --locked` 605 passed / 1 failed（root 下权限用例 `atomic_write_preserves_target_on_permission_error`，以 `nobody` 单独执行通过，合计 606 passed / 0 failed / 2 ignored）；`cargo clippy --locked --all-targets -- -D warnings` 零告警。
- Linux 交叉构建：`cargo zigbuild --locked --release --target x86_64-unknown-linux-musl` rc=0；二进制在 WSL `--version` 输出 `mt5700d 2.1.3 (rustc stable)`，无 ubusd 启动 4 秒冒烟正常重试且无 TCP 监听，SIGTERM 正常退出。
- Node：36 个 `tests/*-test.js` 全绿；`tests/static-check.js` 5 项全过；设备脚本与测试脚本 `sh -n` 全过。
- mock e2e：修复 mock 模组两段式 PDU 提交夹具后，`MT5700_E2E_RPC_PORT=18768 bash tests/mock-modem/run-e2e.sh` **41/41 通过**（两段式第二步、`sms send` 两项恢复）；后端日志确认仅测试回环端口监听、生产路径无 TCP。
- CI 远端：`checks.yml` 手动 dispatch（run `49493140523`，commit `ddd4718`）4 个 job 全部 success；Gitleaks 推送扫描通过。
- 未执行：真机安装/写入类回归（无授权）、APK 产物构建。
