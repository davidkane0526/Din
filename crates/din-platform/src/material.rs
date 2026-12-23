//! 原生 `DKMaterial` 背景材质引擎 FFI 绑定与 RAII 会话封装。
//!
//! 直接静态链接 `third_party/DKMaterial`（无任何外部 DLL 依赖），提供：
//! - 窗口材质生命周期管理（[`MaterialSession`]，析构自动 `dkm_detach`）；
//! - 材质模式、后端状态、降级原因与参数构建的安全 Rust 抽象；
//! - 系统深浅色偏好探测（`AppsUseLightTheme`）与伴生毛玻璃宿主 HWND 探测。

use din_core::tr;
use std::mem::size_of;
use std::sync::{Mutex, PoisonError};

use windows::core::w;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindow, GetWindowThreadProcessId, GW_HWNDNEXT,
};

const DKM_ABI_VERSION_1: u32 = 1;
const BACKDROP_HOST_CLASS: &str = "DKMaterial.BackdropHost";

/// 材质模式枚举（与 `DKMaterial/include/DKMaterial/MaterialABI.h` 保持严格一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MaterialKind {
    Solid = 0,
    Mica = 1,
    MicaAlt = 2,
    DesktopAcrylic = 3,
    Aero = 4,
    GaussianBlur = 5,
    LiquidGlass = 6,
    AlphaTransparency = 7,
    PersistentAcrylic = 8,
}

impl MaterialKind {
    pub fn from_key(key: &str) -> Self {
        match key {
            "solid" => Self::Solid,
            "mica" => Self::Mica,
            "mica_alt" => Self::MicaAlt,
            "aero" => Self::Aero,
            "gaussian_blur" => Self::GaussianBlur,
            "liquid_glass" => Self::LiquidGlass,
            "alpha" => Self::AlphaTransparency,
            "persistent_acrylic" => Self::PersistentAcrylic,
            _ => Self::DesktopAcrylic,
        }
    }

    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Mica => "mica",
            Self::MicaAlt => "mica_alt",
            Self::DesktopAcrylic => "desktop_acrylic",
            Self::Aero => "aero",
            Self::GaussianBlur => "gaussian_blur",
            Self::LiquidGlass => "liquid_glass",
            Self::AlphaTransparency => "alpha",
            Self::PersistentAcrylic => "persistent_acrylic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => tr!("纯色（关闭材质）", "Solid color (material off)"),
            Self::Mica => tr!("Mica 云母", "Mica"),
            Self::MicaAlt => tr!("Mica Alt（深层云母）", "Mica Alt"),
            Self::DesktopAcrylic => tr!("桌面亚克力（推荐）", "Desktop acrylic (recommended)"),
            Self::Aero => tr!("Aero 毛玻璃", "Aero glass"),
            Self::GaussianBlur => tr!("高斯模糊", "Gaussian blur"),
            Self::LiquidGlass => tr!("光学液态玻璃", "Liquid glass"),
            Self::AlphaTransparency => tr!("透明混合", "Transparent"),
            Self::PersistentAcrylic => tr!("持久亚克力", "Persistent acrylic"),
        }
    }

    pub const fn to_abi(self) -> u32 {
        self as u32
    }

    pub const fn from_abi(v: u32) -> Self {
        match v {
            0 => Self::Solid,
            1 => Self::Mica,
            2 => Self::MicaAlt,
            3 => Self::DesktopAcrylic,
            4 => Self::Aero,
            5 => Self::GaussianBlur,
            6 => Self::LiquidGlass,
            7 => Self::AlphaTransparency,
            8 => Self::PersistentAcrylic,
            _ => Self::Solid,
        }
    }

    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Solid)
    }

    #[inline]
    pub const fn uses_companion_host(self) -> bool {
        matches!(
            self,
            Self::DesktopAcrylic | Self::GaussianBlur | Self::LiquidGlass | Self::PersistentAcrylic
        )
    }
}

/// 实际激活的渲染后端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MaterialBackend {
    Solid = 0,
    DwmSystem = 1,
    CompositionGlass = 2,
    OpticalGlass = 3,
    AlphaSurface = 4,
    LegacyAccent = 5,
    LegacyAppSdk = 6,
}

