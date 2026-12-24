//! 离屏位图与像素处理。

use std::mem::size_of;
use std::ptr::null_mut;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

/// 32 位自顶向下 DIB 及其内存 DC。
pub struct DibCanvas {
    pub dc: HDC,
    pub bitmap: HBITMAP,
    pub prev: HGDIOBJ,
    pub bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl DibCanvas {
    pub unsafe fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let bmi = dib_info(width, height);
        let mut bits = null_mut();
        let Ok(bitmap) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
            return None;
        }
        let prev = SelectObject(dc, bitmap);
        Some(Self {
            dc,
            bitmap,
            prev,
            bits: bits.cast(),
            width,
            height,
        })
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: bits 指向 CreateDIBSection 分配的 width*height*4 字节，生命周期与 self 相同。
        unsafe {
            std::slice::from_raw_parts_mut(
                self.bits,
                (self.width as usize) * (self.height as usize) * 4,
            )
        }
    }
}

impl Drop for DibCanvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn dib_info(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 一块 BGRA 像素及其尺寸。
pub struct Pixels<'a> {
    pub data: &'a [u8],
    pub width: i32,
    pub height: i32,
}

/// 把 `src` 拷到 `dst`（`dw`×`dh`）的 (`dx`,`dy`)，并裁剪到 `clip`（dst 坐标，左上右下）。
pub fn copy_into(
    dst: &mut [u8],
    dw: i32,
    dh: i32,
    src: &Pixels<'_>,
    at: (i32, i32),
    clip: (i32, i32, i32, i32),
    force_opaque: bool,
) {
    let (dx, dy) = at;
    let x0 = dx.max(clip.0).max(0);
    let y0 = dy.max(clip.1).max(0);
    let x1 = (dx + src.width).min(clip.2).min(dw);
    let y1 = (dy + src.height).min(clip.3).min(dh);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let row_bytes = ((x1 - x0) * 4) as usize;
    for y in y0..y1 {
        let s = (((y - dy) * src.width + (x0 - dx)) * 4) as usize;
        let d = ((y * dw + x0) * 4) as usize;
        let row = &mut dst[d..d + row_bytes];
        row.copy_from_slice(&src.data[s..s + row_bytes]);
        if force_opaque {
            for px in row.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }
}

/// 把四个角按圆角半径裁成抗锯齿透明（预乘像素整体乘以覆盖率）。
pub fn round_corners(px: &mut [u8], w: i32, h: i32, radius: i32) {
    if radius <= 0 || w < radius * 2 || h < radius * 2 {
        return;
    }
    let r = radius as f32;
    for cy in 0..radius {
        for cx in 0..radius {
            let dx = r - (cx as f32 + 0.5);
            let dy = r - (cy as f32 + 0.5);
            let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            for (x, y) in [
                (cx, cy),
                (w - 1 - cx, cy),
                (cx, h - 1 - cy),
                (w - 1 - cx, h - 1 - cy),
            ] {
                let i = ((y * w + x) * 4) as usize;
                for v in &mut px[i..i + 4] {
                    *v = (*v as f32 * cov).round() as u8;
                }
            }
        }
    }
}
