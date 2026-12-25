//! 下拉选项生效。

use super::super::*;
use super::SettingsModel;
use crate::appearance::active_config;
use crate::update::UpdateChannel;
use din_core::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceNotice {
    Text(&'static str),
    /// 材质改动的提示取决于改的是不是当前主题，要等外观同步后再取文字。
    Material {
        dark: bool,
    },
}

impl ChoiceNotice {
    pub fn text(self) -> &'static str {
        match self {
            Self::Text(text) => text,
            Self::Material { dark } => material_toast(dark),
        }
    }
}

/// 选择生效后宿主要做的事：先按需同步窗口材质，再保存并提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceEffect {
    pub sync_material: bool,
    pub notice: ChoiceNotice,
}

impl ChoiceEffect {
    pub const fn material(notice: ChoiceNotice) -> Self {
        Self {
            sync_material: true,
            notice,
        }
    }

    pub const fn saved(text: &'static str) -> Self {
        Self {
            sync_material: false,
            notice: ChoiceNotice::Text(text),
        }
    }
}

/// 改了当前没在用的那套主题材质时，提示什么时候生效。
pub fn material_toast(dark: bool) -> &'static str {
    let active_dark = active_config().is_dark();
    if dark == active_dark {
        tr!("外观已实时更新", "Appearance updated")
    } else if dark {
        tr!(
            "已保存，切换到深色主题时生效",
            "Saved. Applies when you switch to the dark theme."
        )
    } else {
        tr!(
            "已保存，切换到浅色主题时生效",
            "Saved. Applies when you switch to the light theme."
        )
    }
}

