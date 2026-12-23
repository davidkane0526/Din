use std::ptr::null_mut;

use din_core::PhysicalRect;
use din_ui_core::paint::PaintTarget;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

use crate::text::{FontSet, TextRun};

/// 持久化 GDI 双缓冲位图：仅在窗口尺寸变化时重建 `DIBSection`，
/// 避免每次鼠标拖拽 `WM_PAINT` 都反复向内核申请/释放多兆字节位图与整窗拷贝。
pub struct EditorBackBuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u8,
    byte_len: usize,
    width: i32,
    height: i32,
}

impl EditorBackBuffer {
    pub fn new(width: i32, height: i32) -> Result<Self, windows::core::Error> {
        let width = width.max(1);
        let height = height.max(1);
        let bmi = BITMAPINFO {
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
        };

        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return Err(windows::core::Error::from_win32());
            }
            let mut bits = null_mut();
            let bitmap = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bmp) => bmp,
                Err(err) => {
                    let _ = DeleteDC(mem_dc);
                    return Err(err);
                }
            };
            let prev = SelectObject(mem_dc, bitmap);
            Ok(Self {
                mem_dc,
                bitmap,
                prev,
                bits: bits as *mut u8,
                byte_len: (width as usize) * (height as usize) * 4,
                width,
                height,
            })
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.byte_len) }
    }

    /// 仅将 `dirty` 矩形区域从持久化后备缓冲贴到窗口 DC。
    pub fn present(&self, dst_hdc: HDC, dirty: PhysicalRect) {
        let x0 = dirty.x.clamp(0, self.width);
        let y0 = dirty.y.clamp(0, self.height);
        let x1 = dirty.right().clamp(x0, self.width);
        let y1 = dirty.bottom().clamp(y0, self.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        unsafe {
            let _ = BitBlt(
                dst_hdc,
                x0,
                y0,
                x1 - x0,
                y1 - y0,
                self.mem_dc,
                x0,
                y0,
                SRCCOPY,
            );
            if crate::ui_snapshot::enabled() {
                let px = std::slice::from_raw_parts(self.bits, self.byte_len);
                crate::ui_snapshot::dump(
                    windows::Win32::Graphics::Gdi::WindowFromDC(dst_hdc),
                    self.width,
                    self.height,
                    px,
                    false,
                );
            }
        }
    }
}

impl Drop for EditorBackBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.prev);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

/// 把后备缓冲和字体组合成界面核心需要的绘制目标。
pub struct EditorPaintTarget<'a> {
    pub buffer: &'a mut EditorBackBuffer,
    pub fonts: &'a FontSet,
}

impl PaintTarget for EditorPaintTarget<'_> {
    fn size(&self) -> (i32, i32) {
        self.buffer.size()
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        self.buffer.pixels_mut()
    }

    fn draw_texts(&mut self, runs: &[TextRun]) {
        self.fonts.draw_runs(self.buffer.mem_dc, runs);
    }
}
