# luci-app-mt5700 外部命令 / 子进程 / Shell 调用审计（Rust 原生化重构准备）

- 仓库根：`C:\Users\LX233\Documents\Trae-CN\temp_20261203_01\luci-app-mt5700`
- 性质：**只读审计**，未修改任何文件。
- 方法：ripgrep 多轮搜索 `Command::new` / `process::Command` / `fs.popen` / `popen` / `system(` / `sh -c` / `/bin/sh` / `/bin/ash` / `"nc"` / `timeout` / `spawn_blocking` / `std::fs` / `tokio::fs` / `read_link` / `read_dir` / `/sys` / `/proc` / `/dev` / `/etc/config` / `/var/run` / `nix::` / `libc::`。
- 覆盖：`src/rust/src/**/*.rs` 全部 32 个文件 + `root/usr/share/rpcd/ucode/mt5700.uc`。
- 每条记录字段：①文件路径+行号 ②所在函数/模块 ③外部程序或系统操作 ④执行目的（业务含义）⑤输入与输出 ⑥调用链与触发条件 ⑦是否业务逻辑 ⑧是否可完全迁移到 Rust 原生 API（含推荐接口）⑨迁移风险 ⑩兼容性要求 ⑪验收方式。
- 行号以源码 `cat -n` 为准；ucode 文件实际 1518 行（任务描述的 1443 行是近似值）。

---

## 【A】Rust 后端 `src/rust/src/`

### A.1 atclient.rs（1650 行）

> 文件内仅 1 处子进程调用；其余 AT 收发走 transport（TCP/串口），见 transport.rs / serial_linux.rs。

**A1 — atclient.rs:1334-1343｜`async fn notify_uplink_ready`**
1. 文件+行号：`src/rust/src/atclient.rs:1335`（`const HOOK = "/usr/libexec/mt5700d/on-uplink.sh"`）、`:1336`（`Path::new(HOOK).exists()`）、`:1339`（`tokio::process::Command::new(HOOK).status().await`）。
2. 所在函数/模块：`notify_uplink_ready`（atclient 拨号模块）。
3. 外部程序/系统操作：执行外置脚本 `/usr/libexec/mt5700d/on-uplink.sh`（无参数）；先 stat 探测是否存在。
4. 执行目的：拨号成功/链路已就绪后触发「上行就绪」钩子，供包外脚本联动（如刷新 ddns、防火墙、上报在线状态）。
5. 输入与输出：无入参；输出仅取脚本退出码（写日志），不影响调用方返回值。
6. 调用链与触发条件：`atclient` 自动拨号 `ensure_online` 成功路径 → L587（开关/方式已处于期望状态，直接判定在线）与 L657（数据面确认 PDP 就绪）各调用一次 `notify_uplink_ready().await`；每次成功确认在线都会触发。
7. 是否业务逻辑：**是**。
8. 是否可完全迁移到 Rust 原生 API：**部分**。Rust 侧 `tokio::process::Command` 已是原生；但钩子本身是包提供的 shell 脚本（包间扩展点），完全去 shell 化需把钩子逻辑迁入 Rust 或改走 ubus 事件广播。推荐：保留外置脚本钩子（兼容现有部署），但必须加超时；可选演进为 `ubus send` 事件由外部订阅。
9. 迁移风险：**当前 `status().await` 无超时，脚本挂起会永久阻塞拨号确认任务**；并发多次拨号确认可能并发触发脚本。改 ubus 需保证订阅方就绪且不丢事件。
10. 兼容性要求：钩子路径 `/usr/libexec/mt5700d/on-uplink.sh`、「存在才执行」、「无参数」、「退出码仅记录不阻断」语义必须保留。
11. 验收方式：放一个 `on-uplink.sh` 仅 `touch /tmp/mt5700-uplink-marker`，拨号成功后确认 marker 生成且日志记录退出码 0；删除脚本时不报错；构造一个 `sleep 30` 的脚本验证超时后拨号任务不被卡死。

---

### A.2 config.rs（1401 行）

**A2 — config.rs:738-748｜`pub async fn uci_values`**
1. `src/rust/src/config.rs:742`。
2. 函数：`uci_values`（返回 `UciReader`）。
3. 外部程序：`uci show mt5700d`（`tokio::process::Command`），外层包 `tokio::time::timeout(5s)`。
4. 目的：一次性取回整个 `mt5700d` UCI 配置段，解析成内存 key-value（含 `schedule.*` list）。
5. 输入：固定参数 `["show","mt5700d"]`；输出：stdout 文本 → 逐行切 `key=value` 解析；超时或非 0 退出返回 `Err`。
6. 调用链：`load_config()`（config.rs:917）在 `mt5700d::run()` 启动时调用一次，且检测到 `/etc/config/mt5700d` mtime 变化时 reload 再次调用。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。推荐 `libuci` FFI（`uci_alloc_context` / `uci_load` / `uci_lookup` / `uci_foreach_element`），可用 `libuci-sys` 或自写 FFI；不建议手解析 `/etc/config/mt5700d`（有 `config schedule 'xxx'` 多 section + list 语义）。
9. 迁移风险：libuci 非线程安全，需每任务独立 context 或全局锁；并发 reload 需串行化；list 多值顺序必须保持。
10. 兼容性：必须解析全部现有 key（含 `schedule.N.*` list），缺省值回落行为与 5s 超时语义不变。
11. 验收：对同一 `/etc/config/mt5700d`，FFI 读出的键值集合（含 list 顺序）与 `uci show mt5700d` 输出逐行 diff 完全一致；注入 mtime 变化验证 reload。

**A3 — config.rs:733-735｜`fn env_nonempty`**
1. `src/rust/src/config.rs:734`（`std::env::var(key)`）。
2. 函数：`env_nonempty`。
3. 系统操作：读取进程环境变量（`MT5700_*` 等覆盖项）。
4. 目的：允许用环境变量覆盖 UCI 配置（开发/测试/容器内调试）。
5. 输入：env key；输出：trim 后字符串，空视为未设置。
6. 调用链：配置解析阶段各字段读取时调用（如串口/端口覆盖）。
7. 业务逻辑：**是**（环境覆盖是产品支持的调试机制）。
8. 可原生迁移：**是**（已是 `std::env`，原生，无需迁移）。
9. 风险：`std::env::var` 读全局 env 有竞态（若别处 set_var）；本进程无并发写 env，可接受。
10. 兼容性：覆盖优先级（env > UCI > 默认）必须保持。
11. 验收：设置 `MT5700_AT_PORT=/dev/ttyUSB3` 启动，确认配置值被覆盖。

> 路径字面量（非 IO 调用点，仅供参考）：`config.rs:23` `PREFERRED_AT_PORT="/dev/ttyUSB1"`（默认串口偏好），最终 IO 发生在 serial_linux.rs。

---

### A.3 usage.rs（1039 行）

> 外部命令 3 处（`uci`），系统文件/sysfs 操作 8 处（已用 `std::fs`）。注释 L599 提到 `/proc/net/dev`，但实际代码**没有**读 /proc，全部走 sysfs。

**A4 — usage.rs:371-379｜`fn uci_show`**
1. `src/rust/src/usage.rs:371`。
2. 函数：`uci_show(pkg)`（模块私有，同步阻塞）。
3. 外部程序：`uci -q show <pkg>`（`std::process::Command`，同步 fork）。
4. 目的：在流量采样时解析 `firewall` 与 `network` 配置，定位 WAN 侧 zone/设备（用于 netdev 来源判定的兜底）。
5. 输入：`pkg` ∈ {"firewall","network"}；输出：stdout 文本交给闭包逐行解析。
6. 调用链：`UsageTracker::sample()` 热路径每个采样周期调用 2 次（firewall + network）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。推荐 libuci FFI（同 A2）；或改用 `fw3`/netlink 解析 interface，但 UCI 解析最直接。
9. 风险：**同步 `Command::output` 阻塞当前线程**（虽在 spawn_blocking 内，但每周期 2 次 fork 开销大）；采样频率高时 CPU 压力明显。
10. 兼容性：解析出的 zone→device 映射语义必须与 `uci show` 文本一致。
11. 验收：同一时刻 `uci show firewall`/`network` 文本解析结果与 libuci 解析结果 diff 一致；确认采样循环不再 fork（strace 无 `uci` 子进程）。

