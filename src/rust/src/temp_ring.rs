// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 模组芯片温度「内存环形缓存」导出任务（每 90 秒，即 1 分 30 秒一次）。
//!
//! 背景与联动约定（与 luci-app-h5000m-fancontrol 配套）：
//! - 温度由 mt5700d 常驻后端统一采集（复用 `StateCache` / AT 队列互斥，不额外并发抢占
//!   串口通道），外部插件只读共享结果，不再各自走 ubus / AT 通道查询。
//! - 环形缓冲保存在内存 `VecDeque` 中（默认 32 槽位，90s 一条即最近 48 分钟历史），
//!   每 90 秒把快照**原子写入** tmpfs（内存文件系统，不磨损闪存）文件：
//!   `/var/run/mt5700d/chiptemp-ring`（环境变量 `MT5700_TEMP_RING_PATH` 可在启动时覆盖）。
//!
//! 文件格式（纯文本 UTF-8，LF），前 4 行为 `key=value` 头：
//!
//! ```text
//! version=1
//! interval=90
//! count=<样本数>
//! updated=<最新样本的 epoch 秒，无样本时为 0>
//! <epoch 秒> <摄氏温度，保留 1 位小数>
//! ```
//!
//! 样本行按时间从旧到新排列，最后一行样本即最新温度。
//! - `updated` 与样本时间戳只在**真正拿到新温度样本**时推进；本轮查询失败、模组忙
//!   （短信/长命令占用）、温度解析失败时只保留旧样本原样重写，绝不刷新 `updated`。
//!   因此下游插件只要按同样的 90s 周期读取并检查样本年龄，就能在断供时可靠判出
//!   「无数据」，而不是把陈旧温度当成实时值。

use crate::state::StateCache;
use crate::{log_debug, log_info, log_warn};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

pub const RING_INTERVAL_SECS: u64 = 90;
pub const RING_CAPACITY: usize = 32;
pub const DEFAULT_RING_PATH: &str = "/var/run/mt5700d/chiptemp-ring";
pub const RING_ENV_OVERRIDE: &str = "MT5700_TEMP_RING_PATH";
const CHIP_TEMP_COMMAND: &str = "AT^CHIPTEMP?";

// 与风扇插件一致的模组芯片温度合理区间（0.1 °C 原始整数）：-40 °C ..= 150 °C。
const RAW_MIN_DECI_C: i32 = -400;
const RAW_MAX_DECI_C: i32 = 1500;
const RAW_INVALID_SENTINEL: i32 = 65535;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempSample {
    pub ts: u64,
    pub temp_c: f64,
}

/// 固定容量内存环形缓冲：满后淘汰最旧样本。
pub struct TempRing {
    samples: VecDeque<TempSample>,
}

impl Default for TempRing {
    fn default() -> Self {
        Self { samples: VecDeque::with_capacity(RING_CAPACITY) }
    }
}

