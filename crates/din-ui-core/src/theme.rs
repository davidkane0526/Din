//! 主题色板、字号与工具栏、面板的尺寸规范。

use din_core::Rgba;

use crate::button_spacing::{button_height, PadDensity};
use crate::text::TextStyle;

/// 界面深浅外观模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

impl ThemeMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "dark" => Self::Dark,
            "system" => Self::System,
            _ => Self::Light,
        }
    }

    #[cfg(test)]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    pub fn resolve_dark(self) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => crate::host::host().is_dark_mode(),
        }
    }
}

/// 材质色调预设：决定毛玻璃底色，并给半透明面板的背景混入同一色相。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialTint {
    #[default]
    Auto,
    Slate,
    Graphite,
    Indigo,
    Teal,
    Amber,
    Rose,
}

impl MaterialTint {
    pub fn from_key(key: &str) -> Self {
        match key {
            "slate" => Self::Slate,
            "graphite" => Self::Graphite,
            "indigo" => Self::Indigo,
            "teal" => Self::Teal,
            "amber" => Self::Amber,
            "rose" => Self::Rose,
            _ => Self::Auto,
        }
    }

    /// 传给 `DKMaterial` 的玻璃底色（`0x00RRGGBB`）。
    pub const fn glass_rgb(self, dark: bool) -> u32 {
        match (self, dark) {
            (Self::Auto, false) => 0x00F4_F7FA,
            (Self::Auto, true) => 0x001C_2029,
            (Self::Slate, false) => 0x00EA_EFF5,
            (Self::Slate, true) => 0x001E_293B,
            (Self::Graphite, false) => 0x00E6_E7EA,
            (Self::Graphite, true) => 0x0012_1418,
            (Self::Indigo, false) => 0x00E7_EBFB,
            (Self::Indigo, true) => 0x0022_2A52,
            (Self::Teal, false) => 0x00E3_F3F1,
            (Self::Teal, true) => 0x0013_3A3E,
            (Self::Amber, false) => 0x00FB_F1DF,
            (Self::Amber, true) => 0x0045_331A,
            (Self::Rose, false) => 0x00FA_E8EE,
            (Self::Rose, true) => 0x0044_202E,
        }
    }

    /// 材质的强调色（`0x00RRGGBB`）；`Auto` 不着色。
    pub const fn accent_rgb(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Slate => Some(0x0064_748B),
            Self::Graphite => Some(0x006B_7280),
            Self::Indigo => Some(0x0063_66F1),
            Self::Teal => Some(0x0014_B8A6),
            Self::Amber => Some(0x00F5_9E0B),
            Self::Rose => Some(0x00F4_3F5E),
        }
    }

    /// 面板背景要混入的色调；`Auto` 不混色。
    pub fn panel_tint(self, dark: bool) -> Option<Rgba> {
        if self == Self::Auto {
            return None;
        }
        let v = self.glass_rgb(dark);
        Some(Rgba::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 0xFF))
    }
}

/// 窗口与悬浮栏共享的运行时动态调色板（兼顾浅色/深色与纯色/毛玻璃透明合成）。
#[derive(Debug, Clone, Copy)]
pub struct UiPalette {
    pub is_dark: bool,
    pub canvas_bg: Rgba,
    pub sidebar_bg: Rgba,
    pub header_bg: Rgba,
    pub card_bg: Rgba,
    pub card_elevated_bg: Rgba,
    pub toolbar_bg: Rgba,
    pub dropdown_bg: Rgba,
    pub input_bg: Rgba,
    pub border: Rgba,
    pub control_border: Rgba,
    pub divider: Rgba,
    pub hover: Rgba,
    pub active_bg: Rgba,
    pub grip: Rgba,
    pub text_primary: Rgba,
    pub text_muted: Rgba,
    pub text_hint: Rgba,
    pub icon_disabled: Rgba,
    pub key_bg: Rgba,
    pub pill_bg: Rgba,
    pub pill_border: Rgba,
    pub pill_text: Rgba,
    pub scrollbar_track: Rgba,
    pub scrollbar_thumb: Rgba,
    pub scrollbar_thumb_hover: Rgba,
    pub scrollbar_thumb_drag: Rgba,
    pub danger_soft: Rgba,
    pub success_soft: Rgba,
    pub success_text: Rgba,
    pub dock_accent: Rgba,
    pub dock_active_bg: Rgba,
    pub edit_bg_colorref: u32,
    pub edit_fg_colorref: u32,
}

