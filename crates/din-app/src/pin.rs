//! 桌面悬浮贴图窗口模块。
//!
//! 采用 Win32 逐像素透明分层窗口（`UpdateLayeredWindow` + 预乘 BGRA）渲染：
//! - 默认采用 PixPin 风格紧贴截图边缘的 `1px` 主题蓝细边框 + 柔和蓝色外发光阴影，
//!   零多余白边留白，在深色代码编辑器与浅色网页上均能清晰浮出原画面，
//!   同时保证复制/保存/OCR/二次标注始终输出 100% 原始像素；
//! - 支持滚轮平滑缩放（20%–500%）、`Ctrl+滚轮` 调透明度、右键旋转/镜像/折叠/置顶/鼠标穿透，
//!   以及与设置中心联动的「外观风格 / 双击行为 / 默认置顶」偏好配置。

use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;

use din_core::{tr, trf, CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};
use din_platform::{
    read_clipboard_content, save_png_with_dialog, write_image_to_clipboard,
    write_text_to_clipboard, ClipboardContent,
};
use din_ui_core::pin::*;
use tracing::{error, info};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC, DeleteObject, FillRect,
    GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, VK_CONTROL, VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, GetWindowLongW, GetWindowRect, IsWindow, IsWindowVisible,
    LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow, TrackPopupMenu,
    UpdateLayeredWindow, CS_DBLCLKS, GWLP_USERDATA, GWL_EXSTYLE, HTCAPTION, HTCLIENT,
    HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_SIZEALL, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, SW_SHOWNA,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, ULW_ALPHA, WM_COMMAND,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_RBUTTONUP, WM_USER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::floating_ui::{track_mouse_leave, WM_MOUSELEAVE};
use crate::text::{draw_multiline_text, measure_multiline_text};

pub const WM_PIN_ANNOTATE: u32 = WM_USER + 205;

const PIN_CLASS: PCWSTR = w!("Din.PinWindow");
const MAX_HISTORY: usize = 16;
const CMD_PIN_COPY: u32 = 2001;
const CMD_PIN_SAVE: u32 = 2002;
const CMD_PIN_OCR: u32 = 2003;
const CMD_PIN_QR: u32 = 2016;
const CMD_PIN_ANNOTATE: u32 = 2015;
const CMD_PIN_ROTATE_CW: u32 = 2004;
const CMD_PIN_ROTATE_CCW: u32 = 2005;
const CMD_PIN_FLIP_H: u32 = 2006;
const CMD_PIN_FLIP_V: u32 = 2007;
const CMD_PIN_RESET_VIEW: u32 = 2008;
const CMD_PIN_TOPMOST: u32 = 2009;
const CMD_PIN_COLLAPSE: u32 = 2010;
const CMD_PIN_CLICK_THROUGH: u32 = 2011;
const CMD_PIN_RESTORE_LAST: u32 = 2012;
const CMD_PIN_HIDE_ALL: u32 = 2013;
const CMD_PIN_CLOSE: u32 = 2014;

static REGISTER_PIN_CLASS: Once = Once::new();
static CONTROLLER_HWND: AtomicIsize = AtomicIsize::new(0);

/// 绑定主控制器窗口句柄，供贴图发起「二次标注」消息通知。
pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
}

