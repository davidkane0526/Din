use super::super::state::{DockOrientation, DrawShapeKind, DrawTool, ScreenDrawState};
use super::layout::{ScreenDrawBarLayout, ToolbarBtn};
use super::{render_toolbar, toolbar_tooltip_spec};
use din_core::{PhysicalPoint, PhysicalRect};

#[test]
fn collapsed_vertical_and_horizontal_dock_layouts_render_cleanly() {
    let mut st = ScreenDrawState::new(PhysicalRect::new(0, 0, 1920, 1080), 1.0);
    let mut texts = Vec::new();

    // Collapsed icon (identical floating icon across orientations)
    let collapsed = ScreenDrawBarLayout::compute(1.0, false, DockOrientation::Horizontal);
    assert_eq!(collapsed.width, 32);
    assert_eq!(collapsed.height, 32);
    let mut cbuf = vec![0u8; collapsed.width as usize * collapsed.height as usize * 4];
    render_toolbar(
        &collapsed,
        &st,
        false,
        Some(ToolbarBtn::ToggleExpand),
        &mut cbuf,
        &mut texts,
    );
    assert!(cbuf.iter().any(|&b| b != 0));
    assert_eq!(
        collapsed.hit_test(PhysicalPoint::new(16, 16)),
        Some(ToolbarBtn::ToggleExpand)
    );

    // Expanded Epic Pen vertical dock
    let vertical = ScreenDrawBarLayout::compute(1.0, true, DockOrientation::Vertical);
    assert!(vertical.width < 130 && vertical.height > 320);
    let mut vbuf = vec![0u8; vertical.width as usize * vertical.height as usize * 4];
    render_toolbar(
        &vertical,
        &st,
        true,
        Some(ToolbarBtn::Tool(DrawTool::Pen)),
        &mut vbuf,
        &mut texts,
    );
    assert!(vbuf.iter().any(|&b| b != 0));
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0].text, "Din");
    assert_eq!(
        vertical.hit_test(PhysicalPoint::new(
            vertical.items[1].rect.x + 4,
            vertical.items[1].rect.y + 4
        )),
        Some(ToolbarBtn::ToggleOrientation)
    );

    // Expanded compact horizontal dock
    let horizontal = ScreenDrawBarLayout::compute(1.0, true, DockOrientation::Horizontal);
    assert!(horizontal.width > 550 && horizontal.width < 1000 && horizontal.height < 64);
    let mut hbuf = vec![0u8; horizontal.width as usize * horizontal.height as usize * 4];
    for kind in DrawShapeKind::ALL {
        st.select_shape_kind(kind);
        hbuf.fill(0);
        render_toolbar(
            &horizontal,
            &st,
            true,
            Some(ToolbarBtn::Tool(DrawTool::Shape)),
            &mut hbuf,
            &mut texts,
        );
        assert!(hbuf.iter().any(|&b| b != 0));
        let (tip, keys) = toolbar_tooltip_spec(
            ToolbarBtn::Tool(DrawTool::Shape),
            &st,
            true,
            DockOrientation::Horizontal,
        );
        assert!(tip.contains(kind.label()));
        assert_eq!(keys, &["4"]);
    }
}
