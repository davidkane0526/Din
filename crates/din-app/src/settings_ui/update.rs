//! 检查与安装更新。

use super::{
    SettingsState, CONTROLLER_HWND, SETTINGS_WIN, TIMER_UPDATE, UPDATE_TICK_MS,
    WM_UPDATE_STATE_CHANGED,
};
use crate::updater::{
    cached_available_update, check_latest_release, download_and_install,
    sync_cached_from_check_result, UpdateCheckResult,
};
use din_core::trf;
use din_ui_core::settings::*;
use std::sync::mpsc::{self};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, PostQuitMessage, SetTimer};

pub fn notify_controller_update_state() {
    let target = CONTROLLER_HWND.with(|slot| *slot.borrow());
    if !target.0.is_null() {
        unsafe {
            let _ = PostMessageW(target, WM_UPDATE_STATE_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/// 后台静默发现新版本后，若设置窗口已打开，立刻同步红点与“关于”页提示。
pub fn refresh_update_badge() {
    let cached = cached_available_update();
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if !st.ui.update_checking && !st.ui.update_installing {
            if st.ui.config.auto_check_update {
                if let Some(info) = cached {
                    st.ui.update_available = Some(info.latest.clone());
                    if st.ui.update_status.is_none() {
                        st.ui.update_status = Some((
                            true,
                            trf!(
                                "发现新版本 {}，点击右侧按钮一键更新",
                                "{} is available. Click the button to update.",
                                info.latest
                            ),
                            Some(info.url),
                        ));
                    }
                } else {
                    st.ui.update_available = None;
                }
            } else {
                st.ui.update_available = None;
            }
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 当用户在托盘菜单中忽略或关闭更新提醒时，若设置窗口已打开则同步刷新配置与红点。
pub fn sync_external_update_prefs(auto_check_update: bool, ignored_version: &str) {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.ui.config.auto_check_update = auto_check_update;
        st.ui.config.ignored_update_version = ignored_version.to_string();
        if !st.ui.update_checking && !st.ui.update_installing {
            st.ui.update_available = None;
            st.ui.update_status = None;
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

pub fn sync_cached_update_into_state(st: &mut SettingsState) {
    if st.ui.update_checking || st.ui.update_installing {
        return;
    }
    if !st.ui.config.auto_check_update {
        st.ui.update_available = None;
        return;
    }
    if let Some(info) = cached_available_update() {
        if info.latest == st.ui.config.ignored_update_version {
            st.ui.update_available = None;
            return;
        }
        st.ui.update_available = Some(info.latest.clone());
        if st.ui.update_status.is_none() {
            st.ui.update_status = Some((
                true,
                trf!(
                    "发现新版本 {}，点击右侧按钮一键更新",
                    "{} is available. Click the button to update.",
                    info.latest
                ),
                Some(info.url),
            ));
        }
    }
}

/// 一键检查并自动热更新：
/// - 若已缓存新版本，直接开始下载校验并重启替换；
/// - 否则先检测最新版本，若发现新版本则在同一后台线程紧接着自动下载并安装，无需二次点击。
pub fn start_check_or_install_update(hwnd: HWND, st: &mut SettingsState) {
    if st.ui.update_checking || st.ui.update_installing {
        return;
    }
    st.ui.download_progress = None;
    st.ui.update_anim = UpdateAnim::default();
    let (tx, rx) = mpsc::channel();
    st.update_events = Some(rx);
    unsafe {
        let _ = SetTimer(hwnd, TIMER_UPDATE, UPDATE_TICK_MS, None);
    }

    if let Some(tag) = st.ui.update_available.clone() {
        st.ui.update_installing = true;
        st.ui.update_status = Some((true, trf!("正在更新至 {tag}", "Updating to {tag}"), None));
        din_core::background(move || install_in_background(&tag, &tx));
        return;
    }

    st.ui.update_checking = true;
    st.ui.update_installing = false;
    // 检查状态由按钮自身呈现，清掉上一次的结果文字。
    st.ui.update_status = None;
    let channel = st.ui.config.update_channel;
    din_core::background(move || {
        let res = check_latest_release(channel);
        sync_cached_from_check_result(&res);
        match res {
            UpdateCheckResult::UpdateAvailable { latest, url, .. } => {
                let _ = tx.send(UpdateEvent::AutoInstalling {
                    latest: latest.clone(),
                    url,
                });
                install_in_background(&latest, &tx);
            }
            other => {
                let _ = tx.send(UpdateEvent::Checked(other));
            }
        }
    });
}

pub fn install_in_background(tag: &str, tx: &mpsc::Sender<UpdateEvent>) {
    let result = download_and_install(tag, &mut |p| {
        let _ = tx.send(UpdateEvent::Progress(p));
    });
    let _ = tx.send(UpdateEvent::Installed(result));
}

pub unsafe fn poll_update_events(hwnd: HWND) -> LRESULT {
    let mut installed = false;
    let mut state_changed = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            let mut finished = false;
            if let Some(rx) = &st.update_events {
                for event in rx.try_iter() {
                    installed |= matches!(event, UpdateEvent::Installed(Ok(())));
                    finished |=
                        matches!(event, UpdateEvent::Checked(_) | UpdateEvent::Installed(_));
                    state_changed |= matches!(
                        event,
                        UpdateEvent::Checked(_) | UpdateEvent::AutoInstalling { .. }
                    );
                    st.ui.on_update_event(event);
                }
            }
            st.ui
                .update_anim
                .tick(st.ui.download_progress.and_then(|p| p.fraction()));
            if finished {
                st.ui.update_checking = false;
                st.ui.update_installing = false;
                st.update_events = None;
                let _ = KillTimer(hwnd, TIMER_UPDATE);
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    });
    if state_changed {
        notify_controller_update_state();
    }
    if installed {
        PostQuitMessage(0);
    }
    LRESULT(0)
}
