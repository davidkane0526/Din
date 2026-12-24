//! 鼠标、键盘与文字输入。

use super::window::lparam_to_global;
use super::{SharedState, WindowCtx};
use crate::session::{
    CaptureOutcome, DragMode, SizeEditorClickResult, StyleAction, StylePopover, StyleWidget,
    ToolbarAction, ToolbarMenu,
};
use din_platform::{read_clipboard_content, write_text_to_clipboard, ClipboardContent};
use din_ui_core::session::KeyAction;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, SetCursorPos, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
};

pub fn execute_toolbar_action(shared: &mut SharedState, action: ToolbarAction) {
    match action {
        ToolbarAction::QrCopy => {
            if let Some(qr) = shared.session.current_qr() {
                if write_text_to_clipboard(&qr.text).is_ok() {
                    shared.session.qr_copied = true;
                }
            }
            shared.invalidate_all();
        }
        ToolbarAction::QrOpenUrl => {
            if let Some(qr) = shared.session.current_qr() {
                if qr.is_url && din_core::is_safe_http_url(&qr.text) {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(&qr.text)
                        .spawn();
                    shared.finish(CaptureOutcome::Cancelled);
                    return;
                }
            }
            shared.invalidate_all();
        }
        other => {
            if let Some(outcome) = shared.session.trigger_toolbar(other) {
                shared.finish(outcome);
            } else {
                shared.invalidate_all();
            }
        }
    }
}

pub fn handle_key_down(ctx: &WindowCtx, vk: u16) {
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    let mut shared = ctx.shared.borrow_mut();
    let scrollable = shared.pin_viewport.is_some();
    match shared.session.key_down(vk, ctrl, shift, scrollable) {
        KeyAction::None => {}
        KeyAction::Redraw => shared.invalidate_all(),
        KeyAction::SelectionChanged => {
            shared.run_smart_job();
            shared.schedule_qr_scan();
            shared.invalidate_all();
        }
        KeyAction::QuerySnap => {
            shared.query_snap();
            shared.run_smart_job();
            shared.invalidate_all();
        }
        KeyAction::MoveCursor(to) => {
            let offset = shared.pin_view_offset();
            unsafe {
                let _ = SetCursorPos(to.x - offset.x, to.y - offset.y);
            }
            shared.invalidate_all();
        }
        KeyAction::ScrollPin(dx, dy) => shared.scroll_pin_view(dx, dy),
        KeyAction::CopyText(text) => {
            let _ = write_text_to_clipboard(&text);
        }
        KeyAction::Paste => {
            if let Ok(Some(ClipboardContent::Text(text))) = read_clipboard_content() {
                if shared.session.paste_text(&text) {
                    shared.invalidate_all();
                }
            }
        }
        KeyAction::Finish(outcome) => shared.finish(outcome),
    }
}

/// 按下：工具栏、标注或选区。
pub unsafe fn on_left_down(ctx: &WindowCtx, hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = lparam_to_global(ctx, lparam);
    let mut shared = ctx.shared.borrow_mut();
    shared.session.shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
    if shared.session.color_picker.is_some() {
        if shared.session.color_picker_left_down(pt) {
            SetCapture(hwnd);
        }
        let _ = SetFocus(hwnd);
        shared.invalidate_all();
        return LRESULT(0);
    }
    if shared.session.size_editor.is_some() {
        match shared.session.size_editor_left_down(pt) {
            SizeEditorClickResult::DragText => {
                SetCapture(hwnd);
            }
            SizeEditorClickResult::Confirmed { changed } => {
                if changed {
                    shared.schedule_qr_scan();
                }
            }
            SizeEditorClickResult::Handled => {}
        }
        let _ = SetFocus(hwnd);
        shared.invalidate_all();
        return LRESULT(0);
    }
    if shared.session.toolbar_menu != ToolbarMenu::None {
        if let Some(action) = shared.session.hit_toolbar(pt) {
            execute_toolbar_action(&mut shared, action);
            return LRESULT(0);
        }
        if shared.session.point_in_toolbar_menu(pt) {
            return LRESULT(0);
        }
        shared.session.toolbar_menu = ToolbarMenu::None;
    }
    if let Some(action) = shared.session.hit_style_bar(pt) {
        if matches!(action, StyleAction::DragSlider(_)) {
            SetCapture(hwnd);
        }
        shared.session.trigger_style_action(action, pt);
        shared.invalidate_all();
        return LRESULT(0);
    }
    shared.session.style_popover = StylePopover::None;
    if let Some(action) = shared.session.hit_toolbar(pt) {
        execute_toolbar_action(&mut shared, action);
        return LRESULT(0);
    }
    if let Some(badge_rect) = shared.session.hit_size_badge(pt) {
        shared.session.open_size_editor(badge_rect);
        let _ = SetFocus(hwnd);
        shared.invalidate_all();
        return LRESULT(0);
    }
    SetCapture(hwnd);
    let _ = SetFocus(hwnd);
    shared.session.on_left_down(pt);
    shared.run_smart_job();
    shared.invalidate_all();
    LRESULT(0)
}

