//! 主工具栏、PixPin 风格下拉切换菜单、二级样式条与活动图形/折线控点渲染。
//!
//! 每个绘图组件同时提供对应的 collect_*_bounds 外包脏区计算函数，与增量渲染器严格对齐，
//! 保证悬浮气泡、投影与弹层三角箭头在局部 BitBlt 刷新时零残影、零裁剪。

mod bar;
mod bounds;
mod handles;
mod menu;
mod style_bar;
mod style_popup;

pub(super) use self::bar::draw_toolbar;
pub use self::bar::{draw_toolbar_bar_only, draw_toolbar_tooltip_only};
pub(super) use self::bounds::{
    collect_active_shape_bounds, collect_arrow_handle_bounds, collect_mosaic_rect_bounds,
    collect_polyline_handle_bounds, collect_style_bar_bounds, collect_toolbar_bounds,
};
pub(super) use self::handles::draw_active_shape_handles;
pub use self::menu::draw_toolbar_menu_only;
pub(super) use self::style_bar::draw_style_bar;
pub use self::style_bar::draw_style_bar_only;
pub use self::style_popup::draw_style_popup;