**A5 — usage.rs:381-389｜`async fn uci_set_config`（set）**
1. `src/rust/src/usage.rs:383`。
2. 函数：`uci_set_config(key, value)`。
3. 外部程序：`uci set <key>=<value>`（`tokio::process::Command`）。
4. 目的：把「月重置日」「流量来源」写回 UCI（`mt5700d.config.usage_reset_day` / `usage_source`）。
5. 输入：key+value 拼接成 `"{key}={value}"` 单个 arg；输出：取退出码。
6. 调用链：`UsageTracker::control()` 处理 `usage_ctl` RPC 的 `set_reset_day` / `set_source` 动作时（L760、L776）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。libuci FFI（`uci_set` / `uci_commit`）。
9. 风险：set 后未 commit 则不持久（当前紧跟 commit），FFI 须保持 set+commit 原子语义。
10. 兼容性：写入的 key 名、值格式不变。
11. 验收：发 `usage_ctl set_reset_day day=15` 后 `uci get mt5700d.config.usage_reset_day` 返回 15。

**A6 — usage.rs:391｜`uci_set_config`（commit）**
1. `src/rust/src/usage.rs:391`。
2. 同上函数。
3. 外部程序：`uci commit mt5700d`（`tokio::process::Command`）。
4. 目的：把 A5 的 set 落盘到 `/etc/config/mt5700d`。
5. 输入：固定 `["commit","mt5700d"]`；输出：退出码。
6. 调用链：紧跟在 `uci set` 之后（同函数内）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci `uci_commit`）。
9. 风险：与 schedconfig/qqbind/qqqr 的并发 commit 竞争（UCI 文件锁），FFI 需加进程内锁或依赖 libuci 自带锁。
10. 兼容性：commit 范围只 `mt5700d`，不能波及其它包。
11. 验收：set+commit 后重启进程，值仍在（落盘成功）。

**A7 — usage.rs:156｜`fn read_counter`（sysfs 读）**
1. `src/rust/src/usage.rs:156`（`std::fs::read_to_string(path)`）。
2. 函数：`read_counter(path)`。
3. 系统操作：读 sysfs 文件 `/sys/class/net/<dev>/statistics/rx_bytes` 或 `tx_bytes`。
4. 目的：取网卡字节计数器，计算周期增量。
5. 输入：构造好的 sysfs 路径；输出：u64 字节数。
6. 调用链：`read_counters_netdev_blocking`（L500，spawn_blocking）+ `netrate` RPC 热路径（每次查询读 2 个文件）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。保持 `std::fs::read_to_string` 即可；可选 rtnetlink 取统计但 sysfs 更轻量。
9. 风险：网卡消失时文件读失败（已处理为 0）；高频读 sysfs 无阻塞（page cache）。
10. 兼容性：rx/tx 字节语义、缺失回落 0 不变。
11. 验收：`cat /sys/class/net/.../statistics/rx_bytes` 与返回值一致。

**A8 — usage.rs:163｜`fn netdev_usable`（sysfs exists）**
1. `src/rust/src/usage.rs:163`（`Path::new(...).exists()`）。
2. 函数：`netdev_usable(dev)`。
3. 系统操作：检查 `/sys/class/net/<dev>/statistics/rx_bytes` 是否存在（判定网卡可用）。
4. 目的：netrate RPC 前确认设备存在，避免无谓读失败。
5. 输入：设备名；输出：bool。
6. 调用链：`netrate` RPC 处理（rpcserver 转发到 usage）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：exists 与后续 read 之间网卡消失（TOCTOU），read 已容错。
10. 兼容性：—。
11. 验收：传不存在设备返回 false。

**A9 — usage.rs:267｜`fn usb_netdev`（read_dir /sys/class/net）**
1. `src/rust/src/usage.rs:267`（`std::fs::read_dir("/sys/class/net")`）。
2. 函数：`usb_netdev()`。
3. 系统操作：枚举 `/sys/class/net` 目录。
4. 目的：找出 USB 总线的网卡（供 usage 来源=modem 时选计数网卡）。
5. 输入：无；输出：设备名列表（过滤后）。
6. 调用链：`resolve_netdev` 来源 modem 分支（L252）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：read_dir 期间网卡热插拔，已用 collect 快照化。
10. 兼容性：—。
11. 验收：插 USB 网卡后能枚举到。

**A10 — usage.rs:275｜`usb_netdev`（canonicalize）**
1. `src/rust/src/usage.rs:275`（`std::fs::canonicalize`）。
2. 同上。
3. 系统操作：解析 `/sys/class/net/<name>/device` 符号链接，判断是否包含 `usb`。
4. 目的：识别 USB 总线网卡。
5. 输入：设备名；输出：canonical 路径字符串。
6. 调用链：同 A9。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：symlink 解析失败已容错。
10. 兼容性：判定字符串包含 `usb` 的规则不变。
11. 验收：对比 `readlink -f /sys/class/net/<x>/device`。

**A11 — usage.rs:457｜`UsageState::load_state`（metadata）**
1. `src/rust/src/usage.rs:457`（`std::fs::metadata(path)`）。
2. 函数：`load_state`。
3. 系统操作：取 `/tmp/mt5700-usage.json` 或 `/etc/mt5700d-usage.json` 的大小。
4. 目的：状态文件过大/损坏时跳过加载。
5. 输入：路径常量（L71 `USAGE_VOL_PATH`、L73 `USAGE_FLASH_PATH`）；输出：文件大小。
6. 调用链：`UsageTracker::new`（main.rs:151 spawn_blocking）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：metadata 与 read 之间文件被替换（低概率）。
10. 兼容性：路径常量不变。
11. 验收：构造超大文件确认被跳过。

**A12 — usage.rs:463｜`load_state`（read_to_string）**
1. `src/rust/src/usage.rs:463`。
2. 同上。
3. 系统操作：读状态 JSON 文件（优先 `/tmp`，回落 `/etc`）。
4. 目的：恢复上次累计流量/重置日，避免重启清零。
5. 输入：路径；输出：JSON 文本 → 反序列化。
6. 调用链：同 A11。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：JSON 损坏返回 Err（已处理）。
10. 兼容性：JSON schema 不变。
11. 验收：预置状态文件启动，确认累计值恢复。

**A13 — usage.rs:484｜`fn write_file`（write）**
1. `src/rust/src/usage.rs:484`（`std::fs::write(path, body)`）。
2. 函数：`write_file`。
3. 系统操作：写状态 JSON 到 `/tmp/mt5700-usage.json`（常驻）或 `/etc/mt5700d-usage.json`（持久化，persist_on 时）。
4. 目的：保存累计状态。
5. 输入：路径+序列化 JSON；输出：无。
6. 调用链：`persist_write`（spawn_blocking，L665/L695）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。建议写 `/etc` 时用「写临时文件 + rename」原子替换（当前直接 write，断电可能半写）。
9. 风险：直接覆写非原子，断电损坏 → 建议原子写。
10. 兼容性：路径与文件格式不变。
11. 验收：persist_on 后 `/etc/mt5700d-usage.json` 更新。

**A14 — usage.rs:488｜`fn remove_file`（remove_file）**
1. `src/rust/src/usage.rs:488`（`std::fs::remove_file(path)`）。
2. 函数：`remove_file`。
3. 系统操作：删除 `/etc/mt5700d-usage.json`（persist_off 时）。
4. 目的：关闭持久化时清除 flash 上的状态副本。
5. 输入：`USAGE_FLASH_PATH`；输出：无。
6. 调用链：`control` persist_off 分支。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：文件不存在时报错已忽略。
10. 兼容性：—。
11. 验收：persist_off 后文件消失。

> spawn_blocking 包装点（非外部调用本身，但承载阻塞 IO，迁移时需保持异步边界）：usage.rs:603（read_counters）、:665（persist_write）、:695（写 volatile）。这些是阻塞 IO 的异步隔离，改原生后部分可去掉 spawn_blocking。

---

### A.4 schedconfig.rs（416 行）

**A15 — schedconfig.rs:328｜`pub async fn write_schedule_uci`（set 循环）**
1. `src/rust/src/schedconfig.rs:328`。
2. 函数：`write_schedule_uci(d)`。
3. 外部程序：`uci set mt5700d.<section>.<opt>=<val>`（`tokio::process::Command`），按 DTO 每个字段循环调用。
4. 目的：把前端下发的调度计划写入 UCI（先删旧 section 再逐条 set）。
5. 输入：`arg` 字符串；输出：退出码。
6. 调用链：rpcserver 处理 `schedule` set（rpcserver.rs:1101）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。libuci FFI（`uci_set` 循环 + 一次 `uci_commit`）。
9. 风险：多次 fork（字段数 N 次）；中途失败留下半写状态，需 transaction 语义。
10. 兼容性：UCI section 命名（`schedule.<n>`）与字段名不变，前端依赖。
11. 验收：下发一组 schedule 后 `uci show mt5700d` 与迁移前逐字段一致。

