//! 贴图的显示状态、外框光晕合成与旋转镜像。

use din_core::{tr, CapturedFrame, PhysicalRect, Rgba};

use crate::popup_menu::PopupEntry;

use menu::*;

/// 右键菜单的命令号。
pub mod menu {
    pub const CMD_PIN_COPY: u32 = 2001;
    pub const CMD_PIN_SAVE: u32 = 2002;
    pub const CMD_PIN_OCR: u32 = 2003;
    pub const CMD_PIN_QR: u32 = 2016;
    pub const CMD_PIN_ANNOTATE: u32 = 2015;
    pub const CMD_PIN_ROTATE_CW: u32 = 2004;
    pub const CMD_PIN_ROTATE_CCW: u32 = 2005;
    pub const CMD_PIN_FLIP_H: u32 = 2006;
    pub const CMD_PIN_FLIP_V: u32 = 2007;
    pub const CMD_PIN_RESET_VIEW: u32 = 2008;
    pub const CMD_PIN_TOPMOST: u32 = 2009;
    pub const CMD_PIN_COLLAPSE: u32 = 2010;
    pub const CMD_PIN_CLICK_THROUGH: u32 = 2011;
    pub const CMD_PIN_RESTORE_LAST: u32 = 2012;
    pub const CMD_PIN_HIDE_ALL: u32 = 2013;
    pub const CMD_PIN_CLOSE: u32 = 2014;
}

