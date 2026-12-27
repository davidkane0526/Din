#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// 当前界面语言的宽字符串字面量，供 `AppendMenuW`、窗口标题等 Win32 接口直接使用。
macro_rules! trw {
    ($zh:literal, $en:literal $(,)?) => {
        if din_core::is_english() {
            windows::core::w!($en)
        } else {
            windows::core::w!($zh)
        }
    };
}

mod admin_autostart;
mod controller;
mod countdown;
mod first_frame;
mod floating_ui;
mod glass_host;
mod history_ui;
mod host;
mod image_editor;
mod logging;
mod material_host;
mod memory;
mod messages;
#[cfg(test)]
mod native_ocr_test;
mod ocr_config;
mod overlay;
mod overlay_panels;
mod pin;
mod record_result;
mod record_ui;
mod screen_draw;
mod settings_ui;
mod sha256;
#[cfg(feature = "ui-snapshots")]
mod snapshot_script;
mod stitch_ui;
mod toast;
mod translate_ui;
mod tray_menu;
#[cfg(feature = "ui-snapshots")]
mod ui_snapshot;
/// 正式版不带界面截图功能，各处调用在编译时就消失。
#[cfg(not(feature = "ui-snapshots"))]
mod ui_snapshot {
    use windows::Win32::Foundation::HWND;

    pub const fn enabled() -> bool {
        false
    }

    pub fn dump(_: HWND, _: i32, _: i32, _: &[u8], _: bool) {}
}
mod updater;

use self::controller::AppController;
use self::messages::controller_wnd_proc;
use crate::config::AppConfig;
use crate::history::HistoryStore;
use din_core::tr;
use din_core::Tray;
use din_platform::{
    enable_per_monitor_v2, has_elevated_handoff_arg, is_elevated, relaunch_as_admin,
    should_request_admin_on_startup, PlatformError, SingleInstance, TrayIcon, WindowHotkeys,
};
use din_ui_core::hotkeys::Hotkeys;
use din_ui_core::{
    canvas, color_picker, config, history, render, session, size_editor, text, theme,
};
use std::cell::{Cell, RefCell};
use tracing::{error, info, warn};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, EnumThreadWindows, GetClassNameW,
    GetMessageW, IsWindowVisible, KillTimer, RegisterClassW, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, GWLP_USERDATA, MSG, SW_HIDE, WM_USER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

const TIMER_IDLE_MAINTENANCE: usize = 0x4101;
const IDLE_MAINTENANCE_MS: u32 = 60_000;
const TIMER_BG_UPDATE_CHECK: usize = 0x4102;
const BG_UPDATE_CHECK_DELAY_MS: u32 = 6_000;
/// 切换更新通道后稍等再检查，来回切换时只查最后一次。
const CHANNEL_CHECK_DELAY_MS: u32 = 800;
const TIMER_MATERIAL_PREWARM: usize = 0x4103;
/// 托盘图标没放上去时，隔一会儿再试。
const TIMER_TRAY_RETRY: usize = 0x4104;

/// 启动后稍等托盘就绪再预热材质管线，避免和冷启动抢资源，
/// 又赶在用户第一次打开右键菜单/设置中心之前完成首次合成初始化。
const MATERIAL_PREWARM_DELAY_MS: u32 = 1_200;
const WM_BG_UPDATE_DONE: u32 = WM_USER + 140;
const WM_OPEN_UPDATE_SETTINGS: u32 = WM_USER + 141;
const WM_LANGUAGE_CHANGED: u32 = WM_USER + 144;

