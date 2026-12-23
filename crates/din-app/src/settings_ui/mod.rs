//! 现代化自绘设置中心窗口模块。
//!
//! 职责划分：
//! - `mod.rs`：窗口生命周期、Win32 消息循环、滚动条拖拽、热键录制、定时器（提示淡出与重置二次确认）、
//!   模态文件/目录浏览与配置导入导出调度，以及单行原生 `EDIT` 子类化；
//! - [`controls`]：复选框/下拉/输入框/只读路径预览公共表单控件、吸顶标题栏、现代半透明滚动条与下拉浮层绘制；
//! - [`pages`]：8 个侧边栏分页（系统、截图与贴图、标注、保存、文字识别、快捷键、配置迁移、关于）的内容布局与绘制。

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use din_core::{format_hotkey, tr, trf, PhysicalRect, MAX_EXTRA_CAPTURE_HOTKEYS};
use din_ocr::{create_engine, detect_local_ocr_paths, AiVisionOcrEngine};
use din_platform::{
    pick_file_dialog, pick_folder_dialog, save_file_dialog, PlatformError, SurfaceRole,
};
pub use din_ui_core::settings::ActiveHotkeys;
use din_ui_core::settings::*;
use tracing::{error, info};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, GetStockObject,
    InvalidateRect, SetBkColor, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::Ime::ImmGetVirtualKey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MapVirtualKeyW, ReleaseCapture, SetCapture, SetFocus, MAPVK_VSC_TO_VK, VK_CONTROL,
    VK_ESCAPE, VK_MENU, VK_PROCESSKEY, VK_RETURN, VK_SHIFT, VK_SNAPSHOT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallWindowProcW, CreateWindowExW, DefWindowProcW, GetClientRect, GetParent,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IsIconic, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, CS_HREDRAW, CS_VREDRAW, EN_CHANGE,
    EN_KILLFOCUS, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, HTCLIENT, HWND_NOTOPMOST,
    HWND_TOPMOST, MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CHAR, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_USER, WNDCLASSW,
    WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};

use crate::canvas::COLOR_PALETTE;
use crate::config::{AnnotationPrefs, AppConfig, DataDirSwitchOutcome};
use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_overlay_mode, mouse_point,
    track_mouse_leave, CursorKind, WM_MOUSELEAVE,
};
use crate::material_host::{active_palette, set_active_config, WindowMaterial};
use crate::text::FontSet;
use crate::updater::{
    cached_available_update, check_latest_release, download_and_install,
    set_cached_available_update, sync_cached_from_check_result, DownloadProgress,
    UpdateCheckResult,
};
use din_ui_core::window::FloatingWindow;

const SETTINGS_CLASS: windows::core::PCWSTR = w!("Din.SettingsWindow");
const WM_AI_TEST_DONE: u32 = WM_USER + 61;
const WM_ADMIN_AUTOSTART_DONE: u32 = WM_USER + 62;
/// 设置页内检查更新导致新版本状态变化时，通知主控制器刷新托盘提示。
pub const WM_UPDATE_STATE_CHANGED: u32 = WM_USER + 142;
const TIMER_UPDATE: usize = 103;
/// 更新进行中的轮询间隔，同时驱动按钮内的进度动画。
const UPDATE_TICK_MS: u32 = 33;
const TIMER_ENSURE_VISIBLE: usize = 104;
const EM_SETSEL: u32 = 0x00B1;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const TIMER_NOTICE_HIDE: usize = 101;
const TIMER_RESET_CONFIRM: usize = 102;
const NOTICE_DURATION_MS: u32 = 3500;
const RESET_CONFIRM_DURATION_MS: u32 = 3500;

enum UpdateEvent {
    Checked(UpdateCheckResult),
    AutoInstalling { latest: String, url: String },
    Progress(DownloadProgress),
    Installed(Result<(), String>),
}