**A16 — schedconfig.rs:333｜`write_schedule_uci`（commit）**
1. `src/rust/src/schedconfig.rs:333`。
2. 同上。
3. 外部程序：`uci commit mt5700d`。
4. 目的：落盘。
5. 输入：固定；输出：退出码。
6. 调用链：紧跟 set 循环后。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci `uci_commit`）。
9. 风险：与其它模块并发 commit 竞争（见 A6）。
10. 兼容性：只 commit `mt5700d`。
11. 验收：重启后 schedule 仍在。

---

### A.5 localtime.rs（531 行）

**A17 — localtime.rs:169｜`fn resolve`（env::set_var）**
1. `src/rust/src/local.rs` 实为 `localtime.rs:169`（`std::env::set_var("TZ", tz)`）。
2. 函数：`resolve`。
3. 系统操作：写进程环境变量 `TZ`（仅启动时一次）。
4. 目的：让 `chrono::Local` / libc 按系统时区工作。
5. 输入：解析出的 TZ 字符串；输出：无。
6. 调用链：`init()`（main.rs:100 spawn_blocking，启动时一次）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。注意 std::env::set_var 非线程安全，必须在单线程启动早期调用（当前满足）。
9. 风险：必须在任何其它线程读 TZ 前完成；当前在 async 运行时起 task 前调用，OK。
10. 兼容性：TZ 写入只影响本进程，不写系统文件。
11. 验收：启动后 `chrono::Local::now()` 偏移与系统一致。

**A18 — localtime.rs:225｜`fn system_tz_string`（env::var）**
1. `src/rust/src/localtime.rs:225`。
2. 函数：`system_tz_string`。
3. 系统操作：读 `TZ` 环境变量。
4. 目的：取已设置的时区串（fallback 链中的一环）。
5. 输入：固定 key；输出：TZ 串。
6. 调用链：`now_with_offset` 取偏移时调用。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

**A19 — localtime.rs:242｜`fn read_etc_tz`（read_to_string /etc/TZ）**
1. `src/rust/src/localtime.rs:242`。
2. 函数：`read_etc_tz`。
3. 系统操作：读 `/etc/TZ` 文件。
4. 目的：OpenWrt 系统时区文件（fallback：UCI 读不到时用 /etc/TZ）。
5. 输入：固定路径；输出：文件内容 trim。
6. 调用链：`resolve()` fallback 链。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。保持 `std::fs::read_to_string`。
9. 风险：文件不存在已容错。
10. 兼容性：必须读 `/etc/TZ`（OpenWrt 约定）。
11. 验收：对比 `cat /etc/TZ`。

**A20 — localtime.rs:257-259｜`fn read_uci_timezone`（Command uci get）**
1. `src/rust/src/localtime.rs:258`。
2. 函数：`read_uci_timezone`。
3. 外部程序：`uci -q get system.@system[0].timezone`（`std::process::Command`，同步）；依次尝试 `/sbin/uci`、`/usr/bin/uci`、`uci` 三个二进制路径（L251-256 find_uci）。
4. 目的：取 OpenWrt 系统时区（首选来源）。
5. 输入：固定参数；输出：stdout（timezone 值或 zonename）。
6. 调用链：`resolve()` 启动时一次。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。libuci FFI 读 `system.@system[0].timezone` / `zonename`；或直接解析 `/etc/config/system`。推荐 libuci。
9. 风险：同步阻塞（在 spawn_blocking 内，仅启动一次，可接受）；多路径探测需保留（不同固件 uci 位置不同）。
10. 兼容性：必须支持 `/sbin/uci`、`/usr/bin/uci`、`uci` 三种路径；fallback 到 /etc/TZ 的优先级不变。
11. 验收：`uci get system.@system[0].timezone` 与进程解析出的时区一致；删掉 uci 二进制时回落到 /etc/TZ。

**A21 — localtime.rs:281-283｜`fn libc_offset_secs`（libc syscall）**
1. `src/rust/src/localtime.rs:281`（`libc::time`）、`:283`（`libc::localtime_r`），`#[cfg(unix)]`。
2. 函数：`libc_offset_secs`。
3. 系统操作：libc FFI 取本地时间与 UTC 偏移。
4. 目的：当无 chrono tz 数据库时，用 libc 计算当前时区偏移（fallback）。
5. 输入：无；输出：秒偏移。
6. 调用链：`now_with_offset` 计算偏移时调用。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生 FFI）**。保持 libc；或迁移到 `iana-time-zone` / `tz` crate 纯 Rust 解析，但 OpenWrt 可能无 tzdata，libc localtime 更稳。
9. 风险：libc 非线程安全（localtime_r 是线程安全版本，已用 _r）。
10. 兼容性：偏移计算结果必须与 `date +%z` 一致。
11. 验收：对比系统 `date` 输出偏移。

---

### A.6 qqbind.rs（335 行）

**A22 — qqbind.rs:104｜`async fn run_bind`（WebSocket connect）**
1. `src/rust/src/qqbind.rs:104`（`tokio_tungstenite::connect_async(&ws_url)`）。
2. 函数：`run_bind`。
3. 外部操作：TCP+TLS+WebSocket 连接 QQ 官方网关。
4. 目的：QQ 机器人登录/绑定心跳。
5. 输入：ws_url（来自 fetch_gateway）；输出：WebSocket stream。
6. 调用链：bind 流程。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**，tokio-tungstenite 即原生。
9. 风险：网络抖动需重连（已有逻辑）。
10. 兼容性：网关协议不变。
11. 验收：抓包确认 WS 握手成功。

**A23 — qqbind.rs:245-247｜`async fn run_cmd`（Command 引擎）**
1. `src/rust/src/qqbind.rs:245`（`tokio::process::Command::new(prog).args(args).output()`）。
2. 函数：`run_cmd`（模块共享子进程执行器）。
3. 外部程序：通用——被调用方传入 `prog`（uci / chmod）+ `args`。
4. 目的：统一执行 UCI 写操作与文件权限收紧（供 qqbind 自身和 qqqr 复用）。
5. 输入：prog + args；输出：`Output`（stdout/stderr/status）。
6. 调用链：qqbind `persist_uci`（L232）与 qqqr `persist_credentials`/`harden_config_permissions` 调用。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。uci 调用迁 libuci；chmod 600 迁 `std::os::unix::fs::PermissionsExt`（`set_mode(0o600)`）。迁移后 run_cmd 可删除。
9. 风险：当前无超时（.output() 无限等），uci/chmod 一般快但挂起风险存在。
10. 兼容性：迁移后写入的 key 与文件权限（600）必须一致。
11. 验收：见 A24/A25/qqqr 各条。

**A24 — qqbind.rs:238-239｜`pub async fn persist_uci`（uci set x2）**
1. `src/rust/src/qqbind.rs:238`（`run_cmd("uci", &["set", "mt5700d.config.qq_target_type", ...])` 与 `qq_target_id`，2 次）。
2. 函数：`persist_uci(target)`。
3. 外部程序：`uci set`（经 A23 run_cmd）。
4. 目的：绑定成功后把 QQ 目标类型/ID 持久化到 UCI。
5. 输入：target 字段；输出：run_cmd 结果。
6. 调用链：绑定完成后（main.rs:387 处理 bind RPC 成功时）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci set）。
9. 风险：—。
10. 兼容性：key 名 `qq_target_type` / `qq_target_id` 不变。
11. 验收：绑定后 `uci get mt5700d.config.qq_target_id` 正确。

**A25 — qqbind.rs:240｜`persist_uci`（uci commit）**
1. `src/rust/src/qqbind.rs:240`（`run_cmd("uci", &["commit","mt5700d"])`）。
2. 同上。
3. 外部程序：`uci commit mt5700d`。
4. 目的：落盘。
5. 输入：固定；输出：run_cmd 结果。
6. 调用链：紧跟 set 之后。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci commit）。
9. 风险：并发 commit（见 A6）。
10. 兼容性：只 commit mt5700d。
11. 验收：重启后绑定目标仍在。

**A26 — qqbind.rs:285-300｜`fn fetch_gateway`（ureq HTTP，spawn_blocking）**
1. `src/rust/src/qqbind.rs:285`（`spawn_blocking`）、`:288`（`ureq::get(&url).call()`）。
2. 函数：`fetch_gateway`。
3. 外部操作：HTTPS GET QQ `/gateway` 接口取 WebSocket 地址。
4. 目的：获取网关地址。
5. 输入：API URL+token；输出：JSON。
6. 调用链：bind 前。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**，ureq 是同步 HTTP，在 spawn_blocking 内运行；可迁 reqwest 异步去掉 spawn_blocking，但非必须。
9. 风险：阻塞 spawn_blocking 线程池。
10. 兼容性：—。
11. 验收：能取到 ws_url。

---

### A.7 qqpush.rs（1029 行）

