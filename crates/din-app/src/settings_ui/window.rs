//! 打开、前置与刷新设置窗口。

use super::keys::{create_edit_bg_brush, inline_edit_proc};
use super::update::{
    refresh_update_badge, start_check_or_install_update, sync_cached_update_into_state,
};
use super::{settings_wnd_proc, SettingsState, SETTINGS_CLASS, SETTINGS_WIN, TIMER_ENSURE_VISIBLE};
use crate::config::AppConfig;
use crate::floating_ui::Win32Window;
use crate::floating_ui::{apply_window_app_icon, monitor_work_area_at_cursor};
use crate::material_host::{set_active_config, WindowMaterial};
use crate::text::FontSet;
use din_core::trf;
use din_platform::{PlatformError, SurfaceRole};
use din_ui_core::settings::ActiveHotkeys;
use din_ui_core::settings::*;
use din_ui_core::window::FloatingWindow;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, InvalidateRect, UpdateWindow, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, GetClientRect, IsIconic, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, WM_SETFONT, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};

pub fn sync_settings_material(st: &mut SettingsState) {
    set_active_config(st.ui.config.material_config());
    st.material.refresh();
    let new_brush = create_edit_bg_brush(st.material.is_translucent());
    let old = std::mem::replace(&mut st.edit_bg_brush, new_brush);
    if !old.is_invalid() {
        unsafe {
            let _ = DeleteObject(old);
        }
    }
}

/// 当全局材质或深浅主题变更时，若设置中心窗口已打开则同步刷新背景材质与画刷。
pub fn refresh_material_if_open() {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.material.refresh();
        let new_brush = create_edit_bg_brush(st.material.is_translucent());
        let old = std::mem::replace(&mut st.edit_bg_brush, new_brush);
        if !old.is_invalid() {
            unsafe {
                let _ = DeleteObject(old);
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

/// 界面语言切换后更新窗口标题，并清掉用旧语言生成的状态文字；重绘由材质刷新统一完成。
pub fn refresh_language_if_open() {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.ui.ai_test_status = None;
        st.ui.update_status = match &st.ui.update_available {
            Some(tag) if st.ui.update_installing => {
                Some((true, trf!("正在更新至 {tag}", "Updating to {tag}"), None))
            }
            _ => None,
        };
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = SetWindowTextW(hwnd, trw!("Din 配置", "Din settings"));
        }
        refresh_update_badge();
    }
}

/// 打开或前置统一主题自绘的现代化设置中心窗口。
pub fn open_settings_window(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    open_settings_window_inner(current, active_hotkeys, None, false, on_saved)
}

/// 打开设置中心并直接定位至“关于”页；`auto_start_update = true` 时立即开始一键下载更新。
pub fn open_settings_about(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    auto_start_update: bool,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    open_settings_window_inner(
        current,
        active_hotkeys,
        Some(SettingsTab::About),
        auto_start_update,
        on_saved,
    )
}

pub fn open_settings_window_inner(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    initial_tab: Option<SettingsTab>,
    auto_start_update: bool,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    let existing = SETTINGS_WIN.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = existing {
        SETTINGS_WIN.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                st.ui.config = current.clone();
                st.ui.active_hotkeys = active_hotkeys;
                st.ui.recording_hotkey = None;
                st.ui.confirm_reset = false;
                st.ui.saved_notice = None;
                if let Some(tab) = initial_tab {
                    st.ui.tab = tab;
                    st.ui.scroll_y = 0;
                    st.ui.open_dropdown = None;
                }
                sync_settings_material(st);
                sync_cached_update_into_state(st);
                if auto_start_update {
                    start_check_or_install_update(hwnd, st);
                }
            }
        });
        bring_settings_to_front(hwnd);
        return Ok(());
    }

    let hinst = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: SETTINGS_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    // 在鼠标所在显示器的工作区居中，副屏上打开设置不再跳回主屏。
    let work = monitor_work_area_at_cursor();
    let (sx, sy) = (work.width as i32, work.height as i32);
    let scale = Win32Window(HWND::default()).scale_factor();
    let win_w = ((920.0 * scale).round() as i32).min(sx - 64).max(760);
    let win_h = ((640.0 * scale).round() as i32).min(sy - 80).max(520);
    let x = work.x + ((sx - win_w) / 2).max(16);
    let y = work.y + ((sy - win_h) / 2).max(16);

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            SETTINGS_CLASS,
            trw!("Din 配置", "Din settings"),
            // 先隐藏创建：状态、材质、分层模式都就绪后再一次性显示，避免第一次打开时
            // 窗口还没画好就出现（或落在其他窗口后面），用户只能再点一次。
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )?
    };
    apply_window_app_icon(hwnd);

    let scale = Win32Window(hwnd).scale_factor();
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let inline_edit_font = unsafe {
        CreateFontW(
            -(14.5 * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        )
    };
    let inline_edit = unsafe {
        let edit_style =
            WS_CHILD | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let ed = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            edit_style,
            0,
            0,
            100,
            24,
            hwnd,
            None,
            hinst,
            None,
        )?;
        SendMessageW(
            ed,
            WM_SETFONT,
            WPARAM(inline_edit_font.0 as usize),
            LPARAM(1),
        );
        let orig_proc = SetWindowLongPtrW(ed, GWLP_WNDPROC, inline_edit_proc as *const () as isize);
        SetWindowLongPtrW(ed, GWLP_USERDATA, orig_proc);
        // 宿主切到分层透明叠加层后，系统 EDIT 的 GDI 像素需回写 Alpha 才不会被材质"透穿"。
        crate::glass_host::install_opaque_child(ed);
        ed
    };

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let edit_bg_brush = create_edit_bg_brush(material.is_translucent());

    SETTINGS_WIN.with(|slot| {
        *slot.borrow_mut() = Some(SettingsState {
            ui: SettingsModel {
                width: cw,
                height: ch,
                tab: initial_tab.unwrap_or(SettingsTab::System),
                ..SettingsModel::new(current.clone(), active_hotkeys, scale)
            },
            hwnd,
            inline_edit,
            inline_edit_font,
            edit_bg_brush,
            material,
            syncing_edit: false,
            fonts: FontSet::new(scale),
            bgra: vec![0u8; (cw as usize) * (ch as usize) * 4],
            update_events: None,
            on_saved: Box::new(on_saved),
        });
        if let Some(st) = slot.borrow_mut().as_mut() {
            sync_cached_update_into_state(st);
            if auto_start_update {
                start_check_or_install_update(hwnd, st);
            }
        }
    });

    crate::glass_host::prepare_for_show(hwnd);
    bring_settings_to_front(hwnd);
    Ok(())
}

