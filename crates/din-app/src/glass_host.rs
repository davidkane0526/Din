//! 面板窗口作为 DKMaterial 伴生材质"透明叠加层"的 Win32 宿主实现。
//!
//! DKMaterial 的 `CompositionGlass` / `OpticalGlass` 后端把材质画在一个 Z 序紧贴在宿主窗口
//! 后面的伴生窗口里（`DKMaterial.BackdropHost`），并且**按宿主整个窗口矩形**铺设玻璃。
//! 想让材质真正透出来，宿主必须同时满足：
//!
//! 1. 逐像素透明：普通窗口（以及只调了 `SetLayeredWindowAttributes` 的分层窗口）会忽略
//!    GDI 位图里的 Alpha，面板按"预乘颜色画在黑底上"整块不透明地盖住材质。这里改用
//!    `UpdateLayeredWindow(ULW_ALPHA)` 直接提交预乘 BGRA，DWM 才会按像素 Alpha 合成；
//! 2. 窗口矩形就是可见矩形：标准窗口四周有隐形缩放边框，系统标题栏也不是面板自己画的，
//!    玻璃会溢出到外框之外、标题栏又盖在玻璃上。这里去掉系统边框，把标题栏画进窗口顶部的
//!    非客户区（客户区坐标保持不变，面板的鼠标、布局、子控件定位代码都不需要改），
//!    并自行处理拖动、缩放与最小化/最大化/关闭。
//!
//! `UpdateLayeredWindow` 窗口不会把子窗口画上屏，系统 `EDIT` 等子控件在合成时通过
//! `WM_PRINT` 截取到面板位图里，光标按系统闪烁频率补画。
//!
//! 面板只需要额外响应 `WM_PRINTCLIENT`：把平时 `WM_PAINT` 画的内容画进给定 DC。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::size_of;
use std::ptr::null_mut;

use din_core::{PhysicalRect, Rgba};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_NCRENDERING_POLICY, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EndPaint, GetDIBits, GetMonitorInfoW, GetObjectW, GetTextMetricsW, InvalidateRect,
    MonitorFromWindow, RedrawWindow, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HFONT, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME,
    RDW_INVALIDATE, TEXTMETRICW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCaretBlinkTime, GetCaretPos, GetClientRect, GetForegroundWindow, GetIconInfo,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic,
    IsWindowVisible, IsZoomed, KillTimer, PostMessageW, RegisterWindowMessageW, SendMessageW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, UpdateLayeredWindow, GA_ROOT, GWL_EXSTYLE, GW_CHILD,
    GW_HWNDNEXT, HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLOSE, HTLEFT,
    HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, ICONINFO, ICON_SMALL,
    ICON_SMALL2, MINMAXINFO, NCCALCSIZE_PARAMS, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, ULW_ALPHA, WM_ACTIVATE,
    WM_CHAR, WM_CLEAR, WM_CUT, WM_GETFONT, WM_GETICON, WM_GETMINMAXINFO, WM_HSCROLL, WM_IME_CHAR,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCPAINT, WM_PAINT, WM_PASTE, WM_PRINT,
    WM_PRINTCLIENT, WM_SETFOCUS, WM_SETICON, WM_SETTEXT, WM_SHOWWINDOW, WM_SIZE, WM_SYSCOMMAND,
    WM_TIMER, WM_UNDO, WM_VSCROLL, WS_EX_LAYERED,
};

use crate::floating_ui::window_scale_factor;
use crate::material_host::active_palette;
use crate::render::Surface;
use crate::text::{FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::UiPalette;

const PANEL_SUBCLASS_ID: usize = 0x4449_4E50; // "DINP"
const CHILD_SUBCLASS_ID: usize = 0x4449_4E47; // "DING"
const CARET_TIMER_ID: usize = 0x4449_4E43; // "DINC"

// EDIT 控件消息：EM_SETSEL / EM_SCROLL / EM_LINESCROLL / EM_SCROLLCARET / EM_REPLACESEL。
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLL: u32 = 0x00B5;
const EM_LINESCROLL: u32 = 0x00B6;
const EM_SCROLLCARET: u32 = 0x00B7;
const EM_REPLACESEL: u32 = 0x00C2;

// WM_PRINT 标志。
const PRF_CHECKVISIBLE: isize = 0x0001;
const PRF_NONCLIENT: isize = 0x0002;
const PRF_CLIENT: isize = 0x0004;
const PRF_ERASEBKGND: isize = 0x0008;
const PRF_CHILDREN: isize = 0x0010;

const DWMWA_TRANSITIONS_FORCEDISABLED: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(3);
const DWMWA_WINDOW_CORNER_PREFERENCE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(33);
const DWMWA_BORDER_COLOR: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(34);

/// 标题栏高度（DIP）。
const CAPTION_H_DIP: f32 = 36.0;
/// 标题栏按钮宽度（DIP），与 Win11 系统按钮一致。
const CAPTION_BTN_W_DIP: f32 = 46.0;
/// 可拖拽缩放的边缘宽度（DIP）。
const RESIZE_BORDER_DIP: f32 = 6.0;
/// 窗口圆角半径（DIP），与 DKMaterial 面板玻璃的圆角一致。
pub(crate) const PANEL_CORNER_DIP: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

impl CaptionButton {
    const ALL: [Self; 3] = [Self::Minimize, Self::Maximize, Self::Close];

    const fn hit_code(self) -> u32 {
        match self {
            Self::Minimize => HTMINBUTTON,
            Self::Maximize => HTMAXBUTTON,
            Self::Close => HTCLOSE,
        }
    }

    fn from_hit(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.hit_code() == code)
    }
}