#[inline]
pub fn scale_alpha(min_a: u8, max_a: u8, opacity_pct: u32) -> u8 {
    let clamped = opacity_pct.clamp(15, 95);
    let t = (clamped - 15) as f32 / 80.0;
    (min_a as f32 + (max_a - min_a) as f32 * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

#[inline]
const fn rgba_to_colorref(c: Rgba) -> u32 {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
}

/// 接入 DKMaterial 的窗口自己再盖的底色按这个比例减淡：材质已经带了底色和染色，
/// 再盖一层原值的底色会把它遮住。放大镜等自绘浮层没有材质，仍用原值。
const MATERIAL_FILL_SCALE: f32 = 0.2;

impl UiPalette {
    /// 接入材质的窗口用：随"材质不透明度"变化的各层底色乘以 [`MATERIAL_FILL_SCALE`]。
    pub fn on_material(mut self) -> Self {
        let thin = |c: Rgba| {
            let a = (c.a as f32 * MATERIAL_FILL_SCALE).round() as u8;
            Rgba::new(c.r, c.g, c.b, a)
        };
        if !self.is_dark {
            // 提示胶囊原本是深底白字，底色减淡后浅色玻璃上看不清白字，改为浅底深字。
            self.pill_bg = Rgba::new(0xFF, 0xFF, 0xFF, self.pill_bg.a);
            self.pill_text = self.text_primary;
            self.pill_border = self.border;
        }
        self.canvas_bg = thin(self.canvas_bg);
        self.sidebar_bg = thin(self.sidebar_bg);
        self.header_bg = thin(self.header_bg);
        self.card_bg = thin(self.card_bg);
        self.toolbar_bg = thin(self.toolbar_bg);
        self.pill_bg = thin(self.pill_bg);
        self
    }

    /// 给半透明面板的各层背景混入材质色调（保持原有透明度）。
    pub fn with_tint(mut self, tint: Rgba) -> Self {
        let t = if self.is_dark { 0.55 } else { 0.45 };
        let mix = |c: Rgba| {
            let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            Rgba::new(m(c.r, tint.r), m(c.g, tint.g), m(c.b, tint.b), c.a)
        };
        self.canvas_bg = mix(self.canvas_bg);
        self.sidebar_bg = mix(self.sidebar_bg);
        self.header_bg = mix(self.header_bg);
        self.card_bg = mix(self.card_bg);
        self.card_elevated_bg = mix(self.card_elevated_bg);
        self.toolbar_bg = mix(self.toolbar_bg);
        self.dropdown_bg = mix(self.dropdown_bg);
        self
    }

    pub fn resolve(is_dark: bool, translucent: bool, opacity_pct: u32) -> Self {
        if !translucent {
            if !is_dark {
                let input_bg = WHITE;
                let text_primary = TOOLBAR_ICON;
                return Self {
                    is_dark: false,
                    canvas_bg: PANEL_CANVAS_BG,
                    sidebar_bg: WHITE,
                    header_bg: PANEL_CANVAS_BG,
                    card_bg: WHITE,
                    card_elevated_bg: WHITE,
                    toolbar_bg: TOOLBAR_BG,
                    dropdown_bg: WHITE,
                    input_bg,
                    border: TOOLBAR_BORDER,
                    control_border: CONTROL_BORDER,
                    divider: PANEL_DIVIDER,
                    hover: TOOLBAR_HOVER,
                    active_bg: TOOLBAR_ACTIVE,
                    grip: TOOLBAR_GRIP,
                    text_primary,
                    text_muted: TEXT_MUTED,
                    text_hint: TEXT_HINT,
                    icon_disabled: TOOLBAR_ICON_DISABLED,
                    key_bg: TOOLTIP_KEY_BG,
                    pill_bg: Rgba::new(0x22, 0x22, 0x26, 0xFF),
                    pill_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x28),
                    pill_text: WHITE,
                    scrollbar_track: Rgba::new(0xCB, 0xD5, 0xE1, 0x60),
                    scrollbar_thumb: Rgba::new(0x94, 0xA3, 0xB8, 0x92),
                    scrollbar_thumb_hover: Rgba::new(0x64, 0x74, 0x8B, 0xC8),
                    scrollbar_thumb_drag: Rgba::new(0x47, 0x55, 0x69, 0xDC),
                    danger_soft: DANGER_SOFT,
                    success_soft: SUCCESS_SOFT,
                    success_text: SUCCESS_TEXT,
                    dock_accent: ACCENT,
                    dock_active_bg: TOOLBAR_ACTIVE,
                    edit_bg_colorref: rgba_to_colorref(input_bg),
                    edit_fg_colorref: rgba_to_colorref(text_primary),
                };
            }

            let input_bg = Rgba::new(0x1D, 0x21, 0x2A, 0xFF);
            let text_primary = Rgba::new(0xF1, 0xF5, 0xF9, 0xFF);
            return Self {
                is_dark: true,
                canvas_bg: Rgba::new(0x18, 0x1B, 0x22, 0xFF),
                sidebar_bg: Rgba::new(0x1E, 0x22, 0x2B, 0xFF),
                header_bg: Rgba::new(0x18, 0x1B, 0x22, 0xFF),
                card_bg: Rgba::new(0x24, 0x29, 0x34, 0xFF),
                card_elevated_bg: Rgba::new(0x2A, 0x30, 0x3D, 0xFF),
                toolbar_bg: Rgba::new(0x18, 0x1D, 0x27, 0xFA),
                dropdown_bg: Rgba::new(0x27, 0x2C, 0x38, 0xFF),
                input_bg,
                border: Rgba::new(0x35, 0x3C, 0x4B, 0xFF),
                control_border: Rgba::new(0x42, 0x4B, 0x5C, 0xFF),
                divider: Rgba::new(0x2D, 0x34, 0x42, 0xFF),
                hover: Rgba::new(0x2F, 0x36, 0x46, 0xFF),
                active_bg: Rgba::new(0x1C, 0x3B, 0x63, 0xFF),
                grip: Rgba::new(0x5B, 0x65, 0x78, 0xFF),
                text_primary,
                text_muted: Rgba::new(0x94, 0xA3, 0xB8, 0xFF),
                text_hint: Rgba::new(0x88, 0x95, 0xAA, 0xFF),
                icon_disabled: Rgba::new(0x52, 0x5D, 0x70, 0xFF),
                key_bg: Rgba::new(0x32, 0x3A, 0x49, 0xFF),
                pill_bg: Rgba::new(0x22, 0x25, 0x2F, 0xFF),
                pill_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x2C),
                pill_text: WHITE,
                scrollbar_track: Rgba::new(0xFF, 0xFF, 0xFF, 0x1E),
                scrollbar_thumb: Rgba::new(0x94, 0xA3, 0xB8, 0x80),
                scrollbar_thumb_hover: Rgba::new(0xCB, 0xD5, 0xE1, 0xB4),
                scrollbar_thumb_drag: Rgba::new(0xE2, 0xE8, 0xF0, 0xD8),
                danger_soft: Rgba::new(0x4A, 0x1E, 0x22, 0xFF),
                success_soft: Rgba::new(0x18, 0x3F, 0x29, 0xFF),
                success_text: Rgba::new(0x4A, 0xDE, 0x80, 0xFF),
                dock_accent: Rgba::new(0x22, 0xD3, 0xEE, 0xFF),
                dock_active_bg: Rgba::new(0x10, 0x39, 0x4A, 0xFF),
                edit_bg_colorref: rgba_to_colorref(input_bg),
                edit_fg_colorref: rgba_to_colorref(text_primary),
            };
        }

        if !is_dark {
            // 卡片叠在画布上，两层 Alpha 会相乘叠加：卡片取值不能太高，否则默认透明度下
            // 卡片区域几乎不透光，看起来仍是纯色面板。
            let canvas_a = scale_alpha(40, 190, opacity_pct);
            let sidebar_a = scale_alpha(70, 215, opacity_pct);
            let header_a = scale_alpha(95, 225, opacity_pct);
            let card_a = scale_alpha(50, 200, opacity_pct);
            let toolbar_a = scale_alpha(70, 215, opacity_pct);
            let pill_a = scale_alpha(135, 232, opacity_pct);
            let input_bg = Rgba::new(0xFF, 0xFF, 0xFF, 0xEB);
            let text_primary = TOOLBAR_ICON;
            Self {
                is_dark: false,
                canvas_bg: Rgba::new(0xF5, 0xF7, 0xFA, canvas_a),
                sidebar_bg: Rgba::new(0xFF, 0xFF, 0xFF, sidebar_a),
                header_bg: Rgba::new(0xF5, 0xF7, 0xFA, header_a),
                card_bg: Rgba::new(0xFF, 0xFF, 0xFF, card_a),
                card_elevated_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0xEE),
                toolbar_bg: Rgba::new(0xFF, 0xFF, 0xFF, toolbar_a),
                dropdown_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0xF2),
                input_bg,
                border: Rgba::new(0xD0, 0xD7, 0xE2, 0xC0),
                control_border: Rgba::new(0xC6, 0xCF, 0xDC, 0xD4),
                divider: Rgba::new(0x1F, 0x23, 0x29, 0x18),
                hover: Rgba::new(0x1F, 0x23, 0x29, 0x14),
                active_bg: Rgba::new(0x25, 0x89, 0xFF, 0x24),
                grip: Rgba::new(0x8E, 0x97, 0xA8, 0xCC),
                text_primary,
                text_muted: TEXT_MUTED,
                text_hint: Rgba::new(0x64, 0x6E, 0x80, 0xFF),
                icon_disabled: Rgba::new(0xA6, 0xAE, 0xBC, 0xFF),
                key_bg: Rgba::new(0x1F, 0x23, 0x29, 0x18),
                pill_bg: Rgba::new(0x1C, 0x20, 0x28, pill_a),
                pill_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x30),
                pill_text: WHITE,
                scrollbar_track: Rgba::new(0x1F, 0x23, 0x29, 0x18),
                scrollbar_thumb: Rgba::new(0x64, 0x74, 0x8B, 0x8A),
                scrollbar_thumb_hover: Rgba::new(0x47, 0x55, 0x69, 0xC0),
                scrollbar_thumb_drag: Rgba::new(0x33, 0x41, 0x55, 0xDC),
                danger_soft: Rgba::new(0xFD, 0xE2, 0xE2, 0xDC),
                success_soft: Rgba::new(0xDF, 0xF7, 0xE6, 0xDC),
                success_text: SUCCESS_TEXT,
                dock_accent: ACCENT,
                dock_active_bg: Rgba::new(0x25, 0x89, 0xFF, 0x26),
                edit_bg_colorref: rgba_to_colorref(Rgba::new(0xFF, 0xFF, 0xFF, 0xFF)),
                edit_fg_colorref: rgba_to_colorref(text_primary),
            }
        } else {
            let canvas_a = scale_alpha(50, 195, opacity_pct);
            let sidebar_a = scale_alpha(70, 215, opacity_pct);
            let header_a = scale_alpha(95, 225, opacity_pct);
            let card_a = scale_alpha(50, 195, opacity_pct);
            let toolbar_a = scale_alpha(70, 215, opacity_pct);
            let pill_a = scale_alpha(120, 228, opacity_pct);
            let input_bg = Rgba::new(0x1A, 0x1E, 0x27, 0xE6);
            let text_primary = Rgba::new(0xF5, 0xF7, 0xFA, 0xFF);
            Self {
                is_dark: true,
                canvas_bg: Rgba::new(0x14, 0x18, 0x21, canvas_a),
                sidebar_bg: Rgba::new(0x1A, 0x1E, 0x28, sidebar_a),
                header_bg: Rgba::new(0x16, 0x1A, 0x23, header_a),
                card_bg: Rgba::new(0x22, 0x27, 0x34, card_a),
                card_elevated_bg: Rgba::new(0x28, 0x2E, 0x3D, 0xEC),
                toolbar_bg: Rgba::new(0x16, 0x1B, 0x25, toolbar_a),
                dropdown_bg: Rgba::new(0x24, 0x29, 0x36, 0xF2),
                input_bg,
                border: Rgba::new(0xFF, 0xFF, 0xFF, 0x2A),
                control_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x36),
                divider: Rgba::new(0xFF, 0xFF, 0xFF, 0x1A),
                hover: Rgba::new(0xFF, 0xFF, 0xFF, 0x1C),
                active_bg: Rgba::new(0x25, 0x89, 0xFF, 0x3A),
                grip: Rgba::new(0x94, 0xA3, 0xB8, 0xB0),
                text_primary,
                text_muted: Rgba::new(0xAE, 0xBA, 0xCC, 0xFF),
                text_hint: Rgba::new(0x94, 0xA3, 0xB8, 0xFF),
                icon_disabled: Rgba::new(0x64, 0x74, 0x8B, 0xFF),
                key_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0x24),
                pill_bg: Rgba::new(0x1A, 0x1E, 0x27, pill_a),
                pill_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x2E),
                pill_text: WHITE,
                scrollbar_track: Rgba::new(0xFF, 0xFF, 0xFF, 0x1E),
                scrollbar_thumb: Rgba::new(0xCB, 0xD5, 0xE1, 0x80),
                scrollbar_thumb_hover: Rgba::new(0xE2, 0xE8, 0xF0, 0xB4),
                scrollbar_thumb_drag: Rgba::new(0xF8, 0xFA, 0xFC, 0xDC),
                danger_soft: Rgba::new(0x5B, 0x22, 0x27, 0xD4),
                success_soft: Rgba::new(0x1B, 0x48, 0x2E, 0xD4),
                success_text: Rgba::new(0x4A, 0xDE, 0x80, 0xFF),
                dock_accent: Rgba::new(0x22, 0xD3, 0xEE, 0xFF),
                dock_active_bg: Rgba::new(0x10, 0x39, 0x4A, 0xCC),
                edit_bg_colorref: rgba_to_colorref(Rgba::new(0x1A, 0x1E, 0x27, 0xFF)),
                edit_fg_colorref: rgba_to_colorref(text_primary),
            }
        }
    }
}

