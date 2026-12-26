//! 32 位 BGRA 软件像素画布与抗锯齿 SDF 绘图原语。
//!
//! 提供矩形、圆角矩形（四角局部 SDF + 平直段整行填充）、空心圆角描边（跳过内部像素）、
//! 3 层轻量柔和投影、抗锯齿圆/圆环/彩虹描边以及胶囊线段等基础渲染能力。

use din_core::{PhysicalRect, Rgba};
/// 浅色模式下截图浮层忽略黑色遮罩时使用的未压暗原图视图。
#[derive(Clone, Copy)]
pub(crate) struct UnmaskedBackdrop<'a> {
    pub(crate) bgra: &'a [u8],
    pub(crate) stride_px: usize,
    pub(crate) src_x0: usize,
    pub(crate) src_y0: usize,
    pub(crate) highlight_local: Option<PhysicalRect>,
}

pub struct Surface<'a> {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) bgra: &'a mut [u8],
    pub(crate) premultiplied: bool,
    pub(crate) unmasked_backdrop: Option<UnmaskedBackdrop<'a>>,
}

impl<'a> Surface<'a> {
    pub fn new(width: usize, height: usize, bgra: &'a mut [u8]) -> Self {
        Self {
            width,
            height,
            bgra,
            premultiplied: false,
            unmasked_backdrop: None,
        }
    }

    pub fn new_premultiplied(width: usize, height: usize, bgra: &'a mut [u8]) -> Self {
        Self {
            width,
            height,
            bgra,
            premultiplied: true,
            unmasked_backdrop: None,
        }
    }

    /// 绑定未压暗的原始屏幕截图，供浅色模式下的浮层软件材质跳过截图黑色遮罩直接采样。
    pub fn with_unmasked_backdrop(
        mut self,
        bgra: &'a [u8],
        stride_px: usize,
        src_x0: usize,
        src_y0: usize,
        highlight_local: Option<PhysicalRect>,
    ) -> Self {
        self.unmasked_backdrop = Some(UnmaskedBackdrop {
            bgra,
            stride_px,
            src_x0,
            src_y0,
            highlight_local,
        });
        self
    }

