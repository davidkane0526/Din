//! 托盘菜单与右键菜单：菜单项、布局、绘制与命中。

use din_core::{
    tr, trf, PhysicalPoint, PhysicalRect, Rgba, TrayMenuState, CMD_CAPTURE,
    CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY, CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD,
    CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN, CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS,
    CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};

use crate::button_spacing::{
    cached_ink_bounds, icon_text_offsets, pad_x, InkBounds, PadDensity, INK_PROBE_COLOR,
};
use crate::canvas::ToolKind;
use crate::icons::{
    draw_checkmark_icon, draw_line_icon, draw_oval_icon, draw_shape_ellipse_icon,
    draw_toolbar_icon_sized,
};
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT};

pub const CORNER_DIP: f32 = 10.0;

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

/// 图标实际墨迹范围（相对名义图标盒）：离屏渲染扫描，带缓存。
/// 换图标轮廓后图文间距自动跟随（规则 04）。
fn popup_icon_ink(icon: PopupIcon) -> InkBounds {
    cached_ink_bounds(&format!("popup:{icon:?}"), |surface, cx, cy, box_px| {
        match icon {
            PopupIcon::ShapeLine => draw_line_icon(surface, cx, cy, box_px, INK_PROBE_COLOR),
            PopupIcon::ShapeArrow => draw_toolbar_icon_sized(
                surface,
                ToolbarAction::Tool(ToolKind::Arrow),
                cx,
                cy,
                box_px,
                INK_PROBE_COLOR,
            ),
            // 椭圆图标实际盒为名义盒的 0.82（与绘制处一致），按比例缩放测量。
            PopupIcon::ShapeCircle => {
                draw_shape_ellipse_icon(surface, cx, cy, box_px / 18.0 * 0.82, INK_PROBE_COLOR)
            }
            PopupIcon::ShapeEllipse => draw_oval_icon(surface, cx, cy, box_px, INK_PROBE_COLOR),
            PopupIcon::ShapeRect => draw_toolbar_icon_sized(
                surface,
                ToolbarAction::Tool(ToolKind::Shape),
                cx,
                cy,
                box_px,
                INK_PROBE_COLOR,
            ),
        }
    })
}

/// 图文行偏移（相对行左边缘）：图标墨迹左边缘落在左右留白处，
/// 文字落在墨迹右边缘 + 图文间距处（Comfortable 档，14 字号留白 14/间距 11）。
fn popup_icon_offsets(icon: PopupIcon, s: f32) -> (f32, i32) {
    icon_text_offsets(
        popup_icon_ink(icon),
        18.0 * s,
        TextStyle::UiBody,
        PadDensity::Comfortable,
        s,
    )
}

#[derive(Debug, Clone)]
pub enum Entry {
    Item {
        cmd: usize,
        label: String,
        shortcut: Option<String>,
        accent: bool,
        /// 当前选中：行尾画对勾。
        checked: bool,
        icon: Option<PopupIcon>,
        /// 置灰不可点（如已以管理员身份运行时的提权项）。
        disabled: bool,
    },
    Separator,
    /// 最近取色：一排色块，点击复制。
    Swatches(Vec<(usize, Rgba, String)>),
}

pub struct Row {
    pub entry: Entry,
    pub rect: PhysicalRect,
    /// 色块行里每个色块的命中区（窗口局部坐标）。
    pub swatch_rects: Vec<PhysicalRect>,
}

pub fn parse_hex_color(text: &str) -> Option<Rgba> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() < 6 {
        return None;
    }
    let v = u32::from_str_radix(&hex[..6], 16).ok()?;
    Some(Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 0xFF))
}

pub fn build_entries(state: &TrayMenuState<'_>) -> Vec<Entry> {
    let item = |cmd: usize, label: &str, shortcut: Option<&str>| Entry::Item {
        cmd,
        label: label.to_string(),
        shortcut: shortcut.map(str::to_string),
        accent: false,
        checked: false,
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
            checked: false,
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
        checked: false,
        icon: None,
        disabled: state.is_elevated,
    });
    out.push(Entry::Separator);
    out.push(item(CMD_EXIT, tr!("退出 Din", "Quit Din"), None));
    out
}

pub struct Metrics {
    pub pad: i32,
    pub row_h: i32,
    pub sep_h: i32,
    pub text_x: i32,
    pub swatch: i32,
    pub swatch_gap: i32,
    pub swatch_label_h: i32,
}

