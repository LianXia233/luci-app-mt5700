include $(TOPDIR)/rules.mk

LUCI_TITLE:=LuCI support for mt5700d (MT5700M 5G modem)
# 后端 Rust 二进制已随本包一起编译安装（见 src/Makefile），不再依赖独立后端包。
# 运行期依赖：全部是**系统既有组件**，不随本包编译，只在 control 里落 Depends，
# 由设备侧 opkg/apk 从官方源解析（SDK 里这些包都是预编译索引，不会触发重新构建）。
#   ubus      —— ubusd 与 /usr/bin/ubus；后端靠它注册 mt5700d 对象、调 netifd/fw4
#   netifd    —— network.interface.* 对象与 /sbin/ifup|ifdown，后端不自己改链路状态
#   firewall4 —— fw4 的 `firewall` ubus 对象，规则 reload 走它
#   ucode-mod-ubus / ucode-mod-uci —— rpcd 插件 mt5700.uc 直接 require 这两个模块，
#              不能只靠 luci-base 间接带入（它只保证 rpcd 与 ucode 本体）
#
# 刻意**不**声明 kmod-usb-serial(-option)：`+kmod-*` 会让 buildroot 在 SDK 里真的
# 去编译内核模块树（实测把 kmod-crypto-hw-safexcel 一整串都拉起来，构建时间与
# 失败面同时放大）。串口驱动由设备固件自带，包内只做 new_id 绑定与状态展示。
# 同理绝不加 usbutils：它会拉 libusb，SDK 里 configure 直接失败（a81a6ad 已踩过）。
LUCI_DEPENDS:=+ubus +netifd +firewall4 +ucode-mod-ubus +ucode-mod-uci
# 包内含架构相关二进制，不能是 all；置空让 package.mk 按板级架构打包
LUCI_PKGARCH:=

PKG_NAME:=luci-app-mt5700
PKG_VERSION:=2.4.1
PKG_RELEASE:=1

# Rust 后端版本号单一来源：把 PKG_VERSION 以环境变量导出，子 make
# （luci.mk Build/Compile → src/Makefile）会继承它，再由 src/Makefile
# 传给 cargo（见 src/Makefile）。发版只需改上面一行。
export MT5700_VERSION:=$(PKG_VERSION)

# 打包前强制 init.d / uci-defaults 可执行（防止部分 checkout 丢失 +x 导致
# post-install 报 Permission denied）
define Build/Prepare
	$(call Build/Prepare/Default)
	chmod 0755 $(PKG_BUILD_DIR)/root/etc/init.d/mt5700d 2>/dev/null || true
	chmod 0755 $(PKG_BUILD_DIR)/root/etc/uci-defaults/mt5700d 2>/dev/null || true
	chmod 0755 $(PKG_BUILD_DIR)/root/etc/hotplug.d/iface/99-mt5700d 2>/dev/null || true
	chmod 0755 $(PKG_BUILD_DIR)/root/etc/hotplug.d/usb/99-mt5700d 2>/dev/null || true
endef

# 包生命周期钩子（conffiles / preinst / postinst / prerm / postrm）与 Deck
# 前端包共用同一份实现，见 package-hooks.mk；必须在 include luci.mk 之前引入。
include $(CURDIR)/package-hooks.mk

# 关闭前端 JS 压缩：luci.mk 在 Package/install 阶段默认用 jsmin 把 htdocs 下
# 所有 .js 压成单行（受 CONFIG_LUCI_JSMIN 与 LUCI_MINIFY_JS 双重控制）。
# 设为 0 后 JsMin 变为空操作宏，产物保留未压缩源码，便于线上排查与对比。
# 另由 scripts/sdk-build.sh 在 .config 中显式关闭 CONFIG_LUCI_JSMIN（双保险）。
LUCI_MINIFY_JS:=0

include $(TOPDIR)/feeds/luci/luci.mk

# call BuildPackage - OpenWrt buildroot signature
