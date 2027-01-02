//! 界面快照脚本：仅在设置了 `DIN_UI_SNAPSHOT_DIR` 时运行（CI 视觉核对用）。
//!
//! 主控窗口每隔 [`STEP_MS`] 执行一步：先用中文在浅色、深色主题下依次打开各个界面，
//! 再用英文走一遍浅色（文字排版与深浅无关），英文场景名带 `en_` 前缀；
//! 每个界面上屏的画面由 [`crate::ui_snapshot`] 自动存成 PNG，最后退出程序。

use std::cell::Cell;
use std::cell::RefCell;

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_core::{TrayMenuState, CMD_SETTINGS};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    EndMenu, EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    KillTimer, PostMessageW, PostQuitMessage, SetCursorPos, SetTimer, WM_CLOSE, WM_COMMAND,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP,
};

use crate::canvas::ToolKind;
use crate::session::{CaptureSession, Keep, SliderTarget, StylePopover, StyleWidget, ToolbarMenu};
use crate::ui_snapshot::set_scene;
use crate::AppController;

pub const TIMER_UI_SNAPSHOT: usize = 0x41F0;
const STEP_MS: u32 = 1_200;

thread_local! {
    static STEP: Cell<usize> = const { Cell::new(0) };
}

pub fn start(hwnd: HWND) {
    unsafe {
        SetTimer(hwnd, TIMER_UI_SNAPSHOT, 2_500, None);
    }
}

