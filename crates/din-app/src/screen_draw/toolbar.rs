//! 屏幕画笔可拖拽悬浮工具栏布局与自绘渲染。

use din_core::{PhysicalPoint, PhysicalRect, Rgba};

use crate::canvas::ToolKind;
use crate::floating_ui::{
    draw_toolbar_button_bg, draw_toolbar_divider, draw_toolbar_shell, toolbar_icon_color,
};
use crate::icons::{
    draw_board_icon, draw_cursor_pointer_icon, draw_highlighter_icon, draw_laser_icon,
    draw_redo_icon, draw_shape_ellipse_icon, draw_spotlight_icon, draw_toolbar_icon_sized,
    draw_trash_icon,
};
use crate::render::Surface;
use crate::session::ToolbarAction;
use crate::theme::{ToolbarTheme, ACCENT, DANGER, TOOLBAR_BORDER, TOOLBAR_ICON, WHITE};

use super::state::{BoardMode, DrawTool, ScreenDrawState, DRAW_COLORS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    ClickThrough,
    Tool(DrawTool),
    Color(usize),
    SizeCycle,
    BoardCycle,
    Spotlight,
    Undo,
    Redo,
    Clear,
    Close,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolbarHit {
    pub btn: ToolbarBtn,
    pub rect: PhysicalRect,
}

pub struct ScreenDrawBarLayout {
    pub width: i32,
    pub height: i32,
    pub grip_rect: PhysicalRect,
    pub items: Vec<ToolbarHit>,
    pub dividers: Vec<i32>,
    pub theme: ToolbarTheme,
}

impl ScreenDrawBarLayout {
    pub fn compute(scale: f32) -> Self {
        let mut t = ToolbarTheme::for_scale(scale);
        let s = t.scale;
        let btn_sz = (32.0 * s).round() as i32;
        let color_sz = (22.0 * s).round() as i32;
        let gap = (3.0 * s).round() as i32;
        let div_w = (10.0 * s).round() as i32;
        t.btn_size = btn_sz;
        t.bar_h = t.pad_y * 2 + btn_sz;
        t.icon_scale = s * 1.08;

        let mut x = t.pad_x;
        let btn_y = t.pad_y;
        let color_y = t.pad_y + (btn_sz - color_sz) / 2;
        let grip_rect = PhysicalRect::new(x, btn_y, t.grip_w as u32, btn_sz as u32);
        x += t.grip_w + gap;

        let mut items = Vec::with_capacity(22);
        let mut dividers = Vec::with_capacity(5);

        let mut push_btn = |btn: ToolbarBtn, w: i32, y: i32, h: i32, cur_x: &mut i32| {
            items.push(ToolbarHit {
                btn,
                rect: PhysicalRect::new(*cur_x, y, w as u32, h as u32),
            });
            *cur_x += w + gap;
        };
        let push_div = |divs: &mut Vec<i32>, cur_x: &mut i32| {
            divs.push(*cur_x + (div_w - gap) / 2);
            *cur_x += div_w;
        };

        // 1. 鼠标穿透切换
        push_btn(ToolbarBtn::ClickThrough, btn_sz, btn_y, btn_sz, &mut x);
        push_div(&mut dividers, &mut x);

        // 2. 8 大核心画笔/标注工具
        for tool in [
            DrawTool::Pen,
            DrawTool::Highlighter,
            DrawTool::Laser,
            DrawTool::Rect,
            DrawTool::Ellipse,
            DrawTool::Arrow,
            DrawTool::Text,
            DrawTool::Eraser,
        ] {
            push_btn(ToolbarBtn::Tool(tool), btn_sz, btn_y, btn_sz, &mut x);
        }
        push_div(&mut dividers, &mut x);

        // 3. 6 色快选 + 粗细切换
        for i in 0..DRAW_COLORS.len() {
            push_btn(ToolbarBtn::Color(i), color_sz, color_y, color_sz, &mut x);
        }
        push_btn(ToolbarBtn::SizeCycle, btn_sz, btn_y, btn_sz, &mut x);
        push_div(&mut dividers, &mut x);

        // 4. 白板/黑板 + 聚光灯
        push_btn(ToolbarBtn::BoardCycle, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Spotlight, btn_sz, btn_y, btn_sz, &mut x);
        push_div(&mut dividers, &mut x);

        // 5. 撤销 / 重做 / 清空 / 退出
        push_btn(ToolbarBtn::Undo, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Redo, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Clear, btn_sz, btn_y, btn_sz, &mut x);
        push_btn(ToolbarBtn::Close, btn_sz, btn_y, btn_sz, &mut x);

        let width = x - gap + t.pad_x;
        Self {
            width,
            height: t.bar_h,
            grip_rect,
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
) -> (&'static str, &'static [&'static str]) {
    match btn {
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
        ToolbarBtn::Color(_) => ("切换画笔颜色", &[]),
        ToolbarBtn::SizeCycle => {
            let label = match state.size_idx {
                0 => "线宽：细（滚轮切换）",
                1 => "线宽：中（滚轮切换）",
                _ => "线宽：粗（滚轮切换）",
            };
            (label, &[])
        }
        ToolbarBtn::BoardCycle => match state.board {
            BoardMode::Transparent => ("切换至白板", &["B"]),
            BoardMode::Whiteboard => ("切换至黑板", &["B"]),
            BoardMode::Blackboard => ("恢复透明桌面", &["B"]),
        },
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
        ToolbarBtn::Close => ("退出屏幕画笔", &["Esc"]),
    }
}

pub fn render_toolbar(
    layout: &ScreenDrawBarLayout,
    state: &ScreenDrawState,
    hovered: Option<ToolbarBtn>,
    bgra: &mut [u8],
) {
    let t = layout.theme;
    let needed = layout.width as usize * layout.height as usize * 4;
    if bgra.len() < needed {
        return;
    }
    let mut surface = Surface::new(
        layout.width as usize,
        layout.height as usize,
        &mut bgra[..needed],
    );
    draw_toolbar_shell(
        &mut surface,
        layout.width,
        layout.height,
        layout.grip_rect,
        t,
    );

    for &div_x in &layout.dividers {
        draw_toolbar_divider(&mut surface, div_x, layout.height, t.scale);
    }

    let box_px = 19.0 * t.icon_scale;
    for hit in &layout.items {
        let btn = hit.btn;
        let is_hovered = hovered == Some(btn);
        if let ToolbarBtn::Color(idx) = btn {
            draw_color_swatch(
                &mut surface,
                hit.rect,
                DRAW_COLORS[idx],
                state.color_idx == idx,
                is_hovered,
                t.scale,
            );
            continue;
        }

        let active = match btn {
            ToolbarBtn::ClickThrough => state.click_through,
            ToolbarBtn::Tool(tool) => !state.click_through && state.tool == tool,
            ToolbarBtn::BoardCycle => state.board != BoardMode::Transparent,
            ToolbarBtn::Spotlight => state.spotlight.enabled,
            _ => false,
        };
        let disabled = match btn {
            ToolbarBtn::Undo => !state.can_undo(),
            ToolbarBtn::Redo => !state.can_redo(),
            ToolbarBtn::Clear => !state.has_content(),
            _ => false,
        };
        draw_toolbar_button_bg(&mut surface, hit.rect, active, is_hovered, disabled, t);

        let color = if btn == ToolbarBtn::Close && is_hovered {
            DANGER
        } else {
            toolbar_icon_color(active, disabled)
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
                draw_shape_ellipse_icon(&mut surface, cx, cy, t.scale * 0.94, color)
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
            ToolbarBtn::SizeCycle => {
                let r = match state.size_idx {
                    0 => 2.6 * t.scale,
                    1 => 4.2 * t.scale,
                    _ => 6.0 * t.scale,
                };
                surface.fill_circle_aa(cx, cy, r, state.current_color());
            }
            ToolbarBtn::BoardCycle => draw_board_icon(&mut surface, cx, cy, box_px, color),
            ToolbarBtn::Spotlight => draw_spotlight_icon(&mut surface, cx, cy, box_px, color),
            ToolbarBtn::Undo => {
                draw_toolbar_icon_sized(&mut surface, ToolbarAction::Undo, cx, cy, box_px, color)
            }
            ToolbarBtn::Redo => draw_redo_icon(&mut surface, cx, cy, box_px, color),
            ToolbarBtn::Clear => draw_trash_icon(&mut surface, cx, cy, box_px, color),
            ToolbarBtn::Close => {
                draw_toolbar_icon_sized(&mut surface, ToolbarAction::Cancel, cx, cy, box_px, color)
            }
            ToolbarBtn::Color(_) => {}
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
    let outer_r = (rect.width as f32 * 0.44).max(7.5);
    if selected {
        surface.stroke_circle_aa(cx, cy, outer_r, 1.8 * scale, ACCENT);
    } else if hovered {
        surface.stroke_circle_aa(cx, cy, outer_r, 1.2 * scale, TOOLBAR_ICON);
    }
    let dot_r = outer_r - 2.6 * scale;
    surface.fill_circle_aa(cx, cy, dot_r, color);
    if color == WHITE {
        surface.stroke_circle_aa(cx, cy, dot_r, 1.0, TOOLBAR_BORDER);
    }
}

#[cfg(test)]
mod tests {
    use din_core::PhysicalRect;

    use super::*;

    #[test]
    fn toolbar_layout_and_render_produce_non_empty_bar() {
        let layout = ScreenDrawBarLayout::compute(1.0);
        assert!(layout.width > 500 && layout.width < 1100);
        let st = ScreenDrawState::new(PhysicalRect::new(0, 0, 1920, 1080), 1.0);
        let mut buf = vec![0u8; layout.width as usize * layout.height as usize * 4];
        render_toolbar(
            &layout,
            &st,
            Some(ToolbarBtn::Tool(DrawTool::Pen)),
            &mut buf,
        );
        assert!(buf.iter().any(|&b| b != 0));
        assert!(layout
            .hit_test(PhysicalPoint::new(
                layout.items[0].rect.x + 4,
                layout.height / 2
            ))
            .is_some());
    }
}
