//! 主控制器：快捷键、截图流程与结果处理。

use super::messages::refresh_all_materials;
use super::{
    history_ui, material_host, memory, pin, record_ui, screen_draw, stitch_ui, toast, translate_ui,
    updater, CHANNEL_CHECK_DELAY_MS, TIMER_BG_UPDATE_CHECK, TIMER_TRAY_RETRY, WM_LANGUAGE_CHANGED,
};
use crate::config::AppConfig;
use crate::history::HistoryStore;
use crate::host::Screen;
use crate::overlay::{ActiveOverlay, OverlayOptions};
use crate::session::CaptureOutcome;
use crate::settings_ui::ActiveHotkeys;
use din_core::{tr, trf, virtual_bounds, CapturedFrame, LazyPng, PhysicalPoint, PhysicalRect};
use din_core::{ScreenCapture, Tray};
use din_platform::{
    save_png_with_dialog, tray_retry_delay_ms, write_bitmap_with_lazy_png, write_text_to_clipboard,
    ClipboardBitmap, SnapTracker, TrayIcon, WindowHotkeys,
};
use din_ui_core::archive::{self, ArchiveJob};
use din_ui_core::hotkeys::Hotkeys;
use din_ui_core::pin_viewport::PinViewport;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tracing::{error, info, warn};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, KillTimer, PostMessageW, SetTimer};

pub struct AppController {
    pub hwnd: HWND,
    pub tray: TrayIcon,
    /// 托盘图标连续几次没放上去，决定下次隔多久再试。
    pub tray_attempts: Cell<u32>,
    pub hotkeys: Hotkeys<WindowHotkeys>,
    pub overlay: Option<ActiveOverlay>,
    pub overlay_quick_copy: bool,
    pub editing_pin: Option<HWND>,
    pub config: AppConfig,
    /// 截图历史所在的文件夹，数据目录切换后跟着换。
    pub history_dir: PathBuf,
}

impl AppController {
    pub fn visible_available_update(&self) -> Option<String> {
        if !self.config.auto_check_update {
            return None;
        }
        let info = updater::cached_available_update()?;
        if info.latest == self.config.ignored_update_version {
            return None;
        }
        Some(info.latest)
    }

    /// 把托盘图标放上去；任务栏还没准备好时定时再试，直到成功。
    pub fn show_tray_icon(&self) {
        unsafe {
            if self.tray.show() {
                let _ = KillTimer(self.hwnd, TIMER_TRAY_RETRY);
                self.tray_attempts.set(0);
                return;
            }
            let attempt = self.tray_attempts.get();
            if attempt == 0 {
                warn!("failed to add tray icon, will retry");
            }
            self.tray_attempts.set(attempt.saturating_add(1));
            SetTimer(
                self.hwnd,
                TIMER_TRAY_RETRY,
                tray_retry_delay_ms(attempt),
                None,
            );
        }
    }

    pub fn refresh_tray_tooltip(&self) {
        let update = self.visible_available_update();
        self.tray
            .set_tooltip(&self.hotkeys.tray_tooltip(update.as_deref()));
    }

    /// 释放旧热键并按当前配置重新注册全局热键，返回冲突提示（如有）。
    pub fn rebind_hotkeys(&mut self) -> Option<String> {
        let all_bound = self.hotkeys.rebind(&self.config);
        self.refresh_tray_tooltip();
        (!all_bound).then(|| {
            tr!(
                "部分快捷键被占用，请在设置中更换",
                "Some shortcuts are already in use. Change them in Settings."
            )
            .to_string()
        })
    }