/// 截图浮层（主工具栏、二级样式条、弹出菜单、快捷键提示卡、放大镜、尺寸胶囊）共用的
/// 统一色板：跟随设置里的深浅主题，浅色与深色各一套，保证工具栏和提示面板始终同色系。
#[derive(Debug, Clone, Copy)]
pub struct OverlayPalette {
    pub dark: bool,
    /// 面板底色（软件亚克力着色，带少量透明度让背后的截图透出来）。
    pub bg: Rgba,
    pub border: Rgba,
    pub divider: Rgba,
    pub hover: Rgba,
    pub active: Rgba,
    pub grip: Rgba,
    pub icon: Rgba,
    pub icon_disabled: Rgba,
    pub key_bg: Rgba,
    pub key_text: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_hint: Rgba,
    /// 面板内的次级底色（二维码预览框、输入胶囊等）。
    pub surface: Rgba,
    pub surface_border: Rgba,
    pub input_bg: Rgba,
}

pub const OVERLAY_LIGHT: OverlayPalette = OverlayPalette {
    dark: false,
    bg: Rgba::new(0xFC, 0xFD, 0xFE, 0xF4),
    border: Rgba::new(0x10, 0x18, 0x28, 0x20),
    divider: Rgba::new(0x10, 0x18, 0x28, 0x18),
    hover: Rgba::new(0x10, 0x18, 0x28, 0x0F),
    active: Rgba::new(0x25, 0x89, 0xFF, 0x1F),
    grip: Rgba::new(0x10, 0x18, 0x28, 0x3A),
    icon: Rgba::new(0x18, 0x1C, 0x24, 0xFF),
    icon_disabled: Rgba::new(0x10, 0x18, 0x28, 0x3C),
    key_bg: Rgba::new(0x10, 0x18, 0x28, 0x12),
    key_text: Rgba::new(0x11, 0x18, 0x27, 0xFF),
    text_primary: Rgba::new(0x0F, 0x17, 0x2A, 0xFF),
    text_secondary: Rgba::new(0x33, 0x41, 0x55, 0xFF),
    text_hint: Rgba::new(0x52, 0x5E, 0x70, 0xFF),
    surface: Rgba::new(0x10, 0x18, 0x28, 0x08),
    surface_border: Rgba::new(0x10, 0x18, 0x28, 0x16),
    input_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0xFF),
};

