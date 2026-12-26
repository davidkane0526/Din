//! 悬停提示。

use super::layered::Win32Window;
use super::system::{exclude_window_from_capture, rect_from, screen_size, window_rect};
use crate::material_host::{active_palette, WindowMaterial};
use crate::render::Surface;
use crate::text::FontSet;
use crate::theme::ToolbarTheme;
use din_core::PhysicalRect;
use din_platform::SurfaceRole;
use din_ui_core::placement;
use din_ui_core::widgets::*;
use din_ui_core::window::FloatingWindow;
use std::mem::size_of;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE, SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const FLOATING_TOOLTIP_CLASS: windows::core::PCWSTR = w!("Din.FloatingTooltipWindow");

/// 独立悬浮栏共用的圆角按键提示气泡，样式与主截图工具栏保持一致并随全局材质同步。
pub(crate) struct FloatingTooltip {
    pub hwnd: HWND,
    pub scale: f32,
    pub visible: bool,
    pub last_label: Option<&'static str>,
    pub material: WindowMaterial,
}

impl FloatingTooltip {
    pub(crate) fn new(scale: f32) -> Result<Self, windows::core::Error> {
        let hinstance = unsafe { GetModuleHandleW(None)? };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(tooltip_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: FLOATING_TOOLTIP_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                FLOATING_TOOLTIP_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinstance,
                None,
            )?
        };
        let _ = exclude_window_from_capture(hwnd);
        let material = WindowMaterial::new_floating(hwnd, SurfaceRole::Tooltip, 9.0, 18.0, true);
        Ok(Self {
            hwnd,
            scale,
            visible: false,
            last_label: None,
            material,
        })
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub(crate) fn refresh_material(&mut self) {
        self.material.refresh();
    }

    pub(crate) fn show_for_button(
        &mut self,
        bar_hwnd: HWND,
        btn_rect: PhysicalRect,
        label: &'static str,
        keys: &'static [&'static str],
    ) {
        self.show_for_button_avoiding(bar_hwnd, btn_rect, None, label, keys);
    }

    /// 显示工具栏按钮提示气泡；若提供 `avoid_rect`，优先向不与该区域重叠的一侧弹出。
    pub(crate) fn show_for_button_avoiding(
        &mut self,
        bar_hwnd: HWND,
        btn_rect: PhysicalRect,
        avoid_rect: Option<PhysicalRect>,
        label: &'static str,
        keys: &'static [&'static str],
    ) {
        let Some(bar) = window_rect(bar_hwnd) else {
            return;
        };
        let (tip_w, tip_h, _, _) = measure_tooltip(label, keys, self.scale);
        let gap = ToolbarTheme::for_scale(self.scale).tooltip_gap;
        let (tip_x, tip_y) = placement::tooltip_pos(
            bar,
            btn_rect,
            avoid_rect,
            (tip_w, tip_h),
            gap,
            screen_size(),
        );
        self.present_card(tip_x, tip_y, tip_w, tip_h, label, keys);
    }

    /// 是否正在显示提示气泡。
    pub(crate) fn is_visible(&self) -> bool {
        self.visible
    }

    /// 竖向工具坞用：提示气泡贴在按钮侧边（工具坞在屏幕右半时向左弹，否则向右），
    /// 与按钮垂直居中，不再跑到整条工具坞的上方。
    pub(crate) fn show_beside_button(
        &mut self,
        bar_hwnd: HWND,
        btn_rect: PhysicalRect,
        label: &'static str,
        keys: &'static [&'static str],
    ) {
        let Some(bar) = window_rect(bar_hwnd) else {
            return;
        };
        let (tip_w, tip_h, _, _) = measure_tooltip(label, keys, self.scale);
        let work = unsafe {
            let hmon = MonitorFromWindow(bar_hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                rect_from(mi.rcWork)
            } else {
                let (w, h) = screen_size();
                PhysicalRect::new(0, 0, w as u32, h as u32)
            }
        };
        let gap = ToolbarTheme::for_scale(self.scale).tooltip_gap;
        let (tip_x, tip_y) =
            placement::tooltip_beside_pos(bar, btn_rect, (tip_w, tip_h), gap, work);
        self.present_card(tip_x, tip_y, tip_w, tip_h, label, keys);
    }

    pub fn present_card(
        &mut self,
        tip_x: i32,
        tip_y: i32,
        tip_w: i32,
        tip_h: i32,
        label: &'static str,
        keys: &'static [&'static str],
    ) {
        let s = self.scale;
        let palette = active_palette(self.material.is_translucent());
        let mut bgra = vec![0u8; (tip_w as usize) * (tip_h as usize) * 4];
        let mut texts = Vec::with_capacity(4);
        {
            let mut surface = Surface::new_premultiplied(tip_w as usize, tip_h as usize, &mut bgra);
            surface.clear_transparent();
            draw_tooltip_card_themed(
                &mut surface,
                PhysicalRect::new(0, 0, tip_w as u32, tip_h as u32),
                label,
                keys,
                s,
                false,
                &palette,
                &mut texts,
            );
        }
        self.material.reveal_outline(&mut bgra, (tip_w, tip_h), s);
        let fonts = FontSet::new(s);
        Win32Window(self.hwnd).present(Some((tip_x, tip_y)), (tip_w, tip_h), &bgra, &fonts, &texts);

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if !self.visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
        }
        self.last_label = Some(label);
        self.material
            .on_resize(tip_w as u32, tip_h as u32, 96.0 * s);
        self.material.set_visible(true);
    }

    pub(crate) fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.last_label = None;
            self.material.set_visible(false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for FloatingTooltip {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
