mod app;
mod common;
mod editor;
mod record;
mod screen_draw;
mod sdf;
mod settings;
mod style;
mod toolbar;

pub use self::app::{draw_app_icon, draw_app_icon_lit, draw_app_pin};
pub use self::common::{
    draw_checkmark_icon, draw_chevron_icon, draw_external_link_icon, draw_eye_icon,
};
pub use self::editor::{
    draw_crop_icon, draw_image_edit_icon, draw_minimize_icon, draw_redo_icon, draw_strip_cut_icon,
};
pub use self::record::{
    draw_audio_icon, draw_autoscroll_icon, draw_horizontal_resize_icon, draw_keyboard_icon,
    draw_pause_toggle_icon, draw_record_toggle_icon, draw_vertical_resize_icon,
};
pub use self::screen_draw::{
    draw_board_icon, draw_cursor_pointer_icon, draw_highlighter_icon, draw_laser_icon,
    draw_layout_orientation_icon, draw_line_icon, draw_oval_icon, draw_spotlight_icon,
    draw_trash_icon,
};
pub use self::sdf::fill_triangle_aa;
pub use self::settings::{draw_file_icon, draw_folder_icon, draw_settings_icon, SettingsIconKind};
pub use self::style::{
    draw_corner_radius_icon, draw_mode_brush_icon, draw_mode_rect_icon, draw_opacity_icon,
    draw_shape_ellipse_icon, draw_shape_rect_icon, draw_spacing_icon, draw_text_bold_icon,
    draw_text_italic_icon, draw_text_outline_icon, draw_thickness_icon,
};
pub use self::toolbar::{draw_qr_icon, draw_toolbar_icon, draw_toolbar_icon_sized};

/// 所有工具栏图标共享的标准 24×24 坐标系下的主描边宽度。
const SW: f32 = 1.80;

/// 内部细节较密集图标（如「文/A」、圆圈序号内数字）的轻量化描边宽度，保证视觉灰度一致。
const SW_DETAIL: f32 = 1.62;

/// 工具栏图标尺寸换算：将 `ToolbarTheme::icon_scale` 映射到 24×24 图标盒物理像素边长（与屏幕绘图工具坞保持完全一致）。
#[inline]
pub fn toolbar_icon_box_px(icon_scale: f32) -> f32 {
    18.0 * icon_scale
}

/// 二级样式条与设置侧边栏图标尺寸换算（与屏幕绘图工具坞保持统一视觉粗细）。
#[inline]
pub fn ui_icon_box_px(scale: f32) -> f32 {
    18.0 * scale
}

#[cfg(test)]
mod tests;
