#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// 当前界面语言的宽字符串字面量，供 `AppendMenuW`、窗口标题等 Win32 接口直接使用。
macro_rules! trw {
    ($zh:literal, $en:literal $(,)?) => {
        if din_core::is_english() {
            windows::core::w!($en)
        } else {
            windows::core::w!($zh)
        }
    };
}

mod admin_autostart;
mod countdown;
mod first_frame;
mod floating_ui;
mod glass_host;
mod history_ui;
mod host;
mod image_editor;
mod logging;
mod material_host;
mod memory;
#[cfg(test)]
mod native_ocr_test;
mod ocr_config;
mod overlay;
mod overlay_panels;
mod pin;
mod record_result;
mod record_ui;
mod screen_draw;
mod settings_ui;
mod sha256;
mod snapshot_script;
mod stitch_ui;
mod toast;
mod translate_ui;
mod tray_menu;
mod ui_snapshot;
mod updater;

use din_ui_core::{
    canvas, color_picker, config, history, render, session, size_editor, text, theme,
};

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

use din_capture::capture_desktop;
use din_core::{tr, trf, virtual_bounds, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_core::{
    TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY,
    CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};
use din_platform::{
    enable_per_monitor_v2, enumerate_monitors, enumerate_visible_windows, has_elevated_handoff_arg,
    is_capture_hotkey_id, is_elevated, relaunch_as_admin, save_png_with_dialog,
    should_request_admin_on_startup, write_image_to_clipboard, write_text_to_clipboard,
    HotKeyRegistration, PlatformError, SingleInstance, SnapTracker, TrayIcon, HOTKEY_PIN_ID,
    HOTKEY_QUICK_COPY_ID, HOTKEY_SCREEN_DRAW_ID, HOTKEY_TOGGLE_PINS_ID, WM_TRAY_ICON,
};
use tracing::{error, info, warn};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumThreadWindows,
    GetClassNameW, GetCursorPos, GetMessageW, GetWindowLongPtrW, IsWindowVisible, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, GWLP_USERDATA, MSG, SW_HIDE, WM_COMMAND, WM_HOTKEY, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

const TIMER_IDLE_MAINTENANCE: usize = 0x4101;
const IDLE_MAINTENANCE_MS: u32 = 60_000;
const TIMER_BG_UPDATE_CHECK: usize = 0x4102;
const BG_UPDATE_CHECK_DELAY_MS: u32 = 6_000;
const TIMER_MATERIAL_PREWARM: usize = 0x4103;
/// 启动后稍等托盘就绪再预热材质管线，避免和冷启动抢资源，
/// 又赶在用户第一次打开右键菜单/设置中心之前完成首次合成初始化。
const MATERIAL_PREWARM_DELAY_MS: u32 = 1_200;
const WM_BG_UPDATE_DONE: u32 = WM_USER + 140;
const WM_OPEN_UPDATE_SETTINGS: u32 = WM_USER + 141;
const WM_LANGUAGE_CHANGED: u32 = WM_USER + 144;

use crate::config::AppConfig;
use crate::history::HistoryStore;
use crate::overlay::{ActiveOverlay, OverlayOptions, WM_CAPTURE_DONE};
use crate::session::CaptureOutcome;
use crate::settings_ui::ActiveHotkeys;
use din_ui_core::pin_viewport::PinViewport;

struct AppController {
    hwnd: HWND,
    tray: TrayIcon,
    capture_hotkey: Option<HotKeyRegistration>,
    capture_extra_hotkeys: Vec<Option<HotKeyRegistration>>,
    quick_copy_hotkey: Option<HotKeyRegistration>,
    pin_hotkey: Option<HotKeyRegistration>,
    toggle_pins_hotkey: Option<HotKeyRegistration>,
    screen_draw_hotkey: Option<HotKeyRegistration>,
    overlay: Option<ActiveOverlay>,
    overlay_quick_copy: bool,
    editing_pin: Option<HWND>,
    config: AppConfig,
    history: HistoryStore,
}

fn register_extra_capture_hotkeys(
    hwnd: HWND,
    specs: &[String],
) -> (Vec<Option<HotKeyRegistration>>, bool) {
    let mut regs = Vec::with_capacity(specs.len());
    let mut conflict = false;
    for (idx, spec) in specs.iter().enumerate() {
        match HotKeyRegistration::register_capture_extra(hwnd, idx, spec) {
            Ok(reg) => regs.push(Some(reg)),
            Err(err) => {
                warn!(index = idx, spec = %spec, "failed to bind extra capture hotkey: {err}");
                regs.push(None);
                conflict = true;
            }
        }
    }
    (regs, conflict)
}

fn format_capture_hotkey_summary(
    primary: Option<&HotKeyRegistration>,
    extras: &[Option<HotKeyRegistration>],
) -> String {
    let mut labels: Vec<&str> = Vec::with_capacity(1 + extras.len());
    if let Some(p) = primary {
        labels.push(p.label());
    }
    for reg in extras.iter().flatten() {
        labels.push(reg.label());
    }
    match labels.as_slice() {
        [] => tr!("未绑定", "Not set").to_string(),
        [only] => (*only).to_string(),
        [first, second] => format!("{first} / {second}"),
        [first, rest @ ..] => format!("{first} (+{})", rest.len()),
    }
}

impl AppController {
    fn active_hotkeys(&self) -> ActiveHotkeys {
        ActiveHotkeys {
            capture: self
                .capture_hotkey
                .as_ref()
                .map(|h| h.label().to_string())
                .unwrap_or_else(|| tr!("未绑定", "Not set").into()),
            capture_extra: self
                .capture_extra_hotkeys
                .iter()
                .map(|reg| reg.as_ref().map(|h| h.label().to_string()))
                .collect(),
            quick_copy: self
                .quick_copy_hotkey
                .as_ref()
                .map(|h| h.label().to_string()),
            pin: self.pin_hotkey.as_ref().map(|h| h.label().to_string()),
            toggle_pins: self
                .toggle_pins_hotkey
                .as_ref()
                .map(|h| h.label().to_string()),
            screen_draw: self
                .screen_draw_hotkey
                .as_ref()
                .map(|h| h.label().to_string()),
        }
    }

    fn capture_summary_label(&self) -> String {
        format_capture_hotkey_summary(self.capture_hotkey.as_ref(), &self.capture_extra_hotkeys)
    }

    fn visible_available_update(&self) -> Option<String> {
        if !self.config.auto_check_update {
            return None;
        }
        let info = updater::cached_available_update()?;
        if info.latest == self.config.ignored_update_version {
            return None;
        }
        Some(info.latest)
    }

    fn build_tray_tooltip(&self) -> String {
        let cap = self.capture_summary_label();
        let base = match self.pin_hotkey.as_ref().map(|h| h.label()) {
            Some(p) => format!("Din ({cap} / {p})"),
            None => format!("Din ({cap})"),
        };
        match self.visible_available_update() {
            Some(latest) => trf!("{base} · 有新版本 {latest}", "{base} · {latest} available"),
            None => base,
        }
    }

    fn refresh_tray_tooltip(&self) {
        let tooltip = self.build_tray_tooltip();
        self.tray.update_tooltip(&tooltip);
    }

    /// 释放旧热键并按当前配置重新注册全局热键，返回冲突提示（如有）。
    fn rebind_hotkeys(&mut self) -> Option<String> {
        self.capture_hotkey = None;
        self.capture_extra_hotkeys.clear();
        self.quick_copy_hotkey = None;
        self.pin_hotkey = None;
        self.toggle_pins_hotkey = None;
        self.screen_draw_hotkey = None;

        let mut any_conflict = false;
        match HotKeyRegistration::register_capture(self.hwnd, &self.config.hotkey_capture) {
            Ok(reg) => self.capture_hotkey = Some(reg),
            Err(err) => {
                warn!("failed to bind capture hotkey: {err}");
                any_conflict = true;
            }
        }
        let (extra_regs, extra_conflict) =
            register_extra_capture_hotkeys(self.hwnd, &self.config.hotkey_capture_extra);
        self.capture_extra_hotkeys = extra_regs;
        any_conflict |= extra_conflict;

        match HotKeyRegistration::register_quick_copy(self.hwnd, &self.config.hotkey_quick_copy) {
            Ok(reg) => self.quick_copy_hotkey = Some(reg),
            Err(err) => {
                warn!("failed to bind quick-copy hotkey: {err}");
                any_conflict = true;
            }
        }
        match HotKeyRegistration::register_pin(self.hwnd, &self.config.hotkey_pin) {
            Ok(reg) => self.pin_hotkey = Some(reg),
            Err(err) => {
                warn!("failed to bind pin hotkey: {err}");
                any_conflict = true;
            }
        }
        match HotKeyRegistration::register_toggle_pins(self.hwnd, &self.config.hotkey_toggle_pins) {
            Ok(reg) => self.toggle_pins_hotkey = Some(reg),
            Err(err) => {
                warn!("failed to bind toggle-pins hotkey: {err}");
                any_conflict = true;
            }
        }
        match HotKeyRegistration::register_screen_draw(self.hwnd, &self.config.hotkey_screen_draw) {
            Ok(reg) => self.screen_draw_hotkey = Some(reg),
            Err(err) => {
                warn!("failed to bind screen-draw hotkey: {err}");
                any_conflict = true;
            }
        }

        let tooltip = self.build_tray_tooltip();
        self.tray.update_tooltip(&tooltip);

        any_conflict.then(|| {
            tr!(
                "部分快捷键被占用，请在设置中更换",
                "Some shortcuts are already in use. Change them in Settings."
            )
            .to_string()
        })
    }

    fn apply_config(&mut self, mut next: AppConfig) -> (ActiveHotkeys, Option<String>) {
        // 先换语言，后面生成的快捷键文字、托盘提示才是新语言。
        next.apply_language();
        let language_changed = self.config.language != next.language;
        let hotkeys_changed = self.config.hotkey_capture != next.hotkey_capture
            || self.config.hotkey_capture_extra != next.hotkey_capture_extra
            || self.config.hotkey_quick_copy != next.hotkey_quick_copy
            || self.config.hotkey_pin != next.hotkey_pin
            || self.config.hotkey_toggle_pins != next.hotkey_toggle_pins
            || self.config.hotkey_screen_draw != next.hotkey_screen_draw;
        let auto_check_changed = self.config.auto_check_update != next.auto_check_update;
        let dock_changed = self.config.show_floating_dock != next.show_floating_dock;
        let dock_layout_changed = self.config.floating_dock_layout != next.floating_dock_layout;
        let material_changed = self.config.material_kind != next.material_kind
            || self.config.theme_mode != next.theme_mode
            || self.config.material_blur != next.material_blur
            || self.config.material_opacity != next.material_opacity
            || self.config.material_tint != next.material_tint
            || self.config.dark_material_kind != next.dark_material_kind
            || self.config.dark_material_blur != next.dark_material_blur
            || self.config.dark_material_opacity != next.dark_material_opacity
            || self.config.dark_material_tint != next.dark_material_tint;
        let expected_history_dir = AppConfig::app_data_dir().join("history");
        if self.history.root() != expected_history_dir {
            self.history = HistoryStore::open(expected_history_dir);
            history_ui::refresh_if_open();
        }
        pin::apply_pin_preferences(
            &next.pin_card_style,
            &next.pin_glow_color,
            next.pin_glow_thickness,
            next.pin_glow_brightness,
            &next.pin_glow_display,
            &next.pin_double_click,
            next.pin_default_topmost,
        );
        self.config = next;
        if material_changed {
            material_host::set_active_config(self.config.material_config());
            refresh_all_materials();
        }
        if language_changed {
            // 设置窗口此刻还借着自己的状态，等这轮消息处理完再统一重绘所有窗口。
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_LANGUAGE_CHANGED, WPARAM(0), LPARAM(0));
            }
        }
        if dock_layout_changed {
            screen_draw::set_dock_orientation_str(&self.config.floating_dock_layout);
        }
        if dock_changed {
            screen_draw::set_dock_visible(self.config.show_floating_dock);
        }
        if !self.config.auto_check_update {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_BG_UPDATE_CHECK);
            }
            updater::set_cached_available_update(None);
        }
        let warning = if hotkeys_changed {
            self.rebind_hotkeys()
        } else {
            if auto_check_changed || language_changed {
                self.refresh_tray_tooltip();
            }
            None
        };
        (self.active_hotkeys(), warning)
    }

    fn remember_selection(&mut self, rect: PhysicalRect) {
        if self.config.last_selection != Some(rect) {
            self.config.last_selection = Some(rect);
            if let Err(err) = self.config.save() {
                warn!("failed to persist last selection: {err}");
            }
        }
    }

    fn archive_capture(&mut self, frame: &CapturedFrame, kind: &str, auto_save: bool) {
        if let Err(err) = self
            .history
            .record_frame(frame, kind, self.config.history_limit)
        {
            error!("failed to record capture history: {err}");
        }
        if auto_save && self.config.auto_save {
            let dir = PathBuf::from(&self.config.save_dir);
            if std::fs::create_dir_all(&dir).is_ok() {
                let path = dir.join(self.config.format_auto_save_filename());
                if let Ok(bytes) = frame.encode_png() {
                    if let Err(err) = std::fs::write(&path, bytes) {
                        error!("auto-save PNG failed: {err}");
                    } else {
                        info!(path = %path.display(), "auto-saved screenshot");
                    }
                }
            }
        }
    }

    /// 一键框选复制到剪贴板：若当前正处于截图蒙层中，直接将当前选区/悬停区域复制到剪贴板；
    /// 否则进入直拷选区蒙层，框选/点选松手后立即复制到剪贴板且不弹出工具栏。
    fn trigger_quick_copy_capture(&mut self) {
        if let Some(overlay) = &self.overlay {
            let _ = overlay.confirm_copy();
            return;
        }
        self.start_capture_with_mode(true);
    }

    fn start_capture(&mut self) {
        self.start_capture_with_mode(false);
    }

    fn start_capture_with_mode(&mut self, quick_copy_mode: bool) {
        if self.overlay.is_some() {
            return;
        }

        let started = Instant::now();
        let monitors = match enumerate_monitors() {
            Ok(m) if !m.is_empty() => m,
            Ok(_) => {
                warn!("no display monitors detected");
                return;
            }
            Err(err) => {
                error!("monitor enumeration failed: {err}");
                return;
            }
        };

        // 在创建 Overlay 之前先采集可见窗口轮廓并冻结桌面帧，防止抢占焦点导致悬浮弹窗消失。
        // 元素采集与截屏并行，利用截屏耗时取得光标下的元素，不额外拖慢首帧。
        let t_win = Instant::now();
        let snap_windows = virtual_bounds(&monitors)
            .map(enumerate_visible_windows)
            .unwrap_or_default();
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let snap_tracker =
            SnapTracker::start(&snap_windows, PhysicalPoint::new(cursor.x, cursor.y));
        let windows_ms = t_win.elapsed().as_millis();
        let t_cap = Instant::now();
        let snapshot = match capture_desktop(&monitors) {
            Ok(frame) => frame,
            Err(err) => {
                error!("desktop capture failed: {err}");
                return;
            }
        };
        let capture_ms = t_cap.elapsed().as_millis();
        let t_ov = Instant::now();

        match ActiveOverlay::start(
            self.hwnd,
            monitors,
            snapshot,
            snap_windows,
            snap_tracker,
            OverlayOptions {
                show_shortcut_guide: self.config.show_shortcut_guide,
                default_window_snap: self.config.default_window_snap,
                quick_copy_mode,
                last_selection: self.config.last_selection,
                initial_selection: None,
                annotation_prefs: self.config.annotation.clone(),
                pin_viewport: None,
            },
        ) {
            Ok(overlay) => {
                let overlay_ms = t_ov.elapsed().as_millis();
                self.editing_pin = None;
                self.overlay_quick_copy = quick_copy_mode;
                self.overlay = Some(overlay);
                info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    capture_ms, windows_ms, overlay_ms, quick_copy_mode, "capture overlay ready"
                );
            }
            Err(err) => error!("failed to open capture overlays: {err}"),
        }
    }

    /// 打开贴图二次标注：将原分辨率贴图合成到桌面画布并预选中该区域，复用完整矢量标注工具栏。
    fn start_pin_annotate(&mut self, pin_hwnd: HWND, pin_frame: CapturedFrame) {
        if self.overlay.is_some() {
            return;
        }
        let mut monitors = match enumerate_monitors() {
            Ok(m) if !m.is_empty() => m,
            _ => return,
        };

        let origin = PhysicalPoint::new(pin_frame.bounds.x, pin_frame.bounds.y);
        let monitor_index = monitors
            .iter()
            .position(|monitor| monitor.bounds.contains(origin))
            .or_else(|| monitors.iter().position(|monitor| monitor.is_primary))
            .unwrap_or(0);
        let bounds = monitors[monitor_index].bounds;
        let (snapshot, initial_selection, pin_viewport) = if pin_hwnd.0.is_null()
            || pin_frame.width() > bounds.width
            || pin_frame.height() > bounds.height
        {
            monitors = vec![monitors.swap_remove(monitor_index)];
            let viewport = PinViewport::new(pin_frame, &monitors[0]);
            let snapshot = CapturedFrame {
                bounds,
                bgra: [38, 32, 30, 255].repeat(bounds.width as usize * bounds.height as usize),
            };
            (snapshot, None, Some(viewport))
        } else {
            let mut snapshot = match capture_desktop(&monitors) {
                Ok(frame) => frame,
                Err(err) => {
                    error!("desktop capture failed for pin annotate: {err}");
                    return;
                }
            };
            let placed = place_frame_onto_snapshot(&mut snapshot, &pin_frame);
            (snapshot, Some(placed), None)
        };
        match ActiveOverlay::start(
            self.hwnd,
            monitors,
            snapshot,
            Vec::new(),
            SnapTracker::start(&[], PhysicalPoint::default()),
            OverlayOptions {
                show_shortcut_guide: false,
                default_window_snap: true,
                quick_copy_mode: false,
                last_selection: self.config.last_selection,
                initial_selection,
                annotation_prefs: self.config.annotation.clone(),
                pin_viewport,
            },
        ) {
            Ok(overlay) => {
                self.editing_pin = Some(pin_hwnd);
                self.overlay_quick_copy = false;
                self.overlay = Some(overlay);
                info!("opened vector annotation editor for pinned image");
            }
            Err(err) => error!("failed to open pin annotation overlay: {err}"),
        }
    }

    fn complete_capture(&mut self) {
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        let editing_pin = self.editing_pin.take();
        let quick_copy = self.overlay_quick_copy;
        self.overlay_quick_copy = false;

        // 先销毁所有全屏置顶 Overlay，再持久化标注样式偏好并执行剪贴板/保存/贴图动作。
        let (snapshot, outcome, next_prefs) = overlay.take_result();
        if self.config.annotation != next_prefs {
            self.config.annotation = next_prefs;
            if let Err(err) = self.config.save() {
                warn!("failed to persist annotation prefs: {err}");
            }
        }
        if let Some(outcome) = outcome {
            self.handle_capture_outcome(snapshot, outcome, editing_pin, quick_copy);
        }
        memory::reclaim_with_overlay_state(false);
    }

    fn handle_capture_outcome(
        &mut self,
        snapshot: CapturedFrame,
        outcome: CaptureOutcome,
        editing_pin: Option<HWND>,
        quick_copy: bool,
    ) {
        match outcome {
            CaptureOutcome::Cancelled => info!("capture cancelled"),
            CaptureOutcome::OpenHistory => {
                if let Err(err) = history_ui::open_history_window() {
                    error!("failed to open history window from overlay: {err}");
                }
            }
            CaptureOutcome::CopyColor(color) => match write_text_to_clipboard(&color) {
                Ok(()) => {
                    self.config.push_recent_color(&color);
                    let _ = self.config.save();
                    info!(%color, "copied color to clipboard");
                }
                Err(err) => error!("failed to copy color: {err}"),
            },
            CaptureOutcome::CopyImage(rect) => {
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
                let Some(cropped) = capture_image(snapshot, rect) else {
                    return;
                };
                self.archive_capture(&cropped, "复制", true);
                match write_image_to_clipboard(&cropped) {
                    Ok(()) => {
                        if quick_copy {
                            toast::show_pill_toast(trf!(
                                "已复制到剪贴板 · {} × {}",
                                "Copied to clipboard · {} × {}",
                                cropped.width(),
                                cropped.height()
                            ));
                        }
                        info!(
                            width = cropped.width(),
                            height = cropped.height(),
                            quick_copy,
                            "copied screenshot to clipboard"
                        );
                    }
                    Err(err) => {
                        error!("clipboard write failed: {err}");
                        if quick_copy {
                            toast::show_pill_toast(
                                tr!("写入剪贴板失败", "Couldn't write to the clipboard").into(),
                            );
                        }
                    }
                }
            }
            CaptureOutcome::SaveImage(rect) => {
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
                let Some(cropped) = capture_image(snapshot, rect) else {
                    return;
                };
                self.archive_capture(&cropped, "保存", false);
                match save_png_with_dialog(self.hwnd, &cropped) {
                    Ok(Some(path)) => info!(path = %path.display(), "saved screenshot"),
                    Ok(None) => info!("save dialog dismissed"),
                    Err(err) => error!("failed to save PNG: {err}"),
                }
            }
            CaptureOutcome::PinImage(rect) => {
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
                let Some(cropped) = capture_image(snapshot, rect) else {
                    return;
                };
                self.archive_capture(&cropped, "贴图", true);
                if let Some(pin_hwnd) = editing_pin {
                    match pin::replace_pin_frame(pin_hwnd, cropped) {
                        Ok(()) => {
                            info!("updated pinned image with annotations");
                            return;
                        }
                        Err(frame) => return self.spawn_pin(frame),
                    }
                }
                self.spawn_pin(cropped);
            }
            CaptureOutcome::TranslateImage(rect) => {
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
                let Some(cropped) = capture_image(snapshot, rect) else {
                    return;
                };
                let ocr_cfg = crate::ocr_config::ocr_config(&self.config);
                match translate_ui::spawn_translate_window(cropped, ocr_cfg) {
                    Ok(()) => info!("opened screenshot translation window"),
                    Err(err) => error!("failed to open translation window: {err}"),
                }
            }
            CaptureOutcome::LongScreenshot(rect) => {
                self.remember_selection(rect);
                match stitch_ui::spawn_stitch_session(rect) {
                    Ok(()) => info!("started long screenshot session"),
                    Err(err) => error!("failed to start long screenshot: {err}"),
                }
            }
            CaptureOutcome::RecordScreen(rect) => {
                self.remember_selection(rect);
                match record_ui::spawn_record_session(rect) {
                    Ok(()) => info!("started screen recording session"),
                    Err(err) => error!("failed to start screen recording: {err}"),
                }
            }
        }
    }

    fn spawn_pin(&self, frame: CapturedFrame) {
        match pin::spawn_pin_window(frame) {
            Ok(()) => info!("pinned screenshot to desktop"),
            Err(err) => error!("failed to spawn pin window: {err}"),
        }
    }
}

