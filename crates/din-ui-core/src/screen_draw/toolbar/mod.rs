//! Epic Pen 风格桌面悬浮图标与双方向（竖向/横向）展开工具坞布局及自绘渲染。

mod layout;

pub use self::layout::{ScreenDrawBarLayout, ToolbarBtn, ToolbarHit};
use super::state::{
    BoardMode, DockOrientation, DrawShapeKind, DrawTool, ScreenDrawState, DRAW_COLORS,
};
use crate::canvas::ToolKind;
use crate::icons::{
    draw_board_icon, draw_chevron_icon, draw_cursor_pointer_icon, draw_din_mark, draw_eye_icon,
    draw_highlighter_icon, draw_laser_icon, draw_layout_orientation_icon, draw_line_icon,
    draw_oval_icon, draw_redo_icon, draw_shape_ellipse_icon, draw_spotlight_icon,
    draw_toolbar_icon_sized, draw_trash_icon, fill_triangle_aa, DIN_MARK_NAVY,
};
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, DANGER, WHITE};
use din_core::{tr, PhysicalRect, Rgba};

pub fn toolbar_tooltip_spec(
    btn: ToolbarBtn,
    state: &ScreenDrawState,
    expanded: bool,
    orientation: DockOrientation,
) -> (&'static str, &'static [&'static str]) {
    match btn {
        ToolbarBtn::ToggleExpand => {
            if expanded {
                (
                    tr!(
                        "收起画笔面板（按住可拖动）",
                        "Collapse pen panel (hold to drag)"
                    ),
                    &[],
                )
            } else {
                (
                    tr!(
                        "展开 Din 桌面画笔（按住可拖动）",
                        "Open Din screen pen (hold to drag)"
                    ),
                    &["Shift+F1"],
                )
            }
        }
        ToolbarBtn::ToggleOrientation => match orientation {
            DockOrientation::Vertical => {
                (tr!("切换为横向工具栏", "Switch to horizontal toolbar"), &[])
            }
            DockOrientation::Horizontal => {
                (tr!("切换为竖向工具坞", "Switch to vertical dock"), &[])
            }
        },
        ToolbarBtn::ClickThrough => {
            if state.click_through {
                (
                    tr!(
                        "光标：正在操作桌面（选一支笔继续画）",
                        "Pointer: using the desktop (pick a pen to draw)"
                    ),
                    &["Esc"],
                )
            } else {
                (
                    tr!(
                        "光标：操作桌面，标注保留",
                        "Pointer: use the desktop, keep drawings"
                    ),
                    &["Esc"],
                )
            }
        }
        ToolbarBtn::Tool(DrawTool::Pen) => (
            tr!(
                "画笔（再按 1 回到光标）",
                "Pen (press 1 again for the pointer)"
            ),
            &["1"],
        ),
        ToolbarBtn::Marker => {
            toolbar_tooltip_spec(ToolbarBtn::Tool(state.marker), state, expanded, orientation)
        }
        ToolbarBtn::Tool(DrawTool::Highlighter) => (
            tr!(
                "荧光笔（滚轮或再点换成激光渐隐笔）",
                "Highlighter (scroll or click again for the laser pen)"
            ),
            &["2"],
        ),
        ToolbarBtn::Tool(DrawTool::Laser) => (
            tr!(
                "激光渐隐笔（滚轮或再点换成荧光笔）",
                "Fading laser pen (scroll or click again for the highlighter)"
            ),
            &["3"],
        ),
        ToolbarBtn::Tool(DrawTool::Trace) => (
            tr!(
                "描边：点一下物体画出边缘，再点换到外面一层",
                "Outline: click an object, click again for the next larger one"
            ),
            &["7"],
        ),
        ToolbarBtn::Tool(DrawTool::Shape) => match state.shape_kind {
            DrawShapeKind::Line => (
                tr!(
                    "图形：直线（再点或右键切换）",
                    "Shape: line (click again or right-click to change)"
                ),
                &["4"],
            ),
            DrawShapeKind::Arrow => (
                tr!(
                    "图形：箭头（再点或右键切换）",
                    "Shape: arrow (click again or right-click to change)"
                ),
                &["4"],
            ),
            DrawShapeKind::Circle => (
                tr!(
                    "图形：圆形（再点或右键切换）",
                    "Shape: circle (click again or right-click to change)"
                ),
                &["4"],
            ),
            DrawShapeKind::Ellipse => (
                tr!(
                    "图形：椭圆（再点或右键切换）",
                    "Shape: ellipse (click again or right-click to change)"
                ),
                &["4"],
            ),
            DrawShapeKind::Rect => (
                tr!(
                    "图形：矩形（再点或右键切换）",
                    "Shape: rectangle (click again or right-click to change)"
                ),
                &["4"],
            ),
        },
        ToolbarBtn::Tool(DrawTool::Text) => (tr!("文字（支持中文 IME）", "Text"), &["5"]),
        ToolbarBtn::Tool(DrawTool::Eraser) => (
            tr!(
                "橡皮擦（点击图元擦除）",
                "Eraser (click a drawing to erase it)"
            ),
            &["6"],
        ),
        ToolbarBtn::Size(0) => (tr!("线宽：细", "Line width: thin"), &[]),
        ToolbarBtn::Size(1) => (tr!("线宽：中", "Line width: medium"), &[]),
        ToolbarBtn::Size(_) => (tr!("线宽：粗", "Line width: thick"), &[]),
        ToolbarBtn::Color(idx) => {
            if state.hidden_colors.get(idx).copied().unwrap_or(false) {
                (
                    tr!(
                        "该颜色图层已隐藏（点击恢复显示）",
                        "This color is hidden (click to show it)"
                    ),
                    &[],
                )
            } else if state.color_idx == idx {
                (
                    tr!(
                        "当前画笔颜色（再点或右键隐藏该色标注）",
                        "Current pen color (click again or right-click to hide it)"
                    ),
                    &[],
                )
            } else {
                (
                    tr!(
                        "切换画笔颜色（右键可单独隐藏/显示该色标注）",
                        "Change pen color (right-click to hide or show it)"
                    ),
                    &[],
                )
            }
        }
        ToolbarBtn::BoardCycle => match state.board {
            BoardMode::Transparent => (tr!("切换至白板", "Switch to whiteboard"), &["B"]),
            BoardMode::Whiteboard => (tr!("切换至黑板", "Switch to blackboard"), &["B"]),
            BoardMode::Blackboard => (tr!("恢复透明桌面", "Back to transparent desktop"), &["B"]),
        },
        ToolbarBtn::ToggleInkVisible => {
            if state.ink_visible {
                (
                    tr!("隐藏所有标注（不擦除）", "Hide all drawings (keeps them)"),
                    &["H"],
                )
            } else {
                (tr!("显示已隐藏标注", "Show hidden drawings"), &["H"])
            }
        }
        ToolbarBtn::Spotlight => {
            if state.spotlight.enabled {
                (
                    tr!(
                        "关闭聚光灯（滚轮调半径）",
                        "Turn off spotlight (wheel changes size)"
                    ),
                    &["S"],
                )
            } else {
                (tr!("开启聚光灯", "Turn on spotlight"), &["S"])
            }
        }
        ToolbarBtn::Undo => (tr!("撤销", "Undo"), &["Ctrl+Z"]),
        ToolbarBtn::Redo => (tr!("重做", "Redo"), &["Ctrl+Y"]),
        ToolbarBtn::Clear => (tr!("清空画布", "Clear canvas"), &["C"]),
        ToolbarBtn::Collapse => (
            tr!(
                "收起面板并隐藏屏幕标注（不删除，展开恢复）",
                "Collapse panel and hide drawings (reopen to restore)"
            ),
            &[],
        ),
    }
}

#[cfg(test)]
pub fn render_toolbar(
    layout: &ScreenDrawBarLayout,
    state: &ScreenDrawState,
    expanded: bool,
    hovered: Option<ToolbarBtn>,
    bgra: &mut [u8],
    texts: &mut Vec<TextRun>,
) {
    let palette = UiPalette::resolve(true, false, 100);
    render_toolbar_themed(layout, state, expanded, hovered, &palette, bgra, texts);
}

pub fn render_toolbar_themed(
    layout: &ScreenDrawBarLayout,
    state: &ScreenDrawState,
    expanded: bool,
    hovered: Option<ToolbarBtn>,
    palette: &UiPalette,
    bgra: &mut [u8],
    texts: &mut Vec<TextRun>,
) {
    texts.clear();
    let t = layout.theme;
    let s = t.scale;
    let needed = layout.width as usize * layout.height as usize * 4;
    if bgra.len() < needed {
        return;
    }
    let mut surface = Surface::new_premultiplied(
        layout.width as usize,
        layout.height as usize,
        &mut bgra[..needed],
    );
    surface.clear_transparent();
    let full = PhysicalRect::new(0, 0, layout.width as u32, layout.height as u32);

    if !expanded {
        let is_hovered = hovered == Some(ToolbarBtn::ToggleExpand);
        let has_active = state.has_persistent_visual();
        let base = if is_hovered {
            Rgba::new(0x1A, 0x2D, 0x57, 0xFF)
        } else {
            DIN_MARK_NAVY
        };
        let inset = (1.0 * s).round() as i32;
        let side = (layout.width.min(layout.height) - inset * 2).max(8) as u32;
        draw_din_mark(
            &mut surface,
            PhysicalRect::new(inset, inset, side, side),
            base,
            WHITE,
        );
        if has_active {
            let dot_x = layout.width as f32 - 5.5 * s;
            let dot_y = layout.height as f32 - 5.5 * s;
            surface.fill_circle(dot_x, dot_y, 4.0 * s, WHITE);
            surface.fill_circle(dot_x, dot_y, 2.8 * s, palette.dock_accent);
        }
        return;
    }

    surface.fill_rounded_rect(full, layout.radius, palette.toolbar_bg);
    surface.stroke_rounded_rect(full, layout.radius, 1.2 * s, palette.border);
    match layout.orientation {
        DockOrientation::Vertical => {
            let pad = (8.0 * s).round() as i32;
            for &div_y in &layout.dividers {
                surface.fill_rect(pad, div_y, layout.width - pad * 2, 1, palette.divider);
            }
        }
        DockOrientation::Horizontal => {
            let pad = (10.0 * s).round() as i32;
            let div_h = (layout.height - pad * 2).max(8);
            for &div_x in &layout.dividers {
                surface.fill_rect(div_x, pad, 1, div_h, palette.divider);
            }
        }
    }

    let box_px = 18.0 * t.icon_scale;
    for hit in &layout.items {
        let btn = hit.btn;
        let is_hovered = hovered == Some(btn);
        match btn {
            ToolbarBtn::ToggleExpand => {
                if is_hovered {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, palette.hover);
                }
                match layout.orientation {
                    DockOrientation::Vertical => {
                        let icon_sz = (18.0 * s).round() as i32;
                        let ix = hit.rect.x + (3.0 * s).round() as i32;
                        let iy = hit.rect.y + (hit.rect.height as i32 - icon_sz) / 2;
                        draw_din_mark(
                            &mut surface,
                            PhysicalRect::new(ix, iy, icon_sz as u32, icon_sz as u32),
                            if palette.is_dark {
                                Rgba::new(0x2A, 0x3F, 0x6E, 0xFF)
                            } else {
                                DIN_MARK_NAVY
                            },
                            WHITE,
                        );
                        let tx = ix + icon_sz + (4.0 * s).round() as i32;
                        let tw = (hit.rect.right() - tx - (2.0 * s).round() as i32).max(16);
                        texts.push(TextRun {
                            x: tx,
                            y: hit.rect.y,
                            width: tw,
                            height: hit.rect.height as i32,
                            text: "Din".into(),
                            style: TextStyle::UiSemibold,
                            align: TextAlign::Left,
                            color: palette.text_primary,
                        });
                    }
                    DockOrientation::Horizontal => {
                        let icon_sz = (20.0 * s).round() as i32;
                        let ix = hit.rect.x + (4.0 * s).round() as i32;
                        let iy = hit.rect.y + (hit.rect.height as i32 - icon_sz) / 2;
                        draw_din_mark(
                            &mut surface,
                            PhysicalRect::new(ix, iy, icon_sz as u32, icon_sz as u32),
                            if palette.is_dark {
                                Rgba::new(0x2A, 0x3F, 0x6E, 0xFF)
                            } else {
                                DIN_MARK_NAVY
                            },
                            WHITE,
                        );
                        let chev_x = hit.rect.right() as f32 - 8.5 * s;
                        let chev_y = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
                        let chev_col = if is_hovered {
                            palette.dock_accent
                        } else {
                            palette.text_primary
                        };
                        draw_chevron_icon(&mut surface, chev_x, chev_y, s * 0.85, true, chev_col);
                    }
                }
            }
            ToolbarBtn::ToggleOrientation => {
                if is_hovered {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, palette.hover);
                }
                let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
                let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
                let color = if is_hovered {
                    palette.dock_accent
                } else {
                    palette.text_primary
                };
                let target_horizontal = layout.orientation == DockOrientation::Vertical;
                draw_layout_orientation_icon(
                    &mut surface,
                    cx,
                    cy,
                    box_px * 0.92,
                    target_horizontal,
                    color,
                );
            }
            ToolbarBtn::Size(idx) => {
                let selected = state.size_idx == idx;
                if selected {
                    surface.fill_rounded_rect(hit.rect, 7.0 * s, palette.dock_active_bg);
                } else if is_hovered {
                    surface.fill_rounded_rect(hit.rect, 7.0 * s, palette.hover);
                }
                let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
                let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
                let r = match idx {
                    0 => 2.5 * s,
                    1 => 4.1 * s,
                    _ => 5.6 * s,
                };
                let dot_col = if selected {
                    palette.dock_accent
                } else {
                    palette.text_primary
                };
                surface.fill_circle(cx, cy, r, dot_col);
            }
            ToolbarBtn::Color(idx) => {
                draw_color_swatch(
                    &mut surface,
                    hit.rect,
                    DRAW_COLORS[idx],
                    state.color_idx == idx,
                    state.hidden_colors.get(idx).copied().unwrap_or(false),
                    is_hovered,
                    s,
                    palette,
                );
            }
            _ => {
                // 共用的按钮画成当前那支笔。
                let shown = match btn {
                    ToolbarBtn::Marker => ToolbarBtn::Tool(state.marker),
                    _ => btn,
                };
                let active = match shown {
                    ToolbarBtn::ClickThrough => state.click_through,
                    ToolbarBtn::Tool(tool) => !state.click_through && state.tool == tool,
                    ToolbarBtn::BoardCycle => state.board != BoardMode::Transparent,
                    ToolbarBtn::ToggleInkVisible => !state.ink_visible,
                    ToolbarBtn::Spotlight => state.spotlight.enabled,
                    _ => false,
                };
                let disabled = match btn {
                    ToolbarBtn::Undo => !state.can_undo(),
                    ToolbarBtn::Redo => !state.can_redo(),
                    ToolbarBtn::Clear => !state.has_content(),
                    _ => false,
                };
                if active {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, palette.dock_active_bg);
                } else if is_hovered && !disabled {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, palette.hover);
                }

                let color = if btn == ToolbarBtn::Collapse && is_hovered {
                    DANGER
                } else if active {
                    palette.dock_accent
                } else if disabled {
                    palette.icon_disabled
                } else {
                    palette.text_primary
                };
                let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
                let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;

                // 右下角的小三角表示这一格里不止一种。
                if matches!(btn, ToolbarBtn::Marker | ToolbarBtn::Tool(DrawTool::Shape)) {
                    let rx = hit.rect.right() as f32 - 3.5 * s;
                    let by = hit.rect.bottom() as f32 - 3.5 * s;
                    let tri_s = 4.2 * s;
                    let corner_col = if active {
                        palette.dock_accent
                    } else {
                        palette.text_muted
                    };
                    fill_triangle_aa(
                        &mut surface,
                        (rx, by),
                        (rx - tri_s, by),
                        (rx, by - tri_s),
                        0.35 * s,
                        corner_col,
                    );
                }

                match shown {
                    ToolbarBtn::ClickThrough => {
                        draw_cursor_pointer_icon(&mut surface, cx, cy, box_px, color)
                    }
                    ToolbarBtn::Tool(DrawTool::Pen) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Pen),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::Tool(DrawTool::Highlighter) => {
                        draw_highlighter_icon(&mut surface, cx, cy, box_px, color)
                    }
                    ToolbarBtn::Tool(DrawTool::Laser) => {
                        draw_laser_icon(&mut surface, cx, cy, box_px, color)
                    }
                    ToolbarBtn::Tool(DrawTool::Trace) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Trace),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::Tool(DrawTool::Shape) => match state.shape_kind {
                        DrawShapeKind::Line => draw_line_icon(&mut surface, cx, cy, box_px, color),
                        DrawShapeKind::Arrow => draw_toolbar_icon_sized(
                            &mut surface,
                            ToolbarAction::Tool(ToolKind::Arrow),
                            cx,
                            cy,
                            box_px,
                            color,
                        ),
                        DrawShapeKind::Circle => {
                            draw_shape_ellipse_icon(&mut surface, cx, cy, s * 0.88, color)
                        }
                        DrawShapeKind::Ellipse => {
                            draw_oval_icon(&mut surface, cx, cy, box_px, color)
                        }
                        DrawShapeKind::Rect => draw_toolbar_icon_sized(
                            &mut surface,
                            ToolbarAction::Tool(ToolKind::Shape),
                            cx,
                            cy,
                            box_px,
                            color,
                        ),
                    },
                    ToolbarBtn::Tool(DrawTool::Text) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Text),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::Tool(DrawTool::Eraser) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Eraser),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::BoardCycle => draw_board_icon(&mut surface, cx, cy, box_px, color),
                    ToolbarBtn::ToggleInkVisible => {
                        draw_eye_icon(&mut surface, cx, cy, s * 0.88, state.ink_visible, color)
                    }
                    ToolbarBtn::Spotlight => {
                        draw_spotlight_icon(&mut surface, cx, cy, box_px, color)
                    }
                    ToolbarBtn::Undo => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Undo,
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::Redo => draw_redo_icon(&mut surface, cx, cy, box_px, color),
                    ToolbarBtn::Clear => draw_trash_icon(&mut surface, cx, cy, box_px, color),
                    ToolbarBtn::Collapse => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Cancel,
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::ToggleExpand
                    | ToolbarBtn::ToggleOrientation
                    | ToolbarBtn::Marker
                    | ToolbarBtn::Size(_)
                    | ToolbarBtn::Color(_) => {}
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_color_swatch(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    color: Rgba,
    selected: bool,
    hidden: bool,
    hovered: bool,
    scale: f32,
    palette: &UiPalette,
) {
    let cx = rect.x as f32 + rect.width as f32 * 0.5;
    let cy = rect.y as f32 + rect.height as f32 * 0.5;
    let outer_r = (rect.height as f32 * 0.44).max(8.0);
    if selected {
        surface.stroke_circle(cx, cy, outer_r, 1.8 * scale, palette.dock_accent);
    } else if hovered {
        surface.stroke_circle(cx, cy, outer_r, 1.2 * scale, palette.text_primary);
    }
    let dot_r = outer_r - 2.6 * scale;
    let fill = if hidden {
        Rgba::new(color.r, color.g, color.b, 88)
    } else {
        color
    };
    surface.fill_circle(cx, cy, dot_r, fill);
    if color == WHITE || hidden {
        surface.stroke_circle(cx, cy, dot_r, 1.0, palette.border);
    }
    if hidden {
        let d = dot_r * 0.82;
        surface.draw_line_aa(
            cx - d,
            cy + d,
            cx + d,
            cy - d,
            (1.6 * scale).max(1.2),
            palette.text_primary,
        );
    }
}

#[cfg(test)]
mod tests;