pub const OVERLAY_DARK: OverlayPalette = OverlayPalette {
    dark: true,
    bg: Rgba::new(0x18, 0x1B, 0x22, 0xF0),
    border: Rgba::new(0xFF, 0xFF, 0xFF, 0x24),
    divider: Rgba::new(0xFF, 0xFF, 0xFF, 0x1A),
    hover: Rgba::new(0xFF, 0xFF, 0xFF, 0x14),
    active: Rgba::new(0x3B, 0x95, 0xFF, 0x38),
    grip: Rgba::new(0xFF, 0xFF, 0xFF, 0x42),
    icon: Rgba::new(0xF3, 0xF6, 0xFA, 0xFF),
    icon_disabled: Rgba::new(0xFF, 0xFF, 0xFF, 0x3A),
    key_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0x1C),
    key_text: Rgba::new(0xFA, 0xFC, 0xFF, 0xFF),
    text_primary: Rgba::new(0xFA, 0xFC, 0xFF, 0xFF),
    text_secondary: Rgba::new(0xE2, 0xE8, 0xF0, 0xFF),
    text_hint: Rgba::new(0xC4, 0xCE, 0xDC, 0xFF),
    surface: Rgba::new(0xFF, 0xFF, 0xFF, 0x0C),
    surface_border: Rgba::new(0xFF, 0xFF, 0xFF, 0x22),
    input_bg: Rgba::new(0x2B, 0x2F, 0x38, 0xFF),
};

