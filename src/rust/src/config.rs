// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 配置读取（Debian 独立版）：从 `/etc/mt5700/config.json` 的扁平键值读取。
//!
//! 键名与 LuCI 页面（以及 main 分支的 UCI `mt5700d.config` 段）约定完全一致，
//! 因此下面的解析逻辑与 main 保持一致，只在 `load_config` 的取值入口换成
//! [`crate::configstore`]。main 分支通过 `system::uci` 读 `/etc/config/mt5700d`；
//! Debian 没有 UCI，配置落在 JSON（键值一律字符串）。

use crate::{configstore, log_info, log_warn};
use crate::logcat::Category;
use crate::logger::{self, Level};
use std::collections::HashMap;
use std::time::Duration;

pub const AUTO_SERIAL_PORT: &str = "auto";

/// 常见 PCUI 口编号偏好，**仅用于同优先级时的排序**，不是事实判断。
///
/// MT5700M-CN 在典型内核/驱动下把 PCUI 枚举为 ttyUSB1，但枚举顺序取决于
/// USB 接口描述符与 option 驱动绑定顺序，会随内核与固件版本变化。
/// 真正的判定依据是 sysfs 的接口名（见 serialdetect::port_rank），
/// 只有在拿不到该信息时才会用到这个编号偏好。
/// 另有一个更隐蔽的风险：若某机型上 ttyUSB1 恰是 GPS 口且其数据里出现整行 OK，
/// 硬编码编号会把它排到最前；按接口名打分可避免。
pub const PREFERRED_AT_PORT: &str = "/dev/ttyUSB1";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BandLock {
    /// Type: 0=解锁 1=频点 2=小区 3=频段
    pub type_: i64,
    pub bands: String,
    pub arfcns: String,
    pub scs_types: String,
    pub pcis: String,
}

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub host: String,
    pub port: u16,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct SerialConfig {
    pub port: String,
    pub baudrate: u32,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct AtConfig {
    /// 连接方式："NETWORK" 或 "SERIAL"（非 NETWORK 一律回落 SERIAL）
    pub type_: String,
    pub network: NetworkConfig,
    pub serial: SerialConfig,
    /// 模组连上后是否确保自动拨号开启（默认 true）。
    /// 关闭后模组不会向 USB 网口下发 DHCP，接口将拿不到 IP。
    pub autodial_enable: bool,
    /// 自动拨号方式：1=USB网络接口，2=转网口模式
    pub autodial_mode: i64,
}

#[derive(Debug, Clone)]
pub struct NotifyTypes {
    pub sms: bool,
    pub call: bool,
    pub memory_full: bool,
    pub signal: bool,
}

/// 定时推送间隔的默认值（分钟）：到点主动推一次「当前实际情况」。
///
/// 10 分钟的由来：定时推送是**主动推送当前状态**，不是等事件来了才发，
/// 太密就成了噪音；10 分钟既能及时反映信号与存储的变化，又不至于让人想关掉。
pub const DEFAULT_NOTIFY_TIMER_INTERVAL_MIN: u64 = 10;
/// 定时推送间隔下限（1 分钟）：分钟粒度下的最小值。
pub const MIN_NOTIFY_TIMER_INTERVAL_MIN: u64 = 1;
/// 定时推送间隔上限（1440 分钟 = 24 小时）。
pub const MAX_NOTIFY_TIMER_INTERVAL_MIN: u64 = 1440;
/// 旧键 `notify_interval` 的**出厂默认值**（秒）。
///
/// 迁移时要单独认它：包内 `root/etc/config` 原本就写死 60，所以实机上看到
/// `notify_interval='60'` 绝大多数是「用户从没改过」，而不是「用户刻意选了
/// 60 秒」。若一律按公式换算成 1 分钟，升级后每台设备都会每分钟推一条
/// （每天 1440 条）—— 远超 QQ 主动消息频控，等于把语义升级变成推送轰炸。
pub const LEGACY_DEFAULT_NOTIFY_INTERVAL_SECS: u64 = 60;

/// 旧键 `notify_interval`（合并窗口秒数）迁移：秒 → 分钟，向上取整。
///
/// 单独成函数是为了让「60 秒 → 1 分钟」「1 秒 → 1 分钟」「超大值 → 24 小时封顶」
/// 这些边界在单测里能被直接钉住，而不是散落在读取逻辑里靠人脑推演。
///
/// 注意：这个函数只在「旧值不是出厂默认值」时才被调用（见 `timer_interval_from`）。
#[allow(clippy::manual_div_ceil)] // 见 pdu.rs 同款说明：div_ceil 稳定于 Rust 1.73，老 OpenWrt 工具链会编译失败
pub fn secs_to_timer_minutes(secs: u64) -> u64 {
    secs.div_ceil(60)
        .clamp(MIN_NOTIFY_TIMER_INTERVAL_MIN, MAX_NOTIFY_TIMER_INTERVAL_MIN)
}

// ---------------------------------------------------------------------------
// 定时轮询推送（信号采样）
//
// 为什么需要它：本模组（TDTECH/Fibocom 系）不会主动上报 ^HCSQ / ^CERSSI，
// 实机 1200 条 AT 记录里自发信号上报为 0 条，`Dispatcher::handle_signal`
// 因而永远不会被调用，「信号变化通知」开关实际处于失效状态。
// 这里由后端在**用户指定的时段**内自己轮询，让该开关真正生效；
// 时段外完全不发 AT，避免无意义的串口占用与推送打扰。
// ---------------------------------------------------------------------------

/// 轮询间隔默认值（秒）。
pub const DEFAULT_NOTIFY_POLL_INTERVAL_SECS: u64 = 300;
/// 轮询间隔下限（30 秒）：再密就是拿串口和推送配额开玩笑。
pub const MIN_NOTIFY_POLL_INTERVAL_SECS: u64 = 30;
/// 轮询间隔上限（1 小时）。
pub const MAX_NOTIFY_POLL_INTERVAL_SECS: u64 = 3600;
/// 时段默认起点/终点（全天）。
pub const DEFAULT_NOTIFY_POLL_START: &str = "00:00";
pub const DEFAULT_NOTIFY_POLL_END: &str = "23:59";
/// 「仅变化时推送」模式下触发推送的最小 RSRP 变化量（dB）。
///
/// 不复用 URC 路径 1 dB 的阈值：那是为「模组主动上报的即时变化」设计的，
/// 用于分钟级轮询时任何一次读数抖动都会越过 1 dB，等于每次轮询都推。
/// 3 dB 在 RSRP 上已是一档明显的信号质量变化，既能反映真实变化又不打扰。
pub const DEFAULT_SIGNAL_DELTA_DB: f64 = 3.0;
/// 变化阈值允许的范围（dB）。下限 1 = 任何一档变化都推；上限 30 = 只推剧烈变化。
pub const MIN_NOTIFY_POLL_DELTA_DB: i64 = 1;
pub const MAX_NOTIFY_POLL_DELTA_DB: i64 = 30;

// ---------------------------------------------------------------------------
// 推送频率限制（防刷屏）
//
// 为什么需要它：信号类通知（网络切换提醒 / 信号变动 / 巡检报告）靠「制式变了、
// 或 RSRP 变化够大」触发，而驻网制式在临界位置会**反复横跳** —— LTE ↔ NR 来回
// 切，每一轮巡检都判定为「变了」，于是巡检间隔有多短就推多密（把间隔调到分钟级
// 时，实测一分钟内能堆出好几条）。这类通知的价值在于「变化发生了」这件事本身，
// 同一小时内重复推第 N 条不带新信息，只是把 QQ 频道刷爆、把配额吃掉。
//
// 因此这里给同类通知两次推送之间加一个**最小间隔**：间隔内的重复通知不发，
// 且**不刷新基线** —— 上次推送时的 RSRP/制式一直是比较基准，所以间隔一到，
// 累计变化仍会立刻被判定出来，限频不会把真正的持续劣化压没了。
// ---------------------------------------------------------------------------

/// 信号类通知最小间隔的默认值（**分钟**）：默认一小时内最多一条。
pub const DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN: u64 = 60;
/// 信号类通知最小间隔的上限（10080 分钟 = 7 天）：留出「一周一条」的余量，
/// 再大就只能是误填（例如把「小时」当成了分钟），按上限夹住而不是照收。
pub const MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN: u64 = 10080;

/// QQ 通道节流的默认条数（**条/分钟**）：换算成「每条至少间隔 6 秒」。
///
/// 官方主动消息频控是群 30~60 条/分钟、单关系 20 条/分钟，撞线后平台直接拒收，
/// 用户看到的是「莫名少了若干条推送」。10 条/分钟把节奏压到平台线以下，
/// 又留出了「多条短信同时到达」的空间 —— 这里是**顺延发送**，不是丢弃。
pub const DEFAULT_QQ_MAX_PER_MIN: u64 = 10;
/// QQ 通道节流的条数上限（60 条/分钟 = 每条至少间隔 1 秒）。
pub const MAX_QQ_MAX_PER_MIN: u64 = 60;

// ---------------------------------------------------------------------------
// 每种推送类型独立的「频率限制 + 推送时段」策略
//
// 背景：历史上只有信号类有最小间隔（生产者侧 signal_min_interval），只有信号
// 巡检有时段（notify_poll_*）。短信/来电/存储满三类既不限频也不分时段，且信号
// 的时段只约束巡检采样，URC 上报与定时推送仍会在深夜打扰用户。
//
// 这里给四类事件各自一套独立配置，在**推送执行层**（notify.rs 的 Notifier）
// 统一裁决，每类各有一份频率状态与延迟队列，互不干扰：
//   - 频率：同类两条之间的最小间隔，间隔内的重复被抑制（不刷新基线）；
//   - 时段：仅在该时段内投递，支持跨零点；窗外按 defer（延后到窗口开启）/ drop
//     （直接丢弃）处理。延迟队列按事件类型去重，同一类只保留最新一条，避免
//     窗口开启时补发一堆陈旧消息。
//
// 默认策略刻意保持「与改造前行为一致」：四类频率限制全关、时段限制全关。
// 信号类真正的频率控制仍是生产者侧的 signal_min_interval（它有「不刷新基线、
// 累计变化到点补推」的精细语义），此处不重复夹一道，用户可按需另行开启。
// ---------------------------------------------------------------------------

/// 非允许时段的处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutOfWindowAction {
    /// 延迟到下一个允许时段的起点再发（同一类型只保留最新一条）。
    Defer,
    /// 直接丢弃窗外事件。
    Drop,
}