#[derive(Clone, Copy)]
enum Step {
    Lang(&'static str),
    Theme(&'static str),
    OpenSettings,
    TrayMenuQuiet,
    TrayInvokeSettings,
    ScreenGrab(&'static str),
    /// 深浅两套材质都切到同一种，用来核对每种材质下的标题栏。
    Material(&'static str),
    TitleBarGrab(&'static str),
    SettingsTab(usize, i32),
    SettingsDropdown(usize),
    SettingsUpdate(Option<u64>),
    /// 换成参数最多的材质与样式，核对平时折叠起来的滑杆。
    SettingsMaterialExtra,
    SettingsOcr(&'static str, i32),
    TranslatePanes,
    /// Aero 下的识别翻译窗口：输入框由系统画，要抓真实屏幕才看得出文字清不清楚。
    TranslateAero,
    TranslateAeroGrab,
    CloseSettings,
    TrayMenu,
    Toast,
    Pill,
    Tooltip,
    Countdown,
    Dock,
    DockMenu,
    CloseMenu,
    DockExpanded,
    HideDock,
    History,
    Translate,
    RecordResult,
    Editor,
    Pin,
    Capture,
    CaptureDrag,
    CaptureTool(ToolKind, StylePopover),
    CaptureMenu(ToolbarMenu),
    CapturePicker,
    /// 认出画面里的物体，和描边工具：贴图、截图、滚轮找物体和换层、点选、换成矩形、描边、只留物体。
    CaptureSmart(u8),
    RecordBar,
    RecordPopup(usize),
    StitchBar,
    StitchPopup,
    PinMenu,
    PinMenuGrab,
    SettingsSearch(&'static str),
    /// 设置、历史、翻译窗口都开着时切换语言，核对已打开的窗口当场换语言。
    LiveSwitch(&'static str),
    Escape,
    CloseAll,
    Quit,
}

fn steps() -> Vec<Step> {
    let mut v = vec![Step::Lang("zh")];
    for (lang, theme) in [("zh", "light"), ("zh", "dark"), ("en", "light")] {
        let english = lang == "en";
        v.push(Step::Lang(lang));
        v.push(Step::Theme(theme));
        if theme == "light" && !english {
            // 第一次打开走真实路径：托盘菜单 → 点「设置」，再抓真实屏幕核对窗口确实出现在最前面。
            v.push(Step::TrayMenuQuiet);
            v.push(Step::TrayInvokeSettings);
            v.push(Step::ScreenGrab("light_first_open"));
        } else {
            v.push(Step::OpenSettings);
        }
        for tab in 0..crate::settings_ui::debug_tab_count() {
            v.push(Step::SettingsTab(tab, 0));
            v.push(Step::SettingsTab(tab, 640));
        }
        v.push(Step::SettingsUpdate(None));
        v.push(Step::SettingsUpdate(Some(43)));
        // 历史条数和背景材质两个下拉框要同时露出来。
        v.push(Step::SettingsTab(0, 700));
        v.push(Step::SettingsDropdown(0));
        v.push(Step::SettingsDropdown(1));
        if theme == "light" {
            v.push(Step::SettingsTab(0, 1_240));
            v.push(Step::SettingsMaterialExtra);
            v.push(Step::SettingsOcr("ai", 0));
            v.push(Step::SettingsOcr("ai", 640));
            v.push(Step::SettingsOcr("pp_ocr", 0));
            v.push(Step::SettingsOcr("windows", 0));
        }
        v.push(Step::CloseSettings);
        v.push(Step::TrayMenu);
        v.push(Step::CloseAll);
        v.push(Step::Toast);
        v.push(Step::Pill);
        v.push(Step::Tooltip);
        v.push(Step::Countdown);
        v.push(Step::CloseAll);
        v.push(Step::Dock);
        v.push(Step::DockMenu);
        v.push(Step::CloseMenu);
        v.push(Step::DockExpanded);
        v.push(Step::HideDock);
        v.push(Step::History);
        v.push(Step::CloseAll);
        v.push(Step::Translate);
        v.push(Step::TranslatePanes);
        v.push(Step::CloseAll);
        v.push(Step::RecordResult);
        v.push(Step::CloseAll);
        v.push(Step::Editor);
        v.push(Step::CloseAll);
        v.push(Step::Pin);
        v.push(Step::CloseAll);
        v.push(Step::Capture);
        v.push(Step::CaptureDrag);
        if theme == "light" {
            v.extend(capture_tool_steps());
            // 选中工具后第一下 Esc 只是退出工具。
            v.push(Step::Escape);
        }
        v.push(Step::Escape);
        v.push(Step::Escape);
        v.push(Step::CloseAll);
        if theme == "light" {
            v.extend((0..12).map(Step::CaptureSmart));
            v.extend([Step::Escape; 4]);
            v.push(Step::CloseAll);
            v.push(Step::RecordBar);
            v.extend((0..4).map(Step::RecordPopup));
            v.push(Step::CloseAll);
            v.push(Step::StitchBar);
            v.push(Step::StitchPopup);
            v.push(Step::CloseAll);
            v.push(Step::Pin);
            v.push(Step::PinMenu);
            v.push(Step::PinMenuGrab);
            v.push(Step::CloseAll);
        }
        if english {
            v.push(Step::OpenSettings);
            v.push(Step::SettingsSearch("language"));
            v.push(Step::SettingsSearch(""));
            v.push(Step::History);
            v.push(Step::Translate);
            v.push(Step::LiveSwitch("zh"));
            v.push(Step::LiveSwitch("en"));
            continue;
        }
        // 这几种材质下窗口不是分层窗口，标题栏由 DWM 框架内的客户区自绘，要抓真实屏幕核对。
        for kind in ["mica", "aero", "solid"] {
            v.push(Step::Material(kind));
            v.push(Step::OpenSettings);
            v.push(Step::TitleBarGrab(kind));
            v.push(Step::CloseSettings);
            if kind == "aero" {
                v.push(Step::TranslateAero);
                v.push(Step::TranslatePanes);
                v.push(Step::TranslateAeroGrab);
                v.push(Step::CloseAll);
            }
        }
        v.push(Step::Material("desktop_acrylic"));
    }
    // 开着各种窗口直接退出：退出码应为 0，窗口也不能留在屏幕上变透明。
    v.push(Step::Editor);
    v.push(Step::Pin);
    v.push(Step::RecordResult);
    v.push(Step::Dock);
    v.push(Step::Quit);
    v
}

/// 截图工具栏：每个工具的二级样式条，以及各自带文字的弹层。
fn capture_tool_steps() -> Vec<Step> {
    use StylePopover::Slider;
    vec![
        Step::CaptureTool(ToolKind::Shape, Slider(SliderTarget::CornerRadius)),
        Step::CaptureTool(ToolKind::Text, Slider(SliderTarget::MainSize)),
        Step::CaptureTool(ToolKind::Watermark, Slider(SliderTarget::WatermarkSpacing)),
        Step::CaptureTool(ToolKind::Step, StylePopover::StepFormat),
        Step::CaptureTool(ToolKind::Mosaic, StylePopover::MosaicEffect),
        Step::CaptureTool(ToolKind::Eraser, StylePopover::None),
        Step::CaptureMenu(ToolbarMenu::ShapeGroup),
        Step::CaptureMenu(ToolbarMenu::ArrowGroup),
        Step::CaptureMenu(ToolbarMenu::TextGroup),
        Step::CapturePicker,
    ]
}

/// 一张假的"截图"：浅色窗口 + 标题栏 + 几行色块，给翻译、贴图、编辑器等界面当内容。
fn fake_frame(w: u32, h: u32) -> CapturedFrame {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let (mut r, mut g, mut b) = (246u8, 247u8, 250u8);
            if y < 44 {
                (r, g, b) = (226, 232, 240);
            } else if x < 180 {
                (r, g, b) = (236, 239, 244);
            }
            let row = (y as i32 - 80) / 36;
            let in_row = (y as i32 - 80).rem_euclid(36) < 14;
            if y > 80 && x > 210 && in_row && (x as i32) < 210 + 520 - row * 37 {
                (r, g, b) = (90, 100, 118);
            }
            if x > 210 && x < 470 && y > h.saturating_sub(170) && y < h.saturating_sub(40) {
                (r, g, b) = (70, 130, 230);
            }
            bgra[i] = b;
            bgra[i + 1] = g;
            bgra[i + 2] = r;
            bgra[i + 3] = 255;
        }
    }
    CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(200, 150, w, h),
        bgra,
    }
}

/// 带几行真文字的截图，让识别翻译窗口走到"识别成功"的状态。
fn text_frame() -> CapturedFrame {
    let mut frame = fake_frame(560, 320);
    frame.bgra.fill(255);
    let lines = [
        "Din captures your screen",
        "Pin a screenshot on top",
        "Read text in any picture",
    ];
    for (i, line) in lines.into_iter().enumerate() {
        let Some((mask, w, h)) = crate::text::rasterize_text_mask(line, 30, false, false, false)
        else {
            continue;
        };
        let (x0, y0) = (40, 50 + i * 70);
        for y in 0..h.min(320 - y0) {
            for x in 0..w.min(560 - x0) {
                let o = ((y0 + y) * 560 + x0 + x) * 4;
                frame.bgra[o..o + 3].fill(255 - mask[y * w + x]);
            }
        }
    }
    frame
}

struct DinWindows(Vec<(HWND, String)>);

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = &mut *(lparam.0 as *mut DinWindows);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == GetCurrentProcessId() {
        let mut buf = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut buf);
        out.0
            .push((hwnd, String::from_utf16_lossy(&buf[..n.max(0) as usize])));
    }
    BOOL(1)
}

fn din_windows() -> Vec<(HWND, String)> {
    let mut out = DinWindows(Vec::new());
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut out as *mut DinWindows as isize));
    }
    out.0
}

