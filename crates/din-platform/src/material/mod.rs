//! 原生 `DKMaterial` 背景材质引擎 FFI 绑定与 RAII 会话封装。
//!
//! 直接静态链接 `third_party/DKMaterial`（无任何外部 DLL 依赖），提供：
//! - 窗口材质生命周期管理（[`MaterialSession`]，析构自动 `dkm_detach`）；
//! - 材质模式、后端状态、降级原因与参数构建的安全 Rust 抽象；
//! - 系统深浅色偏好探测（`AppsUseLightTheme`）与伴生毛玻璃宿主 HWND 探测。

mod abi;
mod session;

use self::abi::{DinGlassStyle, DKM_ABI_VERSION_1};
pub use self::abi::{
    DkmCapabilitiesV1, DkmControlShapeV1, DkmGlassEdgeV1, DkmGlassParamsV1, DkmMaterialResult,
};
pub use self::session::{detach_thread_sessions, MaterialSession};
use din_core::{tr, BlendPolicy, MaterialKind};
use std::mem::size_of;
use windows::core::w;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindow, GetWindowThreadProcessId, GW_HWNDNEXT,
};

const BACKDROP_HOST_CLASS: &str = "DKMaterial.BackdropHost";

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

#[cfg(target_os = "windows")]
extern "system" {
    fn dkm_abi_version() -> u32;
    fn dkm_query_capabilities_v1(out_caps: *mut DkmCapabilitiesV1) -> i32;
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
    // 由 native/glass_style_bridge.cpp 导出，参数由 DKMaterial 归一化。
    fn din_attach_material(
        hwnd: usize,
        role: u32,
        kind: u32,
        params: *const DkmGlassParamsV1,
        edge: *const DkmGlassEdgeV1,
        style: *const DinGlassStyle,
        flat: i32,
    ) -> i32;
    fn din_material_ready(hwnd: usize) -> i32;
    fn din_material_host(hwnd: usize) -> usize;
}

/// 材质外观参数配置。
#[derive(Debug, Clone, Copy, PartialEq)]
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
mod tests;
