use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::host::Screen;
use din_core::ScreenCapture;
use din_core::{tr, CapturedFrame, PhysicalRect};
use din_platform::{save_png_with_dialog, write_image_to_clipboard, PlatformError, SurfaceRole};
use din_stitch::{ScrollStitcher, StitchDirection, StitchUpdate};
use din_ui_core::stitch::*;
use tracing::{error, info, warn};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, HDC, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetSystemMetrics, GetWindowRect,
    KillTimer, PostMessageW, RegisterClassW, SetCursorPos, SetTimer, SetWindowPos, ShowWindow,
    WindowFromPoint, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_SETCURSOR,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};

use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, begin_window_drag, blit_surface_with_texts, compute_floating_bar_pos,
    compute_popover_placement, mouse_point, popover_card_width, render_popover_menu_layered,
    track_mouse_leave, CursorKind, FloatingTooltip, GlobalEscGuard, HollowFrameWindow,
    PopoverMenuSpec, PopoverPlacement, WM_MOUSELEAVE,
};
use crate::image_editor;
use crate::material_host::{active_palette, WindowMaterial};
use crate::pin;
use crate::text::FontSet;
use crate::theme::ACCENT;
use din_ui_core::window::FloatingWindow;

const STITCH_BAR_CLASS: windows::core::PCWSTR = w!("Din.StitchBarWindow");
const STITCH_PREVIEW_CLASS: windows::core::PCWSTR = w!("Din.StitchPreviewWindow");
const STITCH_POPUP_CLASS: windows::core::PCWSTR = w!("Din.StitchPopupWindow");

const TIMER_CAPTURE: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_ESC_STITCH: i32 = 0x5101;
const CAPTURE_TICK_MS: u32 = 80;
const ANIM_TICK_MS: u32 = 50;
const AUTO_SCROLL_IDLE: Duration = Duration::from_millis(1400);
const AUTO_SCROLL_INITIAL_IDLE: Duration = Duration::from_millis(2800);
/// `SYNCHRONIZE | TIMER_MODIFY_STATE`，满足高精度等待计时器设置与等待的最小权限。
const WAITABLE_TIMER_ACCESS: u32 = 0x0010_0002;

/// Windows 高精度等待计时器（RAII 句柄），避免默认 15.6ms 系统时钟粒度导致 60Hz 滚动节拍抖动。
struct HighResWaitTimer {
    handle: Option<HANDLE>,
}

impl HighResWaitTimer {
    fn new() -> Self {
        let handle = unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                WAITABLE_TIMER_ACCESS,
            )
            .ok()
        };
        Self { handle }
    }

    fn sleep(&self, dur: Duration) {
        if dur.is_zero() {
            return;
        }
        if let Some(h) = self.handle {
            let ticks_100ns = -((dur.as_nanos() / 100) as i64).max(1_000);
            unsafe {
                if SetWaitableTimer(h, &ticks_100ns, 0, None, None, false).is_ok() {
                    let _ = WaitForSingleObject(h, INFINITE);
                    return;
                }
            }
        }
        std::thread::sleep(dur);
    }
}

impl Drop for HighResWaitTimer {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

struct AutoScrollShared {
    running: AtomicBool,
    appended_seen: AtomicBool,
}

#[derive(Clone, Copy)]
struct AutoScrollTarget {
    rect: PhysicalRect,
    direction: StitchDirection,
    excluded: [isize; 5],
}

/// 独立后台 60Hz 自动滚动控制器：完全脱离 UI 线程的抓屏与拼接耗时，保证首帧起即稳定推流并支持 Win10 兜底。
struct AutoScrollController {
    shared: Option<Arc<AutoScrollShared>>,
    last_progress: Instant,
    has_appended: bool,
}

impl AutoScrollController {
    fn new(now: Instant) -> Self {
        Self {
            shared: None,
            last_progress: now,
            has_appended: false,
        }
    }

    fn is_active(&self) -> bool {
        self.shared.is_some()
    }

