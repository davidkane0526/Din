use std::cell::RefCell;
use std::sync::Arc;

use din_core::tr;
use din_platform::{save_png_with_dialog, write_image_to_clipboard, PlatformError, SurfaceRole};
use din_ui_core::archive;
use din_ui_core::history_view::{HistoryControl, HistoryModel};
use tracing::error;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, HDC, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, PostMessageW, RegisterClassW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW,
    MINMAXINFO, SW_SHOW, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PRINTCLIENT, WM_SETCURSOR, WM_SIZE,
    WM_USER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_texts_mode, monitor_work_area_at_cursor,
    mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE,
};
use crate::history::HistoryStore;
use crate::material_host::WindowMaterial;
use crate::pin;
use crate::text::FontSet;
use din_ui_core::window::FloatingWindow;

const HISTORY_CLASS: windows::core::PCWSTR = w!("Din.HistoryWindow");
/// 后台读好了一张缩略图。
const WM_HISTORY_THUMB: u32 = WM_USER + 150;
/// 刚截的图已经写进历史。
const WM_HISTORY_SYNC: u32 = WM_USER + 151;

struct HistoryWinState {
    hwnd: HWND,
    material: WindowMaterial,
    fonts: FontSet,
    bgra: Vec<u8>,
    tracking: bool,
    ui: HistoryModel,
}

thread_local! {
    static HISTORY_WIN: RefCell<Option<HistoryWinState>> = const { RefCell::new(None) };
}

/// 当前历史记录窗口是否处于打开状态。
pub fn is_open() -> bool {
    HISTORY_WIN.with(|slot| slot.borrow().is_some())
}

/// 当全局材质或深浅主题变更时，若历史窗口已打开则同步刷新背景材质并重绘。
pub fn refresh_material_if_open() {
    let hwnd_opt = HISTORY_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.material.refresh();
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面语言切换后更新窗口标题；重绘由材质刷新统一完成。
pub fn refresh_language_if_open() {
    if let Some(hwnd) = HISTORY_WIN.with(|slot| slot.borrow().as_ref().map(|st| st.hwnd)) {
        unsafe {
            let _ = SetWindowTextW(hwnd, trw!("Din 截图历史", "Din screenshot history"));
        }
    }
}

/// 数据目录迁移或切换后，若历史窗口当前已打开则重新绑定至新目录并刷新视图。
pub fn refresh_if_open() {
    let hwnd_opt = HISTORY_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.ui.store = HistoryStore::open_default();
        st.ui.reload();
        st.ui.toast = None;
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 打开或前置统一主题自绘的现代化缩略图截图历史中心。
pub fn open_history_window() -> Result<(), PlatformError> {
    let existing = HISTORY_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        HISTORY_WIN.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.ui.reload();
                st.ui.toast = None;
            }
        });
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
        sync_after_archive(hwnd);
        return Ok(());
    }

    let hinst = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(history_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: HISTORY_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    // 在鼠标所在显示器的工作区居中，副屏上打开历史不再跳回主屏。
    let work = monitor_work_area_at_cursor();
    let (sx, sy) = (work.width as i32, work.height as i32);
    let scale = Win32Window(HWND::default()).scale_factor();
    let win_w = ((860.0 * scale).round() as i32).min(sx - 64).max(700);
    let win_h = ((600.0 * scale).round() as i32).min(sy - 80).max(480);
    let x = work.x + ((sx - win_w) / 2).max(16);
    let y = work.y + ((sy - win_h) / 2).max(16);

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            HISTORY_CLASS,
            trw!("Din 截图历史", "Din screenshot history"),
            // 先隐藏创建：换成自绘标题栏并备好首帧后再显示，不会先闪一下系统标题栏。
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )?
    };
    apply_window_app_icon(hwnd);

    let scale = Win32Window(hwnd).scale_factor();
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let raw = hwnd.0 as isize;
    let notify = Arc::new(move || post(raw, WM_HISTORY_THUMB));
    let state = HistoryWinState {
        hwnd,
        material,
        fonts: FontSet::new(scale),
        bgra: vec![0u8; (cw as usize) * (ch as usize) * 4],
        tracking: false,
        ui: HistoryModel::new(HistoryStore::open_default(), scale, (cw, ch), notify),
    };

    HISTORY_WIN.with(|slot| {
        *slot.borrow_mut() = Some(state);
    });

    crate::glass_host::prepare_for_show(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    HISTORY_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.material.on_shown(st.ui.width, st.ui.height, st.ui.scale);
        }
    });
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
    sync_after_archive(hwnd);
    Ok(())
}

/// 从后台线程通知窗口；窗口已关闭时消息直接丢掉。
fn post(hwnd: isize, msg: u32) {
    unsafe {
        let _ = PostMessageW(HWND(hwnd as *mut _), msg, WPARAM(0), LPARAM(0));
    }
}

