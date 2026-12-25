//! 悬浮条的横竖两种布局。

use super::super::state::{DockOrientation, DrawTool, DRAW_COLORS};
use crate::theme::ToolbarTheme;
use din_core::{PhysicalPoint, PhysicalRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    ToggleExpand,
    ToggleOrientation,
    ClickThrough,
    Tool(DrawTool),
    /// 荧光笔和激光渐隐笔共用的按钮。
    Marker,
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

    pub fn compute_vertical(mut t: ToolbarTheme) -> Self {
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
            ToolbarBtn::Marker,
            ToolbarBtn::Tool(DrawTool::Trace),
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

    pub fn compute_horizontal(mut t: ToolbarTheme) -> Self {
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

        for btn in [
            ToolbarBtn::Tool(DrawTool::Pen),
            ToolbarBtn::Marker,
            ToolbarBtn::Tool(DrawTool::Trace),
            ToolbarBtn::Tool(DrawTool::Shape),
            ToolbarBtn::Tool(DrawTool::Text),
            ToolbarBtn::Tool(DrawTool::Eraser),
        ] {
            push_btn(btn, btn_sz, btn_y, btn_sz, &mut x);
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
