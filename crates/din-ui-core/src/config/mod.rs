mod data_dir;
mod keys;
mod material;
mod read;
mod store;
mod write;

use self::data_dir::default_save_dir;
pub use self::data_dir::DataDirSwitchOutcome;
pub use self::material::{
    MaterialSet, DEFAULT_STYLE_ACCENT, DEFAULT_STYLE_THICKNESS, MATERIAL_TINT_KEYS,
};
use crate::appearance::{uses_style, MaterialConfig};
pub use crate::appearance::{DEFAULT_EDGE_INTENSITY, DEFAULT_EDGE_LIGHT, DEFAULT_EDGE_THICKNESS};
pub use crate::canvas::AnnotationPrefs;
use crate::host::host;
use crate::theme::{MaterialTint, ThemeMode};
use crate::update::UpdateChannel;
use din_core::{parse_hotkey, DEFAULT_CAPTURE_HOTKEY, MAX_EXTRA_CAPTURE_HOTKEYS};
use din_core::{BlendPolicy, GlassStyle, Lang, MaterialKind, PhysicalRect};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 应用全局持久化配置（零外部序列化依赖，以标准 TOML 键值落盘至 `%APPDATA%\Din\config.toml`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub auto_save: bool,
    pub save_dir: String,
    pub file_prefix: String,
    pub save_name_format: String,
    pub pin_card_style: String,
    /// 贴图光晕颜色预设（blue/cyan/purple/pink/orange/green/white）。
    pub pin_glow_color: String,
    /// 贴图光晕粗细（百分比，60/100/150/200）。
    pub pin_glow_thickness: u32,
    /// 贴图光晕亮度（百分比，50/75/100/125/150）。
    pub pin_glow_brightness: u32,
    /// 贴图光晕显示方式：always 始终显示，hover 仅鼠标悬停时显示。
    pub pin_glow_display: String,
    pub pin_double_click: String,
    pub pin_default_topmost: bool,
    /// 退出时记下还开着的贴图，下次启动摆回原处。
    pub restore_pins: bool,
    /// 内置引擎的名字，或者 `plugin:文件夹名`。
    pub ocr_engine: String,
    /// 翻译插件，空的就自动选在线翻译或 AI。
    pub translate_engine: String,
    pub ocr_fallback_windows: bool,
    pub local_ocr_bridge: String,
    pub local_ocr_exe: String,
    pub local_ocr_dir: String,
    pub pp_ocr_worker: String,
    pub pp_ocr_models: String,
    pub ai_ocr_protocol: String,
    pub ai_ocr_endpoint: String,
    pub ai_ocr_model: String,
    pub ai_ocr_api_key: String,
    pub auto_start: bool,
    /// 启动时以管理员身份运行（未提权时每次启动弹一次 UAC，取消则普通权限继续）。
    pub run_as_admin: bool,
    /// 管理员开机自启动：由最高权限计划任务在登录时以管理员身份拉起（免 UAC）。
    /// 开启时普通开机自启注册表项会被移除，避免普通/管理员两个实例竞态。
    pub admin_auto_start: bool,
    pub show_floating_dock: bool,
    pub floating_dock_layout: String,
    /// 启动时自动检查新版本并展示托盘/红点/桌面提醒（关闭后仍可手动检查更新）。
    pub auto_check_update: bool,
    /// 更新通道：稳定版或测试版。
    pub update_channel: UpdateChannel,
    /// 用户选择暂不提醒的版本标签（例如 `v0.4.0`）。
    pub ignored_update_version: String,
    pub show_shortcut_guide: bool,
    pub default_window_snap: bool,
    pub history_limit: usize,
    pub hotkey_capture: String,
    pub hotkey_capture_extra: Vec<String>,
    pub hotkey_quick_copy: String,
    pub hotkey_pin: String,
    pub hotkey_toggle_pins: String,
    pub hotkey_screen_draw: String,
    pub recent_colors: Vec<String>,
    pub last_selection: Option<PhysicalRect>,
    pub annotation: AnnotationPrefs,
    /// 上次录屏选择的容器格式：`mp4` / `gif`。
    pub record_format: String,
    /// 上次录屏选择的帧率（15 / 24 / 30 / 60）。
    pub record_fps: u32,
    /// 窗口与浮层背景材质模式（`desktop_acrylic` / `mica` / `mica_alt` / `persistent_acrylic` / `gaussian_blur` / `liquid_glass` / `aero` / `alpha` / `solid`）。
    pub material_kind: String,
    /// 界面语言（`system` / `zh` / `en`），与识别、翻译的目标语言无关。
    pub language: String,
    /// 界面主题深浅模式（`light` / `dark` / `system`）。
    pub theme_mode: String,
    /// 菜单、对话框和提示的浮起效果（描边和阴影），深浅主题共用。
    pub popup_elevation: bool,
    /// 背景材质模糊半径（0..=100）。
    pub material_blur: u32,
    /// 前景蒙版不透明度百分比（15..=95）。
    pub material_opacity: u32,
    /// 浅色主题下的材质色调（`auto` / `slate` / `graphite` / `indigo` / `teal` / `amber` / `rose`）。
    pub material_tint: String,
    /// 浅色主题下的 DKMaterial 染色强度（0..=100）。
    pub material_tint_strength: u32,
    /// 浅色主题下的 DKMaterial 叠层浓度（0..=100）。
    pub material_overlay: u32,
    /// 浅色主题下的 DKMaterial 饱和度（0..=200）。
    pub material_saturation: u32,
    /// 浅色主题下的 DKMaterial 亮度（0..=200）。
    pub material_brightness: u32,
    /// 浅色主题下的 DKMaterial 系统亮度（0..=100）。
    pub material_luminosity: u32,
    /// 浅色主题下的 DKMaterial 阴影强度（0..=100）。
    pub material_shadow: u32,
    /// 浅色主题下的 DKMaterial 混合策略（`multi_layer` / `single_layer` / `calibrated_acrylic`）。
    pub material_blend_policy: String,
    /// 浅色主题下的玻璃厚度（立体边宽度，DIP，0..=16；0 = 不画）。
    pub material_edge_thickness: u32,
    /// 浅色主题下立体边的光照方向（度，0 上、90 右、180 下、270 左）。
    pub material_edge_light: u32,
    /// 浅色主题下立体边的高光强度（0..=200）。
    pub material_edge_intensity: u32,
    /// 材质厚度（0..=100：0 超薄、33 薄、67 标准、100 厚）。
    pub material_style_thickness: u32,
    /// 强调色浓度（0..=100），颜色取自强调色；强调色为中性时不着色。
    pub material_style_accent: u32,
    /// 底色浓度（0..=100）。
    pub material_style_fill: u32,
    /// 深色主题下的材质模式；以上 `material_*` 是浅色主题的那一套。
    pub dark_material_kind: String,
    pub dark_material_blur: u32,
    pub dark_material_opacity: u32,
    pub dark_material_tint: String,
    pub dark_material_tint_strength: u32,
    pub dark_material_overlay: u32,
    pub dark_material_saturation: u32,
    pub dark_material_brightness: u32,
    pub dark_material_luminosity: u32,
    pub dark_material_shadow: u32,
    pub dark_material_blend_policy: String,
    pub dark_material_edge_thickness: u32,
    pub dark_material_edge_light: u32,
    pub dark_material_edge_intensity: u32,
    pub dark_material_style_thickness: u32,
    pub dark_material_style_accent: u32,
    pub dark_material_style_fill: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auto_save: false,
            save_dir: default_save_dir().to_string_lossy().into_owned(),
            file_prefix: "Din".into(),
            save_name_format: "datetime".into(),
            pin_card_style: "elevated".into(),
            pin_glow_color: "blue".into(),
            pin_glow_thickness: 100,
            pin_glow_brightness: 100,
            pin_glow_display: "always".into(),
            pin_double_click: "close".into(),
            pin_default_topmost: true,
            restore_pins: true,
            record_format: "mp4".into(),
            record_fps: 30,
            material_kind: "desktop_acrylic".into(),
            language: "system".into(),
            theme_mode: "light".into(),
            popup_elevation: true,
            material_blur: 28,
            material_opacity: 68,
            material_tint: "auto".into(),
            material_tint_strength: 14,
            material_overlay: 24,
            material_saturation: 115,
            material_brightness: 100,
            // 80: at 72 and below a black window under the light acrylic reads as grey.
            material_luminosity: 80,
            material_shadow: 0,
            material_blend_policy: "multi_layer".into(),
            material_edge_thickness: DEFAULT_EDGE_THICKNESS,
            material_edge_light: DEFAULT_EDGE_LIGHT,
            material_edge_intensity: DEFAULT_EDGE_INTENSITY,
            material_style_thickness: DEFAULT_STYLE_THICKNESS,
            material_style_accent: DEFAULT_STYLE_ACCENT,
            material_style_fill: 0,
            dark_material_kind: "desktop_acrylic".into(),
            dark_material_blur: 28,
            dark_material_opacity: 68,
            dark_material_tint: "auto".into(),
            dark_material_tint_strength: 14,
            dark_material_overlay: 24,
            dark_material_saturation: 115,
            dark_material_brightness: 100,
            dark_material_luminosity: 65,
            dark_material_shadow: 0,
            dark_material_blend_policy: "multi_layer".into(),
            dark_material_edge_thickness: DEFAULT_EDGE_THICKNESS,
            dark_material_edge_light: DEFAULT_EDGE_LIGHT,
            dark_material_edge_intensity: DEFAULT_EDGE_INTENSITY,
            dark_material_style_thickness: DEFAULT_STYLE_THICKNESS,
            dark_material_style_accent: DEFAULT_STYLE_ACCENT,
            dark_material_style_fill: 0,
            ocr_engine: "local".into(),
            translate_engine: String::new(),
            ocr_fallback_windows: true,
            local_ocr_bridge: String::new(),
            local_ocr_exe: String::new(),
            local_ocr_dir: String::new(),
            pp_ocr_worker: String::new(),
            pp_ocr_models: String::new(),
            ai_ocr_protocol: "openai".into(),
            ai_ocr_endpoint: String::new(),
            ai_ocr_model: String::new(),
            ai_ocr_api_key: String::new(),
            auto_start: false,
            run_as_admin: false,
            admin_auto_start: false,
            show_floating_dock: true,
            floating_dock_layout: "vertical".into(),
            auto_check_update: true,
            update_channel: UpdateChannel::Stable,
            ignored_update_version: String::new(),
            show_shortcut_guide: true,
            default_window_snap: false,
            history_limit: 50,
            hotkey_capture: String::new(),
            hotkey_capture_extra: Vec::new(),
            hotkey_quick_copy: String::new(),
            hotkey_pin: String::new(),
            hotkey_toggle_pins: String::new(),
            hotkey_screen_draw: String::new(),
            recent_colors: Vec::new(),
            last_selection: None,
            annotation: AnnotationPrefs::default(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = Self::config_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        store::load(path).map_or_else(Self::default, |text| Self::from_toml_str(&text))
    }

    /// 让本配置的界面语言立即生效；水印仍是默认文字时一并换成当前语言，用户自己写的不动。
    pub fn apply_language(&mut self) {
        din_core::set_lang(match self.language.as_str() {
            "zh" => Lang::Zh,
            "en" => Lang::En,
            _ if host().ui_is_chinese() => Lang::Zh,
            _ => Lang::En,
        });
        let watermark = &mut self.annotation.watermark_text;
        if crate::canvas::is_default_watermark(watermark) {
            *watermark = crate::canvas::default_watermark_text().into();
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        store::save(path, &self.to_toml_string())
    }

    /// 记录最近取色值（去重并置顶，最多保留 10 条）。
    pub fn push_recent_color(&mut self, color: &str) {
        let trimmed = color.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_colors
            .retain(|c| !c.eq_ignore_ascii_case(trimmed));
        self.recent_colors.insert(0, trimmed.to_string());
        self.recent_colors.truncate(10);
    }

    /// 按当前命名格式生成自动保存截图的文件名（不含目录）。
    pub fn format_auto_save_filename(&self) -> String {
        let prefix = if self.file_prefix.trim().is_empty() {
            "Din"
        } else {
            self.file_prefix.trim()
        };
        if self.save_name_format == "timestamp" {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{prefix}_{ts}.png")
        } else {
            format!("{prefix}_{}.png", host().local_datetime_stamp())
        }
    }
}

