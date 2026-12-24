//! 录屏开始前的倒计时：圆底、大号数字与外圈进度环。

use din_core::{tr, PhysicalRect, Rgba};

use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT};

/// 圆的直径（DIP）。
pub const SIZE: f32 = 132.0;

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba::new(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), l(a.a, b.a))
}

/// 画一帧。`n` 为边长像素，`frac` 为本秒已过去的比例（0→1），进度环随之收拢。
pub fn render_countdown(
    remaining: u32,
    n: i32,
    s: f32,
    frac: f32,
    palette: &UiPalette,
    bgra: &mut [u8],
) -> Vec<TextRun> {
    {
        let mut surface = Surface::new_premultiplied(n as usize, n as usize, bgra);
        surface.clear_transparent();
        let rect = PhysicalRect::new(0, 0, n as u32, n as u32);
        let r = n as f32 * 0.5;
        surface.fill_rounded_rect(rect, r, palette.pill_bg);
        surface.stroke_rounded_rect(rect, r, (1.0 * s).max(1.0), palette.pill_border);

        // 进度环：底环为淡色，剩余部分为强调色，从 12 点方向顺时针。
        let ring_r = r - 9.0 * s;
        let ring_w = (3.0 * s).max(2.0);
        let track = mix(palette.pill_bg, palette.pill_text, 0.22);
        let steps = 120;
        let left = 1.0 - frac;
        for i in 0..steps {
            let t0 = i as f32 / steps as f32;
            let t1 = (i + 1) as f32 / steps as f32;
            let color = if t0 < left { ACCENT } else { track };
            let a0 = -std::f32::consts::FRAC_PI_2 + t0 * std::f32::consts::TAU;
            let a1 = -std::f32::consts::FRAC_PI_2 + t1 * std::f32::consts::TAU;
            surface.draw_line_aa(
                r + ring_r * a0.cos(),
                r + ring_r * a0.sin(),
                r + ring_r * a1.cos(),
                r + ring_r * a1.sin(),
                ring_w,
                color,
            );
        }
    }
    let line_h = (88.0 * s).round() as i32;
    let caption_h = (18.0 * s).round() as i32;
    vec![
        TextRun {
            x: 0,
            y: (n - line_h) / 2 - (8.0 * s).round() as i32,
            width: n,
            height: line_h,
            text: remaining.to_string(),
            style: TextStyle::UiDisplay,
            align: TextAlign::Center,
            color: palette.pill_text,
        },
        TextRun {
            x: 0,
            y: n / 2 + (24.0 * s).round() as i32,
            width: n,
            height: caption_h,
            text: tr!("即将开始录制", "Starting soon").into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: mix(palette.pill_text, palette.pill_bg, 0.35),
        },
    ]
}
