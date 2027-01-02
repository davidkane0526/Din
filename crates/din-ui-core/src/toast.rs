//! 桌面提示卡片与胶囊提示的绘制。

use din_core::{PhysicalRect, Rgba};

use crate::button_spacing::ink_center_dy;
use crate::icons::{draw_checkmark_icon, draw_toolbar_icon_sized};
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT, SUCCESS_GREEN};

/// 计算通知卡片右上角关闭按钮区域（位于标题行右侧、副标题行上方，互不遮挡）。
pub fn close_button_rect(width: i32, scale: f32) -> PhysicalRect {
    let sz = (22.0 * scale).round() as i32;
    let margin = (8.0 * scale).round() as i32;
    PhysicalRect::new((width - sz - margin).max(0), margin, sz as u32, sz as u32)
}

/// 绘制一张提示卡片所需的状态。
pub struct ToastView<'a> {
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub title: &'a str,
    pub subtitle: &'a str,
    /// 新版本提醒用升级图标，其余用完成对勾。
    pub is_update: bool,
    pub clickable: bool,
    pub hovered: bool,
    pub close_hovered: bool,
}

/// 画提示卡片，返回待绘文字。
pub fn rasterize_toast(bgra: &mut [u8], view: &ToastView, palette: &UiPalette) -> Vec<TextRun> {
    let w = view.width;
    let h = view.height;
    let s = view.scale;
    let radius = 11.0 * s;
    let full = PhysicalRect::new(0, 0, w as u32, h as u32);
    let action_hovered = view.hovered && !view.close_hovered && view.clickable;
    let border_color = if action_hovered {
        ACCENT
    } else {
        palette.border
    };
    let close_rect = close_button_rect(w, s);

    {
        let mut surface = Surface::new_premultiplied(w as usize, h as usize, bgra);
        surface.clear_transparent();
        surface.fill_rounded_rect(full, radius, palette.toolbar_bg);
        surface.stroke_rounded_rect(full, radius, (1.2 * s).max(1.0), border_color);

        let badge_d = 32.0 * s;
        let bx = 14.0 * s + badge_d * 0.5;
        let by = h as f32 * 0.5;
        if view.is_update {
            // 新版本提醒：浅蓝底圆 + 向上升级箭头 + 右上小红点
            surface.fill_circle(
                bx,
                by,
                badge_d * 0.5,
                if palette.is_dark {
                    Rgba::new(0x1D, 0x35, 0x57, 0xFF)
                } else {
                    Rgba::new(0xE8, 0xF3, 0xFF, 0xFF)
                },
            );
            let aw = 1.8 * s;
            let top_y = by - 6.0 * s;
            let bot_y = by + 6.0 * s;
            surface.draw_line_aa(bx, bot_y, bx, top_y, aw, ACCENT);
            surface.draw_line_aa(bx, top_y, bx - 4.8 * s, top_y + 4.8 * s, aw, ACCENT);
            surface.draw_line_aa(bx, top_y, bx + 4.8 * s, top_y + 4.8 * s, aw, ACCENT);
            surface.fill_circle(
                bx + badge_d * 0.34,
                by - badge_d * 0.34,
                4.2 * s,
                Rgba::new(0xEF, 0x44, 0x44, 0xFF),
            );
        } else {
            surface.fill_circle(bx, by, badge_d * 0.5, palette.success_soft);
            draw_checkmark_icon(&mut surface, bx, by, 14.0 * s, SUCCESS_GREEN);
        }

        if view.close_hovered {
            surface.fill_rounded_rect(close_rect, 6.0 * s, palette.hover);
        }
        let close_cx = close_rect.x as f32 + close_rect.width as f32 * 0.5;
        let close_cy = close_rect.y as f32 + close_rect.height as f32 * 0.5;
        let close_fg = if view.close_hovered {
            palette.text_primary
        } else {
            palette.text_hint
        };
        draw_toolbar_icon_sized(
            &mut surface,
            ToolbarAction::Cancel,
            close_cx,
            close_cy,
            13.5 * s,
            close_fg,
        );
    }

    let text_x = (56.0 * s).round() as i32;
    let title_w = (close_rect.x - text_x - (6.0 * s).round() as i32).max(40);
    let sub_w = (w - text_x - (14.0 * s).round() as i32).max(40);
    let has_subtitle = !view.subtitle.is_empty();
    let title_y = if has_subtitle {
        (11.0 * s).round() as i32
    } else {
        ((h as f32 - 22.0 * s) * 0.5).round() as i32
    };
    let title_h = (22.0 * s).round() as i32;
    let sub_y = (35.0 * s).round() as i32;
    let sub_h = (20.0 * s).round() as i32;

    let sub_color = if action_hovered {
        ACCENT
    } else {
        palette.text_muted
    };

    let mut texts = vec![TextRun {
        x: text_x,
        y: title_y,
        width: title_w,
        height: title_h,
        text: view.title.into(),
        style: TextStyle::UiBodySemibold,
        align: TextAlign::LeftEllipsis,
        color: palette.text_primary,
    }];
    if has_subtitle {
        texts.push(TextRun {
            x: text_x,
            y: sub_y,
            width: sub_w,
            height: sub_h,
            text: view.subtitle.into(),
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color: sub_color,
        });
    }
    texts
}

/// 画胶囊提示，返回待绘文字。
pub fn rasterize_pill(
    bgra: &mut [u8],
    (w, h): (i32, i32),
    s: f32,
    text: &str,
    palette: &UiPalette,
) -> Vec<TextRun> {
    {
        let mut surface = Surface::new_premultiplied(w as usize, h as usize, bgra);
        surface.clear_transparent();
        let rect = PhysicalRect::new(0, 0, w as u32, h as u32);
        let r = h as f32 * 0.5;
        surface.fill_rounded_rect(rect, r, palette.pill_bg);
        surface.stroke_rounded_rect(rect, r, (1.0 * s).max(1.0), palette.pill_border);
    }
    // 整高行盒居中 + 实测墨迹中心校正（规则 02），不再用写死行高凑位置；
    // 模型校正量取整为 0 时胶囊文字同样偏下（beta.17 快照实测约 1.5px）。
    vec![TextRun {
        x: 0,
        y: ink_center_dy(text, TextStyle::UiBodySemibold, s, h),
        width: w,
        height: h,
        text: text.into(),
        style: TextStyle::UiBodySemibold,
        align: TextAlign::Center,
        color: palette.pill_text,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_button_fits_top_right_without_overlapping_subtitle() {
        for scale in [1.0f32, 1.5, 2.0] {
            let w = (340.0 * scale).round() as i32;
            let h = (68.0 * scale).round() as i32;
            let rc = close_button_rect(w, scale);
            assert!(rc.x > 0 && rc.right() < w);
            assert!(rc.y > 0 && rc.bottom() < h);
            let sub_y = (35.0 * scale).round() as i32;
            assert!(
                rc.bottom() <= sub_y,
                "close button bottom {} overlaps subtitle y {}",
                rc.bottom(),
                sub_y
            );
        }
    }
}
