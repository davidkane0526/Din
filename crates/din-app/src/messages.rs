//! 主控制窗口的消息。

use super::controller::AppController;
use super::{
    countdown, history_ui, image_editor, material_host, memory, pin, record_result, record_ui,
    screen_draw, settings_ui, stitch_ui, toast, translate_ui, ui_snapshot, updater,
    TIMER_BG_UPDATE_CHECK, TIMER_IDLE_MAINTENANCE, TIMER_MATERIAL_PREWARM, TIMER_TRAY_RETRY,
    WM_BG_UPDATE_DONE, WM_LANGUAGE_CHANGED, WM_OPEN_UPDATE_SETTINGS,
};
use crate::overlay::WM_CAPTURE_DONE;
use din_core::HotkeyAction;
use din_core::{tr, trf, CapturedFrame};
use din_core::{
    TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY,
    CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};
use din_platform::{
    hotkey_action, is_elevated, relaunch_as_admin, taskbar_created_message, tray_retry_delay_ms,
    write_text_to_clipboard, WM_TRAY_ICON,
};
use din_ui_core::archive;
use std::cell::RefCell;
use tracing::{error, info, warn};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, SetTimer,
    GWLP_USERDATA, WM_COMMAND, WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER,
};

fn restore_tray_icon(controller: &RefCell<AppController>, hwnd: HWND) {
    match controller.try_borrow() {
        Ok(c) => c.show_tray_icon(),
        // 广播可能在处理别的消息时插进来，等那边做完再放图标。
        Err(_) => unsafe {
            SetTimer(hwnd, TIMER_TRAY_RETRY, tray_retry_delay_ms(0), None);
        },
    }
}

/// 切换界面语言后，已打开的窗口立即换成新语言，不用重启。
pub fn refresh_all_languages() {
    settings_ui::refresh_language_if_open();
    history_ui::refresh_language_if_open();
    translate_ui::refresh_language_if_open();
    refresh_all_materials();
}

