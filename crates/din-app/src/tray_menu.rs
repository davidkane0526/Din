//! 托盘右键菜单：自绘弹出窗口 + `DKMaterial` 伴生毛玻璃，取代系统原生的纯色菜单。
//!
//! 点击菜单项后向托盘宿主窗口投递与原生菜单相同的 `WM_COMMAND`，主窗口的命令分发保持不变；
//! 创建失败时回退到原生菜单（[`TrayIcon::show_context_menu`]）。

use std::cell::RefCell;
use std::mem::size_of;

use din_core::{tr, trf, PhysicalRect, Rgba};
use din_platform::{
    SurfaceRole, TrayIcon, TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT,
    CMD_HISTORY, CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};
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

use crate::canvas::ToolKind;
use crate::floating_ui::{
    exclude_window_from_capture, present_layered_premultiplied, window_scale_factor, WM_MOUSELEAVE,
};
use crate::icons::{
    draw_checkmark_icon, draw_line_icon, draw_oval_icon, draw_shape_ellipse_icon,
    draw_toolbar_icon_sized,
};
use crate::material_host::{active_palette, flush_composition, WindowMaterial};
use crate::render::Surface;
use crate::session::ToolbarAction;
use crate::text::{measure_text_width, FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT};

const MENU_CLASS: windows::core::PCWSTR = w!("Din.TrayMenuWindow");
const CORNER_DIP: f32 = 10.0;
/// 外部点击检测定时器：前台激活被系统拒绝时，WM_ACTIVATE 不会到来，靠它关闭菜单。
const TIMER_OUTSIDE: usize = 1;

/// 通用弹出菜单项可选矢量图标。
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupIcon {
    ShapeLine,
    ShapeArrow,
    ShapeCircle,
    ShapeEllipse,
    ShapeRect,
}

#[derive(Debug, Clone)]
enum Entry {
    Item {
        cmd: usize,
        label: String,
        shortcut: Option<String>,
        accent: bool,
        icon: Option<PopupIcon>,
        /// 置灰不可点（如已以管理员身份运行时的提权项）。
        disabled: bool,
    },
    Separator,
    /// 最近取色：一排色块，点击复制。
    Swatches(Vec<(usize, Rgba, String)>),
}

struct Row {
    entry: Entry,
    rect: PhysicalRect,
    /// 色块行里每个色块的命中区（窗口局部坐标）。
    swatch_rects: Vec<PhysicalRect>,
}

struct MenuState {
    hwnd: HWND,
    owner: HWND,
    scale: f32,
    rows: Vec<Row>,
    width: i32,
    height: i32,
    /// (行号, 色块序号)
    hovered: Option<(usize, Option<usize>)>,
    tracking: bool,
    material: WindowMaterial,
    fonts: FontSet,
    bgra: Vec<u8>,
    texts: Vec<TextRun>,
    closing: bool,
    /// 菜单曾经成为前台窗口（之后失去前台即关闭）。
    was_foreground: bool,
    /// 伴生材质首帧还没合成上屏时先用不透明底色呈现，
    /// 避免第一次打开时能看到菜单从透明慢慢变成磨砂。
    first_frame_opaque: bool,
}

thread_local! {
    static MENU: RefCell<Option<MenuState>> = const { RefCell::new(None) };
}

fn parse_hex_color(text: &str) -> Option<Rgba> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() < 6 {
        return None;
    }
    let v = u32::from_str_radix(&hex[..6], 16).ok()?;
    Some(Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 0xFF))
}

