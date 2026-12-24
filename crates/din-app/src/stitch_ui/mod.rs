mod auto_scroll;
mod bar;
mod popup;
mod preview;

use self::auto_scroll::AutoScrollController;
use self::bar::{bar_wnd_proc, present_stitch_bar};
#[cfg(feature = "ui-snapshots")]
pub use self::popup::debug_open_popup;
use self::popup::{popup_wnd_proc, render_direction_popup};
use self::preview::preview_wnd_proc;
use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    compute_floating_bar_pos, FloatingTooltip, GlobalEscGuard, HollowFrameWindow, PopoverPlacement,
};
use crate::host::Screen;
use crate::material_host::WindowMaterial;
use crate::text::FontSet;
use crate::theme::ACCENT;
use din_core::ScreenCapture;
use din_core::{CapturedFrame, PhysicalRect};
use din_platform::{PlatformError, SurfaceRole};
use din_stitch::{ScrollStitcher, StitchDirection};
use din_ui_core::stitch::*;
use din_ui_core::window::FloatingWindow;
use std::cell::RefCell;
use std::time::Instant;
use tracing::info;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetSystemMetrics, KillTimer, RegisterClassW, SetTimer,
    CS_HREDRAW, CS_VREDRAW, SM_CXSCREEN, SM_CYSCREEN, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const STITCH_BAR_CLASS: windows::core::PCWSTR = w!("Din.StitchBarWindow");
const STITCH_PREVIEW_CLASS: windows::core::PCWSTR = w!("Din.StitchPreviewWindow");
const STITCH_POPUP_CLASS: windows::core::PCWSTR = w!("Din.StitchPopupWindow");
const TIMER_CAPTURE: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_ESC_STITCH: i32 = 0x5101;
const CAPTURE_TICK_MS: u32 = 80;
const ANIM_TICK_MS: u32 = 50;

struct StitchSessionState {
    rect: PhysicalRect,
    frame: HollowFrameWindow,
    bar_hwnd: HWND,
    material: WindowMaterial,
    preview_hwnd: HWND,
    popup_hwnd: HWND,
    tooltip: FloatingTooltip,
    esc_guard: GlobalEscGuard,
    layout: StitchBarLayout,
    preview: PreviewMetrics,
    fonts: FontSet,
    bgra: Vec<u8>,
    preview_bgra: Vec<u8>,
    direction: StitchDirection,
    stitcher: ScrollStitcher,
    auto_scroll: AutoScrollController,
    capture_err_logged: bool,
    scroll_anim_phase: f32,
    hovered: Option<StitchBtn>,
    hovering_grip: bool,
    dragging_bar: bool,
    tracking_mouse: bool,
    popup_open: bool,
    popup_placement: Option<PopoverPlacement>,
    popup_hovered: Option<usize>,
    tracking_popup: bool,
}

thread_local! {
    static ACTIVE_STITCH: RefCell<Option<StitchSessionState>> = const { RefCell::new(None) };
}

/// 当前是否存在正在运行的长截图会话。
pub fn is_active() -> bool {
    ACTIVE_STITCH.with(|slot| slot.borrow().is_some())
}

