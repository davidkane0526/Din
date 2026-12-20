//! 设置中心各分页内容绘制模块。
//!
//! 按侧边栏分页拆分为 8 个独立函数，仅保留必要且具备实际功能的设置项：
//! - 系统（开机自启、历史条数、数据目录预览与切换）；
//! - 截图与贴图（快捷键提示卡、元素吸附模式、贴图光晕外观/双击行为/默认置顶）；
//! - 标注（6 格自定义快捷色板、默认线宽/字号/圆角/文字描边、默认平铺水印样式与重置）；
//! - 保存（自动保存开关、默认保存目录预览/更改/打开、文件命名格式、前缀与示例）；
//! - 文字识别（引擎切换与就绪状态、本地自动检测、路径预览选择、AI 接口与连接测试）；
//! - 快捷键（全局热键录制与重置、内置快捷键参考表）；
//! - 配置迁移（独立菜单，仅提供导出配置与导入配置）；
//! - 关于（查看软件版本、检测更新源、自动/手动检查更新与导出诊断日志）。

use din_core::PhysicalRect;
use din_ocr::create_engine;
use din_platform::MAX_EXTRA_CAPTURE_HOTKEYS;

use crate::canvas::COLOR_PALETTE;
use crate::config::{AnnotationPrefs, AppConfig};
use crate::floating_ui::{
    draw_modern_button_themed, draw_modern_input_themed, draw_panel_card_themed, ButtonStyle,
    ButtonVariant,
};
use crate::icons::draw_app_icon;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{MaterialTint, ACCENT, DANGER};
use crate::updater::CURRENT_VERSION;

use super::controls::{draw_mini_checkerboard, InputAccessory, PageCtx, PathAction, PathKind};
use super::{
    ActiveHotkeys, ControlId, DropdownId, HitItem, HotkeyTarget, InputId, PathField, SettingsTab,
    AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS, ANNO_TEXT_SIZE_OPTIONS,
    ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS, HISTORY_LIMIT_OPTIONS,
    MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS, MATERIAL_BRIGHTNESS_OPTIONS,
    MATERIAL_CORNER_RADIUS_OPTIONS, MATERIAL_KIND_OPTIONS, MATERIAL_LUMINOSITY_OPTIONS,
    MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS, MATERIAL_SATURATION_OPTIONS,
    MATERIAL_SHADOW_OPTIONS, MATERIAL_TINT_OPTIONS, MATERIAL_TINT_STRENGTH_OPTIONS, OCR_OPTIONS,
    PIN_CARD_STYLE_OPTIONS, PIN_DBLCLK_OPTIONS, PIN_GLOW_BRIGHTNESS_OPTIONS,
    PIN_GLOW_COLOR_OPTIONS, PIN_GLOW_DISPLAY_OPTIONS, PIN_GLOW_THICKNESS_OPTIONS,
    SAVE_NAME_FORMAT_OPTIONS, SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS, UPDATE_SOURCE_OPTIONS,
    WATERMARK_ANGLE_OPTIONS, WATERMARK_OPACITY_OPTIONS,
};

/// 供分页绘制只读访问的运行时状态视图（解耦对 `SettingsState` 内部可变字段的借用冲突）。
pub(super) struct TabView<'a> {
    pub config: &'a AppConfig,
    pub active_hotkeys: &'a ActiveHotkeys,
    pub recording_hotkey: Option<HotkeyTarget>,
    pub show_ai_api_key: bool,
    pub ai_testing: bool,
    pub ai_test_status: Option<&'a (bool, String)>,
    pub update_checking: bool,
    pub update_installing: bool,
    pub update_available: Option<&'a str>,
    pub download_progress: Option<crate::updater::DownloadProgress>,
    pub update_status: Option<&'a (bool, String, Option<String>)>,
    pub material_status: &'a str,
    pub confirm_reset: bool,
}

/// 把材质引擎的完整状态压成一行短文字：「已激活 · 持久亚克力」。
fn short_material_status(full: &str) -> (String, bool) {
    if let Some(rest) = full.strip_prefix("已激活：") {
        let name = rest.split('（').next().unwrap_or(rest).trim();
        return (format!("已激活 · {name}"), true);
    }
    if let Some(rest) = full.strip_prefix("已降级：") {
        let name = rest.split('（').next().unwrap_or(rest).trim();
        return (format!("已降级 · {name}"), false);
    }
    if full.contains("纯色") && full.starts_with("已关闭") {
        return ("已关闭 · 纯色".to_string(), true);
    }
    (full.split('（').next().unwrap_or(full).to_string(), false)
}

/// 分发绘制当前激活的设置分页，返回内容区底部的逻辑 Y 坐标（用于计算滚动高度）。
pub(super) fn render_active_tab(
    tab: SettingsTab,
    ctx: &mut PageCtx<'_, '_>,
    view: &TabView<'_>,
    start_y: i32,
) -> i32 {
    match tab {
        SettingsTab::System => render_system_tab(ctx, view, start_y),
        SettingsTab::Capture => render_capture_tab(ctx, view, start_y),
        SettingsTab::Annotation => render_annotation_tab(ctx, view, start_y),
        SettingsTab::Save => render_save_tab(ctx, view, start_y),
        SettingsTab::Ocr => render_ocr_tab(ctx, view, start_y),
        SettingsTab::Shortcuts => render_shortcuts_tab(ctx, view, start_y),
        SettingsTab::ConfigMigration => render_config_migration_tab(ctx, view, start_y),
        SettingsTab::About => render_about_tab(ctx, view, start_y),
    }
}

