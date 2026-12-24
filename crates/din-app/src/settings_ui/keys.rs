//! 键盘与输入框。

use super::actions::{clear_reset_confirm, persist_config, set_notice};
use super::{SettingsState, EM_SETSEL, SETTINGS_WIN};
use crate::material_host::active_palette;
use din_core::tr;
use din_ui_core::settings::*;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, InvalidateRect, HBRUSH};
use windows::Win32::UI::Input::Ime::ImmGetVirtualKey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MapVirtualKeyW, SetFocus, MAPVK_VSC_TO_VK, VK_CONTROL, VK_ESCAPE, VK_MENU,
    VK_PROCESSKEY, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GetParent, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, SendMessageW, ShowWindow, EN_CHANGE, EN_KILLFOCUS, GWLP_USERDATA, SW_HIDE,
    WM_CHAR, WM_KEYDOWN, WNDPROC,
};

pub fn create_edit_bg_brush(translucent: bool) -> HBRUSH {
    let colorref = active_palette(translucent).edit_bg_colorref;
    unsafe { CreateSolidBrush(COLORREF(colorref)) }
}

pub fn handle_settings_key(hwnd: HWND, vk: u16, ctrl: bool, alt: bool, shift: bool) -> bool {
    SETTINGS_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if st.ui.recording_hotkey.is_some() {
            match st.ui.record_hotkey(vk, ctrl, alt, shift) {
                HotkeyInput::Assigned => persist_config(
                    st,
                    tr!("全局快捷键已生效", "Global shortcut is active"),
                    false,
                ),
                HotkeyInput::Rejected { notice, auto_hide } => {
                    set_notice(st, NoticeKind::Warning, notice, auto_hide)
                }
                HotkeyInput::Cancelled | HotkeyInput::Pending => {}
            }
        } else if vk == VK_ESCAPE.0 {
            st.ui.dismiss();
            clear_reset_confirm(st);
        } else {
            return false;
        }
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
        true
    })
}

pub fn read_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let written = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

pub fn apply_edit_text(st: &mut SettingsState, inp: InputId) {
    let mut text = read_edit_text(st.inline_edit);
    if inp == InputId::FilePrefix {
        text.retain(|ch| !matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    }
    let trimmed = text.trim_matches('"').to_string();
    let slot = input_field_mut(&mut st.ui.config, inp);
    if *slot != trimmed {
        *slot = trimmed;
        if matches!(
            inp,
            InputId::AiOcrEndpoint | InputId::AiOcrModel | InputId::AiOcrApiKey
        ) {
            st.ui.ai_test_status = None;
        }
        persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
    }
}

/// 单行原生 EDIT 子类过程：补齐 Ctrl+A 全选，并拦截 Enter/Esc 结束编辑且消除系统提示音。
pub unsafe extern "system" fn inline_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == b'A' as u16 && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 || vk == VK_ESCAPE.0 {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = SetFocus(parent);
                }
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            if matches!(wparam.0, 0x01 | 0x0D | 0x1B) {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    let orig_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    let orig_proc: WNDPROC = std::mem::transmute::<isize, WNDPROC>(orig_ptr);
    CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam)
}

/// 输入框内容变化或失去焦点。
pub unsafe fn on_edit_command(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
    let ctrl = HWND(lparam.0 as *mut _);
    let mut hide_edit: Option<HWND> = None;
    SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return;
        };
        if let Some(st) = guard.as_mut() {
            if ctrl == st.inline_edit {
                if code == EN_CHANGE && !st.syncing_edit {
                    if let Some(inp) = st.ui.focused_input {
                        apply_edit_text(st, inp);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if code == EN_KILLFOCUS && !st.syncing_edit {
                    if let Some(inp) = st.ui.focused_input.take() {
                        apply_edit_text(st, inp);
                        hide_edit = Some(st.inline_edit);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
        }
    });
    if let Some(ed) = hide_edit {
        let _ = ShowWindow(ed, SW_HIDE);
    }
    LRESULT(0)
}

/// 搜索框输入。
pub unsafe fn on_char(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // 侧边栏搜索输入：WM_CHAR 拿到的是输入法合成后的字符，中文可直接输入。
    let ch = char::from_u32(wparam.0 as u32);
    let mut handled = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if st.ui.search_focused && st.ui.recording_hotkey.is_none() {
                handled = true;
                match ch {
                    Some('\u{8}') => {
                        st.ui.search_query.pop();
                        st.ui.scroll_y = 0;
                    }
                    Some('\u{1b}') => {
                        st.ui.search_query.clear();
                        st.ui.search_focused = false;
                        st.ui.scroll_y = 0;
                    }
                    Some(c) if !c.is_control() && st.ui.search_query.chars().count() < 32 => {
                        st.ui.search_query.push(c);
                        st.ui.scroll_y = 0;
                    }
                    _ => {}
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
    if handled {
        LRESULT(0)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// 快捷键录制与键盘操作。
pub unsafe fn on_key_down(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw_vk = wparam.0 as u16;
    // 中文输入法激活时按下字母或 ~ 会收到 VK_PROCESSKEY (0xE5)，需还原真实物理虚拟键码。
    let vk = if raw_vk == VK_PROCESSKEY.0 {
        let imm_vk = ImmGetVirtualKey(hwnd);
        if imm_vk != 0 && imm_vk != VK_PROCESSKEY.0 as u32 {
            imm_vk as u16
        } else {
            let scan = ((lparam.0 >> 16) & 0xFF) as u32;
            let mapped = MapVirtualKeyW(scan, MAPVK_VSC_TO_VK);
            if mapped != 0 {
                mapped as u16
            } else {
                raw_vk
            }
        }
    } else {
        raw_vk
    };
    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    let handled = handle_settings_key(hwnd, vk, ctrl, alt, shift);
    if handled {
        LRESULT(0)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
