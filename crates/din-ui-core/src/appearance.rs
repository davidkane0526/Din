//! 当前生效的材质与主题，以及由此算出的调色板。
//!
//! 只保存取值；把材质真正挂到窗口上由各平台的宿主代码负责。

use din_core::{BlendPolicy, GlassEdge, GlassStyle, MaterialKind};

use crate::theme::{MaterialTint, ThemeMode, UiPalette};

/// 玻璃厚度默认值：4 DIP、4 层、光从左上、标准强度。
pub const DEFAULT_EDGE_THICKNESS: u32 = 4;
pub const DEFAULT_EDGE_LIGHT: u32 = 315;
pub const DEFAULT_EDGE_INTENSITY: u32 = 100;

/// 全局激活的材质与外观参数快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialConfig {
    pub kind: MaterialKind,
    pub theme_mode: ThemeMode,
    pub blur: u32,
    pub opacity: u32,
    pub tint: MaterialTint,
    pub tint_strength: u32,
    pub overlay: u32,
    pub saturation: u32,
    pub brightness: u32,
    pub luminosity: u32,
    pub shadow: u32,
    pub blend_policy: BlendPolicy,
    /// 玻璃厚度（立体边宽度，DIP）；0 = 不画。
    pub edge_thickness: u32,
    /// 光照方向（度，0 上、顺时针）。
    pub edge_light: u32,
    pub edge_intensity: u32,
    /// 材质厚度、强调色浓度与底色浓度；液态玻璃等不支持这套参数的材质为 `None`。
    pub style: Option<GlassStyle>,
    /// 菜单、对话框和提示是否像 Windows 菜单那样浮起（描边和阴影，数值由 DKMaterial 决定）。
    pub popup_elevation: bool,
}

impl Default for MaterialConfig {
    fn default() -> Self {
        Self {
            kind: MaterialKind::DesktopAcrylic,
            theme_mode: ThemeMode::Light,
            blur: 28,
            opacity: 68,
            tint: MaterialTint::Auto,
            tint_strength: 14,
            overlay: 24,
            saturation: 115,
            brightness: 100,
            luminosity: 80,
            shadow: 0,
            blend_policy: BlendPolicy::MultiLayerHost,
            edge_thickness: DEFAULT_EDGE_THICKNESS,
            edge_light: DEFAULT_EDGE_LIGHT,
            edge_intensity: DEFAULT_EDGE_INTENSITY,
            style: None,
            popup_elevation: true,
        }
    }
}

impl MaterialConfig {
    /// DKMaterial 的玻璃厚度（立体边）参数。
    pub fn glass_edge(&self) -> GlassEdge {
        GlassEdge {
            thickness_dip: self.edge_thickness as f32,
            light_angle_deg: self.edge_light as f32,
            intensity: self.edge_intensity as f32,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.theme_mode.resolve_dark()
    }
}

/// 进程级材质配置。
///
/// 之前用 `thread_local!` 存放，截图遮罩、翻译窗口等在其他线程创建的窗口读到的永远是默认值，
/// 用户在设置里选的模式/主题/透明度对它们不生效，这里改为全进程共享。
#[cfg(not(test))]
static ACTIVE_MATERIAL_CONFIG: std::sync::Mutex<Option<MaterialConfig>> =
    std::sync::Mutex::new(None);

// 单元测试并行运行在多个线程里，测试内临时改配置不能串到别的测试，因此测试下仍按线程隔离。
#[cfg(test)]
thread_local! {
    static TEST_MATERIAL_CONFIG: std::cell::Cell<MaterialConfig> =
        std::cell::Cell::new(MaterialConfig::default());
}

/// 更新全局生效的材质配置（通常在启动加载配置或用户修改设置后调用）。
pub fn set_active_config(cfg: MaterialConfig) {
    #[cfg(not(test))]
    {
        let mut slot = ACTIVE_MATERIAL_CONFIG
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *slot = Some(cfg);
        crate::theme::set_overlay_dark(cfg.is_dark());
    }
    #[cfg(test)]
    TEST_MATERIAL_CONFIG.with(|slot| slot.set(cfg));
}

/// 读取当前全局生效的材质配置。
pub fn active_config() -> MaterialConfig {
    #[cfg(not(test))]
    {
        ACTIVE_MATERIAL_CONFIG
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .unwrap_or_default()
    }
    #[cfg(test)]
    {
        TEST_MATERIAL_CONFIG.with(|slot| slot.get())
    }
}

/// 根据当前全局主题设置与窗口透明激活状态计算运行时调色板。
pub fn active_palette(translucent: bool) -> UiPalette {
    let cfg = active_config();
    let dark = cfg.is_dark();
    let mut palette = UiPalette::resolve(dark, translucent, cfg.opacity);
    // "纯透明"背后没有材质，底色全靠这里，保持原值。
    if translucent && cfg.kind != MaterialKind::AlphaTransparency {
        palette = palette.on_material();
    }
    match cfg.tint.panel_tint(dark) {
        Some(tint) if translucent => palette.with_tint(tint),
        _ => palette,
    }
}

/// 材质本身或它的悬浮窗口（见 [`WindowMaterial::effective_kind`]）是否用材质厚度、
/// 强调色浓度和底色浓度这套参数。DKMaterial 只有两种亚克力画它。
pub fn uses_style(kind: MaterialKind) -> bool {
    matches!(
        kind,
        MaterialKind::DesktopAcrylic
            | MaterialKind::PersistentAcrylic
            | MaterialKind::Mica
            | MaterialKind::MicaAlt
            | MaterialKind::Aero
    )
}