impl OutOfWindowAction {
    /// 解析 UCI 值；非法/未知字符串回落 `default`（各类默认策略不同）。
    fn parse_with_default(s: &str, default: OutOfWindowAction) -> OutOfWindowAction {
        if s.eq_ignore_ascii_case("drop") { OutOfWindowAction::Drop }
        else if s.eq_ignore_ascii_case("defer") { OutOfWindowAction::Defer }
        else { default }
    }
    pub fn as_str(self) -> &'static str {
        match self { OutOfWindowAction::Defer => "defer", OutOfWindowAction::Drop => "drop" }
    }
}

/// 企业微信 webhook 消息格式（UCI `wechat_msg_format`）。
///
/// 默认 `Text` 保持升级前行为不变。企业微信文档（path/99110）支持：
/// - `markdown`：标题/加粗/链接/引用/三种字体颜色（`info`/`comment`/`warning`），兼容旧客户端；
/// - `markdown_v2`：额外支持表格/列表/图片/代码块，但不支持颜色与 @，旧客户端显示纯文本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WechatMsgFormat {
    Text,
    Markdown,
    MarkdownV2,
}

impl WechatMsgFormat {
    /// 解析 UCI 值；未知值回落 `Text`（保持兼容），大小写不敏感。
    pub fn from_uci(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "markdown" | "md" => WechatMsgFormat::Markdown,
            "markdown_v2" | "markdown-v2" | "md_v2" | "mdv2" | "v2" => WechatMsgFormat::MarkdownV2,
            _ => WechatMsgFormat::Text,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WechatMsgFormat::Text => "text",
            WechatMsgFormat::Markdown => "markdown",
            WechatMsgFormat::MarkdownV2 => "markdown_v2",
        }
    }
}

/// 单种推送类型的门控配置（频率 + 时段），四类各一份、互不共享状态。
#[derive(Debug, Clone)]
pub struct TypePushLimit {
    /// 是否启用该类频率限制（默认关，保持既有实时行为）。
    pub rate_enabled: bool,
    /// 该类最小推送间隔（分钟），0 = 不限频。上限 10080（7 天）。
    pub min_interval: Duration,
    /// 是否启用该类推送时段限制（默认关）。
    pub window_enabled: bool,
    /// 允许时段起点 HH:MM（含）。
    pub window_start: String,
    /// 允许时段终点 HH:MM（含）；小于起点表示跨零点，相等表示全天。
    pub window_end: String,
    /// 窗外策略：延迟（defer）/ 丢弃（drop）。默认按类型区分：
    /// 短信/来电 defer，信号/存储满 drop（只推送当前时段的消息）。
    pub out_of_window: OutOfWindowAction,
}

impl Default for TypePushLimit {
    fn default() -> Self {
        TypePushLimit {
            rate_enabled: false,
            min_interval: Duration::from_secs(DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60),
            window_enabled: false,
            window_start: DEFAULT_NOTIFY_POLL_START.into(),
            window_end: DEFAULT_NOTIFY_POLL_END.into(),
            out_of_window: OutOfWindowAction::Defer,
        }
    }
}

/// 四类推送的门控配置，索引顺序与 `NotifyKind::{Sms,Call,MemoryFull,Signal}` 一致。
pub type NotifyLimits = [TypePushLimit; 4];

/// 定时轮询推送配置。
#[derive(Debug, Clone)]
pub struct PollConfig {
    /// 是否启用定时轮询推送（总开关关闭时同样不轮询）。
    pub enabled: bool,
    /// 时段起点 `HH:MM`（含）。
    pub start: String,
    /// 时段终点 `HH:MM`（含，闭区间）；小于起点表示**跨零点**（如 22:00-06:00）。
    pub end: String,
    /// 轮询间隔。
    pub interval: Duration,
    /// true = 每次轮询都推送当前信号状态；false = 仅在信号显著变化时推送。
    pub always: bool,
    /// 「仅变化时推送」模式下的最小变化量（dB）。
    pub delta: f64,
}

impl Default for PollConfig {
    fn default() -> Self {
        PollConfig {
            enabled: true,
            start: DEFAULT_NOTIFY_POLL_START.into(),
            end: DEFAULT_NOTIFY_POLL_END.into(),
            interval: Duration::from_secs(DEFAULT_NOTIFY_POLL_INTERVAL_SECS),
            always: false,
            delta: DEFAULT_SIGNAL_DELTA_DB,
        }
    }
}

/// 判断某个「当天分钟数」（0..=1439）是否落在 `[start, end]` 时段内。
///
/// 区间取**闭区间**（两端都算在时段内），因为用户写「18:00」想表达的是
/// 「到 18:00 为止」，半开区间会让 18:00:00~18:00:59 这段落在窗外，
/// 更关键的是默认全天时段 `00:00-23:59` 会漏掉当天最后一分钟。
///
/// - `start < end`：普通时段，直接区间比较；
/// - `start > end`：跨零点时段（如 22:00-06:00），落在 `[start, 1439] ∪ [0, end]`；
/// - `start == end`：按「全天」处理（否则会变成只命中一分钟，用户会以为坏了）；
/// - 任一时间格式非法：按「全天」处理并交由调用方记录一次告警，避免因笔误彻底静默。
pub fn in_poll_window(start: &str, end: &str, minute_of_day: i64) -> bool {
    let (s, e) = match (
        crate::schedconfig::parse_hhmm(start),
        crate::schedconfig::parse_hhmm(end),
    ) {
        (Some(s), Some(e)) => (s, e),
        _ => return true,
    };
    if s == e {
        return true;
    }
    if s < e {
        minute_of_day >= s && minute_of_day <= e
    } else {
        minute_of_day >= s || minute_of_day <= e
    }
}

/// 时段字符串是否合法（供配置校验与单测使用）。
pub fn valid_hhmm(v: &str) -> bool {
    crate::schedconfig::parse_hhmm(v).is_some()
}

// ---------------------------------------------------------------------------
// 自定义推送文案模板
//
// 采用「UCI 存单行文本 + 反斜杠转义换行」的约定：UCI 的 option 值是单行的，
// 无法直接存多行文本，因此模板里的换行统一写成 `\n`（两个字符），由本模块在
// 读取时还原为真实换行。LuCI 页面在保存时把真实换行转回 `\n`，来回一趟无损。
//
// 可用占位符（渲染时替换，未识别的占位符原样保留）：
//   {sender}  发送者（短信为号码/名称；来电与信号为内部来源标识）
//   {content} 事件正文（短信内容、来电的号码与状态、信号的完整明细）
//   {time}    本条消息的推送时刻（本地时间 %Y-%m-%d %H:%M:%S）
//   {kind}    事件类型中文名（新短信 / 来电 / 信号变化 / 存储空间已满）
//   {count}   本条消息合并的事件条数（单条为 1）
// ---------------------------------------------------------------------------

/// 全局前缀的默认值：所有推送消息统一只带这一种前缀。
///
/// v1.28.0 起各事件模板**不再自带**任何装饰性前缀（旧默认值里的
/// 「喵呜～……」句全部移除），前缀统一在这里配置：时间 + 条数。
pub const DEFAULT_TPL_PREFIX: &str = "{time} {count}";
/// 单条短信通知的默认文案（首行是标题，供 QQ Markdown 渲染为二级标题）。
pub const DEFAULT_TPL_SMS: &str = "新短信\n发送者：{sender}\n内容：{content}";
/// 来电通知的默认文案（content 本身是「时间/号码/状态」多行结构）。
pub const DEFAULT_TPL_CALL: &str = "来电\n{content}";
/// 短信存储满通知的默认文案（标题 + 后果说明）。
pub const DEFAULT_TPL_MEMORY: &str = "短信存储空间已满\n后果：清理前可能收不到新短信";
/// 信号变化通知的默认文案（正文由后端组装，模板默认直接透出）。
pub const DEFAULT_TPL_SIGNAL: &str = "{content}";
/// QQ 富文本短信卡片的默认模板（仅 QQ Markdown 形态生效）。
///
/// 企业微信与 QQ 纯文本仍使用 [DEFAULT_TPL_SMS]；本模板只决定 QQ
/// 富文本下短信长什么样。占位符与通用模板一致。分隔线用空行包裹的
/// `---`：CommonMark 里紧随段落的 `---` 会被当作 setext 二级标题下划线，
/// 空行才能保证它是水平分割线。页脚用斜体（QQ Markdown 不支持 HTML 标签，
/// 参考样式里的 `<sub>` 会原样显示成标签文本）。
pub const DEFAULT_QQ_SMS_MD: &str = "## 喵呜～收到新短信啦\n有新的消息送到喵，快来看看是谁给你寄来了信笺。\n**发送者：** `{sender}`\n**接收时间：** `{time}`\n**消息序号：** `{count}`\n\n---\n\n### 信笺内容\n\n{content}\n\n---\n\n*本喵已经把信笺整理好啦，记得及时查收喵。*";

#[derive(Debug, Clone)]
pub struct NotifyTemplates {
    /// 全局前缀：附加在每条推送消息（含测试消息）的最前面，留空则不添加。
    pub prefix: String,
    /// 新短信文案模板。
    pub sms: String,
    /// 来电文案模板。
    pub call: String,
    /// 短信存储满文案模板。
    pub memory_full: String,
    /// 信号变化文案模板。
    pub signal: String,
    /// QQ 富文本短信卡片模板（仅 QQ Markdown 形态生效；空或 `{body}` = 用通用转换）。
    pub qq_sms_md: String,
}

impl Default for NotifyTemplates {
    fn default() -> Self {
        NotifyTemplates {
            prefix: DEFAULT_TPL_PREFIX.into(),
            sms: DEFAULT_TPL_SMS.into(),
            call: DEFAULT_TPL_CALL.into(),
            memory_full: DEFAULT_TPL_MEMORY.into(),
            signal: DEFAULT_TPL_SIGNAL.into(),
            qq_sms_md: DEFAULT_QQ_SMS_MD.into(),
        }
    }
}

