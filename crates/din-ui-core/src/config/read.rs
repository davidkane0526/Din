//! 从 TOML 文本读取，兼容旧版字段。

use super::keys::{
    parse_arrow_style, parse_hex_rgb, parse_line_style, parse_mosaic_effect, parse_shape_kind,
    parse_step_format, parse_stroke_mode,
};
use super::material::{
    DEFAULT_STYLE_ACCENT, MATERIAL_BLEND_POLICY_KEYS, MATERIAL_KIND_KEYS, MATERIAL_TINT_KEYS,
};
use super::{normalize_extra_capture_hotkeys, AppConfig};
use crate::update::UpdateChannel;
use din_core::MAX_EXTRA_CAPTURE_HOTKEYS;
use din_core::{PhysicalRect, Rgba, PLUGIN_PREFIX};

pub fn unescape_toml(raw: &str) -> String {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed);
    inner.replace("\\\"", "\"").replace("\\\\", "\\")
}

impl AppConfig {
    /// 解析本机已有的配置。没写界面语言说明是加入双语之前的版本留下的，那时只有中文，
    /// 升级后保持中文，不因为系统语言是英文就突然变样。
    pub fn from_toml_str(src: &str) -> Self {
        Self::from_toml_str_with_language(src, "zh")
    }

    /// 导入一份导出的配置，文件里没写界面语言时沿用当前的。
    ///
    /// 默认导出的文件不带 AI Key，导入回来不能把本机的 Key 清掉；但服务地址不同时不沿用，
    /// 以免把 Key 发给别人的服务器。
    pub fn import_toml(&self, src: &str) -> Self {
        let mut cfg = Self::from_toml_str_with_language(src, &self.language);
        let same_service = cfg.ai_ocr_endpoint == self.ai_ocr_endpoint
            && cfg.ai_ocr_protocol == self.ai_ocr_protocol;
        if cfg.ai_ocr_api_key.is_empty() && same_service {
            cfg.ai_ocr_api_key.clone_from(&self.ai_ocr_api_key);
        }
        cfg
    }

