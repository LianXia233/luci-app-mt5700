#!/bin/sh
# 全仓 Shell / 外部命令依赖审计（Task 20 证据脚本）
#
# 用法: scripts/audit-shell-deps.sh [BASE_REF]
#   BASE_REF  迁移起点提交，默认 69398b3（ce2fabf「新增 Rust 原生化全量审计」的父提交）
#
# 只读：不修改任何文件，输出即为可引用的审计证据。任何一项计数变化都应能在
# CHANGELOG/审计文档里找到对应说明，否则视为未说明的 Shell 回归。
set -u

BASE="${1:-69398b3}"
REPO=$(cd "$(dirname "$0")/.." && pwd)
cd "$REPO" || exit 1

hr() { printf '\n== %s ==\n' "$1"; }
count_grep() { # count_grep <ref> <pattern> [path...]
	ref="$1"; pat="$2"; shift 2
	n=$(git grep -c -E "$pat" "$ref" -- "$@" 2>/dev/null | awk -F: '{s+=$NF} END {print s+0}')
	echo "$n"
}

echo "# luci-app-mt5700 Shell / 外部命令依赖审计"
echo "# 时间: $(date -u '+%Y-%m-%dT%H:%M:%SZ')  HEAD: $(git rev-parse --short HEAD)  基线: $BASE"

hr "1. 设备端 Shell 文件与行数（迁移前 → 迁移后）"
printf '%-46s %8s %8s\n' 文件 迁移前 迁移后
for f in root/etc/init.d/mt5700d root/etc/uci-defaults/mt5700d \
         root/etc/hotplug.d/usb/99-mt5700d root/etc/hotplug.d/iface/99-mt5700d \
         root/usr/libexec/mt5700d/on-uplink.sh root/usr/libexec/mt5700d/migrate-legacy.sh; do
	before=$(git show "$BASE:$f" 2>/dev/null | wc -l)
	[ -f "$f" ] && after=$(wc -l < "$f") || after="-"
	printf '%-46s %8s %8s\n' "$f" "$before" "$after"
done
before_total=0
for f in root/etc/init.d/mt5700d root/etc/uci-defaults/mt5700d \
         root/etc/hotplug.d/usb/99-mt5700d root/etc/hotplug.d/iface/99-mt5700d \
         root/usr/libexec/mt5700d/on-uplink.sh root/usr/libexec/mt5700d/migrate-legacy.sh; do
	before_total=$((before_total + $(git show "$BASE:$f" 2>/dev/null | wc -l)))
done
after_total=0
for f in root/etc/init.d/mt5700d root/etc/uci-defaults/mt5700d \
         root/etc/hotplug.d/usb/99-mt5700d root/etc/hotplug.d/iface/99-mt5700d; do
	after_total=$((after_total + $(wc -l < "$f")))
done
echo "设备端合计: 迁移前 ${before_total} 行 → 迁移后 ${after_total} 行"

hr "2. rpcd ucode 插件的外部进程调用"
printf 'fs.popen            迁移前 %s → 迁移后 %s\n' "$(count_grep "$BASE" 'fs\.popen' root/usr/share/rpcd/ucode/mt5700.uc)" "$(count_grep HEAD 'fs\.popen' root/usr/share/rpcd/ucode/mt5700.uc)"
printf '/bin/sh -c          迁移前 %s → 迁移后 %s\n' "$(count_grep "$BASE" '/bin/sh -c' root/usr/share/rpcd/ucode/mt5700.uc)" "$(count_grep HEAD '/bin/sh -c' root/usr/share/rpcd/ucode/mt5700.uc)"
# 只数真正 fork 外部命令的写法（popen/findNcBin/rpcSendLines），注释里提到 nc 不算
printf 'fork nc（popen）    迁移前 %s → 迁移后 %s\n' "$(count_grep "$BASE" 'popen.*nc|ncBin' root/usr/share/rpcd/ucode/mt5700.uc)" "$(count_grep HEAD 'popen.*nc|ncBin' root/usr/share/rpcd/ucode/mt5700.uc)"
printf '临时请求文件 /tmp/mt5700-rpc  迁移前 %s → 迁移后 %s\n' "$(count_grep "$BASE" '/tmp/mt5700-rpc' root/usr/share/rpcd/ucode/mt5700.uc)" "$(count_grep HEAD '/tmp/mt5700-rpc' root/usr/share/rpcd/ucode/mt5700.uc)"

hr "3. ucode 插件 require 的模块"
grep -oE "require\('[a-z0-9_]+'\)" root/usr/share/rpcd/ucode/mt5700.uc | sort -u

hr "4. Rust 侧外部命令调用（Command::new，全仓）"
grep -rhoE 'Command::new\("[a-z0-9_.-]+"\)' src/rust/src --include=*.rs | sort | uniq -c | sort -rn

hr "5. 业务 Shell 残留（设备端 root/ 下所有 shebang 脚本）"
found=0
for f in $(git ls-files 'root/*'); do
	head -1 "$f" 2>/dev/null | grep -qE '^#!.*(sh|bash)' || continue
	echo "  $f（$(wc -l < "$f") 行）"
	found=$((found+1))
done
[ "$found" -eq 0 ] && echo "  无"
echo "  合计 $found 个"

hr "6. 构建/测试脚本（非设备端，允许保留）"
for f in $(git ls-files 'scripts/*' 'tests/*'); do
	head -1 "$f" 2>/dev/null | grep -qE '^#!.*(sh|bash)' || continue
	echo "  $f（$(wc -l < "$f") 行）"
done

hr "7. 包管理器钩子（内联在 Makefile，非独立文件）"
grep -oE 'define Package/luci-app-mt5700/(preinst|postinst|prerm|postrm)' Makefile | sed 's/define Package\/luci-app-mt5700\//  /'
