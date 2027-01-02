//! 系统版本与窗口的小工具。

use din_core::{PhysicalPoint, PhysicalRect};
use std::mem::size_of;
use std::sync::OnceLock;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromRect, ReleaseDC, LOGPIXELSX, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowRect, LoadCursorW, LoadImageW, SendMessageW,
    SetCursor, SetWindowDisplayAffinity, HTCAPTION, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND,
    IDC_IBEAM, IDC_SIZEALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSCREEN, SM_CXSMICON,
    SM_CYICON, SM_CYSCREEN, SM_CYSMICON, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_NCLBUTTONDOWN,
    WM_SETICON,
};

#[repr(C)]
pub struct RtlOsVersionInfoW {
    pub dw_os_version_info_size: u32,
    pub dw_major_version: u32,
    pub dw_minor_version: u32,
    pub dw_build_number: u32,
    pub dw_platform_id: u32,
    pub sz_csd_version: [u16; 128],
}

/// 通过 `ntdll!RtlGetVersion` 查询真实系统版本号，避免未声明兼容清单时版本 API 被系统谎报。
pub fn query_windows_version() -> Option<(u32, u32)> {
    type FnRtlGetVersion = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(ntdll, s!("RtlGetVersion"))?;
        let rtl_get_version: FnRtlGetVersion = std::mem::transmute(proc);
        let mut info = RtlOsVersionInfoW {
            dw_os_version_info_size: size_of::<RtlOsVersionInfoW>() as u32,
            dw_major_version: 0,
            dw_minor_version: 0,
            dw_build_number: 0,
            dw_platform_id: 0,
            sz_csd_version: [0; 128],
        };
        if rtl_get_version(&mut info) == 0 {
            Some((info.dw_major_version, info.dw_build_number))
        } else {
            None
        }
    }
}

/// 判断当前 Windows 版本是否原生支持 `WDA_EXCLUDEFROMCAPTURE`（Windows 10 2004 / Build 19041+）。
///
/// 在更早的 Win10（如 1809 LTSC / 1903 / 1909）上调用 `WDA_EXCLUDEFROMCAPTURE`（0x11）
/// 会退化为 `WDA_MONITOR`（0x01），导致 GDI `BitBlt` 将窗口区域涂成纯黑遮挡内容。
pub(crate) fn supports_exclude_from_capture() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        query_windows_version()
            .is_some_and(|(major, build)| is_exclude_from_capture_supported(major, build))
    })
}

#[inline]
pub const fn is_exclude_from_capture_supported(major: u32, build: u32) -> bool {
    major > 10 || (major == 10 && build >= 19041)
}

/// 将辅助浮窗标记为不参与屏幕捕获（仅在 Windows 10 2004+ 启用），避免旧版 Win10 退化为纯黑遮罩。
pub(crate) fn exclude_window_from_capture(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !supports_exclude_from_capture() {
        return false;
    }
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() }
}

/// 截图和录屏重新能拍到这个窗口，与 [`exclude_window_from_capture`] 相反。
pub(crate) fn include_window_in_capture(hwnd: HWND) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
    }
}

pub fn screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// 矩形所在显示器的工作区（避开任务栏，支持负坐标副屏与远程虚拟显示器）；
/// 跨屏时取最近的显示器，查询失败回退主屏。悬浮 UI 的定位/钳制都应以它为准，
/// 不能用主屏尺寸（`SM_CXSCREEN`）代替，否则副屏上会被钳回主屏。
pub fn monitor_work_area_for_rect(rect: PhysicalRect) -> PhysicalRect {
    let target = RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    };
    unsafe {
        let monitor = MonitorFromRect(&target, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !monitor.0.is_null() && GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work = rect_from(info.rcWork);
            if work.width > 0 && work.height > 0 {
                return work;
            }
        }
    }
    let (w, h) = screen_size();
    PhysicalRect::new(0, 0, w.max(0) as u32, h.max(0) as u32)
}

