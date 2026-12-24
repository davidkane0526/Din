//! 标准边框与玻璃边框之间的切换。

use super::present::paint_standard;
use super::{
    hit_code, invalidate, key, mode_message, panel_subclass_proc, shift_mouse_y,
    shrink_size_height, sizing_border, DWMWA_BORDER_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, PANELS, PANEL_SUBCLASS_ID,
};
use din_ui_core::caption::{caption_height, hit_test_standard};
use std::mem::size_of;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_NCRENDERING_POLICY,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, GetMonitorInfoW, MonitorFromWindow, RedrawWindow,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME,
    RDW_INVALIDATE,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SHAppBarMessage, SetWindowSubclass, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP,
    ABM_GETAUTOHIDEBAREX, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed,
    PostMessageW, SendMessageW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HTCLIENT,
    SIZE_MAXIMIZED, SIZE_RESTORED, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, WM_GETMINMAXINFO, WM_MBUTTONDBLCLK, WM_MOUSEMOVE, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_SIZE, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WS_CAPTION,
    WS_EX_LAYERED,
};

/// 面板的窗口框架形态。两种自绘形态共用同一套标题栏外观与命中测试。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Frame {
    /// 刚创建，还是系统标题栏。
    #[default]
    System,
    /// 非分层窗口：边框、阴影、圆角由 DWM 负责，标题栏自绘在客户区顶部。
    Standard,
    /// 逐像素透明的分层窗口：整窗（含圆角与描边）自绘，供伴生玻璃从背后透出。
    Layered,
}

/// 设定面板的窗口形态，标题栏始终自绘。
///
/// `companion` 表示伴生玻璃已激活，面板要变成逐像素透明的分层窗口；否则保持标准窗口，
/// `translucent` 说明此时客户区是否带 Alpha（Mica / Aero）。
///
/// 实际的样式切换通过投递消息异步完成：调用方往往正持有面板状态的 `RefCell` 借用，
/// 同步改框架会立刻触发 `WM_SIZE` 等消息重入面板窗口过程。
pub(crate) fn set_panel_frame(hwnd: HWND, companion: bool, translucent: bool) {
    if hwnd.0.is_null() {
        return;
    }
    // 伴生玻璃是面板背后的另一个窗口，系统的打开/还原/最小化缩放动画只作用在面板本身：
    // 动画期间面板从小放大，玻璃却一开始就是完整尺寸，看起来就是"两层"。关掉面板的
    // DWM 过渡动画，让面板和玻璃同时出现、同时消失。
    unsafe {
        let disable: i32 = i32::from(companion);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&disable as *const i32).cast(),
            4,
        );
    }
    let want = if companion {
        Frame::Layered
    } else {
        Frame::Standard
    };
    let (need_post, first) = PANELS.with(|m| {
        let mut map = m.borrow_mut();
        let first = !map.contains_key(&key(hwnd));
        let st = map.entry(key(hwnd)).or_default();
        let changed = st.want != want;
        st.want = want;
        st.translucent = translucent;
        (changed && want != st.active, first)
    });
    if first {
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(panel_subclass_proc), PANEL_SUBCLASS_ID, 0);
        }
    }
    if need_post {
        unsafe {
            let _ = PostMessageW(hwnd, mode_message(), WPARAM(0), LPARAM(0));
        }
    }
}

