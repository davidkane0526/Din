//! Epic Pen 风格桌面悬浮图标与竖向展开工具坞布局及自绘渲染。

use din_core::{PhysicalPoint, PhysicalRect, Rgba};

use crate::canvas::ToolKind;
use crate::icons::{
    draw_app_icon, draw_board_icon, draw_chevron_icon, draw_cursor_pointer_icon, draw_eye_icon,
    draw_highlighter_icon, draw_laser_icon, draw_redo_icon, draw_shape_ellipse_icon,
    draw_spotlight_icon, draw_toolbar_icon_sized, draw_trash_icon,
};
use crate::render::Surface;
use crate::session::ToolbarAction;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, DANGER, WHITE};

use super::state::{BoardMode, DrawTool, ScreenDrawState, DRAW_COLORS};

const DOCK_BG: Rgba = Rgba::new(0x14, 0x19, 0x23, 0xFF);
const DOCK_BORDER: Rgba = Rgba::new(0x2D, 0x37, 0x48, 0xFF);
const DOCK_DIVIDER: Rgba = Rgba::new(0x26, 0x30, 0x42, 0xFF);
const DOCK_HOVER: Rgba = Rgba::new(0x23, 0x2D, 0x3F, 0xFF);
const DOCK_ACTIVE_BG: Rgba = Rgba::new(0x10, 0x39, 0x4A, 0xFF);
const DOCK_ACCENT: Rgba = Rgba::new(0x22, 0xD3, 0xEE, 0xFF);
const DOCK_ICON: Rgba = Rgba::new(0xE2, 0xE8, 0xF0, 0xFF);
const DOCK_ICON_DISABLED: Rgba = Rgba::new(0x47, 0x55, 0x69, 0xFF);
const DOCK_TITLE_TEXT: Rgba = Rgba::new(0xF1, 0xF5, 0xF9, 0xFF);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    ToggleExpand,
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
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub header_rect: PhysicalRect,
    pub items: Vec<ToolbarHit>,
    pub dividers: Vec<i32>,
    pub theme: ToolbarTheme,
}

