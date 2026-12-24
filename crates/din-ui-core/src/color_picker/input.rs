//! 输入框编辑。

use super::convert::{
    parse_any_color_string, parse_hex_color, parse_hsv_triplet, parse_rgb_triplet, rgba_to_hsv,
};
use super::{ColorPickerState, PickerColorFormat, PickerFocus};
use din_core::Rgba;

impl ColorPickerState {
    pub fn sync_text_from_hsva(&mut self) {
        let c = self.current_rgba();
        self.color_text = match self.format {
            PickerColorFormat::Hex => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
            PickerColorFormat::Rgb => format!("{}, {}, {}", c.r, c.g, c.b),
            PickerColorFormat::Hsv => format!(
                "{}, {}%, {}%",
                self.hue.round() as i32 % 360,
                (self.sat * 100.0).round() as u32,
                (self.val * 100.0).round() as u32
            ),
        };
        self.alpha_text = format!("{}%", self.alpha_percent());
    }

    pub fn set_format(&mut self, format: PickerColorFormat) {
        self.format = format;
        self.format_menu_open = false;
        self.focus = PickerFocus::None;
        self.select_all_pending = false;
        self.sync_text_from_hsva();
    }

    pub fn focus_input(&mut self, focus: PickerFocus) {
        if self.focus != focus {
            self.commit_text_inputs();
        }
        self.focus = focus;
        self.format_menu_open = false;
        self.select_all_pending = focus != PickerFocus::None;
    }

    pub fn blur_inputs(&mut self) {
        if self.focus != PickerFocus::None {
            self.commit_text_inputs();
            self.focus = PickerFocus::None;
            self.select_all_pending = false;
        }
    }

    pub fn select_all_focused(&mut self) {
        if self.focus != PickerFocus::None {
            self.select_all_pending = true;
        }
    }

    /// 将当前文本输入框内容规范化回写（若用户输入的文本非法，则恢复当前有效值）。
    pub fn commit_text_inputs(&mut self) {
        match self.focus {
            PickerFocus::ColorInput => {
                let _ = self.try_apply_color_text();
                self.sync_text_from_hsva();
            }
            PickerFocus::AlphaInput => {
                let _ = self.try_apply_alpha_text();
                self.sync_text_from_hsva();
            }
            PickerFocus::None => {}
        }
    }

    /// 处理字符输入（返回是否有变化）。
    pub fn push_char(&mut self, ch: char) -> bool {
        if self.focus == PickerFocus::None || ch.is_control() {
            return false;
        }
        match self.focus {
            PickerFocus::ColorInput => {
                let allowed = match self.format {
                    PickerColorFormat::Hex => ch == '#' || ch.is_ascii_hexdigit(),
                    PickerColorFormat::Rgb => ch.is_ascii_digit() || ch == ',' || ch == ' ',
                    PickerColorFormat::Hsv => {
                        ch.is_ascii_digit() || ch == ',' || ch == ' ' || ch == '%'
                    }
                };
                if !allowed {
                    return false;
                }
                if self.select_all_pending {
                    self.color_text.clear();
                    self.select_all_pending = false;
                }
                if self.color_text.len() >= 20 {
                    return false;
                }
                self.color_text.push(ch);
                let _ = self.try_apply_color_text();
                true
            }
            PickerFocus::AlphaInput => {
                if !ch.is_ascii_digit() && ch != '%' {
                    return false;
                }
                if self.select_all_pending {
                    self.alpha_text.clear();
                    self.select_all_pending = false;
                }
                if self.alpha_text.len() >= 5 {
                    return false;
                }
                self.alpha_text.push(ch);
                let _ = self.try_apply_alpha_text();
                true
            }
            PickerFocus::None => false,
        }
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            PickerFocus::ColorInput => {
                if self.select_all_pending {
                    self.color_text.clear();
                    self.select_all_pending = false;
                    return true;
                }
                let changed = self.color_text.pop().is_some();
                if changed {
                    let _ = self.try_apply_color_text();
                }
                changed
            }
            PickerFocus::AlphaInput => {
                if self.select_all_pending {
                    self.alpha_text.clear();
                    self.select_all_pending = false;
                    return true;
                }
                let changed = self.alpha_text.pop().is_some();
                if changed {
                    let _ = self.try_apply_alpha_text();
                }
                changed
            }
            PickerFocus::None => false,
        }
    }

    /// 支持 Ctrl+V 粘贴颜色文本（自动识别 `#RRGGBB` / `#RRGGBBAA` / `rgb(...)` / `r, g, b` / 透明度百分比）。
    pub fn paste_text(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        match self.focus {
            PickerFocus::AlphaInput => {
                self.alpha_text = trimmed.chars().take(5).collect();
                self.select_all_pending = false;
                let applied = self.try_apply_alpha_text();
                if applied {
                    self.sync_text_from_hsva();
                }
                applied
            }
            PickerFocus::ColorInput | PickerFocus::None => {
                if let Some((r, g, b, opt_a)) = parse_any_color_string(trimmed) {
                    let (h, s, v) = rgba_to_hsv(Rgba::new(r, g, b, 255));
                    if s > 0.001 && v > 0.001 {
                        self.hue = h;
                    }
                    self.sat = s;
                    self.val = v;
                    if let Some(a) = opt_a {
                        self.alpha = a;
                    }
                    self.select_all_pending = false;
                    self.sync_text_from_hsva();
                    true
                } else if self.focus == PickerFocus::ColorInput {
                    self.color_text = trimmed.chars().take(20).collect();
                    self.select_all_pending = false;
                    self.try_apply_color_text()
                } else {
                    false
                }
            }
        }
    }

    pub fn try_apply_color_text(&mut self) -> bool {
        let raw = self.color_text.trim();
        match self.format {
            PickerColorFormat::Hex => {
                if let Some((r, g, b, opt_a)) = parse_hex_color(raw) {
                    let (h, s, v) = rgba_to_hsv(Rgba::new(r, g, b, 255));
                    if s > 0.001 && v > 0.001 {
                        self.hue = h;
                    }
                    self.sat = s;
                    self.val = v;
                    if let Some(a) = opt_a {
                        self.alpha = a;
                        self.alpha_text = format!("{}%", self.alpha_percent());
                    }
                    return true;
                }
                false
            }
            PickerColorFormat::Rgb => {
                if let Some((r, g, b)) = parse_rgb_triplet(raw) {
                    let (h, s, v) = rgba_to_hsv(Rgba::new(r, g, b, 255));
                    if s > 0.001 && v > 0.001 {
                        self.hue = h;
                    }
                    self.sat = s;
                    self.val = v;
                    return true;
                }
                false
            }
            PickerColorFormat::Hsv => {
                if let Some((h, s, v)) = parse_hsv_triplet(raw) {
                    self.hue = h;
                    self.sat = s;
                    self.val = v;
                    return true;
                }
                false
            }
        }
    }

    pub fn try_apply_alpha_text(&mut self) -> bool {
        let cleaned = self.alpha_text.trim().trim_end_matches('%').trim();
        let Ok(pct) = cleaned.parse::<u32>() else {
            return false;
        };
        if pct > 100 {
            return false;
        }
        self.alpha = ((pct as f32 / 100.0) * 255.0).round().clamp(0.0, 255.0) as u8;
        true
    }
}
