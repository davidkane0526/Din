//! 外观材质卡片。

use super::super::controls::PageCtx;
use super::super::{
    DropdownId, MaterialRows, MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS,
    MATERIAL_BRIGHTNESS_OPTIONS, MATERIAL_EDGE_INTENSITY_OPTIONS, MATERIAL_EDGE_LIGHT_OPTIONS,
    MATERIAL_EDGE_THICKNESS_OPTIONS, MATERIAL_KIND_OPTIONS, MATERIAL_LUMINOSITY_OPTIONS,
    MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS, MATERIAL_SATURATION_OPTIONS,
    MATERIAL_SHADOW_OPTIONS, MATERIAL_STYLE_PERCENT_OPTIONS, MATERIAL_STYLE_THICKNESS_OPTIONS,
    MATERIAL_TINT_OPTIONS, MATERIAL_TINT_STRENGTH_OPTIONS,
};
use crate::config::AppConfig;
use crate::controls::draw_panel_card_themed;
use crate::text::{measure_text_width, TextStyle};
use crate::theme::MaterialTint;
use din_core::{tr, PhysicalRect};

/// 光晕色板圆点颜色，与 PIN_GLOW_COLOR_OPTIONS 顺序一一对应。
pub const GLOW_SWATCH_COLORS: [din_core::Rgba; 7] = [
    din_core::Rgba::new(0x3B, 0x82, 0xF6, 0xFF),
    din_core::Rgba::new(0x06, 0xB6, 0xD4, 0xFF),
    din_core::Rgba::new(0xA8, 0x55, 0xF7, 0xFF),
    din_core::Rgba::new(0xEC, 0x48, 0x99, 0xFF),
    din_core::Rgba::new(0xF9, 0x73, 0x16, 0xFF),
    din_core::Rgba::new(0x22, 0xC5, 0x5E, 0xFF),
    din_core::Rgba::new(0xF5, 0xF5, 0xF5, 0xFF),
];

