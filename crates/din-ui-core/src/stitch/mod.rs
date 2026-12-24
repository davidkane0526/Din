//! 长截图的自动滚动节奏、预览定位与工具栏绘制。

mod auto_scroll;
mod preview;

pub use self::auto_scroll::{
    AutoScrollDriver, ScrollCommand, ScrollStepMode, AUTO_SCROLL_TICK_MS, COARSE_FULL_DELTA,
    COARSE_POST_DELAY, SEND_INPUT_FALLBACK_DELAY, SMOOTH_WHEEL_DELTA,
};
pub use self::preview::{rasterize_preview, PreviewMetrics};
use crate::controls::{
    draw_toolbar_button_bg_themed, draw_toolbar_divider_themed, draw_toolbar_shell_themed,
    toolbar_icon_color_themed,
};
use crate::icons::{
    draw_autoscroll_icon, draw_chevron_icon, draw_horizontal_resize_icon, draw_image_edit_icon,
    draw_vertical_resize_icon,
};
use crate::render::draw_toolbar_icon;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, UiPalette, ACCENT};
use crate::widgets::fit_width;
use din_core::{tr, PhysicalPoint, PhysicalRect, Tr};
use din_stitch::StitchDirection;

pub const DIRECTION_OPTIONS: [StitchDirection; 2] =
    [StitchDirection::Vertical, StitchDirection::Horizontal];

pub const DIRECTION_MENU_ITEMS: [Tr; 2] = [
    Tr("纵向（向下）", "Vertical (down)"),
    Tr("横向（向右）", "Horizontal (right)"),
];

pub const DIRECTION_POPUP_WIDTH_BASE: f32 = 136.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchBtn {
    Direction,
    AutoScroll,
    Annotate,
    Pin,
    Save,
    Cancel,
    Copy,
}

impl StitchBtn {
    pub fn tooltip_parts(
        self,
        direction: StitchDirection,
        auto_scrolling: bool,
    ) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Direction => (tr!("切换拼接方向", "Change stitching direction"), &[]),
            Self::AutoScroll => {
                if auto_scrolling {
                    (tr!("停止滚动", "Stop scrolling"), &[])
                } else {
                    match direction {
                        StitchDirection::Vertical => (tr!("自动向下滚动", "Auto-scroll down"), &[]),
                        StitchDirection::Horizontal => {
                            (tr!("自动向右滚动", "Auto-scroll right"), &[])
                        }
                    }
                }
            }
            Self::Annotate => (tr!("编辑图片", "Edit image"), &[]),
            Self::Pin => (tr!("贴图", "Pin"), &[]),
            Self::Save => (tr!("保存", "Save"), &[]),
            Self::Cancel => (tr!("取消", "Cancel"), &["Esc"]),
            Self::Copy => (tr!("复制", "Copy"), &[]),
        }
    }
}

#[derive(Clone, Copy)]
pub struct StitchBtnRect {
    pub kind: StitchBtn,
    pub rect: PhysicalRect,
}

pub struct StitchBarLayout {
    pub m: ToolbarTheme,
    pub width: i32,
    pub grip_rect: PhysicalRect,
    pub size_rect: PhysicalRect,
    pub arrow_cx: f32,
    pub divider_x: i32,
    pub dir_pill_rect: PhysicalRect,
    pub buttons: [StitchBtnRect; 6],
}

impl StitchBarLayout {
    pub fn compute(scale: f32) -> Self {
        let m = ToolbarTheme::for_scale(scale);
        let s = m.scale;
        let div_w = m.divider_w;
        let size_w = (114.0 * s).round() as i32;
        let arrow_w = (22.0 * s).round() as i32;
        let dir_w = fit_width(
            (76.0 * s).round() as i32,
            &DIRECTION_OPTIONS.map(StitchDirection::label),
            TextStyle::UiRegular,
            38.0,
            s,
        );
        let dir_h = (32.0 * s).round() as i32;
        let by = m.pad_y;

        let mut cx = m.pad_x;
        let grip_rect = PhysicalRect::new(cx, by, m.grip_w as u32, m.btn_size as u32);
        cx += m.grip_w + m.gap;

        let size_rect = PhysicalRect::new(cx, by, size_w as u32, m.btn_size as u32);
        cx += size_w;

        let arrow_cx = cx as f32 + arrow_w as f32 * 0.5;
        cx += arrow_w;

        let divider_x = cx + div_w / 2;
        cx += div_w;

        let dir_y = (m.bar_h - dir_h) / 2;
        let dir_pill_rect = PhysicalRect::new(cx, dir_y, dir_w as u32, dir_h as u32);
        cx += dir_w + (8.0 * s).round() as i32;

        let kinds = [
            StitchBtn::AutoScroll,
            StitchBtn::Annotate,
            StitchBtn::Pin,
            StitchBtn::Save,
            StitchBtn::Cancel,
            StitchBtn::Copy,
        ];
        let mut buttons = [StitchBtnRect {
            kind: StitchBtn::Copy,
            rect: PhysicalRect::default(),
        }; 6];
        for (i, kind) in kinds.into_iter().enumerate() {
            buttons[i] = StitchBtnRect {
                kind,
                rect: PhysicalRect::new(cx, by, m.btn_size as u32, m.btn_size as u32),
            };
            cx += m.btn_size + m.gap;
        }
        let width = cx - m.gap + m.pad_x;

        Self {
            m,
            width,
            grip_rect,
            size_rect,
            arrow_cx,
            divider_x,
            dir_pill_rect,
            buttons,
        }
    }

