//! 保存设置、切换自启动与系统对话框。

use super::window::sync_settings_material;
use super::{
    SettingsState, NOTICE_DURATION_MS, SETTINGS_WIN, TIMER_NOTICE_HIDE, TIMER_RESET_CONFIRM,
    WM_ADMIN_AUTOSTART_DONE,
};
use crate::config::{AppConfig, DataDirSwitchOutcome};
use din_core::{tr, trf};
use din_platform::{pick_file_dialog, pick_folder_dialog, save_file_dialog};
use din_ui_core::settings::*;
use std::path::PathBuf;
use tracing::{error, info};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

pub enum ModalDialogAction {
    BrowseFolder {
        field: PathField,
        title: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseFile {
        field: PathField,
        title: &'static str,
        filter: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseDataDir {
        initial: Option<PathBuf>,
    },
    ResetDataDir,
    ExportConfig {
        toml: String,
    },
    ImportConfig,
    ExportLog {
        config: Box<AppConfig>,
    },
}

pub fn set_notice(
    st: &mut SettingsState,
    kind: NoticeKind,
    msg: impl Into<String>,
    auto_hide: bool,
) {
    st.ui.saved_notice = Some((kind, msg.into()));
    unsafe {
        if auto_hide {
            let _ = SetTimer(st.hwnd, TIMER_NOTICE_HIDE, NOTICE_DURATION_MS, None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_NOTICE_HIDE);
        }
    }
}

pub fn clear_reset_confirm(st: &mut SettingsState) {
    if st.ui.confirm_reset {
        st.ui.confirm_reset = false;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_RESET_CONFIRM);
        }
    }
}

/// 切换「管理员开机自启动」：创建/删除最高权限计划任务需要管理员权限，
/// 当前未提权时一次性提权运行辅助模式（弹一次 UAC）；取消或失败则保持原开关。
///
/// 提权与等待必须在后台线程做：点击处理持有 SETTINGS_WIN 的 RefCell 借用，
/// 在借用期间调用 ShellExecuteExW(runas) 并阻塞等待，会让 UAC/外壳派发的
/// 重入消息再次借用同一 RefCell 而 panic，release 版 panic=abort 直接闪退
/// （v0.6.16 实测 0xc0000409）。结果经 WM_ADMIN_AUTOSTART_DONE 回到 UI 线程落盘。
pub fn toggle_admin_auto_start(st: &mut SettingsState) {
    if st.ui.admin_autostart_busy {
        return;
    }
    st.ui.admin_autostart_busy = true;
    let desired = !st.ui.config.admin_auto_start;
    let hwnd_raw = st.hwnd.0 as isize;
    set_notice(
        st,
        NoticeKind::Success,
        if desired {
            tr!(
                "正在开启管理员开机自启动…",
                "Turning on administrator startup…"
            )
        } else {
            tr!(
                "正在关闭管理员开机自启动…",
                "Turning off administrator startup…"
            )
        },
        false,
    );
    std::thread::spawn(move || {
        let result = apply_admin_auto_start(desired);
        let payload = Box::new((desired, result));
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut std::ffi::c_void),
                WM_ADMIN_AUTOSTART_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(payload) as isize),
            );
        }
    });
}

/// 后台线程执行计划任务创建/删除并核对状态，返回可直接展示的错误信息。
pub fn apply_admin_auto_start(desired: bool) -> Result<(), String> {
    let result: Result<(), String> = if din_platform::is_elevated() {
        let op = if desired {
            crate::admin_autostart::install_task()
        } else {
            crate::admin_autostart::remove_task()
        };
        op.map_err(|err| err.to_string())
    } else {
        let arg = if desired {
            crate::admin_autostart::INSTALL_ARG
        } else {
            crate::admin_autostart::REMOVE_ARG
        };
        match din_platform::run_as_admin_and_wait(&[arg]) {
            Ok(Some(0)) => Ok(()),
            Ok(Some(code)) => Err(trf!(
                "辅助进程退出码 {code}",
                "The helper process exited with code {code}"
            )),
            Ok(None) => Err(tr!(
                "已取消管理员授权，未更改设置",
                "Administrator approval was cancelled. Nothing changed."
            )
            .to_string()),
            Err(err) => Err(err.to_string()),
        }
    };
    match result {
        Ok(()) if crate::admin_autostart::task_exists() == desired => Ok(()),
        Ok(()) => Err(tr!(
            "计划任务状态与预期不一致，未更改设置",
            "The scheduled task isn't in the expected state. Nothing changed."
        )
        .to_string()),
        Err(msg) => Err(msg),
    }
}

pub fn persist_config(st: &mut SettingsState, notice: &str, sync_autostart: bool) {
    if let Err(err) = st.ui.config.save() {
        error!("failed to save config: {err}");
        set_notice(
            st,
            NoticeKind::Warning,
            trf!("保存配置失败：{err}", "Couldn't save the config: {err}"),
            true,
        );
        return;
    }
    if sync_autostart {
        // 管理员开机自启动由计划任务拉起时，普通 Run 注册表项必须移除，
        // 否则普通权限实例可能先抢到单实例锁，管理员实例反而退出。
        let registry_autostart = st.ui.config.auto_start && !st.ui.config.admin_auto_start;
        if let Err(err) = din_platform::apply_auto_start(registry_autostart) {
            error!("failed to sync auto-start registry: {err}");
        }
    }
    let (active, warning) = (st.on_saved)(st.ui.config.clone());
    st.ui.active_hotkeys = active;
    if let Some(warn_msg) = warning {
        set_notice(st, NoticeKind::Warning, warn_msg, true);
    } else {
        set_notice(st, NoticeKind::Success, notice, true);
    }
    info!(notice, "settings persisted");
}