impl AppConfig {
    /// 按当前（解析后的）深浅主题，从配置里取对应那一套材质参数。
    ///
    /// 当前材质用不到的参数（设置页也不显示）取默认值，不受旧配置里留下的数值影响。
    pub fn material_config(&self) -> MaterialConfig {
        let theme_mode = ThemeMode::from_key(&self.theme_mode);
        let set = self.material_set(theme_mode.resolve_dark());
        let kind = MaterialKind::from_key(set.kind);
        let tint = MaterialTint::from_key(set.tint);
        let mut out = MaterialConfig {
            kind,
            theme_mode,
            opacity: set.opacity.clamp(15, 95),
            tint,
            shadow: set.shadow.clamp(0, 100),
            blend_policy: BlendPolicy::from_key(set.blend_policy),
            edge_thickness: set.edge_thickness.clamp(0, 16),
            edge_light: set.edge_light % 360,
            edge_intensity: set.edge_intensity.clamp(0, 200),
            style: uses_style(kind).then(|| {
                let accent_rgb = tint.accent_rgb();
                GlassStyle {
                    thickness: set.style_thickness as f32 / 100.0,
                    accent_rgb: accent_rgb.unwrap_or(0),
                    accent: accent_rgb.map_or(0.0, |_| set.style_accent as f32 / 100.0),
                    fill: set.style_fill as f32 / 100.0,
                }
            }),
            popup_elevation: self.popup_elevation,
            ..MaterialConfig::default()
        };
        if out.style.is_none() || kind == MaterialKind::Aero {
            out.tint_strength = set.tint_strength.clamp(0, 100);
            out.overlay = set.overlay.clamp(0, 100);
        }
        if out.style.is_none() {
            out.blur = set.blur.clamp(0, 100);
            out.saturation = set.saturation.clamp(0, 200);
            out.brightness = set.brightness.clamp(0, 200);
            out.luminosity = set.luminosity.clamp(0, 100);
        }
        out
    }
}

/// 规范化附加全局截图快捷键列表：解析格式化、去重（含与主快捷键冲突）并限制上限。
pub fn normalize_extra_capture_hotkeys(primary: &str, extras: Vec<String>) -> Vec<String> {
    let primary_effective = if primary.trim().is_empty() {
        DEFAULT_CAPTURE_HOTKEY
    } else {
        primary.trim()
    };
    let primary_label = parse_hotkey(primary_effective)
        .map(|p| p.label)
        .unwrap_or_else(|| primary_effective.to_string());

    let mut out = Vec::with_capacity(MAX_EXTRA_CAPTURE_HOTKEYS);
    for raw in extras {
        let Some(parsed) = parse_hotkey(&raw) else {
            continue;
        };
        if parsed.label.eq_ignore_ascii_case(&primary_label)
            || out
                .iter()
                .any(|e: &String| e.eq_ignore_ascii_case(&parsed.label))
        {
            continue;
        }
        out.push(parsed.label);
        if out.len() >= MAX_EXTRA_CAPTURE_HOTKEYS {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests;