    pub fn apply_config(&mut self, mut next: AppConfig) -> (ActiveHotkeys, Option<String>) {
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
        let channel_changed = self.config.update_channel != next.update_channel;
        let dock_changed = self.config.show_floating_dock != next.show_floating_dock;
        let dock_layout_changed = self.config.floating_dock_layout != next.floating_dock_layout;
        let material_changed = self.config.material_kind != next.material_kind
            || self.config.theme_mode != next.theme_mode
            || self.config.popup_elevation != next.popup_elevation
            || self.config.material_blur != next.material_blur
            || self.config.material_opacity != next.material_opacity
            || self.config.material_tint != next.material_tint
            || self.config.dark_material_kind != next.dark_material_kind
            || self.config.dark_material_blur != next.dark_material_blur
            || self.config.dark_material_opacity != next.dark_material_opacity
            || self.config.dark_material_tint != next.dark_material_tint;
        let history_dir = HistoryStore::default_dir();
        if self.history_dir != history_dir {
            self.history_dir = history_dir;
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
        let restore_changed = self.config.restore_pins != next.restore_pins;
        if restore_changed {
            // 关掉时连已经存下的图片一起删掉。
            pin::set_restore_enabled(next.restore_pins);
            pin::save_open_pins();
        }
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
        } else if channel_changed {
            // 已发现的版本属于原来的通道，清掉后马上按新通道重新检查。
            updater::set_cached_available_update(None);
            toast::close_toast();
            unsafe {
                SetTimer(
                    self.hwnd,
                    TIMER_BG_UPDATE_CHECK,
                    CHANNEL_CHECK_DELAY_MS,
                    None,
                );
            }
        }
        let warning = if hotkeys_changed {
            self.rebind_hotkeys()
        } else {
            if auto_check_changed || channel_changed || language_changed {
                self.refresh_tray_tooltip();
            }
            None
        };
        (self.hotkeys.active(), warning)
    }

    pub fn remember_selection(&mut self, rect: PhysicalRect) {
        if self.config.last_selection != Some(rect) {
            self.config.last_selection = Some(rect);
            if let Err(err) = self.config.save() {
                warn!("failed to persist last selection: {err}");
            }
        }
    }

    /// 把截图交给后台写进历史，按设置再自动保存一份。
    pub fn archive_capture(&self, png: Arc<LazyPng>, kind: &'static str, auto_save: bool) {
        let auto_save = (auto_save && self.config.auto_save).then(|| {
            PathBuf::from(&self.config.save_dir).join(self.config.format_auto_save_filename())
        });
        let job = ArchiveJob {
            png,
            kind,
            history_dir: self.history_dir.clone(),
            history_limit: self.config.history_limit,
            auto_save,
        };
        archive::submit(job, |err| error!("failed to archive capture: {err}"));
    }

    /// 一键框选复制到剪贴板：若当前正处于截图蒙层中，直接将当前选区/悬停区域复制到剪贴板；
    /// 否则进入直拷选区蒙层，框选/点选松手后立即复制到剪贴板且不弹出工具栏。
    pub fn trigger_quick_copy_capture(&mut self) {
        if let Some(overlay) = &self.overlay {
            let _ = overlay.confirm_copy();
            return;
        }
        self.start_capture_with_mode(true);
    }

    pub fn start_capture(&mut self) {
        self.start_capture_with_mode(false);
    }

