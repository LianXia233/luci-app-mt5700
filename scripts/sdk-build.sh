#!/bin/sh
# 在 openwrt/sdk 容器内构建双前端单包：
#   ① luci-app-mt5700      —— 本仓库标准 LuCI 前端 + Rust 后端 mt5700d
#   ② luci-app-mt5700deck  —— luci-app-mt5700deck 仓库的 Deck 前端 + 同一个 mt5700d 二进制
# 两个包都是自带后端的单包，只有 LuCI 前端不同，Release 里二选一安装。
#
# 用法: sdk-build.sh <EXPECTED_ARCH> <RUST_TRIPLE> <VER> [TARGET_DIR]
#   EXPECTED_ARCH  矩阵登记的 ARCH_PACKAGES（如 aarch64_cortex-a53 / aarch64_generic）
#                  仅用于核对与日志；真实架构从 SDK 的 .config 读取，并据此命名输出目录
#   RUST_TRIPLE    Rust musl 目标三元组（x86_64-unknown-linux-musl ...）
#   VER            OpenWrt 版本（25.12.5 / 24.10.8 ...），仅决定 SDK 回退下载路径
#   TARGET_DIR     OpenWrt target/subtarget（x86/64、mediatek/filogic、armsr/armv8 ...），仅用于回退下载
#
# 可选环境变量:
#   MT5700_DECK_DIR  Deck 前端源码目录（默认 <仓库>/deck-src；CI 由 actions/checkout 检出）
#   DECK_COMMIT      Deck 前端完整提交 SHA（缺省时从 MT5700_DECK_DIR/.git 读取）
#
# 架构由谁决定：ARCH_PACKAGES = <ARCH>[_<CPU_TYPE>]，未定义 CPU_TYPE 时为 <ARCH>_generic。
# 同一颗 Cortex-A53，在 CPU_TYPE=cortex-a53 的 target 上是 aarch64_cortex-a53，
# 在未定义 CPU_TYPE 的 target（如 armsr/armv8）上是 aarch64_generic。
# apk 对 <base>_<variant> 做严格匹配，两者不可互换，因此本脚本以 SDK 实际报告的
# ARCH_PACKAGES 为准命名 out/<arch>/，从根上消除「文件名说 A、包内是 B」的错配。
#
# 说明: Rust 交叉编译使用 zig 作为链接器；cargo/rust/zig 装进 <仓库>/.toolchain
#       （已 gitignore，可用 TOOLCHAIN_DIR 覆盖），不写进仓库源码树。
set -e

EXPECTED_ARCH="$1"
RUST_TRIPLE="$2"
VER="$3"
[ -n "$EXPECTED_ARCH" ] && [ -n "$RUST_TRIPLE" ] && [ -n "$VER" ] || { echo "usage: sdk-build.sh <EXPECTED_ARCH> <RUST_TRIPLE> <VER> [TARGET_DIR]"; exit 1; }

# 仓库挂载点：GitHub Actions 用 docker run -v "$PWD:/work"；CNB 的脚本任务跑在
# 流水线容器里，工作区是 $CNB_BUILD_WORKSPACE，容器里挂成 /work（见 .cnb.yml）。
# 顺序：先 /work（两侧 CI 与本地 docker run -v "$PWD:/work" 都挂这里），
# 再脚本自身所在的仓库，最后才看 CNB_BUILD_WORKSPACE——CNB 步骤容器里它是宿主路径，
# 容器内不一定存在。
WORK_DIR="${WORK_DIR:-}"
if [ -z "$WORK_DIR" ]; then
	if [ -d /work ] && [ -f /work/Makefile ]; then
		WORK_DIR=/work
	elif [ -f "$(dirname "$0")/../Makefile" ]; then
		WORK_DIR=$(cd "$(dirname "$0")/.." && pwd)
	elif [ -n "${CNB_BUILD_WORKSPACE:-}" ] && [ -f "$CNB_BUILD_WORKSPACE/Makefile" ]; then
		WORK_DIR="$CNB_BUILD_WORKSPACE"
	else
		WORK_DIR=$(cd "$(dirname "$0")/.." && pwd)
	fi
fi
[ -f "$WORK_DIR/Makefile" ] || { echo "ERROR: 仓库目录不可用（WORK_DIR=$WORK_DIR）"; exit 1; }

# ---- 供应链校验常量（官方发布值，变更时同步更新） ----
# Rust 工具链版本与 src/rust/rust-toolchain.toml 单一来源；本地 / CI / SDK 三处一致。
RUST_TOOLCHAIN_FILE="$WORK_DIR/src/rust/rust-toolchain.toml"
RUST_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$RUST_TOOLCHAIN_FILE" 2>/dev/null | head -1)"
[ -n "$RUST_TOOLCHAIN" ] || { echo "ERROR: 无法从 $RUST_TOOLCHAIN_FILE 读取 channel"; exit 1; }
# rustup-init 与 zig 均为 x86_64 Linux 官方产物；SDK 容器固定 x86_64。
# rustup 必须固定到归档版本：latest 路径的内容会随上游发布变化，写死 latest 的
# SHA256 会在上游更新当天让所有构建失败。归档地址与哈希一一对应、可长期复现。
# 取值来源：https://static.rust-lang.org/rustup/archive/1.29.3/x86_64-unknown-linux-gnu/rustup-init.sha256
#           https://ziglang.org/download/index.json （0.13.0 / x86_64-linux / shasum）
RUSTUP_VERSION="1.29.3"
RUSTUP_INIT_SHA256="b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55"
ZIG_SHA256="d45312e61ebcc48032b77bc4cf7fd6915c11fa16e4aad116b66c9468211230ea"
[ "$(uname -m)" = "x86_64" ] || { echo "ERROR: 当前校验和仅覆盖 x86_64 构建容器（uname -m=$(uname -m)）"; exit 1; }

