//! 应用图标。

use super::sdf::polygon_signed_distance;
use crate::surface::Surface;
use din_core::{PhysicalRect, Rgba};
use std::cell::RefCell;
use std::io::Cursor;

// ---------------------------------------------------------------------------
// Din 图标（Din-Square.svg：深蓝 D 形底 + 白色图钉笔），预先展平成多边形，
// 运行时按有向距离做抗锯齿光栅化并按尺寸缓存。坐标归一化到 0..1。
// ---------------------------------------------------------------------------

pub const DIN_MARK_D: [(f32, f32); 51] = [
    (0.14030, 0.00000),
    (0.51343, 0.00000),
    (0.58571, 0.00431),
    (0.65312, 0.01693),
    (0.71539, 0.03741),
    (0.77225, 0.06528),
    (0.82343, 0.10011),
    (0.86866, 0.14142),
    (0.90767, 0.18876),
    (0.94019, 0.24168),
    (0.96595, 0.29972),
    (0.98469, 0.36242),
    (0.99613, 0.42934),
    (1.00000, 0.50000),
    (0.99613, 0.57066),
    (0.98469, 0.63758),
    (0.96595, 0.70028),
    (0.94019, 0.75832),
    (0.90767, 0.81124),
    (0.86866, 0.85858),
    (0.82343, 0.89989),
    (0.77225, 0.93472),
    (0.71539, 0.96259),
    (0.65312, 0.98307),
    (0.58571, 0.99569),
    (0.51343, 1.00000),
    (0.14030, 1.00000),
    (0.12123, 0.99872),
    (0.10296, 0.99500),
    (0.08563, 0.98899),
    (0.06943, 0.98087),
    (0.05451, 0.97081),
    (0.04104, 0.95896),
    (0.02919, 0.94549),
    (0.01913, 0.93057),
    (0.01101, 0.91437),
    (0.00500, 0.89704),
    (0.00128, 0.87877),
    (0.00000, 0.85970),
    (0.00000, 0.14030),
    (0.00128, 0.12123),
    (0.00500, 0.10296),
    (0.01101, 0.08563),
    (0.01913, 0.06943),
    (0.02919, 0.05451),
    (0.04104, 0.04104),
    (0.05451, 0.02919),
    (0.06943, 0.01913),
    (0.08563, 0.01101),
    (0.10296, 0.00500),
    (0.12123, 0.00128),
];

pub const DIN_MARK_BRUSH: [(f32, f32); 107] = [
    (0.14776, 0.86866),
    (0.17472, 0.82858),
    (0.20168, 0.78818),
    (0.22836, 0.74794),
    (0.25448, 0.70840),
    (0.27976, 0.67004),
    (0.30392, 0.63337),
    (0.32668, 0.59891),
    (0.34776, 0.56716),
    (0.35629, 0.55348),
    (0.36283, 0.54139),
    (0.36733, 0.53067),
    (0.36978, 0.52108),
    (0.37012, 0.51240),
    (0.36833, 0.50441),
    (0.36437, 0.49687),
    (0.35821, 0.48955),
    (0.30000, 0.43134),
    (0.29565, 0.42616),
    (0.29353, 0.42156),
    (0.29366, 0.41754),
    (0.29602, 0.41410),
    (0.30062, 0.41124),
    (0.30746, 0.40896),
    (0.40000, 0.39403),
    (0.41057, 0.39183),
    (0.42040, 0.38823),
    (0.42948, 0.38321),
    (0.43781, 0.37678),
    (0.44540, 0.36895),
    (0.45224, 0.35970),
    (0.49104, 0.29701),
    (0.49386, 0.29295),
    (0.49536, 0.28872),
    (0.49552, 0.28433),
    (0.49436, 0.27977),
    (0.49187, 0.27504),
    (0.48806, 0.27015),
    (0.47629, 0.25625),
    (0.46777, 0.24263),
    (0.46240, 0.22943),
    (0.46007, 0.21679),
    (0.46069, 0.20485),
    (0.46413, 0.19375),
    (0.47031, 0.18363),
    (0.47910, 0.17463),
    (0.48971, 0.16711),
    (0.50124, 0.16236),
    (0.51350, 0.16020),
    (0.52631, 0.16045),
    (0.53946, 0.16294),
    (0.55278, 0.16749),
    (0.56605, 0.17393),
    (0.57910, 0.18209),
    (0.60337, 0.20153),
    (0.62773, 0.22260),
    (0.65170, 0.24482),
    (0.67481, 0.26772),
    (0.69660, 0.29084),
    (0.71658, 0.31369),
    (0.73429, 0.33581),
    (0.74925, 0.35672),
    (0.75817, 0.37252),
    (0.76381, 0.38741),
    (0.76636, 0.40132),
    (0.76604, 0.41418),
    (0.76307, 0.42592),
    (0.75765, 0.43647),
    (0.74999, 0.44577),
    (0.74030, 0.45373),
    (0.72918, 0.45996),
    (0.71824, 0.46327),
    (0.70750, 0.46409),
    (0.69701, 0.46287),
    (0.68681, 0.46004),
    (0.67691, 0.45604),
    (0.66737, 0.45130),
    (0.65821, 0.44627),
    (0.65460, 0.44478),
    (0.65075, 0.44428),
    (0.64664, 0.44478),
    (0.64229, 0.44627),
    (0.63769, 0.44876),
    (0.63284, 0.45224),
    (0.59104, 0.48657),
    (0.58358, 0.49250),
    (0.57711, 0.49934),
    (0.57164, 0.50709),
    (0.56716, 0.51575),
    (0.56368, 0.52533),
    (0.56119, 0.53582),
    (0.54925, 0.62388),
    (0.54780, 0.63126),
    (0.54544, 0.63648),
    (0.54216, 0.63955),
    (0.53798, 0.64046),
    (0.53288, 0.63922),
    (0.52687, 0.63582),
    (0.47463, 0.60000),
    (0.45970, 0.59204),
    (0.44508, 0.58813),
    (0.43063, 0.58796),
    (0.41623, 0.59123),
    (0.40176, 0.59765),
    (0.38710, 0.60693),
    (0.37213, 0.61875),
    (0.35672, 0.63284),
];

