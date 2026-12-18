//! 面板窗口作为 DKMaterial 伴生材质"透明叠加层"所需的 Win32 宿主约定。
//!
//! DKMaterial 的 `CompositionGlass` / `OpticalGlass` 后端把材质画在一个 Z 序紧贴在宿主窗口
//! 后面的伴生窗口里（`DKMaterial.BackdropHost`）。宿主窗口必须：
//!
//! 1. 带 `WS_EX_LAYERED` 并以 `SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA)` 保持整体不透明度，
//!    这样 DWM 才会按客户区像素自身的预乘 Alpha 合成，让后面的材质透出来；
//! 2. 客户区所有像素都按预乘 BGRA 写入（GDI 直接绘制会把 Alpha 写成 0，变成"挖洞"或发白）。
//!
//! 本模块负责第 1 点的样式切换，以及第 2 点里系统 `EDIT` 等 GDI 子控件的 Alpha 修正。

use std::mem::size_of;
use std::ptr::null_mut;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetWindowDC,
    RedrawWindow, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, SRCCOPY,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetWindowLongPtrW, GetWindowRect, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, GA_ROOT, GWL_EXSTYLE, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, WM_CHAR, WM_CLEAR, WM_CUT, WM_HSCROLL, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_NCPAINT, WM_PAINT, WM_PASTE, WM_SETFOCUS, WM_SETTEXT, WM_SIZE, WM_TIMER,
    WM_UNDO, WM_VSCROLL, WS_EX_LAYERED,
};

const OPAQUE_CHILD_SUBCLASS_ID: usize = 0x4449_4E47; // "DING"

// EDIT 控件消息：EM_SETSEL / EM_REPLACESEL / EM_SCROLL / EM_LINESCROLL / EM_SCROLLCARET。
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLL: u32 = 0x00B5;
const EM_LINESCROLL: u32 = 0x00B6;
const EM_SCROLLCARET: u32 = 0x00B7;
const EM_REPLACESEL: u32 = 0x00C2;

/// 判断窗口当前是否为分层窗口。
pub(crate) fn is_layered(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    ex & WS_EX_LAYERED.0 != 0
}

/// 打开或关闭面板窗口的"透明叠加层"宿主样式。
///
/// 打开：加上 `WS_EX_LAYERED` 并立刻设置 `LWA_ALPHA = 255`（否则分层窗口在下一次合成前是不可见的）。
/// 关闭：移除 `WS_EX_LAYERED`，窗口恢复普通重定向表面。两种情况都会强制重绘整窗与子控件。
pub(crate) fn set_layered_host(hwnd: HWND, enable: bool) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has = ex & WS_EX_LAYERED.0 != 0;
        if has == enable {
            if enable {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            return;
        }
        let next = if enable {
            ex | WS_EX_LAYERED.0
        } else {
            ex & !WS_EX_LAYERED.0
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        if enable {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = RedrawWindow(
            hwnd,
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        );
    }
}

/// 让一个由系统 GDI 绘制的子控件（如 `EDIT`）在分层宿主里保持完全不透明。
///
/// GDI 写入 32 位重定向表面时把 Alpha 置 0，宿主变成分层透明叠加层后，这些像素会被 DWM 当作
/// 预乘颜色直接叠加到材质上：浅色背景发白、深色文字变成"镂空"看不清。这里在控件每次自行
/// 绘制（客户区、滚动条非客户区、键入/选中/滚动时的即时重绘）之后，把它整块窗口区域的 Alpha
/// 回写为 255。宿主不是分层窗口时不做任何事。
pub(crate) fn install_opaque_child(child: HWND) {
    if child.0.is_null() {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(child, Some(opaque_child_proc), OPAQUE_CHILD_SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn opaque_child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(opaque_child_proc), OPAQUE_CHILD_SUBCLASS_ID);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
    if repaints_itself(msg, wparam) && is_layered(GetAncestor(hwnd, GA_ROOT)) {
        force_opaque_alpha(hwnd);
    }
    result
}

fn repaints_itself(msg: u32, wparam: WPARAM) -> bool {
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
            | WM_TIMER
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_CUT
            | WM_PASTE
            | WM_CLEAR
            | WM_UNDO
    ) || matches!(
        msg,
        EM_SETSEL | EM_SCROLL | EM_LINESCROLL | EM_SCROLLCARET | EM_REPLACESEL
    )
}

/// 读回控件整块窗口区域（含滚动条等非客户区）并把 Alpha 统一写成 255。
fn force_opaque_alpha(hwnd: HWND) {
    unsafe {
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return;
        }
        let w = wr.right - wr.left;
        let h = wr.bottom - wr.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let wdc = GetWindowDC(hwnd);
        if wdc.is_invalid() {
            return;
        }
        let mem = CreateCompatibleDC(wdc);
        if !mem.is_invalid() {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            if let Ok(bmp) = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                let prev = SelectObject(mem, bmp);
                if !bits.is_null() && BitBlt(mem, 0, 0, w, h, wdc, 0, 0, SRCCOPY).is_ok() {
                    let px = std::slice::from_raw_parts_mut(
                        bits as *mut u8,
                        (w as usize) * (h as usize) * 4,
                    );
                    set_alpha_opaque(px);
                    let _ = BitBlt(wdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
                }
                SelectObject(mem, prev);
                let _ = DeleteObject(bmp);
            }
            let _ = DeleteDC(mem);
        }
        ReleaseDC(hwnd, wdc);
    }
}

/// 把 BGRA 缓冲的 Alpha 统一写成 255（颜色视为已完全不透明）。
pub(crate) fn set_alpha_opaque(bgra: &mut [u8]) {
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_alpha_opaque_only_touches_alpha() {
        let mut px = vec![10, 20, 30, 0, 40, 50, 60, 7];
        set_alpha_opaque(&mut px);
        assert_eq!(px, vec![10, 20, 30, 255, 40, 50, 60, 255]);
    }

    #[test]
    fn edit_repaint_messages_are_tracked() {
        let none = WPARAM(0);
        assert!(repaints_itself(WM_PAINT, none));
        assert!(repaints_itself(WM_NCPAINT, none));
        assert!(repaints_itself(WM_CHAR, none));
        assert!(repaints_itself(EM_SETSEL, none));
        assert!(!repaints_itself(0x0400, none));
        assert!(!repaints_itself(WM_MOUSEMOVE, none));
        assert!(repaints_itself(WM_MOUSEMOVE, WPARAM(1)));
    }
}
