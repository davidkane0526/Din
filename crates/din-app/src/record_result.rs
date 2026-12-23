//! 录屏完成后的结果窗口。
//!
//! 形态对齐飞书的录屏预览窗：独立的可缩放 / 可最大化窗口，标题「编辑录屏」，
//! 画面区展示录屏首帧，底部固定操作条 —— 播放（交给系统播放器）、打开文件夹、
//! 复制到剪贴板（右侧主按钮）。最大化后底部操作条仍在。
//!
//! 刻意不内置视频播放器：接入 Media Foundation 拓扑会显著增大单文件体积，
//! 与 Din 的体积目标冲突。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use din_core::{tr, trf};
use din_platform::SurfaceRole;
use din_ui_core::record::result::{
    format_bytes, format_ms, scaled, CardAction, ResultModel, BAR_H,
};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, RestoreDC, SaveDC, SetViewportOrgEx, HDC, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW,
    SetForegroundWindow, ShowWindow, SystemParametersInfoW, CS_HREDRAW, CS_VREDRAW, SM_CXSCREEN,
    SM_CYSCREEN, SPI_GETWORKAREA, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
};

use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_texts_mode, mouse_point,
    track_mouse_leave, window_scale_factor, CursorKind, WM_MOUSELEAVE,
};
use crate::material_host::WindowMaterial;
use crate::text::FontSet;

const CARD_CLASS: windows::core::PCWSTR = w!("Din.RecordResultWindow");
static REGISTER_CARD: Once = Once::new();

/// 窗口初始逻辑尺寸与底部操作条高度（按 DPI 缩放）。
const CARD_W: f32 = 960.0;
const CARD_H: f32 = 620.0;
/// 录屏结果窗口的数据来源。
pub struct RecordResult {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub bytes: u64,
    pub frames: u32,
    pub dropped: u32,
    /// 首帧缩略图（BGRA，`width x height`），按窗口等比铺满画面区。
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
}

struct CardState {
    hwnd: HWND,
    material: WindowMaterial,
    path: PathBuf,
    fonts: FontSet,
    bar_bgra: Vec<u8>,
    tracking: bool,
    ui: ResultModel,
}

thread_local! {
    static ACTIVE_CARD: RefCell<Option<CardState>> = const { RefCell::new(None) };
}

/// 当全局材质或深浅主题变更时，若录屏结果窗已打开则同步刷新背景材质并重绘。
pub fn refresh_material_if_open() {
    let hwnd_opt = ACTIVE_CARD.with(|slot| {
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

/// 显示录屏结果窗口；已有窗口会被替换。
pub fn show(result: RecordResult) {
    close_card();

    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinstance: HINSTANCE = module.into();
    REGISTER_CARD.call_once(|| {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(card_wnd_proc),
            hInstance: hinstance,
            lpszClassName: CARD_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });

    let work = primary_work_area();
    let scale = window_scale_factor(HWND::default());
    let width = scaled(CARD_W, scale).min((work.right - work.left) - scaled(40.0, scale));
    let height = scaled(CARD_H, scale).min((work.bottom - work.top) - scaled(80.0, scale));
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) - height) / 2;

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            CARD_CLASS,
            trw!("编辑录屏", "Screen recording"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(&hinstance),
            None,
        )
    }) else {
        return;
    };

    let name = result
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| result.path.display().to_string());
    let mut meta = trf!(
        "{} · {} · {} 帧",
        "{} · {} · {} frames",
        format_ms(result.duration_ms),
        format_bytes(result.bytes),
        result.frames
    );
    if result.dropped > 0 {
        meta.push_str(&trf!(" · 丢 {} 帧", " · {} dropped", result.dropped));
    }

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let state = CardState {
        hwnd,
        material,
        path: result.path,
        fonts: FontSet::new(scale),
        bar_bgra: vec![0u8; width as usize * scaled(BAR_H, scale) as usize * 4],
        tracking: false,
        ui: ResultModel {
            width,
            height,
            scale,
            name,
            meta,
            thumbnail: result.thumbnail,
            hovered: None,
            copied: false,
        },
    };
    ACTIVE_CARD.with(|slot| *slot.borrow_mut() = Some(state));

    unsafe {
        apply_window_app_icon(hwnd);
        // 先换成自绘标题栏并备好首帧再显示，不会先闪一下系统标题栏。
        crate::glass_host::prepare_for_show(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    ACTIVE_CARD.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.material.refresh();
        }
    });
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn close_card() {
    let old = ACTIVE_CARD.with(|slot| slot.borrow_mut().take());
    if let Some(st) = old {
        let hwnd = st.hwnd;
        drop(st);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        crate::memory::reclaim_after_transient_close();
    }
}

fn primary_work_area() -> RECT {
    let mut rc = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rc as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if ok && rc.right > rc.left && rc.bottom > rc.top {
        rc
    } else {
        RECT {
            left: 0,
            top: 0,
            right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
            bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
        }
    }
}

fn reveal_in_explorer(path: &Path) {
    let mut arg = String::from("/select,");
    arg.push_str(&path.to_string_lossy());
    let _ = Command::new("explorer.exe").arg(arg).spawn();
}