impl ScreenDrawBarLayout {
    pub fn compute(scale: f32, expanded: bool) -> Self {
        let mut t = ToolbarTheme::for_scale(scale);
        let s = t.scale;
        t.icon_scale = s * 1.04;

        if !expanded {
            let size = (48.0 * s).round() as i32;
            let full = PhysicalRect::new(0, 0, size as u32, size as u32);
            return Self {
                width: size,
                height: size,
                radius: 14.0 * s,
                header_rect: full,
                items: vec![ToolbarHit {
                    btn: ToolbarBtn::ToggleExpand,
                    rect: full,
                }],
                dividers: Vec::new(),
                theme: t,
            };
        }

        let pad = (8.0 * s).round() as i32;
        let gap = (4.0 * s).round() as i32;
        let btn_w = (37.0 * s).round() as i32;
        let btn_h = (32.0 * s).round() as i32;
        let inner_w = btn_w * 2 + gap;
        let width = pad * 2 + inner_w;
        t.btn_size = btn_h;
        t.btn_radius = 8.0 * s;

        let mut y = pad;
        let mut items = Vec::with_capacity(28);
        let mut dividers = Vec::with_capacity(3);

        // 1. 顶部收起/拖拽标题栏（Din 图标 + 名称 + 上收起箭头）
        let header_h = (34.0 * s).round() as i32;
        let header_rect = PhysicalRect::new(pad, y, inner_w as u32, header_h as u32);
        items.push(ToolbarHit {
            btn: ToolbarBtn::ToggleExpand,
            rect: header_rect,
        });
        y += header_h + gap;

        dividers.push(y);
        y += gap + 1;

        // 2. 2×5 核心画笔与工具网格
        let tools = [
            ToolbarBtn::ClickThrough,
            ToolbarBtn::Tool(DrawTool::Pen),
            ToolbarBtn::Tool(DrawTool::Highlighter),
            ToolbarBtn::Tool(DrawTool::Laser),
            ToolbarBtn::Tool(DrawTool::Rect),
            ToolbarBtn::Tool(DrawTool::Ellipse),
            ToolbarBtn::Tool(DrawTool::Arrow),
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
        y += 5 * btn_h + 4 * gap + gap;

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
            width,
            height: y,
            radius: 13.0 * s,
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
) -> (&'static str, &'static [&'static str]) {
    match btn {
        ToolbarBtn::ToggleExpand => {
            if expanded {
                ("收起画笔面板（按住可拖动）", &[])
            } else {
                ("展开 Din 桌面画笔（按住可拖动）", &["Shift+F1"])
            }
        }
        ToolbarBtn::ClickThrough => {
            if state.click_through {
                ("回到绘制模式", &["Tab"])
            } else {
                ("鼠标穿透（操作桌面）", &["Tab"])
            }
        }
        ToolbarBtn::Tool(DrawTool::Pen) => ("画笔", &["1"]),
        ToolbarBtn::Tool(DrawTool::Highlighter) => ("荧光笔", &["2"]),
        ToolbarBtn::Tool(DrawTool::Laser) => ("激光渐隐笔", &["3"]),
        ToolbarBtn::Tool(DrawTool::Rect) => ("矩形", &["4"]),
        ToolbarBtn::Tool(DrawTool::Ellipse) => ("椭圆", &["5"]),
        ToolbarBtn::Tool(DrawTool::Arrow) => ("箭头", &["6"]),
        ToolbarBtn::Tool(DrawTool::Text) => ("文字（支持中文 IME）", &["7"]),
        ToolbarBtn::Tool(DrawTool::Eraser) => ("橡皮擦（点击图元擦除）", &["8"]),
        ToolbarBtn::Size(0) => ("线宽：细", &[]),
        ToolbarBtn::Size(1) => ("线宽：中", &[]),
        ToolbarBtn::Size(_) => ("线宽：粗", &[]),
        ToolbarBtn::Color(_) => ("切换画笔颜色", &[]),
        ToolbarBtn::BoardCycle => match state.board {
            BoardMode::Transparent => ("切换至白板", &["B"]),
            BoardMode::Whiteboard => ("切换至黑板", &["B"]),
            BoardMode::Blackboard => ("恢复透明桌面", &["B"]),
        },
        ToolbarBtn::ToggleInkVisible => {
            if state.ink_visible {
                ("隐藏所有标注（不擦除）", &["H"])
            } else {
                ("显示已隐藏标注", &["H"])
            }
        }
        ToolbarBtn::Spotlight => {
            if state.spotlight.enabled {
                ("关闭聚光灯（滚轮调半径）", &["S"])
            } else {
                ("开启聚光灯", &["S"])
            }
        }
        ToolbarBtn::Undo => ("撤销", &["Ctrl+Z"]),
        ToolbarBtn::Redo => ("重做", &["Ctrl+Y"]),
        ToolbarBtn::Clear => ("清空画布", &["C"]),
        ToolbarBtn::Collapse => ("收起悬浮工具坞", &["Esc"]),
    }
}

pub fn render_toolbar(
    layout: &ScreenDrawBarLayout,
    state: &ScreenDrawState,
    expanded: bool,
    hovered: Option<ToolbarBtn>,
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
    let mut surface = Surface::new(
        layout.width as usize,
        layout.height as usize,
        &mut bgra[..needed],
    );
    let full = PhysicalRect::new(0, 0, layout.width as u32, layout.height as u32);
    surface.fill_rect(0, 0, layout.width, layout.height, DOCK_BG);
    surface.fill_rounded_rect(full, layout.radius, DOCK_BG);

    if !expanded {
        let is_hovered = hovered == Some(ToolbarBtn::ToggleExpand);
        let has_active = state.has_persistent_visual();
        let border_col = if is_hovered || has_active {
            DOCK_ACCENT
        } else {
            DOCK_BORDER
        };
        surface.stroke_rounded_rect(full, layout.radius, 1.4 * s, border_col);
        if is_hovered {
            let inner = PhysicalRect::new(
                (3.0 * s).round() as i32,
                (3.0 * s).round() as i32,
                (layout.width - (6.0 * s).round() as i32).max(8) as u32,
                (layout.height - (6.0 * s).round() as i32).max(8) as u32,
            );
            surface.fill_rounded_rect(inner, (layout.radius - 2.0 * s).max(4.0), DOCK_HOVER);
        }
        let icon_sz = (32.0 * s).round() as i32;
        let ix = (layout.width - icon_sz) / 2;
        let iy = (layout.height - icon_sz) / 2;
        draw_app_icon(
            &mut surface,
            PhysicalRect::new(ix, iy, icon_sz as u32, icon_sz as u32),
        );
        if has_active {
            let dot_x = layout.width as f32 - 9.0 * s;
            let dot_y = layout.height as f32 - 9.0 * s;
            surface.fill_circle(dot_x, dot_y, 4.2 * s, DOCK_BG);
            surface.fill_circle(dot_x, dot_y, 3.0 * s, DOCK_ACCENT);
        }
        return;
    }

    surface.stroke_rounded_rect(full, layout.radius, 1.2 * s, DOCK_BORDER);
    let pad = (8.0 * s).round() as i32;
    for &div_y in &layout.dividers {
        surface.fill_rect(pad, div_y, layout.width - pad * 2, 1, DOCK_DIVIDER);
    }

    let box_px = 18.0 * t.icon_scale;
    for hit in &layout.items {
        let btn = hit.btn;
        let is_hovered = hovered == Some(btn);
        match btn {
            ToolbarBtn::ToggleExpand => {
                if is_hovered {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, DOCK_HOVER);
                }
                let icon_sz = (20.0 * s).round() as i32;
                let ix = hit.rect.x + (3.0 * s).round() as i32;
                let iy = hit.rect.y + (hit.rect.height as i32 - icon_sz) / 2;
                draw_app_icon(
                    &mut surface,
                    PhysicalRect::new(ix, iy, icon_sz as u32, icon_sz as u32),
                );
                let tx = ix + icon_sz + (5.0 * s).round() as i32;
                let chev_x = hit.rect.right() as f32 - 11.0 * s;
                let chev_y = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
                texts.push(TextRun {
                    x: tx,
                    y: hit.rect.y,
                    width: (chev_x as i32 - tx - (4.0 * s).round() as i32).max(16),
                    height: hit.rect.height as i32,
                    text: "Din".into(),
                    style: TextStyle::UiSemibold,
                    align: TextAlign::Left,
                    color: DOCK_TITLE_TEXT,
                });
                let chev_col = if is_hovered { DOCK_ACCENT } else { DOCK_ICON };
                draw_chevron_icon(&mut surface, chev_x, chev_y, s * 0.9, true, chev_col);
            }
            ToolbarBtn::Size(idx) => {
                let selected = state.size_idx == idx;
                if selected {
                    surface.fill_rounded_rect(hit.rect, 7.0 * s, DOCK_ACTIVE_BG);
                } else if is_hovered {
                    surface.fill_rounded_rect(hit.rect, 7.0 * s, DOCK_HOVER);
                }
                let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
                let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
                let r = match idx {
                    0 => 2.5 * s,
                    1 => 4.2 * s,
                    _ => 6.0 * s,
                };
                let dot_col = if selected { DOCK_ACCENT } else { DOCK_ICON };
                surface.fill_circle(cx, cy, r, dot_col);
            }
            ToolbarBtn::Color(idx) => {
                draw_color_swatch(
                    &mut surface,
                    hit.rect,
                    DRAW_COLORS[idx],
                    state.color_idx == idx,
                    is_hovered,
                    s,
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
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, DOCK_ACTIVE_BG);
                } else if is_hovered && !disabled {
                    surface.fill_rounded_rect(hit.rect, t.btn_radius, DOCK_HOVER);
                }

                let color = if btn == ToolbarBtn::Collapse && is_hovered {
                    DANGER
                } else if active {
                    DOCK_ACCENT
                } else if disabled {
                    DOCK_ICON_DISABLED
                } else {
                    DOCK_ICON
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
                    ToolbarBtn::Tool(DrawTool::Rect) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Shape),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
                    ToolbarBtn::Tool(DrawTool::Ellipse) => {
                        draw_shape_ellipse_icon(&mut surface, cx, cy, s * 0.88, color)
                    }
                    ToolbarBtn::Tool(DrawTool::Arrow) => draw_toolbar_icon_sized(
                        &mut surface,
                        ToolbarAction::Tool(ToolKind::Arrow),
                        cx,
                        cy,
                        box_px,
                        color,
                    ),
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
                    ToolbarBtn::ToggleExpand | ToolbarBtn::Size(_) | ToolbarBtn::Color(_) => {}
                }
            }
        }
    }
}