# 产物目录与工具链目录都允许外部覆盖：
#   OUT_DIR        —— 产物落点。默认 /out（GitHub Actions 挂的就是它）；CNB 传
#                     /work/out，产物跟着挂载直接落回工作区，后续 Stage 与发布步骤都读得到。
#   TOOLCHAIN_DIR  —— Rust 工具链与 zig 的安装根（RUSTUP_HOME/CARGO_HOME/zig 都在其下）。
OUT_DIR="${OUT_DIR:-/out}"
mkdir -p "$OUT_DIR" 2>/dev/null || true
[ -w "$OUT_DIR" ] || { echo "ERROR: 产物目录不可写（OUT_DIR=$OUT_DIR）"; exit 1; }

# ---- 工具链目录怎么选 ----
# 按顺序取第一个真的能写的：
#   1) TOOLCHAIN_DIR  显式指定（CNB 传 /work/.toolchain/<任务名>）
#   2) <仓库>/.toolchain  落在工作区里，容器可写、CI 跨步骤共享（默认）
#   3) /opt           官方 SDK 镜像的常规位，root 跑时可用
#   4) $HOME/.cache/mt5700-toolchain、/tmp  最后兜底
# 不能把 /opt 当默认：openwrt/sdk 镜像在部分平台以非 root 跑，/opt 归 root 且 0755,
# 建子目录直接 EACCES。写死 /opt 的后果不是"装不上工具链"，而是脚本在解析参数后
# 第八行就退出、一个产物都没有，直到下一步的架构闸门才报「架构不一致」。
TC_DIR=""
for d in "${TOOLCHAIN_DIR:-}" "$WORK_DIR/.toolchain" /opt "${HOME:-/}/.cache/mt5700-toolchain" /tmp; do
	[ -n "$d" ] || continue
	mkdir -p "$d" 2>/dev/null || true
	if [ -w "$d" ]; then TC_DIR="$d"; break; fi
done
[ -n "$TC_DIR" ] || { echo "ERROR: 找不到可写的工具链目录（TOOLCHAIN_DIR=/${TOOLCHAIN_DIR:-未设置}, uid=$(id -u)）"; exit 1; }
[ -z "${TOOLCHAIN_DIR:-}" ] || [ "$TC_DIR" = "$TOOLCHAIN_DIR" ] \
	|| echo "WARN: TOOLCHAIN_DIR=$TOOLCHAIN_DIR 不可写，改用 $TC_DIR"
echo "==> 仓库目录: $WORK_DIR / 产物目录: $OUT_DIR / 工具链: $TC_DIR（构建开始, 期望架构=$EXPECTED_ARCH ver=$VER）"

# ---------- 构建阶段划分（CI 细分步骤：依赖安装 / 构建执行可分两个容器运行） ----------
# SDK_BUILD_PHASE=deps  → 仅依赖安装：基础工具 + Rust 工具链 + zig（CI 侧挂载工具链卷持久化）
# SDK_BUILD_PHASE=build → 仅构建执行：定位 SDK + 放入包 + feeds + 编译 + 产物收集
# 默认 all              → 一次性完整构建（本地调试与旧行为兼容）
PHASE="${SDK_BUILD_PHASE:-all}"
case "$PHASE" in
  deps|build|all) ;;
  *) echo "ERROR: 未知构建阶段 SDK_BUILD_PHASE=$PHASE（可选 deps / build / all）"; exit 1 ;;
esac
phase_run() { [ "$PHASE" = "all" ] || [ "$PHASE" = "$1" ]; }
echo "==> 构建阶段: $PHASE（deps=依赖安装 / build=构建执行 / all=完整流程）"

# ---------- 0) 基础工具（SDK 容器已内置 curl/tar/gosu；xz/zst 压缩包解压需要对应工具） ----------
command -v curl >/dev/null 2>&1 || { echo "ERROR: 容器缺少 curl"; exit 1; }
command -v zstd >/dev/null 2>&1 || echo "WARN: 容器缺少 zstd（snapshot SDK 为 .tar.zst 时需要）"

if phase_run deps; then
  echo "==> 【依赖安装 1/3】基础工具检查与补装"
  SUDO=''
  if [ "$(id -u)" -ne 0 ]; then SUDO='sudo'; fi
  if command -v apt-get >/dev/null 2>&1; then
    if [ -n "$SUDO" ] && ! command -v sudo >/dev/null 2>&1; then
      echo "WARN: 容器非 root 且无 sudo，跳过 apt 补装（SDK 解压将尝试 tar 内置支持）"
    else
      $SUDO apt-get update -qq -o Acquire::Check-Valid-Until=false || true
      $SUDO apt-get install -y -qq xz-utils zstd >/dev/null 2>&1 || true
    fi
  fi
fi

# ---------- 1) 定位 OpenWrt SDK（优先镜像自带的 /builder，不落盘到仓库） ----------
# 关键：绝不使用 `find ... | head -1` 在多个 SDK 目录间挑一个——readdir 顺序不确定，
# 可能选中镜像自带但与矩阵 target 不符的那一份，导致产物与目标平台错配且无任何提示。
TARGET_DIR="${4:-${TARGET:-x86/64}}"
SDK_DIR=""

