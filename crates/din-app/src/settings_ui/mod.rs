//! 现代化自绘设置中心窗口模块。
//!
//! 职责划分：
//! - `mod.rs`：窗口生命周期、Win32 消息循环、滚动条拖拽、热键录制、定时器（提示淡出与重置二次确认）、
//!   模态文件/目录浏览与配置导入导出调度，以及单行原生 `EDIT` 子类化；
//! - [`controls`]：复选框/下拉/输入框/只读路径预览公共表单控件、吸顶标题栏、现代半透明滚动条与下拉浮层绘制；
//! - [`pages`]：8 个侧边栏分页（系统、截图与贴图、标注、保存、文字识别、快捷键、配置迁移、关于）的内容布局与绘制。

mod actions;
mod click;
#[cfg(feature = "ui-snapshots")]
mod debug;
mod keys;
mod mouse;
mod update;
mod window;

use self::actions::{persist_config, set_notice};
use self::click::on_left_down;
#[cfg(feature = "ui-snapshots")]
pub use self::debug::{
    debug_close, debug_open_dropdown, debug_pick_language, debug_search, debug_select_tab,
    debug_show_update, debug_tab_count, debug_with_config,
};
use self::keys::{apply_edit_text, handle_settings_key, on_char, on_edit_command, on_key_down};
use self::mouse::{on_left_up, on_mouse_move, on_set_cursor, on_wheel};
use self::update::poll_update_events;
pub use self::update::{refresh_update_badge, sync_external_update_prefs};
use self::window::take_foreground;
pub use self::window::{
    open_settings_about, open_settings_window, refresh_language_if_open, refresh_material_if_open,
};
use crate::config::AppConfig;
use crate::floating_ui::{blit_surface_with_overlay_mode, WM_MOUSELEAVE};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::FontSet;
use crate::updater::cached_available_update;
use din_core::{tr, trf};
use din_ocr::create_engine;
pub use din_ui_core::settings::ActiveHotkeys;
use din_ui_core::settings::*;
use std::cell::RefCell;
use std::sync::mpsc::Receiver;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, GetStockObject, InvalidateRect, SetBkColor, SetTextColor,
    HBRUSH, HDC, HFONT, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT, VK_SNAPSHOT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST,
    MINMAXINFO, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WM_CHAR, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_USER,
};

const SETTINGS_CLASS: windows::core::PCWSTR = w!("Din.SettingsWindow");
const WM_AI_TEST_DONE: u32 = WM_USER + 61;
const WM_ADMIN_AUTOSTART_DONE: u32 = WM_USER + 62;

/// 设置页内检查更新导致新版本状态变化时，通知主控制器刷新托盘提示。
pub const WM_UPDATE_STATE_CHANGED: u32 = WM_USER + 142;
const TIMER_UPDATE: usize = 103;

/// 更新进行中的轮询间隔，同时驱动按钮内的进度动画。
const UPDATE_TICK_MS: u32 = 33;
const TIMER_ENSURE_VISIBLE: usize = 104;
const EM_SETSEL: u32 = 0x00B1;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const TIMER_NOTICE_HIDE: usize = 101;
const TIMER_RESET_CONFIRM: usize = 102;
const NOTICE_DURATION_MS: u32 = 3500;
const RESET_CONFIRM_DURATION_MS: u32 = 3500;

struct SettingsState {
    hwnd: HWND,
    ui: SettingsModel,
    inline_edit: HWND,
    inline_edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    material: WindowMaterial,
    /// 伴生材质首帧未合成上屏前先不透明呈现，避免透明到磨砂的可见过渡。
    syncing_edit: bool,
    fonts: FontSet,
    bgra: Vec<u8>,
    update_events: Option<Receiver<UpdateEvent>>,
    on_saved: Box<dyn Fn(AppConfig) -> (ActiveHotkeys, Option<String>)>,
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
    static CONTROLLER_HWND: RefCell<HWND> = const { RefCell::new(HWND(std::ptr::null_mut())) };
}

/// 绑定主控制器窗口句柄，用于更新状态变更后同步刷新托盘提示。
pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.with(|slot| *slot.borrow_mut() = hwnd);
}

/// 当前设置中心窗口是否处于打开状态。
pub fn is_open() -> bool {
    SETTINGS_WIN.with(|slot| slot.borrow().is_some())
}