fn main() {
    // 界面核心不直接访问系统，需要的查询在这里接上；必须早于读取主题和绘制文字。
    din_ui_core::host::install(&host::WindowsHost);
    if ui_snapshot::enabled() {
        text::set_text_audit(ui_snapshot::check_text_fit);
    }

    logging::init_logging();
    enable_per_monitor_v2();

    let mut startup_config = AppConfig::load();
    startup_config.apply_language();

    // 提权辅助模式（创建/删除管理员开机自启动任务）：做完即退出，
    // 不抢单实例锁、不进托盘，避免和正在运行的 Din 互相干扰。
    if let Some(code) = admin_autostart::run_helper_if_requested() {
        std::process::exit(code);
    }

    // 提权重启交接时旧进程可能还没退出，等待其释放单实例锁再接管。
    let handoff = has_elevated_handoff_arg();
    let instance_result = if handoff {
        SingleInstance::acquire_with_retry(std::time::Duration::from_secs(5))
    } else {
        SingleInstance::acquire()
    };
    let instance = match instance_result {
        Ok(lock) => lock,
        Err(PlatformError::AlreadyRunning) => {
            warn!("Din is already running");
            return;
        }
        Err(err) => {
            error!("single-instance lock failed: {err}");
            return;
        }
    };

    // 「启动时以管理员身份运行」：未提权时请求一次 UAC 并交接给管理员新进程；
    // 用户取消或请求失败则继续以普通权限运行，不循环弹窗。
    if !ui_snapshot::enabled()
        && should_request_admin_on_startup(startup_config.run_as_admin, is_elevated(), handoff)
    {
        match relaunch_as_admin() {
            Ok(true) => {
                info!("relaunched as administrator, exiting unelevated instance");
                return;
            }
            Ok(false) => {
                warn!("administrator authorization cancelled, continuing unelevated");
            }
            Err(err) => {
                warn!("failed to relaunch as administrator: {err}");
            }
        }
    }
    // 管理员开机自启动任务按当前 exe 路径自愈（Din 被移动后自动修正指向）。
    if startup_config.admin_auto_start && is_elevated() && !ui_snapshot::enabled() {
        std::thread::spawn(|| {
            if let Err(err) = admin_autostart::install_task() {
                warn!("failed to refresh admin autostart task: {err}");
            }
        });
    }

    updater::cleanup_stale_update_files();
    // 后台找一次本机微信 OCR，首次识别和设置页状态都不用再等扫描。
    din_ocr::prewarm_local_ocr_detection();
    if let Err(err) = run_app() {
        error!("fatal error: {err}");
    }
    // 主线程的线程局部变量要到进程关闭阶段才析构，此时再释放材质会话或 Direct2D 工厂
    // 会让进程崩溃（0xc0000005 / 0x87a），所以必须在这里提前释放。
    din_platform::detach_thread_sessions();
    din_ui_core::release_caches();
    drop(instance);
    din_platform::exit_now();
}