    fn start(&mut self, target: AutoScrollTarget, now: Instant) {
        self.stop();
        let shared = Arc::new(AutoScrollShared {
            running: AtomicBool::new(true),
            appended_seen: AtomicBool::new(false),
        });
        self.shared = Some(Arc::clone(&shared));
        self.last_progress = now;
        self.has_appended = false;

        std::thread::spawn(move || {
            let timer = HighResWaitTimer::new();
            let mut driver = AutoScrollDriver::new(Instant::now());
            driver.start(Instant::now());
            let tick = Duration::from_millis(AUTO_SCROLL_TICK_MS);
            let mut next_deadline = Instant::now();

            while shared.running.load(Ordering::Acquire) {
                if shared.appended_seen.load(Ordering::Acquire) {
                    driver.note_appended();
                }
                let now = Instant::now();
                if let Some(cmd) = driver.next_wheel_step(now) {
                    if !shared.running.load(Ordering::Acquire) {
                        break;
                    }
                    match cmd {
                        ScrollCommand::PostMessage(delta) => {
                            if !post_smooth_wheel_scroll(
                                target.rect,
                                target.direction,
                                delta,
                                target.excluded,
                            ) {
                                driver.note_post_failed();
                            }
                        }
                        ScrollCommand::SendInput(delta) => {
                            send_input_wheel_scroll(target.rect, target.direction, delta, &timer);
                        }
                    }
                }

                next_deadline += tick;
                let after = Instant::now();
                if next_deadline <= after {
                    next_deadline = after;
                } else {
                    timer.sleep(next_deadline - after);
                }
            }
        });
    }

    fn stop(&mut self) {
        if let Some(shared) = self.shared.take() {
            shared.running.store(false, Ordering::Release);
        }
    }

    fn note_appended(&mut self, now: Instant) {
        self.last_progress = now;
        self.has_appended = true;
        if let Some(shared) = &self.shared {
            shared.appended_seen.store(true, Ordering::Release);
        }
    }

    fn is_idle_timeout(&self, now: Instant) -> bool {
        if !self.is_active() {
            return false;
        }
        let limit = if self.has_appended {
            AUTO_SCROLL_IDLE
        } else {
            AUTO_SCROLL_INITIAL_IDLE
        };
        now.saturating_duration_since(self.last_progress) >= limit
    }
}

impl Drop for AutoScrollController {
    fn drop(&mut self) {
        self.stop();
    }
}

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

fn direction_index(direction: StitchDirection) -> usize {
    match direction {
        StitchDirection::Vertical => 0,
        StitchDirection::Horizontal => 1,
    }
}

fn render_direction_popup(state: &StitchSessionState) {
    let Some(placement) = state.popup_placement.as_ref() else {
        return;
    };
    let spec = PopoverMenuSpec {
        title: tr!("拼接方向", "Direction"),
        items: &DIRECTION_MENU_ITEMS,
        selected: direction_index(state.direction),
        hovered: state.popup_hovered,
    };
    render_popover_menu_layered(
        state.popup_hwnd,
        placement,
        &spec,
        &state.fonts,
        state.layout.m.scale,
    );
}

fn update_direction_popup_placement(state: &mut StitchSessionState) -> bool {
    if !state.popup_open {
        state.popup_placement = None;
        return false;
    }
    let scale = state.layout.m.scale;
    let card_w = popover_card_width(
        DIRECTION_POPUP_WIDTH_BASE,
        tr!("拼接方向", "Direction"),
        &DIRECTION_MENU_ITEMS,
        scale,
    );
    state.popup_placement = compute_popover_placement(
        state.bar_hwnd,
        state.layout.dir_pill_rect,
        card_w,
        DIRECTION_MENU_ITEMS.len(),
        scale,
    );
    state.popup_placement.is_some()
}

/// 界面快照脚本用：展开长截图条上的方向菜单。
pub fn debug_open_popup() {
    ACTIVE_STITCH.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            set_popup_open(state, true);
        }
    });
}