    pub fn start_capture_with_mode(&mut self, quick_copy_mode: bool) {
        if self.overlay.is_some() {
            return;
        }

        let started = Instant::now();
        let monitors = match Screen.monitors() {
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
        let mut snap_windows = virtual_bounds(&monitors)
            .map(|desktop| Screen.windows(desktop))
            .unwrap_or_default();
        crate::pin::mark_pins(&mut snap_windows);
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let snap_tracker =
            SnapTracker::start(&snap_windows, PhysicalPoint::new(cursor.x, cursor.y));
        let windows_ms = t_win.elapsed().as_millis();
        let t_cap = Instant::now();
        let snapshot = match Screen.capture_desktop(&monitors) {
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
                initial_cut: None,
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
    pub fn start_pin_annotate(&mut self, pin_hwnd: HWND, pin_frame: CapturedFrame) {
        if self.overlay.is_some() {
            return;
        }
        let mut monitors = match Screen.monitors() {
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
        let mut initial_cut = None;
        let (snapshot, initial_selection, pin_viewport) = if pin_hwnd.0.is_null()
            || pin_frame.width() > bounds.width
            || pin_frame.height() > bounds.height
        {
            monitors = vec![monitors.swap_remove(monitor_index)];
            let viewport = PinViewport::new(pin_frame, &monitors[0]);
            let snapshot = CapturedFrame {
                transparent: false,
                bounds,
                bgra: [38, 32, 30, 255].repeat(bounds.width as usize * bounds.height as usize),
            };
            (snapshot, None, Some(viewport))
        } else {
            let mut snapshot = match Screen.capture_desktop(&monitors) {
                Ok(frame) => frame,
                Err(err) => {
                    error!("desktop capture failed for pin annotate: {err}");
                    return;
                }
            };
            let placed = place_frame_onto_snapshot(&mut snapshot, &pin_frame);
            if pin_frame.transparent {
                initial_cut = Some(CapturedFrame {
                    bounds: placed,
                    ..pin_frame
                });
            }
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
                initial_cut,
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

    pub fn complete_capture(&mut self) {
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        let editing_pin = self.editing_pin.take();
        let quick_copy = self.overlay_quick_copy;
        self.overlay_quick_copy = false;

        // 先销毁所有全屏置顶 Overlay，再持久化标注样式偏好并执行剪贴板/保存/贴图动作。
        let (snapshot, outcome, next_prefs) = overlay.take_result();
        let prefs_changed = self.config.annotation != next_prefs;
        self.config.annotation = next_prefs;
        // 复制时剪贴板最急，设置等写完剪贴板再存。
        let copying = matches!(outcome, Some(CaptureOutcome::CopyImage(_)));
        if prefs_changed && !copying {
            self.save_prefs();
        }
        if let Some(outcome) = outcome {
            self.handle_capture_outcome(snapshot, outcome, editing_pin, quick_copy);
        }
        if prefs_changed && copying {
            self.save_prefs();
        }
        memory::reclaim_with_overlay_state(false);
    }

    fn save_prefs(&self) {
        if let Err(err) = self.config.save() {
            warn!("failed to persist annotation prefs: {err}");
        }
    }

    pub fn handle_capture_outcome(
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
                if let Some(cropped) = capture_image(snapshot, rect) {
                    self.copy_capture(cropped, quick_copy);
                }
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
            }
            CaptureOutcome::SaveImage(rect) => {
                if editing_pin.is_none() {
                    self.remember_selection(rect);
                }
                let Some(cropped) = capture_image(snapshot, rect) else {
                    return;
                };
                let png = Arc::new(LazyPng::new(cropped.clone()));
                self.archive_capture(png, "保存", false);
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
                let png = Arc::new(LazyPng::new(cropped.clone()));
                self.archive_capture(png, "贴图", true);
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

    /// 先写剪贴板，再把同一份图交给后台归档。
    fn copy_capture(&self, frame: CapturedFrame, quick_copy: bool) {
        let (width, height) = (frame.width(), frame.height());
        let bitmap = ClipboardBitmap::new(&frame);
        let png = Arc::new(LazyPng::new(frame));
        let written = write_bitmap_with_lazy_png(&bitmap, Arc::clone(&png));
        self.archive_capture(png, "复制", true);
        let notice = match written {
            Ok(()) => {
                info!(width, height, quick_copy, "copied screenshot to clipboard");
                trf!(
                    "已复制到剪贴板 · {width} × {height}",
                    "Copied to clipboard · {width} × {height}"
                )
            }
            Err(err) => {
                error!("clipboard write failed: {err}");
                tr!("写入剪贴板失败", "Couldn't write to the clipboard").into()
            }
        };
        if quick_copy {
            toast::show_pill_toast(notice);
        }
    }

    pub fn spawn_pin(&self, frame: CapturedFrame) {
        match pin::spawn_pin_window(frame) {
            Ok(()) => info!("pinned screenshot to desktop"),
            Err(err) => error!("failed to spawn pin window: {err}"),
        }
    }
}

pub fn capture_image(snapshot: CapturedFrame, rect: PhysicalRect) -> Option<CapturedFrame> {
    if snapshot.bounds == rect {
        Some(snapshot)
    } else {
        snapshot.crop_global(rect)
    }
}

/// 将贴图原分辨率画面贴合到桌面快照中（尽量保持原位置并限制在虚拟桌面内），返回预选区域。
pub fn place_frame_onto_snapshot(
    snapshot: &mut CapturedFrame,
    pin: &CapturedFrame,
) -> PhysicalRect {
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
        let src = &pin.bgra[src_off..src_off + copy_bytes];
        let dst = &mut snapshot.bgra[dst_off..dst_off + copy_bytes];
        if !pin.transparent {
            dst.copy_from_slice(src);
            continue;
        }
        for (d, s) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0)
        {
            let a = s[3] as u32;
            for c in 0..3 {
                d[c] = ((s[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
    PhysicalRect::new(gx, gy, w, h)
}
