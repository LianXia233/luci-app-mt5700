<a id="top"></a>

<div align="center">

<img src="docs/images/readme-banner.svg" alt="mt5700d · MT5700M 5G 模组管理" width="100%" />

# mt5700d · MT5700M 5G 模组管理

**<img src="docs/images/mascot.png" alt="" width="30" height="30" align="absmiddle" style="border-radius:50%;margin-right:6px;" /> 适用于 OpenWrt / ImmortalWrt 的 MT5700M 5G 模组控制中心与 Rust/Tokio 常驻守护**

[![Version](https://img.shields.io/badge/Version-v2.4.9-3b82f6?style=flat-square&logo=git&logoColor=white)](CHANGELOG.md) [![OpenWrt CI](https://img.shields.io/github/actions/workflow/status/LianXia233/luci-app-mt5700/build-openwrt.yml?event=push&label=Build%20OpenWrt&style=flat-square&logo=githubactions&logoColor=white)](https://github.com/LianXia233/luci-app-mt5700/actions/workflows/build-openwrt.yml) [![Static Checks](https://img.shields.io/github/actions/workflow/status/LianXia233/luci-app-mt5700/checks.yml?branch=main&label=Checks&style=flat-square&logo=githubactions&logoColor=white)](https://github.com/LianXia233/luci-app-mt5700/actions/workflows/checks.yml) [![License](https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square&logo=gnu&logoColor=white)](LICENSE)
[![OpenWrt](https://img.shields.io/badge/OpenWrt-24.10%20%7C%2025.12-00C49F?style=flat-square&logo=openwrt&logoColor=white)](https://openwrt.org/) [![ImmortalWrt](https://img.shields.io/badge/ImmortalWrt-Compatible-f97316?style=flat-square)](https://immortalwrt.org/) [![Backend](https://img.shields.io/badge/Backend-Rust%20%7C%20Tokio-DEA584?style=flat-square&logo=rust&logoColor=white)](src/rust/) [![Architecture](https://img.shields.io/badge/Arch-x86__64%20%7C%20aarch64-8b5cf6?style=flat-square)](https://github.com/LianXia233/luci-app-mt5700/releases) [![Live Demo](https://img.shields.io/badge/Live%20Demo-GitHub%20Pages-0ea5e9?style=flat-square&logo=googlechrome&logoColor=white)](https://lianxia233.github.io/luci-app-mt5700/) [![镜像仓库](https://img.shields.io/badge/镜像仓库-CNB-2F54EB?style=flat-square)](https://cnb.cool/LianXia233/luci-app-mt5700)

<p align="center">
  <b>📦 单包融合交付</b>：12 个 LuCI 管理页面 + 常驻后端 <code>/usr/bin/mt5700d</code>；同一 Release 提供<b>标准前端</b>与 <b>Deck 前端</b>（二选一），均发布 <code>.apk</code>（25.12）与 <code>.ipk</code>（24.10）<br>
  自动拨号双判决对账 · 射频信号与 SSB 波束看板 · 全网扫频 · 锁频编排 · 聊天式短信 · AT 终端
</p>

[核心特性](#overview) · [界面预览](#screenshots) · [快速安装](#install) · [系统架构](#architecture) · [功能矩阵](#features) · [数据口径](#metrics) · [消息推送](#notify) · [UCI 配置](#uci) · [兼容性](#compat) · [测试门禁](#tests) · [FAQ](#faq) · [开源许可](#license-section)

</div>

> [!NOTE]
> **仓库与镜像**：主仓库 [GitHub](https://github.com/LianXia233/luci-app-mt5700)（源码、Issue 与 Release 以此为准）· 镜像 [CNB](https://cnb.cool/LianXia233/luci-app-mt5700)（国内访问与下载）· [在线交互预览站](https://lianxia233.github.io/luci-app-mt5700/)（免安装体验）。

> [!WARNING]
> **⚠️ 独占串口：严禁与 QModem 等插件同时运行**
> 后端独占模组 AT 串口并调度全部 AT 事务，可独立完成接口创建、自动拨号、防火墙登记与掉线自愈，**无需 QModem**。与其他串口管理插件并行会争抢串口，导致指令乱序、应答错配与拨号卡死。

---

<a id="overview"></a>

## 🌟 核心特性

| 特性 | 说明 |
|:---|:---|
| 🦀 **Rust / Tokio 常驻守护** | 单实例运行，常规负载 VmRSS 数 MB；注册 ubus 对象 `mt5700d`，LuCI 经 rpcd ucode 进程内直调（不 fork、不写临时文件）。 |
| 🎯 **真实数据，拒绝注水** | 取不到显示「—」、趋势缺口不连假点、速率按计数器增量差分、每项指标可追溯到 AT 命令或 sysfs 节点。 |
| 🎛️ **12 个原生管理页面** | 挂载 LuCI 菜单（标准前端 `移动网络 → 5G 模组管理`，Deck 前端为独立 `MT5700 控制台`），覆盖射频、链路、锁频、短信与运维。 |
| 📱 **PC 与移动端双端体验** | 纯 CSS 响应式 + 原生深色自适应；窄屏 12 页签折叠为药丸菜单；Toast 与提示条为毛玻璃卡片堆栈。 |
| 🛫 **飞行模式与无模组识别** | 查询射频前先以 5s 预算预探 `AT+CFUN?`，飞行模式跳过批量射频查询并秒出占位；无模组时后端快速返回离线，不拖死 LuCI。 |
| 🌐 **自动拨号与接口自愈** | 回读 `AT^SETAUTODIAL?` 后按需下发并复核，`^NDISSTATQRY?` + `+CGACT?` 双判决；缺失接口与防火墙区域自动补齐。 |
| 💬 **聊天式短信与加密归档** | PDU / Text 收发与长短信合并分片；已发记录本地 ChaCha20 加密归档（2 MiB 环形配额）。 |
| 🔔 **双通道告警与频率治理** | 企微 Webhook 与 QQ 机器人 API v2；四类事件支持独立限频与推送时段窗口。 |
| 🔌 **可选外部 WebSocket RPC** | 默认关闭，独立 `axum` 服务（`ws://127.0.0.1:6767/ws`），详见 [`docs/ws-rpc-api.md`](docs/ws-rpc-api.md)。 |

<details>
<summary><b>📚 进阶文档导航</b></summary>

| 文档 | 内容 |
|:---|:---|
| [短信功能使用手册](docs/sms-usage.md) | 界面操作、副作用设置与实机验收清单 |
| [短信链路与 AT 协议参考](docs/sms-at-protocol.md) | PDU 编解码、短信 AT 序列与超时预算 |
| [外部 WebSocket RPC API](docs/ws-rpc-api.md) | 配置、`/healthz` 摘要、二进制同步帧与接入示例 |
| [芯片温度环形缓存接口](docs/temp-ring-cache.md) | `/var/run/mt5700d/chiptemp-ring` 只读共享协议（供风扇等外部插件联动） |
| [v2.4.9 发布说明](docs/release-notes/v2.4.9.md) | 飞行模式与通知双端体验优化明细（历史版本见 `docs/release-notes/`） |
| [维护规范 `AGENTS.md`](AGENTS.md) | 版本联动、双端兼容规范、缓存版本戳、署名与脱敏规则 |
| [第三方声明 `THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) | 角色素材权利归属与依赖许可证审计清单 |

</details>

---

<a id="screenshots"></a>

## 📸 界面预览

以下截图取自 **v2.4.9 正式 CI 包实机效果**，已对 IPv4 / IPv6、PCI 等敏感信息脱敏。

<div align="center">
  <img src="docs/images/network-status.png" alt="网络状态页面（v2.4.9 实机脱敏截图）" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 6px 20px rgba(0,0,0,0.15);" />
  <p><sub>图 1：网络状态控制台（信号评分、SSB 波束矩阵、驻网链路、流量与趋势）</sub></p>
</div>

控制台 5 秒刷新遥测与信号趋势：首屏含信号强度与综合评分（RSRP / RSRQ / SINR）、8 路 SSB 波束电平、驻网与数据链路、实时流量与本次用量；下方为网络 / 设备 / SIM / APN 页签与趋势图，「高级遥测与硬件诊断」折叠面板含载波聚合、12 通道芯片结温、深度网络诊断与 MCS / QAM 星座图。

| 🖥️ 桌面端宽屏 | 🌙 原生深色模式 | 📱 移动端自适应 |
|:---:|:---:|:---:|
| <img src="docs/images/status-layout-desktop.png" alt="网络状态页桌面端宽屏布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> | <img src="docs/images/status-layout-dark.png" alt="网络状态页深色模式布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> | <img src="docs/images/status-layout-mobile.png" alt="网络状态页移动端自适应布局（实机脱敏）" width="280" style="border-radius: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.1);" /> |

<details>
<summary><b>🔍 Tab 菜单增强与信号取数口径</b></summary>

- **Tab 菜单增强**（`mt5700d/tabmenu.js`，纯 DOM 增强）：横向滚动记忆（按路径存 `sessionStorage`）、12 个页签统一 24×24 线性 SVG 图标、≤768px 收进 38px 药丸触发器并弹出气泡浮层（点击外部 / `Esc` 收起，支持键盘导航）。
- **信号取数**（`AT^HCSQ` 手册 13.5）：`"NR"` → value1=RSRP、value2=SINR、value3=RSRQ；`"LTE"` → value1=RSSI、value2=RSRP、value3=**SINR**、value4=RSRQ；`"WCDMA"` → RSSI / RSCP / Ec/Io。编码换算：RSRP `-140+n` dBm、SINR `-20+0.2n` dB、RSRQ `-19.5+0.5n` dB、RSSI/RSCP `-121+n` dBm，`255` 视为未知显示「—」。驻留小区优先取 `AT^MONSC`，缺项由 `^HCSQ` 补齐；SSB 矩阵取自 `AT^NRSSBID?`。

</details>

---

<a id="install"></a>

## 🚀 快速安装与上手

```sh
# 1. 查看固件版本、架构与包管理器（有 /etc/apk/arch 用 apk，否则 opkg）
. /etc/openwrt_release && echo "系统: $DISTRIB_ID $DISTRIB_RELEASE ($DISTRIB_ARCH)"
[ -f /etc/apk/arch ] && echo "包管理器: apk · 架构: $(head -n1 /etc/apk/arch)" || echo "包管理器: opkg"

# 2. 校验安装包完整性（主包 + 语言包 + SHA256SUMS 放同一目录）
grep -E 'luci-app-mt5700|luci-app-mt5700deck|luci-i18n' SHA256SUMS | sha256sum -c -

# 3. 安装（标准前端 luci-app-mt5700 / Deck 前端 luci-app-mt5700deck 二选一）
apk add --allow-untrusted ./<ARCH>-luci-app-mt5700-*.apk ./<ARCH>-luci-i18n-mt5700-zh-cn-*.apk   # OpenWrt 25.12 / SNAPSHOT / iStoreOS 25.x
opkg install ./<ARCH>-luci-app-mt5700_*_<ARCH>.ipk ./<ARCH>-luci-i18n-mt5700-zh-cn_*.ipk        # OpenWrt 24.10 / ImmortalWrt 24.10

# 4. 启动与验证
service mt5700d restart
ubus list | grep mt5700                               # 应看到 rpcd 的 mt5700 与后端的 mt5700d
ubus call mt5700d at '{"cmd":"ATI"}'                  # 直接验证后端 AT 通道
```

安装后默认配置已启用服务并自动拉起，浏览器打开 LuCI **移动网络 → 5G 模组管理**（标准前端）或 **MT5700 控制台**（Deck 前端）即可使用。

> [!WARNING]
> 判定 `apk` 架构请读 `/etc/apk/arch` 首行，**不要用 `apk --print-arch`**（返回工具自身预设值，可能与固件声明不一致）；`--allow-untrusted` 只跳过签名校验，内容完整性务必核对 `SHA256SUMS`。

<details>
<summary><b>📦 架构选型、常见安装报错与串口 by-id 固化</b></summary>

| 固件声明架构 | 安装包架构前缀 | 典型平台 |
|:---|:---|:---|
| `aarch64_cortex-a53` | `aarch64_cortex-a53` | MT7981 / MT7986 / MT7988（如 H5000M）、Qualcommax |
| `aarch64_generic` | `aarch64_generic` | armsr / ARMv8 SystemReady、未定义 CPU_TYPE 的 iStoreOS 25.x |
| `x86_64` | `x86_64` | PC 软路由、工控机、PVE / ESXi / Hyper-V 虚拟机 |

| 终端报错 | 根因 | 解决 |
|:---|:---|:---|
| `uninstallable arch: aarch64_cortex-a53` | 固件声明为 `aarch64_generic` | 改下 `aarch64_generic` 包 |
| `uninstallable arch: aarch64_generic` | 固件声明为 `aarch64_cortex-a53` | 重新下载 `aarch64_cortex-a53` 包 |
| `uninstallable arch: all` | 旧版 apk 对 `all` 语言包限制 | apk-tools 3.0.5+ 已兼容，必要时向 `/etc/apk/arch` 追加 `all` |
| `no such package` / 依赖缺失 | 主包与语言包分开安装 | 放在**同一条** `apk add` / `opkg install` 命令中 |

- 切换标准 / Deck 前端：先卸载当前主包与语言包再装另一套；`/etc/config/mt5700d` 会保留（升级前建议 `sysupgrade -b` 备份）。
- **串口 by-id 固化**：`/dev/ttyUSB*` 编号随枚举顺序变化，换口或重插会漂移，建议改用稳定路径：

```sh
ls -l /dev/serial/by-id/
uci set mt5700d.config.serial_port='/dev/serial/by-id/usb-XXXX:XXXX-ifXX-设备序列'
uci commit mt5700d && service mt5700d restart
```

</details>

---

<a id="architecture"></a>

## 🏗️ 系统拓扑与数据链路

系统分四层解耦：**Web 表现层 → rpcd / ucode 中介层 → Rust/Tokio 常驻核心 → MT5700M 模组与 Linux 网络数据面**。图中粗箭头为跨层主链路（①～⑤）。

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
<summary><b>🖼️ 查看高精度全景架构海报（3200px 重绘版）</b></summary>

<div align="center">
  <img src="docs/topology.png" alt="系统拓扑与数据链路全景架构海报：LuCI 经 rpcd ucode 对象 mt5700 与进程内 ubus 对象 mt5700d 通信，Rust/Tokio 后端独占调度 AT，IP 数据面走 netifd/fw4" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 4px 12px rgba(0,0,0,0.1); margin-top: 10px;" />
</div>

</details>

**通信机制要点**

1. **LuCI 内部 RPC**：`rpc.js` → rpcd 会话与 ACL 校验 → `mt5700.uc` → 进程内 `conn.call('mt5700d', ...)` 直达 Rust 后端；后端独立线程承接阻塞 IO，配并发上限与预算超时。
2. **双对象**：`mt5700` 是 rpcd 侧 ucode 入口；`mt5700d` 是 Rust 后端 ubus 对象（`at` / `batch` / `events` / `sms` / `usage` / `task_status` 等），同一引擎执行。
3. **AT 优先级 `PriLock`**：单串口互斥，`Sms=4 > High=3 > Normal=2 > Low=1 > Background=0`；短信模式下 `Low` / `Background` 零预算跳过，`High` / `Normal` 仅 3s / 5s 窗口。
4. **外部 WebSocket RPC（默认关闭）**：`ws://…/ws`，令牌 `?token=` 或 `Bearer`（`websocket_auth_key`，与 `ubus_auth_key` 独立）；`local` 仅绑 `127.0.0.1`，`lan` 绑 `0.0.0.0`（未设令牌仅告警）；Origin 放行同源与 uhttpd 端口。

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
<summary><b>🖼️ 查看高精度时序流程海报（与源码同步重绘）</b></summary>

<div align="center">
  <img src="docs/auto-dial-sequence.png" alt="MT5700M 自动拨号与全链路协同时序海报：USB 枚举、SETAUTODIAL 回读对齐、双判决、uplink.rs 编排与 DHCP NAT" width="880" style="max-width: 100%; border-radius: 8px; box-shadow: 0 4px 12px rgba(0,0,0,0.1); margin-top: 10px;" />
</div>

</details>

| 协作环节 | 实现位置 | 运行机制与容灾 |
|:---|:---|:---|
| 拨号开关与方式对齐 | `atclient.rs` | `AT^SETAUTODIAL?` 回读（兼容 `^SETAUTODAIL:` 拼写）→ 按需下发 → 回读复核；冷启动退避 `0/5/15/30/60/120s` |
| 可用性双判决 | `atclient.rs` | 联合 `AT^NDISSTATQRY?` 与 `AT+CGACT?`，避免「有信号但不给 DHCP」的假通 |
| 承载接口编排 | `uplink.rs` | 目录锁 `/tmp/mt5700-uplink.lock`（陈锁 120s 可抢占）防重入；建接口 → 下发 DNS → 登记防火墙 → 仅对无地址接口 `ifup` |
| 手动 / 纯手动边界 | `manage_interface` | `1`（默认）自动建接口并绑 `wan`；`0` 不建接口、不改网络与防火墙 UCI，仅就绪后补 `ifup` |
| 系统脚本角色 | `init.d` / `hotplug.d` | `ensure_interfaces` / `on_uplink` / `on_downlink` 均为后端 CLI 别名（逻辑在 Rust）；hotplug 负责 USB / 接口事件触发 |
| 串口重连退避 | `atclient.rs` | 失败 5s 起步、每次 +5s、封顶 60s，成功后归位 |

---

<a id="features"></a>

## 📊 功能矩阵（12 个标准管理页面）

路由与板块对照 `root/usr/share/luci/menu.d/luci-app-mt5700.json` 与 `htdocs/luci-static/resources/view/mt5700d/` 实际代码核对。

| 领域 | 页面 | 路由 | 核心功能 |
|:---|:---|:---|:---|
| 📡 射频与网络 | **网络状态** | `admin/modem/5g/status` | 信号评分、SSB 波束、驻网与 CA、流量统计、四页签、5 秒趋势；折叠面板含 CA、12 通道温度、深度诊断、MCS / QAM |
| | **网络设置** | `admin/modem/5g/settings` | LTE / NR 锁频（原子事务 + 回读核验，失败回滚射频）、邻区扫描、5G 选项、`^REJINFO` 拒绝原因 |
| | **全网扫频** | `admin/modem/5g/scan` | 频段范围与 `cellscan_timeout`、结果列表与物理层小区参数，后台异步不阻塞查询 |
| | **定时锁频** | `admin/modem/5g/schedule` | 夜间 / 日间时段策略：状态、检测间隔与无服务超时、解锁与飞行模式开关、锁 Band / 频点 / 小区编排 |
| 🌐 数据与拨号 | **拨号设置** | `admin/modem/5g/dial` | 自动拨号与 APN、数据端口与接口模式、路由与 DMZ 转发、PDP 上下文管理 |
| | **模组设置** | `admin/modem/5g/modem-settings` | 硬件规格与链路信息、设备标识、SIM / 卡槽、射频与 5G 增强、能耗、`SYSCFGEX`、`THERM` 温控、硬件重置 |
| | **模组升级** | `admin/modem/5g/upgrade` | 固件版本查询、升级包安全校验与本地刷写 |
| 💬 消息与运维 | **短信中心** | `admin/modem/5g/sms` | PDU / Text 收发与长短信合并、IM 时间轴、模组存储与加密归档合并展示、批量删除与重发 |
| | **短信设置** | `admin/modem/5g/sms-settings` | 服务参数、SMSC 设置与回读、存储位置（`ME` / `SM`）切换、本地缓存与 USSD |
| | **AT 调试终端** | `admin/modem/5g/terminal` | 交互式终端（`High` 优先级）、快捷指令库、历史与输出复制 |
| | **运行日志** | `admin/modem/5g/logs` | 内存环形缓冲 + 插件日志 + syslog 汇聚；按 21 个业务域定类，支持关键词与错误 / 警告筛选、推送留痕 |
| | **服务配置** | `admin/modem/5g/config` | 服务启停与 4 个保存抽屉：调制解调器连接、网络与界面、通知与推送、推送文案 |

> 定时锁频总开关位于「服务配置 → 网络与界面」，未开启时该页显示引导空态。短信细节见 [使用手册](docs/sms-usage.md) · [AT 协议参考](docs/sms-at-protocol.md)。

---

<a id="metrics"></a>

## 🎯 数据可信度与取数规范

> [!IMPORTANT]
> **四大取数铁律**：① 取不到如实显示「—」，不伪造随机数；② 趋势采集失败记 `null`，折线按缺口断开；③ 速率按相邻两次真实字节计数差分，不用累计值均摊；④ 每项指标可追溯到 AT 命令或 sysfs 节点，终端可复核。

| 监控项 | 来源命令 / 节点 | 说明 |
|:---|:---|:---|
| RSRP / RSRQ / SINR | `AT^HCSQ` + `AT^MONSC` 优先 | 按制式字段解析，`255` 视为不可测 |
| 频段 / ARFCN / PCI | `AT^HFREQINFO?` · `AT^MONSC` | 真实驻留参数，缺失不编造默认值 |
| SSB 波束电平 | `AT^NRSSBID?` | 8 路实测 RSRP 与五档分级，仅按上报展示 |
| 芯片温度 | `AT^CHIPTEMP?` | 12 路测温点，以最高通道评定散热状态 |
| 实时上下行速率 | `sysfs` `rx/tx_bytes` 差分（默认）或 `AT^DSFLOWQRY` | 由 `usage_source` 决定，默认零 AT 负担 |
| 签约速率 (AMBR) | `AT^DSAMBR=<cid>`（`AT+C5GQOSRDP` 兜底） | 4G / 5G 均支持，取不到如实显示 |
| QoS 等级 (5QI / QCI) | `AT+C5GQOSRDP=<cid>` | 校验应答 CID，`0`（网络自选）显示未上报 |
| SIM / 标识 | `AT+CPIN?` / `AT+CIMI` / `AT^ICCID?` | 分层核对，防止误报 SIM 就绪 |

<details>
<summary><b>📈 流量统计口径与持久化</b></summary>

- **只统计 WAN 侧模组网口**：取防火墙 `wan` 区域与 USB 模组物理网卡的交集（排除 `br-lan`、VLAN 子接口、`lo` 与 LAN 侧网卡）；识别不到时停止统计并保留历史累计，**绝不回退去算 LAN 口**。

| `usage_source` | 数据源 | 粒度与代价 |
|:---|:---|:---|
| `netdev`（默认） | `/sys/class/net/<dev>/statistics/{rx,tx}_bytes` | 1s 差分，零 AT 负担，与后端 `UsageTracker` 同源 |
| `modem` | 模组 `AT^DSFLOWQRY` DS 累计字节（16 进制） | 2s 粒度（复用状态缓存），速率与累计同口径 |

- 「清零」只重置插件侧基线与累计，不下发 `AT^DSFLOWCLR`；`usage_reset_day`（1–31）控制每月自动清零日（小月顺延到月末）。
- **持久化**：默认写入 tmpfs `/tmp/mt5700-usage.json`（重启重新累计）；开启「持久化」后额外写入 overlay `/etc/mt5700d-usage.json`（最多每 10 分钟落盘，保护闪存）。
- **DNS 下发**：按模组 USB 物理网口 + `wan` 区域反查承载接口，不写死网卡名；IPv6 DNS 只下发给经 `@别名` 引用这些接口的 IPv6 承载接口，且仅在 PDP 确实取得 IPv6 地址时写入。

</details>

---

<a id="notify"></a>

## 🔔 事件通知与远程告警

支持**企业微信机器人 Webhook** 与 **QQ 官方机器人 API v2** 双通道独立开关；凭据可用环境变量注入（`QQ_BOT_APP_ID` / `QQ_BOT_APP_SECRET`），避免 AppSecret 明文落盘。

| 事件类型 | 触发源 | 投递策略 |
|:---|:---|:---|
| 新短信到达 | URC `+CMTI:`（长短信合并后） | 实时直发，不受信号类防刷屏间隔限制 |
| 电话呼入 | URC `RING` | 实时直发，含主叫号码与时间 |
| 短信存储满 | URC `^SMMEMFULL` | 即时告警，提醒清理避免漏收 |
| 信号变化 / 网络切换 | 信号巡检（`notify_poll_*`） | 时段内比对变化推送（默认全天、间隔 300s、阈值 3 dB） |
| 定时状态简报 | 固定周期定时器 | 按 `notify_timer_interval`（默认 10 分钟）发送快照，不受信号节流影响 |

**防刷屏与时段治理（三层独立）**

1. **通道配额**（`qq_max_per_minute`，默认 10 条/分钟，同时约束企微与 QQ）：按间隔排队不丢弃，实时事件豁免；设 `0` 不限制。
2. **信号变化最小间隔**（`notify_signal_min_interval`，默认 60 分钟）：生产者侧闸门，抑制 4G / 5G 边缘反复跳水；被压住的累计变化到点补推。
3. **四类事件独立限频与时段窗**（`notify_limit_sms` / `_call` / `_memory` / `_signal`）：分别设置最小间隔与允许时段；窗外支持 `defer`（窗口开启补发，仅留最新一条）或 `drop`（丢弃）。

QQ 支持 Markdown 卡片（`qq_msg_format=auto` 富文本优先、失败回落纯文本）、「打开管理页」按钮、自定义菜单与 `bind` 自动绑定；文案可在「服务配置 → 推送文案」自定义（`{sender}` / `{content}` / `{time}` / `{kind}` / `{count}` 占位符）。

---

<a id="uci"></a>

## 🛠️ UCI 配置参考（`/etc/config/mt5700d`）

以下为高频核心项与默认值（与 `root/etc/config/mt5700d` 一致）；**完整可选项以仓库 `root/etc/config/mt5700d` 与「服务配置」页为准**。

<details>
<summary><b>📄 展开完整 UCI 配置示例</b></summary>

```ini
config mt5700d 'config'
    option enabled '1'                # 后端服务总开关
    option ui_mode 'normal'           # normal 普通 / minimal 极简（MD3）
    option wallpaper_enabled '1'      # 背景壁纸（仅视觉层）

    # --- AT 连接通道 ---
    option connection_type 'SERIAL'   # SERIAL（串口 PCUI，默认）/ NETWORK（TCP 备用）
    option serial_port 'auto'         # auto 自动探测 / by-id 路径 / ttyUSB* / custom
    option serial_port_custom '/dev/ttyUSB1'
    option network_host '192.168.8.1' # NETWORK 模式模组地址与端口
    option network_port '20249'

    # --- 自动拨号与接口纳管 ---
    option autodial_enable '1'        # 自动拨号对齐总控
    option autodial_mode '1'          # 1=USB 网卡 / 2=转网口
    option iface_v4 'auto'            # auto 复用或创建 / 手动指定
    option iface_v6 'auto'            # auto 跟随 IPv4 / none / 手动指定
    option manage_interface '1'       # 1=自动建接口、下发 DNS、绑 wan；0=纯手动
    option dns_enable '1'             # 拨号成功后下发默认 DNS
    option dns_exclusive '1'          # 1=peerdns=0 忽略运营商 DNS；0=运营商 DNS 兜底
    option cellscan_timeout '180'     # 全网扫频超时秒数（下限 10）

    # --- RPC 认证与外部 WebSocket（相互独立）---
    option ubus_auth_key ''           # 后端 ubus 对象额外认证密钥（ucode 注入）
    option ws_rpc_enabled '0'         # 外部 WebSocket RPC 总开关
    option ws_rpc_port '6767'
    option ws_rpc_scope 'local'       # local=127.0.0.1 / lan=0.0.0.0
    option websocket_auth_key ''      # 外部 WS 握手令牌（留空不校验）

    # --- 通知推送与频率控制 ---
    option notify_enabled '1'         # 总开关（关闭后仅写本地通知日志）
    option notify_sms '1'             # 新短信 / 来电 / 存储满 / 信号 四类开关
    option notify_call '1'
    option notify_memory_full '1'
    option notify_signal '1'
    option notify_timer_interval '10'         # 定时简报周期（分钟，1-1440）
    option notify_signal_min_interval '60'    # 信号变化通知最小间隔（分钟）
    option qq_max_per_minute '10'             # 平台主动消息节流（同时作用于企微与 QQ）
    option wechat_enabled '0'                 # 企业微信通道（webhook / msg_format 略）
    option qq_enabled '0'                     # QQ 机器人通道（app_id / secret / target 略）

    # --- 流量、短信与定时锁频 ---
    option usage_source 'netdev'      # netdev（sysfs 零 AT）/ modem（AT^DSFLOWQRY）
    option usage_reset_day '1'        # 每月自动清零日（1~31，小月取月末）
    option sms_storage 'ME'           # ME 模组 FLASH / SM SIM 卡
    option schedule_enabled '0'       # 定时锁频总开关（「服务配置 → 网络与界面」）
```

</details>

---

<a id="compat"></a>

## 📋 OpenWrt 兼容性与硬件架构

CI（`build-openwrt.yml`）使用 6 个构建矩阵：3 档架构 × 2 个 OpenWrt 版本，每个矩阵同时产出标准与 Deck 两套单包。

| OpenWrt 版本 | 包管理器 | 产物 | 支持状态 | 说明 |
|:---|:---:|:---:|:---:|:---|
| **25.12.x** | `apk` | `.apk` | ✅ CI 直接构建 | 3 档架构齐全；iStoreOS 25.x 按 `/etc/apk/arch` 选架构 |
| **24.10.x** | `opkg` | `.ipk` | ✅ CI 直接构建 | 3 档架构齐全，生产主力版本 |
| **23.05.x** | `opkg` | `.ipk`（自行适配） | ⚠️ 未纳入 CI | 需宿主具备 `rpcd-mod-ucode` 与 ucode 运行时 |
| ≤ 22.03 | `opkg` | — | ❌ 不可用 | 缺少 ucode 环境，不支持纯 Lua LuCI |

**预编译架构**：`x86_64`（软路由 / 虚拟机）、`aarch64_cortex-a53`（MT798x Filogic 等）、`aarch64_generic`（armsr / 通用 ARMv8）。安装前以设备 `/etc/apk/arch` 或 `OPENWRT_ARCH` 为准。

---

<a id="tests"></a>

## 🧪 本地测试与质量门禁

```sh
node tests/static-check.js                                  # 静态检查（JS 语法 / JSON / LF 与 BOM / 路由完整性）
for f in tests/*-test.js; do node "$f" || exit 1; done      # 全部 Node 单元测试
(cd src/rust && cargo test --locked && cargo clippy --all-targets -- -D warnings)
sh tests/mock-modem/run-e2e.sh                              # mock 模组 + 真实后端端到端
```

CI 门禁链：`static-check` → Node 单测 → shellcheck → `cargo test` → `cargo clippy -D warnings` → mock 端到端；外部 WebSocket 契约由 `tests/ws-rpc-config-test.js` 与 `ws_rpc.rs` 测试覆盖。

---

<a id="faq"></a>

## ❓ 常见问题排错 (FAQ)

<details>
<summary><b>1. 打开页面提示「后端未就绪 / 连接失败」？</b></summary>

`service mt5700d status` → `ubus list | grep mt5700`（应看到后端 `mt5700d`）→ `ubus call mt5700d at '{"cmd":"ATI"}'` 验证 AT 通道。若失败，检查模组是否插好、`serial_port` 是否找到 PCUI 口、串口是否被 QModem / minicom / chat 抢占；随后 `/etc/init.d/rpcd restart` 并清 LuCI 缓存 `rm -f /tmp/luci-indexcache.* /tmp/luci-modulecache/*`。
</details>

<details>
<summary><b>2. 模组有 IP，但局域网终端无法上网？</b></summary>

确认接口已登记 `wan` 区域（`uci show firewall | grep 'network=.*MT5700M'`）→ 手动触发编排 `/etc/init.d/mt5700d ensure_interfaces` 后重启服务或重插模组 → 检查 NAT（`nft list chain inet fw4 srcnat`）。若 `manage_interface='0'`，接口与防火墙需自行维护。
</details>

<details>
<summary><b>3. 外部 WebSocket RPC 连不上或鉴权失败？</b></summary>

确认 `uci show mt5700d | grep ws_rpc` 并重启服务；默认 `local` 仅绑 `127.0.0.1:6767`，跨设备需设 `ws_rpc_scope='lan'` 并放行防火墙端口；401 时检查 `websocket_auth_key`（握手带 `?token=` 或 `Authorization: Bearer`，与 `ubus_auth_key` 相互独立）；浏览器跨端口受 Origin 白名单约束（放行同源与 uhttpd 监听端口）。帧格式见 [`docs/ws-rpc-api.md`](docs/ws-rpc-api.md)。
</details>

<details>
<summary><b>4. 「定时锁频」页面提示「功能未启用」？</b></summary>

总开关默认关闭（`schedule_enabled='0'`）以避免误锁频。到 **「服务配置 → 网络与界面」** 或执行 `uci set mt5700d.config.schedule_enabled='1' && uci commit mt5700d` 开启后返回该页即可。
</details>

<details>
<summary><b>5. 安装后 LuCI 看不到菜单？</b></summary>

本插件基于 `menu.d/*.json` + `dispatcher.uc` 与 `rpcd/ucode/mt5700.uc`，**仅兼容带 ucode 运行时的 LuCI（OpenWrt 23.05+）**。安装 `rpcd-mod-ucode` 后执行 `/etc/init.d/rpcd restart && rm -f /tmp/luci-indexcache.* /tmp/luci-modulecache/*`，重新登录 LuCI。
</details>

---

<a id="license-section"></a>

## 📄 许可证与开源声明

本项目代码遵循 **GNU General Public License v3.0 only (GPL-3.0-only)** 发布，完整条款见 [`LICENSE`](LICENSE)。

<details>
<summary><b>角色素材与知识产权声明</b></summary>

界面装饰使用了**两部不同作品**的角色形象，**不包含在 GPL-3.0-only 授权范围内**：

- **英雄区头像**（`mascot.png`）：《异环》（NTE）的「薄荷」（Mint），著作权归苏州幻塔网络科技有限公司（Hotta Studio）/ 完美世界游戏。
- **PC / 移动端背景**（`bg/character-{pc,mobile}-{dark,light}.webp`）：《蔚蓝档案》（Blue Archive）的「阿罗娜 / 彩奈」（浅色）与「普拉娜」（深色），权利标注 `© NEXON Games Co., Ltd. & Yostar, Inc.`（国服含上海悠星网络科技有限公司）。

**授权状态**：本仓库**尚未取得权利人的书面许可**，也未留存可核验的官方开放许可；开源或非商业使用描述均不构成权利人的授权。按维护者决定素材继续保留作装饰用途，这并非权利人授权，也不能仅凭与 GPL 代码同包分发就断言其属于 GPLv3 所称的独立聚合。安装包附 `ARTWORK-NOTICE.txt`；若权利人提出异议将移除或替换。逐文件指纹与处置要求见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) 第 2 节（背景图为二次创作插画，绘师与出处未留存，角色识别未经权利人确认）。

</details>

<details>
<summary><b>第三方软件依赖与许可证</b></summary>

Rust 后端依赖各自保留上游许可证。安装包附带逐项依赖清单与许可证全文，位于 `/usr/share/licenses/luci-app-mt5700/RUST-DEPENDENCIES.md`；同目录含 GPL-3.0 全文、`ARTWORK-NOTICE.txt` 与 `webpki-roots` 根证书所用的 `CDLA-Permissive-2.0` 全文。项目代码的 GPL-3.0-only 不覆盖第三方依赖或角色素材，详见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)。
</details>

<details>
<summary><b>商标与指称使用</b></summary>

`OpenWrt`、`ImmortalWrt`、`LuCI`、`MT5700M` 等商标与标识归各自权利人所有；仓库中的引用仅用于客观指示运行平台、系统组件与硬件型号，不代表官方背书或授权合作。
</details>

### 项目版权与维护

```text
Copyright (C) 2026 LianXia233
SPDX-License-Identifier: GPL-3.0-only
```

项目代码版权归 **LianXia233** 所有，可按 **GPL-3.0-only** 条款使用、研究、修改和再分发；具体权利义务以 [`LICENSE`](LICENSE) 为准。请勿将代码的 GPL 授权误解为对第三方角色素材、商标或其他独立资产的授权。

<div align="center">

**© 2026 LianXia233 · 开发与维护**

[GitHub](https://github.com/LianXia233) · [项目仓库](https://github.com/LianXia233/luci-app-mt5700) · [提交 Issue](https://github.com/LianXia233/luci-app-mt5700/issues) · [返回顶部](#top)

</div>
