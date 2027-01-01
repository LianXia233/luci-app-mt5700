#!/bin/sh
# run-e2e.sh — 本地/CI 端到端链路验证（无硬件环境）
#
# 链路：RPC 客户端(经 MT5700_TEST_RPC_PORT 启用的回环测试传输) → Rust 后端 → mock 模组(TCP 20249)
# 生产 RPC 只走 ubus 对象 mt5700d；这里的 TCP 端口是测试专用开关，默认不监听。
#
# 前置：node 与 cargo 在 PATH 中；mock-modem 目录已 npm ci/install（ws 包）。
#       Rust 后端缺失时会自动按 rust-toolchain.toml 编译 release（--locked）。
#
# 用法：sh run-e2e.sh

set -e
cd "$(dirname "$0")"

command -v node >/dev/null 2>&1 || { echo "ERROR: 未找到 node"; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "ERROR: 未找到 cargo"; exit 1; }

LOG_DIR="${TMPDIR:-/tmp}"
MOCK_LOG="$LOG_DIR/mt5700-mock-modem.log"
RUST_LOG="$LOG_DIR/mt5700-mt5700d.log"

RUST_BIN="../../src/rust/target/release/mt5700d"
if [ ! -x "$RUST_BIN" ]; then
	echo "==> 未找到 release 后端，先编译（src/rust）"
	(cd ../../src/rust && cargo build --release --locked)
fi
[ -x "$RUST_BIN" ] || { echo "ERROR: 编译后仍找不到 $RUST_BIN"; exit 1; }

# 后端已改为纯 Rust 读取 UCI（不再 fork `uci`）：把 mock-uci 的测试配置转成
# 真实配置文件，并用 MT5700_UCI_DIR 指向临时配置根（该目录既是 confdir，
# 其下的 delta/ 是增量目录），既不依赖宿主机的 /etc/config，
# 也避免后端把测试写入落到真实配置上。
chmod +x mock-modem.js e2e-test.js mock-uci
UCI_ROOT="${TMPDIR:-/tmp}/mt5700-e2e-uci"
rm -rf "$UCI_ROOT"
mkdir -p "$UCI_ROOT"
TAB=$(printf '\t')
{
	echo "config mt5700d 'config'"
	# 转换规则：mt5700d.config.key='v' → option key 'v'；
	# 多值列表（key='a' 'b'）→ 每个值一条 list 行（option 行无法表达多值，
	# 静默截成标量会让 e2e 掩盖真实回归）。
	sh ./mock-uci show mt5700d |
		sed -n "s/^mt5700d\.config\.\([^=]*\)=/\1=/p" |
		while IFS= read -r rest; do
			key=${rest%%=*}
			vals=${rest#*=}
			# 值个数 = 引号数 / 2；去掉成对引号间的空格边界后逐值输出。
			pairs=$(printf %s "$vals" | grep -o "'" | wc -l)
			if [ "$pairs" -gt 2 ]; then
				# `|| [ -n "$v" ]`：sed 输出的最后一行可能没有换行符，
				# read 会以非零退出但仍填好变量，不能丢。
				printf %s "$vals" | sed "s/' '/'\n'/g" |
					while IFS= read -r v || [ -n "$v" ]; do
						[ -n "$v" ] && printf "%slist %s %s\n" "$TAB" "$key" "$v"
					done
			else
				printf "%soption %s %s\n" "$TAB" "$key" "$vals"
			fi
		done
} > "$UCI_ROOT/mt5700d"
# 时区夹具：旧 mock-uci 被 PATH 注入时通过 `uci -q get system.@system[0].timezone`
# 回 CST-8；后端改为纯 Rust 读盘后必须落一份真实 system 配置，否则 localtime
# 会回退到宿主 libc 时区，e2e 的时间口径分支等于悄悄失去覆盖。
printf "config system 'system'\n%soption timezone 'CST-8'\n" "$TAB" > "$UCI_ROOT/system"
export MT5700_UCI_DIR="$UCI_ROOT"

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
	[ -n "$UCI_ROOT" ] && rm -rf "$UCI_ROOT" 2>/dev/null || true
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

# 无模组（AT 通道不可用）快速失败回归：events.modem_connected=false、
# 单条 AT 与 24 条 batch 必须立即返回 cause=modem-offline，不能在 AT 队列里
# 逐条排满超时把 rpcd worker 占死（无模组拖死 LuCI 的根因）。
if [ "$E2E_RC" -eq 0 ]; then
	echo "==> 3c/4 无模组快速失败测试"
	node offline-e2e.js "$RUST_BIN" test-key-123 || E2E_RC=$?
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
