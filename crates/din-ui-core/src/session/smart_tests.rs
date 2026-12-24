use super::{CaptureOutcome, CaptureSession};
use crate::canvas::{is_ring, Annotation, ToolKind};
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};

const CARD: PhysicalRect = PhysicalRect::new(60, 50, 200, 120);
const DISC: (i32, i32, i32) = (130, 110, 30);

/// 灰底上一张白卡片，卡片里一个红圆。
fn session() -> CaptureSession {
    let bounds = PhysicalRect::new(0, 0, 400, 300);
    let mut bgra = [0x80, 0x80, 0x80, 255].repeat(400 * 300);
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let pt = PhysicalPoint::new(i as i32 % 400, i as i32 / 400);
        let (dx, dy) = (pt.x - DISC.0, pt.y - DISC.1);
        if dx * dx + dy * dy <= DISC.2 * DISC.2 {
            *px = [30, 30, 220, 255];
        } else if CARD.contains(pt) {
            *px = [250, 250, 250, 255];
        }
    }
    let monitor = MonitorInfo {
        id: 0,
        name: "DISPLAY1".into(),
        bounds,
        dpi: 96,
        is_primary: true,
    };
    let frame = CapturedFrame::new(bounds, bgra).unwrap();
    CaptureSession::new(frame, vec![monitor], vec![], PhysicalPoint::new(5, 5))
}

fn key(s: &mut CaptureSession, c: char) {
    s.key_down(c as u16, false, false, false);
}

fn click(s: &mut CaptureSession, x: i32, y: i32) {
    let pt = PhysicalPoint::new(x, y);
    s.on_mouse_move(pt);
    s.on_left_down(pt);
    s.on_left_up(pt);
}

fn finish(s: &mut CaptureSession) -> bool {
    let job = s.take_smart_job().expect("应有后台计算");
    s.finish_smart_job(job.run())
}

fn picked_disc() -> CaptureSession {
    let mut s = session();
    key(&mut s, 'Q');
    click(&mut s, DISC.0, DISC.1);
    assert_eq!(s.selection, None, "算完之前不出选区");
    assert!(finish(&mut s));
    s
}

fn near(a: PhysicalRect, b: PhysicalRect) -> bool {
    let d = [
        a.x - b.x,
        a.y - b.y,
        a.right() - b.right(),
        a.bottom() - b.bottom(),
    ];
    d.iter().all(|v| v.abs() <= 1)
}

#[test]
fn click_cuts_the_object_out() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    assert!(near(rect, PhysicalRect::new(100, 80, 61, 61)), "{rect:?}");
    let cut = s.cut().unwrap();
    let alpha = |x, y| cut.pixel_at_global(PhysicalPoint::new(x, y)).unwrap().a;
    assert_eq!(alpha(DISC.0, DISC.1), 255);
    assert_eq!(alpha(rect.x, rect.y), 0);
    // 复制、保存、贴图用抠图；翻译用整块矩形。
    assert!(s.take_cut_for(&CaptureOutcome::Cancelled).is_none());
    let image = s.take_cut_for(&CaptureOutcome::CopyImage(rect)).unwrap();
    assert!(image.transparent);
}

#[test]
fn wheel_changes_the_level_and_clicking_again_keeps_it() {
    let mut s = picked_disc();
    assert!(s.handle_wheel(1));
    // 还没算完时再滚不会排队。
    assert!(s.handle_wheel(1));
    assert!(finish(&mut s));
    assert!(s.take_smart_job().is_none());
    let rect = s.selection.unwrap();
    assert!(near(rect, CARD), "{rect:?}");
    click(&mut s, 200, 60);
    assert!(s.take_smart_job().is_none());
    assert_eq!(s.selection, Some(rect));
    s.handle_wheel(-1);
    assert!(finish(&mut s));
    assert!(s.selection.unwrap().width < 70);
}

#[test]
fn changing_the_selection_falls_back_to_a_rectangle() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    assert!(s.region_frame().is_some_and(|(_, handles)| !handles));
    s.selection = Some(PhysicalRect::new(
        rect.x + 1,
        rect.y,
        rect.width,
        rect.height,
    ));
    assert!(s.cut().is_none());
    assert!(s.region_frame().is_some_and(|(_, handles)| handles));
    s.selection = Some(rect);
    key(&mut s, 'Q');
    assert!(!s.smart_on());
    assert_eq!(s.selection, Some(rect));
    assert!(s.cut().is_none());
}

