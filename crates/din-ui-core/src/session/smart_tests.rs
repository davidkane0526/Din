use super::{CaptureOutcome, CaptureSession, DragMode, Keep, SnapWindow, StyleWidget};
use crate::canvas::{is_ring, Annotation, ToolKind};
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect, SnapElement};

pub(super) const CARD: PhysicalRect = PhysicalRect::new(60, 50, 200, 120);
pub(super) const DISC: (i32, i32, i32) = (130, 110, 30);

/// 灰底上一张白卡片，卡片里一个红圆。
fn session() -> CaptureSession {
    let bounds = PhysicalRect::new(0, 0, 400, 300);
    let mut bgra = [0x80, 0x80, 0x80, 255].repeat(400 * 300);
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let pt = PhysicalPoint::new(i as i32 % 400, i as i32 / 400);
        if CARD.contains(pt) {
            *px = [250, 250, 250, 255];
        }
        // 边缘带抗锯齿，和真实画面一样。
        let (dx, dy) = ((pt.x - DISC.0) as f32, (pt.y - DISC.1) as f32);
        let a = (DISC.2 as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        for (v, disc) in px.iter_mut().zip([30.0, 30.0, 220.0]) {
            *v = (*v as f32 * (1.0 - a) + disc * a).round() as u8;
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

pub(super) fn click(s: &mut CaptureSession, x: i32, y: i32) {
    let pt = PhysicalPoint::new(x, y);
    s.on_mouse_move(pt);
    s.on_left_down(pt);
    s.on_left_up(pt);
}

pub(super) fn finish(s: &mut CaptureSession) {
    let job = s.take_smart_job().expect("应有后台计算");
    s.finish_smart_job(job.run());
}

fn move_to(s: &mut CaptureSession, x: i32, y: i32) {
    s.on_mouse_move(PhysicalPoint::new(x, y));
}

/// 往里滚一下，要在画面里找的话等它找完。
fn inward(s: &mut CaptureSession) -> bool {
    let changed = s.handle_wheel(-1);
    if let Some(job) = s.take_smart_job() {
        s.finish_smart_job(job.run());
    }
    changed
}

/// 鼠标移到圆上，往里滚一下。
fn found_disc() -> CaptureSession {
    let mut s = session();
    move_to(&mut s, DISC.0, DISC.1);
    assert!(inward(&mut s));
    s
}

/// 再点一下选中。
fn picked_disc() -> CaptureSession {
    let mut s = found_disc();
    click(&mut s, DISC.0, DISC.1);
    s
}

fn window(hwnd: isize, bounds: PhysicalRect, elements: &[PhysicalRect]) -> SnapWindow {
    let element = |(i, &rect): (usize, &PhysicalRect)| SnapElement {
        rect,
        parent: i.checked_sub(1),
    };
    SnapWindow {
        hwnd,
        bounds,
        elements: elements.iter().enumerate().map(element).collect(),
        is_popup: false,
    }
}

pub(super) fn near(a: PhysicalRect, b: PhysicalRect) -> bool {
    let d = [
        a.x - b.x,
        a.y - b.y,
        a.right() - b.right(),
        a.bottom() - b.bottom(),
    ];
    d.iter().all(|v| v.abs() <= 1)
}

pub(super) const DISC_RECT: PhysicalRect = PhysicalRect::new(100, 80, 61, 61);
const SCREEN: PhysicalRect = PhysicalRect::new(0, 0, 400, 300);

#[test]
fn an_object_is_found_by_the_wheel_and_captured_in_its_shape() {
    let mut s = session();
    move_to(&mut s, DISC.0, DISC.1);
    assert!(s.take_smart_job().is_none(), "只移动鼠标不分析画面");
    assert_eq!(s.hovered_snap, None);
    assert!(inward(&mut s));
    let rect = s.hovered_snap.unwrap();
    assert!(near(rect, DISC_RECT), "{rect:?}");
    assert!(s.cut().is_some(), "还没点就按形状高亮");
    // 在同一个物体上移动不变，移开就不亮了。
    move_to(&mut s, DISC.0 + 9, DISC.1);
    assert_eq!(s.hovered_snap, Some(rect));
    move_to(&mut s, 300, 250);
    assert_eq!(s.hovered_snap, None);
    // 点一下选中，截到的就是圆，四角是透明的。
    let mut s = picked_disc();
    assert_eq!(s.selection, Some(rect));
    assert!(s.region_frame().is_some_and(|(_, handles)| !handles));
    assert!(s.take_cut_for(&CaptureOutcome::Cancelled).is_none());
    let image = s.take_cut_for(&CaptureOutcome::CopyImage(rect)).unwrap();
    let alpha = |x, y| image.pixel_at_global(PhysicalPoint::new(x, y)).unwrap().a;
    assert!(image.transparent);
    assert_eq!((alpha(DISC.0, DISC.1), alpha(rect.x, rect.y)), (255, 0));
}

/// 没点选，直接回车复制高亮着的物体，也按形状来。
#[test]
fn copying_without_a_click_keeps_the_shape() {
    let mut s = found_disc();
    let outcome = s.confirm_copy().unwrap();
    assert!(s.take_cut_for(&outcome).is_some());
}

/// 先选元素，滚到最小的元素之后再往里，才轮到画面里的物体。
#[test]
fn elements_come_first_and_objects_last() {
    let page = PhysicalRect::new(10, 10, 380, 280);
    let button = PhysicalRect::new(90, 70, 90, 80);
    let mut s = session();
    s.snap_windows = vec![window(7, SCREEN, &[page, button])];
    move_to(&mut s, DISC.0, DISC.1);
    assert_eq!(s.hovered_snap, Some(button));
    assert!(s.handle_wheel(1) && s.handle_wheel(-1));
    assert!(s.take_smart_job().is_none(), "还有更小的元素时不找物体");
    assert!(inward(&mut s));
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    // 往外滚：元素和物体按大小一层层往外，再往里也是原路。
    let steps = [
        (button, false),
        (CARD, true),
        (page, false),
        (SCREEN, false),
    ];
    let check = |s: &CaptureSession, (rect, cut): (PhysicalRect, bool)| {
        assert!(near(s.hovered_snap.unwrap(), rect), "{:?}", s.hovered_snap);
        assert_eq!(s.cut().is_some(), cut);
    };
    for step in steps {
        assert!(s.handle_wheel(1));
        check(&s, step);
    }
    assert!(!s.handle_wheel(1));
    for step in steps.into_iter().rev().skip(1) {
        assert!(s.handle_wheel(-1));
        check(&s, step);
    }
    assert!(s.handle_wheel(-1));
    check(&s, (DISC_RECT, true));
    assert!(!s.handle_wheel(-1));
}

#[test]
fn wheel_walks_through_the_objects_around_it() {
    let mut s = found_disc();
    let disc = s.hovered_snap;
    assert!(s.handle_wheel(1));
    assert!(near(s.hovered_snap.unwrap(), CARD));
    move_to(&mut s, DISC.0 + 1, DISC.1);
    assert!(near(s.hovered_snap.unwrap(), CARD));
    assert!(s.handle_wheel(-1));
    assert_eq!(s.hovered_snap, disc);
    assert!(!s.handle_wheel(-1), "里面没有了");
    // 滚过最外一层，桌面上没有元素可选，回到什么也没选。
    assert!(s.handle_wheel(1) && s.handle_wheel(1));
    assert_eq!(s.hovered_snap, None);
    assert!(inward(&mut s));
    assert_eq!(s.hovered_snap, disc);
}

/// 网页里的圆角面板：元素给的是它的外框，再往里滚一下就按圆角截；停在字上也一样能滚到。
#[test]
fn a_rounded_panel_keeps_its_corners() {
    let panel = PhysicalRect::new(60, 40, 260, 200);
    let text = PhysicalRect::new(80, 60, 200, 14);
    let mut s = session();
    for (i, px) in (s.snapshot.bgra.as_chunks_mut::<4>().0.iter_mut()).enumerate() {
        let (x, y) = (i as i32 % 400, i as i32 / 400);
        let edge = |v: i32, a: i32, b: i32| (a + 16 - v).max(v - (b - 17)).max(0) as f32;
        let (dx, dy) = (
            edge(x, panel.x, panel.right()),
            edge(y, panel.y, panel.bottom()),
        );
        let a = (16.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        let gray = (252.0 - 18.0 * a * f32::from(panel.contains(PhysicalPoint::new(x, y)))) as u8;
        *px = [gray, gray, gray, 255];
        let row = text.contains(PhysicalPoint::new(x, y)) && x % 12 < 8;
        if row && (y % 4 < 2 || x % 12 < 2) {
            *px = [20, 20, 20, 255];
        }
    }
    s.snap_windows = vec![window(7, SCREEN, &[panel, text])];
    let corner = |s: &CaptureSession| {
        let cut = s.cut().expect("应当按形状截");
        assert!(near(cut.bounds, panel), "{:?}", cut.bounds);
        let alpha = |x, y| cut.pixel_at_global(PhysicalPoint::new(x, y)).unwrap().a;
        assert_eq!((alpha(panel.x + 2, panel.y + 2), alpha(200, 150)), (0, 255));
    };
    // 停在空白处。
    move_to(&mut s, 200, 150);
    assert_eq!(s.hovered_snap, Some(panel));
    assert!(inward(&mut s));
    corner(&s);
    assert!(s.handle_wheel(1));
    assert_eq!((s.hovered_snap, s.cut().is_some()), (Some(panel), false));
    // 停在字上：一直往外滚，也会经过它。
    move_to(&mut s, 5, 5);
    move_to(&mut s, 129, 66);
    assert_eq!(s.hovered_snap, Some(text));
    assert!(inward(&mut s));
    for _ in 0..6 {
        if s.cut().is_some_and(|c| near(c.bounds, panel)) {
            break;
        }
        assert!(s.handle_wheel(1));
    }
    corner(&s);
}

#[test]
fn nothing_smaller_is_said_once() {
    let mut s = session();
    s.snap_windows = vec![window(7, SCREEN, &[])];
    move_to(&mut s, 300, 250);
    assert!(inward(&mut s));
    assert_eq!(s.hovered_snap, Some(SCREEN));
    assert!(s.smart_hint().is_some());
    assert!(!inward(&mut s), "同一个地方不再反复找");
    move_to(&mut s, 301, 250);
    assert!(s.smart_hint().is_none());
}

/// 物体只在光标所在的窗口里找，Tab 切到只认窗口时不找。
#[test]
fn objects_stay_inside_the_window_under_the_cursor() {
    let front = PhysicalRect::new(0, 0, 150, 300);
    let mut s = session();
    s.snap_windows = vec![window(7, front, &[]), window(8, SCREEN, &[])];
    move_to(&mut s, 80, 60);
    inward(&mut s);
    let rect = s.hovered_snap.unwrap();
    assert!(near(rect, PhysicalRect::new(60, 50, 90, 120)), "{rect:?}");
    s.toggle_snap_mode();
    assert_eq!(s.hovered_snap, Some(front));
    assert!(!inward(&mut s));
}

/// 贴图压在别的窗口的边上：选贴图里的物体，不受下面看不见的元素影响，也不去查它们。
#[test]
fn pins_hide_the_elements_behind_them() {
    let pin = PhysicalRect::new(60, 50, 200, 120);
    let behind = PhysicalRect::new(110, 0, 290, 300);
    let mut s = session();
    s.snap_windows = vec![window(0, pin, &[]), window(7, SCREEN, &[behind])];
    move_to(&mut s, DISC.0, DISC.1);
    assert_eq!(s.hovered_snap, Some(pin));
    assert_eq!(s.snap_query_target(), None);
    inward(&mut s);
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    assert!(s.handle_wheel(1));
    assert_eq!(s.hovered_snap, Some(pin));
}

#[test]
fn leaving_or_clicking_cancels_the_search() {
    let mut s = session();
    move_to(&mut s, DISC.0, DISC.1);
    assert!(s.handle_wheel(-1));
    let old = s.take_smart_job().unwrap();
    // 手抖一两个像素不打断，还在找时再滚也不重来。
    move_to(&mut s, DISC.0 + 2, DISC.1);
    assert!(s.smart_busy());
    s.finish_smart_job(old.run());
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    for away in [true, false] {
        let mut s = session();
        move_to(&mut s, DISC.0, DISC.1);
        s.handle_wheel(-1);
        let old = s.take_smart_job().unwrap();
        if away {
            move_to(&mut s, 300, 250);
        } else {
            s.selection = Some(CARD);
            click(&mut s, 20, 20);
        }
        assert!(!s.smart_busy());
        let before = (s.selection, s.hovered_snap);
        s.finish_smart_job(old.run());
        assert_eq!((s.selection, s.hovered_snap), before, "晚到的结果不算数");
    }
}

/// 停在按钮的字上，往里滚也能认出整个按钮。
#[test]
fn text_belongs_to_its_button() {
    let mut s = session();
    let button = PhysicalRect::new(100, 80, 80, 30);
    for y in 0..300 {
        for x in 0..400 {
            let pt = PhysicalPoint::new(x, y);
            let stroke = (92..98).contains(&y) && (120..160).contains(&x) && x % 8 < 2;
            let color = match (stroke, button.contains(pt)) {
                (true, _) => [255, 255, 255, 255],
                (_, true) => [200, 90, 20, 255],
                _ => [240, 240, 240, 255],
            };
            let i = (y * 400 + x) as usize * 4;
            s.snapshot.bgra[i..i + 4].copy_from_slice(&color);
        }
    }
    for x in 118..130 {
        move_to(&mut s, 5, 5);
        move_to(&mut s, x, 95);
        inward(&mut s);
        assert!(s.hovered_snap.is_some_and(|r| near(r, button)), "{x}");
    }
}

#[test]
fn q_switches_between_the_shape_and_a_rectangle() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    assert!(s.smart_hint().is_some_and(|h| h.contains('Q')));
    key(&mut s, 'Q');
    assert_eq!(s.selection, Some(rect));
    assert!(s.cut().is_none());
    assert!(s.take_cut_for(&CaptureOutcome::CopyImage(rect)).is_none());
    // 普通矩形可以拖边。
    assert!(s.region_frame().is_some_and(|(_, handles)| handles));
    key(&mut s, 'Q');
    assert!(s.cut().is_some());
    // 还没点选时也能切。
    let mut s = found_disc();
    key(&mut s, 'Q');
    assert!(s.cut().is_none());
    click(&mut s, DISC.0, DISC.1);
    assert!(s.selection == Some(rect) && s.cut().is_none());
}

/// 滚到外面一层再点，截到的是那一层。
#[test]
fn the_level_that_was_shown_is_captured() {
    let mut s = found_disc();
    s.handle_wheel(1);
    click(&mut s, DISC.0, DISC.1);
    let cut = s.cut().unwrap();
    assert!(near(cut.bounds, CARD), "{:?}", cut.bounds);
}

#[test]
fn changing_the_selection_falls_back_to_a_rectangle() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    s.selection = Some(CARD);
    assert!(s.cut().is_none() && s.smart_hint().is_none());
    key(&mut s, 'Q');
    s.selection = Some(rect);
    assert!(s.cut().is_some());
}

pub(super) fn rings(s: &CaptureSession) -> Vec<Vec<PhysicalPoint>> {
    let points = |a: &Annotation| match a {
        Annotation::Polyline { points, .. } => Some(points.clone()),
        _ => None,
    };
    s.canvas.items.iter().filter_map(points).collect()
}

fn around(points: &[PhysicalPoint]) -> PhysicalRect {
    let (xs, ys) = (points.iter().map(|p| p.x), points.iter().map(|p| p.y));
    PhysicalRect::from_ltrb(
        xs.clone().min().unwrap(),
        ys.clone().min().unwrap(),
        xs.max().unwrap(),
        ys.max().unwrap(),
    )
}

/// 先拉一个普通选区，再选描边工具。
pub(super) fn tracing(selection: PhysicalRect) -> CaptureSession {
    let mut s = session();
    s.selection = Some(selection);
    s.select_arrow_group_tool(ToolKind::Trace);
    s
}

#[test]
fn trace_tool_draws_the_edge_of_the_clicked_object() {
    let room = PhysicalRect::new(20, 20, 350, 250);
    let mut s = tracing(room);
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    assert_eq!(s.selection, Some(room));
    let ring = rings(&s).pop().unwrap();
    assert!(is_ring(&ring) && ring.len() <= 20, "{ring:?}");
    assert!(near(around(&ring), PhysicalRect::new(100, 80, 61, 61)));
    // 拖首尾相接的那个顶点，圈不会断开。
    let to = PhysicalPoint::new(ring[0].x + 5, ring[0].y + 4);
    s.on_mouse_move(ring[0]);
    s.on_left_down(ring[0]);
    s.on_mouse_move(to);
    s.on_left_up(to);
    let moved = s.canvas.active_polyline().unwrap();
    assert_eq!((moved[0], moved[moved.len() - 1]), (to, to));
    // 改过的那一圈不会被下一次点击换掉。
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    assert_eq!(rings(&s).len(), 2);
    assert!(s.canvas.undo() && s.canvas.undo());
    assert!(rings(&s).is_empty());
}

#[test]
fn scrolling_moves_the_new_outline_between_layers() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    click(&mut s, DISC.0, DISC.1);
    // 还没算完就滚，不能误调粗细。
    let thickness = s.canvas.thickness;
    s.handle_wheel(1);
    finish(&mut s);
    let inner = rings(&s);
    s.handle_wheel(1);
    let outer = rings(&s);
    assert_eq!(outer.len(), 1, "换成外面一层，不是再加一圈");
    assert!(near(around(&outer[0]), CARD), "{outer:?}");
    // 到头了：保持原样，粗细也不变。
    s.handle_wheel(1);
    assert_eq!(rings(&s), outer);
    s.handle_wheel(-1);
    assert_eq!(rings(&s), inner);
    assert_eq!(s.canvas.thickness, thickness);
    // 停在样式条上时滚轮仍调粗细。
    s.hovered_style = Some(StyleWidget::ActiveSwatch);
    s.handle_wheel(1);
    assert_eq!(rings(&s), inner);
    assert!(s.canvas.thickness > thickness);
}

#[test]
fn each_click_adds_an_outline_in_another_color() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    // 不等前一个算完就点下一个，两个都要有。
    click(&mut s, DISC.0, DISC.1);
    click(&mut s, 220, 60);
    finish(&mut s);
    finish(&mut s);
    assert_eq!(rings(&s).len(), 2);
    let colors: Vec<_> = s.canvas.items.iter().map(|i| i.color()).collect();
    assert_eq!(colors[0], Some(s.canvas.color));
    assert_ne!(colors[0], colors[1]);
    // 再点第一个只是选中它，滚轮调的就是它。
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    assert_eq!(rings(&s).len(), 2);
    s.handle_wheel(1);
    assert!(near(around(&rings(&s)[0]), CARD));
    assert_eq!(s.canvas.items[0].color(), colors[0]);
}