impl Metrics {
    pub fn new(s: f32) -> Self {
        let px = |v: f32| (v * s).round() as i32;
        Self {
            pad: px(5.0),
            row_h: px(32.0),
            sep_h: px(9.0),
            // 左右留白随字号推导（Comfortable 档 14 字号时 14，与改造前一致）。
            text_x: pad_x(TextStyle::UiBody, PadDensity::Comfortable, s),
            swatch: px(18.0),
            swatch_gap: px(6.0),
            swatch_label_h: px(22.0),
        }
    }
}

pub fn layout_rows(entries: Vec<Entry>, s: f32, min_content_w_dip: f32) -> (Vec<Row>, i32, i32) {
    let m = Metrics::new(s);
    let gap = (28.0 * s).round() as i32;
    let check_col = (18.0 * s).round() as i32;
    let mut content_w = (min_content_w_dip * s).round() as i32;
    for e in &entries {
        match e {
            Entry::Item {
                label,
                shortcut,
                icon,
                checked,
                ..
            } => {
                let lw = measure_text_width(label, TextStyle::UiBody, s).ceil() as i32;
                // 图标列宽 = 文字偏移 − 左留白（按墨迹推导，与绘制一致）。
                let iw = icon.map_or(0, |ic| popup_icon_offsets(ic, s).1 - m.text_x);
                let cw = if *checked { check_col } else { 0 };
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

impl From<PopupEntry> for Entry {
    fn from(entry: PopupEntry) -> Self {
        match entry {
            PopupEntry::Item {
                cmd,
                label,
                checked,
                icon,
            } => Self::Item {
                cmd,
                label,
                shortcut: None,
                accent: checked,
                checked,
                icon,
                disabled: false,
            },
            PopupEntry::Separator => Self::Separator,
        }
    }
}

pub struct PopupMenu {
    pub scale: f32,
    pub rows: Vec<Row>,
    pub width: i32,
    pub height: i32,
    /// (行号, 色块序号)
    pub hovered: Option<(usize, Option<usize>)>,
}

impl PopupMenu {
    pub fn new(entries: Vec<Entry>, scale: f32, min_content_w_dip: f32) -> Self {
        let (rows, width, height) = layout_rows(entries, scale, min_content_w_dip);
        Self {
            scale,
            rows,
            width,
            height,
            hovered: None,
        }
    }

    /// 画整个菜单，返回待绘文字。`bgra` 须为菜单大小。
    pub fn render(&self, bgra: &mut [u8], palette: &UiPalette) -> Vec<TextRun> {
        let s = self.scale;
        let m = Metrics::new(s);
        let w = self.width as usize;
        let h = self.height as usize;
        let mut texts = Vec::with_capacity(self.rows.len() + 4);
        let mut surface = Surface::new_premultiplied(w, h, &mut bgra[..w * h * 4]);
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
                    checked,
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
                        let (icon_cx_off, label_off) = popup_icon_offsets(ic, s);
                        let icx = row.rect.x as f32 + icon_cx_off;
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
                        label_x = row.rect.x + label_off;
                    } else if *accent && !*checked {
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
                    let mut right = row.rect.right() - m.text_x;
                    if *checked {
                        let ckx = right as f32 - 6.0 * s;
                        let cky = row.rect.y as f32 + row.rect.height as f32 * 0.5;
                        draw_checkmark_icon(&mut surface, ckx, cky, 14.0 * s, ACCENT);
                        right -= (18.0 * s).round() as i32;
                    }
                    texts.push(TextRun {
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
                        texts.push(TextRun {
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
                    texts.push(TextRun {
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
        texts
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<(usize, Option<usize>)> {
        let pt = PhysicalPoint::new(x, y);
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

    pub fn command_of(&self, hit: (usize, Option<usize>)) -> Option<usize> {
        let row = self.rows.get(hit.0)?;
        match (&row.entry, hit.1) {
            (Entry::Item { cmd, disabled, .. }, None) if !*disabled => Some(*cmd),
            (Entry::Swatches(list), Some(si)) => list.get(si).map(|(cmd, _, _)| *cmd),
            _ => None,
        }
    }

    pub fn selectable(&self) -> Vec<usize> {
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
