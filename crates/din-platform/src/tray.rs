use din_core::{tr, trf, Tray};
use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_USER, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFY_ICON_DATA_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu, DestroyIcon,
    DestroyMenu, GetCursorPos, GetSystemMetrics, LoadImageW, PostMessageW, RegisterWindowMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MSGFLT_ALLOW, SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, WM_NULL, WM_USER,
};

use crate::error::PlatformError;

use din_core::{
    TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY,
    CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};

pub const WM_TRAY_ICON: u32 = WM_USER + 101;

/// 资源管理器重建任务栏后广播的消息，各程序要在这时把托盘图标加回去。
///
/// 主屏缩放变化时也会广播，那时图标还在。注册失败返回 `None`。
pub fn taskbar_created_message() -> Option<u32> {
    static MSG: OnceLock<u32> = OnceLock::new();
    let msg = *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    (msg != 0).then_some(msg)
}

/// 第 `attempt` 次（从 0 起）添加失败后，隔多久再试：从 1 秒起翻倍，最长一分钟。
pub fn tray_retry_delay_ms(attempt: u32) -> u32 {
    (1_000 << attempt.min(6)).min(60_000)
}

/// 以管理员身份运行时，系统会拦下资源管理器（普通权限）发来的广播，要为这个窗口单独放行。
fn allow_taskbar_created(hwnd: HWND) {
    let Some(msg) = taskbar_created_message() else {
        return;
    };
    if let Err(err) = unsafe { ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None) } {
        tracing::warn!("failed to allow TaskbarCreated: {err}");
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    icon: HICON,
    /// 重建图标时要原样带上。
    tooltip: RefCell<String>,
}

impl TrayIcon {
    /// 准备托盘图标，还没有放进托盘，随后调用 [`TrayIcon::show`]。
    pub fn create(hwnd: HWND, tooltip: &str) -> Result<Self, PlatformError> {
        let icon = create_app_icon()?;
        allow_taskbar_created(hwnd);
        Ok(Self {
            hwnd,
            id: 1,
            icon,
            tooltip: RefCell::new(tooltip.to_string()),
        })
    }