> 主要外部交互是 HTTPS 调用 QQ Bot API（已用 ureq，原生）。唯一外部命令是 1 处 `uci get`。

**A27 — qqpush.rs:688-702｜`fn derive_admin_url`（Command uci get）**
1. `src/rust/src/qqpush.rs:689`（`std::process::Command::new("uci").args(["get","network.lan.ipaddr"]).output()`）。
2. 函数：`derive_admin_url`。
3. 外部程序：`uci get network.lan.ipaddr`（同步 fork）。
4. 目的：从 LAN IP 推导路由器管理页 URL，作为 QQ 通知里的「管理入口」链接（当 UCI 未配置 keyboard_url 时）。
5. 输入：固定参数；输出：IP 字符串 → 拼成 `http://<ip>/`。
6. 调用链：`QqSender::from_config`（L194-208）仅当 `keyboard_url` 为空时调用；from_config 在 main.rs:396 spawn_blocking 启动时执行。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**。libuci FFI 读 `network.lan.ipaddr`；或 netlink 取 LAN 口地址；或读 UCI `network.lan.ipaddr`。推荐 libuci（与其它 UCI 读取统一）。
9. 风险：同步阻塞（仅启动一次，在 spawn_blocking 内，可接受）；LAN IP 可能是 0.0.0.0/空，已处理回 None。
10. 兼容性：回退逻辑（读不到→不附管理链接）不变。
11. 验收：`uci get network.lan.ipaddr` 与推送卡片里的管理链接域名一致。

**A28 — qqpush.rs HTTP 调用（已原生，列点备查）**
1. 涉及行：L408 / L435 / L514（`spawn_blocking` 发送消息）、L717（`fetch_qq_token` ureq HTTP）、L723（resp.status 处理）等。
2. 外部操作：HTTPS 调用 QQ Bot API（发消息/取 token）。
3. 迁移：已原生（ureq），非重构目标；如需异步化可迁 reqwest。

---

### A.8 serialdetect.rs（635 行）

> 无外部命令；全部 sysfs `/dev` 枚举已用 `std::fs`，是「已原生」的范本。

**A29 — serialdetect.rs:87｜`fn resolve_tty_name`（canonicalize）**
1. `src/rust/src/serialdetect.rs:87`（`std::fs::canonicalize(dev)`）。
2. 函数：`resolve_tty_name`。
3. 系统操作：解析 `/dev/serial/by-id/<link>` → 真实 tty 名（去 `/dev/` 前缀）。
4. 目的：把 udev 符号链接解析成实际串口设备名。
5. 输入：设备路径；输出：canonical 文件名。
6. 调用链：探测入口。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：链接失效已容错。
10. 兼容性：—。
11. 验收：对比 `readlink -f`。

**A30 — serialdetect.rs:101｜`fn port_interface_dir`（canonicalize sysfs）**
1. `:101`（`std::fs::canonicalize(format!("/sys/class/tty/{name}/device"))`）。
2. 函数：`port_interface_dir`。
3. 系统操作：解析 tty 的 sysfs device 符号链接。
4. 目的：定位 USB interface 目录以读 interface/protocol 属性。
5. 输入：tty 名；输出：目录 PathBuf。
6. 调用链：判端口语义（AT/PPP/NMEA）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

**A31 — serialdetect.rs:112｜`fn port_interface_name`（read_to_string interface）**
1. `:112`（`std::fs::read_to_string(ifdir.join("interface"))`）。
2. 函数：`port_interface_name`。
3. 系统操作：读 sysfs `.../interface`（USB CDC 接口描述，如「AT 口」）。
4. 目的：识别哪个 tty 是 AT 口。
5. 输入：interface 目录；输出：字符串。
6. 调用链：端口评分。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：读失败已容错。
10. 兼容性：—。
11. 验收：对比 `cat`。

**A32 — serialdetect.rs:136｜`fn port_interface_protocol`（read bInterfaceProtocol）**
1. `:136`（`std::fs::read_to_string(ifdir.join("bInterfaceProtocol"))`）。
2. 函数：`port_interface_protocol`。
3. 系统操作：读 sysfs `bInterfaceProtocol`。
4. 目的：通过协议号辅助判端口语义。
5. 输入：目录；输出：字符串。
6. 调用链：端口评分。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

**A33 — serialdetect.rs:325｜`fn list_by_id_candidates`（read_dir /dev/serial/by-id）**
1. `:325`（`std::fs::read_dir(BY_ID_DIR)`，BY_ID_DIR=`/dev/serial/by-id` L33）。
2. 函数：`list_by_id_candidates`。
3. 系统操作：枚举 by-id 符号链接。
4. 目的：优先用稳定的 by-id 名探测 AT 口。
5. 输入：无；输出：候选路径列表。
6. 调用链：`list_serial_candidates` → `detect_at_port`（spawn_blocking，L430）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。可选 libudev 但 sysfs 足够。
9. 风险：目录不存在（无 udev）已回退。
10. 兼容性：—。
11. 验收：—。

**A34 — serialdetect.rs:332｜`list_by_id_candidates`（symlink_metadata）**
1. `:332`（`std::fs::symlink_metadata(&path)`）。
2. 同上。
3. 系统操作：取符号链接元数据（不跟随）。
4. 目的：筛掉非链接项。
5. 输入：路径；输出：metadata。
6. 调用链：同 A33。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

**A35 — serialdetect.rs:337｜`list_by_id_candidates`（canonicalize）**
1. `:337`（`std::fs::canonicalize(&path)`）。
2. 同上。
3. 系统操作：解析 by-id 链接到真实设备。
4. 目的：去重 + 得到真实 tty。
5. 输入：路径；输出：canonical 路径。
6. 调用链：同 A33。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

**A36 — serialdetect.rs:379｜`fn list_serial_candidates`（read_dir /dev）**
1. `:379`（`std::fs::read_dir("/dev")`）。
2. 函数：`list_serial_candidates`。
3. 系统操作：枚举 `/dev`，正则过滤 `ttyUSB`/`ttyACM`/`cdc-wdm` 等。
4. 目的：by-id 不可用时的兜底枚举。
5. 输入：无；输出：候选。
6. 调用链：`detect_at_port`（spawn_blocking）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：设备名匹配规则不变。
11. 验收：插模组后枚举到对应 tty。

**A37 — serialdetect.rs:412｜`list_serial_candidates`（canonicalize 去重）**
1. `:412`（`std::fs::canonicalize(p)`）。
2. 同上。
3. 系统操作：解析真实路径去重。
4. 目的：避免同一设备多路径重复探测。
5. 输入：路径；输出：canonical。
6. 调用链：同 A36。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：—。
10. 兼容性：—。
11. 验收：—。

---

### A.9 serial_linux.rs（207 行）

> 无外部命令；全部 termios 通过 libc FFI，**已原生**。是串口 IO 的底层。

**A38 — serial_linux.rs:159-165｜`fn open_raw`（libc open）**
1. `:159`（`libc::open(cpath, O_RDWR|O_NOCTTY|O_NONBLOCK)`）、`:165`（`libc::close`）。
2. 函数：`open_raw`。
3. 系统操作：libc open 串口设备文件（`/dev/ttyUSBx` 等）。
4. 目的：非阻塞打开串口。
5. 输入：设备路径；输出：raw fd。
6. 调用链：`open_serial` → `SerialTransport`（transport 选择 serial 时）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生 FFI）**。保持 libc open；或用 `tokio_serial`（内部也是 termios）。
9. 风险：fd 泄漏已用 OwnedFd RAII（L182）。
10. 兼容性：波特率（BAUDS 表 L17-28）与 8N1 语义不变。
11. 验收：打开后能收发 AT。

**A39 — serial_linux.rs:33/40｜`configure_termios`（tcgetattr/tcsetattr）**
1. `:33`（`libc::tcgetattr`）、`:40`（`libc::tcsetattr`）、L49-65 设置 c_cflag/c_lflag/VMIN/VTIME。
2. 函数：`configure_termios`。
3. 系统操作：libc termios 配置原始模式。
4. 目的：把串口设为 raw 8N1 非规范模式。
5. 输入：fd + 波特率；输出：无。
6. 调用链：open 后立即调用。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生 FFI）**。
9. 风险：—。
10. 兼容性：termios 配置必须与现有模组兼容（raw 模式）。
11. 验收：AT 回显/响应正常。

**A40 — serial_linux.rs:84/122/173/175/177｜poll read/write/tcflush/dup/close**
1. `:84`（`libc::read`）、`:122`（`libc::write`）、`:173`（`libc::tcflush`）、`:175`（`libc::dup`）、`:177`（`libc::close`）。
2. `AsyncRead`/`AsyncWrite` impl + `Serial::new`。
3. 系统操作：libc 串口读写与 flush。
4. 目的：tokio 异步串口 IO。
5. 业务逻辑：**是**。
6. 可原生迁移：**是（已原生 FFI）**。
7. 风险：AsyncFd 注册失败回退 `/dev/null`（见下条）。
8. 兼容性：—。
9. 验收：—。