fn main() {
    // 界面核心不直接访问系统，需要的查询在这里接上；必须早于读取主题和绘制文字。
    din_ui_core::host::install(&host::WindowsHost);
    #[cfg(feature = "ui-snapshots")]
    if ui_snapshot::enabled() {
        text::set_text_audit(ui_snapshot::check_text_fit);
    }

    logging::init_logging();
    enable_per_monitor_v2();

    let mut startup_config = AppConfig::load();
    startup_config.apply_language();

    // 提权辅助模式（创建/删除管理员开机自启动任务）：做完即退出，
    // 不抢单实例锁、不进托盘，避免和正在运行的 Din 互相干扰。
    if let Some(code) = admin_autostart::run_helper_if_requested() {
        std::process::exit(code);
    }

    // 提权重启交接时旧进程可能还没退出，等待其释放单实例锁再接管。
    let handoff = has_elevated_handoff_arg();
    let instance_result = if handoff {
        SingleInstance::acquire_with_retry(std::time::Duration::from_secs(5))
    } else {
        SingleInstance::acquire()
    };
    let instance = match instance_result {
        Ok(lock) => lock,
        Err(PlatformError::AlreadyRunning) => {
            warn!("Din is already running");
            return;
        }
        Err(err) => {
            error!("single-instance lock failed: {err}");
            return;
        }
    };

    // 「启动时以管理员身份运行」：未提权时请求一次 UAC 并交接给管理员新进程；
    // 用户取消或请求失败则继续以普通权限运行，不循环弹窗。
    if !ui_snapshot::enabled()
        && should_request_admin_on_startup(startup_config.run_as_admin, is_elevated(), handoff)
    {
        // 接下来由提权后的新进程接管，本进程会退出；先报到，免得更新脚本以为新版打不开。
        updater::report_started();
        match relaunch_as_admin() {
            Ok(true) => {
                info!("relaunched as administrator, exiting unelevated instance");
                return;
            }
            Ok(false) => {
                warn!("administrator authorization cancelled, continuing unelevated");
            }
            Err(err) => {
                warn!("failed to relaunch as administrator: {err}");
            }
        }
    }
    // 管理员开机自启动任务按当前 exe 路径自愈（Din 被移动后自动修正指向）。
    if startup_config.admin_auto_start && is_elevated() && !ui_snapshot::enabled() {
        din_core::background(|| {
            if let Err(err) = admin_autostart::install_task() {
                warn!("failed to refresh admin autostart task: {err}");
            }
        });
    }

    // 后台找一次本机微信 OCR，首次识别和设置页状态都不用再等扫描。
    din_ocr::prewarm_local_ocr_detection();
    if let Err(err) = run_app() {
        error!("fatal error: {err}");
    }
    // 贴图存档、刚复制的历史和自动保存可能还在后台写。
    din_ui_core::archive::wait_idle();
    // 主线程的线程局部变量要到进程关闭阶段才析构，此时再释放材质会话或 Direct2D 工厂
    // 会让进程崩溃（0xc0000005 / 0x87a），所以必须在这里提前释放。
    din_platform::detach_thread_sessions();
    din_ui_core::release_caches();
    drop(instance);
    din_platform::exit_now();
}

/// 换版本后让资源管理器重新读一次图标：任务栏和固定的快捷方式会缓存旧的 exe 图标，
/// 不刷新就会一直显示上一版的图标。每个版本只做一次。
fn refresh_shell_icon_cache_once() {
    let marker = AppConfig::app_data_dir().join("icon_cache_version");
    let current = env!("CARGO_PKG_VERSION");
    if std::fs::read_to_string(&marker).ok().as_deref() == Some(current) {
        return;
    }
    din_core::background(move || {
        unsafe {
            windows::Win32::UI::Shell::SHChangeNotify(
                windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED,
                windows::Win32::UI::Shell::SHCNF_IDLIST,
                None,
                None,
            );
        }
        let _ = std::fs::write(&marker, current);
    });
}

