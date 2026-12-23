use din_core::{tr, trf};
use std::mem::size_of;
use std::ptr::null_mut;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_USER, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    GetSystemMetrics, LoadImageW, PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON,
    ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_NULL, WM_USER,
};

use crate::error::PlatformError;

pub const WM_TRAY_ICON: u32 = WM_USER + 101;
pub const CMD_CAPTURE: usize = 1001;
pub const CMD_EXIT: usize = 1002;
pub const CMD_PIN_CLIPBOARD: usize = 1003;
pub const CMD_RESTORE_PIN: usize = 1004;
pub const CMD_UNTHRU_PINS: usize = 1005;
pub const CMD_HISTORY: usize = 1006;
pub const CMD_SETTINGS: usize = 1007;
pub const CMD_TOGGLE_PINS: usize = 1008;
pub const CMD_UPDATE: usize = 1009;
pub const CMD_IGNORE_UPDATE: usize = 1010;
pub const CMD_DISABLE_UPDATE_NOTIFY: usize = 1011;
pub const CMD_SCREEN_DRAW: usize = 1012;
pub const CMD_RESTART_AS_ADMIN: usize = 1013;
pub const CMD_RECENT_COLOR_BASE: usize = 1100;

pub struct TrayMenuState<'a> {
    pub capture_hotkey: &'a str,
    pub screen_draw_hotkey: Option<&'a str>,
    pub screen_draw_active: bool,
    pub pin_hotkey: Option<&'a str>,
    pub toggle_pins_hotkey: Option<&'a str>,
    pub pins_hidden: bool,
    pub recent_colors: &'a [String],
    pub available_update: Option<&'a str>,
    /// 当前进程是否已以管理员身份运行（决定托盘提权项文案与可用状态）。
    pub is_elevated: bool,
}

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    icon: HICON,
}

impl TrayIcon {
    pub fn create(hwnd: HWND, tooltip: &str) -> Result<Self, PlatformError> {
        let icon = create_app_icon()?;
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: icon,
            ..Default::default()
        };

        for (dst, src) in nid.szTip.iter_mut().zip(tooltip.encode_utf16()) {
            *dst = src;
        }

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        if !ok {
            unsafe {
                let _ = DestroyIcon(icon);
            }
            return Err(PlatformError::Win32(windows::core::Error::from_win32()));
        }

        Ok(Self { hwnd, id: 1, icon })
    }

    pub fn update_tooltip(&self, tooltip: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        for (dst, src) in nid.szTip.iter_mut().zip(tooltip.encode_utf16()) {
            *dst = src;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_notification(&self, title: &str, message: &str) -> bool {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_USER | NIIF_NOSOUND,
            hBalloonIcon: self.icon,
            ..Default::default()
        };
        let title_limit = nid.szInfoTitle.len() - 1;
        let message_limit = nid.szInfo.len() - 1;
        for (dst, src) in nid.szInfoTitle[..title_limit]
            .iter_mut()
            .zip(title.encode_utf16())
        {
            *dst = src;
        }
        for (dst, src) in nid.szInfo[..message_limit]
            .iter_mut()
            .zip(message.encode_utf16())
        {
            *dst = src;
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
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

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let _ = DestroyIcon(self.icon);
        }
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
