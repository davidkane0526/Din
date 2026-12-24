//! 区域录屏会话协调模块（MP4 H.264+AAC / GIF）。
//!
//! 分层架构：
//! - [`layout`]：工具栏与选项弹层的几何布局、提示文案与自绘渲染；
//! - [`hud_state`]：`WH_KEYBOARD_LL` / `WH_MOUSE_LL` 低级全局钩子与键鼠提示状态机；
//! - [`hud_render`]：实时透明点击穿透屏幕 HUD 浮窗与视频帧统一合成渲染器；
//! - [`worker`]：录制流程（`din-recorder`）在 Windows 上的宿主，完成后通知主控制器；
//! - `mod.rs`：会话生命周期管理、Win32 工具栏/弹层消息分发与各层协作编排。

mod bar;
mod hud_render;
mod hud_state;
mod popup;
mod present;
mod worker;

use self::bar::bar_wnd_proc;
use self::hud_render::InputHudOverlay;
use self::hud_state::{InputHudShared, LowLevelInputHook};
#[cfg(feature = "ui-snapshots")]
pub use self::popup::debug_open_popup;
use self::popup::{record_popup_wnd_proc, render_active_popup, set_active_popup};
use self::present::present_record_bar;
use self::worker::RecordingHost;
pub use self::worker::{RecordFinishNotice, WM_RECORD_FINISHED};
use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    compute_floating_bar_pos, FloatingTooltip, GlobalEscGuard, HollowFrameWindow, PopoverPlacement,
};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::FontSet;
use crate::theme::{ACCENT, DANGER};
use din_core::{PhysicalPoint, PhysicalRect};
use din_platform::{PlatformError, SurfaceRole};
use din_recorder::{AudioSource, EncoderSettings, RecordFormat, RecordSession};
use din_ui_core::record::hud_render::HudGlyphCache;
use din_ui_core::record::layout::{
    RecordBarLayout, RecordBarRenderView, RecordBtn, RecordPhase, RecordPopupKind, FPS_PRESETS,
};
use din_ui_core::window::FloatingWindow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use tracing::info;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowRect, KillTimer, RegisterClassW, SetTimer, CS_HREDRAW,
    CS_VREDRAW, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};

const RECORD_BAR_CLASS: windows::core::PCWSTR = w!("Din.RecordBarWindow");
const RECORD_POPUP_CLASS: windows::core::PCWSTR = w!("Din.RecordMenuPopupWindow");
const TIMER_HUD: usize = 1;
const TIMER_TICK: usize = 2;
const TIMER_ESC_FALLBACK: usize = 3;
const HOTKEY_ESC_RECORD: i32 = 0x5102;
const HUD_REFRESH_MS: u32 = 16;
static CONTROLLER_HWND: AtomicIsize = AtomicIsize::new(0);

/// 绑定主控制器窗口句柄，供后台录屏保存完成后通过 `WM_RECORD_FINISHED` 推送非阻塞通知。
pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
}

struct RecordSessionState {
    rect: PhysicalRect,
    frame: HollowFrameWindow,
    bar_hwnd: HWND,
    material: WindowMaterial,
    popup_hwnd: HWND,
    tooltip: FloatingTooltip,
    esc_guard: GlobalEscGuard,
    layout: RecordBarLayout,
    fonts: FontSet,
    bar_bgra: Vec<u8>,
    phase: RecordPhase,
    delay_idx: usize,
    format_idx: usize,
    fps_idx: usize,
    audio_idx: usize,
    show_input_hud: bool,
    hud_shared: Arc<InputHudShared>,
    hud_glyphs: Arc<HudGlyphCache>,
    _hud_hook: LowLevelInputHook,
    hud_overlay: Option<InputHudOverlay>,
    elapsed_secs: u32,
    worker: Option<RecordSession>,
    hovered: Option<RecordBtn>,
    hovering_grip: bool,
    tracking_bar: bool,
    active_popup: Option<RecordPopupKind>,
    popup_placement: Option<PopoverPlacement>,
    popup_hovered: Option<usize>,
    tracking_popup: bool,
}

impl RecordSessionState {
    fn sync_hud_exclusions(&self) {
        let bar_rect = hwnd_screen_rect(self.bar_hwnd);
        let popup_rect = if self.active_popup.is_some() {
            hwnd_screen_rect(self.popup_hwnd)
        } else {
            PhysicalRect::default()
        };
        self.hud_shared.set_excluded_rects(bar_rect, popup_rect);
    }