#[derive(Default)]
struct PanelState {
    /// 期望状态：伴生材质激活时为 true。
    want: bool,
    /// 首帧不透明呈现：伴生材质还没合成上屏时标题栏先用不透明底色。
    first_frame_opaque: bool,
    /// 当前是否已切换成无边框逐像素透明窗口。
    active: bool,
    hover: Option<CaptionButton>,
    pressed: Option<CaptionButton>,
    nc_tracking: bool,
}

thread_local! {
    static PANELS: RefCell<HashMap<isize, PanelState>> = RefCell::new(HashMap::new());
    static CHROME_FONTS: RefCell<HashMap<u32, FontSet>> = RefCell::new(HashMap::new());
    static CARET_VISIBLE: Cell<bool> = const { Cell::new(true) };
    /// 正在合成时子控件收到 WM_PRINT 引发的任何重绘通知都不能再触发合成。
    static IN_PRESENT: Cell<bool> = const { Cell::new(false) };
}

fn mode_message() -> u32 {
    use std::sync::OnceLock;
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("Din.GlassPanelMode")) })
}

fn key(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

/// 面板当前是否处于"无边框逐像素透明"模式。
pub(crate) fn is_glass_panel(hwnd: HWND) -> bool {
    PANELS.with(|m| m.borrow().get(&key(hwnd)).is_some_and(|s| s.active))
}

/// 打开或关闭面板的伴生材质宿主模式。
///
/// 实际的样式切换通过投递消息异步完成：调用方往往正持有面板状态的 `RefCell` 借用，
/// 同步改框架会立刻触发 `WM_SIZE` 等消息重入面板窗口过程。
pub(crate) fn set_glass_panel(hwnd: HWND, enable: bool) {
    if hwnd.0.is_null() {
        return;
    }
    // 伴生玻璃是面板背后的另一个窗口，系统的打开/还原/最小化缩放动画只作用在面板本身：
    // 动画期间面板从小放大，玻璃却一开始就是完整尺寸，看起来就是"两层"。关掉面板的
    // DWM 过渡动画，让面板和玻璃同时出现、同时消失。
    unsafe {
        let disable: i32 = i32::from(enable);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&disable as *const i32).cast(),
            4,
        );
    }
    let need_post = PANELS.with(|m| {
        let mut map = m.borrow_mut();
        match map.get_mut(&key(hwnd)) {
            Some(st) => {
                let changed = st.want != enable;
                st.want = enable;
                changed && st.want != st.active
            }
            None if enable => {
                map.insert(
                    key(hwnd),
                    PanelState {
                        want: true,
                        ..Default::default()
                    },
                );
                unsafe {
                    let _ =
                        SetWindowSubclass(hwnd, Some(panel_subclass_proc), PANEL_SUBCLASS_ID, 0);
                }
                true
            }
            None => false,
        }
    });
    if need_post {
        unsafe {
            let _ = PostMessageW(hwnd, mode_message(), WPARAM(0), LPARAM(0));
        }
    }
}

/// 立即落地面板的伴生材质模式，并在窗口显示之前提交一次完整画面。
///
/// 面板首次打开时调用：先隐藏创建、设好状态与材质，再调用本函数，最后显示。这样窗口一出现
/// 就是最终样子，不会先闪一下系统标题栏或空白的分层窗口。调用方不能持有面板状态的借用。
pub(crate) fn prepare_for_show(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        sync_mode(hwnd);
        if is_glass_panel(hwnd) {
            present(hwnd, window_scale_factor(hwnd));
        }
    }
}

/// 设置面板首帧是否不透明呈现（伴生材质首帧合成完成前使用）。
pub(crate) fn set_first_frame_opaque(hwnd: HWND, opaque: bool) {
    if hwnd.0.is_null() {
        return;
    }
    PANELS.with(|m| {
        let mut map = m.borrow_mut();
        map.entry(key(hwnd)).or_default().first_frame_opaque = opaque;
    });
}

/// 窗口已显示后立即同步提交一帧分层画面，避免首次 `ShowWindow` 后分层表面停留在透明空帧。
pub(crate) fn present_now(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        sync_mode(hwnd);
        if is_glass_panel(hwnd) {
            present(hwnd, window_scale_factor(hwnd));
        }
    }
}

