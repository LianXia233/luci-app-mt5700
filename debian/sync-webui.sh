#!/bin/bash
# 把 main 前端整体同步到 Debian 独立 WebUI（main v2.x 资源目录为 mt5700d，只覆盖资源与视图）。
#
# 独立外壳 webui/luci.js、webui/app.js、webui/shell.css、webui/index.html
# 是本分支自有文件，不在同步范围内；同步后请跑 tests/debian-webui-test.js。
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC_RES="$ROOT/htdocs/luci-static/resources"
DST_RES="$ROOT/webui/luci-static/resources"
[ -d "$SRC_RES/mt5700d" ] || { echo "错误：找不到 main 前端 $SRC_RES/mt5700d" >&2; exit 1; }
rm -rf "$DST_RES/mt5700d" "$DST_RES/view/mt5700d"
mkdir -p "$DST_RES/view"
cp -a "$SRC_RES/mt5700d" "$DST_RES/mt5700d"
cp -a "$SRC_RES/view/mt5700d" "$DST_RES/view/mt5700d"
echo "已同步 main 前端到 webui/（外壳文件保持不变）"
