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
//!
//! # 标准窗口模式（Mica / Aero / 关闭材质）
//!
//! 这些模式的材质由 DWM 直接画在窗口自身上（或没有材质），窗口必须保持非分层，否则背景、
//! 阴影和圆角都会丢失。此时标题栏同样自绘：`WM_NCCALCSIZE` 去掉系统标题栏、保留左右下的
//! 系统缩放边框，客户区因此多出顶部一条标题栏高度。为了不改面板代码，子类过程把鼠标坐标和
//! `WM_SIZE` 换算回"标题栏以下"的内容坐标；面板自己摆放子控件、局部重绘时用
//! [`move_child`] / [`invalidate_content_rect`]。

mod canvas;
mod child;
mod frame;
mod present;

pub(crate) use self::child::install_opaque_child;
pub(crate) use self::frame::set_panel_frame;
use self::frame::{
    keep_autohide_taskbar_reachable, monitor_info, refresh_frame, standard_frame_proc, sync_mode,
    Frame,
};
use self::present::present;
use crate::floating_ui::Win32Window;
use crate::text::FontSet;
use din_ui_core::caption::{caption_height, hit_test_frame, CaptionButton, FrameHit};
use din_ui_core::window::FloatingWindow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::size_of;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetParent, GetWindowRect, IsZoomed, MoveWindow, PostMessageW, RegisterWindowMessageW,
    SendMessageW, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLOSE, HTLEFT, HTMAXBUTTON,
    HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, MINMAXINFO, NCCALCSIZE_PARAMS, SC_CLOSE,
    SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, WM_ACTIVATE,
    WM_DPICHANGED, WM_GETMINMAXINFO, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_NCPAINT, WM_NCRBUTTONUP, WM_PAINT, WM_SETICON, WM_SETTEXT, WM_SHOWWINDOW, WM_SIZE,
    WM_SYSCOMMAND,
};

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

/// 让系统在 lParam（屏幕坐标）处弹出窗口菜单；未写进 SDK，任务栏一直用它。
const WM_POPUPSYSTEMMENU: u32 = 0x0313;
const DWMWA_TRANSITIONS_FORCEDISABLED: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(3);
const DWMWA_WINDOW_CORNER_PREFERENCE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(33);
const DWMWA_BORDER_COLOR: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(34);

/// 窗口圆角半径（DIP），与 DKMaterial 面板玻璃的圆角一致。
pub(crate) const PANEL_CORNER_DIP: f32 = 8.0;

const fn hit_code(hit: FrameHit) -> u32 {
    match hit {
        FrameHit::Left => HTLEFT,
        FrameHit::Right => HTRIGHT,
        FrameHit::Top => HTTOP,
        FrameHit::Bottom => HTBOTTOM,
        FrameHit::TopLeft => HTTOPLEFT,
        FrameHit::TopRight => HTTOPRIGHT,
        FrameHit::BottomLeft => HTBOTTOMLEFT,
        FrameHit::BottomRight => HTBOTTOMRIGHT,
        FrameHit::Caption => HTCAPTION,
        FrameHit::Button(CaptionButton::Minimize) => HTMINBUTTON,
        FrameHit::Button(CaptionButton::Maximize) => HTMAXBUTTON,
        FrameHit::Button(CaptionButton::Close) => HTCLOSE,
    }
}

fn button_from_code(code: u32) -> Option<CaptionButton> {
    CaptionButton::ALL
        .into_iter()
        .find(|&b| hit_code(FrameHit::Button(b)) == code)
}

#[derive(Default)]
struct PanelState {
    /// 期望形态：伴生玻璃激活时为 `Layered`，其余为 `Standard`。
    want: Frame,
    /// 标准窗口模式下客户区是否带 Alpha（Mica / Aero 由 DWM 从客户区背后透出）。
    translucent: bool,
    /// 当前已落地的形态。
    active: Frame,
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
    frame_of(hwnd) == Frame::Layered
}

fn frame_of(hwnd: HWND) -> Frame {
    PANELS.with(|m| {
        m.borrow()
            .get(&key(hwnd))
            .map_or(Frame::System, |s| s.active)
    })
}

/// 面板内容区相对客户区顶部的偏移：标准窗口模式下客户区最上面一条是自绘标题栏。
fn content_top(hwnd: HWND) -> i32 {
    if frame_of(hwnd) == Frame::Standard {
        caption_height(Win32Window(hwnd).scale_factor())
    } else {
        0
    }
}

