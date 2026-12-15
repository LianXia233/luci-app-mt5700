# 本 Makefile 由 luci.mk 在包构建阶段调用（`make clean compile` / `make install`），
# 运行在 $(PKG_BUILD_DIR)/src/ 下。Rust 源码位于 src/rust/。
#
# 作用：把 Rust 后端 mt5700d 编进 luci-app-mt5700 同一个包，
#      使前端 LuCI 页面 + 后端二进制合为单个 apk/ipk，安装时不再依赖独立的
#      mt5700d 包（v1.0.0 正因为该包未产出导致 apk 报依赖缺失）。
#
# 链路：luci.mk Build/Compile → 本文件 compile → cargo build
#      luci.mk Package/install（$(wildcard ${CURDIR}/src) 分支）→ Build/Install/Default
#      → 本文件 install → $(DESTDIR)/usr/bin/mt5700d

RUST_DIR := rust

# ---- 版本号：与包版本单一来源 ----
# 优先用顶层 Makefile 导出的 MT5700_VERSION（= PKG_VERSION）。直接在 src/ 下
# 执行 `make compile` 时拿不到该变量（子 make 不继承未导出的变量），此时从
# 上级 Makefile 解析 PKG_VERSION —— OpenWrt 的 Build/Prepare 会把包目录
# （含顶层 Makefile）整份拷到 $(PKG_BUILD_DIR)，所以这条路在 SDK 构建里同样成立。
# 两者都落空时不做兜底：交给 Rust 侧的 option_env! 回退 Cargo.toml 的 version。
MT5700_VERSION := $(strip $(MT5700_VERSION))
ifeq ($(MT5700_VERSION),)
MT5700_VERSION := $(shell sed -n 's/^PKG_VERSION:=//p' "$(CURDIR)/../Makefile" 2>/dev/null | head -n 1)
endif

# ---- OpenWrt 架构 → Rust musl 目标三元组映射 ----
#
# 三种取值的优先级：调用方传入的 RUST_TRIPLE > ARCH_PACKAGES 精确匹配 > ARCH 基础名匹配。
# 全部落空时**直接报错**，不做任何兜底推断。
#
# 为什么不允许兜底：本文件在 SDK/交叉编译环境里执行，宿主架构（容器恒为 x86_64）
# 与目标架构无关。此前按 `uname -m` 兜底，在 ARCH 未命中映射表时会静默编出 x86_64
# 二进制并打进 mipsel/aarch64 的包里——包能装、运行报 Exec format error，
# 而构建阶段零告警（体积闸门反而更容易通过）。宁可让构建失败。
#
# ARCH 与 ARCH_PACKAGES 的区别：
#   ARCH           = 基础 CPU 架构名（arm / mipsel / mips / aarch64 / x86_64）
#   ARCH_PACKAGES  = ARCH + CPU_TYPE 细分（aarch64_cortex-a53 / arm_cortex-a7_neon-vfpv4）
# 大端小端：mips* 是 big-endian，mipsel* 是 little-endian，两者不可混用。
#
# aarch64_cortex-a53 与 aarch64_generic 都是 ARMv8-A 指令集，Rust 侧统一用
# aarch64-unknown-linux-musl（默认 target-cpu=generic）即可，无需区分。
RUST_TARGET_x86_64         := x86_64-unknown-linux-musl
RUST_TARGET_aarch64        := aarch64-unknown-linux-musl
RUST_TARGET_mipsel         := mipsel-unknown-linux-musl
RUST_TARGET_mips           := mips-unknown-linux-musl
RUST_TARGET_riscv64        := riscv64-unknown-linux-musl
RUST_TARGET_arm            := armv7-unknown-linux-musleabihf

# ARCH 可能带 CPU 优化后缀（部分构建系统把 ARCH_PACKAGES 当 ARCH 用），补齐常见组合
RUST_TARGET_mipsel_24kc    := mipsel-unknown-linux-musl
RUST_TARGET_mips_24kc      := mips-unknown-linux-musl
RUST_TARGET_mips_74kc      := mips-unknown-linux-musl
RUST_TARGET_mips_24kec     := mips-unknown-linux-musl
RUST_TARGET_aarch64_cortex-a53  := aarch64-unknown-linux-musl
RUST_TARGET_aarch64_cortex-a72  := aarch64-unknown-linux-musl
RUST_TARGET_aarch64_cortex-a76  := aarch64-unknown-linux-musl
RUST_TARGET_aarch64_generic     := aarch64-unknown-linux-musl

