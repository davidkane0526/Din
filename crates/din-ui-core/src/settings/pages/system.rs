//! 系统页：外观、启动与更新。

use super::super::controls::{PageCtx, PathAction, PathKind};
use super::super::{
    language_index, ControlId, DropdownId, FLOATING_DOCK_LAYOUT_OPTIONS, HISTORY_LIMIT_OPTIONS,
    LANGUAGE_OPTIONS, THEME_MODE_OPTIONS,
};
use super::material::render_material_set_card;
use super::TabView;
use crate::appearance::uses_style;
use crate::config::AppConfig;
use crate::controls::{draw_panel_card_themed, ButtonVariant};
use din_core::{tr, MaterialKind, PhysicalRect};

pub fn render_system_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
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
    // 切换主题后，下面的材质卡片和浮起开关都跟着换成另一套材质的。
    let active_dark = crate::appearance::active_config().is_dark();
    // 弹窗用亚克力时才有浮起效果，其他材质下不显示这一行。
    let elevation_row = uses_style(MaterialKind::from_key(cfg.material_set(active_dark).kind));
    let card_h = pt.card_pad_y * 2 + pt.row_h * (2 + i32::from(elevation_row));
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
    if elevation_row {
        ctx.checkbox_row(
            ry,
            tr!("浮起效果", "Raised popups"),
            Some(tr!(
                "菜单和提示像 Windows 菜单一样带描边和阴影",
                "Menus and tooltips get an outline and a shadow, like Windows menus"
            )),
            cfg.popup_elevation,
            ControlId::CheckPopupElevation,
            true,
        );
        ry += pt.row_h;
    }
    let (status_text, status_ok) = view.material_status;
    ctx.status_row(
        ry,
        tr!("材质引擎状态", "Material status"),
        None,
        status_text,
        status_ok,
    );
    cy += card_h + group_gap;

    // 分组 5：只显示当前主题那一套材质。
    render_material_set_card(ctx, cfg, active_dark, cy)
}