if phase_run build; then
  echo "==> 【构建执行 1/5】定位 OpenWrt SDK"
  # 本地（无 /builder）预解压 SDK 时用 MT5700_SDK_DIR 指过去；CI 容器仍走 /builder，
  # 不受影响。路径必须同时有 feeds.conf.default 与 Makefile，避免指到半份目录。
  if [ -n "${MT5700_SDK_DIR:-}" ]; then
    [ -f "$MT5700_SDK_DIR/feeds.conf.default" ] && [ -f "$MT5700_SDK_DIR/Makefile" ] \
      || { echo "ERROR: MT5700_SDK_DIR=$MT5700_SDK_DIR 不是有效 SDK 根目录"; exit 1; }
    SDK_DIR="$MT5700_SDK_DIR"
    echo "==> 使用外部指定 SDK: $SDK_DIR"
  elif [ -f /builder/feeds.conf.default ] && [ -f /builder/Makefile ]; then
    # 官方 openwrt/sdk 镜像把 SDK 直接解压在 /builder
    SDK_DIR=/builder
    echo "==> 使用镜像自带 SDK: $SDK_DIR"
  else
    CANDIDATES=$(find /builder -maxdepth 1 -type d -name 'openwrt-sdk-*' 2>/dev/null || true)
    N=$(printf '%s\n' "$CANDIDATES" | grep -c . || true)
    if [ "$N" -eq 1 ] && [ -f "$CANDIDATES/feeds.conf.default" ]; then
      SDK_DIR="$CANDIDATES"
      echo "==> 使用镜像自带 SDK: $SDK_DIR"
    else
      [ "$N" -gt 1 ] && echo "WARN: /builder 下有 $N 个 SDK 目录，全部清理后重新下载以消除歧义"
      rm -rf /builder/openwrt-sdk-*
      case "$VER" in
        main|snapshots) BASE_URL="https://downloads.openwrt.org/snapshots" ;;
        *) BASE_URL="https://downloads.openwrt.org/releases/$VER" ;;
      esac
      echo "==> 定位 SDK: $BASE_URL/targets/$TARGET_DIR/"
      LISTING=$(curl -sL "$BASE_URL/targets/$TARGET_DIR/")
      SDK_FILE=$(echo "$LISTING" | grep -oE 'openwrt-sdk-[^"< ]+\.tar\.(xz|zst)' | grep -v '\.asc' | head -1)
      [ -n "$SDK_FILE" ] || { echo "ERROR: 未找到 SDK 下载文件（$BASE_URL/targets/$TARGET_DIR/）"; exit 1; }
      echo "==> 下载 SDK: $SDK_FILE"
      curl -fsSL --retry 3 "$BASE_URL/targets/$TARGET_DIR/$SDK_FILE" -o /builder/sdk.tar
      # OpenWrt 在每个 target 目录发布 sha256sums；校验失败必须中止，不能把未验证的 SDK 编进包。
      CHECKSUMS_TMP=/builder/sha256sums
      if curl -fsSL "$BASE_URL/targets/$TARGET_DIR/sha256sums" -o "$CHECKSUMS_TMP"; then
        EXPECTED_SHA=$(awk -v f="$SDK_FILE" '$2==f || $2=="*"f {print $1; exit}' "$CHECKSUMS_TMP")
        [ -n "$EXPECTED_SHA" ] || { echo "ERROR: sha256sums 中未找到 $SDK_FILE"; exit 1; }
        echo "$EXPECTED_SHA  /builder/sdk.tar" | sha256sum -c - \
          || { echo "ERROR: SDK SHA256 校验失败（$SDK_FILE）"; exit 1; }
        rm -f "$CHECKSUMS_TMP"
      else
        echo "ERROR: 无法下载 $BASE_URL/targets/$TARGET_DIR/sha256sums，拒绝使用未校验的 SDK"
        exit 1
      fi
      tar -xf /builder/sdk.tar -C /builder
      rm -f /builder/sdk.tar
      SDK_DIR=$(find /builder -maxdepth 1 -type d -name 'openwrt-sdk-*' | head -1)
    fi
  fi

  [ -n "$SDK_DIR" ] && [ -f "$SDK_DIR/feeds.conf.default" ] || { echo "ERROR: SDK 解压异常"; ls -la /builder; exit 1; }
  cd "$SDK_DIR"
  echo "==> SDK 根目录: $SDK_DIR"
fi

# ---------- 2) Rust 工具链（仅容器内 $TC_DIR，CI 分步运行时可持久化） ----------
export RUSTUP_HOME="$TC_DIR/rust"
export CARGO_HOME="$TC_DIR/cargo"
export PATH="$CARGO_HOME/bin:$PATH"

if phase_run deps; then
  echo "==> 【依赖安装 2/3】Rust 工具链（rustup + $RUST_TRIPLE 目标）"
  # mipsel-unknown-linux-musl 自 Rust 1.75 起无预编译 std：用 nightly + `-Z build-std` 现编
  if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    # 不再 curl | sh：下载固定版本的 rustup-init 并校验官方 SHA256 后再执行。
    RUSTUP_INIT="/tmp/rustup-init.$$"
    curl -fsSL --retry 3 -o "$RUSTUP_INIT" \
      "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init"
    echo "$RUSTUP_INIT_SHA256  $RUSTUP_INIT" | sha256sum -c - \
      || { rm -f "$RUSTUP_INIT"; echo "ERROR: rustup-init SHA256 校验失败（${RUSTUP_VERSION}）"; exit 1; }
    chmod +x "$RUSTUP_INIT"
    "$RUSTUP_INIT" -y --profile minimal --default-toolchain none >/dev/null
    rm -f "$RUSTUP_INIT"
  fi
  if [ "$RUST_TRIPLE" = "mipsel-unknown-linux-musl" ]; then
    echo "==> mips: nightly + build-std（musl std 无预编译）"
    rustup toolchain install nightly --profile minimal --component rust-src >/dev/null 2>&1
    rustup default nightly
    # rust-toolchain.toml 固定 stable 版本；mips 需要 nightly 的 build-std，
    # 用 RUSTUP_TOOLCHAIN 显式覆盖，避免 cargo 在 src/rust 下又切回 stable。
    export RUSTUP_TOOLCHAIN=nightly
    # -Z build-std 是 cargo 的 unstable 选项（经 Makefile 的 $(CARGO_BUILD_STD_FLAGS) 传入）
    export CARGO_BUILD_STD_FLAGS="-Z build-std=std,panic_abort"
  else
    echo "==> Rust 工具链固定为 $RUST_TOOLCHAIN（来自 rust-toolchain.toml）"
    rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal >/dev/null 2>&1
    rustup default "$RUST_TOOLCHAIN"
    rustup target add "$RUST_TRIPLE" --toolchain "$RUST_TOOLCHAIN"
    export RUSTUP_TOOLCHAIN="$RUST_TOOLCHAIN"
  fi
