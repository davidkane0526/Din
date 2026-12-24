//! 把排好的一行字画成灰度遮罩，再叠加到 BGRA 画面上。

use ab_glyph::{point, Font};
use din_core::Rgba;

use super::fonts::Role;
use super::layout::{px_scale, Line, Setter};

/// 没有斜体字体时的倾斜量，约 12 度。
const ITALIC_SLOPE: f32 = 0.21;

/// 灰度遮罩，0 为空白，255 为完全覆盖。
pub struct Mask {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Mask {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            data: vec![0; width * height],
            width,
            height,
        }
    }

    fn cover(&mut self, x: i32, y: i32, coverage: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let dst = &mut self.data[y as usize * self.width + x as usize];
        *dst = (*dst).max((coverage.clamp(0.0, 1.0) * 255.0).round() as u8);
    }

    /// 以 `(x, baseline)` 为起点画一行。缺少粗体字体时横向多画一遍来加粗。
    pub fn draw_line(&mut self, setter: &Setter, line: &Line, x: f32, baseline: f32) {
        for glyph in &line.glyphs {
            let scale = px_scale(glyph.face, setter.em);
            let placed = glyph
                .id
                .with_scale_and_position(scale, point(x + glyph.x, baseline));
            let Some(outline) = glyph.face.font.outline_glyph(placed) else {
                continue;
            };
            let origin = outline.px_bounds().min;
            let (ox, oy) = (origin.x as i32, origin.y as i32);
            let embolden = setter.role == Role::Bold && !glyph.face.bold;
            let extra = if embolden {
                (setter.em / 24.0).ceil() as i32
            } else {
                0
            };
            outline.draw(|gx, gy, coverage| {
                for dx in 0..=extra {
                    self.cover(ox + gx as i32 + dx, oy + gy as i32, coverage);
                }
            });
        }
    }

    /// 以基线为轴向右倾斜。
    pub fn slant(&mut self, baseline: f32) {
        for y in 0..self.height {
            let shift = (baseline - y as f32) * ITALIC_SLOPE;
            let row = &mut self.data[y * self.width..(y + 1) * self.width];
            let src = row.to_vec();
            let at = |i: i32| usize::try_from(i).ok().and_then(|i| src.get(i)).copied();
            for (x, dst) in row.iter_mut().enumerate() {
                let from = x as f32 - shift;
                let left = from.floor();
                let t = from - left;
                let a = at(left as i32).unwrap_or(0) as f32;
                let b = at(left as i32 + 1).unwrap_or(0) as f32;
                *dst = (a + (b - a) * t).round() as u8;
            }
        }
    }
}

/// 自上而下的 BGRA 画面；预乘与不透明画面都适用。
pub struct TextSurface<'a> {
    pub pixels: &'a mut [u8],
    pub width: i32,
    pub height: i32,
}

impl TextSurface<'_> {
    pub fn blend(&mut self, mask: &Mask, x: i32, y: i32, color: Rgba) {
        for my in 0..mask.height as i32 {
            let py = y + my;
            if py < 0 || py >= self.height {
                continue;
            }
            for mx in 0..mask.width as i32 {
                let px = x + mx;
                if px < 0 || px >= self.width {
                    continue;
                }
                let cover = mask.data[my as usize * mask.width + mx as usize] as u32;
                let a = (cover * color.a as u32 + 127) / 255;
                if a == 0 {
                    continue;
                }
                let at = (py as usize * self.width as usize + px as usize) * 4;
                let dst = &mut self.pixels[at..at + 4];
                for (d, s) in dst.iter_mut().zip([color.b, color.g, color.r, 255]) {
                    *d = ((s as u32 * a + *d as u32 * (255 - a) + 127) / 255) as u8;
                }
            }
        }
    }
}
