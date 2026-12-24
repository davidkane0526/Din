use super::{CaptureOutcome, CaptureSession, SnapWindow};
use crate::canvas::{is_ring, Annotation, ToolKind};
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect, SnapElement};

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

/// 鼠标停在一点上，等后台都算完。
fn hover(s: &mut CaptureSession, x: i32, y: i32) {
    s.on_mouse_move(PhysicalPoint::new(x, y));
    let mut rounds = 0;
    while let Some(job) = s.take_smart_job() {
        s.finish_smart_job(job.run());
        rounds += 1;
        assert!(rounds < 10, "一直算不完");
    }
}

/// 鼠标移到圆上，点一下。
fn picked_disc() -> CaptureSession {
    let mut s = session();
    hover(&mut s, DISC.0, DISC.1);
    click(&mut s, DISC.0, DISC.1);
    s
}

/// 选中圆，再去掉背景。
fn cut_disc() -> CaptureSession {
    let mut s = picked_disc();
    key(&mut s, 'Q');
    assert!(finish(&mut s));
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

fn near(a: PhysicalRect, b: PhysicalRect) -> bool {
    let d = [
        a.x - b.x,
        a.y - b.y,
        a.right() - b.right(),
        a.bottom() - b.bottom(),
    ];
    d.iter().all(|v| v.abs() <= 1)
}

const DISC_RECT: PhysicalRect = PhysicalRect::new(100, 80, 61, 61);
const SCREEN: PhysicalRect = PhysicalRect::new(0, 0, 400, 300);

#[test]
fn hovering_highlights_the_object_and_a_click_selects_it() {
    let mut s = session();
    assert_eq!(s.hovered_snap, None);
    hover(&mut s, DISC.0, DISC.1);
    let rect = s.hovered_snap.unwrap();
    assert!(near(rect, DISC_RECT), "{rect:?}");
    // 在同一个物体上移动不用重算，移到空白背景上就不亮了。
    s.on_mouse_move(PhysicalPoint::new(DISC.0 + 9, DISC.1));
    assert!(s.take_smart_job().is_none());
    assert_eq!(s.hovered_snap, Some(rect));
    hover(&mut s, 300, 250);
    assert_eq!(s.hovered_snap, None);
    // 和普通元素一样：点一下得到矩形选区，能拖边，没有抠图。
    let s = picked_disc();
    assert_eq!(s.selection, Some(rect));
    assert!(s.cut().is_none());
    assert!(s.region_frame().is_some_and(|(_, handles)| handles));
}

#[test]
fn wheel_walks_from_the_object_to_what_surrounds_it() {
    let mut s = session();
    hover(&mut s, DISC.0, DISC.1);
    let disc = s.hovered_snap;
    assert!(s.handle_wheel(1));
    assert!(near(s.hovered_snap.unwrap(), CARD));
    // 外面几层算完、手抖一两个像素，都不会丢掉选好的层。
    hover(&mut s, DISC.0 + 1, DISC.1);
    assert!(near(s.hovered_snap.unwrap(), CARD));
    assert!(s.handle_wheel(-1));
    assert_eq!(s.hovered_snap, disc);
}

/// 从卡片移到圆上，新的还没算完时先亮着卡片，不闪回整个窗口。
#[test]
fn highlight_stays_while_the_next_object_is_found() {
    let mut s = session();
    hover(&mut s, 200, 60);
    assert!(near(s.hovered_snap.unwrap(), CARD));
    s.on_mouse_move(PhysicalPoint::new(DISC.0, DISC.1));
    assert!(near(s.hovered_snap.unwrap(), CARD));
    hover(&mut s, DISC.0, DISC.1);
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
}

#[test]
fn small_controls_keep_the_default_and_large_areas_yield_to_objects() {
    let at = PhysicalPoint::new(DISC.0, DISC.1);
    // 圆外面正好有个小按钮：默认还是按钮，往里滚才是圆。
    let button = PhysicalRect::new(90, 70, 90, 80);
    let mut s = session();
    s.snap_windows = vec![window(7, SCREEN, &[button])];
    hover(&mut s, at.x, at.y);
    assert_eq!(s.hovered_snap, Some(button));
    assert!(s.handle_wheel(-1));
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    for wanted in [button, CARD, SCREEN] {
        assert!(s.handle_wheel(1));
        assert!(near(s.hovered_snap.unwrap(), wanted));
    }
    // 只认得出一大块内容区时，默认就是里面的物体。
    let page = PhysicalRect::new(10, 10, 380, 280);
    let mut s = session();
    s.snap_windows = vec![window(7, SCREEN, &[page])];
    hover(&mut s, at.x, at.y);
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    // 和物体交错的元素不受影响，物体让开。
    let odd = PhysicalRect::new(120, 20, 250, 170);
    let mut s = session();
    s.snap_windows = vec![window(7, SCREEN, &[odd])];
    hover(&mut s, 200, 60);
    assert_eq!(s.hovered_snap, Some(odd));
}

/// 物体只在光标所在的窗口里找，Tab 切到只认窗口时不找。
#[test]
fn objects_stay_inside_the_window_under_the_cursor() {
    let front = PhysicalRect::new(0, 0, 150, 300);
    let mut s = session();
    s.snap_windows = vec![window(7, front, &[]), window(8, SCREEN, &[])];
    hover(&mut s, 80, 60);
    let rect = s.hovered_snap.unwrap();
    assert!(near(rect, PhysicalRect::new(60, 50, 90, 120)), "{rect:?}");
    s.toggle_snap_mode();
    assert_eq!(s.hovered_snap, Some(front));
    assert!(s.take_smart_job().is_none());
}

/// 贴图压在别的窗口的边上：选贴图里的物体，不受下面看不见的元素影响，也不去查它们。
#[test]
fn pins_hide_the_elements_behind_them() {
    let pin = PhysicalRect::new(60, 50, 200, 120);
    let behind = PhysicalRect::new(110, 0, 290, 300);
    let mut s = session();
    s.snap_windows = vec![window(0, pin, &[]), window(7, SCREEN, &[behind])];
    hover(&mut s, DISC.0, DISC.1);
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
    assert_eq!(s.snap_query_target(), None);
    assert!(s.handle_wheel(1));
    assert_eq!(s.hovered_snap, Some(pin));
    // 点在贴图的空白处，选中的是整张贴图。
    hover(&mut s, 220, 60);
    assert_eq!(s.hovered_snap, Some(pin));
}

#[test]
fn leaving_the_object_stops_the_search() {
    let mut s = session();
    s.on_mouse_move(PhysicalPoint::new(300, 250));
    let old = s.take_smart_job().unwrap();
    // 后台一次只做一件；还在同一片颜色上时让它算完。
    s.on_mouse_move(PhysicalPoint::new(310, 250));
    assert!(s.take_smart_job().is_none());
    s.on_mouse_move(PhysicalPoint::new(DISC.0, DISC.1));
    assert!(s.take_smart_job().is_none());
    s.finish_smart_job(old.run());
    assert_eq!(s.hovered_snap, None, "叫停的结果不算数");
    hover(&mut s, DISC.0, DISC.1);
    assert!(near(s.hovered_snap.unwrap(), DISC_RECT));
}

/// 停在按钮的字上：认出整个按钮，而且算一次就停，不会在后台一直转。
#[test]
fn resting_on_text_finds_the_button_once() {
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
        hover(&mut s, x, 95);
        assert_eq!(s.hovered_snap, Some(button), "{x}");
    }
}

