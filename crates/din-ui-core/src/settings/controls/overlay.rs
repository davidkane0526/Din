//! 盖在页面之上的内容：下拉列表与提示。

use super::super::{
    language_index, ocr_options, translate_options, update_channel_index, ControlId, DropdownId,
    HitItem, NoticeKind, SettingsTab, AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS,
    ANNO_TEXT_SIZE_OPTIONS, ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS,
    HISTORY_LIMIT_OPTIONS, LANGUAGE_OPTIONS, MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS,
    MATERIAL_BRIGHTNESS_OPTIONS, MATERIAL_EDGE_INTENSITY_OPTIONS, MATERIAL_EDGE_LIGHT_OPTIONS,
    MATERIAL_EDGE_THICKNESS_OPTIONS, MATERIAL_KIND_OPTIONS, MATERIAL_LUMINOSITY_OPTIONS,
    MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS, MATERIAL_SATURATION_OPTIONS,
    MATERIAL_SHADOW_OPTIONS, MATERIAL_STYLE_PERCENT_OPTIONS, MATERIAL_STYLE_THICKNESS_OPTIONS,
    MATERIAL_TINT_OPTIONS, MATERIAL_TINT_STRENGTH_OPTIONS, PIN_CARD_STYLE_OPTIONS,
    PIN_DBLCLK_OPTIONS, PIN_GLOW_BRIGHTNESS_OPTIONS, PIN_GLOW_COLOR_OPTIONS,
    PIN_GLOW_DISPLAY_OPTIONS, PIN_GLOW_THICKNESS_OPTIONS, SAVE_NAME_FORMAT_OPTIONS,
    SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS, UPDATE_CHANNEL_OPTIONS, WATERMARK_ANGLE_OPTIONS,
    WATERMARK_OPACITY_OPTIONS,
};
use super::sidebar::draw_sidebar;
use crate::config::AppConfig;
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT, DANGER, WHITE};
use din_core::{PhysicalRect, Plugin, Rgba};

/// 顶层覆盖合成所需快照参数（供 `blit_surface_with_overlay` 回调安全读取）。
pub struct OverlaySnapshot<'a> {
    pub width: i32,
    pub height: i32,
    pub sidebar_w: i32,
    pub scale: f32,
    pub palette: UiPalette,
    pub tab: SettingsTab,
    pub has_update_badge: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub update_available: Option<String>,
    pub saved_notice: Option<(NoticeKind, String)>,
    pub scrollbar_track: Option<PhysicalRect>,
    pub scrollbar_thumb: Option<PhysicalRect>,
    pub dragging_sb: bool,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub hovered: Option<ControlId>,
    pub config: &'a AppConfig,
    pub plugins: &'a [Plugin],
}