fn render_system_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let path_h = ctx.path_row_height();

    let card_h = pt.card_pad_y * 2 + pt.row_h * 6 + path_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.checkbox_row(
        ry,
        "开机后自动启动 Din（当前用户）",
        true,
        cfg.auto_start,
        ControlId::CheckAutoStart,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "启动时以管理员身份运行（每次启动请求 UAC 授权）",
        false,
        cfg.run_as_admin,
        ControlId::CheckRunAsAdmin,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "管理员开机自启动（计划任务，登录时免 UAC）",
        false,
        cfg.admin_auto_start,
        ControlId::CheckAdminAutoStart,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "显示桌面悬浮画笔图标（Epic Pen 风格）",
        false,
        cfg.show_floating_dock,
        ControlId::CheckShowFloatingDock,
        true,
    );
    ry += pt.row_h;

    let layout_label = FLOATING_DOCK_LAYOUT_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.floating_dock_layout)
        .map(|(_, l)| *l)
        .unwrap_or("竖向工具坞（Epic Pen 风格）");
    ctx.dropdown_row(
        ry,
        "悬浮画笔展开方向",
        layout_label,
        DropdownId::FloatingDockLayout,
        true,
    );
    ry += pt.row_h;

    let limit_label = HISTORY_LIMIT_OPTIONS
        .iter()
        .find(|(v, _)| *v == cfg.history_limit)
        .map(|(_, l)| *l)
        .unwrap_or("保留 50 条（推荐）");
    ctx.dropdown_row(
        ry,
        "截图历史保留条数",
        limit_label,
        DropdownId::HistoryLimit,
        true,
    );
    ry += pt.row_h;

    let is_custom_dir = AppConfig::is_custom_data_dir();
    let data_dir = AppConfig::app_data_dir().to_string_lossy().into_owned();
    let actions = [
        PathAction {
            label: "更改...",
            id: ControlId::BrowseDataDir,
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 68.0,
        },
        PathAction {
            label: "打开",
            id: ControlId::OpenConfigDir,
            variant: ButtonVariant::Primary,
            disabled: false,
            width_dp: 58.0,
        },
        PathAction {
            label: "恢复默认",
            id: ControlId::ResetDataDir,
            variant: ButtonVariant::Secondary,
            disabled: !is_custom_dir,
            width_dp: 80.0,
        },
    ];
    ctx.path_preview_row(
        ry,
        "配置与数据目录",
        PathKind::Folder,
        &data_dir,
        "",
        &actions,
        false,
    );

    cy += card_h + (24.0 * s).round() as i32;

    // 卡片 2：外观（主题 + 材质引擎状态）
    ctx.draw_section_title(cy, "外观");
    cy += (42.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;
    let theme_label = THEME_MODE_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.theme_mode)
        .map(|(_, l)| *l)
        .unwrap_or(THEME_MODE_OPTIONS[0].1);
    ctx.dropdown_row(ry2, "主题", theme_label, DropdownId::ThemeMode, true);
    ry2 += pt.row_h;

    let (status_text, status_ok) = short_material_status(view.material_status);
    ctx.status_row(ry2, "材质引擎状态", &status_text, status_ok);
    cy += card2_h + (24.0 * s).round() as i32;

    // 卡片 3：只显示当前主题那一套材质；切换主题后这里跟着换成另一套。
    let active_dark = crate::material_host::active_config().is_dark();
    render_material_set_card(ctx, cfg, active_dark, cy)
}

/// 某一主题的材质卡片：背景材质、色调、模糊强度、蒙版浓度。返回卡片底边。
fn render_material_set_card(
    ctx: &mut PageCtx<'_, '_>,
    cfg: &AppConfig,
    dark: bool,
    mut cy: i32,
) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let set = cfg.material_set(dark);
    let title = if dark {
        "深色主题材质"
    } else {
        "浅色主题材质"
    };
    ctx.draw_section_title(cy, title);
    cy += (42.0 * s).round() as i32;

    let card_h = pt.card_pad_y * 2 + pt.row_h * 12;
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
        .map(|(_, l)| *l)
        .unwrap_or(MATERIAL_KIND_OPTIONS[0].1);
    ctx.dropdown_row(
        ry,
        "背景材质",
        kind_label,
        DropdownId::MaterialKind(dark),
        true,
    );
    ry += pt.row_h;

    let tint_label = MATERIAL_TINT_OPTIONS
        .iter()
        .find(|(k, _)| *k == set.tint)
        .map(|(_, l)| *l)
        .unwrap_or(MATERIAL_TINT_OPTIONS[0].1);
    ctx.dropdown_row(ry, "色调", tint_label, DropdownId::MaterialTint(dark), true);
    // 在"色调"文字后画一个当前色调的小色点。
    {
        let rgb = MaterialTint::from_key(set.tint).glass_rgb(dark);
        let color = din_core::Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0xFF);
        let lw = measure_text_width("色调", TextStyle::UiBody, s);
        let r = 6.0 * s;
        let cx = ctx.inner_x() as f32 + lw + 10.0 * s + r;
        let cyc = ry as f32 + pt.row_h as f32 * 0.5;
        ctx.surface
            .fill_circle(cx, cyc, r + 1.0, ctx.palette.control_border);
        ctx.surface.fill_circle(cx, cyc, r, color);
    }
    ry += pt.row_h;

    let blur_custom = format!("自定义 ({})", set.blur);
    let blur_label = MATERIAL_BLUR_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.blur)
        .map(|(_, l)| *l)
        .unwrap_or(blur_custom.as_str());
    ctx.dropdown_row(
        ry,
        "模糊强度",
        blur_label,
        DropdownId::MaterialBlur(dark),
        true,
    );
    ry += pt.row_h;

    let op_custom = format!("{}%", set.opacity);
    let op_label = MATERIAL_OPACITY_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.opacity)
        .map(|(_, l)| *l)
        .unwrap_or(op_custom.as_str());
    ctx.dropdown_row(
        ry,
        "前景蒙版浓度",
        op_label,
        DropdownId::MaterialOpacity(dark),
        true,
    );
    ry += pt.row_h;

    let ts_custom = format!("{}%", set.tint_strength);
    let ts_label = MATERIAL_TINT_STRENGTH_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.tint_strength)
        .map(|(_, l)| *l)
        .unwrap_or(ts_custom.as_str());
    ctx.dropdown_row(
        ry,
        "染色强度 (Tint)",
        ts_label,
        DropdownId::MaterialTintStrength(dark),
        true,
    );
    ry += pt.row_h;

    let ov_custom = format!("{}%", set.overlay);
    let ov_label = MATERIAL_OVERLAY_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.overlay)
        .map(|(_, l)| *l)
        .unwrap_or(ov_custom.as_str());
    ctx.dropdown_row(
        ry,
        "叠层浓度 (Overlay)",
        ov_label,
        DropdownId::MaterialOverlay(dark),
        true,
    );
    ry += pt.row_h;

    let sat_custom = format!("{}%", set.saturation);
    let sat_label = MATERIAL_SATURATION_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.saturation)
        .map(|(_, l)| *l)
        .unwrap_or(sat_custom.as_str());
    ctx.dropdown_row(
        ry,
        "色彩饱和度 (Saturation)",
        sat_label,
        DropdownId::MaterialSaturation(dark),
        true,
    );
    ry += pt.row_h;

    let br_custom = format!("{}%", set.brightness);
    let br_label = MATERIAL_BRIGHTNESS_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.brightness)
        .map(|(_, l)| *l)
        .unwrap_or(br_custom.as_str());
    ctx.dropdown_row(
        ry,
        "画面亮度 (Brightness)",
        br_label,
        DropdownId::MaterialBrightness(dark),
        true,
    );
    ry += pt.row_h;

    let lum_custom = format!("{}%", set.luminosity);
    let lum_label = MATERIAL_LUMINOSITY_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.luminosity)
        .map(|(_, l)| *l)
        .unwrap_or(lum_custom.as_str());
    ctx.dropdown_row(
        ry,
        "系统亮度 (Luminosity)",
        lum_label,
        DropdownId::MaterialLuminosity(dark),
        true,
    );
    ry += pt.row_h;

    let cr_custom = format!("{} DIP", set.corner_radius);
    let cr_label = MATERIAL_CORNER_RADIUS_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.corner_radius)
        .map(|(_, l)| *l)
        .unwrap_or(cr_custom.as_str());
    ctx.dropdown_row(
        ry,
        "窗口圆角 (Corner Radius)",
        cr_label,
        DropdownId::MaterialCornerRadius(dark),
        true,
    );
    ry += pt.row_h;

    let sh_custom = format!("{}%", set.shadow);
    let sh_label = MATERIAL_SHADOW_OPTIONS
        .iter()
        .find(|(v, _)| *v == set.shadow)
        .map(|(_, l)| *l)
        .unwrap_or(sh_custom.as_str());
    ctx.dropdown_row(
        ry,
        "阴影强度 (Shadow)",
        sh_label,
        DropdownId::MaterialShadow(dark),
        true,
    );
    ry += pt.row_h;

    let bp_label = MATERIAL_BLEND_POLICY_OPTIONS
        .iter()
        .find(|(k, _)| *k == set.blend_policy)
        .map(|(_, l)| *l)
        .unwrap_or(MATERIAL_BLEND_POLICY_OPTIONS[0].1);
    ctx.dropdown_row(
        ry,
        "混合策略 (Blend Policy)",
        bp_label,
        DropdownId::MaterialBlendPolicy(dark),
        false,
    );

    cy + card_h
}