pub const THUMBNAIL_MAX_PX: i32 = 84;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinDoubleClick {
    Close,
    Reset,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinPrefs {
    pub elevated_card: bool,
    /// 光晕颜色（RGB），边框与外发光共用。
    pub glow_rgb: (u8, u8, u8),
    /// 光晕粗细百分比（扩散范围与窗口阴影边距同步缩放）。
    pub glow_thickness: u32,
    /// 光晕亮度百分比（峰值不透明度缩放）。
    pub glow_brightness: u32,
    /// true 时光晕仅在鼠标悬停贴图时显示，平时只留中性柔和投影。
    pub glow_on_hover: bool,
    pub double_click: PinDoubleClick,
    pub default_topmost: bool,
}

impl Default for PinPrefs {
    fn default() -> Self {
        Self {
            elevated_card: true,
            glow_rgb: glow_color_rgb("blue"),
            glow_thickness: 100,
            glow_brightness: 100,
            glow_on_hover: false,
            double_click: PinDoubleClick::Close,
            default_topmost: true,
        }
    }
}

/// 光晕颜色预设，未知键回退默认蓝色。
pub const fn glow_color_rgb(key: &str) -> (u8, u8, u8) {
    match key.as_bytes() {
        b"cyan" => (34, 211, 238),
        b"purple" => (168, 85, 247),
        b"pink" => (236, 72, 153),
        b"orange" => (249, 115, 22),
        b"green" => (34, 197, 94),
        b"white" => (226, 232, 240),
        _ => (37, 124, 255),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PinChromeMetrics {
    pub shadow_x: i32,
    pub shadow_top: i32,
    pub shadow_bottom: i32,
    pub mat_pad: i32,
    pub card_radius: f32,
}

impl PinChromeMetrics {
    pub fn for_style(elevated: bool, glow_thickness: u32) -> Self {
        if elevated {
            // 参考 PixPin 贴图效果：紧贴原图的 1px 彩色边框 + 四周柔和对称外发光光晕，零多余白边。
            // 光晕粗细同步缩放阴影边距，避免粗光晕被窗口边缘裁切。
            let shadow = (12 * glow_thickness / 100).clamp(8, 28) as i32;
            Self {
                shadow_x: shadow,
                shadow_top: shadow,
                shadow_bottom: shadow,
                mat_pad: 1,
                card_radius: 1.0,
            }
        } else {
            Self {
                shadow_x: 6,
                shadow_top: 6,
                shadow_bottom: 8,
                mat_pad: 1,
                card_radius: 0.5,
            }
        }
    }

    pub const fn img_offset_x(self) -> i32 {
        self.shadow_x + self.mat_pad
    }

    pub const fn img_offset_y(self) -> i32 {
        self.shadow_top + self.mat_pad
    }

    pub const fn total_w(self, img_w: i32) -> i32 {
        img_w + (self.shadow_x + self.mat_pad) * 2
    }

    pub const fn total_h(self, img_h: i32) -> i32 {
        img_h + self.shadow_top + self.shadow_bottom + self.mat_pad * 2
    }
}

/// 新贴图或恢复出来的贴图一开始的样子。
#[derive(Debug, Clone, Copy)]
pub struct PinLook {
    pub image_id: u64,
    pub scale: f32,
    pub opacity: u8,
    pub collapsed: bool,
    pub topmost: bool,
}

pub struct PinState {
    pub frame: CapturedFrame,
    /// 图片存档的编号；0 表示还没存过，或存过之后又改了。
    pub image_id: u64,
    pub scale: f32,
    pub opacity: u8,
    pub collapsed: bool,
    pub topmost: bool,
    pub elevated_card: bool,
    pub glow_thickness: u32,
    pub hovered: bool,
    pub tracking_mouse: bool,
}

impl PinState {
    pub fn context_menu(&self, has_history: bool) -> Vec<PopupEntry> {
        let collapse_text = if self.collapsed {
            tr!("展开原尺寸", "Restore original size")
        } else {
            tr!("折叠为缩略图", "Shrink to thumbnail")
        };
        let item = |cmd: u32, label: &str, checked: bool| PopupEntry::Item {
            cmd: cmd as usize,
            label: label.to_string(),
            checked,
            icon: None,
        };
        let mut entries = vec![
            item(
                CMD_PIN_COPY,
                tr!("复制图片 (Ctrl+C)", "Copy image (Ctrl+C)"),
                false,
            ),
            item(
                CMD_PIN_SAVE,
                tr!("保存为 PNG (Ctrl+S)", "Save as PNG (Ctrl+S)"),
                false,
            ),
            item(
                CMD_PIN_OCR,
                tr!("识别文字 / 翻译 (T)", "Recognize text / translate (T)"),
                false,
            ),
            item(CMD_PIN_QR, tr!("识别二维码 (Q)", "Read QR code (Q)"), false),
            item(
                CMD_PIN_ANNOTATE,
                tr!("编辑标注 (E)", "Edit annotations (E)"),
                false,
            ),
            PopupEntry::Separator,
            item(
                CMD_PIN_ROTATE_CW,
                tr!("顺时针旋转 90° (R)", "Rotate right 90° (R)"),
                false,
            ),
            item(
                CMD_PIN_ROTATE_CCW,
                tr!("逆时针旋转 90° (Shift+R)", "Rotate left 90° (Shift+R)"),
                false,
            ),
            item(
                CMD_PIN_FLIP_H,
                tr!("水平镜像 (H)", "Flip horizontally (H)"),
                false,
            ),
            item(
                CMD_PIN_FLIP_V,
                tr!("垂直镜像 (V)", "Flip vertically (V)"),
                false,
            ),
            item(
                CMD_PIN_RESET_VIEW,
                tr!("还原 100% 与不透明 (0)", "Reset to 100% and opaque (0)"),
                false,
            ),
            PopupEntry::Separator,
            item(
                CMD_PIN_TOPMOST,
                tr!("窗口置顶", "Keep on top"),
                self.topmost,
            ),
            item(CMD_PIN_COLLAPSE, collapse_text, false),
            item(
                CMD_PIN_CLICK_THROUGH,
                tr!("鼠标穿透 (托盘可恢复)", "Click-through (undo from tray)"),
                false,
            ),
            PopupEntry::Separator,
        ];
        if has_history {
            entries.push(item(
                CMD_PIN_RESTORE_LAST,
                tr!("恢复上次关闭的贴图", "Reopen last closed pin"),
                false,
            ));
        }
        entries.push(item(
            CMD_PIN_HIDE_ALL,
            tr!("隐藏全部贴图", "Hide all pins"),
            false,
        ));
        entries.push(item(
            CMD_PIN_CLOSE,
            tr!("关闭贴图 (Esc)", "Close pin (Esc)"),
            false,
        ));
        entries
    }

    pub fn display_image_size(&self) -> (i32, i32) {
        image_size(&self.frame, self.scale, self.collapsed)
    }

    pub fn metrics(&self) -> PinChromeMetrics {
        PinChromeMetrics::for_style(self.elevated_card, self.glow_thickness)
    }
}

/// 图片在屏幕上的大小（物理像素），不含外框光晕。
pub fn image_size(frame: &CapturedFrame, scale: f32, collapsed: bool) -> (i32, i32) {
    let fw = frame.width() as f32;
    let fh = frame.height() as f32;
    let ratio = if collapsed {
        (THUMBNAIL_MAX_PX as f32 / fw.max(fh)).min(1.0)
    } else {
        scale
    };
    let side = |v: f32| ((v * ratio).round() as i32).max(24);
    (side(fw), side(fh))
}

pub fn rotate_frame_cw(frame: &CapturedFrame) -> Option<CapturedFrame> {
    let w = frame.width() as usize;
    let h = frame.height() as usize;
    let mut rotated = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let dst_x = h - 1 - y;
            let dst_y = x;
            let dst = (dst_y * h + dst_x) * 4;
            rotated[dst..dst + 4].copy_from_slice(&frame.bgra[src..src + 4]);
        }
    }
    let bounds = PhysicalRect::new(frame.bounds.x, frame.bounds.y, h as u32, w as u32);
    Some(CapturedFrame {
        bounds,
        bgra: rotated,
        transparent: frame.transparent,
    })
}

pub fn rotate_frame_ccw(frame: &CapturedFrame) -> Option<CapturedFrame> {
    let w = frame.width() as usize;
    let h = frame.height() as usize;
    let mut rotated = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let dst_x = y;
            let dst_y = w - 1 - x;
            let dst = (dst_y * h + dst_x) * 4;
            rotated[dst..dst + 4].copy_from_slice(&frame.bgra[src..src + 4]);
        }
    }
    let bounds = PhysicalRect::new(frame.bounds.x, frame.bounds.y, h as u32, w as u32);
    Some(CapturedFrame {
        bounds,
        bgra: rotated,
        transparent: frame.transparent,
    })
}