impl MaterialBackend {
    pub const fn from_abi(v: u32) -> Self {
        match v {
            1 => Self::DwmSystem,
            2 => Self::CompositionGlass,
            3 => Self::OpticalGlass,
            4 => Self::AlphaSurface,
            5 => Self::LegacyAccent,
            6 => Self::LegacyAppSdk,
            _ => Self::Solid,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => tr!("纯色", "Solid color"),
            Self::DwmSystem => tr!("DWM 系统材质", "DWM system material"),
            Self::CompositionGlass => tr!("Composition 合成玻璃", "Composition glass"),
            Self::OpticalGlass => tr!("Optical 光学玻璃", "Optical glass"),
            Self::AlphaSurface => tr!("透明表面", "transparent surface"),
            Self::LegacyAccent => "Legacy Accent",
            Self::LegacyAppSdk => tr!("AppSDK 兼容层", "AppSDK compatibility layer"),
        }
    }
}

/// 宿主窗口语义角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SurfaceRole {
    MainPanel = 0,
    Menu = 1,
    Dialog = 2,
    Tooltip = 3,
    Preview = 4,
    Other = 5,
}

/// 背景色与宿主前景混合策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum BlendPolicy {
    MultiLayerHost = 0,
    SingleLayerHost = 1,
    CalibratedSystemAcrylic = 2,
}

impl BlendPolicy {
    pub fn from_key(key: &str) -> Self {
        match key {
            "single_layer" => Self::SingleLayerHost,
            "calibrated_acrylic" => Self::CalibratedSystemAcrylic,
            _ => Self::MultiLayerHost,
        }
    }
}

/// 材质降级原因码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MaterialFallbackReason {
    None = 0,
    InvalidWindow = 1,
    MaterialDisabled = 2,
    UnsupportedMode = 3,
    PolicyDisallowed = 4,
    OsUnsupported = 5,
    DwmFailed = 6,
    AccentFailed = 7,
    CompositionFailed = 8,
}

impl MaterialFallbackReason {
    pub const fn from_abi(v: u32) -> Self {
        match v {
            1 => Self::InvalidWindow,
            2 => Self::MaterialDisabled,
            3 => Self::UnsupportedMode,
            4 => Self::PolicyDisallowed,
            5 => Self::OsUnsupported,
            6 => Self::DwmFailed,
            7 => Self::AccentFailed,
            8 => Self::CompositionFailed,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => tr!("正常", "normal"),
            Self::InvalidWindow => tr!("窗口句柄无效", "invalid window handle"),
            Self::MaterialDisabled => tr!("材质已禁用", "material is disabled"),
            Self::UnsupportedMode => tr!("不支持的模式", "unsupported mode"),
            Self::PolicyDisallowed => tr!(
                "系统策略关闭透明效果",
                "transparency is turned off in Windows"
            ),
            Self::OsUnsupported => tr!(
                "当前系统版本不支持，已降级",
                "not supported by this Windows version"
            ),
            Self::DwmFailed => tr!("DWM 设置失败，已降级", "DWM setting failed"),
            Self::AccentFailed => tr!("Accent 接口失败", "Accent API failed"),
            Self::CompositionFailed => tr!("Composition 初始化失败", "Composition couldn't start"),
        }
    }
}

/// `DkmGlassFlags` 标志位常量。
pub struct GlassFlags;

impl GlassFlags {
    pub const NONE: u32 = 0;
    pub const DARK: u32 = 1 << 0;
    pub const PERSISTENT: u32 = 1 << 1;
    pub const DISABLE_DWM_CHROME: u32 = 1 << 2;
    pub const NO_PANEL_RIM_OVERRIDE: u32 = 1 << 3;
    pub const DISABLE_OWNER_CHROME: u32 = 1 << 4;
    pub const INITIALLY_VISIBLE: u32 = 1 << 5;
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DkmGlassParamsV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub rgb: u32,
    pub blur: f32,
    pub tint: f32,
    pub overlay: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub system_luminosity: f32,
    pub corner_radius_dip: f32,
    pub shadow_strength: f32,
    pub flags: u32,
    pub blend_policy: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DkmControlShapeV1 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub radius: f32,
    pub color_ref: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DkmMaterialResult {
    pub requested: u32,
    pub actual: u32,
    pub fallback_reason: u32,
    pub hresult: i32,
    pub state: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DkmCapabilitiesV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub os_major: u32,
    pub os_minor: u32,
    pub os_build: u32,
    pub dwm_composition_enabled: u8,
    pub transparency_enabled: u8,
    pub high_contrast_enabled: u8,
    pub screen_reader_active: u8,
    pub remote_session: u8,
    pub system_backdrop_supported: u8,
    pub backdrop_allowed: u8,
    pub reserved: u8,
}

/// 玻璃厚度（立体边，DKMaterial 1.2+），与 `DkmGlassEdgeV1` 一致。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DkmGlassEdgeV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub thickness_dip: f32,
    pub layers: u32,
    pub light_angle_deg: f32,
    pub intensity: f32,
}