    /// 解析配置；文件里没写界面语言时用 `fallback_language`（导入旧配置时传当前语言）。
    pub fn from_toml_str_with_language(src: &str, fallback_language: &str) -> Self {
        let mut cfg = Self {
            language: fallback_language.into(),
            ..Self::default()
        };
        // 旧版配置只有一套材质参数：没写深色那套时沿用浅色的设置。
        let mut dark_seen = [false; 4];
        // [浅色, 深色]：旧配置里选的是「经典」样式。
        let mut classic_style = [false; 2];
        for raw in src.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "auto_save" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.auto_save = b;
                    }
                }
                "auto_start" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.auto_start = b;
                    }
                }
                "run_as_admin" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.run_as_admin = b;
                    }
                }
                "admin_auto_start" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.admin_auto_start = b;
                    }
                }
                "show_floating_dock" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.show_floating_dock = b;
                    }
                }
                "floating_dock_layout" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "vertical" | "horizontal") {
                        cfg.floating_dock_layout = s;
                    }
                }
                "show_shortcut_guide" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.show_shortcut_guide = b;
                    }
                }
                "default_window_snap" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.default_window_snap = b;
                    }
                }
                "history_limit" => {
                    if let Ok(n) = val.parse::<usize>() {
                        cfg.history_limit = n.clamp(5, 500);
                    }
                }
                "record_format" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "mp4" | "gif") {
                        cfg.record_format = s;
                    }
                }
                "record_fps" => {
                    if let Ok(n) = val.parse::<u32>() {
                        if matches!(n, 15 | 24 | 30 | 60) {
                            cfg.record_fps = n;
                        }
                    }
                }
                "material_kind" => {
                    let s = unescape_toml(val);
                    if MATERIAL_KIND_KEYS.contains(&s.as_str()) {
                        cfg.material_kind = s;
                    }
                }
                "dark_material_kind" => {
                    let s = unescape_toml(val);
                    if MATERIAL_KIND_KEYS.contains(&s.as_str()) {
                        cfg.dark_material_kind = s;
                        dark_seen[0] = true;
                    }
                }
                "material_tint" => {
                    let s = unescape_toml(val);
                    if MATERIAL_TINT_KEYS.contains(&s.as_str()) {
                        cfg.material_tint = s;
                    }
                }
                "dark_material_tint" => {
                    let s = unescape_toml(val);
                    if MATERIAL_TINT_KEYS.contains(&s.as_str()) {
                        cfg.dark_material_tint = s;
                        dark_seen[3] = true;
                    }
                }
                "dark_material_blur" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_blur = n.clamp(0, 100);
                        dark_seen[1] = true;
                    }
                }
                "dark_material_opacity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_opacity = n.clamp(15, 95);
                        dark_seen[2] = true;
                    }
                }
                "language" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "system" | "zh" | "en") {
                        cfg.language = s;
                    }
                }
                "theme_mode" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "light" | "dark" | "system") {
                        cfg.theme_mode = s;
                    }
                }
                "material_blur" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_blur = n.clamp(0, 100);
                    }
                }
                "material_opacity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_opacity = n.clamp(15, 95);
                    }
                }
                "material_tint_strength" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_tint_strength = n.clamp(0, 100);
                    }
                }
                "material_overlay" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_overlay = n.clamp(0, 100);
                    }
                }
                "material_saturation" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_saturation = n.clamp(0, 200);
                    }
                }
                "material_brightness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_brightness = n.clamp(0, 200);
                    }
                }
                "material_luminosity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_luminosity = n.clamp(0, 100);
                    }
                }
                "material_shadow" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_shadow = n.clamp(0, 100);
                    }
                }
                "material_blend_policy" => {
                    let s = unescape_toml(val);
                    if MATERIAL_BLEND_POLICY_KEYS.contains(&s.as_str()) {
                        cfg.material_blend_policy = s;
                    }
                }
                "dark_material_tint_strength" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_tint_strength = n.clamp(0, 100);
                    }
                }
                "dark_material_overlay" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_overlay = n.clamp(0, 100);
                    }
                }
                "dark_material_saturation" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_saturation = n.clamp(0, 200);
                    }
                }
                "dark_material_brightness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_brightness = n.clamp(0, 200);
                    }
                }
                "dark_material_luminosity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_luminosity = n.clamp(0, 100);
                    }
                }
                "dark_material_shadow" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_shadow = n.clamp(0, 100);
                    }
                }
                "dark_material_blend_policy" => {
                    let s = unescape_toml(val);
                    if MATERIAL_BLEND_POLICY_KEYS.contains(&s.as_str()) {
                        cfg.dark_material_blend_policy = s;
                    }
                }
                "material_edge_thickness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_edge_thickness = n.clamp(0, 16);
                    }
                }
                "material_edge_light" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_edge_light = n % 360;
                    }
                }
                "material_edge_intensity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_edge_intensity = n.clamp(0, 200);
                    }
                }
                "dark_material_edge_thickness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_edge_thickness = n.clamp(0, 16);
                    }
                }
                "dark_material_edge_light" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_edge_light = n % 360;
                    }
                }
                "dark_material_edge_intensity" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_edge_intensity = n.clamp(0, 200);
                    }
                }
                // 0.6.28 及更早可以选「经典」样式，新配置不再写这一项。
                "material_style_new" => {
                    classic_style[0] = val.parse::<bool>() == Ok(false);
                }
                "material_style_thickness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_style_thickness = n.min(100);
                    }
                }
                "material_style_accent" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_style_accent = n.min(100);
                    }
                }
                "material_style_fill" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.material_style_fill = n.min(100);
                    }
                }
                // 0.6.28 及更早可以选「经典」样式，新配置不再写这一项。
                "dark_material_style_new" => {
                    classic_style[1] = val.parse::<bool>() == Ok(false);
                }
                "dark_material_style_thickness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_style_thickness = n.min(100);
                    }
                }
                "dark_material_style_accent" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_style_accent = n.min(100);
                    }
                }
                "dark_material_style_fill" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.dark_material_style_fill = n.min(100);
                    }
                }
                "save_dir" => cfg.save_dir = unescape_toml(val),
                "file_prefix" => {
                    let s = unescape_toml(val);
                    if !s.is_empty() {
                        cfg.file_prefix = s;
                    }
                }
                "save_name_format" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "datetime" | "timestamp") {
                        cfg.save_name_format = s;
                    }
                }
                "pin_card_style" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "elevated" | "minimal") {
                        cfg.pin_card_style = s;
                    }
                }
                "pin_glow_color" => {
                    let s = unescape_toml(val);
                    if matches!(
                        s.as_str(),
                        "blue" | "cyan" | "purple" | "pink" | "orange" | "green" | "white"
                    ) {
                        cfg.pin_glow_color = s;
                    }
                }
                "pin_glow_thickness" => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.pin_glow_thickness = v.clamp(40, 250);
                    }
                }
                "pin_glow_brightness" => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.pin_glow_brightness = v.clamp(20, 200);
                    }
                }
                "pin_glow_display" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "always" | "hover") {
                        cfg.pin_glow_display = s;
                    }
                }
                "pin_double_click" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "close" | "reset" | "none") {
                        cfg.pin_double_click = s;
                    }
                }
                "pin_default_topmost" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.pin_default_topmost = b;
                    }
                }
                "popup_elevation" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.popup_elevation = b;
                    }
                }
                "restore_pins" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.restore_pins = b;
                    }
                }
                "ocr_engine" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "local" | "windows" | "pp_ocr" | "ai")
                        || s.starts_with(PLUGIN_PREFIX)
                    {
                        cfg.ocr_engine = s;
                    }
                }
                "translate_engine" => cfg.translate_engine = unescape_toml(val),
                "ocr_fallback_windows" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.ocr_fallback_windows = b;
                    }
                }
                "local_ocr_bridge" => cfg.local_ocr_bridge = unescape_toml(val),
                "local_ocr_exe" => cfg.local_ocr_exe = unescape_toml(val),
                "local_ocr_dir" => cfg.local_ocr_dir = unescape_toml(val),
                "pp_ocr_worker" => cfg.pp_ocr_worker = unescape_toml(val),
                "pp_ocr_models" => cfg.pp_ocr_models = unescape_toml(val),
                "ai_ocr_protocol" => {
                    let s = unescape_toml(val);
                    if matches!(s.as_str(), "openai" | "ollama" | "anthropic") {
                        cfg.ai_ocr_protocol = s;
                    }
                }
                "auto_check_update" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.auto_check_update = b;
                    }
                }
                "update_channel" => {
                    cfg.update_channel = UpdateChannel::from_key(&unescape_toml(val));
                }
                "ignored_update_version" => cfg.ignored_update_version = unescape_toml(val),
                "ai_ocr_endpoint" => cfg.ai_ocr_endpoint = unescape_toml(val),
                "ai_ocr_model" => cfg.ai_ocr_model = unescape_toml(val),
                "ai_ocr_api_key" => cfg.ai_ocr_api_key = unescape_toml(val),
                "hotkey_capture" => cfg.hotkey_capture = unescape_toml(val),
                "hotkey_capture_extra" => {
                    let s = unescape_toml(val);
                    cfg.hotkey_capture_extra = s
                        .split('|')
                        .map(str::trim)
                        .filter(|k| !k.is_empty())
                        .take(MAX_EXTRA_CAPTURE_HOTKEYS)
                        .map(ToString::to_string)
                        .collect();
                }
                "hotkey_quick_copy" => cfg.hotkey_quick_copy = unescape_toml(val),
                "hotkey_pin" => cfg.hotkey_pin = unescape_toml(val),
                "hotkey_toggle_pins" => cfg.hotkey_toggle_pins = unescape_toml(val),
                "hotkey_screen_draw" => cfg.hotkey_screen_draw = unescape_toml(val),
                "recent_colors" => {
                    let s = unescape_toml(val);
                    cfg.recent_colors = s
                        .split('|')
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .take(10)
                        .map(ToString::to_string)
                        .collect();
                }
                "last_selection" => {
                    let s = unescape_toml(val);
                    let parts: Vec<&str> = s.split(',').collect();
                    if parts.len() == 4 {
                        if let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                            parts[0].parse::<i32>(),
                            parts[1].parse::<i32>(),
                            parts[2].parse::<u32>(),
                            parts[3].parse::<u32>(),
                        ) {
                            if w > 0 && h > 0 {
                                cfg.last_selection = Some(PhysicalRect::new(x, y, w, h));
                            }
                        }
                    }
                }
                "anno_palette" => {
                    let s = unescape_toml(val);
                    let parsed: Vec<Rgba> =
                        s.split(',').filter_map(parse_hex_rgb).take(6).collect();
                    if parsed.len() == 6 {
                        cfg.annotation.palette.copy_from_slice(&parsed);
                    }
                }
                "anno_color" => {
                    if let Some(c) = parse_hex_rgb(&unescape_toml(val)) {
                        cfg.annotation.color = c;
                    }
                }
                "anno_thickness" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.thickness = n.clamp(1, 100);
                    }
                }
                "anno_shape_kind" => {
                    cfg.annotation.shape_kind = parse_shape_kind(&unescape_toml(val));
                }
                "anno_shape_filled" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.shape_filled = b;
                    }
                }
                "anno_shape_corner_radius" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.shape_corner_radius = n.min(200);
                    }
                }
                "anno_line_style" => {
                    cfg.annotation.line_style = parse_line_style(&unescape_toml(val));
                }
                "anno_arrow_style" => {
                    cfg.annotation.arrow_style = parse_arrow_style(&unescape_toml(val));
                }
                "anno_text_size" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.text_size = n.clamp(12, 80);
                    }
                }
                "anno_text_bold" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.text_bold = b;
                    }
                }
                "anno_text_italic" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.text_italic = b;
                    }
                }
                "anno_text_outline" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.text_outline = b;
                    }
                }
                "anno_step_format" => {
                    cfg.annotation.step_format = parse_step_format(&unescape_toml(val));
                }
                "anno_step_size" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.step_size = n.clamp(18, 90);
                    }
                }
                "anno_mosaic_mode" => {
                    cfg.annotation.mosaic_mode = parse_stroke_mode(&unescape_toml(val));
                }
                "anno_mosaic_effect" => {
                    cfg.annotation.mosaic_effect = parse_mosaic_effect(&unescape_toml(val));
                }
                "anno_mosaic_strength" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.mosaic_strength = n.clamp(4, 48);
                    }
                }
                "anno_mosaic_brush_size" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.mosaic_brush_size = n.clamp(6, 100);
                    }
                }
                "anno_eraser_mode" => {
                    cfg.annotation.eraser_mode = parse_stroke_mode(&unescape_toml(val));
                }
                "anno_eraser_size" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.eraser_size = n.clamp(6, 100);
                    }
                }
                "anno_watermark_text" => {
                    let s = unescape_toml(val);
                    if !s.trim().is_empty() {
                        cfg.annotation.watermark_text = s;
                    }
                }
                "anno_watermark_color" => {
                    if let Some(c) = parse_hex_rgb(&unescape_toml(val)) {
                        cfg.annotation.watermark_color = c;
                    }
                }
                "anno_watermark_size" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.watermark_size = n.clamp(12, 64);
                    }
                }
                "anno_watermark_opacity" => {
                    if let Ok(n) = val.parse::<u8>() {
                        cfg.annotation.watermark_opacity = n.clamp(5, 100);
                    }
                }
                "anno_watermark_angle" => {
                    if let Ok(n) = val.parse::<i32>() {
                        if matches!(n, -45 | -30 | 0 | 30) {
                            cfg.annotation.watermark_angle = n;
                        }
                    }
                }
                "anno_watermark_spacing" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.annotation.watermark_spacing = n.clamp(36, 240);
                    }
                }
                "anno_arrow_group_polyline" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.arrow_group_polyline = b;
                    }
                }
                "anno_text_group_watermark" => {
                    if let Ok(b) = val.parse::<bool>() {
                        cfg.annotation.text_group_watermark = b;
                    }
                }
                _ => {}
            }
        }
        cfg.hotkey_capture_extra =
            normalize_extra_capture_hotkeys(&cfg.hotkey_capture, cfg.hotkey_capture_extra);
        if !dark_seen[0] {
            cfg.dark_material_kind = cfg.material_kind.clone();
        }
        if !dark_seen[1] {
            cfg.dark_material_blur = cfg.material_blur;
        }
        if !dark_seen[2] {
            cfg.dark_material_opacity = cfg.material_opacity;
        }
        if !dark_seen[3] {
            cfg.dark_material_tint = cfg.material_tint.clone();
        }
        // 经典样式已去掉：浓度停在旧默认值 0 会让用户选过的色调消失，换成现在的默认浓度。
        for (dark, classic) in [false, true].into_iter().zip(classic_style) {
            if classic && cfg.material_set(dark).style_accent == 0 {
                cfg.set_material_style_accent(dark, DEFAULT_STYLE_ACCENT);
            }
        }
        cfg
    }
}