fn run_app() -> Result<(), PlatformError> {
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let class_name = w!("Din.ControllerWindow");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(controller_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            w!("Din"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )?
    };

    // 控制窗口一直在，拿它当剪贴板所有者，剪贴板管理器才认得出内容来自 Din。
    din_platform::set_clipboard_owner(hwnd);

    let mut config = AppConfig::load();
    config.apply_language();
    refresh_shell_icon_cache_once();
    material_host::set_active_config(config.material_config());
    pin::apply_pin_preferences(
        &config.pin_card_style,
        &config.pin_glow_color,
        config.pin_glow_thickness,
        config.pin_glow_brightness,
        &config.pin_glow_display,
        &config.pin_double_click,
        config.pin_default_topmost,
    );
    pin::set_restore_enabled(config.restore_pins && !ui_snapshot::enabled());
    let mut hotkeys = Hotkeys::new(WindowHotkeys(hwnd));
    hotkeys.rebind(&config);
    let tray = TrayIcon::create(hwnd, &hotkeys.tray_tooltip(None))?;

    info!(hotkey = %hotkeys.capture_summary(), "Din ready in system tray");

    let auto_check_update = config.auto_check_update;
    let show_floating_dock = config.show_floating_dock;
    let floating_dock_layout = config.floating_dock_layout.clone();
    let controller = Box::new(RefCell::new(AppController {
        hwnd,
        tray,
        tray_attempts: Cell::new(0),
        hotkeys,
        overlay: None,
        overlay_quick_copy: false,
        editing_pin: None,
        config,
        history_dir: HistoryStore::default_dir(),
    }));
    pin::set_controller_hwnd(hwnd);
    record_ui::set_controller_hwnd(hwnd);
    settings_ui::set_controller_hwnd(hwnd);
    screen_draw::set_controller_hwnd(hwnd);
    let controller_ptr = Box::into_raw(controller);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, controller_ptr as isize);
        SetTimer(hwnd, TIMER_IDLE_MAINTENANCE, IDLE_MAINTENANCE_MS, None);
        if !ui_snapshot::enabled() {
            SetTimer(
                hwnd,
                TIMER_MATERIAL_PREWARM,
                MATERIAL_PREWARM_DELAY_MS,
                None,
            );
        }
        if auto_check_update && !ui_snapshot::enabled() {
            SetTimer(hwnd, TIMER_BG_UPDATE_CHECK, BG_UPDATE_CHECK_DELAY_MS, None);
        }
    }
    #[cfg(feature = "ui-snapshots")]
    if ui_snapshot::enabled() {
        snapshot_script::start(hwnd);
    }
    // 开机自启时任务栏可能还没准备好，放不上去就稍后再试，不影响快捷键。
    unsafe { &*controller_ptr }.borrow().show_tray_icon();
    if !unsafe { &*controller_ptr }.borrow().tray.notify(
        tr!("Din 已启动", "Din is running"),
        tr!(
            "Din 正在系统托盘运行。",
            "Din is running in the system tray."
        ),
    ) {
        warn!("failed to send Din startup notification");
    }
    pin::restore_pins();
    screen_draw::set_dock_orientation_str(&floating_dock_layout);
    if show_floating_dock {
        screen_draw::show_floating_dock();
    }
    // 启动完成后立即修剪初始工作集，压低常驻内存基线。
    din_platform::trim_working_set();

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        pin::save_open_pins();
        let _ = KillTimer(hwnd, TIMER_IDLE_MAINTENANCE);
        let _ = KillTimer(hwnd, TIMER_BG_UPDATE_CHECK);
        let _ = KillTimer(hwnd, TIMER_MATERIAL_PREWARM);
        let _ = KillTimer(hwnd, TIMER_TRAY_RETRY);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(controller_ptr));
        close_remaining_windows();
    }

    Ok(())
}

/// 退出前收起并销毁还开着的窗口。
///
/// 接下来就要解除材质会话，窗口若还在屏幕上，会失去背景、变成透明的，一直留到进程结束；
/// 更新完成时设置窗口总是开着，看得最清楚。先全部隐藏再逐个销毁，也让各窗口按正常流程释放
/// 自己的资源，不用拖到线程局部变量析构。
unsafe fn close_remaining_windows() {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        (*(lparam.0 as *mut Vec<HWND>)).push(hwnd);
        BOOL(1)
    }

    let mut windows: Vec<HWND> = Vec::new();
    let _ = EnumThreadWindows(
        GetCurrentThreadId(),
        Some(collect),
        LPARAM(&mut windows as *mut Vec<HWND> as isize),
    );
    // 材质引擎的背景窗口也在其中，一起隐藏才不会先后消失。
    for &hwnd in &windows {
        if IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    for hwnd in windows {
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        // 只销毁 Din 自己的窗口；背景窗口、输入法窗口由各自的主人处理。
        // 贴图销毁时会压缩存进"恢复上次关闭的贴图"，退出时用不上，隐藏就够了。
        if class.starts_with("Din.") && class != "Din.PinWindow" {
            let _ = DestroyWindow(hwnd);
        }
    }
}
