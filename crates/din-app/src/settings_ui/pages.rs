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
    draw_modern_button_themed, draw_modern_input_themed, draw_panel_card_themed,
    draw_progress_button, ButtonStyle, ButtonVariant,
};
use crate::icons::draw_app_icon;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{MaterialTint, DANGER};
use crate::updater::CURRENT_VERSION;

use super::controls::{draw_mini_checkerboard, InputAccessory, PageCtx, PathAction, PathKind};
use super::{
    ActiveHotkeys, ControlId, DropdownId, HitItem, HotkeyTarget, InputId, MaterialRows, PathField,
    SettingsTab, AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS, ANNO_TEXT_SIZE_OPTIONS,
    ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS, HISTORY_LIMIT_OPTIONS,
    MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS, MATERIAL_BRIGHTNESS_OPTIONS,
    MATERIAL_CORNER_RADIUS_OPTIONS, MATERIAL_EDGE_INTENSITY_OPTIONS, MATERIAL_EDGE_LIGHT_OPTIONS,
    MATERIAL_EDGE_THICKNESS_OPTIONS, MATERIAL_GLASS_TONE_OPTIONS, MATERIAL_KIND_OPTIONS,
    MATERIAL_LUMINOSITY_OPTIONS, MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS,
    MATERIAL_SATURATION_OPTIONS, MATERIAL_SHADOW_OPTIONS, MATERIAL_STYLE_OPTIONS,
    MATERIAL_STYLE_PERCENT_OPTIONS, MATERIAL_STYLE_THICKNESS_OPTIONS, MATERIAL_TINT_OPTIONS,
    MATERIAL_TINT_STRENGTH_OPTIONS, OCR_OPTIONS, PIN_CARD_STYLE_OPTIONS, PIN_DBLCLK_OPTIONS,
    PIN_GLOW_BRIGHTNESS_OPTIONS, PIN_GLOW_COLOR_OPTIONS, PIN_GLOW_DISPLAY_OPTIONS,
    PIN_GLOW_THICKNESS_OPTIONS, SAVE_NAME_FORMAT_OPTIONS, SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS,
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
    pub update_anim: super::UpdateAnim,
    pub update_status: Option<&'a (bool, String, Option<String>)>,
    pub material_status: &'a str,
    pub confirm_reset: bool,
}