/// 模板值的转义还原：把 `\n` / `\t` / `\r` / `\\` 还原为真实字符。
/// 其它反斜杠序列原样保留（避免把用户写的正则或路径吃掉）。
///
/// 反方向的转义（真实换行 → `\n`）由写配置的一方负责：LuCI 页面在保存前
/// 完成转换，后端只读不写，因此这里不提供 Rust 侧的 `escape` 实现。
pub fn unescape_template(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct NotificationConfig {
    /// 自动推送总开关。关闭时事件不再推送（仅保留本地通知日志），
    /// 便于用户在不改动分类开关的前提下整体静音。
    pub enabled: bool,
    /// 企业微信推送开关（独立于 QQ，默认关闭）。
    /// 与 `wechat_webhook` 是「AND」关系：开关关闭或地址为空都不发。
    pub wechat_enabled: bool,
    pub wechat_webhook: String,
    /// 企业微信消息格式（text / markdown / markdown_v2），默认 text 保持兼容。
    pub wechat_msg_format: WechatMsgFormat,
    pub log_file: String,
    /// 通知日志文件的大小上限（字节）。
    ///
    /// 默认见 [`crate::ringlog::DEFAULT_MAX_LOG_FILE_BYTES`]：写入前先按行边界裁剪，
    /// 保证 `/tmp`（tmpfs，占内存）不会被长期运行的通知日志吃满。
    pub log_file_max_bytes: u64,
    pub types: NotifyTypes,
    /// QQ 机器人（官方 API v2）推送配置；AppSecret 建议走环境变量 QQ_BOT_APP_SECRET。
    pub qq: QqNotifyConfig,
    /// 定时推送间隔：每隔这么久主动推一次「当前实际情况」（信号读数 + 存储状态）。
    /// 与 `poll`（信号巡检）是两条独立的周期线，互不覆盖。
    pub timer_interval: Duration,
    /// 定时轮询推送（信号采样）。
    pub poll: PollConfig,
    /// 信号类通知（网络切换提醒 / 信号变动 / 巡检报告）两次推送之间的最小间隔。
    /// [`Duration::ZERO`] 表示不限频（用户显式关掉这层保护）。
    ///
    /// 只管**事件驱动**的信号通知：短信与来电不受影响（始终实时直发），
    /// 「定时推送」（[`NotificationConfig::timer_interval`]）也不受影响 ——
    /// 那条节奏是用户自己定的，再被这一层夹一道就变成两个开关互相遮蔽。
    pub signal_min_interval: Duration,
    /// 每种推送类型独立的频率/时段门控（四类各一份，见 [`TypePushLimit`]）。
    pub limits: NotifyLimits,
    /// 自定义推送文案模板。
    pub templates: NotifyTemplates,
}

#[derive(Debug, Clone)]
pub struct QqNotifyConfig {
    /// QQ 推送总开关（独立于企业微信，**默认关闭**；凭据不全时同样不发）。
    pub enabled: bool,
    pub app_id: String,
    pub app_secret: String,
    /// "group" | "c2c" | "channel" | "bind"（bind=启动后自动抓取 openid 并写回 UCI）
    pub target_type: String,
    pub target_id: String,
    /// 绑定模式下的用户 QQ 号（仅作展示标签，事件里拿不到 QQ 号）
    pub bind_qq: String,
    /// 消息格式："auto"（默认，Markdown 优先失败回落纯文本）/
    /// "markdown"（只发富文本）/ "text"（只发纯文本）。
    pub msg_format: String,
    /// 是否在富文本消息上附内嵌键盘（「打开管理页」跳转按钮）。
    pub keyboard_enabled: bool,
    /// 键盘跳转地址；留空时后端从 `network.lan.ipaddr` 推导。
    pub keyboard_url: String,
    /// 是否在启动时自动配置 QQ 自定义菜单（C2C 场景）。
    pub menu_enabled: bool,
    /// 通道级节流：每分钟最多投递这么多条，超出的**顺延**发送而不是丢弃。
    /// 0 = 不节流。默认值与依据见 [`DEFAULT_QQ_MAX_PER_MIN`]。
    pub max_per_minute: u64,
}

/// 外部 WebSocket RPC 服务的默认端口（供外部服务与插件接入；默认关闭）。
pub const DEFAULT_WS_RPC_PORT: u16 = 6767;
/// 外部 WebSocket RPC 服务允许的端口范围（1~65535）。
pub const MIN_WS_RPC_PORT: u16 = 1;
pub const MAX_WS_RPC_PORT: u16 = 65535;

/// 外部 WebSocket RPC 的监听范围。
///
/// - `local`：仅监听 `127.0.0.1`（默认，只允许本机服务/插件连接）；
/// - `lan`：监听 `0.0.0.0`（局域网可访问；仍需系统防火墙放行）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsRpcScope {
    Local,
    Lan,
}

impl WsRpcScope {
    /// 解析 UCI 值；未知/空值一律回落 `local`（最小暴露面）。
    pub fn from_uci(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lan" | "all" | "any" | "0.0.0.0" => WsRpcScope::Lan,
            _ => WsRpcScope::Local,
        }
    }

    /// 判断 UCI 原始值是否为已知合法取值（含 `lan` 的别名，避免误报回退日志）。
    pub fn is_known_uci(raw: &str) -> bool {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "local" | "lan" | "all" | "any" | "0.0.0.0"
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WsRpcScope::Local => "local",
            WsRpcScope::Lan => "lan",
        }
    }

    /// 绑定的 IPv4 地址：本机回环或全部网卡。
    pub fn bind_addr(self) -> &'static str {
        match self {
            WsRpcScope::Local => "127.0.0.1",
            WsRpcScope::Lan => "0.0.0.0",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WebSocketConfig {
    /// 外部 WebSocket RPC 服务总开关（UCI `ws_rpc_enabled`，默认关闭）。
    /// 与 LuCI 内部 ubus 传输相互独立：关闭不影响任何 LuCI 功能。
    pub enabled: bool,
    /// 监听端口（UCI `ws_rpc_port`，默认 6767，非法值回落默认）。
    pub port: u16,
    /// 监听范围（UCI `ws_rpc_scope`：local / lan）。
    pub scope: WsRpcScope,
    /// 外部 WebSocket 握手认证令牌（UCI `websocket_auth_key`，默认空字符串）。
    /// 仅用于 `ws://` 连接鉴权，与后端 ubus 对象的 `ubus_auth_key` 完全独立；
    /// 留空表示不校验外部连接（`lan` 监听时启动日志会告警）。
    pub auth_key: String,
    /// 一次 ^CELLSCAN 允许跑多久；读 UCI cellscan_timeout，下限 10s，默认 180s
    pub scan_timeout: Duration,
}

/// 独立 WebUI 的 HTTP 服务配置（Debian 分支新增）。
#[derive(Debug, Clone)]
pub struct HttpConfig {
    /// HTTP API + WebUI 监听端口，默认 9000
    pub port: u16,
    /// 监听地址，默认 0.0.0.0（开箱即用：浏览器直访 http://<设备IP>:9000）
    pub bind: String,
    /// 静态 WebUI 根目录；留空用 [`DEFAULT_WEB_ROOT`]
    pub web_root: String,
    /// 访问密钥；为空表示不启用认证
    pub auth_key: String,
}

/// WebUI 静态根目录默认值（发行包安装到 /usr/share/mt5700/webui）。
pub const DEFAULT_WEB_ROOT: &str = "/usr/share/mt5700/webui";

#[derive(Debug, Clone)]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub check_interval: Duration,
    pub no_service_limit: Duration,
    pub unlock_lte: bool,
    pub unlock_nr: bool,
    pub toggle_airplane: bool,

    pub night_enabled: bool,
    pub night_start: String,
    pub night_end: String,
    pub night_lte: BandLock,
    pub night_nr: BandLock,

    pub day_enabled: bool,
    pub day_lte: BandLock,
    pub day_nr: BandLock,
}

/// 插件日志文件的落盘配置。
///
/// 业务类日志（AT/短信/拨号/信号…）不再进 syslog，改由这个文件承载，
/// 因此它必须有界：默认落在 `/tmp`（tmpfs），达到上限后按行边界裁掉最旧的一半。
/// 分流规则本身（哪些类别进文件、哪些进 syslog）是代码里的策略表，
/// 见 [`crate::logcat`]，不做成可配置项 —— 让用户能把业务日志重新灌回 syslog
/// 就等于把这次改造关掉。
#[derive(Debug, Clone)]
pub struct LogConfig {
    /// 是否把业务类日志写入插件文件。关掉后业务日志只留内存环形缓冲。
    pub plugin_file_enabled: bool,
    /// 插件日志文件路径；留空用 [`crate::logger::DEFAULT_PLUGIN_LOG_PATH`]。
    pub plugin_file: String,
    /// 插件日志文件大小上限（字节），小于 4096 视为非法并回落默认。
    pub plugin_file_max_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub enabled: bool,
    pub at: AtConfig,
    pub notification: NotificationConfig,
    /// 日志落盘策略（业务类日志写哪个文件、上限多大）。
    ///
    /// 与 `notification.log_file` 是**两个不同的文件**：那个只装通知记录
    /// （短信/来电/信号推送的留痕），这个装全部业务类运行痕迹
    /// （AT 收发、拨号对账、接口拉起…）。分开放是因为两者的读者与清理时机都不同。
    pub log: LogConfig,
    /// LuCI 内部 ubus RPC 的额外认证密钥（UCI `ubus_auth_key`，默认空字符串）。
    ///
    /// 由 rpcd ucode 从同一 UCI 键读取并注入 `mt5700d` ubus 调用参数；
    /// 与外部 WebSocket RPC 的 `websocket_auth_key` 完全独立（互不复用、互不回退）。
    /// 留空表示不校验额外密钥；ubusd 访问权限与 rpcd 会话/ACL 仍然生效。
    pub ubus_auth_key: String,
    pub websocket: WebSocketConfig,
    /// 独立 WebUI 的 HTTP 服务（Debian 分支保留，main 分支没有这一段）
    pub http: HttpConfig,
    pub schedule: ScheduleConfig,
    /// 使用量统计的自动清零日：**每月几号**（默认 1 号，范围 1~31）。
    ///
    /// 放在 UCI 而不是使用量状态文件里：状态文件在「持久化关」时重启即失，
    /// 设置跟着一起丢会让用户每次重启后都要重填。
    /// 日历语义（大小月 / 闰年 / 跨年）见 [`crate::monthly`]。
    pub usage_reset_day: u32,
    /// 使用量统计来源：`netdev`（WAN 物理网卡，默认）/ `modem`（模组 AT^DSFLOWQRY）。
    ///
    /// 与清零日同样放 UCI：状态文件在「持久化关」时重启即失，
    /// 用户选择的来源不能跟着一起丢。
    pub usage_source: String,
    /// 短信默认存储区（SM / ME），启动时兜底应用；界面「保存存储位置」也会写回。
    pub sms_storage: String,
}

