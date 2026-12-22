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
    /// 可选材质色调目标色（来自设置中心的「材质色调」）。
    pub tint_color: Option<Rgba>,
    /// 材质染色混合权重（0.0–0.65，来自「染色强度」）。
    pub tint_mix: f32,
    /// 饱和度倍率（来自设置中心的「色彩饱和度」，默认 1.15）。
    pub saturation: f32,
    /// 画面亮度倍率（来自设置中心的「画面亮度」，默认 1.0）。
    pub brightness: f32,
    /// 亮度归一/云母通透混合权重（0.0–0.30，来自「系统亮度」与材质模式）。
    pub luminosity_mix: f32,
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
    let s = scale.max(1.0);
    let blur_radius_px = match cfg.kind {
        // "透明"模式：只做半透明着色，不模糊。
        MaterialKind::AlphaTransparency => 0,
        // Mica / MicaAlt：更柔和的大半径环境模糊。
        MaterialKind::Mica | MaterialKind::MicaAlt => ((cfg.blur.max(36) as f32) * 0.65 * s)
            .round()
            .clamp(0.0, 64.0) as u32,
        // 亚克力 / 高斯模糊 / Aero：按 0.5 DIP/级 换算成高斯 σ，再按显示器缩放转成物理像素。
        _ => ((cfg.blur as f32) * 0.5 * s).round().clamp(0.0, 64.0) as u32,
    };
    let base_alpha = scale_alpha(45, 225, cfg.opacity) as f32;
    let overlay_delta = (cfg.overlay.clamp(0, 100) as f32 - 24.0) * 0.9;
    let kind_bias = match cfg.kind {
        MaterialKind::Mica | MaterialKind::MicaAlt => 18.0,
        MaterialKind::AlphaTransparency => -12.0,
        _ => 0.0,
    };
    let tint_alpha = (base_alpha + overlay_delta + kind_bias)
        .round()
        .clamp(24.0, 240.0) as u8;
    let tint_color = cfg.tint.panel_tint(cfg.is_dark());
    let tint_mix = if tint_color.is_some() {
        ((cfg.tint_strength.clamp(0, 100) as f32 + 12.0).clamp(0.0, 100.0) / 100.0) * 0.65
    } else {
        0.0
    };
    let saturation = (cfg.saturation.clamp(0, 200) as f32) / 100.0;
    let brightness = (cfg.brightness.clamp(0, 200) as f32) / 100.0;
    let luma_scale = if matches!(cfg.kind, MaterialKind::Mica | MaterialKind::MicaAlt) {
        0.30
    } else {
        0.12
    };
    let luminosity_mix = ((cfg.luminosity.clamp(0, 100) as f32) / 100.0) * luma_scale;

    Some(BackdropStyle {
        blur_radius_px,
        tint_alpha,
        tint_color,
        tint_mix,
        saturation,
        brightness,
        luminosity_mix,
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
        if self.premultiplied {
            // 独立 DKMaterial 悬浮窗由原生 BackdropHost 负责 GPU 背景模糊与阴影，
            // 前景预乘图层仅填充与设置中心/托盘菜单同源的 toolbar_bg 蒙层色。
            let pal = crate::material_host::active_palette(active_config().kind.is_enabled());
            self.fill_rounded_rect(r, radius, pal.toolbar_bg);
            return;
        }
        let style = backdrop_style(scale);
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
        let effective_tint = if let Some(tc) = style.tint_color {
            let w = style.tint_mix;
            Rgba::new(
                (color.r as f32 * (1.0 - w) + tc.r as f32 * w)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (color.g as f32 * (1.0 - w) + tc.g as f32 * w)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (color.b as f32 * (1.0 - w) + tc.b as f32 * w)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                color.a,
            )
        } else {
            color
        };
        self.paint_backdrop(
            r,
            radius,
            clip,
            &backdrop,
            effective_tint,
            tint_a,
            style.saturation,
            style.brightness,
            style.luminosity_mix,
        );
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
        brightness: f32,
        luminosity_mix: f32,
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
        let target_luma = 0.0722 * tint_rgb[0] + 0.7152 * tint_rgb[1] + 0.2126 * tint_rgb[2];
        let adjust_brightness = (brightness - 1.0).abs() >= f32::EPSILON;

        let src_rows = backdrop.as_chunks::<4>().0.chunks_exact(cw);
        for (row, src) in src_rows.take(clip.height as usize).enumerate() {
            let py = clip.y + row as i32;
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let start = (py as usize * self.width + clip.x as usize) * 4;
            let dst = self.bgra[start..start + cw * 4].as_chunks_mut::<4>().0;
            for (col, (s, d)) in src.iter().zip(dst).enumerate() {
                let px = clip.x + col as i32;
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                // 面板内部（圆角圆心连线以内）必然全覆盖，省去逐像素开方。
                let cov = if radius >= 0.5 && dx.max(dy) <= 0.0 {
                    1.0
                } else {
                    (0.5 - sd_rounded_box(dx, dy, radius)).clamp(0.0, 1.0)
                };
                if cov <= 0.0 {
                    continue;
                }
                let mut m = [s[0] as f32, s[1] as f32, s[2] as f32];
                saturate(&mut m, saturation);
                if adjust_brightness {
                    for c in &mut m {
                        *c = (*c * brightness).clamp(0.0, 255.0);
                    }
                }
                if luminosity_mix > 0.0 {
                    let luma = 0.0722 * m[0] + 0.7152 * m[1] + 0.2126 * m[2];
                    let lift = (target_luma - luma) * luminosity_mix;
                    for c in &mut m {
                        *c = (*c + lift).clamp(0.0, 255.0);
                    }
                }
                for c in 0..3 {
                    let mat = m[c] * (1.0 - ta) + tint_rgb[c] * ta;
                    // 加 0.5 截断即四舍五入，`as u8` 自带饱和，不必再调用较慢的 `round`。
                    d[c] = (d[c] as f32 * (1.0 - cov) + mat * cov + 0.5) as u8;
                }
                d[3] = 255;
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
    let avg = BoxAverage::new(r);
    let rows = src.as_chunks::<4>().0.chunks_exact(w);
    let out = dst.as_chunks_mut::<4>().0.chunks_exact_mut(w);
    for (row, out) in rows.zip(out).take(h) {
        let mut sum = [0u32; 3];
        for i in 0..=2 * r {
            slide(&mut sum, &row[i.saturating_sub(r).min(w - 1)], &[0; 4]);
        }
        for (x, px) in out.iter_mut().enumerate() {
            *px = avg.pixel(&sum);
            slide(
                &mut sum,
                &row[(x + r + 1).min(w - 1)],
                &row[x.saturating_sub(r)],
            );
        }
    }
}

/// 按行推进、每列各记一个窗口和，避免逐列跨行读取造成的缓存失效。
fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let avg = BoxAverage::new(r);
    let src = src.as_chunks::<4>().0;
    let row = |y: usize| &src[y.min(h - 1) * w..][..w];
    let mut sums = vec![[0u32; 3]; w];
    for i in 0..=2 * r {
        for (sum, px) in sums.iter_mut().zip(row(i.saturating_sub(r))) {
            slide(sum, px, &[0; 4]);
        }
    }
    let out = dst.as_chunks_mut::<4>().0.chunks_exact_mut(w);
    for (y, out) in out.enumerate().take(h) {
        let edges = row(y + r + 1).iter().zip(row(y.saturating_sub(r)));
        for ((px, sum), (add, sub)) in out.iter_mut().zip(&mut sums).zip(edges) {
            *px = avg.pixel(sum);
            slide(sum, add, sub);
        }
    }
}

#[inline(always)]
fn slide(sum: &mut [u32; 3], add: &[u8; 4], sub: &[u8; 4]) {
    for c in 0..3 {
        sum[c] = sum[c] + add[c] as u32 - sub[c] as u32;
    }
}

/// 窗口均值（四舍五入）。用乘倒数代替除法；窗口和不超过 `255 * 129`，结果与整除一致。
struct BoxAverage {
    half: u32,
    inv: u64,
}

impl BoxAverage {
    fn new(r: usize) -> Self {
        let win = 2 * r as u32 + 1;
        Self {
            half: win / 2,
            inv: (1 << 32) / win as u64 + 1,
        }
    }

    #[inline(always)]
    fn pixel(&self, sum: &[u32; 3]) -> [u8; 4] {
        let [b, g, r] = sum.map(|s| (((s + self.half) as u64 * self.inv) >> 32) as u8);
        [b, g, r, 255]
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

    /// 滑动窗口实现必须与逐像素取窗口均值的定义完全一致，包括小于半径的窄图。
    #[test]
    fn blur_matches_definition() {
        fn naive(src: &[u8], w: usize, h: usize, r: isize, dx: usize, dy: usize) -> Vec<u8> {
            let win = 2 * r as u32 + 1;
            let mut out = src.to_vec();
            for y in 0..h {
                for x in 0..w {
                    for c in 0..3 {
                        let sum: u32 = (-r..=r)
                            .map(|k| {
                                let sx = (x as isize + k * dx as isize).clamp(0, w as isize - 1);
                                let sy = (y as isize + k * dy as isize).clamp(0, h as isize - 1);
                                src[(sy as usize * w + sx as usize) * 4 + c] as u32
                            })
                            .sum();
                        out[(y * w + x) * 4 + c] = ((sum + win / 2) / win) as u8;
                    }
                    out[(y * w + x) * 4 + 3] = 255;
                }
            }
            out
        }
        for (w, h, r) in [(1, 1, 3), (5, 3, 9), (23, 17, 4), (40, 2, 64)] {
            let mut buf: Vec<u8> = (0..w * h * 4).map(|i| (i * 97 % 251) as u8).collect();
            let mut want = buf.clone();
            for _ in 0..3 {
                want = naive(&want, w, h, r as isize, 1, 0);
                want = naive(&want, w, h, r as isize, 0, 1);
            }
            box_blur_3pass(&mut buf, w, h, r);
            assert_eq!(buf, want, "{w}x{h} r={r}");
        }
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
                1.0,
                0.0,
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

    #[test]
    fn backdrop_style_reflects_material_params() {
        let low = MaterialConfig {
            kind: MaterialKind::GaussianBlur,
            blur: 10,
            opacity: 30,
            overlay: 10,
            saturation: 80,
            brightness: 70,
            tint: crate::theme::MaterialTint::Auto,
            ..MaterialConfig::default()
        };
        let high = MaterialConfig {
            kind: MaterialKind::Mica,
            blur: 40,
            opacity: 80,
            overlay: 75,
            saturation: 160,
            brightness: 135,
            tint: crate::theme::MaterialTint::Rose,
            tint_strength: 60,
            ..MaterialConfig::default()
        };
        let s_low = style_for_config(&low, 1.0).unwrap();
        let s_high = style_for_config(&high, 1.0).unwrap();
        assert!(s_high.blur_radius_px > s_low.blur_radius_px);
        assert!(s_high.tint_alpha > s_low.tint_alpha);
        assert!(s_high.saturation > s_low.saturation);
        assert!(s_high.brightness > s_low.brightness);
        assert!(s_low.tint_color.is_none());
        assert!(s_high.tint_color.is_some());
        assert!(s_high.tint_mix > 0.0);
    }
}