fn set_popup_open(state: &mut StitchSessionState, open: bool) {
    if state.popup_open == open {
        return;
    }
    state.popup_open = open;
    state.popup_hovered = None;
    if open {
        state.tooltip.hide();
        if update_direction_popup_placement(state) {
            render_direction_popup(state);
            unsafe {
                let _ = ShowWindow(state.popup_hwnd, SW_SHOWNOACTIVATE);
            }
        }
    } else {
        state.popup_placement = None;
        unsafe {
            let _ = ShowWindow(state.popup_hwnd, SW_HIDE);
        }
    }
    present_stitch_bar(state, None);
}

fn switch_stitch_direction(state: &mut StitchSessionState, new_dir: StitchDirection) {
    set_popup_open(state, false);
    if new_dir == state.direction {
        return;
    }

    if state.auto_scroll.is_active() {
        state.auto_scroll.stop();
        unsafe {
            let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
        }
    }
    state.scroll_anim_phase = 0.0;
    state.direction = new_dir;

    if let Ok(fresh) = Screen.capture_region(state.rect) {
        state.stitcher = ScrollStitcher::with_direction(&fresh, new_dir);
    }

    let mut bar_rc = RECT::default();
    let bar_rect = unsafe {
        if GetWindowRect(state.bar_hwnd, &mut bar_rc).is_ok() {
            PhysicalRect::new(
                bar_rc.left,
                bar_rc.top,
                (bar_rc.right - bar_rc.left).max(1) as u32,
                (bar_rc.bottom - bar_rc.top).max(1) as u32,
            )
        } else {
            PhysicalRect::new(
                state.rect.x,
                state.rect.bottom(),
                state.layout.width as u32,
                state.layout.m.bar_h as u32,
            )
        }
    };
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    state.preview = PreviewMetrics::compute(
        state.rect,
        new_dir,
        state.layout.m.scale,
        bar_rect,
        screen_w,
        screen_h,
    );
    let min_bytes = state.preview.max_buffer_bytes();
    if state.preview_bgra.len() < min_bytes {
        state.preview_bgra.resize(min_bytes, 0);
    }

    unsafe {
        let _ = SetWindowPos(
            state.preview_hwnd,
            HWND_TOPMOST,
            state.preview.x,
            state.preview.y,
            state.preview.width,
            state.preview.height,
            SWP_NOACTIVATE,
        );
        let _ = InvalidateRect(state.preview_hwnd, None, false);
    }
    present_stitch_bar(state, None);
    info!(
        direction = new_dir.label(),
        "switched long screenshot direction"
    );
}

fn export_snapshot() -> Option<CapturedFrame> {
    ACTIVE_STITCH.with(|slot| slot.borrow().as_ref().map(|s| s.stitcher.snapshot()))
}

/// 直接向选区中心下的目标窗口投递平滑滚轮消息（纵向 `WM_MOUSEWHEEL` / 横向 `WM_MOUSEHWHEEL`），
/// 全程不移动系统鼠标指针，彻底消除光标闪烁；返回是否成功投递至非本应用的目标窗口。
fn post_smooth_wheel_scroll(
    rect: PhysicalRect,
    direction: StitchDirection,
    step_magnitude: i16,
    excluded_hwnds: [isize; 5],
) -> bool {
    let cx = rect.x + rect.width as i32 / 2;
    let cy = rect.y + rect.height as i32 / 2;
    unsafe {
        let target = WindowFromPoint(POINT { x: cx, y: cy });
        let raw = target.0 as isize;
        if target.0.is_null() || excluded_hwnds.contains(&raw) {
            return false;
        }
        let mag = step_magnitude.abs().max(1);
        let (msg, delta): (u32, i16) = match direction {
            StitchDirection::Vertical => (WM_MOUSEWHEEL, -mag),
            StitchDirection::Horizontal => (WM_MOUSEHWHEEL, mag),
        };
        let wparam = WPARAM(((delta as u16) as usize) << 16);
        let lparam = LPARAM((((cy as u16) as isize) << 16) | ((cx as u16) as isize));
        PostMessageW(target, msg, wparam, lparam).is_ok()
    }
}

