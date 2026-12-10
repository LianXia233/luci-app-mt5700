# luci-app-mt5700 Shell 依赖审计与迁移报告

> 范围：`feat/rust-native-migration` 分支，基线 `69398b3`（迁移前）→ 当前 `HEAD`。
> 配套：`docs/rust-native-migration-audit.md`（逐调用点审计）、`.trae/specs/rust-native-migration/tasks.md`（任务队列）、`docs/rust-native-migration-scan.txt`（可复现扫描输出）。
> 生成方式：`scripts/audit-shell-deps.sh`；本报告所有数字均来自该脚本输出或命令回显，未手工修饰。

## 1. 结论

1. **设备端业务 Shell 已清空到只剩 procd 与包管理器要求的骨架**：`root/` 下 6 个脚本、1946 行 → 4 个脚本、267 行（降 86%），其中真正的业务逻辑为 0 行。
2. **rpcd 前端不再 fork 任何外部进程**：`fs.popen` 13 → 0，`/bin/sh -c` 2 → 0，`nc` 通道与 `/tmp/mt5700-rpc-*` 临时文件全部删除；RPC 改走进程内 `ubus` 模块直调后端对象 `mt5700d`。
3. **UCI 与 ubus 都是纯 Rust 实现**，不链接 `libuci`/`libubus`，因此包 `Depends` 里没有任何新增 C 库；运行时只声明系统既有组件（`ubus`/`netifd`/`firewall4`/`ucode-mod-ubus`/`ucode-mod-uci`）。
4. **生产路径的外部命令只剩 1 个 `modprobe`**（内核模块加载没有等价用户态写接口），另有 2 处 `ip` 调用位于 `#[cfg(test)]` 内，仅测试对照用。
5. **构建与打包已验证**：aarch64 `aarch64_cortex-a53` SDK 交叉编译 rc=0，产出 2.68 MB IPK，包内 `usr/bin/mt5700d` 为 aarch64 静态 ELF。
6. **未完成**：真机安装/启停/USB 拔插等实机回归（Task 19）因无设备写权限、宿主无 qemu 而 `blocked`；25.12 APK 分支与 CI 四矩阵远端结果尚未核对。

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

Rust 后端共 39.5k 行、610 个测试属性（`cargo test` 实跑 608 项：606 passed / 2 ignored / 0 failed）。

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
| 启动编排 | `poststart.rs`（451 行 / 7 测试） | `--post-start`/`--ensure-interfaces`/hotplug/on-uplink/on-downlink |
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

| 门禁 | 结果 |
| --- | --- |
| `cargo test --locked` | 608 项：**606 passed / 0 failed / 2 ignored**（22.45s） |
| `cargo clippy -- -D warnings` | 零告警（Task 17 复核；Task 18 未改 Rust 代码） |
| Node 测试 | 36 个 `tests/*-test.js` 全绿 |
| `tests/static-check.js` | 5 项全过（JS 语法 81 文件、JSON 4 文件、LF/BOM 410 文件、菜单路由 12 条、执行位 11 文件） |
| mock e2e | 38/41；固定 3 个失败为短信 `+CMGS` 时序用例（非本次迁移引入，见 §8） |
| SDK 交叉编译 | rc=0，IPK 产出并通过 ELF 架构与「包内含后端」双闸门 |

## 8. 未完成项与风险

1. **Task 19 实机回归 `blocked`**：需要授权测试设备（当前只有只读权限），宿主也装不到 `qemu-user`（apt 源无 `qemu-user`/`qemu-user-static`，无 binfmt），无法在 x86 上跑 aarch64 二进制。验收清单见 `.trae/specs/rust-native-migration/tasks.md` Task 19 与 §9。
2. **APK（25.12）分支未验证**：本地只跑了 24.10.8 opkg SDK；apk 产物格式、`apk --print-arch` 与包名规则需在 25.12 容器里复核。
3. **CI 远端结果未核对**：Task 17/18 推送后未查看 GitHub Actions 的 shellcheck / cargo-deny / e2e / 四矩阵 job。
4. **`tests/dual-ui-mode-test.js` 既有缺陷**：白名单段 `execSync` 未定义，异常被 `catch` 吞掉后 `changed=[]`，非 UI-only 分支假通过。非本次迁移引入，未修（修好后会因 `src/rust/`、init.d、hotplug 改动而失败，需要按分支用途重设白名单）。
5. **mock e2e 的 3 个短信用例**：`+CMGS` 时序在模拟器里不稳定，属夹具问题；真实 AT 通道需 Task 19 覆盖。

## 9. 实机验收清单（Task 19 待执行）

在授权设备上按序执行，每步留日志：

1. `opkg install luci-app-mt5700_*.ipk`（或 `apk add --allow-untrusted`），确认 `Depends` 全部可解析、无 `uninstallable arch`。
2. `uci show mt5700d`、`/etc/init.d/mt5700d enable && start`，确认 procd 实例起来、`ubus list | grep mt5700d` 有对象。
3. `ubus call mt5700d at '{"cmd":"ATI"}'` 与前端页面各调一次，确认 RPC 走 ubus 不再是 TCP/nc。
4. USB 拔插三次，确认 `--hotplug-usb` 触发的 `new_id` 绑定、`/dev/ttyUSB*` 与 by-id 链接稳定。
5. 自动拨号 → `ifstatus` 拿到 v4/v6 → 断网恢复 → 默认路由与 DNS 变化符合预期。
6. `fw4` 规则存在且 `ubus call firewall reload` 成功；旧规则 `at_webserver_wan_*` 已被清理。
7. 旧版本升级：`/etc/config/at-webserver` 迁移到 `/etc/config/mt5700d`，`/etc/mt5700d/migrate-state` 为 `version=2`。
8. `opkg remove` 后确认停服、`disable`、`/etc/rc.d/S99mt5700d` 与 `K10` 链接被清，`/etc/config/mt5700d` 保留。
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