/// 某一主题的材质卡片：种类/色调下拉 + 数值滑杆 + 混合策略分段。返回卡片底边。
pub fn render_material_set_card(
    ctx: &mut PageCtx<'_, '_>,
    cfg: &AppConfig,
    dark: bool,
    mut cy: i32,
) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let set = cfg.material_set(dark);
    let title = if dark {
        tr!("深色主题材质", "Material for dark theme")
    } else {
        tr!("浅色主题材质", "Material for light theme")
    };
    ctx.draw_section_title(cy, title);
    cy += (48.0 * s).round() as i32;

    let rows = MaterialRows::of(&set);
    let card_h = pt.card_pad_y * 2 + pt.row_h * rows.count();
    // 最后一行下方不画分隔线。
    let last_row_y = cy + card_h - pt.card_pad_y - pt.row_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    let kind_label = MATERIAL_KIND_OPTIONS
        .iter()
        .find(|(k, _)| *k == set.kind)
        .map(|(_, l)| l.text())
        .unwrap_or(MATERIAL_KIND_OPTIONS[0].1.text());
    ctx.dropdown_row(
        ry,
        tr!("背景材质", "Background material"),
        Some(tr!(
            "窗口背景的模糊与透光效果",
            "Blur and transparency of window backgrounds"
        )),
        kind_label,
        DropdownId::MaterialKind(dark),
        ry < last_row_y,
    );
    ry += pt.row_h;
    if !rows.base {
        return cy + card_h;
    }

    let tint_label = MATERIAL_TINT_OPTIONS
        .iter()
        .find(|(k, _)| *k == set.tint)
        .map(|(_, l)| l.text())
        .unwrap_or(MATERIAL_TINT_OPTIONS[0].1.text());
    ctx.dropdown_row(
        ry,
        tr!("强调色", "Accent color"),
        None,
        tint_label,
        DropdownId::MaterialTint(dark),
        ry < last_row_y,
    );
    // 在"强调色"文字后画一个当前颜色的小色点。
    {
        let rgb = MaterialTint::from_key(set.tint).glass_rgb(dark);
        let color = din_core::Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0xFF);
        let lw = measure_text_width(tr!("强调色", "Accent color"), TextStyle::UiBody, s);
        let r = 6.0 * s;
        let cx = ctx.inner_x() as f32 + lw + 10.0 * s + r;
        let cyc = ry as f32 + pt.row_h as f32 * 0.5;
        ctx.surface
            .fill_circle(cx, cyc, r + 1.0, ctx.palette.control_border);
        ctx.surface.fill_circle(cx, cyc, r, color);
    }
    ry += pt.row_h;

    // 数值型材质参数统一滑杆：档位与原下拉选项一一对应，配置语义不变。
    macro_rules! slider {
        ($label:expr, $dd:expr, $opts:expr, $cur:expr, $fmt:expr) => {{
            let idx = $opts.iter().position(|(v, _)| *v == $cur).unwrap_or(0);
            ctx.slider_row(
                ry,
                $label,
                None,
                $dd,
                $opts.len(),
                idx,
                &format!($fmt, $cur),
                ry < last_row_y,
            );
            ry += pt.row_h;
        }};
    }
    macro_rules! named_slider {
        ($label:expr, $dd:expr, $opts:expr, $cur:expr) => {{
            let idx = $opts.iter().position(|(v, _)| *v == $cur).unwrap_or(0);
            let count = $opts.len();
            ctx.slider_row(
                ry,
                $label,
                None,
                $dd,
                count,
                idx,
                $opts[idx].1.text(),
                ry < last_row_y,
            );
            ry += pt.row_h;
        }};
    }
    slider!(
        tr!("材质不透明度", "Material opacity"),
        DropdownId::MaterialOpacity(dark),
        MATERIAL_OPACITY_OPTIONS,
        set.opacity,
        "{}%"
    );
    if rows.style {
        named_slider!(
            tr!("材质厚度", "Material thickness"),
            DropdownId::MaterialStyleThickness(dark),
            MATERIAL_STYLE_THICKNESS_OPTIONS,
            set.style_thickness
        );
        if rows.style_accent {
            named_slider!(
                tr!("强调色浓度", "Accent color strength"),
                DropdownId::MaterialStyleAccent(dark),
                MATERIAL_STYLE_PERCENT_OPTIONS,
                set.style_accent
            );
        }
        named_slider!(
            tr!("底色浓度", "Surface color strength"),
            DropdownId::MaterialStyleFill(dark),
            MATERIAL_STYLE_PERCENT_OPTIONS,
            set.style_fill
        );
    }
    if rows.optics {
        slider!(
            tr!("模糊强度", "Blur strength"),
            DropdownId::MaterialBlur(dark),
            MATERIAL_BLUR_OPTIONS,
            set.blur,
            "{}"
        );
    }
    if rows.tinting {
        slider!(
            tr!("染色强度", "Tint amount"),
            DropdownId::MaterialTintStrength(dark),
            MATERIAL_TINT_STRENGTH_OPTIONS,
            set.tint_strength,
            "{}%"
        );
        slider!(
            tr!("叠层浓度", "Overlay strength"),
            DropdownId::MaterialOverlay(dark),
            MATERIAL_OVERLAY_OPTIONS,
            set.overlay,
            "{}%"
        );
    }
    if rows.optics {
        slider!(
            tr!("色彩饱和度", "Color saturation"),
            DropdownId::MaterialSaturation(dark),
            MATERIAL_SATURATION_OPTIONS,
            set.saturation,
            "{}%"
        );
        slider!(
            tr!("画面亮度", "Brightness"),
            DropdownId::MaterialBrightness(dark),
            MATERIAL_BRIGHTNESS_OPTIONS,
            set.brightness,
            "{}%"
        );
    }
    if rows.luminosity {
        slider!(
            tr!("系统亮度", "System luminosity"),
            DropdownId::MaterialLuminosity(dark),
            MATERIAL_LUMINOSITY_OPTIONS,
            set.luminosity,
            "{}%"
        );
    }
    if rows.shape {
        slider!(
            tr!("阴影强度", "Shadow strength"),
            DropdownId::MaterialShadow(dark),
            MATERIAL_SHADOW_OPTIONS,
            set.shadow,
            "{}%"
        );
        // 玻璃厚度（DKMaterial 立体边）：桌面亚克力、液态玻璃、常驻亚克力有效。
        {
            let label = MATERIAL_EDGE_THICKNESS_OPTIONS
                .iter()
                .find(|(v, _)| *v == set.edge_thickness)
                .map(|(_, l)| l.text())
                .unwrap_or("4 DIP");
            let idx = MATERIAL_EDGE_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == set.edge_thickness)
                .unwrap_or(3);
            ctx.slider_row(
                ry,
                tr!("玻璃厚度", "Glass thickness"),
                None,
                DropdownId::MaterialEdgeThickness(dark),
                MATERIAL_EDGE_THICKNESS_OPTIONS.len(),
                idx,
                label,
                ry < last_row_y,
            );
            ry += pt.row_h;
        }
    }
    if rows.edge_light {
        {
            let label = MATERIAL_EDGE_LIGHT_OPTIONS
                .iter()
                .find(|(v, _)| *v == set.edge_light)
                .map(|(_, l)| l.text())
                .unwrap_or(tr!("左上", "Top left"));
            let idx = MATERIAL_EDGE_LIGHT_OPTIONS
                .iter()
                .position(|(v, _)| *v == set.edge_light)
                .unwrap_or(7);
            ctx.slider_row(
                ry,
                tr!("光照方向", "Light direction"),
                None,
                DropdownId::MaterialEdgeLight(dark),
                MATERIAL_EDGE_LIGHT_OPTIONS.len(),
                idx,
                label,
                ry < last_row_y,
            );
            ry += pt.row_h;
        }
        slider!(
            tr!("边缘高光", "Edge highlight"),
            DropdownId::MaterialEdgeIntensity(dark),
            MATERIAL_EDGE_INTENSITY_OPTIONS,
            set.edge_intensity,
            "{}%"
        );
    }
    if !rows.blend {
        return cy + card_h;
    }

    let bp_idx = MATERIAL_BLEND_POLICY_OPTIONS
        .iter()
        .position(|(k, _)| *k == set.blend_policy)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        tr!("混合策略", "Blending"),
        None,
        DropdownId::MaterialBlendPolicy(dark),
        &MATERIAL_BLEND_POLICY_OPTIONS.map(|(_, l)| l.text()),
        bp_idx,
        false,
    );

    cy + card_h
}
