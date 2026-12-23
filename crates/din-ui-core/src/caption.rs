//! 自绘标题栏：按钮位置、边缘与按钮的命中测试、外观。

use din_core::{PhysicalPoint, PhysicalRect, Rgba};

use crate::surface::Surface;
use crate::theme::UiPalette;

/// 鼠标落在窗口框架的哪个部位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameHit {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Caption,
    Button(CaptionButton),
}

/// 标题栏当前的状态。
#[derive(Debug, Clone, Copy, Default)]
pub struct CaptionLook {
    pub hover: Option<CaptionButton>,
    pub pressed: Option<CaptionButton>,
    /// 窗口是否在前台。
    pub active: bool,
    pub maximized: bool,
}

/// 标题栏高度（DIP）。
const CAPTION_H_DIP: f32 = 36.0;

/// 标题栏按钮宽度（DIP），与 Win11 系统按钮一致。
const CAPTION_BTN_W_DIP: f32 = 46.0;

/// 可拖拽缩放的边缘宽度（DIP）。
const RESIZE_BORDER_DIP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

impl CaptionButton {
    pub const ALL: [Self; 3] = [Self::Minimize, Self::Maximize, Self::Close];
}

pub fn caption_height(scale: f32) -> i32 {
    (CAPTION_H_DIP * scale).round() as i32
}

/// 标题栏按钮在窗口坐标中的矩形（从右到左：关闭、最大化、最小化）。
pub fn caption_button_rect(btn: CaptionButton, window_w: i32, scale: f32) -> PhysicalRect {
    let bw = (CAPTION_BTN_W_DIP * scale).round() as i32;
    let h = caption_height(scale);
    let index_from_right = match btn {
        CaptionButton::Close => 1,
        CaptionButton::Maximize => 2,
        CaptionButton::Minimize => 3,
    };
    PhysicalRect::new(window_w - bw * index_from_right, 0, bw as u32, h as u32)
}

/// 纯几何命中测试（窗口坐标）。返回 `None` 表示落在客户区，交给默认处理。
pub fn hit_test_frame(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f32,
    zoomed: bool,
) -> Option<FrameHit> {
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    if !zoomed {
        let b = (RESIZE_BORDER_DIP * scale).round().max(2.0) as i32;
        let corner = b * 2;
        let left = x < b;
        let right = x >= w - b;
        let top = y < b;
        let bottom = y >= h - b;
        let near_left = x < corner;
        let near_right = x >= w - corner;
        let near_top = y < corner;
        let near_bottom = y >= h - corner;
        if (top && near_left) || (left && near_top) {
            return Some(FrameHit::TopLeft);
        }
        if (top && near_right) || (right && near_top) {
            return Some(FrameHit::TopRight);
        }
        if (bottom && near_left) || (left && near_bottom) {
            return Some(FrameHit::BottomLeft);
        }
        if (bottom && near_right) || (right && near_bottom) {
            return Some(FrameHit::BottomRight);
        }
        if left {
            return Some(FrameHit::Left);
        }
        if right {
            return Some(FrameHit::Right);
        }
        if top {
            return Some(FrameHit::Top);
        }
        if bottom {
            return Some(FrameHit::Bottom);
        }
    }
    hit_test_caption(x, y, w, scale)
}

/// 标题栏范围内的命中测试；标题栏以下返回 `None`。
fn hit_test_caption(x: i32, y: i32, w: i32, scale: f32) -> Option<FrameHit> {
    if x < 0 || y < 0 || x >= w || y >= caption_height(scale) {
        return None;
    }
    Some(
        CaptionButton::ALL
            .into_iter()
            .find(|&btn| caption_button_rect(btn, w, scale).contains(PhysicalPoint::new(x, y)))
            .map_or(FrameHit::Caption, FrameHit::Button),
    )
}

