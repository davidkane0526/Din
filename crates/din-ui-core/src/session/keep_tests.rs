//! 描边之后只留物体或只留边线，以及滚轮换选项。

use super::smart_tests::{click, finish, near, rings, tracing, CARD, DISC, DISC_RECT};
use super::{CaptureOutcome, CaptureSession, Keep, StylePopover, StyleWidget};
use super::{ToolbarAction, ToolbarMenu};
use crate::canvas::{is_ring, Annotation, ArrowStyle, LineStyle, ShapeKind, StrokeMode, ToolKind};
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};

const ROOM: PhysicalRect = PhysicalRect::new(20, 20, 350, 250);

fn traced_disc() -> CaptureSession {
    let mut s = tracing(ROOM);
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    s
}

fn pinned(s: &mut CaptureSession) -> CapturedFrame {
    let outcome = s.confirm_pin().unwrap();
    assert!(matches!(outcome, CaptureOutcome::PinImage(_)));
    s.take_cut_for(&outcome).expect("应当只截物体")
}

fn alpha(f: &CapturedFrame, x: i32, y: i32) -> u8 {
    f.pixel_at_global(PhysicalPoint::new(x, y))
        .map_or(0, |p| p.a)
}

#[test]
fn only_the_traced_object_is_exported() {
    let mut s = traced_disc();
    let outcome = s.confirm_save().unwrap();
    assert!(s.take_cut_for(&outcome).is_none(), "默认仍是整张");
    let bar = s.toolbar_layout().unwrap().bar_rect;
    s.set_keep(Keep::Object);
    let image = pinned(&mut s);
    // 比圆大一圈线宽，圆里是原来的画面，圆外透明。
    let pad = (s.canvas.thickness / 2.0).ceil() as i32 + 1;
    let want = PhysicalRect::from_ltrb(
        DISC_RECT.x - pad,
        DISC_RECT.y - pad,
        DISC_RECT.right() + pad,
        DISC_RECT.bottom() + pad,
    );
    assert!(near(image.bounds, want), "{:?}", image.bounds);
    assert_eq!(alpha(&image, DISC.0, DISC.1), 255);
    assert_eq!(alpha(&image, DISC_RECT.x + 2, DISC_RECT.y + 2), 0);
    let red = image.pixel_at_global(PhysicalPoint::new(DISC.0, DISC.1));
    assert!(red.is_some_and(|p| p.r > 200 && p.g < 60));
    assert_eq!(s.toolbar_layout().unwrap().bar_rect, bar, "工具栏不跑");
    s.set_keep(Keep::All);
    assert_eq!(s.selection, Some(ROOM));
    assert!(s.cut().is_none());
}

#[test]
fn only_the_edge_is_exported() {
    let mut s = traced_disc();
    s.set_keep(Keep::Edge);
    let mut image = pinned(&mut s);
    assert!(image.bgra.chunks(4).all(|p| p[3] == 0));
    s.canvas.composite_onto_frame(&mut image);
    let ring = rings(&s)[0][0];
    assert!(alpha(&image, ring.x, ring.y) > 200, "边线画在透明底上");
    assert_eq!(alpha(&image, DISC.0, DISC.1), 0);
}

/// 先选好只留物体再点，点别的物体、换层、撤销都跟着变。
#[test]
fn the_kept_part_follows_the_lines() {
    let mut s = tracing(ROOM);
    s.set_keep(Keep::Object);
    assert_eq!(s.selection, Some(ROOM));
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    let disc = s.selection.unwrap();
    assert!(disc.width < 80);
    // 圆外面、原来选区里面的地方还能接着点。
    click(&mut s, 220, 60);
    finish(&mut s);
    assert_eq!(rings(&s).len(), 2);
    let both = pinned(&mut s);
    assert!(both.bounds.width >= CARD.width);
    assert_eq!(alpha(&both, DISC.0, DISC.1), 255, "卡片里的圆不是洞");
    s.canvas.undo();
    s.sync_keep();
    assert_eq!(s.selection, Some(disc));
    s.key_down(b'Z' as u16, true, false, false);
    assert!(rings(&s).is_empty());
    assert_eq!(s.selection, Some(ROOM), "没有线了就是整张");
    click(&mut s, DISC.0, DISC.1);
    finish(&mut s);
    s.handle_wheel(1);
    assert!(s.selection.unwrap().width > CARD.width, "换到外面的卡片");
}

/// 手工把一个顶点拖远，留下来的部分跟着大。
#[test]
fn a_corrected_line_is_what_counts() {
    let mut s = traced_disc();
    s.set_keep(Keep::Object);
    let before = s.selection.unwrap();
    let ring = s.canvas.active_polyline().unwrap().to_vec();
    assert!(is_ring(&ring));
    let top = *ring.iter().min_by_key(|p| p.y).unwrap();
    s.on_mouse_move(top);
    s.on_left_down(top);
    let to = PhysicalPoint::new(top.x, top.y - 40);
    s.on_mouse_move(to);
    s.on_left_up(to);
    let after = s.selection.unwrap();
    assert!((before.y - after.y - 40).abs() <= 2, "{before:?} {after:?}");
    assert_eq!(after.bottom(), before.bottom());
}