#[test]
fn late_results_are_dropped() {
    let mut s = session();
    key(&mut s, 'Q');
    click(&mut s, DISC.0, DISC.1);
    let old = s.take_smart_job().unwrap();
    click(&mut s, 200, 60);
    s.selection = Some(CARD);
    assert!(s.on_double_click(PhysicalPoint::new(200, 60)).is_none());
    assert!(!s.finish_smart_job(old.run()));
    assert!(finish(&mut s));
    assert!(near(s.selection.unwrap(), CARD));

    s.handle_wheel(-1);
    let old = s.take_smart_job().unwrap();
    key(&mut s, 'Q');
    assert!(!s.finish_smart_job(old.run()));
}

#[test]
fn outline_becomes_an_editable_ring() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    key(&mut s, 'E');
    assert!(!s.smart_on() && s.cut().is_none());
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Polyline));
    let room = s.selection.unwrap();
    assert!(room.x < rect.x - 3 && room.bottom() > rect.bottom() + 3);
    let points = s.canvas.active_polyline().unwrap().to_vec();
    assert!(is_ring(&points) && points.len() <= 20, "{points:?}");
    // 拖首尾相接的那个顶点，圈不会断开。
    let to = PhysicalPoint::new(points[0].x + 5, points[0].y + 4);
    s.on_mouse_move(points[0]);
    s.on_left_down(points[0]);
    s.on_mouse_move(to);
    s.on_left_up(to);
    let moved = s.canvas.active_polyline().unwrap();
    assert_eq!((moved[0], moved[moved.len() - 1]), (to, to));
    assert!(s.canvas.undo());
    assert!(!s
        .canvas
        .items
        .iter()
        .any(|i| matches!(i, Annotation::Polyline { .. })));
}

#[test]
fn right_click_clears_the_object_first() {
    let mut s = picked_disc();
    assert!(s.on_right_click().is_none());
    assert!(s.selection.is_none() && s.cut().is_none());
}

/// 局部重画必须和整屏重画一模一样，变了的像素都要报给系统，否则会留残影。
#[test]
fn incremental_render_matches_full_render() {
    use crate::render::{
        render_monitor, render_monitor_incremental_with_external_panels as incremental,
        MonitorCache,
    };
    let mut s = session();
    let monitor = s.monitors[0].clone();
    let cache = MonitorCache::build(&s.snapshot, &monitor);
    let (mut inc, mut full) = (vec![0; 400 * 300 * 4], vec![0; 400 * 300 * 4]);
    let mut state = Default::default();
    let mut check = |s: &CaptureSession, step: &str| {
        let before = inc.clone();
        let out = incremental(s, &monitor, &cache, &mut inc, &mut state, false);
        render_monitor(s, &monitor, &cache, &mut full);
        for i in 0..400 * 300 {
            let (px, pt) = (
                i * 4..i * 4 + 4,
                PhysicalPoint::new(i as i32 % 400, i as i32 / 400),
            );
            assert_eq!(inc[px.clone()], full[px.clone()], "{step}: {pt:?}");
            let told =
                inc[px.clone()] == before[px] || out.dirty_rects.iter().any(|r| r.contains(pt));
            assert!(told, "{step}: {pt:?} 变了却没有报告");
        }
    };
    check(&s, "开始");
    key(&mut s, 'Q');
    check(&s, "打开");
    click(&mut s, DISC.0, DISC.1);
    check(&s, "计算中");
    finish(&mut s);
    check(&s, "选中圆");
    s.on_mouse_move(PhysicalPoint::new(300, 200));
    check(&s, "移动光标");
    s.handle_wheel(1);
    finish(&mut s);
    check(&s, "换到卡片");
    s.handle_wheel(-1);
    finish(&mut s);
    check(&s, "换回圆");
    let cut_rect = s.selection;
    s.selection = Some(PhysicalRect::new(90, 80, 80, 60));
    check(&s, "改成矩形");
    s.selection = cut_rect;
    check(&s, "回到物体");
    key(&mut s, 'E');
    check(&s, "描出轮廓");
    assert!(s.canvas.undo());
    check(&s, "撤销");
}
