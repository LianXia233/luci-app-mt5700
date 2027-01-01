<a id="top"></a>

<div align="center">

<img src="docs/images/readme-banner.svg" alt="mt5700d · MT5700M 5G 模组管理" width="100%" />

# mt5700d · MT5700M 5G 模组管理

**<img src="docs/images/mascot.png" alt="" width="30" height="30" align="absmiddle" style="border-radius:50%;margin-right:6px;" /> 适用于 OpenWrt / ImmortalWrt 的 MT5700M 5G 模组控制中心与 Rust/Tokio 常驻守护**

[![Version](https://img.shields.io/badge/Version-v2.4.9-3b82f6?style=flat-square&logo=git&logoColor=white)](CHANGELOG.md) [![OpenWrt CI](https://img.shields.io/github/actions/workflow/status/LianXia233/luci-app-mt5700/build-openwrt.yml?event=push&label=Build%20OpenWrt&style=flat-square&logo=githubactions&logoColor=white)](https://github.com/LianXia233/luci-app-mt5700/actions/workflows/build-openwrt.yml) [![Static Checks](https://img.shields.io/github/actions/workflow/status/LianXia233/luci-app-mt5700/checks.yml?branch=main&label=Checks&style=flat-square&logo=githubactions&logoColor=white)](https://github.com/LianXia233/luci-app-mt5700/actions/workflows/checks.yml) [![License](https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square&logo=gnu&logoColor=white)](LICENSE)
[![OpenWrt](https://img.shields.io/badge/OpenWrt-24.10%20%7C%2025.12-00C49F?style=flat-square&logo=openwrt&logoColor=white)](https://openwrt.org/) [![ImmortalWrt](https://img.shields.io/badge/ImmortalWrt-Compatible-f97316?style=flat-square)](https://immortalwrt.org/) [![Backend](https://img.shields.io/badge/Backend-Rust%20%7C%20Tokio-DEA584?style=flat-square&logo=rust&logoColor=white)](src/rust/) [![Architecture](https://img.shields.io/badge/Arch-x86__64%20%7C%20aarch64-8b5cf6?style=flat-square)](https://github.com/LianXia233/luci-app-mt5700/releases)
[![Live Demo](https://img.shields.io/badge/Live%20Demo-GitHub%20Pages-0ea5e9?style=flat-square&logo=googlechrome&logoColor=white)](https://lianxia233.github.io/luci-app-mt5700/) [![GitHub Stars](https://img.shields.io/github/stars/LianXia233/luci-app-mt5700?style=flat-square&logo=github)](https://github.com/LianXia233/luci-app-mt5700/stargazers) [![主仓库](https://img.shields.io/badge/主仓库-GitHub-181717?style=flat-square&logo=github)](https://github.com/LianXia233/luci-app-mt5700) [![镜像仓库](https://img.shields.io/badge/镜像仓库-CNB-2F54EB?style=flat-square)](https://cnb.cool/LianXia233/luci-app-mt5700)

<p align="center">
  <b>📦 单包融合交付</b>：12 个 LuCI 管理页面 + 常驻后端 <code>/usr/bin/mt5700d</code>（单包自带后端与前端）<br>
  同一 Release 提供 <b>标准前端</b> 与 <b>Deck 前端</b>（二选一），均同时编译发布 <code>.apk</code>（OpenWrt 25.12）与 <code>.ipk</code>（OpenWrt 24.10）<br>
  自动拨号双判决对账 · 射频信号与 SSB 波束看板 · 全网扫频 · 锁频编排 · 聊天式短信 · AT 终端
</p>

[核心特性](#overview) · [界面预览](#screenshots) · [快速安装](#install) · [系统架构](#architecture) · [功能矩阵](#features) · [数据口径](#metrics) · [消息推送](#notify) · [UCI 配置](#uci) · [兼容性](#compat) · [测试门禁](#tests) · [FAQ](#faq) · [开源许可](#license-section)

</div>

---

> [!NOTE]
> **📌 仓库与镜像**
> - **主仓库（GitHub）**：[LianXia233/luci-app-mt5700](https://github.com/LianXia233/luci-app-mt5700) —— 源码、Issue 与 Release 以此为准；**提 Issue / 反馈请优先使用 [GitHub Issues](https://github.com/LianXia233/luci-app-mt5700/issues)**。
> - **镜像仓库（CNB）**：[cnb.cool/LianXia233/luci-app-mt5700](https://cnb.cool/LianXia233/luci-app-mt5700) —— 方便国内网络访问与下载安装包。
> - **在线交互预览站**：[lianxia233.github.io/luci-app-mt5700](https://lianxia233.github.io/luci-app-mt5700/) —— 免安装体验界面与演示数据。

> [!WARNING]
> **⚠️ 独占串口：严禁与 QModem 等插件同时运行**
> 本插件后端（Rust/Tokio）独占持有模组 AT 串口并调度全部 AT 事务，可独立完成接口创建、自动拨号、防火墙登记与掉线自愈，**无需 QModem**。若与其他串口管理插件并行运行，会争抢串口导致指令乱序、应答错配和拨号卡死。安装前请停用或卸载占用同一模组串口的插件。

---

<a id="overview"></a>

## 🌟 核心特性

| 特性 | 说明 |
|:---|:---|
| 🦀 **Rust / Tokio 常驻守护** | 单实例运行，常规负载实机 VmRSS 仅数 MB 级；后端在 ubus 注册对象 `mt5700d`，LuCI 内部 RPC 经 `rpcd` ucode 走进程内 ubus 直调（不 fork `nc`、不写临时文件、不监听本地业务 TCP）。 |
| 🎯 **真实数据，拒绝注水** | 四大取数铁律：**取不到如实显示「—」、趋势缺口断线不连假点、速率按计数器增量差分、全链路命令与节点可核对**。 |
| 🎛️ **12 个原生管理页面** | 无缝挂载于 LuCI 菜单（标准前端 `移动网络 → 5G 模组管理`；Deck 前端为独立 `MT5700 控制台` 菜单），覆盖射频、链路、锁频、短信与系统运维。 |
| 📱 **PC 与移动端双端体验** | 纯 CSS 响应式布局 + 原生深色模式自适应；12 页签在窄屏折叠为药丸菜单；Toast 通知与顶部提示条为脱离文档流的毛玻璃卡片堆栈（去重、限高、零布局位移）。 |
| 🛫 **飞行模式与无模组识别** | 查询射频前先以 5s 预算预探 `AT+CFUN?`，飞行模式跳过批量射频查询、秒级出占位界面；无模组时后端快速返回离线，不拖死 LuCI 页面。 |
| 🌐 **自动拨号与接口自愈** | 先回读 `AT^SETAUTODIAL?` 再按需下发并复核，联合 `^NDISSTATQRY?` 与 `+CGACT?` 双判决；缺失承载接口与防火墙区域自动补齐（可用 `manage_interface` 关闭改纯手动）。 |
| 💬 **聊天式短信与本地加密归档** | 支持 PDU / Text 收发与长短信合并分片，IM 时间轴展示；已发记录本地 ChaCha20 加密归档（2 MiB 环形配额）。 |
| 🔔 **双通道告警与频率治理** | 企业微信 Webhook（text / markdown / markdown_v2）与 QQ 官方机器人 API v2；四类事件支持独立限频与推送时段窗口（`notify_limit_*`）。 |
| 🔌 **可选外部 WebSocket RPC** | 默认关闭，独立 `axum` 服务（`ws://127.0.0.1:6767/ws`），提供 `Snapshot` / `Delta` / `rev` 二进制同步帧与 `/healthz` 非敏感健康摘要，详见 [`docs/ws-rpc-api.md`](docs/ws-rpc-api.md)。 |

### 📚 进阶文档导航

| 文档 | 内容 |
|:---|:---|
| [短信功能使用手册](docs/sms-usage.md) | 短信界面操作、副作用设置与实机验收清单 |
| [短信链路与 AT 协议参考](docs/sms-at-protocol.md) | 3GPP PDU 编解码、短信链路 AT 序列与超时预算 |
| [外部 WebSocket RPC API](docs/ws-rpc-api.md) | WS 配置、`/healthz` 摘要、二进制同步帧与接入示例 |
| [芯片温度内存环形缓存接口](docs/temp-ring-cache.md) | `/var/run/mt5700d/chiptemp-ring` 只读共享协议（90s 原子更新，供风扇等外部插件联动） |
| [当前版本发布说明 v2.4.9](docs/release-notes/v2.4.9.md) | v2.4.9 飞行模式与通知双端体验优化明细（历史版本见 `docs/release-notes/`） |
| [维护规范 `AGENTS.md`](AGENTS.md) | 版本联动、前端与 UI 双端兼容强制规范、缓存版本戳、署名与脱敏规则 |
| [第三方声明 `THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) | 角色素材权利归属与文件指纹、Rust / Node 依赖许可证审计清单 |

---

<a id="screenshots"></a>

## 📸 界面预览

### 网络状态控制台 (Dashboard)

以下界面截图均取自 **v2.4.9 正式 CI 包实机运行效果**，并已对 IPv4 / IPv6、PCI 等敏感信息做脱敏处理。

控制台按 5 秒周期刷新遥测与信号趋势，首屏展示信号强度与综合评分（RSRP / RSRQ / SINR）、8 路 SSB 波束实测电平、驻网与数据链路状态、实时流量与本次用量统计；下方提供网络 / 设备 / SIM 卡 / APN 信息页签与实时信号趋势图，「高级遥测与硬件诊断」折叠面板内含载波聚合（CA）、12 通道芯片结温矩阵、深度网络诊断与 MCS / QAM 星座图。

<div align="center">
  <img src="docs/images/network-status.png" alt="网络状态页面（v2.4.9 实机脱敏截图）" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 6px 20px rgba(0,0,0,0.15);" />
  <p><sub>图 1：网络状态控制台首屏（信号评分、SSB 波束矩阵、驻网链路、流量与趋势）</sub></p>
</div>

### 多端响应式与深浅色主题适配

页面支持纯 CSS 原生响应式与主题深色模式自适应。以下三张图均为**网络状态页面**的桌面浅色、桌面深色与移动端实机截图：

| 🖥️ 桌面端宽屏布局 | 🌙 原生深色模式适配 | 📱 移动端自适应交互 |
|:---:|:---:|:---:|
| <img src="docs/images/status-layout-desktop.png" alt="网络状态页桌面端宽屏布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> | <img src="docs/images/status-layout-dark.png" alt="网络状态页深色模式布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> | <img src="docs/images/status-layout-mobile.png" alt="网络状态页移动端自适应布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> |

<details>
<summary><b>🔍 查看看板细节、Tab 菜单增强与信号取数口径（点击展开）</b></summary>

> [!TIP]
> **Tab 菜单交互增强（`mt5700d/tabmenu.js`，纯 DOM 增强不改 LuCI 核心）**
> - **横向滚动记忆**：切换、返回或刷新后自动把当前选中页签滚入可视区；滚动位置按路径记忆于 `sessionStorage`。
> - **统一矢量图标**：12 个页签配 24×24 线性 SVG 图标（`stroke=currentColor` 随主题着色）。
> - **窄屏悬浮菜单**：宽度 ≤768px 时页签收进 38px 高药丸触发器，点击弹出气泡浮层；点击外部、再点触发器或按 `Esc` 收起，支持键盘 `Tab` 导航。桌面宽屏保持原生 Tab 栏不变。

> [!NOTE]
> **信号指标取数来源（`AT^HCSQ` 手册 13.5 + 驻留小区优先）**
>
> | 制式 | value1 | value2 | value3 | value4 |
> |:---|:---|:---|:---|:---|
> | `^HCSQ: "NR",…` | 5G RSRP | 5G SINR | 5G RSRQ | — |
> | `^HCSQ: "LTE",…` | LTE RSSI | LTE RSRP | LTE **SINR** | LTE RSRQ |
> | `^HCSQ: "WCDMA",…` | RSSI | RSCP | Ec/Io | — |
> | `^HCSQ: "GSM",…` | RSSI | — | — | — |
>
> 编码换算：RSRP `-140 + n` dBm、SINR `-20 + 0.2n` dB、RSRQ `-19.5 + 0.5n` dB、RSSI/RSCP `-121 + n` dBm；`255` 视为未知并显示「—」。驻留小区优先取 `AT^MONSC`，缺项由 `^HCSQ` 补齐；SSB 波束矩阵取自 `AT^NRSSBID?`，仅展示模组真实上报波束。

</details>

---

<a id="install"></a>

## 🚀 快速安装与上手

### 1. 确认系统架构与包管理器

```sh
# 查看固件版本与目标架构
. /etc/openwrt_release && echo "系统: $DISTRIB_ID $DISTRIB_RELEASE ($DISTRIB_ARCH)"

# 判断包管理器：有 /etc/apk/arch 用 apk，否则用 opkg
[ -f /etc/apk/arch ] && echo "包管理器: apk · 架构: $(head -n1 /etc/apk/arch)" || echo "包管理器: opkg · 架构: $(grep OPENWRT_ARCH /etc/openwrt_release)"
```

> [!WARNING]
> 判定 `apk` 架构请读 `/etc/apk/arch` 首行，**不要使用 `apk --print-arch`**（它返回 apk 工具自身编译预设值，可能与固件声明架构不一致）。

### 2. 下载并安装匹配的安装包（两个前端主包二选一）

| 主包名 | 前端界面 | LuCI 菜单入口 | 源码来源 |
|:---|:---|:---|:---|
| `luci-app-mt5700` | 标准原生界面（12 页） | 移动网络 → 5G 模组管理 | 本仓库 `htdocs/` |
| `luci-app-mt5700deck` | Deck 响应式界面 | MT5700 控制台 | [`LianXia233/luci-app-mt5700deck`](https://github.com/LianXia233/luci-app-mt5700deck) |

- 两个主包内嵌**完全相同的 Rust 后端与系统脚本**，同时安装会发生文件冲突。每个主包需搭配对应的简体中文语言包（`luci-i18n-mt5700-zh-cn` 或 `luci-i18n-mt5700deck-zh-cn`）。
- 每个 Release 提供 **3 档架构**（`x86_64`、`aarch64_cortex-a53`、`aarch64_generic`）× **2 种包格式**（`.apk` 来自 OpenWrt 25.12 构建、`.ipk` 来自 24.10 构建）× **2 种前端**共 12 个主包 + 12 个语言包，并附 `SHA256SUMS` 与 `ARCH-GUIDE.txt`。请从 [GitHub Releases](https://github.com/LianXia233/luci-app-mt5700/releases) 或 [CNB 镜像](https://cnb.cool/LianXia233/luci-app-mt5700/releases) 下载。

将主包、对应语言包和 `SHA256SUMS` 放到同一目录后执行：

```sh
# 1. 校验文件完整性（在存放安装包的目录执行）
grep -E 'luci-app-mt5700|luci-app-mt5700deck|luci-i18n' SHA256SUMS | sha256sum -c -

# 2A. OpenWrt 25.12 / SNAPSHOT / iStoreOS 25.x（apk）—— 标准前端
apk add --allow-untrusted \
  ./<ARCH>-luci-app-mt5700-*.apk \
  ./<ARCH>-luci-i18n-mt5700-zh-cn-*.apk

# 2B. OpenWrt 25.12 / SNAPSHOT（apk）—— Deck 前端
apk add --allow-untrusted \
  ./<ARCH>-luci-app-mt5700deck-*.apk \
  ./<ARCH>-luci-i18n-mt5700deck-zh-cn-*.apk

# 2C. OpenWrt 24.10 / ImmortalWrt 24.10（opkg）—— 标准前端
opkg install ./<ARCH>-luci-app-mt5700_*_<ARCH>.ipk ./<ARCH>-luci-i18n-mt5700-zh-cn_*.ipk

# 2D. OpenWrt 24.10 / ImmortalWrt 24.10（opkg）—— Deck 前端
opkg install ./<ARCH>-luci-app-mt5700deck_*_<ARCH>.ipk ./<ARCH>-luci-i18n-mt5700deck-zh-cn_*.ipk
```

> - `--allow-untrusted` 仅跳过官方密钥签名校验，不校验内容完整性，请务必核对 `SHA256SUMS`；可用 `apk add --simulate --allow-untrusted ...` 先做安装预演。
> - 切换标准 / Deck 前端：先卸载当前主包和对应语言包（`apk del ...` 或 `opkg remove ...`），再安装另一套。配置文件 `/etc/config/mt5700d` 会保留（升级前建议 `sysupgrade -b` 备份）。

### 3. 启动与验证

安装后默认配置已启用服务（`enabled=1`、`connection_type='SERIAL'`、`serial_port='auto'`）并自动拉起服务。如需手动确认：

```sh
uci commit mt5700d
service mt5700d restart
ubus list | grep mt5700                                  # 应看到 rpcd 的 mt5700 与后端的 mt5700d
ubus call mt5700d at '{"cmd":"ATI"}'                     # 直接验证后端 AT 通道
```

浏览器打开 LuCI：**移动网络 → 5G 模组管理**（标准前端）或 **MT5700 控制台**（Deck 前端）即可使用。

<details>
<summary><b>📦 架构选型、常见安装报错与串口 by-id 固化（点击展开）</b></summary>

| 固件声明架构（`/etc/apk/arch` 或 `OPENWRT_ARCH`） | 应下载的架构前缀 | 典型硬件 / 平台 |
|:---|:---|:---|
| `aarch64_cortex-a53` | `aarch64_cortex-a53` | MediaTek Filogic（MT7981 / MT7986 / MT7988，如 H5000M）、Qualcommax 等 |
| `aarch64_generic` | `aarch64_generic` | armsr / ARMv8 SystemReady、未定义 CPU_TYPE 的 iStoreOS 25.x 等 |
| `x86_64` | `x86_64` | PC 软路由、工控机、PVE / ESXi / Hyper-V 虚拟机 |

**常见包校验报错速查**

| 终端报错 | 根因 | 解决方案 |
|:---|:---|:---|
| `uninstallable arch: aarch64_cortex-a53` | 固件声明为 `aarch64_generic` | 改下 `aarch64_generic` 包；确属同一 CPU 时可向 `/etc/apk/arch` 追加对应架构行 |
| `uninstallable arch: aarch64_generic` | 固件声明为 `aarch64_cortex-a53` | 重新下载 `aarch64_cortex-a53` 安装包 |
| `uninstallable arch: all` | 个别旧版 apk 对 `all` 语言包架构限制 | apk-tools 3.0.5+ 已兼容；必要时向 `/etc/apk/arch` 追加 `all` |
| `no such package` / 依赖缺失提示 | 语言包依赖主包，分开安装或漏下语言包 | 主包与对应语言包放在**同一条** `apk add` / `opkg install` 命令中 |

**串口 `by-id` 固化建议**：`/dev/ttyUSB*` 编号随 USB 枚举顺序变化，若换 USB 口或重插模组导致串口漂移，推荐在「服务配置 → 调制解调器连接」改用稳定路径：

```sh
ls -l /dev/serial/by-id/
uci set mt5700d.config.serial_port='/dev/serial/by-id/usb-XXXX:XXXX-ifXX-设备序列'
uci commit mt5700d && service mt5700d restart
```

</details>

---

<a id="architecture"></a>

## 🏗️ 系统拓扑与数据链路

系统分为四层解耦：**Web 表现层 → OpenWrt rpcd / ucode 中介层 → Rust/Tokio 常驻核心 → MT5700M 模组与 Linux 网络数据面**。

```mermaid
flowchart TB
    subgraph L1["🌐 Web 表现层 · LuCI"]
        direction LR
        Views["<b>12 个标准视图 / Deck 界面</b><br/>状态 · 拨号 · 锁频 · 扫频<br/>短信 · 终端…"]
        RpcJS["<b>mt5700d/rpc.js</b><br/>L.rpc.declare<br/>events(since) 轮询 · 熔断重连"]
        Views <-->|"DOM / 状态"| RpcJS
    end

    subgraph L2["⚡ 中介代理层 · rpcd / ucode"]
        direction LR
        RPCD["<b>rpcd 会话鉴权</b><br/>ACL: luci-app-mt5700.json"]
        Ucode["<b>ubus 对象 mt5700</b><br/>mt5700.uc · 参数校验<br/>熔断保护 · 方法分发"]
        Sysfs["<b>sysfs 直读旁路</b><br/>netrate 速率 / USB 枚举<br/>零 AT 开销"]
        RPCD -->|"方法分发"| Ucode
        Ucode -.->|"直接读取"| Sysfs
    end

    subgraph L3["🦀 Rust 核心 · mt5700d"]
        direction LR
        UbusObj["<b>ubus 服务对象 mt5700d</b><br/>ubus_rpc.rs 专用线程<br/>并发上限 · 预算超时<br/><i>可选 WS RPC · 默认关闭</i>"]
        Engines["<b>业务引擎与状态机</b><br/>拨号对账 · 状态缓存<br/>短信归档 · 通知推送<br/>流量统计 · 定时锁频与扫频"]
        PriLock["<b>PriLock + AtClient</b><br/>Sms > High > Normal<br/>> Low > Background<br/>单串口互斥 · SmsMode"]
        UbusObj <-->|"分发 / 回传"| Engines
        Engines -->|"AT 事务请求"| PriLock
    end

    subgraph L4M["📡 4A 模组侧 · MT5700M 5G"]
        direction LR
        AT["<b>PCUI AT 串口</b><br/>ttyUSB1 优先 / by-id<br/>AT 控制面 · URC"]
        Baseband["<b>MT5700M 基带</b><br/>SA / NSA 驻网<br/>PDP · SMS"]
        NetDev["<b>USB 数传网口</b><br/>NDIS / NCM / RNDIS<br/>usb0 / eth2"]
        AT <-->|"AT / URC"| Baseband
        Baseband <-->|"IP 承载"| NetDev
    end

    subgraph L4H["🛡️ 4B 宿主 Linux 网络面"]
        direction LR
        Netifd["<b>netifd 承载接口</b><br/>MT5700M / MT5700Mv6<br/>DHCP + DNS<br/>可复用现有接口"]
        FW["<b>fw4 / nftables</b><br/>wan 区域<br/>NAT 伪装"]
        LAN["<b>LAN / Wi-Fi 终端</b><br/>访问互联网"]
        Netifd <-->|"路由 / DNS"| FW
        FW <-->|"lan ↔ wan"| LAN
    end

    %% ===== 跨层链路 =====
    L1 ==>|"① JSON-RPC（mt5700.*）"| L2
    L2 ==>|"② 进程内 ubus conn.call"| L3
    L3 ==>|"③ 独占 AT 事务 / URC 事件"| L4M
    L4M ==>|"④ USB 数传 DHCP"| L4H
    L3 ==>|"⑤ 拨号就绪 → 联网编排"| L4H

    classDef layer1 fill:#eff6ff,stroke:#93c5fd,stroke-width:1.5px,color:#1e3a8a;
    classDef layer2 fill:#faf5ff,stroke:#c4b5fd,stroke-width:1.5px,color:#5b21b6;
    classDef layer3 fill:#fff7ed,stroke:#fdba74,stroke-width:1.5px,color:#9a3412;
    classDef layer4 fill:#ecfdf5,stroke:#6ee7b7,stroke-width:1.5px,color:#065f46;
    classDef layer5 fill:#f8fafc,stroke:#94a3b8,stroke-width:1.5px,color:#334155;

    classDef uiNode fill:#dbeafe,stroke:#0284c7,stroke-width:1.5px,color:#0c4a6e;
    classDef proxyNode fill:#f3e8ff,stroke:#7e22ce,stroke-width:1.5px,color:#581c87;
    classDef coreNode fill:#ffedd5,stroke:#ea580c,stroke-width:1.5px,color:#7c2d12;
    classDef hwNode fill:#d1fae5,stroke:#059669,stroke-width:1.5px,color:#064e3b;
    classDef netNode fill:#ffffff,stroke:#059669,stroke-width:1px,color:#065f46;

    class L1 layer1;
    class L2 layer2;
    class L3 layer3;
    class L4M layer4;
    class L4H layer5;
    class Views,RpcJS uiNode;
    class RPCD,Ucode,Sysfs proxyNode;
    class UbusObj,Engines,PriLock coreNode;
    class AT,Baseband,NetDev hwNode;
    class Netifd,FW,LAN netNode;
```

<details>
<summary><b>🖼️ 查看高精度全景架构海报（点击展开 · 3200px 超清重绘版）</b></summary>

<div align="center">
  <img src="docs/topology.png" alt="系统拓扑与数据链路全景架构海报：LuCI 经 rpcd ucode 对象 mt5700 与进程内 ubus 对象 mt5700d 通信，Rust/Tokio 后端独占调度 AT，IP 数据面走 netifd/fw4" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 4px 12px rgba(0,0,0,0.1); margin-top: 10px;" />
</div>

</details>

### ⚡ 通信机制与优先级调度要点

1. **LuCI 内部 RPC**：前端 `rpc.js` 统一声明 ubus 对象 `mt5700` 的 JSON-RPC 方法 → 系统 `rpcd` 按会话与 ACL 校验 → 调用 `mt5700.uc`（ucode）→ 在 rpcd 进程内通过 `ubus` 模块 `conn.call('mt5700d', ...)` 直达 Rust 后端对象 `mt5700d`。后端 ubus 服务使用独立线程承接阻塞 IO 并投递 Tokio 任务，配有在途并发上限与单方法预算超时，防止长指令堆积拖垮系统。
2. **双对象职责区分**：`mt5700` 是注册在 rpcd 的 ucode 前端入口对象；`mt5700d` 是 Rust 后端直接注册的 ubus 对象（承载 `at` / `batch` / `events` / `sms` / `usage` 以及 `task_status` 等异步任务方法，ACL 对特定调用方精细放行）。两者最终由同一后端引擎执行。
3. **AT 优先级队列 `PriLock`**：单串口互斥持锁，按枚举优先级严格抢占（`Sms=4 > High=3 > Normal=2 > Low=1 > Background=0`）：
   - **短信模式保护（`SmsMode`）**：短信多步交互（`SmsTransaction`）在原子区间内不被其他指令穿插；短信模式下 `Low` / `Background` 零预算直接跳过，`High` / `Normal` 仅给 3s / 5s 预算窗口，交互命令可在命令边界插入后以 Sms 优先级抢回。
4. **外部 WebSocket RPC（默认关闭）**：仅支持明文 `ws://`，路径 `/ws`；支持 `?token=` 或 `Authorization: Bearer` 传递 `websocket_auth_key`（与内部 `ubus_auth_key` 相互独立）。`ws_rpc_scope=local` 仅绑 `127.0.0.1`；`lan` 绑 `0.0.0.0`（未配置令牌时仅记录告警，不会拒绝连接，强烈建议设置令牌）。Origin 校验放行同源及 uhttpd 配置的监听端口（含 LuCI 80/443 跨端口访问 6767）。

### 🔄 自动拨号与全链路协同机制

```mermaid
sequenceDiagram
    autonumber
    participant Rust as 🦀 后端 mt5700d
    participant Modem as 📡 MT5700M 模组
    participant Netifd as 🌐 netifd
    participant FW as 🛡️ fw4

    Note over Rust,Modem: 阶段 1 · 触发与 AT 通道就绪<br/>服务启动 / USB add（VID 3466）/ 网口 ifup
    Rust->>Rust: 探测并独占 PCUI 串口<br/>（by-id · ttyUSB1 优先）
    Rust->>Modem: 打开 AT 通道并完成握手

    Note over Rust,Modem: 阶段 2 · 自动拨号对齐（失败退避 0/5/15/30/60/120s）
    Rust->>Modem: AT^SETAUTODIAL?（查询开关与拨号方式）
    Modem-->>Rust: ^SETAUTODIAL: 开关,方式
    alt 开关或方式与期望不符
        Rust->>Modem: AT^SETAUTODIAL=1,mode<br/>（1=USB / 2=转网口）
        Modem-->>Rust: OK
        Rust->>Modem: AT^SETAUTODIAL?（二次回读复核）
        Modem-->>Rust: ^SETAUTODIAL: 1,mode
    else 已在期望状态
        Rust->>Rust: 跳过下发，不打断已有 PDP
    end

    rect rgba(59, 130, 246, 0.10)
    Note over Rust,Modem: 阶段 3 · 数据面双判决（NDIS + PDP，仅 mode=1）
    Rust->>Modem: AT^NDISSTATQRY?
    Modem-->>Rust: ^NDISSTATQRY: …（USB 网口状态）
    opt USB 网口未激活或无法判定
        Rust->>Modem: AT+CGACT?
        Modem-->>Rust: +CGACT: …（PDP 激活位）
    end
    Note over Rust,Modem: 任一指标就绪即通过；均无法判定则放过，避免反复重拨
    end

    rect rgba(34, 197, 94, 0.10)
    Note over Rust,FW: 阶段 4 · uplink 目录锁保护下的内联编排
    Rust->>Rust: 获取 /tmp/mt5700-uplink.lock<br/>（陈锁 120s 可抢占）
    Rust->>Modem: AT+CGPADDR / AT+CGDCONT?<br/>（探测 IPv6 能力）
    Modem-->>Rust: 承载地址与 PDP 类型
    Rust->>Rust: 写入 UCI network（复用或创建 MT5700M / v6）<br/>并下发默认 DNS（IPv4 直写；IPv6 按 @别名）
    Rust->>FW: 登记 wan 区域（有改动时 reload fw4）
    Rust->>Netifd: 仅对未取到地址的承载接口执行 ifup
    end

    rect rgba(168, 85, 247, 0.10)
    Note over Netifd,FW: 阶段 5 · 寻址连通（IP 数据面不经过 AT）
    Netifd->>Modem: 经 USB 数传网口发起 DHCPv4 / DHCPv6
    Modem-->>Netifd: 分配 IPv4 / IPv6 地址、网关、DNS 与路由
    Netifd-->>FW: 上游路由就绪，NAT 伪装生效
    Note over Netifd,FW: LAN / Wi-Fi 终端顺畅访问互联网
    end

    Note over Rust,Netifd: 阶段 6 · 周期巡检与热插拔自愈
    loop 每 5 分钟（自动拨号开启且 mode=1）
        Rust->>Modem: 数据面双判决复核；未就绪则重新对齐（带退避）
    end
    Note over Rust,Netifd: 兜底：启动 18×10s 等址 · USB 10s · 网口 15s 节流
```

<details>
<summary><b>🖼️ 查看高精度时序流程海报（点击展开 · 与源码同步重绘）</b></summary>

<div align="center">
  <img src="docs/auto-dial-sequence.png" alt="MT5700M 自动拨号与全链路协同时序海报：USB 枚举、SETAUTODIAL 回读对齐、双判决、uplink.rs 编排与 DHCP NAT" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 4px 12px rgba(0,0,0,0.1); margin-top: 10px;" />
</div>

</details>

| 协作环节 | 实现位置 | 运行机制与容灾保护 |
|:---|:---|:---|
| 拨号开关与方式对齐 | Rust `atclient.rs` | `AT^SETAUTODIAL?` 回读解析（兼容模组 `^SETAUTODAIL:` 拼写容错）→ 按需下发 → 回读复核；冷启动退避 `0/5/15/30/60/120s` |
| 可用性双判决 | Rust `atclient.rs` | 联合校验 `AT^NDISSTATQRY?` 与 `AT+CGACT?`，避免「模组在线有信号但不给 DHCP」的假通 |
| 承载接口编排 | Rust `uplink.rs` | 目录锁 `/tmp/mt5700-uplink.lock`（陈锁 120s 可抢占）防并发重入；正常路径为建接口 → 下发 DNS → 登记防火墙 → 仅对无地址接口 `ifup` |
| 手动 / 纯手动边界 | `manage_interface` | `1`（默认）自动建接口并绑定 `wan` 区域；`0` 不创建接口、不改网络与防火墙 UCI，只在就绪后补 `ifup` |
| 系统脚本角色 | `init.d` / `hotplug.d` | `init.d` 的 `ensure_interfaces` / `on_uplink` / `on_downlink` 均为后端 CLI 别名（实际逻辑在 Rust）；`hotplug.d` 负责 USB/接口事件触发联动 |
| 串口重连退避 | Rust `atclient.rs` | 连接失败 5s 起步，每次增加 5s，封顶 60s；成功后归位 |

---

<a id="features"></a>

## 📊 功能矩阵（12 个标准管理页面）

以下路由与页面板块均对照 `root/usr/share/luci/menu.d/luci-app-mt5700.json` 和 `htdocs/luci-static/resources/view/mt5700d/` 实际代码核对：

| 领域 | 页面 | 路由路径 | 核心功能（对应页面真实板块） |
|:---|:---|:---|:---|
| 📡 **射频与网络** | **网络状态** | `admin/modem/5g/status` | 信号强度与综合评分、SSB 波束电平、驻网与 CA 状态、流量统计（来源切换 / 持久化 / 清零）、网络·设备·SIM·APN 四页签、5 秒信号趋势；折叠面板含载波聚合、12 通道芯片温度矩阵、深度网络诊断、MCS 与 QAM 星座图。 |
| | **网络设置** | `admin/modem/5g/settings` | **LTE 锁频**、**NR 锁频**（后端原子事务执行并回读核验，失败回滚射频）、**邻区扫描**、**5G 选项**（`C5GOPTION` 等）、**网络拒绝**原因查询（`^REJINFO` 上报）。 |
| | **全网扫频** | `admin/modem/5g/scan` | 扫频条件（频段范围与超时 `cellscan_timeout`）、扫描结果列表与物理层小区参数查看，后台异步执行不阻塞常规查询。 |
| | **定时锁频** | `admin/modem/5g/schedule` | 按夜间 / 日间时段自动执行锁频策略：运行状态、检测间隔与无服务超时、解锁 LTE/NR 与飞行模式切换开关、4G/5G 锁 Band / 锁频点 / 锁小区编排。**总开关位于「服务配置 → 网络与界面」**，未开启时本页显示引导空态。 |
| 🌐 **数据与拨号** | **拨号设置** | `admin/modem/5g/dial` | **自动拨号与 APN 配置**（APN、鉴权与自动拨号参数）、**数据端口与接口模式**、**路由与 DMZ 高级转发**、**PDP 上下文管理**。 |
| | **模组设置** | `admin/modem/5g/modem-settings` | 硬件规格与链路信息、设备标识（IMEI 等只读展示）、SIM / USIM 卡管理与卡槽控制、射频控制与 5G 增强、硬件控制与能耗管理、网络系统配置（`SYSCFGEX`）、温度监控保护（`THERM`）与硬件重置维护。 |
| | **模组升级** | `admin/modem/5g/upgrade` | 当前模组固件版本查询、固件升级包安全校验与本地刷写流程。 |
| 💬 **消息与运维** | **短信中心** | `admin/modem/5g/sms` | PDU / Text 收发与长短信合并，IM 聊天式会话时间轴；模组存储与本地 ChaCha20 加密已发归档合并展示（2 MiB 配额）、批量删除与重发交互。 |
| | **短信设置** | `admin/modem/5g/sms-settings` | 短信服务参数、短信中心号码（SMSC）设置与回读、存储位置（`ME` 模组 / `SM` SIM）切换、本地缓存管理与 USSD 查询。 |
| | **AT 调试终端** | `admin/modem/5g/terminal` | Web 交互式 AT 终端（`High` 优先级）、常用命令与更多命令快捷指令库、历史记录与输出复制。 |
| | **运行日志** | `admin/modem/5g/logs` | 后端内存环形缓冲 + 插件日志文件（`/tmp/mt5700d/plugin.log`）+ 系统 syslog 汇聚；后端按 **21 个业务域**定类（AT / URC / 拨号 / 网络 / 信号 / SIM / 短信 / 来电 / 通知 / 扫频 / 锁频 / 固件 / 流量 / 时间 + 7 个运行系统类），支持关键词过滤与错误/警告筛选、推送通知留痕追踪。 |
| | **服务配置** | `admin/modem/5g/config` | 服务状态（PID / 启停 / 重载 / 重启）与 4 个独立保存抽屉：**调制解调器连接**（串口/网络、by-id、外部 WebSocket 参数）、**网络与界面**（默认 DNS、定时锁频总开关、全局壁纸）、**通知与推送**（通道、时段与四类频率控制）、**推送文案**（自定义模板）。 |

> 📖 短信相关细节另见：[短信功能使用手册](docs/sms-usage.md) · [短信链路协议与 AT 参考](docs/sms-at-protocol.md)。

---

<a id="metrics"></a>

## 🎯 数据可信度与取数规范

> [!IMPORTANT]
> **四大取数铁律**
> 1. **取不到如实说**：未上报或不可测显示「—」，绝不伪造随机数或用其他指标拼凑；
> 2. **缺口不连线**：趋势采集失败记录 `null`，SVG 折线按缺口断开；
> 3. **速率按增量差分**：相邻两次真实字节计数差除以真实时间间隔，不用累计值均摊；
> 4. **链路可复现**：指标均可追溯到具体 AT 命令或 sysfs 节点，终端即可复核。

| 监控项 | 来源命令 / 节点 | 说明 |
|:---|:---|:---|
| RSRP / RSRQ / SINR | `AT^HCSQ` + `AT^MONSC` 优先 | 按制式字段表解析，`255` 编码视为不可测 |
| 频段 / ARFCN / PCI | `AT^HFREQINFO?` · `AT^MONSC` | 真实驻留参数，缺失时不编造默认值 |
| SSB 波束电平 | `AT^NRSSBID?` | 8 路波束实测 RSRP 与五档分级，仅按上报展示 |
| 芯片温度 | `AT^CHIPTEMP?` | 12 路测温点，以最高通道温度评定散热状态 |
| 实时上下行速率 | `sysfs` `rx/tx_bytes` 差分（默认）或 `AT^DSFLOWQRY` | 由 `usage_source` 决定；默认零 AT 负担 |
| 签约速率 (AMBR) | `AT^DSAMBR=<cid>`（`AT+C5GQOSRDP` 兜底） | 4G/5G 均支持，取不到如实显示 |
| QoS 等级 (5QI / QCI) | `AT+C5GQOSRDP=<数据 cid>` | 校验应答 CID；`0`（网络自选）显示未上报 |
| SIM / 标识 | `AT+CPIN?` / `AT+CIMI` / `AT^ICCID?` | 分层核对，防止误报 SIM 就绪 |

### 流量统计口径与持久化

- **只统计 WAN 侧模组网口**：自动识别防火墙 `wan` 区域与 USB 模组物理网卡的交集（排除 `br-lan`、VLAN 子接口、`lo` 和 LAN 侧网卡）；识别不到时停止统计并保留历史累计，**绝不回退去算 LAN 口**。
- **来源切换（`usage_source`）**：

| 取值 | 数据源 | 粒度与代价 |
|:---|:---|:---|
| `netdev`（默认） | WAN 区域模组物理网口的 `/sys/class/net/<dev>/statistics/{rx,tx}_bytes` | 1s 差分，零 AT 负担；`netrate` 与后端 `UsageTracker` 同源 |
| `modem` | 模组 `AT^DSFLOWQRY` DS 累计字节（16 进制解析） | 2s 粒度（复用状态缓存），实时速率与累计用量同口径 |

- 「清零」只重置插件侧基线与累计值，不下发 `AT^DSFLOWCLR` 清模组全局计数；`usage_reset_day`（1–31）控制每月自动清零日（小月自动顺延到月末最后一天）。
- **持久化**：默认计数状态写入 tmpfs `/tmp/mt5700-usage.json`（重启后重新累计）；在页面开启「持久化」后额外写入 overlay `/etc/mt5700d-usage.json`（最多每 10 分钟落盘一次，保护闪存），重启后恢复。
- **DNS 下发**：按模组 USB 物理网口 + `wan` 区域反查承载接口，不写死网卡名；IPv6 DNS 只下发给经 `@别名` 引用这些接口的 IPv6 承载接口，且仅在 PDP 确实取得 IPv6 地址时写入（未取到自动清掉旧 v6 DNS）。

---

<a id="notify"></a>

## 🔔 事件通知与远程告警

支持**企业微信机器人 Webhook** 与 **QQ 官方机器人 API v2** 双通道独立开关推送；凭据支持环境变量注入（`QQ_BOT_APP_ID` / `QQ_BOT_APP_SECRET`），避免 AppSecret 明文落盘 UCI。

| 事件类型 | 触发源 | 投递策略 |
|:---|:---|:---|
| 新短信到达 | URC `+CMTI:`（长短信合并完成后） | 实时优先直发，不受信号类防刷屏间隔限制 |
| 电话呼入 | URC `RING` | 实时优先直发，包含主叫号码与时间 |
| 短信存储满 | URC `^SMMEMFULL` | 即时告警，提醒清理避免漏收 |
| 信号变化 / 网络切换 | 信号巡检（`notify_poll_*`） | 在设定时段（默认全天，间隔默认 300s，变化阈值默认 3 dB）内比对变化推送 |
| 定时状态简报 | 固定周期定时器 | 按 `notify_timer_interval`（分钟，默认 10）固定周期发送快照，不受信号变化节流影响 |

**防刷屏与时段治理（三层独立机制）**
1. **通道配额节流（`qq_max_per_minute`，默认 10 条/分钟，同时约束企微与 QQ）**：按间隔排队发送不丢弃（短信与来电等实时事件豁免立即直发），避免触发 QQ 平台频控；设 `0` 不限制。
2. **信号变化最小间隔（`notify_signal_min_interval`，默认 60 分钟）**：生产者侧闸门，抑制 4G/5G 边缘反复跳水刷屏；被压住的累计变化到点后补推（保留基线不丢失）。
3. **四类事件独立限频与时段窗（`notify_limit_sms` / `notify_limit_call` / `notify_limit_memory` / `notify_limit_signal`）**：可分别为短信、来电、存储满、信号设置最小间隔与允许推送时段；窗外策略支持 `defer`（延迟到窗口开启补发，仅留最新一条）或 `drop`（丢弃不补陈旧消息）。

QQ 富文本支持 Markdown 卡片（`qq_msg_format=auto` 优先富文本失败回落纯文本）、「打开管理页」内嵌按钮（`qq_keyboard_enabled`，默认关）、自定义菜单（`qq_menu_enabled`）以及 `bind` 自动绑定模式；推送文案可在「服务配置 → 推送文案」自定义（支持 `{sender}` / `{content}` / `{time}` / `{kind}` / `{count}` 占位符与全局前缀 `notify_tpl_prefix`）。

---

<a id="uci"></a>

## 🛠️ UCI 配置参考（`/etc/config/mt5700d`）

以下列出常用核心配置项及**默认值**（与 `root/etc/config/mt5700d` 一致；完整可选项与注释以安装后的 `/etc/config/mt5700d` 和 LuCI「服务配置」页为准）：

```ini
config mt5700d 'config'
    option enabled '1'                        # 后端服务总开关
    option ui_mode 'normal'                   # 界面模式：normal 普通 / minimal 极简（Material Design 3）
    option wallpaper_enabled '1'              # 背景壁纸开关（仅视觉层）

    # --- AT 连接通道 ---
    option connection_type 'SERIAL'           # SERIAL（串口 PCUI，默认）/ NETWORK（网络 TCP 备用）
    option serial_port 'auto'                 # auto 自动探测（优先 PCUI）/ by-id 路径 / ttyUSB* / custom
    option serial_port_custom '/dev/ttyUSB1'  # serial_port='custom' 时使用的自定义路径
    option network_host '192.168.8.1'         # NETWORK 模式的模组地址
    option network_port '20249'               # NETWORK 模式的模组 AT 端口
    option network_allow_wan '0'              # 是否允许模组网络接口被外网侧访问（安全开关）

    # --- 自动拨号与接口纳管 ---
    option autodial_enable '1'                # 自动拨号对齐总控
    option autodial_mode '1'                  # 1=USB 网卡模式 / 2=转网口模式
    option iface_v4 'auto'                    # IPv4 承载接口：auto 复用或创建 / 手动指定
    option iface_v6 'auto'                    # IPv6 承载接口：auto 跟随 IPv4 / none / 手动指定
    option manage_interface '1'               # 1=自动建接口、下发 DNS、绑定 wan 防火墙；0=纯手动
    option cellscan_timeout '180'             # 全网扫频超时秒数（下限 10）
    option dns_enable '1'                     # 拨号成功后下发默认 DNS
    option dns_exclusive '1'                  # 1=peerdns=0 忽略运营商 DNS；0=运营商 DNS 排在自己后面兜底

    # --- RPC 认证与外部 WebSocket（相互独立）---
    option ubus_auth_key ''                   # 后端 ubus 对象 mt5700d 额外认证密钥（ucode 自动注入）
    option ws_rpc_enabled '0'                 # 外部 WebSocket RPC 总开关（默认关闭）
    option ws_rpc_port '6767'                 # WS 监听端口
    option ws_rpc_scope 'local'               # local=127.0.0.1 / lan=0.0.0.0
    option websocket_auth_key ''              # 外部 WS 握手令牌（ws:// 使用；留空不校验）

    # --- 通知推送与频率控制 ---
    option notify_enabled '1'                 # 通知总开关（关闭后仅写本地通知日志）
    option notify_sms '1'                     # 新短信推送开关
    option notify_call '1'                    # 来电推送开关
    option notify_memory_full '1'             # 存储满推送开关
    option notify_signal '1'                  # 信号类推送开关
    option notify_timer_interval '10'         # 定时简报周期（分钟，1-1440）
    option notify_signal_min_interval '60'    # 信号变化通知最小间隔（分钟）
    option qq_max_per_minute '10'             # 平台主动消息节流条数/分钟（同时作用于企微与 QQ）

    option wechat_enabled '0'                 # 企业微信通道开关
    option wechat_webhook ''                  # 企业微信群机器人 Webhook
    option wechat_msg_format 'text'           # text / markdown / markdown_v2

    option qq_enabled '0'                     # QQ 机器人通道开关
    option qq_app_id ''                       # 可用环境变量 QQ_BOT_APP_ID 注入
    option qq_app_secret ''                   # 建议留空用环境变量 QQ_BOT_APP_SECRET 注入
    option qq_target_type 'group'             # group / c2c / channel / bind（自动绑定）
    option qq_target_id ''                    # 对应类型的 OpenID / 群 OpenID（bind 模式自动写回）
    option qq_msg_format 'auto'               # auto（Markdown 优先失败回落）/ markdown / text
    option qq_keyboard_enabled '0'            # 富文本附带「打开管理页」按钮

    # --- 流量、短信与定时锁频 ---
    option usage_source 'netdev'              # 流量来源：netdev（sysfs 零 AT）/ modem（AT^DSFLOWQRY）
    option usage_reset_day '1'                # 每月自动清零日（1~31，小月取月末）
    option sms_storage 'ME'                   # 默认短信存储区：ME 模组 FLASH / SM SIM 卡
    option schedule_enabled '0'               # 定时锁频总开关（默认关闭，在「服务配置 → 网络与界面」开启）

    # --- 日志文件（tmpfs 有界裁剪）---
    option log_plugin_file_enabled '1'         # 业务日志写入插件文件
    option log_plugin_file '/tmp/mt5700d/plugin.log'
    option log_plugin_max_bytes '524288'       # 插件日志上限（默认 512 KiB）
    option log_file '/tmp/mt5700d-notifications.log'  # 通知日志路径（上限默认 256 KiB）
```

---

<a id="compat"></a>

## 📋 OpenWrt 兼容性与硬件架构

CI（`build-openwrt.yml`）使用 6 个官方构建矩阵：3 档硬件架构 × 2 个 OpenWrt 版本（`25.12.x` 产 `.apk`、`24.10.x` 产 `.ipk`），每个矩阵同时产出标准与 Deck 两套单包。

| OpenWrt 版本 | 构建来源 / 分支 | 包管理器 | 产物格式 | 支持状态 | 说明 |
|:---|:---|:---:|:---:|:---:|:---|
| **25.12.x** | CI 25.12 构建环境 | `apk` | `.apk` | ✅ **CI 直接构建发布** | 3 档架构齐全；iStoreOS 25.x 请按 `/etc/apk/arch` 选 `aarch64_generic` 或对应架构 |
| **24.10.x** | CI `24.10` 构建环境 | `opkg` | `.ipk` | ✅ **CI 直接构建发布** | 3 档架构齐全，生产主力版本 |
| **23.05.x** | 社区依赖推导 | `opkg` | `.ipk`（自行适配） | ⚠️ 未纳入 CI 构建 | 需宿主具备 `rpcd-mod-ucode` 与 ucode 运行时，建议先验证 |
| ≤ 22.03 | — | `opkg` | — | ❌ **不可用** | 默认缺少 ucode / `rpcd-mod-ucode` 环境；仅支持 ucode 版 LuCI 渲染链，不支持纯 Lua LuCI |

**CI 预编译架构**：`x86_64`（软路由/虚拟机）、`aarch64_cortex-a53`（MT798x Filogic 等 Cortex-A53 平台）、`aarch64_generic`（armsr / 通用 ARMv8 固件）。安装前请以目标设备的 `/etc/apk/arch` 或 `OPENWRT_ARCH` 为准。

---

<a id="tests"></a>

## 🧪 本地测试与质量门禁

提交代码前建议执行与 CI 一致的门禁检查：

```sh
# 1. 零依赖静态检查（JS 语法 / JSON 合法性 / LF 与 BOM / 路由完整性）与全部 Node 单元测试
node tests/static-check.js
for f in tests/*-test.js; do node "$f" || exit 1; done

# 2. Rust 后端编译测试与 Clippy 零告警（生产与测试段均检查）
(cd src/rust && cargo test --locked && cargo clippy --all-targets -- -D warnings)

# 3. 全链路模拟端到端测试（mock-modem + 真实 Rust 后端 + 测试 RPC 回环）
sh tests/mock-modem/run-e2e.sh
```

CI 门禁链：`static-check` → Node 单测 → Shell 语法 / shellcheck（error 级）→ `cargo test` → `cargo clippy -D warnings` → mock 模组端到端测试。外部 WebSocket 协议与配置契约由 `tests/ws-rpc-config-test.js` 及 `ws_rpc.rs` 单元 / 集成测试共同覆盖。

---

<a id="faq"></a>

## ❓ 常见问题排错 (FAQ)

<details>
<summary><b>1. 打开页面提示「后端未就绪 / 连接失败」？</b></summary>

1. 检查服务与进程：`service mt5700d status`；查看 ubus 对象是否注册：`ubus list | grep mt5700`（应看到后端 `mt5700d`）。
2. 直调后端测试 AT 通道：`ubus call mt5700d at '{"cmd":"ATI"}'`。若失败，检查模组是否插好、`serial_port` 探测是否找到 PCUI 口、串口是否被 QModem / minicom / chat 等进程抢占。
3. 确认 `rpcd` 已加载 ucode 插件并重启生效：`/etc/init.d/rpcd restart`，再清 LuCI 缓存 `rm -f /tmp/luci-indexcache.* /tmp/luci-modulecache/*`。
</details>

<details>
<summary><b>2. 模组显示有 IP 地址，但局域网终端无法上网？</b></summary>

1. 确认承载接口登记到了 `wan` 防火墙区域：`uci show firewall | grep 'network=.*MT5700M'`。
2. 手动触发一次接口与防火墙编排（后端 CLI 别名）：`/etc/init.d/mt5700d ensure_interfaces`，再执行 `service mt5700d restart` 或重插模组触发重拨。
3. 检查 NAT 规则是否生效：`nft list chain inet fw4 srcnat`。若你显式设置了 `manage_interface='0'`，防火墙和接口需自行维护。
</details>

<details>
<summary><b>3. 外部 WebSocket RPC 连不上或鉴权失败？</b></summary>

1. 确认已启用并生效：`uci show mt5700d | grep ws_rpc`，修改后重启服务 `service mt5700d restart`。
2. 检查端口监听：默认仅 `local` 绑 `127.0.0.1:6767`（跨设备访问需在「调制解调器连接」或 UCI 设 `ws_rpc_scope='lan'`，并放行路由器防火墙对应 TCP 端口）。
3. 若返回 401：检查是否配置了 `websocket_auth_key`，握手需带 `?token=<密钥>` 或请求头 `Authorization: Bearer <密钥>`。注意它与 `ubus_auth_key` 是两套独立密钥。`lan` 模式下留空令牌不会拒绝连接（仅记日志告警），请主动设置。
4. 浏览器跨端口连接受 Origin 白名单约束：默认同源及 LuCI `uhttpd` 的 `listen_http` / `listen_https` 端口（如 80/443）访问 `6767` 会被放行，其他来源站点页面会被拦截。完整帧格式见 [`docs/ws-rpc-api.md`](docs/ws-rpc-api.md)。
</details>

<details>
<summary><b>4. 「定时锁频」页面提示「功能未启用」？</b></summary>

定时锁频总开关默认是关闭的（`schedule_enabled='0'`），为避免用户配好规则后意外锁频。请到 **「服务配置 → 网络与界面」**（或 UCI 执行 `uci set mt5700d.config.schedule_enabled='1' && uci commit mt5700d`）开启总开关并保存，再返回「定时锁频」页即可显示完整时段编排表单。
</details>

<details>
<summary><b>5. 安装后 LuCI 看不到菜单或手动输地址报错？</b></summary>

本插件 LuCI 菜单基于 `menu.d/*.json` + `dispatcher.uc`，RPC 基于 `rpcd/ucode/mt5700.uc`，**仅兼容带 ucode 运行时的 LuCI（OpenWrt 23.05+），不兼容纯 Lua 版 LuCI**。

1. 检查依赖：OpenWrt 23.05 需安装 `rpcd-mod-ucode`（`opkg install rpcd-mod-ucode`；`apk` 用 `apk add rpcd-mod-ucode`）。
2. 重启 `rpcd` 并清缓存：`/etc/init.d/rpcd restart && rm -f /tmp/luci-indexcache.* /tmp/luci-modulecache/*`，然后退出 LuCI 重新登录。
</details>

---

<a id="license-section"></a>

## 📄 许可证与开源声明

本项目代码遵循 **GNU General Public License v3.0 only (GPL-3.0-only)** 发布，完整条款见根目录 [`LICENSE`](LICENSE)。

<details>
<summary><b>角色素材与知识产权声明</b></summary>

界面装饰使用了**两部不同作品**的角色形象，**不包含在 GPL-3.0-only 授权范围内**：

- **英雄区头像**（`mascot.png`）：《异环》（NTE / Neverness to Everness）的「薄荷」（Mint），著作权归苏州幻塔网络科技有限公司（Hotta Studio）/ 完美世界游戏。
- **PC / 移动端背景**（`bg/character-{pc,mobile}-{dark,light}.webp`）：《蔚蓝档案》（Blue Archive）的「阿罗娜 / 彩奈」（Arona，浅色）与「普拉娜」（Plana，深色），权利标注 `© NEXON Games Co., Ltd. & Yostar, Inc.`（国服含上海悠星网络科技有限公司）。

- **授权状态**：本仓库**尚未取得权利人的书面许可**，也未留存可核验的官方开放许可；项目的开源或非商业使用描述均不构成权利人的授权。
- **保留决定与分发风险**：按维护者决定，上述素材继续保留在界面与安装包内作装饰用途。这并非权利人授权，也不能仅凭素材与 GPL 代码同包分发就断言其属于 GPLv3 所称的独立聚合。安装包附带 `ARTWORK-NOTICE.txt` 说明权利归属；若权利人提出异议，将移除或替换。
- **完整清单**：逐文件尺寸、SHA-256 指纹、角色识别依据与处置要求见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) 第 2 节。背景图为二次创作插画，绘师与原始出处未在仓库留存，角色身份识别未经权利人确认。

</details>

<details>
<summary><b>第三方软件依赖与许可证</b></summary>

Rust 后端依赖各自保留上游许可证。正式安装包附带逐项依赖清单及许可证全文，安装后位于 `/usr/share/licenses/luci-app-mt5700/RUST-DEPENDENCIES.md`；同一目录还包含 GPL-3.0 全文、角色素材声明 `ARTWORK-NOTICE.txt` 以及 `webpki-roots` 根证书数据所用的 `CDLA-Permissive-2.0` 协议全文。项目代码的 GPL-3.0-only 不覆盖第三方依赖或角色素材。更多细节见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)。

</details>

<details>
<summary><b>商标与指称使用</b></summary>

`OpenWrt`、`ImmortalWrt`、`LuCI`、`MT5700M` 等商标与标识归各自权利人所有。仓库中对这些名称的引用仅用于客观指示运行平台、系统组件与硬件型号，不代表官方背书或授权合作。

</details>

### 项目版权与维护

项目代码版权归 **LianXia233** 所有。

```text
Copyright (C) 2026 LianXia233
SPDX-License-Identifier: GPL-3.0-only
```

你可以根据 **GPL-3.0-only** 许可条款使用、研究、修改和再分发本项目代码；具体权利义务以根目录 [`LICENSE`](LICENSE) 为准。请勿将代码的 GPL 授权误解为对第三方角色素材、商标或其他独立资产的授权。

<div align="center">

**LianXia233 · 开发与维护**

[GitHub](https://github.com/LianXia233) · [项目仓库](https://github.com/LianXia233/luci-app-mt5700) · [提交 Issue](https://github.com/LianXia233/luci-app-mt5700/issues) · [返回顶部](#top)

</div>
