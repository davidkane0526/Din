//! 与平台无关的界面核心：标注画布、截图会话状态机、软件渲染，以及各窗口的状态与绘制。
//!
//! 窗口宿主负责创建窗口、转发输入并把画好的像素上屏。移植时要实现的接口是 [`host::HostSystem`]、
//! [`window::FloatingWindow`]、[`paint::PaintTarget`]，以及 `din-core` 的 `platform` 模块。
//!
//! 除文字（`text/directwrite.rs`）和标注的 Direct2D 加速（`canvas/d2d.rs`）外，不得直接调用
//! 系统接口；这两处都有非 Windows 的替代，CI 会在 Linux 上编译本 crate 防止再次耦合。
//!
//! 模块自下而上单向依赖：`theme`、`text` → `canvas`、`surface`、`appearance` → `widgets` →
//! `session` → `icons` → `controls`、`popover`、`render` → 各窗口模块。

pub mod appearance;
pub mod archive;
pub mod button_spacing;
pub mod canvas;
pub mod caption;
pub mod color_picker;
pub mod config;
pub mod controls;
pub mod diagnostics;
pub mod dirs;
pub mod history;
pub mod history_thumbs;
pub mod history_view;
pub mod host;
pub mod hotkeys;
pub mod icons;
pub mod image_editor;
pub mod paint;
pub mod pin;
pub mod pin_store;
pub mod pin_viewport;
pub mod placement;
pub mod popover;
pub mod popup_menu;
pub mod record;
pub mod render;
pub mod safe_file;
pub mod screen_draw;
pub mod session;
pub mod settings;
pub mod size_editor;
pub mod stitch;
pub mod surface;
pub mod text;
pub mod theme;
pub mod toast;
mod trace;
pub mod translate;
pub mod update;
pub mod update_script;
pub mod widgets;
pub mod window;

/// 进入托盘空闲状态时释放标注画布的离屏缓冲。
///
/// 文字绘图引擎特意保留：重建它要花时间，会让下次截图变慢。
pub fn release_idle_caches() {
    #[cfg(windows)]
    canvas::release_d2d_cache();
}

/// 释放线程级的全部字体与绘图缓存，退出前调用。
pub fn release_caches() {
    #[cfg(windows)]
    {
        text::release_dwrite_cache();
        canvas::release_d2d_cache();
    }
}