fn find_window(class: &str) -> Option<HWND> {
    din_windows()
        .into_iter()
        .find(|(h, c)| c == class && unsafe { IsWindowVisible(*h) }.as_bool())
        .map(|(h, _)| h)
}

fn with_session(controller: &RefCell<AppController>, f: impl FnOnce(&mut CaptureSession)) {
    if let Some(overlay) = &controller.borrow().overlay {
        overlay.debug_with_session(f);
    }
}

fn lparam_xy(x: i32, y: i32) -> LPARAM {
    LPARAM((((y as u32 & 0xFFFF) << 16) | (x as u32 & 0xFFFF)) as isize)
}

/// 核对上一步的结果：蓝色块应是 259 × 129，挨着的灰条会带进几个像素。
fn check_smart(s: &CaptureSession, n: u8) {
    let size = |r: PhysicalRect| (r.width as i32, r.height as i32);
    let hovered = s.hovered_snap.map(size);
    let selected = s.selection.map(size);
    let is_block = |r: Option<(i32, i32)>| {
        r.is_some_and(|(w, h)| (w - 259).abs() <= 4 && (h - 129).abs() <= 4)
    };
    let ring = s
        .canvas
        .active_polyline()
        .is_some_and(crate::canvas::is_ring);
    let shaped = s.cut().is_some();
    let (what, ok) = match n {
        3 => ("先选整张贴图", hovered.is_some_and(|(w, _)| w > 500)),
        4 => ("往里滚，认出物体", is_block(hovered) && shaped),
        5 => ("往外滚", hovered.is_some_and(|(w, _)| w > 270)),
        6 => ("再往里", is_block(hovered) && shaped),
        7 => ("点一下，按形状选中", is_block(selected) && shaped),
        8 => ("换成矩形", is_block(selected) && !shaped),
        10 => ("描边工具", shaped && ring),
        _ => {
            // 四周多留了半条线宽。
            let room =
                selected.is_some_and(|(w, h)| (w - h - 130).abs() <= 4 && (255..290).contains(&w));
            let kept = s.keep() == Keep::Object && shaped && ring;
            ("滚轮换成只留物体", kept && room)
        }
    };
    let verdict = if ok { "ok" } else { "fail" };
    let line = format!("{verdict}\t{what}\t{hovered:?}\t{selected:?}");
    crate::ui_snapshot::record_smart(&line);
}