fi

# ---------- 3) zig（交叉链接器，支持 musl 静态链接全部目标） ----------
ZIG_VER=0.13.0
if phase_run deps; then
  echo "==> 【依赖安装 3/3】zig 交叉链接器 $ZIG_VER"
  if [ ! -x "$TC_DIR/bin/zig" ]; then
    mkdir -p "$TC_DIR/bin"
    # 源站偶发 5xx / 限速，退一格走 GitHub Release 镜像（同一份官方产物）
    ZIG_TAR="$TC_DIR/zig.tar.xz"
    for u in \
      "https://ziglang.org/download/${ZIG_VER}/zig-linux-x86_64-${ZIG_VER}.tar.xz" \
      "https://github.com/ziglang/zig/releases/download/${ZIG_VER}/zig-linux-x86_64-${ZIG_VER}.tar.xz"
    do
      echo "==> 下载 zig: $u"
      if curl -fsSL --retry 3 --retry-delay 2 -o "$ZIG_TAR" "$u"; then break; fi
      rm -f "$ZIG_TAR"
    done
    [ -s "$ZIG_TAR" ] || { echo "ERROR: zig $ZIG_VER 下载失败"; exit 1; }
    echo "$ZIG_SHA256  $ZIG_TAR" | sha256sum -c - \
      || { rm -f "$ZIG_TAR"; echo "ERROR: zig SHA256 校验失败（$ZIG_VER）"; exit 1; }
    tar -xJf "$ZIG_TAR" -C "$TC_DIR"
    rm -f "$ZIG_TAR"
    ln -sf "$TC_DIR/zig-linux-x86_64-${ZIG_VER}/zig" "$TC_DIR/bin/zig"
  fi
fi
if [ ! -x "$TC_DIR/bin/zig" ]; then
  echo "ERROR: zig 不可用（依赖安装阶段未运行或工具链卷未持久化），请先以 SDK_BUILD_PHASE=deps 运行"
  exit 1
fi
export PATH="$TC_DIR/bin:$PATH"
zig version

# Rust triple → zig target 映射（zig 使用 arm-* 而非 armv7-*）
case "$RUST_TRIPLE" in
  x86_64-unknown-linux-musl)         ZIG_TARGET=x86_64-linux-musl ;;
  aarch64-unknown-linux-musl)        ZIG_TARGET=aarch64-linux-musl ;;
  mips-unknown-linux-musl)           ZIG_TARGET=mips-linux-musl ;;
  mipsel-unknown-linux-musl)         ZIG_TARGET=mipsel-linux-musl ;;
  armv7-unknown-linux-musleabihf)    ZIG_TARGET=arm-linux-musleabihf ;;
  *) ZIG_TARGET="$(echo "$RUST_TRIPLE" | sed 's/-unknown-/-/')" ;;
esac

# 生成 zig 链接器 wrapper + cargo 全局配置（幂等，构建阶段也会自愈重建）
# 过滤 zig 不认识的 OpenWrt/LLD 旗标（aarch64_cortex-a53 会注入 --fix-cortex-a53-843419）
cat > "$TC_DIR/zig-linker" <<EOF
#!/bin/sh
# zig 0.13 不支持 --fix-cortex-a53-843419 等 LLD 专有旗标，链接时丢弃
for a in "\$@"; do
  case "\$a" in
    *--fix-cortex-a53*) ;;
    *) set -- "\$@" "\$a" ;;
  esac
  shift
done
exec $TC_DIR/bin/zig cc -target ${ZIG_TARGET} "\$@"
EOF
chmod +x "$TC_DIR/zig-linker"
sh -n "$TC_DIR/zig-linker" && echo "==> zig-linker 语法 OK, target=${ZIG_TARGET}"
mkdir -p "${CARGO_HOME}"
cat > "${CARGO_HOME}/config.toml" <<EOF
[target.${RUST_TRIPLE}]
linker = "$TC_DIR/zig-linker"
# 关键修复：让 zig 全权负责 crt（crt1/crti/crtn 等），rustc 不再传递
# self-contained crt，否则两者叠加导致 ld.lld duplicate symbol:
# _start/_init/_fini/_start_c（此前云编译在链接阶段必然失败）。
# 已用 zig 0.13 + rust stable 本地实测 x86_64 musl 构建通过。
rustflags = ["-C", "link-self-contained=no"]
EOF
echo "==> zig linker: ${RUST_TRIPLE} -> ${ZIG_TARGET}"

if [ "$PHASE" = "deps" ]; then
  echo "==> 【依赖安装】阶段完成（Rust 工具链与 zig 已就绪并持久化到 $TC_DIR）"
  exit 0
fi

if phase_run build; then
# ---------- 4) 把两个前端变体的包源码放入 buildroot package/ ----------
echo "==> 【构建执行 2/5】放入软件包源码到 buildroot（标准前端 + Deck 前端）"
# 单次构建产出两个"后端相同、前端不同"的单包：
#   ① luci-app-mt5700      —— 本仓库标准前端 + Rust 后端（src/Makefile 编译 mt5700d 并装进同包）
#   ② luci-app-mt5700deck  —— luci-app-mt5700deck 仓库的 Deck 前端 + 上面编出的同一份 mt5700d
# ②的后端二进制不在构建时重编，而是直接从①的安装树复制，保证两个包的后端逐字节相同。
# 4.1 标准前端包
rm -rf package/luci-app-mt5700
mkdir -p package/luci-app-mt5700
# 用 tar 管道拷贝并排除 src/rust/target：本地/CNB 工作区里那份 cargo 产物常是
# 数 GB、十几万文件，cp -r 进来后 buildroot 的 package hash（find|xargs|mkhash）
# 会卡在百万级文件上，表现为 make 长时间无输出而非报错。CI 全新 clone 没这个目录，
# 一旦有人在挂载工作区里跑过 cargo 就会踩到，必须显式排除。
tar -C "$WORK_DIR" -cf - \
	--exclude='src/rust/target' --exclude='src/rust/target/*' \
	Makefile package-hooks.mk htdocs po root src | tar -C package/luci-app-mt5700 -xf -
