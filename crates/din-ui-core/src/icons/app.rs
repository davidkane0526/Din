//! 应用图标。

use crate::surface::Surface;
use din_core::{PhysicalRect, Rgba};
use std::cell::RefCell;
use std::io::Cursor;

/// 在指定矩形内绘制内嵌的 Din 应用图标，
/// 内部按目标尺寸缓存预乘 Alpha 盒滤波下采样结果，避免高频重绘时重复解码与全量缩放。
pub fn draw_app_icon(surface: &mut Surface<'_>, rect: PhysicalRect) {
    draw_app_icon_lit(surface, rect, 0.0);
}

/// 同 [`draw_app_icon`]，`light`（0..1）把颜色往白色提亮，用来表示悬停。
pub fn draw_app_icon_lit(surface: &mut Surface<'_>, rect: PhysicalRect, light: f32) {
    // 小尺寸用去掉内框、针尖加亮的底图，缩小后还看得清；大尺寸用完整图标。
    const ICON_PNG: &[u8] = include_bytes!("../../../../assets/icon.png");
    const ICON_SMALL_PNG: &[u8] = include_bytes!("../../../../assets/icon-small.png");
    let source = if rect.width.max(rect.height) <= 40 {
        ICON_SMALL_PNG
    } else {
        ICON_PNG
    };
    let lit = |v: u8| (v as f32 + (255.0 - v as f32) * light).round() as u8;
    draw_scaled_png(surface, rect, source, |[r, g, b, a]| {
        Rgba::new(lit(r), lit(g), lit(b), a)
    });
}

/// 只画图钉、不带底，用在工具坞里和线条图标并排；钉身用 `body`，针尖固定橙色。
pub fn draw_app_pin(surface: &mut Surface<'_>, rect: PhysicalRect, body: Rgba) {
    // 图里钉身存成白、针尖存成黑，灰度就是钉身所占的比例。
    const PIN_PNG: &[u8] = include_bytes!("../../../../assets/icon-pin.png");
    const TIP: Rgba = Rgba::new(0xF0, 0x69, 0x19, 0xFF);
    let mix = |tip: u8, body: u8, k: f32| (tip as f32 + (body as f32 - tip as f32) * k) as u8;
    draw_scaled_png(surface, rect, PIN_PNG, |[share, _, _, a]| {
        let k = share as f32 / 255.0;
        Rgba::new(
            mix(TIP.r, body.r, k),
            mix(TIP.g, body.g, k),
            mix(TIP.b, body.b, k),
            a,
        )
    });
}

/// 按来源图片和目标尺寸缓存的缩放结果。
struct ScaledPng {
    source: *const u8,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn draw_scaled_png(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    source: &'static [u8],
    color: impl Fn([u8; 4]) -> Rgba,
) {
    let dw = rect.width as i32;
    let dh = rect.height as i32;
    if dw <= 0 || dh <= 0 {
        return;
    }

    thread_local! {
        static SCALED: RefCell<Vec<ScaledPng>> = const { RefCell::new(Vec::new()) };
    }

    SCALED.with(|cache| {
        let mut list = cache.borrow_mut();
        let idx = if let Some(pos) = list.iter().position(|e| {
            e.source == source.as_ptr() && e.width == rect.width && e.height == rect.height
        }) {
            pos
        } else {
            let Some(rgba) = decode_and_scale_png(source, rect.width, rect.height) else {
                return;
            };
            if list.len() >= 4 {
                list.remove(0);
            }
            list.push(ScaledPng {
                source: source.as_ptr(),
                width: rect.width,
                height: rect.height,
                rgba,
            });
            list.len() - 1
        };

        let rgba = &list[idx].rgba;
        for dy in 0..dh {
            let row = (dy as usize) * (dw as usize);
            for dx in 0..dw {
                let off = (row + dx as usize) * 4;
                if rgba[off + 3] == 0 {
                    continue;
                }
                let c = color([rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]);
                surface.blend_pixel(rect.x + dx, rect.y + dy, c, 1.0);
            }
        }
    });
}

fn decode_and_scale_png(source: &[u8], target_w: u32, target_h: u32) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(source));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let src_w = info.width;
    let src_h = info.height;
    if src_w == 0 || src_h == 0 || target_w == 0 || target_h == 0 {
        return None;
    }

    let rgba_owned: Vec<u8>;
    let rgba: &[u8] = match info.color_type {
        png::ColorType::Rgba => bytes,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((src_w * src_h * 4) as usize);
            for px in bytes.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            rgba_owned = out;
            &rgba_owned
        }
        _ => return None,
    };

    // 使用预乘 Alpha 区域盒式下采样，将应用图标无锯齿缩放至标题栏尺寸。
    let mut dst = vec![0u8; (target_w as usize) * (target_h as usize) * 4];
    let scale_x = src_w as f32 / target_w as f32;
    let scale_y = src_h as f32 / target_h as f32;
    for dy in 0..target_h {
        let sy0 = ((dy as f32 * scale_y).floor() as u32).min(src_h - 1);
        let sy1 = (((dy + 1) as f32 * scale_y).ceil() as u32).clamp(sy0 + 1, src_h);
        for dx in 0..target_w {
            let sx0 = ((dx as f32 * scale_x).floor() as u32).min(src_w - 1);
            let sx1 = (((dx + 1) as f32 * scale_x).ceil() as u32).clamp(sx0 + 1, src_w);
            let (mut sr, mut sg, mut sb, mut sa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut cnt = 0.0f32;
            for sy in sy0..sy1 {
                let row = (sy * src_w) as usize;
                for sx in sx0..sx1 {
                    let idx = (row + sx as usize) * 4;
                    let a = rgba[idx + 3] as f32 / 255.0;
                    sr += rgba[idx] as f32 * a;
                    sg += rgba[idx + 1] as f32 * a;
                    sb += rgba[idx + 2] as f32 * a;
                    sa += a;
                    cnt += 1.0;
                }
            }
            let avg_a = (sa / cnt).clamp(0.0, 1.0);
            if avg_a <= 0.002 {
                continue;
            }
            let inv_sa = 1.0 / sa.max(1e-6);
            let out_off = ((dy * target_w + dx) as usize) * 4;
            dst[out_off] = (sr * inv_sa).round().clamp(0.0, 255.0) as u8;
            dst[out_off + 1] = (sg * inv_sa).round().clamp(0.0, 255.0) as u8;
            dst[out_off + 2] = (sb * inv_sa).round().clamp(0.0, 255.0) as u8;
            dst[out_off + 3] = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Some(dst)
}
