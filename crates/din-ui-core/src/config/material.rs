//! 窗口材质的分项设置。

use super::AppConfig;

/// 材质色调预设的合法取值。
pub const MATERIAL_TINT_KEYS: [&str; 7] = [
    "auto", "slate", "graphite", "indigo", "teal", "amber", "rose",
];

pub const MATERIAL_KIND_KEYS: [&str; 9] = [
    "solid",
    "mica",
    "mica_alt",
    "desktop_acrylic",
    "persistent_acrylic",
    "gaussian_blur",
    "liquid_glass",
    "aero",
    "alpha",
];

/// 材质厚度的默认值（百分比，67 = 标准）。
pub const DEFAULT_STYLE_THICKNESS: u32 = 67;

/// 选了色调时的默认浓度；色调为「自动」时不着色。
pub const DEFAULT_STYLE_ACCENT: u32 = 40;

pub const MATERIAL_BLEND_POLICY_KEYS: [&str; 3] =
    ["multi_layer", "single_layer", "calibrated_acrylic"];

/// 某一主题（浅色或深色）下的一整套材质参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaterialSet<'a> {
    pub kind: &'a str,
    pub blur: u32,
    pub opacity: u32,
    pub tint: &'a str,
    pub tint_strength: u32,
    pub overlay: u32,
    pub saturation: u32,
    pub brightness: u32,
    pub luminosity: u32,
    pub shadow: u32,
    pub blend_policy: &'a str,
    pub edge_thickness: u32,
    pub edge_light: u32,
    pub edge_intensity: u32,
    pub style_thickness: u32,
    pub style_accent: u32,
    pub style_fill: u32,
}

impl AppConfig {
    /// 取浅色（`dark = false`）或深色主题的材质参数。
    pub fn material_set(&self, dark: bool) -> MaterialSet<'_> {
        if dark {
            MaterialSet {
                kind: &self.dark_material_kind,
                blur: self.dark_material_blur,
                opacity: self.dark_material_opacity,
                tint: &self.dark_material_tint,
                tint_strength: self.dark_material_tint_strength,
                overlay: self.dark_material_overlay,
                saturation: self.dark_material_saturation,
                brightness: self.dark_material_brightness,
                luminosity: self.dark_material_luminosity,
                shadow: self.dark_material_shadow,
                blend_policy: &self.dark_material_blend_policy,
                edge_thickness: self.dark_material_edge_thickness,
                edge_light: self.dark_material_edge_light,
                edge_intensity: self.dark_material_edge_intensity,
                style_thickness: self.dark_material_style_thickness,
                style_accent: self.dark_material_style_accent,
                style_fill: self.dark_material_style_fill,
            }
        } else {
            MaterialSet {
                kind: &self.material_kind,
                blur: self.material_blur,
                opacity: self.material_opacity,
                tint: &self.material_tint,
                tint_strength: self.material_tint_strength,
                overlay: self.material_overlay,
                saturation: self.material_saturation,
                brightness: self.material_brightness,
                luminosity: self.material_luminosity,
                shadow: self.material_shadow,
                blend_policy: &self.material_blend_policy,
                edge_thickness: self.material_edge_thickness,
                edge_light: self.material_edge_light,
                edge_intensity: self.material_edge_intensity,
                style_thickness: self.material_style_thickness,
                style_accent: self.material_style_accent,
                style_fill: self.material_style_fill,
            }
        }
    }

    pub fn set_material_kind(&mut self, dark: bool, kind: &str) {
        if dark {
            self.dark_material_kind = kind.to_string();
        } else {
            self.material_kind = kind.to_string();
        }
    }

    pub fn set_material_blur(&mut self, dark: bool, blur: u32) {
        let v = blur.clamp(0, 100);
        if dark {
            self.dark_material_blur = v;
        } else {
            self.material_blur = v;
        }
    }

    pub fn set_material_opacity(&mut self, dark: bool, opacity: u32) {
        let v = opacity.clamp(15, 95);
        if dark {
            self.dark_material_opacity = v;
        } else {
            self.material_opacity = v;
        }
    }

    pub fn set_material_tint(&mut self, dark: bool, tint: &str) {
        if dark {
            self.dark_material_tint = tint.to_string();
        } else {
            self.material_tint = tint.to_string();
        }
    }

    pub fn set_material_tint_strength(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 100);
        if dark {
            self.dark_material_tint_strength = v;
        } else {
            self.material_tint_strength = v;
        }
    }

    pub fn set_material_overlay(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 100);
        if dark {
            self.dark_material_overlay = v;
        } else {
            self.material_overlay = v;
        }
    }

    pub fn set_material_saturation(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 200);
        if dark {
            self.dark_material_saturation = v;
        } else {
            self.material_saturation = v;
        }
    }

    pub fn set_material_brightness(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 200);
        if dark {
            self.dark_material_brightness = v;
        } else {
            self.material_brightness = v;
        }
    }

    pub fn set_material_luminosity(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 100);
        if dark {
            self.dark_material_luminosity = v;
        } else {
            self.material_luminosity = v;
        }
    }

    pub fn set_material_shadow(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 100);
        if dark {
            self.dark_material_shadow = v;
        } else {
            self.material_shadow = v;
        }
    }

    pub fn set_material_edge_thickness(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 16);
        if dark {
            self.dark_material_edge_thickness = v;
        } else {
            self.material_edge_thickness = v;
        }
    }

    pub fn set_material_edge_light(&mut self, dark: bool, val: u32) {
        let v = val % 360;
        if dark {
            self.dark_material_edge_light = v;
        } else {
            self.material_edge_light = v;
        }
    }

    pub fn set_material_edge_intensity(&mut self, dark: bool, val: u32) {
        let v = val.clamp(0, 200);
        if dark {
            self.dark_material_edge_intensity = v;
        } else {
            self.material_edge_intensity = v;
        }
    }

    pub fn set_material_style_thickness(&mut self, dark: bool, val: u32) {
        let v = val.min(100);
        if dark {
            self.dark_material_style_thickness = v;
        } else {
            self.material_style_thickness = v;
        }
    }

    pub fn set_material_style_accent(&mut self, dark: bool, val: u32) {
        let v = val.min(100);
        if dark {
            self.dark_material_style_accent = v;
        } else {
            self.material_style_accent = v;
        }
    }

    pub fn set_material_style_fill(&mut self, dark: bool, val: u32) {
        let v = val.min(100);
        if dark {
            self.dark_material_style_fill = v;
        } else {
            self.material_style_fill = v;
        }
    }

    pub fn set_material_blend_policy(&mut self, dark: bool, policy: &str) {
        if dark {
            self.dark_material_blend_policy = policy.to_string();
        } else {
            self.material_blend_policy = policy.to_string();
        }
    }
}