/// 同步设置中心的贴图偏好（外观/光晕、双击行为、默认置顶），并实时刷新所有已打开的贴图外观。
#[allow(clippy::too_many_arguments)]
pub fn apply_pin_preferences(
    card_style: &str,
    glow_color: &str,
    glow_thickness: u32,
    glow_brightness: u32,
    glow_display: &str,
    double_click: &str,
    default_topmost: bool,
) {
    let next = PinPrefs {
        elevated_card: card_style != "minimal",
        glow_rgb: glow_color_rgb(glow_color),
        glow_thickness: glow_thickness.clamp(40, 250),
        glow_brightness: glow_brightness.clamp(20, 200),
        glow_on_hover: glow_display == "hover",
        double_click: match double_click {
            "reset" => PinDoubleClick::Reset,
            "none" => PinDoubleClick::None,
            _ => PinDoubleClick::Close,
        },
        default_topmost,
    };
    let prev = PIN_PREFS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let old = *guard;
        *guard = next;
        old
    });

    if prev != next {
        let hwnds: Vec<HWND> = ACTIVE_PINS.with(|v| v.borrow().clone());
        for hwnd in hwnds {
            unsafe {
                if !IsWindow(hwnd).as_bool() {
                    continue;
                }
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
                if ptr.is_null() {
                    continue;
                }
                let state = &mut *ptr;
                let old_m = PinChromeMetrics::for_style(state.elevated_card, state.glow_thickness);
                let new_m = PinChromeMetrics::for_style(next.elevated_card, next.glow_thickness);
                let mut rc = RECT::default();
                let next_pos = if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let img_x = rc.left + old_m.img_offset_x();
                    let img_y = rc.top + old_m.img_offset_y();
                    Some(POINT {
                        x: img_x - new_m.img_offset_x(),
                        y: img_y - new_m.img_offset_y(),
                    })
                } else {
                    None
                };
                state.elevated_card = next.elevated_card;
                state.glow_thickness = next.glow_thickness;
                present_layered_pin(hwnd, state, next_pos);
            }
        }
    }
}

/// 用二次标注后的新图像原位更新贴图；窗口已关闭时归还待显示的图像。
pub fn replace_pin_frame(hwnd: HWND, new_frame: CapturedFrame) -> Result<(), CapturedFrame> {
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return Err(new_frame);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
        if ptr.is_null() {
            return Err(new_frame);
        }
        let state = &mut *ptr;
        state.frame = new_frame;
        if !state.collapsed {
            resize_centered(hwnd, state);
        } else {
            present_layered_pin(hwnd, state, None);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        Ok(())
    }
}

/// 已关闭贴图的 PNG 压缩归档（较未压缩 BGRA 节省 10×–30× 常驻内存）。
struct ArchivedPin {
    origin: PhysicalPoint,
    png_bytes: Vec<u8>,
}

thread_local! {
    static ACTIVE_PINS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static CLOSED_HISTORY: RefCell<Vec<ArchivedPin>> = const { RefCell::new(Vec::new()) };
    static CLICK_THROUGH_HWNDS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static PIN_PREFS: RefCell<PinPrefs> = RefCell::new(PinPrefs::default());
}

/// 返回当前处于打开状态的贴图窗口数量（供空闲内存回收判断）。
pub fn active_pin_count() -> usize {
    ACTIVE_PINS.with(|v| v.borrow().len())
}

/// 创建独立悬浮贴图窗口（默认采用柔和阴影与浅珠光卡片底座，清晰区分原画面）。
pub fn spawn_pin_window(frame: CapturedFrame) -> Result<(), windows::core::Error> {
    register_pin_class();

    let prefs = PIN_PREFS.with(|slot| *slot.borrow());
    let metrics = PinChromeMetrics::for_style(prefs.elevated_card, prefs.glow_thickness);
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let b = frame.bounds;
    let init_x = b.x - metrics.img_offset_x();
    let init_y = b.y - metrics.img_offset_y();
    let init_w = metrics.total_w(b.width as i32);
    let init_h = metrics.total_h(b.height as i32);

    let state = Box::new(PinState {
        frame,
        scale: 1.0,
        opacity: 255,
        collapsed: false,
        topmost: prefs.default_topmost,
        elevated_card: prefs.elevated_card,
        glow_thickness: prefs.glow_thickness,
        hovered: false,
        tracking_mouse: false,
    });
    let state_ptr = Box::into_raw(state);

    let ex_style = if prefs.default_topmost {
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED
    } else {
        WS_EX_TOOLWINDOW | WS_EX_LAYERED
    };

    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            PIN_CLASS,
            w!("Din"),
            WS_POPUP,
            init_x,
            init_y,
            init_w,
            init_h,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(err) => {
            unsafe { drop(Box::from_raw(state_ptr)) };
            return Err(err);
        }
    };

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        present_layered_pin(
            hwnd,
            &*state_ptr,
            Some(POINT {
                x: init_x,
                y: init_y,
            }),
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    ACTIVE_PINS.with(|v| v.borrow_mut().push(hwnd));

    Ok(())
}