/// 短信默认存储区：SM=SIM 卡（40 槽位级）、ME=模组 FLASH（300 槽位级）。
///
/// 默认 ME 的理由：SM 槽位少（实测 40），长短信（5 片）几条就满，
/// 满了之后模组会把后续分片溢出到另一个存储区、把一条短信拆成两截；
/// ME 300 槽位按日常量级够用一个多月。模组 CPMS 选择虽掉电保存，
/// 但换卡 / 刷固件 / 模组复位后会回 SM，所以启动时按本配置兜底重放
/// （见 `SmsService::apply_default_storage`）。
pub const DEFAULT_SMS_STORAGE: &str = "ME";

pub fn default_config() -> Config {
    Config {
        enabled: true,
        at: AtConfig {
            // 默认 PCUI 串口优先（与 UCI 默认配置一致）
            type_: "SERIAL".into(),
            network: NetworkConfig {
                host: "192.168.8.1".into(),
                port: 20249,
                timeout: Duration::from_secs(10),
            },
            serial: SerialConfig {
                port: PREFERRED_AT_PORT.into(),
                baudrate: 115200,
                timeout: Duration::from_secs(10),
            },
            // 自动拨号默认开启：模组不拨号则 USB 网口不会有 DHCP，接口拿不到 IP
            autodial_enable: true,
            autodial_mode: 1,
        },
        notification: NotificationConfig {
            enabled: true,
            wechat_enabled: false,
            wechat_webhook: String::new(),
            wechat_msg_format: WechatMsgFormat::Text,
            log_file: String::new(),
            log_file_max_bytes: crate::ringlog::DEFAULT_MAX_LOG_FILE_BYTES,
            types: NotifyTypes {
                sms: true,
                call: true,
                memory_full: true,
                signal: true,
            },
            qq: QqNotifyConfig {
                enabled: false,
                app_id: String::new(),
                app_secret: String::new(),
                target_type: "group".into(),
                target_id: String::new(),
                bind_qq: String::new(),
                msg_format: "auto".into(),
                keyboard_enabled: false,
                keyboard_url: String::new(),
                menu_enabled: false,
                max_per_minute: DEFAULT_QQ_MAX_PER_MIN,
            },
            timer_interval: Duration::from_secs(DEFAULT_NOTIFY_TIMER_INTERVAL_MIN * 60),
            poll: PollConfig::default(),
            signal_min_interval: Duration::from_secs(DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60),
            limits: [
                default_limit_for("notify_limit_sms"),
                default_limit_for("notify_limit_call"),
                default_limit_for("notify_limit_memory"),
                default_limit_for("notify_limit_signal"),
            ],
            templates: NotifyTemplates::default(),
        },
        log: LogConfig {
            plugin_file_enabled: true,
            // 留空 = 用 logger::DEFAULT_PLUGIN_LOG_PATH；这样改默认路径只需改一处
            plugin_file: String::new(),
            plugin_file_max_bytes: crate::logger::DEFAULT_PLUGIN_LOG_BYTES,
        },
        ubus_auth_key: String::new(),
        websocket: WebSocketConfig {
            enabled: false,
            port: DEFAULT_WS_RPC_PORT,
            scope: WsRpcScope::Local,
            auth_key: String::new(),
            scan_timeout: Duration::from_secs(180),
        },
        http: HttpConfig {
            port: 9000,
            bind: "0.0.0.0".into(),
            web_root: String::new(),
            auth_key: String::new(),
        },
        schedule: ScheduleConfig {
            enabled: false,
            check_interval: Duration::from_secs(60),
            no_service_limit: Duration::from_secs(180),
            unlock_lte: true,
            unlock_nr: true,
            toggle_airplane: true,
            night_enabled: true,
            night_start: "22:00".into(),
            night_end: "06:00".into(),
            night_lte: BandLock { type_: 3, bands: String::new(), arfcns: String::new(), scs_types: String::new(), pcis: String::new() },
            night_nr: BandLock { type_: 3, bands: String::new(), arfcns: String::new(), scs_types: String::new(), pcis: String::new() },
            day_enabled: true,
            day_lte: BandLock { type_: 3, bands: String::new(), arfcns: String::new(), scs_types: String::new(), pcis: String::new() },
            day_nr: BandLock { type_: 3, bands: String::new(), arfcns: String::new(), scs_types: String::new(), pcis: String::new() },
        },
        usage_reset_day: crate::monthly::DEFAULT_RESET_DAY,
        usage_source: crate::usage::SOURCE_NETDEV.to_string(),
        sms_storage: DEFAULT_SMS_STORAGE.to_string(),
    }
}

/// 归一化存储区配置值：只认 SM / ME（不区分大小写），其余一律回落默认 ME。
/// 填错说明是误填，按默认走比把错误值下发给模组（必然被拒）更可预期。
pub fn normalize_sms_storage(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "SM" | "ME" => raw.trim().to_ascii_uppercase(),
        _ => DEFAULT_SMS_STORAGE.to_string(),
    }
}

pub struct UciReader(HashMap<String, String>);

impl UciReader {
    /// 从 JSON 配置存储的扁平键值映射构造。
    fn from_map(map: configstore::ConfigMap) -> UciReader {
        UciReader(map.into_iter().collect())
    }

    pub fn str(&self, key: &str, def: &str) -> String {
        match self.0.get(key) {
            Some(v) if !v.is_empty() => v.clone(),
            _ => def.to_string(),
        }
    }

    pub fn int(&self, key: &str, def: i64) -> i64 {
        if let Some(v) = self.0.get(key) {
            if let Ok(n) = v.trim().parse::<i64>() {
                return n;
            }
        }
        def
    }

    pub fn bool(&self, key: &str, def: bool) -> bool {
        let v = match self.0.get(key) {
            Some(v) => v,
            None => return def,
        };
        match v.trim() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => def,
        }
    }

    /// 秒为单位读取并夹到下限，避免忙循环。
    pub fn seconds(&self, key: &str, def: Duration, min: Duration) -> Duration {
        let d = Duration::from_secs(self.int(key, def.as_secs() as i64).max(0) as u64);
        if d < min {
            min
        } else {
            d
        }
    }

    fn band_lock(&self, prefix: &str) -> BandLock {
        BandLock {
            type_: self.int(&format!("{prefix}_type"), 3),
            bands: self.str(&format!("{prefix}_bands"), ""),
            arfcns: self.str(&format!("{prefix}_arfcns"), ""),
            scs_types: self.str(&format!("{prefix}_scs_types"), ""),
            pcis: self.str(&format!("{prefix}_pcis"), ""),
        }
    }
}

/// 读取环境变量（trim 后为空视为未设置）。
fn env_nonempty(key: &str) -> String {
    std::env::var(key).unwrap_or_default().trim().to_string()
}

/// 读取 Debian 独立版的 JSON 配置映射（`/etc/mt5700/config.json`）。
///
/// 键名与 main 分支 UCI `mt5700d.config` 段完全一致，值一律按字符串处理，
/// 因此下游解析代码（`values.str/int/bool/...`）无需区分存储介质。
/// 文件不存在视为空映射（全部走默认值），与「仅列出常用键，其余缺省」的
/// 配置样例语义一致。
pub async fn uci_values() -> Result<UciReader, String> {
    let map = configstore::read_map().await?;
    Ok(UciReader::from_map(map))
}

/// 解析定时推送间隔：UCI 以**分钟**为单位，内部换算成 [`Duration`]。
///
/// 单独成函数的理由：`load_config()` 自己会去调 `uci show`，单测无法注入值；
/// 而这里的规则（默认值、上下限夹取、旧键迁移）恰恰是最容易写错又最难在实机上
/// 逐个试的部分，必须能被单测直接覆盖。
///
/// 旧键 `notify_interval` 是「合并窗口秒数」，语义已废弃；**仅在未配置新键时**
/// 迁移一次，否则老设备升级后会静默退回默认值，用户会以为自己填过的频率丢了。
fn timer_interval_from(values: &UciReader) -> Duration {
    let raw = values.str("notify_timer_interval", "");
    let raw = raw.trim().to_string();
    let minutes = if raw.is_empty() {
        let legacy = values.int("notify_interval", 0);
        if legacy > 0 {
            if legacy as u64 == LEGACY_DEFAULT_NOTIFY_INTERVAL_SECS {
                // 出厂默认值：不是用户的选择，迁移到新的默认值而不是换算后的 1 分钟，
                // 否则每台升级的设备都会变成每分钟推一条。
                log_info!(
                    "旧配置 notify_interval={legacy}s 是出厂默认值，已迁移为 notify_timer_interval={} 分钟",
                    DEFAULT_NOTIFY_TIMER_INTERVAL_MIN
                );
                DEFAULT_NOTIFY_TIMER_INTERVAL_MIN
            } else {
                let migrated = secs_to_timer_minutes(legacy as u64);
                log_info!("旧配置 notify_interval={legacy}s 已迁移为 notify_timer_interval={migrated} 分钟");
                migrated
            }
        } else {
            DEFAULT_NOTIFY_TIMER_INTERVAL_MIN
        }
    } else {
        raw.parse::<u64>().unwrap_or_else(|_| {
            log_warn!("notify_timer_interval 不是数字（{raw}），已回落默认 {DEFAULT_NOTIFY_TIMER_INTERVAL_MIN} 分钟");
            DEFAULT_NOTIFY_TIMER_INTERVAL_MIN
        })
    };
    Duration::from_secs(minutes.clamp(MIN_NOTIFY_TIMER_INTERVAL_MIN, MAX_NOTIFY_TIMER_INTERVAL_MIN) * 60)
}