    #[inline]
    pub fn clear_transparent(&mut self) {
        self.bgra.fill(0);
    }

    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    #[inline]
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        self.bgra
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, c: Rgba, alpha_scale: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let a = ((c.a as f32) * alpha_scale).round().clamp(0.0, 255.0) as u32;
        if a == 0 {
            return;
        }
        let idx = (y as usize * self.width + x as usize) * 4;
        if a == 255 {
            self.bgra[idx] = c.b;
            self.bgra[idx + 1] = c.g;
            self.bgra[idx + 2] = c.r;
            self.bgra[idx + 3] = 255;
        } else if self.premultiplied {
            let pb = (c.b as u32 * a + 127) / 255;
            let pg = (c.g as u32 * a + 127) / 255;
            let pr = (c.r as u32 * a + 127) / 255;
            let inv = 255 - a;
            self.bgra[idx] = (pb + (self.bgra[idx] as u32 * inv + 127) / 255).min(255) as u8;
            self.bgra[idx + 1] =
                (pg + (self.bgra[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
            self.bgra[idx + 2] =
                (pr + (self.bgra[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
            self.bgra[idx + 3] = (a + (self.bgra[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
        } else {
            let inv = 255 - a;
            self.bgra[idx] = ((c.b as u32 * a + self.bgra[idx] as u32 * inv + 127) / 255) as u8;
            self.bgra[idx + 1] =
                ((c.g as u32 * a + self.bgra[idx + 1] as u32 * inv + 127) / 255) as u8;
            self.bgra[idx + 2] =
                ((c.r as u32 * a + self.bgra[idx + 2] as u32 * inv + 127) / 255) as u8;
            self.bgra[idx + 3] = 255;
        }
    }

    /// 直接覆写矩形区域像素（不做 SrcOver 混合），用于半透明吸顶标题栏/底栏彻底遮盖下方滚动内容。
    pub fn replace_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        let px_val = if self.premultiplied {
            let a = c.a as u32;
            [
                ((c.b as u32 * a + 127) / 255) as u8,
                ((c.g as u32 * a + 127) / 255) as u8,
                ((c.r as u32 * a + 127) / 255) as u8,
                c.a,
            ]
        } else {
            [c.b, c.g, c.r, 255]
        };
        for py in y0..y1 {
            let row_start = (py as usize * self.width + x0 as usize) * 4;
            let row = &mut self.bgra[row_start..row_start + (x1 - x0) as usize * 4];
            for px in row.as_chunks_mut::<4>().0 {
                *px = px_val;
            }
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        if c.a == 255 {
            for py in y0..y1 {
                let row_start = (py as usize * self.width + x0 as usize) * 4;
                let row = &mut self.bgra[row_start..row_start + (x1 - x0) as usize * 4];
                for px in row.as_chunks_mut::<4>().0 {
                    *px = [c.b, c.g, c.r, 255];
                }
            }
        } else if self.premultiplied {
            if c.a == 0 {
                return;
            }
            let a = c.a as u32;
            let pb = (c.b as u32 * a + 127) / 255;
            let pg = (c.g as u32 * a + 127) / 255;
            let pr = (c.r as u32 * a + 127) / 255;
            let inv = 255 - a;
            for py in y0..y1 {
                let row_start = (py as usize * self.width + x0 as usize) * 4;
                let row = &mut self.bgra[row_start..row_start + (x1 - x0) as usize * 4];
                for px in row.as_chunks_mut::<4>().0 {
                    px[0] = (pb + (px[0] as u32 * inv + 127) / 255).min(255) as u8;
                    px[1] = (pg + (px[1] as u32 * inv + 127) / 255).min(255) as u8;
                    px[2] = (pr + (px[2] as u32 * inv + 127) / 255).min(255) as u8;
                    px[3] = (a + (px[3] as u32 * inv + 127) / 255).min(255) as u8;
                }
            }
        } else {
            let a = c.a as u32;
            let inv = 255 - a;
            for py in y0..y1 {
                let row_start = (py as usize * self.width + x0 as usize) * 4;
                let row = &mut self.bgra[row_start..row_start + (x1 - x0) as usize * 4];
                for px in row.as_chunks_mut::<4>().0 {
                    px[0] = ((c.b as u32 * a + px[0] as u32 * inv + 127) / 255) as u8;
                    px[1] = ((c.g as u32 * a + px[1] as u32 * inv + 127) / 255) as u8;
                    px[2] = ((c.r as u32 * a + px[2] as u32 * inv + 127) / 255) as u8;
                    px[3] = 255;
                }
            }
        }
    }

    pub(crate) fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, thickness: i32, c: Rgba) {
        self.fill_rect(x, y, w, thickness, c);
        self.fill_rect(x, y + h - thickness, w, thickness, c);
        self.fill_rect(x, y + thickness, thickness, (h - thickness * 2).max(0), c);
        self.fill_rect(
            x + w - thickness,
            y + thickness,
            thickness,
            (h - thickness * 2).max(0),
            c,
        );
    }

    /// 只填充圆角矩形中 `span` 这一段（占宽度比例的左右端），圆角沿用整个矩形。
    ///
    /// `soft` 为 false 时竖边清晰（抗锯齿）；为 true 时由段中央向两端渐隐，用作流光。
    pub fn fill_rounded_rect_span(
        &mut self,
        r: PhysicalRect,
        radius: f32,
        span: (f32, f32),
        soft: bool,
        c: Rgba,
    ) {
        let (hw, hh) = (r.width as f32 * 0.5, r.height as f32 * 0.5);
        let at = |f: f32| r.x as f32 + r.width as f32 * f;
        let (left, right) = (at(span.0.max(0.0)), at(span.1.min(1.0)));
        let (start, len) = (at(span.0), at(span.1) - at(span.0));
        for py in r.y.max(0)..r.bottom().min(self.height as i32) {
            let dy = (py as f32 + 0.5 - r.y as f32 - hh).abs() - (hh - radius);
            for px in (left as i32).max(0)..(right.ceil() as i32).min(self.width as i32) {
                let x = px as f32;
                let mut edge = (right.min(x + 1.0) - left.max(x)).clamp(0.0, 1.0);
                if soft {
                    let t = (x + 0.5 - start) / len;
                    edge *= (4.0 * t * (1.0 - t)).clamp(0.0, 1.0);
                }
                let dx = (x + 0.5 - r.x as f32 - hw).abs() - (hw - radius);
                let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0) * edge;
                if cov > 0.0 {
                    self.blend_pixel(px, py, c, cov);
                }
            }
        }
    }

    /// 仅在四个圆角正方形区域计算 SDF，中间与上下平直段直接走整行填充，兼顾抗锯齿与高帧率。
    pub fn fill_rounded_rect(&mut self, r: PhysicalRect, radius: f32, c: Rgba) {
        let corner = (radius.ceil() as i32)
            .min(r.width as i32 / 2)
            .min(r.height as i32 / 2);
        if corner <= 0 {
            self.fill_rect(r.x, r.y, r.width as i32, r.height as i32, c);
            return;
        }

        let mid_h = r.height as i32 - corner * 2;
        if mid_h > 0 {
            self.fill_rect(r.x, r.y + corner, r.width as i32, mid_h, c);
        }

        let cx = r.x as f32 + r.width as f32 * 0.5;
        let cy = r.y as f32 + r.height as f32 * 0.5;
        let hx = r.width as f32 * 0.5 - radius;
        let hy = r.height as f32 * 0.5 - radius;
        let mid_w = r.width as i32 - corner * 2;
        let split_horizontal = radius >= 0.5 && mid_w > 0;

        for band in [r.y..r.y + corner, r.bottom() - corner..r.bottom()] {
            let y0 = band.start.max(0);
            let y1 = band.end.min(self.height as i32);
            if y1 <= y0 {
                continue;
            }
            if split_horizontal {
                self.fill_rect(r.x + corner, y0, mid_w, y1 - y0, c);
                let lx0 = r.x.max(0);
                let lx1 = (r.x + corner).min(self.width as i32);
                let rx0 = (r.right() - corner).max(0);
                let rx1 = r.right().min(self.width as i32);
                for py in y0..y1 {
                    let dy = (py as f32 + 0.5 - cy).abs() - hy;
                    for px in lx0..lx1 {
                        let dx = (px as f32 + 0.5 - cx).abs() - hx;
                        let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            self.blend_pixel(px, py, c, cov);
                        }
                    }
                    for px in rx0..rx1 {
                        let dx = (px as f32 + 0.5 - cx).abs() - hx;
                        let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            self.blend_pixel(px, py, c, cov);
                        }
                    }
                }
            } else {
                let x0 = r.x.max(0);
                let x1 = r.right().min(self.width as i32);
                for py in y0..y1 {
                    let dy = (py as f32 + 0.5 - cy).abs() - hy;
                    for px in x0..x1 {
                        let dx = (px as f32 + 0.5 - cx).abs() - hx;
                        let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            self.blend_pixel(px, py, c, cov);
                        }
                    }
                }
            }
        }
    }

    pub fn stroke_rounded_rect(&mut self, r: PhysicalRect, radius: f32, thickness: f32, c: Rgba) {
        let x0 = (r.x - 1).max(0);
        let y0 = (r.y - 1).max(0);
        let x1 = (r.right() + 1).min(self.width as i32);
        let y1 = (r.bottom() + 1).min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        let cx = r.x as f32 + r.width as f32 * 0.5;
        let cy = r.y as f32 + r.height as f32 * 0.5;
        let hx = r.width as f32 * 0.5 - radius;
        let hy = r.height as f32 * 0.5 - radius;
        let stroke_inset = (thickness + 2.0).ceil() as i32;
        let corner_inset = (radius.ceil() as i32).max(stroke_inset);

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let in_top_or_bottom_edge = py < r.y + stroke_inset || py >= r.bottom() - stroke_inset;
            if in_top_or_bottom_edge {
                for px in x0..x1 {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let dist = sd_rounded_box(dx, dy, radius);
                    let outer = (0.5 - dist).clamp(0.0, 1.0);
                    let inner = (0.5 - (dist + thickness)).clamp(0.0, 1.0);
                    let cov = (outer - inner).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend_pixel(px, py, c, cov);
                    }
                }
            } else {
                let side = if py < r.y + corner_inset || py >= r.bottom() - corner_inset {
                    corner_inset
                } else {
                    stroke_inset
                };
                let left_end = (r.x + side).min(x1);
                let right_start = (r.right() - side).max(left_end);
                for px in x0..left_end {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let dist = sd_rounded_box(dx, dy, radius);
                    let outer = (0.5 - dist).clamp(0.0, 1.0);
                    let inner = (0.5 - (dist + thickness)).clamp(0.0, 1.0);
                    let cov = (outer - inner).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend_pixel(px, py, c, cov);
                    }
                }
                for px in right_start..x1 {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let dist = sd_rounded_box(dx, dy, radius);
                    let outer = (0.5 - dist).clamp(0.0, 1.0);
                    let inner = (0.5 - (dist + thickness)).clamp(0.0, 1.0);
                    let cov = (outer - inner).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend_pixel(px, py, c, cov);
                    }
                }
            }
        }
    }

    /// 柔和投影：按圆角矩形的有向距离解析计算两层（环境光 + 主光）高斯状衰减，
    /// 边缘连续无台阶；扩散范围随 `offset_y`（调用方已按 DPI 换算）等比放大，
    /// 浮层自身覆盖的区域不画，避免半透明面板底下透出一层灰。
    pub fn draw_soft_shadow(&mut self, r: PhysicalRect, radius: f32, offset_y: i32) {
        if r.width == 0 || r.height == 0 {
            return;
        }
        let reach = shadow_reach(offset_y);
        let reach_f = reach as f32;
        let off = offset_y.max(0) as f32;
        let rw = r.width as f32;
        let rh = r.height as f32;
        let rad = radius.min(rw * 0.5).min(rh * 0.5).max(0.0);
        let cx = r.x as f32 + rw * 0.5;
        let cy = r.y as f32 + rh * 0.5;
        let hx = rw * 0.5 - rad;
        let hy = rh * 0.5 - rad;
        // 主光层：略收窄后下移，形成底部更浓、顶部几乎看不见的自然投影。
        let key_inset = (reach_f * 0.18).min(rw * 0.25);
        let key_sigma = reach_f * 0.42;
        let amb_sigma = reach_f * 0.22;
        let key_a = 0.17f32;
        let amb_a = 0.07f32;

        let x0 = (r.x - reach).max(0);
        let y0 = (r.y - reach / 2).max(0);
        let x1 = (r.right() + reach).min(self.width as i32);
        let y1 = (r.bottom() + offset_y.max(0) + reach).min(self.height as i32);
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let dx = (fx - cx).abs() - hx;
                let d_panel = sd_rounded_box(dx, (fy - cy).abs() - hy, rad);
                let panel_cov = (0.5 - d_panel).clamp(0.0, 1.0);
                if panel_cov >= 1.0 {
                    continue;
                }
                let d_amb = d_panel;
                let d_key = sd_rounded_box(dx + key_inset, (fy - cy - off).abs() - hy, rad);
                let a =
                    key_a * soft_falloff(d_key, key_sigma) + amb_a * soft_falloff(d_amb, amb_sigma);
                let a = a * (1.0 - panel_cov);
                if a > 0.003 {
                    self.blend_pixel(px, py, Rgba::new(0, 0, 0, 255), a.min(1.0));
                }
            }
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, c: Rgba) {
        let x0 = (cx - radius - 1.0).floor().max(0.0) as i32;
        let y0 = (cy - radius - 1.0).floor().max(0.0) as i32;
        let x1 = (cx + radius + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + 1.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - radius)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, c, cov);
                }
            }
        }
    }

    pub(crate) fn stroke_rainbow_rounded_rect(
        &mut self,
        rect: PhysicalRect,
        radius: f32,
        thickness: f32,
    ) {
        let rw = rect.width as f32;
        let rh = rect.height as f32;
        let r = radius.min(rw * 0.5).min(rh * 0.5);
        let half_w = rw * 0.5;
        let half_h = rh * 0.5;
        let cx = rect.x as f32 + half_w;
        let cy = rect.y as f32 + half_h;
        let x0 = (rect.x - 1).max(0);
        let y0 = (rect.y - 1).max(0);
        let x1 = (rect.right() + 1).min(self.width as i32);
        let y1 = (rect.bottom() + 1).min(self.height as i32);

        for py in y0..y1 {
            for px in x0..x1 {
                let fx = px as f32 + 0.5 - cx;
                let fy = py as f32 + 0.5 - cy;
                let d = sd_rounded_box(fx.abs() - (half_w - r), fy.abs() - (half_h - r), r);
                let cov = (0.5 - d).clamp(0.0, 1.0) * (d + thickness + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let angle = fy.atan2(fx);
                    let hue = (angle / std::f32::consts::TAU + 1.0) % 1.0;
                    self.blend_pixel(px, py, hsv_to_rgba(hue, 0.85, 0.96), cov);
                }
            }
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, c: Rgba) {
        let x0 = (cx - radius - 1.0).floor().max(0.0) as i32;
        let y0 = (cy - radius - 1.0).floor().max(0.0) as i32;
        let x1 = (cx + radius + 1.0).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + 1.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt() - radius;
                let outer = (0.5 - dist).clamp(0.0, 1.0);
                let inner = (0.5 - (dist + thickness)).clamp(0.0, 1.0);
                let cov = (outer - inner).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, c, cov);
                }
            }
        }
    }

    pub fn draw_line_aa(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgba) {
        let half = width * 0.5;
        let pad = half + 1.5;
        let min_x = x0.min(x1).floor() as i32 - pad.ceil() as i32;
        let max_x = x0.max(x1).ceil() as i32 + pad.ceil() as i32;
        let min_y = y0.min(y1).floor() as i32 - pad.ceil() as i32;
        let max_y = y0.max(y1).ceil() as i32 + pad.ceil() as i32;

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = (vx * vx + vy * vy).max(1e-6);

        for py in min_y.max(0)..=max_y.min(self.height as i32 - 1) {
            let fy = py as f32 + 0.5;
            for px in min_x.max(0)..=max_x.min(self.width as i32 - 1) {
                let fx = px as f32 + 0.5;
                let t = (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0);
                let dx = fx - (x0 + t * vx);
                let dy = fy - (y0 + t * vy);
                let dist = (dx * dx + dy * dy).sqrt() - half;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, c, cov);
                }
            }
        }
    }
}

