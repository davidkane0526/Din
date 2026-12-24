//! 界面截图脚本用的入口。

use super::actions::apply_dropdown_choice;
use super::SETTINGS_WIN;
use crate::config::AppConfig;
use crate::updater::DownloadProgress;
use din_core::tr;
use din_ui_core::settings::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

/// 界面快照脚本用：切到第 `index` 个标签页并滚动到 `scroll_y`。返回窗口是否存在。
pub fn debug_select_tab(index: usize, scroll_y: i32) -> bool {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        st.ui.tab = SettingsTab::ALL[index.min(SettingsTab::ALL.len() - 1)];
        st.ui.scroll_y = scroll_y.max(0);
        st.ui.open_dropdown = None;
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
        true
    } else {
        false
    }
}

/// 界面快照脚本用：展开当前页上第 `nth` 个下拉框。
pub fn debug_open_dropdown(nth: usize) {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        let found = st
            .ui
            .hits
            .iter()
            .filter_map(|h| match h.id {
                ControlId::Dropdown(id) => Some((id, h.rect)),
                _ => None,
            })
            .nth(nth)?;
        st.ui.open_dropdown = Some(found);
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面快照脚本用：走和点击分段按钮一样的流程切换界面语言。
pub fn debug_pick_language(key: &str) {
    SETTINGS_WIN.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            if let Some(idx) = LANGUAGE_OPTIONS.iter().position(|(k, _)| *k == key) {
                apply_dropdown_choice(st, DropdownId::Language, idx);
            }
        }
    });
}

/// 界面快照脚本用：临时改设置里的某一项（不保存），用来展示平时看不到的选项。
pub fn debug_with_config(f: fn(&mut AppConfig)) {
    SETTINGS_WIN.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            f(&mut st.ui.config);
        }
    });
}

/// 界面快照脚本用：在搜索框里填入文字。
pub fn debug_search(query: &str) {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        st.ui.search_query = query.into();
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面快照脚本用：在「关于」页展示更新进行中的按钮；`percent` 为 `None` 时展示检查中。
pub fn debug_show_update(percent: Option<u64>) {
    SETTINGS_WIN.with(|s| {
        if let Ok(mut guard) = s.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.ui.update_checking = percent.is_none();
                st.ui.update_installing = percent.is_some();
                st.ui.update_status = percent.map(|_| {
                    (
                        true,
                        tr!("正在更新至 v9.9.9", "Updating to v9.9.9").into(),
                        None,
                    )
                });
                st.ui.download_progress = percent.map(|received| DownloadProgress {
                    received,
                    total: Some(100),
                });
                st.ui.update_anim = UpdateAnim::fixed(percent.map(|p| p as f32 / 100.0));
            }
        }
    });
    debug_select_tab(SettingsTab::ALL.len() - 1, 0);
}

/// 界面快照脚本用：标签页数量。
pub fn debug_tab_count() -> usize {
    SettingsTab::ALL.len()
}

/// 界面快照脚本用：关闭设置窗口。
pub fn debug_close() {
    let hwnd = SETTINGS_WIN.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}