    /// 保证图标在托盘里：已经在就更新，不在就添加。
    ///
    /// 资源管理器还没启动或正忙时返回 `false`，由调用方稍后再试。
    #[must_use]
    pub fn show(&self) -> bool {
        let mut nid = self.data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = self.icon;
        fill_wide(&mut nid.szTip, &self.tooltip.borrow());
        // 图标已在时再添加会失败；添加超时但其实成功了，下次也能靠更新认出来。
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
                || Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
        }
    }

    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            uFlags: flags,
            ..Default::default()
        }
    }

    pub fn show_context_menu(hwnd: HWND, state: &TrayMenuState<'_>) {
        let capture_hotkey = state.capture_hotkey;
        let screen_draw_hotkey = state.screen_draw_hotkey;
        let screen_draw_active = state.screen_draw_active;
        let pin_hotkey = state.pin_hotkey;
        let toggle_pins_hotkey = state.toggle_pins_hotkey;
        let pins_hidden = state.pins_hidden;
        let recent_colors = state.recent_colors;
        let available_update = state.available_update;
        let is_elevated = state.is_elevated;
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };

            if let Some(tag) = available_update {
                if let Ok(update_menu) = CreatePopupMenu() {
                    let goto_label: Vec<u16> = tr!("前往更新页面...\0", "Go to updates...\0")
                        .encode_utf16()
                        .collect();
                    let ignore_label: Vec<u16> = tr!("暂不提醒此版本\0", "Skip this version\0")
                        .encode_utf16()
                        .collect();
                    let disable_label: Vec<u16> =
                        tr!("关闭自动更新提醒\0", "Turn off update reminders\0")
                            .encode_utf16()
                            .collect();
                    let _ = AppendMenuW(
                        update_menu,
                        MF_STRING,
                        CMD_UPDATE,
                        PCWSTR(goto_label.as_ptr()),
                    );
                    let _ = AppendMenuW(update_menu, MF_SEPARATOR, 0, PCWSTR::null());
                    let _ = AppendMenuW(
                        update_menu,
                        MF_STRING,
                        CMD_IGNORE_UPDATE,
                        PCWSTR(ignore_label.as_ptr()),
                    );
                    let _ = AppendMenuW(
                        update_menu,
                        MF_STRING,
                        CMD_DISABLE_UPDATE_NOTIFY,
                        PCWSTR(disable_label.as_ptr()),
                    );
                    let sub_label: Vec<u16> =
                        trf!("● 发现新版本 {tag}\0", "● {tag} is available\0")
                            .encode_utf16()
                            .collect();
                    let _ = AppendMenuW(
                        menu,
                        MF_POPUP,
                        update_menu.0 as usize,
                        PCWSTR(sub_label.as_ptr()),
                    );
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }

            let capture_label: Vec<u16> =
                trf!("截图 ({capture_hotkey})\0", "Capture ({capture_hotkey})\0")
                    .encode_utf16()
                    .collect();
            let draw_title = if screen_draw_active {
                tr!("隐藏桌面悬浮画笔", "Hide the floating pen")
            } else {
                tr!("显示桌面悬浮画笔", "Show the floating pen")
            };
            let screen_draw_label: Vec<u16> = match screen_draw_hotkey {
                Some(k) => format!("{draw_title} ({k})\0"),
                None => format!("{draw_title}\0"),
            }
            .encode_utf16()
            .collect();
            let pin_label: Vec<u16> = match pin_hotkey {
                Some(k) => trf!("剪贴板贴图 ({k})\0", "Pin the clipboard ({k})\0"),
                None => tr!("剪贴板贴图\0", "Pin the clipboard\0").into(),
            }
            .encode_utf16()
            .collect();
            let toggle_title = if pins_hidden {
                tr!("显示全部贴图", "Show all pins")
            } else {
                tr!("隐藏全部贴图", "Hide all pins")
            };
            let toggle_label: Vec<u16> = match toggle_pins_hotkey {
                Some(k) => format!("{toggle_title} ({k})\0"),
                None => format!("{toggle_title}\0"),
            }
            .encode_utf16()
            .collect();
            let restore_label: Vec<u16> = tr!("恢复上次关闭的贴图\0", "Reopen last closed pin\0")
                .encode_utf16()
                .collect();
            let unthru_label: Vec<u16> = tr!(
                "取消所有贴图鼠标穿透\0",
                "Turn off click-through for all pins\0"
            )
            .encode_utf16()
            .collect();
            let history_label: Vec<u16> = tr!("截图历史...\0", "Screenshot history...\0")
                .encode_utf16()
                .collect();
            let settings_label: Vec<u16> = if available_update.is_some() {
                tr!(
                    "设置中心（有新版本）...\0",
                    "Settings (update available)...\0"
                )
            } else {
                tr!("设置中心...\0", "Settings...\0")
            }
            .encode_utf16()
            .collect();
            let admin_label: Vec<u16> = if is_elevated {
                tr!("已以管理员身份运行\0", "Running as administrator\0")
                    .encode_utf16()
                    .collect()
            } else {
                tr!("以管理员身份重启 Din\0", "Restart Din as administrator\0")
                    .encode_utf16()
                    .collect()
            };
            let exit_label: Vec<u16> = tr!("退出\0", "Quit\0").encode_utf16().collect();

            let _ = AppendMenuW(menu, MF_STRING, CMD_CAPTURE, PCWSTR(capture_label.as_ptr()));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_SCREEN_DRAW,
                PCWSTR(screen_draw_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_PIN_CLIPBOARD,
                PCWSTR(pin_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TOGGLE_PINS,
                PCWSTR(toggle_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_RESTORE_PIN,
                PCWSTR(restore_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_UNTHRU_PINS,
                PCWSTR(unthru_label.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            if !recent_colors.is_empty() {
                if let Ok(color_menu) = CreatePopupMenu() {
                    for (idx, color) in recent_colors.iter().take(10).enumerate() {
                        let item: Vec<u16> = format!("{color}\0").encode_utf16().collect();
                        let _ = AppendMenuW(
                            color_menu,
                            MF_STRING,
                            CMD_RECENT_COLOR_BASE + idx,
                            PCWSTR(item.as_ptr()),
                        );
                    }
                    let sub_label: Vec<u16> =
                        tr!("最近取色 (点击复制)\0", "Recent colors (click to copy)\0")
                            .encode_utf16()
                            .collect();
                    let _ = AppendMenuW(
                        menu,
                        MF_POPUP,
                        color_menu.0 as usize,
                        PCWSTR(sub_label.as_ptr()),
                    );
                }
            }
            let _ = AppendMenuW(menu, MF_STRING, CMD_HISTORY, PCWSTR(history_label.as_ptr()));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_SETTINGS,
                PCWSTR(settings_label.as_ptr()),
            );
            let admin_flags = if is_elevated {
                MF_STRING | MF_GRAYED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                admin_flags,
                CMD_RESTART_AS_ADMIN,
                PCWSTR(admin_label.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(exit_label.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);

            // Win32 规范要求先置前再弹出菜单，并在结束后投递 WM_NULL，否则点击菜单外区域无法自动关闭。
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
    }
}

impl Tray for TrayIcon {
    fn set_tooltip(&self, tooltip: &str) {
        *self.tooltip.borrow_mut() = tooltip.to_string();
        let mut nid = self.data(NIF_TIP);
        fill_wide(&mut nid.szTip, tooltip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn notify(&self, title: &str, message: &str) -> bool {
        let mut nid = self.data(NIF_INFO);
        nid.dwInfoFlags = NIIF_USER | NIIF_NOSOUND;
        nid.hBalloonIcon = self.icon;
        fill_wide(&mut nid.szInfoTitle, title);
        fill_wide(&mut nid.szInfo, message);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = self.data(NOTIFY_ICON_DATA_FLAGS(0));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// 写入定长的宽字符缓冲，放不下就截断，结尾留一个 0。
fn fill_wide(buf: &mut [u16], text: &str) {
    let room = buf.len() - 1;
    for (dst, src) in buf[..room].iter_mut().zip(text.encode_utf16()) {
        *dst = src;
    }
}

/// 优先从可执行文件内嵌资源（ID=1）按当前系统托盘 DPI 尺寸加载图标；
/// 若资源缺失（例如单元测试环境）则无缝回退至程序化绘制的 32x32 图标。
fn create_app_icon() -> Result<HICON, PlatformError> {
    if let Some(icon) = load_embedded_tray_icon() {
        return Ok(icon);
    }
    create_fallback_icon()
}

fn load_embedded_tray_icon() -> Option<HICON> {
    const APP_ICON_RES_ID: usize = 1;
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let cx = GetSystemMetrics(SM_CXSMICON).max(16);
        let cy = GetSystemMetrics(SM_CYSMICON).max(16);
        let handle = LoadImageW(
            Some(&hinst),
            PCWSTR(APP_ICON_RES_ID as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        if handle.is_invalid() {
            return None;
        }
        Some(HICON(handle.0))
    }
}

/// 程序化绘制 32x32 ARGB 兜底托盘图标。
fn create_fallback_icon() -> Result<HICON, PlatformError> {
    const SIZE: i32 = 32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits = null_mut();
        let color_bmp = CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (SIZE * SIZE * 4) as usize);
        render_tray_emblem(pixels, SIZE as usize);

        let mask_bmp = CreateBitmap(SIZE, SIZE, 1, 1, None);
        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&icon_info);
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        Ok(icon?)
    }
}

fn render_tray_emblem(bgra: &mut [u8], size: usize) {
    let c = (size as f32 - 1.0) * 0.5;
    let half = size as f32 * 0.44;
    let radius = 6.0f32;

    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - c).abs();
            let dy = (y as f32 - c).abs();
            let qx = (dx - (half - radius)).max(0.0);
            let qy = (dy - (half - radius)).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - radius;

            let idx = (y * size + x) * 4;
            if dist > 0.5 {
                continue;
            }

            let alpha = ((0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
            let in_crosshair = (dx <= 1.2 && (3.2..=9.0).contains(&dy))
                || (dy <= 1.2 && (3.2..=9.0).contains(&dx))
                || (dx * dx + dy * dy <= 2.3 * 2.3);

            let (r, g, b) = if in_crosshair {
                (255u8, 255u8, 255u8)
            } else {
                (0x1Au8, 0x9Bu8, 0xFFu8)
            };

            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = alpha;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, CHANGEFILTERSTRUCT, MSGFLTINFO_ALREADYALLOWED_FORWND,
        WINDOW_EX_STYLE, WS_POPUP,
    };

    fn window() -> HWND {
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Static"),
                w!("din tray test"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    #[test]
    fn retry_backs_off_to_a_minute() {
        let delays: Vec<u32> = (0..8).map(tray_retry_delay_ms).collect();
        assert_eq!(
            delays,
            [1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000]
        );
        assert_eq!(tray_retry_delay_ms(u32::MAX), 60_000);
    }

    #[test]
    fn long_text_keeps_the_terminator() {
        let mut buf = [0u16; 4];
        fill_wide(&mut buf, "abcdef");
        assert_eq!(buf, [97, 98, 99, 0]);
    }

    #[test]
    fn taskbar_broadcast_is_allowed_through() {
        let hwnd = window();
        let tray = TrayIcon::create(hwnd, "Din test").unwrap();
        // 再放行一次，系统会说明这个窗口已经放行过。
        let mut status = CHANGEFILTERSTRUCT {
            cbSize: size_of::<CHANGEFILTERSTRUCT>() as u32,
            ..Default::default()
        };
        unsafe {
            ChangeWindowMessageFilterEx(
                hwnd,
                taskbar_created_message().unwrap(),
                MSGFLT_ALLOW,
                Some(&mut status),
            )
            .unwrap();
            drop(tray);
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(status.ExtStatus, MSGFLTINFO_ALREADYALLOWED_FORWND);
    }

    #[test]
    fn lost_icon_comes_back() {
        let hwnd = window();
        let tray = TrayIcon::create(hwnd, "Din test").unwrap();
        if tray.show() {
            assert!(tray.show(), "图标还在时也算成功");
            let gone = tray.data(NOTIFY_ICON_DATA_FLAGS(0));
            unsafe {
                assert!(Shell_NotifyIconW(NIM_DELETE, &gone).as_bool());
                assert!(!Shell_NotifyIconW(NIM_MODIFY, &tray.data(NIF_TIP)).as_bool());
            }
            assert!(tray.show());
            assert!(unsafe { Shell_NotifyIconW(NIM_MODIFY, &tray.data(NIF_TIP)) }.as_bool());
        } else {
            println!("没有任务栏，跳过");
        }
        drop(tray);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
