use super::types::{BoardMode, DockOrientation, DrawItem, DrawShapeKind, DrawTool, DRAW_COLORS};
use super::ScreenDrawState;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};
fn test_bounds() -> PhysicalRect {
    PhysicalRect::new(0, 0, 1920, 1080)
}

#[test]
fn pen_highlighter_shape_arrow_text_and_undo_redo_work() {
    let mut st = ScreenDrawState::new(test_bounds(), 1.0);
    // 1. Pen
    st.begin_pointer(PhysicalPoint::new(10, 10), 100);
    st.move_pointer(PhysicalPoint::new(50, 40), false, 110);
    assert!(st.end_pointer());
    assert_eq!(st.items.len(), 1);
    assert!(matches!(st.items[0], DrawItem::Pen { .. }));

    // 2. Highlighter
    st.select_tool(DrawTool::Highlighter);
    st.begin_pointer(PhysicalPoint::new(20, 20), 200);
    st.move_pointer(PhysicalPoint::new(100, 20), false, 210);
    assert!(st.end_pointer());
    assert!(matches!(st.items[1], DrawItem::Highlighter { .. }));

    // 3. Default Shape = Line (with 45 deg Shift snap)
    st.select_tool(DrawTool::Shape);
    assert_eq!(st.shape_kind, DrawShapeKind::Line);
    st.begin_pointer(PhysicalPoint::new(50, 50), 250);
    st.move_pointer(PhysicalPoint::new(110, 55), true, 260);
    assert!(st.end_pointer());
    match &st.items[2] {
        DrawItem::Line { start, end, .. } => {
            assert_eq!(end.y, start.y);
        }
        other => panic!("expected Line, got {other:?}"),
    }

    // 4. Rect with Shift snap -> square
    st.select_shape_kind(DrawShapeKind::Rect);
    st.begin_pointer(PhysicalPoint::new(100, 100), 300);
    st.move_pointer(PhysicalPoint::new(180, 130), true, 310);
    assert!(st.end_pointer());
    match &st.items[3] {
        DrawItem::Rect { start, end, .. } => {
            assert_eq!((end.x - start.x).abs(), (end.y - start.y).abs());
            assert_eq!(end.x - start.x, 80);
        }
        other => panic!("expected Rect, got {other:?}"),
    }

    // 5. Circle always enforces equal width/height even without Shift
    st.select_shape_kind(DrawShapeKind::Circle);
    st.begin_pointer(PhysicalPoint::new(120, 120), 350);
    st.move_pointer(PhysicalPoint::new(200, 150), false, 360);
    assert!(st.end_pointer());
    match &st.items[4] {
        DrawItem::Ellipse { start, end, .. } => {
            assert_eq!((end.x - start.x).abs(), (end.y - start.y).abs());
            assert_eq!(end.x - start.x, 80);
        }
        other => panic!("expected Circle Ellipse, got {other:?}"),
    }

    // 6. Arrow with Shift snap -> 45 deg
    st.select_shape_kind(DrawShapeKind::Arrow);
    st.begin_pointer(PhysicalPoint::new(200, 200), 400);
    st.move_pointer(PhysicalPoint::new(260, 205), true, 410);
    assert!(st.end_pointer());
    match &st.items[5] {
        DrawItem::Arrow { start, end, .. } => {
            assert_eq!(end.y, start.y);
        }
        other => panic!("expected Arrow, got {other:?}"),
    }

    // 7. Text
    st.select_tool(DrawTool::Text);
    st.begin_pointer(PhysicalPoint::new(300, 300), 500);
    st.push_text_char('D');
    st.push_text_char('i');
    st.push_text_char('n');
    assert!(st.commit_text());
    assert_eq!(st.items.len(), 7);

    // Undo / Redo / Clear
    assert!(st.undo());
    assert_eq!(st.items.len(), 6);
    assert!(st.redo());
    assert_eq!(st.items.len(), 7);
    assert!(st.clear_all());
    assert!(st.items.is_empty());
    assert!(st.undo());
    assert_eq!(st.items.len(), 7);
}

#[test]
fn shape_kind_cycle_and_dock_orientation_work() {
    let mut st = ScreenDrawState::new(test_bounds(), 1.0);
    assert_eq!(st.shape_kind, DrawShapeKind::Line);

    // First activation while on Pen selects Shape without advancing shape_kind
    st.activate_or_cycle_shape();
    assert_eq!(st.tool, DrawTool::Shape);
    assert_eq!(st.shape_kind, DrawShapeKind::Line);

    // Subsequent activations cycle Line -> Arrow -> Circle -> Ellipse -> Rect -> Line
    st.activate_or_cycle_shape();
    assert_eq!(st.shape_kind, DrawShapeKind::Arrow);
    st.activate_or_cycle_shape();
    assert_eq!(st.shape_kind, DrawShapeKind::Circle);
    st.activate_or_cycle_shape();
    assert_eq!(st.shape_kind, DrawShapeKind::Ellipse);
    st.activate_or_cycle_shape();
    assert_eq!(st.shape_kind, DrawShapeKind::Rect);
    st.activate_or_cycle_shape();
    assert_eq!(st.shape_kind, DrawShapeKind::Line);

    assert_eq!(
        DockOrientation::from_str_key("horizontal"),
        DockOrientation::Horizontal
    );
    assert_eq!(
        DockOrientation::from_str_key("other"),
        DockOrientation::Vertical
    );
    assert_eq!(
        DockOrientation::Vertical.toggle(),
        DockOrientation::Horizontal
    );
}