pub fn flip_frame_horizontal(frame: &mut CapturedFrame) {
    let w = frame.width() as usize;
    let h = frame.height() as usize;
    for y in 0..h {
        let row = &mut frame.bgra[y * w * 4..(y + 1) * w * 4];
        let pixels = row.as_chunks_mut::<4>().0;
        pixels.reverse();
    }
}

pub fn flip_frame_vertical(frame: &mut CapturedFrame) {
    let stride = frame.width() as usize * 4;
    let h = frame.height() as usize;
    for y in 0..(h / 2) {
        let top = y * stride;
        let bot = (h - 1 - y) * stride;
        let (head, tail) = frame.bgra.split_at_mut(bot);
        head[top..top + stride].swap_with_slice(&mut tail[..stride]);
    }
}

/// 纯软件合成贴图悬浮外框的预乘 BGRA 图像（紧贴原图的 1px 精致细框 + 柔和蓝色外发光投影）。
pub fn compose_pin_card_premul(
    frame: &CapturedFrame,
    img_w: i32,
    img_h: i32,
    prefs: PinPrefs,
    topmost: bool,
    hovered: bool,
) -> (i32, i32, Vec<u8>) {
    let transparent = frame.transparent;
    let elevated_card = prefs.elevated_card;
    let m = PinChromeMetrics::for_style(elevated_card, prefs.glow_thickness);
    let win_w = m.total_w(img_w);
    let win_h = m.total_h(img_h);
    let w_usize = win_w as usize;
    let h_usize = win_h as usize;
    let mut buf = vec![0u8; w_usize * h_usize * 4];

    let card_x = m.shadow_x;
    let card_y = m.shadow_top;
    let card_w = img_w + m.mat_pad * 2;
    let card_h = img_h + m.mat_pad * 2;
    let card_cx = card_x as f32 + card_w as f32 * 0.5;
    let card_cy = card_y as f32 + card_h as f32 * 0.5;
    let card_hx = card_w as f32 * 0.5 - m.card_radius;
    let card_hy = card_h as f32 * 0.5 - m.card_radius;

    let img_x = m.img_offset_x();
    let img_y = m.img_offset_y();

    // 边框与外发光配色：
    // - 光晕模式置顶时采用所选颜色的细边框 + 对称外发光，深色/浅色屏幕均可清晰分离；
    // - 显示方式为「悬停时显示」且未悬停、取消置顶或极简模式时，采用低饱和中性灰影。
    let glow_visible = elevated_card && topmost && (!prefs.glow_on_hover || hovered);
    let brightness = prefs.glow_brightness as f32 / 100.0;
    let thickness = prefs.glow_thickness as f32 / 100.0;
    let (gr, gg, gb) = prefs.glow_rgb;
    let lighten = if hovered { 1.18 } else { 1.0 };
    let border_rgb: (f32, f32, f32, f32) = if glow_visible {
        (
            (gr as f32 * lighten).min(255.0),
            (gg as f32 * lighten).min(255.0),
            (gb as f32 * lighten).min(255.0),
            if hovered { 0.98 } else { 0.94 },
        )
    } else if topmost {
        (110.0, 124.0, 145.0, 0.80)
    } else {
        (134.0, 146.0, 165.0, 0.72)
    };

    let (glow_r, glow_g, glow_b, glow_peak, glow_sigma) = if glow_visible {
        let base_peak = if hovered { 0.60f32 } else { 0.48f32 };
        let base_sigma = if hovered { 5.1f32 } else { 4.7f32 };
        (
            gr as f32,
            gg as f32,
            gb as f32,
            (base_peak * brightness).clamp(0.05, 0.85),
            base_sigma * thickness,
        )
    } else if elevated_card {
        (24.0, 32.0, 48.0, 0.28, 4.8 * thickness)
    } else {
        (15.0, 23.0, 42.0, 0.20, 3.4)
    };
    let dark_ambient_peak = if glow_visible { 0.14f32 } else { 0.0f32 };

    // 第一阶段：绘制外圈柔和外发光投影与紧贴截图的 1px 精致边框（跳过内部截图区，零多余开销）。
    // 抠出来的图不规则，方框和光晕套在外面很怪，不画；窗口大小不变，切换显示时不会跳。
    for py in 0..if transparent { 0 } else { win_h } {
        let fy = py as f32 + 0.5;
        let dy_card = (fy - card_cy).abs() - card_hy;
        let dy_amb = (fy - (card_cy + 1.5)).abs() - card_hy;
        let row_off = py as usize * w_usize;
        let in_img_y = py >= img_y && py < img_y + img_h;

        for px in 0..win_w {
            if in_img_y && px >= img_x && px < img_x + img_w {
                continue;
            }
            let fx = px as f32 + 0.5;
            let dx_card = (fx - card_cx).abs() - card_hx;
            let d_card = sd_rounded_box(dx_card, dy_card, m.card_radius);
            let card_cov = (0.5 - d_card).clamp(0.0, 1.0);

            let mut dst_r = 0.0f32;
            let mut dst_g = 0.0f32;
            let mut dst_b = 0.0f32;
            let mut dst_a = 0.0f32;

            if card_cov < 1.0 {
                let d_out = d_card.max(0.0);
                // 先铺一层极淡的深色环境影，确保贴在纯白底色网页上也能保持轻盈层次感。
                if dark_ambient_peak > 0.0 {
                    let d_amb = sd_rounded_box(dx_card, dy_amb, m.card_radius).max(0.0);
                    let aa = dark_ambient_peak * (-(d_amb / 4.2).powf(1.6)).exp();
                    if aa > 0.002 {
                        dst_r = 10.0 * aa;
                        dst_g = 18.0 * aa;
                        dst_b = 35.0 * aa;
                        dst_a = aa;
                    }
                }
                // 再叠加平滑彩色光晕（或中性柔和投影）。
                let ga = glow_peak * (-(d_out / glow_sigma).powf(1.55)).exp();
                if ga > 0.002 {
                    let inv = 1.0 - ga;
                    dst_r = glow_r * ga + dst_r * inv;
                    dst_g = glow_g * ga + dst_g * inv;
                    dst_b = glow_b * ga + dst_b * inv;
                    dst_a = ga + dst_a * inv;
                }
            }

            if card_cov > 0.0 {
                let ba = border_rgb.3 * card_cov;
                let inv_b = 1.0 - ba;
                dst_r = border_rgb.0 * ba + dst_r * inv_b;
                dst_g = border_rgb.1 * ba + dst_g * inv_b;
                dst_b = border_rgb.2 * ba + dst_b * inv_b;
                dst_a = ba + dst_a * inv_b;
            }

            if dst_a > 0.001 {
                let idx = (row_off + px as usize) * 4;
                let a_u8 = (dst_a * 255.0).round().clamp(0.0, 255.0) as u8;
                buf[idx] = dst_b.round().clamp(0.0, a_u8 as f32) as u8;
                buf[idx + 1] = dst_g.round().clamp(0.0, a_u8 as f32) as u8;
                buf[idx + 2] = dst_r.round().clamp(0.0, a_u8 as f32) as u8;
                buf[idx + 3] = a_u8;
            }
        }
    }

    // 第二阶段：将截图原像素完整绘制进内框（1:1 原尺寸走高速直拷，缩放走双线性插值），零裁切零留白。
    let src_w = frame.width() as usize;
    let src_h = frame.height() as usize;
    let premul = transparent.then(|| premultiply(&frame.bgra));
    let src = premul.as_deref().unwrap_or(&frame.bgra);
    let solid = !transparent as u8 * 255;
    let is_identity = src_w as i32 == img_w && src_h as i32 == img_h;
    let scale_x = src_w as f32 / img_w.max(1) as f32;
    let scale_y = src_h as f32 / img_h.max(1) as f32;

    for iy in 0..img_h {
        let py = img_y + iy;
        let row_dst = py as usize * w_usize;
        if is_identity {
            let src_row = &src[iy as usize * src_w * 4..(iy as usize + 1) * src_w * 4];
            let dst_start = (row_dst + img_x as usize) * 4;
            let dst_row = &mut buf[dst_start..dst_start + src_w * 4];
            for (s, d) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                *d = [s[0], s[1], s[2], s[3] | solid];
            }
        } else {
            for ix in 0..img_w {
                let [sb, sg, sr, sa] =
                    sample_bilinear_bgra(src, src_w, src_h, ix, iy, scale_x, scale_y);
                let idx = (row_dst + (img_x + ix) as usize) * 4;
                buf[idx] = sb;
                buf[idx + 1] = sg;
                buf[idx + 2] = sr;
                buf[idx + 3] = sa | solid;
            }
        }
    }

    (win_w, win_h, buf)
}