/// 标准窗口模式特有的消息处理；返回 `None` 时走两种自绘形态共用的逻辑。
pub unsafe fn standard_frame_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    scale: f32,
) -> Option<LRESULT> {
    let res = match msg {
        WM_NCCALCSIZE => {
            // NCCALCSIZE_PARAMS 的第一个字段就是窗口矩形，两种 wParam 可以同样处理。
            let rc = lparam.0 as *mut RECT;
            let window_top = rc.as_ref()?.top;
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            let rc = rc.as_mut()?;
            // 最大化时窗口四周会超出屏幕一圈缩放边框，顶部要让回来。
            rc.top = window_top;
            if IsZoomed(hwnd).as_bool() {
                rc.top += sizing_border(hwnd);
                keep_autohide_taskbar_reachable(hwnd, rc);
            }
            res
        }
        WM_NCHITTEST => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            if res.0 != HTCLIENT as isize {
                return Some(res);
            }
            let mut origin = POINT::default();
            let mut cr = RECT::default();
            let _ = ClientToScreen(hwnd, &mut origin);
            let _ = GetClientRect(hwnd, &mut cr);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - origin.x;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - origin.y;
            hit_test_standard(x, y, cr.right, scale, IsZoomed(hwnd).as_bool())
                .map_or(res, |hit| LRESULT(hit_code(hit) as isize))
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_standard(hwnd, hdc, scale);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            let lparam = shrink_size_height(lparam, caption_height(scale));
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            invalidate(hwnd);
            res
        }
        WM_MOUSEMOVE..=WM_MBUTTONDBLCLK | WM_XBUTTONDOWN..=WM_XBUTTONDBLCLK => {
            let lparam = shift_mouse_y(lparam, caption_height(scale));
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCACTIVATE => {
            // 阴影与边框的激活状态由 DWM 更新，标题栏文字颜色由我们重画。
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            invalidate(hwnd);
            res
        }
        // 左右下边框由 DWM 画，最大化范围由系统算。
        WM_NCPAINT | WM_GETMINMAXINFO => DefSubclassProc(hwnd, msg, wparam, lparam),
        _ => return None,
    };
    Some(res)
}

/// 没有系统标题栏的最大化窗口会被当成全屏，自动隐藏的任务栏就唤不出来；在任务栏那一边让出一条缝。
pub unsafe fn keep_autohide_taskbar_reachable(hwnd: HWND, rc: &mut RECT) {
    const GAP: i32 = 2;
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    if SHAppBarMessage(ABM_GETSTATE, &mut abd) & ABS_AUTOHIDE as usize == 0 {
        return;
    }
    let Some(mi) = monitor_info(hwnd) else {
        return;
    };
    abd.rc = mi.rcMonitor;
    let mut on_edge = |edge: u32| {
        abd.uEdge = edge;
        SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut abd) != 0
    };
    if on_edge(ABE_BOTTOM) {
        rc.bottom -= GAP;
    } else if on_edge(ABE_TOP) {
        rc.top += GAP;
    } else if on_edge(ABE_LEFT) {
        rc.left += GAP;
    } else if on_edge(ABE_RIGHT) {
        rc.right -= GAP;
    }
}

