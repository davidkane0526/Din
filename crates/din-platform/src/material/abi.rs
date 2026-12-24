//! 与 DKMaterial 交换的数据结构。

use din_core::GlassEdge;
use std::mem::size_of;

pub const DKM_ABI_VERSION_1: u32 = 1;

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

/// 与 `glass_style_bridge.cpp` 的 `DinGlassStyle` 一致。
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DinGlassStyle {
    pub thickness: f32,
    pub accent_rgb: u32,
    pub accent: f32,
    pub fill: f32,
}

pub fn edge_to_abi(edge: &GlassEdge) -> DkmGlassEdgeV1 {
    DkmGlassEdgeV1 {
        struct_size: size_of::<DkmGlassEdgeV1>() as u32,
        abi_version: DKM_ABI_VERSION_1,
        thickness_dip: edge.thickness_dip.clamp(0.0, 16.0),
        // DKMaterial 1.3 起立体边逐像素绘制，不再使用层数；仍需给出合法值。
        layers: 2,
        light_angle_deg: edge.light_angle_deg.rem_euclid(360.0),
        intensity: edge.intensity.clamp(0.0, 200.0),
    }
}
