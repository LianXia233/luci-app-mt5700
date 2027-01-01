# 🤖 AGENTS.md — 项目维护规则（AI 编程代理必读）

<div align="center">

**luci-app-mt5700** 项目级维护约定 · 供人工维护者与 AI 编程代理共同遵守  
*任何维护与自动化改动均需以本规范为准绳；与其他文档冲突时，以「作者署名保护规则」为最高准则。*

<p align="center">
  <img src="https://img.shields.io/badge/Rules-AGENTS.md-2563eb?style=flat-square&logo=github" alt="Rules" />
  <img src="https://img.shields.io/badge/License-GPL--3.0--only-16a34a?style=flat-square" alt="License" />
  <img src="https://img.shields.io/badge/Code-OpenWrt%20%7C%20Rust-ea580c?style=flat-square" alt="Stack" />
</p>

</div>

---

### 🧭 规范章节速览

<div align="center">

[一、 📜 仓库基本约定](#一仓库基本约定) &nbsp;•&nbsp;
[二、 🛡️ 作者署名保护规则](#二作者署名保护规则) &nbsp;•&nbsp;
[三、 🔒 推送前脱敏检查规则](#三推送前脱敏检查规则)

[四、 ⚖️ 保护机制的边界](#四保护机制的边界) &nbsp;•&nbsp;
[五、 🦀 Rust/Tokio 后端健康规则](#五rusttokio-后端健康规则) &nbsp;•&nbsp;
[六、 📦 第三方依赖许可证与来源规则](#六第三方依赖许可证与来源规则) &nbsp;•&nbsp;
[七、 🕐 时间口径规则](#七时间口径规则插件时间源)

</div>

---

## 一、仓库基本约定

- **主仓库**：<https://github.com/LianXia233/luci-app-mt5700>（CNB 为镜像）。
- **许可证**：SPDX `GPL-3.0-only`（与 `README.md` 的声明一致），完整条款见根目录 `LICENSE`；页脚以纯文本标识展示，不得改成 `GPL-3.0-or-later` 或其他表达式。
- **前端视图**：`htdocs/luci-static/resources/view/mt5700d/*.js`；公共 UI 与样式：`htdocs/luci-static/resources/mt5700d/mt5700.js`、`mt5700.css`。
- **菜单与路由映射**：`root/usr/share/luci/menu.d/luci-app-mt5700.json`。
- **单元测试**：`node tests/<name>-test.js`（纯 Node 脚本，无外部依赖；`tests/*-test.js` 会由 `.github/workflows/checks.yml` 自动纳入 CI）。
- **行尾强制 LF**：`.gitattributes` 已声明 `* text=auto eol=lf`，禁止提交 CRLF。
- **更新日志同步**：任何进入 `main` 的功能 / 修复 / 样式 / 行为改动，必须同步更新 `CHANGELOG.md`（随改动提交，或在同版本定版提交前补齐），不得只改代码不写日志。
  - **更新日志豁免**（需维护者明确要求）：纯文案微调、署名文案变更、门禁脚本与规则文档（`checks.yml`、`tests/*-test.js`、本文件）自身的维护，若不发版、不提升包版本、不改变渲染结果与运行时行为，可不写 `CHANGELOG.md`；提交说明仍须写清改动与原因。此例外不适用于功能、修复、行为或视觉样式改动，也不免除发版时的版本一致性要求。
- **角色素材归属**：`htdocs/luci-static/resources/mt5700d/bg/character-*.webp` 是《蔚蓝档案》（Blue Archive）角色「阿罗娜 / 彩奈」（浅色）与「普拉娜」（深色）的二次创作插画，与英雄区头像 `mascot.png`（《异环》薄荷）**不是同一作品、不是同一权利人**。逐文件指纹、识别依据与授权状态以 `THIRD-PARTY-NOTICES.md` 第 2 节为唯一事实源；改动素材或声明时须同步该文件、README 与文档站，不得再把背景图归到《异环》/ Hotta Studio 名下。
  按维护者决定，素材保留在安装包内；包内必须同时安装 `root/usr/share/licenses/luci-app-mt5700/ARTWORK-NOTICE.txt`，不得只留图片不留声明。
- **i18n 约定**：源语言为简体中文。共享组件文案由 `mt5700.js` 的 `trText()` 统一调用 LuCI `_()`（不要缩成 `tr`：`api.table` 的局部 `var tr` 会遮蔽同名函数）。`po/templates/luci-app-mt5700.pot` 与 `po/zh_Hans/luci-app-mt5700.po` 的 msgid 集合必须一致、无重复、zh_Hans 的 msgstr 非空，且 `menu.d` 的每个标题都已收录。新增语言在 `po/<lang>/` 下建同名文件，不改视图；改动 po、菜单标题或共享组件后执行 `node tests/i18n-test.js`。
- **发版版本一致性 + 文档徽标同步**：提升版本号（打 `v*` 标签出正式版）时，以下引用必须与新 `PKG_VERSION` 一致，缺一不可：  
  `Makefile` 的 `PKG_VERSION` ＝ `compat.js` 的 `MT5700_UI_VERSION` ＝ `src/rust/Cargo.toml` 的 `version` ＝ `CHANGELOG.md` 新增版本小节 ＝ `docs/release-notes/v<版本>.md`；  
  同时同步文档徽标与下载入口 —— `README.md` 头部 Version 徽标、`docs/index.html` 的 `#navVersionBadge` / `#latestReleaseTag` 与四处 `releases/download/v<版本>/…` 下载链接。下载链接的资产命名以最近一次 Release 的实际产物为准（形如 `luci-app-mt5700_<版本>-r<PKG_RELEASE>_<架构>.ipk` / `luci-app-mt5700-<版本>-r<PKG_RELEASE>.apk`），不得沿用旧后缀。

### 双前端单包与 CI 打包约定

- **两个前端单包、同一后端**：`build-openwrt.yml` 每次构建同时产出 `luci-app-mt5700`（本仓库标准前端）与 `luci-app-mt5700deck`（[`LianXia233/luci-app-mt5700deck`](https://github.com/LianXia233/luci-app-mt5700deck) 的 Deck 前端），每包都自带完整后端（`/usr/bin/mt5700d`、`/etc/init.d/mt5700d`、`/etc/uci-defaults/mt5700d`、hotplug、`/usr/share/rpcd/ucode/mt5700.uc`、`/etc/config/mt5700d`）。两者**二选一安装**，不要同时安装。
- **后端二进制单一来源**：Deck 变体包不重编 Rust，`sdk-build.sh` 直接从标准包安装树复制同一个 `mt5700d` 到 `package/luci-app-mt5700deck/root/usr/bin/mt5700d`，并比对两包安装树中的 sha256，不一致即失败。不要给 Deck 包单独加 `src/` 或改动这段注入逻辑。
- **共享生命周期钩子**：两包共用根目录 `package-hooks.mk`（以 `$(PKG_NAME)` 参数化 conffiles/preinst/postinst/prerm/postrm），由各自 Makefile 在 `include luci.mk` 之前 include；修改钩子只改这一处。
- **Deck 变体包组装**：模板在 `packaging/deck/Makefile.in` 与 `NOTICE.txt.in`，前端源码目录默认为 `<仓库>/deck-src`（可用 `MT5700_DECK_DIR` 覆盖），由 `resolve-deck` 解析固定 SHA 后 checkout；包版本跟随后端仓库根 `Makefile` 的 `PKG_VERSION`/`PKG_RELEASE`，不单独维护。Deck 前端仓库自身的 `dist/` 与独立 `Makefile` 不进入本构建。
- **CI 门禁**：`build-openwrt.yml` 的架构闸门、产物校验与 Release 完整性校验都要求两种前端主包 + 两套中文语言包（`luci-i18n-mt5700-zh-cn`、`luci-i18n-mt5700deck-zh-cn`）齐全，且 `ARCH.txt` 记录 `DECK_COMMIT` 与 `BACKEND_SHA256`。改包名/命名规则时必须同步更新 `scripts/sdk-build.sh`、workflow 的 `find` 匹配模式与 Release 说明脚本，注意 `luci-app-mt5700-*` 与 `luci-app-mt5700deck-*` 的匹配边界。

### 全局组件的样式归属

插件有三个样式文件，性质不同，**选错文件 = 只改到一部分页面**：

| 样式文件 | 注入载体 | 核心定位与职责 |
| :--- | :--- | :--- |
| `mt5700.css` | `mt5700.js` | 插件主样式。`mt5700.js` 是视图骨架，12 个视图全部依赖 |
| `at.css` | `ui.js` | 公共组件库样式（按钮、字段、卡片）。`ui.js` 是可选项，页面按需引入 |
| `global.css` | `mt5700.js` | **全局组件修订层**：弹窗文字可读性、后端未就绪提示条 |

> [!IMPORTANT]
> 1. 弹窗、提示条、toast 这类**跨页面组件**的样式一律写在 `global.css`，严禁写进只服务单页的文件。
> 2. 不要把「全局生效」建立在「某个页面碰巧 require 了 `ui.js`」之上 —— 那只是可选依赖，一旦某页为减体积不引入就会退化。
> 3. 新增视图必须 `require mt5700d/mt5700`（否则拿不到全局样式），建议同时 `require mt5700d/ui` 以复用公共组件。
> 4. 改动这两块后执行 `node tests/global-css-test.js`：校验 12 个视图的依赖可达性、`global.css` 的注入顺序（必须晚于 `mt5700.css`）、提示条与四套弹窗结构的选择器是否仍在，以及旧文件里有没有重复定义。

### 样式与模块的缓存版本戳

`uhttpd` 对停放在同一路径下的静态资源恒给 `Last-Modified: 1970`，浏览器会长期复用缓存 —— 因此三张样式表与全部 JS 模块的失效都只能靠 URL 上的 `?v=`：

| 常量名称 | 声明所在位置 | 何时必须递增 |
| :--- | :--- | :--- |
| `MT5700_CSS_VERSION` | `mt5700.js` 文件头 | 改动 `mt5700.css` 时 |
| `AT_CSS_VERSION` | `ui.js` 文件头 | 改动 `at.css` 时 |
| `GLOBAL_CSS_VERSION` | `mt5700.js` 文件头 | 改动 `global.css` 时 |
| `MT5700_UI_VERSION` | `compat.js` 文件头 | 发版时与 `Makefile` 的 `PKG_VERSION` 同步 |

- 不递增的后果是「代码已改、界面未变」：清理或调样式会被浏览器缓存整段吞掉，甚至与旧缓存拼出不存在的组合。
- `MT5700_UI_VERSION` 会并入 `L.env.resource_version`，是**所有** `require` 的版本分量；它与 `PKG_VERSION` 脱节时，升级后用户仍会加载旧模块（曾落后 9 个版本）。
- `MT5700_CSS_VERSION` 同时用于 `mascot.png?v=`，递增会让看板娘图片重新拉取一次，属预期副作用。
- `.mt5700-author-label` 目前是占位选择器（视图已不再渲染该节点）；清理它属于样式改动，须递增 `MT5700_CSS_VERSION` 并同步 `tests/usage-source-test.js` 的基线断言。

### 响应式配置弹窗交互规范（Right Drawer / Modal Bottom Sheet）

配置修改与子模块表单统一实现响应式配置弹窗（由 `mt5700d/config-drawer.js` 驱动）：

| 运行环境 | 呈现形态 | 布局与尺寸规范 |
| :--- | :--- | :--- |
| **PC 桌面端** (≥641px) | **右侧抽屉（Right Drawer）** | 停靠视口右侧，限宽 `min(520px, 92vw)`，100% 视口高度，头部与底部操作栏固定，内容区独立垂直滚动 |
| **移动端** (≤640px) | **底部弹出面板（Modal Bottom Sheet）** | 停靠视口底部，顶部圆角（16px），适配安全区（`safe-area-inset-bottom`），高度动态适应软键盘（`visualViewport`） |

> [!IMPORTANT]
> **弹窗防误触与交互一致性规范**：
> 1. **实现响应式配置弹窗**：PC 端采用右侧抽屉（Right Drawer），移动端采用底部弹出面板（Modal Bottom Sheet）。
> 2. **禁止点击遮罩层或弹窗外部关闭**：防止误触导致配置丢失；点击遮罩层时仅做轻微抖动动画（Shake）提示操作边界，绝不静默退出。
> 3. **明确的关闭按钮触发**：关闭操作必须通过明确的关闭按钮（弹窗头部「✕」或底部「取消」）显式触发。
> 4. **必须处理未保存状态**：存在未保存修改时，无论是点击关闭按钮还是按 `Esc` 键，均严禁直接关闭；必须弹出二次确认，提示用户确认放弃后才可丢弃退出。
> 5. **保持 PC 和移动端交互逻辑一致**：两端共享同一套表单生命周期、验证逻辑、防重复提交（提交中禁用按钮）、错误保留与焦点管理（Focus Trap）。

### 前端与 UI 双端兼容规范（PC 与移动端同步强制）

> **硬性要求**：任何前端页面、共享组件、样式表、通知 / toast / 提示条、卡片、表格、按钮、SVG 或交互逻辑的新增与优化，**必须同时兼容 PC 桌面端与移动端**，严禁只调通一端就交付或推送。

- **同步设计与同步修改**：改 PC 布局或样式时，必须同步检查并调整移动端（`≤768px`，含 390px 窄屏与横屏矮视口）表现；移动端与 PC 的交互语义、状态判断、文案含义保持一致，不允许两端行为漂移。
- **不横向溢出、不挤压按钮**：
  - PC 并排卡片优先等高网格与对齐行高；弹性容器子项设置 `min-width: 0`，避免长文本把卡片或按钮挤出容器。
  - 移动端改为合理的单列/网格换行与间距；长字符串（AT 回显、错误详情、IPv6）使用 `overflow-wrap: anywhere` + 正文独立限高滚动，按钮使用流内 flex 头部布局，严禁 `position: absolute` 压住正文或 `padding-right` 把正文挤成窄列。
- **触控目标与可达性**：移动端可点击控件触控目标不小于 `36px`（提示条主操作按钮 `≥38px`）；不依赖 `hover` 才能完成核心操作（触摸端计时暂停用 `touchstart`/`touchend`，不能因模拟悬停导致通知常驻）；动效必须带 `prefers-reduced-motion` 兜底。
- **通知与悬浮层零位移、互相避让**：
  - 跨页面 toast / 提示条样式统一写入 `global.css`，挂在 `document.body` 下的 fixed 堆栈容器内，脱离文档流（页面内容零位移），不受祖先 `transform` 影响。
  - 必须避让吸顶头部、可见页签栏、`env(safe-area-inset-*)` 与右下角主题/插件悬浮按钮；多条通知同时存在时互不重叠，移动端整栈高度不得超过顶部提示条下沿（预留安全间距）。
- **缓存版本戳与国际化同步**：改动 CSS / 共享 JS 必须按「样式与模块的缓存版本戳」表递增对应 `?v=` 常量（移动端 WebView 缓存更顽固）；共享组件文案统一经 `trText()`（提示条内部封装同样调用 `Mt5700.tr` / `_`），新增 msgid 同步写入 `po/templates/luci-app-mt5700.pot` 与 `po/zh_Hans/luci-app-mt5700.po`。
- **双端验收与测试门禁**：
  - 提交前必须完成 **PC 与移动端两端的真实浏览器验证**（实机热预览或 Playwright 场景化 mock），覆盖长文本、多通知堆叠、提示条与 toast 并存、390px 窄屏等边界场景，核查矩形不重叠、触控目标尺寸、零布局位移与控制台 0 报错；交付截图时脱敏 IMEI、IP 与基站/小区参数（PCI、小区 ID、TAC 等）。
  - 同步更新或新增 `tests/*-test.js` 断言（覆盖只能持平或加强，禁止删断言修绿），运行全量 Node `*-test.js`、`static-check.js` 与 `i18n-test.js` 全部通过。
---

## 二、作者署名保护规则

- `LianXia233` 是本项目指定的作者署名标识。
- 现行文案为 `© 2026 LianXia233 · 开发与维护`，其后另有许可证标识 `GPL-3.0-only`。
- 历史文案 `作者：LianXia233`（原始署名），现行文案见上条。
- 页面 `admin/modem/5g/config` 中的作者署名及其 GitHub 链接属于明确要求保留的项目元素。
- 任何 UI 重构、样式优化、代码迁移、组件替换、模板重写或 AI 自动修改，都必须保留该署名及其链接。
- 修改相关页面时，必须检查署名是否仍然存在、链接地址是否正确、桌面端与移动端是否正常显示。
- 除非项目维护者明确授权删除或修改署名，否则不得主动删除、隐藏、替换或破坏该署名。
- 不得为了简化代码、统一 UI、清理无用元素或满足自动化重构要求而移除署名。
- 若署名与其他代码变更发生冲突，应保留署名，并采用最小化修改解决冲突。
- 对署名进行修改前，必须在变更说明中明确指出具体改动及原因。

### 实现位置

| 组成部分 | 文件路径 | 详细说明 |
| :--- | :--- | :--- |
| **署名 DOM** | `htdocs/luci-static/resources/view/mt5700d/service.js` | 渲染函数末尾追加 `.mt5700-author`，追加在底部操作栏之后；容器内为 1 个主链接 + 1 个许可证 span |
| **许可证标识** | 同上 | `.mt5700-author-license` 纯文本 `GPL-3.0-only`，复用容器排版，不新增 CSS 规则 |
| **署名样式** | `htdocs/luci-static/resources/mt5700d/mt5700.css` | 文件末尾「作者署名」小节，仅引用既有主题变量 |
| **静态校验** | `tests/author-attribution-test.js` | 以 `AUTHOR_TEXT` 常量为准，含旧标签防回退、文档一致性与链接/样式回归检查 |

署名文案固定为 `© 2026 LianXia233 · 开发与维护`，许可证标识固定为 `GPL-3.0-only`，链接固定指向 `https://github.com/LianXia233/luci-app-mt5700`，并使用 `target="_blank"` + `rel="noopener noreferrer"`。容器 `.mt5700-author` 内为单个链接节点，不再渲染旧前缀标签；`mt5700.css` 的 `.mt5700-author-label` 选择器保留为占位，不产生任何渲染效果。

### 署名文案变更联动清单

授权调整文案时，以下四处必须在同一提交内同步，缺一即会让门禁失败：

| # | 修改位置 | 变更要求 |
| :---: | :--- | :--- |
| **1** | `view/mt5700d/service.js` | `.mt5700-author` 容器内的链接文本 |
| **2** | 本文件「作者署名保护规则」 | 文案声明、实现位置表与固定文案段 |
| **3** | `tests/author-attribution-test.js` | `AUTHOR_TEXT` / `AUTHOR_LICENSE` 常量（门禁唯一事实源，含历史文案防回退清单） |
| **4** | `.github/workflows/checks.yml` | 检查项说明与约定 4 的文案 |

> [!WARNING]
> - **禁令**：不得为了「修绿」而删断言、跳过测试或把常量改回旧文案；门禁会分别校验视图 DOM、AGENTS.md、`checks.yml` 与常量四处一致，并禁止 DOM 内出现任一历史文案（按完整字符串字面量比对，避免 "© 2026 …" 与 "… · 开发与维护" 的子串误判）。
> - **覆盖性**：调整后必须保留同等或更强的覆盖范围（`checks.yml` 约定 2）。
> - **Copyright 写法**：`Copyright (C)` 写法仅为未推送的中间态，不得出现在页脚 DOM 中。
> - **样式边界**：`.mt5700-author-license` 目前**没有专门 CSS 规则**，继承容器的 `gap: 0 0.2em`、`flex-wrap: wrap`、居中与 xs 字号；这三项不得移除，否则窄屏下长文案会溢出。若以后要为许可证标识单独排版，改 `mt5700.css` 即须递增 `MT5700_CSS_VERSION` 并同步 `tests/usage-source-test.js` 的基线断言。

改动署名相关文件后执行测试验证：

```sh
node tests/author-attribution-test.js
node tests/dual-ui-mode-test.js
```

---

## 三、推送前脱敏检查规则

每次执行 `git push` 前（包括推送功能分支、更新已有分支、推送标签或 force-push），必须先完成脱敏检查。此规则适用于人工维护者与所有 AI 编程代理，不得因改动规模小、仅修改文档、使用自动化工具或紧急修复而跳过。

### 检查范围

- 检查本次准备推送的全部提交差异，而不只是最后一次提交；同时检查暂存区、未暂存改动及新加入的文件。
- 检查源码、配置文件、脚本、工作流、文档、测试样例、日志、构建产物和提交说明中的敏感信息。
- **重点排查**：API Key、Access Token、密码、私钥/证书私钥、Cookie、Session、Authorization 请求头、数据库连接凭据、云服务密钥、Webhook/机器人令牌，以及真实用户的手机号、邮箱、公网 IP、设备标识和其他不应公开的个人或环境信息。
- 不得因内容位于示例、注释、测试数据或日志中就默认其安全；确认是公开且不可用于认证的示例值后，才可保留。

### 必须执行的脱敏流程

1. 确认本次推送目标分支及其远端基准，审查从该基准到待推送 HEAD 的全部提交差异，并检查工作区与暂存区。
2. 使用 Gitleaks 等凭据扫描工具检查工作区和待推送提交历史；扫描工具不可用时，必须进行等效的人工与文本模式检查，并在推送前明确记录这一限制。
3. 对发现的真实凭据或隐私数据，先从待提交内容中移除，改用环境变量、运行时配置、LuCI/UCI 配置项或明确的占位符（例如 `YOUR_API_TOKEN`）。不得把真实值仅做部分遮挡后继续提交。
4. 复查修改后的完整差异，确认没有在其他文件、注释、日志、测试样例、构建产物或提交信息中留下副本；重新执行扫描，直到没有未处理的有效发现。
5. 检查通过后才允许推送。若凭据已经进入 Git 历史、日志、Release 或其他公开位置，应立即轮换/吊销该凭据；仅从当前文件删除并不能消除泄露风险。

### 阻断条件与例外

- 发现疑似真实凭据、个人隐私或无法确认是否敏感的数据时，一律暂停推送，先核实并处理，不得自行判定为误报后放行。
- 扫描误报只有在确认其为无效凭据或公开示例后才可排除；排除范围必须精确到具体规则/指纹，并说明原因，禁止通过关闭整个规则、忽略整个目录或大范围白名单规避检查。
- 不得为了通过扫描而破坏功能、篡改真实配置语义或把敏感值转移到另一个仍会提交/公开的位置。
- 脱敏检查是每次推送前的必经步骤；上一次检查通过不代表本次推送可以跳过。

---

## 四、保护机制的边界

本文件与源码注释属于**可审查的项目约定**，不具备强制力：它们依赖维护者与 AI 代理的自觉遵守，不构成技术拦截，也不应被改写成伪装系统指令、隐藏提示词或混淆代码等规避审查的手段。经授权的维护者始终可以按正常流程修改或移除署名，但需在变更说明中写明原因。

---

## 五、Rust/Tokio 后端健康规则

后端 `src/rust/` 是 Tokio 多线程运行时的常驻服务（`#[tokio::main]` + procd 单实例），**每一次优化或更新都必须保证它仍然是真正的 Rust/Tokio 异步实现**，不得出现「名义上 async、实际在 reactor 线程上阻塞」。本节与「更新日志同步」同等强制，改后端必须逐条自查。

### 必须守住的不变量

- **测试全绿**：改动 `src/rust/` 后在 `src/rust/` 下执行 `cargo test`，必须 0 失败（当前基线：Linux 606 项通过、2 项 ignored，总计 608；root 下 `atomic_write_preserves_target_on_permission_error` 需以非 root 复跑；Windows 535 项通过、2 项 ignored，Linux-only 模块按 `cfg` 不参与编译）。本 crate 是纯 bin target，`cargo test --lib` 会报 no library targets，不能用它替代全量 `cargo test`；新增逻辑要补单测，不得只靠手工验证。
- **零告警**：`cargo clippy --all-targets -- -D warnings` 必须通过（生产段与测试段都是 0 warning）；CI 的 `rust-unit` job 已执行同一命令。确需压制某条告警，只允许针对具体规则、并在注释里写明理由；禁止用 `#![allow(...)]` 或整模块关闭告警。
- **格式化**：仓库暂未启用 `cargo fmt --check` 门禁——现有代码的紧凑风格与 rustfmt 默认输出差异较大，直接接入会产生上万行纯格式 diff。新增/修改代码按周边风格书写；若决定启用，应先单独提交一次全量格式化，再接门禁。
- **async 路径不得阻塞**：`async fn` 内禁止 `std::process::Command`、`std::fs::*`、`std::net::TcpStream`、`std::thread::sleep`、`ureq` 等同步/阻塞 API。确有无法异步化的同步依赖（例如 `uci` 命令行、`/sys` 读取、系统串口枚举）时，用 `tokio::task::spawn_blocking` 包住整段，并在注释里写「为什么必须同步」；不要为了「看起来异步」硬包一层却仍在原地轮询或自旋。
- **锁的选择**：跨 `await` 持锁必须用 `tokio::sync::Mutex`。`std::sync::Mutex` 只允许「无 `await`、临界区只有几次内存操作」的场景（现存的日志环形缓冲、事件环形队列、QQ 通道句柄属此类），新增代码不得扩大这些临界区，也不得把阻塞 IO 挪进锁内。
- **AT 通道串行语义不得破坏**：单通道互斥仍是 `tokio::sync::Mutex`（`at_queue` 的 `PriLock` / `SmsTransaction`），任何时刻只允许一条命令在途；短信事务的整段占用不得被拆开插入别的命令。凡「为了并行而绕开互斥」的改动一律拒绝。
- **启动与关闭路径不得回归**：`main.rs` 的启动顺序（时区初始化 → 读配置 → 通知器 → 使用量 → 各后台任务）必须保持，且启动期的阻塞动作要在 `spawn_blocking` 里完成后再 `await`。退出仍由 `shutdown_signal()`（SIGTERM / Ctrl-C）与 `tokio::select!` 驱动：先 `ctx_tx.send(true)` 广播取消，再在 5 秒 `timeout` 内依次 await 全部后台任务收尾，最后落 `服务已停止` 日志。不得把阻塞调用塞回启动路径，也不得删掉收尾逻辑、取消信号或这段超时。
- **任务生命周期要写清**：新增或修改 `tokio::spawn` 时，必须能回答三个问题 —— 谁取消它（`watch::Receiver<bool>` / `CancellationToken` / 跑完即退出）、退出后谁 await 它（是否纳入上面的收尾列表）、失败是否会被吞掉。禁止起「既无 JoinHandle、也无取消信号」的常驻任务。

### 复核方式

```sh
cd src/rust
cargo test --locked
cargo clippy --all-targets -- -D warnings
cd ../..

# 仓库级门禁（与 checks.yml 一致）
node tests/static-check.js
node tests/i18n-test.js
for f in tests/*-test.js; do node "$f" || exit 1; done
sh tests/mock-modem/run-e2e.sh
```

CI 还会对 `*.sh` 与带 `#!/bin/sh` / `#!/bin/ash` 的脚本执行 `sh -n` 和
`shellcheck -S error`；提交前可用本机的 `shellcheck` 预跑同一命令。

扫描生产段（排除 `#[cfg(test)]`）确认没有残留阻塞调用：

```sh
grep -nE 'std::process::Command|std::fs::|std::net::Tcp|thread::sleep|ureq::' src/*.rs
```

命中的每一处要么改成 Tokio 等价物，要么位于 `spawn_blocking` 内并写明理由。提交说明或 PR 描述里要列出「调用点 → 处理方式 → 复核结果」三列。触及 `root/usr/share/rpcd/ucode/mt5700.uc` 时，另外在设备上执行 `ucode -c -s /usr/share/rpcd/ucode/mt5700.uc`。

### Rust 后端版本与包版本联动

后端自报版本（`mt5700d --version` 与启动日志里的 `mt5700d <版本> 启动中`）只由 `PKG_VERSION` 驱动，不允许再出现「二进制自报 1.29.0、包版本 1.32.7」这类分叉。

| 联动环节 | 声明或配置位置 | 作用与职责 |
| :--- | :--- | :--- |
| **单一来源** | `Makefile` 的 `PKG_VERSION` | 发版只改这一处，并 `export MT5700_VERSION := $(PKG_VERSION)` |
| **编译注入** | `src/Makefile` 的 `cargo build` 行 | `MT5700_VERSION="$(MT5700_VERSION)"` 传给 cargo；缺省时从上级 `Makefile` 解析 |
| **运行时消费** | `src/rust/src/main.rs` 的 `VERSION` | `option_env!("MT5700_VERSION")`，缺失回退 `CARGO_PKG_VERSION` |
| **元数据兜底** | `src/rust/Cargo.toml` 的 `version` | 仅本地无注入时使用，必须与 `PKG_VERSION` 保持一致 |

- 新增任何打印版本的位置（RPC 字段、日志、init.d 横幅）都必须复用 `main.rs` 的 `VERSION` 常量，不得另建常量或写死字面量。
- 改动上述任一环节后执行复核：

```sh
node tests/rust-version-test.js
grep -n '^PKG_VERSION' Makefile
grep -n '^version' src/rust/Cargo.toml
cd src/rust && cargo test
```

- 交叉编译产物核对：解包或安装后执行 `/usr/bin/mt5700d --version`，输出中的版本必须等于包管理器里的 `luci-app-mt5700` 版本。

---

## 六、第三方依赖许可证与来源规则

项目自有代码固定采用 `GPL-3.0-only`。该声明不改变任何第三方依赖、测试工具、字体、图标、角色素材或其他资产各自的许可证与权利归属。

### Rust 依赖

- 新增、删除、升级或替换 Cargo 依赖时，必须同步审查 `src/rust/Cargo.toml`、`src/rust/Cargo.lock` 与上游对应版本的许可证元数据及许可证文件。
- `deny.toml` 是 cargo-deny 的许可证与来源策略。许可证白名单必须保持明确、最小化；不得使用通配符或一揽子允许未知许可证。只有核实许可证文本、表达式及与 GPL-3.0-only 项目的兼容性后，才可新增许可标识。
- `webpki-roots` 的 Mozilla CA 根证书数据使用 `CDLA-Permissive-2.0`；完整协议必须保留在 `root/usr/share/licenses/luci-app-mt5700/CDLA-Permissive-2.0.txt`，确保固件软件包分发数据时同时提供协议文本。不得仅将该许可证写入 CI 报告而遗漏安装包。
- `src/rust/about.toml` 与 `src/rust/about.hbs` 负责生成逐项依赖许可证报告。发布工作流必须先执行 cargo-deny 的 `licenses`、`sources` 与 `bans` 检查，再生成 `RUST-DEPENDENCIES.md` 并将其注入 `root/usr/share/licenses/luci-app-mt5700/` 后编译 APK/IPK；正式包必须包含逐项 crate、版本、许可证及许可证文本。CI 的「第三方依赖许可证审计」job 必须执行 `cargo deny check licenses`、`cargo deny check sources` 与 `cargo deny check bans`，并将 cargo-about 生成的 crate、版本、许可证及许可证文本写入 GitHub Actions Summary。
- 遇到许可证缺失、识别置信度不足、非 SPDX 表达式或许可证文件与元数据不一致时，先核对上游发布包；不得为了让 CI 通过而直接放宽阈值、扩大白名单或忽略整个 crate。
- 自动化报告不替代人工审查。对外分发前，仍须核对上游版权声明、NOTICE、许可证全文及其要求的再分发义务。

### rpcd ucode 插件（`root/usr/share/rpcd/ucode/mt5700.uc`）

- 只允许 `require('fs')`、`require('uci')`、`require('ubus')`。RPC 必须经进程内 `ubus.call('mt5700d', method, args)`，禁止 `fs.popen`/`/bin/sh -c`/`nc`/`timeout`/`/tmp` 请求文件等外部进程桥；`auth_key` 由 ucode 从 `mt5700d.config.ubus_auth_key` 注入（仅用于后端 ubus 对象认证）。
- **LuCI / rpcd 的唯一 RPC 传输是 ubus 对象 `mt5700d`**：不得恢复 8765 监听、`/proc/net/tcp` 端口预检或 `websocket_port`/`websocket_bind`/`websocket_allow_wan` 历史业务语义；旧 UCI 键只做无害兼容读取。`MT5700_TEST_RPC_PORT` 仅限 mock-modem e2e 测试开关，生产脚本/配置不得设置。
- **外部 WebSocket RPC 是独立附加服务（默认关闭）**：仅由 `ws_rpc_enabled` / `ws_rpc_port`（默认 `6767`）/ `ws_rpc_scope`（`local` 默认 / `lan`）控制，实现位于 `src/rust/src/ws_rpc.rs`，握手鉴权使用独立的 `websocket_auth_key`（与 ubus 认证 `ubus_auth_key` 解耦，默认空字符串表示不校验）；`dispatch_ws_call` 不得经过 ubus `auth_key` 校验，且须剥离调用方传入的 `auth_key`；`/ws` 握手必须保留可信 `Origin` 白名单检查（同主机且同源端口或命中 uhttpd `listen_http`/`listen_https` 端口列表及默认 `80`/`443`，拒绝 `null`、域名与 DNS 重绑定，无 `Origin` 的非浏览器客户端放行）。必须保持默认关闭、默认仅监听 `127.0.0.1`，且绑定/运行错误只记日志、不得影响 ubus 与 LuCI。二进制帧固定头（`msg_type` / `flags` / `rev`，10 字节大端）与 `Snapshot` / `Delta` / `Request` / `Response` 语义、有界队列背压与重同步行为属于对外协议，修改必须同步 `docs/ws-rpc-api.md`、`tests/ws-rpc-config-test.js` 与相关 Rust 测试；`ws_rpc` 不得复用 rpcd ucode 的 `nc`/临时文件桥。
- UCI 读取走 `uci.cursor()`（`get`/`get_all`），sysfs 枚举走 `fs.lsdir`/`fs.readlink`/`fs.readfile`；不要恢复 `uci show` 文本解析或 shell 枚举。
- `ucode-mod-ubus` / `ucode-mod-uci` 由 `luci-base` 传递依赖；不得在 Makefile 里重新引入 `netcat`/busybox `nc` 依赖。
- 触及该文件必须过静态门禁，并在设备上执行 `ucode -c -s /usr/share/rpcd/ucode/mt5700.uc`（若设备 ucode 不支持 `-c`，至少 `ucode -s` 跑一次语法加载）。

### 系统库（非 Cargo 依赖）

- **当前不依赖任何 C 库。** UCI 由 `src/rust/src/system/uci.rs` 用纯 Rust 实现（语法、导出、增量文件、匿名段命名均对齐 libuci 的 `file.c` / `delta.c` / `list.c`），不链接 `libuci`，也不需要 `libclang`、CMake 或 SDK staging。
- 不要为了省事重新引入 `libuci-sys` 或手写 `extern "C"` 绑定：前者在 bindgen 阶段遇匿名 union 必然 panic，后者会让 Windows 与 CI 无法执行 uci 单测。
- 若将来确有必须使用的 C 系统库：只允许动态链接、禁止 vendor 后静态合并；必须先过许可证审计并确认 `LGPL-2.1-only` 之类的许可证与本项目 `GPL-3.0-only` 不冲突，且在 CI 上可构建、可测试。
- **UCI 提交禁止 `rename` 替换配置文件。** `flock` 挂在 inode 上，与真实 `uci` / LuCI 并发时若换 inode，锁留在旧文件上、写入落到新文件，互斥失效并可能互相吞掉改动。`system::uci::commit` / `filter_delta` 一律用 `filesystem::write_in_place` / `truncate_in_place` 在锁保护的原 inode 上读写；增量文件截断到 0 而不是删除。改这块必须跑 `concurrent_commits_keep_both_changes` 与 `commit_preserves_file_mode` 两个单测。

### Node.js 测试依赖

- `tests/mock-modem/package.json` 是独立测试工具，当前自身许可证为 `ISC`。
- `tests/mock-modem/package-lock.json` 锁定 `ws@8.23.2`，当前锁定元数据声明为 `MIT`；不得将其许可证与 mock-modem 自身的 ISC 混为一谈。
- npm 锁文件使用官方 `registry.npmjs.org` 地址并保留 integrity 校验。升级依赖时必须同步核对包版本、许可证字段、来源地址与完整性哈希。

### 复核命令

```sh
node tests/license-metadata-test.js
cd src/rust
cargo deny check licenses
cargo deny check sources
cargo deny check bans
cargo about generate about.hbs
```

新增或升级依赖后，必须审查完整报告；未知许可证或未知来源未解决前，不得合并或发布。

---

## 七、时间口径规则（插件时间源）

插件有且只有一套权威时间源：后端 `crate::nettime`（NTP 优先，取不到回退设备时钟）。**凡是「现在几点」的墙上时间判定或业务展示，都必须源自它**；浏览器时钟、裸 `SystemTime::now()` / `chrono::Utc::now()` 一律不得进入业务路径。本节与「Rust/Tokio 后端健康规则」同等强制，改后端时间逻辑或前端时间展示时逐条自查。

### 权威时间入口

| 用途 | 后端 / 前端入口 | 说明 |
| :--- | :--- | :--- |
| 后端墙上时间（唯一入口） | `crate::nettime::now()` | NTP 同步失败时回退设备时钟；`localtime` 只负责时区显示，不做计时 |
| 毫秒 / 秒 epoch | `nettime::now_ms()` / `nettime::now_ts()` | 需要传给前端时刻时用 `now_ms()` |
| 后端格式化时刻 | `nettime::now_string()` | 日志、URC 文本等后端自渲染场景 |
| 前端统一格式化出口 | `Mt5700d.serverClock(atMs[, withDate])` | **只格式化后端给的 epoch**，不是取当前时刻；无有效值显示「时间未知」，绝不回退浏览器时钟 |

### 三类时间的强制分流

| 类别 | 典型场景 | 必须用 | 禁止 |
| :--- | :--- | :--- | :--- |
| **墙上时间**（判定 + 展示） | 日志时间、通知时间、时段 / 锁频判定、按月清零、短信归档、图表横轴、命令历史、URC 上报时刻 | 后端 `nettime`；前端消费后端 `at_ms` 再交给 `serverClock` | 后端 `SystemTime::now()` / `Utc::now()` / `Local::now()`；前端 `new Date()` / `toLocaleTimeString()` / `getHours()` 取当前时刻 |
| **间隔测量** | AT 超时、节流、速率、凭证有效期 | 后端 `std::time::Instant`、前端 `performance.now()` | 用墙上时间算间隔（NTP 校正会跳变） |
| **纯技术用途** | 超时 deadline、TTL、去重键、文件名、熔断窗口 | `Date.now()`（前端）、`Instant`（后端） | 把这些值当作业务时间展示或推算依据 |

> [!IMPORTANT]
> `new Date(ms)` 用于**格式化后端给的 epoch**（如 `logs.js`、`serverClock`）是合规的；违规的是 `new Date()` **无参取当前时刻**并用于业务展示。两者不要混淆，也不要把合规用法一并「修掉」。

### 前后端时间传递（已落地机制）

- 后端 `at` RPC 应答注入 `"at_ms": nettime::now_ms()`；`raw_data` URC 上报事件同样注入 `at_ms`（协议向后兼容，老前端忽略即可）。
- 前端 `sendCommand` 把应答里的 `at_ms` 透传到结果对象；`parseRawData(text, atMs)` 把上报时刻传给 `parseRejInfo(line, atMs)`。
- **成功与失败应答一视同仁**：AT 报错时后端照样带 `at_ms`，前端失败分支不得丢弃，否则终端历史里失败条目只能显示「时间未知」。
- **批量与预取路径不得丢字段**：`sendBatch` 逐条透传 `at_ms`，status 页 `prefetchRound()` 的成功/失败两个分支都要把它存进预取表。只修逐条 `sendCommand` 是不够的 —— 批量才是 status 页取数主干，漏一处就会让趋势图横轴永远退化成「—1」「—2」占位。
- 所有前端业务时刻一律走 `Mt5700d.serverClock(atMs)`；后端没给时刻时显示占位，**不得用 `Date.now()` 兜底**。

### 禁止回退的反例（历史真实违规，已修复）

| 文件 | 曾经的违规写法 | 正确做法 |
| :--- | :--- | :--- |
| `view/mt5700d/network_status.js` | 趋势图采样点 `new Date()` 取当前时刻打横轴 | 用本轮信号查询应答的 `at_ms`（存于 `state.cell.at_ms`）格式化 |
| `view/mt5700d/terminal.js` | AT 历史条目 `new Date().toLocaleTimeString()` | 用 `res.at_ms` 经 `serverClock` 格式化 |
| `view/mt5700d/network_settings.js` | 网络拒绝卡片 `new Date(r.at).toLocaleTimeString()` | 用后端 epoch `r.at` 经 `serverClock` 格式化 |
| `mt5700d/parse.js` | `parseRejInfo` 内 `at: Date.now()` | 用传入的 `atMs`；未传则 `at: null`，由展示层显示占位 |

### 已知局限（不能只靠测试）

`nettime.rs` 的源码级守卫只匹配 `chrono::Utc::now(`、`chrono::Local`、`SystemTime::now()` 三种字面模式，**捕获不到 `use chrono::Utc;` 之后写 `Utc::now()` 的写法**。因此改动后端时间相关代码时，必须额外人工全目录扫描，不能因为测试通过就认定无绕过。

`serverClock` 用 `new Date(ms)` 做格式化，**时区取浏览器本地时区**：它解决的是「浏览器时钟偏差」，不解决「手机时区设错」。两端时区不一致时，同一 epoch 会显示成不同的钟点（与后端 `nettime::now_string()` 的设备时区文本可能差几个小时）。这属于展示层口径，排查跨时区问题时以 epoch 为准。

### 复核命令

```sh
node tests/server-time-test.js

# 前端业务时钟残留：应为空或仅剩注释（logs.js 的 new Date(ms) 是格式化后端 epoch，合规）
grep -rn 'new Date()\|toLocaleTimeString\|getHours()' htdocs/luci-static/resources/view/mt5700d/*.js

# 后端绕过时间源：应只有 nettime.rs / localtime.rs 内部命中
grep -rn 'SystemTime::now\|Utc::now\|Local::now' src/rust/src/*.rs | grep -v -E 'nettime.rs|localtime.rs'
```

改动 `parse.js` / `rpc.js` 的时间传递链后，确认 `server-time-test.js`、`usage-source-test.js`、`static-check.js` 全绿；后端另按第五章跑 `cargo test` 与 clippy。
