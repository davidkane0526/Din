//! 复用的离屏位图。

use std::mem::size_of;
use std::ptr::null_mut;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

pub struct ScratchDib {
    pub mem_dc: HDC,
    pub bitmap: HBITMAP,
    pub prev: HGDIOBJ,
    pub bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl ScratchDib {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return None;
            }
            let mut bits = null_mut();
            let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            let prev = SelectObject(mem_dc, bitmap);
            Some(Self {
                mem_dc,
                bitmap,
                prev,
                bits: bits as *mut u8,
                width: w,
                height: h,
            })
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    pub fn copy_in(
        &mut self,
        src_bgra: &[u8],
        src_width: usize,
        rx: usize,
        ry: usize,
        rw: usize,
        rh: usize,
    ) {
        let dst_stride = self.width as usize * 4;
        let src_stride = src_width * 4;
        let row_bytes = rw * 4;
        let dst = self.pixels_mut();
        for y in 0..rh {
            let s_off = (ry + y) * src_stride + rx * 4;
            let d_off = y * dst_stride;
            dst[d_off..d_off + row_bytes].copy_from_slice(&src_bgra[s_off..s_off + row_bytes]);
        }
    }

    pub fn copy_out(
        &mut self,
        dst_bgra: &mut [u8],
        dst_width: usize,
        rx: usize,
        ry: usize,
        rw: usize,
        rh: usize,
    ) {
        let src_stride = self.width as usize * 4;
        let dst_stride = dst_width * 4;
        let row_bytes = rw * 4;
        let src = self.pixels_mut();
        for y in 0..rh {
            let s_off = y * src_stride;
            let d_off = (ry + y) * dst_stride + rx * 4;
            let dst_row = &mut dst_bgra[d_off..d_off + row_bytes];
            dst_row.copy_from_slice(&src[s_off..s_off + row_bytes]);
            for px in dst_row.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }
}

impl Drop for ScratchDib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.prev);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}
