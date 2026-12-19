# 包生命周期钩子（标准前端包 luci-app-mt5700 与 Deck 前端包 luci-app-mt5700deck 共用）
#
# 两个单包都内嵌同一套后端（/usr/bin/mt5700d、/etc/init.d/mt5700d、hotplug、
# rpcd ucode 与 /etc/config/mt5700d），因此 conffiles / preinst / postinst /
# prerm / postrm 必须完全一致。这里以 $(PKG_NAME) 参数化，由两个包的 Makefile
# 在 include luci.mk 之前 include 本文件，避免两份钩子随版本演进漂移。
#
# 注意：include 必须发生在 include luci.mk 之前——luci.mk 用
# `ifndef Package/$(PKG_NAME)/postinst` 判断是否套用默认 postinst，一旦这里
# 定义了同名目标，默认实现会被整段跳过（因此下面的 postinst 已显式补齐
# luci-indexcache / luci-modulecache 清理与 rpcd reload）。

# 升级时保留迁移后的配置文件。preinst 会在新文件解包前把旧路径的用户配置
# 搬到这个路径；没有 conffiles 声明时，opkg/apk 升级会用包内默认文件覆盖它。
define Package/$(PKG_NAME)/conffiles
/etc/config/mt5700d
endef

# 旧 UCI 配置必须在包文件解包前抢救。
#
# 原因：postinst 在解包之后才执行，那时新版 /etc/config/mt5700d 默认文件已经
# 落地，脚本会因目标存在而跳过迁移；也不能指望包管理器清理受保护路径下的
# 旧文件。preinst 是本包唯一能在旧文件仍完整、新文件尚未落地时介入的钩子。
#
# 这里只做「复制到临时位置」：此刻新包尚未解包，新二进制还不存在，
# 调不到迁移模块；路径替换与落盘统一放在 postinst 的 `--migrate-legacy`，规则只保留一份。
# 临时目录放在 overlay 而不是 /tmp：解包后若断电，tmpfs 清空会让旧配置彻底丢失。
#
# 复制前必须先清掉上一次安装可能残留的备份目录：备份只在「本次安装的
# preinst → postinst」窗口内有效，带着陈旧备份进入下一次安装，脚本会拿
# 旧备份覆盖用户后来在新版本里改过的配置。
define Package/$(PKG_NAME)/preinst
#!/bin/sh
[ -n "$${IPKG_INSTROOT}" ] || {
	rm -rf /etc/mt5700d-migrate
	if [ -f /etc/config/at-webserver ]; then
		if [ -f /etc/config/mt5700d ]; then
			# 异常升级态：两份并存时保留较新的目标，旧文件留档供人工恢复。
			cp -f /etc/config/mt5700d /etc/config/mt5700d.pre-migration 2>/dev/null || true
			mv -f /etc/config/at-webserver /etc/config/at-webserver.pre-migration 2>/dev/null || true
			logger -t mt5700d "UCI 新旧配置并存，已保留 mt5700d 并备份旧配置" 2>/dev/null || true
		else
			mkdir -p /etc/mt5700d-migrate
			cp -f /etc/config/at-webserver /etc/mt5700d-migrate/legacy-config
			logger -t mt5700d "已在解包前保存旧 UCI 配置" 2>/dev/null || true
		fi
	fi
}
exit 0
endef