**A41 — serial_linux.rs:206/215｜fallback `File::open("/dev/null")`**
1. `:206`、`:215`（`std::fs::File::open("/dev/null")`）。
2. `Serial::new` / `SerialStream::new`。
3. 系统操作：打开 `/dev/null` 作为 AsyncFd 注册失败时的兜底 fd（避免 panic）。
4. 目的：容错降级。
5. 业务逻辑：**是**（容错路径）。
6. 可原生迁移：**是（已原生）**。
7. 风险：—。
8. 兼容性：—。
9. 验收：—。

---

### A.10 transport.rs（95 行）

**A42 — transport.rs:31｜`async fn open`（TcpStream connect）**
1. `src/rust/src/transport.rs:31`（`tokio::net::TcpStream::connect(&addr)`，外层 `tokio::time::timeout`）。
2. 函数：`open`（TCP transport）。
3. 外部操作：TCP 连接模组网络 AT 端口（如 `192.168.x.x:5000`）。
4. 目的：当配置为 TCP 模式时连接模组。
5. 输入：addr（来自 UCI）；输出：TcpStream。
6. 调用链：atclient 启动 transport。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。
9. 风险：连接超时已有。
10. 兼容性：—。
11. 验收：TCP AT 模式可用。

---

### A.11 rpcserver.rs（1434 行）

> 无外部命令/文件操作；仅 TCP 监听 + JSON 行协议。后端与 ucode 通信的服务端。

**A43 — rpcserver.rs:262｜`pub async fn serve`（TcpListener bind）**
1. `src/rust/src/rpcserver.rs:262`（`tokio::net::TcpListener::bind((bind, port))`）、`:271`（`listener.accept()`）。
2. 函数：`serve`。
3. 外部操作：监听 TCP（默认 `127.0.0.1:8765`，可 UCI `websocket_*` 配置）。
4. 目的：接收 ucode（经 nc）转发的 RPC 请求，返回 JSON 行。
5. 输入：bind+port；输出：accepted stream。
6. 调用链：main.rs:332 `rpc.serve(port, bind)`。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。演进方向：用 libubus 直接注册 ubus 方法，让 rpcd/ucode 走 ubus 而不是 nc TCP（见 ucode 部分）。
9. 风险：当前仅绑 127.0.0.1，安全；改 ubus 需重新设计鉴权。
10. 兼容性：**ucode `rpcCall` 协议必须保持**（JSON 行、`_rid`、`success/error` 字段），直到 ucode 侧同步迁移。
11. 验收：`echo '{"cmd":"version"}' | nc 127.0.0.1 8765` 返回正确 JSON。

---

### A.12 main.rs（502 行）

> 自身无直接外部命令；通过 spawn_blocking 包装各模块的阻塞初始化（env/uci/fs），并处理信号。

**A44 — main.rs:91｜`std::process::id`**
1. `:91`（`std::process::id()`）。
2. `fn run` 启动日志。
3. 系统操作：取自身 PID 写日志。
4. 业务逻辑：**是**（日志）。
5. 可原生迁移：**是（已原生）**。

**A45 — main.rs:100/134/151/396｜spawn_blocking 包装阻塞初始化**
1. `:100`（`localtime::init`）、`:134`（`Notifier::new`）、`:151`（`UsageTracker::new`）、`:396`（`QqSender::from_config`）。
2. 这些包装内部会触发：A17-A21（localtime：env + /etc/TZ + uci get + libc）、notify create_dir（A47）、usage load_state（A11-A14）、qqpush derive_admin_url（A27，同时被 main.rs:396 直接调用，以及经 main.rs:134 → `Notifier::new` → `QqSender::from_config` 间接调用）。
3. 目的：把阻塞的 UCI/文件 IO 移出 async 运行时。
4. 业务逻辑：**是**。
5. 可原生迁移：迁原生后部分 spawn_blocking 可去掉（若 FFI 足够快），但 libc/termio 仍需保留阻塞隔离。
6. 风险：spawn_blocking 线程池耗尽（多个阻塞初始化并发）。
7. 兼容性：初始化顺序与失败回退语义不变。
8. 验收：启动无 panic，各模块初始化成功。

**A46 — main.rs:443-444｜tokio::signal::unix（SIGTERM）+ ctrl_c**
1. `:443`（`signal::unix::signal(SIGTERM)`）、`:444`（`signal::ctrl_c()`）。
2. `run` 关闭等待。
3. 系统操作：注册 Unix 信号处理。
4. 目的：init 系统停止服务时优雅退出。
5. 业务逻辑：**是**。
6. 可原生迁移：**是（已原生）**。
7. 风险：—。
8. 兼容性：procd 发 SIGTERM 必须能退出。
9. 验收：`kill -TERM <pid>` 后进程退出。

> notify.rs 生产 fs 调用见 A47-A48；其 `uci get network.lan.ipaddr` 实际落在 qqpush.rs A27（经 `Notifier::new` → `QqSender::from_config` 触发），notify.rs 自身无子进程调用，不重复计数。

---

### A.13 notify.rs（2046 行）

> 外部命令：无（自身不 fork；管理 URL 的 uci 调用落在 qqpush A27）。外部网络：HTTPS webhook（微信/企业微信/钉钉，已原生）。生产 fs：通知日志持久化（A47-A48）。测试代码（L1633/1634/1754 TcpListener、L1830/1857/1859 fs）不计入业务。

> 说明：notify.rs 自身**没有** `Command::new`/`uci` 子进程调用。通知卡片的管理页 URL 由 `Notifier::new`（notify.rs:284）调用 `QqSender::from_config` 触发，实际 `uci get network.lan.ipaddr` 发生在 qqpush.rs（A27）——同一调用点，不重复计数。

**A47 — notify.rs:833-836｜`prepare_log_file`（create_dir_all + OpenOptions）**
1. `:833`（`std::fs::create_dir_all(dir)`）、`:836`（`OpenOptions::append(true).create(true).open(&abs)`）。
2. 函数：`prepare_log_file`。
3. 系统操作：创建通知日志目录并以追加模式打开 `/var/log/mt5700d-notify.log`（或配置路径）。
4. 目的：通知日志持久化（供 logs RPC 查询）。
5. 业务逻辑：**是**。
6. 可原生迁移：**是（已原生）**。
7. 风险：多线程追加写需 `append` 模式（O_APPEND 原子），当前满足。
8. 兼容性：日志路径与格式不变。
9. 验收：发送通知后日志文件有新增行。

**A48 — notify.rs:865/983｜spawn_blocking ringlog 写**
1. `:865`（`spawn_blocking(ringlog::append_capped)`）、`:983`。
2. 目的：异步写轮转日志文件（见 ringlog.rs A49-A51）。
3. 业务逻辑：**是**。
4. 可原生迁移：**是（已原生）**。
5. 风险：阻塞写在 spawn_blocking。
6. 验收：日志轮转后旧行被截断。

---

### A.14 ringlog.rs（364 行）

> 全部 `std::fs`（已原生），通知日志文件轮转。L340-389 为测试代码，不计业务。

**A49 — ringlog.rs:184｜`append_capped`（metadata）**
1. `:184`（`std::fs::metadata(path)`）。
2. 取文件大小判断是否超上限。
3. 业务逻辑：**是**。已原生。

**A50 — ringlog.rs:189｜`append_capped`（OpenOptions append）**
1. `:189`（`OpenOptions::create(true).append(true).open(path)`）。
2. 追加写日志行。
3. 业务逻辑：**是**。已原生。

**A51 — ringlog.rs:197/212｜`trim_file`（read + write）**
1. `:197`（`std::fs::read(path)`）、`:212`（`std::fs::write(path, ...)`）。
2. 超上限时读全文件、截掉头部、回写。
3. 业务逻辑：**是**。已原生；风险：非原子（断电半写），建议临时文件+rename。
4. 验收：超上限后文件大小回落。

---

### A.15 logger.rs（584 行）

**A52 — logger.rs:199｜`init_plugin_file`（create_dir_all）**
1. `:199`（`std::fs::create_dir_all(dir)`）。
2. 函数：`init_plugin_file`。
3. 目的：创建插件日志目录（syslog 不可用时落文件）。
4. 业务逻辑：**是**。已原生。
5. L409-640 为测试 fs，不计业务。
6. 验收：目录不存在时创建成功。

---

### A.16 sms_store.rs（1035 行）

> 全部 `std::fs`（已原生），SMS 归档持久化到 `/etc/mt5700d-sms/`（overlay）。