impl TempRing {
    pub fn push(&mut self, sample: TempSample) {
        if !sample.temp_c.is_finite() {
            return;
        }
        if let Some(last) = self.samples.back_mut() {
            if last.ts == sample.ts {
                *last = sample;
                return;
            }
        }
        self.samples.push_back(sample);
        while self.samples.len() > RING_CAPACITY {
            self.samples.pop_front();
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn latest(&self) -> Option<TempSample> {
        self.samples.back().copied()
    }

    pub fn to_text(&self) -> String {
        let updated = self.samples.back().map(|s| s.ts).unwrap_or(0);
        let mut out = format!(
            "version=1\ninterval={}\ncount={}\nupdated={}\n",
            RING_INTERVAL_SECS,
            self.samples.len(),
            updated
        );
        for s in &self.samples {
            out.push_str(&format!("{} {:.1}\n", s.ts, s.temp_c));
        }
        out
    }
}

/// 从 `AT^CHIPTEMP?` 完整应答里提取最热的一颗有效传感器温度（°C）。
///
/// 兼容 `\r\n` 拼接的多行应答与混杂的 `OK` / 提示行；跳过非数字字段、`65535`
/// 哨兵以及超出 -40..150 °C 的异常原始值。
pub fn parse_chip_temp_max(text: &str) -> Option<f64> {
    let mut hottest: Option<i32> = None;
    for line in text.lines() {
        let upper = line.to_ascii_uppercase();
        let Some(pos) = upper.find("^CHIPTEMP:") else {
            continue;
        };
        let fields = &line[pos + "^CHIPTEMP:".len()..];
        for token in fields.split(',') {
            let Ok(raw) = token.trim().parse::<i32>() else {
                continue;
            };
            if raw == RAW_INVALID_SENTINEL || !(RAW_MIN_DECI_C..=RAW_MAX_DECI_C).contains(&raw) {
                continue;
            }
            hottest = Some(hottest.map_or(raw, |cur| cur.max(raw)));
        }
    }
    hottest.map(|raw| raw as f64 / 10.0)
}

pub fn default_path() -> PathBuf {
    if let Some(custom) = std::env::var_os(RING_ENV_OVERRIDE) {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    PathBuf::from(DEFAULT_RING_PATH)
}

/// 把本轮采样结果并入环形缓冲；只有真正新增/更新样本才返回 true。
fn absorb(ring: &mut TempRing, result: Result<Option<String>, String>, now_ts: u64) -> bool {
    let Ok(Some(text)) = result else {
        return false;
    };
    let Some(temp_c) = parse_chip_temp_max(&text) else {
        return false;
    };
    ring.push(TempSample { ts: now_ts, temp_c });
    true
}

/// 原子写文件：先写同目录唯一临时文件（create_new 防覆盖），再 rename 替换。
///
/// 本函数为同步阻塞 IO，**只允许在 `tokio::task::spawn_blocking` 闭包内调用**
/// （AGENTS.md 第五章 async 路径不阻塞 reactor 规则）。
fn write_ring_atomic_blocking(path: &Path, text: &str) -> Result<(), String> {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .ok_or_else(|| format!("环形缓存路径无父目录: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("创建目录 {} 失败: {e}", parent.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o755));
    }

    let stem = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("chiptemp-ring");
    let mut last_err = String::new();
    for _ in 0..4 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!("{stem}.{}.{seq}.tmp", std::process::id()));
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) => {
                last_err = format!("创建临时文件失败: {e}");
                continue;
            }
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o644));
        }
        let wrote = f.write_all(text.as_bytes());
        drop(f);
        if let Err(e) = wrote {
            let _ = fs::remove_file(&tmp);
            return Err(format!("写临时文件失败: {e}"));
        }
        if let Err(e) = fs::rename(&tmp, path) {
            // Windows 上 rename 不覆盖已存在文件；OpenWrt/Linux 走原子替换分支。
            #[cfg(windows)]
            {
                let _ = fs::remove_file(path);
                if fs::rename(&tmp, path).is_ok() {
                    return Ok(());
                }
            }
            let _ = fs::remove_file(&tmp);
            last_err = format!("rename 替换 {} 失败: {e}", path.display());
            continue;
        }
        return Ok(());
    }
    Err(last_err)
}

async fn write_ring_async(path: PathBuf, text: String) -> Result<(), String> {
    // 同步 fs 落盘必须进 blocking 池，避免阻塞 Tokio reactor 上的 ubus/AT/串口任务。
    tokio::task::spawn_blocking(move || write_ring_atomic_blocking(&path, &text))
        .await
        .map_err(|e| format!("温度环形缓存写盘任务异常: {e}"))?
}

pub async fn run(cache: Arc<StateCache>, path: PathBuf, ctx: watch::Receiver<bool>) {
    run_with_sampler(path, Duration::from_secs(RING_INTERVAL_SECS), ctx, move || {
        let cache = cache.clone();
        async move { cache.resolve(CHIP_TEMP_COMMAND).await }
    })
    .await
}