# arm 细分类：OpenWrt 里 ARCH=arm 覆盖 armv5/v6/v7 三档 ABI。
# 一律映射 armv7 会让 armv5（AR7/IXP 等）与 armv6（BCM2835 等）目标板
# 装上就打 Illegal instruction，因此按 ARCH_PACKAGES 细分。
RUST_TARGET_arm_arm926ej-s       := armv5-unknown-linux-musleabi
RUST_TARGET_arm_xscale           := armv5-unknown-linux-musleabi
RUST_TARGET_arm_fa526            := armv5-unknown-linux-musleabi
RUST_TARGET_arm_arm1176jzf-s_vfp := armv6-unknown-linux-musleabihf
RUST_TARGET_arm_arm1176jzf-s     := armv6-unknown-linux-musleabihf

# 先试 ARCH_PACKAGES 精确匹配，再退回 ARCH 基础名
RUST_LOOKUP_KEY := $(if $(RUST_TARGET_$(ARCH_PACKAGES)),$(ARCH_PACKAGES),$(ARCH))
RUST_TARGET := $(if $(RUST_TRIPLE),$(RUST_TRIPLE),$(RUST_TARGET_$(RUST_LOOKUP_KEY)))

ifeq ($(strip $(RUST_TARGET)),)
$(error 无法推断 Rust 目标三元组（ARCH=$(ARCH) ARCH_PACKAGES=$(ARCH_PACKAGES) RUST_TRIPLE=$(RUST_TRIPLE)）。请显式传入 RUST_TRIPLE=<triple>；本构建禁止按宿主架构兜底，否则会产出错误架构的二进制)
endif

# 产物目录必须带包管理器格式后缀（CONFIG_USE_APK 是 buildroot 的 Kconfig 开关，
# apk SDK 里为 y、opkg SDK 里为空；include/package-pack.mk 即按它分流产物格式）。
#
# 为什么：SDK 在 25.12(apk) 与 24.10(opkg) 两套容器里各自构建，但 OUT_DIR 常常是
# 同一份工作区目录（CNB 六个并行任务共享 ./out），build_dir 的 basename 也相同
# （都是 luci-app-mt5700-<ver>）。Cargo 的 target/<triple>/release/ 因此会被两个
# 构建共用：后跑的 cargo 看到「产物比源码新」就直接判定无需重编，把**另一套 C
# 工具链链接出来的二进制**原样复制进本格式的包。同一架构的 apk / ipk 出现不同
# 的二进制就是这么来的，且两边都不会报错。按格式分目录后互不相干。
#
# 注意：不能用 FROM_APK——OpenWrt 构建体系（含 24.10 分支与 feeds）里不存在这个
# 变量，写它等于恒取 opkg 分支，隔离形同虚设。
# 落点放在 src/ 的**同级** target/，而不是 src/rust/target（cargo 默认）：
# 构建时本文件在 $(PKG_BUILD_DIR)/src 下执行，同级即 $(PKG_BUILD_DIR)/target，
# 任何「整份拷贝 src/」的动作（OpenWrt Build/Prepare、scripts/sdk-build.sh）
# 都不会把它带进包源码树。此前它落在 src/ 内部，SDK 拷包后 buildroot 要对
# 十几万个目标文件算包 hash，make 会长时间静默挂住而不是报错。
CARGO_TARGET_DIR := $(CURDIR)/../target/$(if $(CONFIG_USE_APK),apk,opkg)
BIN := $(CARGO_TARGET_DIR)/$(RUST_TARGET)/release/mt5700d

.PHONY: all compile clean install

all: compile

compile:
	@echo "==> [mt5700] cargo build: ARCH=$(ARCH) ARCH_PACKAGES=$(ARCH_PACKAGES) RUST_TARGET=$(RUST_TARGET) MT5700_VERSION=$(MT5700_VERSION)"
	cd $(RUST_DIR) && \
		CARGO_TARGET_DIR="$(CARGO_TARGET_DIR)" \
		MT5700_VERSION="$(MT5700_VERSION)" \
		cargo build --locked $(CARGO_BUILD_STD_FLAGS) --release --target $(RUST_TARGET)
	test -x "$(BIN)" || { echo "ERROR: cargo 未产出 $(BIN)"; exit 1; }
	@echo "==> [mt5700] 后端二进制就绪: $(BIN)"

install: compile
	# 注意：luci.mk 调用本子 Makefile 时只传 DESTDIR，不传 INSTALL_DIR/INSTALL_BIN，
	# 直接用 mkdir/cp/chmod（SDK 容器内必有），避免 Error 127。
	mkdir -p "$(DESTDIR)/usr/bin"
	cp "$(BIN)" "$(DESTDIR)/usr/bin/mt5700d"
	chmod 0755 "$(DESTDIR)/usr/bin/mt5700d"

clean:
	cd $(RUST_DIR) && cargo clean 2>/dev/null || true
	rm -rf "$(CARGO_TARGET_DIR)"