fn build_entries(state: &TrayMenuState<'_>) -> Vec<Entry> {
    let item = |cmd: usize, label: &str, shortcut: Option<&str>| Entry::Item {
        cmd,
        label: label.to_string(),
        shortcut: shortcut.map(str::to_string),
        accent: false,
        icon: None,
        disabled: false,
    };
    let mut out = Vec::with_capacity(20);
    if let Some(tag) = state.available_update {
        out.push(Entry::Item {
            cmd: CMD_UPDATE,
            label: trf!(
                "发现新版本 {tag}，前往更新",
                "{tag} is available. Update now"
            ),
            shortcut: None,
            accent: true,
            icon: None,
            disabled: false,
        });
        out.push(item(
            CMD_IGNORE_UPDATE,
            tr!("暂不提醒此版本", "Skip this version"),
            None,
        ));
        out.push(item(
            CMD_DISABLE_UPDATE_NOTIFY,
            tr!("关闭自动更新提醒", "Turn off update reminders"),
            None,
        ));
        out.push(Entry::Separator);
    }
    out.push(item(
        CMD_CAPTURE,
        tr!("截图", "Capture"),
        Some(state.capture_hotkey),
    ));
    out.push(item(
        CMD_SCREEN_DRAW,
        if state.screen_draw_active {
            tr!("隐藏桌面悬浮画笔", "Hide the floating pen")
        } else {
            tr!("显示桌面悬浮画笔", "Show the floating pen")
        },
        state.screen_draw_hotkey,
    ));
    out.push(item(
        CMD_PIN_CLIPBOARD,
        tr!("剪贴板贴图", "Pin the clipboard"),
        state.pin_hotkey,
    ));
    out.push(item(
        CMD_TOGGLE_PINS,
        if state.pins_hidden {
            tr!("显示全部贴图", "Show all pins")
        } else {
            tr!("隐藏全部贴图", "Hide all pins")
        },
        state.toggle_pins_hotkey,
    ));
    out.push(item(
        CMD_RESTORE_PIN,
        tr!("恢复上次关闭的贴图", "Reopen last closed pin"),
        None,
    ));
    out.push(item(
        CMD_UNTHRU_PINS,
        tr!(
            "取消所有贴图鼠标穿透",
            "Turn off click-through for all pins"
        ),
        None,
    ));
    out.push(Entry::Separator);
    let swatches: Vec<(usize, Rgba, String)> = state
        .recent_colors
        .iter()
        .take(10)
        .enumerate()
        .filter_map(|(i, c)| {
            parse_hex_color(c).map(|rgba| (CMD_RECENT_COLOR_BASE + i, rgba, c.clone()))
        })
        .collect();
    if !swatches.is_empty() {
        out.push(Entry::Swatches(swatches));
        out.push(Entry::Separator);
    }
    out.push(item(
        CMD_HISTORY,
        tr!("截图历史", "Screenshot history"),
        None,
    ));
    out.push(item(
        CMD_SETTINGS,
        if state.available_update.is_some() {
            tr!("设置中心（有新版本）", "Settings (update available)")
        } else {
            tr!("设置中心", "Settings")
        },
        None,
    ));
    out.push(Entry::Item {
        cmd: CMD_RESTART_AS_ADMIN,
        label: if state.is_elevated {
            tr!("已以管理员身份运行", "Running as administrator").to_string()
        } else {
            tr!("以管理员身份重启 Din", "Restart Din as administrator").to_string()
        },
        shortcut: None,
        accent: false,
        icon: None,
        disabled: state.is_elevated,
    });
    out.push(Entry::Separator);
    out.push(item(CMD_EXIT, tr!("退出 Din", "Quit Din"), None));
    out
}

struct Metrics {
    pad: i32,
    row_h: i32,
    sep_h: i32,
    text_x: i32,
    swatch: i32,
    swatch_gap: i32,
    swatch_label_h: i32,
}

impl Metrics {
    fn new(s: f32) -> Self {
        let px = |v: f32| (v * s).round() as i32;
        Self {
            pad: px(5.0),
            row_h: px(32.0),
            sep_h: px(9.0),
            text_x: px(14.0),
            swatch: px(18.0),
            swatch_gap: px(6.0),
            swatch_label_h: px(22.0),
        }
    }
}

