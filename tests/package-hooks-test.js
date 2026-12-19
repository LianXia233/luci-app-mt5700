#!/usr/bin/env node
'use strict';

/*
 * package-hooks-test.js：包管理器生命周期钩子的静态契约。
 *
 * 覆盖 Task 16 的三条硬约束：
 *   1) preinst 在二进制解包前只做最小准备，绝不调用 mt5700d；
 *   2) postinst 在二进制就位后调用 Rust 迁移/默认配置，再 enable/start
 *      并直接调 --ensure-interfaces（不再经 init.d 转发）；
 *   3) prerm/postrm 只在 remove 时停服务/清 rc.d，升级路径不动服务，
 *      且不删除 /etc/config 下的用户配置。
 *
 * 用法：node tests/package-hooks-test.js
 */

const assert = require('assert');
const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const makefile = fs.readFileSync(path.join(root, 'Makefile'), 'utf8');
const hooksFile = path.join(root, 'package-hooks.mk');
const hooks = fs.readFileSync(hooksFile, 'utf8');
const deckMakefile = fs.readFileSync(path.join(root, 'packaging', 'deck', 'Makefile.in'), 'utf8');

/* 0. 钩子必须集中在一份共享文件里，标准包与 Deck 变体包都在 include luci.mk 之前引入。 */
assert(/include \$\(CURDIR\)\/package-hooks\.mk/.test(makefile), 'Makefile 必须 include $(CURDIR)/package-hooks.mk');
assert(/include \$\(CURDIR\)\/package-hooks\.mk/.test(deckMakefile), 'Deck 变体 Makefile 必须 include $(CURDIR)/package-hooks.mk');
assert(makefile.indexOf('package-hooks.mk') < makefile.indexOf('feeds/luci/luci.mk'), 'Makefile 必须先 include 钩子再 include luci.mk');
assert(deckMakefile.indexOf('package-hooks.mk') < deckMakefile.indexOf('feeds/luci/luci.mk'), 'Deck Makefile 必须先 include 钩子再 include luci.mk');

function hook(name) {
	const re = new RegExp('define Package/\\$\\(PKG_NAME\\)/' + name + '\\n([\\s\\S]*?)\\nendef');
	const m = re.exec(hooks);
	assert(m, 'package-hooks.mk 缺少 ' + name + ' 定义');
	return m[1];
}

const preinst = hook('preinst');
const postinst = hook('postinst');
const prerm = hook('prerm');
const postrm = hook('postrm');

/* 1. preinst：二进制尚未解包，只能复制旧配置。 */
assert(!/mt5700d\s+--/.test(preinst), 'preinst 不得调用尚未解包的 mt5700d 子命令');
assert(/at-webserver/.test(preinst) && /cp -f/.test(preinst), 'preinst 应把旧配置复制到迁移目录');
assert(/IPKG_INSTROOT/.test(preinst), 'preinst 必须尊重 IPKG_INSTROOT');

/* 2. postinst：迁移 → 默认配置 → 合并 .apk-new → enable/start → 接口核对。 */
assert(/--migrate-legacy/.test(postinst), 'postinst 必须调用 --migrate-legacy');
assert(/--init-defaults/.test(postinst), 'postinst 必须调用 --init-defaults');
assert(/\.apk-new/.test(postinst) && /\.opkg-new/.test(postinst), 'postinst 必须合并 apk/opkg 受保护文件');
assert(/mt5700d enable/.test(postinst), 'postinst 必须 enable 服务');
assert(/restart|start/.test(postinst), 'postinst 必须拉起服务');
assert(/mt5700d --ensure-interfaces/.test(postinst), 'postinst 必须直接调 --ensure-interfaces');
assert(!/ensure_interfaces/.test(postinst), 'postinst 不应再经 init.d EXTRA_COMMANDS 转发');
assert(/luci-indexcache/.test(postinst) && /rpcd reload/.test(postinst), 'postinst 必须清 LuCI 缓存并 reload rpcd');

/* 3. prerm/postrm：只处理 remove，升级保持服务与 rc.d 不动。 */
for (const [name, src] of [['prerm', prerm], ['postrm', postrm]]) {
	assert(/case "\$\$1" in/.test(src), name + ' 必须按 $1 区分 remove/upgrade');
	assert(/remove\)/.test(src), name + ' 必须处理 remove 分支');
	assert(/IPKG_INSTROOT/.test(src), name + ' 必须尊重 IPKG_INSTROOT');
	/* apk 的 pre-deinstall / post-deinstall 不传 $1；空参数分支必须存在且只在 apk 下生效 */
	assert(/"\)/.test(src) && /command -v apk/.test(src), name + ' 必须兼容 apk 无参数卸载脚本');
}
assert(/mt5700d stop/.test(prerm), 'prerm remove 必须停服务');
assert(!/mt5700d stop/.test(postrm), 'postrm 不应重复 stop');
assert(/mt5700d disable/.test(postrm), 'postrm remove 必须 disable');
assert(/rm -f \/etc\/rc\.d\/S99mt5700d/.test(postrm), 'postrm 必须清理 S99 rc.d 链接');
assert(!/rm .*\/etc\/config\/mt5700d/.test(postrm), 'postrm 不得删除用户配置');
assert(!/rm .*\/etc\/mt5700d\/migrate-state/.test(postrm), 'postrm 不得删除迁移标记');
assert(/rpcd reload/.test(postrm), 'postrm 卸载后必须 reload rpcd，注销缓存的 mt5700 ucode 对象');

/* 4. 兼容性：postinst 的 restart 失败仍要回到 start，避免升级后服务停着。 */
assert(/restart[^\n]*\|\|[^\n]*start/.test(postinst), 'postinst restart 失败必须回退 start');

console.log('package hooks: 4 个生命周期钩子契约通过');