thread_local! {
    /// 本线程的设置窗口是否激活过（输入法已加载）。
    pub static ACTIVATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 抢到前台；系统不允许时借当前前台窗口的线程再试一次。
pub unsafe fn take_foreground(hwnd: HWND) {
    let _ = BringWindowToTop(hwnd);
    if !SetForegroundWindow(hwnd).as_bool() {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        let fg_tid = windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, None);
        let my_tid = windows::Win32::System::Threading::GetCurrentThreadId();
        if fg_tid != 0 && fg_tid != my_tid {
            use windows::Win32::System::Threading::AttachThreadInput;
            let _ = AttachThreadInput(my_tid, fg_tid, true);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = AttachThreadInput(my_tid, fg_tid, false);
        }
    }
}

/// 显示设置窗口并切到前台（最小化时先还原），随后立即重绘一帧。
pub fn bring_settings_to_front(hwnd: HWND) {
    unsafe {
        // 线程第一次被激活时系统要加载输入法（搜狗约 300 毫秒），会占住主线程。那一次先让窗口
        // 出现，再由下面的定时器激活。
        let activate_later =
            crate::first_frame::is_waiting(hwnd) && !ACTIVATED.with(|a| a.replace(true));
        let cmd = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else if activate_later {
            SW_SHOWNOACTIVATE
        } else {
            SW_SHOW
        };
        let quiet = if activate_later {
            SWP_NOACTIVATE
        } else {
            Default::default()
        };
        let _ = ShowWindow(hwnd, cmd);
        // 无论 SetForegroundWindow 是否返回 true，先做一次瞬时置顶再取消，
        // 彻底避免从托盘菜单关闭瞬间唤起设置窗时被压在原前台窗口后面导致“要点两次”。
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | quiet,
        );
        let _ = SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | quiet,
        );
        if !activate_later {
            take_foreground(hwnd);
        }
        let _ = InvalidateRect(hwnd, None, false);
        let _ = UpdateWindow(hwnd);
        // 托盘菜单随后关闭或 DWM 伴生玻璃首帧异步就绪时，50ms 后补一次同步与前置兜底。
        let _ = SetTimer(hwnd, TIMER_ENSURE_VISIBLE, 50, None);
    }
    // 首次 ShowWindow 期间 WM_SHOWWINDOW 到达时 IsWindowVisible 仍为 false，
    // 伴生 BackdropHost 会跳过展示；窗口正式可见后再补一次尺寸同步，确保单次点击即见界面。
    // 画面在上面的 UpdateWindow 里已经提交过，不再重画。
    SETTINGS_WIN.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if st.ui.width > 0 && st.ui.height > 0 {
                    st.material.on_resize(
                        st.ui.width as u32,
                        st.ui.height as u32,
                        96.0 * st.ui.scale,
                    );
                }
                st.material.sync();
            }
        }
    });
}
