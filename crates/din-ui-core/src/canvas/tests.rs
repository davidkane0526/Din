use super::types::{Annotation, LineStyle, ToolKind};
use super::AnnotationCanvas;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};
#[test]
fn text_edit_centers_caret_on_click_and_updates_when_resizing() {
    let mut canvas = AnnotationCanvas::default();
    canvas.select_tool(ToolKind::Text);
    let click = PhysicalPoint::new(200, 300);
    canvas.begin_draw(click);

    let edit = canvas.editing_text.as_ref().expect("editing_text active");
    assert_eq!(edit.anchor, click);
    assert!(
        edit.pos.y < click.y,
        "top-left render origin should sit above clicked caret center"
    );

    let pos_default = edit.pos.y;
    canvas.set_thickness_value(64.0);
    let pos_64 = canvas.editing_text.as_ref().unwrap().pos.y;
    assert!(
        pos_64 < pos_default,
        "larger font size must shift render origin higher to keep caret centered on click"
    );
}

#[test]
fn annotations_on_a_cutout_keep_its_transparency() {
    // 左半是半透明的蓝，右半全透明，横着画一条贯穿两边的红线。
    let bounds = PhysicalRect::new(100, 50, 40, 20);
    let mut frame = CapturedFrame::new(bounds, vec![255; 40 * 20 * 4]).unwrap();
    frame.transparent = true;
    for (i, p) in frame.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *p = if i % 40 < 20 {
            [200, 90, 7, 101]
        } else {
            [255, 255, 255, 0]
        };
    }
    let before = frame.clone();
    let mut canvas = AnnotationCanvas::default();
    canvas.items.push(Annotation::Polyline {
        points: vec![PhysicalPoint::new(105, 60), PhysicalPoint::new(135, 60)],
        controls: vec![None],
        color: Rgba::new(255, 0, 0, 255),
        thickness: 6.0,
        line_style: LineStyle::Solid,
    });
    canvas.composite_onto_frame(&mut frame);
    let px = |f: &CapturedFrame, x: usize, y: usize| f.bgra.as_chunks::<4>().0[y * 40 + x];
    assert_eq!(px(&frame, 10, 10), [0, 0, 255, 255]);
    assert_eq!(px(&frame, 30, 10), [0, 0, 255, 255]);
    // 没画到的地方一个字节都不变。
    for (x, y) in [(3, 2), (10, 2), (30, 2), (38, 18)] {
        assert_eq!(px(&frame, x, y), px(&before, x, y));
    }
    // 线的边缘有半透明像素，颜色是红的，没有混进黑底或白底。
    let soft = frame.bgra.as_chunks::<4>().0.iter().enumerate();
    for (i, p) in soft.filter(|(i, p)| i % 40 > 21 && (1..255).contains(&p[3])) {
        assert!(p[2] > 240 && p[0] < 15 && p[1] < 15, "{i} {p:?}");
    }
}
