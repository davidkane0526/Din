//! 窗口与悬浮层共享的 `DKMaterial` 运行时宿主管理与配置同步中心。
//!
//! 统一负责：
//! - 维护全局生效的材质模式、深浅色主题、模糊半径与蒙版不透明度；
//! - 为独立面板（设置、历史、OCR 翻译、录屏结果）与悬浮工具栏/气泡绑定 [`MaterialSession`]；
//! - 同步 DWM 深浅标题栏属性（`DWMWA_USE_IMMERSIVE_DARK_MODE`）、透明客户区扩展（`DwmExtendFrameIntoClientArea`）
//!   以及屏蔽截屏属性（`WDA_EXCLUDEFROMCAPTURE` 透传至 `DKMaterial.BackdropHost`）。

use std::mem::size_of;

use din_platform::{
    find_backdrop_host_hwnd, BlendPolicy, GlassFlags, GlassParams, MaterialBackend,
    MaterialFallbackReason, MaterialKind, MaterialResult, MaterialSession, SurfaceRole,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::IsZoomed;

use crate::config::AppConfig;
use crate::floating_ui::exclude_window_from_capture;
use crate::glass_host::{set_glass_panel, PANEL_CORNER_DIP};
use crate::theme::{MaterialTint, ThemeMode, UiPalette};

const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

/// 全局激活的材质与外观参数快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub corner_radius: u32,
    pub shadow: u32,
    pub blend_policy: BlendPolicy,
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
            luminosity: 72,
            corner_radius: 8,
            shadow: 0,
            blend_policy: BlendPolicy::MultiLayerHost,
        }
    }
}

impl MaterialConfig {
    /// 按当前（解析后的）深浅主题，从配置里取对应那一套材质参数。
    pub fn from_app_config(cfg: &AppConfig) -> Self {
        let theme_mode = ThemeMode::from_key(&cfg.theme_mode);
        let set = cfg.material_set(theme_mode.resolve_dark());
        Self {
            kind: MaterialKind::from_key(set.kind),
            theme_mode,
            blur: set.blur.clamp(0, 100),
            opacity: set.opacity.clamp(15, 95),
            tint: MaterialTint::from_key(set.tint),
            tint_strength: set.tint_strength.clamp(0, 100),
            overlay: set.overlay.clamp(0, 100),
            saturation: set.saturation.clamp(0, 200),
            brightness: set.brightness.clamp(0, 200),
            luminosity: set.luminosity.clamp(0, 100),
            corner_radius: set.corner_radius.clamp(0, 32),
            shadow: set.shadow.clamp(0, 100),
            blend_policy: BlendPolicy::from_key(set.blend_policy),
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
    let palette = UiPalette::resolve(dark, translucent, cfg.opacity);
    match cfg.tint.panel_tint(dark) {
        Some(tint) if translucent => palette.with_tint(tint),
        _ => palette,
    }
}

/// 宿主窗口材质接入形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSurfaceKind {
    /// 原生 `WS_OVERLAPPEDWINDOW` 面板窗口（支持 `Mica` / `MicaAlt` / `CompositionGlass` / `OpticalGlass`）。
    Panel,
    /// 无边框 `WS_POPUP` + `WS_EX_LAYERED` 悬浮工具栏或轻提示气泡。
    FloatingPopup,
}

/// 单个窗口关联的 `DKMaterial` 生命周期控制器。
pub struct WindowMaterial {
    session: MaterialSession,
    hwnd: HWND,
    surface_kind: WindowSurfaceKind,
    role: SurfaceRole,
    corner_radius_dip: f32,
    shadow_strength: f32,
    exclude_capture: bool,
    translucent: bool,
    last_result: Option<MaterialResult>,
}

impl WindowMaterial {
    /// 为标准面板窗口创建并立即应用全局材质配置。
    pub fn new_panel(hwnd: HWND, role: SurfaceRole) -> Self {
        let mut mat = Self {
            session: MaterialSession::new(),
            hwnd,
            surface_kind: WindowSurfaceKind::Panel,
            role,
            corner_radius_dip: PANEL_CORNER_DIP,
            shadow_strength: 0.0,
            exclude_capture: false,
            translucent: false,
            last_result: None,
        };
        mat.refresh();
        mat
    }

