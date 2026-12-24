use super::types::ToolKind;
use super::AnnotationCanvas;
use din_core::PhysicalPoint;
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