/// 亮度曲线（防发灰，DKMaterial 1.2+），与 `DkmGlassToneV1` 一致（20 字节）。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DkmGlassToneV1 {
    pub struct_size: u32,
    pub abi_version: u32,
    pub floor: f32,
    pub ceiling: f32,
    pub exponent: f32,
}

#[cfg(target_os = "windows")]
extern "system" {
    fn dkm_abi_version() -> u32;
    fn dkm_query_capabilities_v1(out_caps: *mut DkmCapabilitiesV1) -> i32;
    fn dkm_attach_v1(hwnd: usize, role: u32, kind: u32, params: *const DkmGlassParamsV1) -> i32;
    fn dkm_update_v1(hwnd: usize, params: *const DkmGlassParamsV1) -> i32;
    fn dkm_set_visible(hwnd: usize, visible: i32) -> i32;
    fn dkm_set_opacity(hwnd: usize, opacity: f32) -> i32;
    fn dkm_set_bubble_beak(hwnd: usize, beak_height_dip: f32, direction: i32) -> i32;
    fn dkm_resize(hwnd: usize, width_px: u32, height_px: u32, dpi: f32) -> i32;
    fn dkm_sync(hwnd: usize) -> i32;
    fn dkm_paint_control_v1(
        hwnd: usize,
        child_hwnd: usize,
        shapes: *const DkmControlShapeV1,
        count: usize,
    ) -> i32;
    fn dkm_remove_control(hwnd: usize, child_hwnd: usize) -> i32;
    fn dkm_detach(hwnd: usize);
    fn dkm_query_result_v1(hwnd: usize, out_result: *mut DkmMaterialResult) -> i32;
    fn dkm_last_error() -> i32;
    fn dkm_set_glass_edge_v1(hwnd: usize, edge: *const DkmGlassEdgeV1) -> i32;
    fn dkm_set_glass_tone_v1(hwnd: usize, tone: *const DkmGlassToneV1) -> i32;
    // 由 native/glass_style_bridge.cpp 导出，参数由 DKMaterial 归一化。
    fn din_set_glass_style(
        hwnd: usize,
        thickness: f32,
        accent_rgb: u32,
        accent: f32,
        fill: f32,
    ) -> i32;
    fn din_material_ready(hwnd: usize) -> i32;
    fn din_material_host(hwnd: usize) -> usize;
}

/// 材质外观参数配置。
#[derive(Debug, Clone, Copy)]
pub struct GlassParams {
    pub rgb: u32,
    pub blur: f32,
    pub tint: f32,
    pub overlay: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub system_luminosity: f32,
    pub corner_radius_dip: f32,
    pub shadow_strength: f32,
    pub flags: u32,
    pub blend_policy: BlendPolicy,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            rgb: 0x00F4_F7FA,
            blur: 28.0,
            tint: 14.0,
            overlay: 24.0,
            saturation: 115.0,
            brightness: 100.0,
            system_luminosity: 70.0,
            corner_radius_dip: 8.0,
            shadow_strength: 0.0,
            flags: GlassFlags::NONE,
            blend_policy: BlendPolicy::MultiLayerHost,
        }
    }
}

