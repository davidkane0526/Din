use super::super::state::{BoardMode, DrawShapeKind, ScreenDrawState, HIGHLIGHTER_ALPHA};
use super::{composite_dynamic_frame, render_static_layer};
use din_core::PhysicalPoint;
use din_core::PhysicalRect;

use super::super::state::{DrawTool, SPOTLIGHT_DIM_ALPHA};

#[test]
fn transparent_vs_click_through_and_board_backgrounds() {
    let bounds = PhysicalRect::new(0, 0, 80, 60);
    let mut st = ScreenDrawState::new(bounds, 1.0);
    let mut buf = vec![0u8; 80 * 60 * 4];

    render_static_layer(&st, &mut buf);
    assert_eq!(&buf[0..4], &[0, 0, 0, 1]);

    st.toggle_click_through();
    render_static_layer(&st, &mut buf);
    assert_eq!(&buf[0..4], &[0, 0, 0, 0]);

    st.set_board(BoardMode::Whiteboard);
    render_static_layer(&st, &mut buf);
    assert_eq!(&buf[0..4], &[0xFC, 0xFA, 0xF8, 255]);

    st.set_board(BoardMode::Blackboard);
    render_static_layer(&st, &mut buf);
    assert_eq!(&buf[0..4], &[0x27, 0x18, 0x11, 255]);
}

#[test]
fn highlighter_laser_and_spotlight_maintain_premul_invariants() {
    let bounds = PhysicalRect::new(0, 0, 160, 120);
    let mut st = ScreenDrawState::new(bounds, 1.0);
    st.select_tool(DrawTool::Highlighter);
    st.begin_pointer(PhysicalPoint::new(20, 40), 10);
    st.move_pointer(PhysicalPoint::new(80, 40), false, 20);
    st.move_pointer(PhysicalPoint::new(30, 40), false, 30);
    st.end_pointer();

    let mut static_buf = vec![0u8; 160 * 120 * 4];
    render_static_layer(&st, &mut static_buf);
    let off = (40 * 160 + 50) * 4;
    // 重叠往返处透明度仍严格受限于 HIGHLIGHTER_ALPHA + 背景 1
    assert!(static_buf[off + 3] <= HIGHLIGHTER_ALPHA + 2);
    for px in static_buf.as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }

    // Laser + Spotlight composite
    st.select_tool(DrawTool::Laser);
    st.begin_pointer(PhysicalPoint::new(100, 90), 1000);
    st.move_pointer(PhysicalPoint::new(130, 90), false, 1100);
    st.end_pointer();
    st.toggle_spotlight(PhysicalPoint::new(60, 60));
    st.spotlight.radius = 25.0;

    let mut dyn_buf = vec![0u8; 160 * 120 * 4];
    composite_dynamic_frame(&st, &static_buf, &mut dyn_buf, 1200, false);
    let center_off = (60 * 160 + 60) * 4;
    let corner_off = 0;
    assert!(dyn_buf[center_off + 3] <= 2);
    assert!(dyn_buf[corner_off + 3] >= SPOTLIGHT_DIM_ALPHA);
    for px in dyn_buf.as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
}

#[test]
fn ink_visible_false_hides_items_without_deleting() {
    let bounds = PhysicalRect::new(0, 0, 80, 60);
    let mut st = ScreenDrawState::new(bounds, 1.0);
    st.begin_pointer(PhysicalPoint::new(10, 10), 10);
    st.move_pointer(PhysicalPoint::new(50, 40), false, 20);
    st.end_pointer();
    assert_eq!(st.items.len(), 1);

    st.toggle_ink_visible();
    let mut buf = vec![0u8; 80 * 60 * 4];
    render_static_layer(&st, &mut buf);
    for px in buf.as_chunks::<4>().0 {
        assert_eq!(*px, [0, 0, 0, 1]);
    }
    assert_eq!(st.items.len(), 1);
}

#[test]
fn line_shape_renders_visible_premul_pixels() {
    let bounds = PhysicalRect::new(0, 0, 80, 60);
    let mut st = ScreenDrawState::new(bounds, 1.0);
    st.select_shape_kind(DrawShapeKind::Line);
    st.begin_pointer(PhysicalPoint::new(10, 30), 10);
    st.move_pointer(PhysicalPoint::new(70, 30), false, 20);
    assert!(st.end_pointer());

    let mut buf = vec![0u8; 80 * 60 * 4];
    render_static_layer(&st, &mut buf);
    let mid = (30 * 80 + 40) * 4;
    assert!(buf[mid + 3] > 200);
    for px in buf.as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
}