/// 鼠标所在显示器的工作区；无锚点窗口（设置/历史/翻译）居中时用，
/// 跟着用户当前操作的屏幕走，而不是永远开在主屏。
pub fn monitor_work_area_at_cursor() -> PhysicalRect {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        monitor_work_area_for_rect(PhysicalRect::new(pt.x, pt.y, 1, 1))
    } else {
        monitor_work_area_for_rect(PhysicalRect::new(0, 0, 1, 1))
    }
}

pub fn window_rect(hwnd: HWND) -> Option<PhysicalRect> {
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc) }.ok()?;
    Some(rect_from(rc))
}

pub fn rect_from(rc: RECT) -> PhysicalRect {
    PhysicalRect::new(
        rc.left,
        rc.top,
        (rc.right - rc.left).max(0) as u32,
        (rc.bottom - rc.top).max(0) as u32,
    )
}

#[inline]
pub(crate) fn mouse_point(lparam: LPARAM) -> PhysicalPoint {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    PhysicalPoint::new(x, y)
}

pub(crate) fn track_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

pub(crate) fn begin_window_drag(hwnd: HWND) {
    unsafe {
        let _ = ReleaseCapture();
        SendMessageW(
            hwnd,
            WM_NCLBUTTONDOWN,
            WPARAM(HTCAPTION as usize),
            LPARAM(0),
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorKind {
    Arrow,
    Hand,
    Move,
    IBeam,
}

pub(crate) fn apply_cursor(kind: CursorKind) -> bool {
    let id = match kind {
        CursorKind::Arrow => IDC_ARROW,
        CursorKind::Hand => IDC_HAND,
        CursorKind::Move => IDC_SIZEALL,
        CursorKind::IBeam => IDC_IBEAM,
    };
    unsafe {
        if let Ok(cur) = LoadCursorW(None, id) {
            SetCursor(cur);
            return true;
        }
    }
    false
}

/// 为独立面板窗口挂载可执行文件内嵌的应用图标（标题栏与任务栏同步显示）。
pub(crate) fn apply_window_app_icon(hwnd: HWND) {
    const APP_ICON_RES_ID: usize = 1;
    unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else {
            return;
        };
        let hinst: HINSTANCE = hmod.into();
        let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
        let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);
        if let Ok(icon_sm) = LoadImageW(
            Some(&hinst),
            PCWSTR(APP_ICON_RES_ID as *const u16),
            IMAGE_ICON,
            sm_w,
            sm_h,
            LR_DEFAULTCOLOR,
        ) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_SMALL as usize),
                LPARAM(icon_sm.0 as isize),
            );
        }
        let bg_w = GetSystemMetrics(SM_CXICON).max(32);
        let bg_h = GetSystemMetrics(SM_CYICON).max(32);
        if let Ok(icon_bg) = LoadImageW(
            Some(&hinst),
            PCWSTR(APP_ICON_RES_ID as *const u16),
            IMAGE_ICON,
            bg_w,
            bg_h,
            LR_DEFAULTCOLOR,
        ) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(icon_bg.0 as isize),
            );
        }
    }
}

/// 获取指定窗口当前所在显示器的真实物理 DPI 缩放倍率（1.0 ~ 3.0）。
/// 优先通过 `user32!GetDpiForWindow`（Per-Monitor V2）查询，兼容旧系统回退至 `GetDeviceCaps(LOGPIXELSX)`。
pub(crate) fn window_scale_factor(hwnd: HWND) -> f32 {
    type FnGetDpiForWindow = unsafe extern "system" fn(HWND) -> u32;
    unsafe {
        if !hwnd.0.is_null() {
            static GET_DPI_FOR_WINDOW: OnceLock<Option<FnGetDpiForWindow>> = OnceLock::new();
            let func = *GET_DPI_FOR_WINDOW.get_or_init(|| {
                let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
                let proc = GetProcAddress(user32, s!("GetDpiForWindow"))?;
                Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    FnGetDpiForWindow,
                >(proc))
            });
            if let Some(get_dpi) = func {
                let dpi = get_dpi(hwnd);
                if dpi >= 96 {
                    return (dpi as f32 / 96.0).clamp(1.0, 3.0);
                }
            }
        }
        let hdc = GetDC(hwnd);
        if hdc.is_invalid() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(hwnd, hdc);
        (dpi as f32 / 96.0).clamp(1.0, 3.0)
    }
}