/// 当前设置中心是否正在录制全局快捷键。
pub fn is_recording_hotkey() -> bool {
    SETTINGS_WIN.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|st| st.ui.recording_hotkey.is_some())
    })
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let (bg_col, fg_col, brush_opt) = SETTINGS_WIN.with(|slot| {
                if let Ok(guard) = slot.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        let p = active_palette(st.material.is_translucent());
                        let b = (!st.edit_bg_brush.is_invalid()).then_some(st.edit_bg_brush);
                        return (p.edit_bg_colorref, p.edit_fg_colorref, b);
                    }
                }
                (0x00FF_FFFF, 0x0029_231F, None)
            });
            SetBkColor(hdc, COLORREF(bg_col));
            SetTextColor(hdc, COLORREF(fg_col));
            let ret = brush_opt
                .map(|b| b.0 as isize)
                .unwrap_or_else(|| GetStockObject(WHITE_BRUSH).0 as isize);
            LRESULT(ret)
        }
        WM_COMMAND => on_edit_command(hwnd, wparam, lparam),
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let s = SETTINGS_WIN
                .with(|slot| slot.borrow().as_ref().map(|st| st.ui.scale))
                .unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (780.0 * s).round() as i32;
            mmi.ptMinTrackSize.y = (520.0 * s).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => on_size(hwnd, lparam),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    render_settings(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            SETTINGS_WIN.with(|slot| match slot.try_borrow_mut() {
                Ok(mut st) => {
                    if let Some(st) = st.as_mut() {
                        render_settings(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => on_mouse_move(hwnd, lparam),
        WM_LBUTTONUP => on_left_up(hwnd),
        WM_TIMER => on_timer(hwnd, wparam),
        WM_MOUSELEAVE => {
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.ui.tracking = false;
                    if st.ui.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_AI_TEST_DONE => on_ai_test_done(hwnd, lparam),
        WM_ADMIN_AUTOSTART_DONE => on_admin_autostart_done(hwnd, lparam),
        WM_CLOSE
            if SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.ui.update_installing)
            }) =>
        {
            LRESULT(0)
        }
        WM_SETCURSOR => on_set_cursor(hwnd, msg, wparam, lparam),
        WM_MOUSEWHEEL => on_wheel(hwnd, wparam),
        WM_LBUTTONDOWN => on_left_down(hwnd, lparam),
        WM_CHAR => on_char(hwnd, msg, wparam, lparam),
        WM_KEYDOWN | WM_SYSKEYDOWN => on_key_down(hwnd, msg, wparam, lparam),
        // Windows 下 PrintScreen (VK_SNAPSHOT) 仅触发 WM_KEYUP / WM_SYSKEYUP，不会触发 WM_KEYDOWN。
        WM_KEYUP | WM_SYSKEYUP if wparam.0 as u16 == VK_SNAPSHOT.0 => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let handled = SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.ui.recording_hotkey.is_some())
            }) && handle_settings_key(hwnd, VK_SNAPSHOT.0, ctrl, alt, shift);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_UPDATE);
            let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
            let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
            let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
            let handles = SETTINGS_WIN.with(|slot| {
                slot.borrow_mut()
                    .take()
                    .map(|st| (st.inline_edit_font, st.edit_bg_brush))
            });
            if let Some((f, b)) = handles {
                let _ = DeleteObject(f);
                if !b.is_invalid() {
                    let _ = DeleteObject(b);
                }
            }
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 只在「文字识别」页探测，探测要访问磁盘。
fn ocr_engine_status(ui: &SettingsModel) -> OcrEngineStatus {
    if ui.tab != SettingsTab::Ocr {
        return OcrEngineStatus::default();
    }
    let ocr_cfg = crate::ocr_config::ocr_config(&ui.config);
    OcrEngineStatus {
        ready: create_engine(&ocr_cfg).is_available(),
        native_direct: ui.config.ocr_engine == "local"
            && ui.config.local_ocr_bridge.trim().is_empty()
            && din_ocr::LocalOcrEngine::new(ocr_cfg.local.clone())
                .native_launch_spec()
                .is_some(),
    }
}