    pub fn hit_button(&self, pt: PhysicalPoint) -> Option<StitchBtnRect> {
        if self.dir_pill_rect.contains(pt) {
            return Some(StitchBtnRect {
                kind: StitchBtn::Direction,
                rect: self.dir_pill_rect,
            });
        }
        self.buttons.iter().copied().find(|b| b.rect.contains(pt))
    }
}

/// 绘制工具栏所需的会话状态。
pub struct StitchBarView {
    pub direction: StitchDirection,
    pub total_size: (u32, u32),
    pub hovered: Option<StitchBtn>,
    pub popup_open: bool,
    /// 自动滚动中的动画相位，`None` 为未在滚动。
    pub scroll_phase: Option<f32>,
}

/// 画工具栏，返回待绘文字。
pub fn rasterize_bar(
    bgra: &mut [u8],
    layout: &StitchBarLayout,
    view: &StitchBarView,
    palette: &UiPalette,
) -> Vec<TextRun> {
    let m = layout.m;
    let w = layout.width;
    let h = m.bar_h;
    let s = m.scale;
    let horizontal = view.direction == StitchDirection::Horizontal;

    let mut texts = Vec::with_capacity(4);
    {
        let mut surface = Surface::new_premultiplied(w as usize, h as usize, bgra);
        draw_toolbar_shell_themed(&mut surface, w, h, layout.grip_rect, m, palette);

        let cy = h as f32 * 0.5;
        let size_text = format!("{} x {}", view.total_size.0, view.total_size.1);
        texts.push(TextRun {
            x: layout.size_rect.x,
            y: layout.size_rect.y,
            width: layout.size_rect.width as i32,
            height: layout.size_rect.height as i32,
            text: size_text,
            style: TextStyle::UiValue,
            align: TextAlign::Center,
            color: palette.text_muted,
        });

        let ax = layout.arrow_cx;
        if horizontal {
            draw_horizontal_resize_icon(&mut surface, ax, cy, s, palette.text_primary);
        } else {
            draw_vertical_resize_icon(&mut surface, ax, cy, s, palette.text_primary);
        }

        draw_toolbar_divider_themed(&mut surface, layout.divider_x, h, s, palette);

        let pill = layout.dir_pill_rect;
        let pill_r = pill.height as f32 * 0.5;
        let dir_active = view.popup_open;
        let dir_hovered = view.hovered == Some(StitchBtn::Direction);
        if dir_active {
            surface.fill_rounded_rect(pill, pill_r, palette.active_bg);
            surface.stroke_rounded_rect(pill, pill_r, 1.0, ACCENT);
        } else {
            surface.fill_rounded_rect(pill, pill_r, palette.hover);
            if dir_hovered {
                surface.stroke_rounded_rect(pill, pill_r, 1.0, palette.border);
            }
        }
        let dir_fg = toolbar_icon_color_themed(dir_active, false, palette);
        texts.push(TextRun {
            x: pill.x + (6.0 * s).round() as i32,
            y: pill.y,
            width: (pill.width as i32 - (22.0 * s).round() as i32).max(24),
            height: pill.height as i32,
            text: view.direction.label().into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: dir_fg,
        });
        draw_chevron_icon(
            &mut surface,
            pill.right() as f32 - 12.0 * s,
            cy,
            s,
            dir_active,
            dir_fg,
        );

        for btn in layout.buttons {
            let active = btn.kind == StitchBtn::AutoScroll && view.scroll_phase.is_some();
            let hovered = view.hovered == Some(btn.kind);
            draw_toolbar_button_bg_themed(
                &mut surface,
                btn.rect,
                active,
                hovered,
                false,
                m,
                palette,
            );
            let icon_color = toolbar_icon_color_themed(active, false, palette);
            let is = m.icon_scale;
            let bcx = btn.rect.x as f32 + btn.rect.width as f32 * 0.5;
            let bcy = btn.rect.y as f32 + btn.rect.height as f32 * 0.5;
            match btn.kind {
                StitchBtn::AutoScroll => {
                    draw_autoscroll_icon(
                        &mut surface,
                        bcx,
                        bcy,
                        is,
                        horizontal,
                        view.scroll_phase,
                        icon_color,
                    );
                }
                StitchBtn::Annotate => draw_image_edit_icon(&mut surface, bcx, bcy, is, icon_color),
                StitchBtn::Pin => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Pin, bcx, bcy, is, icon_color)
                }
                StitchBtn::Save => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Save, bcx, bcy, is, icon_color)
                }
                StitchBtn::Cancel => draw_toolbar_icon(
                    &mut surface,
                    ToolbarAction::Cancel,
                    bcx,
                    bcy,
                    is,
                    icon_color,
                ),
                StitchBtn::Copy => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Copy, bcx, bcy, is, icon_color)
                }
                StitchBtn::Direction => {}
            }
        }
    }

    texts
}

#[cfg(test)]
mod tests;