/// 光晕色板圆点颜色，与 PIN_GLOW_COLOR_OPTIONS 顺序一一对应。
const GLOW_SWATCH_COLORS: [din_core::Rgba; 7] = [
    din_core::Rgba::new(0x3B, 0x82, 0xF6, 0xFF),
    din_core::Rgba::new(0x06, 0xB6, 0xD4, 0xFF),
    din_core::Rgba::new(0xA8, 0x55, 0xF7, 0xFF),
    din_core::Rgba::new(0xEC, 0x48, 0x99, 0xFF),
    din_core::Rgba::new(0xF9, 0x73, 0x16, 0xFF),
    din_core::Rgba::new(0x22, 0xC5, 0x5E, 0xFF),
    din_core::Rgba::new(0xF5, 0xF5, 0xF5, 0xFF),
];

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
    let group_gap = (28.0 * s).round() as i32;
    let title_h = (48.0 * s).round() as i32;

    // 分组 1：启动与权限
    ctx.draw_section_title(cy, "启动与权限");
    cy += title_h;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 3;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    ctx.checkbox_row(
        ry,
        "开机后自动启动 Din",
        Some("登录当前用户后自动运行"),
        cfg.auto_start,
        ControlId::CheckAutoStart,
        true,
    );
    ry += pt.row_h;
    ctx.checkbox_row(
        ry,
        "启动时以管理员身份运行",
        Some("每次启动请求 UAC 授权，可截取管理员窗口"),
        cfg.run_as_admin,
        ControlId::CheckRunAsAdmin,
        true,
    );
    ry += pt.row_h;
    ctx.checkbox_row(
        ry,
        "管理员开机自启动",
        Some("通过计划任务在登录时以管理员身份启动，不弹 UAC"),
        cfg.admin_auto_start,
        ControlId::CheckAdminAutoStart,
        false,
    );
    cy += card_h + group_gap;

    // 分组 2：桌面悬浮画笔
    ctx.draw_section_title(cy, "桌面悬浮画笔");
    cy += title_h;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    ctx.checkbox_row(
        ry,
        "显示悬浮画笔图标",
        Some("在桌面边缘常驻画笔入口"),
        cfg.show_floating_dock,
        ControlId::CheckShowFloatingDock,
        true,
    );
    ry += pt.row_h;
    let layout_idx = FLOATING_DOCK_LAYOUT_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.floating_dock_layout)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        "展开方向",
        None,
        DropdownId::FloatingDockLayout,
        &FLOATING_DOCK_LAYOUT_OPTIONS.map(|(_, l)| l),
        layout_idx,
        false,
    );
    cy += card_h + group_gap;

    // 分组 3：数据
    ctx.draw_section_title(cy, "数据");
    cy += title_h;
    let card_h = pt.card_pad_y * 2 + pt.row_h + path_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    let limit_label = HISTORY_LIMIT_OPTIONS
        .iter()
        .find(|(v, _)| *v == cfg.history_limit)
        .map(|(_, l)| *l)
        .unwrap_or("保留 50 条");
    ctx.dropdown_row(
        ry,
        "截图历史保留条数",
        None,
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
        Some("存放配置、截图历史与日志"),
        PathKind::Folder,
        &data_dir,
        "",
        &actions,
        false,
    );
    cy += card_h + group_gap;

    // 分组 4：外观（主题 + 材质引擎状态）
    ctx.draw_section_title(cy, "外观");
    cy += title_h;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    let theme_idx = THEME_MODE_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.theme_mode)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        "主题",
        None,
        DropdownId::ThemeMode,
        &THEME_MODE_OPTIONS.map(|(_, l)| l),
        theme_idx,
        true,
    );
    ry += pt.row_h;
    let (status_text, status_ok) = short_material_status(view.material_status);
    ctx.status_row(ry, "材质引擎状态", None, &status_text, status_ok);
    cy += card_h + group_gap;

    // 分组 5：只显示当前主题那一套材质；切换主题后这里跟着换成另一套。
    let active_dark = crate::material_host::active_config().is_dark();
    render_material_set_card(ctx, cfg, active_dark, cy)
}