fn render_capture_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;

    // 卡片 1：截图检测与引导
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.checkbox_row(
        ry,
        "唤起截图时在屏幕角落显示自动避让的全局快捷键提示卡",
        true,
        cfg.show_shortcut_guide,
        ControlId::CheckShowGuide,
        true,
    );
    ry += pt.row_h;

    let snap_label = SNAP_MODE_OPTIONS
        .iter()
        .find(|(v, _)| *v == cfg.default_window_snap)
        .map(|(_, l)| *l)
        .unwrap_or("智能最小 UI 元素（推荐）");
    ctx.dropdown_row(
        ry,
        "默认元素吸附模式",
        snap_label,
        DropdownId::SnapMode,
        false,
    );
    cy += card1_h + (24.0 * s).round() as i32;

    // 卡片 2：桌面贴图行为与光晕边框外观
    ctx.draw_section_title(cy, "桌面贴图");
    cy += (42.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 7;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;

    let pin_style_label = PIN_CARD_STYLE_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_card_style)
        .map(|(_, l)| *l)
        .unwrap_or("蓝光晕阴影（推荐）");
    ctx.dropdown_row(
        ry2,
        "贴图边框与光晕",
        pin_style_label,
        DropdownId::PinCardStyle,
        true,
    );
    ry2 += pt.row_h;

    let glow_color_label = PIN_GLOW_COLOR_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_glow_color)
        .map(|(_, l)| *l)
        .unwrap_or("蓝色（默认）");
    ctx.dropdown_row(
        ry2,
        "光晕颜色",
        glow_color_label,
        DropdownId::PinGlowColor,
        true,
    );
    ry2 += pt.row_h;

    let glow_thickness_label = PIN_GLOW_THICKNESS_OPTIONS
        .iter()
        .find(|(v, _)| *v == cfg.pin_glow_thickness)
        .map(|(_, l)| *l)
        .unwrap_or("标准（100%）");
    ctx.dropdown_row(
        ry2,
        "光晕粗细",
        glow_thickness_label,
        DropdownId::PinGlowThickness,
        true,
    );
    ry2 += pt.row_h;

    let glow_brightness_label = PIN_GLOW_BRIGHTNESS_OPTIONS
        .iter()
        .find(|(v, _)| *v == cfg.pin_glow_brightness)
        .map(|(_, l)| *l)
        .unwrap_or("标准（100%）");
    ctx.dropdown_row(
        ry2,
        "光晕亮度",
        glow_brightness_label,
        DropdownId::PinGlowBrightness,
        true,
    );
    ry2 += pt.row_h;

    let glow_display_label = PIN_GLOW_DISPLAY_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_glow_display)
        .map(|(_, l)| *l)
        .unwrap_or("始终显示");
    ctx.dropdown_row(
        ry2,
        "光晕显示",
        glow_display_label,
        DropdownId::PinGlowDisplay,
        true,
    );
    ry2 += pt.row_h;

    let pin_dbl_label = PIN_DBLCLK_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_double_click)
        .map(|(_, l)| *l)
        .unwrap_or("关闭贴图（默认）");
    ctx.dropdown_row(
        ry2,
        "双击贴图操作",
        pin_dbl_label,
        DropdownId::PinDoubleClick,
        true,
    );
    ry2 += pt.row_h;

    ctx.checkbox_row(
        ry2,
        "新建贴图时默认窗口置顶",
        false,
        cfg.pin_default_topmost,
        ControlId::CheckPinTopmost,
        false,
    );
    cy + card2_h
}