/// 在释放 `SETTINGS_WIN` 借用后执行模态系统文件/目录对话框，彻底规避嵌套消息循环重入 panic。
pub fn run_modal_dialog(hwnd: HWND, action: ModalDialogAction) {
    match action {
        ModalDialogAction::BrowseFolder {
            field,
            title,
            initial,
        } => {
            let Some(chosen) = pick_folder_dialog(hwnd, title, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.ui.config, field) = path_str;
                    persist_config(st, tr!("目录路径已更新", "Folder updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseFile {
            field,
            title,
            filter,
            initial,
        } => {
            let Some(chosen) = pick_file_dialog(hwnd, title, filter, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.ui.config, field) = path_str;
                    persist_config(st, tr!("文件路径已更新", "File path updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseDataDir { initial } => {
            let Some(chosen) = pick_folder_dialog(
                hwnd,
                tr!(
                    "选择程序配置与数据目录（存放配置、截图历史与日志）",
                    "Choose the config and data folder (config, screenshot history and logs)"
                ),
                initial.as_deref(),
            ) else {
                return;
            };
            switch_data_dir(hwnd, Some(chosen.as_path()));
        }
        ModalDialogAction::ResetDataDir => {
            switch_data_dir(hwnd, None);
        }
        ModalDialogAction::ExportConfig { toml } => {
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出配置文件", "Export config file"),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                "toml",
                "Din_config.toml",
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let write_res = std::fs::write(&dest, toml);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("配置文件已导出", "Config exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出失败：{err}", "Export failed: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ImportConfig => {
            let Some(src) = pick_file_dialog(
                hwnd,
                tr!(
                    "选择要导入的 Din 配置文件",
                    "Choose a Din config file to import"
                ),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let read_res = std::fs::read_to_string(&src);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match read_res {
                        Ok(content) => {
                            st.ui.config = AppConfig::from_toml_str_with_language(
                                &content,
                                &st.ui.config.language,
                            );
                            st.ui.config.apply_language();
                            st.ui.ai_test_status = None;
                            sync_settings_material(st);
                            persist_config(
                                st,
                                tr!("配置文件已导入并生效", "Config imported and applied"),
                                true,
                            );
                        }
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("读取失败：{err}", "Couldn't read the file: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ExportLog { config } => {
            let default_name = crate::logging::default_export_log_filename();
            let initial_dir = crate::logging::default_export_log_dir();
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出诊断日志", "Export diagnostic log"),
                tr!(
                    "日志文件 (*.log)\0*.log\0文本文件 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0\0",
                    "Log files (*.log)\0*.log\0Text files (*.txt)\0*.txt\0All files (*.*)\0*.*\0\0"
                ),
                "log",
                &default_name,
                Some(&initial_dir),
            ) else {
                return;
            };
            let report = crate::logging::build_diagnostic_log(&config);
            let write_res = std::fs::write(&dest, report);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("诊断日志已导出", "Diagnostic log exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出日志失败：{err}", "Couldn't export the log: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
    }
}

pub fn switch_data_dir(hwnd: HWND, target: Option<&std::path::Path>) {
    let current = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|st| st.ui.config.clone()));
    let Some(current) = current else {
        return;
    };
    let result = AppConfig::change_data_dir(&current, target);
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            match result {
                Ok(DataDirSwitchOutcome::Unchanged) => {
                    set_notice(
                        st,
                        NoticeKind::Success,
                        tr!("当前已使用该配置目录", "Already using this folder"),
                        true,
                    );
                }
                Ok(DataDirSwitchOutcome::Migrated(loaded)) => {
                    st.ui.config = loaded;
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.ui.config.clone());
                    st.ui.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已迁移配置、截图历史与日志到新目录",
                                "Config, history and logs moved to the new folder"
                            ),
                            true,
                        );
                    }
                }
                Ok(DataDirSwitchOutcome::SwitchedExisting(loaded)) => {
                    st.ui.config = loaded;
                    st.ui.config.apply_language();
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.ui.config.clone());
                    st.ui.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已切换至目标目录中的已有配置",
                                "Switched to the config already in that folder"
                            ),
                            true,
                        );
                    }
                }
                Err(err) => {
                    set_notice(st, NoticeKind::Warning, err, true);
                }
            }
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
}

/// 应用一次选择并保存；材质要先同步到窗口，提示文字才对得上当前主题。
pub fn apply_dropdown_choice(st: &mut SettingsState, dd_id: DropdownId, idx: usize) {
    let Some(effect) = st.ui.apply_choice(dd_id, idx) else {
        return;
    };
    if effect.sync_material {
        sync_settings_material(st);
    }
    persist_config(st, effect.notice.text(), false);
}
