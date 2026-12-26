//! 点击各控件的动作。

use super::actions::{
    apply_dropdown_choice, clear_reset_confirm, persist_config, run_modal_dialog, set_notice,
    toggle_admin_auto_start, ModalDialogAction,
};
use super::keys::apply_edit_text;
use super::update::{notify_controller_update_state, start_check_or_install_update};
use super::window::sync_settings_material;
use super::{
    EM_SETPASSWORDCHAR, EM_SETSEL, RESET_CONFIRM_DURATION_MS, SETTINGS_WIN, TIMER_RESET_CONFIRM,
    WM_AI_TEST_DONE,
};
use crate::canvas::COLOR_PALETTE;
use crate::config::{AnnotationPrefs, AppConfig};
use crate::floating_ui::mouse_point;
use crate::updater::set_cached_available_update;
use din_core::{tr, PhysicalRect, MAX_EXTRA_CAPTURE_HOTKEYS};
use din_ocr::{detect_local_ocr_paths, AiVisionOcrEngine};
use din_ui_core::settings::*;
use std::path::PathBuf;
use std::process::Command;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SendMessageW, SetTimer, SetWindowTextW, ShowWindow, SW_HIDE, SW_SHOW,
};

/// 点击控件。
pub unsafe fn on_left_down(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = mouse_point(lparam);
    let mut open_edit: Option<(HWND, String, PhysicalRect, f32, bool)> = None;
    let mut hide_edit: Option<HWND> = None;
    let mut modal_action: Option<ModalDialogAction> = None;
    let mut start_sb_capture = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            let hit = st.ui.hits.iter().rev().find(|h| h.rect.contains(pt)).copied();
            if let Some(prev_inp) = st.ui.focused_input.take() {
                apply_edit_text(st, prev_inp);
                hide_edit = Some(st.inline_edit);
            }
            if !matches!(
                hit.map(|h| h.id),
                Some(ControlId::RecordHotkey(_) | ControlId::AddCaptureHotkey)
            ) {
                st.ui.recording_hotkey = None;
            }
            if !matches!(hit.map(|h| h.id), Some(ControlId::ResetDefaults)) {
                clear_reset_confirm(st);
            }

            match hit.map(|h| (h.id, h.rect)) {
                Some((ControlId::ScrollbarThumb, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.dragging_scrollbar = Some((pt.y, st.ui.scroll_y));
                    start_sb_capture = true;
                }
                Some((ControlId::ScrollbarTrack, _)) => {
                    st.ui.open_dropdown = None;
                    if let (Some(track), Some(thumb)) =
                        (st.ui.scrollbar_track, st.ui.scrollbar_thumb)
                    {
                        let travel = (track.height as i32 - thumb.height as i32).max(1);
                        let rel =
                            (pt.y - track.y - thumb.height as i32 / 2).clamp(0, travel);
                        st.ui.scroll_y = ((rel as f32 / travel as f32) * st.ui.max_scroll as f32)
                            .round() as i32;
                        st.ui.dragging_scrollbar = Some((pt.y, st.ui.scroll_y));
                        start_sb_capture = true;
                    }
                }
                Some((ControlId::DropdownOption(dd_id, idx), _)) => {
                    st.ui.open_dropdown = None;
                    apply_dropdown_choice(st, dd_id, idx);
                }
                Some((ControlId::Dropdown(dd_id), rect)) => {
                    if st.ui.open_dropdown.is_some_and(|(cur, _)| cur == dd_id) {
                        st.ui.open_dropdown = None;
                    } else {
                        st.ui.open_dropdown = Some((dd_id, rect));
                    }
                }
                Some((ControlId::Tab(tab), _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.search_query.clear();
                    st.ui.search_focused = false;
                    if st.ui.tab != tab {
                        st.ui.tab = tab;
                        st.ui.scroll_y = 0;
                    }
                }
                Some((ControlId::SearchBox, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.search_focused = true;
                }
                Some((ControlId::SearchResult(tab), _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.search_query.clear();
                    st.ui.search_focused = false;
                    st.ui.tab = tab;
                    st.ui.scroll_y = 0;
                }
                Some((ControlId::Segment(dd_id, idx), _)) => {
                    st.ui.open_dropdown = None;
                    apply_dropdown_choice(st, dd_id, idx);
                }
                Some((ControlId::Slider(dd_id), rect)) => {
                    st.ui.open_dropdown = None;
                    let idx = slider_idx_at(pt.x, rect, dropdown_option_count(dd_id));
                    st.ui.dragging_slider = Some(dd_id);
                    st.ui.slider_last_idx = Some(idx);
                    start_sb_capture = true;
                    apply_dropdown_choice(st, dd_id, idx);
                }
                Some((ControlId::CheckAutoStart, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.auto_start = !st.ui.config.auto_start;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), true);
                }
                Some((ControlId::CheckRunAsAdmin, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.run_as_admin = !st.ui.config.run_as_admin;
                    let notice = if st.ui.config.run_as_admin {
                        tr!("已开启：下次启动时将请求管理员授权", "On: Din will ask for administrator approval at next start")
                    } else {
                        tr!("已关闭启动时管理员授权", "Din will no longer ask for administrator approval")
                    };
                    persist_config(st, notice, false);
                }
                Some((ControlId::CheckAdminAutoStart, _)) => {
                    st.ui.open_dropdown = None;
                    toggle_admin_auto_start(st);
                }
                Some((ControlId::CheckShowFloatingDock, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.show_floating_dock = !st.ui.config.show_floating_dock;
                    persist_config(st, tr!("桌面悬浮画笔设置已保存", "Floating pen setting saved"), false);
                }
                Some((ControlId::CheckAutoSave, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.auto_save = !st.ui.config.auto_save;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                }
                Some((ControlId::CheckShowGuide, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.show_shortcut_guide = !st.ui.config.show_shortcut_guide;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                }
                Some((ControlId::CheckPinTopmost, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.pin_default_topmost = !st.ui.config.pin_default_topmost;
                    persist_config(st, tr!("贴图默认置顶设置已保存", "Default for new pins saved"), false);
                }
                Some((ControlId::CheckRestorePins, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.restore_pins = !st.ui.config.restore_pins;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                }
                Some((ControlId::CheckPopupElevation, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.popup_elevation = !st.ui.config.popup_elevation;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                }
                Some((ControlId::CheckTextOutline, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.annotation.text_outline = !st.ui.config.annotation.text_outline;
                    persist_config(st, tr!("文本描边默认设置已保存", "Text outline default saved"), false);
                }
                Some((ControlId::CheckOcrFallback, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.ocr_fallback_windows = !st.ui.config.ocr_fallback_windows;
                    persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                }
                Some((ControlId::CheckAutoCheckUpdate, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.config.auto_check_update = !st.ui.config.auto_check_update;
                    if st.ui.config.auto_check_update {
                        st.ui.config.ignored_update_version.clear();
                        persist_config(st, tr!("已开启自动更新提醒", "Update reminders are on"), false);
                    } else {
                        set_cached_available_update(None);
                        if !st.ui.update_checking && !st.ui.update_installing {
                            st.ui.update_available = None;
                            st.ui.update_status = None;
                        }
                        crate::toast::close_toast();
                        persist_config(
                            st,
                            tr!("已关闭自动更新提醒（仍可随时手动检查更新）", "Update reminders are off (you can still check manually)"),
                            false,
                        );
                    }
                    notify_controller_update_state();
                }
                Some((ControlId::ToggleAiKeyVisibility, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.show_ai_api_key = !st.ui.show_ai_api_key;
                }
                Some((ControlId::ResetPalette, _)) => {
                    st.ui.open_dropdown = None;
                    if st.ui.config.annotation.palette != COLOR_PALETTE {
                        st.ui.config.annotation.palette = COLOR_PALETTE;
                        persist_config(st, tr!("已恢复默认 6 格色板", "Default colors restored"), false);
                    }
                }
                Some((ControlId::ResetAnnotationPrefs, _)) => {
                    st.ui.open_dropdown = None;
                    if st.ui.config.annotation != AnnotationPrefs::default() {
                        st.ui.config.annotation = AnnotationPrefs::default();
                        persist_config(st, tr!("已重置标注偏好", "Annotation settings reset"), false);
                    }
                }
                Some((ControlId::BrowseFolder(field), _)) => {
                    st.ui.open_dropdown = None;
                    let cur = path_field_mut(&mut st.ui.config, field).trim().to_string();
                    let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                    let title = match field {
                        PathField::SaveDir => tr!("选择截图默认保存目录", "Choose the default screenshot folder"),
                        PathField::LocalOcrDir => tr!("选择本地 OCR 运行库目录", "Choose the local OCR runtime folder"),
                        PathField::PpOcrModels => tr!("选择 PP-OCR 模型文件目录", "Choose the PP-OCR model folder"),
                        _ => tr!("选择文件夹", "Choose a folder"),
                    };
                    modal_action = Some(ModalDialogAction::BrowseFolder {
                        field,
                        title,
                        initial,
                    });
                }
                Some((ControlId::BrowseFile(field), _)) => {
                    st.ui.open_dropdown = None;
                    let cur = path_field_mut(&mut st.ui.config, field).trim().to_string();
                    let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                    let (title, filter) = match field {
                        PathField::LocalOcrBridge => (
                            tr!("选择本地 OCR 桥接程序", "Choose the local OCR bridge program"),
                            tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                        ),
                        PathField::LocalOcrExe => (
                            tr!("选择本地 OCR 组件", "Choose the local OCR component"),
                            tr!("OCR 组件 (*.exe;*.bin)\0*.exe;*.bin\0所有文件 (*.*)\0*.*\0\0", "OCR components (*.exe;*.bin)\0*.exe;*.bin\0All files (*.*)\0*.*\0\0"),
                        ),
                        _ => (
                            tr!("选择 PP-OCR 推理子进程", "Choose the PP-OCR worker program"),
                            tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                        ),
                    };
                    modal_action = Some(ModalDialogAction::BrowseFile {
                        field,
                        title,
                        filter,
                        initial,
                    });
                }
                Some((ControlId::ClearPath(field), _)) => {
                    st.ui.open_dropdown = None;
                    let slot = path_field_mut(&mut st.ui.config, field);
                    if !slot.is_empty() {
                        slot.clear();
                        persist_config(st, tr!("路径已清除", "Path cleared"), false);
                    }
                }
                Some((ControlId::ExportConfig, _)) => {
                    st.ui.open_dropdown = None;
                    modal_action = Some(ModalDialogAction::ExportConfig {
                        toml: st.ui.config.export_toml(st.ui.export_api_key),
                    });
                }
                Some((ControlId::CheckExportApiKey, _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.export_api_key = !st.ui.export_api_key;
                }
                Some((ControlId::ImportConfig, _)) => {
                    st.ui.open_dropdown = None;
                    modal_action = Some(ModalDialogAction::ImportConfig);
                }
                Some((ControlId::ExportLog, _)) => {
                    st.ui.open_dropdown = None;
                    modal_action = Some(ModalDialogAction::ExportLog {
                        config: Box::new(st.ui.config.clone()),
                    });
                }
                Some((ControlId::Input(inp), rect)) => {
                    st.ui.open_dropdown = None;
                    st.ui.focused_input = Some(inp);
                    st.syncing_edit = true;
                    hide_edit = None;
                    let val = input_field_mut(&mut st.ui.config, inp).clone();
                    let mask = inp == InputId::AiOcrApiKey && !st.ui.show_ai_api_key;
                    open_edit = Some((st.inline_edit, val, rect, st.ui.scale, mask));
                }
                Some((ControlId::RecordHotkey(target), _)) => {
                    st.ui.open_dropdown = None;
                    if st.ui.recording_hotkey == Some(target) {
                        st.ui.recording_hotkey = None;
                        st.ui.saved_notice = None;
                    } else {
                        st.ui.recording_hotkey = Some(target);
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("请按下新的全局快捷键（Esc 取消）", "Press the new global shortcut (Esc to cancel)"),
                            false,
                        );
                    }
                }
                Some((ControlId::AddCaptureHotkey, _)) => {
                    st.ui.open_dropdown = None;
                    if st.ui.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra) {
                        st.ui.recording_hotkey = None;
                        st.ui.saved_notice = None;
                    } else if st.ui.config.hotkey_capture_extra.len()
                        < MAX_EXTRA_CAPTURE_HOTKEYS
                    {
                        st.ui.recording_hotkey = Some(HotkeyTarget::NewCaptureExtra);
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("请按下要添加的全局截图快捷键（Esc 取消）", "Press the capture shortcut to add (Esc to cancel)"),
                            false,
                        );
                    }
                }
                Some((ControlId::RemoveCaptureHotkey(idx), _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.recording_hotkey = None;
                    if idx < st.ui.config.hotkey_capture_extra.len() {
                        st.ui.config.hotkey_capture_extra.remove(idx);
                        persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                    }
                }
                Some((ControlId::ResetHotkey(target), _)) => {
                    st.ui.open_dropdown = None;
                    st.ui.recording_hotkey = None;
                    match target {
                        HotkeyTarget::Capture => {
                            if !st.ui.config.hotkey_capture.is_empty() {
                                st.ui.config.hotkey_capture.clear();
                                persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                            }
                        }
                        HotkeyTarget::QuickCopy => {
                            if !st.ui.config.hotkey_quick_copy.is_empty() {
                                st.ui.config.hotkey_quick_copy.clear();
                                persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                            }
                        }
                        HotkeyTarget::Pin => {
                            if !st.ui.config.hotkey_pin.is_empty() {
                                st.ui.config.hotkey_pin.clear();
                                persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                            }
                        }
                        HotkeyTarget::TogglePins => {
                            if !st.ui.config.hotkey_toggle_pins.is_empty() {
                                st.ui.config.hotkey_toggle_pins.clear();
                                persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                            }
                        }
                        HotkeyTarget::ScreenDraw => {
                            if !st.ui.config.hotkey_screen_draw.is_empty() {
                                st.ui.config.hotkey_screen_draw.clear();
                                persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                            }
                        }
                        HotkeyTarget::CaptureExtra(idx) => {
                            if idx < st.ui.config.hotkey_capture_extra.len() {
                                st.ui.config.hotkey_capture_extra.remove(idx);
                                persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                            }
                        }
                        HotkeyTarget::NewCaptureExtra => {}
                    }
                }
                Some((ControlId::BrowseDataDir, _)) => {
                    st.ui.open_dropdown = None;
                    modal_action = Some(ModalDialogAction::BrowseDataDir {
                        initial: Some(AppConfig::app_data_dir()),
                    });
                }
                Some((ControlId::ResetDataDir, _)) => {
                    st.ui.open_dropdown = None;
                    if AppConfig::is_custom_data_dir() {
                        modal_action = Some(ModalDialogAction::ResetDataDir);
                    }
                }
                Some((ControlId::CheckUpdate, _)) => {
                    st.ui.open_dropdown = None;
                    start_check_or_install_update(hwnd, st);
                }
                Some((ControlId::OpenConfigDir, _)) => {
                    st.ui.open_dropdown = None;
                    let dir = AppConfig::app_data_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = Command::new("explorer").arg(dir).spawn();
                }
                Some((ControlId::OpenPluginsDir, _)) => {
                    st.ui.open_dropdown = None;
                    let dir = AppConfig::plugins_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = Command::new("explorer").arg(dir).spawn();
                }
                Some((ControlId::OpenSaveDir, _)) => {
                    st.ui.open_dropdown = None;
                    let dir = PathBuf::from(&st.ui.config.save_dir);
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = Command::new("explorer").arg(dir).spawn();
                }
                Some((ControlId::OpenRepository, _)) => {
                    st.ui.open_dropdown = None;
                    let _ = Command::new("explorer")
                        .arg("https://github.com/davidkane0526/Din")
                        .spawn();
                }
                Some((ControlId::AutoDetectLocalOcr, _)) => {
                    st.ui.open_dropdown = None;
                    let detected = detect_local_ocr_paths();
                    let mut found_any = false;
                    if let Some(p) = detected.bridge_exe {
                        st.ui.config.local_ocr_bridge = p.to_string_lossy().into_owned();
                        found_any = true;
                    }
                    if let Some(p) = detected.ocr_exe_path {
                        st.ui.config.local_ocr_exe = p.to_string_lossy().into_owned();
                        found_any = true;
                    }
                    if let Some(p) = detected.runtime_dir {
                        st.ui.config.local_ocr_dir = p.to_string_lossy().into_owned();
                        found_any = true;
                    }
                    if found_any {
                        persist_config(st, tr!("已自动填充检测路径", "Detected paths filled in"), false);
                    } else {
                        set_notice(st, NoticeKind::Warning, tr!("未检测到本地组件", "No local components found"), true);
                    }
                }
                Some((ControlId::TestAiOcr, _)) => {
                    st.ui.open_dropdown = None;
                    let ocr_cfg = crate::ocr_config::ocr_config(&st.ui.config);
                    let engine = AiVisionOcrEngine::new(ocr_cfg.ai_vision);
                    if !st.ui.ai_testing && din_ocr::OcrEngine::is_available(&engine) {
                        st.ui.ai_testing = true;
                        st.ui.ai_test_status = None;
                        let hwnd_raw = hwnd.0 as isize;
                        din_core::background(move || {
                            let res = engine.test_connection().map_err(|e| e.to_string());
                            let payload = Box::into_raw(Box::new(res));
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_AI_TEST_DONE,
                                    WPARAM(0),
                                    LPARAM(payload as isize),
                                );
                            }
                        });
                    }
                }
                Some((ControlId::ResetDefaults, _)) => {
                    st.ui.open_dropdown = None;
                    if st.ui.confirm_reset {
                        clear_reset_confirm(st);
                        st.ui.config = AppConfig::default();
                        st.ui.config.apply_language();
                        st.ui.ai_test_status = None;
                        sync_settings_material(st);
                        persist_config(st, tr!("已恢复全部默认设置", "All settings restored to defaults"), true);
                    } else {
                        st.ui.confirm_reset = true;
                        let _ = SetTimer(
                            hwnd,
                            TIMER_RESET_CONFIRM,
                            RESET_CONFIRM_DURATION_MS,
                            None,
                        );
                        set_notice(
                            st,
                            NoticeKind::Warning,
                            tr!("请再次点击左下角按钮确认恢复默认", "Click the button again to restore the defaults"),
                            true,
                        );
                    }
                }
                None => {
                    st.ui.open_dropdown = None;
                    st.ui.search_focused = false;
                }
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    });
    if start_sb_capture {
        SetCapture(hwnd);
    }
    if let Some(ed) = hide_edit {
        let _ = ShowWindow(ed, SW_HIDE);
    }
    if let Some(action) = modal_action {
        run_modal_dialog(hwnd, action);
    }
    if let Some((ed, val, rect, scale, mask)) = open_edit {
        let pad_x = (10.0 * scale).round() as i32;
        let edit_h = (20.0 * scale).round() as i32;
        let edit_y = rect.y + ((rect.height as i32 - edit_h) / 2).max(2);
        SendMessageW(
            ed,
            EM_SETPASSWORDCHAR,
            WPARAM(if mask { 0x2022 } else { 0 }),
            LPARAM(0),
        );
        let _ = SetWindowTextW(ed, &HSTRING::from(val));
        crate::glass_host::move_child(
            ed,
            rect.x + pad_x,
            edit_y,
            (rect.width as i32 - pad_x * 2).max(20),
            edit_h,
        );
        let _ = ShowWindow(ed, SW_SHOW);
        let _ = SetFocus(ed);
        SendMessageW(ed, EM_SETSEL, WPARAM(0), LPARAM(-1));
        SETTINGS_WIN.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.syncing_edit = false;
            }
        });
    }
    LRESULT(0)
}
