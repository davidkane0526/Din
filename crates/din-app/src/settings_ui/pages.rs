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

use din_core::{tr, trf, PhysicalRect, Tr};
use din_ocr::create_engine;
use din_platform::MAX_EXTRA_CAPTURE_HOTKEYS;

use crate::canvas::COLOR_PALETTE;
use crate::config::{AnnotationPrefs, AppConfig};
use crate::floating_ui::{
    button_width, draw_modern_button_themed, draw_modern_input_themed, draw_panel_card_themed,
    draw_progress_button, fit_width, ButtonStyle, ButtonVariant,
};
use crate::icons::draw_app_icon;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{MaterialTint, DANGER};
use crate::updater::CURRENT_VERSION;

use super::controls::{draw_mini_checkerboard, InputAccessory, PageCtx, PathAction, PathKind};
use super::{
    language_index, ActiveHotkeys, ControlId, DropdownId, HitItem, HotkeyTarget, InputId,
    MaterialRows, PathField, SettingsTab, AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS,
    ANNO_TEXT_SIZE_OPTIONS, ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS,
    HISTORY_LIMIT_OPTIONS, LANGUAGE_OPTIONS, MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS,
    MATERIAL_BRIGHTNESS_OPTIONS, MATERIAL_CORNER_RADIUS_OPTIONS, MATERIAL_EDGE_INTENSITY_OPTIONS,
    MATERIAL_EDGE_LIGHT_OPTIONS, MATERIAL_EDGE_THICKNESS_OPTIONS, MATERIAL_GLASS_TONE_OPTIONS,
    MATERIAL_KIND_OPTIONS, MATERIAL_LUMINOSITY_OPTIONS, MATERIAL_OPACITY_OPTIONS,
    MATERIAL_OVERLAY_OPTIONS, MATERIAL_SATURATION_OPTIONS, MATERIAL_SHADOW_OPTIONS,
    MATERIAL_STYLE_OPTIONS, MATERIAL_STYLE_PERCENT_OPTIONS, MATERIAL_STYLE_THICKNESS_OPTIONS,
    MATERIAL_TINT_OPTIONS, MATERIAL_TINT_STRENGTH_OPTIONS, OCR_OPTIONS, PIN_CARD_STYLE_OPTIONS,
    PIN_DBLCLK_OPTIONS, PIN_GLOW_BRIGHTNESS_OPTIONS, PIN_GLOW_COLOR_OPTIONS,
    PIN_GLOW_DISPLAY_OPTIONS, PIN_GLOW_THICKNESS_OPTIONS, SAVE_NAME_FORMAT_OPTIONS,
    SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS, WATERMARK_ANGLE_OPTIONS, WATERMARK_OPACITY_OPTIONS,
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
    /// 一行短状态 + 是否正常。
    pub material_status: (&'a str, bool),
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

    // 语言放在最前面，标题两种文字都写，误切到看不懂的语言也找得回来。
    ctx.draw_section_title(cy, "语言 / Language");
    cy += title_h;
    let card_h = pt.card_pad_y * 2 + pt.row_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    ctx.segmented_row(
        cy + pt.card_pad_y,
        tr!("界面语言", "Display language"),
        Some(tr!("Display language", "界面语言")),
        DropdownId::Language,
        &LANGUAGE_OPTIONS.map(|(_, l)| l.text()),
        language_index(cfg),
        false,
    );
    cy += card_h + group_gap;

    // 分组 1：启动与权限
    ctx.draw_section_title(cy, tr!("启动与权限", "Startup and permissions"));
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
        tr!("开机后自动启动 Din", "Start Din when Windows starts"),
        Some(tr!("登录当前用户后自动运行", "Runs after you sign in")),
        cfg.auto_start,
        ControlId::CheckAutoStart,
        true,
    );
    ry += pt.row_h;
    ctx.checkbox_row(
        ry,
        tr!("启动时以管理员身份运行", "Run as administrator"),
        Some(tr!(
            "每次启动请求 UAC 授权，可截取管理员窗口",
            "Asks for UAC approval at each start, so Din can capture administrator windows"
        )),
        cfg.run_as_admin,
        ControlId::CheckRunAsAdmin,
        true,
    );
    ry += pt.row_h;
    ctx.checkbox_row(
        ry,
        tr!("管理员开机自启动", "Start as administrator at sign-in"),
        Some(tr!(
            "通过计划任务在登录时以管理员身份启动，不弹 UAC",
            "Uses a scheduled task, so there is no UAC prompt"
        )),
        cfg.admin_auto_start,
        ControlId::CheckAdminAutoStart,
        false,
    );
    cy += card_h + group_gap;

    // 分组 2：桌面悬浮画笔
    ctx.draw_section_title(cy, tr!("桌面悬浮画笔", "Floating pen"));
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
        tr!("显示悬浮画笔图标", "Show the floating pen icon"),
        Some(tr!(
            "在桌面边缘常驻画笔入口",
            "Keeps the pen at the edge of the desktop"
        )),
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
        tr!("展开方向", "Opens as"),
        None,
        DropdownId::FloatingDockLayout,
        &FLOATING_DOCK_LAYOUT_OPTIONS.map(|(_, l)| l.text()),
        layout_idx,
        false,
    );
    cy += card_h + group_gap;

    // 分组 3：数据
    ctx.draw_section_title(cy, tr!("数据", "Data"));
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
        .map(|(_, l)| l.text())
        .unwrap_or(tr!("保留 50 条", "Keep 50"));
    ctx.dropdown_row(
        ry,
        tr!("截图历史保留条数", "Screenshot history limit"),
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
            label: tr!("更改...", "Change..."),
            id: ControlId::BrowseDataDir,
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 68.0,
        },
        PathAction {
            label: tr!("打开", "Open"),
            id: ControlId::OpenConfigDir,
            variant: ButtonVariant::Primary,
            disabled: false,
            width_dp: 58.0,
        },
        PathAction {
            label: tr!("恢复默认", "Reset"),
            id: ControlId::ResetDataDir,
            variant: ButtonVariant::Secondary,
            disabled: !is_custom_dir,
            width_dp: 80.0,
        },
    ];
    ctx.path_preview_row(
        ry,
        tr!("配置与数据目录", "Config and data folder"),
        Some(tr!("存放配置、截图历史与日志", "Config, history, logs")),
        PathKind::Folder,
        &data_dir,
        "",
        &actions,
        false,
    );
    cy += card_h + group_gap;

    // 分组 4：外观（主题 + 材质引擎状态）
    ctx.draw_section_title(cy, tr!("外观", "Appearance"));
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
        tr!("主题", "Theme"),
        None,
        DropdownId::ThemeMode,
        &THEME_MODE_OPTIONS.map(|(_, l)| l.text()),
        theme_idx,
        true,
    );
    ry += pt.row_h;
    let (status_text, status_ok) = view.material_status;
    ctx.status_row(
        ry,
        tr!("材质引擎状态", "Material status"),
        None,
        status_text,
        status_ok,
    );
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
        tr!("色调", "Tint"),
        None,
        tint_label,
        DropdownId::MaterialTint(dark),
        ry < last_row_y,
    );
    // 在"色调"文字后画一个当前色调的小色点。
    {
        let rgb = MaterialTint::from_key(set.tint).glass_rgb(dark);
        let color = din_core::Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0xFF);
        let lw = measure_text_width(tr!("色调", "Tint"), TextStyle::UiBody, s);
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
    if rows.style {
        ctx.segmented_row(
            ry,
            tr!("材质样式", "Material style"),
            None,
            DropdownId::MaterialStyle(dark),
            &MATERIAL_STYLE_OPTIONS.map(|(_, l)| l.text()),
            usize::from(set.style_new),
            ry < last_row_y,
        );
        ry += pt.row_h;
    }
    slider!(
        tr!("材质不透明度", "Material opacity"),
        DropdownId::MaterialOpacity(dark),
        MATERIAL_OPACITY_OPTIONS,
        set.opacity,
        "{}%"
    );
    if rows.style_params {
        named_slider!(
            tr!("材质厚度", "Material thickness"),
            DropdownId::MaterialStyleThickness(dark),
            MATERIAL_STYLE_THICKNESS_OPTIONS,
            set.style_thickness
        );
        if rows.style_accent {
            named_slider!(
                tr!("色调浓度", "Tint strength"),
                DropdownId::MaterialStyleAccent(dark),
                MATERIAL_STYLE_PERCENT_OPTIONS,
                set.style_accent
            );
        }
        named_slider!(
            tr!("卡片底色", "Card fill"),
            DropdownId::MaterialStyleFill(dark),
            MATERIAL_STYLE_PERCENT_OPTIONS,
            set.style_fill
        );
    }
    if rows.classic {
        slider!(
            tr!("模糊强度", "Blur strength"),
            DropdownId::MaterialBlur(dark),
            MATERIAL_BLUR_OPTIONS,
            set.blur,
            "{}"
        );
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
                .map_or(tr!("关", "Off"), |(_, l)| l.text());
            ctx.slider_row(
                ry,
                if dark {
                    tr!("白底防发灰", "Prevent graying on white")
                } else {
                    tr!("黑底防发灰", "Prevent graying on black")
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
            tr!("窗口圆角", "Window corner radius"),
            DropdownId::MaterialCornerRadius(dark),
            MATERIAL_CORNER_RADIUS_OPTIONS,
            set.corner_radius,
            "{} DIP"
        );
        slider!(
            tr!("阴影强度", "Shadow strength"),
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
        tr!("显示快捷键提示卡", "Show the shortcut card"),
        Some(tr!(
            "唤起截图时在屏幕角落显示，自动避让选区",
            "Appears in a screen corner while capturing and stays clear of your selection"
        )),
        cfg.show_shortcut_guide,
        ControlId::CheckShowGuide,
        true,
    );
    ry += pt.row_h;

    ctx.segmented_row(
        ry,
        tr!("默认元素吸附模式", "Snap to by default"),
        None,
        DropdownId::SnapMode,
        &SNAP_MODE_OPTIONS.map(|(_, l)| l.text()),
        usize::from(cfg.default_window_snap),
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：桌面贴图行为与光晕边框外观
    ctx.draw_section_title(cy, tr!("贴图边框与光晕", "Pin border and glow"));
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
        tr!("边框样式", "Border style"),
        None,
        DropdownId::PinCardStyle,
        &PIN_CARD_STYLE_OPTIONS.map(|(_, l)| l.text()),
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
        tr!("光晕颜色", "Glow color"),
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
        tr!("光晕粗细", "Glow width"),
        None,
        DropdownId::PinGlowThickness,
        &PIN_GLOW_THICKNESS_OPTIONS.map(|(_, l)| l.text()),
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
        tr!("光晕亮度", "Glow brightness"),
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
        tr!("光晕显示", "Show glow"),
        Some(tr!(
            "悬停时显示：未悬停只留中性灰影",
            "On hover: otherwise only a neutral gray shadow"
        )),
        DropdownId::PinGlowDisplay,
        &PIN_GLOW_DISPLAY_OPTIONS.map(|(_, l)| l.text()),
        glow_display_idx,
        true,
    );
    ry2 += pt.row_h;

    let pin_dbl_label = PIN_DBLCLK_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_double_click)
        .map(|(_, l)| l.text())
        .unwrap_or(tr!("关闭贴图", "Close the pin"));
    ctx.dropdown_row(
        ry2,
        tr!("双击贴图操作", "Double-click a pin to"),
        None,
        pin_dbl_label,
        DropdownId::PinDoubleClick,
        true,
    );
    ry2 += pt.row_h;

    ctx.checkbox_row(
        ry2,
        tr!("新建贴图时默认窗口置顶", "Keep new pins on top"),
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

    let left_w = fit_width(
        (150.0 * s).round() as i32,
        &[tr!("自定义快捷色板", "Quick colors")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: left_w,
        height: pt.row_h,
        text: tr!("自定义快捷色板", "Quick colors").into(),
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
    let rp_w = button_width(112.0, &[tr!("恢复默认色板", "Reset colors")], s);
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
        tr!("恢复默认色板", "Reset colors"),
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
        tr!("线条粗细", "Line width"),
        Some(tr!("默认画笔与图形线宽", "Default for pen and shapes")),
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
        tr!("默认文本标注字号", "Default text size"),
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
        tr!("矩形默认圆角半径", "Default rectangle corner radius"),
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
        tr!("文字描边", "Text outline"),
        Some(tr!(
            "新文字默认带描边，提高可读性",
            "New text gets an outline, so it's easier to read"
        )),
        anno.text_outline,
        ControlId::CheckTextOutline,
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：斜铺水印默认设置
    ctx.draw_section_title(cy, tr!("平铺水印默认样式", "Tiled watermark defaults"));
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
        tr!("默认水印文案", "Watermark text"),
        None,
        &anno.watermark_text,
        tr!(
            "输入默认水印文字（如：仅供内部使用）",
            "Enter default watermark text (e.g. Internal use only)"
        ),
        false,
        InputId::WatermarkText,
        InputAccessory::None,
        true,
    );
    ry2 += pt.row_h;

    ctx.slider_row(
        ry2,
        tr!("水印倾斜角度", "Watermark angle"),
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
        tr!("水印不透明度", "Watermark opacity"),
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
        tr!("恢复标注默认参数", "Reset annotation defaults"),
        None,
        tr!("重置标注偏好", "Reset annotation"),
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
        tr!("自动保存", "Auto-save"),
        Some(tr!(
            "截图复制或贴图时自动保存 PNG 到下方目录",
            "Saves a PNG to the folder below whenever you copy or pin a screenshot"
        )),
        cfg.auto_save,
        ControlId::CheckAutoSave,
        true,
    );
    ry += pt.row_h;

    let save_actions = [
        PathAction {
            label: tr!("更改...", "Change..."),
            id: ControlId::BrowseFolder(PathField::SaveDir),
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 68.0,
        },
        PathAction {
            label: tr!("打开", "Open"),
            id: ControlId::OpenSaveDir,
            variant: ButtonVariant::Primary,
            disabled: false,
            width_dp: 58.0,
        },
    ];
    ry += ctx.path_preview_row(
        ry,
        tr!("默认保存目录", "Default save folder"),
        None,
        PathKind::Folder,
        &cfg.save_dir,
        tr!("未设置", "Not set"),
        &save_actions,
        true,
    );

    let fmt_idx = SAVE_NAME_FORMAT_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.save_name_format)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        tr!("文件命名格式", "File name format"),
        None,
        DropdownId::SaveNameFormat,
        &SAVE_NAME_FORMAT_OPTIONS.map(|(_, l)| l.text()),
        fmt_idx,
        true,
    );
    ry += pt.row_h;

    let lbl_w = fit_width(
        (128.0 * s).round() as i32,
        &[tr!("文件名前缀", "File name prefix")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    let gap = (8.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: tr!("文件名前缀", "File name prefix").into(),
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
        text: trf!("示例：{sample_name}", "Example: {sample_name}"),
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
        label: tr!("选择...", "Choose..."),
        id: browse_id,
        variant: ButtonVariant::Secondary,
        disabled: false,
        width_dp: 68.0,
    }];
    if has_value {
        actions.push(PathAction {
            label: tr!("清除", "Clear"),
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
        .map(|(_, l)| l.text())
        .unwrap_or(tr!("本地 OCR", "Local OCR"));
    ctx.dropdown_row(
        ry,
        tr!("默认文字识别引擎", "Default OCR engine"),
        None,
        ocr_label,
        DropdownId::OcrEngine,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        tr!(
            "失败时回退到 Windows OCR",
            "Fall back to Windows OCR on failure"
        ),
        Some(tr!(
            "首选引擎未配置或不可用时自动回退",
            "Used when the chosen engine isn't set up or available"
        )),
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
        tr!("已就绪 · 内置直连", "Ready · Built-in connection")
    } else if engine_ready {
        tr!("已就绪", "Ready")
    } else if cfg.ocr_fallback_windows {
        tr!(
            "待配置 · 先用 Windows OCR",
            "Not set up · Using Windows OCR"
        )
    } else {
        tr!("待配置", "Not set up")
    };
    ctx.status_row(
        ry,
        tr!("当前引擎状态", "Engine status"),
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
    ctx.draw_section_title(cy, tr!("引擎参数配置", "Engine settings"));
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
                tr!(
                    "扫描本机 OCR 组件与运行库",
                    "Look for OCR components on this PC"
                ),
                None,
                tr!("自动检测路径", "Detect paths"),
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
                tr!("桥接程序路径", "Bridge program path"),
                None,
                PathKind::File,
                &cfg.local_ocr_bridge,
                tr!("未设置（可选）", "Not set (optional)"),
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
                tr!("OCR 组件路径", "OCR component path"),
                None,
                PathKind::File,
                &cfg.local_ocr_exe,
                tr!("未设置", "Not set"),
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
                tr!("运行库目录", "Runtime folder"),
                None,
                PathKind::Folder,
                &cfg.local_ocr_dir,
                tr!("未设置（可选）", "Not set (optional)"),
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
                tr!("推理子进程路径", "Worker program path"),
                None,
                PathKind::File,
                &cfg.pp_ocr_worker,
                tr!("未设置", "Not set"),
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
                tr!("模型目录路径", "Model folder"),
                None,
                PathKind::Folder,
                &cfg.pp_ocr_models,
                tr!("未设置", "Not set"),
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
                .map(|(_, l)| l.text())
                .unwrap_or(tr!("OpenAI 兼容协议", "OpenAI-compatible"));
            ctx.dropdown_row(
                r2,
                tr!("接口协议", "API protocol"),
                None,
                proto_label,
                DropdownId::AiProtocol,
                true,
            );
            r2 += pt.row_h;

            let (ep_hint, model_hint, key_hint) = match cfg.ai_ocr_protocol.as_str() {
                "ollama" => (
                    tr!(
                        "例如 http://127.0.0.1:11434（支持填基础地址或 /api/chat）",
                        "e.g. http://127.0.0.1:11434 (base URL or /api/chat)"
                    ),
                    tr!(
                        "填写本机视觉模型名称（如 qwen2.5vl / llava）",
                        "Local vision model name (e.g. qwen2.5vl / llava)"
                    ),
                    tr!("本地 Ollama 通常可留空", "Usually empty for local Ollama"),
                ),
                "anthropic" => (
                    tr!(
                        "填写兼容 Anthropic Messages 协议的地址（如 .../v1/messages）",
                        "Anthropic Messages-compatible URL (e.g. .../v1/messages)"
                    ),
                    tr!(
                        "填写支持视觉输入的模型名称",
                        "Name of a model that accepts images"
                    ),
                    tr!(
                        "点击输入或粘贴 API Key",
                        "Click to type or paste the API key"
                    ),
                ),
                _ => (
                    tr!(
                        "填写 OpenAI 兼容地址（支持填 /v1 或 /v1/chat/completions）",
                        "OpenAI-compatible URL (/v1 or /v1/chat/completions)"
                    ),
                    tr!(
                        "填写支持视觉输入的模型名称",
                        "Name of a model that accepts images"
                    ),
                    tr!(
                        "点击输入或粘贴 API Key（本地接口可留空）",
                        "Click to type or paste the API key (optional for local)"
                    ),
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
                tr!("视觉模型名称", "Vision model name"),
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

            let test_w = button_width(
                120.0,
                &[
                    tr!("正在测试...", "Testing..."),
                    tr!("测试 AI 连接", "Test connection"),
                ],
                s,
            );
            let test_rc = PhysicalRect::new(
                ctx.content_x + ctx.content_w - pt.card_pad_x - test_w,
                r2 + (pt.row_h - pt.btn_h) / 2,
                test_w as u32,
                pt.btn_h as u32,
            );
            let test_disabled = view.ai_testing || !engine_ready;
            let test_label = if view.ai_testing {
                tr!("正在测试...", "Testing...")
            } else {
                tr!("测试 AI 连接", "Test connection")
            };
            let lbl_w = fit_width(
                (88.0 * s).round() as i32,
                &[tr!("连接测试", "Connection")],
                TextStyle::UiBody,
                12.0,
                s,
            );
            ctx.texts.push(TextRun {
                x: ix,
                y: r2,
                width: lbl_w,
                height: pt.row_h,
                text: tr!("连接测试", "Connection").into(),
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
                    text: tr!("正在发送握手测试...", "Sending a test request...").into(),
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
    ctx.draw_section_title(cy, tr!("全局快捷键", "Global shortcuts"));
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
        label: tr!("全局唤起截图", "Start a capture").into(),
        display: if cfg.hotkey_capture.is_empty() {
            trf!("默认 ({})", "Default ({})", view.active_hotkeys.capture)
        } else {
            view.active_hotkeys.capture.clone()
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Capture),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_capture.is_empty(),
    });
    for (i, spec) in cfg.hotkey_capture_extra.iter().enumerate() {
        let display = match view.active_hotkeys.capture_extra.get(i) {
            Some(Some(bound)) => bound.clone(),
            _ => trf!("{spec} (被占用)", "{spec} (in use)"),
        };
        hk_rows.push(ShortcutRowKind::Hotkey {
            target: HotkeyTarget::CaptureExtra(i),
            label: trf!("附加截图快捷键 {}", "Extra capture shortcut {}", i + 1),
            display,
            action_id: ControlId::RemoveCaptureHotkey(i),
            action_label: tr!("删除", "Delete"),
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
        label: tr!("一键框选复制到剪贴板", "Select and copy to clipboard").into(),
        display: if cfg.hotkey_quick_copy.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .quick_copy
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .quick_copy
                .clone()
                .unwrap_or_else(|| trf!("{} (被占用)", "{} (in use)", cfg.hotkey_quick_copy))
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::QuickCopy),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_quick_copy.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::Pin,
        label: tr!("剪贴板一键贴图", "Pin the clipboard").into(),
        display: if cfg.hotkey_pin.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .pin
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .pin
                .clone()
                .unwrap_or_else(|| cfg.hotkey_pin.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Pin),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_pin.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::TogglePins,
        label: tr!("隐藏 / 显示全部贴图", "Hide / show all pins").into(),
        display: if cfg.hotkey_toggle_pins.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .toggle_pins
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .toggle_pins
                .clone()
                .unwrap_or_else(|| cfg.hotkey_toggle_pins.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::TogglePins),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_toggle_pins.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::ScreenDraw,
        label: tr!("屏幕画笔", "Screen pen").into(),
        display: if cfg.hotkey_screen_draw.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .screen_draw
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .screen_draw
                .clone()
                .unwrap_or_else(|| cfg.hotkey_screen_draw.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::ScreenDraw),
        action_label: tr!("默认", "Default"),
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
    let reset_w = button_width(68.0, &[tr!("默认", "Default"), tr!("删除", "Delete")], s);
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
                    tr!(
                        "请按下新快捷键 (Esc 取消)",
                        "Press a shortcut (Esc to cancel)"
                    )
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
                    text: trf!(
                        "添加自定义截图快捷键（最多 {} 个附加）",
                        "Add your own capture shortcuts (up to {})",
                        MAX_EXTRA_CAPTURE_HOTKEYS
                    ),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Left,
                    color: ctx.palette.text_hint,
                });
                let is_recording = view.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra);
                let add_label = if is_recording {
                    tr!(
                        "请按下新快捷键 (Esc 取消)",
                        "Press a shortcut (Esc to cancel)"
                    )
                } else {
                    tr!("+ 添加截图快捷键", "+ Add capture shortcut")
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
        text: tr!("点击按键框录制，支持 F1~F24、PrintScreen、小键盘，可搭配 Ctrl / Alt / Shift", "Click a shortcut to record it. F1–F24, PrintScreen and numpad keys work, with or without Ctrl / Alt / Shift.").into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Left,
        color: ctx.palette.text_muted,
    });
    cy += (22.0 * s).round() as i32 + (12.0 * s).round() as i32;

    // 2. 内置快捷键参考表
    ctx.draw_section_title(
        cy,
        tr!(
            "截图、标注与贴图内置快捷键",
            "Built-in shortcuts for capture, annotation and pins"
        ),
    );
    cy += (48.0 * s).round() as i32;

    let items: [(&str, &str); 14] = [
        (
            "W / A / S / D",
            tr!(
                "逐像素（1px）微调鼠标光标位置，精准对齐与取色",
                "Move the pointer 1 px at a time to align or pick a color"
            ),
        ),
        (
            tr!("鼠标滚轮", "Mouse wheel"),
            tr!(
                "未框选时切换父/子 UI 吸附；标注时调粗细/圆角/不透明度",
                "Before selecting: snap level. Annotating: width, radius or opacity"
            ),
        ),
        (
            "Tab",
            tr!(
                "切换「窗口内 UI 元素」与「仅顶层窗口」吸附模式",
                "Snap to elements inside windows, or to windows only"
            ),
        ),
        (
            tr!("方向键", "Arrow keys"),
            tr!(
                "1px 移动选区（Shift 调大小 / Ctrl 10px 快速步进）",
                "Move the selection 1 px (Shift: resize, Ctrl: 10 px steps)"
            ),
        ),
        (
            "M",
            tr!(
                "开关屏幕像素标尺与全屏十字测距参考线",
                "Show or hide the pixel ruler and crosshair guides"
            ),
        ),
        (
            "Shift+2 / 3",
            tr!(
                "快速切换「折线」（支持连续点选与 45° 吸附）/「箭头」",
                "Polyline (click points, snaps to 45°) / arrow"
            ),
        ),
        (
            "Shift+8 / -",
            tr!(
                "快速切换「文本标注」/「斜铺防截屏水印」工具",
                "Text annotation / tiled watermark"
            ),
        ),
        (
            "Ctrl+Z / Y",
            tr!(
                "撤销或重做矢量标注（点击已选色块可弹出自定义调色板）",
                "Undo or redo (click the selected color to open the palette)"
            ),
        ),
        (
            "R / Shift+R",
            tr!(
                "恢复上次截图选区 / 立即重复复制上次选区",
                "Restore the last selection / copy it again right away"
            ),
        ),
        (
            ", / .",
            tr!(
                "打开截图历史中心查看并复用历史截图",
                "Open screenshot history to view and reuse captures"
            ),
        ),
        (
            "Shift / C",
            tr!(
                "切换 HEX / RGB 色值格式 / 复制色值（记录最近 10 个）",
                "Switch HEX / RGB / copy the color (keeps the last 10)"
            ),
        ),
        (
            "L / G",
            tr!(
                "对选区或悬停区域启动长截图 / 区域 MP4·GIF 录屏",
                "Scrolling capture / MP4 or GIF recording of the area"
            ),
        ),
        (
            "T / E / F2",
            tr!(
                "OCR 识别翻译 / 贴图二次标注 / 将选区贴图到桌面",
                "OCR and translate / annotate a pin / pin the selection"
            ),
        ),
        (
            "Ctrl+S / Enter",
            tr!(
                "保存为 PNG / 复制到剪贴板（Esc 或右键退出）",
                "Save as PNG / copy to clipboard (Esc or right-click exits)"
            ),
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
    ctx.draw_section_title(cy, tr!("备份", "Backup"));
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
        tr!("导出当前配置", "Export current config"),
        None,
        tr!("导出配置", "Export"),
        108.0,
        ButtonVariant::Primary,
        false,
        ControlId::ExportConfig,
        true,
    );
    ry += pt.row_h;

    ctx.action_row(
        ry,
        tr!("导入配置文件", "Import a config file"),
        None,
        tr!("导入配置", "Import"),
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ImportConfig,
        false,
    );
    cy += card_h + (28.0 * s).round() as i32;

    ctx.draw_section_title(cy, tr!("重置", "Reset"));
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
        tr!("恢复全部默认设置", "Restore all default settings"),
        Some(if view.confirm_reset {
            tr!(
                "所有设置都会恢复为默认值，再点一次确认",
                "Every setting goes back to its default. Click again to confirm."
            )
        } else {
            tr!(
                "不影响截图历史与已保存图片",
                "Keeps your screenshot history and saved images"
            )
        }),
        if view.confirm_reset {
            tr!("确认恢复", "Confirm")
        } else {
            tr!("恢复默认", "Reset")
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
        let upd_tag = trf!("可更新至 {latest}", "{latest} available");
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
        text: tr!(
            "钉住屏幕灵感 · 原生轻量 Windows 截图与贴图工作台",
            "A light, native Windows tool for screenshots and pins"
        )
        .into(),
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
        tr!("启动时自动检查更新", "Check for updates at startup"),
        None,
        view.config.auto_check_update,
        ControlId::CheckAutoCheckUpdate,
        true,
    );
    ry += pt.row_h;

    // 3. 版本更新（左侧标签 + 中间状态文字 + 右侧按钮，进度在按钮内填充）
    let upd_w = button_width(
        108.0,
        &[tr!("检查更新", "Check now"), tr!("立即更新", "Update now")],
        s,
    );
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
                Some(f) => trf!("下载 {}%", "{}% done", (f * 100.0) as u32),
                None => trf!("下载 {} KB", "{} KB", p.received / 1024),
            },
            None => tr!("准备下载", "Preparing").into(),
        }
    } else if view.update_checking {
        tr!("正在检查", "Checking").into()
    } else if view.update_available.is_some() {
        tr!("立即更新", "Update now").into()
    } else {
        tr!("检查更新", "Check now").to_string()
    };
    let lbl_w = fit_width(
        (80.0 * s).round() as i32,
        &[tr!("版本更新", "Updates")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: tr!("版本更新", "Updates").into(),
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
        tr!("项目主页", "Project page"),
        None,
        tr!("访问 GitHub", "Open GitHub"),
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
        tr!("诊断与排错", "Diagnostics"),
        Some(tr!(
            "导出诊断日志，便于反馈与排查问题",
            "Export a log to help report and track down problems"
        )),
        tr!("导出日志", "Export log"),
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
        text: tr!(
            "MIT License · 开源维护于 github.com/davidkane0526/Din",
            "MIT License · Open source at github.com/davidkane0526/Din"
        )
        .into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Center,
        color: ctx.palette.text_hint,
    });

    footer_y + footer_h
}

/// 搜索索引条目：标题 + 说明 + 所属分页。新增设置项时同步登记，否则搜不到。
struct SearchEntry {
    tab: SettingsTab,
    title: Tr,
    desc: Tr,
}

const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("开机后自动启动 Din", "Start Din when Windows starts"),
        desc: Tr(
            "登录当前用户后自动运行 自启",
            "Runs after you sign in, autostart",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("启动时以管理员身份运行", "Run as administrator"),
        desc: Tr(
            "每次启动请求 UAC 授权 管理员 提权",
            "Asks for UAC approval at each start, admin",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("管理员开机自启动", "Start as administrator at sign-in"),
        desc: Tr(
            "计划任务 登录时免 UAC 管理员 自启",
            "Scheduled task, no UAC at sign-in, admin autostart",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("显示悬浮画笔图标", "Show the floating pen icon"),
        desc: Tr(
            "桌面边缘常驻画笔入口 悬浮",
            "Pen at the edge of the desktop",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("展开方向", "Opens as"),
        desc: Tr(
            "竖向工具坞 横向工具栏 悬浮画笔",
            "Vertical dock, horizontal toolbar, floating pen",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("截图历史保留条数", "Screenshot history limit"),
        desc: Tr("历史记录保留数量", "How many screenshots to keep"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("配置与数据目录", "Config and data folder"),
        desc: Tr(
            "存放配置 截图历史 日志 路径",
            "Config, screenshot history, logs, path",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("界面语言", "Display language"),
        desc: Tr("中文 英文 English 切换语言", "Chinese, English, 中文"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("主题", "Theme"),
        desc: Tr("浅色 深色 跟随系统 外观", "Light, dark, system, appearance"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质引擎状态", "Material status"),
        desc: Tr("材质激活状态", "Whether the material is active"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("背景材质", "Background material"),
        desc: Tr(
            "桌面亚克力 Mica 云母 高斯模糊 液态玻璃 毛玻璃 纯色",
            "Desktop acrylic, Mica, Gaussian blur, liquid glass, Aero, solid color",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("色调", "Tint"),
        desc: Tr(
            "中性 冷灰 石墨 靛蓝 青绿 琥珀 玫瑰",
            "Neutral, slate, graphite, indigo, teal, amber, rose",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("模糊强度", "Blur strength"),
        desc: Tr("材质模糊", "Material blur"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质不透明度", "Material opacity"),
        desc: Tr("蒙版浓度 透明度", "Mask strength, transparency"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("染色强度", "Tint amount"),
        desc: Tr::same("Tint"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("叠层浓度", "Overlay strength"),
        desc: Tr::same("Overlay"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("色彩饱和度", "Color saturation"),
        desc: Tr::same("Saturation"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("画面亮度", "Brightness"),
        desc: Tr::same("Brightness"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("系统亮度", "System luminosity"),
        desc: Tr::same("Luminosity"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质样式", "Material style"),
        desc: Tr(
            "新样式 经典 材质厚度 色调浓度 卡片底色",
            "New, classic, material thickness, tint strength, card fill",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("黑底防发灰", "Prevent graying on black"),
        desc: Tr(
            "浅色 亚克力 发灰 亮度地板",
            "Light theme, acrylic, gray, luminosity floor",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("白底防发灰", "Prevent graying on white"),
        desc: Tr(
            "深色 亚克力 发灰 亮度天花板",
            "Dark theme, acrylic, gray, luminosity ceiling",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("窗口圆角", "Window corner radius"),
        desc: Tr::same("Corner Radius"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("阴影强度", "Shadow strength"),
        desc: Tr::same("Shadow"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("混合策略", "Blending"),
        desc: Tr(
            "多层合成 单层直出 校准亚克力 Blend",
            "Layered, single layer, calibrated, blend",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("显示快捷键提示卡", "Show the shortcut card"),
        desc: Tr(
            "唤起截图时屏幕角落提示",
            "Hint in a screen corner while capturing",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("默认元素吸附模式", "Snap to by default"),
        desc: Tr(
            "智能最小元素 仅顶层窗口 吸附",
            "Smallest element, windows only, snapping",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("边框样式", "Border style"),
        desc: Tr("蓝光晕 极简灰影 贴图", "Blue glow, subtle gray, pin"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕颜色", "Glow color"),
        desc: Tr(
            "蓝色 青色 紫色 粉色 橙色 绿色 白色 贴图",
            "Blue, cyan, purple, pink, orange, green, white, pin",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕粗细", "Glow width"),
        desc: Tr("贴图光晕", "Pin glow"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕亮度", "Glow brightness"),
        desc: Tr("贴图光晕", "Pin glow"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕显示", "Show glow"),
        desc: Tr("始终显示 悬停时显示 贴图", "Always, on hover, pin"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("双击贴图操作", "Double-click a pin to"),
        desc: Tr(
            "关闭贴图 还原原始尺寸",
            "Close the pin, restore original size",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("新建贴图时默认窗口置顶", "Keep new pins on top"),
        desc: Tr("贴图置顶", "Pin on top"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("自定义快捷色板", "Quick colors"),
        desc: Tr("标注颜色 色板", "Annotation colors, palette"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("线条粗细", "Line width"),
        desc: Tr(
            "默认画笔与图形线宽 标注",
            "Default for pen and shapes, annotation",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("默认文本标注字号", "Default text size"),
        desc: Tr("文字大小 标注", "Font size, annotation"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("矩形默认圆角半径", "Default rectangle corner radius"),
        desc: Tr("标注形状圆角", "Corner radius of shapes"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("文字描边", "Text outline"),
        desc: Tr("文本标注描边", "Outline for text annotations"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("默认水印文案", "Watermark text"),
        desc: Tr("平铺水印文字", "Text of the tiled watermark"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("水印倾斜角度", "Watermark angle"),
        desc: Tr("平铺水印", "Tiled watermark"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("水印不透明度", "Watermark opacity"),
        desc: Tr("平铺水印透明度", "Tiled watermark transparency"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("恢复标注默认参数", "Reset annotation defaults"),
        desc: Tr("重置标注偏好", "Reset annotation"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("自动保存", "Auto-save"),
        desc: Tr(
            "截图复制或贴图时自动保存 PNG",
            "Saves a PNG when you copy or pin a screenshot",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("默认保存目录", "Default save folder"),
        desc: Tr("保存路径 文件夹", "Save path, folder"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("文件命名格式", "File name format"),
        desc: Tr("日期时间 Unix 时间戳", "Date and time, Unix timestamp"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("文件名前缀", "File name prefix"),
        desc: Tr("命名前缀 示例", "Name prefix, example"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("默认文字识别引擎", "Default OCR engine"),
        desc: Tr(
            "本地 OCR Windows 原生 PP-OCR AI 多模态",
            "Local OCR, Windows, PP-OCR, AI vision",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr(
            "失败时回退到 Windows OCR",
            "Fall back to Windows OCR on failure",
        ),
        desc: Tr("引擎不可用时回退", "Used when the engine isn't available"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("当前引擎状态", "Engine status"),
        desc: Tr("OCR 就绪状态", "Whether OCR is ready"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr(
            "扫描本机 OCR 组件与运行库",
            "Look for OCR components on this PC",
        ),
        desc: Tr("自动检测路径 本地 OCR", "Detect paths, local OCR"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("桥接程序路径", "Bridge program path"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("OCR 组件路径", "OCR component path"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("运行库目录", "Runtime folder"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("推理子进程路径", "Worker program path"),
        desc: Tr("PP-OCR 路径", "PP-OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("模型目录路径", "Model folder"),
        desc: Tr("PP-OCR 模型", "PP-OCR models"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("接口协议", "API protocol"),
        desc: Tr::same("OpenAI Ollama Anthropic AI OCR"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr::same("API Endpoint"),
        desc: Tr("AI OCR 接口地址", "AI OCR address"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("视觉模型名称", "Vision model name"),
        desc: Tr("AI OCR 模型", "AI OCR model"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr::same("API Key"),
        desc: Tr("AI OCR 密钥", "AI OCR key"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("连接测试", "Connection"),
        desc: Tr("测试 AI 连接", "Test connection"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("全局唤起截图", "Start a capture"),
        desc: Tr("全局快捷键 热键", "Global shortcut, hotkey"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("附加截图快捷键", "Extra capture shortcuts"),
        desc: Tr("添加自定义截图快捷键", "Add your own capture shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("一键框选复制到剪贴板", "Select and copy to clipboard"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("剪贴板一键贴图", "Pin the clipboard"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("隐藏 / 显示全部贴图", "Hide / show all pins"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("屏幕画笔", "Screen pen"),
        desc: Tr(
            "白板 聚光灯 全局快捷键",
            "Whiteboard, spotlight, global shortcut",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("内置快捷键参考", "Built-in shortcut list"),
        desc: Tr(
            "截图 标注 贴图快捷键表",
            "Shortcuts for capture, annotation and pins",
        ),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("导出当前配置", "Export current config"),
        desc: Tr("备份导出", "Backup, export"),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("导入配置文件", "Import a config file"),
        desc: Tr("备份导入", "Backup, import"),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("恢复全部默认设置", "Restore all default settings"),
        desc: Tr("重置默认", "Reset to defaults"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("启动时自动检查更新", "Check for updates at startup"),
        desc: Tr("自动更新提醒", "Update reminders"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("版本更新", "Updates"),
        desc: Tr("检查更新 立即更新", "Check for updates, update now"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("项目主页", "Project page"),
        desc: Tr("访问 GitHub 源码", "GitHub source code"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("诊断与排错", "Diagnostics"),
        desc: Tr("导出诊断日志", "Export diagnostic log"),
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
            // 两种语言都能搜到，切换界面语言后不用重新记关键词。
            [e.title.0, e.title.1, e.desc.0, e.desc.1, e.tab.label()]
                .iter()
                .any(|t| t.to_lowercase().contains(&q))
        })
        .collect();
    if matches.is_empty() {
        ctx.texts.push(TextRun {
            x: ctx.content_x + (4.0 * s).round() as i32,
            y: cy,
            width: ctx.content_w,
            height: pt.row_h,
            text: trf!(
                "没有与「{query}」相关的设置项",
                "No settings match \"{query}\""
            ),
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
            entry.title.text(),
            Some(entry.desc.text()),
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
