//! 窗口与悬浮层共享的 `DKMaterial` 运行时宿主管理与配置同步中心。
//!
//! 统一负责：
//! - 维护全局生效的材质模式、深浅色主题、模糊半径与蒙版不透明度；
//! - 为独立面板（设置、历史、OCR 翻译、录屏结果）与悬浮工具栏/气泡绑定 [`MaterialSession`]；
//! - 同步 DWM 深浅标题栏属性（`DWMWA_USE_IMMERSIVE_DARK_MODE`）、透明客户区扩展（`DwmExtendFrameIntoClientArea`）
//!   以及屏蔽截屏属性（`WDA_EXCLUDEFROMCAPTURE` 透传至 `DKMaterial.BackdropHost`）。

use din_core::{tr, trf};
use std::cell::RefCell;
use std::mem::size_of;
use std::sync::Once;

use din_platform::{
    find_backdrop_host_hwnd, material_ready, BlendPolicy, GlassEdge, GlassFlags, GlassParams,
    GlassStyle, MaterialBackend, MaterialFallbackReason, MaterialKind, MaterialResult,
    MaterialSession, SurfaceRole,
};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, IsZoomed, RegisterClassW, ShowWindow, SW_HIDE,
    SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::config::AppConfig;
use crate::first_frame::hide_until_ready;
use crate::floating_ui::exclude_window_from_capture;
use crate::glass_host::{set_panel_frame, PANEL_CORNER_DIP};
use crate::theme::{MaterialTint, ThemeMode, UiPalette};

const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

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
            edge_thickness: crate::config::DEFAULT_EDGE_THICKNESS,
            edge_light: crate::config::DEFAULT_EDGE_LIGHT,
            edge_intensity: crate::config::DEFAULT_EDGE_INTENSITY,
            style: None,
        }
    }
}

impl MaterialConfig {
    /// 按当前（解析后的）深浅主题，从配置里取对应那一套材质参数。
    ///
    /// 当前材质用不到的参数（设置页也不显示）取默认值，不受旧配置里留下的数值影响。
    pub fn from_app_config(cfg: &AppConfig) -> Self {
        let theme_mode = ThemeMode::from_key(&cfg.theme_mode);
        let set = cfg.material_set(theme_mode.resolve_dark());
        let kind = MaterialKind::from_key(set.kind);
        let tint = MaterialTint::from_key(set.tint);
        let mut out = Self {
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
            ..Self::default()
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

thread_local! {
    /// 预热用的离屏材质会话：进程内常驻隐藏，避免首次打开菜单/设置时
    /// 才付 DispatcherQueue、Compositor、模糊特效工厂与延迟加载 DLL 的初始化成本。
    static PREWARM_SESSION: RefCell<Option<(HWND, WindowMaterial)>> = const { RefCell::new(None) };
}

static REGISTER_PREWARM_CLASS: Once = Once::new();

unsafe extern "system" fn prewarm_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// 材质管线是否已在本进程内成功挂载过（悬浮坞等已先打开时无需再预热）。
static PIPELINE_WARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 主面板自己的材质是否由 DKMaterial 的玻璃管线绘制。
fn panel_needs_glass(kind: MaterialKind) -> bool {
    kind.is_enabled()
        && !matches!(
            kind,
            MaterialKind::Mica | MaterialKind::MicaAlt | MaterialKind::Aero
        )
}

/// 预热材质合成管线（启动后空闲时调用一次）。
///
/// 第一次挂载材质要创建 DispatcherQueue 与 WinRT Compositor、编译
/// 高斯模糊+饱和度特效、加载延迟加载的 CoreMessaging/D3D/DirectWrite
/// 等 DLL，这些成本若落在用户第一次打开右键菜单/设置中心时，就会
/// 明显看到材质从透明慢慢合成成磨砂。这里提前用一个离屏小窗走完
/// 完整挂载+首帧合成流程，再隐藏常驻，后续打开只剩窗口自身创建。
///
/// Mica 与 Aero 的面板由系统绘制，不需要这条管线，提前准备只会白占内存；
/// 它们的悬浮窗口要用玻璃时再现场准备，等玻璃就绪才出现。
pub fn prewarm() {
    if !panel_needs_glass(active_config().kind)
        || PIPELINE_WARMED.load(std::sync::atomic::Ordering::Relaxed)
    {
        return;
    }
    PREWARM_SESSION.with(|slot| {
        if slot.borrow().is_some() {
            return;
        }
        // DirectWrite 字体格式同样是延迟加载，顺手一起预热。
        drop(crate::text::FontSet::new(1.0));

        let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
            return;
        };
        REGISTER_PREWARM_CLASS.call_once(|| unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(prewarm_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: w!("Din.MaterialPrewarm"),
                ..Default::default()
            };
            RegisterClassW(&wc);
        });
        // 离屏放置并短暂显示：伴生宿主只在宿主窗口可见时才同步合成，
        // 显示一帧把首帧成本付掉，随后隐藏常驻、不参与桌面合成。
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Din.MaterialPrewarm"),
                w!("Din Material Prewarm"),
                WS_POPUP,
                -32000,
                -32000,
                320,
                200,
                None,
                None,
                hinstance,
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            return;
        };
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let mut material = WindowMaterial::new_floating(hwnd, SurfaceRole::Menu, 10.0, 22.0, true);
        material.on_resize(320, 200, 96.0);
        material.sync();
        unsafe {
            let _ = DwmFlush();
        }
        material.set_visible(false);
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        *slot.borrow_mut() = Some((hwnd, material));
        tracing::info!("material pipeline prewarmed");
    });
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
    /// 当前挂载用的参数；没变就不重新挂载。
    applied: Option<Applied>,
}