fn hsv_to_rgba(h: f32, s: f32, v: f32) -> Rgba {
    let h6 = (h * 6.0).rem_euclid(6.0);
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h6 as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Rgba::new(
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
        255,
    )
}

/// 擦掉圆角卡片最外圈 `rim` 像素（预乘 BGRA），露出后面材质自己画的描边。
pub fn clear_rim(bgra: &mut [u8], (w, h): (i32, i32), radius: f32, rim: i32) {
    if rim <= 0 || w.min(h) < rim * 4 {
        return;
    }
    let radius = (radius.min(w.min(h) as f32 * 0.5) - rim as f32).max(0.0);
    let hx = (w as f32 * 0.5 - rim as f32) - radius;
    let hy = (h as f32 * 0.5 - rim as f32) - radius;
    // 只有四角的弧线和四条边需要改，中间整段跳过。
    let band = rim + radius.ceil() as i32;
    for (y, row) in bgra
        .chunks_exact_mut(w as usize * 4)
        .take(h as usize)
        .enumerate()
    {
        let y = y as i32;
        let edge = if y < band || y >= h - band { band } else { rim };
        let full = y < rim || y >= h - rim;
        let dy = (y as f32 + 0.5 - h as f32 * 0.5).abs() - hy;
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = x as i32;
            if !full && x >= edge && x < w - edge {
                continue;
            }
            let dx = (x as f32 + 0.5 - w as f32 * 0.5).abs() - hx;
            let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
            if cov < 1.0 {
                for c in px {
                    *c = (*c as f32 * cov).round() as u8;
                }
            }
        }
    }
}