/// 硬件级 `SendInput` 滚轮兜底：用于 Win10 UWP、资源管理器、微信/Qt、Firefox 等忽略 `PostMessageW` 的窗口。
///
/// 若当前光标位于选区之外（例如停在“停止滚动”按钮上），仅在发送滚轮的 15ms 内短暂移至选区中心再自动归位，
/// 既保证 `win32k` 将真实滚轮事件路由到选区下窗口，又不影响用户随时点击停止。
fn send_input_wheel_scroll(
    rect: PhysicalRect,
    direction: StitchDirection,
    step_magnitude: i16,
    timer: &HighResWaitTimer,
) {
    let cx = rect.x + rect.width as i32 / 2;
    let cy = rect.y + rect.height as i32 / 2;
    let mag = step_magnitude.abs().max(1);
    let (flag, delta): (_, i32) = match direction {
        StitchDirection::Vertical => (MOUSEEVENTF_WHEEL, -(mag as i32)),
        StitchDirection::Horizontal => (MOUSEEVENTF_HWHEEL, mag as i32),
    };

    unsafe {
        let mut saved = POINT::default();
        let has_saved = GetCursorPos(&mut saved).is_ok();
        let already_inside = has_saved
            && saved.x >= rect.x + 4
            && saved.x < rect.right() - 4
            && saved.y >= rect.y + 4
            && saved.y < rect.bottom() - 4;
        let moved = if !already_inside {
            SetCursorPos(cx, cy).is_ok()
        } else {
            false
        };

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: flag,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);

        if moved && has_saved {
            timer.sleep(Duration::from_millis(15));
            let mut after = POINT::default();
            if GetCursorPos(&mut after).is_ok()
                && (after.x - cx).abs() <= 4
                && (after.y - cy).abs() <= 4
            {
                let _ = SetCursorPos(saved.x, saved.y);
            }
        }
    }
}

fn sync_preview_window(state: &mut StitchSessionState) {
    let (nx, ny, nw, nh) = state.preview.desired_rect(
        state.stitcher.total_width(),
        state.stitcher.total_height(),
        state.layout.m.scale,
    );
    if nx != state.preview.x
        || ny != state.preview.y
        || nw != state.preview.width
        || nh != state.preview.height
    {
        state.preview.x = nx;
        state.preview.y = ny;
        state.preview.width = nw;
        state.preview.height = nh;
        unsafe {
            let _ = SetWindowPos(
                state.preview_hwnd,
                HWND_TOPMOST,
                nx,
                ny,
                nw,
                nh,
                SWP_NOACTIVATE,
            );
        }
    }
    unsafe {
        let _ = InvalidateRect(state.preview_hwnd, None, false);
    }
}

fn render_preview_window(state: &mut StitchSessionState, hdc: HDC) {
    let (w, h) = (state.preview.width, state.preview.height);
    let byte_len = (w as usize) * (h as usize) * 4;
    if state.preview_bgra.len() < byte_len {
        state.preview_bgra.resize(byte_len, 0);
    }
    let bgra = &mut state.preview_bgra[..byte_len];
    rasterize_preview(bgra, &state.preview, &state.stitcher, state.layout.m.scale);
    blit_surface_with_texts(hdc, w, h, bgra, &state.fonts, &[]);
}