/// 直通 Alpha 转成预乘，系统合成分层窗口和插值都要预乘的像素。
pub fn premultiply(bgra: &[u8]) -> Vec<u8> {
    let mut out = bgra.to_vec();
    for p in out.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    out
}

#[inline]
pub fn sd_rounded_box(dx: f32, dy: f32, radius: f32) -> f32 {
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    let outside = (ox * ox + oy * oy).sqrt();
    let inside = dx.max(dy).min(0.0);
    outside + inside - radius
}

#[inline]
pub fn sample_bilinear_bgra(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dx: i32,
    dy: i32,
    scale_x: f32,
    scale_y: f32,
) -> [u8; 4] {
    let fx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src_w - 1) as f32);
    let fy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src_h - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(src_w - 1);
    let y1 = (y0 + 1).min(src_h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    let i00 = (y0 * src_w + x0) * 4;
    let i10 = (y0 * src_w + x1) * 4;
    let i01 = (y1 * src_w + x0) * 4;
    let i11 = (y1 * src_w + x1) * 4;

    std::array::from_fn(|c| {
        let v = src[i00 + c] as f32 * w00
            + src[i10 + c] as f32 * w10
            + src[i01 + c] as f32 * w01
            + src[i11 + c] as f32 * w11;
        v.round().clamp(0.0, 255.0) as u8
    })
}