    /// 为无边框悬浮窗/气泡创建并立即应用全局材质配置。
    pub fn new_floating(
        hwnd: HWND,
        role: SurfaceRole,
        corner_radius_dip: f32,
        shadow_strength: f32,
        exclude_capture: bool,
    ) -> Self {
        let mut mat = Self {
            session: MaterialSession::new(),
            hwnd,
            surface_kind: WindowSurfaceKind::FloatingPopup,
            role,
            corner_radius_dip,
            shadow_strength,
            exclude_capture,
            translucent: false,
            last_result: None,
        };
        mat.refresh();
        mat
    }

    /// 按当前全局配置重新挂载或更新窗口材质。
    pub fn refresh(&mut self) {
        let cfg = active_config();
        self.apply(&cfg);
    }

    pub fn apply(&mut self, cfg: &MaterialConfig) {
        if self.hwnd.0.is_null() {
            return;
        }
        let is_dark = cfg.is_dark();
        set_immersive_dark_mode(self.hwnd, is_dark);

        if !cfg.kind.is_enabled() {
            self.session.detach();
            if self.surface_kind == WindowSurfaceKind::Panel {
                set_glass_panel(self.hwnd, false);
                extend_dwm_frame(self.hwnd, false);
            }
            self.translucent = false;
            self.last_result = None;
            return;
        }

        let effective_kind = self.effective_kind(cfg.kind);
        let params = self.build_glass_params(cfg, effective_kind, is_dark);

        // 先解除旧会话避免切模式时残留上一后端状态。
        self.session.detach();

        if self.surface_kind == WindowSurfaceKind::Panel {
            extend_dwm_frame(self.hwnd, false);
        }

        let attach_ok = self
            .session
            .attach(self.hwnd, self.role, effective_kind, &params)
            .is_ok();
        let res = self.session.query_result();
        self.last_result = res;

        let active = attach_ok
            && (res.is_some_and(|r| r.is_active())
                || effective_kind == MaterialKind::AlphaTransparency);

        if active {
            self.session.set_visible(true);
            self.session.sync();
        } else {
            self.session.detach();
        }

        match self.surface_kind {
            WindowSurfaceKind::Panel => {
                // DKMaterial 的伴生毛玻璃 / 光学玻璃画在 Z 序紧贴宿主**后面**的伴生窗口里，
                // 并按宿主整个窗口矩形铺设。宿主必须变成"窗口矩形即可见区域"的逐像素透明
                // 叠加层（自绘标题栏，`UpdateLayeredWindow` 提交），材质才会从面板背后透出来。
                // 以引擎实际落地的后端为准：降级到 DWM 系统背景（Mica）或 Accent 时由
                // DKMaterial 自己处理 DWM 边框，宿主保持标准窗口。
                let actual = res.map(|r| r.actual);
                let companion = active
                    && (effective_kind == MaterialKind::AlphaTransparency
                        || matches!(
                            actual,
                            Some(
                                MaterialBackend::CompositionGlass
                                    | MaterialBackend::OpticalGlass
                                    | MaterialBackend::AlphaSurface
                            )
                        ));
                set_glass_panel(self.hwnd, companion);
            }
            WindowSurfaceKind::FloatingPopup => {
                if active && self.exclude_capture {
                    if let Some(host) = find_backdrop_host_hwnd(self.hwnd) {
                        let _ = exclude_window_from_capture(host);
                    }
                }
            }
        }
        self.translucent = active;
    }