enum ModalDialogAction {
    BrowseFolder {
        field: PathField,
        title: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseFile {
        field: PathField,
        title: &'static str,
        filter: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseDataDir {
        initial: Option<PathBuf>,
    },
    ResetDataDir,
    ExportConfig {
        toml: String,
    },
    ImportConfig,
    ExportLog {
        config: Box<AppConfig>,
    },
}

struct SettingsState {
    hwnd: HWND,
    ui: SettingsModel,
    inline_edit: HWND,
    inline_edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    material: WindowMaterial,
    /// 伴生材质首帧未合成上屏前先不透明呈现，避免透明到磨砂的可见过渡。
    syncing_edit: bool,
    fonts: FontSet,
    bgra: Vec<u8>,
    update_events: Option<Receiver<UpdateEvent>>,
    on_saved: Box<dyn Fn(AppConfig) -> (ActiveHotkeys, Option<String>)>,
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
    static CONTROLLER_HWND: RefCell<HWND> = const { RefCell::new(HWND(std::ptr::null_mut())) };
}

/// 绑定主控制器窗口句柄，用于更新状态变更后同步刷新托盘提示。
pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.with(|slot| *slot.borrow_mut() = hwnd);
}

fn notify_controller_update_state() {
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

fn create_edit_bg_brush(translucent: bool) -> HBRUSH {
    let colorref = active_palette(translucent).edit_bg_colorref;
    unsafe { CreateSolidBrush(COLORREF(colorref)) }
}

fn sync_settings_material(st: &mut SettingsState) {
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

/// 当前设置中心窗口是否处于打开状态。
pub fn is_open() -> bool {
    SETTINGS_WIN.with(|slot| slot.borrow().is_some())
}

/// 当前设置中心是否正在录制全局快捷键。
pub fn is_recording_hotkey() -> bool {
    SETTINGS_WIN.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|st| st.ui.recording_hotkey.is_some())
    })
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

fn open_settings_window_inner(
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

    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let scale = Win32Window(HWND::default()).scale_factor();
    let win_w = ((920.0 * scale).round() as i32).min(sx - 64).max(760);
    let win_h = ((640.0 * scale).round() as i32).min(sy - 80).max(520);
    let x = ((sx - win_w) / 2).max(16);
    let y = ((sy - win_h) / 2).max(16);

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
    static ACTIVATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 抢到前台；系统不允许时借当前前台窗口的线程再试一次。
unsafe fn take_foreground(hwnd: HWND) {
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
fn bring_settings_to_front(hwnd: HWND) {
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

fn sync_cached_update_into_state(st: &mut SettingsState) {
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
fn start_check_or_install_update(hwnd: HWND, st: &mut SettingsState) {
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
        std::thread::spawn(move || install_in_background(&tag, &tx));
        return;
    }

    st.ui.update_checking = true;
    st.ui.update_installing = false;
    // 检查状态由按钮自身呈现，清掉上一次的结果文字。
    st.ui.update_status = None;
    std::thread::spawn(move || {
        let res = check_latest_release();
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

fn install_in_background(tag: &str, tx: &mpsc::Sender<UpdateEvent>) {
    let result = download_and_install(tag, &mut |p| {
        let _ = tx.send(UpdateEvent::Progress(p));
    });
    let _ = tx.send(UpdateEvent::Installed(result));
}

fn set_notice(st: &mut SettingsState, kind: NoticeKind, msg: impl Into<String>, auto_hide: bool) {
    st.ui.saved_notice = Some((kind, msg.into()));
    unsafe {
        if auto_hide {
            let _ = SetTimer(st.hwnd, TIMER_NOTICE_HIDE, NOTICE_DURATION_MS, None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_NOTICE_HIDE);
        }
    }
}

fn clear_reset_confirm(st: &mut SettingsState) {
    if st.ui.confirm_reset {
        st.ui.confirm_reset = false;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_RESET_CONFIRM);
        }
    }
}

/// 切换「管理员开机自启动」：创建/删除最高权限计划任务需要管理员权限，
/// 当前未提权时一次性提权运行辅助模式（弹一次 UAC）；取消或失败则保持原开关。
///
/// 提权与等待必须在后台线程做：点击处理持有 SETTINGS_WIN 的 RefCell 借用，
/// 在借用期间调用 ShellExecuteExW(runas) 并阻塞等待，会让 UAC/外壳派发的
/// 重入消息再次借用同一 RefCell 而 panic，release 版 panic=abort 直接闪退
/// （v0.6.16 实测 0xc0000409）。结果经 WM_ADMIN_AUTOSTART_DONE 回到 UI 线程落盘。
fn toggle_admin_auto_start(st: &mut SettingsState) {
    if st.ui.admin_autostart_busy {
        return;
    }
    st.ui.admin_autostart_busy = true;
    let desired = !st.ui.config.admin_auto_start;
    let hwnd_raw = st.hwnd.0 as isize;
    set_notice(
        st,
        NoticeKind::Success,
        if desired {
            tr!(
                "正在开启管理员开机自启动…",
                "Turning on administrator startup…"
            )
        } else {
            tr!(
                "正在关闭管理员开机自启动…",
                "Turning off administrator startup…"
            )
        },
        false,
    );
    std::thread::spawn(move || {
        let result = apply_admin_auto_start(desired);
        let payload = Box::new((desired, result));
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut std::ffi::c_void),
                WM_ADMIN_AUTOSTART_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(payload) as isize),
            );
        }
    });
}

/// 后台线程执行计划任务创建/删除并核对状态，返回可直接展示的错误信息。
fn apply_admin_auto_start(desired: bool) -> Result<(), String> {
    let result: Result<(), String> = if din_platform::is_elevated() {
        let op = if desired {
            crate::admin_autostart::install_task()
        } else {
            crate::admin_autostart::remove_task()
        };
        op.map_err(|err| err.to_string())
    } else {
        let arg = if desired {
            crate::admin_autostart::INSTALL_ARG
        } else {
            crate::admin_autostart::REMOVE_ARG
        };
        match din_platform::run_as_admin_and_wait(&[arg]) {
            Ok(Some(0)) => Ok(()),
            Ok(Some(code)) => Err(trf!(
                "辅助进程退出码 {code}",
                "The helper process exited with code {code}"
            )),
            Ok(None) => Err(tr!(
                "已取消管理员授权，未更改设置",
                "Administrator approval was cancelled. Nothing changed."
            )
            .to_string()),
            Err(err) => Err(err.to_string()),
        }
    };
    match result {
        Ok(()) if crate::admin_autostart::task_exists() == desired => Ok(()),
        Ok(()) => Err(tr!(
            "计划任务状态与预期不一致，未更改设置",
            "The scheduled task isn't in the expected state. Nothing changed."
        )
        .to_string()),
        Err(msg) => Err(msg),
    }
}

fn persist_config(st: &mut SettingsState, notice: &str, sync_autostart: bool) {
    if let Err(err) = st.ui.config.save() {
        error!("failed to save config: {err}");
        set_notice(
            st,
            NoticeKind::Warning,
            trf!("保存配置失败：{err}", "Couldn't save the config: {err}"),
            true,
        );
        return;
    }
    if sync_autostart {
        // 管理员开机自启动由计划任务拉起时，普通 Run 注册表项必须移除，
        // 否则普通权限实例可能先抢到单实例锁，管理员实例反而退出。
        let registry_autostart = st.ui.config.auto_start && !st.ui.config.admin_auto_start;
        if let Err(err) = din_platform::apply_auto_start(registry_autostart) {
            error!("failed to sync auto-start registry: {err}");
        }
    }
    let (active, warning) = (st.on_saved)(st.ui.config.clone());
    st.ui.active_hotkeys = active;
    if let Some(warn_msg) = warning {
        set_notice(st, NoticeKind::Warning, warn_msg, true);
    } else {
        set_notice(st, NoticeKind::Success, notice, true);
    }
    info!(notice, "settings persisted");
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let (bg_col, fg_col, brush_opt) = SETTINGS_WIN.with(|slot| {
                if let Ok(guard) = slot.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        let p = active_palette(st.material.is_translucent());
                        let b = (!st.edit_bg_brush.is_invalid()).then_some(st.edit_bg_brush);
                        return (p.edit_bg_colorref, p.edit_fg_colorref, b);
                    }
                }
                (0x00FF_FFFF, 0x0029_231F, None)
            });
            SetBkColor(hdc, COLORREF(bg_col));
            SetTextColor(hdc, COLORREF(fg_col));
            let ret = brush_opt
                .map(|b| b.0 as isize)
                .unwrap_or_else(|| GetStockObject(WHITE_BRUSH).0 as isize);
            LRESULT(ret)
        }
        WM_COMMAND => {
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
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let s = SETTINGS_WIN
                .with(|slot| slot.borrow().as_ref().map(|st| st.ui.scale))
                .unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (780.0 * s).round() as i32;
            mmi.ptMinTrackSize.y = (520.0 * s).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as i16 as i32;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut hide_edit: Option<HWND> = None;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if nw > 0 && nh > 0 {
                        st.ui.width = nw;
                        st.ui.height = nh;
                        st.ui.open_dropdown = None;
                        st.material
                            .on_resize(nw as u32, nh as u32, 96.0 * st.ui.scale);
                        if let Some(inp) = st.ui.focused_input.take() {
                            apply_edit_text(st, inp);
                            hide_edit = Some(st.inline_edit);
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    render_settings(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            SETTINGS_WIN.with(|slot| match slot.try_borrow_mut() {
                Ok(mut st) => {
                    if let Some(st) = st.as_mut() {
                        render_settings(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if !st.ui.tracking {
                        track_mouse_leave(hwnd);
                        st.ui.tracking = true;
                    }
                    if let Some(dd_id) = st.ui.dragging_slider {
                        // 拖动滑杆：按当前指针位置吸附档位，档位变化才落盘，避免刷爆保存提示。
                        if let Some(hit) = st
                            .ui
                            .hits
                            .iter()
                            .find(|h| h.id == ControlId::Slider(dd_id))
                            .copied()
                        {
                            let idx = slider_idx_at(pt.x, hit.rect, dropdown_option_count(dd_id));
                            if st.ui.slider_last_idx != Some(idx) {
                                st.ui.slider_last_idx = Some(idx);
                                apply_dropdown_choice(st, dd_id, idx);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        return;
                    }
                    if let Some((grab_y, start_scroll)) = st.ui.dragging_scrollbar {
                        if let (Some(track), Some(thumb)) =
                            (st.ui.scrollbar_track, st.ui.scrollbar_thumb)
                        {
                            let travel = (track.height as i32 - thumb.height as i32).max(1);
                            let delta_scroll = ((pt.y - grab_y) as f32 / travel as f32
                                * st.ui.max_scroll as f32)
                                .round() as i32;
                            let next = (start_scroll + delta_scroll).clamp(0, st.ui.max_scroll);
                            if next != st.ui.scroll_y {
                                st.ui.scroll_y = next;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        return;
                    }
                    let next = hit_control(&st.ui.hits, pt);
                    if next != st.ui.hovered {
                        st.ui.hovered = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut released = false;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.ui.dragging_scrollbar.take().is_some() {
                        released = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    if st.ui.dragging_slider.take().is_some() {
                        st.ui.slider_last_idx = None;
                        released = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if released {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let timer_id = wparam.0;
            if timer_id == TIMER_UPDATE {
                return poll_update_events(hwnd);
            }
            if timer_id == TIMER_ENSURE_VISIBLE {
                if crate::first_frame::is_waiting(hwnd) {
                    let _ = SetTimer(hwnd, TIMER_ENSURE_VISIBLE, 15, None);
                    return LRESULT(0);
                }
                let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                let vis = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool();
                if !vis || fg != hwnd {
                    if !vis {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                    }
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    take_foreground(hwnd);
                    crate::glass_host::present_now(hwnd);
                }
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
                return LRESULT(0);
            }
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if timer_id == TIMER_NOTICE_HIDE {
                        let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
                        if st.ui.recording_hotkey.is_none() && st.ui.saved_notice.take().is_some() {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    } else if timer_id == TIMER_RESET_CONFIRM {
                        let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
                        if st.ui.confirm_reset {
                            st.ui.confirm_reset = false;
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.ui.tracking = false;
                    if st.ui.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_AI_TEST_DONE => {
            if lparam.0 != 0 {
                let res = Box::from_raw(lparam.0 as *mut Result<String, String>);
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.ui.ai_testing = false;
                        st.ui.ai_test_status = Some(match *res {
                            Ok(reply) => {
                                let preview: String = reply.chars().take(24).collect();
                                (
                                    true,
                                    trf!(
                                        "✓ 连接成功（模型响应：{preview}）",
                                        "✓ Connected (reply: {preview})"
                                    ),
                                )
                            }
                            Err(err) => (false, format!("✗ {err}")),
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
            }
            LRESULT(0)
        }
        WM_ADMIN_AUTOSTART_DONE => {
            if lparam.0 != 0 {
                let payload = Box::from_raw(lparam.0 as *mut (bool, Result<(), String>));
                let (desired, result) = *payload;
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.ui.admin_autostart_busy = false;
                        match result {
                            Ok(()) => {
                                st.ui.config.admin_auto_start = desired;
                                let notice = if desired {
                                    tr!(
                                        "已开启管理员开机自启动（登录时免 UAC）",
                                        "Administrator startup is on (no UAC prompt at sign-in)"
                                    )
                                } else {
                                    tr!("已关闭管理员开机自启动", "Administrator startup is off")
                                };
                                persist_config(st, notice, true);
                            }
                            Err(msg) => {
                                set_notice(st, NoticeKind::Warning, msg, true);
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE
            if SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.ui.update_installing)
            }) =>
        {
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_test = (lparam.0 & 0xFFFF) as u32;
            if wparam.0 == hwnd.0 as usize && hit_test == HTCLIENT {
                let kind = SETTINGS_WIN.with(|slot| {
                    slot.borrow().as_ref().map(|st| match st.ui.hovered {
                        Some(ControlId::Input(_) | ControlId::SearchBox) => CursorKind::IBeam,
                        Some(_) => CursorKind::Hand,
                        None => CursorKind::Arrow,
                    })
                });
                if let Some(k) = kind {
                    if apply_cursor(k) {
                        return LRESULT(1);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let mut hide_edit: Option<HWND> = None;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.ui.open_dropdown.is_some() {
                        st.ui.open_dropdown = None;
                    }
                    let step = (44.0 * st.ui.scale).round() as i32;
                    let next = (st.ui.scroll_y - delta.signum() * step).clamp(0, st.ui.max_scroll);
                    if next != st.ui.scroll_y {
                        if let Some(inp) = st.ui.focused_input.take() {
                            apply_edit_text(st, inp);
                            hide_edit = Some(st.inline_edit);
                        }
                        st.ui.scroll_y = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let mut open_edit: Option<(HWND, String, PhysicalRect, f32, bool)> = None;
            let mut hide_edit: Option<HWND> = None;
            let mut modal_action: Option<ModalDialogAction> = None;
            let mut start_sb_capture = false;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let hit = st.ui.hits.iter().rev().find(|h| h.rect.contains(pt)).copied();
                    if let Some(prev_inp) = st.ui.focused_input.take() {
                        apply_edit_text(st, prev_inp);
                        hide_edit = Some(st.inline_edit);
                    }
                    if !matches!(
                        hit.map(|h| h.id),
                        Some(ControlId::RecordHotkey(_) | ControlId::AddCaptureHotkey)
                    ) {
                        st.ui.recording_hotkey = None;
                    }
                    if !matches!(hit.map(|h| h.id), Some(ControlId::ResetDefaults)) {
                        clear_reset_confirm(st);
                    }

                    match hit.map(|h| (h.id, h.rect)) {
                        Some((ControlId::ScrollbarThumb, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.dragging_scrollbar = Some((pt.y, st.ui.scroll_y));
                            start_sb_capture = true;
                        }
                        Some((ControlId::ScrollbarTrack, _)) => {
                            st.ui.open_dropdown = None;
                            if let (Some(track), Some(thumb)) =
                                (st.ui.scrollbar_track, st.ui.scrollbar_thumb)
                            {
                                let travel = (track.height as i32 - thumb.height as i32).max(1);
                                let rel =
                                    (pt.y - track.y - thumb.height as i32 / 2).clamp(0, travel);
                                st.ui.scroll_y = ((rel as f32 / travel as f32) * st.ui.max_scroll as f32)
                                    .round() as i32;
                                st.ui.dragging_scrollbar = Some((pt.y, st.ui.scroll_y));
                                start_sb_capture = true;
                            }
                        }
                        Some((ControlId::DropdownOption(dd_id, idx), _)) => {
                            st.ui.open_dropdown = None;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::Dropdown(dd_id), rect)) => {
                            if st.ui.open_dropdown.is_some_and(|(cur, _)| cur == dd_id) {
                                st.ui.open_dropdown = None;
                            } else {
                                st.ui.open_dropdown = Some((dd_id, rect));
                            }
                        }
                        Some((ControlId::Tab(tab), _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.search_query.clear();
                            st.ui.search_focused = false;
                            if st.ui.tab != tab {
                                st.ui.tab = tab;
                                st.ui.scroll_y = 0;
                            }
                        }
                        Some((ControlId::SearchBox, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.search_focused = true;
                        }
                        Some((ControlId::SearchResult(tab), _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.search_query.clear();
                            st.ui.search_focused = false;
                            st.ui.tab = tab;
                            st.ui.scroll_y = 0;
                        }
                        Some((ControlId::Segment(dd_id, idx), _)) => {
                            st.ui.open_dropdown = None;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::Slider(dd_id), rect)) => {
                            st.ui.open_dropdown = None;
                            let idx = slider_idx_at(pt.x, rect, dropdown_option_count(dd_id));
                            st.ui.dragging_slider = Some(dd_id);
                            st.ui.slider_last_idx = Some(idx);
                            start_sb_capture = true;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::CheckAutoStart, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.auto_start = !st.ui.config.auto_start;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), true);
                        }
                        Some((ControlId::CheckRunAsAdmin, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.run_as_admin = !st.ui.config.run_as_admin;
                            let notice = if st.ui.config.run_as_admin {
                                tr!("已开启：下次启动时将请求管理员授权", "On: Din will ask for administrator approval at next start")
                            } else {
                                tr!("已关闭启动时管理员授权", "Din will no longer ask for administrator approval")
                            };
                            persist_config(st, notice, false);
                        }
                        Some((ControlId::CheckAdminAutoStart, _)) => {
                            st.ui.open_dropdown = None;
                            toggle_admin_auto_start(st);
                        }
                        Some((ControlId::CheckShowFloatingDock, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.show_floating_dock = !st.ui.config.show_floating_dock;
                            persist_config(st, tr!("桌面悬浮画笔设置已保存", "Floating pen setting saved"), false);
                        }
                        Some((ControlId::CheckAutoSave, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.auto_save = !st.ui.config.auto_save;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckShowGuide, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.show_shortcut_guide = !st.ui.config.show_shortcut_guide;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckPinTopmost, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.pin_default_topmost = !st.ui.config.pin_default_topmost;
                            persist_config(st, tr!("贴图默认置顶设置已保存", "Default for new pins saved"), false);
                        }
                        Some((ControlId::CheckTextOutline, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.annotation.text_outline = !st.ui.config.annotation.text_outline;
                            persist_config(st, tr!("文本描边默认设置已保存", "Text outline default saved"), false);
                        }
                        Some((ControlId::CheckOcrFallback, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.ocr_fallback_windows = !st.ui.config.ocr_fallback_windows;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckAutoCheckUpdate, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.config.auto_check_update = !st.ui.config.auto_check_update;
                            if st.ui.config.auto_check_update {
                                st.ui.config.ignored_update_version.clear();
                                persist_config(st, tr!("已开启自动更新提醒", "Update reminders are on"), false);
                            } else {
                                set_cached_available_update(None);
                                if !st.ui.update_checking && !st.ui.update_installing {
                                    st.ui.update_available = None;
                                    st.ui.update_status = None;
                                }
                                crate::toast::close_toast();
                                persist_config(
                                    st,
                                    tr!("已关闭自动更新提醒（仍可随时手动检查更新）", "Update reminders are off (you can still check manually)"),
                                    false,
                                );
                            }
                            notify_controller_update_state();
                        }
                        Some((ControlId::ToggleAiKeyVisibility, _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.show_ai_api_key = !st.ui.show_ai_api_key;
                        }
                        Some((ControlId::ResetPalette, _)) => {
                            st.ui.open_dropdown = None;
                            if st.ui.config.annotation.palette != COLOR_PALETTE {
                                st.ui.config.annotation.palette = COLOR_PALETTE;
                                persist_config(st, tr!("已恢复默认 6 格色板", "Default colors restored"), false);
                            }
                        }
                        Some((ControlId::ResetAnnotationPrefs, _)) => {
                            st.ui.open_dropdown = None;
                            if st.ui.config.annotation != AnnotationPrefs::default() {
                                st.ui.config.annotation = AnnotationPrefs::default();
                                persist_config(st, tr!("已重置标注偏好", "Annotation settings reset"), false);
                            }
                        }
                        Some((ControlId::BrowseFolder(field), _)) => {
                            st.ui.open_dropdown = None;
                            let cur = path_field_mut(&mut st.ui.config, field).trim().to_string();
                            let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                            let title = match field {
                                PathField::SaveDir => tr!("选择截图默认保存目录", "Choose the default screenshot folder"),
                                PathField::LocalOcrDir => tr!("选择本地 OCR 运行库目录", "Choose the local OCR runtime folder"),
                                PathField::PpOcrModels => tr!("选择 PP-OCR 模型文件目录", "Choose the PP-OCR model folder"),
                                _ => tr!("选择文件夹", "Choose a folder"),
                            };
                            modal_action = Some(ModalDialogAction::BrowseFolder {
                                field,
                                title,
                                initial,
                            });
                        }
                        Some((ControlId::BrowseFile(field), _)) => {
                            st.ui.open_dropdown = None;
                            let cur = path_field_mut(&mut st.ui.config, field).trim().to_string();
                            let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                            let (title, filter) = match field {
                                PathField::LocalOcrBridge => (
                                    tr!("选择本地 OCR 桥接程序", "Choose the local OCR bridge program"),
                                    tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                                ),
                                PathField::LocalOcrExe => (
                                    tr!("选择本地 OCR 组件", "Choose the local OCR component"),
                                    tr!("OCR 组件 (*.exe;*.bin)\0*.exe;*.bin\0所有文件 (*.*)\0*.*\0\0", "OCR components (*.exe;*.bin)\0*.exe;*.bin\0All files (*.*)\0*.*\0\0"),
                                ),
                                _ => (
                                    tr!("选择 PP-OCR 推理子进程", "Choose the PP-OCR worker program"),
                                    tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                                ),
                            };
                            modal_action = Some(ModalDialogAction::BrowseFile {
                                field,
                                title,
                                filter,
                                initial,
                            });
                        }
                        Some((ControlId::ClearPath(field), _)) => {
                            st.ui.open_dropdown = None;
                            let slot = path_field_mut(&mut st.ui.config, field);
                            if !slot.is_empty() {
                                slot.clear();
                                persist_config(st, tr!("路径已清除", "Path cleared"), false);
                            }
                        }
                        Some((ControlId::ExportConfig, _)) => {
                            st.ui.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ExportConfig {
                                toml: st.ui.config.to_toml_string(),
                            });
                        }
                        Some((ControlId::ImportConfig, _)) => {
                            st.ui.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ImportConfig);
                        }
                        Some((ControlId::ExportLog, _)) => {
                            st.ui.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ExportLog {
                                config: Box::new(st.ui.config.clone()),
                            });
                        }
                        Some((ControlId::Input(inp), rect)) => {
                            st.ui.open_dropdown = None;
                            st.ui.focused_input = Some(inp);
                            st.syncing_edit = true;
                            hide_edit = None;
                            let val = input_field_mut(&mut st.ui.config, inp).clone();
                            let mask = inp == InputId::AiOcrApiKey && !st.ui.show_ai_api_key;
                            open_edit = Some((st.inline_edit, val, rect, st.ui.scale, mask));
                        }
                        Some((ControlId::RecordHotkey(target), _)) => {
                            st.ui.open_dropdown = None;
                            if st.ui.recording_hotkey == Some(target) {
                                st.ui.recording_hotkey = None;
                                st.ui.saved_notice = None;
                            } else {
                                st.ui.recording_hotkey = Some(target);
                                set_notice(
                                    st,
                                    NoticeKind::Success,
                                    tr!("请按下新的全局快捷键（Esc 取消）", "Press the new global shortcut (Esc to cancel)"),
                                    false,
                                );
                            }
                        }
                        Some((ControlId::AddCaptureHotkey, _)) => {
                            st.ui.open_dropdown = None;
                            if st.ui.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra) {
                                st.ui.recording_hotkey = None;
                                st.ui.saved_notice = None;
                            } else if st.ui.config.hotkey_capture_extra.len()
                                < MAX_EXTRA_CAPTURE_HOTKEYS
                            {
                                st.ui.recording_hotkey = Some(HotkeyTarget::NewCaptureExtra);
                                set_notice(
                                    st,
                                    NoticeKind::Success,
                                    tr!("请按下要添加的全局截图快捷键（Esc 取消）", "Press the capture shortcut to add (Esc to cancel)"),
                                    false,
                                );
                            }
                        }
                        Some((ControlId::RemoveCaptureHotkey(idx), _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.recording_hotkey = None;
                            if idx < st.ui.config.hotkey_capture_extra.len() {
                                st.ui.config.hotkey_capture_extra.remove(idx);
                                persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                            }
                        }
                        Some((ControlId::ResetHotkey(target), _)) => {
                            st.ui.open_dropdown = None;
                            st.ui.recording_hotkey = None;
                            match target {
                                HotkeyTarget::Capture => {
                                    if !st.ui.config.hotkey_capture.is_empty() {
                                        st.ui.config.hotkey_capture.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::QuickCopy => {
                                    if !st.ui.config.hotkey_quick_copy.is_empty() {
                                        st.ui.config.hotkey_quick_copy.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::Pin => {
                                    if !st.ui.config.hotkey_pin.is_empty() {
                                        st.ui.config.hotkey_pin.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::TogglePins => {
                                    if !st.ui.config.hotkey_toggle_pins.is_empty() {
                                        st.ui.config.hotkey_toggle_pins.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::ScreenDraw => {
                                    if !st.ui.config.hotkey_screen_draw.is_empty() {
                                        st.ui.config.hotkey_screen_draw.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::CaptureExtra(idx) => {
                                    if idx < st.ui.config.hotkey_capture_extra.len() {
                                        st.ui.config.hotkey_capture_extra.remove(idx);
                                        persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                                    }
                                }
                                HotkeyTarget::NewCaptureExtra => {}
                            }
                        }
                        Some((ControlId::BrowseDataDir, _)) => {
                            st.ui.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::BrowseDataDir {
                                initial: Some(AppConfig::app_data_dir()),
                            });
                        }
                        Some((ControlId::ResetDataDir, _)) => {
                            st.ui.open_dropdown = None;
                            if AppConfig::is_custom_data_dir() {
                                modal_action = Some(ModalDialogAction::ResetDataDir);
                            }
                        }
                        Some((ControlId::CheckUpdate, _)) => {
                            st.ui.open_dropdown = None;
                            start_check_or_install_update(hwnd, st);
                        }
                        Some((ControlId::OpenConfigDir, _)) => {
                            st.ui.open_dropdown = None;
                            let dir = AppConfig::app_data_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = Command::new("explorer").arg(dir).spawn();
                        }
                        Some((ControlId::OpenSaveDir, _)) => {
                            st.ui.open_dropdown = None;
                            let dir = PathBuf::from(&st.ui.config.save_dir);
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = Command::new("explorer").arg(dir).spawn();
                        }
                        Some((ControlId::OpenRepository, _)) => {
                            st.ui.open_dropdown = None;
                            let _ = Command::new("explorer")
                                .arg("https://github.com/davidkane0526/Din")
                                .spawn();
                        }
                        Some((ControlId::AutoDetectLocalOcr, _)) => {
                            st.ui.open_dropdown = None;
                            let detected = detect_local_ocr_paths();
                            let mut found_any = false;
                            if let Some(p) = detected.bridge_exe {
                                st.ui.config.local_ocr_bridge = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if let Some(p) = detected.ocr_exe_path {
                                st.ui.config.local_ocr_exe = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if let Some(p) = detected.runtime_dir {
                                st.ui.config.local_ocr_dir = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if found_any {
                                persist_config(st, tr!("已自动填充检测路径", "Detected paths filled in"), false);
                            } else {
                                set_notice(st, NoticeKind::Warning, tr!("未检测到本地组件", "No local components found"), true);
                            }
                        }
                        Some((ControlId::TestAiOcr, _)) => {
                            st.ui.open_dropdown = None;
                            let ocr_cfg = crate::ocr_config::ocr_config(&st.ui.config);
                            let engine = AiVisionOcrEngine::new(ocr_cfg.ai_vision);
                            if !st.ui.ai_testing && din_ocr::OcrEngine::is_available(&engine) {
                                st.ui.ai_testing = true;
                                st.ui.ai_test_status = None;
                                let hwnd_raw = hwnd.0 as isize;
                                std::thread::spawn(move || {
                                    let res = engine.test_connection().map_err(|e| e.to_string());
                                    let payload = Box::into_raw(Box::new(res));
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_AI_TEST_DONE,
                                            WPARAM(0),
                                            LPARAM(payload as isize),
                                        );
                                    }
                                });
                            }
                        }
                        Some((ControlId::ResetDefaults, _)) => {
                            st.ui.open_dropdown = None;
                            if st.ui.confirm_reset {
                                clear_reset_confirm(st);
                                st.ui.config = AppConfig::default();
                                st.ui.config.apply_language();
                                st.ui.ai_test_status = None;
                                sync_settings_material(st);
                                persist_config(st, tr!("已恢复全部默认设置", "All settings restored to defaults"), true);
                            } else {
                                st.ui.confirm_reset = true;
                                let _ = SetTimer(
                                    hwnd,
                                    TIMER_RESET_CONFIRM,
                                    RESET_CONFIRM_DURATION_MS,
                                    None,
                                );
                                set_notice(
                                    st,
                                    NoticeKind::Warning,
                                    tr!("请再次点击左下角按钮确认恢复默认", "Click the button again to restore the defaults"),
                                    true,
                                );
                            }
                        }
                        None => {
                            st.ui.open_dropdown = None;
                            st.ui.search_focused = false;
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            if start_sb_capture {
                SetCapture(hwnd);
            }
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            if let Some(action) = modal_action {
                run_modal_dialog(hwnd, action);
            }
            if let Some((ed, val, rect, scale, mask)) = open_edit {
                let pad_x = (10.0 * scale).round() as i32;
                let edit_h = (20.0 * scale).round() as i32;
                let edit_y = rect.y + ((rect.height as i32 - edit_h) / 2).max(2);
                SendMessageW(
                    ed,
                    EM_SETPASSWORDCHAR,
                    WPARAM(if mask { 0x2022 } else { 0 }),
                    LPARAM(0),
                );
                let _ = SetWindowTextW(ed, &HSTRING::from(val));
                crate::glass_host::move_child(
                    ed,
                    rect.x + pad_x,
                    edit_y,
                    (rect.width as i32 - pad_x * 2).max(20),
                    edit_h,
                );
                let _ = ShowWindow(ed, SW_SHOW);
                let _ = SetFocus(ed);
                SendMessageW(ed, EM_SETSEL, WPARAM(0), LPARAM(-1));
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.syncing_edit = false;
                    }
                });
            }
            LRESULT(0)
        }
        WM_CHAR => {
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
                            Some(c)
                                if !c.is_control() && st.ui.search_query.chars().count() < 32 =>
                            {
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
        WM_KEYDOWN | WM_SYSKEYDOWN => {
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
        // Windows 下 PrintScreen (VK_SNAPSHOT) 仅触发 WM_KEYUP / WM_SYSKEYUP，不会触发 WM_KEYDOWN。
        WM_KEYUP | WM_SYSKEYUP if wparam.0 as u16 == VK_SNAPSHOT.0 => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let handled = SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.ui.recording_hotkey.is_some())
            }) && handle_settings_key(hwnd, VK_SNAPSHOT.0, ctrl, alt, shift);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_UPDATE);
            let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
            let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
            let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
            let handles = SETTINGS_WIN.with(|slot| {
                slot.borrow_mut()
                    .take()
                    .map(|st| (st.inline_edit_font, st.edit_bg_brush))
            });
            if let Some((f, b)) = handles {
                let _ = DeleteObject(f);
                if !b.is_invalid() {
                    let _ = DeleteObject(b);
                }
            }
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_settings_key(hwnd: HWND, vk: u16, ctrl: bool, alt: bool, shift: bool) -> bool {
    let mut handled = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if let Some(target) = st.ui.recording_hotkey {
                handled = true;
                if vk == VK_ESCAPE.0 {
                    st.ui.recording_hotkey = None;
                    st.ui.saved_notice = None;
                } else if let Some(formatted) = format_hotkey(ctrl, alt, shift, vk) {
                    if is_hotkey_taken(&st.ui.config, &formatted, target) {
                        set_notice(
                            st,
                            NoticeKind::Warning,
                            trf!("{formatted} 已被其他全局快捷键使用，请换一个组合", "{formatted} is already used by another global shortcut. Try a different one."),
                            true,
                        );
                    } else {
                        st.ui.assign_hotkey(target, formatted);
                        st.ui.recording_hotkey = None;
                        persist_config(st, tr!("全局快捷键已生效", "Global shortcut is active"), false);
                    }
                } else if !matches!(vk as u32, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                    set_notice(
                        st,
                        NoticeKind::Warning,
                        tr!("字母/数字键需搭配 Ctrl / Alt / Shift 组合使用（单键支持 ~ / F1~F24 / PrintScreen / 小键盘）", "Letters and digits need Ctrl, Alt or Shift (~, F1–F24, PrintScreen and numpad keys work alone)"),
                        false,
                    );
                }
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if vk == VK_ESCAPE.0 {
                handled = true;
                st.ui.open_dropdown = None;
                if st.ui.search_focused || !st.ui.search_query.is_empty() {
                    st.ui.search_query.clear();
                    st.ui.search_focused = false;
                    st.ui.scroll_y = 0;
                }
                clear_reset_confirm(st);
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
        }
    });
    handled
}

unsafe fn poll_update_events(hwnd: HWND) -> LRESULT {
    let mut installed = false;
    let mut state_changed = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            let mut finished = false;
            if let Some(rx) = &st.update_events {
                for event in rx.try_iter() {
                    match event {
                        UpdateEvent::Checked(res) => {
                            finished = true;
                            state_changed = true;
                            st.ui.update_checking = false;
                            st.ui.update_available = None;
                            st.ui.update_status = Some(match res {
                                UpdateCheckResult::UpToDate { current } => (
                                    true,
                                    trf!(
                                        "✓ 当前已是最新版本 (v{current})",
                                        "✓ You have the latest version (v{current})"
                                    ),
                                    None,
                                ),
                                UpdateCheckResult::UpdateAvailable {
                                    current,
                                    latest,
                                    url,
                                } => {
                                    st.ui.update_available = Some(latest.clone());
                                    (
                                        true,
                                        trf!(
                                            "发现新版本 {latest}（当前 v{current}）",
                                            "{latest} is available (you have v{current})"
                                        ),
                                        Some(url),
                                    )
                                }
                                UpdateCheckResult::NoReleasePublished { current } => (
                                    true,
                                    trf!(
                                        "暂未发布线上 Release（当前 v{current}）",
                                        "No release has been published yet (you have v{current})"
                                    ),
                                    None,
                                ),
                                UpdateCheckResult::Failed(err) => (false, format!("✗ {err}"), None),
                            });
                        }
                        UpdateEvent::AutoInstalling { latest, url } => {
                            state_changed = true;
                            st.ui.update_checking = false;
                            st.ui.update_installing = true;
                            st.ui.download_progress = None;
                            st.ui.update_status = Some((
                                true,
                                trf!("正在更新至 {latest}", "Updating to {latest}"),
                                Some(url),
                            ));
                            st.ui.update_available = Some(latest);
                        }
                        UpdateEvent::Progress(p) => st.ui.download_progress = Some(p),
                        UpdateEvent::Installed(Ok(())) => {
                            installed = true;
                            finished = true;
                        }
                        UpdateEvent::Installed(Err(err)) => {
                            st.ui.update_status = Some((
                                false,
                                trf!("更新失败：{err}", "Update failed: {err}"),
                                None,
                            ));
                            finished = true;
                        }
                    }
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

/// 在释放 `SETTINGS_WIN` 借用后执行模态系统文件/目录对话框，彻底规避嵌套消息循环重入 panic。
fn run_modal_dialog(hwnd: HWND, action: ModalDialogAction) {
    match action {
        ModalDialogAction::BrowseFolder {
            field,
            title,
            initial,
        } => {
            let Some(chosen) = pick_folder_dialog(hwnd, title, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.ui.config, field) = path_str;
                    persist_config(st, tr!("目录路径已更新", "Folder updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseFile {
            field,
            title,
            filter,
            initial,
        } => {
            let Some(chosen) = pick_file_dialog(hwnd, title, filter, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.ui.config, field) = path_str;
                    persist_config(st, tr!("文件路径已更新", "File path updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseDataDir { initial } => {
            let Some(chosen) = pick_folder_dialog(
                hwnd,
                tr!(
                    "选择程序配置与数据目录（存放配置、截图历史与日志）",
                    "Choose the config and data folder (config, screenshot history and logs)"
                ),
                initial.as_deref(),
            ) else {
                return;
            };
            switch_data_dir(hwnd, Some(chosen.as_path()));
        }
        ModalDialogAction::ResetDataDir => {
            switch_data_dir(hwnd, None);
        }
        ModalDialogAction::ExportConfig { toml } => {
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出配置文件", "Export config file"),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                "toml",
                "Din_config.toml",
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let write_res = std::fs::write(&dest, toml);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("配置文件已导出", "Config exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出失败：{err}", "Export failed: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ImportConfig => {
            let Some(src) = pick_file_dialog(
                hwnd,
                tr!(
                    "选择要导入的 Din 配置文件",
                    "Choose a Din config file to import"
                ),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let read_res = std::fs::read_to_string(&src);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match read_res {
                        Ok(content) => {
                            st.ui.config = AppConfig::from_toml_str_with_language(
                                &content,
                                &st.ui.config.language,
                            );
                            st.ui.config.apply_language();
                            st.ui.ai_test_status = None;
                            sync_settings_material(st);
                            persist_config(
                                st,
                                tr!("配置文件已导入并生效", "Config imported and applied"),
                                true,
                            );
                        }
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("读取失败：{err}", "Couldn't read the file: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ExportLog { config } => {
            let default_name = crate::logging::default_export_log_filename();
            let initial_dir = crate::logging::default_export_log_dir();
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出诊断日志", "Export diagnostic log"),
                tr!(
                    "日志文件 (*.log)\0*.log\0文本文件 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0\0",
                    "Log files (*.log)\0*.log\0Text files (*.txt)\0*.txt\0All files (*.*)\0*.*\0\0"
                ),
                "log",
                &default_name,
                Some(&initial_dir),
            ) else {
                return;
            };
            let report = crate::logging::build_diagnostic_log(&config);
            let write_res = std::fs::write(&dest, report);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("诊断日志已导出", "Diagnostic log exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出日志失败：{err}", "Couldn't export the log: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
    }
}

fn switch_data_dir(hwnd: HWND, target: Option<&std::path::Path>) {
    let current = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|st| st.ui.config.clone()));
    let Some(current) = current else {
        return;
    };
    let result = AppConfig::change_data_dir(&current, target);
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            match result {
                Ok(DataDirSwitchOutcome::Unchanged) => {
                    set_notice(
                        st,
                        NoticeKind::Success,
                        tr!("当前已使用该配置目录", "Already using this folder"),
                        true,
                    );
                }
                Ok(DataDirSwitchOutcome::Migrated(loaded)) => {
                    st.ui.config = loaded;
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.ui.config.clone());
                    st.ui.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已迁移配置、截图历史与日志到新目录",
                                "Config, history and logs moved to the new folder"
                            ),
                            true,
                        );
                    }
                }
                Ok(DataDirSwitchOutcome::SwitchedExisting(loaded)) => {
                    st.ui.config = loaded;
                    st.ui.config.apply_language();
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.ui.config.clone());
                    st.ui.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已切换至目标目录中的已有配置",
                                "Switched to the config already in that folder"
                            ),
                            true,
                        );
                    }
                }
                Err(err) => {
                    set_notice(st, NoticeKind::Warning, err, true);
                }
            }
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
}

/// 应用一次选择并保存；材质要先同步到窗口，提示文字才对得上当前主题。
fn apply_dropdown_choice(st: &mut SettingsState, dd_id: DropdownId, idx: usize) {
    let Some(effect) = st.ui.apply_choice(dd_id, idx) else {
        return;
    };
    if effect.sync_material {
        sync_settings_material(st);
    }
    persist_config(st, effect.notice.text(), false);
}

/// 只在「文字识别」页探测，探测要访问磁盘。
fn ocr_engine_status(ui: &SettingsModel) -> OcrEngineStatus {
    if ui.tab != SettingsTab::Ocr {
        return OcrEngineStatus::default();
    }
    let ocr_cfg = crate::ocr_config::ocr_config(&ui.config);
    OcrEngineStatus {
        ready: create_engine(&ocr_cfg).is_available(),
        native_direct: ui.config.ocr_engine == "local"
            && ui.config.local_ocr_bridge.trim().is_empty()
            && din_ocr::LocalOcrEngine::new(ocr_cfg.local.clone())
                .native_launch_spec()
                .is_some(),
    }
}

fn render_settings(st: &mut SettingsState, hdc: HDC) {
    let (w, h) = (st.ui.width, st.ui.height);
    if w <= 0 || h <= 0 {
        return;
    }
    st.bgra.resize((w as usize) * (h as usize) * 4, 0);
    let translucent = st.material.is_translucent();
    let (material_status, material_ok) = st.material.status_brief();
    let env = RenderEnv {
        translucent,
        material_status: &material_status,
        material_ok,
        ocr: ocr_engine_status(&st.ui),
    };
    let texts = st.ui.render_content(&mut st.bgra, &env);
    let has_cached_update = cached_available_update().is_some();
    let mut overlay_hits = Vec::new();
    blit_surface_with_overlay_mode(
        hdc,
        w,
        h,
        &st.bgra,
        &st.fonts,
        &texts,
        translucent,
        |surface, texts| {
            overlay_hits = st
                .ui
                .render_overlay(translucent, has_cached_update, surface, texts);
        },
    );
    st.ui.hits.extend(overlay_hits);
}

fn read_edit_text(hwnd: HWND) -> String {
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

fn apply_edit_text(st: &mut SettingsState, inp: InputId) {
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
unsafe extern "system" fn inline_edit_proc(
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