**A53 — sms_store.rs:525｜`load_records`（fs::read）**
1. `:525`（`fs::read(path)`）。
2. 读单个归档 JSON 文件。
3. 业务逻辑：**是**。已原生。
4. 验收：重启后 SMS 列表恢复。

**A54 — sms_store.rs:552/556/557｜`write_atomic`（create + rename + remove）**
1. `:552`（`fs::File::create(&tmp)`）、`:556`（`fs::rename`）、`:557`（`fs::remove_file` 清理 tmp）。
2. 原子写归档（tmp+rename）。
3. 业务逻辑：**是**。已原生且原子，是范本。
4. 风险：rename 跨文件系统可能失败（tmp 与目标同目录，OK）。
5. 验收：写入后断电不丢。

**A55 — sms_store.rs:565｜`read_written_at`（File::open）**
1. `:565`（`fs::File::open(path)`）。
2. 读文件 mtime 作为归档时间。
3. 业务逻辑：**是**。已原生。

**A56 — sms_store.rs:632｜`list_files`（read_dir）**
1. `:632`（`fs::read_dir(&self.dir)`）。
2. 枚举归档目录。
3. 业务逻辑：**是**。已原生。
4. 验收：—。

---

### A.17 nettime.rs（439 行）

**A57 — nettime.rs:232｜`query_ntp`（UdpSocket bind + send/recv）**
1. `:232`（`UdpSocket::bind("0.0.0.0:0")`）+ `lookup_host` + `send_to`/`recv_from`。
2. 函数：`query_ntp`。
3. 外部操作：向 NTP 服务器发 UDP 查询取时间。
4. 目的：RTC/系统时间校时（若无 RTC 时）。
5. 业务逻辑：**是**。已原生（tokio net）。
6. 验收：校时后系统时间接近 NTP。
7. L396/402 为测试 fs，不计业务。

---

### A.18 qqqr.rs（785 行）

> 与 qqpush 同属 QQ 机器人模块（扫码绑定/登录）。外部命令：经 `qqbind::run_cmd`（A23）执行 uci/chmod 共 4 处；外部网络：HTTPS 调用 QQ 扫码登录 API（已用 ureq，原生，L151/155/238/356 的 spawn_blocking 仅为同步 HTTP 做异步隔离，非外部命令）；系统文件：读 `/dev/urandom`。

**A58 — qqqr.rs:432｜`pub async fn persist_credentials`（uci set 循环）**
1. `src/rust/src/qqqr.rs:432`（`run_cmd("uci", &["set", "mt5700d.config.<key>", val])`，循环写 app_id / app_secret / 可能的 target 字段）。
2. 函数：`persist_credentials(app_id, app_secret, openid)`。
3. 外部程序：`uci set`（经 qqbind::run_cmd A23 实际 fork）。
4. 目的：扫码绑定成功后把 QQ 应用凭证持久化到 UCI。
5. 输入：凭证字段；输出：run_cmd 结果。
6. 调用链：`create_task`/`poll_task` 拿到 openid 后（L349）。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci set，与 A5/A15/A24 共用 Uci 模块）。
9. 风险：多字段循环 set，中途失败留半写 → 已有 revert 兜底（A59）。
10. 兼容性：key 名（`qq_app_id` / `qq_app_secret` 等）不变。
11. 验收：绑定后 `uci show mt5700d | grep qq_app` 正确。

**A59 — qqqr.rs:437｜`persist_credentials`（uci revert 兜底）**
1. `:437`（`run_cmd("uci", &["revert", "mt5700d"])`）。
2. 同上函数，set 中途出错的 catch 分支。
3. 外部程序：`uci revert mt5700d`。
4. 目的：半写失败时回滚未提交的 set，保持 UCI 干净。
5. 输入：固定；输出：run_cmd 结果。
6. 调用链：A58 循环任一步失败时。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci 无「revert」一对一等价物，需用 transaction 或记录已 set 项逐个 `uci_delete`；或保持 set 全部成功后才 commit，失败时不 commit 即等效回滚）。
9. 风险：迁 FFI 后 revert 语义需等价（未 commit 的更改丢弃）。
10. 兼容性：失败时不得留下部分写入的 UCI 状态。
11. 验收：模拟 set 中途失败，确认 `uci show` 无残留。

**A60 — qqqr.rs:442｜`persist_credentials`（uci commit）**
1. `:442`（`run_cmd("uci", &["commit", "mt5700d"])`）。
2. 同上函数。
3. 外部程序：`uci commit mt5700d`。
4. 目的：落盘凭证。
5. 输入：固定；输出：run_cmd 结果；随后调用 harden（A61）。
6. 调用链：set 循环全部成功后。
7. 业务逻辑：**是**。
8. 可原生迁移：**是**（libuci commit）。
9. 风险：并发 commit（见 A6/A16）。
10. 兼容性：只 commit mt5700d。
11. 验收：重启后凭证仍在，且文件权限 600。

**A61 — qqqr.rs:451-452｜`async fn harden_config_permissions`（chmod）**
1. `:452`（`run_cmd("chmod", &["600", "/etc/config/mt5700d"])`）。
2. 函数：`harden_config_permissions`。
3. 外部程序：`chmod 600 /etc/config/mt5700d`（经 run_cmd fork）。
4. 目的：凭证写入后收紧 UCI 配置文件权限，防止其它用户读 app_secret。
5. 输入：固定路径；输出：退出码（best-effort，不阻断）。
6. 调用链：persist_credentials 成功后（L446）。
7. 业务逻辑：**是**（安全相关）。
8. 可原生迁移：**是**。改用 `std::fs::set_permissions` + `PermissionsExt::mode(0o600)`，无需子进程。
9. 风险：当前 chmod 失败仅 log 不阻断，迁原生需保持同样的 best-effort 语义。
10. 兼容性：目标文件权限必须变为 0600。
11. 验收：绑定后 `ls -l /etc/config/mt5700d` 权限为 `-rw-------`。

**A62 — qqqr.rs:570-577｜`fn random_key_b64`（读 /dev/urandom）**
1. `:577`（`std::fs::File::open("/dev/urandom")`，在 spawn_blocking 内）。
2. 函数：`random_key_b64`。
3. 系统操作：读内核 CSPRNG `/dev/urandom` 生成随机 state/nonce。
4. 目的：QQ OAuth/扫码流程的随机态参数。
5. 输入：固定路径；输出：随机字节 → base64。
6. 调用链：扫码启动时生成 state。
7. 业务逻辑：**是**。
8. 可原生迁移：**是（已原生）**。保持 `std::fs::File::open("/dev/urandom")`；或用 `getrandom`/`rand` crate（更可移植，仍读 getrandom(2)/urandom）。
9. 风险：—。
10. 兼容性：随机数质量不低于 /dev/urandom。
11. 验收：每次生成值不同且长度符合预期。

---

### A.19 其余 .rs（无外部调用）

经全量 grep 确认，以下文件**无** `Command::new` / `process::Command` / `std::fs` / `tokio::fs` / `nix::` / `libc::` / sysfs-proc-dev 路径字面量 / 外部网络（除已列）：
`async_runtime.rs`、`at_queue.rs`、`logcat.rs`、`monthly.rs`、`pdu.rs`、`schedule.rs`、`signalgrade.rs`、`signalwatch.rs`、`sms.rs`、`state.rs`、`state_cfg.rs`、`timerpush.rs`、`urc.rs`。
（它们是纯业务逻辑 + 通过上述模块间接 IO，不直接产生外部调用点。）

---

## 【B】Ucode 文件 `root/usr/share/rpcd/ucode/mt5700.uc`（1518 行）

### B.0 总体结构

- 顶部注释（L17-120）说明：所有外部调用都经 `executor`（L236 起）做超时兜底；`/tmp` 写文件用 `mktemp` + `chmod 600`（L120 区域）。
- `findBinary(list)`（L405 起）：用 `fs.open` 探测候选路径是否存在（**非 popen**，仅文件存在性探测），用于定位 `timeout`/`nc` 二进制。
- `rpcGate()`（L925 起）：后端通信网关，缓存端口（从 `uci get mt5700d.config.websocket_port`，默认 8765），预读 `/proc/net/tcp` 检查端口是否在监听，维护 `/tmp/mt5700-backend-down` 冷却标记。
- `rpcSendLines(payloads)`（L1016 起）：把 JSON 行写入临时文件，用 `nc` 经 `fs.popen` 发给后端并读响应。
- 文件末尾 `return { mt5700: { ... } }`（L1274 起）导出 15 个 RPC 方法。

### B.1 外部命令 / Shell 调用逐条（fs.popen = 实际子进程）