fn render_annotation_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let anno = &view.config.annotation;
    let ix = ctx.inner_x();

    // 卡片 1：自定义 6 格色板与默认描边参数
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 5;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    let left_w = (150.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: left_w,
        height: pt.row_h,
        text: "自定义快捷色板".into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    let sw_sz = (24.0 * s).round() as i32;
    let sw_gap = (8.0 * s).round() as i32;
    let sw_y = ry + (pt.row_h - sw_sz) / 2;
    for (i, &col) in anno.palette.iter().enumerate() {
        let sx = ix + left_w + i as i32 * (sw_sz + sw_gap);
        let sw_rc = PhysicalRect::new(sx, sw_y, sw_sz as u32, sw_sz as u32);
        if col.a < 255 {
            draw_mini_checkerboard(ctx.surface, sw_rc, s);
        }
        ctx.surface.fill_rounded_rect(sw_rc, 5.0 * s, col);
        ctx.surface
            .stroke_rounded_rect(sw_rc, 5.0 * s, 1.0, ctx.palette.border);
    }
    let rp_w = (112.0 * s).round() as i32;
    let rp_rc = PhysicalRect::new(
        ctx.content_x + ctx.content_w - pt.card_pad_x - rp_w,
        ry + (pt.row_h - pt.btn_h) / 2,
        rp_w as u32,
        pt.btn_h as u32,
    );
    let palette_is_default = anno.palette == COLOR_PALETTE;
    draw_modern_button_themed(
        ctx.surface,
        rp_rc,
        "恢复默认色板",
        ButtonStyle {
            variant: ButtonVariant::Secondary,
            hovered: ctx.hovered == Some(ControlId::ResetPalette),
            disabled: palette_is_default,
        },
        pt,
        &ctx.palette,
        ctx.texts,
    );
    if !palette_is_default {
        ctx.hits.push(HitItem {
            id: ControlId::ResetPalette,
            rect: rp_rc,
        });
    }
    ctx.draw_row_divider(ry, pt.row_h);
    ry += pt.row_h;

    let thick_custom = format!("{} px（自定义）", anno.thickness);
    let thick_label = ANNO_THICKNESS_OPTIONS
        .iter()
        .find(|(v, _)| *v == anno.thickness)
        .map(|(_, l)| *l)
        .unwrap_or(thick_custom.as_str());
    ctx.dropdown_row(
        ry,
        "默认画笔与图形线宽",
        thick_label,
        DropdownId::AnnoThickness,
        true,
    );
    ry += pt.row_h;

    let tsize_custom = format!("{} px（自定义）", anno.text_size);
    let tsize_label = ANNO_TEXT_SIZE_OPTIONS
        .iter()
        .find(|(v, _)| *v == anno.text_size)
        .map(|(_, l)| *l)
        .unwrap_or(tsize_custom.as_str());
    ctx.dropdown_row(
        ry,
        "默认文本标注字号",
        tsize_label,
        DropdownId::AnnoTextSize,
        true,
    );
    ry += pt.row_h;

    let cr_custom = format!("{} px（自定义）", anno.shape_corner_radius);
    let cr_label = ANNO_CORNER_RADIUS_OPTIONS
        .iter()
        .find(|(v, _)| *v == anno.shape_corner_radius)
        .map(|(_, l)| *l)
        .unwrap_or(cr_custom.as_str());
    ctx.dropdown_row(
        ry,
        "矩形默认圆角半径",
        cr_label,
        DropdownId::AnnoCornerRadius,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "文本标注默认开启抗锯齿平滑描边",
        false,
        anno.text_outline,
        ControlId::CheckTextOutline,
        false,
    );
    cy += card1_h + (24.0 * s).round() as i32;

    // 卡片 2：斜铺水印默认设置
    ctx.draw_section_title(cy, "平铺水印默认样式");
    cy += (42.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 4;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;

    ctx.input_row(
        ry2,
        "默认水印文案",
        &anno.watermark_text,
        "输入默认水印文字（如：仅供内部使用）",
        false,
        InputId::WatermarkText,
        InputAccessory::None,
        true,
    );
    ry2 += pt.row_h;

    let ang_custom = format!("{}°", anno.watermark_angle);
    let ang_label = WATERMARK_ANGLE_OPTIONS
        .iter()
        .find(|(v, _)| *v == anno.watermark_angle)
        .map(|(_, l)| *l)
        .unwrap_or(ang_custom.as_str());
    ctx.dropdown_row(
        ry2,
        "水印倾斜角度",
        ang_label,
        DropdownId::WatermarkAngle,
        true,
    );
    ry2 += pt.row_h;

    let op_custom = format!("{}%", anno.watermark_opacity);
    let op_label = WATERMARK_OPACITY_OPTIONS
        .iter()
        .find(|(v, _)| *v == anno.watermark_opacity)
        .map(|(_, l)| *l)
        .unwrap_or(op_custom.as_str());
    ctx.dropdown_row(
        ry2,
        "水印不透明度",
        op_label,
        DropdownId::WatermarkOpacity,
        true,
    );
    ry2 += pt.row_h;

    ctx.action_row(
        ry2,
        "恢复标注默认参数",
        "重置标注偏好",
        124.0,
        ButtonVariant::Secondary,
        *anno == AnnotationPrefs::default(),
        ControlId::ResetAnnotationPrefs,
        false,
    );
    cy + card2_h
}

fn render_save_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();
    let path_h = ctx.path_row_height();

    let card1_h = pt.card_pad_y * 2 + pt.row_h * 3 + path_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.checkbox_row(
        ry,
        "截图复制或贴图时自动保存 PNG 到下方目录",
        true,
        cfg.auto_save,
        ControlId::CheckAutoSave,
        true,
    );
    ry += pt.row_h;

    let save_actions = [
        PathAction {
            label: "更改...",
            id: ControlId::BrowseFolder(PathField::SaveDir),
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 68.0,
        },
        PathAction {
            label: "打开",
            id: ControlId::OpenSaveDir,
            variant: ButtonVariant::Primary,
            disabled: false,
            width_dp: 58.0,
        },
    ];
    ry += ctx.path_preview_row(
        ry,
        "默认保存目录",
        PathKind::Folder,
        &cfg.save_dir,
        "未设置",
        &save_actions,
        true,
    );

    let fmt_label = SAVE_NAME_FORMAT_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.save_name_format)
        .map(|(_, l)| *l)
        .unwrap_or("日期时间（推荐）");
    ctx.dropdown_row(
        ry,
        "文件命名格式",
        fmt_label,
        DropdownId::SaveNameFormat,
        true,
    );
    ry += pt.row_h;

    let lbl_w = (128.0 * s).round() as i32;
    let gap = (8.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: "文件名前缀".into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    let prefix_w = (180.0 * s).round() as i32;
    let prefix_rect = PhysicalRect::new(
        ix + lbl_w,
        ry + (pt.row_h - pt.dropdown_h) / 2,
        prefix_w as u32,
        pt.dropdown_h as u32,
    );
    draw_modern_input_themed(
        ctx.surface,
        prefix_rect,
        &cfg.file_prefix,
        ctx.focused_input == Some(InputId::FilePrefix),
        ctx.hovered == Some(ControlId::Input(InputId::FilePrefix)),
        pt,
        &ctx.palette,
        ctx.texts,
    );
    ctx.hits.push(HitItem {
        id: ControlId::Input(InputId::FilePrefix),
        rect: prefix_rect,
    });
    let sample_name = if cfg.save_name_format == "timestamp" {
        format!("{}_1733900000.png", cfg.file_prefix)
    } else {
        format!("{}_2026-12-12_01-32-00.png", cfg.file_prefix)
    };
    ctx.texts.push(TextRun {
        x: prefix_rect.right() + gap,
        y: ry,
        width: (ctx.content_x + ctx.content_w - pt.card_pad_x - prefix_rect.right() - gap).max(80),
        height: pt.row_h,
        text: format!("示例：{sample_name}"),
        style: TextStyle::UiCaption,
        align: TextAlign::LeftEllipsis,
        color: ctx.palette.text_hint,
    });
    cy + card1_h
}

fn ocr_path_actions(field: PathField, is_folder: bool, has_value: bool) -> Vec<PathAction> {
    let browse_id = if is_folder {
        ControlId::BrowseFolder(field)
    } else {
        ControlId::BrowseFile(field)
    };
    let mut actions = vec![PathAction {
        label: "选择...",
        id: browse_id,
        variant: ButtonVariant::Secondary,
        disabled: false,
        width_dp: 68.0,
    }];
    if has_value {
        actions.push(PathAction {
            label: "清除",
            id: ControlId::ClearPath(field),
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 56.0,
        });
    }
    actions
}

