//! 与平台无关的界面核心：标注画布、截图会话状态机、图标与软件渲染。
//!
//! 除文字（`text/directwrite.rs`）和标注的 Direct2D 加速（`canvas/d2d.rs`）外，不得直接调用
//! 系统接口；这两处都有非 Windows 的替代，CI 会在 Linux 上编译本 crate 防止再次耦合。
//!
//! 模块自下而上单向依赖：`theme`、`text` → `canvas`、`surface`、`appearance` → `widgets` →
//! `session` → `icons` → `controls`、`popover`、`render` → 各窗口模块。

pub mod appearance;
pub mod canvas;
pub mod color_picker;
pub mod config;
pub mod controls;
pub mod history;
pub mod history_view;
pub mod host;
pub mod icons;
pub mod image_editor;
pub mod paint;
pub mod pin;
pub mod pin_viewport;
pub mod popover;
pub mod popup_menu;
pub mod record;
pub mod render;
pub mod screen_draw;
pub mod session;
pub mod settings;
pub mod size_editor;
pub mod stitch;
pub mod surface;
pub mod text;
pub mod theme;
pub mod toast;
pub mod translate;
pub mod widgets;

/// 释放线程级的字体与绘图缓存，下次绘制时自动重建。进入托盘空闲状态时调用。
pub fn release_caches() {
    #[cfg(windows)]
    {
        text::release_dwrite_cache();
        canvas::release_d2d_cache();
    }
}
