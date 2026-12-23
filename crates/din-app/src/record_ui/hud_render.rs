//! 键鼠提示实时透明浮窗与视频帧统一合成渲染器。
//!
//! 职责边界：
//! - 维护可跨线程共享的 DirectWrite 灰度字形遮罩缓存 [`HudGlyphCache`]；
//! - 统一实现点击波纹与按键胶囊的双模式绘制（`premultiplied=true` 供屏幕分层浮窗，
//!   `premultiplied=false` 供后台录制线程直接写入视频帧）；
//! - 管理屏幕顶层点击穿透浮窗 [`InputHudOverlay`]，并通过 `WDA_EXCLUDEFROMCAPTURE`
//!   避免实景浮窗与视频帧绘制产生双重叠影。

use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::Once;
use std::time::Instant;

use din_core::PhysicalRect;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, ShowWindow,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WM_ERASEBKGND, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::floating_ui::Win32Window;
use din_ui_core::window::FloatingWindow;

use din_ui_core::record::hud::HudSnapshot;
use din_ui_core::record::hud_render::{render_hud_onto_bgra, HudGlyphCache};

const HUD_OVERLAY_CLASS: windows::core::PCWSTR = w!("Din.RecordHudOverlay");
static REGISTER_HUD_CLASS: Once = Once::new();
/// 实时透明点击穿透 HUD 浮窗（贴合录屏选区，录制前/录制中按键与点击立即可见）。
pub(super) struct InputHudOverlay {
    hwnd: HWND,
    rect: PhysicalRect,
    scale: f32,
    excluded_from_capture: bool,
    mem_dc: HDC,
    bitmap: HBITMAP,
    prev_bmp: HGDIOBJ,
    bits: *mut u8,
    byte_len: usize,
    visible: bool,
    prev_dirty: Vec<PhysicalRect>,
}

impl InputHudOverlay {
    pub(super) fn new(rect: PhysicalRect, scale: f32) -> Option<Self> {
        if rect.is_empty() {
            return None;
        }
        let hinstance = unsafe { GetModuleHandleW(None).ok()? };
        REGISTER_HUD_CLASS.call_once(|| {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(hud_overlay_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: HUD_OVERLAY_CLASS,
                ..Default::default()
            };
            unsafe {
                RegisterClassW(&wc);
            }
        });

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW,
                HUD_OVERLAY_CLASS,
                w!(""),
                WS_POPUP,
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                None,
                None,
                hinstance,
                None,
            )
            .ok()?
        };

        // 优先从抓屏流中排除实时浮窗（仅在 Win10 2004+ 启用，避免旧版 Win10 退化为纯黑遮罩）。
        let excluded_from_capture = Win32Window(hwnd).exclude_from_capture();

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: rect.width as i32,
                biHeight: -(rect.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        unsafe {
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(None, screen_dc);
            if mem_dc.is_invalid() {
                let _ = DestroyWindow(hwnd);
                return None;
            }
            let mut bits = null_mut();
            let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let prev_bmp = SelectObject(mem_dc, bitmap);
            let byte_len = (rect.width as usize) * (rect.height as usize) * 4;
            std::ptr::write_bytes(bits as *mut u8, 0, byte_len);

            Some(Self {
                hwnd,
                rect,
                scale,
                excluded_from_capture,
                mem_dc,
                bitmap,
                prev_bmp,
                bits: bits as *mut u8,
                byte_len,
                visible: false,
                prev_dirty: Vec::with_capacity(8),
            })
        }
    }

    /// 若系统支持 `WDA_EXCLUDEFROMCAPTURE`，则由后台录制线程把相同 HUD 烧录进视频帧；
    /// 否则 GDI `CAPTUREBLT` 会自动捕获本实时浮窗，录制线程无需重复绘制。
    pub(super) const fn should_burn_into_frames(&self) -> bool {
        self.excluded_from_capture
    }

    /// 根据最新 HUD 快照刷新屏幕实时透明浮窗；无动画内容时自动隐藏并保持零 CPU 占用。
    pub(super) fn sync(&mut self, snapshot: &HudSnapshot, glyphs: &HudGlyphCache, now: Instant) {
        if snapshot.is_empty() {
            if self.visible {
                self.clear_prev_dirty();
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.visible = false;
            }
            return;
        }

        self.clear_prev_dirty();
        let buf = unsafe { std::slice::from_raw_parts_mut(self.bits, self.byte_len) };
        self.prev_dirty = render_hud_onto_bgra(
            buf,
            self.rect.width as usize,
            self.rect.height as usize,
            true,
            snapshot,
            glyphs,
            self.scale,
            now,
        );

        unsafe {
            if !self.visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            let pt_dst = POINT {
                x: self.rect.x,
                y: self.rect.y,
            };
            let size = SIZE {
                cx: self.rect.width as i32,
                cy: self.rect.height as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&pt_dst),
                Some(&size),
                self.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    pub(super) fn hide(&mut self) {
        if self.visible {
            self.clear_prev_dirty();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    fn clear_prev_dirty(&mut self) {
        if self.prev_dirty.is_empty() {
            return;
        }
        let w = self.rect.width as i32;
        let h = self.rect.height as i32;
        let buf = unsafe { std::slice::from_raw_parts_mut(self.bits, self.byte_len) };
        for r in self.prev_dirty.drain(..) {
            let x0 = r.x.max(0);
            let y0 = r.y.max(0);
            let x1 = r.right().min(w);
            let y1 = r.bottom().min(h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let row_bytes = (x1 - x0) as usize * 4;
            for y in y0..y1 {
                let off = (y as usize * w as usize + x0 as usize) * 4;
                buf[off..off + row_bytes].fill(0);
            }
        }
    }
}

impl Drop for InputHudOverlay {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.prev_bmp);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn hud_overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
