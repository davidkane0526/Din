use super::auto_scroll::{
    AutoScrollDriver, ScrollCommand, ScrollStepMode, AUTO_SCROLL_TICK_MS, COARSE_FULL_DELTA,
    SMOOTH_WHEEL_DELTA,
};
use super::preview::PreviewMetrics;
use din_core::PhysicalRect;
use din_stitch::StitchDirection;
use std::time::{Duration, Instant};
#[test]
fn preview_metrics_supports_vertical_and_horizontal_growth() {
    let rect = PhysicalRect::new(400, 300, 600, 400);
    let bar = PhysicalRect::new(450, 710, 460, 50);

    let v = PreviewMetrics::compute(
        rect,
        StitchDirection::Vertical,
        1.0,
        bar,
        PhysicalRect::new(0, 0, 1920, 1080),
    );
    assert!(v.x + v.width <= rect.x);
    let (_, y1, w1, h1) = v.desired_rect(600, 400, 1.0);
    let (_, y2, w2, h2) = v.desired_rect(600, 1200, 1.0);
    assert_eq!(w1, w2);
    assert!(h2 > h1);
    assert!(y2 < y1);

    let h = PreviewMetrics::compute(
        rect,
        StitchDirection::Horizontal,
        1.0,
        bar,
        PhysicalRect::new(0, 0, 1920, 1080),
    );
    assert!(h.y + h.height <= rect.y);
    let (hx1, hy1, hw1, hh1) = h.desired_rect(600, 400, 1.0);
    let (hx2, hy2, hw2, hh2) = h.desired_rect(1800, 400, 1.0);
    assert_eq!(hx1, hx2);
    assert_eq!(hy1, hy2);
    assert_eq!(hh1, hh2);
    assert!(hw2 > hw1);
    assert!(hw2 <= h.max_width);
}

#[test]
fn auto_scroll_driver_locks_smooth_mode_and_falls_back_to_send_input() {
    let t0 = Instant::now();
    let mut drv = AutoScrollDriver::new(t0);
    drv.start(t0);

    // 起步 2 帧柔和斜坡后立即进入 60Hz 均匀微步模式
    assert_eq!(drv.next_wheel_step(t0), Some(ScrollCommand::PostMessage(6)));
    assert_eq!(
        drv.next_wheel_step(t0 + Duration::from_millis(16)),
        Some(ScrollCommand::PostMessage(8))
    );
    assert_eq!(
        drv.next_wheel_step(t0 + Duration::from_millis(32)),
        Some(ScrollCommand::PostMessage(SMOOTH_WHEEL_DELTA))
    );

    // 拼接实际产生位移后永久锁定 SmoothPost，即使超过 1050ms 也不降档卡顿
    drv.note_appended();
    assert_eq!(
        drv.next_wheel_step(t0 + Duration::from_millis(2000)),
        Some(ScrollCommand::PostMessage(SMOOTH_WHEEL_DELTA))
    );

    // 忽略 PostMessage 的 Win10 窗口（如 UWP/微信/Firefox）依次升级至 CoarsePost 与 SendInput 兜底
    let mut legacy = AutoScrollDriver::new(t0);
    legacy.start(t0);
    let mut hit_coarse_post = false;
    let mut hit_send_input = false;
    for tick in 1..=100 {
        let now = t0 + Duration::from_millis(tick * AUTO_SCROLL_TICK_MS);
        match legacy.next_wheel_step(now) {
            Some(ScrollCommand::PostMessage(COARSE_FULL_DELTA)) => hit_coarse_post = true,
            Some(ScrollCommand::SendInput(COARSE_FULL_DELTA)) => {
                hit_send_input = true;
                legacy.note_appended();
            }
            _ => {}
        }
    }
    assert!(hit_coarse_post);
    assert!(hit_send_input);
    assert_eq!(legacy.locked_mode, Some(ScrollStepMode::SendInputFallback));

    // 若 PostMessage 连续投递失败（如 UIPI 或窗口过滤），立即切换至 SendInput 兜底
    let mut blocked = AutoScrollDriver::new(t0);
    blocked.start(t0);
    blocked.note_post_failed();
    blocked.note_post_failed();
    blocked.note_post_failed();
    let mut escalated = false;
    for tick in 1..=12 {
        if matches!(
            blocked.next_wheel_step(t0 + Duration::from_millis(tick * AUTO_SCROLL_TICK_MS)),
            Some(ScrollCommand::SendInput(COARSE_FULL_DELTA))
        ) {
            escalated = true;
            break;
        }
    }
    assert!(escalated);
}

#[test]
fn preview_metrics_stays_on_a_negative_coordinate_screen() {
    // 选区在左侧副屏（负坐标，底部任务栏占 40px）：预览停靠在选区左侧且不越工作区。
    let work = PhysicalRect::new(-1920, 0, 1920, 1040);
    let rect = PhysicalRect::new(-1200, 300, 600, 400);
    let bar = PhysicalRect::new(-1150, 710, 460, 50);
    let v = PreviewMetrics::compute(rect, StitchDirection::Vertical, 1.0, bar, work);
    assert!(v.x >= work.x + 8 && v.x + v.width <= rect.x);
    assert!(v.y >= work.y + 8 && v.bottom_anchor <= work.bottom() - 8);
    let (_, top, _, _) = v.desired_rect(600, 4000, 1.0);
    assert!(top >= work.y + 8);

    let h = PreviewMetrics::compute(rect, StitchDirection::Horizontal, 1.0, bar, work);
    assert!(h.x >= work.x + 8 && h.x + h.max_width <= work.right() - 8);
    assert!(h.y >= work.y + 8 && h.y + h.height <= work.bottom() - 8);
}