fn present_stitch_bar(state: &mut StitchSessionState, pos: Option<(i32, i32)>) {
    let view = StitchBarView {
        direction: state.direction,
        total_size: (state.stitcher.total_width(), state.stitcher.total_height()),
        hovered: state.hovered,
        popup_open: state.popup_open,
        scroll_phase: state
            .auto_scroll
            .is_active()
            .then_some(state.scroll_anim_phase),
    };
    let palette = active_palette(state.material.is_translucent());
    let texts = rasterize_bar(&mut state.bgra, &state.layout, &view, &palette);
    let (w, h) = (state.layout.width, state.layout.m.bar_h);
    Win32Window(state.bar_hwnd).present(pos, (w, h), &state.bgra, &state.fonts, &texts);
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_popup {
                        track_mouse_leave(hwnd);
                        state.tracking_popup = true;
                    }
                    let next = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt));
                    if next != state.popup_hovered {
                        state.popup_hovered = next;
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_popup = false;
                    if state.popup_hovered.take().is_some() {
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = ACTIVE_STITCH.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|s| s.popup_hovered.is_some())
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
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if let Some(idx) = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt)) {
                        if let Some(&dir) = DIRECTION_OPTIONS.get(idx) {
                            switch_stitch_direction(state, dir);
                        }
                    } else {
                        set_popup_open(state, false);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    render_preview_window(state, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tooltip.hide();
                    if state.popup_open && update_direction_popup_placement(state) {
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 == HOTKEY_ESC_STITCH as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_mouse {
                        track_mouse_leave(hwnd);
                        state.tracking_mouse = true;
                    }
                    let hit = state.layout.hit_button(pt);
                    let next = hit.map(|b| b.kind);
                    state.hovering_grip = state.layout.grip_rect.contains(pt);
                    if next != state.hovered {
                        state.hovered = next;
                        if let Some(btn) = hit {
                            if state.popup_open && btn.kind == StitchBtn::Direction {
                                state.tooltip.hide();
                            } else {
                                let (label, keys) = btn
                                    .kind
                                    .tooltip_parts(state.direction, state.auto_scroll.is_active());
                                state.tooltip.show_for_button_avoiding(
                                    hwnd,
                                    btn.rect,
                                    Some(state.rect),
                                    label,
                                    keys,
                                );
                            }
                        } else {
                            state.tooltip.hide();
                        }
                        present_stitch_bar(state, None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_mouse = false;
                    state.hovering_grip = false;
                    state.tooltip.hide();
                    if state.hovered.take().is_some() {
                        present_stitch_bar(state, None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let kind = ACTIVE_STITCH.with(|slot| {
                slot.borrow().as_ref().map(|s| {
                    if s.hovered.is_some() {
                        CursorKind::Hand
                    } else if s.hovering_grip {
                        CursorKind::Move
                    } else {
                        CursorKind::Arrow
                    }
                })
            });
            if let Some(k) = kind {
                if apply_cursor(k) {
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let clicked = ACTIVE_STITCH.with(|slot| {
                let state = slot.borrow();
                let s = state.as_ref()?;
                if s.layout.grip_rect.contains(pt) {
                    return Some(Err(()));
                }
                s.layout.hit_button(pt).map(Ok)
            });

            match clicked {
                Some(Err(())) => {
                    ACTIVE_STITCH.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            state.tooltip.hide();
                            set_popup_open(state, false);
                            state.dragging_bar = true;
                        }
                    });
                    begin_window_drag(hwnd);
                    ACTIVE_STITCH.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            state.dragging_bar = false;
                        }
                    });
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Direction => {
                    ACTIVE_STITCH.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            let next_open = !state.popup_open;
                            set_popup_open(state, next_open);
                        }
                    });
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::AutoScroll => {
                    ACTIVE_STITCH.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            set_popup_open(state, false);
                            state.scroll_anim_phase = 0.0;
                            if !state.auto_scroll.is_active() {
                                let target = AutoScrollTarget {
                                    rect: state.rect,
                                    direction: state.direction,
                                    excluded: [
                                        state.frame.hwnd().0 as isize,
                                        state.bar_hwnd.0 as isize,
                                        state.preview_hwnd.0 as isize,
                                        state.popup_hwnd.0 as isize,
                                        state.tooltip.hwnd().0 as isize,
                                    ],
                                };
                                state.auto_scroll.start(target, Instant::now());
                                SetTimer(state.bar_hwnd, TIMER_ANIM, ANIM_TICK_MS, None);
                                // 启动自动滚动后立即隐藏按钮气泡，避免“停止滚动”提示遮挡或侵入选区底部。
                                state.tooltip.hide();
                            } else {
                                state.auto_scroll.stop();
                                let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
                                let (label, keys) = btn
                                    .kind
                                    .tooltip_parts(state.direction, state.auto_scroll.is_active());
                                state.tooltip.show_for_button_avoiding(
                                    hwnd,
                                    btn.rect,
                                    Some(state.rect),
                                    label,
                                    keys,
                                );
                            }
                            present_stitch_bar(state, None);
                        }
                    });
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Annotate => {
                    let frame = ACTIVE_STITCH.with(|slot| {
                        let slot = slot.borrow();
                        let state = slot.as_ref()?;
                        let mut frame = state.stitcher.snapshot();
                        frame.bounds.x = state.rect.x;
                        frame.bounds.y = state.rect.y;
                        Some(frame)
                    });
                    if let Some(frame) = frame {
                        close_active_stitch();
                        if let Err(err) = image_editor::open_image_editor(frame) {
                            error!("failed to open long screenshot image editor: {err}");
                        }
                    }
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Pin => {
                    if let Some(frame) = export_snapshot() {
                        close_active_stitch();
                        if let Err(err) = pin::spawn_pin_window(frame) {
                            error!("failed to pin stitched image: {err}");
                        }
                    }
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Save => {
                    if let Some(frame) = export_snapshot() {
                        close_active_stitch();
                        match save_png_with_dialog(HWND::default(), &frame) {
                            Ok(Some(path)) => info!(?path, "saved stitched PNG"),
                            Ok(None) => {}
                            Err(err) => error!("failed to save stitched PNG: {err}"),
                        }
                    }
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Copy => {
                    if let Some(frame) = export_snapshot() {
                        close_active_stitch();
                        if let Err(err) = write_image_to_clipboard(&frame) {
                            error!("failed to copy stitched image: {err}");
                        }
                    }
                }
                Some(Ok(btn)) if btn.kind == StitchBtn::Cancel => close_active_stitch(),
                _ => {
                    ACTIVE_STITCH.with(|slot| {
                        if let Some(state) = slot.borrow_mut().as_mut() {
                            set_popup_open(state, false);
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let timer_id = wparam.0;
            if timer_id == TIMER_CAPTURE {
                let mut should_close = false;
                ACTIVE_STITCH.with(|slot| {
                    if let Some(state) = slot.borrow_mut().as_mut() {
                        if state.esc_guard.poll_fallback_pressed() {
                            should_close = true;
                            return;
                        }
                        // 拖动工具栏期间暂停同步 GDI 抓屏与拼接，避免 80ms 定时抓屏阻塞拖拽消息循环导致掉帧。
                        if state.dragging_bar {
                            return;
                        }
                        match Screen.capture_region(state.rect) {
                            Ok(frame) => {
                                let now = Instant::now();
                                match state.stitcher.add_frame(&frame) {
                                    StitchUpdate::Appended { .. } => {
                                        state.auto_scroll.note_appended(now);
                                        present_stitch_bar(state, None);
                                        sync_preview_window(state);
                                    }
                                    _ if state.auto_scroll.is_idle_timeout(now) => {
                                        state.auto_scroll.stop();
                                        let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
                                        present_stitch_bar(state, None);
                                    }
                                    _ => {}
                                }
                            }
                            Err(err) => {
                                if !state.capture_err_logged {
                                    state.capture_err_logged = true;
                                    warn!("long screenshot capture_gdi failed: {err}");
                                }
                            }
                        }
                    }
                });
                if should_close {
                    close_active_stitch();
                }
            } else if timer_id == TIMER_ANIM {
                ACTIVE_STITCH.with(|slot| {
                    if let Some(state) = slot.borrow_mut().as_mut() {
                        if state.auto_scroll.is_active() {
                            state.scroll_anim_phase = (state.scroll_anim_phase + 0.08) % 1.0;
                            present_stitch_bar(state, None);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