/// 投影最大扩散距离（物理像素），与 `shadow_bounds` 的脏区外扩保持一致。
#[inline]
pub(crate) fn shadow_reach(offset_y: i32) -> i32 {
    ((offset_y.max(1) as f32) * 3.4).clamp(7.0, 22.0).ceil() as i32
}

/// 有向距离 → 覆盖率的平滑衰减（近似高斯模糊后的边缘，erfc 的 tanh 近似）。
#[inline]
fn soft_falloff(d: f32, sigma: f32) -> f32 {
    let t = d / sigma.max(0.5);
    0.5 - 0.5 * (t * 1.1).tanh()
}

#[inline]
pub(crate) fn sd_rounded_box(dx: f32, dy: f32, radius: f32) -> f32 {
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    let outside = (ox * ox + oy * oy).sqrt();
    let inside = dx.max(dy).min(0.0);
    outside + inside - radius
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_span_is_clipped_part_of_full_fill() {
        let (w, h) = (160usize, 60usize);
        let rect = PhysicalRect::new(10, 8, 120, 32);
        let c = Rgba::new(0x25, 0x89, 0xFF, 0xFF);
        let render = |span, soft| {
            let mut buf = vec![0x40u8; w * h * 4];
            Surface::new(w, h, &mut buf).fill_rounded_rect_span(rect, 8.0, span, soft, c);
            buf
        };
        let mut full = vec![0x40u8; w * h * 4];
        Surface::new(w, h, &mut full).fill_rounded_rect(rect, 8.0, c);
        let blank = vec![0x40u8; w * h * 4];

        assert_eq!(render((-0.5, 1.5), false), full);
        assert_eq!(render((0.0, 0.0), false), blank);
        assert_eq!(render((-0.4, -0.1), false), blank);

        // 25%..50% 恰好落在整像素 x = 40..70：段内与整块填充一致，段外不着色。
        let part = render((0.25, 0.5), false);
        for (i, px) in part.as_chunks::<4>().0.iter().enumerate() {
            let expected = if (40..70).contains(&(i % w)) {
                &full
            } else {
                &blank
            };
            assert_eq!(px, &expected[i * 4..i * 4 + 4]);
        }
    }

    #[test]
    fn soft_span_fades_from_center_to_both_ends() {
        let (w, h) = (100usize, 20usize);
        let mut buf = vec![0u8; w * h * 4];
        let rect = PhysicalRect::new(0, 0, 100, 20);
        let c = Rgba::new(0xFF, 0xFF, 0xFF, 0xFF);
        Surface::new(w, h, &mut buf).fill_rounded_rect_span(rect, 4.0, (0.2, 0.8), true, c);
        let at = |x: usize| buf[(10 * w + x) * 4];
        assert!(at(50) > 250);
        assert!(at(21) < 40 && at(78) < 40);
        assert!(at(21) < at(35) && at(35) < at(50));
        assert_eq!((at(10), at(90)), (0, 0));
    }

    #[test]
    fn rounded_rect_primitives_match_naive_sdf() {
        let w = 160usize;
        let h = 100usize;
        let rect = PhysicalRect::new(12, 10, 130, 72);
        let c = Rgba::new(0x25, 0x89, 0xFF, 0xD0);

        for radius in [0.5f32, 4.0, 10.5, 24.0] {
            let mut fast_buf = vec![0x40u8; w * h * 4];
            let mut ref_buf = vec![0x40u8; w * h * 4];
            Surface::new(w, h, &mut fast_buf).fill_rounded_rect(rect, radius, c);

            let mut ref_surf = Surface::new(w, h, &mut ref_buf);
            let cx = rect.x as f32 + rect.width as f32 * 0.5;
            let cy = rect.y as f32 + rect.height as f32 * 0.5;
            let hx = rect.width as f32 * 0.5 - radius;
            let hy = rect.height as f32 * 0.5 - radius;
            for py in rect.y..rect.bottom() {
                let dy = (py as f32 + 0.5 - cy).abs() - hy;
                for px in rect.x..rect.right() {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        ref_surf.blend_pixel(px, py, c, cov);
                    }
                }
            }
            assert_eq!(
                fast_buf, ref_buf,
                "fill_rounded_rect mismatch for r={radius}"
            );

            let mut fast_stroke = vec![0x40u8; w * h * 4];
            let mut ref_stroke = vec![0x40u8; w * h * 4];
            let thickness = 1.6;
            Surface::new(w, h, &mut fast_stroke).stroke_rounded_rect(rect, radius, thickness, c);

            let mut ref_s = Surface::new(w, h, &mut ref_stroke);
            for py in (rect.y - 1)..(rect.bottom() + 1) {
                let dy = (py as f32 + 0.5 - cy).abs() - hy;
                for px in (rect.x - 1)..(rect.right() + 1) {
                    let dx = (px as f32 + 0.5 - cx).abs() - hx;
                    let dist = sd_rounded_box(dx, dy, radius);
                    let outer = (0.5 - dist).clamp(0.0, 1.0);
                    let inner = (0.5 - (dist + thickness)).clamp(0.0, 1.0);
                    let cov = (outer - inner).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        ref_s.blend_pixel(px, py, c, cov);
                    }
                }
            }
            assert_eq!(
                fast_stroke, ref_stroke,
                "stroke_rounded_rect mismatch for r={radius}"
            );
        }
    }

    #[test]
    fn clear_rim_matches_a_card_drawn_smaller() {
        for (w, h, radius, rim) in [(40, 30, 10.0, 2), (33, 21, 10.5, 1), (24, 24, 0.0, 2)] {
            let color = Rgba::new(255, 255, 255, 255);
            let draw = |r: PhysicalRect, radius: f32| {
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let mut surf = Surface::new_premultiplied(w as usize, h as usize, &mut buf);
                surf.fill_rounded_rect(r, radius, color);
                buf
            };
            let mut card = draw(PhysicalRect::new(0, 0, w as u32, h as u32), radius);
            clear_rim(&mut card, (w, h), radius, rim);
            let inner = PhysicalRect::new(rim, rim, (w - rim * 2) as u32, (h - rim * 2) as u32);
            let want = draw(inner, (radius - rim as f32).max(0.0));
            for (i, (a, b)) in card.iter().zip(&want).enumerate() {
                assert!(a.abs_diff(*b) <= 2, "{w}x{h} byte {i}: {a} vs {b}");
            }
        }
        // 太小放不下描边的卡片保持原样，与引擎一致。
        let mut tiny = vec![255u8; 2 * 2 * 4];
        clear_rim(&mut tiny, (2, 2), 1.0, 1);
        assert!(tiny.iter().all(|&b| b == 255));
    }

    #[test]
    fn premultiplied_surface_preserves_alpha_invariant() {
        let mut buf = vec![0xFFu8; 8 * 8 * 4];
        {
            let mut surf = Surface::new_premultiplied(8, 8, &mut buf);
            surf.clear_transparent();
        }
        assert!(buf.iter().all(|&b| b == 0));

        {
            let mut surf = Surface::new_premultiplied(8, 8, &mut buf);
            surf.fill_rect(0, 0, 8, 8, Rgba::new(200, 100, 50, 128));
            surf.blend_pixel(2, 2, Rgba::new(255, 255, 255, 200), 0.5);
            surf.replace_rect(0, 0, 4, 2, Rgba::new(120, 180, 240, 160));
        }

        for px in buf.as_chunks::<4>().0 {
            let a = px[3];
            assert!(px[0] <= a && px[1] <= a && px[2] <= a);
        }
    }
}