/// 换版本后让资源管理器重新读一次图标：任务栏和固定的快捷方式会缓存旧的 exe 图标，
/// 不刷新就会一直显示上一版的图标。每个版本只做一次。
fn refresh_shell_icon_cache_once() {
    let marker = AppConfig::app_data_dir().join("icon_cache_version");
    let current = env!("CARGO_PKG_VERSION");
    if std::fs::read_to_string(&marker).ok().as_deref() == Some(current) {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            windows::Win32::UI::Shell::SHChangeNotify(
                windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED,
                windows::Win32::UI::Shell::SHCNF_IDLIST,
                None,
                None,
            );
        }
        let _ = std::fs::write(&marker, current);
    });
}

fn run_app() -> Result<(), PlatformError> {
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let class_name = w!("Din.ControllerWindow");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(controller_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            w!("Din"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )?
    };

    // 控制窗口一直在，拿它当剪贴板所有者，剪贴板管理器才认得出内容来自 Din。
    din_platform::set_clipboard_owner(hwnd);

    let mut config = AppConfig::load();
    config.apply_language();
    refresh_shell_icon_cache_once();
    material_host::set_active_config(config.material_config());
    pin::apply_pin_preferences(
        &config.pin_card_style,
        &config.pin_glow_color,
        config.pin_glow_thickness,
        config.pin_glow_brightness,
        &config.pin_glow_display,
        &config.pin_double_click,
        config.pin_default_topmost,
    );
    let capture_hotkey = HotKeyRegistration::register_capture(hwnd, &config.hotkey_capture).ok();
    let (capture_extra_hotkeys, _) =
        register_extra_capture_hotkeys(hwnd, &config.hotkey_capture_extra);
    let quick_copy_hotkey =
        HotKeyRegistration::register_quick_copy(hwnd, &config.hotkey_quick_copy).ok();
    let pin_hotkey = HotKeyRegistration::register_pin(hwnd, &config.hotkey_pin).ok();
    let toggle_pins_hotkey =
        HotKeyRegistration::register_toggle_pins(hwnd, &config.hotkey_toggle_pins).ok();
    let screen_draw_hotkey =
        HotKeyRegistration::register_screen_draw(hwnd, &config.hotkey_screen_draw).ok();

    let capture_label =
        format_capture_hotkey_summary(capture_hotkey.as_ref(), &capture_extra_hotkeys);
    let tooltip = match pin_hotkey.as_ref().map(|h| h.label()) {
        Some(p) => format!("Din ({capture_label} / {p})"),
        None => format!("Din ({capture_label})"),
    };
    let tray = TrayIcon::create(hwnd, &tooltip)?;

    info!(hotkey = %capture_label, "Din ready in system tray");

    let auto_check_update = config.auto_check_update;
    let show_floating_dock = config.show_floating_dock;
    let floating_dock_layout = config.floating_dock_layout.clone();
    let controller = Box::new(RefCell::new(AppController {
        hwnd,
        tray,
        capture_hotkey,
        capture_extra_hotkeys,
        quick_copy_hotkey,
        pin_hotkey,
        toggle_pins_hotkey,
        screen_draw_hotkey,
        overlay: None,
        overlay_quick_copy: false,
        editing_pin: None,
        config,
        history: HistoryStore::open_default(),
    }));
    pin::set_controller_hwnd(hwnd);
    record_ui::set_controller_hwnd(hwnd);
    settings_ui::set_controller_hwnd(hwnd);
    screen_draw::set_controller_hwnd(hwnd);
    let controller_ptr = Box::into_raw(controller);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, controller_ptr as isize);
        SetTimer(hwnd, TIMER_IDLE_MAINTENANCE, IDLE_MAINTENANCE_MS, None);
        if !ui_snapshot::enabled() {
            SetTimer(
                hwnd,
                TIMER_MATERIAL_PREWARM,
                MATERIAL_PREWARM_DELAY_MS,
                None,
            );
        }
        if auto_check_update && !ui_snapshot::enabled() {
            SetTimer(hwnd, TIMER_BG_UPDATE_CHECK, BG_UPDATE_CHECK_DELAY_MS, None);
        }
    }
    if ui_snapshot::enabled() {
        snapshot_script::start(hwnd);
    }
    if !unsafe { &*controller_ptr }.borrow().tray.show_notification(
        tr!("Din 已启动", "Din is running"),
        tr!(
            "Din 正在系统托盘运行。",
            "Din is running in the system tray."
        ),
    ) {
        warn!("failed to send Din startup notification");
    }
    screen_draw::set_dock_orientation_str(&floating_dock_layout);
    if show_floating_dock {
        screen_draw::show_floating_dock();
    }
    // 启动完成后立即修剪初始工作集，压低常驻内存基线。
    din_platform::trim_working_set();

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(hwnd, TIMER_IDLE_MAINTENANCE);
        let _ = KillTimer(hwnd, TIMER_BG_UPDATE_CHECK);
        let _ = KillTimer(hwnd, TIMER_MATERIAL_PREWARM);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(controller_ptr));
        close_remaining_windows();
    }

    Ok(())
}