impl GlassParams {
    pub fn to_abi(&self) -> DkmGlassParamsV1 {
        DkmGlassParamsV1 {
            struct_size: size_of::<DkmGlassParamsV1>() as u32,
            abi_version: DKM_ABI_VERSION_1,
            rgb: self.rgb & 0x00FF_FFFF,
            blur: self.blur.clamp(0.0, 100.0),
            tint: self.tint.clamp(0.0, 100.0),
            overlay: self.overlay.clamp(0.0, 100.0),
            saturation: self.saturation.clamp(0.0, 200.0),
            brightness: self.brightness.clamp(0.0, 200.0),
            system_luminosity: self.system_luminosity.clamp(0.0, 100.0),
            corner_radius_dip: self.corner_radius_dip.max(0.0),
            shadow_strength: self.shadow_strength.clamp(0.0, 100.0),
            flags: self.flags,
            blend_policy: self.blend_policy as u32,
        }
    }
}

/// 玻璃厚度：沿玻璃轮廓内侧画一圈倒角高光，让面板看起来有厚度；开启玻璃样式时边缘还会折射背景。
///
/// 由桌面亚克力（3）、液态玻璃（6）、持久亚克力（8）画在背后的伴生玻璃里；其他材质不画。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassEdge {
    /// 整条立体边的宽度（0–16 DIP），0 = 不画。
    pub thickness_dip: f32,
    /// 光从哪边来：0 上、90 右、180 下、270 左，315 = 左上。
    pub light_angle_deg: f32,
    /// 高光强度（0–200%），100 = 标准。
    pub intensity: f32,
}

impl Default for GlassEdge {
    fn default() -> Self {
        Self {
            thickness_dip: 4.0,
            light_angle_deg: 315.0,
            intensity: 100.0,
        }
    }
}

impl GlassEdge {
    pub fn to_abi(&self) -> DkmGlassEdgeV1 {
        DkmGlassEdgeV1 {
            struct_size: size_of::<DkmGlassEdgeV1>() as u32,
            abi_version: DKM_ABI_VERSION_1,
            thickness_dip: self.thickness_dip.clamp(0.0, 16.0),
            // DKMaterial 1.3 起立体边逐像素绘制，不再使用层数；仍需给出合法值。
            layers: 2,
            light_angle_deg: self.light_angle_deg.rem_euclid(360.0),
            intensity: self.intensity.clamp(0.0, 200.0),
        }
    }
}

/// 防发灰（亮度曲线）：只动亮度、颜色用饱和度补回。
///
/// 浅色主题看 `floor`：白色亚克力盖在黑色窗口上时最暗也有这么亮；深色主题看 `ceiling`：
/// 黑色亚克力盖在白色窗口上时最亮也只到这么亮。由桌面亚克力（3）和持久亚克力（8）画，其他材质忽略。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlassTone {
    /// 浅色主题：0 = 关，最大 0.85。
    pub floor: f32,
    /// 深色主题：0 = 关，否则 0.15..=1。
    pub ceiling: f32,
    /// 中间调曲线 0.5..=1，推荐 0.75。
    pub exponent: f32,
}

impl GlassTone {
    /// 防发灰强度（0..=100）换算成曲线：浅色地板 = 强度 × 0.85，深色天花板 = 1 − 强度 × 0.85。
    pub fn from_strength(strength: u32, dark: bool) -> Self {
        let s = strength.min(100);
        if s == 0 {
            return Self::default();
        }
        let k = s as f32 / 100.0 * 0.85;
        if dark {
            Self {
                floor: 0.0,
                ceiling: 1.0 - k,
                exponent: 0.75,
            }
        } else {
            Self {
                floor: k,
                ceiling: 0.0,
                exponent: 0.75,
            }
        }
    }

    pub fn to_abi(&self) -> DkmGlassToneV1 {
        let ceiling = if self.ceiling > 0.0 {
            self.ceiling.clamp(0.15, 1.0)
        } else {
            0.0
        };
        let exponent = if self.exponent > 0.0 {
            self.exponent.clamp(0.5, 1.0)
        } else {
            0.75
        };
        DkmGlassToneV1 {
            struct_size: size_of::<DkmGlassToneV1>() as u32,
            abi_version: DKM_ABI_VERSION_1,
            floor: self.floor.clamp(0.0, 0.85),
            ceiling,
            exponent,
        }
    }
}