if [ -d package/luci-app-mt5700/src/rust/target ]; then
	echo "ERROR: 拷贝未排除 src/rust/target（会拖垮 buildroot 的包 hash）"
	exit 1
fi
# 确保 init.d / uci-defaults / hotplug / libexec 可执行（拷贝可能丢 +x）
chmod 0755 package/luci-app-mt5700/root/etc/init.d/mt5700d
chmod 0755 package/luci-app-mt5700/root/etc/uci-defaults/mt5700d
chmod 0755 package/luci-app-mt5700/root/etc/hotplug.d/iface/99-mt5700d
chmod 0755 package/luci-app-mt5700/root/etc/hotplug.d/usb/99-mt5700d

# 4.2 Deck 前端包骨架：前端取自 luci-app-mt5700deck 仓库，后端取自本仓库，
#     二进制在标准包编译完成后注入（见 6.3）。版本号跟随后端仓库根 Makefile。
DECK_DIR="${MT5700_DECK_DIR:-$WORK_DIR/deck-src}"
if [ ! -f "$DECK_DIR/Makefile" ] || [ ! -d "$DECK_DIR/htdocs" ] \
	|| [ ! -f "$DECK_DIR/po/zh_Hans/luci-app-mt5700deck.po" ] \
	|| [ ! -f "$DECK_DIR/root/usr/share/luci/menu.d/luci-app-mt5700deck.json" ] \
	|| [ ! -f "$DECK_DIR/root/usr/share/rpcd/acl.d/luci-app-mt5700deck.json" ]; then
	echo "ERROR: 未找到完整的 luci-app-mt5700deck 前端源码（DECK_DIR=$DECK_DIR）"
	echo "        CI 由 actions/checkout 检出到 \$GITHUB_WORKSPACE/deck-src；"
	echo "        本地请先: git clone https://github.com/LianXia233/luci-app-mt5700deck.git deck-src"
	echo "        或用 MT5700_DECK_DIR=/path/to/luci-app-mt5700deck 指定源码目录"
	exit 1
fi
SRC_PKG_VERSION=$(sed -n 's/^PKG_VERSION:=//p' "$WORK_DIR/Makefile" | head -1 | tr -d '[:space:]')
SRC_PKG_RELEASE=$(sed -n 's/^PKG_RELEASE:=//p' "$WORK_DIR/Makefile" | head -1 | tr -d '[:space:]')
[ -n "$SRC_PKG_VERSION" ] && [ -n "$SRC_PKG_RELEASE" ] || {
	echo "ERROR: 无法从 $WORK_DIR/Makefile 读取 PKG_VERSION / PKG_RELEASE"
	exit 1
}
DECK_SHA_FULL="${DECK_COMMIT:-}"
if [ -z "$DECK_SHA_FULL" ]; then
	DECK_SHA_FULL=$(git -c safe.directory='*' -C "$DECK_DIR" rev-parse HEAD 2>/dev/null || true)
fi
[ -n "$DECK_SHA_FULL" ] || {
	echo "ERROR: 无法确定 Deck 前端提交 SHA（设置 DECK_COMMIT 或保留 $DECK_DIR/.git）"
	exit 1
}
DECK_SHA_SHORT=$(printf '%s' "$DECK_SHA_FULL" | cut -c1-7)

DECK_PKG=package/luci-app-mt5700deck
rm -rf "$DECK_PKG"
mkdir -p "$DECK_PKG/root/usr/share/luci/menu.d" \
	"$DECK_PKG/root/usr/share/rpcd/acl.d" \
	"$DECK_PKG/root/usr/share/licenses/luci-app-mt5700"
cp -R "$DECK_DIR/htdocs" "$DECK_PKG/htdocs"
cp -R "$DECK_DIR/po" "$DECK_PKG/po"
cp "$DECK_DIR/root/usr/share/luci/menu.d/luci-app-mt5700deck.json" "$DECK_PKG/root/usr/share/luci/menu.d/"
cp "$DECK_DIR/root/usr/share/rpcd/acl.d/luci-app-mt5700deck.json" "$DECK_PKG/root/usr/share/rpcd/acl.d/"
cp "$WORK_DIR/package-hooks.mk" "$DECK_PKG/package-hooks.mk"
# 后端负载：与标准包同源（etc 服务脚本/默认配置 + rpcd ucode + 许可证），
# 刻意不复制 root/usr/share/luci/menu.d/luci-app-mt5700.json 与
# root/usr/share/rpcd/acl.d/luci-app-mt5700.json —— 那两份属于标准前端。
cp -R "$WORK_DIR/root/etc" "$DECK_PKG/root/etc"
mkdir -p "$DECK_PKG/root/usr/share/rpcd/ucode"
cp "$WORK_DIR/root/usr/share/rpcd/ucode/mt5700.uc" "$DECK_PKG/root/usr/share/rpcd/ucode/"
cp -R "$WORK_DIR/root/usr/share/licenses/luci-app-mt5700/." "$DECK_PKG/root/usr/share/licenses/luci-app-mt5700/"
chmod 0755 "$DECK_PKG/root/etc/init.d/mt5700d"
chmod 0755 "$DECK_PKG/root/etc/uci-defaults/mt5700d"
chmod 0755 "$DECK_PKG/root/etc/hotplug.d/iface/99-mt5700d"
chmod 0755 "$DECK_PKG/root/etc/hotplug.d/usb/99-mt5700d"
sed -e "s/@PKG_VERSION@/${SRC_PKG_VERSION}/g" \
	-e "s/@PKG_RELEASE@/${SRC_PKG_RELEASE}/g" \
	-e "s/@DECK_COMMIT@/${DECK_SHA_SHORT}/g" \
	"$WORK_DIR/packaging/deck/Makefile.in" > "$DECK_PKG/Makefile"
