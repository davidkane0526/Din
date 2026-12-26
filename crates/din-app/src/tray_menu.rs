//! 托盘右键菜单：自绘弹出窗口 + `DKMaterial` 伴生毛玻璃，取代系统原生的纯色菜单。
//!
//! 点击菜单项后向托盘宿主窗口投递与原生菜单相同的 `WM_COMMAND`，主窗口的命令分发保持不变；
//! 创建失败时回退到原生菜单（[`TrayIcon::show_context_menu`]）。

use std::cell::RefCell;
use std::mem::size_of;

use din_core::TrayMenuState;
use din_platform::{SurfaceRole, TrayIcon};
pub use din_ui_core::popup_menu::PopupEntry;
use din_ui_core::popup_menu::{build_entries, Entry, PopupMenu, CORNER_DIP};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LBUTTON,
    VK_MBUTTON, VK_RBUTTON, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetForegroundWindow, GetWindowRect, KillTimer, LoadCursorW, PostMessageW, RegisterClassW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_ARROW,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::floating_ui::Win32Window;
use crate::floating_ui::WM_MOUSELEAVE;
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::FontSet;
use din_ui_core::window::FloatingWindow;

const MENU_CLASS: windows::core::PCWSTR = w!("Din.TrayMenuWindow");
/// 外部点击检测定时器：前台激活被系统拒绝时，WM_ACTIVATE 不会到来，靠它关闭菜单。
const TIMER_OUTSIDE: usize = 1;

struct MenuState {
    hwnd: HWND,
    owner: HWND,
    menu: PopupMenu,
    tracking: bool,
    material: WindowMaterial,
    fonts: FontSet,
    bgra: Vec<u8>,
    closing: bool,
    /// 菜单曾经成为前台窗口（之后失去前台即关闭）。
    was_foreground: bool,
}

thread_local! {
    static MENU: RefCell<Option<MenuState>> = const { RefCell::new(None) };
}

/// 弹出托盘菜单；自绘窗口创建失败时回退到系统原生菜单。
pub fn show(owner: HWND, state: &TrayMenuState<'_>) {
    close();
    if show_custom(owner, build_entries(state), false, 196.0).is_err() {
        TrayIcon::show_context_menu(owner, state);
    }
}

/// 用托盘菜单同一套材质样式，在光标处弹出一个右键菜单。
///
/// 选中某项后向 `owner` 投递 `WM_COMMAND(cmd)`；点到外面或按 Esc 直接关闭。
/// 返回 false 表示自绘菜单没能创建，调用方可以自行回退。
pub fn show_popup(owner: HWND, entries: Vec<PopupEntry>) -> bool {
    show_popup_with_min_width(owner, entries, 196.0)
}

/// 紧凑弹出菜单（用于图形类型等短列表，避免过宽留白）。
pub fn show_compact_popup(owner: HWND, entries: Vec<PopupEntry>) -> bool {
    show_popup_with_min_width(owner, entries, 108.0)
}

fn show_popup_with_min_width(owner: HWND, entries: Vec<PopupEntry>, min_w_dip: f32) -> bool {
    close();
    let entries = entries.into_iter().map(Entry::from).collect();
    show_custom(owner, entries, true, min_w_dip).is_ok()
}

/// 关闭当前打开的托盘菜单（如有）。
pub fn close() {
    let hwnd = MENU.with(|slot| slot.borrow().as_ref().map(|m| m.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn show_custom(
    owner: HWND,
    entries: Vec<Entry>,
    below_cursor: bool,
    min_content_w_dip: f32,
) -> windows::core::Result<()> {
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(menu_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: MENU_CLASS,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            MENU_CLASS,
            w!("Din"),
            WS_POPUP,
            pt.x,
            pt.y,
            1,
            1,
            None,
            None,
            hinstance,
            None,
        )?
    };
    let _ = Win32Window(hwnd).exclude_from_capture();
    let scale = Win32Window(hwnd).scale_factor();
    let menu = PopupMenu::new(entries, scale, min_content_w_dip);
    let (width, height) = (menu.width, menu.height);

    // 默认在光标左上方弹出（与原生 TPM_LEFTALIGN | TPM_BOTTOMALIGN 一致），贴边时翻转。
    let work = unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: pt.x - 2000,
                top: pt.y - 2000,
                right: pt.x + 2000,
                bottom: pt.y + 2000,
            }
        }
    };
    let mut x = pt.x;
    if x + width > work.right {
        x = pt.x - width;
    }
    // 托盘菜单在光标上方弹出；普通右键菜单在光标下方，放不下再翻上去。
    let mut y = if below_cursor { pt.y } else { pt.y - height };
    if below_cursor && y + height > work.bottom {
        y = pt.y - height;
    } else if !below_cursor && y < work.top {
        y = pt.y;
    }
    x = x.clamp(work.left, (work.right - width).max(work.left));
    y = y.clamp(work.top, (work.bottom - height).max(work.top));

    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
    }
    let material = WindowMaterial::new_floating(hwnd, SurfaceRole::Menu, CORNER_DIP, 22.0, true);
    let mut menu = MenuState {
        hwnd,
        owner,
        menu,
        tracking: false,
        material,
        fonts: FontSet::new(scale),
        bgra: vec![0u8; width as usize * height as usize * 4],
        closing: false,
        was_foreground: false,
    };
    menu.present(Some((x, y)));
    menu.material
        .on_resize(width as u32, height as u32, 96.0 * scale);
    menu.material.set_visible(true);
    MENU.with(|slot| *slot.borrow_mut() = Some(menu));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(hwnd, TIMER_OUTSIDE, 40, None);
    }
    Ok(())
}