#[test]
fn dragging_across_objects_outlines_them_as_one() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    let to = PhysicalPoint::new(CARD.x + 8, DISC.1);
    s.on_mouse_move(PhysicalPoint::new(DISC.0, DISC.1));
    s.on_left_down(PhysicalPoint::new(DISC.0, DISC.1));
    for x in (to.x..DISC.0).rev().step_by(5) {
        s.on_mouse_move(PhysicalPoint::new(x, to.y));
    }
    assert!(s.canvas.draft.is_some(), "松开前看得到路径");
    s.on_left_up(to);
    assert!(s.canvas.draft.is_none());
    finish(&mut s);
    let traced = rings(&s);
    assert_eq!(traced.len(), 1);
    assert!(near(around(&traced[0]), CARD), "{traced:?}");
}

/// 按钮这样的矮物体，点在离边十来个像素的地方也算点里面，不是抓线。
#[test]
fn small_objects_can_be_clicked_twice() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    click(&mut s, DISC.0 + 3, DISC.1 - DISC.2 + 9);
    assert!(matches!(s.drag, DragMode::Idle));
    finish(&mut s);
    assert_eq!(rings(&s).len(), 1, "同一个物体不重复描");
}

/// 描的线贴着选区两边时没有余地可拖，不能因此崩溃。
#[test]
fn dragging_an_outline_as_wide_as_the_selection_is_safe() {
    let mut s = tracing(DISC_RECT);
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    let before = rings(&s);
    let grab = PhysicalPoint::new(before[0][0].x, before[0][0].y);
    let tight = PhysicalRect::new(110, 90, 20, 20);
    let controls = vec![None; before[0].len() - 1];
    s.canvas
        .translate_active_polyline(&before[0], &controls, grab.x, grab.y, tight);
    assert_eq!(rings(&s), before);
}