static OVERLAY_IS_DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 切换截图浮层的深浅色板（随材质配置一起同步，见 `appearance::set_active_config`）。
#[cfg_attr(test, allow(dead_code))]
pub fn set_overlay_dark(dark: bool) {
    OVERLAY_IS_DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

/// 当前截图浮层色板。
#[inline]
pub fn ov() -> &'static OverlayPalette {
    if OVERLAY_IS_DARK.load(std::sync::atomic::Ordering::Relaxed) {
        &OVERLAY_DARK
    } else {
        &OVERLAY_LIGHT
    }
}

impl OverlayPalette {
    /// 供提示气泡等沿用 `UiPalette` 接口的组件使用的等价调色板。
    pub fn ui(&self) -> UiPalette {
        let mut p = UiPalette::resolve(self.dark, false, 100);
        p.toolbar_bg = self.bg;
        p.border = self.border;
        p.hover = self.hover;
        p.active_bg = self.active;
        p.text_primary = self.text_primary;
        p.key_bg = self.key_bg;
        p.icon_disabled = self.icon_disabled;
        p
    }
}

/// 全局统一主题色板（主截图工具栏、长截图工具栏、录屏工具栏、放大镜与提示气泡共用）
pub const ACCENT: Rgba = Rgba::new(0x25, 0x89, 0xFF, 0xFF);
pub const ACCENT_SOFT: Rgba = Rgba::new(0x25, 0x89, 0xFF, 0x66);
pub const CONTRAST_OUTLINE: Rgba = Rgba::new(0x00, 0x00, 0x00, 0x8C);
pub const WHITE: Rgba = Rgba::new(0xFF, 0xFF, 0xFF, 0xFF);