/// 第二阶段顶层合成：依次绘制左侧边栏、保存提示、现代半透明滚动条与悬浮下拉菜单。
pub fn draw_overlay_layer(
    snap: &OverlaySnapshot<'_>,
    overlay_surface: &mut Surface<'_>,
    overlay_texts: &mut Vec<TextRun>,
    overlay_hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;

    // 1. 左侧边栏：搜索框 + 分页导航 + 底部版本状态，整列盖住滚动到其下方的内容。
    draw_sidebar(snap, overlay_surface, overlay_texts, overlay_hits);

    // 保存提示：底部居中的小胶囊，不挡分页条。
    if let Some((kind, notice)) = snap.saved_notice.as_ref() {
        let (bg, fg, prefix) = match kind {
            NoticeKind::Success => (p.success_soft, p.success_text, "✓"),
            NoticeKind::Warning => (p.danger_soft, DANGER, "!"),
        };
        let text = format!("{prefix}  {notice}");
        let tw = measure_text_width(&text, TextStyle::UiCaption, s).ceil() as i32;
        let nh = (30.0 * s).round() as i32;
        let nw = (tw + (32.0 * s).round() as i32).min(snap.width - (32.0 * s).round() as i32);
        let nr = PhysicalRect::new(
            (snap.width - nw) / 2,
            snap.height - nh - (18.0 * s).round() as i32,
            nw.max(1) as u32,
            nh as u32,
        );
        overlay_surface.fill_rounded_rect(nr, nh as f32 * 0.5, p.dropdown_bg);
        overlay_surface.fill_rounded_rect(nr, nh as f32 * 0.5, bg);
        overlay_surface.stroke_rounded_rect(nr, nh as f32 * 0.5, 1.0, p.border);
        overlay_texts.push(TextRun {
            x: nr.x,
            y: nr.y,
            width: nw,
            height: nh,
            text,
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: fg,
        });
    }

    // 2. 右侧现代半透明滚动条
    if let (Some(track), Some(thumb)) = (snap.scrollbar_track, snap.scrollbar_thumb) {
        let active_sb = snap.dragging_sb
            || matches!(
                snap.hovered,
                Some(ControlId::ScrollbarThumb | ControlId::ScrollbarTrack)
            );
        if active_sb {
            let tr_vis = PhysicalRect::new(thumb.x, track.y, thumb.width, track.height);
            overlay_surface.fill_rounded_rect(tr_vis, thumb.width as f32 * 0.5, p.scrollbar_track);
        }
        let thumb_col = if snap.dragging_sb {
            p.scrollbar_thumb_drag
        } else if active_sb {
            p.scrollbar_thumb_hover
        } else {
            p.scrollbar_thumb
        };
        overlay_surface.fill_rounded_rect(thumb, thumb.width as f32 * 0.5, thumb_col);
        overlay_hits.push(HitItem {
            id: ControlId::ScrollbarTrack,
            rect: track,
        });
        let hit_thumb = PhysicalRect::new(thumb.x - 4, thumb.y, thumb.width + 8, thumb.height);
        overlay_hits.push(HitItem {
            id: ControlId::ScrollbarThumb,
            rect: hit_thumb,
        });
    }

    // 3. 顶层悬浮下拉选项菜单
    let Some((dd_id, anchor)) = snap.open_dropdown else {
        return;
    };
    let cfg = snap.config;
    let (labels, selected_idx): (Vec<&str>, usize) = match dd_id {
        DropdownId::MaterialKind(dark) => {
            let cur = cfg.material_set(dark).kind;
            (
                MATERIAL_KIND_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_KIND_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialTint(dark) => {
            let cur = cfg.material_set(dark).tint;
            (
                MATERIAL_TINT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_TINT_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::Language => (
            LANGUAGE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            language_index(cfg),
        ),
        DropdownId::ThemeMode => (
            THEME_MODE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            THEME_MODE_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.theme_mode)
                .unwrap_or(0),
        ),
        DropdownId::MaterialBlur(dark) => {
            let cur = cfg.material_set(dark).blur;
            (
                MATERIAL_BLUR_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_BLUR_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialOpacity(dark) => {
            let cur = cfg.material_set(dark).opacity;
            (
                MATERIAL_OPACITY_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_OPACITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(4),
            )
        }
        DropdownId::MaterialTintStrength(dark) => {
            let cur = cfg.material_set(dark).tint_strength;
            (
                MATERIAL_TINT_STRENGTH_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_TINT_STRENGTH_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialOverlay(dark) => {
            let cur = cfg.material_set(dark).overlay;
            (
                MATERIAL_OVERLAY_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_OVERLAY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialSaturation(dark) => {
            let cur = cfg.material_set(dark).saturation;
            (
                MATERIAL_SATURATION_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_SATURATION_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialBrightness(dark) => {
            let cur = cfg.material_set(dark).brightness;
            (
                MATERIAL_BRIGHTNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_BRIGHTNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialLuminosity(dark) => {
            let cur = cfg.material_set(dark).luminosity;
            (
                MATERIAL_LUMINOSITY_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_LUMINOSITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialShadow(dark) => {
            let cur = cfg.material_set(dark).shadow;
            (
                MATERIAL_SHADOW_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_SHADOW_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialEdgeThickness(dark) => {
            let cur = cfg.material_set(dark).edge_thickness;
            (
                MATERIAL_EDGE_THICKNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_EDGE_THICKNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialStyleThickness(dark) => {
            let cur = cfg.material_set(dark).style_thickness;
            (
                MATERIAL_STYLE_THICKNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_THICKNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialStyleAccent(dark) => {
            let cur = cfg.material_set(dark).style_accent;
            (
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialStyleFill(dark) => {
            let cur = cfg.material_set(dark).style_fill;
            (
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialEdgeLight(dark) => {
            let cur = cfg.material_set(dark).edge_light;
            (
                MATERIAL_EDGE_LIGHT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_EDGE_LIGHT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(7),
            )
        }
        DropdownId::MaterialEdgeIntensity(dark) => {
            let cur = cfg.material_set(dark).edge_intensity;
            (
                MATERIAL_EDGE_INTENSITY_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_EDGE_INTENSITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialBlendPolicy(dark) => {
            let cur = cfg.material_set(dark).blend_policy;
            (
                MATERIAL_BLEND_POLICY_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_BLEND_POLICY_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::FloatingDockLayout => (
            FLOATING_DOCK_LAYOUT_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            FLOATING_DOCK_LAYOUT_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.floating_dock_layout)
                .unwrap_or(0),
        ),
        DropdownId::HistoryLimit => (
            HISTORY_LIMIT_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            HISTORY_LIMIT_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.history_limit)
                .unwrap_or(1),
        ),
        DropdownId::SnapMode => (
            SNAP_MODE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            usize::from(cfg.default_window_snap),
        ),
        DropdownId::PinCardStyle => (
            PIN_CARD_STYLE_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_CARD_STYLE_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_card_style)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowColor => (
            PIN_GLOW_COLOR_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_COLOR_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_color)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowThickness => (
            PIN_GLOW_THICKNESS_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_thickness)
                .unwrap_or(1),
        ),
        DropdownId::PinGlowBrightness => (
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_brightness)
                .unwrap_or(2),
        ),
        DropdownId::PinGlowDisplay => (
            PIN_GLOW_DISPLAY_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_DISPLAY_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_display)
                .unwrap_or(0),
        ),
        DropdownId::PinDoubleClick => (
            PIN_DBLCLK_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            PIN_DBLCLK_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_double_click)
                .unwrap_or(0),
        ),
        DropdownId::SaveNameFormat => (
            SAVE_NAME_FORMAT_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            SAVE_NAME_FORMAT_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.save_name_format)
                .unwrap_or(0),
        ),
        DropdownId::UpdateChannel => (
            UPDATE_CHANNEL_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            update_channel_index(cfg),
        ),
        DropdownId::AnnoThickness => (
            ANNO_THICKNESS_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.thickness)
                .unwrap_or(2),
        ),
        DropdownId::AnnoTextSize => (
            ANNO_TEXT_SIZE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_TEXT_SIZE_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.text_size)
                .unwrap_or(1),
        ),
        DropdownId::AnnoCornerRadius => (
            ANNO_CORNER_RADIUS_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_CORNER_RADIUS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.shape_corner_radius)
                .unwrap_or(0),
        ),
        DropdownId::WatermarkAngle => (
            WATERMARK_ANGLE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            WATERMARK_ANGLE_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.watermark_angle)
                .unwrap_or(0),
        ),
        DropdownId::WatermarkOpacity => (
            WATERMARK_OPACITY_OPTIONS.iter().map(|(_, l)| *l).collect(),
            WATERMARK_OPACITY_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.watermark_opacity)
                .unwrap_or(1),
        ),
        DropdownId::OcrEngine => pick(ocr_options(snap.plugins), &cfg.ocr_engine),
        DropdownId::TranslateEngine => pick(translate_options(snap.plugins), &cfg.translate_engine),
        DropdownId::AiProtocol => (
            AI_PROTOCOL_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            AI_PROTOCOL_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.ai_ocr_protocol)
                .unwrap_or(0),
        ),
    };

    let pad = (6.0 * s).round() as i32;
    let row_h = (30.0 * s).round() as i32;
    let pop_h = pad * 2 + row_h * labels.len() as i32;
    let pop_y = if anchor.bottom() + 4 + pop_h <= snap.height - 8 {
        anchor.bottom() + 4
    } else {
        (anchor.y - 4 - pop_h).max(8)
    };
    let pop_rect = PhysicalRect::new(anchor.x, pop_y, anchor.width, pop_h as u32);
    overlay_surface.draw_soft_shadow(pop_rect, 8.0 * s, (3.0 * s).round() as i32);
    overlay_surface.fill_rounded_rect(pop_rect, 8.0 * s, p.dropdown_bg);
    overlay_surface.stroke_rounded_rect(pop_rect, 8.0 * s, 1.0, p.border);

    for (i, label) in labels.iter().enumerate() {
        let opt_rect = PhysicalRect::new(
            pop_rect.x + pad,
            pop_rect.y + pad + i as i32 * row_h,
            (pop_rect.width as i32 - pad * 2).max(20) as u32,
            row_h as u32,
        );
        let id = ControlId::DropdownOption(dd_id, i);
        let is_sel = i == selected_idx;
        let is_hov = snap.hovered == Some(id);
        if is_sel {
            overlay_surface.fill_rounded_rect(opt_rect, 6.0 * s, ACCENT);
        } else if is_hov {
            overlay_surface.fill_rounded_rect(opt_rect, 6.0 * s, p.hover);
        }
        // 色调选项前画一个色点，方便直观挑选。
        let mut text_x = opt_rect.x + (10.0 * s).round() as i32;
        if let DropdownId::MaterialTint(dark) = dd_id {
            if let Some((key, _)) = MATERIAL_TINT_OPTIONS.get(i) {
                let rgb = crate::theme::MaterialTint::from_key(key).glass_rgb(dark);
                let c = Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0xFF);
                let r = 5.5 * s;
                let cx = text_x as f32 + r;
                let cy = opt_rect.y as f32 + row_h as f32 * 0.5;
                let ring = if is_sel { WHITE } else { p.control_border };
                overlay_surface.fill_circle(cx, cy, r + 1.0, ring);
                overlay_surface.fill_circle(cx, cy, r, c);
                text_x += (r * 2.0 + 8.0 * s).round() as i32;
            }
        }
        overlay_texts.push(TextRun {
            x: text_x,
            y: opt_rect.y,
            width: (opt_rect.right() - text_x - (10.0 * s).round() as i32).max(20),
            height: row_h,
            text: (*label).into(),
            style: if is_sel {
                TextStyle::UiBodySemibold
            } else {
                TextStyle::UiBody
            },
            align: TextAlign::LeftEllipsis,
            color: if is_sel { WHITE } else { p.text_primary },
        });
        overlay_hits.push(HitItem { id, rect: opt_rect });
    }
}

/// 列出名字和选中的是第几个；选中的插件已经不在时，哪一项都不标。
fn pick<'a>(options: Vec<(&'a str, &'a str)>, key: &str) -> (Vec<&'a str>, usize) {
    let at = options.iter().position(|(k, _)| *k == key);
    let labels = options.into_iter().map(|(_, l)| l).collect();
    (labels, at.unwrap_or(usize::MAX))
}
