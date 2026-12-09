// Copyright (C) 2026 LianXia233
// SPDX-License-Identifier: GPL-3.0-only

//! 串口设备管理后台任务：uevent 驱动 + 启动全量扫描 + 周期补偿扫描。
//!
//! 三类缺口都在这里兜住：
//! 1. **服务启动前事件已发生**：启动先做一次全量扫描，不看事件历史；
//! 2. **快速拔插/事件重复**：事件先经监听层与业务层两级去重，再以 800ms 去抖
//!    合并成一次同步，避免每个内核事件都扫一遍 sysfs；
//! 3. **事件丢失/队列溢出/监听线程退出**：`Resync` 立即全量扫描，另有 30s
//!    周期补偿扫描兜底；监听失败时自动降级为纯周期扫描并定期重试拉起。
//!
//! 同步动作本身是同步文件 IO（read_dir / canonicalize / symlink），全部放进
//! `spawn_blocking`，不在 reactor 线程上执行。日志只在链接集合变化时输出，
//! 稳定状态下 30s 补偿扫描只留 debug，不刷 syslog。

use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::{log_debug, log_info, log_warn};
use crate::system::serial;
use crate::system::uevent::{UeventDeduper, UeventEvent, UeventMonitor};

/// 周期补偿扫描间隔。既覆盖 uevent 丢失，也让「驱动绑定晚于事件」最终收敛。
const COMPENSATION_INTERVAL: Duration = Duration::from_secs(30);
/// 事件去抖窗口：一次 USB 复合设备枚举会连发多条事件，合并成一次同步。
const DEBOUNCE: Duration = Duration::from_millis(800);
/// 两次同步的最小间隔，防止高频插拔把 sysfs 扫描打成忙循环。
const MIN_SYNC_GAP: Duration = Duration::from_secs(2);
const DEDUPE_WINDOW: Duration = Duration::from_secs(1);
const DEDUPE_CAPACITY: usize = 128;
/// uevent 监听拉起失败后的重试间隔（权限问题通常不会自愈，但不能永久放弃）。
const MONITOR_RETRY: Duration = Duration::from_secs(300);

/// 一次同步的「可观测签名」：链接数与清理数，用于抑制稳态日志。
type SyncSignature = (usize, usize);

/// 后台任务入口。
pub async fn run(mut ctx: watch::Receiver<bool>) {
    let mut signature: Option<SyncSignature> = None;
    sync_once(&mut signature).await;

    let mut monitor = start_monitor();
    let mut next_monitor_retry = Instant::now() + MONITOR_RETRY;
    let mut deduper = UeventDeduper::new(DEDUPE_WINDOW, DEDUPE_CAPACITY);
    let mut ticker = tokio::time::interval(COMPENSATION_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // interval 的第一次 tick 立即就绪；初始扫描已经做过，先消费掉。
    ticker.tick().await;

    let mut last_sync = Instant::now();
    let mut pending_at: Option<Instant> = None;

    loop {
        // 每次循环重建定时等待：pending_at 在分支内被修改后，下一轮立即生效。
        // 先复制到局部变量，避免 async 块借用 pending_at 与其它分支的写入冲突。
        let pending = pending_at;
        let debounce = async move {
            match pending {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = ctx.changed() => break,

            _ = ticker.tick() => {
                pending_at.get_or_insert_with(Instant::now);
                if monitor.is_none() && Instant::now() >= next_monitor_retry {
                    monitor = start_monitor();
                    next_monitor_retry = Instant::now() + MONITOR_RETRY;
                }
            }

            _ = debounce => {
                pending_at = None;
                // 距上次同步不足最小间隔时先等一等；期间收到停止信号直接退出。
                let elapsed = Instant::now().duration_since(last_sync);
                if elapsed < MIN_SYNC_GAP {
                    let remain = MIN_SYNC_GAP - elapsed;
                    tokio::select! {
                        _ = ctx.changed() => break,
                        _ = tokio::time::sleep(remain) => {}
                    }
                }
                sync_once(&mut signature).await;
                last_sync = Instant::now();
            }

            event = recv_event(&mut monitor) => {
                match event {
                    Some(UeventEvent::Resync { reason }) => {
                        log_info!(Cat::Serial, "串口事件缺口（{}），立即执行全量扫描", reason);
                        pending_at.get_or_insert_with(Instant::now);
                    }
                    Some(UeventEvent::Event(event)) => {
                        if event.is_serial_relevant() && deduper.should_emit(&event) {
                            // 去抖：保留最早到期的时间，后续事件不再后延，
                            // 保证连续热插拔也能在有限时间内落一次同步。
                            pending_at.get_or_insert_with(|| Instant::now() + DEBOUNCE);
                            log_debug!(Cat::Serial,
                                "uevent: {} {}（{}）",
                                event.action,
                                if event.devname.is_empty() { &event.devpath } else { &event.devname },
                                event.subsystem
                            );
                        }
                    }
                    None => {
                        // 监听线程已退出（panic / 通道关闭）。保留周期补偿扫描，
                        // 定期重试拉起，期间串口仍能靠 30s 扫描收敛。
                        log_warn!(Cat::Serial, "串口 uevent 监听已退出，暂时改用周期补偿扫描");
                        monitor = None;
                        next_monitor_retry = Instant::now() + MONITOR_RETRY;
                    }
                }
            }
        }
    }

    // 显式 drop：让监听线程在 200ms 内 join，不把停止留到进程退出。
    drop(monitor);
}

fn start_monitor() -> Option<(UeventMonitor, mpsc::Receiver<UeventEvent>)> {
    match UeventMonitor::spawn() {
        Ok(pair) => {
            log_info!(Cat::Serial, "已订阅内核 uevent（USB/串口热插拔由后端直接感知）");
            Some(pair)
        }
        Err(e) => {
            log_warn!(Cat::Serial,
                "无法订阅内核 uevent（{}），改用 {}s 周期扫描；热插拔响应可能延迟",
                e, COMPENSATION_INTERVAL.as_secs()
            );
            None
        }
    }
}

async fn recv_event(
    monitor: &mut Option<(UeventMonitor, mpsc::Receiver<UeventEvent>)>,
) -> Option<UeventEvent> {
    match monitor {
        Some((_, rx)) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn sync_once(signature: &mut Option<SyncSignature>) {
    let result = tokio::task::spawn_blocking(serial::sync_by_id).await;
    let report = match result {
        Ok(Ok(report)) => report,
        Ok(Err(e)) => {
            log_warn!(Cat::Serial, "维护 /dev/serial/by-id 失败: {}", e);
            return;
        }
        Err(e) => {
            log_warn!(Cat::Serial, "by-id 同步任务执行失败: {}", e);
            return;
        }
    };
    let current: SyncSignature = (report.links.len(), report.removed);
    let changed = signature.as_ref() != Some(&current);
    if changed {
        log_info!(Cat::Serial,
            "by-id 稳定链接已同步：{} 个有效，清理 {} 个陈旧链接",
            report.links.len(), report.removed
        );
        for (name, tty) in &report.links {
            log_debug!(Cat::Serial, "  {} -> {}", name, tty);
        }
        for warning in &report.warnings {
            log_warn!(Cat::Serial, "  {}", warning);
        }
        *signature = Some(current);
    } else {
        log_debug!(Cat::Serial,
            "by-id 无变化（{} 个链接），本轮清理 {} 个", report.links.len(), report.removed
        );
    }
}
