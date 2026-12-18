//! 截图遮罩内浮层（工具栏、样式条、放大镜、快捷键卡、尺寸胶囊、取色器与各类下拉）的软件材质。
//!
//! 截图遮罩是一整块显示冻结截图的全屏窗口，工具栏等浮层画在同一块像素缓冲里，
//! DKMaterial 的伴生窗口材质无法透到它们下面。好在它们背后就是冻结的屏幕截图本身，
//! 这里直接对浮层下方已经画好的像素做高斯近似模糊（3 次盒式模糊）+ 饱和度 + 着色蒙版，
//! 效果与系统亚克力一致，并跟随设置里的材质模式、模糊半径与背景不透明度。
//! 材质模式为"纯色"时保持原来的不透明底色。

use din_core::{PhysicalRect, Rgba};
use din_platform::MaterialKind;

use super::surface::{sd_rounded_box, Surface, UnmaskedBackdrop};
use crate::material_host::{active_config, MaterialConfig};
use crate::theme::scale_alpha;

/// 浮层软件材质参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BackdropStyle {
    /// 每次盒式模糊的半径（物理像素），3 次叠加后近似 σ ≈ 半径 的高斯模糊。
    pub blur_radius_px: u32,
    /// 着色蒙版的最大不透明度（会再与浮层原底色自身的 Alpha 取较小值）。
    pub tint_alpha: u8,
    /// 饱和度倍率（与 DKMaterial 面板参数的 115% 保持一致）。
    pub saturation: f32,
    /// 忽略截图黑色遮罩，直接采样未压暗原图，使浅色与暗色模式下的半透明浮层保持清晰通透。
    pub ignore_veil: bool,
}

/// 按全局材质配置计算浮层软件材质；`None` 表示使用原来的纯色底。
pub(crate) fn backdrop_style(scale: f32) -> Option<BackdropStyle> {
    style_for_config(&active_config(), scale)
}

pub(crate) fn style_for_config(cfg: &MaterialConfig, scale: f32) -> Option<BackdropStyle> {
    if !cfg.kind.is_enabled() {
        return None;
    }
    let blur_radius_px = if cfg.kind == MaterialKind::AlphaTransparency {
        // "透明"模式：只做半透明着色，不模糊。
        0
    } else {
        // 设置里 0–100 的模糊强度按 0.5 DIP/级 换算成高斯 σ，再按显示器缩放转成物理像素。
        ((cfg.blur as f32) * 0.5 * scale.max(1.0))
            .round()
            .clamp(0.0, 64.0) as u32
    };
    Some(BackdropStyle {
        blur_radius_px,
        tint_alpha: scale_alpha(70, 220, cfg.opacity),
        saturation: 1.15,
        ignore_veil: true,
    })
}