    /// 响应宿主窗口尺寸或 DPI 变更，同步伴生玻璃几何与位置。
    pub fn on_resize(&mut self, width_px: u32, height_px: u32, dpi: f32) {
        if self.surface_kind == WindowSurfaceKind::Panel {
            // 最大化后面板贴边显示，玻璃也不留圆角。
            let zoomed = unsafe { IsZoomed(self.hwnd).as_bool() };
            let cfg_radius = active_config().corner_radius as f32;
            self.set_corner_radius_dip(if zoomed { 0.0 } else { cfg_radius });
        }
        if self.session.is_attached() && width_px > 0 && height_px > 0 {
            self.session.resize(width_px, height_px, dpi);
            self.session.sync();
        }
    }

    /// 控制伴生毛玻璃层的可见性（用于折叠、隐藏浮窗或悬浮提示气泡切换）。
    pub fn set_visible(&mut self, visible: bool) {
        if self.session.is_attached() {
            self.session.set_visible(visible);
            if visible {
                self.session.sync();
                if self.surface_kind == WindowSurfaceKind::FloatingPopup && self.exclude_capture {
                    if let Some(host) = find_backdrop_host_hwnd(self.hwnd) {
                        let _ = exclude_window_from_capture(host);
                    }
                }
            }
        }
    }

    /// 动态调整圆角半径（DIP），例如悬浮工具坞展开/收起切换时同步毛玻璃圆角。
    pub fn set_corner_radius_dip(&mut self, radius_dip: f32) {
        if (self.corner_radius_dip - radius_dip).abs() <= 0.1 {
            return;
        }
        self.corner_radius_dip = radius_dip.max(0.0);
        if self.session.is_attached() {
            let cfg = active_config();
            let effective_kind = self.effective_kind(cfg.kind);
            let params = self.build_glass_params(&cfg, effective_kind, cfg.is_dark());
            let _ = self.session.update(&params);
            self.session.sync();
        }
    }

    /// 立即同步伴生材质几何与可见状态（用于首次 `ShowWindow` 后确保 `BackdropHost` 立即出现）。
    pub fn sync(&self) {
        if self.session.is_attached() {
            self.session.set_visible(true);
            self.session.sync();
        }
    }

    #[inline]
    pub const fn is_translucent(&self) -> bool {
        self.translucent
    }

    /// 返回适合设置页展示的材质引擎运行状态摘要。
    pub fn status_summary(&self) -> String {
        let cfg = active_config();
        if !cfg.kind.is_enabled() {
            return "已关闭背景材质（纯色模式）".to_string();
        }
        match self.last_result {
            Some(res) if res.is_active() => {
                if res.fallback_reason == MaterialFallbackReason::None {
                    format!(
                        "已激活：{}（{}）",
                        res.requested.label(),
                        res.actual.label()
                    )
                } else {
                    format!(
                        "已降级：{}（{}，原因：{}）",
                        res.actual.label(),
                        res.requested.label(),
                        res.fallback_reason.label()
                    )
                }
            }
            Some(res) => format!(
                "未激活，已回退纯色（原因：{}）",
                res.fallback_reason.label()
            ),
            None => {
                if self.translucent {
                    format!("已激活：{}", cfg.kind.label())
                } else {
                    "当前环境未启用透明合成，已使用纯色渲染".to_string()
                }
            }
        }
    }

    fn effective_kind(&self, requested: MaterialKind) -> MaterialKind {
        match self.surface_kind {
            WindowSurfaceKind::Panel => requested,
            // 无边框 WS_POPUP 悬浮栏统一走支持自由圆角与阴影的 Composition / Optical 管线，
            // 避免 DWM Mica/Aero 在分层弹层窗口上出现直角边框或无法裁剪的问题。
            WindowSurfaceKind::FloatingPopup => match requested {
                MaterialKind::Mica | MaterialKind::MicaAlt | MaterialKind::Aero => {
                    MaterialKind::DesktopAcrylic
                }
                other => other,
            },
        }
    }