/// 解析「信号类通知最小间隔」：UCI `notify_signal_min_interval`（**分钟**）→ [`Duration`]。
///
/// 与 `timer_interval_from` 同构，但**没有**「0 → 夹到下限」这一步：这里的 0 是
/// 用户在界面上显式选择的「不限频」，把它当成没填而回落 60 分钟，等于用户的开关
/// 白点了。因此要区分三种来源：键缺失/空值 → 默认 60；`0` → 不限频；其余 → 夹取。
fn signal_min_interval_from(values: &UciReader) -> Duration {
    let raw = values.str("notify_signal_min_interval", "").trim().to_string();
    let minutes = if raw.is_empty() {
        DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN
    } else {
        match raw.parse::<i64>() {
            Ok(n) if n < 0 => {
                log_warn!(
                    "notify_signal_min_interval 是负数（{raw}），已回落默认 {DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN} 分钟"
                );
                DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN
            }
            Ok(n) => n as u64,
            Err(_) => {
                log_warn!(
                    "notify_signal_min_interval 不是数字（{raw}），已回落默认 {DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN} 分钟"
                );
                DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN
            }
        }
    };
    Duration::from_secs(minutes.min(MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN) * 60)
}

/// 各类事件的默认门控：在 [`TypePushLimit::default`]（全关）基础上按类型区分
/// 窗外默认策略——信号/存储满是非实时事件，默认 **drop**：开启时段后只推送
/// 当前时段内产生的消息，不补发陈旧事件；短信/来电是实时事件，保持 defer
/// 默认，行为不受影响（时段开关本身仍默认关闭，升级后行为不变）。
fn default_limit_for(prefix: &str) -> TypePushLimit {
    let mut d = TypePushLimit::default();
    if prefix.ends_with("_memory") || prefix.ends_with("_signal") {
        d.out_of_window = OutOfWindowAction::Drop;
    }
    d
}

/// 解析某一类推送的独立门控配置。
///
/// `prefix` 形如 `notify_limit_sms` / `notify_limit_call` / `notify_limit_memory` /
/// `notify_limit_signal`，对应六项 UCI：`{prefix}_rate_enabled`、`{prefix}_min_interval`、
/// `{prefix}_window_enabled`、`{prefix}_window_start`、`{prefix}_window_end`、
/// `{prefix}_window_action`。缺省时回落 [`default_limit_for`]（开关全关；
/// 窗外策略按类型区分），保证升级后既有行为不变。
fn type_limit_from(values: &UciReader, prefix: &str) -> TypePushLimit {
    let d = default_limit_for(prefix);
    let rate_enabled = values.bool(&format!("{prefix}_rate_enabled"), d.rate_enabled);
    let window_enabled = values.bool(&format!("{prefix}_window_enabled"), d.window_enabled);

    // 间隔（分钟）：空/非法/负数回落默认；0 是合法的「不限频」；上限夹到 7 天。
    let min_key = format!("{prefix}_min_interval");
    let raw_min = values.str(&min_key, "").trim().to_string();
    let min_interval = if raw_min.is_empty() {
        d.min_interval
    } else {
        match raw_min.parse::<i64>() {
            Ok(n) if n < 0 => {
                log_warn!("{min_key} 是负数（{raw_min}），已回落默认 60 分钟");
                d.min_interval
            }
            Ok(n) => Duration::from_secs((n as u64).min(MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN) * 60),
            Err(_) => {
                log_warn!("{min_key} 不是数字（{raw_min}），已回落默认 60 分钟");
                d.min_interval
            }
        }
    };

    // 时段：格式非法时逐字段回落默认值（00:00 / 23:59），双端均非法时等效全天，
    // 与巡检时段口径一致（笔误不至于让推送彻底静默；单端非法只影响该端）。
    let start_key = format!("{prefix}_window_start");
    let end_key = format!("{prefix}_window_end");
    let raw_start = values.str(&start_key, &d.window_start);
    let raw_end = values.str(&end_key, &d.window_end);
    let window_start = if valid_hhmm(&raw_start) {
        raw_start
    } else {
        log_warn!("{start_key} 格式非法（{raw_start}），已回落 {}", d.window_start);
        d.window_start
    };
    let window_end = if valid_hhmm(&raw_end) {
        raw_end
    } else {
        log_warn!("{end_key} 格式非法（{raw_end}），已回落 {}", d.window_end);
        d.window_end
    };

    let action_key = format!("{prefix}_window_action");
    let out_of_window = OutOfWindowAction::parse_with_default(
        &values.str(&action_key, d.out_of_window.as_str()),
        d.out_of_window,
    );

    TypePushLimit {
        rate_enabled,
        min_interval,
        window_enabled,
        window_start,
        window_end,
        out_of_window,
    }
}

