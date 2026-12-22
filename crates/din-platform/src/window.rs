use std::mem::size_of;

use din_core::PhysicalRect;
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetAncestor, GetClassNameW,
    GetLayeredWindowAttributes, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, WindowFromPoint, GA_ROOT, GWL_EXSTYLE, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    LWA_ALPHA, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// 窗口内单个可吸附元素；父节点下标总小于自身下标（广度优先写入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapElement {
    pub rect: PhysicalRect,
    /// 在所属 `SnapWindow::elements` 中的父节点下标；`None` 表示直接挂在顶层窗口下。
    pub parent: Option<usize>,
}

/// 按 Z 轴顺序保存的顶层窗口及其内部 UI 元素树。
#[derive(Debug, Clone)]
pub struct SnapWindow {
    pub hwnd: isize,
    pub bounds: PhysicalRect,
    pub elements: Vec<SnapElement>,
    /// 失去焦点就会消失的菜单 / 下拉列表，必须在蒙层抢占前台之前采完内部元素。
    pub is_popup: bool,
}

struct EnumState {
    current_pid: u32,
    bounds: PhysicalRect,
    windows: Vec<SnapWindow>,
}

/// 按 Z 轴从前到后枚举当前桌面上所有可见顶层窗口的精确可视区域。
pub fn enumerate_visible_windows(virtual_bounds: PhysicalRect) -> Vec<SnapWindow> {
    let mut state = EnumState {
        current_pid: unsafe { GetCurrentProcessId() },
        bounds: virtual_bounds,
        windows: Vec::with_capacity(32),
    };

    unsafe {
        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM(&mut state as *mut EnumState as isize),
        );
    }

    let mut windows = shell_panels(&state);
    windows.append(&mut state.windows);
    windows
}

/// 补齐 `EnumWindows` 不返回的系统面板：开始菜单、通知中心等位于更高的窗口带，
/// 打开时连任务栏也会一并移入该带，只能按类名查找。
fn shell_panels(listed: &EnumState) -> Vec<SnapWindow> {
    let mut found = EnumState {
        current_pid: listed.current_pid,
        bounds: listed.bounds,
        windows: Vec::new(),
    };
    for class in [w!("Windows.UI.Core.CoreWindow"), w!("Shell_TrayWnd")] {
        let mut prev = HWND::default();
        while let Ok(hwnd) = unsafe { FindWindowExW(None, prev, class, None) } {
            if hwnd.0.is_null() {
                break;
            }
            prev = hwnd;
            if !listed.windows.iter().any(|w| w.hwnd == hwnd.0 as isize) {
                let _ = unsafe {
                    enum_window_proc(hwnd, LPARAM(&mut found as *mut EnumState as isize))
                };
            }
        }
    }
    // 按类名查找拿不到可靠的前后顺序，且搜索面板会以透明窗口叠在开始菜单上，
    // 因此只保留中心点确实由自己接收鼠标的面板。
    found.windows.retain(|w| {
        let center = POINT {
            x: w.bounds.x + w.bounds.width as i32 / 2,
            y: w.bounds.y + w.bounds.height as i32 / 2,
        };
        let hit = unsafe { GetAncestor(WindowFromPoint(center), GA_ROOT) };
        hit.0 as isize == w.hwnd
    });
    // 开始菜单、通知中心失焦即收起；任务栏常驻，不能让首帧为它等待。
    let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.map_or(0, |h| h.0 as isize);
    for w in &mut found.windows {
        w.is_popup = w.hwnd != taskbar;
    }
    found.windows
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = unsafe { &mut *(lparam.0 as *mut EnumState) };

    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return BOOL(1);
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == state.current_pid {
        return BOOL(1);
    }

    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if (ex_style & WS_EX_TRANSPARENT.0) != 0 {
        return BOOL(1);
    }

    // 过滤完全透明的隐形分层窗口（如系统/显卡覆盖层），避免遮挡下方真实窗口。
    if (ex_style & WS_EX_LAYERED.0) != 0 {
        let mut alpha = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)) }
            .is_ok()
            && (flags.0 & LWA_ALPHA.0) != 0
            && alpha == 0
        {
            return BOOL(1);
        }
    }

    // 过滤 Win10/11 处于隐藏态或非当前虚拟桌面的 UWP 窗口。
    let mut cloaked = 0u32;
    let cloaked_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            size_of::<u32>() as u32,
        )
    }
    .is_ok();
    if cloaked_ok && cloaked != 0 {
        return BOOL(1);
    }

    // 跳过桌面背景容器，避免空桌面区域误吸附。
    let mut class_buf = [0u16; 64];
    let class_len = unsafe { GetClassNameW(hwnd, &mut class_buf) }.max(0) as usize;
    let class_name = String::from_utf16_lossy(&class_buf[..class_len]);
    if matches!(class_name.as_str(), "Progman" | "WorkerW") {
        return BOOL(1);
    }

    // 优先使用 DWM 扩展边框以剔除 Win10/11 的隐形阴影外框。
    let mut rect = RECT::default();
    let dwm_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            size_of::<RECT>() as u32,
        )
    }
    .is_ok();
    if !dwm_ok && unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return BOOL(1);
    }

    // 菜单、任务栏、浮动面板都是工具窗口，开始菜单等系统面板是 CoreWindow，均应可吸附；
    // 但同类窗口里也有铺满整屏的隐形覆盖层，会挡住下方所有真实窗口，只按尺寸剔除这一种。
    let shell_like =
        (ex_style & WS_EX_TOOLWINDOW.0) != 0 || class_name == "Windows.UI.Core.CoreWindow";
    if shell_like && covers_monitor(hwnd, &rect) {
        return BOOL(1);
    }

    let left = rect.left.max(state.bounds.x);
    let top = rect.top.max(state.bounds.y);
    let right = rect.right.min(state.bounds.right());
    let bottom = rect.bottom.min(state.bounds.bottom());
    let width = right - left;
    let height = bottom - top;

    if width >= 16 && height >= 16 {
        state.windows.push(SnapWindow {
            hwnd: hwnd.0 as isize,
            bounds: PhysicalRect::new(left, top, width as u32, height as u32),
            elements: Vec::new(),
            is_popup: is_transient_popup(&class_name, ex_style),
        });
    }

    BOOL(1)
}

/// 判断窗口是否铺满其所在显示器。
fn covers_monitor(hwnd: HWND, rect: &RECT) -> bool {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool();
    let m = info.rcMonitor;
    ok && rect.left <= m.left
        && rect.top <= m.top
        && rect.right >= m.right
        && rect.bottom >= m.bottom
}

/// 识别失焦即销毁的弹出窗口：系统菜单、下拉列表、WinUI 弹层，以及 Chromium 自绘菜单。
fn is_transient_popup(class_name: &str, ex_style: u32) -> bool {
    matches!(
        class_name,
        "#32768" | "ComboLBox" | "Xaml_WindowedPopupClass"
    ) || (class_name.starts_with("Chrome_WidgetWin_") && (ex_style & WS_EX_TOOLWINDOW.0) != 0)
}
