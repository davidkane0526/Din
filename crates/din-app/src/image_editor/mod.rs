//! 独立「图像编辑」窗口模块（长截图编辑入口，支持条带裁切、框选裁剪、平滑缩放平移与全套矢量标注）。
//!
//! 模块职责拆分：
//! - `din_ui_core::image_editor::state`：纯文档状态机、视口缩放平移变换、条带删减/框选裁剪像素算法与跨标注撤销栈；
//! - `din_ui_core::image_editor::render`：自定义白底标题栏、圆角点阵画布、高清晰度缩放图像 blitter、红色虚线裁切条带与底部工具栏自绘；
//! - mod.rs：Win32 无边框可调整大小窗口生命周期、鼠键/滚轮/IME 交互及贴图/保存/复制导出。

mod backbuffer;
mod input;
mod window;

use self::backbuffer::EditorBackBuffer;
use self::window::editor_wnd_proc;
use crate::floating_ui::Win32Window;
use crate::floating_ui::{apply_rounded_window_region, apply_window_app_icon};
use crate::host::Screen;
use crate::pin;
use crate::text::FontSet;
use crate::toast;
use din_core::ScreenCapture;
use din_core::{tr, trf, CapturedFrame};
use din_platform::{save_png_with_dialog, write_image_to_clipboard, PlatformError};
use din_ui_core::image_editor::interaction::{DeferredAction, EditorModel};
use din_ui_core::image_editor::render::{refresh_editor_theme, CompositeCache};
use din_ui_core::window::FloatingWindow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;
use tracing::{error, info};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClientRect, RegisterClassW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SW_MINIMIZE, SW_SHOW, WNDCLASSW,
    WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_THICKFRAME,
};

const EDITOR_CLASS: PCWSTR = w!("Din.ImageEditorWindow");
static REGISTER_CLASS: Once = Once::new();
static ACTIVE_EDITOR_COUNT: AtomicUsize = AtomicUsize::new(0);
const WM_EDITOR_THEME_CHANGED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x3A1;

/// 深浅主题变化后让所有打开的编辑窗口整窗重绘。
pub fn refresh_theme_if_open() {
    refresh_editor_theme();
    unsafe {
        let mut after = HWND::default();
        while let Ok(hwnd) =
            windows::Win32::UI::WindowsAndMessaging::FindWindowExW(None, after, EDITOR_CLASS, None)
        {
            if hwnd.0.is_null() {
                break;
            }
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_EDITOR_THEME_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
            after = hwnd;
        }
    }
}

/// 返回当前处于打开状态的图像编辑窗口数量（供空闲内存回收协调使用）。
pub fn active_count() -> usize {
    ACTIVE_EDITOR_COUNT.load(Ordering::Relaxed)
}

struct EditorWinState {
    fonts: FontSet,
    backbuffer: Option<EditorBackBuffer>,
    backbuffer_ready: bool,
    chrome_dirty: bool,
    canvas_dirty: bool,
    full_invalidated: bool,
    canvas_invalidated: bool,
    cache: CompositeCache,
    tracking: bool,
    ui: EditorModel,
}

impl EditorWinState {
    fn ensure_backbuffer(&mut self) -> bool {
        let target = (self.ui.width.max(1), self.ui.height.max(1));
        if self.backbuffer.as_ref().is_some_and(|b| b.size() == target) {
            return true;
        }
        match EditorBackBuffer::new(target.0, target.1) {
            Ok(bb) => {
                self.backbuffer = Some(bb);
                self.backbuffer_ready = false;
                self.chrome_dirty = true;
                self.canvas_dirty = true;
                true
            }
            Err(err) => {
                error!("failed to allocate image editor backbuffer: {err}");
                false
            }
        }
    }

