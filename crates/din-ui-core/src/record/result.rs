//! 录屏结果窗口的布局、命中与绘制。

use din_core::{tr, PhysicalPoint, PhysicalRect, Rgba};

use crate::appearance::active_palette;
use crate::controls::button_width;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ACCENT, WHITE};

pub const BAR_H: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    Play,
    Copy,
    Reveal,
}

pub fn scaled(v: f32, scale: f32) -> i32 {
    (v * scale).round() as i32
}

pub fn format_ms(ms: u64) -> String {
    let total = ms / 1000;
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// 圆角矩形在像素中心处的覆盖率（0..=1），用于给画面四角做抗锯齿裁切。
fn rounded_coverage(px: f32, py: f32, rect: PhysicalRect, r: f32) -> f32 {
    let x0 = rect.x as f32;
    let y0 = rect.y as f32;
    let x1 = x0 + rect.width as f32;
    let y1 = y0 + rect.height as f32;
    let dx = (x0 + r - px).max(px - (x1 - r)).max(0.0);
    let dy = (y0 + r - py).max(py - (y1 - r)).max(0.0);
    if dx <= 0.0 || dy <= 0.0 {
        return 1.0;
    }
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// 窗口内容的全部状态，不含窗口句柄。
pub struct ResultModel {
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub name: String,
    pub meta: String,
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
    pub hovered: Option<CardAction>,
    pub copied: bool,
}

impl ResultModel {
    pub fn bar_top(&self) -> i32 {
        self.height - scaled(BAR_H, self.scale)
    }

    pub fn play_rect(&self) -> PhysicalRect {
        let size = scaled(34.0, self.scale);
        PhysicalRect::new(
            scaled(16.0, self.scale),
            (scaled(BAR_H, self.scale) - size) / 2,
            size as u32,
            size as u32,
        )
    }

    pub fn copy_rect(&self) -> PhysicalRect {
        let w = button_width(
            150.0,
            &[tr!("复制到剪贴板", "Copy to clipboard")],
            self.scale,
        );
        let h = scaled(34.0, self.scale);
        PhysicalRect::new(
            self.width - w - scaled(16.0, self.scale),
            (scaled(BAR_H, self.scale) - h) / 2,
            w as u32,
            h as u32,
        )
    }

    pub fn reveal_rect(&self) -> PhysicalRect {
        let copy = self.copy_rect();
        let w = button_width(110.0, &[tr!("打开文件夹", "Open folder")], self.scale);
        PhysicalRect::new(
            copy.x - w - scaled(10.0, self.scale),
            copy.y,
            w as u32,
            copy.height,
        )
    }

    /// 画面区：客户区去掉底部条，缩略图按 16:9 等比居中。
    pub fn stage_rect(&self) -> PhysicalRect {
        PhysicalRect::new(0, 0, self.width as u32, self.bar_top().max(1) as u32)
    }

    pub fn hit_test(&self, pt: PhysicalPoint) -> Option<CardAction> {
        if self.bar_top() > 0 && pt.y < self.bar_top() {
            return None;
        }
        let local = PhysicalPoint::new(pt.x, pt.y - self.bar_top());
        if self.play_rect().contains(local) {
            return Some(CardAction::Play);
        }
        if self.copy_rect().contains(local) {
            return Some(CardAction::Copy);
        }
        if self.reveal_rect().contains(local) {
            return Some(CardAction::Reveal);
        }
        None
    }

    /// 画面区：材质底上嵌一块圆角放映区，缩略图等比居中、四角随放映区圆角裁切。
    pub fn render_stage(&self, translucent: bool) -> Vec<u8> {
        let stage = self.stage_rect();
        let (w, h) = (stage.width as i32, stage.height as i32);
        let s = self.scale;
        let palette = active_palette(translucent);
        let m = scaled(16.0, s);
        let inset = PhysicalRect::new(
            m,
            m,
            (w - 2 * m).max(1) as u32,
            (h - m - scaled(4.0, s)).max(1) as u32,
        );
        let radius = 10.0 * s;
        let letterbox = if palette.is_dark {
            Rgba::new(0x08, 0x0A, 0x0E, 0xB8)
        } else {
            Rgba::new(0x1C, 0x22, 0x30, 0x1E)
        };

        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        {
            let mut surface = if translucent {
                let mut surf = Surface::new_premultiplied(w as usize, h as usize, &mut buf);
                surf.clear_transparent();
                surf
            } else {
                Surface::new(w as usize, h as usize, &mut buf)
            };
            // 与截图历史一致：材质上先铺一层画布色调，再嵌放映区。
            surface.fill_rect(0, 0, w, h, palette.canvas_bg);
            surface.fill_rounded_rect(inset, radius, letterbox);
        }

        if let Some((tw, th, pixels)) = &self.thumbnail {
            let (tw, th) = (*tw as usize, *th as usize);
            if tw > 0 && th > 0 {
                let box_w = inset.width as f32;
                let box_h = inset.height as f32;
                let scale = (box_w / tw as f32).min(box_h / th as f32);
                let dst_w = (tw as f32 * scale).round().max(1.0) as i32;
                let dst_h = (th as f32 * scale).round().max(1.0) as i32;
                let dst_x = inset.x + (inset.width as i32 - dst_w) / 2;
                let dst_y = inset.y + (inset.height as i32 - dst_h) / 2;
                for y in 0..dst_h {
                    let by = dst_y + y;
                    if by < 0 || by >= h {
                        continue;
                    }
                    let sy = (y as f32 / scale).min((th - 1) as f32);
                    let y0 = sy.floor() as usize;
                    let y1 = (y0 + 1).min(th - 1);
                    let fy = sy - y0 as f32;
                    for x in 0..dst_w {
                        let bx = dst_x + x;
                        if bx < 0 || bx >= w {
                            continue;
                        }
                        let cov = rounded_coverage(bx as f32 + 0.5, by as f32 + 0.5, inset, radius);
                        if cov <= 0.0 {
                            continue;
                        }
                        let sx = (x as f32 / scale).min((tw - 1) as f32);
                        let x0 = sx.floor() as usize;
                        let x1 = (x0 + 1).min(tw - 1);
                        let fx = sx - x0 as f32;
                        let idx = |px: usize, py: usize| (py * tw + px) * 4;
                        let (p00, p10, p01, p11) =
                            (idx(x0, y0), idx(x1, y0), idx(x0, y1), idx(x1, y1));
                        let o = ((by * w + bx) as usize) * 4;
                        for c in 0..3 {
                            let top =
                                pixels[p00 + c] as f32 * (1.0 - fx) + pixels[p10 + c] as f32 * fx;
                            let bottom =
                                pixels[p01 + c] as f32 * (1.0 - fx) + pixels[p11 + c] as f32 * fx;
                            let v = top * (1.0 - fy) + bottom * fy;
                            buf[o + c] = (v * cov + buf[o + c] as f32 * (1.0 - cov))
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                        buf[o + 3] = (255.0 * cov + buf[o + 3] as f32 * (1.0 - cov))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        {
            let mut surface = if translucent {
                Surface::new_premultiplied(w as usize, h as usize, &mut buf)
            } else {
                Surface::new(w as usize, h as usize, &mut buf)
            };
            surface.stroke_rounded_rect(inset, radius, (1.0 * s).max(1.0), palette.border);
        }
        buf
    }

    /// 画底部操作条，返回待绘文字。
    pub fn render_bar(&self, bgra: &mut [u8], translucent: bool) -> Vec<TextRun> {
        let w = self.width;
        let bar_h = scaled(BAR_H, self.scale);
        let s = self.scale;
        let palette = active_palette(translucent);

        let play = self.play_rect();
        let copy = self.copy_rect();
        let reveal = self.reveal_rect();

        {
            let mut surface = if translucent {
                let mut surf = Surface::new_premultiplied(w as usize, bar_h as usize, bgra);
                surf.clear_transparent();
                surf
            } else {
                Surface::new(w as usize, bar_h as usize, bgra)
            };
            surface.replace_rect(0, 0, w, bar_h, palette.header_bg);
            surface.fill_rect(0, 0, w, (1.0 * s).max(1.0) as i32, palette.border);

            // 播放圆钮（点击后交给系统播放器）
            let cx = play.x as f32 + play.width as f32 * 0.5;
            let cy = play.y as f32 + play.height as f32 * 0.5;
            surface.fill_circle(
                cx,
                cy,
                play.width as f32 * 0.5,
                if self.hovered == Some(CardAction::Play) {
                    Rgba::new(0x3D, 0x7E, 0xFF, 0xFF)
                } else {
                    ACCENT
                },
            );
            // 播放三角：扫描线填充，中间最宽、上下收窄。
            let h = 7.0 * s;
            let rows = (2.0 * h).max(1.0) as i32;
            for i in 0..rows {
                let t = (i as f32 + 0.5) / rows as f32;
                let row_w = h * 1.1 * (1.0 - (2.0 * t - 1.0).abs());
                if row_w < 1.0 {
                    continue;
                }
                surface.fill_rect(
                    (cx - h * 0.45) as i32,
                    (cy - h + t * 2.0 * h) as i32,
                    row_w as i32,
                    1,
                    WHITE,
                );
            }

            if self.hovered == Some(CardAction::Reveal) {
                surface.fill_rounded_rect(reveal, 7.0 * s, palette.hover);
            } else {
                surface.fill_rounded_rect(reveal, 7.0 * s, palette.card_bg);
            }
            surface.stroke_rounded_rect(
                reveal,
                7.0 * s,
                (1.0 * s).max(1.0),
                palette.control_border,
            );
            surface.fill_rounded_rect(copy, 7.0 * s, ACCENT);
        }

        let text_y = (bar_h - scaled(20.0, s)) / 2;
        let meta = if self.copied {
            tr!("已复制到剪贴板", "Copied to clipboard").to_string()
        } else {
            format!("{} · {}", self.name, self.meta)
        };
        vec![
            TextRun {
                x: play.x + play.width as i32 + scaled(14.0, s),
                y: text_y,
                width: (reveal.x - play.x - play.width as i32 - scaled(24.0, s)).max(40),
                height: scaled(20.0, s),
                text: meta,
                style: TextStyle::UiCaption,
                align: TextAlign::LeftEllipsis,
                color: palette.text_muted,
            },
            TextRun {
                x: reveal.x,
                y: text_y,
                width: reveal.width as i32,
                height: scaled(20.0, s),
                text: tr!("打开文件夹", "Open folder").into(),
                style: TextStyle::UiSemibold,
                align: TextAlign::Center,
                color: palette.text_primary,
            },
            TextRun {
                x: copy.x,
                y: text_y,
                width: copy.width as i32,
                height: scaled(20.0, s),
                text: tr!("复制到剪贴板", "Copy to clipboard").into(),
                style: TextStyle::UiSemibold,
                align: TextAlign::Center,
                color: WHITE,
            },
        ]
    }
}

/// 完成卡片缩略图尺寸（16:9），与卡片顶部的显示区域同比例。
pub const THUMB_W: u32 = 320;

pub const THUMB_H: u32 = 180;

/// 最近邻下采样首帧，生成卡片缩略图。只做一次，开销可忽略。
pub fn downscale_bgra(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    let mut out = vec![0u8; dw * dh * 4];
    if sw == 0 || sh == 0 {
        return out;
    }
    for y in 0..dh {
        let sy = (y * sh / dh).min(sh - 1);
        for x in 0..dw {
            let sx = (x * sw / dw).min(sw - 1);
            let si = (sy * sw + sx) * 4;
            let di = (y * dw + x) * 4;
            if si + 4 <= src.len() {
                out[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
    }
    out
}