fn draw_color_swatch(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    color: Rgba,
    selected: bool,
    hovered: bool,
    scale: f32,
) {
    let cx = rect.x as f32 + rect.width as f32 * 0.5;
    let cy = rect.y as f32 + rect.height as f32 * 0.5;
    let outer_r = (rect.height as f32 * 0.44).max(8.0);
    if selected {
        surface.stroke_circle(cx, cy, outer_r, 1.8 * scale, DOCK_ACCENT);
    } else if hovered {
        surface.stroke_circle(cx, cy, outer_r, 1.2 * scale, DOCK_ICON);
    }
    let dot_r = outer_r - 2.6 * scale;
    surface.fill_circle(cx, cy, dot_r, color);
    if color == WHITE {
        surface.stroke_circle(cx, cy, dot_r, 1.0, DOCK_BORDER);
    }
}

#[cfg(test)]
mod tests {
    use din_core::PhysicalRect;

    use super::*;

    #[test]
    fn collapsed_and_expanded_dock_layouts_render_cleanly() {
        let st = ScreenDrawState::new(PhysicalRect::new(0, 0, 1920, 1080), 1.0);
        let mut texts = Vec::new();

        // Collapsed icon
        let collapsed = ScreenDrawBarLayout::compute(1.0, false);
        assert_eq!(collapsed.width, 48);
        assert_eq!(collapsed.height, 48);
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
            collapsed.hit_test(PhysicalPoint::new(24, 24)),
            Some(ToolbarBtn::ToggleExpand)
        );

        // Expanded Epic Pen vertical dock
        let expanded = ScreenDrawBarLayout::compute(1.0, true);
        assert!(expanded.width < 130 && expanded.height > 320);
        let mut ebuf = vec![0u8; expanded.width as usize * expanded.height as usize * 4];
        render_toolbar(
            &expanded,
            &st,
            true,
            Some(ToolbarBtn::Tool(DrawTool::Pen)),
            &mut ebuf,
            &mut texts,
        );
        assert!(ebuf.iter().any(|&b| b != 0));
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].text, "Din");
        assert!(expanded
            .hit_test(PhysicalPoint::new(
                expanded.items[1].rect.x + 4,
                expanded.items[1].rect.y + 4
            ))
            .is_some());
    }
}