/// 玻璃样式（DKMaterial 1.3 预览）：由厚度统一决定模糊、饱和度与明暗，颜色取自背景。
///
/// 只有桌面亚克力（3）和持久亚克力（8）会画；设置后这两种材质不再使用 [`GlassParams`] 的
/// 颜色、模糊、染色、叠层、饱和度、亮度、系统亮度，也不再使用 [`GlassTone`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassStyle {
    /// 0 = 超薄，1/3 = 薄，2/3 = 标准，1 = 厚。
    pub thickness: f32,
    /// 强调色 `0x00RRGGBB`。
    pub accent_rgb: u32,
    /// 强调色浓度 0..=1，0 = 不着色。
    pub accent: f32,
    /// 整块玻璃上叠的卡片底色 0..=1。
    pub fill: f32,
}

/// 系统材质能力快照。
#[derive(Debug, Clone, Copy)]
pub struct MaterialCapabilities {
    pub os_major: u32,
    pub os_minor: u32,
    pub os_build: u32,
    pub dwm_composition_enabled: bool,
    pub transparency_enabled: bool,
    pub high_contrast_enabled: bool,
    pub screen_reader_active: bool,
    pub remote_session: bool,
    pub system_backdrop_supported: bool,
    pub backdrop_allowed: bool,
}

/// 窗口材质绑定后的实际运行结果。
#[derive(Debug, Clone, Copy)]
pub struct MaterialResult {
    pub requested: MaterialKind,
    pub actual: MaterialBackend,
    pub fallback_reason: MaterialFallbackReason,
    pub hresult: i32,
    pub state: u32,
}

impl MaterialResult {
    #[inline]
    pub const fn is_active(&self) -> bool {
        self.state != 0 && !matches!(self.actual, MaterialBackend::Solid)
    }
}