    fn build_glass_params(
        &self,
        cfg: &MaterialConfig,
        effective_kind: MaterialKind,
        is_dark: bool,
    ) -> GlassParams {
        let rgb = cfg.tint.glass_rgb(is_dark);
        // 选了色调时稍微加重染色，否则在高模糊下几乎看不出来。
        let tint_boost = if cfg.tint == MaterialTint::Auto {
            0.0
        } else {
            6.0
        };
        let tint = (cfg.tint_strength as f32 + tint_boost).clamp(0.0, 100.0);
        let overlay = cfg.overlay as f32;
        let (blend_policy, corner_radius_dip, shadow_strength) = match self.surface_kind {
            WindowSurfaceKind::Panel => {
                let zoomed = !self.hwnd.0.is_null() && unsafe { IsZoomed(self.hwnd).as_bool() };
                (
                    cfg.blend_policy,
                    if zoomed {
                        0.0
                    } else {
                        cfg.corner_radius as f32
                    },
                    cfg.shadow as f32,
                )
            }
            WindowSurfaceKind::FloatingPopup => (
                BlendPolicy::SingleLayerHost,
                self.corner_radius_dip,
                if cfg.shadow > 0 {
                    cfg.shadow as f32
                } else {
                    self.shadow_strength
                },
            ),
        };
        let mut flags = GlassFlags::DISABLE_DWM_CHROME | GlassFlags::INITIALLY_VISIBLE;
        if is_dark {
            flags |= GlassFlags::DARK;
        }
        if effective_kind == MaterialKind::PersistentAcrylic {
            flags |= GlassFlags::PERSISTENT;
        }
        if self.surface_kind == WindowSurfaceKind::FloatingPopup {
            flags |= GlassFlags::DISABLE_OWNER_CHROME;
        }

        GlassParams {
            rgb,
            blur: cfg.blur as f32,
            tint,
            overlay,
            saturation: cfg.saturation as f32,
            brightness: cfg.brightness as f32,
            system_luminosity: cfg.luminosity as f32,
            corner_radius_dip,
            shadow_strength,
            flags,
            blend_policy,
        }
    }
}

fn set_immersive_dark_mode(hwnd: HWND, dark: bool) {
    let val: i32 = i32::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&val as *const i32).cast(),
            size_of::<i32>() as u32,
        );
    }
}

fn extend_dwm_frame(hwnd: HWND, enable: bool) {
    let m = if enable { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: m,
        cxRightWidth: m,
        cyTopHeight: m,
        cyBottomHeight: m,
    };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_config_reads_app_config_and_clamps() {
        let app = AppConfig {
            material_kind: "mica".into(),
            theme_mode: "dark".into(),
            dark_material_kind: "liquid_glass".into(),
            dark_material_blur: 200,
            dark_material_opacity: 5,
            dark_material_tint: "teal".into(),
            ..AppConfig::default()
        };

        let mc = MaterialConfig::from_app_config(&app);
        assert_eq!(mc.kind, MaterialKind::LiquidGlass);
        assert_eq!(mc.theme_mode, ThemeMode::Dark);
        assert_eq!(mc.blur, 100);
        assert_eq!(mc.opacity, 15);
        assert_eq!(mc.tint, MaterialTint::Teal);
        assert!(mc.is_dark());

        let light = MaterialConfig::from_app_config(&AppConfig {
            theme_mode: "light".into(),
            ..app
        });
        assert_eq!(light.kind, MaterialKind::Mica);
        assert_eq!(light.tint, MaterialTint::Auto);
    }

    #[test]
    fn status_summary_handles_disabled_state() {
        set_active_config(MaterialConfig {
            kind: MaterialKind::Solid,
            ..MaterialConfig::default()
        });
        let mat = WindowMaterial::new_panel(HWND::default(), SurfaceRole::MainPanel);
        assert!(!mat.is_translucent());
        assert!(mat.status_summary().contains("纯色"));
        set_active_config(MaterialConfig::default());
    }
}