fn render_ocr_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();
    let path_h = ctx.path_row_height();

    // 卡片 1：默认 OCR 引擎与实时就绪状态
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 3;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    let ocr_label = OCR_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.ocr_engine)
        .map(|(_, l)| *l)
        .unwrap_or("本地 OCR（默认）");
    ctx.dropdown_row(
        ry,
        "默认文字识别引擎",
        ocr_label,
        DropdownId::OcrEngine,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "首选引擎未配置或不可用时，自动回退至 Windows 原生 OCR",
        false,
        cfg.ocr_fallback_windows,
        ControlId::CheckOcrFallback,
        true,
    );
    ry += pt.row_h;

    let ocr_cfg = cfg.to_ocr_config();
    let engine_ready = create_engine(&ocr_cfg).is_available();
    let is_native_direct = cfg.ocr_engine == "local"
        && cfg.local_ocr_bridge.trim().is_empty()
        && din_ocr::LocalOcrEngine::new(ocr_cfg.local.clone())
            .native_launch_spec()
            .is_some();
    let status_text = if is_native_direct {
        "已就绪 · 内置直连"
    } else if engine_ready {
        "已就绪"
    } else if cfg.ocr_fallback_windows {
        "待配置 · 先用 Windows OCR"
    } else {
        "待配置"
    };
    ctx.status_row(
        ry,
        "当前引擎状态",
        status_text,
        engine_ready || is_native_direct,
    );
    cy += card1_h;

    if !matches!(cfg.ocr_engine.as_str(), "local" | "pp_ocr" | "ai") {
        return cy;
    }

    // 卡片 2：当前引擎专属参数配置（Windows 原生 OCR 无需参数，不展示空说明卡片）
    cy += (22.0 * s).round() as i32;
    ctx.draw_section_title(cy, "引擎参数配置");
    cy += (40.0 * s).round() as i32;

    match cfg.ocr_engine.as_str() {
        "local" => {
            let c2_h = pt.card_pad_y * 2 + pt.row_h + path_h * 3;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            ctx.action_row(
                r2,
                "扫描本机 OCR 组件与运行库",
                "自动检测路径",
                124.0,
                ButtonVariant::Primary,
                false,
                ControlId::AutoDetectLocalOcr,
                true,
            );
            r2 += pt.row_h;

            let bridge_actions = ocr_path_actions(
                PathField::LocalOcrBridge,
                false,
                !cfg.local_ocr_bridge.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                "桥接程序路径",
                PathKind::File,
                &cfg.local_ocr_bridge,
                "未设置（可选）",
                &bridge_actions,
                true,
            );

            let exe_actions = ocr_path_actions(
                PathField::LocalOcrExe,
                false,
                !cfg.local_ocr_exe.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                "OCR 组件路径",
                PathKind::File,
                &cfg.local_ocr_exe,
                "未设置",
                &exe_actions,
                true,
            );

            let dir_actions = ocr_path_actions(
                PathField::LocalOcrDir,
                true,
                !cfg.local_ocr_dir.trim().is_empty(),
            );
            ctx.path_preview_row(
                r2,
                "运行库目录",
                PathKind::Folder,
                &cfg.local_ocr_dir,
                "未设置（可选）",
                &dir_actions,
                false,
            );
            cy + c2_h
        }
        "pp_ocr" => {
            let c2_h = pt.card_pad_y * 2 + path_h * 2;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            let worker_actions = ocr_path_actions(
                PathField::PpOcrWorker,
                false,
                !cfg.pp_ocr_worker.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                "推理子进程路径",
                PathKind::File,
                &cfg.pp_ocr_worker,
                "未设置",
                &worker_actions,
                true,
            );

            let models_actions = ocr_path_actions(
                PathField::PpOcrModels,
                true,
                !cfg.pp_ocr_models.trim().is_empty(),
            );
            ctx.path_preview_row(
                r2,
                "模型目录路径",
                PathKind::Folder,
                &cfg.pp_ocr_models,
                "未设置",
                &models_actions,
                false,
            );
            cy + c2_h
        }
        "ai" => {
            let c2_h = pt.card_pad_y * 2 + pt.row_h * 5;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            let proto_label = AI_PROTOCOL_OPTIONS
                .iter()
                .find(|(k, _)| *k == cfg.ai_ocr_protocol)
                .map(|(_, l)| *l)
                .unwrap_or("OpenAI 兼容协议（/chat/completions）");
            ctx.dropdown_row(r2, "接口协议", proto_label, DropdownId::AiProtocol, true);
            r2 += pt.row_h;

            let (ep_hint, model_hint, key_hint) = match cfg.ai_ocr_protocol.as_str() {
                "ollama" => (
                    "例如 http://127.0.0.1:11434（支持填基础地址或 /api/chat）",
                    "填写本机视觉模型名称（如 qwen2.5vl / llava）",
                    "本地 Ollama 通常可留空",
                ),
                "anthropic" => (
                    "填写兼容 Anthropic Messages 协议的地址（如 .../v1/messages）",
                    "填写支持视觉输入的模型名称",
                    "点击输入或粘贴 API Key",
                ),
                _ => (
                    "填写 OpenAI 兼容地址（支持填 /v1 或 /v1/chat/completions）",
                    "填写支持视觉输入的模型名称",
                    "点击输入或粘贴 API Key（本地接口可留空）",
                ),
            };

            ctx.input_row(
                r2,
                "API Endpoint",
                &cfg.ai_ocr_endpoint,
                ep_hint,
                false,
                InputId::AiOcrEndpoint,
                InputAccessory::None,
                true,
            );
            r2 += pt.row_h;
            ctx.input_row(
                r2,
                "视觉模型名称",
                &cfg.ai_ocr_model,
                model_hint,
                false,
                InputId::AiOcrModel,
                InputAccessory::None,
                true,
            );
            r2 += pt.row_h;
            ctx.input_row(
                r2,
                "API Key",
                &cfg.ai_ocr_api_key,
                key_hint,
                !view.show_ai_api_key,
                InputId::AiOcrApiKey,
                InputAccessory::EyeToggle {
                    visible: view.show_ai_api_key,
                    id: ControlId::ToggleAiKeyVisibility,
                },
                true,
            );
            r2 += pt.row_h;

            let test_w = (120.0 * s).round() as i32;
            let test_rc = PhysicalRect::new(
                ctx.content_x + ctx.content_w - pt.card_pad_x - test_w,
                r2 + (pt.row_h - pt.btn_h) / 2,
                test_w as u32,
                pt.btn_h as u32,
            );
            let test_disabled = view.ai_testing || !engine_ready;
            let test_label = if view.ai_testing {
                "正在测试..."
            } else {
                "测试 AI 连接"
            };
            let lbl_w = (88.0 * s).round() as i32;
            ctx.texts.push(TextRun {
                x: ix,
                y: r2,
                width: lbl_w,
                height: pt.row_h,
                text: "连接测试".into(),
                style: TextStyle::UiBody,
                align: TextAlign::Left,
                color: ctx.palette.text_primary,
            });
            if view.ai_testing {
                let status_x = ix + lbl_w + (8.0 * s).round() as i32;
                ctx.texts.push(TextRun {
                    x: status_x,
                    y: r2,
                    width: (test_rc.x - status_x - (12.0 * s).round() as i32).max(60),
                    height: pt.row_h,
                    text: "正在发送握手测试...".into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: ctx.palette.text_hint,
                });
            } else if let Some((ok, msg)) = view.ai_test_status {
                let status_x = ix + lbl_w + (8.0 * s).round() as i32;
                ctx.texts.push(TextRun {
                    x: status_x,
                    y: r2,
                    width: (test_rc.x - status_x - (12.0 * s).round() as i32).max(60),
                    height: pt.row_h,
                    text: msg.clone(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: if *ok {
                        ctx.palette.success_text
                    } else {
                        DANGER
                    },
                });
            }
            draw_modern_button_themed(
                ctx.surface,
                test_rc,
                test_label,
                ButtonStyle {
                    variant: ButtonVariant::Primary,
                    hovered: ctx.hovered == Some(ControlId::TestAiOcr),
                    disabled: test_disabled,
                },
                pt,
                &ctx.palette,
                ctx.texts,
            );
            if !test_disabled {
                ctx.hits.push(HitItem {
                    id: ControlId::TestAiOcr,
                    rect: test_rc,
                });
            }
            cy + c2_h
        }
        _ => cy,
    }
}