/// 走真实的窗口消息，连同后台识别和回传一起核对。点的是假截图右下角的蓝色块。
fn smart_step(controller: &RefCell<AppController>, n: u8) {
    if n == 0 {
        // 够宽，蓝色块才不会挨着贴图的蓝色边框，挨着就连成一块了。
        let _ = crate::pin::spawn_pin_window(fake_frame(560, 280));
        return;
    }
    if n == 1 {
        controller.borrow_mut().start_capture();
        return;
    }
    let Some(ov) = find_window("Din.OverlayWindow") else {
        return;
    };
    let post = |msg, w: usize, l| unsafe {
        let _ = PostMessageW(ov, msg, WPARAM(w), l);
    };
    if (3..=8).contains(&n) || n >= 10 {
        with_session(controller, |s| check_smart(s, n));
    }
    match n {
        2 | 6 | 9 => {
            let mut rc = Default::default();
            let pin = find_window("Din.PinWindow").unwrap_or_default();
            let _ = unsafe { GetWindowRect(pin, &mut rc) };
            // 贴图四周有阴影，按中心换算到蓝色块上。
            let (x, y) = ((rc.left + rc.right) / 2 + 60, (rc.top + rc.bottom) / 2 + 40);
            let _ = unsafe { SetCursorPos(x, y) };
            post(WM_MOUSEMOVE, 0, lparam_xy(x, y));
            if n > 2 {
                post(WM_LBUTTONDOWN, 1, lparam_xy(x, y));
                post(WM_LBUTTONUP, 0, lparam_xy(x, y));
            }
        }
        3 | 5 => post(WM_MOUSEWHEEL, 0xFF88 << 16, LPARAM(0)),
        4 => post(WM_MOUSEWHEEL, 120 << 16, LPARAM(0)),
        7 => post(WM_KEYDOWN, b'Q' as usize, LPARAM(1)),
        8 => {
            post(WM_KEYDOWN, b'Q' as usize, LPARAM(1));
            with_session(controller, |s| s.select_arrow_group_tool(ToolKind::Trace));
        }
        10 => {
            // 滚轮停在样式条的选项上，换到下一个。
            let mut at = PhysicalPoint::new(0, 0);
            with_session(controller, |s| {
                let items = s
                    .style_bar_layout()
                    .map(|bar| bar.items)
                    .unwrap_or_default();
                let all = StyleWidget::Keep(Keep::All);
                if let Some(item) = items.iter().find(|i| i.widget == all) {
                    at = PhysicalPoint::new(item.rect.x + 6, item.rect.y + 6);
                }
            });
            let _ = unsafe { SetCursorPos(at.x, at.y) };
            post(WM_MOUSEMOVE, 0, lparam_xy(at.x, at.y));
            post(WM_MOUSEWHEEL, 0xFF88 << 16, LPARAM(0));
        }
        _ => {}
    }
}