sed -e "s/@DECK_COMMIT_FULL@/${DECK_SHA_FULL}/g" \
	-e "s/@DECK_COMMIT@/${DECK_SHA_SHORT}/g" \
	-e "s/@PKG_VERSION@/${SRC_PKG_VERSION}/g" \
	-e "s/@PKG_RELEASE@/${SRC_PKG_RELEASE}/g" \
	"$WORK_DIR/packaging/deck/NOTICE.txt.in" > "$DECK_PKG/root/usr/share/licenses/luci-app-mt5700/DECK-FRONTEND-NOTICE.txt"
if grep -q '@[A-Z_]*@' "$DECK_PKG/Makefile" "$DECK_PKG/root/usr/share/licenses/luci-app-mt5700/DECK-FRONTEND-NOTICE.txt"; then
	echo "ERROR: Deck 模板仍有未替换的 @...@ 占位符"
	exit 1
fi
echo "==> Deck 前端包骨架就绪：$DECK_DIR @ ${DECK_SHA_SHORT}（包版本跟随后端 $SRC_PKG_VERSION-r$SRC_PKG_RELEASE，待注入后端二进制）"
ls -la "$DECK_PKG"

echo "==> 【构建执行 3/5】初始化 luci feeds"
# ---------- 5) feeds（确保 luci feed 的 luci.mk 可用；只更新 luci，避免多 feed 元数据重复导致递归依赖） ----------
if [ ! -f feeds/luci/luci.mk ]; then
  echo "==> 初始化 feeds（仅 luci）"
  ./scripts/feeds update luci >/dev/null 2>&1 || echo "WARN: feeds update luci 失败"
  ./scripts/feeds install luci >/dev/null 2>&1 || true
fi
[ -f feeds/luci/luci.mk ] || { echo "ERROR: luci feed 不可用"; exit 1; }

echo "==> 【构建执行 4/5】SDK 配置与编译"
# ---------- 6) 配置并编译 ----------
rm -rf tmp

# 关键：显式选中包。SDK 的 defconfig 不会自动选中后复制到 package/ 的包，
# 未选中时 `make package/<pkg>/compile` 只打印 "Nothing to be done" 并返回 0，
# 于是包被静默跳过（v1.0.0 Release 就因此只发出 LuCI 前端包，缺失后端）。
# 两个前端单包与其中文语言包共 4 个包，一次 defconfig 全部选中。
touch .config
for p in luci-app-mt5700 luci-app-mt5700deck luci-i18n-mt5700-zh-cn luci-i18n-mt5700deck-zh-cn; do
	grep -v "^CONFIG_PACKAGE_${p}=" .config > .config.new || true
	mv .config.new .config
	echo "CONFIG_PACKAGE_${p}=m" >> .config
done

# 关闭前端 JS 压缩：CONFIG_LUCI_JSMIN 控制 luci.mk 安装阶段的 jsmin 处理，
# 显式关闭后前端 .js 产物保持未压缩源码（配合包级 LUCI_MINIFY_JS=0 双保险）
echo "# CONFIG_LUCI_JSMIN is not set" >> .config

make defconfig >/dev/null

if grep -q '^CONFIG_LUCI_JSMIN=y' .config; then
	echo "WARN: CONFIG_LUCI_JSMIN=y（SDK 配置覆盖），JS 压缩将由包级 LUCI_MINIFY_JS=0 兜底跳过"
else
	echo "==> JS 压缩已关闭：前端 .js 产物保持未压缩源码（CONFIG_LUCI_JSMIN 未启用）"
fi

# ---------- 6.1) 读取 SDK 真实架构（决定输出目录，杜绝架构错配） ----------
ARCH_PKGS=$(sed -n 's/^CONFIG_TARGET_ARCH_PACKAGES="\(.*\)"$/\1/p' .config | head -1)
[ -n "$ARCH_PKGS" ] || ARCH_PKGS="$EXPECTED_ARCH"
TGT_BOARD=$(sed -n 's/^CONFIG_TARGET_BOARD="\(.*\)"$/\1/p' .config | head -1)
TGT_SUB=$(sed -n 's/^CONFIG_TARGET_SUBTARGET="\(.*\)"$/\1/p' .config | head -1)

echo "==> SDK 实际架构: ARCH_PACKAGES=$ARCH_PKGS (board=${TGT_BOARD:-?}/${TGT_SUB:-?})"
echo "==> 矩阵期望架构: $EXPECTED_ARCH"
if [ "$ARCH_PKGS" != "$EXPECTED_ARCH" ]; then
  echo "WARN: SDK 实际架构与矩阵期望不一致——输出目录将使用实际架构 $ARCH_PKGS，"
  echo "WARN: workflow 的架构闸门会据此判定失败，请在矩阵里把 image/arch 配对修正。"
fi