/// 从 UCI 读取配置；读取失败时返回默认配置，让服务仍能起来。
pub async fn load_config() -> Config {
    let mut cfg = default_config();
    let values = match uci_values().await {
        Ok(v) => v,
        Err(e) => {
            logger::emit(Level::Warn, Category::Config, format_args!("读取 JSON 配置失败，使用默认配置: {e}"));
            return cfg;
        }
    };

    cfg.enabled = values.bool("enabled", true);

    let t = values.str("connection_type", "SERIAL").to_uppercase();   // PCUI 优先
    // 非 NETWORK 一律走串口（含历史误写 AUTO），保证默认/兼容均为 PCUI
    cfg.at.type_ = if t == "NETWORK" { "NETWORK" } else { "SERIAL" }.to_string();

    cfg.at.network.host = values.str("network_host", &cfg.at.network.host);
    cfg.at.network.port = values.int("network_port", cfg.at.network.port as i64).clamp(1, 65535) as u16;
    cfg.at.network.timeout = values.seconds("network_timeout", cfg.at.network.timeout, Duration::from_secs(1));

    let mut serial_port = values.str("serial_port", &cfg.at.serial.port);
    if serial_port == "custom" {
        serial_port = values.str("serial_port_custom", PREFERRED_AT_PORT);
    }
    // "auto" 是哨兵值，交给 detect_at_port 逐个探测。
    cfg.at.serial.port = serial_port;
    cfg.at.serial.baudrate = values.int("serial_baudrate", 115200).clamp(0, 4000000) as u32;
    cfg.at.serial.timeout = values.seconds("serial_timeout", cfg.at.serial.timeout, Duration::from_secs(1));

    // 自动拨号：默认开启。模组不拨号则不会给 USB 网口下发 DHCP，接口拿不到 IP。
    cfg.at.autodial_enable = values.bool("autodial_enable", true);
    cfg.at.autodial_mode = values.int("autodial_mode", 1).clamp(1, 2);

    // LuCI 内部 RPC 走 rpcd 进程内 ubus（对象 mt5700d）：不再解析/监听历史
    // websocket_port / bind / allow_wan；旧配置里的这些键被忽略并保持无害。
    // ubus_auth_key 是后端 ubus 对象（rpcd ucode / CLI 直调）的独立认证密钥；
    // websocket_auth_key 仅作为外部 WebSocket RPC 的握手令牌，两者互不复用。
    cfg.ubus_auth_key = values.str("ubus_auth_key", "");
    cfg.websocket.auth_key = values.str("websocket_auth_key", "");
    // 外部 WebSocket RPC 服务（独立于 ubus，供外部服务/插件接入）：
    // 默认关闭，默认端口 6767，默认仅本机监听；非法端口回落默认并告警。
    cfg.websocket.enabled = values.bool("ws_rpc_enabled", false);
    let raw_port = values.int("ws_rpc_port", DEFAULT_WS_RPC_PORT as i64);
    cfg.websocket.port = match u16::try_from(raw_port) {
        Ok(port) if (MIN_WS_RPC_PORT..=MAX_WS_RPC_PORT).contains(&port) => port,
        _ => {
            log_warn!(
                "ws_rpc_port 非法（{}），已回落默认端口 {}",
                raw_port,
                DEFAULT_WS_RPC_PORT
            );
            DEFAULT_WS_RPC_PORT
        }
    };
    let raw_scope = values.str("ws_rpc_scope", "local");
    cfg.websocket.scope = WsRpcScope::from_uci(&raw_scope);
    if !WsRpcScope::is_known_uci(&raw_scope) {
        log_warn!(
            "ws_rpc_scope 非法（{}），已回落默认 local（仅本机监听）",
            raw_scope
        );
    }
    // 下限 10 秒而不是默认 3 分钟：用户配置的小于 3 分钟的值不能被悄悄抬回。
    cfg.websocket.scan_timeout = values.seconds("cellscan_timeout", cfg.websocket.scan_timeout, Duration::from_secs(10));

    // 独立 WebUI 的 HTTP 服务（Debian）：默认 9000 端口对外监听，开箱即用。
    // 认证密钥只认 `auth_key`：websocket_auth_key 已归属外部 WebSocket RPC，
    // 两者互不复用、互不回退（否则在配置页填了 WS 令牌会把 WebUI 也锁上）。
    cfg.http.port = values.int("http_port", 9000).clamp(1, 65535) as u16;
    cfg.http.bind = {
        let b = values.str("http_bind", "0.0.0.0");
        if b.is_empty() { "0.0.0.0".to_string() } else { b }
    };
    cfg.http.web_root = {
        let w = values.str("web_root", "");
        if w.is_empty() {
            std::env::var("MT5700_WEBROOT").unwrap_or_else(|_| DEFAULT_WEB_ROOT.to_string())
        } else {
            w
        }
    };
    cfg.http.auth_key = values.str("auth_key", "");

    // 企业微信推送开关：默认关闭。历史上「webhook 非空即启用」曾把脏数据
    // （值里带引号字符的伪 URL）当成已配置地址，每次通知都白跑三轮重试。
    // 现在改为显式开关，默认关，与 QQ 各自独立。
    cfg.notification.wechat_enabled = values.bool("wechat_enabled", false);
    cfg.notification.wechat_webhook = values.str("wechat_webhook", "");
    cfg.notification.wechat_msg_format = WechatMsgFormat::from_uci(&values.str("wechat_msg_format", "text"));
    cfg.notification.log_file = values.str("log_file", "");
    // 通知日志文件上限：默认 256 KiB；填 0/负数/过小值都回落到默认，
    // 避免用户手填一个「1」把日志直接废掉。
    let max_bytes = values.int("log_file_max_bytes", crate::ringlog::DEFAULT_MAX_LOG_FILE_BYTES as i64);
    cfg.notification.log_file_max_bytes = if max_bytes >= 4096 {
        max_bytes as u64
    } else {
        crate::ringlog::DEFAULT_MAX_LOG_FILE_BYTES
    };
    // 插件日志文件（业务类日志的落盘去处，与上面的通知日志是两个文件）。
    // 下限同样是 4096：用户手填一个「1」会让每条日志都触发一次整文件裁剪。
    cfg.log.plugin_file_enabled = values.bool("log_plugin_file_enabled", true);
    cfg.log.plugin_file = values.str("log_plugin_file", "");
    let plugin_max = values.int("log_plugin_max_bytes", crate::logger::DEFAULT_PLUGIN_LOG_BYTES as i64);
    cfg.log.plugin_file_max_bytes = if plugin_max >= 4096 {
        plugin_max as u64
    } else {
        crate::logger::DEFAULT_PLUGIN_LOG_BYTES
    };
    cfg.notification.types = NotifyTypes {
        sms: values.bool("notify_sms", true),
        call: values.bool("notify_call", true),
        memory_full: values.bool("notify_memory_full", true),
        signal: values.bool("notify_signal", true),
    };

    // QQ 机器人推送：密钥优先取环境变量（QQ_BOT_APP_ID / QQ_BOT_APP_SECRET），
    // 避免敏感凭据硬编码进 UCI 配置；环境变量为空时回落 UCI。
    let qq_app_id = env_nonempty("QQ_BOT_APP_ID");
    let qq_app_secret = env_nonempty("QQ_BOT_APP_SECRET");
    cfg.notification.qq = QqNotifyConfig {
        enabled: values.bool("qq_enabled", false),
        app_id: if qq_app_id.is_empty() { values.str("qq_app_id", "") } else { qq_app_id },
        app_secret: if qq_app_secret.is_empty() { values.str("qq_app_secret", "") } else { qq_app_secret },
        target_type: crate::qqpush::normalize_qq_target_type(&values.str("qq_target_type", "group")),
        target_id: values.str("qq_target_id", ""),
        bind_qq: values.str("qq_bind_qq", ""),
        // 消息格式：auto=富文本优先、失败回落纯文本（默认）
        msg_format: values.str("qq_msg_format", "auto"),
        keyboard_enabled: values.bool("qq_keyboard_enabled", false),
        // 键盘跳转地址：留空时由 qqpush 从 network.lan.ipaddr 推导
        keyboard_url: values.str("qq_keyboard_url", ""),
        menu_enabled: values.bool("qq_menu_enabled", false),
        // 通道节流（条/分钟）：0 = 不节流；负数与超限都夹进合法范围
        max_per_minute: values
            .int("qq_max_per_minute", DEFAULT_QQ_MAX_PER_MIN as i64)
            .clamp(0, MAX_QQ_MAX_PER_MIN as i64) as u64,
    };

    // 定时推送间隔（分钟）：到点主动推一次当前实际情况。
    cfg.notification.timer_interval = timer_interval_from(&values);

    // 信号类通知（网络切换提醒 / 信号变动 / 巡检报告）的最小间隔：防刷屏。
    cfg.notification.signal_min_interval = signal_min_interval_from(&values);

    // 每种推送类型独立的频率/时段门控。数组顺序必须与 NotifyKind 的判别顺序一致：
    // Sms=0 / Call=1 / MemoryFull=2 / Signal=3（见 notify.rs 的 NotifyKind::index）。
    cfg.notification.limits = [
        type_limit_from(&values, "notify_limit_sms"),
        type_limit_from(&values, "notify_limit_call"),
        type_limit_from(&values, "notify_limit_memory"),
        type_limit_from(&values, "notify_limit_signal"),
    ];

    // 自定义推送文案：UCI 存单行转义文本，空值回落内置默认，保证升级后行为不变。
    let tpl = |key: &str, def: &str| -> String {
        let v = values.str(key, "");
        if v.trim().is_empty() {
            def.to_string()
        } else {
            unescape_template(&v)
        }
    };
    cfg.notification.templates = NotifyTemplates {
        // 前缀留空（或未配置）时回落到统一的 {time} {count}，不再是无前缀。
        prefix: unescape_template(&values.str("notify_tpl_prefix", DEFAULT_TPL_PREFIX)),
        sms: tpl("notify_tpl_sms", DEFAULT_TPL_SMS),
        call: tpl("notify_tpl_call", DEFAULT_TPL_CALL),
        memory_full: tpl("notify_tpl_memory", DEFAULT_TPL_MEMORY),
        signal: tpl("notify_tpl_signal", DEFAULT_TPL_SIGNAL),
        qq_sms_md: tpl("notify_tpl_qq_sms_md", DEFAULT_QQ_SMS_MD),
    };

    // 自动推送总开关：默认开启，保证升级后行为不变。
    cfg.notification.enabled = values.bool("notify_enabled", true);

    // 定时轮询推送：时段内周期采样信号，按策略推送。
    let poll_start = values.str("notify_poll_start", DEFAULT_NOTIFY_POLL_START);
    let poll_end = values.str("notify_poll_end", DEFAULT_NOTIFY_POLL_END);
    let poll_interval = values.seconds(
        "notify_poll_interval",
        Duration::from_secs(DEFAULT_NOTIFY_POLL_INTERVAL_SECS),
        Duration::from_secs(MIN_NOTIFY_POLL_INTERVAL_SECS),
    );
    cfg.notification.poll = PollConfig {
        enabled: values.bool("notify_poll_enabled", true),
        // 时间格式非法时回落「全天」并留痕：宁可多推也别让笔误把功能变成静默失效。
        start: if valid_hhmm(&poll_start) {
            poll_start
        } else {
            log_warn!("notify_poll_start 格式非法（{}），已回落 {}", poll_start, DEFAULT_NOTIFY_POLL_START);
            DEFAULT_NOTIFY_POLL_START.into()
        },
        end: if valid_hhmm(&poll_end) {
            poll_end
        } else {
            log_warn!("notify_poll_end 格式非法（{}），已回落 {}", poll_end, DEFAULT_NOTIFY_POLL_END);
            DEFAULT_NOTIFY_POLL_END.into()
        },
        interval: poll_interval.min(Duration::from_secs(MAX_NOTIFY_POLL_INTERVAL_SECS)),
        always: values.bool("notify_poll_all", false),
        delta: values
            .int("notify_poll_delta", DEFAULT_SIGNAL_DELTA_DB as i64)
            .clamp(MIN_NOTIFY_POLL_DELTA_DB, MAX_NOTIFY_POLL_DELTA_DB) as f64,
    };

    let s = &mut cfg.schedule;
    s.enabled = values.bool("schedule_enabled", false);
    s.check_interval = values.seconds("schedule_check_interval", s.check_interval, Duration::from_secs(10));
    s.no_service_limit = values.seconds("schedule_timeout", s.no_service_limit, Duration::from_secs(30));
    s.unlock_lte = values.bool("schedule_unlock_lte", true);
    s.unlock_nr = values.bool("schedule_unlock_nr", true);
    s.toggle_airplane = values.bool("schedule_toggle_airplane", true);

    s.night_enabled = values.bool("schedule_night_enabled", true);
    s.night_start = values.str("schedule_night_start", &s.night_start);
    s.night_end = values.str("schedule_night_end", &s.night_end);
    s.night_lte = values.band_lock("schedule_night_lte");
    s.night_nr = values.band_lock("schedule_night_nr");

    s.day_enabled = values.bool("schedule_day_enabled", true);
    s.day_lte = values.band_lock("schedule_day_lte");
    s.day_nr = values.band_lock("schedule_day_nr");

    // 使用量自动清零日：每月几号，默认 1 号。
    // 只有 1~31 之间的值才被采纳，其余（0 / 负数 / 大于 31 / 非数字）
    // 一律回落默认 —— 填了「不存在的日期」说明是误填，按默认走比夹到月末更可预期。
    // 短信默认存储区：SM / ME，默认 ME（槽位大、长短信不会被拆到两个存储区）。
    cfg.sms_storage = normalize_sms_storage(&values.str("sms_storage", DEFAULT_SMS_STORAGE));
    // 统计来源：非法值一律回落 netdev，避免误配成「统计 LAN 网桥」之类口径。
    cfg.usage_source = crate::usage::normalize_usage_source(
        &values.str("usage_source", crate::usage::SOURCE_NETDEV),
    ).to_string();

    let raw_day = values.int("usage_reset_day", crate::monthly::DEFAULT_RESET_DAY as i64);
    cfg.usage_reset_day = if (crate::monthly::MIN_RESET_DAY as i64..=crate::monthly::MAX_RESET_DAY as i64)
        .contains(&raw_day)
    {
        raw_day as u32
    } else {
        crate::monthly::DEFAULT_RESET_DAY
    };

    cfg
}

#[cfg(test)]
mod tests {
    #[test]
    fn sms_storage_normalizes_to_sm_or_me() {
        // 只认 SM / ME（不区分大小写），误填一律回落默认 ME
        assert_eq!(normalize_sms_storage("ME"), "ME");
        assert_eq!(normalize_sms_storage("me"), "ME");
        assert_eq!(normalize_sms_storage("SM"), "SM");
        assert_eq!(normalize_sms_storage(" sm "), "SM");
        assert_eq!(normalize_sms_storage("MT"), "ME", "手册未定义的值回落默认");
        assert_eq!(normalize_sms_storage(""), "ME");
    }

    use super::*;

    #[test]
    fn unescape_template_restores_known_escapes() {
        // UCI 里存的是单行转义文本，读取时必须还原为真实换行/制表/反斜杠
        assert_eq!(
            unescape_template("第一行\\n第二行\\t\\\\ 结束"),
            "第一行\n第二行\t\\ 结束"
        );
    }

    #[test]
    fn unescape_template_keeps_unknown_sequences() {
        // 未知转义（如 \d）必须原样保留，避免把用户写的正则或路径吃掉
        assert_eq!(unescape_template("\\d+\\n"), "\\d+\n");
        // 末尾孤立的反斜杠不能吞掉
        assert_eq!(unescape_template("abc\\"), "abc\\");
    }

    #[test]
    fn unescape_template_leaves_plain_text_untouched() {
        assert_eq!(unescape_template(DEFAULT_TPL_SMS), DEFAULT_TPL_SMS);
        assert_eq!(unescape_template(""), "");
    }