impl Surface<'_> {
    /// 画一个带投影的浮层底：材质开启时为"模糊截图 + 着色"，否则为原来的纯色填充。
    ///
    /// 必须在浮层下方内容（遮罩底图、选区、标注等）都已画好之后调用，
    /// 且先于浮层自身的图标与文字。
    pub(crate) fn draw_material_panel(
        &mut self,
        r: PhysicalRect,
        radius: f32,
        shadow_offset_y: i32,
        color: Rgba,
        scale: f32,
    ) {
        let style = if self.premultiplied {
            None
        } else {
            backdrop_style(scale)
        };
        let Some(style) = style else {
            self.draw_soft_shadow(r, radius, shadow_offset_y);
            self.fill_rounded_rect(r, radius, color);
            return;
        };

        let bounds = PhysicalRect::new(0, 0, self.width as u32, self.height as u32);
        let Some(clip) = r.intersect(&bounds) else {
            self.draw_soft_shadow(r, radius, shadow_offset_y);
            return;
        };

        // 先取出浮层下方的干净背景并模糊，再画投影，避免投影的暗边被一起模糊进材质。
        // 统一忽略截图黑色遮罩，直接采样未压暗原图（选区内部仍沿用已绘制标注的缓冲），避免半透明浮层叠加暗遮罩发灰。
        let mut backdrop = if style.ignore_veil {
            if let Some(unmasked) = self.unmasked_backdrop {
                copy_unmasked_region(self.bgra, self.width, unmasked, clip)
            } else {
                copy_region(self.bgra, self.width, clip)
            }
        } else {
            copy_region(self.bgra, self.width, clip)
        };
        if style.blur_radius_px > 0 {
            box_blur_3pass(
                &mut backdrop,
                clip.width as usize,
                clip.height as usize,
                style.blur_radius_px as usize,
            );
        }
        self.draw_soft_shadow(r, radius, shadow_offset_y);

        let tint_a = style.tint_alpha.min(color.a);
        self.paint_backdrop(r, radius, clip, &backdrop, color, tint_a, style.saturation);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_backdrop(
        &mut self,
        r: PhysicalRect,
        radius: f32,
        clip: PhysicalRect,
        backdrop: &[u8],
        tint: Rgba,
        tint_a: u8,
        saturation: f32,
    ) {
        let cw = clip.width as usize;
        let cx = r.x as f32 + r.width as f32 * 0.5;
        let cy = r.y as f32 + r.height as f32 * 0.5;
        let radius = radius
            .min(r.width as f32 * 0.5)
            .min(r.height as f32 * 0.5)
            .max(0.0);
        let hx = r.width as f32 * 0.5 - radius;
        let hy = r.height as f32 * 0.5 - radius;
        let ta = tint_a as f32 / 255.0;
        let tint_rgb = [tint.b as f32, tint.g as f32, tint.r as f32];

        for row in 0..clip.height as usize {
            let py = clip.y + row as i32;
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            for col in 0..cw {
                let px = clip.x + col as i32;
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let cov = (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let si = (row * cw + col) * 4;
                let mut m = [
                    backdrop[si] as f32,
                    backdrop[si + 1] as f32,
                    backdrop[si + 2] as f32,
                ];
                saturate(&mut m, saturation);
                let di = (py as usize * self.width + px as usize) * 4;
                for c in 0..3 {
                    let mat = m[c] * (1.0 - ta) + tint_rgb[c] * ta;
                    let old = self.bgra[di + c] as f32;
                    self.bgra[di + c] =
                        (old * (1.0 - cov) + mat * cov).round().clamp(0.0, 255.0) as u8;
                }
                self.bgra[di + 3] = 255;
            }
        }
    }
}

/// 复制 `clip` 区域像素为紧凑 BGRA 缓冲。
fn copy_region(src: &[u8], stride_px: usize, clip: PhysicalRect) -> Vec<u8> {
    let w = clip.width as usize;
    let h = clip.height as usize;
    let mut out = vec![0u8; w * h * 4];
    for row in 0..h {
        let s = ((clip.y as usize + row) * stride_px + clip.x as usize) * 4;
        out[row * w * 4..(row + 1) * w * 4].copy_from_slice(&src[s..s + w * 4]);
    }
    out
}

/// 浅色模式专用：从原始未压暗截图中采样 `clip` 区域；若与选区高亮区有交集，交集部分改用
/// 当前画布缓冲，保证选区内已绘制的标注仍可透过毛玻璃自然呈现。
fn copy_unmasked_region(
    canvas_bgra: &[u8],
    canvas_stride_px: usize,
    unmasked: UnmaskedBackdrop<'_>,
    clip: PhysicalRect,
) -> Vec<u8> {
    let w = clip.width as usize;
    let h = clip.height as usize;
    let mut out = vec![0u8; w * h * 4];
    let src_stride = unmasked.stride_px * 4;
    let src_x0 = (unmasked.src_x0 + clip.x as usize) * 4;
    let row_bytes = w * 4;
    for row in 0..h {
        let src_off = (unmasked.src_y0 + clip.y as usize + row) * src_stride + src_x0;
        if src_off + row_bytes <= unmasked.bgra.len() {
            out[row * row_bytes..(row + 1) * row_bytes]
                .copy_from_slice(&unmasked.bgra[src_off..src_off + row_bytes]);
        }
    }
    if let Some(hl) = unmasked.highlight_local {
        if let Some(inter) = clip.intersect(&hl) {
            let iw = inter.width as usize;
            let ih = inter.height as usize;
            let dst_x0 = (inter.x - clip.x) as usize * 4;
            let dst_y0 = (inter.y - clip.y) as usize;
            let copy_bytes = iw * 4;
            for row in 0..ih {
                let s = ((inter.y as usize + row) * canvas_stride_px + inter.x as usize) * 4;
                let d = (dst_y0 + row) * row_bytes + dst_x0;
                out[d..d + copy_bytes].copy_from_slice(&canvas_bgra[s..s + copy_bytes]);
            }
        }
    }
    out
}

#[inline]
fn saturate(bgr: &mut [f32; 3], amount: f32) {
    if (amount - 1.0).abs() < f32::EPSILON {
        return;
    }
    let luma = 0.0722 * bgr[0] + 0.7152 * bgr[1] + 0.2126 * bgr[2];
    for c in bgr.iter_mut() {
        *c = (luma + (*c - luma) * amount).clamp(0.0, 255.0);
    }
}

/// 3 次水平 + 垂直盒式模糊（边缘按最近像素延伸），近似 σ ≈ `radius` 的高斯模糊。
pub(crate) fn box_blur_3pass(buf: &mut [u8], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let mut tmp = vec![0u8; buf.len()];
    for _ in 0..3 {
        box_blur_h(buf, &mut tmp, w, h, radius);
        box_blur_v(&tmp, buf, w, h, radius);
    }
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u32;
    for y in 0..h {
        let row = y * w * 4;
        for c in 0..3 {
            let at = |x: isize| -> u32 {
                let xi = x.clamp(0, w as isize - 1) as usize;
                src[row + xi * 4 + c] as u32
            };
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for x in 0..w {
                dst[row + x * 4 + c] = ((sum + win / 2) / win) as u8;
                sum += at(x as isize + r as isize + 1);
                sum -= at(x as isize - r as isize);
            }
        }
        for x in 0..w {
            dst[row + x * 4 + 3] = 255;
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u32;
    for x in 0..w {
        for c in 0..3 {
            let at = |y: isize| -> u32 {
                let yi = y.clamp(0, h as isize - 1) as usize;
                src[(yi * w + x) * 4 + c] as u32
            };
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for y in 0..h {
                dst[(y * w + x) * 4 + c] = ((sum + win / 2) / win) as u8;
                sum += at(y as isize + r as isize + 1);
                sum -= at(y as isize - r as isize);
            }
        }
        for y in 0..h {
            dst[(y * w + x) * 4 + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeMode;

    fn cfg(kind: MaterialKind, blur: u32, opacity: u32) -> MaterialConfig {
        MaterialConfig {
            kind,
            theme_mode: ThemeMode::Light,
            blur,
            opacity,
            tint: crate::theme::MaterialTint::Auto,
            ..MaterialConfig::default()
        }
    }

    #[test]
    fn solid_mode_keeps_opaque_panels() {
        assert_eq!(
            style_for_config(&cfg(MaterialKind::Solid, 28, 68), 1.0),
            None
        );
    }

    #[test]
    fn acrylic_follows_blur_and_opacity_settings() {
        let s1 = style_for_config(&cfg(MaterialKind::PersistentAcrylic, 28, 68), 1.0).unwrap();
        let s2 = style_for_config(&cfg(MaterialKind::PersistentAcrylic, 28, 68), 2.0).unwrap();
        let s3 = style_for_config(&cfg(MaterialKind::PersistentAcrylic, 28, 95), 1.0).unwrap();
        assert_eq!(s1.blur_radius_px, 14);
        assert_eq!(s2.blur_radius_px, 28);
        assert!(s3.tint_alpha > s1.tint_alpha);
        let clear = style_for_config(&cfg(MaterialKind::AlphaTransparency, 28, 68), 1.0).unwrap();
        assert_eq!(clear.blur_radius_px, 0);
    }

    #[test]
    fn blur_keeps_flat_color_and_spreads_edges() {
        let (w, h) = (16usize, 4usize);
        let mut buf = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if x < w / 2 { 0 } else { 200 };
                let i = (y * w + x) * 4;
                buf[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        box_blur_3pass(&mut buf, w, h, 2);
        let px = |x: usize| buf[(w + x) * 4];
        assert_eq!(px(0), 0);
        assert_eq!(px(w - 1), 200);
        assert!(px(w / 2 - 1) > 0 && px(w / 2 - 1) < 200);
        assert!(px(w / 2) > 0 && px(w / 2) < 200);
        assert!(buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn material_panel_blurs_backdrop_and_tints() {
        let (w, h) = (40usize, 20usize);
        let mut buf = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if (x / 2) % 2 == 0 { 0 } else { 255 };
                let i = (y * w + x) * 4;
                buf[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        {
            let mut s = Surface::new(w, h, &mut buf);
            let r = PhysicalRect::new(10, 5, 20, 10);
            let mut backdrop = copy_region(s.bgra, w, r);
            box_blur_3pass(&mut backdrop, 20, 10, 3);
            s.paint_backdrop(
                r,
                4.0,
                r,
                &backdrop,
                Rgba::new(255, 255, 255, 255),
                128,
                1.0,
            );
        }
        // 面板中心：条纹被模糊成中间灰，再叠 50% 白 → 明显偏亮且不再是纯黑/纯白。
        let c = buf[(10 * w + 20) * 4];
        assert!(c > 150 && c < 250, "center = {c}");
        // 面板外不受影响。
        assert_eq!(buf[(10 * w + 1) * 4], 0);
        assert_eq!(buf[(10 * w + 2) * 4], 255);
    }

    #[test]
    fn light_and_dark_modes_ignore_dark_veil_using_unmasked_backdrop() {
        let (w, h) = (32usize, 24usize);
        let orig = vec![240u8; w * h * 4];
        for (theme_mode, tint, min_center) in [
            (
                crate::theme::ThemeMode::Light,
                Rgba::new(255, 255, 255, 250),
                235u8,
            ),
            (
                crate::theme::ThemeMode::Dark,
                Rgba::new(30, 32, 36, 250),
                120u8,
            ),
        ] {
            let mut veiled = vec![80u8; w * h * 4];
            for px in veiled.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            let cfg = MaterialConfig {
                kind: MaterialKind::AlphaTransparency,
                theme_mode,
                opacity: 35,
                ..MaterialConfig::default()
            };
            crate::material_host::set_active_config(cfg);
            assert!(style_for_config(&cfg, 1.0).unwrap().ignore_veil);

            {
                let mut s =
                    Surface::new(w, h, &mut veiled).with_unmasked_backdrop(&orig, w, 0, 0, None);
                s.draw_material_panel(PhysicalRect::new(4, 4, 24, 16), 4.0, 0, tint, 1.0);
            }
            // 浅色与暗色模式均直接采样未压暗原图（240）而非压暗遮罩（80），中心亮度明显高于压暗底图。
            let center_b = veiled[(12 * w + 16) * 4];
            assert!(
                center_b >= min_center,
                "mode = {theme_mode:?}, center = {center_b}"
            );
        }
    }
}