#[test]
fn eraser_removes_hit_item_and_laser_expires() {
    let mut st = ScreenDrawState::new(test_bounds(), 1.0);
    st.select_shape_kind(DrawShapeKind::Line);
    st.begin_pointer(PhysicalPoint::new(100, 100), 10);
    st.move_pointer(PhysicalPoint::new(200, 100), false, 20);
    st.end_pointer();
    assert_eq!(st.items.len(), 1);

    st.select_tool(DrawTool::Eraser);
    st.begin_pointer(PhysicalPoint::new(150, 103), 30);
    st.end_pointer();
    assert!(st.items.is_empty());

    // Laser expiration
    st.select_tool(DrawTool::Laser);
    st.begin_pointer(PhysicalPoint::new(50, 50), 1000);
    st.move_pointer(PhysicalPoint::new(80, 80), false, 1500);
    st.end_pointer();
    assert!(st.tick_laser(2000));
    assert_eq!(st.laser_strokes[0].points.len(), 2);
    assert!(st.tick_laser(2500));
    assert_eq!(st.laser_strokes[0].points.len(), 1);
    assert!(st.tick_laser(3000));
    assert!(st.laser_strokes.is_empty());
    assert!(!st.tick_laser(3010));
}

#[test]
fn click_through_board_and_spotlight_invariants() {
    let mut st = ScreenDrawState::new(test_bounds(), 1.0);
    st.set_board(BoardMode::Whiteboard);
    assert_eq!(st.board, BoardMode::Whiteboard);
    assert!(!st.click_through);

    // Enabling click-through on Whiteboard switches back to Transparent so user can see desktop
    st.toggle_click_through();
    assert!(st.click_through);
    assert_eq!(st.board, BoardMode::Transparent);

    // Spotlight radius clamps cleanly
    st.toggle_spotlight(PhysicalPoint::new(400, 300));
    assert!(st.spotlight.enabled);
    st.adjust_spotlight_radius(-50);
    assert!((st.spotlight.radius - 70.0).abs() < 1e-3);
    st.adjust_spotlight_radius(100);
    assert!((st.spotlight.radius - 420.0).abs() < 1e-3);
}

#[test]
fn select_size_and_ink_visibility_work() {
    let mut st = ScreenDrawState::new(test_bounds(), 1.0);
    assert!(!st.has_persistent_visual());

    st.select_size(2);
    assert_eq!(st.size_idx, 2);
    st.select_size(99);
    assert_eq!(st.size_idx, 2);

    st.begin_pointer(PhysicalPoint::new(10, 10), 10);
    st.move_pointer(PhysicalPoint::new(40, 40), false, 20);
    st.end_pointer();
    assert!(st.has_persistent_visual());

    st.toggle_ink_visible();
    assert!(!st.ink_visible);
    assert!(!st.has_persistent_visual());
    st.toggle_ink_visible();
    assert!(st.ink_visible);
    assert!(st.has_persistent_visual());
}

/// 白底上一个蓝色方块，外面套一张灰色卡片。
fn desktop(bounds: PhysicalRect) -> CapturedFrame {
    let mut bgra = Vec::new();
    for y in 0..bounds.height as i32 {
        for x in 0..bounds.width as i32 {
            let inside = |a: i32, b: i32| (a..b).contains(&x) && (a..b).contains(&y);
            bgra.extend(if inside(120, 200) {
                [230, 120, 40, 255]
            } else if inside(60, 260) {
                [200, 200, 200, 255]
            } else {
                [255, 255, 255, 255]
            });
        }
    }
    CapturedFrame::new(bounds, bgra).unwrap()
}

/// 点一下并等后台算完，返回提示。
fn trace_at(st: &mut ScreenDrawState, x: i32, y: i32) -> Option<&'static str> {
    st.begin_pointer(PhysicalPoint::new(x, y), 0);
    st.end_pointer();
    let bounds = st.bounds;
    if let Some(job) = st.take_trace_job() {
        st.finish_trace(job.run(|| Some(desktop(bounds))));
    }
    st.trace_hint.take()
}

fn traced_span(st: &ScreenDrawState) -> (i32, i32) {
    let Some(DrawItem::Pen { points, .. }) = st.items.last() else {
        panic!("expected an outline");
    };
    let xs = points.iter().map(|p| p.x);
    (xs.clone().min().unwrap(), xs.max().unwrap())
}