fn layout_rows(entries: Vec<Entry>, s: f32, min_content_w_dip: f32) -> (Vec<Row>, i32, i32) {
    let m = Metrics::new(s);
    let gap = (28.0 * s).round() as i32;
    let icon_col = (24.0 * s).round() as i32;
    let check_col = (18.0 * s).round() as i32;
    let mut content_w = (min_content_w_dip * s).round() as i32;
    for e in &entries {
        match e {
            Entry::Item {
                label,
                shortcut,
                icon,
                accent,
                ..
            } => {
                let lw = measure_text_width(label, TextStyle::UiBody, s).ceil() as i32;
                let iw = if icon.is_some() { icon_col } else { 0 };
                let cw = if icon.is_some() && *accent {
                    check_col
                } else {
                    0
                };
                let kw = shortcut
                    .as_deref()
                    .map(|k| gap + measure_text_width(k, TextStyle::UiCaption, s).ceil() as i32)
                    .unwrap_or(0);
                content_w = content_w.max(m.text_x * 2 + iw + lw + cw + kw);
            }
            Entry::Swatches(list) => {
                let n = list.len() as i32;
                content_w = content_w.max(m.text_x * 2 + n * m.swatch + (n - 1) * m.swatch_gap);
            }
            Entry::Separator => {}
        }
    }
    let width = content_w + m.pad * 2;
    let mut y = m.pad;
    let mut rows = Vec::with_capacity(entries.len());
    for entry in entries {
        let h = match &entry {
            Entry::Item { .. } => m.row_h,
            Entry::Separator => m.sep_h,
            Entry::Swatches(_) => m.swatch_label_h + m.swatch + (8.0 * s).round() as i32,
        };
        let rect = PhysicalRect::new(m.pad, y, content_w as u32, h as u32);
        let mut swatch_rects = Vec::new();
        if let Entry::Swatches(list) = &entry {
            let sy = y + m.swatch_label_h;
            let mut sx = m.pad + m.text_x;
            for _ in list {
                swatch_rects.push(PhysicalRect::new(sx, sy, m.swatch as u32, m.swatch as u32));
                sx += m.swatch + m.swatch_gap;
            }
        }
        rows.push(Row {
            entry,
            rect,
            swatch_rects,
        });
        y += h;
    }
    (rows, width, y + m.pad)
}

/// 弹出托盘菜单；自绘窗口创建失败时回退到系统原生菜单。
pub fn show(owner: HWND, state: &TrayMenuState<'_>) {
    close();
    if show_custom(owner, build_entries(state), false, 196.0).is_err() {
        TrayIcon::show_context_menu(owner, state);
    }
}

/// 通用右键菜单的一项。
pub enum PopupEntry {
    /// `checked` 为 true 时用强调色显示（表示当前选中）。
    Item {
        cmd: usize,
        label: String,
        checked: bool,
        icon: Option<PopupIcon>,
    },
    Separator,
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
    let entries = entries
        .into_iter()
        .map(|e| match e {
            PopupEntry::Item {
                cmd,
                label,
                checked,
                icon,
            } => Entry::Item {
                cmd,
                label,
                shortcut: None,
                accent: checked,
                icon,
                disabled: false,
            },
            PopupEntry::Separator => Entry::Separator,
        })
        .collect();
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
    let _ = exclude_window_from_capture(hwnd);
    let scale = window_scale_factor(hwnd);
    let (rows, width, height) = layout_rows(entries, scale, min_content_w_dip);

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
        scale,
        rows,
        width,
        height,
        hovered: None,
        tracking: false,
        material,
        fonts: FontSet::new(scale),
        bgra: vec![0u8; width as usize * height as usize * 4],
        texts: Vec::new(),
        closing: false,
        was_foreground: false,
        first_frame_opaque: true,
    };
    // 首帧先以不透明底色呈现：伴生毛玻璃的合成是异步的，
    // 直接用半透明调色板会在第一次打开时露出透明空窗再变磨砂。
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
    // 等伴生材质首帧真正合成上屏，再切回半透明调色板重绘一帧；
    // 两帧之间只差一层底色，不再有透明到磨砂的可见过渡。
    MENU.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(menu) = guard.as_mut() {
                menu.material.sync();
            }
        }
    });
    flush_composition();
    MENU.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(menu) = guard.as_mut() {
                menu.first_frame_opaque = false;
                menu.present(None);
            }
        }
    });
    Ok(())
}

impl MenuState {
    fn present(&mut self, pos: Option<(i32, i32)>) {
        let palette = active_palette(self.material.is_translucent() && !self.first_frame_opaque);
        self.render(&palette);
        present_layered_premultiplied(
            self.hwnd,
            pos,
            self.width,
            self.height,
            &self.bgra,
            &self.fonts,
            &self.texts,
        );
    }