/// 将剪贴板中的图片、纯文本或 HEX 颜色值一键贴图到当前鼠标位置。
pub fn pin_from_clipboard() -> Result<bool, windows::core::Error> {
    let content = match read_clipboard_content() {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(false),
        Err(err) => {
            error!("failed to read clipboard for pin: {err}");
            return Ok(false);
        }
    };

    let mut frame = match content {
        ClipboardContent::Image(f) => f,
        ClipboardContent::Text(text) => {
            if let Some(color) = parse_hex_color(text.trim()) {
                render_color_card(color)
            } else {
                render_text_card(text.trim())
            }
        }
    };

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    frame.bounds.x = pt.x - (frame.width() as i32) / 2;
    frame.bounds.y = pt.y - (frame.height() as i32) / 2;
    spawn_pin_window(frame)?;
    Ok(true)
}

/// 恢复最近一次关闭的贴图窗口。
pub fn restore_last_pin() -> Result<bool, windows::core::Error> {
    let last = CLOSED_HISTORY.with(|h| h.borrow_mut().pop());
    match last.and_then(|a| CapturedFrame::decode_png(a.origin, &a.png_bytes)) {
        Some(frame) => {
            spawn_pin_window(frame)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// 解除所有处于鼠标穿透状态的贴图窗口。
pub fn disable_all_click_through() {
    let hwnds: Vec<HWND> = CLICK_THROUGH_HWNDS.with(|v| std::mem::take(&mut *v.borrow_mut()));
    for hwnd in hwnds {
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                continue;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TRANSPARENT.0) != 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_TRANSPARENT.0) as i32);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.opacity = 255;
                    present_layered_pin(hwnd, state, None);
                }
            }
        }
    }
}

/// 当前所有活动贴图是否均处于隐藏状态。
pub fn are_pins_hidden() -> bool {
    ACTIVE_PINS.with(|v| {
        let pins = v.borrow();
        !pins.is_empty()
            && pins
                .iter()
                .all(|&h| unsafe { !IsWindowVisible(h).as_bool() })
    })
}

/// 一键隐藏或恢复当前所有桌面贴图窗口（任意贴图可见时全部隐藏，否则全部恢复）。
pub fn toggle_all_pins_visibility() -> bool {
    let hwnds: Vec<HWND> = ACTIVE_PINS.with(|v| v.borrow().clone());
    if hwnds.is_empty() {
        return false;
    }
    let any_visible = hwnds
        .iter()
        .any(|&h| unsafe { IsWindowVisible(h).as_bool() });
    let cmd = if any_visible { SW_HIDE } else { SW_SHOWNA };
    for hwnd in hwnds {
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
        }
    }
    any_visible
}

