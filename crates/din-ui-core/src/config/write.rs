//! 写成 TOML 文本。

use super::keys::{
    arrow_style_key, format_hex_rgb, line_style_key, mosaic_effect_key, shape_kind_key,
    step_format_key, stroke_mode_key,
};
use super::store::END_MARK;
use super::AppConfig;

pub fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

impl AppConfig {
    /// 导出脱敏配置（清除 AI API Key，适合备份分享）。
    pub fn to_toml_string_redacted(&self) -> String {
        let mut copy = self.clone();
        copy.ai_ocr_api_key.clear();
        copy.to_toml_string()
    }

    /// 供用户导出的配置，默认不带 AI Key。
    pub fn export_toml(&self, with_api_key: bool) -> String {
        if with_api_key {
            self.to_toml_string()
        } else {
            self.to_toml_string_redacted()
        }
    }

    pub fn to_toml_string(&self) -> String {
        let mut out = String::new();
        out.push_str("# Din 配置文件\n");
        out.push_str(&format!("auto_save = {}\n", self.auto_save));
        out.push_str(&format!("save_dir = \"{}\"\n", escape_toml(&self.save_dir)));
        out.push_str(&format!(
            "file_prefix = \"{}\"\n",
            escape_toml(&self.file_prefix)
        ));
        out.push_str(&format!(
            "save_name_format = \"{}\"\n",
            escape_toml(&self.save_name_format)
        ));
        out.push_str(&format!(
            "pin_card_style = \"{}\"\n",
            escape_toml(&self.pin_card_style)
        ));
        out.push_str(&format!(
            "pin_glow_color = \"{}\"\n",
            escape_toml(&self.pin_glow_color)
        ));
        out.push_str(&format!(
            "pin_glow_thickness = {}\n",
            self.pin_glow_thickness
        ));
        out.push_str(&format!(
            "pin_glow_brightness = {}\n",
            self.pin_glow_brightness
        ));
        out.push_str(&format!(
            "pin_glow_display = \"{}\"\n",
            escape_toml(&self.pin_glow_display)
        ));
        out.push_str(&format!(
            "pin_double_click = \"{}\"\n",
            escape_toml(&self.pin_double_click)
        ));
        out.push_str(&format!(
            "pin_default_topmost = {}\n",
            self.pin_default_topmost
        ));
        out.push_str(&format!("restore_pins = {}\n", self.restore_pins));
        out.push_str(&format!("popup_elevation = {}\n", self.popup_elevation));
        out.push_str(&format!(
            "ocr_engine = \"{}\"\n",
            escape_toml(&self.ocr_engine)
        ));
        out.push_str(&format!(
            "translate_engine = \"{}\"\n",
            escape_toml(&self.translate_engine)
        ));
        out.push_str(&format!(
            "ocr_fallback_windows = {}\n",
            self.ocr_fallback_windows
        ));
        out.push_str(&format!(
            "local_ocr_bridge = \"{}\"\n",
            escape_toml(&self.local_ocr_bridge)
        ));
        out.push_str(&format!(
            "local_ocr_exe = \"{}\"\n",
            escape_toml(&self.local_ocr_exe)
        ));
        out.push_str(&format!(
            "local_ocr_dir = \"{}\"\n",
            escape_toml(&self.local_ocr_dir)
        ));
        out.push_str(&format!(
            "pp_ocr_worker = \"{}\"\n",
            escape_toml(&self.pp_ocr_worker)
        ));
        out.push_str(&format!(
            "pp_ocr_models = \"{}\"\n",
            escape_toml(&self.pp_ocr_models)
        ));
        out.push_str(&format!(
            "ai_ocr_protocol = \"{}\"\n",
            escape_toml(&self.ai_ocr_protocol)
        ));
        out.push_str(&format!(
            "ai_ocr_endpoint = \"{}\"\n",
            escape_toml(&self.ai_ocr_endpoint)
        ));
        out.push_str(&format!(
            "ai_ocr_model = \"{}\"\n",
            escape_toml(&self.ai_ocr_model)
        ));
        out.push_str(&format!(
            "ai_ocr_api_key = \"{}\"\n",
            escape_toml(&self.ai_ocr_api_key)
        ));
        out.push_str(&format!("auto_start = {}\n", self.auto_start));
        out.push_str(&format!("run_as_admin = {}\n", self.run_as_admin));
        out.push_str(&format!("admin_auto_start = {}\n", self.admin_auto_start));
        out.push_str(&format!(
            "show_floating_dock = {}\n",
            self.show_floating_dock
        ));
        out.push_str(&format!(
            "floating_dock_layout = \"{}\"\n",
            escape_toml(&self.floating_dock_layout)
        ));
        out.push_str(&format!("auto_check_update = {}\n", self.auto_check_update));
        out.push_str(&format!(
            "update_channel = \"{}\"\n",
            self.update_channel.key()
        ));
        if !self.ignored_update_version.trim().is_empty() {
            out.push_str(&format!(
                "ignored_update_version = \"{}\"\n",
                escape_toml(&self.ignored_update_version)
            ));
        }
        out.push_str(&format!(
            "show_shortcut_guide = {}\n",
            self.show_shortcut_guide
        ));
        out.push_str(&format!(
            "default_window_snap = {}\n",
            self.default_window_snap
        ));
        out.push_str(&format!("history_limit = {}\n", self.history_limit));
        out.push_str(&format!(
            "record_format = \"{}\"\n",
            escape_toml(&self.record_format)
        ));
        out.push_str(&format!("record_fps = {}\n", self.record_fps));
        out.push_str(&format!(
            "material_kind = \"{}\"\n",
            escape_toml(&self.material_kind)
        ));
        out.push_str(&format!("language = \"{}\"\n", escape_toml(&self.language)));
        out.push_str(&format!(
            "theme_mode = \"{}\"\n",
            escape_toml(&self.theme_mode)
        ));
        out.push_str(&format!("material_blur = {}\n", self.material_blur));
        out.push_str(&format!("material_opacity = {}\n", self.material_opacity));
        out.push_str(&format!(
            "material_tint = \"{}\"\n",
            escape_toml(&self.material_tint)
        ));
        out.push_str(&format!(
            "material_tint_strength = {}\n",
            self.material_tint_strength
        ));
        out.push_str(&format!("material_overlay = {}\n", self.material_overlay));
        out.push_str(&format!(
            "material_saturation = {}\n",
            self.material_saturation
        ));
        out.push_str(&format!(
            "material_brightness = {}\n",
            self.material_brightness
        ));
        out.push_str(&format!(
            "material_luminosity = {}\n",
            self.material_luminosity
        ));
        out.push_str(&format!("material_shadow = {}\n", self.material_shadow));
        out.push_str(&format!(
            "material_blend_policy = \"{}\"\n",
            escape_toml(&self.material_blend_policy)
        ));
        out.push_str(&format!(
            "material_edge_thickness = {}\n",
            self.material_edge_thickness
        ));
        out.push_str(&format!(
            "material_edge_light = {}\n",
            self.material_edge_light
        ));
        out.push_str(&format!(
            "material_edge_intensity = {}\n",
            self.material_edge_intensity
        ));
        out.push_str(&format!(
            "material_style_thickness = {}\n",
            self.material_style_thickness
        ));
        out.push_str(&format!(
            "material_style_accent = {}\n",
            self.material_style_accent
        ));
        out.push_str(&format!(
            "material_style_fill = {}\n",
            self.material_style_fill
        ));
        out.push_str(&format!(
            "dark_material_kind = \"{}\"\n",
            escape_toml(&self.dark_material_kind)
        ));
        out.push_str(&format!(
            "dark_material_blur = {}\n",
            self.dark_material_blur
        ));
        out.push_str(&format!(
            "dark_material_opacity = {}\n",
            self.dark_material_opacity
        ));
        out.push_str(&format!(
            "dark_material_tint = \"{}\"\n",
            escape_toml(&self.dark_material_tint)
        ));
        out.push_str(&format!(
            "dark_material_tint_strength = {}\n",
            self.dark_material_tint_strength
        ));
        out.push_str(&format!(
            "dark_material_overlay = {}\n",
            self.dark_material_overlay
        ));
        out.push_str(&format!(
            "dark_material_saturation = {}\n",
            self.dark_material_saturation
        ));
        out.push_str(&format!(
            "dark_material_brightness = {}\n",
            self.dark_material_brightness
        ));
        out.push_str(&format!(
            "dark_material_luminosity = {}\n",
            self.dark_material_luminosity
        ));
        out.push_str(&format!(
            "dark_material_shadow = {}\n",
            self.dark_material_shadow
        ));
        out.push_str(&format!(
            "dark_material_blend_policy = \"{}\"\n",
            escape_toml(&self.dark_material_blend_policy)
        ));
        out.push_str(&format!(
            "dark_material_edge_thickness = {}\n",
            self.dark_material_edge_thickness
        ));
        out.push_str(&format!(
            "dark_material_edge_light = {}\n",
            self.dark_material_edge_light
        ));
        out.push_str(&format!(
            "dark_material_edge_intensity = {}\n",
            self.dark_material_edge_intensity
        ));
        out.push_str(&format!(
            "dark_material_style_thickness = {}\n",
            self.dark_material_style_thickness
        ));
        out.push_str(&format!(
            "dark_material_style_accent = {}\n",
            self.dark_material_style_accent
        ));
        out.push_str(&format!(
            "dark_material_style_fill = {}\n",
            self.dark_material_style_fill
        ));
        out.push_str(&format!(
            "hotkey_capture = \"{}\"\n",
            escape_toml(&self.hotkey_capture)
        ));
        if !self.hotkey_capture_extra.is_empty() {
            out.push_str(&format!(
                "hotkey_capture_extra = \"{}\"\n",
                escape_toml(&self.hotkey_capture_extra.join("|"))
            ));
        }
        out.push_str(&format!(
            "hotkey_quick_copy = \"{}\"\n",
            escape_toml(&self.hotkey_quick_copy)
        ));
        out.push_str(&format!(
            "hotkey_pin = \"{}\"\n",
            escape_toml(&self.hotkey_pin)
        ));
        out.push_str(&format!(
            "hotkey_toggle_pins = \"{}\"\n",
            escape_toml(&self.hotkey_toggle_pins)
        ));
        out.push_str(&format!(
            "hotkey_screen_draw = \"{}\"\n",
            escape_toml(&self.hotkey_screen_draw)
        ));
        if !self.recent_colors.is_empty() {
            out.push_str(&format!(
                "recent_colors = \"{}\"\n",
                escape_toml(&self.recent_colors.join("|"))
            ));
        }
        if let Some(r) = self.last_selection {
            out.push_str(&format!(
                "last_selection = \"{},{},{},{}\"\n",
                r.x, r.y, r.width, r.height
            ));
        }
        let a = &self.annotation;
        let palette_csv = a
            .palette
            .iter()
            .map(|&c| format_hex_rgb(c))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!("anno_palette = \"{palette_csv}\"\n"));
        out.push_str(&format!("anno_color = \"{}\"\n", format_hex_rgb(a.color)));
        out.push_str(&format!("anno_thickness = {}\n", a.thickness));
        out.push_str(&format!(
            "anno_shape_kind = \"{}\"\n",
            shape_kind_key(a.shape_kind)
        ));
        out.push_str(&format!("anno_shape_filled = {}\n", a.shape_filled));
        out.push_str(&format!(
            "anno_shape_corner_radius = {}\n",
            a.shape_corner_radius
        ));
        out.push_str(&format!(
            "anno_line_style = \"{}\"\n",
            line_style_key(a.line_style)
        ));
        out.push_str(&format!(
            "anno_arrow_style = \"{}\"\n",
            arrow_style_key(a.arrow_style)
        ));
        out.push_str(&format!("anno_text_size = {}\n", a.text_size));
        out.push_str(&format!("anno_text_bold = {}\n", a.text_bold));
        out.push_str(&format!("anno_text_italic = {}\n", a.text_italic));
        out.push_str(&format!("anno_text_outline = {}\n", a.text_outline));
        out.push_str(&format!(
            "anno_step_format = \"{}\"\n",
            step_format_key(a.step_format)
        ));
        out.push_str(&format!("anno_step_size = {}\n", a.step_size));
        out.push_str(&format!(
            "anno_mosaic_mode = \"{}\"\n",
            stroke_mode_key(a.mosaic_mode)
        ));
        out.push_str(&format!(
            "anno_mosaic_effect = \"{}\"\n",
            mosaic_effect_key(a.mosaic_effect)
        ));
        out.push_str(&format!("anno_mosaic_strength = {}\n", a.mosaic_strength));
        out.push_str(&format!(
            "anno_mosaic_brush_size = {}\n",
            a.mosaic_brush_size
        ));
        out.push_str(&format!(
            "anno_eraser_mode = \"{}\"\n",
            stroke_mode_key(a.eraser_mode)
        ));
        out.push_str(&format!("anno_eraser_size = {}\n", a.eraser_size));
        out.push_str(&format!(
            "anno_watermark_text = \"{}\"\n",
            escape_toml(&a.watermark_text)
        ));
        out.push_str(&format!(
            "anno_watermark_color = \"{}\"\n",
            format_hex_rgb(a.watermark_color)
        ));
        out.push_str(&format!("anno_watermark_size = {}\n", a.watermark_size));
        out.push_str(&format!(
            "anno_watermark_opacity = {}\n",
            a.watermark_opacity
        ));
        out.push_str(&format!("anno_watermark_angle = {}\n", a.watermark_angle));
        out.push_str(&format!(
            "anno_watermark_spacing = {}\n",
            a.watermark_spacing
        ));
        out.push_str(&format!(
            "anno_arrow_group_polyline = {}\n",
            a.arrow_group_polyline
        ));
        out.push_str(&format!(
            "anno_text_group_watermark = {}\n",
            a.text_group_watermark
        ));
        out.push_str(END_MARK);
        out
    }
}