/// 材质或深浅主题变化后，让所有已打开的窗口重新挂载材质并重绘。
pub fn refresh_all_materials() {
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

pub unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 剪贴板可能在处理别的消息时来取内容，退出时控制器已经收起也会来，所以不经过它。
    if din_platform::handle_clipboard_message(hwnd, msg, wparam) {
        return LRESULT(0);
    }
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
            match hotkey_action(wparam.0 as i32) {
                Some(HotkeyAction::Capture | HotkeyAction::CaptureExtra(_)) => {
                    controller.borrow_mut().start_capture()
                }
                Some(HotkeyAction::QuickCopy) => {
                    controller.borrow_mut().trigger_quick_copy_capture()
                }
                Some(HotkeyAction::Pin) => {
                    if let Err(err) = crate::pin::pin_from_clipboard() {
                        error!("failed to pin clipboard: {err}");
                    }
                }
                Some(HotkeyAction::TogglePins) => {
                    let _ = crate::pin::toggle_all_pins_visibility();
                }
                Some(HotkeyAction::ScreenDraw) => screen_draw::toggle_from_hotkey(),
                None => {}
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
        WM_ENDSESSION => {
            // 关机或注销：返回后进程随时会被结束，先把截图和贴图写完。
            if wparam.0 != 0 {
                pin::save_open_pins();
                archive::wait_idle();
            }
            LRESULT(0)
        }
        WM_LANGUAGE_CHANGED => on_language_changed(),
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
        #[cfg(feature = "ui-snapshots")]
        WM_TIMER if wparam.0 == crate::snapshot_script::TIMER_UI_SNAPSHOT => {
            crate::snapshot_script::on_timer(hwnd, controller);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_MATERIAL_PREWARM => {
            let _ = KillTimer(hwnd, TIMER_MATERIAL_PREWARM);
            material_host::prewarm();
            // 托盘、消息循环和材质都已就绪，算是正常启动了。
            updater::report_started();
            if updater::update_failed() {
                toast::show_toast(
                    tr!("更新没有成功", "The update didn't work").into(),
                    tr!(
                        "新版没能正常打开，已换回原来的版本",
                        "The new version couldn't start, so Din went back to the previous one"
                    )
                    .into(),
                    None,
                );
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_IDLE_MAINTENANCE => {
            let has_overlay = controller.borrow().overlay.is_some();
            memory::periodic_idle_maintenance(has_overlay);
            pin::save_open_pins();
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
            let channel = {
                let c = controller.borrow();
                if !c.config.auto_check_update {
                    return LRESULT(0);
                }
                c.config.update_channel
            };
            let hwnd_raw = hwnd.0 as isize;
            din_core::background(move || {
                let res = updater::check_latest_release(channel);
                let payload = Box::into_raw(Box::new((channel, res)));
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_BG_UPDATE_DONE,
                    WPARAM(0),
                    LPARAM(payload as isize),
                );
            });
            LRESULT(0)
        }
        WM_BG_UPDATE_DONE => on_background_update(controller, hwnd, lparam),
        settings_ui::WM_UPDATE_STATE_CHANGED => {
            controller.borrow().refresh_tray_tooltip();
            LRESULT(0)
        }
        WM_OPEN_UPDATE_SETTINGS => {
            let (current, active) = {
                let c = controller.borrow();
                (c.config.clone(), c.hotkeys.active())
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
        WM_TRAY_ICON => on_tray_icon(controller, hwnd, lparam),
        WM_TIMER if wparam.0 == TIMER_TRAY_RETRY => {
            restore_tray_icon(controller, hwnd);
            LRESULT(0)
        }
        // 资源管理器重启后托盘是空的，把图标加回去。
        _ if taskbar_created_message() == Some(msg) => {
            if let Ok(c) = controller.try_borrow() {
                c.tray_attempts.set(0);
            }
            restore_tray_icon(controller, hwnd);
            LRESULT(0)
        }
        WM_COMMAND => on_command(controller, hwnd, wparam),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 切换界面语言后刷新各窗口。
pub unsafe fn on_language_changed() -> LRESULT {
    refresh_all_languages();
    LRESULT(0)
}

/// 后台检查更新的结果。
pub unsafe fn on_background_update(
    controller: &RefCell<AppController>,
    hwnd: HWND,
    lparam: LPARAM,
) -> LRESULT {
    if lparam.0 != 0 {
        let (channel, res) =
            *Box::from_raw(lparam.0 as *mut (updater::UpdateChannel, updater::UpdateCheckResult));
        let (enabled, ignored) = {
            let c = controller.borrow();
            (
                // 检查期间切换过通道，这个结果就作废。
                c.config.auto_check_update && c.config.update_channel == channel,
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
                tr!(
                    "点击前往设置，右键托盘可关闭提醒",
                    "Click to open Settings. Right-click the tray icon to turn off reminders."
                )
                .into(),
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

/// 托盘图标的点击与通知。
pub unsafe fn on_tray_icon(
    controller: &RefCell<AppController>,
    hwnd: HWND,
    lparam: LPARAM,
) -> LRESULT {
    match lparam.0 as u32 {
        WM_LBUTTONDBLCLK => controller.borrow_mut().start_capture(),
        WM_RBUTTONUP => {
            let (capture_summary, active, colors, available_tag) = {
                let c = controller.borrow();
                (
                    c.hotkeys.capture_summary(),
                    c.hotkeys.active(),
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

/// 托盘菜单命令。
pub unsafe fn on_command(
    controller: &RefCell<AppController>,
    hwnd: HWND,
    wparam: WPARAM,
) -> LRESULT {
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
            if let Some(color) = controller.borrow().config.recent_colors.get(idx).cloned() {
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
                (c.config.clone(), c.hotkeys.active())
            };
            let ctrl_addr = std::ptr::from_ref(controller) as usize;
            if let Err(err) = settings_ui::open_settings_window(&current, active, move |next| {
                let c = &*(ctrl_addr as *const RefCell<AppController>);
                c.borrow_mut().apply_config(next)
            }) {
                error!("failed to open settings window: {err}");
            }
        }
        CMD_UPDATE => {
            let (current, active) = {
                let c = controller.borrow();
                (c.config.clone(), c.hotkeys.active())
            };
            let ctrl_addr = std::ptr::from_ref(controller) as usize;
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
            settings_ui::sync_external_update_prefs(false, &c.config.ignored_update_version);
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
                            tr!("无法以管理员身份重启", "Couldn't restart as administrator")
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
