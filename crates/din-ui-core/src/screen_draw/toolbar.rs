//! Epic Pen 风格桌面悬浮图标与双方向（竖向/横向）展开工具坞布局及自绘渲染。

use din_core::{tr, PhysicalPoint, PhysicalRect, Rgba};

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
use crate::theme::{ToolbarTheme, UiPalette, DANGER, WHITE};

use super::state::{
    BoardMode, DockOrientation, DrawShapeKind, DrawTool, ScreenDrawState, DRAW_COLORS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    ToggleExpand,
    ToggleOrientation,
    ClickThrough,
    Tool(DrawTool),
    Size(usize),
    Color(usize),
    BoardCycle,
    ToggleInkVisible,
    Spotlight,
    Undo,
    Redo,
    Clear,
    Collapse,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolbarHit {
    pub btn: ToolbarBtn,
    pub rect: PhysicalRect,
}

pub struct ScreenDrawBarLayout {
    pub orientation: DockOrientation,
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub header_rect: PhysicalRect,
    pub items: Vec<ToolbarHit>,
    pub dividers: Vec<i32>,
    pub theme: ToolbarTheme,
}

impl ScreenDrawBarLayout {
    pub fn compute(scale: f32, expanded: bool, orientation: DockOrientation) -> Self {
        let mut t = ToolbarTheme::for_scale(scale);
        let s = t.scale;
        t.icon_scale = s * 1.04;

        if !expanded {
            // 收起时窗口就是 Din 图标本身（32 DIP），不再套白色圆角底框。
            let size = (32.0 * s).round() as i32;
            let full = PhysicalRect::new(0, 0, size as u32, size as u32);
            return Self {
                orientation,
                width: size,
                height: size,
                radius: 8.0 * s,
                header_rect: full,
                items: vec![ToolbarHit {
                    btn: ToolbarBtn::ToggleExpand,
                    rect: full,
                }],
                dividers: Vec::new(),
                theme: t,
            };
        }

        match orientation {
            DockOrientation::Vertical => Self::compute_vertical(t),
            DockOrientation::Horizontal => Self::compute_horizontal(t),
        }
    }

    fn compute_vertical(mut t: ToolbarTheme) -> Self {
        let s = t.scale;
        let pad = (8.0 * s).round() as i32;
        let gap = (4.0 * s).round() as i32;
        let btn_w = (40.0 * s).round() as i32;
        let btn_h = (32.0 * s).round() as i32;
        let inner_w = btn_w * 2 + gap;
        let width = pad * 2 + inner_w;
        t.btn_size = btn_h;
        t.btn_radius = 8.0 * s;

        let mut y = pad;
        let mut items = Vec::with_capacity(28);
        let mut dividers = Vec::with_capacity(3);

        // 1. 顶部拖拽/收起栏 + 右侧布局方向切换钮
        let header_h = (34.0 * s).round() as i32;
        let orient_w = (24.0 * s).round() as i32;
        let drag_w = (inner_w - orient_w - gap).max(32);
        let header_rect = PhysicalRect::new(pad, y, drag_w as u32, header_h as u32);
        items.push(ToolbarHit {
            btn: ToolbarBtn::ToggleExpand,
            rect: header_rect,
        });
        items.push(ToolbarHit {
            btn: ToolbarBtn::ToggleOrientation,
            rect: PhysicalRect::new(
                pad + inner_w - orient_w,
                y,
                orient_w as u32,
                header_h as u32,
            ),
        });
        y += header_h + gap;

        dividers.push(y);
        y += gap + 1;

        // 2. 2×4 核心画笔与标注工具网格（图形钮支持 5 种几何切换）
        let tools = [
            ToolbarBtn::ClickThrough,
            ToolbarBtn::Tool(DrawTool::Pen),
            ToolbarBtn::Tool(DrawTool::Highlighter),
            ToolbarBtn::Tool(DrawTool::Laser),
            ToolbarBtn::Tool(DrawTool::Shape),
            ToolbarBtn::Tool(DrawTool::Text),
            ToolbarBtn::Tool(DrawTool::Eraser),
            ToolbarBtn::Spotlight,
        ];
        for (i, &btn) in tools.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let bx = pad + col * (btn_w + gap);
            let by = y + row * (btn_h + gap);
            items.push(ToolbarHit {
                btn,
                rect: PhysicalRect::new(bx, by, btn_w as u32, btn_h as u32),
            });
        }
        y += 4 * btn_h + 3 * gap + gap;

        dividers.push(y);
        y += gap + 1;

        // 3. 3 档线宽圆点（细 / 中 / 粗）
        let size_w = (inner_w - gap * 2) / 3;
        let size_h = (26.0 * s).round() as i32;
        for i in 0..3 {
            let bx = pad + i as i32 * (size_w + gap);
            items.push(ToolbarHit {
                btn: ToolbarBtn::Size(i),
                rect: PhysicalRect::new(bx, y, size_w as u32, size_h as u32),
            });
        }
        y += size_h + gap + (2.0 * s).round() as i32;

        // 4. 2×3 彩色色板网格
        let color_w = (inner_w - gap * 2) / 3;
        let color_h = (24.0 * s).round() as i32;
        for i in 0..DRAW_COLORS.len() {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            let bx = pad + col * (color_w + gap);
            let by = y + row * (color_h + gap);
            items.push(ToolbarHit {
                btn: ToolbarBtn::Color(i),
                rect: PhysicalRect::new(bx, by, color_w as u32, color_h as u32),
            });
        }
        y += 2 * color_h + gap + gap;

        dividers.push(y);
        y += gap + 1;

        // 5. 2×3 白板/显隐与辅助动作网格
        let actions = [
            ToolbarBtn::BoardCycle,
            ToolbarBtn::ToggleInkVisible,
            ToolbarBtn::Undo,
            ToolbarBtn::Redo,
            ToolbarBtn::Clear,
            ToolbarBtn::Collapse,
        ];
        for (i, &btn) in actions.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let bx = pad + col * (btn_w + gap);
            let by = y + row * (btn_h + gap);
            items.push(ToolbarHit {
                btn,
                rect: PhysicalRect::new(bx, by, btn_w as u32, btn_h as u32),
            });
        }
        y += 3 * btn_h + 2 * gap + pad;

        Self {
            orientation: DockOrientation::Vertical,
            width,
            height: y,
            radius: 13.0 * s,
            header_rect,
            items,
            dividers,
            theme: t,
        }
    }

    fn compute_horizontal(mut t: ToolbarTheme) -> Self {
        let s = t.scale;
        let pad = (7.0 * s).round() as i32;
        let gap = (3.0 * s).round() as i32;
        let btn_sz = (32.0 * s).round() as i32;
        let lead_w = (42.0 * s).round() as i32;
        let size_w = (22.0 * s).round() as i32;
        let color_sz = (22.0 * s).round() as i32;
        let div_w = (9.0 * s).round() as i32;
        t.btn_size = btn_sz;
        t.btn_radius = 8.0 * s;

        let height = pad * 2 + btn_sz;
        let btn_y = pad;
        let color_y = pad + (btn_sz - color_sz) / 2;
        let mut x = pad;

        let mut items = Vec::with_capacity(28);
        let mut dividers = Vec::with_capacity(5);

        let header_rect = PhysicalRect::new(x, btn_y, lead_w as u32, btn_sz as u32);
        items.push(ToolbarHit {
            btn: ToolbarBtn::ToggleExpand,
            rect: header_rect,
        });
        x += lead_w + gap;

        let mut push_btn = |btn: ToolbarBtn, w: i32, y: i32, h: i32, cur_x: &mut i32| {
            items.push(ToolbarHit {
                btn,
                rect: PhysicalRect::new(*cur_x, y, w as u32, h as u32),
            });
            *cur_x += w + gap;
        };
        let push_div = |divs: &mut Vec<i32>, cur_x: &mut i32| {
            divs.push(*cur_x - gap + (div_w + gap) / 2);
            *cur_x += div_w;
        };

        push_div(&mut dividers, &mut x);
        push_btn(ToolbarBtn::ClickThrough, btn_sz, btn_y, btn_sz, &mut x);
        push_div(&mut dividers, &mut x);

        for tool in [
            DrawTool::Pen,
            DrawTool::Highlighter,
            DrawTool::Laser,
            DrawTool::Shape,
            DrawTool::Text,
            DrawTool::Eraser,
        ] {
            push_btn(ToolbarBtn::Tool(tool), btn_sz, btn_y, btn_sz, &mut x);
        }
        push_div(&mut dividers, &mut x);

        for i in 0..3 {
            push_btn(ToolbarBtn::Size(i), size_w, btn_y, btn_sz, &mut x);
        }
        for i in 0..DRAW_COLORS.len() {
            push_btn(ToolbarBtn::Color(i), color_sz, color_y, color_sz, &mut x);
        }
        push_div(&mut dividers, &mut x);

        push_btn(ToolbarBtn::BoardCycle, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::ToggleInkVisible, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Spotlight, btn_sz, btn_y, btn_sz, &mut x);
        push_div(&mut dividers, &mut x);

        push_btn(ToolbarBtn::Undo, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Redo, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Clear, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::ToggleOrientation, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Collapse, btn_sz, btn_y, btn_sz, &mut x);

        let width = x - gap + pad;
        Self {
            orientation: DockOrientation::Horizontal,
            width,
            height,
            radius: 12.0 * s,
            header_rect,
            items,
            dividers,
            theme: t,
        }
    }

    pub fn hit_test(&self, pt: PhysicalPoint) -> Option<ToolbarBtn> {
        self.items
            .iter()
            .find(|it| it.rect.contains(pt))
            .map(|it| it.btn)
    }

    pub fn rect_of(&self, btn: ToolbarBtn) -> Option<PhysicalRect> {
        self.items.iter().find(|it| it.btn == btn).map(|it| it.rect)
    }
}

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
        ToolbarBtn::Tool(DrawTool::Highlighter) => (tr!("荧光笔", "Highlighter"), &["2"]),
        ToolbarBtn::Tool(DrawTool::Laser) => (tr!("激光渐隐笔", "Fading laser pen"), &["3"]),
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
                let active = match btn {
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

                match btn {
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
                    ToolbarBtn::Tool(DrawTool::Shape) => {
                        match state.shape_kind {
                            DrawShapeKind::Line => {
                                draw_line_icon(&mut surface, cx, cy, box_px, color)
                            }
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
                        }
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
mod tests {
    use din_core::PhysicalRect;

    use super::*;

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
}