**B1 — mt5700.uc:419 / :425｜`detectUsbNetdev`（popen #1，读状态）**
1. 行号：L413-425。
2. 函数：`detectUsbNetdev()`。
3. 外部程序：`/bin/sh -c '<脚本>'`（脚本遍历 `/sys/class/net/*`，用 `readlink -f "$d/device"` 判 USB，输出 `NETDEV=<name>`）；外层优先套 `timeout 3`（有 timeout 二进制时）。通过 `fs.popen(cmd, 'r')` 执行。
4. 目的：识别 USB 网卡设备名（usage 来源=modem/netrate 的前端展示兜底）。
5. 输入：无；输出：stdout 匹配 `^NETDEV=(.+)$`。
6. 调用链：`netrateCall` 在后端缺 `device` 时兜底调用（L830）。每次 netrate RPC 最多调一次，有 60s 缓存（L826）。
7. 业务逻辑：**是**（读状态）。
8. 可原生迁移：**是**。可改走 ubus（`network.interface` dump）或由后端 Rust 直接返回（后端已有 sysfs 枚举能力，见 usage.rs A9-A10）；最佳：后端 `netrate` RPC 直接带上解析出的 netdev，ucode 不再自己探测。
9. 风险：shell 注入风险低（脚本静态无外部拼接）；超时兜底已加。
10. 兼容性：输出格式 `NETDEV=<name>` 是内部约定，迁移后可去掉。
11. 验收：`ubus call mt5700 netrate` 返回的 device 与 `find /sys/class/net ...` 一致。

**B2 — mt5700.uc:500｜`uciShowText`（popen #2，读状态）**
1. 行号：L500。
2. 函数：`uciShowText(pkg)`。
3. 外部程序：`uci -q show <pkg>`（`fs.popen`）。
4. 目的：取 UCI 包文本，交给回调逐行解析（用于 `detectWanDevice` 读 firewall/network）。
5. 输入：pkg 名；输出：行文本。
6. 调用链：`detectWanDevice`（L540 起）读 `firewall` + `network`；netrate 兜底路径。
7. 业务逻辑：**是**（读状态）。
8. 可原生迁移：**是**。改走 rpcd 内置 uci 对象（`uci` 模块，ucode 可直接 `require('uci')` 读，无需 popen）或 ubus `uci` 调用；最佳由后端返回 WAN 设备。
9. 风险：fork uci 开销（每次 netrate 兜底 2 次）。
10. 兼容性：解析出的 zone→device 语义不变。
11. 验收：同 A4。

**B3 — mt5700.uc:617｜`usageSource`（popen #3，读状态）**
1. 行号：L617。
2. 函数：`usageSource()`。
3. 外部程序：`uci -q get mt5700d.config.usage_source`（`fs.popen`）。
4. 目的：读当前流量来源（netdev/modem），决定 netrate 展示哪个设备。
5. 输入：固定；输出：`netdev`/`modem`/空。
6. 调用链：`netrateCall`（L808），有 15s 缓存（L806）。
7. 业务逻辑：**是**（读状态）。
8. 可原生迁移：**是**。改 ucode `require('uci')` 原生读，或后端 netrate 响应直接含 source。
9. 风险：—。
10. 兼容性：值语义不变。
11. 验收：`uci set` 后切换来源，netrate 返回设备随之切换。

**B4 — mt5700.uc:781 / :785｜`usbCall`（popen #4，读状态）**
1. 行号：L773-785。
2. 函数：`usbCall(req)`。
3. 外部程序：`/bin/sh -c '<脚本>'`（遍历 `/sys/bus/usb/devices`，读 `speed`/`idVendor`/`idProduct`/`product`/`version`/`bMaxPower`，构造 JSON）；外层套 `timeout 6`。`fs.popen(shCmd, 'r')`。
4. 目的：返回已插入 USB 设备清单（前端「USB 状态」页）。
5. 输入：无（req 仅 _rid）；输出：stdout 的 base64(JSON)（避免输出破坏 JSON 行协议，L730 区域）。
6. 调用链：RPC `usb`（L1487）直接调用，每次查询执行一次。
7. 业务逻辑：**是**（读状态）。
8. 可原生迁移：**是**。迁后端 Rust 用 sysfs 读（与 serialdetect 同模式）返回结构化 JSON，ucode 仅转发；或 ucode 用 `fs.readfile` 逐个读 sysfs（仍在 ucode，但去 shell）。推荐迁后端。
9. 风险：脚本无外部注入（静态）；输出 base64 是为了避开换行/引号破坏协议，迁原生后可直接返回 JSON 数组。
10. 兼容性：返回 JSON 结构（base64 解码后）字段名不变，前端依赖。
11. 验收：插 U 盘后 `ubus call mt5700 usb` 返回的设备列表与 `lsusb` 一致。

**B5 — mt5700.uc:1054｜`rpcSendLines`（popen #5，写操作 + 读响应）**
1. 行号：L1054。
2. 函数：`rpcSendLines(payloads)`。
3. 外部程序：`[timeout <budget>] <ncBin> 127.0.0.1 <port> < '<tmpfile>'`（`fs.popen(raw, 'r')`）。其中 ncBin 来自 `findNcBin`（`/usr/bin/nc`/`/bin/nc`/`nc`，L1004 起）；tmpfile 是本函数 L1023 用 `mktemp` 建的 `/tmp/mt5700-rpc-*.json`（先 fs.open 写 JSON 行，再 chmod 600）。
4. 目的：把一条或多条 JSON-RPC 请求通过 nc TCP 发给后端 `127.0.0.1:<port>`（默认 8765），并读取响应 JSON 行。
5. 输入：payloads（JSON 对象数组）→ 写入 tmpfile 每行一个；stdin 重定向 tmpfile；输出：stdout 是后端返回的 JSON 行（带 `_rid`）。
6. 调用链：`rpcCall(method, params)`（L1097）→ `rpcSend` → `rpcSendLines`；被几乎所有 RPC 方法调用（at/batch/sms/events/notify_test/qq_*/usage/logs 等）。触发：每次前端 RPC 请求。
7. 业务逻辑：**是**（写操作：向后端发请求；读操作：收响应）。
8. 可原生迁移：**部分**。这是 ucode↔后端 的核心传输。两种演进：(a) 保留 TCP 协议但 ucode 用 `socket` 原生连接（ucode 支持 `connect`/TCP），去掉 `nc` 子进程与临时文件；(b) 后端改注册 ubus 方法，rpcd 直接 ubus call，彻底去掉 nc/TCP/临时文件。推荐 (b)（最干净），但需保持 RPC 方法名与请求/响应字段兼容。
9. 风险：当前每次 RPC fork `timeout`+`nc` 两个进程 + 写/读临时文件，开销大；临时文件残留（异常时）需清理（L1046 `fs.unlink` 已在 finally 清理）。nc 版本差异（busybox nc vs openbsd nc）参数兼容性是已知风险点。
10. 兼容性：**请求/响应 JSON 协议**（`_rid` 路由、`success`/`error`/`result` 字段、每行一个 JSON）必须保持，直到 ucode 与后端同步切换到 ubus。
11. 验收：迁移前后对同一 RPC（如 `ubus call mt5700 at '{"cmd":"ATI"}'`）返回字节级一致；并发 50 个 RPC 无丢响应、无临时文件残留。

### B.2 非 popen 的文件/系统操作（辅助，列点备查）

- `findBinary`/`findTimeoutBin`/`findNcBin`（L405/L420 区域）：`fs.open` 探测 `/usr/bin/timeout`、`/bin/timeout`、`/usr/bin/nc`、`/bin/nc` 等路径存在性——**非子进程**，是文件存在探测。迁移到 ubus/socket 后可删除。
- `gateReady`/`rpcGate`（L925 起）：`fs.readfile("/proc/net/tcp", ...)`（L946 区域）预检查后端端口监听；`fs.open` 写/读 `/tmp/mt5700-backend-down` 冷却标记；`fs.unlink` 清标记。这些是**读状态**，迁 ubus 后由 rpcd 感知服务存在性，可删除。
- `rpcSendLines` 临时文件：`mktemp`（shell 内建，L1023）、`fs.open` 写、`chmod 600`（shell，L1028 区域）、`fs.unlink`（L1046 finally）——**写操作**，仅用于给 nc 喂 stdin；改原生 socket 后全部可删。

### B.3 与后端的通信方式

