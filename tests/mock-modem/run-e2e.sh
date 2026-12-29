#!/bin/sh
# run-e2e.sh — 本地/CI 端到端链路验证（无硬件环境）
#
# 链路：RPC 客户端(经 MT5700_TEST_RPC_PORT 启用的回环测试传输) → Rust 后端 → mock 模组(TCP 20249)
# 生产 RPC 只走 ubus 对象 mt5700d；这里的 TCP 端口是测试专用开关，默认不监听。
#
# 前置：node 与 cargo 在 PATH 中；mock-modem 目录已 npm ci/install（ws 包）。
#       Rust 后端缺失时会自动按 rust-toolchain.toml 编译 release（--locked）。
#
# Debian 分支适配：后端二进制为 at-webserver，配置由 configstore.rs 读取 JSON
# （MT5700_CONFIG 覆盖默认 /etc/mt5700/config.json），不依赖 OpenWrt UCI。
#
# 用法：sh run-e2e.sh

set -e
cd "$(dirname "$0")"

command -v node >/dev/null 2>&1 || { echo "ERROR: 未找到 node"; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "ERROR: 未找到 cargo"; exit 1; }

LOG_DIR="${TMPDIR:-/tmp}"
MOCK_LOG="$LOG_DIR/mt5700-mock-modem.log"
RUST_LOG="$LOG_DIR/mt5700-mt5700d.log"

# Debian 分支的 Rust 二进制为 at-webserver（main 为 mt5700d）。
RUST_BIN="../../src/rust/target/release/at-webserver"
if [ ! -x "$RUST_BIN" ]; then
	echo "==> 未找到 release 后端，先编译（src/rust）"
	(cd ../../src/rust && cargo build --release --locked)
fi
[ -x "$RUST_BIN" ] || { echo "ERROR: 编译后仍找不到 $RUST_BIN"; exit 1; }

# Debian 独立版使用 JSON 配置（configstore.rs / MT5700_CONFIG），不读取 OpenWrt UCI。
# 把 mock-uci 的键转换成等价 JSON 落到临时目录，避免后端测试写入污染 /etc/mt5700/config.json。
chmod +x mock-modem.js e2e-test.js mock-uci
CONFIG_ROOT="${TMPDIR:-/tmp}/mt5700-e2e-config"
rm -rf "$CONFIG_ROOT"
mkdir -p "$CONFIG_ROOT"
sh ./mock-uci show mt5700d | node -e '
const fs = require("fs");
let data = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", c => { data += c; });
process.stdin.on("end", () => {
	const out = {};
	for (const line of data.split("\n")) {
		const m = /^mt5700d\.config\.([^=]+)=(.*)$/.exec(line.trim());
		if (!m) continue;
		const vals = [...m[2].matchAll(/\x27([^\x27]*)\x27/g)].map(x => x[1]);
		out[m[1]] = vals.length > 1 ? vals : (vals[0] !== undefined ? vals[0] : m[2]);
	}
	fs.writeFileSync(process.argv[1], JSON.stringify(Object.assign({ http_port: "19100" }, out), null, 2) + "\n");
});
' "$CONFIG_ROOT/config.json"
export MT5700_CONFIG="$CONFIG_ROOT/config.json"

# fuser 不是所有环境都有；没有时退化为 pkill（失败也不阻断）。
kill_port() {
	if command -v fuser >/dev/null 2>&1; then
		fuser -k "$1/tcp" 2>/dev/null || true
	elif command -v pkill >/dev/null 2>&1; then
		pkill -f "127.0.0.1:$1" 2>/dev/null || true
	fi
}

wait_port() {
	port="$1"
	i=0
	while [ "$i" -lt 60 ]; do
		if node -e '
			const net = require("net");
			const s = net.connect(Number(process.argv[1]), "127.0.0.1");
			s.on("connect", () => { s.end(); process.exit(0); });
			s.on("error", () => process.exit(1));
			setTimeout(() => process.exit(1), 300);
		' "$port" >/dev/null 2>&1; then
			return 0
		fi
		i=$((i + 1))
		sleep 0.2
	done
	return 1
}

RUST_PID=""
MOCK_PID=""
cleanup() {
	[ -n "$RUST_PID" ] && kill "$RUST_PID" 2>/dev/null || true
	[ -n "$MOCK_PID" ] && kill "$MOCK_PID" 2>/dev/null || true
	[ -n "$CONFIG_ROOT" ] && rm -rf "$CONFIG_ROOT" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

RPC_PORT="${MT5700_E2E_RPC_PORT:-18765}"
echo "==> 1/4 清理残留并启动 mock 模组 (TCP 20249)"
kill_port 20249
kill_port "$RPC_PORT"
sleep 0.3
node mock-modem.js 20249 > "$MOCK_LOG" 2>&1 &
MOCK_PID=$!
wait_port 20249 || { echo "ERROR: mock 模组未在 20249 监听"; tail -20 "$MOCK_LOG" 2>/dev/null; exit 1; }

echo "==> 2/4 启动 Rust 后端 (测试回环 RPC 127.0.0.1:$RPC_PORT)"
MT5700_TEST_RPC_PORT="$RPC_PORT" "$RUST_BIN" > "$RUST_LOG" 2>&1 &
RUST_PID=$!
wait_port "$RPC_PORT" || { echo "ERROR: Rust 后端未在 $RPC_PORT 监听"; tail -20 "$RUST_LOG" 2>/dev/null; exit 1; }

echo "==> 3/4 运行 RPC 端到端测试"
E2E_RC=0
node e2e-test.js "$RPC_PORT" test-key-123 || E2E_RC=$?

# 进程级退出射频恢复回归（独立端口隔离运行）：验证 SIGTERM 落在 CFUN=0 窗口时
# 后端退出前完成回滚，不把模组留在飞行模式（PR #69 复审 P1-1）。
if [ "$E2E_RC" -eq 0 ]; then
	echo "==> 3b/4 SIGTERM 窗口射频恢复测试"
	node shutdown-rf-test.js "$RUST_BIN" test-key-123 || E2E_RC=$?
fi

echo "==> 4/4 清理"
cleanup
trap - EXIT INT TERM
sleep 0.3
echo "--- mock 模组日志 ---"
tail -8 "$MOCK_LOG" 2>/dev/null || true
echo "--- Rust 后端日志 ---"
tail -8 "$RUST_LOG" 2>/dev/null || true

exit "$E2E_RC"