#[test]
fn q_removes_the_background_and_restores_it() {
    let mut s = picked_disc();
    let rect = s.selection.unwrap();
    assert!(s.smart_hint().is_some_and(|h| h.contains('Q')));
    key(&mut s, 'Q');
    assert_eq!(s.selection, Some(rect));
    assert!(finish(&mut s));
    let cut = s.cut().unwrap();
    let alpha = |x, y| cut.pixel_at_global(PhysicalPoint::new(x, y)).unwrap().a;
    assert_eq!(alpha(DISC.0, DISC.1), 255);
    assert_eq!(alpha(cut.bounds.x, cut.bounds.y), 0);
    let shown = s.selection.unwrap();
    // 复制、保存、贴图用抠图；翻译用整块矩形。
    assert!(s.take_cut_for(&CaptureOutcome::Cancelled).is_none());
    let image = s.take_cut_for(&CaptureOutcome::CopyImage(shown)).unwrap();
    assert!(image.transparent);
    let mut s = cut_disc();
    key(&mut s, 'Q');
    assert_eq!(s.selection, Some(rect));
    assert!(s.cut().is_none());
    // 可以来回切。
    key(&mut s, 'Q');
    assert!(finish(&mut s) && s.cut().is_some());
}

/// 滚到外面一层再点，去掉的是那一层的背景，不是最里面的物体。
#[test]
fn q_cuts_the_level_that_was_selected() {
    let mut s = session();
    hover(&mut s, DISC.0, DISC.1);
    s.handle_wheel(1);
    click(&mut s, DISC.0, DISC.1);
    assert!(near(s.selection.unwrap(), CARD));
    key(&mut s, 'Q');
    assert!(finish(&mut s));
    let cut = s.cut().unwrap();
    assert!(near(cut.bounds, CARD), "{:?}", cut.bounds);
}