    #[test]
    fn default_templates_expose_expected_placeholders() {
        let t = NotifyTemplates::default();
        assert!(t.sms.contains("{sender}") && t.sms.contains("{content}"));
        assert!(t.call.contains("{content}"));
        assert!(t.signal.contains("{content}"));
        assert!(!t.memory_full.is_empty());
        // v1.28.0：前缀统一为 {time} {count}，各模板不再自带装饰前缀
        assert_eq!(t.prefix, "{time} {count}");
        assert!(!t.sms.contains("喵呜"), "默认短信模板不应带装饰前缀: {}", t.sms);
        assert!(!t.call.contains("喵呜"), "默认来电模板不应带装饰前缀: {}", t.call);
        assert!(!t.memory_full.contains("喵呜"), "默认存储满模板不应带装饰前缀: {}", t.memory_full);
        // QQ 富文本短信卡片：默认应有，且带齐占位符
        assert!(t.qq_sms_md.contains("{sender}") && t.qq_sms_md.contains("{content}"));
        assert!(t.qq_sms_md.contains("{time}") && t.qq_sms_md.contains("{count}"));
        assert!(t.qq_sms_md.starts_with("## "), "卡片应以标题开头: {}", t.qq_sms_md);
    }

    #[test]
    fn notify_timer_interval_bounds_are_ordered() {
        const { assert!(MIN_NOTIFY_TIMER_INTERVAL_MIN <= DEFAULT_NOTIFY_TIMER_INTERVAL_MIN) };
        const { assert!(DEFAULT_NOTIFY_TIMER_INTERVAL_MIN <= MAX_NOTIFY_TIMER_INTERVAL_MIN) };
        // 默认 10 分钟：定时推送是主动推送，太密会变成噪音
        assert_eq!(DEFAULT_NOTIFY_TIMER_INTERVAL_MIN, 10);
        // 上限 24 小时 = 1440 分钟
        assert_eq!(MAX_NOTIFY_TIMER_INTERVAL_MIN, 1440);
    }

    #[test]
    fn legacy_seconds_interval_migrates_to_minutes() {
        // 换算函数本身仍是纯公式（60 秒 → 1 分钟）；
        // 「出厂默认值不换算」的判断在 timer_interval_from 里，另有单测覆盖
        assert_eq!(secs_to_timer_minutes(60), 1);
        // 向上取整：61 秒也是 1 分钟？不 —— 61 秒超过 1 分钟，进位为 2
        assert_eq!(secs_to_timer_minutes(61), 2);
        // 旧下限 5 秒在分钟粒度下无法表达，收敛到 1 分钟
        assert_eq!(secs_to_timer_minutes(5), 1);
        assert_eq!(secs_to_timer_minutes(0), 1);
        // 超过 24 小时一律封顶，避免「填错成 99999 分钟」后永远不推
        assert_eq!(secs_to_timer_minutes(999_999), MAX_NOTIFY_TIMER_INTERVAL_MIN);
    }

    #[test]
    fn legacy_default_seconds_falls_to_new_default_not_one_minute() {
        // 关键点：60 秒是**出厂默认值**，不是用户的选择。迁移成 1 分钟会让
        // 每台升级的设备每分钟推一条（每天 1440 条），必须落到新默认值 10 分钟。
        let mk = |pairs: &[(&str, &str)]| {
            let mut m = HashMap::new();
            for (k, v) in pairs {
                m.insert(k.to_string(), v.to_string());
            }
            UciReader(m)
        };
        assert_eq!(
            timer_interval_from(&mk(&[("notify_interval", "60")])).as_secs(),
            10 * 60,
            "旧默认值 60 秒应迁移为新默认值 10 分钟，而不是 1 分钟"
        );
        // 真正被改过的值才按秒→分钟换算
        assert_eq!(timer_interval_from(&mk(&[("notify_interval", "300")])).as_secs(), 5 * 60);
        assert_eq!(timer_interval_from(&mk(&[("notify_interval", "30")])).as_secs(), 60);
    }

    #[test]
    fn timer_interval_reads_minutes_and_clamps() {
        let mk = |pairs: &[(&str, &str)]| {
            let mut m = HashMap::new();
            for (k, v) in pairs {
                m.insert(k.to_string(), v.to_string());
            }
            UciReader(m)
        };
        assert_eq!(timer_interval_from(&mk(&[("notify_timer_interval", "30")])).as_secs(), 30 * 60);
        // 超出上限：夹到 24 小时
        assert_eq!(timer_interval_from(&mk(&[("notify_timer_interval", "99999")])).as_secs(), 1440 * 60);
        // 低于下限：夹到 1 分钟（填 0 不该退化成「不推送」或「每 0 分钟推一次」）
        assert_eq!(timer_interval_from(&mk(&[("notify_timer_interval", "0")])).as_secs(), 60);
        // 两个键都没配：默认 10 分钟
        assert_eq!(timer_interval_from(&mk(&[])).as_secs(), 10 * 60);
        // 旧键迁移：未配置新键时才生效（300 秒不是出厂默认值，按公式换算）
        assert_eq!(timer_interval_from(&mk(&[("notify_interval", "300")])).as_secs(), 5 * 60);
        // 新旧键同时存在：以新键为准，旧键不再覆盖用户的新选择
        assert_eq!(
            timer_interval_from(&mk(&[("notify_interval", "300"), ("notify_timer_interval", "15")])).as_secs(),
            15 * 60
        );
        // 非数字：回落默认，而不是解析成 0
        assert_eq!(timer_interval_from(&mk(&[("notify_timer_interval", "abc")])).as_secs(), 10 * 60);
    }