/// 副屏不在原点，画布坐标仍从 0 开始。
fn tracing() -> ScreenDrawState {
    let mut st = ScreenDrawState::new(PhysicalRect::new(-400, 100, 400, 320), 1.0);
    st.select_tool(DrawTool::Trace);
    st
}

#[test]
fn trace_fast_drag_uses_button_up_even_without_a_move_message() {
    let mut st = tracing();
    st.scale = 2.0;
    let mut frame = desktop(st.bounds);
    // 原方块右侧再放一块，按下、松开仅相隔 10 个物理像素。
    for row in &mut frame.bgra.as_chunks_mut::<{ 400 * 4 }>().0[120..200] {
        for p in row[202 * 4..242 * 4].as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[30, 130, 240, 255]);
        }
    }
    st.begin_pointer(PhysicalPoint::new(196, 160), 0);
    assert!(st.end_pointer_at(PhysicalPoint::new(206, 160)));
    let job = st.take_trace_job().unwrap();
    st.finish_trace(job.run(|| Some(frame)));
    assert_eq!(st.items.len(), 1);
    let (a, b) = traced_span(&st);
    assert!((a - 120).abs() <= 3 && (b - 242).abs() <= 3, "{a}..{b}");
    assert!(st.undo() && st.items.is_empty() && !st.can_undo());
}

#[test]
fn trace_outlines_the_object_then_the_next_larger_one() {
    let near = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() <= 2 && (a.1 - b.1).abs() <= 2;
    let mut st = tracing();
    // 第一次描好时说一下还能怎么调。
    assert!(trace_at(&mut st, 160, 160).is_some());
    assert_eq!(st.items.len(), 1);
    assert!(near(traced_span(&st), (120, 200)), "{:?}", traced_span(&st));

    assert!(st.trace_wheel(true));
    assert_eq!(st.trace_hint, None);
    assert_eq!(st.items.len(), 1);
    assert!(near(traced_span(&st), (60, 260)), "{:?}", traced_span(&st));

    // 外面只剩背景：给出提示，已经画好的不动。
    assert!(st.trace_wheel(true));
    assert!(st.trace_hint.take().is_some());
    assert_eq!(st.items.len(), 1);

    // 换过层也只算一步。
    assert!(st.undo());
    assert!(st.items.is_empty());
    assert!(!st.can_undo());
    // 撤销以后没有可调的，滚轮另作他用。
    assert!(!st.trace_wheel(true));
}

#[test]
fn traces_get_their_own_colors_and_follow_the_palette() {
    let mut st = tracing();
    trace_at(&mut st, 160, 160);
    assert_eq!(trace_at(&mut st, 80, 80), None);
    let colors: Vec<_> = st.items.iter().map(DrawItem::color).collect();
    assert_eq!(colors, [DRAW_COLORS[0], DRAW_COLORS[1]]);
    // 再点当前颜色是把刚描的改回来，不是隐藏这种颜色。
    st.select_or_toggle_color(0);
    assert_eq!(st.items[1].color(), DRAW_COLORS[0]);
    assert!(!st.hidden_colors[0]);
    st.select_size(2);
    assert!(matches!(st.items[1], DrawItem::Pen { thickness, .. } if thickness == 6.0));
    // 换成画笔以后，选颜色不再动描好的线。
    st.select_tool(DrawTool::Pen);
    st.select_color(3);
    assert_eq!(st.items[1].color(), DRAW_COLORS[0]);
}

#[test]
fn trace_reports_empty_background_and_drops_late_results() {
    let mut st = tracing();
    assert!(trace_at(&mut st, 10, 10).is_some());
    assert!(st.items.is_empty() && !st.can_undo());

    st.begin_pointer(PhysicalPoint::new(160, 160), 0);
    st.end_pointer();
    let job = st.take_trace_job().unwrap();
    st.select_tool(DrawTool::Pen);
    st.select_tool(DrawTool::Trace);
    let late = job.run(|| Some(desktop(PhysicalRect::new(0, 0, 400, 320))));
    st.finish_trace(late);
    assert_eq!(st.trace_hint, None);
    assert!(st.items.is_empty());
}

#[test]
fn trace_on_a_board_uses_the_drawing_instead_of_the_desktop() {
    let mut st = tracing();
    st.set_board(BoardMode::Whiteboard);
    st.select_shape_kind(DrawShapeKind::Rect);
    st.begin_pointer(PhysicalPoint::new(100, 100), 0);
    st.move_pointer(PhysicalPoint::new(300, 250), false, 1);
    st.end_pointer();
    st.select_tool(DrawTool::Trace);
    st.begin_pointer(PhysicalPoint::new(200, 180), 0);
    st.end_pointer();
    let result = st.take_trace_job().unwrap().run(|| panic!("no capture"));
    st.finish_trace(result);
    assert!(st.items.len() > 1);
}