fn register_pin_class() {
    REGISTER_PIN_CLASS.call_once(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let cursor = LoadCursorW(None, IDC_SIZEALL).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(pin_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: cursor,
            lpszClassName: PIN_CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

unsafe extern "system" fn pin_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            // 外围柔和投影区透明穿透，仅在贴图卡片本体内响应悬停与拖拽。
            let gx = (lparam.0 & 0xFFFF) as i16 as i32;
            let gy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let lx = gx - rc.left;
                let ly = gy - rc.top;
                let m = state.metrics();
                let (img_w, img_h) = state.display_image_size();
                let card_x1 = m.shadow_x + img_w + m.mat_pad * 2;
                let card_y1 = m.shadow_top + img_h + m.mat_pad * 2;
                if lx >= m.shadow_x && lx < card_x1 && ly >= m.shadow_top && ly < card_y1 {
                    return LRESULT(HTCLIENT as isize);
                }
                return LRESULT(HTTRANSPARENT as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse {
                track_mouse_leave(hwnd);
                state.tracking_mouse = true;
            }
            if !state.hovered {
                state.hovered = true;
                present_layered_pin(hwnd, state, None);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            if state.hovered {
                state.hovered = false;
                present_layered_pin(hwnd, state, None);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = ReleaseCapture();
            SendMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                WPARAM(HTCAPTION as usize),
                LPARAM(0),
            );
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let action = PIN_PREFS.with(|slot| slot.borrow().double_click);
            match action {
                PinDoubleClick::Close => {
                    let _ = DestroyWindow(hwnd);
                }
                PinDoubleClick::Reset => {
                    reset_pin_view(hwnd, state);
                }
                PinDoubleClick::None => {}
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            show_pin_context_menu(hwnd, state);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            if ctrl {
                let step = if delta > 0 { 25i32 } else { -25i32 };
                state.opacity = (state.opacity as i32 + step).clamp(51, 255) as u8;
                present_layered_pin(hwnd, state, None);
            } else if !state.collapsed {
                let factor = if delta > 0 { 1.1 } else { 1.0 / 1.1 };
                state.scale = (state.scale * factor).clamp(0.2, 5.0);
                resize_centered(hwnd, state);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            match vk {
                x if x == VK_ESCAPE.0 => {
                    let _ = DestroyWindow(hwnd);
                }
                x if x == b'C' as u16 && ctrl => copy_pin(state),
                x if x == b'S' as u16 && ctrl => save_pin(hwnd, state),
                x if x == b'T' as u16 && !ctrl => ocr_pin(state),
                x if x == b'Q' as u16 && !ctrl => scan_pin_qr(state),
                x if x == b'E' as u16 && !ctrl => request_annotate_pin(hwnd, state),
                x if x == b'R' as u16 && shift => rotate_pin_ccw(hwnd, state),
                x if x == b'R' as u16 => rotate_pin_cw(hwnd, state),
                x if x == b'H' as u16 => flip_pin_horizontal(hwnd, state),
                x if x == b'V' as u16 => flip_pin_vertical(hwnd, state),
                x if x == b'0' as u16 => reset_pin_view(hwnd, state),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 & 0xFFFF) as u32;
            handle_pin_command(hwnd, state, cmd);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let m = state.metrics();
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                state.frame.bounds.x = rc.left + m.img_offset_x();
                state.frame.bounds.y = rc.top + m.img_offset_y();
            }
            if let Ok(png_bytes) = state.frame.encode_png() {
                let archived = ArchivedPin {
                    origin: PhysicalPoint::new(state.frame.bounds.x, state.frame.bounds.y),
                    png_bytes,
                };
                CLOSED_HISTORY.with(|h| {
                    let mut hist = h.borrow_mut();
                    if hist.len() >= MAX_HISTORY {
                        hist.remove(0);
                    }
                    hist.push(archived);
                });
            }
            ACTIVE_PINS.with(|v| v.borrow_mut().retain(|&h| h != hwnd));
            CLICK_THROUGH_HWNDS.with(|v| v.borrow_mut().retain(|&h| h != hwnd));

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_pin_context_menu(hwnd: HWND, state: &mut PinState) {
    let has_history = CLOSED_HISTORY.with(|h| !h.borrow().is_empty());
    let collapse_text = if state.collapsed {
        tr!("展开原尺寸", "Restore original size")
    } else {
        tr!("折叠为缩略图", "Shrink to thumbnail")
    };
    let item = |cmd: u32, label: &str, checked: bool| crate::tray_menu::PopupEntry::Item {
        cmd: cmd as usize,
        label: label.to_string(),
        checked,
        icon: None,
    };
    let mut entries = vec![
        item(
            CMD_PIN_COPY,
            tr!("复制图片 (Ctrl+C)", "Copy image (Ctrl+C)"),
            false,
        ),
        item(
            CMD_PIN_SAVE,
            tr!("保存为 PNG (Ctrl+S)", "Save as PNG (Ctrl+S)"),
            false,
        ),
        item(
            CMD_PIN_OCR,
            tr!("识别文字 / 翻译 (T)", "Recognize text / translate (T)"),
            false,
        ),
        item(CMD_PIN_QR, tr!("识别二维码 (Q)", "Read QR code (Q)"), false),
        item(
            CMD_PIN_ANNOTATE,
            tr!("编辑标注 (E)", "Edit annotations (E)"),
            false,
        ),
        crate::tray_menu::PopupEntry::Separator,
        item(
            CMD_PIN_ROTATE_CW,
            tr!("顺时针旋转 90° (R)", "Rotate right 90° (R)"),
            false,
        ),
        item(
            CMD_PIN_ROTATE_CCW,
            tr!("逆时针旋转 90° (Shift+R)", "Rotate left 90° (Shift+R)"),
            false,
        ),
        item(
            CMD_PIN_FLIP_H,
            tr!("水平镜像 (H)", "Flip horizontally (H)"),
            false,
        ),
        item(
            CMD_PIN_FLIP_V,
            tr!("垂直镜像 (V)", "Flip vertically (V)"),
            false,
        ),
        item(
            CMD_PIN_RESET_VIEW,
            tr!("还原 100% 与不透明 (0)", "Reset to 100% and opaque (0)"),
            false,
        ),
        crate::tray_menu::PopupEntry::Separator,
        item(
            CMD_PIN_TOPMOST,
            tr!("窗口置顶", "Keep on top"),
            state.topmost,
        ),
        item(CMD_PIN_COLLAPSE, collapse_text, false),
        item(
            CMD_PIN_CLICK_THROUGH,
            tr!("鼠标穿透 (托盘可恢复)", "Click-through (undo from tray)"),
            false,
        ),
        crate::tray_menu::PopupEntry::Separator,
    ];
    if has_history {
        entries.push(item(
            CMD_PIN_RESTORE_LAST,
            tr!("恢复上次关闭的贴图", "Reopen last closed pin"),
            false,
        ));
    }
    entries.push(item(
        CMD_PIN_HIDE_ALL,
        tr!("隐藏全部贴图", "Hide all pins"),
        false,
    ));
    entries.push(item(
        CMD_PIN_CLOSE,
        tr!("关闭贴图 (Esc)", "Close pin (Esc)"),
        false,
    ));

    if crate::tray_menu::show_popup(hwnd, entries) {
        return;
    }

    // 自绘材质菜单创建失败时回退到系统原生菜单。
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    let collapse_label = if state.collapsed {
        trw!("展开原尺寸", "Restore original size")
    } else {
        trw!("折叠为缩略图", "Shrink to thumbnail")
    };
    let topmost_flag = if state.topmost {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };

    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_COPY as usize,
        trw!("复制图片 (Ctrl+C)", "Copy image (Ctrl+C)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_SAVE as usize,
        trw!("保存为 PNG (Ctrl+S)", "Save as PNG (Ctrl+S)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_OCR as usize,
        trw!("识别文字 / 翻译 (T)", "Recognize text / translate (T)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_QR as usize,
        trw!("识别二维码 (Q)", "Read QR code (Q)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_ANNOTATE as usize,
        trw!("编辑标注 (E)", "Edit annotations (E)"),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_ROTATE_CW as usize,
        trw!("顺时针旋转 90° (R)", "Rotate right 90° (R)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_ROTATE_CCW as usize,
        trw!("逆时针旋转 90° (Shift+R)", "Rotate left 90° (Shift+R)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_FLIP_H as usize,
        trw!("水平镜像 (H)", "Flip horizontally (H)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_FLIP_V as usize,
        trw!("垂直镜像 (V)", "Flip vertically (V)"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_RESET_VIEW as usize,
        trw!("还原 100% 与不透明 (0)", "Reset to 100% and opaque (0)"),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(
        menu,
        topmost_flag,
        CMD_PIN_TOPMOST as usize,
        trw!("窗口置顶", "Keep on top"),
    );
    let _ = AppendMenuW(menu, MF_STRING, CMD_PIN_COLLAPSE as usize, collapse_label);
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_CLICK_THROUGH as usize,
        trw!("鼠标穿透 (托盘可恢复)", "Click-through (undo from tray)"),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    if has_history {
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_PIN_RESTORE_LAST as usize,
            trw!("恢复上次关闭的贴图", "Reopen last closed pin"),
        );
    }
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_HIDE_ALL as usize,
        trw!("隐藏全部贴图", "Hide all pins"),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        CMD_PIN_CLOSE as usize,
        trw!("关闭贴图 (Esc)", "Close pin (Esc)"),
    );

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        None,
    )
    .0 as u32;
    let _ = DestroyMenu(menu);

    handle_pin_command(hwnd, state, cmd);
}

unsafe fn handle_pin_command(hwnd: HWND, state: &mut PinState, cmd: u32) {
    match cmd {
        CMD_PIN_COPY => copy_pin(state),
        CMD_PIN_SAVE => save_pin(hwnd, state),
        CMD_PIN_OCR => ocr_pin(state),
        CMD_PIN_QR => scan_pin_qr(state),
        CMD_PIN_ANNOTATE => request_annotate_pin(hwnd, state),
        CMD_PIN_ROTATE_CW => rotate_pin_cw(hwnd, state),
        CMD_PIN_ROTATE_CCW => rotate_pin_ccw(hwnd, state),
        CMD_PIN_FLIP_H => flip_pin_horizontal(hwnd, state),
        CMD_PIN_FLIP_V => flip_pin_vertical(hwnd, state),
        CMD_PIN_RESET_VIEW => reset_pin_view(hwnd, state),
        CMD_PIN_TOPMOST => toggle_pin_topmost(hwnd, state),
        CMD_PIN_COLLAPSE => toggle_collapse(hwnd, state),
        CMD_PIN_CLICK_THROUGH => enable_click_through(hwnd, state),
        CMD_PIN_RESTORE_LAST => {
            let _ = restore_last_pin();
        }
        CMD_PIN_HIDE_ALL => {
            let _ = toggle_all_pins_visibility();
        }
        CMD_PIN_CLOSE => {
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
}

fn ocr_pin(state: &PinState) {
    let ocr_cfg = crate::ocr_config::ocr_config(&crate::config::AppConfig::load());
    match crate::translate_ui::spawn_translate_window(state.frame.clone(), ocr_cfg) {
        Ok(()) => info!("opened OCR window from pinned image"),
        Err(err) => error!("failed to open OCR window for pin: {err}"),
    }
}

fn scan_pin_qr(state: &PinState) {
    let results =
        din_ocr::decode_qr_bgra(&state.frame.bgra, state.frame.width(), state.frame.height());
    if results.is_empty() {
        crate::toast::show_pill_toast(tr!("未检测到二维码", "No QR code found").into());
        return;
    }
    let copied = if results.len() == 1 {
        results[0].text.clone()
    } else {
        results
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    if let Err(err) = write_text_to_clipboard(&copied) {
        error!("failed to copy pin QR text: {err}");
        crate::toast::show_pill_toast(
            tr!("复制二维码内容失败", "Couldn't copy the QR code content").into(),
        );
        return;
    }
    let preview: String = copied
        .replace(['\r', '\n', '\t'], " ")
        .chars()
        .take(48)
        .collect();
    let title = if results.len() == 1 {
        tr!("已识别并复制二维码", "QR code read and copied").to_string()
    } else {
        trf!(
            "已识别 {} 个二维码并复制",
            "{} QR codes read and copied",
            results.len()
        )
    };
    crate::toast::show_toast(title, preview, None);
    info!(
        count = results.len(),
        "decoded QR code(s) from pinned image"
    );
}

unsafe fn request_annotate_pin(hwnd: HWND, state: &PinState) {
    let m = state.metrics();
    let mut frame = state.frame.clone();
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        frame.bounds.x = rc.left + m.img_offset_x();
        frame.bounds.y = rc.top + m.img_offset_y();
    }
    if let Err(err) = post_annotation_request(hwnd, frame) {
        error!("failed to open pin annotation editor: {err}");
    }
}

pub fn post_annotation_request(hwnd: HWND, frame: CapturedFrame) -> windows::core::Result<()> {
    let controller = HWND(CONTROLLER_HWND.load(Ordering::Relaxed) as *mut _);
    if controller.0.is_null() {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_HANDLE,
        ));
    }
    let payload = Box::into_raw(Box::new((hwnd, frame)));
    unsafe {
        let result = PostMessageW(
            controller,
            WM_PIN_ANNOTATE,
            WPARAM(0),
            LPARAM(payload as isize),
        );
        if result.is_err() {
            drop(Box::from_raw(payload));
        }
        result
    }
}

unsafe fn reset_pin_view(hwnd: HWND, state: &mut PinState) {
    state.scale = 1.0;
    state.opacity = 255;
    state.collapsed = false;
    resize_centered(hwnd, state);
}

unsafe fn toggle_pin_topmost(hwnd: HWND, state: &mut PinState) {
    state.topmost = !state.topmost;
    let insert_after = if state.topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let _ = SetWindowPos(
        hwnd,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    present_layered_pin(hwnd, state, None);
}

fn copy_pin(state: &PinState) {
    match write_image_to_clipboard(&state.frame) {
        Ok(()) => info!("copied pinned image to clipboard"),
        Err(err) => error!("clipboard write failed: {err}"),
    }
}

fn save_pin(hwnd: HWND, state: &PinState) {
    match save_png_with_dialog(hwnd, &state.frame) {
        Ok(Some(path)) => info!(path = %path.display(), "saved pinned image"),
        Ok(None) => {}
        Err(err) => error!("failed to save pinned image: {err}"),
    }
}

unsafe fn enable_click_through(hwnd: HWND, state: &mut PinState) {
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TRANSPARENT.0) as i32);
    state.opacity = state.opacity.min(178);
    state.hovered = false;
    present_layered_pin(hwnd, state, None);
    CLICK_THROUGH_HWNDS.with(|v| v.borrow_mut().push(hwnd));
}

unsafe fn toggle_collapse(hwnd: HWND, state: &mut PinState) {
    state.collapsed = !state.collapsed;
    let mut rc = RECT::default();
    let pos = if GetWindowRect(hwnd, &mut rc).is_ok() {
        Some(POINT {
            x: rc.left,
            y: rc.top,
        })
    } else {
        None
    };
    present_layered_pin(hwnd, state, pos);
}

unsafe fn rotate_pin_cw(hwnd: HWND, state: &mut PinState) {
    if let Some(new_frame) = rotate_frame_cw(&state.frame) {
        state.frame = new_frame;
        if !state.collapsed {
            resize_centered(hwnd, state);
        } else {
            present_layered_pin(hwnd, state, None);
        }
    }
}

unsafe fn rotate_pin_ccw(hwnd: HWND, state: &mut PinState) {
    if let Some(new_frame) = rotate_frame_ccw(&state.frame) {
        state.frame = new_frame;
        if !state.collapsed {
            resize_centered(hwnd, state);
        } else {
            present_layered_pin(hwnd, state, None);
        }
    }
}

unsafe fn flip_pin_horizontal(hwnd: HWND, state: &mut PinState) {
    flip_frame_horizontal(&mut state.frame);
    present_layered_pin(hwnd, state, None);
}

unsafe fn flip_pin_vertical(hwnd: HWND, state: &mut PinState) {
    flip_frame_vertical(&mut state.frame);
    present_layered_pin(hwnd, state, None);
}

unsafe fn resize_centered(hwnd: HWND, state: &PinState) {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        present_layered_pin(hwnd, state, None);
        return;
    }
    let m = state.metrics();
    let (img_w, img_h) = state.display_image_size();
    let new_w = m.total_w(img_w);
    let new_h = m.total_h(img_h);
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    present_layered_pin(
        hwnd,
        state,
        Some(POINT {
            x: cx - new_w / 2,
            y: cy - new_h / 2,
        }),
    );
}

/// 生成贴图悬浮卡片（自然多层投影 + 浅珠光底座 + 精雕描边 + 抗锯齿截图内容）的预乘 BGRA 缓冲，
/// 并通过 `UpdateLayeredWindow` 原子提交，避免缩放/悬停/调透明度时的闪烁。
unsafe fn present_layered_pin(hwnd: HWND, state: &PinState, pos: Option<POINT>) {
    let (img_w, img_h) = state.display_image_size();
    let prefs = PIN_PREFS.with(|slot| *slot.borrow());
    let (win_w, win_h, premul_bgra) = compose_pin_card_premul(
        &state.frame,
        img_w,
        img_h,
        prefs,
        state.topmost,
        state.hovered,
    );
    crate::ui_snapshot::dump(hwnd, win_w, win_h, &premul_bgra, true);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: win_w,
            biHeight: -win_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let screen_dc = GetDC(HWND::default());
    let mem_dc = CreateCompatibleDC(screen_dc);
    let mut bits = null_mut();
    if let Ok(bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let prev = SelectObject(mem_dc, bmp);
        std::ptr::copy_nonoverlapping(premul_bgra.as_ptr(), bits as *mut u8, premul_bgra.len());

        let dst_pos = pos.unwrap_or_else(|| {
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                POINT {
                    x: rc.left,
                    y: rc.top,
                }
            } else {
                POINT::default()
            }
        });
        let win_size = SIZE {
            cx: win_w,
            cy: win_h,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: state.opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            Some(&dst_pos),
            Some(&win_size),
            mem_dc,
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );

        SelectObject(mem_dc, prev);
        let _ = DeleteObject(bmp);
    }
    let _ = DeleteDC(mem_dc);
    let _ = ReleaseDC(HWND::default(), screen_dc);
}

fn render_color_card(color: Rgba) -> CapturedFrame {
    let label = format!("{}\n{}", color.to_hex(), color.to_rgb_string());
    let w = 240i32;
    let h = 112i32;
    render_card_bitmap(w, h, Some(color), &label)
}

fn render_text_card(text: &str) -> CapturedFrame {
    let clipped: String = text.chars().take(600).collect();
    let max_w = 420i32;
    let pad = 16i32;

    let (tw, th) = measure_multiline_text(&clipped, (max_w - pad * 2) as f32, 15.0, false);
    let w = (tw + pad * 2).clamp(160, max_w);
    let h = (th + pad * 2).clamp(56, 360);

    render_card_bitmap(w, h, None, &clipped)
}

fn render_card_bitmap(w: i32, h: i32, swatch: Option<Rgba>, text: &str) -> CapturedFrame {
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

    let mut bgra = vec![255u8; (w as usize) * (h as usize) * 4];
    unsafe {
        let dc = CreateCompatibleDC(HDC::default());
        let mut bits = null_mut();
        if let Ok(bmp) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let prev_bmp = SelectObject(dc, bmp);
            let bg_brush = CreateSolidBrush(COLORREF(0x00FF_FFFF));
            let full_rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(dc, &full_rc, bg_brush);
            let _ = DeleteObject(bg_brush);

            let text_left = if let Some(c) = swatch {
                let sw_brush = CreateSolidBrush(COLORREF(
                    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16),
                ));
                let sw_rc = RECT {
                    left: 14,
                    top: 14,
                    right: 88,
                    bottom: h - 14,
                };
                FillRect(dc, &sw_rc, sw_brush);
                let _ = DeleteObject(sw_brush);
                104
            } else {
                16
            };

            let text_top = if swatch.is_some() { 32 } else { 14 };
            let text_rect = PhysicalRect::new(
                text_left,
                text_top,
                (w - 14 - text_left).max(0) as u32,
                (h - 14 - text_top).max(0) as u32,
            );
            draw_multiline_text(
                dc,
                text_rect,
                text,
                if swatch.is_some() { 14.5 } else { 15.0 },
                swatch.is_some(),
                Rgba::new(0x1F, 0x23, 0x29, 0xFF),
            );

            let slice = std::slice::from_raw_parts(bits as *const u8, bgra.len());
            bgra.copy_from_slice(slice);
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }

            SelectObject(dc, prev_bmp);
            let _ = DeleteObject(bmp);
        }
        let _ = DeleteDC(dc);
    }

    CapturedFrame::new(PhysicalRect::new(0, 0, w as u32, h as u32), bgra)
        .expect("card dimensions are valid")
}