/// Din 图标底色（SVG 原色 #0B1730）。
pub const DIN_MARK_NAVY: Rgba = Rgba::new(0x0B, 0x17, 0x30, 0xFF);

/// 生成 `size × size` 的 Din 图标覆盖率图（两个通道：底形、图钉），每像素 2 字节。
pub fn rasterize_din_mark(size: u32) -> Vec<u8> {
    let n = size as usize;
    let mut out = vec![0u8; n * n * 2];
    let k = size as f32;
    let scaled_d: Vec<(f32, f32)> = DIN_MARK_D.iter().map(|&(x, y)| (x * k, y * k)).collect();
    let scaled_b: Vec<(f32, f32)> = DIN_MARK_BRUSH
        .iter()
        .map(|&(x, y)| (x * k, y * k))
        .collect();
    for py in 0..n {
        let fy = py as f32 + 0.5;
        for px in 0..n {
            let fx = px as f32 + 0.5;
            let cd = (0.5 - polygon_signed_distance(&scaled_d, fx, fy)).clamp(0.0, 1.0);
            if cd <= 0.0 {
                continue;
            }
            let cb = (0.5 - polygon_signed_distance(&scaled_b, fx, fy)).clamp(0.0, 1.0);
            let off = (py * n + px) * 2;
            out[off] = (cd * 255.0).round() as u8;
            out[off + 1] = (cb * cd * 255.0).round() as u8;
        }
    }
    out
}

/// 在正方形 `rect` 内绘制 Din 图标，`base` 为 D 形底色，`pin` 为图钉笔颜色。
pub fn draw_din_mark(surface: &mut Surface<'_>, rect: PhysicalRect, base: Rgba, pin: Rgba) {
    let size = rect.width.min(rect.height);
    if size == 0 {
        return;
    }
    thread_local! {
        static DIN_MARK_CACHE: RefCell<Vec<(u32, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    }
    DIN_MARK_CACHE.with(|cache| {
        let mut list = cache.borrow_mut();
        let idx = match list.iter().position(|(s, _)| *s == size) {
            Some(i) => i,
            None => {
                if list.len() >= 4 {
                    list.remove(0);
                }
                list.push((size, rasterize_din_mark(size)));
                list.len() - 1
            }
        };
        let cov = &list[idx].1;
        let n = size as usize;
        for dy in 0..n {
            for dx in 0..n {
                let off = (dy * n + dx) * 2;
                let cd = cov[off];
                if cd == 0 {
                    continue;
                }
                let x = rect.x + dx as i32;
                let y = rect.y + dy as i32;
                surface.blend_pixel(x, y, base, cd as f32 / 255.0);
                let cb = cov[off + 1];
                if cb > 0 {
                    surface.blend_pixel(x, y, pin, cb as f32 / 255.0);
                }
            }
        }
    });
}

/// 在指定矩形内绘制内嵌的 Din 应用图标（`assets/icon.png`），
/// 内部按目标尺寸缓存预乘 Alpha 盒滤波下采样结果，避免高频重绘时重复解码与全量缩放。
pub fn draw_app_icon(surface: &mut Surface<'_>, rect: PhysicalRect) {
    let dw = rect.width as i32;
    let dh = rect.height as i32;
    if dw <= 0 || dh <= 0 {
        return;
    }

    thread_local! {
        static SCALED_APP_ICONS: RefCell<Vec<(u32, u32, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    }

    SCALED_APP_ICONS.with(|cache| {
        let mut list = cache.borrow_mut();
        let idx = if let Some(pos) = list
            .iter()
            .position(|(w, h, _)| *w == rect.width && *h == rect.height)
        {
            pos
        } else {
            let Some(scaled) = decode_and_scale_app_icon(rect.width, rect.height) else {
                return;
            };
            if list.len() >= 4 {
                list.remove(0);
            }
            list.push((rect.width, rect.height, scaled));
            list.len() - 1
        };

        let (_, _, rgba) = &list[idx];
        for dy in 0..dh {
            let row = (dy as usize) * (dw as usize);
            for dx in 0..dw {
                let off = (row + dx as usize) * 4;
                let a = rgba[off + 3];
                if a == 0 {
                    continue;
                }
                let c = Rgba::new(rgba[off], rgba[off + 1], rgba[off + 2], a);
                surface.blend_pixel(rect.x + dx, rect.y + dy, c, 1.0);
            }
        }
    });
}

pub fn decode_and_scale_app_icon(target_w: u32, target_h: u32) -> Option<Vec<u8>> {
    const ICON_PNG: &[u8] = include_bytes!("../../../../assets/icon.png");
    let mut decoder = png::Decoder::new(Cursor::new(ICON_PNG));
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

    // 使用预乘 Alpha 区域盒式下采样，将 256×256 系统应用图标无锯齿缩放至标题栏尺寸。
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
