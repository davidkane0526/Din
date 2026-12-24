//! 桌面悬浮贴图窗口模块。
//!
//! 采用 Win32 逐像素透明分层窗口（`UpdateLayeredWindow` + 预乘 BGRA）渲染：
//! - 默认采用 PixPin 风格紧贴截图边缘的 `1px` 主题蓝细边框 + 柔和蓝色外发光阴影，
//!   零多余白边留白，在深色代码编辑器与浅色网页上均能清晰浮出原画面，
//!   同时保证复制/保存/OCR/二次标注始终输出 100% 原始像素；
//! - 支持滚轮平滑缩放（20%–500%）、`Ctrl+滚轮` 调透明度、右键旋转/镜像/折叠/置顶/鼠标穿透，
//!   以及与设置中心联动的「外观风格 / 双击行为 / 默认置顶」偏好配置。

mod actions;
mod persist;
mod render;
mod window;

use self::actions::resize_centered;
pub use self::persist::{restore_pins, save_open_pins, set_restore_enabled};
use self::render::{present_layered_pin, render_color_card, render_text_card};
use self::window::register_pin_class;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect, SnapWindow};
use din_platform::{read_clipboard_content, ClipboardContent};
use din_ui_core::pin::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;
use tracing::error;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetCursorPos, GetWindowLongPtrW, GetWindowLongW, GetWindowRect, IsWindow,
    IsWindowVisible, SetWindowLongPtrW, SetWindowLongW, ShowWindow, GWLP_USERDATA, GWL_EXSTYLE,
    SW_HIDE, SW_SHOW, SW_SHOWNA, WM_USER, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

pub const WM_PIN_ANNOTATE: u32 = WM_USER + 205;
const PIN_CLASS: PCWSTR = w!("Din.PinWindow");
const MAX_HISTORY: usize = 16;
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
        state.image_id = 0;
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

/// 当前打开的全部贴图与各自的状态。调用方不能同时持有另一份状态引用。
unsafe fn pin_states() -> impl Iterator<Item = (HWND, &'static mut PinState)> {
    let hwnds: Vec<HWND> = ACTIVE_PINS.with(|v| v.borrow().clone());
    hwnds.into_iter().filter_map(|hwnd| {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinState;
        ptr.as_mut().map(|state| (hwnd, state))
    })
}

/// 创建独立悬浮贴图窗口（默认采用柔和阴影与浅珠光卡片底座，清晰区分原画面）。
pub fn spawn_pin_window(frame: CapturedFrame) -> Result<(), windows::core::Error> {
    let look = PinLook {
        image_id: 0,
        scale: 1.0,
        opacity: 255,
        collapsed: false,
        topmost: PIN_PREFS.with(|slot| slot.borrow().default_topmost),
    };
    spawn_pin(frame, look).map(|_| ())
}

fn spawn_pin(frame: CapturedFrame, look: PinLook) -> Result<HWND, windows::core::Error> {
    register_pin_class();

    let prefs = PIN_PREFS.with(|slot| *slot.borrow());
    let metrics = PinChromeMetrics::for_style(prefs.elevated_card, prefs.glow_thickness);
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let b = frame.bounds;
    let init_x = b.x - metrics.img_offset_x();
    let init_y = b.y - metrics.img_offset_y();
    let (img_w, img_h) = image_size(&frame, look.scale, look.collapsed);
    let init_w = metrics.total_w(img_w);
    let init_h = metrics.total_h(img_h);

    let state = Box::new(PinState {
        frame,
        image_id: look.image_id,
        scale: look.scale,
        opacity: look.opacity,
        collapsed: look.collapsed,
        topmost: look.topmost,
        elevated_card: prefs.elevated_card,
        glow_thickness: prefs.glow_thickness,
        hovered: false,
        tracking_mouse: false,
    });
    let state_ptr = Box::into_raw(state);

    let ex_style = if look.topmost {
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

    Ok(hwnd)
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

/// 截图时把窗口列表里的贴图换成图片本身的范围，不含四周的阴影。
///
/// 编号改成 0，不去查里面的界面元素：贴图没有元素，而且查询要等本线程回应，正忙着截图时会互相等。
pub fn mark_pins(windows: &mut Vec<SnapWindow>) {
    windows.retain_mut(|w| {
        let Some((hwnd, state)) = unsafe { pin_states() }.find(|(h, _)| h.0 as isize == w.hwnd)
        else {
            return true;
        };
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
            return false;
        }
        let m = state.metrics();
        let (img_w, img_h) = image_size(&state.frame, state.scale, state.collapsed);
        let (x, y) = (rc.left + m.img_offset_x(), rc.top + m.img_offset_y());
        let image = PhysicalRect::new(x, y, img_w as u32, img_h as u32);
        // 露在屏幕里的部分才截得到。
        let Some(shown) = image.intersect(&w.bounds) else {
            return false;
        };
        (w.hwnd, w.bounds) = (0, shown);
        true
    });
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