# 安装/升级完成后强制注册开机自启并拉起服务。
#
# 背景：本包的 root/etc/init.d/mt5700d 执行位曾两次静默回退
# （100755 → 100644），安装阶段的 enable 会以 Permission denied 失败，
# /etc/rc.d/S99mt5700d 从此缺失，服务永远不开机自启——LuCI 上就表现为
# 「未注册 / 进程未运行 / procd 无实例」。uci-defaults 只在首次启动时执行一次，
# 已装好的设备不会再走，所以这里再兜一道：装包或升包时补权限 + enable + 启动。
#
# 严重注意（本包自定义 postinst 的代价）：luci.mk 的默认 postinst 是用
# `ifndef Package/$(PKG_NAME)/postinst` 保护的，一旦本文件在 include luci.mk 之前
# 定义了同名目标，默认实现会被**整段跳过**。而默认实现里有三件必须做的事：
#     rm -f /tmp/luci-indexcache.*
#     rm -rf /tmp/luci-modulecache/
#     /etc/init.d/rpcd reload
# 缺了 rpcd reload，rpcd 不会重新扫描 /usr/share/rpcd/ucode/ 与 acl.d/，新装的
# mt5700.uc 与权限文件不生效，页面上所有 RPC 调用报 Access denied / Method not
# found——表现为「装完就能用的插件，重启前一直报错」，这正是全新安装的必踩故障。
# 因此下面把这三条显式搬进来。
#
# IPKG_INSTROOT 非空表示在为镜像根目录（SDK/ImageBuilder）打包，
# 此时不能真的去 enable/启动，否则会污染宿主机。
define Package/$(PKG_NAME)/postinst
#!/bin/sh
[ -n "$${IPKG_INSTROOT}" ] || {
	# ---------------------------------------------------------------------
	# 旧版本遗留数据迁移（一次性）
	#
	# UCI 配置已在 preinst 阶段复制到 /etc/mt5700d-migrate/；后端的 migrate
	# 模块会用它恢复 /etc/config/mt5700d 并替换旧路径，再处理短信归档、用量、
	# 防火墙规则与旧进程清理。
	# ---------------------------------------------------------------------
	[ -x /usr/bin/mt5700d ] && /usr/bin/mt5700d --migrate-legacy >/dev/null 2>&1 || true
	# 迁移完成后再兜底默认配置：已有配置不动，被删/损坏时从 /rom 或最小段恢复。
	# 放在 restart 之前，保证新服务启动时一定有一份含 config 段的配置可读。
	[ -x /usr/bin/mt5700d ] && /usr/bin/mt5700d --init-defaults >/dev/null 2>&1 || true

	# ---------------------------------------------------------------------
	# 合并 apk/opkg 因「受保护路径」留下的 .apk-new
	#
	# OpenWrt 的 apk 把 /etc/init.d 视为受保护路径（与 /etc/config 同等对待）：
	# 升级时若判定目标文件被本地修改过，就把新版写成 <file>.apk-new 而**不覆盖**。
	# 后果是服务脚本永远停在上一个版本 —— 本插件的关键修复（接口自动创建、
	# 拨号对齐对账、hotplug 协同）全在 init.d 里，不合并等于没升级。
	#
	# 实测（Hiveton H5000M，1.12.3 → 1.12.5）：升级后 /etc/init.d/mt5700d
	# 仍是 11250 字节的旧版，新版 21753 字节躺在 /etc/init.d/mt5700d.apk-new。
	#
	# 这里只合并服务脚本与 uci-defaults；/etc/config 下的 .apk-new 一律不动——
	# 那是用户配置，应由用户决定是否采用新版默认值。
	# ---------------------------------------------------------------------
	for f in /etc/init.d/mt5700d /etc/uci-defaults/mt5700d; do
		for suf in .apk-new .opkg-new; do
			if [ -f "$$f$$suf" ]; then
				mv -f "$$f$$suf" "$$f" && logger -t mt5700d "已用新版覆盖 $$f（来自 $${suf}）"
			fi
		done
		if [ -f "$$f-opkg" ]; then
			mv -f "$$f-opkg" "$$f" && logger -t mt5700d "已用新版覆盖 $$f（来自 -opkg）"
		fi
		chmod 0755 "$$f" 2>/dev/null
	done

	chmod 0755 /etc/init.d/mt5700d 2>/dev/null
	/etc/init.d/mt5700d enable
	/etc/init.d/mt5700d restart 2>/dev/null || /etc/init.d/mt5700d start
	# 安装/升级后立即核对一次模组接口：不存在就创建（V4 必建并取址，V6 也建、
	# 按实际网络状况取址）。服务里的同类检查是在后台跑的，装完这一刻还没跑到。
	# 只建接口、不做 ifup，避免被 DHCP 等待拖住安装进程。
	[ -x /usr/bin/mt5700d ] && /usr/bin/mt5700d --ensure-interfaces >/dev/null 2>&1 || true
	rm -f /tmp/luci-indexcache.*
	rm -rf /tmp/luci-modulecache/
	/etc/init.d/rpcd reload 2>/dev/null
}
exit 0
endef

# 卸载前停服务，但**升级时不停**：
#   - opkg/apk 在升级路径上先跑旧包 prerm、再解包、再跑新包 postinst；
#     若这里无条件 stop，升级窗口会短暂断网，违背「安装失败不断网」约束。
#   - 旧进程在新二进制解包后仍持有已删除的 inode，postinst 的 restart 会
#     让 procd 重新拉起新二进制，不需要 prerm 预先停。
#   - 只在真正 remove 时停服务，避免卸载后残留进程继续占串口/AT 通道。
define Package/$(PKG_NAME)/prerm
#!/bin/sh
[ -n "$${IPKG_INSTROOT}" ] || {
	# opkg 按 $1=remove/upgrade 区分；apk 的 pre-deinstall 不传参数，且升级走
	# pre-upgrade（不执行本脚本）。空参数仅在 apk 环境下按 remove 处理，
	# opkg 若传入空参数保持原行为（不动服务），避免升级路径误停。
	case "$$1" in
		remove)
			/etc/init.d/mt5700d stop >/dev/null 2>&1 || true
			;;
		"")
			if command -v apk >/dev/null 2>&1; then
				/etc/init.d/mt5700d stop >/dev/null 2>&1 || true
			fi
			;;
	esac
}
exit 0
endef

# 卸载后只清理开机自启胶水；用户配置、迁移标记与日志一律保留，
# 便于重装后继续使用或人工排查。升级路径不执行 disable，避免把新包的
# rc.d 链接删掉。
define Package/$(PKG_NAME)/postrm
#!/bin/sh
[ -n "$${IPKG_INSTROOT}" ] || {
	case "$$1" in
		remove)
			/etc/init.d/mt5700d disable >/dev/null 2>&1 || true
			rm -f /etc/rc.d/S99mt5700d /etc/rc.d/K10mt5700d
			/etc/init.d/rpcd reload >/dev/null 2>&1 || true
			;;
		"")
			if command -v apk >/dev/null 2>&1; then
				/etc/init.d/mt5700d disable >/dev/null 2>&1 || true
				rm -f /etc/rc.d/S99mt5700d /etc/rc.d/K10mt5700d
				/etc/init.d/rpcd reload >/dev/null 2>&1 || true
			fi
			;;
	esac
}
exit 0
endef
