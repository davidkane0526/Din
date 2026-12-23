//! 背景材质的取值类型。数值与 `DKMaterial` 的 ABI 一致，不依赖任何平台接口。

use crate::tr;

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
            Self::Mica => tr!("云母", "Mica"),
            Self::MicaAlt => tr!("云母 Alt", "Mica Alt"),
            Self::DesktopAcrylic => tr!("桌面亚克力（推荐）", "Desktop acrylic (recommended)"),
            Self::Aero => tr!("Aero 玻璃", "Aero glass"),
            Self::GaussianBlur => tr!("高斯模糊", "Gaussian blur"),
            Self::LiquidGlass => tr!("液态玻璃", "Liquid glass"),
            Self::AlphaTransparency => tr!("纯透明", "Transparent"),
            Self::PersistentAcrylic => tr!("常驻亚克力", "Persistent acrylic"),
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

/// 玻璃厚度：沿玻璃轮廓内侧画一圈倒角高光，让面板看起来有厚度；开启玻璃样式时边缘还会折射背景。
///
/// 由桌面亚克力（3）、液态玻璃（6）、常驻亚克力（8）画在背后的伴生玻璃里；其他材质不画。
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

/// 玻璃样式（DKMaterial 1.3 预览）：由厚度统一决定模糊、饱和度与明暗，颜色取自背景。
///
/// 只有桌面亚克力（3）和常驻亚克力（8）会画；设置后这两种材质不再使用 `GlassParams` 的
/// 颜色、模糊、染色、叠层、饱和度、亮度和系统亮度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassStyle {
    /// 0 = 超薄，1/3 = 薄，2/3 = 标准，1 = 厚。
    pub thickness: f32,
    /// 强调色 `0x00RRGGBB`。
    pub accent_rgb: u32,
    /// 强调色浓度 0..=1，0 = 不着色。
    pub accent: f32,
    /// 整块玻璃上叠的底色浓度 0..=1。
    pub fill: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