impl SettingsModel {
    /// 应用一次下拉、滑杆或分段选择；档位不存在时返回 `None`，不需要保存。
    pub fn apply_choice(&mut self, dd_id: DropdownId, idx: usize) -> Option<ChoiceEffect> {
        Some(match dd_id {
            DropdownId::MaterialKind(dark) => {
                let &(k, _) = MATERIAL_KIND_OPTIONS.get(idx)?;
                self.config.set_material_kind(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialTint(dark) => {
                let &(k, _) = MATERIAL_TINT_OPTIONS.get(idx)?;
                self.config.set_material_tint(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::Language => {
                let (k, _) = LANGUAGE_OPTIONS.get(idx)?;
                self.config.language = k.to_string();
                self.config.apply_language();
                ChoiceEffect::saved(tr!("界面语言已切换", "Display language changed"))
            }
            DropdownId::ThemeMode => {
                let &(k, _) = THEME_MODE_OPTIONS.get(idx)?;
                self.config.theme_mode = k.to_string();
                ChoiceEffect::material(ChoiceNotice::Text(tr!(
                    "深浅外观已实时更新",
                    "Theme updated"
                )))
            }
            DropdownId::MaterialBlur(dark) => {
                let &(v, _) = MATERIAL_BLUR_OPTIONS.get(idx)?;
                self.config.set_material_blur(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialOpacity(dark) => {
                let &(v, _) = MATERIAL_OPACITY_OPTIONS.get(idx)?;
                self.config.set_material_opacity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialTintStrength(dark) => {
                let &(v, _) = MATERIAL_TINT_STRENGTH_OPTIONS.get(idx)?;
                self.config.set_material_tint_strength(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialOverlay(dark) => {
                let &(v, _) = MATERIAL_OVERLAY_OPTIONS.get(idx)?;
                self.config.set_material_overlay(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialSaturation(dark) => {
                let &(v, _) = MATERIAL_SATURATION_OPTIONS.get(idx)?;
                self.config.set_material_saturation(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialBrightness(dark) => {
                let &(v, _) = MATERIAL_BRIGHTNESS_OPTIONS.get(idx)?;
                self.config.set_material_brightness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialLuminosity(dark) => {
                let &(v, _) = MATERIAL_LUMINOSITY_OPTIONS.get(idx)?;
                self.config.set_material_luminosity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialShadow(dark) => {
                let &(v, _) = MATERIAL_SHADOW_OPTIONS.get(idx)?;
                self.config.set_material_shadow(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeThickness(dark) => {
                let &(v, _) = MATERIAL_EDGE_THICKNESS_OPTIONS.get(idx)?;
                self.config.set_material_edge_thickness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleThickness(dark) => {
                let &(v, _) = MATERIAL_STYLE_THICKNESS_OPTIONS.get(idx)?;
                self.config.set_material_style_thickness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleAccent(dark) => {
                let &(v, _) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx)?;
                self.config.set_material_style_accent(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleFill(dark) => {
                let &(v, _) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx)?;
                self.config.set_material_style_fill(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeLight(dark) => {
                let &(v, _) = MATERIAL_EDGE_LIGHT_OPTIONS.get(idx)?;
                self.config.set_material_edge_light(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeIntensity(dark) => {
                let &(v, _) = MATERIAL_EDGE_INTENSITY_OPTIONS.get(idx)?;
                self.config.set_material_edge_intensity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialBlendPolicy(dark) => {
                let &(k, _) = MATERIAL_BLEND_POLICY_OPTIONS.get(idx)?;
                self.config.set_material_blend_policy(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::FloatingDockLayout => {
                let &(k, _) = FLOATING_DOCK_LAYOUT_OPTIONS.get(idx)?;
                self.config.floating_dock_layout = k.to_string();
                ChoiceEffect::saved(tr!("悬浮画笔展开方向已更新", "Floating pen layout updated"))
            }
            DropdownId::HistoryLimit => {
                let &(v, _) = HISTORY_LIMIT_OPTIONS.get(idx)?;
                self.config.history_limit = v;
                ChoiceEffect::saved(tr!("设置已自动保存", "Settings saved"))
            }
            DropdownId::SnapMode => {
                let &(v, _) = SNAP_MODE_OPTIONS.get(idx)?;
                self.config.default_window_snap = v;
                ChoiceEffect::saved(tr!("设置已自动保存", "Settings saved"))
            }
            DropdownId::PinCardStyle => {
                let &(k, _) = PIN_CARD_STYLE_OPTIONS.get(idx)?;
                self.config.pin_card_style = k.to_string();
                ChoiceEffect::saved(tr!("贴图光晕外观已实时更新", "Pin border updated"))
            }
            DropdownId::PinGlowColor => {
                let &(k, _) = PIN_GLOW_COLOR_OPTIONS.get(idx)?;
                self.config.pin_glow_color = k.to_string();
                ChoiceEffect::saved(tr!("贴图光晕颜色已实时更新", "Pin glow color updated"))
            }
            DropdownId::PinGlowThickness => {
                let &(v, _) = PIN_GLOW_THICKNESS_OPTIONS.get(idx)?;
                self.config.pin_glow_thickness = v;
                ChoiceEffect::saved(tr!("贴图光晕粗细已实时更新", "Pin glow width updated"))
            }
            DropdownId::PinGlowBrightness => {
                let &(v, _) = PIN_GLOW_BRIGHTNESS_OPTIONS.get(idx)?;
                self.config.pin_glow_brightness = v;
                ChoiceEffect::saved(tr!("贴图光晕亮度已实时更新", "Pin glow brightness updated"))
            }
            DropdownId::PinGlowDisplay => {
                let &(k, _) = PIN_GLOW_DISPLAY_OPTIONS.get(idx)?;
                self.config.pin_glow_display = k.to_string();
                ChoiceEffect::saved(tr!(
                    "贴图光晕显示方式已实时更新",
                    "Pin glow display updated"
                ))
            }
            DropdownId::PinDoubleClick => {
                let &(k, _) = PIN_DBLCLK_OPTIONS.get(idx)?;
                self.config.pin_double_click = k.to_string();
                ChoiceEffect::saved(tr!("贴图双击操作已保存", "Pin double-click action saved"))
            }
            DropdownId::SaveNameFormat => {
                let &(k, _) = SAVE_NAME_FORMAT_OPTIONS.get(idx)?;
                self.config.save_name_format = k.to_string();
                ChoiceEffect::saved(tr!("文件命名格式已保存", "File name format saved"))
            }
            DropdownId::UpdateChannel => {
                let &(channel, _) = UPDATE_CHANNEL_OPTIONS.get(idx)?;
                // 正在检查或下载时不切换，免得旧通道的结果落到新通道上。
                if self.update_checking
                    || self.update_installing
                    || channel == self.config.update_channel
                {
                    return None;
                }
                self.config.update_channel = channel;
                self.update_available = None;
                self.update_status = None;
                ChoiceEffect::saved(match channel {
                    UpdateChannel::Beta => {
                        tr!("已切换到测试版通道", "Switched to the beta channel")
                    }
                    UpdateChannel::Stable => {
                        tr!("已切换到稳定版通道", "Switched to the stable channel")
                    }
                })
            }
            DropdownId::AnnoThickness => {
                let &(v, _) = ANNO_THICKNESS_OPTIONS.get(idx)?;
                self.config.annotation.thickness = v;
                ChoiceEffect::saved(tr!("默认线宽已保存", "Default line width saved"))
            }
            DropdownId::AnnoTextSize => {
                let &(v, _) = ANNO_TEXT_SIZE_OPTIONS.get(idx)?;
                self.config.annotation.text_size = v;
                ChoiceEffect::saved(tr!("默认字号已保存", "Default text size saved"))
            }
            DropdownId::AnnoCornerRadius => {
                let &(v, _) = ANNO_CORNER_RADIUS_OPTIONS.get(idx)?;
                self.config.annotation.shape_corner_radius = v;
                ChoiceEffect::saved(tr!("默认圆角已保存", "Default corner radius saved"))
            }
            DropdownId::WatermarkAngle => {
                let &(v, _) = WATERMARK_ANGLE_OPTIONS.get(idx)?;
                self.config.annotation.watermark_angle = v;
                ChoiceEffect::saved(tr!("水印角度已保存", "Watermark angle saved"))
            }
            DropdownId::WatermarkOpacity => {
                let &(v, _) = WATERMARK_OPACITY_OPTIONS.get(idx)?;
                self.config.annotation.watermark_opacity = v;
                ChoiceEffect::saved(tr!("水印不透明度已保存", "Watermark opacity saved"))
            }
            DropdownId::OcrEngine => {
                let (k, _) = *ocr_options(&self.plugins).get(idx)?;
                self.config.ocr_engine = k.to_string();
                ChoiceEffect::saved(tr!("OCR 引擎已保存", "OCR engine saved"))
            }
            DropdownId::TranslateEngine => {
                let (k, _) = *translate_options(&self.plugins).get(idx)?;
                self.config.translate_engine = k.to_string();
                ChoiceEffect::saved(tr!("翻译方式已保存", "Translation engine saved"))
            }
            DropdownId::AiProtocol => {
                let &(k, _) = AI_PROTOCOL_OPTIONS.get(idx)?;
                self.config.ai_ocr_protocol = k.to_string();
                self.ai_test_status = None;
                ChoiceEffect::saved(tr!("接口协议已保存", "API protocol saved"))
            }
        })
    }
}