fn render_shortcuts_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();

    // 1. 全局快捷键自定义录制卡片
    ctx.draw_section_title(cy, "全局快捷键");
    cy += (42.0 * s).round() as i32;

    enum ShortcutRowKind {
        Hotkey {
            target: HotkeyTarget,
            label: String,
            display: String,
            action_id: ControlId,
            action_label: &'static str,
            action_enabled: bool,
        },
        AddExtra,
    }

    let mut hk_rows = Vec::with_capacity(4 + cfg.hotkey_capture_extra.len());
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::Capture,
        label: "全局唤起截图（主）".into(),
        display: if cfg.hotkey_capture.is_empty() {
            format!("默认 ({})", view.active_hotkeys.capture)
        } else {
            view.active_hotkeys.capture.clone()
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Capture),
        action_label: "默认",
        action_enabled: !cfg.hotkey_capture.is_empty(),
    });
    for (i, spec) in cfg.hotkey_capture_extra.iter().enumerate() {
        let display = match view.active_hotkeys.capture_extra.get(i) {
            Some(Some(bound)) => bound.clone(),
            _ => format!("{spec} (被占用)"),
        };
        hk_rows.push(ShortcutRowKind::Hotkey {
            target: HotkeyTarget::CaptureExtra(i),
            label: format!("附加截图快捷键 {}", i + 1),
            display,
            action_id: ControlId::RemoveCaptureHotkey(i),
            action_label: "删除",
            action_enabled: true,
        });
    }
    if cfg.hotkey_capture_extra.len() < MAX_EXTRA_CAPTURE_HOTKEYS
        || view.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra)
    {
        hk_rows.push(ShortcutRowKind::AddExtra);
    }
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::QuickCopy,
        label: "一键框选复制到剪贴板".into(),
        display: if cfg.hotkey_quick_copy.is_empty() {
            format!(
                "默认 ({})",
                view.active_hotkeys
                    .quick_copy
                    .as_deref()
                    .unwrap_or("未绑定")
            )
        } else {
            view.active_hotkeys
                .quick_copy
                .clone()
                .unwrap_or_else(|| format!("{} (被占用)", cfg.hotkey_quick_copy))
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::QuickCopy),
        action_label: "默认",
        action_enabled: !cfg.hotkey_quick_copy.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::Pin,
        label: "剪贴板一键贴图".into(),
        display: if cfg.hotkey_pin.is_empty() {
            format!(
                "默认 ({})",
                view.active_hotkeys.pin.as_deref().unwrap_or("未绑定")
            )
        } else {
            view.active_hotkeys
                .pin
                .clone()
                .unwrap_or_else(|| cfg.hotkey_pin.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Pin),
        action_label: "默认",
        action_enabled: !cfg.hotkey_pin.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::TogglePins,
        label: "隐藏 / 显示全部贴图".into(),
        display: if cfg.hotkey_toggle_pins.is_empty() {
            format!(
                "默认 ({})",
                view.active_hotkeys
                    .toggle_pins
                    .as_deref()
                    .unwrap_or("未绑定")
            )
        } else {
            view.active_hotkeys
                .toggle_pins
                .clone()
                .unwrap_or_else(|| cfg.hotkey_toggle_pins.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::TogglePins),
        action_label: "默认",
        action_enabled: !cfg.hotkey_toggle_pins.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::ScreenDraw,
        label: "屏幕画笔（白板 / 聚光灯）".into(),
        display: if cfg.hotkey_screen_draw.is_empty() {
            format!(
                "默认 ({})",
                view.active_hotkeys
                    .screen_draw
                    .as_deref()
                    .unwrap_or("未绑定")
            )
        } else {
            view.active_hotkeys
                .screen_draw
                .clone()
                .unwrap_or_else(|| cfg.hotkey_screen_draw.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::ScreenDraw),
        action_label: "默认",
        action_enabled: !cfg.hotkey_screen_draw.is_empty(),
    });

    let hk_card_h = pt.card_pad_y * 2 + pt.row_h * hk_rows.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, hk_card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut hky = cy + pt.card_pad_y;
    let reset_w = (68.0 * s).round() as i32;
    let rec_w = (210.0 * s).round() as i32;
    let gap = (10.0 * s).round() as i32;

    for (idx, row) in hk_rows.iter().enumerate() {
        let reset_rc = PhysicalRect::new(
            ctx.content_x + ctx.content_w - pt.card_pad_x - reset_w,
            hky + (pt.row_h - pt.btn_h) / 2,
            reset_w as u32,
            pt.btn_h as u32,
        );
        let rec_rc = PhysicalRect::new(
            reset_rc.x - gap - rec_w,
            reset_rc.y,
            rec_w as u32,
            pt.btn_h as u32,
        );
        match row {
            ShortcutRowKind::Hotkey {
                target,
                label,
                display,
                action_id,
                action_label,
                action_enabled,
            } => {
                ctx.texts.push(TextRun {
                    x: ix,
                    y: hky,
                    width: (rec_rc.x - ix - gap).max(100),
                    height: pt.row_h,
                    text: label.clone(),
                    style: TextStyle::UiBody,
                    align: TextAlign::Left,
                    color: ctx.palette.text_primary,
                });

                let is_recording = view.recording_hotkey == Some(*target);
                let rec_text = if is_recording {
                    "请按下新快捷键 (Esc 取消)"
                } else {
                    display.as_str()
                };
                draw_modern_button_themed(
                    ctx.surface,
                    rec_rc,
                    rec_text,
                    ButtonStyle {
                        variant: if is_recording {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        hovered: ctx.hovered == Some(ControlId::RecordHotkey(*target)),
                        disabled: false,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                ctx.hits.push(HitItem {
                    id: ControlId::RecordHotkey(*target),
                    rect: rec_rc,
                });

                draw_modern_button_themed(
                    ctx.surface,
                    reset_rc,
                    action_label,
                    ButtonStyle {
                        variant: ButtonVariant::Secondary,
                        hovered: ctx.hovered == Some(*action_id),
                        disabled: !*action_enabled,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                if *action_enabled {
                    ctx.hits.push(HitItem {
                        id: *action_id,
                        rect: reset_rc,
                    });
                }
            }
            ShortcutRowKind::AddExtra => {
                ctx.texts.push(TextRun {
                    x: ix,
                    y: hky,
                    width: (rec_rc.x - ix - gap).max(100),
                    height: pt.row_h,
                    text: format!(
                        "添加自定义截图快捷键（最多 {} 个附加）",
                        MAX_EXTRA_CAPTURE_HOTKEYS
                    ),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Left,
                    color: ctx.palette.text_hint,
                });
                let is_recording = view.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra);
                let add_label = if is_recording {
                    "请按下新快捷键 (Esc 取消)"
                } else {
                    "+ 添加截图快捷键"
                };
                let add_rc = PhysicalRect::new(
                    rec_rc.x,
                    rec_rc.y,
                    (reset_rc.right() - rec_rc.x) as u32,
                    pt.btn_h as u32,
                );
                draw_modern_button_themed(
                    ctx.surface,
                    add_rc,
                    add_label,
                    ButtonStyle {
                        variant: if is_recording {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        hovered: ctx.hovered == Some(ControlId::AddCaptureHotkey),
                        disabled: false,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                ctx.hits.push(HitItem {
                    id: ControlId::AddCaptureHotkey,
                    rect: add_rc,
                });
            }
        }

        if idx + 1 < hk_rows.len() {
            ctx.draw_row_divider(hky, pt.row_h);
        }
        hky += pt.row_h;
    }
    cy += hk_card_h + (6.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ctx.content_x + (4.0 * s).round() as i32,
        y: cy,
        width: ctx.content_w,
        height: (22.0 * s).round() as i32,
        text: "点击按键框录制，支持 F1~F24、PrintScreen、小键盘，可搭配 Ctrl / Alt / Shift".into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Left,
        color: ctx.palette.text_muted,
    });
    cy += (22.0 * s).round() as i32 + (12.0 * s).round() as i32;

    // 2. 内置快捷键参考表
    ctx.draw_section_title(cy, "截图、标注与贴图内置快捷键");
    cy += (42.0 * s).round() as i32;

    let items: [(&str, &str); 14] = [
        (
            "W / A / S / D",
            "逐像素（1px）微调鼠标光标位置，精准对齐与取色",
        ),
        (
            "鼠标滚轮",
            "未框选时切换父/子 UI 吸附；标注时调粗细/圆角/不透明度",
        ),
        ("Tab", "切换「窗口内 UI 元素」与「仅顶层窗口」吸附模式"),
        (
            "方向键",
            "1px 移动选区（Shift 调大小 / Ctrl 10px 快速步进）",
        ),
        ("M", "开关屏幕像素标尺与全屏十字测距参考线"),
        (
            "Shift+2 / 3",
            "快速切换「折线」（支持连续点选与 45° 吸附）/「箭头」",
        ),
        ("Shift+8 / -", "快速切换「文本标注」/「斜铺防截屏水印」工具"),
        (
            "Ctrl+Z / Y",
            "撤销或重做矢量标注（点击已选色块可弹出自定义调色板）",
        ),
        ("R / Shift+R", "恢复上次截图选区 / 立即重复复制上次选区"),
        (", / .", "打开截图历史中心查看并复用历史截图"),
        (
            "Shift / C",
            "切换 HEX / RGB 色值格式 / 复制色值（记录最近 10 个）",
        ),
        ("L / G", "对选区或悬停区域启动长截图 / 区域 MP4·GIF 录屏"),
        (
            "T / E / F2",
            "OCR 识别翻译 / 贴图二次标注 / 将选区贴图到桌面",
        ),
        (
            "Ctrl+S / Enter",
            "保存为 PNG / 复制到剪贴板（Esc 或右键退出）",
        ),
    ];
    let row_h = (42.0 * s).round() as i32;
    let card_h = pt.card_pad_y * 2 + row_h * items.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    let key_w = (146.0 * s).round() as i32;
    let pill_h = (28.0 * s).round() as i32;
    for (idx, &(k, d)) in items.iter().enumerate() {
        let pill = PhysicalRect::new(ix, ry + (row_h - pill_h) / 2, key_w as u32, pill_h as u32);
        ctx.surface
            .fill_rounded_rect(pill, 6.0 * s, ctx.palette.key_bg);
        ctx.texts.push(TextRun {
            x: pill.x,
            y: pill.y,
            width: key_w,
            height: pill_h,
            text: k.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: ctx.palette.text_primary,
        });
        ctx.texts.push(TextRun {
            x: pill.right() + (16.0 * s).round() as i32,
            y: ry,
            width: (ctx.inner_w() - key_w - (16.0 * s).round() as i32).max(100),
            height: row_h,
            text: d.into(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: ctx.palette.text_primary,
        });
        if idx + 1 < items.len() {
            ctx.surface
                .fill_rect(ix, ry + row_h - 1, ctx.inner_w(), 1, ctx.palette.divider);
        }
        ry += row_h;
    }
    cy + card_h
}

fn render_config_migration_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    ctx.draw_section_title(cy, "备份");
    cy += (42.0 * s).round() as i32;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.action_row(
        ry,
        "导出当前配置",
        "导出配置",
        108.0,
        ButtonVariant::Primary,
        false,
        ControlId::ExportConfig,
        true,
    );
    ry += pt.row_h;

    ctx.action_row(
        ry,
        "导入配置文件",
        "导入配置",
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ImportConfig,
        false,
    );
    cy += card_h + (24.0 * s).round() as i32;

    ctx.draw_section_title(cy, "重置");
    cy += (42.0 * s).round() as i32;
    let card2_h = pt.card_pad_y * 2 + pt.row_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    ctx.action_row(
        cy + pt.card_pad_y,
        if view.confirm_reset {
            "所有设置都会恢复为默认值，再点一次确认"
        } else {
            "把所有设置恢复为默认值"
        },
        if view.confirm_reset {
            "确认恢复"
        } else {
            "恢复默认"
        },
        108.0,
        ButtonVariant::Danger,
        false,
        ControlId::ResetDefaults,
        false,
    );
    cy + card2_h
}

fn render_about_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let ix = ctx.inner_x();
    let right_edge = ctx.content_x + ctx.content_w - pt.card_pad_x;
    let hero_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, hero_h as u32),
        pt,
        &ctx.palette,
    );
    let hero_y = cy + pt.card_pad_y;

    // 左侧绘制 Din 应用图标，右侧呈现版本号与更新徽标。
    let icon_sz = (44.0 * s).round() as i32;
    let icon_y = hero_y + (pt.row_h * 2 - icon_sz) / 2;
    draw_app_icon(
        ctx.surface,
        PhysicalRect::new(ix, icon_y, icon_sz as u32, icon_sz as u32),
    );

    let badge_h = (28.0 * s).round() as i32;
    let badge_y = hero_y + (pt.row_h * 2 - badge_h) / 2;
    let mut badge_right = right_edge;
    if let Some(latest) = view.update_available {
        let upd_tag = format!("可更新至 {latest}");
        let tw = measure_text_width(&upd_tag, TextStyle::UiCaption, s).ceil() as i32;
        let bw = tw + (20.0 * s).round() as i32;
        let brc = PhysicalRect::new(badge_right - bw, badge_y, bw as u32, badge_h as u32);
        ctx.surface
            .fill_rounded_rect(brc, badge_h as f32 * 0.5, ctx.palette.success_soft);
        ctx.texts.push(TextRun {
            x: brc.x,
            y: brc.y,
            width: bw,
            height: badge_h,
            text: upd_tag,
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: ctx.palette.success_text,
        });
        badge_right = brc.x - (8.0 * s).round() as i32;
    }
    let ver_label = format!("v{CURRENT_VERSION}");
    let ver_tw = measure_text_width(&ver_label, TextStyle::MonoSemibold, s).ceil() as i32;
    let ver_w = ver_tw + (22.0 * s).round() as i32;
    let ver_rc = PhysicalRect::new(badge_right - ver_w, badge_y, ver_w as u32, badge_h as u32);
    ctx.surface
        .fill_rounded_rect(ver_rc, badge_h as f32 * 0.5, ctx.palette.canvas_bg);
    ctx.surface
        .stroke_rounded_rect(ver_rc, badge_h as f32 * 0.5, 1.0, ctx.palette.border);
    ctx.texts.push(TextRun {
        x: ver_rc.x,
        y: ver_rc.y,
        width: ver_w,
        height: badge_h,
        text: ver_label,
        style: TextStyle::MonoSemibold,
        align: TextAlign::Center,
        color: ctx.palette.text_primary,
    });

    let text_x = ix + icon_sz + (14.0 * s).round() as i32;
    let text_w = (ver_rc.x - text_x - (12.0 * s).round() as i32).max(80);
    ctx.texts.push(TextRun {
        x: text_x,
        y: hero_y,
        width: text_w,
        height: pt.row_h,
        text: "Din".into(),
        style: TextStyle::UiTitle,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    ctx.texts.push(TextRun {
        x: text_x,
        y: hero_y + pt.row_h,
        width: text_w,
        height: pt.row_h,
        text: "钉住屏幕灵感 · 原生轻量 Windows 截图与贴图工作台".into(),
        style: TextStyle::UiCaption,
        align: TextAlign::LeftEllipsis,
        color: ctx.palette.text_hint,
    });

    let gap = (12.0 * s).round() as i32;
    let card_y = cy + hero_h + gap;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 5;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, card_y, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = card_y + pt.card_pad_y;

    // 2. 更新渠道
    ctx.dropdown_row(
        ry,
        "更新渠道",
        UPDATE_SOURCE_OPTIONS
            .iter()
            .find(|(key, _)| *key == view.config.update_source)
            .map(|(_, label)| *label)
            .unwrap_or(UPDATE_SOURCE_OPTIONS[0].1),
        DropdownId::UpdateSource,
        true,
    );
    ry += pt.row_h;

    // 3. 自动检查更新开关
    ctx.checkbox_row(
        ry,
        "启动时自动检查更新",
        false,
        view.config.auto_check_update,
        ControlId::CheckAutoCheckUpdate,
        true,
    );
    ry += pt.row_h;

    // 4. 版本更新（左侧标签 + 中间状态与进度条 + 右侧检查/一键更新按钮）
    let upd_w = (108.0 * s).round() as i32;
    let upd_rc = PhysicalRect::new(
        right_edge - upd_w,
        ry + (pt.row_h - pt.btn_h) / 2,
        upd_w as u32,
        pt.btn_h as u32,
    );
    let upd_disabled = view.update_checking || view.update_installing;
    let upd_label = if view.update_installing {
        "正在更新..."
    } else if view.update_checking {
        "正在检查..."
    } else if view.update_available.is_some() {
        "立即更新"
    } else {
        "检查更新"
    };
    let lbl_w = (80.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: "版本更新".into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });

    let status_left = ix + lbl_w + (8.0 * s).round() as i32;
    let status_w = (upd_rc.x - status_left - (12.0 * s).round() as i32).max(40);
    let status_info = if let Some((ok, msg, _)) = view.update_status {
        Some((
            msg.clone(),
            if *ok {
                ctx.palette.success_text
            } else {
                DANGER
            },
        ))
    } else if view.update_installing {
        Some(("正在下载并校验安装包...".to_string(), ctx.palette.text_hint))
    } else if view.update_checking {
        Some(("正在检查更新...".to_string(), ctx.palette.text_hint))
    } else {
        None
    };
    if let Some((upd_msg, upd_color)) = status_info {
        ctx.texts.push(TextRun {
            x: status_left,
            y: ry,
            width: status_w,
            height: pt.row_h,
            text: upd_msg,
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color: upd_color,
        });
    }
    if view.update_installing {
        let bar_width = status_w.max(24);
        let bar_y = ry + pt.row_h - (5.0 * s).round() as i32;
        let bar_h = (3.0 * s).round().max(2.0) as i32;
        ctx.surface.fill_rounded_rect(
            PhysicalRect::new(status_left, bar_y, bar_width as u32, bar_h as u32),
            bar_h as f32 / 2.0,
            ctx.palette.divider,
        );
        if let Some(progress) = view.download_progress {
            if let Some(total) = progress.total {
                let filled =
                    (bar_width as u64 * progress.received.min(total) / total.max(1)) as i32;
                if filled > 0 {
                    ctx.surface.fill_rounded_rect(
                        PhysicalRect::new(status_left, bar_y, filled as u32, bar_h as u32),
                        bar_h as f32 / 2.0,
                        ACCENT,
                    );
                }
            } else {
                let moving_width = (bar_width / 4).max(18);
                let travel = (bar_width - moving_width).max(1) as u64;
                let phase = progress.received / (64 * 1024) % (travel * 2);
                let moving_x = status_left + phase.min(travel).min(travel * 2 - phase) as i32;
                ctx.surface.fill_rounded_rect(
                    PhysicalRect::new(moving_x, bar_y, moving_width as u32, bar_h as u32),
                    bar_h as f32 / 2.0,
                    ACCENT,
                );
            }
        }
    }
    draw_modern_button_themed(
        ctx.surface,
        upd_rc,
        upd_label,
        ButtonStyle {
            variant: ButtonVariant::Primary,
            hovered: ctx.hovered == Some(ControlId::CheckUpdate),
            disabled: upd_disabled,
        },
        pt,
        &ctx.palette,
        ctx.texts,
    );
    if !upd_disabled {
        ctx.hits.push(HitItem {
            id: ControlId::CheckUpdate,
            rect: upd_rc,
        });
    }
    ctx.draw_row_divider(ry, pt.row_h);
    ry += pt.row_h;

    // 项目源码与发布页面
    ctx.action_row(
        ry,
        "项目主页",
        "访问 GitHub",
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::OpenRepository,
        true,
    );
    ry += pt.row_h;

    // 导出诊断日志（便于反馈与排查问题）
    ctx.action_row(
        ry,
        "诊断与排错",
        "导出日志",
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ExportLog,
        false,
    );

    let footer_y = card_y + card_h + (10.0 * s).round() as i32;
    let footer_h = (22.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ctx.content_x,
        y: footer_y,
        width: ctx.content_w,
        height: footer_h,
        text: "MIT License · 开源维护于 github.com/davidkane0526/Din".into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Center,
        color: ctx.palette.text_hint,
    });

    footer_y + footer_h
}