    fn render(&mut self, palette: &UiPalette) {
        let s = self.scale;
        let m = Metrics::new(s);
        let w = self.width as usize;
        let h = self.height as usize;
        self.texts.clear();
        let mut surface = Surface::new_premultiplied(w, h, &mut self.bgra[..w * h * 4]);
        surface.clear_transparent();
        let full = PhysicalRect::new(0, 0, self.width as u32, self.height as u32);
        let radius = CORNER_DIP * s;
        surface.fill_rounded_rect(full, radius, palette.toolbar_bg);
        surface.stroke_rounded_rect(full, radius, 1.0, palette.border);

        let item_radius = 6.0 * s;
        for (ri, row) in self.rows.iter().enumerate() {
            let hovered_here = self.hovered.filter(|(r, _)| *r == ri);
            match &row.entry {
                Entry::Separator => {
                    let ly = row.rect.y + row.rect.height as i32 / 2;
                    surface.fill_rect(
                        row.rect.x + m.text_x / 2,
                        ly,
                        row.rect.width as i32 - m.text_x,
                        1,
                        palette.divider,
                    );
                }
                Entry::Item {
                    label,
                    shortcut,
                    accent,
                    icon,
                    disabled,
                    ..
                } => {
                    if *accent && icon.is_some() {
                        surface.fill_rounded_rect(row.rect, item_radius, palette.active_bg);
                    } else if hovered_here.is_some() && !*disabled {
                        surface.fill_rounded_rect(row.rect, item_radius, palette.hover);
                    }
                    let mut label_x = row.rect.x + m.text_x;
                    let fg = if *disabled {
                        palette.text_hint
                    } else if *accent {
                        ACCENT
                    } else {
                        palette.text_primary
                    };
                    if let Some(ic) = *icon {
                        let icx = (row.rect.x + m.text_x) as f32 + 8.0 * s;
                        let icy = row.rect.y as f32 + row.rect.height as f32 * 0.5;
                        let box_px = 18.0 * s;
                        match ic {
                            PopupIcon::ShapeLine => {
                                draw_line_icon(&mut surface, icx, icy, box_px, fg)
                            }
                            PopupIcon::ShapeArrow => draw_toolbar_icon_sized(
                                &mut surface,
                                ToolbarAction::Tool(ToolKind::Arrow),
                                icx,
                                icy,
                                box_px,
                                fg,
                            ),
                            PopupIcon::ShapeCircle => {
                                draw_shape_ellipse_icon(&mut surface, icx, icy, s * 0.82, fg)
                            }
                            PopupIcon::ShapeEllipse => {
                                draw_oval_icon(&mut surface, icx, icy, box_px, fg)
                            }
                            PopupIcon::ShapeRect => draw_toolbar_icon_sized(
                                &mut surface,
                                ToolbarAction::Tool(ToolKind::Shape),
                                icx,
                                icy,
                                box_px,
                                fg,
                            ),
                        }
                        label_x += (24.0 * s).round() as i32;
                    } else if *accent {
                        let dot_r = 3.5 * s;
                        surface.fill_circle(
                            (row.rect.x + m.text_x) as f32 + dot_r,
                            row.rect.y as f32 + row.rect.height as f32 * 0.5,
                            dot_r,
                            ACCENT,
                        );
                        label_x += (dot_r * 2.0 + 7.0 * s).round() as i32;
                    }
                    let key_w = shortcut
                        .as_deref()
                        .map(|k| measure_text_width(k, TextStyle::UiCaption, s).ceil() as i32)
                        .unwrap_or(0);
                    let right = row.rect.right() - m.text_x;
                    if *accent && icon.is_some() {
                        let ckx = right as f32 - 6.0 * s;
                        let cky = row.rect.y as f32 + row.rect.height as f32 * 0.5;
                        draw_checkmark_icon(&mut surface, ckx, cky, s * 0.72, ACCENT);
                    }
                    self.texts.push(TextRun {
                        x: label_x,
                        y: row.rect.y,
                        width: (right - key_w - label_x).max(16),
                        height: row.rect.height as i32,
                        text: label.clone(),
                        style: TextStyle::UiBody,
                        align: TextAlign::LeftEllipsis,
                        color: fg,
                    });
                    if let Some(k) = shortcut {
                        self.texts.push(TextRun {
                            x: right - key_w,
                            y: row.rect.y,
                            width: key_w + 2,
                            height: row.rect.height as i32,
                            text: k.clone(),
                            style: TextStyle::UiCaption,
                            align: TextAlign::Left,
                            color: palette.text_hint,
                        });
                    }
                }
                Entry::Swatches(list) => {
                    let hovered_swatch = hovered_here.and_then(|(_, si)| si);
                    let caption = match hovered_swatch.and_then(|i| list.get(i)) {
                        Some((_, _, text)) => trf!(
                            "最近取色 · 点击复制 {text}",
                            "Recent colors · Click to copy {text}"
                        ),
                        None => tr!("最近取色", "Recent colors").to_string(),
                    };
                    self.texts.push(TextRun {
                        x: row.rect.x + m.text_x,
                        y: row.rect.y,
                        width: row.rect.width as i32 - m.text_x * 2,
                        height: m.swatch_label_h,
                        text: caption,
                        style: TextStyle::UiCaption,
                        align: TextAlign::LeftEllipsis,
                        color: palette.text_hint,
                    });
                    for (si, (rect, (_, color, _))) in
                        row.swatch_rects.iter().zip(list.iter()).enumerate()
                    {
                        let r = 5.0 * s;
                        surface.fill_rounded_rect(*rect, r, *color);
                        surface.stroke_rounded_rect(*rect, r, 1.0, palette.border);
                        if hovered_swatch == Some(si) {
                            let ring = PhysicalRect::new(
                                rect.x - 2,
                                rect.y - 2,
                                rect.width + 4,
                                rect.height + 4,
                            );
                            surface.stroke_rounded_rect(ring, r + 2.0, 1.6 * s, ACCENT);
                        }
                    }
                }
            }
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<(usize, Option<usize>)> {
        let pt = din_core::PhysicalPoint::new(x, y);
        for (ri, row) in self.rows.iter().enumerate() {
            match &row.entry {
                Entry::Item { disabled, .. } if !*disabled && row.rect.contains(pt) => {
                    return Some((ri, None))
                }
                Entry::Swatches(_) => {
                    for (si, r) in row.swatch_rects.iter().enumerate() {
                        let grow = PhysicalRect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6);
                        if grow.contains(pt) {
                            return Some((ri, Some(si)));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn command_of(&self, hit: (usize, Option<usize>)) -> Option<usize> {
        let row = self.rows.get(hit.0)?;
        match (&row.entry, hit.1) {
            (Entry::Item { cmd, disabled, .. }, None) if !*disabled => Some(*cmd),
            (Entry::Swatches(list), Some(si)) => list.get(si).map(|(cmd, _, _)| *cmd),
            _ => None,
        }
    }

    fn selectable(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                matches!(
                    r.entry,
                    Entry::Item {
                        disabled: false,
                        ..
                    }
                )
            })
            .map(|(i, _)| i)
            .collect()
    }
}

fn invoke(hit: (usize, Option<usize>)) {
    let target = MENU.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if st.closing {
            return None;
        }
        let cmd = st.command_of(hit)?;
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
                        let next = st.hit(x, y);
                        if next != st.hovered {
                            st.hovered = next;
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
                        if st.hovered.is_some() {
                            st.hovered = None;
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
            let hit = MENU.with(|slot| slot.borrow().as_ref().and_then(|st| st.hit(x, y)));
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
                let hit = MENU.with(|slot| slot.borrow().as_ref().and_then(|st| st.hovered));
                if let Some(h) = hit {
                    invoke(h);
                }
            } else if vk == VK_UP.0 || vk == VK_DOWN.0 {
                MENU.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let list = st.selectable();
                            if list.is_empty() {
                                return;
                            }
                            let cur = st
                                .hovered
                                .and_then(|(r, _)| list.iter().position(|&i| i == r));
                            let next = match (cur, vk == VK_DOWN.0) {
                                (None, true) => 0,
                                (None, false) => list.len() - 1,
                                (Some(i), true) => (i + 1) % list.len(),
                                (Some(i), false) => (i + list.len() - 1) % list.len(),
                            };
                            st.hovered = Some((list[next], None));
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