    /// `mk` 同款夹具：单测无法注入 `uci show`，所以逐条钉住最小间隔的取值规则。
    fn uci_of(pairs: &[(&str, &str)]) -> UciReader {
        let mut m = HashMap::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), v.to_string());
        }
        UciReader(m)
    }

    #[test]
    fn type_limit_defaults_are_all_off() {
        // 未配置任何新键的老设备：四类门控全关，行为与改造前一致。
        let l = type_limit_from(&uci_of(&[]), "notify_sms");
        assert!(!l.rate_enabled);
        assert!(!l.window_enabled);
        assert_eq!(l.min_interval.as_secs(), 3600);
        assert_eq!(l.window_start, "00:00");
        assert_eq!(l.window_end, "23:59");
        assert_eq!(l.out_of_window, OutOfWindowAction::Defer);
    }

    /// 窗外默认策略按类型区分：信号/存储满默认 drop（只推送当前时段的消息，
    /// 不补发陈旧事件）；短信/来电保持 defer，实时行为不受影响。
    #[test]
    fn window_action_defaults_are_per_kind() {
        use OutOfWindowAction::*;
        assert_eq!(type_limit_from(&uci_of(&[]), "notify_limit_sms").out_of_window, Defer);
        assert_eq!(type_limit_from(&uci_of(&[]), "notify_limit_call").out_of_window, Defer);
        assert_eq!(type_limit_from(&uci_of(&[]), "notify_limit_memory").out_of_window, Drop);
        assert_eq!(type_limit_from(&uci_of(&[]), "notify_limit_signal").out_of_window, Drop);

        // default_config 与 UCI 解析同源：索引顺序 Sms/Call/MemoryFull/Signal
        let cfg = default_config();
        assert_eq!(cfg.notification.limits[0].out_of_window, Defer);
        assert_eq!(cfg.notification.limits[1].out_of_window, Defer);
        assert_eq!(cfg.notification.limits[2].out_of_window, Drop);
        assert_eq!(cfg.notification.limits[3].out_of_window, Drop);
        // 开关仍默认全关：升级后行为不变
        assert!(cfg.notification.limits.iter().all(|l| !l.rate_enabled && !l.window_enabled));

        // 显式配置优先于默认；非法值回落**本类**默认而非一刀切 defer
        let explicit = type_limit_from(
            &uci_of(&[("notify_limit_signal_window_action", "defer")]),
            "notify_limit_signal",
        );
        assert_eq!(explicit.out_of_window, Defer);
        let garbage = type_limit_from(
            &uci_of(&[("notify_limit_signal_window_action", "xx")]),
            "notify_limit_signal",
        );
        assert_eq!(garbage.out_of_window, Drop);
        let garbage_sms = type_limit_from(
            &uci_of(&[("notify_limit_sms_window_action", "xx")]),
            "notify_limit_sms",
        );
        assert_eq!(garbage_sms.out_of_window, Defer);
    }

    #[test]
    fn type_limit_parses_rate_and_window() {
        let l = type_limit_from(
            &uci_of(&[
                ("notify_call_rate_enabled", "1"),
                ("notify_call_min_interval", "15"),
                ("notify_call_window_enabled", "1"),
                ("notify_call_window_start", "22:00"),
                ("notify_call_window_end", "06:00"),
                ("notify_call_window_action", "drop"),
            ]),
            "notify_call",
        );
        assert!(l.rate_enabled);
        assert_eq!(l.min_interval.as_secs(), 15 * 60);
        assert!(l.window_enabled);
        assert_eq!(l.window_start, "22:00");
        assert_eq!(l.window_end, "06:00");
        assert_eq!(l.out_of_window, OutOfWindowAction::Drop);
    }

    #[test]
    fn type_limit_rejects_bad_values() {
        // 负数间隔 / 非法时段 → 回落默认；0 间隔保留（表示不限频）；超限夹到 7 天。
        let l = type_limit_from(
            &uci_of(&[
                ("notify_memory_min_interval", "-5"),
                ("notify_memory_window_start", "25:99"),
                ("notify_memory_window_end", "xx"),
            ]),
            "notify_memory",
        );
        assert_eq!(l.min_interval.as_secs(), 3600);
        assert_eq!(l.window_start, "00:00");
        assert_eq!(l.window_end, "23:59");

        let zero = type_limit_from(&uci_of(&[("notify_sms_min_interval", "0")]), "notify_sms");
        assert!(zero.min_interval.is_zero());

        let huge = type_limit_from(&uci_of(&[("notify_sms_min_interval", "999999")]), "notify_sms");
        assert_eq!(huge.min_interval.as_secs(), MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60);
    }

    #[test]
    fn signal_min_interval_defaults_to_one_hour() {
        // 没配过这个键的老设备：升级后直接获得「一小时内最多一条」，
        // 而不是继续按巡检间隔刷屏 —— 这一版的修复目标本身。
        assert_eq!(signal_min_interval_from(&uci_of(&[])).as_secs(), 60 * 60);
        assert_eq!(
            signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", "")])).as_secs(),
            60 * 60,
            "空值等同于未配置"
        );
        // 正常值按分钟换算
        assert_eq!(signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", "10")])).as_secs(), 10 * 60);
        assert_eq!(signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", " 30 ")])).as_secs(), 30 * 60);
    }

    #[test]
    fn signal_min_interval_zero_means_explicitly_unlimited() {
        // 关键区别：0 在这里是**合法的选择**（界面上的「不限频」），
        // 不像 timer_interval 那样被夹到下限。回落默认等于把用户的开关白点了。
        let d = signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", "0")]));
        assert!(d.is_zero(), "0 应解析为不限频，实际 {d:?}");
    }

    #[test]
    fn signal_min_interval_clamps_and_rejects_garbage() {
        // 超上限：夹到 7 天，而不是「填成 999999 就永远不推」
        assert_eq!(
            signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", "999999")])).as_secs(),
            MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60
        );
        // 负数与非数字：回落默认。把「-5」解析成 0 等于误关限频，把「abc」解析成 0 同理。
        for bad in ["-5", "abc", "1小时"] {
            assert_eq!(
                signal_min_interval_from(&uci_of(&[("notify_signal_min_interval", bad)])).as_secs(),
                DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60,
                "非法值 {bad} 应回落默认"
            );
        }
    }

    #[test]
    fn push_rate_defaults_are_sane_against_qq_platform_limits() {
        // 默认值必须真的能防刷屏：一小时一条
        assert_eq!(DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN, 60);
        const { assert!(DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN <= MAX_NOTIFY_SIGNAL_MIN_INTERVAL_MIN) };
        // QQ 节流默认值必须压在平台频控（单关系 20 条/分钟、群 30~60 条/分钟）以下，
        // 否则「防拒收」这个目的达不到。
        const { assert!(DEFAULT_QQ_MAX_PER_MIN > 0 && DEFAULT_QQ_MAX_PER_MIN < 20) };
        const { assert!(DEFAULT_QQ_MAX_PER_MIN <= MAX_QQ_MAX_PER_MIN) };
        // 换算成最小发送间隔：10 条/分钟 = 每条至少 6 秒（整数除法，宁可更保守）
        assert_eq!(60 / DEFAULT_QQ_MAX_PER_MIN, 6);
    }

    #[test]
    fn default_config_carries_the_new_rate_limits() {
        let cfg = default_config();
        assert_eq!(
            cfg.notification.signal_min_interval.as_secs(),
            DEFAULT_NOTIFY_SIGNAL_MIN_INTERVAL_MIN * 60
        );
        assert_eq!(cfg.notification.qq.max_per_minute, DEFAULT_QQ_MAX_PER_MIN);
    }

    #[test]
    fn default_config_has_auto_push_on_and_full_day_poll() {
        let cfg = default_config();
        // 总开关默认开启：升级后行为与旧版一致，不会静默停掉用户已有的推送
        assert!(cfg.notification.enabled, "自动推送总开关应默认开启");
        // 总开关关闭必须是「只停推送」，不能顺手把某类事件开关也改掉
        assert!(cfg.notification.types.sms);
        assert!(cfg.notification.types.call);

        let p = &cfg.notification.poll;
        assert!(p.enabled, "信号轮询默认启用，否则信号类开关在实机永远是死的");
        assert!(!p.always, "默认仅变化时推送，避免每轮都刷一条");
        assert_eq!(p.start, DEFAULT_NOTIFY_POLL_START);
        assert_eq!(p.end, DEFAULT_NOTIFY_POLL_END);
        assert_eq!(p.delta, DEFAULT_SIGNAL_DELTA_DB);
    }

    #[test]
    fn poll_bounds_are_ordered() {
        const { assert!(MIN_NOTIFY_POLL_INTERVAL_SECS <= DEFAULT_NOTIFY_POLL_INTERVAL_SECS) };
        const { assert!(DEFAULT_NOTIFY_POLL_INTERVAL_SECS <= MAX_NOTIFY_POLL_INTERVAL_SECS) };
        // 30 秒下限的意义：QQ 主动消息频控是单关系 20 条/分钟，
        // 间隔比这更密就算每次都推也发不出去，只会被频控拦掉。
        const { assert!(MIN_NOTIFY_POLL_INTERVAL_SECS >= 30) };
        assert!(MIN_NOTIFY_POLL_DELTA_DB <= DEFAULT_SIGNAL_DELTA_DB as i64);
        assert!(DEFAULT_SIGNAL_DELTA_DB as i64 <= MAX_NOTIFY_POLL_DELTA_DB);
    }

    #[test]
    fn uci_reader_parses_poll_keys() {
        // 模拟 uci show 的结果，覆盖轮询各键的读取与夹取
        let mut m = HashMap::new();
        m.insert("notify_enabled".to_string(), "0".to_string());
        m.insert("notify_poll_enabled".to_string(), "1".to_string());
        m.insert("notify_poll_start".to_string(), "22:00".to_string());
        m.insert("notify_poll_end".to_string(), "06:00".to_string());
        m.insert("notify_poll_interval".to_string(), "1".to_string());   // 低于下限 30
        m.insert("notify_poll_all".to_string(), "1".to_string());
        m.insert("notify_poll_delta".to_string(), "99".to_string());     // 高于上限 30
        let v = UciReader(m);

        assert!(!v.bool("notify_enabled", true));
        assert!(v.bool("notify_poll_enabled", false));
        assert!(valid_hhmm(&v.str("notify_poll_start", DEFAULT_NOTIFY_POLL_START)));
        assert!(valid_hhmm(&v.str("notify_poll_end", DEFAULT_NOTIFY_POLL_END)));
        // seconds() 只夹下限，上限由 load_config 再夹一次
        let iv = v.seconds(
            "notify_poll_interval",
            Duration::from_secs(DEFAULT_NOTIFY_POLL_INTERVAL_SECS),
            Duration::from_secs(MIN_NOTIFY_POLL_INTERVAL_SECS),
        );
        assert_eq!(iv.as_secs(), MIN_NOTIFY_POLL_INTERVAL_SECS);
        let delta = v
            .int("notify_poll_delta", DEFAULT_SIGNAL_DELTA_DB as i64)
            .clamp(MIN_NOTIFY_POLL_DELTA_DB, MAX_NOTIFY_POLL_DELTA_DB);
        assert_eq!(delta, MAX_NOTIFY_POLL_DELTA_DB);
    }

    #[test]
    fn poll_time_slot_survives_invalid_uci_value() {
        // 用户手改 UCI 写错了时段，必须回落默认而不是让轮询彻底不工作
        assert!(!valid_hhmm("8:7:60"));
        assert!(!valid_hhmm("late"));
        // 合法但跨零点的写法要保留
        assert!(valid_hhmm("22:00"));
        assert!(valid_hhmm("06:00"));
    }

    #[test]
    fn ws_rpc_defaults_are_disabled_local_6767() {
        let cfg = default_config();
        assert!(!cfg.websocket.enabled, "外部 WebSocket RPC 必须默认关闭");
        assert_eq!(cfg.websocket.port, 6767);
        assert_eq!(cfg.websocket.port, DEFAULT_WS_RPC_PORT);
        assert_eq!(cfg.websocket.scope, WsRpcScope::Local);
        assert_eq!(cfg.websocket.scope.bind_addr(), "127.0.0.1");
        assert_eq!(WsRpcScope::Lan.bind_addr(), "0.0.0.0");
        assert!(cfg.ubus_auth_key.is_empty(), "ubus 认证密钥默认应为空字符串");
        assert!(cfg.websocket.auth_key.is_empty(), "WebSocket 认证令牌默认应为空字符串");
    }

    #[test]
    fn ws_rpc_scope_parses_known_values_and_falls_back_to_local() {
        assert_eq!(WsRpcScope::from_uci("local"), WsRpcScope::Local);
        assert_eq!(WsRpcScope::from_uci(" LAN "), WsRpcScope::Lan);
        assert_eq!(WsRpcScope::from_uci("all"), WsRpcScope::Lan);
        assert_eq!(WsRpcScope::from_uci("any"), WsRpcScope::Lan);
        assert_eq!(WsRpcScope::from_uci("0.0.0.0"), WsRpcScope::Lan);
        for valid in ["local", " lan ", "all", "ANY", "0.0.0.0"] {
            assert!(WsRpcScope::is_known_uci(valid), "合法取值不应误报告警: {valid}");
        }
        for invalid in ["", "wan", "localhost", "0.0.0.1"] {
            assert!(!WsRpcScope::is_known_uci(invalid), "非法取值必须识别为未知: {invalid}");
        }
        // 未知值/空值回落最小暴露面，不能意外变成局域网监听
        assert_eq!(WsRpcScope::from_uci(""), WsRpcScope::Local);
        assert_eq!(WsRpcScope::from_uci("wan"), WsRpcScope::Local);
        assert_eq!(WsRpcScope::Local.as_str(), "local");
        assert_eq!(WsRpcScope::Lan.as_str(), "lan");
    }

    #[test]
    fn ws_rpc_port_bounds_are_valid() {
        assert_eq!(MIN_WS_RPC_PORT, 1);
        assert_eq!(MAX_WS_RPC_PORT, 65535);
        assert!((MIN_WS_RPC_PORT..=MAX_WS_RPC_PORT).contains(&DEFAULT_WS_RPC_PORT));
    }

    #[test]
    fn usage_reset_day_clamps() {
        let mk = |pairs: &[(&str, &str)]| {
            let mut m = HashMap::new();
            for (k, v) in pairs {
                m.insert(k.to_string(), v.to_string());
            }
            UciReader(m)
        };
        let read = |v: &UciReader| -> u32 {
            let raw = v.int("usage_reset_day", crate::monthly::DEFAULT_RESET_DAY as i64);
            if (crate::monthly::MIN_RESET_DAY as i64..=crate::monthly::MAX_RESET_DAY as i64).contains(&raw) {
                raw as u32
            } else {
                crate::monthly::DEFAULT_RESET_DAY
            }
        };
        // 没配：默认每月 1 号
        assert_eq!(read(&mk(&[])), 1);
        // 正常值透传
        assert_eq!(read(&mk(&[("usage_reset_day", "15")])), 15);
        // 0 与负值夹到下限 1（不能退化成「永不自动清零」）
        assert_eq!(read(&mk(&[("usage_reset_day", "0")])), 1);
        assert_eq!(read(&mk(&[("usage_reset_day", "-5")])), 1);
        // 超过 31 的日子（不存在的一天）与 0/负数一样，回落到默认 1 号
        assert_eq!(read(&mk(&[("usage_reset_day", "32")])), 1);
        assert_eq!(read(&mk(&[("usage_reset_day", "99999")])), 1);
        // 非数字回落默认
        assert_eq!(read(&mk(&[("usage_reset_day", "abc")])), 1);
    }
}
