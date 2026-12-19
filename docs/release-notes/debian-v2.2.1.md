# debian-v2.2.1 — Debian 独立版全量同步 main 2.2.1

**发布日期**：2026-12-19
**类型**：同步 + 重新移植
**基线**：main v2.2.1（自 v1.32.13 起 542+ 提交）

## 变更

- 代码树整体同步到 main v2.2.1：新增 Rust 原生后端抽象层 `system/`、外部 WebSocket RPC
  （`ws_rpc.rs`，axum 0.8 + 10 字节二进制头，默认关闭，`127.0.0.1:6767/ws`，
  `ws_rpc_scope=local|lan`，握手令牌 `websocket_auth_key` 与 `ubus_auth_key` 解耦，`/healthz`）、
  QQ 扫码绑定 `qqqr.rs`（`qq_qr_start/poll/cancel`，AES-256-GCM 本地解密、凭据落盘 chmod 0600）、
  AT/URC 注入后端权威时刻 `at_ms`、终端命令库改版、短信中心移动端排版与夜间模式修复。
- 移除 OpenWrt 专属模块（`dns` / `migrate` / `modemif` / `poststart` / `ubus_rpc` / `uplink`），
  Debian 独立层继续提供 `configstore.rs`（`/etc/mt5700/config.json`）、`httpserver.rs`
  （`0.0.0.0:9000` HTTP API + `/ws` + 静态 WebUI）与 systemd 单元 `at-webserver.service`。
- `httpserver.rs` 改为统一转调 `RpcServer::dispatch_ws_call`，`/api/rpc/mt5700/<method>` 与
  main 的 ubus 对象 `mt5700d` 同名同参同结果；新增 `/api/net/interfaces`，服务页
  `/usr/bin/mt5700d` 自检路径映射到实际 `/usr/bin/at-webserver`，`/api/rpc/service/list`
  同时提供 `mt5700d` 与 `at-webserver` 键。
- 无 UCI 适配：时区读 `/etc/timezone`；usage 手动 `netdev` + `MT5700_NETDEV` + 自动识别并持久化
  `/var/lib/mt5700/usage.json`；QQ 绑定/扫码、定时锁频、短信存储区、通知配置全部写 JSON；
  拨号就绪执行 `/etc/mt5700/on-uplink.sh`；`debian/config.json` 补 `ws_rpc_*` 与 `ubus_auth_key`。
- 前端整包同步：资源目录 `mt5700d/`，加载器预加载 `qqqbind` 等 16 个模块，
  `RESOURCE_VERSION` / `index.html` 缓存戳 `2.2.1`；`luci.js` 垫片移除 `websocket_*`→`http_*`
  映射并新增 network 接口列表合成。

## 验证

- `cargo test --locked`：580 passed，2 ignored
- `cargo clippy --all-targets --locked -- -D warnings`：通过
- `node tests/static-check.js`：通过
- `node tests/*-test.js`（含 `debian-webui-test.js`、`ws-rpc-config-test.js`、`usage-source-test.js`）：全部通过
- `debian/build-deb.sh` 生成 `at-webserver_2.2.1-1_amd64.deb`，包内含 WebUI（`mt5700d/`）、
  systemd unit、配置样例与文档

## 安装

CI 产物在 Ubuntu 24.04 原生构建，最低依赖 **GLIBC 2.39**，适用于 Debian 13+ / Ubuntu 24.04+。

```bash
sudo apt install ./at-webserver_2.2.1-1_<arch>.deb
systemctl status at-webserver
# 浏览器访问 http://<设备IP>:9000
```

更旧的 Debian/Ubuntu 请先获取源码并在目标机执行 `sudo ./debian/install.sh` 编译安装。
升级后建议 `Ctrl + F5` 强刷浏览器缓存（资源版本戳已升至 2.2.1）。