/// 某一主题的材质卡片：种类/色调下拉 + 数值滑杆 + 混合策略分段。返回卡片底边。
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
        .map(|(_, l)| *l)
        .unwrap_or(MATERIAL_KIND_OPTIONS[0].1);
    ctx.dropdown_row(
        ry,
        "背景材质",
        Some("窗口背景的模糊与透光效果"),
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
        .map(|(_, l)| *l)
        .unwrap_or(MATERIAL_TINT_OPTIONS[0].1);
    ctx.dropdown_row(
        ry,
        "色调",
        None,
        tint_label,
        DropdownId::MaterialTint(dark),
        ry < last_row_y,
    );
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
                $opts[idx].1,
                ry < last_row_y,
            );
            ry += pt.row_h;
        }};
    }
    if rows.style {
        ctx.segmented_row(
            ry,
            "材质样式",
            None,
            DropdownId::MaterialStyle(dark),
            &MATERIAL_STYLE_OPTIONS.map(|(_, l)| l),
            usize::from(set.style_new),
            ry < last_row_y,
        );
        ry += pt.row_h;
    }
    slider!(
        "材质不透明度",
        DropdownId::MaterialOpacity(dark),
        MATERIAL_OPACITY_OPTIONS,
        set.opacity,
        "{}%"
    );
    if rows.style_params {
        named_slider!(
            "材质厚度",
            DropdownId::MaterialStyleThickness(dark),
            MATERIAL_STYLE_THICKNESS_OPTIONS,
            set.style_thickness
        );
        if rows.style_accent {
            named_slider!(
                "色调浓度",
                DropdownId::MaterialStyleAccent(dark),
                MATERIAL_STYLE_PERCENT_OPTIONS,
                set.style_accent
            );
        }
        named_slider!(
            "卡片底色",
            DropdownId::MaterialStyleFill(dark),
            MATERIAL_STYLE_PERCENT_OPTIONS,
            set.style_fill
        );
    }
    if rows.classic {
        slider!(
            "模糊强度",
            DropdownId::MaterialBlur(dark),
            MATERIAL_BLUR_OPTIONS,
            set.blur,
            "{}"
        );
        slider!(
            "染色强度",
            DropdownId::MaterialTintStrength(dark),
            MATERIAL_TINT_STRENGTH_OPTIONS,
            set.tint_strength,
            "{}%"
        );
        slider!(
            "叠层浓度",
            DropdownId::MaterialOverlay(dark),
            MATERIAL_OVERLAY_OPTIONS,
            set.overlay,
            "{}%"
        );
        slider!(
            "色彩饱和度",
            DropdownId::MaterialSaturation(dark),
            MATERIAL_SATURATION_OPTIONS,
            set.saturation,
            "{}%"
        );
        slider!(
            "画面亮度",
            DropdownId::MaterialBrightness(dark),
            MATERIAL_BRIGHTNESS_OPTIONS,
            set.brightness,
            "{}%"
        );
    }
    if rows.luminosity {
        slider!(
            "系统亮度",
            DropdownId::MaterialLuminosity(dark),
            MATERIAL_LUMINOSITY_OPTIONS,
            set.luminosity,
            "{}%"
        );
    }
    if rows.glass_tone {
        // 防发灰（DKMaterial 亮度曲线）：桌面亚克力、持久亚克力有效。
        // 浅色：白色亚克力盖在黑色窗口上不发灰；深色：黑色亚克力盖在白色窗口上不发灰。
        {
            let idx = MATERIAL_GLASS_TONE_OPTIONS
                .iter()
                .position(|(v, _)| *v == set.glass_tone)
                .unwrap_or(0);
            let label = MATERIAL_GLASS_TONE_OPTIONS
                .get(idx)
                .map(|(_, l)| *l)
                .unwrap_or("关");
            ctx.slider_row(
                ry,
                if dark {
                    "白底防发灰"
                } else {
                    "黑底防发灰"
                },
                None,
                DropdownId::MaterialGlassTone(dark),
                MATERIAL_GLASS_TONE_OPTIONS.len(),
                idx,
                label,
                ry < last_row_y,
            );
            ry += pt.row_h;
        }
    }
    if rows.shape {
        slider!(
            "窗口圆角",
            DropdownId::MaterialCornerRadius(dark),
            MATERIAL_CORNER_RADIUS_OPTIONS,
            set.corner_radius,
            "{} DIP"
        );
        slider!(
            "阴影强度",
            DropdownId::MaterialShadow(dark),
            MATERIAL_SHADOW_OPTIONS,
            set.shadow,
            "{}%"
        );
        // 玻璃厚度（DKMaterial 立体边）：桌面亚克力、液态玻璃、持久亚克力有效。
        {
            let label = MATERIAL_EDGE_THICKNESS_OPTIONS
                .iter()
                .find(|(v, _)| *v == set.edge_thickness)
                .map(|(_, l)| *l)
                .unwrap_or("4 DIP");
            let idx = MATERIAL_EDGE_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == set.edge_thickness)
                .unwrap_or(3);
            ctx.slider_row(
                ry,
                "玻璃厚度",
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
                .map(|(_, l)| *l)
                .unwrap_or("左上");
            let idx = MATERIAL_EDGE_LIGHT_OPTIONS
                .iter()
                .position(|(v, _)| *v == set.edge_light)
                .unwrap_or(7);
            ctx.slider_row(
                ry,
                "光照方向",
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
            "边缘高光",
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
        "混合策略",
        None,
        DropdownId::MaterialBlendPolicy(dark),
        &MATERIAL_BLEND_POLICY_OPTIONS.map(|(_, l)| l),
        bp_idx,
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
        "显示快捷键提示卡",
        Some("唤起截图时在屏幕角落显示，自动避让选区"),
        cfg.show_shortcut_guide,
        ControlId::CheckShowGuide,
        true,
    );
    ry += pt.row_h;

    ctx.segmented_row(
        ry,
        "默认元素吸附模式",
        None,
        DropdownId::SnapMode,
        &SNAP_MODE_OPTIONS.map(|(_, l)| l),
        usize::from(cfg.default_window_snap),
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：桌面贴图行为与光晕边框外观
    ctx.draw_section_title(cy, "贴图边框与光晕");
    cy += (48.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 7;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;

    let pin_style_idx = PIN_CARD_STYLE_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_card_style)
        .unwrap_or(0);
    ctx.segmented_row(
        ry2,
        "边框样式",
        None,
        DropdownId::PinCardStyle,
        &PIN_CARD_STYLE_OPTIONS.map(|(_, l)| l),
        pin_style_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_color_idx = PIN_GLOW_COLOR_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_glow_color)
        .unwrap_or(0);
    ctx.swatch_row(
        ry2,
        "光晕颜色",
        None,
        DropdownId::PinGlowColor,
        &GLOW_SWATCH_COLORS,
        glow_color_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_thickness_idx = PIN_GLOW_THICKNESS_OPTIONS
        .iter()
        .position(|(v, _)| *v == cfg.pin_glow_thickness)
        .unwrap_or(1);
    ctx.segmented_row(
        ry2,
        "光晕粗细",
        None,
        DropdownId::PinGlowThickness,
        &PIN_GLOW_THICKNESS_OPTIONS.map(|(_, l)| l),
        glow_thickness_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_brightness_idx = PIN_GLOW_BRIGHTNESS_OPTIONS
        .iter()
        .position(|(v, _)| *v == cfg.pin_glow_brightness)
        .unwrap_or(2);
    ctx.slider_row(
        ry2,
        "光晕亮度",
        None,
        DropdownId::PinGlowBrightness,
        PIN_GLOW_BRIGHTNESS_OPTIONS.len(),
        glow_brightness_idx,
        &format!("{}%", cfg.pin_glow_brightness),
        true,
    );
    ry2 += pt.row_h;

    let glow_display_idx = PIN_GLOW_DISPLAY_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_glow_display)
        .unwrap_or(0);
    ctx.segmented_row(
        ry2,
        "光晕显示",
        Some("悬停时显示：未悬停只留中性灰影"),
        DropdownId::PinGlowDisplay,
        &PIN_GLOW_DISPLAY_OPTIONS.map(|(_, l)| l),
        glow_display_idx,
        true,
    );
    ry2 += pt.row_h;

    let pin_dbl_label = PIN_DBLCLK_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_double_click)
        .map(|(_, l)| *l)
        .unwrap_or("关闭贴图");
    ctx.dropdown_row(
        ry2,
        "双击贴图操作",
        None,
        pin_dbl_label,
        DropdownId::PinDoubleClick,
        true,
    );
    ry2 += pt.row_h;

    ctx.checkbox_row(
        ry2,
        "新建贴图时默认窗口置顶",
        None,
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

    ctx.slider_row(
        ry,
        "线条粗细",
        Some("默认画笔与图形线宽"),
        DropdownId::AnnoThickness,
        ANNO_THICKNESS_OPTIONS.len(),
        ANNO_THICKNESS_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.thickness)
            .unwrap_or(2),
        &format!("{} px", anno.thickness),
        true,
    );
    ry += pt.row_h;

    ctx.slider_row(
        ry,
        "默认文本标注字号",
        None,
        DropdownId::AnnoTextSize,
        ANNO_TEXT_SIZE_OPTIONS.len(),
        ANNO_TEXT_SIZE_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.text_size)
            .unwrap_or(1),
        &format!("{} px", anno.text_size),
        true,
    );
    ry += pt.row_h;

    ctx.slider_row(
        ry,
        "矩形默认圆角半径",
        None,
        DropdownId::AnnoCornerRadius,
        ANNO_CORNER_RADIUS_OPTIONS.len(),
        ANNO_CORNER_RADIUS_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.shape_corner_radius)
            .unwrap_or(0),
        &format!("{} px", anno.shape_corner_radius),
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "文字描边",
        Some("新文字默认带描边，提高可读性"),
        anno.text_outline,
        ControlId::CheckTextOutline,
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：斜铺水印默认设置
    ctx.draw_section_title(cy, "平铺水印默认样式");
    cy += (48.0 * s).round() as i32;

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
        None,
        &anno.watermark_text,
        "输入默认水印文字（如：仅供内部使用）",
        false,
        InputId::WatermarkText,
        InputAccessory::None,
        true,
    );
    ry2 += pt.row_h;

    ctx.slider_row(
        ry2,
        "水印倾斜角度",
        None,
        DropdownId::WatermarkAngle,
        WATERMARK_ANGLE_OPTIONS.len(),
        WATERMARK_ANGLE_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.watermark_angle)
            .unwrap_or(0),
        &format!("{}°", anno.watermark_angle),
        true,
    );
    ry2 += pt.row_h;

    ctx.slider_row(
        ry2,
        "水印不透明度",
        None,
        DropdownId::WatermarkOpacity,
        WATERMARK_OPACITY_OPTIONS.len(),
        WATERMARK_OPACITY_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.watermark_opacity)
            .unwrap_or(1),
        &format!("{}%", anno.watermark_opacity),
        true,
    );
    ry2 += pt.row_h;

    ctx.action_row(
        ry2,
        "恢复标注默认参数",
        None,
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
        "自动保存",
        Some("截图复制或贴图时自动保存 PNG 到下方目录"),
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
        None,
        PathKind::Folder,
        &cfg.save_dir,
        "未设置",
        &save_actions,
        true,
    );

    let fmt_idx = SAVE_NAME_FORMAT_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.save_name_format)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        "文件命名格式",
        None,
        DropdownId::SaveNameFormat,
        &SAVE_NAME_FORMAT_OPTIONS.map(|(_, l)| l),
        fmt_idx,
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
        .unwrap_or("本地 OCR");
    ctx.dropdown_row(
        ry,
        "默认文字识别引擎",
        None,
        ocr_label,
        DropdownId::OcrEngine,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        "失败时回退到 Windows OCR",
        Some("首选引擎未配置或不可用时自动回退"),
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
        None,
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
    cy += (48.0 * s).round() as i32;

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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                .unwrap_or("OpenAI 兼容协议");
            ctx.dropdown_row(
                r2,
                "接口协议",
                None,
                proto_label,
                DropdownId::AiProtocol,
                true,
            );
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
                None,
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
                None,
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
                None,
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
    cy += (48.0 * s).round() as i32;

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
        label: "全局唤起截图".into(),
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
        label: "屏幕画笔".into(),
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
    cy += (48.0 * s).round() as i32;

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
    cy += (48.0 * s).round() as i32;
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
        None,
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
        None,
        "导入配置",
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ImportConfig,
        false,
    );
    cy += card_h + (28.0 * s).round() as i32;

    ctx.draw_section_title(cy, "重置");
    cy += (48.0 * s).round() as i32;
    let card2_h = pt.card_pad_y * 2 + pt.row_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    ctx.action_row(
        cy + pt.card_pad_y,
        "恢复全部默认设置",
        Some(if view.confirm_reset {
            "所有设置都会恢复为默认值，再点一次确认"
        } else {
            "不影响截图历史与已保存图片"
        }),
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
    let card_h = pt.card_pad_y * 2 + pt.row_h * 4;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, card_y, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = card_y + pt.card_pad_y;

    // 2. 自动检查更新开关
    ctx.checkbox_row(
        ry,
        "启动时自动检查更新",
        None,
        view.config.auto_check_update,
        ControlId::CheckAutoCheckUpdate,
        true,
    );
    ry += pt.row_h;

    // 3. 版本更新（左侧标签 + 中间状态文字 + 右侧按钮，进度在按钮内填充）
    let upd_w = (108.0 * s).round() as i32;
    let upd_rc = PhysicalRect::new(
        right_edge - upd_w,
        ry + (pt.row_h - pt.btn_h) / 2,
        upd_w as u32,
        pt.btn_h as u32,
    );
    let upd_disabled = view.update_checking || view.update_installing;
    let upd_label = if view.update_installing {
        match view.download_progress {
            Some(p) => match p.fraction() {
                Some(f) => format!("下载 {}%", (f * 100.0) as u32),
                None => format!("下载 {} KB", p.received / 1024),
            },
            None => "准备下载".into(),
        }
    } else if view.update_checking {
        "正在检查".into()
    } else if view.update_available.is_some() {
        "立即更新".into()
    } else {
        "检查更新".to_string()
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
    if let Some((ok, msg, _)) = view.update_status {
        ctx.texts.push(TextRun {
            x: status_left,
            y: ry,
            width: status_w,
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
    if upd_disabled {
        draw_progress_button(
            ctx.surface,
            upd_rc,
            &upd_label,
            view.update_anim.span(),
            view.update_anim.flowing(),
            pt,
            ctx.texts,
        );
    } else {
        draw_modern_button_themed(
            ctx.surface,
            upd_rc,
            &upd_label,
            ButtonStyle {
                variant: ButtonVariant::Primary,
                hovered: ctx.hovered == Some(ControlId::CheckUpdate),
                disabled: false,
            },
            pt,
            &ctx.palette,
            ctx.texts,
        );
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
        None,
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
        Some("导出诊断日志，便于反馈与排查问题"),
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

/// 搜索索引条目：标题 + 说明 + 所属分页。新增设置项时同步登记，否则搜不到。
struct SearchEntry {
    tab: SettingsTab,
    title: &'static str,
    desc: &'static str,
}

const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry {
        tab: SettingsTab::System,
        title: "开机后自动启动 Din",
        desc: "登录当前用户后自动运行 自启",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "启动时以管理员身份运行",
        desc: "每次启动请求 UAC 授权 管理员 提权",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "管理员开机自启动",
        desc: "计划任务 登录时免 UAC 管理员 自启",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "显示悬浮画笔图标",
        desc: "桌面边缘常驻画笔入口 悬浮",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "展开方向",
        desc: "竖向工具坞 横向工具栏 悬浮画笔",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "截图历史保留条数",
        desc: "历史记录保留数量",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "配置与数据目录",
        desc: "存放配置 截图历史 日志 路径",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "主题",
        desc: "浅色 深色 跟随系统 外观",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "材质引擎状态",
        desc: "材质激活状态",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "背景材质",
        desc: "桌面亚克力 Mica 云母 高斯模糊 液态玻璃 毛玻璃 纯色",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "色调",
        desc: "中性 冷灰 石墨 靛蓝 青绿 琥珀 玫瑰",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "模糊强度",
        desc: "材质模糊",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "材质不透明度",
        desc: "蒙版浓度 透明度",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "染色强度",
        desc: "Tint",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "叠层浓度",
        desc: "Overlay",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "色彩饱和度",
        desc: "Saturation",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "画面亮度",
        desc: "Brightness",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "系统亮度",
        desc: "Luminosity",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "材质样式",
        desc: "新样式 经典 材质厚度 色调浓度 卡片底色",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "黑底防发灰",
        desc: "浅色 亚克力 发灰 亮度地板",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "白底防发灰",
        desc: "深色 亚克力 发灰 亮度天花板",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "窗口圆角",
        desc: "Corner Radius",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "阴影强度",
        desc: "Shadow",
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: "混合策略",
        desc: "多层合成 单层直出 校准亚克力 Blend",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "显示快捷键提示卡",
        desc: "唤起截图时屏幕角落提示",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "默认元素吸附模式",
        desc: "智能最小元素 仅顶层窗口 吸附",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "边框样式",
        desc: "蓝光晕 极简灰影 贴图",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "光晕颜色",
        desc: "蓝色 青色 紫色 粉色 橙色 绿色 白色 贴图",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "光晕粗细",
        desc: "贴图光晕",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "光晕亮度",
        desc: "贴图光晕",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "光晕显示",
        desc: "始终显示 悬停时显示 贴图",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "双击贴图操作",
        desc: "关闭贴图 还原原始尺寸",
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: "新建贴图时默认窗口置顶",
        desc: "贴图置顶",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "自定义快捷色板",
        desc: "标注颜色 色板",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "线条粗细",
        desc: "默认画笔与图形线宽 标注",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "默认文本标注字号",
        desc: "文字大小 标注",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "矩形默认圆角半径",
        desc: "标注形状圆角",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "文字描边",
        desc: "文本标注描边",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "默认水印文案",
        desc: "平铺水印文字",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "水印倾斜角度",
        desc: "平铺水印",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "水印不透明度",
        desc: "平铺水印透明度",
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: "恢复标注默认参数",
        desc: "重置标注偏好",
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: "自动保存",
        desc: "截图复制或贴图时自动保存 PNG",
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: "默认保存目录",
        desc: "保存路径 文件夹",
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: "文件命名格式",
        desc: "日期时间 Unix 时间戳",
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: "文件名前缀",
        desc: "命名前缀 示例",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "默认文字识别引擎",
        desc: "本地 OCR Windows 原生 PP-OCR AI 多模态",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "失败时回退到 Windows OCR",
        desc: "引擎不可用时回退",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "当前引擎状态",
        desc: "OCR 就绪状态",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "扫描本机 OCR 组件与运行库",
        desc: "自动检测路径 本地 OCR",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "桥接程序路径",
        desc: "本地 OCR 路径",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "OCR 组件路径",
        desc: "本地 OCR 路径",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "运行库目录",
        desc: "本地 OCR 路径",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "推理子进程路径",
        desc: "PP-OCR 路径",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "模型目录路径",
        desc: "PP-OCR 模型",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "接口协议",
        desc: "OpenAI Ollama Anthropic AI OCR",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "API Endpoint",
        desc: "AI OCR 接口地址",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "视觉模型名称",
        desc: "AI OCR 模型",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "API Key",
        desc: "AI OCR 密钥",
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: "连接测试",
        desc: "测试 AI 连接",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "全局唤起截图",
        desc: "全局快捷键 热键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "附加截图快捷键",
        desc: "添加自定义截图快捷键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "一键框选复制到剪贴板",
        desc: "全局快捷键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "剪贴板一键贴图",
        desc: "全局快捷键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "隐藏 / 显示全部贴图",
        desc: "全局快捷键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "屏幕画笔",
        desc: "白板 聚光灯 全局快捷键",
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: "内置快捷键参考",
        desc: "截图 标注 贴图快捷键表",
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: "导出当前配置",
        desc: "备份导出",
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: "导入配置文件",
        desc: "备份导入",
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: "恢复全部默认设置",
        desc: "重置默认",
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: "启动时自动检查更新",
        desc: "自动更新提醒",
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: "版本更新",
        desc: "检查更新 立即更新",
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: "项目主页",
        desc: "访问 GitHub 源码",
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: "诊断与排错",
        desc: "导出诊断日志",
    },
];

/// 跨页搜索结果：按标题/说明/关键词过滤，点击结果跳到对应分页。
pub(super) fn render_search_results(ctx: &mut PageCtx<'_, '_>, query: &str, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let q = query.to_lowercase();
    let matches: Vec<&SearchEntry> = SEARCH_INDEX
        .iter()
        .filter(|e| {
            e.title.to_lowercase().contains(&q)
                || e.desc.to_lowercase().contains(&q)
                || e.tab.label().contains(query)
        })
        .collect();
    if matches.is_empty() {
        ctx.texts.push(TextRun {
            x: ctx.content_x + (4.0 * s).round() as i32,
            y: cy,
            width: ctx.content_w,
            height: pt.row_h,
            text: format!("没有与「{query}」相关的设置项"),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: ctx.palette.text_muted,
        });
        return cy + pt.row_h;
    }
    let card_h = pt.card_pad_y * 2 + pt.row_h * matches.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    for (i, entry) in matches.iter().enumerate() {
        let row_rc = PhysicalRect::new(ctx.inner_x(), ry, ctx.inner_w() as u32, pt.row_h as u32);
        if ctx.hovered == Some(ControlId::SearchResult(entry.tab)) {
            // 同分页多条结果 hover 时整组高亮，提示点击去向。
            ctx.surface
                .fill_rounded_rect(row_rc, 8.0 * s, ctx.palette.hover);
        }
        let tab_w = (110.0 * s).round() as i32;
        ctx.row_label(
            ry,
            (ctx.inner_w() - tab_w - (12.0 * s).round() as i32).max(80),
            entry.title,
            Some(entry.desc),
        );
        ctx.texts.push(TextRun {
            x: ctx.content_x + ctx.content_w - pt.card_pad_x - tab_w,
            y: ry,
            width: tab_w,
            height: pt.row_h,
            text: format!("{} ›", entry.tab.label()),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: ctx.palette.text_hint,
        });
        ctx.hits.push(HitItem {
            id: ControlId::SearchResult(entry.tab),
            rect: row_rc,
        });
        if i + 1 < matches.len() {
            ctx.draw_row_divider(ry, pt.row_h);
        }
        ry += pt.row_h;
    }
    cy + card_h
}