impl MenuState {
    fn present(&mut self, pos: Option<(i32, i32)>) {
        let palette = active_palette(self.material.is_translucent());
        let texts = self.menu.render(&mut self.bgra, &palette);
        let size = (self.menu.width, self.menu.height);
        let scale = Win32Window(self.hwnd).scale_factor();
        self.material.reveal_outline(&mut self.bgra, size, scale);
        Win32Window(self.hwnd).present(pos, size, &self.bgra, &self.fonts, &texts);
    }
}

fn invoke(hit: (usize, Option<usize>)) {
    let target = MENU.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if st.closing {
            return None;
        }
        let cmd = st.menu.command_of(hit)?;
        st.closing = true;
        // 立刻隐藏伴生毛玻璃，但先不销毁菜单窗口：等 WM_COMMAND 把目标窗口（如设置中心）
        // 切到前台后再由紧随其后的 WM_CLOSE 销毁菜单，避免提前销毁前台窗导致前景权落回桌面/其他应用。
        st.material.set_visible(false);
        Some((st.hwnd, st.owner, cmd))
    });
    if let Some((hwnd, owner, cmd)) = target {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = AllowSetForegroundWindow(u32::MAX);
            let _ = PostMessageW(owner, WM_COMMAND, WPARAM(cmd), LPARAM(0));
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// 界面快照脚本用：像用户点了某一项那样关闭菜单并执行命令（走和真实点击一样的路径）。
#[cfg(feature = "ui-snapshots")]
pub fn debug_invoke_command(cmd: usize) -> bool {
    let target = MENU.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if st.closing {
            return None;
        }
        st.closing = true;
        st.material.set_visible(false);
        Some((st.hwnd, st.owner))
    });
    if let Some((hwnd, owner)) = target {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = AllowSetForegroundWindow(u32::MAX);
            let _ = PostMessageW(owner, WM_COMMAND, WPARAM(cmd), LPARAM(0));
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        true
    } else {
        false
    }
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
                SetCursor(c);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            MENU.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking = true;
                        }
                        let next = st.menu.hit(x, y);
                        if next != st.menu.hovered {
                            st.menu.hovered = next;
                            st.present(None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            MENU.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking = false;
                        if st.menu.hovered.is_some() {
                            st.menu.hovered = None;
                            st.present(None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let hit = MENU.with(|slot| slot.borrow().as_ref().and_then(|st| st.menu.hit(x, y)));
            if let Some(h) = hit {
                invoke(h);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                let _ = DestroyWindow(hwnd);
            } else if vk == VK_RETURN.0 {
                let hit = MENU.with(|slot| slot.borrow().as_ref().and_then(|st| st.menu.hovered));
                if let Some(h) = hit {
                    invoke(h);
                }
            } else if vk == VK_UP.0 || vk == VK_DOWN.0 {
                MENU.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let list = st.menu.selectable();
                            if list.is_empty() {
                                return;
                            }
                            let cur = st
                                .menu
                                .hovered
                                .and_then(|(r, _)| list.iter().position(|&i| i == r));
                            let next = match (cur, vk == VK_DOWN.0) {
                                (None, true) => 0,
                                (None, false) => list.len() - 1,
                                (Some(i), true) => (i + 1) % list.len(),
                                (Some(i), false) => (i + list.len() - 1) % list.len(),
                            };
                            st.menu.hovered = Some((list[next], None));
                            st.present(None);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let closing = MENU.with(|slot| {
                    slot.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|st| st.closing))
                        .unwrap_or(false)
                });
                if !closing {
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_OUTSIDE => {
            let closing = MENU.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|st| st.closing))
                    .unwrap_or(false)
            });
            if closing {
                return LRESULT(0);
            }
            let pressed = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                .iter()
                .any(|vk| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0);
            if pressed {
                let mut pt = POINT::default();
                let mut rc = RECT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = GetWindowRect(hwnd, &mut rc);
                let inside =
                    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom;
                if !inside {
                    let _ = DestroyWindow(hwnd);
                }
            } else if GetForegroundWindow() != hwnd {
                // 前台被其他窗口拿走（如 Alt+Tab、Win 键）。
                let started = MENU.with(|slot| {
                    slot.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|st| st.was_foreground))
                        .unwrap_or(false)
                });
                if started {
                    let _ = DestroyWindow(hwnd);
                }
            } else {
                MENU.with(|slot| {
                    if let Ok(mut g) = slot.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.was_foreground = true;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_OUTSIDE);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // 窗口销毁后再释放状态（材质会话在 Drop 里解除挂载）。
            let taken = MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                if guard.as_ref().is_some_and(|st| st.hwnd == hwnd) {
                    guard.take()
                } else {
                    None
                }
            });
            drop(taken);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
