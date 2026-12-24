//! 截图蒙层辅助视图渲染：选区边框与尺寸胶囊、自动避让快捷键提示卡、像素放大镜与屏幕标尺。

mod guide;
mod magnifier;
mod region;
mod ruler;
mod size_editor;

pub(super) use self::guide::draw_shortcut_guide;
pub use self::guide::{
    compute_shortcut_guide_layout, draw_shortcut_guide_with_layout, ShortcutGuideLayout,
};
pub(super) use self::magnifier::draw_magnifier;
pub use self::magnifier::magnifier_panel_rect;
pub(super) use self::region::{collect_region_frame_bounds, draw_region_frame};
pub(super) use self::ruler::{collect_ruler_bounds, draw_pixel_ruler};
pub(super) use self::size_editor::{collect_size_editor_bounds, draw_size_editor};

#[cfg(test)]
mod tests;
