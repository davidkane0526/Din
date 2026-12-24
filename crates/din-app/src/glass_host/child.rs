//! 面板里的系统输入框。

use super::present::{caption_translucent, paint_child_opaque};
use super::{
    invalidate, is_glass_panel, CARET_TIMER_ID, CARET_VISIBLE, CHILD_SUBCLASS_ID, EM_LINESCROLL,
    EM_REPLACESEL, EM_SCROLL, EM_SCROLLCARET, EM_SETSEL, IN_PRESENT,
};
use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCaretBlinkTime, HideCaret, KillTimer, SetTimer, GA_ROOT, WM_CHAR, WM_CLEAR,
    WM_CUT, WM_HSCROLL, WM_IME_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NCPAINT, WM_PAINT, WM_PASTE,
    WM_SETFOCUS, WM_SETTEXT, WM_SHOWWINDOW, WM_SIZE, WM_TIMER, WM_UNDO, WM_VSCROLL,
};

/// 让一个由系统 GDI 绘制的子控件（如 `EDIT`）在无边框透明面板里可见、可交互。
///
/// 面板处于逐像素透明模式时，子控件自己的绘制不会上屏；这里在它每次自行重绘
/// （键入、选中、滚动、焦点变化、程序改文本、输入法组字等）之后通知面板重新合成，
/// 并以系统闪烁频率驱动光标。Mica / Aero 下改为就地重画成不透明。纯色时什么都不做。
pub(crate) fn install_opaque_child(child: HWND) {
    if child.0.is_null() {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(child, Some(mirrored_child_proc), CHILD_SUBCLASS_ID, 0);
    }
}

pub unsafe extern "system" fn mirrored_child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = KillTimer(hwnd, CARET_TIMER_ID);
        let _ = RemoveWindowSubclass(hwnd, Some(mirrored_child_proc), CHILD_SUBCLASS_ID);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let glass = is_glass_panel(root);
    let alpha = !glass && caption_translucent(root);

    if msg == WM_TIMER && wparam.0 == CARET_TIMER_ID {
        if (glass || alpha) && GetFocus() == hwnd {
            CARET_VISIBLE.with(|c| c.set(!c.get()));
            refresh(hwnd, root, glass);
        } else {
            let _ = KillTimer(hwnd, CARET_TIMER_ID);
        }
        return LRESULT(0);
    }

    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
    if !(glass || alpha) || IN_PRESENT.with(Cell::get) {
        return result;
    }
    match msg {
        WM_SETFOCUS => {
            if alpha {
                // 系统光标靠反色显示，会把 Alpha 一起反掉；换成自己画的。
                let _ = HideCaret(hwnd);
            }
            let blink = GetCaretBlinkTime();
            // 系统设为"不闪烁"时返回 INFINITE（u32::MAX）。
            if blink != 0 && blink != u32::MAX {
                let _ = SetTimer(hwnd, CARET_TIMER_ID, blink, None);
            }
        }
        WM_KILLFOCUS => {
            let _ = KillTimer(hwnd, CARET_TIMER_ID);
        }
        _ => {}
    }
    if repaints_itself(msg, wparam) {
        // 键入或点击后光标立即显示，与系统行为一致。
        CARET_VISIBLE.with(|c| c.set(true));
        refresh(hwnd, root, glass);
    }
    result
}

unsafe fn refresh(child: HWND, root: HWND, glass: bool) {
    if glass {
        invalidate(root);
    } else {
        paint_child_opaque(child);
    }
}

pub fn repaints_itself(msg: u32, wparam: WPARAM) -> bool {
    // 鼠标悬停移动不会让 EDIT 重绘，只有按住左键拖选时才会。
    const MK_LBUTTON: usize = 0x0001;
    if msg == WM_MOUSEMOVE {
        return wparam.0 & MK_LBUTTON != 0;
    }
    matches!(
        msg,
        WM_PAINT
            | WM_NCPAINT
            | WM_SIZE
            | WM_SETTEXT
            | WM_CHAR
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_MOUSEWHEEL
            | WM_VSCROLL
            | WM_HSCROLL
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_CUT
            | WM_PASTE
            | WM_CLEAR
            | WM_UNDO
            | WM_SHOWWINDOW
            | WM_IME_STARTCOMPOSITION
            | WM_IME_COMPOSITION
            | WM_IME_ENDCOMPOSITION
            | WM_IME_CHAR
            | EM_SETSEL
            | EM_SCROLL
            | EM_LINESCROLL
            | EM_SCROLLCARET
            | EM_REPLACESEL
    )
}