/// 洞不留，自己画反方向的圈也不影响，斜边半透明。
#[test]
fn holes_stay_open_and_slanted_edges_are_smooth() {
    let mut s = tracing(ROOM);
    let p = PhysicalPoint::new;
    let outer = vec![p(60, 50), p(160, 50), p(110, 150), p(60, 50)];
    let hole = vec![p(100, 70), p(110, 90), p(120, 70), p(100, 70)];
    s.canvas
        .items
        .extend([outer, hole].map(|points| Annotation::Polyline {
            controls: vec![None; points.len() - 1],
            points,
            color: s.canvas.color,
            thickness: s.canvas.thickness,
            line_style: LineStyle::Solid,
        }));
    s.set_keep(Keep::Object);
    let image = pinned(&mut s);
    assert_eq!(alpha(&image, 80, 60), 255);
    assert_eq!(alpha(&image, 110, 75), 0, "中间是洞");
    assert_eq!(alpha(&image, 62, 120), 0);
    assert!(
        (120..=136).contains(&alpha(&image, 110, 50)),
        "边线穿过像素中间"
    );
    let slanted = (60..90).any(|x| (1..255).contains(&alpha(&image, x, 80)));
    assert!(slanted);
}

#[test]
fn a_new_selection_starts_over() {
    let mut s = traced_disc();
    s.set_keep(Keep::Object);
    s.canvas.active_tool = None;
    let (from, to) = (PhysicalPoint::new(5, 200), PhysicalPoint::new(80, 280));
    s.on_left_down(from);
    s.on_mouse_move(to);
    s.on_left_up(to);
    assert_eq!(s.keep(), Keep::All);
    assert!(s.cut().is_none() && s.kept_area().is_none());
}

fn over(s: &mut CaptureSession, widget: StyleWidget) {
    let bar = s.style_bar_layout().unwrap();
    let item = bar.items.iter().find(|i| i.widget == widget).unwrap();
    let r = item.rect;
    s.on_mouse_move(PhysicalPoint::new(r.x + 4, r.y + 4));
    assert_eq!(s.hovered_style, Some(widget));
}

#[test]
fn wheel_steps_through_drop_downs() {
    let mut s = tracing(ROOM);
    s.canvas.select_tool(ToolKind::Arrow);
    over(&mut s, StyleWidget::ArrowStylePill);
    let first = s.canvas.arrow_style;
    let at = ArrowStyle::ALL.iter().position(|&a| a == first).unwrap();
    let thickness = s.canvas.thickness;
    assert!(s.handle_wheel(-1));
    assert_eq!(s.canvas.arrow_style, ArrowStyle::ALL[at + 1]);
    assert!(s.handle_wheel(1));
    assert_eq!(s.canvas.arrow_style, first);
    assert_eq!(s.canvas.thickness, thickness, "不再顺带改粗细");
    // 展开着也能滚，滚到头停住，菜单不收起。
    s.select_arrow_group_tool(ToolKind::Trace);
    s.on_mouse_move(PhysicalPoint::new(30, 30));
    s.style_popover = StylePopover::LineStyle;
    for _ in 0..9 {
        s.handle_wheel(-1);
    }
    assert_eq!(Some(&s.canvas.line_style), LineStyle::ALL.last());
    assert!(!s.handle_wheel(-1));
    assert_eq!(s.style_popover, StylePopover::LineStyle);
    s.style_popover = StylePopover::None;
    over(&mut s, StyleWidget::Keep(Keep::All));
    assert!(s.handle_wheel(-1));
    assert_eq!(s.keep(), Keep::Object);
    // 不在下拉上时，照旧改粗细。
    s.canvas.select_tool(ToolKind::Eraser);
    s.canvas.eraser_mode = StrokeMode::Brush;
    s.on_mouse_move(PhysicalPoint::new(30, 30));
    assert!(s.handle_wheel(1));
}

#[test]
fn wheel_switches_grouped_tools() {
    let mut s = tracing(ROOM);
    s.hovered_action = Some(ToolbarAction::ToggleArrowMenu);
    s.arrow_group_tool = ToolKind::Arrow;
    assert!(s.handle_wheel(-1));
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Polyline));
    assert!(s.handle_wheel(-1));
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Trace));
    assert_eq!(s.arrow_group_tool, ToolKind::Trace);
    assert!(!s.handle_wheel(-1), "到头就停");
    s.toolbar_menu = ToolbarMenu::TextGroup;
    assert!(s.handle_wheel(-1));
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Watermark));
    assert_eq!(s.toolbar_menu, ToolbarMenu::TextGroup);
    s.toolbar_menu = ToolbarMenu::None;
    s.hovered_action = Some(ToolbarAction::Tool(ToolKind::Shape));
    s.canvas.shape_kind = ShapeKind::Circle;
    assert!(s.handle_wheel(1));
    assert_eq!(s.canvas.shape_kind, ShapeKind::Line);
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Shape));
}