async fn run_with_sampler<S, Fut>(
    path: PathBuf,
    interval: Duration,
    mut ctx: watch::Receiver<bool>,
    mut sampler: S,
) where
    S: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Option<String>, String>>,
{
    let mut ring = TempRing::default();
    // interval 使用单调时钟；MissedTickBehavior::Skip 保证前一轮 AT 慢了之后
    // 下一拍顺延到下一个周期，而不是一次性补发多轮积压采样。
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut first_sample_logged = false;

    loop {
        tokio::select! {
            _ = ctx.changed() => return,
            _ = timer.tick() => {}
        }
        if *ctx.borrow() {
            return;
        }

        let result = sampler().await;
        if *ctx.borrow() {
            return;
        }
        // 墙上时间统一来自插件权威时间源 nettime（NTP 优先回退设备时钟）。
        let now_ts = crate::nettime::now_ts().max(0) as u64;
        let added = absorb(&mut ring, result, now_ts);
        if added && !first_sample_logged {
            first_sample_logged = true;
            if let Some(latest) = ring.latest() {
                log_info!(Cat::Signal,
                    "芯片温度内存环形缓存已启动：{}（每 {}s 原子写入 {}）",
                    latest.temp_c, RING_INTERVAL_SECS, path.display()
                );
            }
        } else if !added {
            // 短信/长命令占用或模组未就绪时不刷错误日志，只记 debug 并保留旧 updated。
            log_debug!(Cat::Signal, "本轮芯片温度采样未获得新值，保留旧样本与 updated");
        }

        if let Err(e) = write_ring_async(path.clone(), ring.to_text()).await {
            log_warn!(Cat::Storage, "原子写入芯片温度环形缓存失败: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "mt5700-temp-ring-{tag}-{}-{seq}",
            std::process::id()
        ))
    }

    #[test]
    fn chip_temp_parser_picks_hottest_and_drops_sentinels() {
        let text = "^CHIPTEMP: 421,407,397,427,420,420\r\nOK";
        assert_eq!(parse_chip_temp_max(text), Some(42.7));
        let dirty = "^CHIPTEMP: 65535,abc,99999,-9999,399\nAT^CHIPTEMP:\n";
        assert_eq!(parse_chip_temp_max(dirty), Some(39.9));
        assert_eq!(parse_chip_temp_max("^CHIPTEMP: 65535,abc\r\nOK"), None);
        assert_eq!(parse_chip_temp_max("ERROR"), None);
        // 大小写容错（缓存键统一大写后拼接也可能带小写来源）。
        assert_eq!(parse_chip_temp_max("at^chiptemp: 380,365\r\nOK"), Some(38.0));
    }

    #[test]
    fn ring_evicts_oldest_and_serializes_contract() {
        let mut ring = TempRing::default();
        assert_eq!(ring.latest(), None);
        assert_eq!(
            ring.to_text(),
            format!("version=1\ninterval={RING_INTERVAL_SECS}\ncount=0\nupdated=0\n")
        );
        for i in 0..(RING_CAPACITY + 5) {
            ring.push(TempSample { ts: 1_700_000_000 + i as u64, temp_c: 40.0 + i as f64 * 0.1 });
        }
        assert_eq!(ring.len(), RING_CAPACITY);
        assert_eq!(ring.latest().unwrap().ts, 1_700_000_000 + (RING_CAPACITY + 4) as u64);
        let text = ring.to_text();
        let samples: Vec<&str> = text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).collect();
        assert_eq!(samples.len(), RING_CAPACITY);
        // 最旧的 5 个样本已被淘汰，最后一行是最新样本。
        assert!(samples[0].starts_with(&format!("{} ", 1_700_000_000 + 5)));
        let latest = ring.latest().unwrap();
        assert_eq!(samples.last().unwrap(), &format!("{} {:.1}", latest.ts, latest.temp_c));
        assert!(text.contains(&format!("updated={}\n", ring.latest().unwrap().ts)));

        // 同一秒重复样本替换而不是追加，防止同刻重复计数。
        let before = ring.len();
        ring.push(ring.latest().unwrap());
        assert_eq!(ring.len(), before);
    }

    #[test]
    fn failed_sample_never_advances_updated_timestamp() {
        let mut ring = TempRing::default();
        assert!(absorb(&mut ring, Ok(Some("^CHIPTEMP: 452\r\nOK".into())), 1000));
        assert!(!absorb(&mut ring, Ok(Some("ERROR".into())), 1030));
        assert!(!absorb(&mut ring, Err("短信模式跳过".into()), 1060));
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.latest().unwrap().ts, 1000);
        assert!(ring.to_text().contains("updated=1000\n"));
    }

    #[test]
    fn atomic_write_replaces_existing_and_leaves_no_temp_files() {
        let dir = temp_dir("atomic");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested/chiptemp-ring");
        write_ring_atomic_blocking(&path, "version=1\n").unwrap();
        write_ring_atomic_blocking(&path, "version=1\nupdated=123\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "version=1\nupdated=123\n");
        let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["chiptemp-ring"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn background_task_writes_every_tick_and_stops_on_cancel() {
        let dir = temp_dir("task");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("chiptemp-ring");
        let (tx, ctx) = watch::channel(false);
        let counter = Arc::new(AtomicU32::new(0));
        let c2 = counter.clone();
        let handle = tokio::spawn(run_with_sampler(
            path.clone(),
            Duration::from_millis(40),
            ctx,
            move || {
                let n = c2.fetch_add(1, Ordering::Relaxed);
                async move {
                    if n == 0 {
                        Ok(Some("^CHIPTEMP: 410,455\r\nOK".to_string()))
                    } else {
                        Err("AT 通道未连接".to_string())
                    }
                }
            },
        ));

        // 首轮立即执行并落盘；后续失败轮只重写相同内容而不推进 updated。
        tokio::time::sleep(Duration::from_millis(170)).await;
        let text = fs::read_to_string(&path).expect("环形缓存文件应已生成");
        let sample_lines: Vec<&str> = text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).collect();
        assert_eq!(sample_lines.len(), 1, "失败轮不得追加样本: {text}");
        assert_eq!(sample_lines[0].split_whitespace().nth(1), Some("45.5"));
        assert_eq!(ring_count_of(&text), 1);
        assert!(counter.load(Ordering::Relaxed) >= 2, "应按周期持续触发采样");

        tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("取消后任务必须及时退出")
            .expect("任务不得 panic");
        let _ = fs::remove_dir_all(&dir);
    }

    fn ring_count_of(text: &str) -> u32 {
        text.lines()
            .find_map(|l| l.strip_prefix("count="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }
}