    fn render_view(&self) -> RecordBarRenderView {
        RecordBarRenderView {
            phase: self.phase,
            delay_idx: self.delay_idx,
            format_idx: self.format_idx,
            fps_idx: self.fps_idx,
            audio_idx: self.audio_idx,
            show_input_hud: self.show_input_hud,
            elapsed_secs: self.elapsed_secs,
            hovered: self.hovered,
            active_popup: self.active_popup,
        }
    }

    fn present_bar(&mut self, pos: Option<(i32, i32)>) {
        let view = self.render_view();
        let palette = active_palette(self.material.is_translucent());
        present_record_bar(
            self.bar_hwnd,
            pos,
            &self.layout,
            &view,
            &palette,
            &mut self.bar_bgra,
            &self.fonts,
        );
    }
}

thread_local! {
    static ACTIVE_RECORD: RefCell<Option<RecordSessionState>> = const { RefCell::new(None) };
}

/// 当前是否存在正在进行的区域录屏会话。
pub fn is_active() -> bool {
    ACTIVE_RECORD.with(|slot| slot.borrow().is_some())
}

/// 启动区域录屏悬浮框、实时键鼠提示浮窗与自绘白底圆角工具栏。
pub fn spawn_record_session(rect: PhysicalRect) -> Result<(), PlatformError> {
    close_active_record();

    let frame = HollowFrameWindow::new(rect, ACCENT)?;
    let scale = Win32Window(frame.hwnd()).scale_factor();
    let layout = RecordBarLayout::compute(scale);
    let (bar_x, bar_y) = compute_floating_bar_pos(rect, layout.width, layout.m.bar_h, scale);

    let hinstance = unsafe { GetModuleHandleW(None)? };
    let bar_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(bar_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: RECORD_BAR_CLASS,
        ..Default::default()
    };
    let popup_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(record_popup_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: RECORD_POPUP_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&bar_wc);
        RegisterClassW(&popup_wc);
    }

    let bar_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            RECORD_BAR_CLASS,
            trw!("Din 区域录屏", "Din region recording"),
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
    let mut material = WindowMaterial::new_floating(bar_hwnd, SurfaceRole::Menu, 10.0, 24.0, false);
    material.on_resize(layout.width as u32, layout.m.bar_h as u32, 96.0 * scale);
    material.set_visible(true);

    let popup_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            RECORD_POPUP_CLASS,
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

    let esc_guard = GlobalEscGuard::register(bar_hwnd, HOTKEY_ESC_RECORD);
    if !esc_guard.is_hotkey_registered() {
        unsafe {
            SetTimer(bar_hwnd, TIMER_ESC_FALLBACK, 80, None);
        }
    }

    let show_input_hud = true;
    let hud_shared = InputHudShared::new(rect, show_input_hud);
    let hud_glyphs = HudGlyphCache::new();
    let hud_hook = LowLevelInputHook::install(&hud_shared);
    let hud_overlay = InputHudOverlay::new(rect, scale);

    let tooltip = FloatingTooltip::new(scale)?;
    let bar_bgra = vec![0u8; (layout.width as usize) * (layout.m.bar_h as usize) * 4];
    let fonts = FontSet::new(scale);

    // 恢复上次选择的容器格式与帧率（首次运行默认 MP4 / 30FPS）。
    let saved = crate::config::AppConfig::load();
    let saved_format_idx = usize::from(saved.record_format == "gif");
    // 帧率只记一套（MP4/GIF 共用）；GIF 的实际采集帧率在 worker 里按上限压到 15。
    let saved_fps_idx = FPS_PRESETS
        .iter()
        .position(|&f| f == saved.record_fps)
        .unwrap_or(2);

    let mut state = RecordSessionState {
        rect,
        frame,
        bar_hwnd,
        material,
        popup_hwnd,
        tooltip,
        esc_guard,
        layout,
        fonts,
        bar_bgra,
        phase: RecordPhase::Idle,
        delay_idx: 3, // 默认 3 秒倒计时（DELAY_PRESETS[3] = 3），给用户准备时间
        format_idx: saved_format_idx,
        fps_idx: saved_fps_idx,
        audio_idx: 1, // 默认采集系统声音
        show_input_hud,
        hud_shared,
        hud_glyphs,
        _hud_hook: hud_hook,
        hud_overlay,
        elapsed_secs: 0,
        worker: None,
        hovered: None,
        hovering_grip: false,
        tracking_bar: false,
        active_popup: None,
        popup_placement: None,
        popup_hovered: None,
        tracking_popup: false,
    };
    state.sync_hud_exclusions();
    state.present_bar(Some((bar_x, bar_y)));

    ACTIVE_RECORD.with(|slot| *slot.borrow_mut() = Some(state));

    unsafe {
        SetTimer(bar_hwnd, TIMER_HUD, HUD_REFRESH_MS, None);
    }

    info!(
        width = rect.width,
        height = rect.height,
        "opened screen recorder overlay"
    );
    Ok(())
}