/// 查询当前系统的 `DKMaterial` 能力快照。
pub fn query_material_capabilities() -> Option<MaterialCapabilities> {
    #[cfg(target_os = "windows")]
    {
        let mut raw = DkmCapabilitiesV1 {
            struct_size: size_of::<DkmCapabilitiesV1>() as u32,
            abi_version: DKM_ABI_VERSION_1,
            ..Default::default()
        };
        let hr = unsafe { dkm_query_capabilities_v1(&mut raw) };
        if hr < 0 {
            return None;
        }
        Some(MaterialCapabilities {
            os_major: raw.os_major,
            os_minor: raw.os_minor,
            os_build: raw.os_build,
            dwm_composition_enabled: raw.dwm_composition_enabled != 0,
            transparency_enabled: raw.transparency_enabled != 0,
            high_contrast_enabled: raw.high_contrast_enabled != 0,
            screen_reader_active: raw.screen_reader_active != 0,
            remote_session: raw.remote_session != 0,
            system_backdrop_supported: raw.system_backdrop_supported != 0,
            backdrop_allowed: raw.backdrop_allowed != 0,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// 查询 `DKMaterial` ABI 版本号。
pub fn material_abi_version() -> u32 {
    #[cfg(target_os = "windows")]
    {
        unsafe { dkm_abi_version() }
    }
    #[cfg(not(target_os = "windows"))]
    {
        DKM_ABI_VERSION_1
    }
}

/// 获取最近一次 `DKMaterial` 失败 `HRESULT`。
pub fn material_last_error() -> i32 {
    #[cfg(target_os = "windows")]
    {
        unsafe { dkm_last_error() }
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// 尚未解除的材质会话：`(挂载线程, HWND)`。
static LIVE_SESSIONS: LiveSessions = LiveSessions(Mutex::new(Vec::new()));

struct LiveSessions(Mutex<Vec<(u32, usize)>>);

impl LiveSessions {
    fn with<R>(&self, f: impl FnOnce(&mut Vec<(u32, usize)>) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn add(&self, thread: u32, hwnd: usize) {
        self.with(|live| {
            live.retain(|&(_, h)| h != hwnd);
            live.push((thread, hwnd));
        });
    }

    /// 返回会话此前是否仍挂载；已被统一解除时为 `false`。
    fn remove(&self, hwnd: usize) -> bool {
        self.with(|live| {
            let before = live.len();
            live.retain(|&(_, h)| h != hwnd);
            live.len() != before
        })
    }

    fn take_thread(&self, thread: u32) -> Vec<usize> {
        self.with(|live| {
            let taken = live.iter().filter(|s| s.0 == thread).map(|s| s.1).collect();
            live.retain(|s| s.0 != thread);
            taken
        })
    }
}

/// 解除当前线程的全部材质会话，必须在主线程退出 `main` 之前调用。
///
/// 窗口状态多存放在 `thread_local!` 中，主线程的线程局部变量要到 `ExitProcess` 才析构，
/// 而 DKMaterial 的全局会话表那时已经释放，再 `dkm_detach` 就会访问失效内存。
/// 这里提前解除后，之后的 [`MaterialSession`] 析构不再调用引擎。
pub fn detach_thread_sessions() {
    for hwnd in LIVE_SESSIONS.take_thread(unsafe { GetCurrentThreadId() }) {
        unsafe { dkm_detach(hwnd) };
    }
}

/// `hwnd` 背后的玻璃特效是否已编译好。编译在挂载之后异步进行，完成前玻璃是空的；
/// 结果随本线程的消息循环到达，等待时要继续处理消息。没有玻璃的窗口始终返回 `true`。
pub fn material_ready(hwnd: HWND) -> bool {
    unsafe { din_material_ready(hwnd.0 as usize) != 0 }
}

/// `hwnd` 背后的伴生玻璃窗口；Mica、纯色等没有伴生窗口的材质返回 `None`。
pub fn material_host(hwnd: HWND) -> Option<HWND> {
    let host = unsafe { din_material_host(hwnd.0 as usize) };
    (host != 0).then_some(HWND(host as *mut core::ffi::c_void))
}

/// 绑定单个 `HWND` 的 RAII 材质会话，析构时自动 `dkm_detach`。
#[derive(Debug, Default)]
pub struct MaterialSession {
    hwnd: usize,
}

impl MaterialSession {
    pub const fn new() -> Self {
        Self { hwnd: 0 }
    }

    #[inline]
    pub const fn is_attached(&self) -> bool {
        self.hwnd != 0
    }

    pub fn attach(
        &mut self,
        hwnd: HWND,
        role: SurfaceRole,
        kind: MaterialKind,
        params: &GlassParams,
    ) -> Result<(), i32> {
        let target = hwnd.0 as usize;
        if target == 0 {
            return Err(-2147024809); // E_INVALIDARG
        }
        if self.hwnd != 0 && self.hwnd != target {
            self.detach();
        }
        let abi = params.to_abi();
        let hr = unsafe { dkm_attach_v1(target, role as u32, kind.to_abi(), &abi) };
        if hr >= 0 {
            self.hwnd = target;
            LIVE_SESSIONS.add(unsafe { GetCurrentThreadId() }, target);
            Ok(())
        } else {
            self.hwnd = 0;
            Err(hr)
        }
    }

    pub fn update(&self, params: &GlassParams) -> Result<(), i32> {
        if self.hwnd == 0 {
            return Err(-2147024890); // E_HANDLE
        }
        let abi = params.to_abi();
        let hr = unsafe { dkm_update_v1(self.hwnd, &abi) };
        if hr >= 0 {
            Ok(())
        } else {
            Err(hr)
        }
    }

    /// 设置玻璃厚度（立体边）。当前后端不画立体边时返回 `E_NOTIMPL`，值仍会保留到下次挂载。
    pub fn set_glass_edge(&self, edge: &GlassEdge) -> Result<(), i32> {
        if self.hwnd == 0 {
            return Err(-2147024890); // E_HANDLE
        }
        let abi = edge.to_abi();
        let hr = unsafe { dkm_set_glass_edge_v1(self.hwnd, &abi) };
        if hr >= 0 {
            Ok(())
        } else {
            Err(hr)
        }
    }

    /// 设置防发灰曲线。当前后端不画时返回 `E_NOTIMPL`，值仍会保留到下次挂载。
    pub fn set_glass_tone(&self, tone: &GlassTone) -> Result<(), i32> {
        if self.hwnd == 0 {
            return Err(-2147024890); // E_HANDLE
        }
        let abi = tone.to_abi();
        let hr = unsafe { dkm_set_glass_tone_v1(self.hwnd, &abi) };
        if hr >= 0 {
            Ok(())
        } else {
            Err(hr)
        }
    }

    /// 设置玻璃样式，直到会话解除前一直生效。当前后端不画时返回 `E_NOTIMPL`。
    pub fn set_glass_style(&self, style: &GlassStyle) -> Result<(), i32> {
        if self.hwnd == 0 {
            return Err(-2147024890); // E_HANDLE
        }
        let hr = unsafe {
            din_set_glass_style(
                self.hwnd,
                style.thickness,
                style.accent_rgb,
                style.accent,
                style.fill,
            )
        };
        if hr >= 0 {
            Ok(())
        } else {
            Err(hr)
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_visible(self.hwnd, i32::from(visible));
            }
        }
    }

    pub fn set_opacity(&self, opacity: f32) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_opacity(self.hwnd, opacity.clamp(0.0, 1.0));
            }
        }
    }

    pub fn set_bubble_beak(&self, beak_height_dip: f32, direction: i32) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_bubble_beak(self.hwnd, beak_height_dip, direction);
            }
        }
    }

    pub fn resize(&self, width_px: u32, height_px: u32, dpi: f32) {
        if self.hwnd != 0 && width_px > 0 && height_px > 0 {
            unsafe {
                let _ = dkm_resize(self.hwnd, width_px, height_px, dpi);
            }
        }
    }

    pub fn sync(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_sync(self.hwnd);
            }
        }
    }

    pub fn paint_control(&self, child_hwnd: HWND, shapes: &[DkmControlShapeV1]) -> bool {
        if self.hwnd == 0 || child_hwnd.0.is_null() || shapes.is_empty() {
            return false;
        }
        let hr = unsafe {
            dkm_paint_control_v1(
                self.hwnd,
                child_hwnd.0 as usize,
                shapes.as_ptr(),
                shapes.len(),
            )
        };
        hr >= 0
    }

    pub fn remove_control(&self, child_hwnd: HWND) {
        if self.hwnd != 0 && !child_hwnd.0.is_null() {
            unsafe {
                let _ = dkm_remove_control(self.hwnd, child_hwnd.0 as usize);
            }
        }
    }

    pub fn query_result(&self) -> Option<MaterialResult> {
        if self.hwnd == 0 {
            return None;
        }
        let mut raw = DkmMaterialResult::default();
        let hr = unsafe { dkm_query_result_v1(self.hwnd, &mut raw) };
        if hr < 0 {
            return None;
        }
        Some(MaterialResult {
            requested: MaterialKind::from_abi(raw.requested),
            actual: MaterialBackend::from_abi(raw.actual),
            fallback_reason: MaterialFallbackReason::from_abi(raw.fallback_reason),
            hresult: raw.hresult,
            state: raw.state,
        })
    }

    pub fn detach(&mut self) {
        if self.hwnd != 0 {
            let target = self.hwnd;
            self.hwnd = 0;
            if LIVE_SESSIONS.remove(target) {
                unsafe { dkm_detach(target) };
            }
        }
    }
}