/// 松开。
pub unsafe fn on_left_up(ctx: &WindowCtx, lparam: LPARAM) -> LRESULT {
    let pt = lparam_to_global(ctx, lparam);
    let _ = ReleaseCapture();
    let mut shared = ctx.shared.borrow_mut();
    if shared.session.size_editor.is_some() {
        shared.session.size_editor_left_up();
        shared.invalidate_all();
        return LRESULT(0);
    }
    let prev_drag = shared.session.drag;
    shared.session.shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
    shared.session.on_left_up(pt);
    if let Some(outcome) = shared.session.finish_quick_copy_if_ready() {
        shared.finish(outcome);
        return LRESULT(0);
    }
    if matches!(
        prev_drag,
        DragMode::Creating { .. } | DragMode::Moving { .. } | DragMode::Resizing { .. }
    ) {
        shared.schedule_qr_scan();
    }
    shared.invalidate_all();
    LRESULT(0)
}

/// 双击确认。
pub unsafe fn on_double_click(ctx: &WindowCtx, lparam: LPARAM) -> LRESULT {
    let pt = lparam_to_global(ctx, lparam);
    let mut shared = ctx.shared.borrow_mut();
    if shared.session.color_picker.is_some() {
        let _ = shared.session.color_picker_left_down(pt);
        shared.invalidate_all();
        return LRESULT(0);
    }
    if shared.session.size_editor.is_some() {
        if let SizeEditorClickResult::Confirmed { changed: true } =
            shared.session.size_editor_double_click(pt)
        {
            shared.schedule_qr_scan();
        }
        shared.invalidate_all();
        return LRESULT(0);
    }
    if let Some(outcome) = shared.session.on_double_click(pt) {
        shared.finish(outcome);
    } else {
        shared.invalidate_all();
    }
    LRESULT(0)
}

/// 滚轮。
pub unsafe fn on_wheel(ctx: &WindowCtx, msg: u32, wparam: WPARAM) -> LRESULT {
    let delta = ((wparam.0 >> 16) as i16) as i32;
    if delta == 0 {
        return LRESULT(0);
    }
    let mut shared = ctx.shared.borrow_mut();
    let step = delta.signum();
    let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
    if shared.pin_viewport.is_some() && shared.session.color_picker.is_none() && !ctrl_down {
        let scale = shared.session.monitors[0].scale_factor().clamp(1.0, 3.0);
        let pixels = (delta as f32 * scale * 0.8).round() as i32;
        if msg == WM_MOUSEHWHEEL {
            shared.scroll_pin_view(pixels, 0);
        } else if GetKeyState(VK_SHIFT.0 as i32) < 0 {
            shared.scroll_pin_view(-pixels, 0);
        } else {
            shared.scroll_pin_view(0, -pixels);
        }
    } else if msg == WM_MOUSEWHEEL && shared.session.handle_wheel(step) {
        shared.invalidate_all();
    }
    LRESULT(0)
}

/// 输入法候选窗跟随文字光标。
pub unsafe fn on_ime_start(
    ctx: &WindowCtx,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 将中文输入法候选框定位到当前文字标注光标或水印文字输入框下方。
    let shared = ctx.shared.borrow();
    let mb = shared.session.monitors[ctx.monitor_index].bounds;
    let ime_pos = if let Some(edit) = &shared.session.canvas.editing_text {
        Some(POINT {
            x: edit.pos.x - mb.x,
            y: edit.pos.y - mb.y + edit.font_size as i32 + 4,
        })
    } else if shared.session.canvas.editing_watermark {
        shared.session.style_bar_layout().and_then(|bar| {
            bar.items
                .iter()
                .find(|it| it.widget == StyleWidget::WatermarkTextPill)
                .map(|it| POINT {
                    x: it.rect.x - mb.x,
                    y: it.rect.bottom() - mb.y + 4,
                })
        })
    } else {
        None
    };
    if let Some(pos) = ime_pos {
        let himc = ImmGetContext(hwnd);
        if !himc.0.is_null() {
            let cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: pos,
                ..Default::default()
            };
            let _ = ImmSetCompositionWindow(himc, &cf);
            let _ = ImmReleaseContext(hwnd, himc);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// 文字输入。
pub unsafe fn on_char(ctx: &WindowCtx, wparam: WPARAM) -> LRESULT {
    if let Some(ch) = char::from_u32(wparam.0 as u32) {
        let mut shared = ctx.shared.borrow_mut();
        if let Some(picker) = shared.session.color_picker.as_mut() {
            if !picker.eyedropper_active && picker.push_char(ch) {
                shared.session.sync_color_picker_preview();
                shared.invalidate_all();
            }
            return LRESULT(0);
        }
        if let Some(ed) = shared.session.size_editor.as_mut() {
            if ed.push_char(ch) {
                shared.invalidate_all();
            }
            return LRESULT(0);
        }
        if shared.session.canvas.push_text_char(ch) {
            shared.invalidate_all();
            return LRESULT(0);
        }
    }
    LRESULT(0)
}