pub const TOOLBAR_BG: Rgba = Rgba::new(0xFF, 0xFF, 0xFF, 0xFA);
pub const TOOLBAR_BORDER: Rgba = Rgba::new(0xE2, 0xE6, 0xED, 0xFF);
pub const TOOLBAR_HOVER: Rgba = Rgba::new(0xEE, 0xF1, 0xF6, 0xFF);
pub const TOOLBAR_ACTIVE: Rgba = Rgba::new(0xE6, 0xF0, 0xFF, 0xFF);
pub const TOOLBAR_GRIP: Rgba = Rgba::new(0xC2, 0xC8, 0xD4, 0xFF);
pub const TOOLBAR_ICON: Rgba = Rgba::new(0x1F, 0x23, 0x29, 0xFF);
pub const TOOLBAR_ICON_DISABLED: Rgba = Rgba::new(0xC5, 0xCB, 0xD6, 0xFF);
pub const TOOLTIP_KEY_BG: Rgba = Rgba::new(0xE2, 0xE4, 0xE9, 0xFF);

pub const DANGER: Rgba = Rgba::new(0xE0, 0x3A, 0x3A, 0xFF);
pub const DANGER_SOFT: Rgba = Rgba::new(0xFD, 0xEC, 0xEC, 0xFF);
pub const DANGER_BTN_BG: Rgba = Rgba::new(0xF0, 0x5B, 0x5B, 0xFF);
pub const DANGER_BTN_HOVER: Rgba = Rgba::new(0xE0, 0x3A, 0x3A, 0xFF);
/// 进行中按钮的底色：比强调色深，白字在底色与填充上都清晰。
pub const ACCENT_TRACK: Rgba = Rgba::new(0x1B, 0x4F, 0x93, 0xFF);
pub const ACCENT_HOVER: Rgba = Rgba::new(0x19, 0x76, 0xEB, 0xFF);
pub const SUCCESS_GREEN: Rgba = Rgba::new(0x63, 0xD4, 0x4A, 0xFF);
pub const SUCCESS_SOFT: Rgba = Rgba::new(0xE8, 0xF8, 0xEC, 0xFF);
pub const SUCCESS_TEXT: Rgba = Rgba::new(0x1E, 0x8E, 0x3E, 0xFF);