impl Drop for MaterialSession {
    fn drop(&mut self) {
        self.detach();
    }
}

/// 查找紧邻在宿主窗口 Z 轴下方的 `DKMaterial.BackdropHost` 伴生窗口句柄。
///
/// 供需要屏蔽屏幕捕获的悬浮窗（如屏幕画笔工具坞、长截图栏、按键气泡）将伴生毛玻璃底板
/// 一并标记 `WDA_EXCLUDEFROMCAPTURE`，避免截屏/录屏时残余模糊底影。
pub fn find_backdrop_host_hwnd(owner_hwnd: HWND) -> Option<HWND> {
    if owner_hwnd.0.is_null() {
        return None;
    }
    unsafe {
        let my_pid = GetCurrentProcessId();
        let mut cur = owner_hwnd;
        let mut class_buf = [0u16; 64];
        for _ in 0..4 {
            let Ok(next) = GetWindow(cur, GW_HWNDNEXT) else {
                break;
            };
            if next.0.is_null() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(next, Some(&mut pid));
            if pid == my_pid {
                let len = GetClassNameW(next, &mut class_buf) as usize;
                if len > 0 {
                    let cls = String::from_utf16_lossy(&class_buf[..len]);
                    if cls == BACKDROP_HOST_CLASS {
                        return Some(next);
                    }
                }
            }
            cur = next;
        }
    }
    None
}