/// 重新计算非客户区，并保证面板收到一次按当前内容高度换算的 `WM_SIZE`。
pub unsafe fn refresh_frame(hwnd: HWND) {
    let _ = SetWindowPos(
        hwnd,
        None,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
    let mut cr = RECT::default();
    if !IsIconic(hwnd).as_bool() && GetClientRect(hwnd, &mut cr).is_ok() {
        let size = (cr.right & 0xFFFF) as isize | ((cr.bottom & 0xFFFF) as isize) << 16;
        let kind = if IsZoomed(hwnd).as_bool() {
            SIZE_MAXIMIZED
        } else {
            SIZE_RESTORED
        };
        SendMessageW(hwnd, WM_SIZE, WPARAM(kind as usize), LPARAM(size));
    }
}

/// 把期望形态落地为窗口样式。
pub unsafe fn sync_mode(hwnd: HWND) {
    let state = PANELS.with(|m| m.borrow().get(&key(hwnd)).map(|st| (st.want, st.active)));
    match state {
        Some((Frame::Layered, Frame::System | Frame::Standard)) => enter_glass_mode(hwnd),
        Some((Frame::Standard, active)) if active != Frame::Standard => {
            enter_standard_mode(hwnd, active);
        }
        _ => {}
    }
}

/// 已最大化的窗口切换形态后重新贴合工作区；标准窗口的缩放边框要伸到工作区之外。
pub unsafe fn fit_maximized(hwnd: HWND, outset: i32) {
    if let Some(mi) = monitor_info(hwnd) {
        let rc = mi.rcWork;
        let _ = SetWindowPos(
            hwnd,
            None,
            rc.left - outset,
            rc.top - outset,
            rc.right - rc.left + outset * 2,
            rc.bottom - rc.top + outset * 2,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub unsafe fn monitor_info(hwnd: HWND) -> Option<MONITORINFO> {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi)
        .as_bool()
        .then_some(mi)
}

/// 分层模式下要拿掉 `WS_CAPTION`，原因有两个：
///
/// - 带标题栏样式的窗口最大化时，系统总会把窗口矩形向外扩一圈缩放边框（`WM_GETMINMAXINFO`
///   说了不算），而分层窗口没有隐形边框，标题栏顶部会被切掉；
/// - 带着它进出分层模式后，DWM 不再恢复非客户区渲染，切回标准窗口会露出旧式边框。
pub unsafe fn set_caption_style(hwnd: HWND, on: bool) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    let caption = WS_CAPTION.0 as isize;
    let next = if on {
        style | caption
    } else {
        style & !caption
    };
    SetWindowLongPtrW(hwnd, GWL_STYLE, next);
}

pub fn set_active_frame(hwnd: HWND, frame: Frame) {
    PANELS.with(|m| {
        if let Some(st) = m.borrow_mut().get_mut(&key(hwnd)) {
            st.active = frame;
            st.hover = None;
            st.pressed = None;
        }
    });
}

pub unsafe fn enter_glass_mode(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let zoomed = IsZoomed(hwnd).as_bool();

    // 以当前看得见的外框为新窗口矩形，切换后窗口不会多出一圈隐形边框的大小。
    // 窗口尚未显示时 DWM 扩展边框可能是未初始化的零矩形，此时沿用 CreateWindowExW 的初始尺寸。
    let mut bounds = RECT::default();
    let has_bounds = IsWindowVisible(hwnd).as_bool()
        && !zoomed
        && !IsIconic(hwnd).as_bool()
        && DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut bounds as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
        .is_ok()
        && bounds.right > bounds.left
        && bounds.bottom > bounds.top;

    set_active_frame(hwnd, Frame::Layered);

    set_caption_style(hwnd, false);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
    set_dwm_corner(hwnd, true);
    let flags = SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE;
    if zoomed {
        fit_maximized(hwnd, 0);
    }
    if has_bounds {
        let _ = SetWindowPos(
            hwnd,
            None,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            flags,
        );
    } else {
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_NOSIZE);
    }
    // 分层窗口在第一次 UpdateLayeredWindow 之前不可见，立即安排一次合成。
    invalidate(hwnd);
}

pub unsafe fn enter_standard_mode(hwnd: HWND, from: Frame) {
    set_active_frame(hwnd, Frame::Standard);
    if from == Frame::Layered {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
        set_caption_style(hwnd, true);
        set_dwm_corner(hwnd, false);
        // 分层模式的窗口矩形就是可见外框；标准窗口左右下各多一圈隐形边框，补回来，
        // 来回切换材质时看得见的大小才不会越切越小。
        let mut wr = RECT::default();
        if IsZoomed(hwnd).as_bool() {
            fit_maximized(hwnd, sizing_border(hwnd));
        } else if !IsIconic(hwnd).as_bool() && GetWindowRect(hwnd, &mut wr).is_ok() {
            let b = sizing_border(hwnd) - 1;
            let _ = SetWindowPos(
                hwnd,
                None,
                wr.left - b,
                wr.top,
                wr.right - wr.left + b * 2,
                wr.bottom - wr.top + b,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    refresh_frame(hwnd);
    let _ = RedrawWindow(
        hwnd,
        None,
        None,
        RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
    );
}

/// 自绘模式下关掉 DWM 的圆角裁剪与描边，外观完全由面板位图决定。
pub unsafe fn set_dwm_corner(hwnd: HWND, glass: bool) {
    let corner: u32 = if glass { 1 } else { 0 }; // DWMWCP_DONOTROUND / DWMWCP_DEFAULT
    let border: u32 = if glass { 0xFFFF_FFFE } else { 0xFFFF_FFFF }; // COLOR_NONE / DEFAULT
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        (&corner as *const u32).cast(),
        4,
    );
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&border as *const u32).cast(), 4);
    if !glass {
        // DKMaterial 挂载伴生玻璃时会关掉宿主的 DWM 非客户区渲染，带系统标题栏的窗口在
        // 解除挂载时它不会恢复；切回 Mica / 纯色等标准窗口前在这里恢复，否则阴影与标题栏消失。
        let policy: u32 = 0; // DWMNCRP_USEWINDOWSTYLE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&policy as *const u32).cast(),
            4,
        );
    }
}