/// 启动长截图悬浮框、侧边实时缩略图预览窗与自绘白底圆角工具栏
pub fn spawn_stitch_session(rect: PhysicalRect) -> Result<(), PlatformError> {
    close_active_stitch();

    // 等待 DWM 完成上一帧合成，确保刚关闭的全屏截图蒙层已从桌面表面移除，避免首帧误抓暗色蒙层残影。
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }

    let first_frame = Screen
        .capture_region(rect)
        .map_err(|_| windows::core::Error::from_win32())?;
    let direction = StitchDirection::Vertical;
    let stitcher = ScrollStitcher::with_direction(&first_frame, direction);

    let frame = HollowFrameWindow::new(rect, ACCENT)?;
    let scale = Win32Window(frame.hwnd()).scale_factor();
    let layout = StitchBarLayout::compute(scale);
    let (bar_x, bar_y) = compute_floating_bar_pos(rect, layout.width, layout.m.bar_h, scale);
    let bar_rect = PhysicalRect::new(bar_x, bar_y, layout.width as u32, layout.m.bar_h as u32);

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let preview = PreviewMetrics::compute(rect, direction, scale, bar_rect, screen_w, screen_h);

    let hinstance = unsafe { GetModuleHandleW(None)? };
    let bar_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(bar_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: STITCH_BAR_CLASS,
        ..Default::default()
    };
    let preview_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(preview_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: STITCH_PREVIEW_CLASS,
        ..Default::default()
    };
    let popup_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(popup_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: STITCH_POPUP_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&bar_wc);
        RegisterClassW(&preview_wc);
        RegisterClassW(&popup_wc);
    }

    let bar_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            STITCH_BAR_CLASS,
            trw!("Din 长截图", "Din scrolling capture"),
            WS_POPUP | WS_VISIBLE,
            bar_x,
            bar_y,
            layout.width,
            layout.m.bar_h,
            None,
            None,
            hinstance,
            None,
        )?
    };

    let preview_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            STITCH_PREVIEW_CLASS,
            w!(""),
            WS_POPUP | WS_VISIBLE,
            preview.x,
            preview.y,
            preview.width,
            preview.height,
            None,
            None,
            hinstance,
            None,
        )?
    };

    let popup_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            STITCH_POPUP_CLASS,
            w!(""),
            WS_POPUP,
            bar_x,
            bar_y,
            1,
            1,
            None,
            None,
            hinstance,
            None,
        )?
    };

    let esc_guard = GlobalEscGuard::register(bar_hwnd, HOTKEY_ESC_STITCH);
    let tooltip = FloatingTooltip::new(scale)?;
    // 仅排除悬浮控制窗（HollowFrameWindow 已通过镂空 HRGN 严格位于选区外，避免 Win10 抓屏异常）；
    // exclude_window_from_capture 内部会检测 Win10 2004+，旧版系统自动跳过以防黑块。
    for aux_hwnd in [bar_hwnd, preview_hwnd, popup_hwnd, tooltip.hwnd()] {
        Win32Window(aux_hwnd).exclude_from_capture();
    }
    let mut material = WindowMaterial::new_floating(bar_hwnd, SurfaceRole::Menu, 10.0, 24.0, true);
    material.on_resize(layout.width as u32, layout.m.bar_h as u32, 96.0 * scale);
    material.set_visible(true);
    let bgra = vec![0u8; (layout.width as usize) * (layout.m.bar_h as usize) * 4];
    let preview_bgra = vec![0u8; preview.max_buffer_bytes()];
    let fonts = FontSet::new(scale);

    ACTIVE_STITCH.with(|slot| {
        let mut guard = slot.borrow_mut();
        *guard = Some(StitchSessionState {
            rect,
            frame,
            bar_hwnd,
            material,
            preview_hwnd,
            popup_hwnd,
            tooltip,
            esc_guard,
            layout,
            preview,
            fonts,
            bgra,
            preview_bgra,
            direction,
            stitcher,
            auto_scroll: AutoScrollController::new(Instant::now()),
            capture_err_logged: false,
            scroll_anim_phase: 0.0,
            hovered: None,
            hovering_grip: false,
            dragging_bar: false,
            tracking_mouse: false,
            popup_open: false,
            popup_placement: None,
            popup_hovered: None,
            tracking_popup: false,
        });
        if let Some(state) = guard.as_mut() {
            present_stitch_bar(state, Some((bar_x, bar_y)));
        }
    });

    unsafe {
        SetTimer(bar_hwnd, TIMER_CAPTURE, CAPTURE_TICK_MS, None);
        let _ = InvalidateRect(preview_hwnd, None, false);
    }

    info!(
        width = rect.width,
        height = rect.height,
        "started long screenshot session"
    );
    Ok(())
}

fn close_active_stitch() {
    let old = ACTIVE_STITCH.with(|slot| slot.borrow_mut().take());
    if let Some(mut state) = old {
        state.auto_scroll.stop();
        state.material.set_visible(false);
        unsafe {
            let _ = KillTimer(state.bar_hwnd, TIMER_CAPTURE);
            let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
            let _ = DestroyWindow(state.popup_hwnd);
            let _ = DestroyWindow(state.preview_hwnd);
            let _ = DestroyWindow(state.bar_hwnd);
        }
        crate::memory::reclaim_after_transient_close();
    }
}

/// 若长截图悬浮工具栏当前已显示，则同步最新全局材质与深浅主题配置并重绘。
pub fn refresh_material_if_open() {
    ACTIVE_STITCH.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                state.material.refresh();
                state.tooltip.refresh_material();
                present_stitch_bar(state, None);
                if state.popup_open {
                    render_direction_popup(state);
                }
            }
        }
    });
}

fn export_snapshot() -> Option<CapturedFrame> {
    ACTIVE_STITCH.with(|slot| slot.borrow().as_ref().map(|s| s.stitcher.snapshot()))
}