pub fn parse_hex_color(s: &str) -> Option<Rgba> {
    let hex = s.strip_prefix('#')?;
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Rgba::new(r, g, b, 255))
        }
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Rgba::new(r, g, b, 255))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_2x3_frame() -> CapturedFrame {
        // 2x3 图像，每个像素 B 通道写入 1..=6 便于验证变换坐标。
        let bgra = vec![
            1, 0, 0, 255, 2, 0, 0, 255, // y=0: [1, 2]
            3, 0, 0, 255, 4, 0, 0, 255, // y=1: [3, 4]
            5, 0, 0, 255, 6, 0, 0, 255, // y=2: [5, 6]
        ];
        CapturedFrame::new(PhysicalRect::new(10, 20, 2, 3), bgra).unwrap()
    }

    fn blue_grid(frame: &CapturedFrame) -> Vec<u8> {
        frame.bgra.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
    }

    #[test]
    fn rotate_cw_and_ccw_are_inverses() {
        let f = sample_2x3_frame();
        let cw = rotate_frame_cw(&f).unwrap();
        assert_eq!((cw.width(), cw.height()), (3, 2));
        // 顺时针 90° 后：行 0 = [5, 3, 1]，行 1 = [6, 4, 2]
        assert_eq!(blue_grid(&cw), vec![5, 3, 1, 6, 4, 2]);

        let back = rotate_frame_ccw(&cw).unwrap();
        assert_eq!((back.width(), back.height()), (2, 3));
        assert_eq!(blue_grid(&back), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn flip_horizontal_and_vertical() {
        let mut f = sample_2x3_frame();
        flip_frame_horizontal(&mut f);
        assert_eq!(blue_grid(&f), vec![2, 1, 4, 3, 6, 5]);
        flip_frame_vertical(&mut f);
        assert_eq!(blue_grid(&f), vec![6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn cutout_pin_floats_without_frame_or_glow() {
        let mut frame = sample_2x3_frame();
        frame.transparent = true;
        frame.bgra[..8].copy_from_slice(&[200, 100, 50, 128, 255, 255, 255, 0]);
        assert!(rotate_frame_cw(&frame).unwrap().transparent);
        for (w, h) in [(2, 3), (24, 36)] {
            let (win_w, _, buf) =
                compose_pin_card_premul(&frame, w, h, PinPrefs::default(), true, true);
            let m = PinChromeMetrics::for_style(true, 100);
            let at = |x: i32, y: i32| {
                let i = ((m.img_offset_y() + y) * win_w + m.img_offset_x() + x) as usize * 4;
                [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
            };
            assert_eq!(buf[..4], [0; 4]);
            assert_eq!(at(-1, 0), [0; 4]);
            assert_eq!(at(0, 0), [100, 50, 25, 128]);
            assert_eq!(at(w - 1, 0), [0; 4]);
            assert_eq!(at(0, h - 1)[3], 255);
            // 分层窗口要求预乘：颜色不能比透明度大。
            assert!(buf
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|c| *c <= p[3])));
        }
    }

    #[test]
    fn elevated_pin_card_keeps_premul_invariant_and_blue_glow_border() {
        // 模拟深色截图（例如 VS Code 编辑器区域）
        let w = 64u32;
        let h = 48u32;
        let mut dark = vec![0u8; (w * h * 4) as usize];
        for px in dark.as_chunks_mut::<4>().0 {
            *px = [30, 28, 26, 255];
        }
        let frame = CapturedFrame::new(PhysicalRect::new(0, 0, w, h), dark).unwrap();
        let (win_w, win_h, buf) =
            compose_pin_card_premul(&frame, w as i32, h as i32, PinPrefs::default(), true, false);
        let m = PinChromeMetrics::for_style(true, 100);
        assert_eq!(win_w, m.total_w(w as i32));
        assert_eq!(win_h, m.total_h(h as i32));

        // 1. 全图满足预乘 Alpha 约束（B/G/R <= A），避免 UpdateLayeredWindow 边缘发亮伪影
        for px in buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }

        // 2. 紧贴原图的 1px 边框为清晰蓝色（B 通道明显高于 R 通道）
        let border_idx = (m.shadow_top as usize * win_w as usize + (win_w / 2) as usize) * 4;
        assert!(buf[border_idx + 3] > 200);
        assert!(buf[border_idx] > buf[border_idx + 2] + 100);

        // 3. 外圈存在平滑蓝色外发光投影
        let glow_idx = ((m.shadow_top - 4) as usize * win_w as usize + (win_w / 2) as usize) * 4;
        assert!(
            buf[glow_idx + 3] > 15 && buf[glow_idx + 3] < 160,
            "expected soft blue glow alpha, got {}",
            buf[glow_idx + 3]
        );
        assert!(buf[glow_idx] > buf[glow_idx + 2]);

        // 4. 截图四角与中心像素 1:1 原样保留（无白边裁切）
        let top_left_img =
            (m.img_offset_y() as usize * win_w as usize + m.img_offset_x() as usize) * 4;
        assert_eq!(&buf[top_left_img..top_left_img + 4], &[30, 28, 26, 255]);
    }

    #[test]
    fn pin_glow_hover_only_hides_glow_until_hovered_and_thickness_scales_margin() {
        let w = 64u32;
        let h = 48u32;
        let frame = CapturedFrame::new(
            PhysicalRect::new(0, 0, w, h),
            vec![30u8; (w * h * 4) as usize],
        )
        .unwrap();
        let prefs = PinPrefs {
            glow_rgb: glow_color_rgb("pink"),
            glow_thickness: 200,
            glow_on_hover: true,
            ..PinPrefs::default()
        };
        // 粗细 200% 时阴影边距翻倍，光晕不被窗口裁切。
        let m = PinChromeMetrics::for_style(true, prefs.glow_thickness);
        assert_eq!(m.shadow_x, 24);

        // 未悬停：无粉色光晕，外圈只有中性灰影（R 不高于 B 太多）。
        let (win_w, _, buf) =
            compose_pin_card_premul(&frame, w as i32, h as i32, prefs, true, false);
        assert_eq!(win_w, m.total_w(w as i32));
        let glow_idx = ((m.shadow_top - 4) as usize * win_w as usize + (win_w / 2) as usize) * 4;
        assert!(buf[glow_idx + 2] <= buf[glow_idx] + 10);

        // 悬停：粉色光晕出现（R 通道明显高于 B 通道）。
        let (_, _, buf) = compose_pin_card_premul(&frame, w as i32, h as i32, prefs, true, true);
        assert!(buf[glow_idx + 2] > buf[glow_idx] + 30);
    }
}