echo "==> package 目录："
ls -d package/* 2>/dev/null || true
echo "==> 选中状态："
grep -E '^CONFIG_PACKAGE_(luci-app-mt5700|luci-app-mt5700deck|luci-i18n-mt5700-zh-cn|luci-i18n-mt5700deck-zh-cn)=' .config || true
echo "==> packageinfo 中的本项目包："
grep -cE '^(Source-)?Package: luci-app-mt5700(deck)?$' tmp/.packageinfo 2>/dev/null || true
# 未选中必须立刻失败，绝不能静默产出空包集合
for p in luci-app-mt5700 luci-app-mt5700deck luci-i18n-mt5700-zh-cn luci-i18n-mt5700deck-zh-cn; do
	grep -qE "^CONFIG_PACKAGE_${p}=[my]$" .config \
		|| { echo "ERROR: ${p} 未被 .config 选中"; grep -E "CONFIG_PACKAGE_(luci-app-mt5700|luci-i18n-mt5700)" .config || true; exit 1; }
done

# RUST_TRIPLE 传给 src/Makefile（子 make 拿不到顶层 ARCH 映射时用得上）
export RUST_TRIPLE

echo "==> 编译标准前端单包（luci-app-mt5700：标准 LuCI 前端 + Rust 后端，target=$RUST_TRIPLE arch=$ARCH_PKGS）"
make package/luci-app-mt5700/compile V=s

# 校验后端二进制确实被打包进主包（.pkgdir 是最终进包目录）。
# 注意：LuCI 编译完成后会清理 build_dir 下的 src/ 源码目录（含 cargo target），
# 所以不能找 src/target/.../release/mt5700d，改找 .pkgdir 里的安装文件
# mt5700d（这正是 install 步骤 cp 的产物，也对应包内路径 usr/bin/mt5700d）。
BIN_PATH=""
# 必须限定 usr/bin/mt5700d：包里的 UCI 默认配置也叫 mt5700d（etc/config/mt5700d），
# 只按文件名找会先命中那份文本文件，后面的 ELF 架构核对必然误判为「宿主架构兜底」。
BIN_PATH=$(find build_dir -type f -path '*/usr/bin/mt5700d' -print -quit 2>/dev/null)
[ -n "$BIN_PATH" ] || {
	echo "ERROR: 未找到打包产物 mt5700d"
	echo "--- 全盘搜索 mt5700d* ---"
	find build_dir -name 'mt5700d*' 2>/dev/null | head -10
	echo "--- .pkgdir usr/bin ---"
	ls -la build_dir/target-*_musl/luci-app-mt5700/.pkgdir/*/usr/bin/ 2>/dev/null | head -10
	exit 1
}
echo "==> 后端产物: $BIN_PATH"

# 二进制架构自检：确保 Rust 产物确实是对目标架构（防宿主架构兜底混入）
if command -v file >/dev/null 2>&1; then
	echo "==> 后端二进制信息: $(file -b "$BIN_PATH")"
fi
case "$RUST_TRIPLE" in
	aarch64-*) EXPECT_ELF="aarch64" ;;
	x86_64-*)  EXPECT_ELF="x86-64" ;;
	mipsel-*)  EXPECT_ELF="MIPS" ;;
	mips-*)    EXPECT_ELF="MIPS" ;;
	armv7-*)   EXPECT_ELF="ARM" ;;
	*)         EXPECT_ELF="" ;;
esac
if [ -n "$EXPECT_ELF" ] && command -v file >/dev/null 2>&1; then
	if file -b "$BIN_PATH" | grep -qi "$EXPECT_ELF"; then
		echo "==> ELF 架构核对通过（期望含 $EXPECT_ELF）"
	else
		echo "ERROR: 后端二进制架构与目标 $RUST_TRIPLE 不符，疑似宿主架构兜底产物"
		file -b "$BIN_PATH"
		exit 1
	fi
fi

# ---------- 6.3) 注入同一份后端二进制并编译 Deck 前端单包 ----------
MAIN_BIN_SHA=$(sha256sum "$BIN_PATH" | awk '{print $1}')
MAIN_BIN_SIZE=$(wc -c < "$BIN_PATH")
echo "==> 标准包后端二进制: sha256=${MAIN_BIN_SHA} (${MAIN_BIN_SIZE} bytes)"
DECK_BIN_STAGE="$DECK_PKG/root/usr/bin/mt5700d"
mkdir -p "$(dirname "$DECK_BIN_STAGE")"
cp "$BIN_PATH" "$DECK_BIN_STAGE"
chmod 0755 "$DECK_BIN_STAGE"
[ "$(sha256sum "$DECK_BIN_STAGE" | awk '{print $1}')" = "$MAIN_BIN_SHA" ] \
	|| { echo "ERROR: 注入 Deck 包的后端二进制与标准包不一致"; exit 1; }

echo "==> 编译 Deck 前端单包（luci-app-mt5700deck：Deck 前端 + 同一后端二进制）"
make "package/luci-app-mt5700deck/clean" V=s >/dev/null 2>&1 || true
make "package/luci-app-mt5700deck/compile" V=s

# 后端一致性硬闸门：Deck 包安装树里的 /usr/bin/mt5700d 必须与标准包逐字节相同。
DECK_BIN_PATH=""
DECK_BIN_PATH=$(find build_dir -type f -path '*/luci-app-mt5700deck/ipkg-*/*/usr/bin/mt5700d' -print -quit 2>/dev/null || true)
if [ -z "$DECK_BIN_PATH" ]; then
	DECK_BIN_PATH=$(find build_dir -type f -path '*/luci-app-mt5700deck/.pkgdir/*/usr/bin/mt5700d' -print -quit 2>/dev/null || true)
fi
if [ -z "$DECK_BIN_PATH" ]; then
	DECK_BIN_PATH=$(find build_dir -type f -path '*/luci-app-mt5700deck/*/usr/bin/mt5700d' ! -path '*/root/usr/bin/mt5700d' -print -quit 2>/dev/null || true)
fi
[ -n "$DECK_BIN_PATH" ] || {
	echo "ERROR: 未找到 Deck 包的安装树后端二进制 usr/bin/mt5700d"
	find build_dir -path '*luci-app-mt5700deck*' -name 'mt5700d' 2>/dev/null | head -20
	exit 1
}
DECK_BIN_SHA=$(sha256sum "$DECK_BIN_PATH" | awk '{print $1}')
echo "==> Deck 包后端产物: $DECK_BIN_PATH"
echo "==> Deck 包后端 sha256=${DECK_BIN_SHA}"
if [ "$DECK_BIN_SHA" != "$MAIN_BIN_SHA" ]; then
	echo "ERROR: Deck 包与标准包的后端二进制不一致（backend mismatch）"
	exit 1
fi
echo "==> 后端一致性核对通过：两个单包内嵌的 /usr/bin/mt5700d 逐字节相同"

echo "==> 【构建执行 5/5】收集与校验产物"
# ---------- 7) 收集产物到 $OUT_DIR/<真实架构>/（白名单：只收本项目包）----------
# 系统库（libc/libgcc1/libstdcpp6/libatomic1/libquadmath1/libpthread/librt 等）由 opkg/apk
# 在安装时按依赖自动解决，不应出现在 Release 资产里。
# 注意 luci-app-mt5700* 同时覆盖标准包与 Deck 包（luci-app-mt5700deck），
# i18n 语言包则必须把两套前缀都列上（luci-i18n-mt5700* 不含 luci-i18n-mt5700deck*）。
mkdir -p "$OUT_DIR/${ARCH_PKGS}"
find bin -type f \( -name '*.apk' -o -name '*.ipk' \) \
	\( -name 'luci-app-mt5700*' -o -name 'luci-i18n-mt5700*' -o -name 'luci-i18n-mt5700deck*' \) \
	-exec cp {} "$OUT_DIR/${ARCH_PKGS}/" \;
echo "==> 产物（仅本项目包）："
ls -la "$OUT_DIR/${ARCH_PKGS}/"
echo "==> bin 下全部包（排查用）："
find bin -type f \( -name '*.apk' -o -name '*.ipk' \) 2>/dev/null | sort | head -50

# 架构元数据：workflow 用它核对「矩阵期望架构 == SDK 实际架构」，
# 也随 artifact 保留，便于事后追溯某个包究竟是哪个架构编出来的。
APK_VER=$(apk --version 2>/dev/null | head -1 || true)
cat > "$OUT_DIR/${ARCH_PKGS}/ARCH.txt" <<EOF
ARCH_PACKAGES=${ARCH_PKGS}
EXPECTED_ARCH=${EXPECTED_ARCH}
MATCH=$([ "$ARCH_PKGS" = "$EXPECTED_ARCH" ] && echo yes || echo no)
TARGET_BOARD=${TGT_BOARD:-unknown}
TARGET_SUBTARGET=${TGT_SUB:-unknown}
OPENWRT_VER=${VER}
RUST_TRIPLE=${RUST_TRIPLE}
APK_TOOLS=${APK_VER:-none}
PKG_VERSION=${SRC_PKG_VERSION}
PKG_RELEASE=${SRC_PKG_RELEASE}
DECK_REPO=https://github.com/LianXia233/luci-app-mt5700deck
DECK_COMMIT=${DECK_SHA_SHORT}
DECK_COMMIT_FULL=${DECK_SHA_FULL}
BACKEND_SHA256=${MAIN_BIN_SHA}
BACKEND_SIZE=${MAIN_BIN_SIZE}
EOF
cat "$OUT_DIR/${ARCH_PKGS}/ARCH.txt"

# 产物完整性闸门：标准前端包、Deck 前端包及两者的中文语言包缺一不可。
# 命名对照：
#   apk: luci-app-mt5700-<ver>-r<rel>.apk / luci-app-mt5700deck-<ver>-r<rel>.apk
#   ipk: luci-app-mt5700_<ver>-r<rel>_<arch>.ipk / luci-app-mt5700deck_...
for p in luci-app-mt5700 luci-app-mt5700deck luci-i18n-mt5700-zh-cn luci-i18n-mt5700deck-zh-cn; do
	if [ -z "$(find "$OUT_DIR/${ARCH_PKGS}" -maxdepth 1 -type f \( -name "${p}-*.apk" -o -name "${p}_*.ipk" \) -print -quit)" ]; then
		echo "ERROR: $OUT_DIR/${ARCH_PKGS} 缺少 ${p} 包产物（arch=${ARCH_PKGS}）"
		ls -la "$OUT_DIR/${ARCH_PKGS}"
		exit 1
	fi
done

# 单包必须内含后端二进制。
# OpenWrt 24.10+ .apk 不是标准 tar.gz（file 显示 data），不能用 tar 列目录。
# 校验策略：ipk 用 tar 列文件；apk 用「安装树（前面已做过逐字节比对）+ 包体体积」判定。
for p in luci-app-mt5700 luci-app-mt5700deck; do
	PKG_FILE=$(find "$OUT_DIR/${ARCH_PKGS}" -maxdepth 1 -type f \( -name "${p}-*.apk" -o -name "${p}_*.ipk" \) -print -quit)
	[ -n "$PKG_FILE" ] || { echo "ERROR: 未找到 ${p} 主包"; exit 1; }
	PKG_SZ=$(wc -c < "$PKG_FILE")
	echo "==> 校验主包 $(basename "$PKG_FILE") (${PKG_SZ} bytes)"
	case "$PKG_FILE" in
		*.ipk)
			if tar -xzOf "$PKG_FILE" ./data.tar.gz 2>/dev/null | tar -tzf - 2>/dev/null | grep -qE '(^|/)usr/bin/mt5700d$'; then
				echo "==> 已确认 ipk 内含 usr/bin/mt5700d"
			elif [ "$PKG_SZ" -gt 500000 ]; then
				echo "==> ipk 压缩包列表未命中，但包体 ${PKG_SZ}B 且安装树已校验，判定通过"
			else
				echo "ERROR: ${p} ipk 缺少 mt5700d"
				exit 1
			fi
			;;
		*.apk)
			# 纯前端约 100-200KB；含 Rust musl 后端约 1MB+
			if [ "$PKG_SZ" -gt 500000 ]; then
				echo "==> apk 包体 ${PKG_SZ}B，判定为前后端一体单包"
			else
				echo "ERROR: ${p} apk 过小 (${PKG_SZ}B)，疑似只有前端"
				exit 1
			fi
			;;
	esac
done
echo "==> SDK 构建完成（arch=${ARCH_PKGS}，标准 + Deck 双前端单包，后端相同）"

echo "==> 【构建执行】阶段完成（arch=${ARCH_PKGS}）"
fi

if [ "$PHASE" = "build" ]; then
	echo "==> 【构建执行】阶段完成（全部产物已输出到 $OUT_DIR）"
fi