#[test]
fn trace_stays_inside_the_selection_and_skips_the_background() {
    let room = PhysicalRect::new(130, 20, 200, 200);
    let mut s = tracing(room);
    click(&mut s, 300, 200);
    finish(&mut s);
    assert!(rings(&s).is_empty(), "空白背景没有边缘");
    click(&mut s, DISC.0 + 5, DISC.1);
    finish(&mut s);
    let ring = around(&rings(&s)[0]);
    assert!((ring.x - 130).abs() <= 1 && (ring.right() - 161).abs() <= 1);
    // 算完之前换了工具，结果作废。
    click(&mut s, 220, 60);
    let job = s.take_smart_job().unwrap();
    s.select_arrow_group_tool(ToolKind::Arrow);
    s.finish_smart_job(job.run());
    assert_eq!(rings(&s).len(), 1);
}

#[test]
pub(super) fn tracing_a_cut_object_leaves_room_for_the_line() {
    let mut s = picked_disc();
    let tight = s.selection.unwrap();
    s.select_arrow_group_tool(ToolKind::Trace);
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    let room = s.selection.unwrap();
    assert!(room.x < tight.x - 2 && room.bottom() > tight.bottom() + 2);
    let cut = s.cut().expect("仍是抠图");
    let alpha = |p: PhysicalPoint| cut.pixel_at_global(p).unwrap().a;
    assert_eq!(alpha(PhysicalPoint::new(DISC.0, DISC.1)), 255);
    assert_eq!(alpha(PhysicalPoint::new(room.x, room.y)), 0);
    assert_eq!(rings(&s).len(), 1);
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
    move_to(&mut s, DISC.0, DISC.1);
    check(&s, "移到圆上");
    s.handle_wheel(-1);
    check(&s, "计算中");
    finish(&mut s);
    check(&s, "认出圆");
    s.handle_wheel(1);
    check(&s, "换到卡片");
    s.handle_wheel(-1);
    check(&s, "换回圆");
    key(&mut s, 'Q');
    check(&s, "换成矩形");
    key(&mut s, 'Q');
    click(&mut s, DISC.0, DISC.1);
    check(&s, "选中圆");
    s.on_mouse_move(PhysicalPoint::new(300, 200));
    check(&s, "移动光标");
    let cut_rect = s.selection;
    s.selection = Some(PhysicalRect::new(90, 80, 80, 60));
    check(&s, "改成矩形");
    s.selection = cut_rect;
    check(&s, "回到物体");
    s.select_arrow_group_tool(ToolKind::Trace);
    check(&s, "选描边工具");
    click(&mut s, DISC.0, DISC.1);
    check(&s, "描边计算中");
    finish(&mut s);
    check(&s, "描出边缘");
    click(&mut s, DISC.0, DISC.1);
    check(&s, "换到外层");
    for keep in [Keep::Object, Keep::Edge, Keep::All, Keep::Edge] {
        s.set_keep(keep);
        check(&s, keep.label());
    }
    s.key_down(b'Z' as u16, true, false, false);
    check(&s, "撤销");
}
