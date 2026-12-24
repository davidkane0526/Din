//! 马赛克与模糊。

use super::super::{MosaicEffect, StrokeMode};
use din_core::{PhysicalPoint, PhysicalRect};

#[allow(clippy::too_many_arguments)]
pub fn draw_mosaic_annotation(
    mode: StrokeMode,
    rect: PhysicalRect,
    points: &[PhysicalPoint],
    brush_radius: f32,
    effect: MosaicEffect,
    strength: u32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    match mode {
        StrokeMode::Rect => match effect {
            MosaicEffect::Pixelate => {
                draw_mosaic_rect(rect, strength, bgra, width, height, origin, clip)
            }
            MosaicEffect::Blur => draw_blur_rect(rect, strength, bgra, width, height, origin, clip),
        },
        StrokeMode::Brush => {
            let r = brush_radius.round().max(4.0) as i32;
            for &pt in points {
                let area = PhysicalRect::new(pt.x - r, pt.y - r, (r * 2) as u32, (r * 2) as u32);
                match effect {
                    MosaicEffect::Pixelate => {
                        draw_mosaic_rect(area, strength, bgra, width, height, origin, clip)
                    }
                    MosaicEffect::Blur => draw_blur_rect(
                        area,
                        (strength / 2).max(4),
                        bgra,
                        width,
                        height,
                        origin,
                        clip,
                    ),
                }
            }
        }
    }
}

pub fn draw_mosaic_rect(
    rect: PhysicalRect,
    block_size: u32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let bs = block_size.max(4) as i32;
    let mut r = rect;
    if let Some(cl) = clip {
        let Some(inter) = r.intersect(&cl) else {
            return;
        };
        r = inter;
    }
    let lx0 = (r.x - origin.x).max(0);
    let ly0 = (r.y - origin.y).max(0);
    let lx1 = (r.right() - origin.x).min(width as i32);
    let ly1 = (r.bottom() - origin.y).min(height as i32);
    if lx1 <= lx0 || ly1 <= ly0 {
        return;
    }

    let mut by = ly0;
    while by < ly1 {
        let ey = (by + bs).min(ly1);
        let mut bx = lx0;
        while bx < lx1 {
            let ex = (bx + bs).min(lx1);
            let (mut sb, mut sg, mut sr) = (0u32, 0u32, 0u32);
            for py in by..ey {
                for px in bx..ex {
                    let idx = (py as usize * width + px as usize) * 4;
                    sb += bgra[idx] as u32;
                    sg += bgra[idx + 1] as u32;
                    sr += bgra[idx + 2] as u32;
                }
            }
            let cnt = ((ey - by) * (ex - bx)) as u32;
            let c = [(sb / cnt) as u8, (sg / cnt) as u8, (sr / cnt) as u8, 255];
            for py in by..ey {
                for px in bx..ex {
                    let idx = (py as usize * width + px as usize) * 4;
                    bgra[idx..idx + 4].copy_from_slice(&c);
                }
            }
            bx = ex;
        }
        by = ey;
    }
}

/// 快速可分离二维盒式滤波（近似高斯模糊），用于打码保护敏感内容。
pub fn draw_blur_rect(
    rect: PhysicalRect,
    strength: u32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let mut r = rect;
    if let Some(cl) = clip {
        let Some(inter) = r.intersect(&cl) else {
            return;
        };
        r = inter;
    }
    let lx0 = (r.x - origin.x).max(0) as usize;
    let ly0 = (r.y - origin.y).max(0) as usize;
    let lx1 = (r.right() - origin.x).min(width as i32).max(0) as usize;
    let ly1 = (r.bottom() - origin.y).min(height as i32).max(0) as usize;
    if lx1 <= lx0 + 1 || ly1 <= ly0 + 1 {
        return;
    }

    let rw = lx1 - lx0;
    let rh = ly1 - ly0;
    let rad = (strength / 2).clamp(2, 18) as usize;
    let mut temp = vec![0u8; rw * rh * 4];

    // 水平方向模糊
    for y in 0..rh {
        let row = (ly0 + y) * width;
        for x in 0..rw {
            let x0 = x.saturating_sub(rad);
            let x1 = (x + rad + 1).min(rw);
            let (mut sb, mut sg, mut sr) = (0u32, 0u32, 0u32);
            for sx in x0..x1 {
                let idx = (row + lx0 + sx) * 4;
                sb += bgra[idx] as u32;
                sg += bgra[idx + 1] as u32;
                sr += bgra[idx + 2] as u32;
            }
            let cnt = (x1 - x0) as u32;
            let dst = (y * rw + x) * 4;
            temp[dst] = (sb / cnt) as u8;
            temp[dst + 1] = (sg / cnt) as u8;
            temp[dst + 2] = (sr / cnt) as u8;
            temp[dst + 3] = 255;
        }
    }

    // 垂直方向模糊并回写
    for y in 0..rh {
        let y0 = y.saturating_sub(rad);
        let y1 = (y + rad + 1).min(rh);
        let cnt = (y1 - y0) as u32;
        for x in 0..rw {
            let (mut sb, mut sg, mut sr) = (0u32, 0u32, 0u32);
            for sy in y0..y1 {
                let idx = (sy * rw + x) * 4;
                sb += temp[idx] as u32;
                sg += temp[idx + 1] as u32;
                sr += temp[idx + 2] as u32;
            }
            let dst = ((ly0 + y) * width + lx0 + x) * 4;
            bgra[dst] = (sb / cnt) as u8;
            bgra[dst + 1] = (sg / cnt) as u8;
            bgra[dst + 2] = (sr / cnt) as u8;
            bgra[dst + 3] = 255;
        }
    }
}