/// 读取当前 Windows 用户应用深色主题设置（`AppsUseLightTheme == 0` 视为深色模式）。
pub fn is_system_dark_mode() -> bool {
    unsafe {
        let mut val: u32 = 1;
        let mut size = size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        );
        status == ERROR_SUCCESS && val == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_struct_layouts_match_c_header() {
        assert_eq!(size_of::<DkmGlassParamsV1>(), 52);
        assert_eq!(size_of::<DkmControlShapeV1>(), 24);
        assert_eq!(size_of::<DkmMaterialResult>(), 20);
        assert_eq!(size_of::<DkmCapabilitiesV1>(), 28);
        assert_eq!(size_of::<DkmGlassEdgeV1>(), 24);

        let edge = GlassEdge::default().to_abi();
        let edge_base = std::ptr::addr_of!(edge) as usize;
        assert_eq!(std::ptr::addr_of!(edge.intensity) as usize - edge_base, 20);
        assert_eq!(edge.struct_size, 24);

        let sample = GlassParams::default().to_abi();
        let base = std::ptr::addr_of!(sample) as usize;
        let policy_off = std::ptr::addr_of!(sample.blend_policy) as usize - base;
        assert_eq!(policy_off, 48);
    }

    #[test]
    fn detached_sessions_are_not_detached_again() {
        let live = LiveSessions(Mutex::new(Vec::new()));
        live.add(1, 10);
        live.add(1, 11);
        live.add(2, 20);
        live.add(1, 10); // 同一窗口重复挂载只算一个会话
        assert_eq!(live.take_thread(1), vec![11, 10]);
        assert!(!live.remove(10));
        assert!(live.remove(20)); // 其他线程的会话不受影响
        assert!(!live.remove(20));
    }

    #[test]
    fn material_kind_keys_and_abi_round_trip() {
        for kind in [
            MaterialKind::Solid,
            MaterialKind::Mica,
            MaterialKind::MicaAlt,
            MaterialKind::DesktopAcrylic,
            MaterialKind::Aero,
            MaterialKind::LiquidGlass,
            MaterialKind::AlphaTransparency,
            MaterialKind::PersistentAcrylic,
        ] {
            assert_eq!(MaterialKind::from_key(kind.as_key()), kind);
            assert_eq!(MaterialKind::from_abi(kind.to_abi()), kind);
        }
        assert_eq!(
            MaterialKind::from_key("unknown"),
            MaterialKind::DesktopAcrylic
        );
    }

    #[test]
    fn glass_edge_abi_clamps() {
        let edge = GlassEdge {
            thickness_dip: 40.0,
            light_angle_deg: -45.0,
            intensity: 900.0,
        }
        .to_abi();
        assert_eq!(edge.thickness_dip, 16.0);
        assert_eq!(edge.layers, 2);
        assert_eq!(edge.light_angle_deg, 315.0);
        assert_eq!(edge.intensity, 200.0);
    }

    #[test]
    fn glass_tone_strength_maps_to_floor_and_ceiling() {
        assert_eq!(size_of::<DkmGlassToneV1>(), 20);
        let off = GlassTone::from_strength(0, false).to_abi();
        assert_eq!((off.floor, off.ceiling), (0.0, 0.0));
        let light = GlassTone::from_strength(100, false).to_abi();
        assert!((light.floor - 0.85).abs() < 1e-6 && light.ceiling == 0.0);
        let dark = GlassTone::from_strength(100, true).to_abi();
        assert!(dark.floor == 0.0 && (dark.ceiling - 0.15).abs() < 1e-6);
        let dark_half = GlassTone::from_strength(50, true).to_abi();
        assert!((dark_half.ceiling - 0.575).abs() < 1e-6);
        assert_eq!(
            GlassTone::from_strength(500, false),
            GlassTone::from_strength(100, false)
        );
    }

    #[test]
    fn abi_version_matches_expected() {
        assert_eq!(material_abi_version(), DKM_ABI_VERSION_1);
    }
}
