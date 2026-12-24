use super::cut::{crop_frame, excise_strip, StripAxisMode, StripOrientation, StripSelection};
use super::viewport::ViewportTransform;
use super::{EditorTool, ImageEditorDoc};
use crate::canvas::ToolKind;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};
fn make_test_frame(w: u32, h: u32) -> CapturedFrame {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            bgra[i] = (x & 0xFF) as u8;
            bgra[i + 1] = (y & 0xFF) as u8;
            bgra[i + 2] = ((x + y) & 0xFF) as u8;
            bgra[i + 3] = 255;
        }
    }
    CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(100, 50, w, h),
        bgra,
    }
}

#[test]
fn excise_vertical_and_horizontal_strip_preserves_remaining_pixels() {
    let frame = make_test_frame(60, 40);

    // 纵向裁切中间列 20..35，保留 0..20 与 35..60（总宽 45）
    let v = excise_strip(
        &frame,
        StripSelection {
            orientation: StripOrientation::Vertical,
            start: 20,
            end: 35,
        },
    )
    .expect("vertical strip cut");
    assert_eq!((v.width(), v.height()), (45, 40));
    // 新坐标 x=19 仍为原 x=19，x=20 紧接原 x=35
    let p_left = ((5 * 45 + 19) * 4) as usize;
    let p_right = ((5 * 45 + 20) * 4) as usize;
    assert_eq!(v.bgra[p_left], 19);
    assert_eq!(v.bgra[p_right], 35);

    // 横向裁切中间行 10..22，保留 0..10 与 22..40（总高 28）
    let h = excise_strip(
        &frame,
        StripSelection {
            orientation: StripOrientation::Horizontal,
            start: 22,
            end: 10,
        },
    )
    .expect("horizontal strip cut");
    assert_eq!((h.width(), h.height()), (60, 28));
    let p_top = ((9 * 60 + 7) * 4) as usize;
    let p_bot = ((10 * 60 + 7) * 4) as usize;
    assert_eq!(h.bgra[p_top + 1], 9);
    assert_eq!(h.bgra[p_bot + 1], 22);
}

#[test]
fn crop_frame_extracts_exact_subregion() {
    let frame = make_test_frame(80, 60);
    let cropped = crop_frame(&frame, PhysicalRect::new(10, 12, 30, 20)).expect("crop");
    assert_eq!((cropped.width(), cropped.height()), (30, 20));
    assert_eq!(cropped.bgra[0], 10);
    assert_eq!(cropped.bgra[1], 12);
    let last = ((19 * 30 + 29) * 4) as usize;
    assert_eq!(cropped.bgra[last], 39);
    assert_eq!(cropped.bgra[last + 1], 31);
}

#[test]
fn zoom_around_point_keeps_anchor_image_pixel_fixed() {
    let canvas = PhysicalRect::new(14, 42, 900, 600);
    let mut vp = ViewportTransform::default();
    vp.fit_to_canvas(1581, 1805, canvas, 1.0);
    let anchor = PhysicalPoint::new(320, 240);
    let before = vp.client_to_image_f32(anchor, canvas, 1581, 1805);
    assert!(vp.zoom_around_point(1.25, anchor, canvas, 1581, 1805));
    let after = vp.client_to_image_f32(anchor, canvas, 1581, 1805);
    assert!((before.0 - after.0).abs() < 0.01);
    assert!((before.1 - after.1).abs() < 0.01);
}

#[test]
fn undo_redo_spans_both_annotations_and_strip_cut() {
    let mut doc = ImageEditorDoc::new(make_test_frame(100, 80));
    doc.select_tool(Some(EditorTool::Annotate(ToolKind::Step)));
    doc.canvas.begin_draw(PhysicalPoint::new(30, 30));
    assert_eq!(doc.canvas.items.len(), 1);

    doc.select_tool(Some(EditorTool::StripCut));
    doc.strip = Some(StripSelection {
        orientation: StripOrientation::Vertical,
        start: 40,
        end: 60,
    });
    assert!(doc.apply_pending_cut());
    assert_eq!(doc.width(), 80);
    assert!(doc.canvas.items.is_empty());

    // 再画一笔标注后依次撤销：先撤新标注 -> 再撤裁切恢复宽 100 与原标注
    doc.select_tool(Some(EditorTool::Annotate(ToolKind::Step)));
    doc.canvas.begin_draw(PhysicalPoint::new(10, 10));
    assert!(doc.undo());
    assert_eq!(doc.width(), 80);
    assert!(doc.undo());
    assert_eq!(doc.width(), 100);
    assert_eq!(doc.canvas.items.len(), 1);

    // 重做恢复裁切结果
    assert!(doc.redo());
    assert_eq!(doc.width(), 80);
}

#[test]
fn opens_with_no_tool_selected_and_toggles_strip_cut_via_toolbar() {
    let mut doc = ImageEditorDoc::new(make_test_frame(200, 400));
    // 打开后默认不选中任何工具，直接鼠标拖拽平移 + 滚轮缩放
    assert_eq!(doc.active_tool, None);

    // 点击工具栏图标进入裁剪模式，再次点击取消选中回到拖动模式
    doc.toggle_tool(EditorTool::StripCut);
    assert_eq!(doc.active_tool, Some(EditorTool::StripCut));
    doc.toggle_tool(EditorTool::StripCut);
    assert_eq!(doc.active_tool, None);

    // 切换为裁剪行后单击即可落选横向条带
    doc.set_strip_axis(StripAxisMode::Row);
    assert_eq!(doc.active_tool, Some(EditorTool::StripCut));
    doc.select_default_strip_at(PhysicalPoint::new(100, 180));
    let row_sel = doc.strip.expect("row strip");
    assert_eq!(row_sel.orientation, StripOrientation::Horizontal);
    assert!(row_sel.is_valid(doc.width(), doc.height()));

    // 切换为裁剪列时就地翻转为纵向整高条带
    doc.set_strip_axis(StripAxisMode::Column);
    let col_sel = doc.strip.expect("column strip");
    assert_eq!(col_sel.orientation, StripOrientation::Vertical);
    assert!(col_sel.is_valid(doc.width(), doc.height()));
}

#[test]
fn zoom_outside_image_keeps_center_without_drifting() {
    let canvas = PhysicalRect::new(14, 42, 900, 600);
    let mut vp = ViewportTransform::default();
    vp.fit_to_canvas(200, 600, canvas, 1.0);
    // 指针位于左侧空白点阵区，不应引起图像左右跑偏
    assert!(vp.zoom_around_point(1.5, PhysicalPoint::new(40, 200), canvas, 200, 600));
    assert!((vp.pan_x).abs() < 1e-3);
    assert!((vp.pan_y).abs() < 1e-3);
}
