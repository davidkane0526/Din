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

mod about;
mod annotation;
mod capture;
mod material;
mod migration;
mod ocr;
mod save;
mod search;
mod shortcuts;
mod system;

use self::about::render_about_tab;
use self::annotation::render_annotation_tab;
use self::capture::render_capture_tab;
use self::migration::render_config_migration_tab;
use self::ocr::render_ocr_tab;
use self::save::render_save_tab;
pub use self::search::render_search_results;
use self::shortcuts::render_shortcuts_tab;
use self::system::render_system_tab;
use super::controls::PageCtx;
use super::{ActiveHotkeys, HotkeyTarget, SettingsTab};
use crate::config::AppConfig;
use din_core::Plugin;

/// 当前 OCR 引擎能不能用，由宿主探测。
#[derive(Debug, Clone, Copy, Default)]
pub struct OcrEngineStatus {
    pub ready: bool,
    /// 直接调用本机已安装的 OCR 组件，不经过外部桥接程序。
    pub native_direct: bool,
}

/// 供分页绘制只读访问的运行时状态视图（解耦对 `SettingsState` 内部可变字段的借用冲突）。
pub struct TabView<'a> {
    pub config: &'a AppConfig,
    pub active_hotkeys: &'a ActiveHotkeys,
    pub recording_hotkey: Option<HotkeyTarget>,
    pub show_ai_api_key: bool,
    pub export_api_key: bool,
    pub ai_testing: bool,
    pub ai_test_status: Option<&'a (bool, String)>,
    pub update_checking: bool,
    pub update_installing: bool,
    pub update_available: Option<&'a str>,
    pub download_progress: Option<super::DownloadProgress>,
    pub update_anim: super::UpdateAnim,
    pub update_status: Option<&'a (bool, String, Option<String>)>,
    pub ocr: OcrEngineStatus,
    pub plugins: &'a [Plugin],
    /// 一行短状态 + 是否正常。
    pub material_status: (&'a str, bool),
    pub version: &'a str,
    pub confirm_reset: bool,
}

/// 分发绘制当前激活的设置分页，返回内容区底部的逻辑 Y 坐标（用于计算滚动高度）。
pub fn render_active_tab(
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