/// 标准窗口模式的客户区命中测试（客户区坐标）。左右下边框仍是系统非客户区，这里只补顶边缩放。
pub fn hit_test_standard(x: i32, y: i32, w: i32, scale: f32, zoomed: bool) -> Option<FrameHit> {
    let b = (RESIZE_BORDER_DIP * scale).round().max(2.0) as i32;
    if !zoomed && (0..b).contains(&y) && (0..w).contains(&x) {
        return Some(if x < b * 2 {
            FrameHit::TopLeft
        } else if x >= w - b * 2 {
            FrameHit::TopRight
        } else {
            FrameHit::Top
        });
    }
    hit_test_caption(x, y, w, scale)
}

fn caption_button_colors(
    btn: CaptionButton,
    hover: bool,
    pressed: bool,
    active: bool,
    palette: &UiPalette,
) -> (Option<Rgba>, Rgba) {
    let idle_fg = if active {
        palette.text_primary
    } else {
        palette.text_muted
    };
    if btn == CaptionButton::Close && hover {
        let bg = if pressed {
            Rgba::new(0xA3, 0x2A, 0x1E, 0xFF)
        } else {
            Rgba::new(0xC4, 0x2B, 0x1C, 0xFF)
        };
        return (Some(bg), Rgba::new(0xFF, 0xFF, 0xFF, 0xFF));
    }
    if pressed {
        return (Some(palette.active_bg), idle_fg);
    }
    if hover {
        return (Some(palette.hover), idle_fg);
    }
    (None, idle_fg)
}

fn draw_caption_glyph(
    surface: &mut Surface<'_>,
    btn: CaptionButton,
    r: PhysicalRect,
    scale: f32,
    zoomed: bool,
    color: Rgba,
) {
    let cx = (r.x as f32 + r.width as f32 / 2.0).round();
    let cy = (r.y as f32 + r.height as f32 / 2.0).round();
    let half = (5.0 * scale).round();
    let stroke = scale.max(1.0);
    // 奇数像素粗的横竖线要落在像素中心，否则会糊成两行半透明像素。
    let snap = if stroke.round() as i32 % 2 == 1 {
        0.5
    } else {
        0.0
    };
    match btn {
        CaptionButton::Minimize => {
            let y = cy + snap;
            surface.draw_line_aa(cx - half, y, cx + half, y, stroke, color);
        }
        CaptionButton::Maximize => {
            let s = (half * 2.0) as i32;
            let x = (cx - half) as i32;
            let y = (cy - half) as i32;
            if zoomed {
                // 还原图标：后方方框只露出上、右两条边，前方是完整方框。
                let off = (2.0 * scale).round() as i32;
                let front = s - off;
                let (x0, y0, x1) = ((x + off) as f32, y as f32 + snap, (x + s) as f32 - snap);
                surface.draw_line_aa(x0, y0, x1, y0, stroke, color);
                surface.draw_line_aa(x1, y0, x1, (y + front) as f32, stroke, color);
                surface.stroke_rounded_rect(
                    PhysicalRect::new(x, y + off, front as u32, front as u32),
                    1.0,
                    stroke,
                    color,
                );
            } else {
                surface.stroke_rounded_rect(
                    PhysicalRect::new(x, y, s as u32, s as u32),
                    1.0,
                    stroke,
                    color,
                );
            }
        }
        CaptionButton::Close => {
            surface.draw_line_aa(cx - half, cy - half, cx + half, cy + half, stroke, color);
            surface.draw_line_aa(cx - half, cy + half, cx + half, cy - half, stroke, color);
        }
    }
}