/// 按内容坐标摆放面板的子控件。
pub(crate) fn move_child(child: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let top = content_top(GetParent(child).unwrap_or_default());
        let _ = MoveWindow(child, x, y + top, w, h, true);
    }
}

/// 按内容坐标请求局部重绘。
pub(crate) fn invalidate_content_rect(hwnd: HWND, rc: RECT) {
    let top = content_top(hwnd);
    let rc = RECT {
        top: rc.top + top,
        bottom: rc.bottom + top,
        ..rc
    };
    unsafe {
        let _ = InvalidateRect(hwnd, Some(&rc), false);
    }
}

/// 立即落地面板的窗口形态，伴生玻璃模式下还会在窗口显示之前提交一次完整画面。
///
/// 面板首次打开时调用：先隐藏创建、设好状态与材质，再调用本函数，最后显示。这样窗口一出现
/// 就是最终样子，不会先闪一下系统标题栏或空白的分层窗口。调用方不能持有面板状态的借用。
/// 玻璃特效编译好之前窗口照常显示、但不出现在屏幕上，见 [`crate::first_frame`]。
pub(crate) fn prepare_for_show(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    crate::first_frame::hide_until_ready(hwnd);
    unsafe {
        sync_mode(hwnd);
        if is_glass_panel(hwnd) {
            present(hwnd, Win32Window(hwnd).scale_factor());
        }
    }
}

/// 窗口已显示后立即同步提交一帧分层画面，避免首次 `ShowWindow` 后分层表面停留在透明空帧。
pub(crate) fn present_now(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        sync_mode(hwnd);
        if is_glass_panel(hwnd) {
            present(hwnd, Win32Window(hwnd).scale_factor());
        }
    }
}

/// 把客户区鼠标消息的纵坐标换算成内容坐标。
fn shift_mouse_y(lparam: LPARAM, top: i32) -> LPARAM {
    let y = (((lparam.0 >> 16) & 0xFFFF) as i16).wrapping_sub(top as i16);
    LPARAM((lparam.0 & 0xFFFF) | ((y as u16 as isize) << 16))
}

/// 把 `WM_SIZE` 的客户区高度换算成内容高度。
fn shrink_size_height(lparam: LPARAM, top: i32) -> LPARAM {
    let h = (((lparam.0 >> 16) & 0xFFFF) as i32 - top).max(0);
    LPARAM((lparam.0 & 0xFFFF) | ((h as isize) << 16))
}

/// 系统缩放边框（含隐形部分）的厚度。
unsafe fn sizing_border(hwnd: HWND) -> i32 {
    let dpi = (Win32Window(hwnd).scale_factor() * 96.0).round() as u32;
    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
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
    let frame = frame_of(hwnd);
    if frame == Frame::System {
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }

    let scale = Win32Window(hwnd).scale_factor();
    if frame == Frame::Standard {
        if let Some(res) = standard_frame_proc(hwnd, msg, wparam, lparam, scale) {
            return res;
        }
    }
    match msg {
        WM_DPICHANGED => {
            // 标题栏高度随 DPI 变化，重新计算非客户区并让面板按新的内容高度排版。
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            refresh_frame(hwnd);
            res
        }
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
                if let Some(hit) = hit {
                    return LRESULT(hit_code(hit) as isize);
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSEMOVE => {
            let hover = button_from_code(wparam.0 as u32);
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
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if button_from_code(wparam.0 as u32).is_some() => {
            let btn = button_from_code(wparam.0 as u32);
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
            let released = button_from_code(wparam.0 as u32);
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
        WM_NCRBUTTONUP if wparam.0 as u32 == HTCAPTION => {
            // 系统只在它自己的标题栏范围内弹窗口菜单，这里替它弹（与任务栏右键走同一条消息）。
            SendMessageW(hwnd, WM_POPUPSYSTEMMENU, WPARAM(0), lparam);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            // 去掉系统边框后，最大化要铺满所在显示器的工作区，不压任务栏也不溢出屏幕。
            if let (Some(mmi), Some(mi)) =
                ((lparam.0 as *mut MINMAXINFO).as_mut(), monitor_info(hwnd))
            {
                let mut rc = mi.rcWork;
                keep_autohide_taskbar_reachable(hwnd, &mut rc);
                mmi.ptMaxPosition.x = rc.left - mi.rcMonitor.left;
                mmi.ptMaxPosition.y = rc.top - mi.rcMonitor.top;
                mmi.ptMaxSize.x = rc.right - rc.left;
                mmi.ptMaxSize.y = rc.bottom - rc.top;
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

#[cfg(test)]
mod tests;