    fn request_full_repaint(&mut self, hwnd: HWND) {
        self.chrome_dirty = true;
        self.canvas_dirty = true;
        if !self.full_invalidated {
            self.full_invalidated = true;
            self.canvas_invalidated = true;
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    fn request_canvas_repaint(&mut self, hwnd: HWND) {
        self.canvas_dirty = true;
        if !self.full_invalidated && !self.canvas_invalidated {
            self.canvas_invalidated = true;
            let pr = self.ui.layout.canvas_paint_rect();
            let rc = RECT {
                left: pr.x,
                top: pr.y,
                right: pr.right(),
                bottom: pr.bottom(),
            };
            unsafe {
                let _ = InvalidateRect(hwnd, Some(&rc), false);
            }
        }
    }
}

/// 打开独立的现代图像编辑窗口，默认以最佳自适应缩放居中展示并进入条带裁切模式。
pub fn open_image_editor(frame: CapturedFrame) -> Result<(), PlatformError> {
    let hinst = unsafe { GetModuleHandleW(None)? };
    REGISTER_CLASS.call_once(|| {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(editor_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: EDITOR_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });

    let work = Screen.primary_work_area();
    let work_w = (work.width as i32).max(800);
    let work_h = (work.height as i32).max(600);
    let scale = Win32Window(HWND::default()).scale_factor();

    let ideal_w = ((work_w as f32 * 0.72).round() as i32)
        .clamp((860.0 * scale).round() as i32, (work_w - 64).max(760));
    let ideal_h = ((work_h as f32 * 0.80).round() as i32)
        .clamp((620.0 * scale).round() as i32, (work_h - 64).max(540));
    let win_w = ideal_w.min(work_w - 32).max(720);
    let win_h = ideal_h.min(work_h - 32).max(480);
    let x = work.x + (work_w - win_w) / 2;
    let y = work.y + (work_h - win_h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            EDITOR_CLASS,
            trw!("Din 图像编辑", "Din image editor"),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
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
    apply_rounded_window_region(hwnd, win_w, win_h, (10.0 * scale).round() as i32);

    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let backbuffer = EditorBackBuffer::new(cw, ch).ok();
    let state = Box::new(RefCell::new(EditorWinState {
        fonts: FontSet::new(scale),
        backbuffer,
        backbuffer_ready: false,
        chrome_dirty: true,
        canvas_dirty: true,
        full_invalidated: false,
        canvas_invalidated: false,
        cache: CompositeCache::default(),
        tracking: false,
        ui: EditorModel::new(frame, scale, cw, ch),
    }));
    let ptr = Box::into_raw(state);

    ACTIVE_EDITOR_COUNT.fetch_add(1, Ordering::Relaxed);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }

    info!(width = win_w, height = win_h, "opened image editor window");
    Ok(())
}

fn execute_deferred(hwnd: HWND, action: DeferredAction) {
    match action {
        DeferredAction::None => {}
        DeferredAction::Close => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        DeferredAction::Minimize => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        DeferredAction::SetTopmost(topmost) => unsafe {
            let after = if topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = InvalidateRect(hwnd, None, false);
        },
        DeferredAction::Pin(frame) => {
            if let Err(err) = pin::spawn_pin_window(frame) {
                error!("failed to pin edited image: {err}");
            } else {
                toast::show_toast(
                    tr!("已贴图到桌面", "Pinned to desktop").into(),
                    tr!(
                        "可拖动、缩放或右键管理贴图",
                        "Drag, zoom or right-click the pin to manage it"
                    )
                    .into(),
                    None,
                );
            }
        }
        DeferredAction::Save(frame) => match save_png_with_dialog(hwnd, &frame) {
            Ok(Some(path)) => {
                info!(?path, "saved edited image PNG");
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(tr!("已保存图片", "Image saved"))
                    .to_string();
                toast::show_toast(
                    tr!("图片已保存", "Image saved").into(),
                    trf!(
                        "{name} · 点击打开位置",
                        "{name} · Click to open its location"
                    ),
                    Some(path),
                );
            }
            Ok(None) => {}
            Err(err) => error!("failed to save edited image PNG: {err}"),
        },
        DeferredAction::Copy(frame) => match write_image_to_clipboard(&frame) {
            Ok(()) => {
                info!(
                    width = frame.width(),
                    height = frame.height(),
                    "copied edited image to clipboard"
                );
                toast::show_toast(
                    tr!("已复制到剪贴板", "Copied to clipboard").into(),
                    trf!(
                        "{} × {} 像素",
                        "{} × {} pixels",
                        frame.width(),
                        frame.height()
                    ),
                    None,
                );
            }
            Err(err) => error!("failed to copy edited image: {err}"),
        },
    }
}