/// 画标题栏底色、分隔线与按钮。
pub fn draw_caption(
    surface: &mut Surface<'_>,
    width: i32,
    height: i32,
    scale: f32,
    look: &CaptionLook,
    palette: &UiPalette,
) {
    surface.fill_rect(0, 0, width, height, palette.header_bg);
    surface.fill_rect(0, height - 1, width, 1, palette.divider);
    for btn in CaptionButton::ALL {
        let r = caption_button_rect(btn, width, scale);
        let hover = look.hover == Some(btn);
        let pressed = hover && look.pressed == Some(btn);
        let (bg, fg) = caption_button_colors(btn, hover, pressed, look.active, palette);
        if let Some(bg) = bg {
            surface.fill_rect(r.x, r.y, r.width as i32, r.height as i32, bg);
        }
        draw_caption_glyph(surface, btn, r, scale, look.maximized, fg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_hit_test_edges_caption_and_buttons() {
        let (w, h, s) = (900, 600, 1.0);
        assert_eq!(hit_test_frame(0, 300, w, h, s, false), Some(FrameHit::Left));
        assert_eq!(
            hit_test_frame(899, 300, w, h, s, false),
            Some(FrameHit::Right)
        );
        assert_eq!(
            hit_test_frame(450, 599, w, h, s, false),
            Some(FrameHit::Bottom)
        );
        assert_eq!(hit_test_frame(450, 0, w, h, s, false), Some(FrameHit::Top));
        assert_eq!(
            hit_test_frame(2, 2, w, h, s, false),
            Some(FrameHit::TopLeft)
        );
        assert_eq!(
            hit_test_frame(898, 598, w, h, s, false),
            Some(FrameHit::BottomRight)
        );
        assert_eq!(
            hit_test_frame(300, 20, w, h, s, false),
            Some(FrameHit::Caption)
        );
        assert_eq!(
            hit_test_frame(880, 20, w, h, s, false),
            Some(FrameHit::Button(CaptionButton::Close))
        );
        assert_eq!(
            hit_test_frame(830, 20, w, h, s, false),
            Some(FrameHit::Button(CaptionButton::Maximize))
        );
        assert_eq!(
            hit_test_frame(790, 20, w, h, s, false),
            Some(FrameHit::Button(CaptionButton::Minimize))
        );
        assert_eq!(hit_test_frame(300, 300, w, h, s, false), None);
        // 最大化后没有缩放边，贴边点击落到标题栏或按钮。
        assert_eq!(hit_test_frame(0, 300, w, h, s, true), None);
        assert_eq!(
            hit_test_frame(450, 0, w, h, s, true),
            Some(FrameHit::Caption)
        );
        assert_eq!(
            hit_test_frame(899, 0, w, h, s, true),
            Some(FrameHit::Button(CaptionButton::Close))
        );
    }

    #[test]
    fn standard_frame_keeps_system_borders_and_adds_top_edge() {
        let (w, s) = (900, 1.0);
        assert_eq!(hit_test_standard(450, 0, w, s, false), Some(FrameHit::Top));
        assert_eq!(
            hit_test_standard(3, 3, w, s, false),
            Some(FrameHit::TopLeft)
        );
        assert_eq!(
            hit_test_standard(897, 3, w, s, false),
            Some(FrameHit::TopRight)
        );
        assert_eq!(
            hit_test_standard(300, 20, w, s, false),
            Some(FrameHit::Caption)
        );
        assert_eq!(
            hit_test_standard(880, 20, w, s, false),
            Some(FrameHit::Button(CaptionButton::Close))
        );
        assert_eq!(
            hit_test_standard(830, 20, w, s, false),
            Some(FrameHit::Button(CaptionButton::Maximize))
        );
        assert_eq!(hit_test_standard(0, 300, w, s, false), None);
        // 最大化后点屏幕最右上角要能关闭窗口。
        assert_eq!(
            hit_test_standard(899, 0, w, s, true),
            Some(FrameHit::Button(CaptionButton::Close))
        );
        assert_eq!(
            hit_test_standard(450, 0, w, s, true),
            Some(FrameHit::Caption)
        );
    }

    #[test]
    fn caption_buttons_scale_with_dpi() {
        let r = caption_button_rect(CaptionButton::Close, 1000, 1.5);
        assert_eq!((r.x, r.y, r.width, r.height), (1000 - 69, 0, 69, 54));
    }
}