fn caption_height(scale: f32) -> i32 {
    (CAPTION_H_DIP * scale).round() as i32
}

/// 标题栏按钮在窗口坐标中的矩形（从右到左：关闭、最大化、最小化）。
fn caption_button_rect(btn: CaptionButton, window_w: i32, scale: f32) -> PhysicalRect {
    let bw = (CAPTION_BTN_W_DIP * scale).round() as i32;
    let h = caption_height(scale);
    let index_from_right = match btn {
        CaptionButton::Close => 1,
        CaptionButton::Maximize => 2,
        CaptionButton::Minimize => 3,
    };
    PhysicalRect::new(window_w - bw * index_from_right, 0, bw as u32, h as u32)
}

fn rect_contains(r: PhysicalRect, x: i32, y: i32) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.width as i32 && y < r.y + r.height as i32
}

/// 纯几何命中测试（窗口坐标）。返回 `None` 表示落在客户区，交给默认处理。
fn hit_test_frame(x: i32, y: i32, w: i32, h: i32, scale: f32, zoomed: bool) -> Option<u32> {
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    if !zoomed {
        let b = (RESIZE_BORDER_DIP * scale).round().max(2.0) as i32;
        let corner = b * 2;
        let left = x < b;
        let right = x >= w - b;
        let top = y < b;
        let bottom = y >= h - b;
        let near_left = x < corner;
        let near_right = x >= w - corner;
        let near_top = y < corner;
        let near_bottom = y >= h - corner;
        if (top && near_left) || (left && near_top) {
            return Some(HTTOPLEFT);
        }
        if (top && near_right) || (right && near_top) {
            return Some(HTTOPRIGHT);
        }
        if (bottom && near_left) || (left && near_bottom) {
            return Some(HTBOTTOMLEFT);
        }
        if (bottom && near_right) || (right && near_bottom) {
            return Some(HTBOTTOMRIGHT);
        }
        if left {
            return Some(HTLEFT);
        }
        if right {
            return Some(HTRIGHT);
        }
        if top {
            return Some(HTTOP);
        }
        if bottom {
            return Some(HTBOTTOM);
        }
    }
    if y < caption_height(scale) {
        for btn in CaptionButton::ALL {
            if rect_contains(caption_button_rect(btn, w, scale), x, y) {
                return Some(btn.hit_code());
            }
        }
        return Some(HTCAPTION);
    }
    None
}

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe extern "system" fn panel_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        PANELS.with(|m| m.borrow_mut().remove(&key(hwnd)));
        let _ = RemoveWindowSubclass(hwnd, Some(panel_subclass_proc), PANEL_SUBCLASS_ID);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    if msg == mode_message() {
        sync_mode(hwnd);
        return LRESULT(0);
    }
    if !is_glass_panel(hwnd) {
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }

    let scale = window_scale_factor(hwnd);
    match msg {
        WM_NCCALCSIZE => {
            // 窗口矩形 = 可见矩形：左右下不留系统边框，顶部留出自绘标题栏；客户区坐标不变。
            let cap = caption_height(scale);
            if wparam.0 != 0 {
                if let Some(p) = (lparam.0 as *mut NCCALCSIZE_PARAMS).as_mut() {
                    p.rgrc[0].top += cap;
                }
            } else if let Some(rc) = (lparam.0 as *mut RECT).as_mut() {
                rc.top += cap;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                let hit = hit_test_frame(
                    sx - wr.left,
                    sy - wr.top,
                    wr.right - wr.left,
                    wr.bottom - wr.top,
                    scale,
                    IsZoomed(hwnd).as_bool(),
                );
                if let Some(code) = hit {
                    return LRESULT(code as isize);
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSEMOVE => {
            let hover = CaptionButton::from_hit(wparam.0 as u32);
            let changed = PANELS.with(|m| {
                let mut map = m.borrow_mut();
                let Some(st) = map.get_mut(&key(hwnd)) else {
                    return false;
                };
                if !st.nc_tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    st.nc_tracking = true;
                }
                let changed = st.hover != hover;
                st.hover = hover;
                changed
            });
            if changed {
                invalidate(hwnd);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE => {
            PANELS.with(|m| {
                if let Some(st) = m.borrow_mut().get_mut(&key(hwnd)) {
                    st.nc_tracking = false;
                    st.hover = None;
                    st.pressed = None;
                }
            });
            invalidate(hwnd);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK
            if CaptionButton::from_hit(wparam.0 as u32).is_some() =>
        {
            let btn = CaptionButton::from_hit(wparam.0 as u32);
            PANELS.with(|m| {
                if let Some(st) = m.borrow_mut().get_mut(&key(hwnd)) {
                    st.pressed = btn;
                    st.hover = btn;
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_NCLBUTTONUP => {
            let released = CaptionButton::from_hit(wparam.0 as u32);
            let pressed = PANELS.with(|m| {
                m.borrow_mut()
                    .get_mut(&key(hwnd))
                    .and_then(|st| st.pressed.take())
            });
            if let Some(btn) = released {
                if pressed == Some(btn) {
                    let cmd = match btn {
                        CaptionButton::Minimize => SC_MINIMIZE,
                        CaptionButton::Maximize if IsZoomed(hwnd).as_bool() => SC_RESTORE,
                        CaptionButton::Maximize => SC_MAXIMIZE,
                        CaptionButton::Close => SC_CLOSE,
                    };
                    let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            if pressed.is_some() {
                invalidate(hwnd);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_GETMINMAXINFO => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            // 去掉系统边框后，最大化要铺满所在显示器的工作区，不压任务栏也不溢出屏幕。
            if let Some(mmi) = (lparam.0 as *mut MINMAXINFO).as_mut() {
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                    mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                    mmi.ptMaxSize.x = mi.rcWork.right - mi.rcWork.left;
                    mmi.ptMaxSize.y = mi.rcWork.bottom - mi.rcWork.top;
                }
            }
            res
        }
        WM_NCPAINT => LRESULT(0),
        WM_NCACTIVATE => {
            // lParam = -1：不让系统去画（已经不存在的）经典标题栏。
            let res = DefSubclassProc(hwnd, msg, wparam, LPARAM(-1));
            invalidate(hwnd);
            res
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            present(hwnd, scale);
            LRESULT(0)
        }
        WM_SETTEXT | WM_SETICON | WM_ACTIVATE | WM_SIZE | WM_SHOWWINDOW => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            invalidate(hwnd);
            res
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

/// 把期望模式落地为窗口样式。
unsafe fn sync_mode(hwnd: HWND) {
    let state = PANELS.with(|m| m.borrow().get(&key(hwnd)).map(|st| (st.want, st.active)));
    match state {
        Some((true, false)) => enter_glass_mode(hwnd),
        Some((false, active)) => {
            if active {
                leave_glass_mode(hwnd);
            }
            PANELS.with(|m| m.borrow_mut().remove(&key(hwnd)));
            let _ = RemoveWindowSubclass(hwnd, Some(panel_subclass_proc), PANEL_SUBCLASS_ID);
        }
        _ => {}
    }
}

unsafe fn enter_glass_mode(hwnd: HWND) {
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

    PANELS.with(|m| {
        if let Some(st) = m.borrow_mut().get_mut(&key(hwnd)) {
            st.active = true;
            st.hover = None;
            st.pressed = None;
        }
    });

    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
    set_dwm_corner(hwnd, true);
    let flags = SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE;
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

unsafe fn leave_glass_mode(hwnd: HWND) {
    PANELS.with(|m| {
        if let Some(st) = m.borrow_mut().get_mut(&key(hwnd)) {
            st.active = false;
        }
    });
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
    set_dwm_corner(hwnd, false);
    let _ = SetWindowPos(
        hwnd,
        None,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
    let _ = RedrawWindow(
        hwnd,
        None,
        None,
        RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
    );
}

/// 自绘模式下关掉 DWM 的圆角裁剪与描边，外观完全由面板位图决定。
unsafe fn set_dwm_corner(hwnd: HWND, glass: bool) {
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

/// 32 位自顶向下 DIB 及其内存 DC。
struct DibCanvas {
    dc: HDC,
    bitmap: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibCanvas {
    unsafe fn new(width: i32, height: i32) -> Option<Self> {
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

    fn pixels(&mut self) -> &mut [u8] {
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

fn dib_info(width: i32, height: i32) -> BITMAPINFO {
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
struct Pixels<'a> {
    data: &'a [u8],
    width: i32,
    height: i32,
}

/// 把 `src` 拷到 `dst`（`dw`×`dh`）的 (`dx`,`dy`)，并裁剪到 `clip`（dst 坐标，左上右下）。
fn copy_into(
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
fn round_corners(px: &mut [u8], w: i32, h: i32, radius: i32) {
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

/// 合成整窗位图（自绘标题栏 + 面板客户区 + 子控件截图）并用 `UpdateLayeredWindow` 提交。
unsafe fn present(hwnd: HWND, scale: f32) {
    if IsIconic(hwnd).as_bool() || IN_PRESENT.with(Cell::get) {
        return;
    }
    IN_PRESENT.with(|f| f.set(true));
    present_inner(hwnd, scale);
    IN_PRESENT.with(|f| f.set(false));
}

unsafe fn present_inner(hwnd: HWND, scale: f32) {
    let mut wr = RECT::default();
    let mut cr = RECT::default();
    if GetWindowRect(hwnd, &mut wr).is_err() || GetClientRect(hwnd, &mut cr).is_err() {
        return;
    }
    let ww = wr.right - wr.left;
    let wh = wr.bottom - wr.top;
    let mut origin = POINT::default();
    let _ = ClientToScreen(hwnd, &mut origin);
    let cx = origin.x - wr.left;
    let cy = origin.y - wr.top;
    let cw = cr.right - cr.left;
    let ch = cr.bottom - cr.top;

    let Some(mut win) = DibCanvas::new(ww, wh) else {
        return;
    };
    let first_frame_opaque = PANELS.with(|m| {
        m.borrow()
            .get(&key(hwnd))
            .is_some_and(|st| st.first_frame_opaque)
    });
    let palette = active_palette(!first_frame_opaque);
    let zoomed = IsZoomed(hwnd).as_bool();
    let active = GetForegroundWindow() == hwnd;

    // 1) 面板客户区：让面板把平时 WM_PAINT 的内容画进离屏 DC。
    if let Some(mut client) = DibCanvas::new(cw, ch) {
        SendMessageW(
            hwnd,
            WM_PRINTCLIENT,
            WPARAM(client.dc.0 as usize),
            LPARAM(PRF_CLIENT),
        );
        let src = Pixels {
            data: client.pixels(),
            width: cw,
            height: ch,
        };
        copy_into(win.pixels(), ww, wh, &src, (cx, cy), (0, 0, ww, wh), false);
    }

    // 2) 子控件（EDIT 等）：WM_PRINT 截图后不透明地贴回，并补画光标。
    let clip = (cx, cy, cx + cw, cy + ch);
    let mut child = GetWindow(hwnd, GW_CHILD).unwrap_or_default();
    while !child.0.is_null() {
        if IsWindowVisible(child).as_bool() {
            compose_child(
                &mut win,
                (wr.left, wr.top),
                child,
                clip,
                palette.edit_fg_colorref,
            );
        }
        child = GetWindow(child, GW_HWNDNEXT).unwrap_or_default();
    }

    // 3) 自绘标题栏。
    let cap = caption_height(scale).min(wh);
    let (hover, pressed) = PANELS.with(|m| {
        m.borrow()
            .get(&key(hwnd))
            .map_or((None, None), |st| (st.hover, st.pressed))
    });
    let title_run = {
        let mut surface = Surface::new_premultiplied(ww as usize, wh as usize, win.pixels());
        surface.fill_rect(0, 0, ww, cap, palette.header_bg);
        surface.fill_rect(0, cap - 1, ww, 1, palette.divider);
        for btn in CaptionButton::ALL {
            let r = caption_button_rect(btn, ww, scale);
            let is_hover = hover == Some(btn);
            let is_pressed = is_hover && pressed == Some(btn);
            let (bg, fg) = caption_button_colors(btn, is_hover, is_pressed, active, &palette);
            if let Some(bg) = bg {
                surface.fill_rect(r.x, r.y, r.width as i32, r.height as i32, bg);
            }
            draw_caption_glyph(&mut surface, btn, r, scale, zoomed, fg);
        }
        let icon_size = (16.0 * scale).round() as i32;
        let pad = (12.0 * scale).round() as i32;
        let icon_drawn =
            draw_window_icon(&mut surface, hwnd, (pad, (cap - icon_size) / 2), icon_size);
        let text_x = if icon_drawn {
            pad + icon_size + (8.0 * scale).round() as i32
        } else {
            pad
        };
        let buttons_left = caption_button_rect(CaptionButton::Minimize, ww, scale).x;
        TextRun {
            x: text_x,
            y: 0,
            width: (buttons_left - text_x - pad).max(0),
            height: cap,
            text: window_title(hwnd),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: if active {
                palette.text_primary
            } else {
                palette.text_muted
            },
        }
    };

    // 4) 圆角与描边（最大化时贴边，不做圆角）。
    let radius = if zoomed {
        0
    } else {
        (PANEL_CORNER_DIP * scale).round() as i32
    };
    round_corners(win.pixels(), ww, wh, radius);
    if radius > 0 {
        let mut surface = Surface::new_premultiplied(ww as usize, wh as usize, win.pixels());
        surface.stroke_rounded_rect(
            PhysicalRect::new(0, 0, ww as u32, wh as u32),
            radius as f32,
            1.0,
            palette.border,
        );
    }

    // 5) 标题文字最后画，按预乘灰度抗锯齿写进位图。
    let font_key = (scale * 100.0).round() as u32;
    CHROME_FONTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let fonts = cache.entry(font_key).or_insert_with(|| FontSet::new(scale));
        fonts.draw_runs_premultiplied(win.dc, std::slice::from_ref(&title_run));
    });
    crate::ui_snapshot::dump(hwnd, ww, wh, win.pixels(), true);

    let pt_dst = POINT {
        x: wr.left,
        y: wr.top,
    };
    let size = SIZE { cx: ww, cy: wh };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        Some(&pt_dst),
        Some(&size),
        win.dc,
        Some(&pt_src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

fn caption_button_colors(
    btn: CaptionButton,
    hover: bool,
    pressed: bool,
    active: bool,
    palette: &UiPalette,
) -> (Option<Rgba>, Rgba) {
    let idle_fg = if active {
        palette.text_primary
    } else {
        palette.text_muted
    };
    if btn == CaptionButton::Close && hover {
        let bg = if pressed {
            Rgba::new(0xA3, 0x2A, 0x1E, 0xFF)
        } else {
            Rgba::new(0xC4, 0x2B, 0x1C, 0xFF)
        };
        return (Some(bg), Rgba::new(0xFF, 0xFF, 0xFF, 0xFF));
    }
    if pressed {
        return (Some(palette.active_bg), idle_fg);
    }
    if hover {
        return (Some(palette.hover), idle_fg);
    }
    (None, idle_fg)
}

fn draw_caption_glyph(
    surface: &mut Surface<'_>,
    btn: CaptionButton,
    r: PhysicalRect,
    scale: f32,
    zoomed: bool,
    color: Rgba,
) {
    let cx = (r.x as f32 + r.width as f32 / 2.0).round();
    let cy = (r.y as f32 + r.height as f32 / 2.0).round();
    let half = (5.0 * scale).round();
    let stroke = scale.max(1.0);
    match btn {
        CaptionButton::Minimize => {
            surface.draw_line_aa(cx - half, cy, cx + half, cy, stroke, color);
        }
        CaptionButton::Maximize => {
            let s = (half * 2.0) as i32;
            let x = (cx - half) as i32;
            let y = (cy - half) as i32;
            if zoomed {
                // 还原图标：后方方框只露出上、右两条边，前方是完整方框。
                let off = (2.0 * scale).round() as i32;
                let front = s - off;
                let (x0, y0, x1) = ((x + off) as f32, y as f32, (x + s) as f32);
                surface.draw_line_aa(x0, y0, x1, y0, stroke, color);
                surface.draw_line_aa(x1, y0, x1, (y + front) as f32, stroke, color);
                surface.stroke_rounded_rect(
                    PhysicalRect::new(x, y + off, front as u32, front as u32),
                    1.0,
                    stroke,
                    color,
                );
            } else {
                surface.stroke_rounded_rect(
                    PhysicalRect::new(x, y, s as u32, s as u32),
                    1.0,
                    stroke,
                    color,
                );
            }
        }
        CaptionButton::Close => {
            surface.draw_line_aa(cx - half, cy - half, cx + half, cy + half, stroke, color);
            surface.draw_line_aa(cx - half, cy + half, cx + half, cy - half, stroke, color);
        }
    }
}

unsafe fn window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd).max(0) as usize;
    if len == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len + 1];
    let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
    String::from_utf16_lossy(&buf[..n.min(len)])
}

/// 把窗口小图标（32 位带 Alpha）画到标题栏。成功返回 true。
unsafe fn draw_window_icon(
    surface: &mut Surface<'_>,
    hwnd: HWND,
    at: (i32, i32),
    size: i32,
) -> bool {
    let get =
        |kind: u32| HICON(SendMessageW(hwnd, WM_GETICON, WPARAM(kind as usize), LPARAM(0)).0 as _);
    let mut icon = get(ICON_SMALL2);
    if icon.is_invalid() {
        icon = get(ICON_SMALL);
    }
    if icon.is_invalid() {
        return false;
    }
    let mut info = ICONINFO::default();
    if GetIconInfo(icon, &mut info).is_err() {
        return false;
    }
    let mut drawn = false;
    if !info.hbmColor.is_invalid() {
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            info.hbmColor,
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        );
        if got > 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
            let (iw, ih) = (bm.bmWidth, bm.bmHeight);
            let mut bmi = dib_info(iw, ih);
            let mut px = vec![0u8; (iw as usize) * (ih as usize) * 4];
            let dc = CreateCompatibleDC(None);
            if !dc.is_invalid() {
                let rows = GetDIBits(
                    dc,
                    info.hbmColor,
                    0,
                    ih as u32,
                    Some(px.as_mut_ptr().cast()),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                let _ = DeleteDC(dc);
                if rows == ih && px.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
                    let src = Pixels {
                        data: &px,
                        width: iw,
                        height: ih,
                    };
                    blit_icon_scaled(surface, &src, at, size);
                    drawn = true;
                }
            }
        }
    }
    if !info.hbmColor.is_invalid() {
        let _ = DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(info.hbmMask);
    }
    drawn
}

/// 最近邻缩放（系统小图标通常就是 1:1）并按直通 Alpha 混合。
fn blit_icon_scaled(surface: &mut Surface<'_>, src: &Pixels<'_>, at: (i32, i32), size: i32) {
    for dy in 0..size {
        let sy = (((dy as f32 + 0.5) * src.height as f32 / size as f32) as i32).min(src.height - 1);
        for dx in 0..size {
            let sx =
                (((dx as f32 + 0.5) * src.width as f32 / size as f32) as i32).min(src.width - 1);
            let i = ((sy * src.width + sx) * 4) as usize;
            let a = src.data[i + 3];
            if a == 0 {
                continue;
            }
            let c = Rgba::new(src.data[i + 2], src.data[i + 1], src.data[i], a);
            surface.blend_pixel(at.0 + dx, at.1 + dy, c, 1.0);
        }
    }
}

/// 截取一个子控件并不透明地贴进整窗位图；焦点在其上时补画光标。
unsafe fn compose_child(
    win: &mut DibCanvas,
    win_origin: (i32, i32),
    child: HWND,
    clip: (i32, i32, i32, i32),
    caret_colorref: u32,
) {
    let mut cr = RECT::default();
    if GetWindowRect(child, &mut cr).is_err() {
        return;
    }
    let w = cr.right - cr.left;
    let h = cr.bottom - cr.top;
    let Some(mut canvas) = DibCanvas::new(w, h) else {
        return;
    };
    SendMessageW(
        child,
        WM_PRINT,
        WPARAM(canvas.dc.0 as usize),
        LPARAM(PRF_CHECKVISIBLE | PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN),
    );

    if GetFocus() == child && CARET_VISIBLE.with(Cell::get) {
        let mut caret = POINT::default();
        if GetCaretPos(&mut caret).is_ok() {
            let mut client_origin = POINT::default();
            let _ = ClientToScreen(child, &mut client_origin);
            let ox = client_origin.x - cr.left + caret.x;
            let oy = client_origin.y - cr.top + caret.y;
            let caret_h = child_font_height(child).max(8);
            let caret_w = window_scale_factor(child).round().max(1.0) as i32;
            // COLORREF 是 0x00BBGGRR，位图是 BGRA。
            let color = [
                ((caret_colorref >> 16) & 0xFF) as u8,
                ((caret_colorref >> 8) & 0xFF) as u8,
                (caret_colorref & 0xFF) as u8,
                0xFF,
            ];
            let px = canvas.pixels();
            for yy in oy.max(0)..(oy + caret_h).min(h) {
                for xx in ox.max(0)..(ox + caret_w).min(w) {
                    let i = ((yy * w + xx) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&color);
                }
            }
        }
    }

    let (ww, wh) = (win.width, win.height);
    let src = Pixels {
        data: canvas.pixels(),
        width: w,
        height: h,
    };
    copy_into(
        win.pixels(),
        ww,
        wh,
        &src,
        (cr.left - win_origin.0, cr.top - win_origin.1),
        clip,
        true,
    );
}

unsafe fn child_font_height(child: HWND) -> i32 {
    let font = HFONT(SendMessageW(child, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _);
    let dc = CreateCompatibleDC(None);
    if dc.is_invalid() {
        return 16;
    }
    let prev = (!font.is_invalid()).then(|| SelectObject(dc, font));
    let mut tm = TEXTMETRICW::default();
    let ok = GetTextMetricsW(dc, &mut tm).as_bool();
    if let Some(prev) = prev {
        SelectObject(dc, prev);
    }
    let _ = DeleteDC(dc);
    if ok {
        tm.tmHeight
    } else {
        16
    }
}

/// 让一个由系统 GDI 绘制的子控件（如 `EDIT`）在无边框透明面板里可见、可交互。
///
/// 面板处于逐像素透明模式时，子控件自己的绘制不会上屏；这里在它每次自行重绘
/// （键入、选中、滚动、焦点变化、程序改文本、输入法组字等）之后通知面板重新合成，
/// 并以系统闪烁频率驱动光标。面板不在该模式下时什么都不做。
pub(crate) fn install_opaque_child(child: HWND) {
    if child.0.is_null() {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(child, Some(mirrored_child_proc), CHILD_SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn mirrored_child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = KillTimer(hwnd, CARET_TIMER_ID);
        let _ = RemoveWindowSubclass(hwnd, Some(mirrored_child_proc), CHILD_SUBCLASS_ID);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let glass = is_glass_panel(root);

    if msg == WM_TIMER && wparam.0 == CARET_TIMER_ID {
        if glass && GetFocus() == hwnd {
            CARET_VISIBLE.with(|c| c.set(!c.get()));
            invalidate(root);
        } else {
            let _ = KillTimer(hwnd, CARET_TIMER_ID);
        }
        return LRESULT(0);
    }

    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
    if !glass || IN_PRESENT.with(Cell::get) {
        return result;
    }
    match msg {
        WM_SETFOCUS => {
            let blink = GetCaretBlinkTime();
            // 系统设为"不闪烁"时返回 INFINITE（u32::MAX）。
            if blink != 0 && blink != u32::MAX {
                let _ = SetTimer(hwnd, CARET_TIMER_ID, blink, None);
            }
        }
        WM_KILLFOCUS => {
            let _ = KillTimer(hwnd, CARET_TIMER_ID);
        }
        _ => {}
    }
    if repaints_itself(msg, wparam) {
        // 键入或点击后光标立即显示，与系统行为一致。
        CARET_VISIBLE.with(|c| c.set(true));
        invalidate(root);
    }
    result
}

fn repaints_itself(msg: u32, wparam: WPARAM) -> bool {
    // 鼠标悬停移动不会让 EDIT 重绘，只有按住左键拖选时才会。
    const MK_LBUTTON: usize = 0x0001;
    if msg == WM_MOUSEMOVE {
        return wparam.0 & MK_LBUTTON != 0;
    }
    matches!(
        msg,
        WM_PAINT
            | WM_NCPAINT
            | WM_SIZE
            | WM_SETTEXT
            | WM_CHAR
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_MOUSEWHEEL
            | WM_VSCROLL
            | WM_HSCROLL
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_CUT
            | WM_PASTE
            | WM_CLEAR
            | WM_UNDO
            | WM_SHOWWINDOW
            | WM_IME_STARTCOMPOSITION
            | WM_IME_COMPOSITION
            | WM_IME_ENDCOMPOSITION
            | WM_IME_CHAR
            | EM_SETSEL
            | EM_SCROLL
            | EM_LINESCROLL
            | EM_SCROLLCARET
            | EM_REPLACESEL
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_repaint_messages_are_tracked() {
        let none = WPARAM(0);
        assert!(repaints_itself(WM_PAINT, none));
        assert!(repaints_itself(WM_NCPAINT, none));
        assert!(repaints_itself(WM_CHAR, none));
        assert!(repaints_itself(EM_SETSEL, none));
        assert!(repaints_itself(WM_IME_COMPOSITION, none));
        assert!(!repaints_itself(0x0400, none));
        assert!(!repaints_itself(WM_MOUSEMOVE, none));
        assert!(repaints_itself(WM_MOUSEMOVE, WPARAM(1)));
        // 合成时发给子控件的 WM_PRINT 不能再触发重新合成。
        assert!(!repaints_itself(WM_PRINT, none));
        assert!(!repaints_itself(WM_PRINTCLIENT, none));
    }

    #[test]
    fn frame_hit_test_edges_caption_and_buttons() {
        let (w, h, s) = (900, 600, 1.0);
        assert_eq!(hit_test_frame(0, 300, w, h, s, false), Some(HTLEFT));
        assert_eq!(hit_test_frame(899, 300, w, h, s, false), Some(HTRIGHT));
        assert_eq!(hit_test_frame(450, 599, w, h, s, false), Some(HTBOTTOM));
        assert_eq!(hit_test_frame(450, 0, w, h, s, false), Some(HTTOP));
        assert_eq!(hit_test_frame(2, 2, w, h, s, false), Some(HTTOPLEFT));
        assert_eq!(
            hit_test_frame(898, 598, w, h, s, false),
            Some(HTBOTTOMRIGHT)
        );
        assert_eq!(hit_test_frame(300, 20, w, h, s, false), Some(HTCAPTION));
        assert_eq!(hit_test_frame(880, 20, w, h, s, false), Some(HTCLOSE));
        assert_eq!(hit_test_frame(830, 20, w, h, s, false), Some(HTMAXBUTTON));
        assert_eq!(hit_test_frame(790, 20, w, h, s, false), Some(HTMINBUTTON));
        assert_eq!(hit_test_frame(300, 300, w, h, s, false), None);
        // 最大化后没有缩放边，贴边点击落到标题栏或按钮。
        assert_eq!(hit_test_frame(0, 300, w, h, s, true), None);
        assert_eq!(hit_test_frame(450, 0, w, h, s, true), Some(HTCAPTION));
        assert_eq!(hit_test_frame(899, 0, w, h, s, true), Some(HTCLOSE));
    }

    #[test]
    fn caption_buttons_scale_with_dpi() {
        let r = caption_button_rect(CaptionButton::Close, 1000, 1.5);
        assert_eq!((r.x, r.y, r.width, r.height), (1000 - 69, 0, 69, 54));
        assert_eq!(CaptionButton::from_hit(HTCLOSE), Some(CaptionButton::Close));
        assert_eq!(CaptionButton::from_hit(HTCAPTION), None);
    }

    #[test]
    fn copy_into_clips_and_forces_opaque() {
        let mut dst = vec![0u8; 4 * 4 * 4];
        let data = vec![9u8; 2 * 2 * 4];
        let src = Pixels {
            data: &data,
            width: 2,
            height: 2,
        };
        copy_into(&mut dst, 4, 4, &src, (3, 3), (0, 0, 4, 4), true);
        // 只有 (3,3) 落在目标内。
        let i = (3 * 4 + 3) * 4;
        assert_eq!(&dst[i..i + 4], &[9, 9, 9, 255]);
        assert_eq!(dst.iter().filter(|&&b| b != 0).count(), 4);
    }

    #[test]
    fn round_corners_clears_outer_corner_only() {
        let (w, h) = (20, 20);
        let mut px = vec![200u8; (w * h * 4) as usize];
        round_corners(&mut px, w, h, 6);
        assert_eq!(px[3], 0, "左上角最外侧像素应被裁掉");
        let mid = ((10 * w + 10) * 4) as usize;
        assert_eq!(px[mid + 3], 200, "中间像素保持不变");
        let edge = ((10 * w) * 4) as usize;
        assert_eq!(px[edge + 3], 200, "左边中部不受圆角影响");
    }
}