pub const PANEL_CANVAS_BG: Rgba = Rgba::new(0xF5, 0xF6, 0xF8, 0xFF);
pub const PANEL_DIVIDER: Rgba = Rgba::new(0xEE, 0xF0, 0xF4, 0xFF);
pub const CONTROL_BORDER: Rgba = Rgba::new(0xD8, 0xDE, 0xE8, 0xFF);

pub const TEXT_PRIMARY: Rgba = Rgba::new(0xF5, 0xF7, 0xFA, 0xFF);
pub const TEXT_HINT: Rgba = Rgba::new(0x78, 0x82, 0x94, 0xFF);
pub const TEXT_MUTED: Rgba = Rgba::new(0x52, 0x5B, 0x6A, 0xFF);

/// 全局字体族与基准字号（按显示器 DPI 缩放；优先 Microsoft YaHei UI 保证中英混排基线与字重统一）
pub const FONT_UI_FAMILY: &str = "Microsoft YaHei UI";
pub const FONT_MONO_FAMILY: &str = "Consolas";
pub const FONT_SIZE_UI_TITLE: f32 = 20.5;
pub const FONT_SIZE_UI_BODY: f32 = 14.0;
pub const FONT_SIZE_UI_REGULAR: f32 = 13.0;
pub const FONT_SIZE_UI_SEMIBOLD: f32 = 13.0;
pub const FONT_SIZE_UI_VALUE: f32 = 15.0;
pub const FONT_SIZE_UI_CAPTION: f32 = 11.5;
pub const FONT_SIZE_MONO_SEMIBOLD: f32 = 13.0;
pub const FONT_SIZE_MONO_REGULAR: f32 = 12.0;

/// 所有工具栏（主截图 / 长截图 / 录屏）共享的布局、圆角、线宽与图标缩放规范。
/// 后续调整工具栏外观风格，只需修改此配置即可全局同步生效。
#[derive(Debug, Clone, Copy)]
pub struct ToolbarTheme {
    pub scale: f32,
    pub pad_x: i32,
    pub pad_y: i32,
    pub grip_w: i32,
    pub btn_size: i32,
    pub gap: i32,
    pub divider_w: i32,
    pub bar_h: i32,
    pub margin: i32,
    pub bar_radius: f32,
    pub btn_radius: f32,
    pub border_width: f32,
    /// 与主工具栏完全一致的图标绘制倍率（1.24x）
    pub icon_scale: f32,
    pub tooltip_h: i32,
    pub tooltip_radius: f32,
    pub tooltip_gap: i32,
    pub tooltip_pad_x: i32,
    pub tooltip_key_h: i32,
    pub tooltip_key_radius: f32,
    pub popover_radius: f32,
    pub popover_pad: i32,
    pub popover_title_h: i32,
    pub popover_row_h: i32,
    pub popover_row_gap: i32,
    pub popover_arrow_h: f32,
    pub popover_arrow_half_w: f32,
    pub popover_shadow_pad: i32,
    pub popover_gap: i32,
}