/// 退出前收起并销毁还开着的窗口。
///
/// 接下来就要解除材质会话，窗口若还在屏幕上，会失去背景、变成透明的，一直留到进程结束；
/// 更新完成时设置窗口总是开着，看得最清楚。先全部隐藏再逐个销毁，也让各窗口按正常流程释放
/// 自己的资源，不用拖到线程局部变量析构。
unsafe fn close_remaining_windows() {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        (*(lparam.0 as *mut Vec<HWND>)).push(hwnd);
        BOOL(1)
    }

    let mut windows: Vec<HWND> = Vec::new();
    let _ = EnumThreadWindows(
        GetCurrentThreadId(),
        Some(collect),
        LPARAM(&mut windows as *mut Vec<HWND> as isize),
    );
    // 材质引擎的背景窗口也在其中，一起隐藏才不会先后消失。
    for &hwnd in &windows {
        if IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    for hwnd in windows {
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        // 只销毁 Din 自己的窗口；背景窗口、输入法窗口由各自的主人处理。
        // 贴图销毁时会压缩存进"恢复上次关闭的贴图"，退出时用不上，隐藏就够了。
        if class.starts_with("Din.") && class != "Din.PinWindow" {
            let _ = DestroyWindow(hwnd);
        }
    }
}

/// 切换界面语言后，已打开的窗口立即换成新语言，不用重启。
fn refresh_all_languages() {
    settings_ui::refresh_language_if_open();
    history_ui::refresh_language_if_open();
    translate_ui::refresh_language_if_open();
    refresh_all_materials();
}

