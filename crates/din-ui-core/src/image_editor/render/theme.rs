//! 编辑器配色。

use super::ED;
use crate::theme::{
    ACCENT, CONTROL_BORDER, TEXT_HINT, TEXT_MUTED, TOOLBAR_ACTIVE, TOOLBAR_BORDER, TOOLBAR_HOVER,
    TOOLBAR_ICON, TOOLBAR_ICON_DISABLED,
};
use din_core::Rgba;

/// 编辑器各部位配色，随深浅主题切换；每次渲染前由 [`refresh_editor_theme`] 更新。
#[derive(Clone, Copy)]
pub struct EdTheme {
    pub chrome_bg: Rgba,
    pub canvas_bg: Rgba,
    pub canvas_dot: Rgba,
    pub bar_bg: Rgba,
    pub border: Rgba,
    pub control_border: Rgba,
    pub hover: Rgba,
    pub active: Rgba,
    pub icon: Rgba,
    pub icon_disabled: Rgba,
    pub text_muted: Rgba,
    pub text_hint: Rgba,
}

pub const ED_LIGHT: EdTheme = EdTheme {
    chrome_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0xFF),
    canvas_bg: Rgba::new(0xF4, 0xF6, 0xF9, 0xFF),
    canvas_dot: Rgba::new(0xD6, 0xDB, 0xE4, 0xFF),
    bar_bg: Rgba::new(0xFF, 0xFF, 0xFF, 0xFA),
    border: TOOLBAR_BORDER,
    control_border: CONTROL_BORDER,
    hover: TOOLBAR_HOVER,
    active: TOOLBAR_ACTIVE,
    icon: TOOLBAR_ICON,
    icon_disabled: TOOLBAR_ICON_DISABLED,
    text_muted: TEXT_MUTED,
    text_hint: TEXT_HINT,
};

pub const ED_DARK: EdTheme = EdTheme {
    chrome_bg: Rgba::new(0x1C, 0x20, 0x28, 0xFF),
    canvas_bg: Rgba::new(0x14, 0x17, 0x1D, 0xFF),
    canvas_dot: Rgba::new(0x2A, 0x30, 0x3B, 0xFF),
    bar_bg: Rgba::new(0x25, 0x2A, 0x35, 0xFA),
    border: Rgba::new(0x33, 0x3A, 0x48, 0xFF),
    control_border: Rgba::new(0x42, 0x4B, 0x5C, 0xFF),
    hover: Rgba::new(0x2F, 0x36, 0x46, 0xFF),
    active: Rgba::new(0x1C, 0x3B, 0x63, 0xFF),
    icon: Rgba::new(0xE8, 0xEC, 0xF2, 0xFF),
    icon_disabled: Rgba::new(0x52, 0x5D, 0x70, 0xFF),
    text_muted: Rgba::new(0x9A, 0xA6, 0xB8, 0xFF),
    text_hint: Rgba::new(0x7E, 0x8A, 0x9E, 0xFF),
};

#[inline]
pub fn ed() -> EdTheme {
    ED.with(|c| c.get())
}

/// 按当前深浅主题刷新编辑器配色。
pub fn refresh_editor_theme() {
    let dark = crate::appearance::active_palette(false).is_dark;
    ED.with(|c| c.set(if dark { ED_DARK } else { ED_LIGHT }));
}

/// 编辑器工具按钮图标色：与 `toolbar_icon_color` 相同的规则，但跟随主题。
pub fn icon_color(active: bool, disabled: bool) -> Rgba {
    if active {
        ACCENT
    } else if disabled {
        ed().icon_disabled
    } else {
        ed().icon
    }
}

pub const STRIP_FILL: Rgba = Rgba::new(0xFF, 0x4D, 0x4F, 0x3A);

pub const STRIP_BORDER: Rgba = Rgba::new(0xF5, 0x4A, 0x4E, 0xDC);

pub const CROP_MASK: Rgba = Rgba::new(0x10, 0x14, 0x1E, 0x62);