impl ToolbarTheme {
    pub fn for_scale(scale: f32) -> Self {
        let s = scale.clamp(1.0, 3.0);
        // v0.6.3：整体收紧约 15%，按钮 32、图标约 20 DIP，更接近系统原生浮动工具栏的密度。
        let pad_x = (6.0 * s).round() as i32;
        let pad_y = (5.0 * s).round() as i32;
        let grip_w = (14.0 * s).round() as i32;
        let btn_size = (32.0 * s).round() as i32;
        let gap = (2.0 * s).round() as i32;
        let divider_w = (9.0 * s).round() as i32;
        Self {
            scale: s,
            pad_x,
            pad_y,
            grip_w,
            btn_size,
            gap,
            divider_w,
            bar_h: pad_y * 2 + btn_size,
            margin: (8.0 * s).round() as i32,
            bar_radius: 11.0 * s,
            btn_radius: 7.0 * s,
            border_width: 1.0,
            icon_scale: s * 1.04,
            tooltip_h: (26.0 * s).round() as i32,
            tooltip_radius: 7.0 * s,
            tooltip_gap: (7.0 * s).round() as i32,
            tooltip_pad_x: (9.0 * s).round() as i32,
            tooltip_key_h: (17.0 * s).round() as i32,
            tooltip_key_radius: 4.0 * s,
            popover_radius: 10.0 * s,
            popover_pad: (5.0 * s).round() as i32,
            popover_title_h: (22.0 * s).round() as i32,
            // 行高由字号+固有空白推导（Compact 档，13 字号时 28，与改造前一致）。
            popover_row_h: button_height(TextStyle::UiSemibold, PadDensity::Compact, s),
            popover_row_gap: (1.0 * s).round() as i32,
            popover_arrow_h: 5.5 * s,
            popover_arrow_half_w: 5.5 * s,
            popover_shadow_pad: (14.0 * s).round() as i32,
            popover_gap: (4.0 * s).round() as i32,
        }
    }
}

/// 设置中心、截图历史等独立面板窗口共享的布局与圆角规范（与主工具栏共享全局色板）。
#[derive(Debug, Clone, Copy)]
pub struct PanelTheme {
    pub scale: f32,
    pub sidebar_w: i32,
    pub content_pad: i32,
    pub card_radius: f32,
    pub card_pad_x: i32,
    pub card_pad_y: i32,
    pub row_h: i32,
    pub ctrl_radius: f32,
    pub btn_h: i32,
    pub dropdown_w: i32,
    pub dropdown_h: i32,
}

impl PanelTheme {
    pub fn for_scale(scale: f32) -> Self {
        let s = scale.clamp(1.0, 3.0);
        Self {
            scale: s,
            sidebar_w: (206.0 * s).round() as i32,
            content_pad: (26.0 * s).round() as i32,
            card_radius: 12.0 * s,
            card_pad_x: (22.0 * s).round() as i32,
            card_pad_y: (14.0 * s).round() as i32,
            row_h: (54.0 * s).round() as i32,
            ctrl_radius: 7.0 * s,
            // 按钮高由字号+固有空白推导（Comfortable 档，14 字号时 36，与改造前一致）。
            btn_h: button_height(TextStyle::UiBody, PadDensity::Comfortable, s),
            dropdown_w: (236.0 * s).round() as i32,
            dropdown_h: button_height(TextStyle::UiBody, PadDensity::Comfortable, s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_preserves_opaque_primary_text_and_scales_glass_alpha() {
        let light_low = UiPalette::resolve(false, true, 15);
        let light_high = UiPalette::resolve(false, true, 95);
        assert_eq!(light_low.text_primary.a, 255);
        assert_eq!(light_high.text_primary.a, 255);
        assert!(light_low.canvas_bg.a < light_high.canvas_bg.a);
        assert!(light_low.toolbar_bg.a < light_high.toolbar_bg.a);

        let dark_solid = UiPalette::resolve(true, false, 68);
        assert!(dark_solid.is_dark);
        assert_eq!(dark_solid.canvas_bg.a, 255);
        assert_eq!(dark_solid.text_primary.a, 255);
    }

    #[test]
    fn material_windows_thin_their_own_fill() {
        for dark in [false, true] {
            for opacity in [15, 35, 95] {
                let raw = UiPalette::resolve(dark, true, opacity);
                let thin = raw.on_material();
                for (r, t) in [
                    (raw.canvas_bg, thin.canvas_bg),
                    (raw.card_bg, thin.card_bg),
                    (raw.toolbar_bg, thin.toolbar_bg),
                    (raw.pill_bg, thin.pill_bg),
                ] {
                    assert_eq!(t.a, (r.a as f32 * 0.2).round() as u8);
                    // 分层窗口里全透明的像素点不中。
                    assert!(t.a > 0);
                }
                assert_eq!(thin.text_primary, raw.text_primary);
            }
        }
    }

    #[test]
    fn theme_mode_round_trip() {
        for mode in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System] {
            assert_eq!(ThemeMode::from_key(mode.as_key()), mode);
        }
        assert_eq!(ThemeMode::from_key("unexpected"), ThemeMode::Light);
    }
}