/// 材质或深浅主题变化后，让所有已打开的窗口重新挂载材质并重绘。
fn refresh_all_materials() {
    settings_ui::refresh_material_if_open();
    history_ui::refresh_material_if_open();
    translate_ui::refresh_material_if_open();
    record_result::refresh_material_if_open();
    screen_draw::refresh_material_if_open();
    stitch_ui::refresh_material_if_open();
    record_ui::refresh_material_if_open();
    toast::refresh_material_if_open();
    countdown::refresh_material_if_open();
    image_editor::refresh_theme_if_open();
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppController>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let controller = &*ptr;

    match msg {
        WM_HOTKEY => {
            if settings_ui::is_recording_hotkey() {
                return LRESULT(0);
            }
            match wparam.0 as i32 {
                id if is_capture_hotkey_id(id) => controller.borrow_mut().start_capture(),
                HOTKEY_QUICK_COPY_ID => controller.borrow_mut().trigger_quick_copy_capture(),
                HOTKEY_PIN_ID => {
                    if let Err(err) = crate::pin::pin_from_clipboard() {
                        error!("failed to pin clipboard: {err}");
                    }
                }
                HOTKEY_TOGGLE_PINS_ID => {
                    let _ = crate::pin::toggle_all_pins_visibility();
                }
                HOTKEY_SCREEN_DRAW_ID => screen_draw::toggle_from_hotkey(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CAPTURE_DONE => {
            controller.borrow_mut().complete_capture();
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // 主题设为"跟随系统"时，系统切换深浅色后换用对应那一套材质。
            let next = controller
                .try_borrow()
                .ok()
                .map(|c| c.config.material_config());
            if let Some(next) = next.filter(|n| *n != material_host::active_config()) {
                material_host::set_active_config(next);
                refresh_all_materials();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LANGUAGE_CHANGED => {
            refresh_all_languages();
            LRESULT(0)
        }
        pin::WM_PIN_ANNOTATE => {
            if lparam.0 != 0 {
                let payload = Box::from_raw(lparam.0 as *mut (HWND, CapturedFrame));
                let (pin_hwnd, frame) = *payload;
                controller.borrow_mut().start_pin_annotate(pin_hwnd, frame);
            }
            LRESULT(0)
        }
        record_ui::WM_RECORD_FINISHED => {
            if lparam.0 != 0 {
                toast::hide_pill();
                let mut notice = Box::from_raw(lparam.0 as *mut record_ui::RecordFinishNotice);
                match notice.saved_path.clone() {
                    Some(path) => record_result::show(record_result::RecordResult {
                        path,
                        duration_ms: notice.duration_ms,
                        bytes: notice.bytes,
                        frames: notice.frames,
                        dropped: notice.dropped,
                        thumbnail: notice.thumbnail.take(),
                    }),
                    // 初始化或保存失败时没有可交互的成品，仍用轻提示说明原因。
                    None => toast::show_toast(notice.title, notice.subtitle, None),
                }
                memory::reclaim_after_transient_close();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == snapshot_script::TIMER_UI_SNAPSHOT => {
            snapshot_script::on_timer(hwnd, controller);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_MATERIAL_PREWARM => {
            let _ = KillTimer(hwnd, TIMER_MATERIAL_PREWARM);
            material_host::prewarm();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_IDLE_MAINTENANCE => {
            let has_overlay = controller.borrow().overlay.is_some();
            memory::periodic_idle_maintenance(has_overlay);
            LRESULT(0)
        }
        screen_draw::WM_DOCK_LAYOUT_CHANGED => {
            let next_layout = screen_draw::current_dock_orientation_str().to_string();
            let mut c = controller.borrow_mut();
            if c.config.floating_dock_layout != next_layout {
                c.config.floating_dock_layout = next_layout;
                if let Err(err) = c.config.save() {
                    warn!("failed to persist floating dock layout: {err}");
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_BG_UPDATE_CHECK => {
            let _ = KillTimer(hwnd, TIMER_BG_UPDATE_CHECK);
            if !controller.borrow().config.auto_check_update {
                return LRESULT(0);
            }
            let hwnd_raw = hwnd.0 as isize;
            std::thread::spawn(move || {
                let res = updater::check_latest_release();
                let payload = Box::into_raw(Box::new(res));
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_BG_UPDATE_DONE,
                    WPARAM(0),
                    LPARAM(payload as isize),
                );
            });
            LRESULT(0)
        }
        WM_BG_UPDATE_DONE => {
            if lparam.0 != 0 {
                let res = *Box::from_raw(lparam.0 as *mut updater::UpdateCheckResult);
                let (enabled, ignored) = {
                    let c = controller.borrow();
                    (
                        c.config.auto_check_update,
                        c.config.ignored_update_version.clone(),
                    )
                };
                if !enabled {
                    return LRESULT(0);
                }
                if let updater::UpdateCheckResult::UpdateAvailable { ref latest, .. } = res {
                    if *latest == ignored {
                        return LRESULT(0);
                    }
                    updater::sync_cached_from_check_result(&res);
                    controller.borrow().refresh_tray_tooltip();
                    settings_ui::refresh_update_badge();
                    info!(latest = %latest, "background update available");
                    toast::show_action_toast(
                        trf!("Din 有新版本 {latest}", "Din {latest} is available"),
                        tr!("点击前往设置，右键托盘可关闭提醒", "Click to open Settings. Right-click the tray icon to turn off reminders.").into(),
                        hwnd,
                        WM_OPEN_UPDATE_SETTINGS,
                    );
                } else {
                    updater::sync_cached_from_check_result(&res);
                    controller.borrow().refresh_tray_tooltip();
                    settings_ui::refresh_update_badge();
                }
            }
            LRESULT(0)
        }
        settings_ui::WM_UPDATE_STATE_CHANGED => {
            controller.borrow().refresh_tray_tooltip();
            LRESULT(0)
        }
        WM_OPEN_UPDATE_SETTINGS => {
            let (current, active) = {
                let c = controller.borrow();
                (c.config.clone(), c.active_hotkeys())
            };
            let ctrl_addr = ptr as usize;
            if let Err(err) =
                settings_ui::open_settings_about(&current, active, false, move |next| {
                    let c = &*(ctrl_addr as *const RefCell<AppController>);
                    c.borrow_mut().apply_config(next)
                })
            {
                error!("failed to open settings about tab: {err}");
            }
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            match lparam.0 as u32 {
                WM_LBUTTONDBLCLK => controller.borrow_mut().start_capture(),
                WM_RBUTTONUP => {
                    let (capture_summary, active, colors, available_tag) = {
                        let c = controller.borrow();
                        (
                            c.capture_summary_label(),
                            c.active_hotkeys(),
                            c.config.recent_colors.clone(),
                            c.visible_available_update(),
                        )
                    };
                    crate::tray_menu::show(
                        hwnd,
                        &TrayMenuState {
                            capture_hotkey: &capture_summary,
                            screen_draw_hotkey: active.screen_draw.as_deref(),
                            screen_draw_active: screen_draw::is_dock_visible(),
                            pin_hotkey: active.pin.as_deref(),
                            toggle_pins_hotkey: active.toggle_pins.as_deref(),
                            pins_hidden: crate::pin::are_pins_hidden(),
                            recent_colors: &colors,
                            available_update: available_tag.as_deref(),
                            is_elevated: is_elevated(),
                        },
                    );
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            match cmd {
                CMD_CAPTURE => controller.borrow_mut().start_capture(),
                CMD_SCREEN_DRAW => screen_draw::toggle_dock_from_tray(),
                CMD_PIN_CLIPBOARD => {
                    if let Err(err) = crate::pin::pin_from_clipboard() {
                        error!("failed to pin clipboard: {err}");
                    }
                }
                CMD_TOGGLE_PINS => {
                    let _ = crate::pin::toggle_all_pins_visibility();
                }
                CMD_RESTORE_PIN => {
                    if let Err(err) = crate::pin::restore_last_pin() {
                        error!("failed to restore closed pin: {err}");
                    }
                }
                CMD_UNTHRU_PINS => crate::pin::disable_all_click_through(),
                c if (CMD_RECENT_COLOR_BASE..CMD_RECENT_COLOR_BASE + 10).contains(&c) => {
                    let idx = c - CMD_RECENT_COLOR_BASE;
                    if let Some(color) = controller.borrow().config.recent_colors.get(idx).cloned()
                    {
                        if let Err(err) = write_text_to_clipboard(&color) {
                            error!("failed to copy recent color: {err}");
                        }
                    }
                }
                CMD_HISTORY => {
                    if let Err(err) = history_ui::open_history_window() {
                        error!("failed to open history window: {err}");
                    }
                }
                CMD_SETTINGS => {
                    let (current, active) = {
                        let c = controller.borrow();
                        (c.config.clone(), c.active_hotkeys())
                    };
                    let ctrl_addr = ptr as usize;
                    if let Err(err) =
                        settings_ui::open_settings_window(&current, active, move |next| {
                            let c = &*(ctrl_addr as *const RefCell<AppController>);
                            c.borrow_mut().apply_config(next)
                        })
                    {
                        error!("failed to open settings window: {err}");
                    }
                }
                CMD_UPDATE => {
                    let (current, active) = {
                        let c = controller.borrow();
                        (c.config.clone(), c.active_hotkeys())
                    };
                    let ctrl_addr = ptr as usize;
                    if let Err(err) =
                        settings_ui::open_settings_about(&current, active, false, move |next| {
                            let c = &*(ctrl_addr as *const RefCell<AppController>);
                            c.borrow_mut().apply_config(next)
                        })
                    {
                        error!("failed to open settings for update: {err}");
                    }
                }
                CMD_IGNORE_UPDATE => {
                    if let Some(info) = updater::cached_available_update() {
                        let mut c = controller.borrow_mut();
                        c.config.ignored_update_version = info.latest;
                        if let Err(err) = c.config.save() {
                            warn!("failed to persist ignored update version: {err}");
                        }
                        updater::set_cached_available_update(None);
                        toast::close_toast();
                        c.refresh_tray_tooltip();
                        settings_ui::sync_external_update_prefs(
                            c.config.auto_check_update,
                            &c.config.ignored_update_version,
                        );
                    }
                }
                CMD_DISABLE_UPDATE_NOTIFY => {
                    let mut c = controller.borrow_mut();
                    c.config.auto_check_update = false;
                    if let Err(err) = c.config.save() {
                        warn!("failed to persist auto_check_update=false: {err}");
                    }
                    let _ = KillTimer(hwnd, TIMER_BG_UPDATE_CHECK);
                    updater::set_cached_available_update(None);
                    toast::close_toast();
                    c.refresh_tray_tooltip();
                    settings_ui::sync_external_update_prefs(
                        false,
                        &c.config.ignored_update_version,
                    );
                }
                CMD_RESTART_AS_ADMIN => {
                    if is_elevated() || ui_snapshot::enabled() {
                        // 已是管理员（菜单项本应置灰）或快照模式：什么都不做。
                    } else {
                        match relaunch_as_admin() {
                            Ok(true) => {
                                info!("relaunched as administrator from tray menu");
                                screen_draw::hide_floating_dock();
                                PostQuitMessage(0);
                            }
                            Ok(false) => {
                                info!("administrator restart cancelled by user");
                                toast::show_pill_toast(
                                    tr!("已取消管理员授权", "Administrator approval was cancelled")
                                        .to_string(),
                                );
                            }
                            Err(err) => {
                                error!("failed to restart as administrator: {err}");
                                toast::show_toast(
                                    tr!(
                                        "无法以管理员身份重启",
                                        "Couldn't restart as administrator"
                                    )
                                    .to_string(),
                                    format!("{err}"),
                                    None,
                                );
                            }
                        }
                    }
                }
                CMD_EXIT => {
                    screen_draw::hide_floating_dock();
                    PostQuitMessage(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn capture_image(snapshot: CapturedFrame, rect: PhysicalRect) -> Option<CapturedFrame> {
    if snapshot.bounds == rect {
        Some(snapshot)
    } else {
        snapshot.crop_global(rect)
    }
}

/// 将贴图原分辨率画面贴合到桌面快照中（尽量保持原位置并限制在虚拟桌面内），返回预选区域。
fn place_frame_onto_snapshot(snapshot: &mut CapturedFrame, pin: &CapturedFrame) -> PhysicalRect {
    let sb = snapshot.bounds;
    let w = pin.width().min(sb.width);
    let h = pin.height().min(sb.height);
    let max_x = sb.right() - w as i32;
    let max_y = sb.bottom() - h as i32;
    let gx = pin.bounds.x.clamp(sb.x, max_x);
    let gy = pin.bounds.y.clamp(sb.y, max_y);

    let dst_x0 = (gx - sb.x) as usize;
    let dst_y0 = (gy - sb.y) as usize;
    let dst_w = sb.width as usize;
    let src_w = pin.width() as usize;
    let copy_bytes = w as usize * 4;

    for y in 0..h as usize {
        let src_off = y * src_w * 4;
        let dst_off = ((dst_y0 + y) * dst_w + dst_x0) * 4;
        snapshot.bgra[dst_off..dst_off + copy_bytes]
            .copy_from_slice(&pin.bgra[src_off..src_off + copy_bytes]);
    }
    PhysicalRect::new(gx, gy, w, h)
}