/// 用系统默认播放器打开成品（不内置播放器以保持单文件体积）。
fn play_external(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// 把文件路径以 `CF_HDROP` 写进剪贴板，可被资源管理器 / 飞书 / 微信粘贴为文件。
fn copy_file_to_clipboard(hwnd: HWND, path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let header = std::mem::size_of::<DROPFILES>();
    let total = header + wide.len() * 2;

    unsafe {
        let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, total) else {
            return false;
        };
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
            return false;
        }
        let drop = ptr as *mut DROPFILES;
        (*drop).pFiles = header as u32;
        (*drop).fWide = true.into();
        std::ptr::copy_nonoverlapping(
            wide.as_ptr().cast::<u8>(),
            (ptr as *mut u8).add(header),
            wide.len() * 2,
        );
        let _ = GlobalUnlock(handle);

        if OpenClipboard(hwnd).is_err() {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_HDROP.0 as u32, HANDLE(handle.0)).is_ok();
        let _ = CloseClipboard();
        if !ok {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
        }
        ok
    }
}

fn blit_stage(st: &CardState, hdc: HDC) {
    let translucent = st.material.is_translucent();
    let stage = st.ui.stage_rect();
    let (w, h) = (stage.width as i32, stage.height as i32);
    if w > 0 && h > 0 {
        let buf = st.ui.render_stage(translucent);
        blit_surface_with_texts_mode(hdc, w, h, &buf, &st.fonts, &[], translucent);
    }
}

fn render_bar(st: &mut CardState, hdc: HDC) {
    let (w, bar_h) = (st.ui.width, scaled(BAR_H, st.ui.scale));
    let need = (w as usize) * (bar_h as usize) * 4;
    if st.bar_bgra.len() < need {
        st.bar_bgra = vec![0u8; need];
    }
    let translucent = st.material.is_translucent();
    let texts = st.ui.render_bar(&mut st.bar_bgra, translucent);
    unsafe {
        let saved = SaveDC(hdc);
        let _ = SetViewportOrgEx(hdc, 0, st.ui.bar_top(), None);
        blit_surface_with_texts_mode(hdc, w, bar_h, &st.bar_bgra, &st.fonts, &texts, translucent);
        let _ = RestoreDC(hdc, saved);
    }
}

unsafe extern "system" fn card_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                if let Some(st) = slot.as_mut() {
                    blit_stage(st, hdc);
                    render_bar(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下窗口由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            ACTIVE_CARD.with(|slot| match slot.try_borrow_mut() {
                Ok(mut slot) => {
                    if let Some(st) = slot.as_mut() {
                        blit_stage(st, hdc);
                        render_bar(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as i32;
            let h = ((lparam.0) >> 16) as i32;
            if w > 0 && h > 0 {
                ACTIVE_CARD.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    if let Some(st) = slot.as_mut() {
                        st.ui.width = w;
                        st.ui.height = h;
                        st.material
                            .on_resize(w as u32, h as u32, 96.0 * st.ui.scale);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
                // 走默认处理，让客户区重绘一次，避免最大化后残留旧像素。
                let _ = DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            let changed = ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(st) = slot.as_mut() else {
                    return false;
                };
                if !st.tracking {
                    track_mouse_leave(hwnd);
                    st.tracking = true;
                }
                let hit = st.ui.hit_test(pt);
                if st.ui.hovered != hit {
                    st.ui.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(st) = slot.as_mut() else {
                    return false;
                };
                st.tracking = false;
                let had = st.ui.hovered.is_some();
                st.ui.hovered = None;
                had
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = ACTIVE_CARD.with(|slot| {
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
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let action = ACTIVE_CARD.with(|slot| {
                let slot = slot.borrow();
                let st = slot.as_ref()?;
                st.ui.hit_test(pt)
            });
            match action {
                Some(CardAction::Play) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        play_external(&p);
                    }
                }
                Some(CardAction::Reveal) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        reveal_in_explorer(&p);
                    }
                }
                Some(CardAction::Copy) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        if copy_file_to_clipboard(hwnd, &p) {
                            // 文件已进剪贴板，窗口不再停留；用一条轻提示告知复制成功。
                            close_card();
                            crate::toast::show_pill_toast(
                                tr!("已复制到剪贴板", "Copied to clipboard").into(),
                            );
                        } else {
                            ACTIVE_CARD.with(|slot| {
                                let mut slot = slot.borrow_mut();
                                if let Some(st) = slot.as_mut() {
                                    st.ui.copied = false;
                                    st.ui.meta = tr!(
                                        "复制失败，请用「打开文件夹」",
                                        "Copy failed. Use \"Open folder\" instead."
                                    )
                                    .into();
                                }
                            });
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                None => {}
            }
            LRESULT(0)
        }
        // 仅在结果窗口聚焦时响应 Esc 关闭，避免全局热键拦截其他应用的 Esc。
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_card();
            LRESULT(0)
        }
        WM_CLOSE => {
            close_card();
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
