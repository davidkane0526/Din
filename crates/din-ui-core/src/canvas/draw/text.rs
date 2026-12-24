//! 文字、序号与描边遮罩。

use super::super::WHITE;
use super::stroke::put_pixel;
use crate::text::rasterize_text_mask;
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

/// 借助 DirectWrite 离屏灰度抗锯齿渲染中文/英文/罗马数字文本，并生成平滑自适应圆形描边。
#[allow(clippy::too_many_arguments)]
pub fn draw_text_label(
    pos: PhysicalPoint,
    text: &str,
    color: Rgba,
    font_size: u32,
    bold: bool,
    italic: bool,
    outline: bool,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    if text.is_empty() {
        return;
    }
    let Some((mask, mw, mh)) = rasterize_text_mask(text, font_size as i32, bold, italic, false)
    else {
        return;
    };
    let lx = pos.x - origin.x;
    let ly = pos.y - origin.y;

    if outline {
        let halo = if color == WHITE {
            Rgba::new(0x18, 0x1A, 0x20, 0xCC)
        } else {
            Rgba::new(0xFF, 0xFF, 0xFF, 0xDC)
        };
        let radius = ((font_size as f32 * 0.065).round() as i32).clamp(1, 4);
        let (halo_mask, hw, hh) = dilate_circular_mask(&mask, mw, mh, radius);
        blit_mask(
            &halo_mask,
            hw,
            hh,
            lx - radius,
            ly - radius,
            halo,
            bgra,
            width,
            height,
            clip,
            origin,
        );
    }
    blit_mask(
        &mask, mw, mh, lx, ly, color, bgra, width, height, clip, origin,
    );
}

/// 生成单次均匀的圆形膨胀描边遮罩，避免 4 方向叠加导致的重影与大字号断边。
pub fn dilate_circular_mask(
    mask: &[u8],
    mw: usize,
    mh: usize,
    radius: i32,
) -> (Vec<u8>, usize, usize) {
    let r = radius.max(1) as usize;
    let ow = mw + r * 2;
    let oh = mh + r * 2;
    let mut out = vec![0u8; ow * oh];
    let rf = radius as f32;
    let mut kernel: Vec<(i32, i32, f32)> = Vec::new();
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            if d <= rf + 0.35 {
                let w = ((rf + 0.35 - d) / 0.85).clamp(0.0, 1.0);
                kernel.push((dx, dy, w));
            }
        }
    }

    for sy in 0..mh {
        let row = sy * mw;
        for sx in 0..mw {
            let src = mask[row + sx];
            if src == 0 {
                continue;
            }
            let cx = sx as i32 + radius;
            let cy = sy as i32 + radius;
            for &(dx, dy, w) in &kernel {
                let val = ((src as f32 * w).round() as u32).min(255) as u8;
                let idx = (cy + dy) as usize * ow + (cx + dx) as usize;
                if val > out[idx] {
                    out[idx] = val;
                }
            }
        }
    }
    (out, ow, oh)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_centered_gdi_text(
    center: PhysicalPoint,
    text: &str,
    circle_size: u32,
    color: Rgba,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let char_count = text.chars().count().max(1) as f32;
    let font_px = ((circle_size as f32 * 0.56) / (1.0 + (char_count - 1.0) * 0.32))
        .round()
        .clamp(11.0, 48.0) as i32;
    let Some((mask, mw, mh)) = rasterize_text_mask(text, font_px, true, false, true) else {
        return;
    };
    let lx = center.x - origin.x - mw as i32 / 2;
    let ly = center.y - origin.y - mh as i32 / 2;
    blit_mask(
        &mask, mw, mh, lx, ly, color, bgra, width, height, clip, origin,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn blit_mask(
    mask: &[u8],
    mw: usize,
    mh: usize,
    lx: i32,
    ly: i32,
    color: Rgba,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    clip: Option<PhysicalRect>,
    origin: PhysicalPoint,
) {
    for y in 0..mh {
        for x in 0..mw {
            let alpha = mask[y * mw + x];
            if alpha > 0 {
                put_pixel(
                    bgra,
                    width,
                    height,
                    lx + x as i32,
                    ly + y as i32,
                    color,
                    alpha as f32 / 255.0,
                    clip,
                    origin,
                );
            }
        }
    }
}

pub fn to_roman(mut n: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for &(v, sym) in TABLE {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

pub fn to_alpha(n: u32, base: u8) -> String {
    let idx = (n - 1) % 26;
    ((base + idx as u8) as char).to_string()
}

pub fn to_chinese(n: u32) -> String {
    const DIGITS: &[&str] = &["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if n < 10 {
        return DIGITS[n as usize].into();
    }
    if n < 20 {
        return format!("十{}", DIGITS[(n - 10) as usize]);
    }
    if n < 100 {
        return format!(
            "{}十{}",
            DIGITS[(n / 10) as usize],
            DIGITS[(n % 10) as usize]
        );
    }
    n.to_string()
}
