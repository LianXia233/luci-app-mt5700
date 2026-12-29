# debian-v2.4.5 — Debian 独立版全量同步 main v2.4.5

**发布日期**：2026-12-30
**类型**：同步 + 重新移植
**基线**：main v2.4.5（自 v2.2.1 起 36 提交）

## 变更

- **代码树同步 main v2.4.5**：`htdocs/`、`docs/`、`tests/`、`THIRD-PARTY-NOTICES.md` 与通用 Rust 模块
  （`atclient.rs` / `config.rs` / `main.rs` / `rpcserver.rs` / `schedule.rs` / `sms.rs` /
  `sms_store.rs` / `system/ubus.rs` / `ws_rpc.rs`）以 v2.2.1 为基线三路合并升级；新增
  `src/rust/src/rf.rs`（锁频原子事务）与 `src/rust/src/temp_ring.rs`（芯片温度内存环形缓存）。
  继续排除 OpenWrt 专属模块（`dns.rs` / `migrate.rs` / `modemif.rs` / `poststart.rs` /
  `ubus_rpc.rs` / `uplink.rs`），Debian 层保留 `configstore.rs`（JSON 配置）、`httpserver.rs`
  （HTTP API + `/ws` + 静态 WebUI，crate 名 `at-webserver`）与 systemd 单元。
- **主线新能力随移植生效**：
  - `rf.rs` + `rpcserver.rs` 新增 `lock_freq` 原子事务（CFUN=0 → 锁频 → CFUN=1 → 回读核验，
    全程独占 AT 通道，失败强制回滚并预留恢复预算），`debian/httpserver.rs` 通过
    `/api/rpc/mt5700/<method>` 统一转调 `RpcServer::dispatch_ws_call`，与主线同名同参。
  - `temp_ring.rs` 每 90s 采样芯片最高有效温度并原子写入 tmpfs，供第三方风扇插件只读共享。
  - `ws_rpc.rs` 的 `/healthz` 扩展为非敏感模组健康摘要（信号 / 网络 / SIM / 注册 / 结温等），
    10s 节流预热只读缓存；`ws_rpc_scope` 兼容 `all` / `any` / `0.0.0.0`。
  - `schedule.rs` 定时锁频编排收敛、前端 UI 响应式与极简模式视觉精修、`MT5700_UI_VERSION`
    缓存版本戳随包版本联动。
- **systemd 优雅停止适配**：`debian/at-webserver.service` 的 `TimeoutStopSec` 由 `10` 提升至 `25`，
  与 main 的 `procd term_timeout=20000` 对齐；`rf::wait_active_transactions` 退出屏障最多等待 15s，
  确保升级 / 重启恰落在 CFUN=0 窗口时能补发 CFUN=1 并回读，不被 `SIGKILL` 打断。
- **前端与版本同步**：`debian/sync-webui.sh` 同步主线前端资源后，独立外壳缓存戳升至
  `debian-2.4.5`（`webui/luci.js` / `webui/app.js` / `webui/index.html`）；`Makefile`、
  `src/rust/Cargo.toml`、`Cargo.lock`、`compat.js` 统一升至 `2.4.5`；
  文档站 `docs/index.html` 的 deb 安装命令与下载入口升至 `debian-v2.4.5`。
- **测试适配**：同步主线新增/更新的回归测试（`lock-freq-test.js`、`ui-review-responsive-test.js`、
  `dual-ui-mode-test.js`、`ws-rpc-config-test.js`、`mock-modem/*` 等）；`lock-freq-test.js`
  按 Debian 无 `mt5700.uc` / `ubus_rpc.rs` / `init.d` 的事实改为校验 `httpserver.rs` 统一分发、
  `rf.rs` 预算契约与 `TimeoutStopSec`；`usage-source-test.js` 保留无 `dns.rs` 的 `on-uplink.sh`
  分支并合并主线新断言。修复 `run-e2e.sh` / `shutdown-rf-test.js` 的 Debian 适配：后端二进制
  指向 `at-webserver`，以 `MT5700_CONFIG` 注入临时 JSON 配置替代 OpenWrt UCI 夹具，并为两个
  并发后端实例分配独立 HTTP 测试端口（`19100` / `19101`），避免与默认 `:9000` 抢占。

## 验证

- `node tests/static-check.js`：ALL 5 PASSED
- `node tests/*-test.js`：40 个全部通过（含 `debian-webui-test.js`、`lock-freq-test.js`、
  `ws-rpc-config-test.js`、`usage-source-test.js`）
- `cargo test --locked`：608 passed，2 ignored（root 沙箱下
  `system::filesystem::tests::atomic_write_preserves_target_on_permission_error` 因
  `CAP_DAC_OVERRIDE` 必然失败，已用非 root 身份单独验证通过；CI runner 非 root 全绿）
- `cargo clippy --all-targets --locked -- -D warnings`：通过
- `sh tests/mock-modem/run-e2e.sh`：53/53 RPC 端到端用例 + 4/4 SIGTERM 窗口射频恢复用例全部通过

## 安装

CI 产物在 Ubuntu 24.04 原生构建，最低依赖 **GLIBC 2.39**，适用于 Debian 13+ / Ubuntu 24.04+。

```bash
sudo apt install ./at-webserver_2.4.5-1_<arch>.deb
systemctl status at-webserver
# 浏览器访问 http://<设备IP>:9000
```

更旧的 Debian/Ubuntu 请先获取源码并在目标机执行 `sudo ./debian/install.sh` 编译安装。
升级后建议 `Ctrl + F5` 强刷浏览器缓存（资源版本戳已升至 `2.4.5`）。