- **传输**：ucode → 后端走 TCP `127.0.0.1:<port>`，默认端口 8765，可由 UCI `mt5700d.config.websocket_port` 覆盖（`gatePort` L933 区域读 UCI）。
- **载体**：ucode 用 `nc`（经 `fs.popen`）把 JSON 行从临时文件 stdin 发给后端，读 stdout 取响应。**不是** HTTP/WebSocket（尽管 UCI 键名叫 websocket_port，实际是裸 TCP JSON 行）。
- **协议**：每行一个 JSON 对象；请求带 `_rid`（随机路由 id），响应按 `_rid` 匹配；响应含 `success`/`error`/`result`。
- **批量**：`batch` 方法（L1313）把多个 AT 命令合并到一次 nc 连接，减少 fork。
- **超时**：`executor`（L236）/`rpcCall` 对 nc 套 `timeout` 二进制（若有）做 wall-clock 超时；`rpcSendLines` 有 `budgetSec`。
- **端口探活**：发请求前读 `/proc/net/tcp` 确认端口在监听，未监听则快速失败并设冷却标记，避免每次 RPC 都等 nc 超时。

### B.4 暴露的 RPC 方法名清单（兼容性清单）

ucode 在 `return { mt5700: { ... } }` 中导出以下 15 个方法（rpcd 以 `mt5700.<name>` 暴露，前端 `ubus call mt5700 <name>`）：

| # | 方法名 | 参数 | 后端转发 / 本地实现 | 读/写 |
|---|--------|------|---------------------|-------|
| 1 | `at` | `cmd` | rpcCall('at') → 后端 | 写（发 AT） |
| 2 | `batch` | `cmds[]` | ucode 本地组合多条 at，一次 rpcCall('at') | 写 |
| 3 | `sms` | `action`+各种 | rpcCall('sms') → 后端 | 读+写 |
| 4 | `events` | `since` | rpcCall('events') → 后端 | 读（SSE 式） |
| 5 | `notify_test` | `channel` | rpcCall('notify_test') → 后端 | 写 |
| 6 | `qq_bind_status` | — | rpcCall('qq_bind_status') | 读 |
| 7 | `qq_qr_start` | `source` | rpcCall('qq_qr_start') | 写 |
| 8 | `qq_qr_poll` | — | rpcCall('qq_qr_poll') | 读 |
| 9 | `qq_qr_cancel` | — | rpcCall('qq_qr_cancel') | 写 |
| 10 | `qq_menu` | `action` | rpcCall('qq_menu') | 写 |
| 11 | `netrate` | `device` | 优先 rpcCall('netrate')，兜底本地 popen（B1/B2/B3） | 读 |
| 12 | `usage` | `_rid` | rpcCall('usage') | 读 |
| 13 | `usage_ctl` | `action/day/source` | rpcCall('usage_ctl')（action 白名单校验） | 写 |
| 14 | `usb` | `_rid` | 本地 popen（B4），不转发后端 | 读 |
| 15 | `logs` | `since/limit/cats` | rpcCall('logs') | 读 |

> 后端（rpcserver.rs）实际处理的命令字包括 `at`/`events`/`netrate`/`sms`/`notify_test`/`qq_bind_status`/`qq_qr_start`/`qq_qr_poll`/`qq_qr_cancel`/`qq_menu`/`usage`/`usage_ctl`/`logs` 及 `schedule` 相关（`SCHED_QUERY_COMMAND` 等）。方法名迁移时必须保持不变（前端 LuCI JS 直接调用这些名字）。

### B.5 popen 读写分类与迁移建议汇总

| popen | 位置 | 类型 | 能否改走 ubus/原生 |
|-------|------|------|--------------------|
| B1 detectUsbNetdev | L425 | 读状态 | 能：后端 netrate 直接返回 device，或 ubus network.interface |
| B2 uciShowText | L500 | 读状态 | 能：ucode require('uci') 原生读，或后端返回 |
| B3 usageSource | L617 | 读状态 | 能：ucode require('uci') 或后端 netrate 带 source |
| B4 usbCall | L785 | 读状态 | 能：后端 sysfs 读返回 JSON（推荐） |
| B5 rpcSendLines | L1054 | 写+读（RPC 传输） | 部分：改 ucode 原生 socket（去 nc），或后端迁 ubus（推荐） |

---

## 汇总表

> 「外部命令调用数」= 该文件生产代码中**实际触发外部子进程/系统操作**的调用点（Command::new / fs.popen / libc syscall / std::fs 系统路径 IO / 网络 connect-bind），去重到表达式；测试夹具不计。「业务调用数」= 其中属于业务逻辑的（本仓库生产调用几乎全是业务，测试已剔除）。「是否可原生迁移」针对**外部命令（shell 子进程）**而言；已用 std::fs/libc/tokio 的标注「已原生」。

| 文件 | 外部命令调用数 | 业务调用数 | 是否可原生迁移（去 shell 化） |
|------|:---:|:---:|------|
| atclient.rs | 1 | 1 | 部分（保留外置 on-uplink.sh 钩子；spawn 已原生，需加超时） |
| config.rs | 2 | 2 | 是（uci show → libuci FFI；env 已原生） |
| usage.rs | 11 | 11 | 部分（3×uci → libuci；8×sysfs/state 文件已原生） |
| schedconfig.rs | 2 | 2 | 是（uci set/commit → libuci） |
| localtime.rs | 5 | 5 | 部分（uci get timezone → libuci；/etc/TZ+libc 已原生） |
| qqbind.rs | 3 | 3 | 是（run_cmd 的 uci → libuci；WS/HTTP 已原生） |
| qqpush.rs | 1 | 1 | 是（uci get network.lan.ipaddr → libuci；HTTP 已原生） |
| serialdetect.rs | 9 | 9 | 已原生（全 std::fs sysfs，无需迁移，可作范本） |
| serial_linux.rs | 10 | 10 | 已原生（全 libc termios FFI） |
| transport.rs | 1 | 1 | 已原生（tokio TcpStream） |
| rpcserver.rs | 1 | 1 | 已原生（tokio TcpListener）；可选迁 ubus |
| main.rs | 2 | 2 | 已原生（process::id + signal；spawn_blocking 是隔离不是命令） |
| notify.rs | 2 | 2 | 已原生（fs 日志；webhook HTTP；uci get 落在 qqpush A27，不在此文件） |
| ringlog.rs | 4 | 4 | 已原生（std::fs；建议原子写） |
| logger.rs | 1 | 1 | 已原生（create_dir_all） |
| sms_store.rs | 5 | 5 | 已原生（std::fs，且已原子写，范本） |
| nettime.rs | 1 | 1 | 已原生（tokio UdpSocket NTP） |
| qqqr.rs | 5 | 5 | 是（经 qqbind::run_cmd 的 uci/chmod → libuci+PermissionsExt；/dev/urandom+HTTP 已原生） |
| **Rust 小计** | **66** | **66** | — |
| mt5700.uc | 5（popen）+ 辅助文件操作用 | 5 | 部分（B1-B4 可全去 shell；B5 传输改 ubus 或原生 socket） |
| **总计** | **71** | **71** | — |

> 说明：`serial_linux.rs` 10 个、`serialdetect.rs` 9 个等是「系统操作调用点」（libc/sysfs），不是 shell 命令；若只统计 **shell/子进程** 调用点，Rust 侧为 14 处（atclient 1 + config 1 + usage 3 + schedconfig 2 + localtime 1 + qqbind run_cmd 引擎 1 + qqpush 1 + qqqr 经 run_cmd 4 = 14；notify.rs 自身无子进程，其管理 URL 的 uci 调用落在 qqpush A27，不重复计数，其中 qqbind run_cmd 引擎被 qqbind/qqqr 共用），ucode 侧 5 处 popen，**shell/子进程调用点合计 19 处**，这是「Rust 原生化去 shell」的核心改造清单。

---

## 核心改造优先级建议（供重构参考，非本审计任务交付）

1. **统一 UCI 访问层**：用 libuci FFI 封装一个 `Uci` 模块，替换 config.rs/usage.rs/schedconfig.rs/localtime.rs/qqbind.rs/qqqr.rs/qqpush.rs/notify.rs 中全部 `uci` 子进程（共 ~12 处 spawn）。注意并发 commit 加进程内锁。
2. **ucode↔后端传输去 nc**：后端注册 ubus 方法（libubus），rpcd 直接 ubus call，删除 `rpcSendLines` 的 nc/临时文件（B5）与 `/proc/net/tcp` 探活。期间保持 JSON 协议兼容。
3. **ucode 本地探测迁后端**：B1/B4（sysfs 枚举）由后端 Rust 直接返回（已有 sysfs 能力），ucode 只剩转发。
4. **补超时**：atclient on-uplink.sh（A1）、qqbind/qqqr run_cmd 当前无 timeout，迁原生时一并加超时或靠 FFI 无阻塞特性消除。
5. **保持 RPC/UCI 兼容**：15 个 RPC 方法名、UCI 键名、`on-uplink.sh` 钩子路径与无参语义、JSON 行协议字段，均为不可改的兼容面。