/// 主控窗口的定时器回调。
pub fn on_timer(hwnd: HWND, controller: &RefCell<AppController>) {
    unsafe {
        let _ = KillTimer(hwnd, TIMER_UI_SNAPSHOT);
    }
    let list = steps();
    let idx = STEP.with(|s| s.get());
    STEP.with(|s| s.set(idx + 1));
    let Some(step) = list.get(idx).copied() else {
        unsafe { PostQuitMessage(0) };
        return;
    };
    let scene_prefix = {
        let c = controller.borrow();
        let lang = if c.config.language == "en" { "en_" } else { "" };
        format!("{lang}{}", c.config.theme_mode)
    };
    let t = scene_prefix.as_str();
    tracing::info!(step = idx, "ui snapshot step");
    match step {
        Step::Lang(name) => {
            set_scene("");
            let mut next = controller.borrow().config.clone();
            next.language = name.into();
            let _ = controller.borrow_mut().apply_config(next);
        }
        Step::Theme(name) => {
            set_scene("");
            let mut next = controller.borrow().config.clone();
            next.theme_mode = name.into();
            next.show_floating_dock = false;
            let _ = controller.borrow_mut().apply_config(next);
        }
        Step::OpenSettings => {
            set_scene(&format!("{t}_settings_t0_a"));
            unsafe {
                let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(CMD_SETTINGS), LPARAM(0));
            }
        }
        Step::SettingsTab(tab, scroll) => {
            let part = match scroll {
                0 => "a",
                1..=700 => "b",
                _ => "c",
            };
            set_scene(&format!("{t}_settings_t{tab}_{part}"));
            crate::settings_ui::debug_select_tab(tab, scroll);
        }
        Step::SettingsDropdown(n) => {
            set_scene(&format!("{t}_settings_dropdown{n}"));
            // 先滚到有下拉框的位置，下一步再展开（命中区要等重绘后才更新）。
            crate::settings_ui::debug_open_dropdown(n);
        }
        Step::SettingsMaterialExtra => {
            set_scene(&format!("{t}_settings_material_extra"));
            crate::settings_ui::debug_with_config(|c| {
                c.set_material_kind(false, "liquid_glass");
            });
            crate::settings_ui::debug_select_tab(0, 1_240);
        }
        Step::SettingsOcr(engine, scroll) => {
            let part = if scroll > 0 { "b" } else { "a" };
            set_scene(&format!("{t}_settings_ocr_{engine}_{part}"));
            crate::settings_ui::debug_with_config(match engine {
                "ai" => |c| c.ocr_engine = "ai".into(),
                "pp_ocr" => |c| c.ocr_engine = "pp_ocr".into(),
                _ => |c| c.ocr_engine = "windows".into(),
            });
            crate::settings_ui::debug_select_tab(4, scroll);
        }
        Step::TranslateAero => {
            set_scene("");
            let ocr = crate::ocr_config::ocr_config(&controller.borrow().config);
            let _ = crate::translate_ui::spawn_translate_window(text_frame(), ocr);
        }
        Step::TranslateAeroGrab => {
            set_scene("");
            let name = format!("{t}_translate_aero");
            crate::ui_snapshot::dump_screen(&name);
            for (part, rect) in crate::translate_ui::debug_text_areas() {
                crate::ui_snapshot::record_contrast(&format!("{name}_{part}"), rect);
            }
        }
        Step::TranslatePanes => {
            // Aero 那一遍只看真实屏幕，不能盖掉平时这一张。
            let aero = controller.borrow().config.material_kind == "aero";
            let scene = format!("{t}_translate_panes");
            set_scene(if aero { "" } else { &scene });
            crate::translate_ui::debug_show_translation();
        }
        Step::SettingsUpdate(percent) => {
            let state = if percent.is_some() {
                "download"
            } else {
                "check"
            };
            set_scene(&format!("{t}_settings_update_{state}"));
            crate::settings_ui::debug_show_update(percent);
        }
        Step::CloseSettings => {
            set_scene("");
            crate::settings_ui::debug_close();
        }
        Step::TrayMenuQuiet => {
            set_scene("");
            show_demo_tray(hwnd);
        }
        Step::TrayInvokeSettings => {
            set_scene(&format!("{t}_settings_t0_a"));
            let ok = crate::tray_menu::debug_invoke_command(CMD_SETTINGS);
            tracing::info!(ok, "snapshot: invoked settings from tray menu");
        }
        Step::ScreenGrab(name) => {
            set_scene("");
            log_settings_window_state(name);
            crate::ui_snapshot::dump_screen(name);
        }
        Step::Material(kind) => {
            set_scene("");
            let mut next = controller.borrow().config.clone();
            next.material_kind = kind.into();
            next.dark_material_kind = kind.into();
            let _ = controller.borrow_mut().apply_config(next);
        }
        Step::TitleBarGrab(kind) => {
            set_scene("");
            crate::ui_snapshot::dump_screen(&format!("{t}_titlebar_{kind}"));
        }
        Step::TrayMenu => {
            set_scene(&format!("{t}_tray"));
            show_demo_tray(hwnd);
        }
        Step::Toast => {
            set_scene(&format!("{t}_toast"));
            crate::toast::show_toast(
                tr!("截图已保存", "Screenshot saved").into(),
                "Din_20261218_093012.png".into(),
                None,
            );
        }
        Step::Pill => {
            set_scene(&format!("{t}_pill"));
            crate::toast::show_pill_toast_ms(
                tr!("已复制到剪贴板", "Copied to clipboard").into(),
                3_000,
            );
        }
        Step::Tooltip => {
            // 带快捷键徽标的提示气泡：核对文案/徽标墨迹中心对齐与间距推导。
            set_scene(&format!("{t}_tooltip"));
            if let Ok(mut tip) = crate::floating_ui::FloatingTooltip::new(1.0) {
                let label = tr!(
                    "描边：点一下或按住滑过几块，滚轮换层",
                    "Outline: click or drag across regions, scroll to change layer"
                );
                let keys: &[&str] = &["7"];
                let (w, h, _, _) = din_ui_core::widgets::measure_tooltip(label, keys, 1.0);
                tip.present_card(640, 400, w, h, label, keys);
            }
        }
        Step::Countdown => {
            set_scene(&format!("{t}_countdown"));
            crate::countdown::show(3, PhysicalPoint::new(640, 400));
        }
        Step::Dock => {
            set_scene(&format!("{t}_dock"));
            crate::screen_draw::show_floating_dock();
        }
        Step::DockMenu => {
            set_scene(&format!("{t}_dock_menu"));
            let ok = crate::screen_draw::debug_show_dock_menu();
            tracing::info!(ok, "snapshot: dock context menu");
        }
        Step::CloseMenu => {
            set_scene("");
            crate::tray_menu::close();
        }
        Step::DockExpanded => {
            set_scene(&format!("{t}_dock_expanded"));
            crate::screen_draw::toggle_from_hotkey();
        }
        Step::HideDock => {
            set_scene("");
            crate::screen_draw::hide_floating_dock();
        }
        Step::History => {
            set_scene(&format!("{t}_history"));
            // 历史里三种来源各放一条，核对来源标签与右侧按钮。
            let mut store = crate::history::HistoryStore::open_default();
            for kind in ["复制", "保存", "贴图"] {
                let _ = store.record_frame(&fake_frame(560, 320), kind, 3);
            }
            let _ = crate::history_ui::open_history_window();
        }
        Step::Translate => {
            set_scene(&format!("{t}_translate"));
            let ocr = crate::ocr_config::ocr_config(&controller.borrow().config);
            let _ = crate::translate_ui::spawn_translate_window(text_frame(), ocr);
        }
        Step::RecordResult => {
            set_scene(&format!("{t}_record_result"));
            let f = fake_frame(320, 200);
            crate::record_result::show(crate::record_result::RecordResult {
                path: std::env::temp_dir().join("Din_record_demo.mp4"),
                duration_ms: 12_480,
                bytes: 3_420_000,
                frames: 374,
                dropped: 0,
                thumbnail: Some((320, 200, f.bgra)),
            });
        }
        Step::Editor => {
            set_scene(&format!("{t}_editor"));
            let _ = crate::image_editor::open_image_editor(fake_frame(760, 520));
        }
        Step::Pin => {
            set_scene(&format!("{t}_pin"));
            let _ = crate::pin::spawn_pin_window(fake_frame(420, 280));
        }
        Step::Capture => {
            set_scene(&format!("{t}_capture_idle"));
            unsafe {
                let _ = SetCursorPos(500, 380);
            }
            controller.borrow_mut().start_capture();
        }
        Step::CaptureDrag => {
            set_scene(&format!("{t}_capture_selected"));
            if let Some(ov) = find_window("Din.OverlayWindow") {
                unsafe {
                    let _ = SetCursorPos(260, 180);
                    let _ = PostMessageW(ov, WM_MOUSEMOVE, WPARAM(0), lparam_xy(260, 180));
                    let _ = PostMessageW(ov, WM_LBUTTONDOWN, WPARAM(0x0001), lparam_xy(260, 180));
                    for k in 1..=6 {
                        let (x, y) = (260 + k * 110, 180 + k * 60);
                        let _ = SetCursorPos(x, y);
                        let _ = PostMessageW(ov, WM_MOUSEMOVE, WPARAM(0x0001), lparam_xy(x, y));
                    }
                    let _ = PostMessageW(ov, WM_LBUTTONUP, WPARAM(0), lparam_xy(920, 540));
                }
            }
        }
        Step::CaptureTool(kind, popover) => {
            set_scene(&format!("{t}_capture_tool_{kind:?}"));
            with_session(controller, |s| {
                s.color_picker = None;
                s.toolbar_menu = ToolbarMenu::None;
                s.canvas.active_tool = Some(kind);
                s.style_popover = popover;
            });
        }
        Step::CaptureMenu(menu) => {
            set_scene(&format!("{t}_capture_menu_{menu:?}"));
            with_session(controller, |s| {
                s.style_popover = StylePopover::None;
                s.toolbar_menu = menu;
            });
        }
        Step::CapturePicker => {
            set_scene(&format!("{t}_capture_color_picker"));
            with_session(controller, |s| {
                s.toolbar_menu = ToolbarMenu::None;
                s.open_color_picker(None, PhysicalRect::new(420, 420, 24, 24));
            });
        }
        Step::CaptureSmart(n) => {
            let names = [
                "", "", "", "object", "outer", "", "picked", "rect", "trace", "traced", "kept", "",
            ];
            let name = names[n as usize];
            set_scene(&if name.is_empty() {
                String::new()
            } else {
                format!("{t}_capture_smart_{name}")
            });
            smart_step(controller, n);
        }
        Step::RecordBar => {
            set_scene(&format!("{t}_record_bar"));
            let _ = crate::record_ui::spawn_record_session(PhysicalRect::new(200, 160, 560, 320));
        }
        Step::RecordPopup(n) => {
            set_scene(&format!("{t}_record_popup{n}"));
            crate::record_ui::debug_open_popup(n);
        }
        Step::StitchBar => {
            set_scene(&format!("{t}_stitch_bar"));
            let _ = crate::stitch_ui::spawn_stitch_session(PhysicalRect::new(200, 160, 560, 320));
        }
        Step::StitchPopup => {
            set_scene(&format!("{t}_stitch_popup"));
            crate::stitch_ui::debug_open_popup();
        }
        Step::PinMenu => {
            set_scene("");
            if let Some((pin, _)) = din_windows()
                .into_iter()
                .find(|(h, c)| c == "Din.PinWindow" && unsafe { IsWindowVisible(*h) }.as_bool())
            {
                unsafe {
                    let _ = SetCursorPos(400, 300);
                    let _ = PostMessageW(pin, WM_RBUTTONUP, WPARAM(0), lparam_xy(60, 60));
                }
            }
        }
        Step::PinMenuGrab => {
            // 右键菜单是系统菜单，只能抓真实屏幕；它自带消息循环，定时器照常触发。
            crate::ui_snapshot::dump_screen(&format!("{t}_pin_menu"));
            unsafe {
                let _ = EndMenu();
            }
        }
        Step::SettingsSearch(query) => {
            set_scene(
                if query.is_empty() {
                    String::new()
                } else {
                    format!("{t}_settings_search")
                }
                .as_str(),
            );
            crate::settings_ui::debug_search(query);
        }
        Step::LiveSwitch(name) => {
            set_scene(&format!("live_switch_to_{name}"));
            crate::settings_ui::debug_pick_language(name);
        }
        Step::Escape => {
            set_scene("");
            if let Some(ov) = find_window("Din.OverlayWindow") {
                unsafe {
                    let _ = PostMessageW(ov, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(1));
                    let _ = PostMessageW(ov, WM_KEYUP, WPARAM(VK_ESCAPE.0 as usize), LPARAM(1));
                }
            }
        }
        Step::CloseAll => {
            set_scene("");
            crate::countdown::hide();
            for (h, class) in din_windows() {
                let keep = class == "Din.ControllerWindow"
                    || class.starts_with("Din.ScreenDraw")
                    || !unsafe { IsWindowVisible(h) }.as_bool();
                if !keep {
                    unsafe {
                        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
        Step::Quit => {
            set_scene("");
            crate::ui_snapshot::write_summary();
            unsafe { PostQuitMessage(0) };
            return;
        }
    }
    unsafe {
        SetTimer(hwnd, TIMER_UI_SNAPSHOT, STEP_MS, None);
    }
}

fn show_demo_tray(hwnd: HWND) {
    unsafe {
        let _ = SetCursorPos(900, 600);
    }
    let colors = vec![
        "#3A6EE8".to_string(),
        "#F08CB4".to_string(),
        "#22C55E".into(),
    ];
    crate::tray_menu::show(
        hwnd,
        &TrayMenuState {
            capture_hotkey: "F1",
            screen_draw_hotkey: Some("Ctrl+Shift+D"),
            screen_draw_active: false,
            pin_hotkey: Some("F3"),
            toggle_pins_hotkey: None,
            pins_hidden: false,
            recent_colors: &colors,
            available_update: None,
            is_elevated: false,
        },
    );
}

/// 记下设置窗口此刻的真实状态：是否可见、是否前台、分层样式、位置。
fn log_settings_window_state(name: &str) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, IsIconic, GWL_EXSTYLE,
    };
    let all = din_windows();
    for (h, class) in &all {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(*h, &mut rc);
            tracing::info!(
                scene = name,
                class = class.as_str(),
                visible = IsWindowVisible(*h).as_bool(),
                iconic = IsIconic(*h).as_bool(),
                foreground = GetForegroundWindow() == *h,
                exstyle = format!("{:#x}", GetWindowLongPtrW(*h, GWL_EXSTYLE)),
                rect = format!(
                    "{},{} {}x{}",
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top
                ),
                "snapshot: window state"
            );
        }
    }
    let fg = unsafe { GetForegroundWindow() };
    tracing::info!(
        scene = name,
        fg = format!("{:?}", fg.0),
        "snapshot: foreground window"
    );
}