fn render_settings(st: &mut SettingsState, hdc: HDC) {
    let (w, h) = (st.ui.width, st.ui.height);
    if w <= 0 || h <= 0 {
        return;
    }
    st.bgra.resize((w as usize) * (h as usize) * 4, 0);
    let translucent = st.material.is_translucent();
    let (material_status, material_ok) = st.material.status_brief();
    // 下拉框展开时不能换，不然点到的不是看到的那一项。
    if st.ui.tab == SettingsTab::Ocr && st.ui.open_dropdown.is_none() {
        st.ui.plugins = din_core::find_plugins(&AppConfig::plugins_dir());
    }
    let env = RenderEnv {
        translucent,
        material_status: &material_status,
        material_ok,
        version: CURRENT_VERSION,
        ocr: ocr_engine_status(&st.ui),
    };
    let texts = st.ui.render_content(&mut st.bgra, &env);
    let has_cached_update = cached_available_update().is_some();
    let mut overlay_hits = Vec::new();
    blit_surface_with_overlay_mode(
        hdc,
        w,
        h,
        &st.bgra,
        &st.fonts,
        &texts,
        translucent,
        |surface, texts| {
            overlay_hits = st
                .ui
                .render_overlay(translucent, has_cached_update, surface, texts);
        },
    );
    st.ui.hits.extend(overlay_hits);
}

/// 窗口尺寸变化：重排并收起输入框。
unsafe fn on_size(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let nw = (lparam.0 & 0xFFFF) as i16 as i32;
    let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut hide_edit: Option<HWND> = None;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if nw > 0 && nh > 0 {
                st.ui.width = nw;
                st.ui.height = nh;
                st.ui.open_dropdown = None;
                st.material
                    .on_resize(nw as u32, nh as u32, 96.0 * st.ui.scale);
                if let Some(inp) = st.ui.focused_input.take() {
                    apply_edit_text(st, inp);
                    hide_edit = Some(st.inline_edit);
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
    if let Some(ed) = hide_edit {
        let _ = ShowWindow(ed, SW_HIDE);
    }
    LRESULT(0)
}

/// 更新动画、首帧兜底与提示的收起。
unsafe fn on_timer(hwnd: HWND, wparam: WPARAM) -> LRESULT {
    let timer_id = wparam.0;
    if timer_id == TIMER_UPDATE {
        return poll_update_events(hwnd);
    }
    if timer_id == TIMER_ENSURE_VISIBLE {
        if crate::first_frame::is_waiting(hwnd) {
            let _ = SetTimer(hwnd, TIMER_ENSURE_VISIBLE, 15, None);
            return LRESULT(0);
        }
        let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        let vis = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool();
        if !vis || fg != hwnd {
            if !vis {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            take_foreground(hwnd);
            crate::glass_host::present_now(hwnd);
        }
        SETTINGS_WIN.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if st.ui.width > 0 && st.ui.height > 0 {
                        st.material.on_resize(
                            st.ui.width as u32,
                            st.ui.height as u32,
                            96.0 * st.ui.scale,
                        );
                    }
                    st.material.sync();
                }
            }
        });
        return LRESULT(0);
    }
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if timer_id == TIMER_NOTICE_HIDE {
                let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
                if st.ui.recording_hotkey.is_none() && st.ui.saved_notice.take().is_some() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if timer_id == TIMER_RESET_CONFIRM {
                let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
                if st.ui.confirm_reset {
                    st.ui.confirm_reset = false;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
        }
    });
    LRESULT(0)
}

/// AI 接口测试结果。
unsafe fn on_ai_test_done(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    if lparam.0 != 0 {
        let res = Box::from_raw(lparam.0 as *mut Result<String, String>);
        SETTINGS_WIN.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.ui.ai_testing = false;
                st.ui.ai_test_status = Some(match *res {
                    Ok(reply) => {
                        let preview: String = reply.chars().take(24).collect();
                        (
                            true,
                            trf!(
                                "✓ 连接成功（模型响应：{preview}）",
                                "✓ Connected (reply: {preview})"
                            ),
                        )
                    }
                    Err(err) => (false, format!("✗ {err}")),
                });
                let _ = InvalidateRect(hwnd, None, false);
            }
        });
    }
    LRESULT(0)
}

/// 管理员自启动切换结果。
unsafe fn on_admin_autostart_done(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    if lparam.0 != 0 {
        let payload = Box::from_raw(lparam.0 as *mut (bool, Result<(), String>));
        let (desired, result) = *payload;
        SETTINGS_WIN.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.ui.admin_autostart_busy = false;
                match result {
                    Ok(()) => {
                        st.ui.config.admin_auto_start = desired;
                        let notice = if desired {
                            tr!(
                                "已开启管理员开机自启动（登录时免 UAC）",
                                "Administrator startup is on (no UAC prompt at sign-in)"
                            )
                        } else {
                            tr!("已关闭管理员开机自启动", "Administrator startup is off")
                        };
                        persist_config(st, notice, true);
                    }
                    Err(msg) => {
                        set_notice(st, NoticeKind::Warning, msg, true);
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
        });
    }
    LRESULT(0)
}