/// 外面几层还在算时就点了、按了 Q，也要等它让出来再去背景。
#[test]
fn q_waits_for_the_background_search() {
    let mut s = session();
    s.on_mouse_move(PhysicalPoint::new(DISC.0, DISC.1));
    finish(&mut s);
    let widen = s.take_smart_job().unwrap();
    click(&mut s, DISC.0, DISC.1);
    key(&mut s, 'Q');
    assert!(s.take_smart_job().is_none());
    s.finish_smart_job(widen.run());
    assert!(finish(&mut s));
    assert!(near(s.cut().unwrap().bounds, DISC_RECT));
}

#[test]
fn q_does_nothing_on_a_plain_rectangle() {
    let mut s = picked_disc();
    s.selection = Some(PhysicalRect::new(90, 80, 80, 60));
    assert!(s.smart_hint().is_none());
    key(&mut s, 'Q');
    assert!(s.take_smart_job().is_none() && s.cut().is_none());
}

#[test]
fn changing_the_selection_falls_back_to_a_rectangle() {
    let mut s = cut_disc();
    let rect = s.selection.unwrap();
    assert!(s.region_frame().is_some_and(|(_, handles)| !handles));
    s.selection = Some(CARD);
    assert!(s.cut().is_none());
    assert!(s.region_frame().is_some_and(|(_, handles)| handles));
    s.selection = Some(rect);
    assert!(s.cut().is_some());
}

#[test]
fn late_cuts_are_dropped() {
    let mut s = picked_disc();
    key(&mut s, 'Q');
    let old = s.take_smart_job().unwrap();
    s.selection = Some(CARD);
    assert!(!s.finish_smart_job(old.run()));
    assert_eq!(s.selection, Some(CARD));
    assert!(s.cut().is_none());
}

fn rings(s: &CaptureSession) -> Vec<Vec<PhysicalPoint>> {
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
fn tracing(selection: PhysicalRect) -> CaptureSession {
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
    assert!(!finish(&mut s), "选区不该变");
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
fn clicking_the_traced_object_again_moves_outward() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    let traced = rings(&s);
    assert_eq!(traced.len(), 1, "换成外面一层，不是再加一圈");
    assert!(near(around(&traced[0]), CARD), "{traced:?}");
    // 外面只剩背景：保持原样，以后还能再点。
    for _ in 0..2 {
        click(&mut s, DISC.0, DISC.1);
        finish(&mut s);
        assert_eq!(rings(&s), traced);
    }
    // 点别的物体是另加一圈。
    s.canvas.undo();
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    click(&mut s, 220, 60);
    finish(&mut s);
    assert_eq!(rings(&s).len(), 2);
}

/// 按钮这样的矮物体，点在离边十来个像素的地方也算点里面，不是抓线。
#[test]
fn small_objects_can_be_clicked_twice() {
    let mut s = tracing(PhysicalRect::new(20, 20, 350, 250));
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    click(&mut s, DISC.0 + 3, DISC.1 - DISC.2 + 9);
    finish(&mut s);
    assert!(near(around(&rings(&s)[0]), CARD));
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
fn tracing_a_cut_object_leaves_room_for_the_line() {
    let mut s = cut_disc();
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
    let mut s = cut_disc();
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
    s.on_mouse_move(PhysicalPoint::new(DISC.0, DISC.1));
    check(&s, "移到圆上");
    finish(&mut s);
    check(&s, "认出圆");
    finish(&mut s);
    check(&s, "补上外层");
    s.handle_wheel(1);
    check(&s, "换到卡片");
    s.handle_wheel(-1);
    check(&s, "换回圆");
    click(&mut s, DISC.0, DISC.1);
    check(&s, "选中圆");
    key(&mut s, 'Q');
    check(&s, "计算中");
    finish(&mut s);
    check(&s, "去掉背景");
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
    finish(&mut s);
    check(&s, "换到外层");
    assert!(s.canvas.undo());
    check(&s, "撤销");
}
