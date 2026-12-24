use super::types::{BoardMode, DockOrientation, DrawItem, DrawShapeKind, DrawTool};
use super::ScreenDrawState;
use din_core::{PhysicalPoint, PhysicalRect};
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