/// 录制区域中心（屏幕物理像素），倒计时浮窗的锚点。
fn record_rect_center(state: &RecordSessionState) -> PhysicalPoint {
    PhysicalPoint::new(
        state.rect.x + state.rect.width as i32 / 2,
        state.rect.y + state.rect.height as i32 / 2,
    )
}

/// 把当前选择的格式与帧率写回配置，下次打开录屏沿用。
fn save_record_prefs(state: &RecordSessionState) {
    let format = if RecordFormat::ALL[state.format_idx] == RecordFormat::Gif {
        "gif"
    } else {
        "mp4"
    };
    let fps = FPS_PRESETS[state.fps_idx];
    let mut cfg = crate::config::AppConfig::load();
    if cfg.record_format != format || cfg.record_fps != fps {
        cfg.record_format = format.to_string();
        cfg.record_fps = fps;
        let _ = cfg.save();
    }
}

fn close_active_record() {
    crate::countdown::hide();
    let old = ACTIVE_RECORD.with(|slot| slot.borrow_mut().take());
    if let Some(mut state) = old {
        state.material.set_visible(false);
        unsafe {
            let _ = KillTimer(state.bar_hwnd, TIMER_HUD);
            let _ = KillTimer(state.bar_hwnd, TIMER_TICK);
            let _ = KillTimer(state.bar_hwnd, TIMER_ESC_FALLBACK);
            let _ = DestroyWindow(state.popup_hwnd);
            let _ = DestroyWindow(state.bar_hwnd);
        }
        drop(state);
        crate::memory::reclaim_after_transient_close();
    }
}

/// 若区域录屏悬浮工具栏当前已显示，则同步最新全局材质与深浅主题配置并重绘。
pub fn refresh_material_if_open() {
    ACTIVE_RECORD.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                state.material.refresh();
                state.tooltip.refresh_material();
                state.present_bar(None);
                if state.active_popup.is_some() {
                    render_active_popup(state);
                }
            }
        }
    });
}

fn hwnd_screen_rect(hwnd: HWND) -> PhysicalRect {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
        PhysicalRect::from_ltrb(rc.left, rc.top, rc.right, rc.bottom)
    } else {
        PhysicalRect::default()
    }
}

fn begin_recording_now(state: &mut RecordSessionState) {
    set_active_popup(state, None);
    state.hud_shared.reset();
    if let Some(overlay) = state.hud_overlay.as_mut() {
        overlay.hide();
    }

    let burn_hud = state
        .hud_overlay
        .as_ref()
        .is_none_or(InputHudOverlay::should_burn_into_frames);
    let settings = EncoderSettings {
        format: RecordFormat::ALL[state.format_idx],
        width: state.rect.width,
        height: state.rect.height,
        fps: FPS_PRESETS[state.fps_idx],
        audio: AudioSource::ALL[state.audio_idx],
    };
    let host = RecordingHost {
        rect: state.rect,
        scale: state.layout.m.scale,
        burn_hud,
        hud: Arc::clone(&state.hud_shared),
        glyphs: Arc::clone(&state.hud_glyphs),
        controller_hwnd: CONTROLLER_HWND.load(Ordering::Relaxed),
        thumbnail: None,
    };
    let worker = RecordSession::spawn(state.rect, settings, host);

    state.worker = Some(worker);
    state.phase = RecordPhase::Recording;
    state.elapsed_secs = 0;
    state.frame.set_color(DANGER);
    unsafe {
        SetTimer(state.bar_hwnd, TIMER_TICK, 1000, None);
    }
    state.present_bar(None);
}