/// 刚截的图可能还在后台写：窗口不等它，写完再补进列表。
fn sync_after_archive(hwnd: HWND) {
    if archive::is_idle() {
        return;
    }
    let raw = hwnd.0 as isize;
    din_core::background(move || {
        archive::wait_idle();
        post(raw, WM_HISTORY_SYNC);
    });
}

fn render_history(st: &mut HistoryWinState, hdc: HDC) {
    let (w, h) = (st.ui.width, st.ui.height);
    if w <= 0 || h <= 0 {
        return;
    }
    st.bgra.resize((w as usize) * (h as usize) * 4, 0);
    let translucent = st.material.is_translucent();
    let texts = st.ui.render(&mut st.bgra, translucent);
    blit_surface_with_texts_mode(hdc, w, h, &st.bgra, &st.fonts, &texts, translucent);
}

unsafe extern "system" fn history_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let s = HISTORY_WIN
                .with(|slot| slot.borrow().as_ref().map(|st| st.ui.scale))
                .unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (680.0 * s).round() as i32;
            mmi.ptMinTrackSize.y = (460.0 * s).round() as i32;
            LRESULT(0)
        }
        WM_HISTORY_THUMB | WM_HISTORY_SYNC => {
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if msg == WM_HISTORY_SYNC {
                        st.ui.sync();
                    } else {
                        st.ui.take_thumbs();
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as i16 as i32;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if nw > 0 && nh > 0 {
                        st.ui.width = nw;
                        st.ui.height = nh;
                        st.material
                            .on_resize(nw as u32, nh as u32, 96.0 * st.ui.scale);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    render_history(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            HISTORY_WIN.with(|slot| match slot.try_borrow_mut() {
                Ok(mut st) => {
                    if let Some(st) = st.as_mut() {
                        render_history(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if !st.tracking {
                        track_mouse_leave(hwnd);
                        st.tracking = true;
                    }
                    let next = st.ui.hit(pt);
                    if next != st.ui.hovered {
                        st.ui.hovered = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.tracking = false;
                    if st.ui.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = HISTORY_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.ui.hovered.is_some())
            });
            if apply_cursor(if over {
                CursorKind::Hand
            } else {
                CursorKind::Arrow
            }) {
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let step = (56.0 * st.ui.scale).round() as i32;
                    let next = (st.ui.scroll_y - delta.signum() * step).clamp(0, st.ui.max_scroll);
                    if next != st.ui.scroll_y {
                        st.ui.scroll_y = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let pt = mouse_point(lparam);
            let frame = HISTORY_WIN.with(|slot| {
                let mut borrow = slot.borrow_mut();
                let st = borrow.as_mut()?;
                if let Some(HistoryControl::Card(i)) = st.ui.hit(pt) {
                    st.ui.selected = Some(i);
                    return st.ui.selected_frame();
                }
                None
            });
            if let Some(f) = frame {
                if let Err(err) = pin::spawn_pin_window(f) {
                    error!("failed to pin history image: {err}");
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let action = HISTORY_WIN.with(|slot| {
                let mut borrow = slot.borrow_mut();
                let st = borrow.as_mut()?;
                let hit = st.ui.hit(pt)?;
                match hit {
                    HistoryControl::Card(i) => {
                        st.ui.selected = Some(i);
                        st.ui.toast = None;
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::Refresh => {
                        st.ui.reload();
                        sync_after_archive(hwnd);
                        st.ui.toast = Some(tr!("已刷新历史列表", "History refreshed"));
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::ClearAll => {
                        st.ui.clear();
                        st.ui.toast = Some(tr!("已清空历史记录", "History cleared"));
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::Delete => {
                        if st.ui.delete_selected() {
                            st.ui.toast = Some(tr!("已删除选中记录", "Screenshot deleted"));
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        None
                    }
                    HistoryControl::Pin | HistoryControl::Copy | HistoryControl::Save => {
                        st.ui.selected_frame().map(|f| (hit, f))
                    }
                }
            });

            if let Some((act, frame)) = action {
                match act {
                    HistoryControl::Pin => {
                        if let Err(err) = pin::spawn_pin_window(frame) {
                            error!("failed to pin history image: {err}");
                        }
                    }
                    HistoryControl::Copy => {
                        if let Err(err) = write_image_to_clipboard(&frame) {
                            error!("failed to copy history image: {err}");
                        } else {
                            HISTORY_WIN.with(|slot| {
                                if let Some(st) = slot.borrow_mut().as_mut() {
                                    st.ui.toast =
                                        Some(tr!("已复制到剪贴板", "Copied to clipboard"));
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            });
                        }
                    }
                    HistoryControl::Save => {
                        if let Err(err) = save_png_with_dialog(hwnd, &frame) {
                            error!("failed to save history image: {err}");
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            HISTORY_WIN.with(|slot| {
                slot.borrow_mut().take();
            });
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