/// 决定材质外观的全部参数。
#[derive(Clone, Copy, PartialEq)]
struct Applied {
    kind: MaterialKind,
    params: GlassParams,
    edge: GlassEdge,
    style: Option<GlassStyle>,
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
            applied: None,
        };
        mat.refresh();
        mat
    }

    /// 为无边框悬浮窗/气泡创建并立即应用全局材质配置，必须在窗口第一次显示内容之前调用。
    ///
    /// 玻璃特效还没编译好时先把窗口和玻璃一起隐去，就绪后自动出现。
    pub fn new_floating(
        hwnd: HWND,
        role: SurfaceRole,
        corner_radius_dip: f32,
        shadow_strength: f32,
        exclude_capture: bool,
    ) -> Self {
        let mat = Self::new_floating_unhidden(
            hwnd,
            role,
            corner_radius_dip,
            shadow_strength,
            exclude_capture,
        );
        mat.hide_until_ready();
        mat
    }

    /// 同 [`Self::new_floating`]，但不隐去窗口：用于提前备好、稍后才显示的窗口，
    /// 显示前由调用方调用 [`Self::hide_until_ready`]。
    pub fn new_floating_unhidden(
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
            applied: None,
        };
        mat.refresh();
        mat
    }

    /// 玻璃特效还没编译好时先隐去窗口，就绪后自动出现；已就绪则什么也不做。
    pub fn hide_until_ready(&self) {
        if !material_ready(self.hwnd) {
            hide_until_ready(self.hwnd);
        }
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
                set_panel_frame(self.hwnd, false, false);
                extend_dwm_frame(self.hwnd, 0);
            }
            self.translucent = false;
            self.last_result = None;
            return;
        }

        let effective_kind = self.effective_kind(cfg.kind);
        let params = self.build_glass_params(cfg, effective_kind, is_dark);
        let wanted = Applied {
            kind: effective_kind,
            params,
            edge: cfg.glass_edge(),
            style: cfg.style,
        };
        // 重新挂载要重新编译玻璃特效，期间面板背后是空的。再次打开设置中心、只改不透明度等
        // 情况下材质参数没变，保留现有的玻璃。
        if self.session.is_attached() && self.applied == Some(wanted) {
            return;
        }
        self.applied = None;

        // 先解除旧会话避免切模式时残留上一后端状态。
        self.session.detach();

        if self.surface_kind == WindowSurfaceKind::Panel {
            extend_dwm_frame(self.hwnd, 0);
        }

        let attach_ok = self
            .session
            .attach(
                self.hwnd,
                self.role,
                effective_kind,
                &params,
                &wanted.edge,
                wanted.style.as_ref(),
            )
            .is_ok();
        let res = self.session.query_result();
        self.last_result = res;

        let active = attach_ok
            && (res.is_some_and(|r| r.is_active())
                || effective_kind == MaterialKind::AlphaTransparency);
        if active {
            PIPELINE_WARMED.store(true, std::sync::atomic::Ordering::Relaxed);
        }

        if active {
            self.session.set_visible(true);
            self.session.sync();
            self.applied = Some(wanted);
        } else {
            self.session.detach();
        }

        match self.surface_kind {
            WindowSurfaceKind::Panel => {
                // DKMaterial 的伴生毛玻璃 / 光学玻璃画在 Z 序紧贴宿主**后面**的伴生窗口里，
                // 并按宿主整个窗口矩形铺设。宿主必须变成"窗口矩形即可见区域"的逐像素透明
                // 叠加层（自绘标题栏，`UpdateLayeredWindow` 提交），材质才会从面板背后透出来。
                // 以引擎实际落地的后端为准：降级到 DWM 系统背景（Mica）或 Accent 时由
                // DKMaterial 自己处理 DWM 边框，宿主保持标准窗口（标题栏仍然自绘）。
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
                if active && actual == Some(MaterialBackend::DwmSystem) {
                    // Mica 需要把 DWM 边框铺进整个客户区。DKMaterial 铺的是四边全铺，那样 DWM 会在
                    // 顶部再画一套系统按钮，从半透明的自绘标题栏后面透出重影；改成只从底边往上铺满。
                    extend_dwm_frame(self.hwnd, FULL_CLIENT_FROM_BOTTOM);
                }
                set_panel_frame(self.hwnd, companion, active);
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
            self.set_corner_radius_dip(if zoomed { 0.0 } else { PANEL_CORNER_DIP });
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
            if let Some(applied) = self.applied.as_mut() {
                applied.params = params;
            }
        }
    }

    /// 窗口首次 `ShowWindow` 之后调用：隐藏期间伴生玻璃不会展示，这里补一次几何与可见状态。
    pub fn on_shown(&mut self, width_px: i32, height_px: i32, scale: f32) {
        self.on_resize(
            width_px.max(0) as u32,
            height_px.max(0) as u32,
            96.0 * scale,
        );
        self.sync();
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

    /// 设置页一行放得下的材质引擎状态：「已激活 · 常驻亚克力」；第二项表示是否正常。
    pub fn status_brief(&self) -> (String, bool) {
        let cfg = active_config();
        if !cfg.kind.is_enabled() {
            return (tr!("已关闭 · 纯色", "Off · solid color").to_string(), true);
        }
        match self.last_result {
            Some(res) if res.is_active() => {
                if res.fallback_reason == MaterialFallbackReason::None {
                    (
                        trf!("已激活 · {}", "Active · {}", res.requested.label()),
                        true,
                    )
                } else {
                    (
                        trf!("已降级 · {}", "Reduced · {}", res.actual.label()),
                        false,
                    )
                }
            }
            Some(_) => (
                tr!("未激活，已回退纯色", "Not active, using a solid color").to_string(),
                false,
            ),
            None if self.translucent => {
                (trf!("已激活 · {}", "Active · {}", cfg.kind.label()), true)
            }
            None => (
                tr!(
                    "当前环境未启用透明合成，已使用纯色渲染",
                    "Transparency isn't available, using a solid color"
                )
                .to_string(),
                false,
            ),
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
                    if zoomed { 0.0 } else { PANEL_CORNER_DIP },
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

/// 大于任何窗口高度的底边距，相当于铺满客户区。
const FULL_CLIENT_FROM_BOTTOM: i32 = 32_000;

fn extend_dwm_frame(hwnd: HWND, bottom: i32) {
    let margins = MARGINS {
        cyBottomHeight: bottom,
        ..Default::default()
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
    fn style_params_reach_acrylic_and_popups_of_system_materials() {
        let with = |kind: &str| {
            MaterialConfig::from_app_config(&AppConfig {
                theme_mode: "light".into(),
                material_kind: kind.into(),
                material_tint: "teal".into(),
                material_style_thickness: 33,
                material_style_accent: 50,
                material_blur: 90,
                material_tint_strength: 60,
                ..AppConfig::default()
            })
        };
        let defaults = MaterialConfig::default();
        for kind in ["desktop_acrylic", "persistent_acrylic", "mica", "mica_alt"] {
            let cfg = with(kind);
            let style = cfg.style.expect(kind);
            assert_eq!((style.thickness, style.accent), (0.33, 0.5));
            // 设置页不再显示的旧参数不影响外观。
            assert_eq!(cfg.blur, defaults.blur);
            assert_eq!(cfg.tint_strength, defaults.tint_strength);
        }
        assert_eq!(with("aero").tint_strength, 60);
        let liquid = with("liquid_glass");
        assert_eq!((liquid.style, liquid.blur), (None, 90));
    }

    #[test]
    fn only_glass_panels_prepare_the_pipeline_early() {
        use MaterialKind::*;
        for kind in [Mica, MicaAlt, Aero, Solid] {
            assert!(!panel_needs_glass(kind), "{kind:?}");
        }
        for kind in [DesktopAcrylic, PersistentAcrylic, LiquidGlass] {
            assert!(panel_needs_glass(kind), "{kind:?}");
        }
    }

    #[test]
    fn status_brief_handles_disabled_state() {
        set_active_config(MaterialConfig {
            kind: MaterialKind::Solid,
            ..MaterialConfig::default()
        });
        let mat = WindowMaterial::new_panel(HWND::default(), SurfaceRole::MainPanel);
        assert!(!mat.is_translucent());
        assert!(mat.status_brief().0.contains("纯色"));
        set_active_config(MaterialConfig::default());
    }
}
