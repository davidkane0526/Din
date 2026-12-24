use super::app::draw_app_icon;
use super::common::{draw_external_link_icon, draw_eye_icon};
use super::editor::{
    draw_crop_icon, draw_image_edit_icon, draw_minimize_icon, draw_redo_icon, draw_strip_cut_icon,
};
use super::record::{
    draw_audio_icon, draw_autoscroll_icon, draw_horizontal_resize_icon, draw_pause_toggle_icon,
    draw_record_toggle_icon, draw_vertical_resize_icon,
};
use super::screen_draw::{
    draw_board_icon, draw_cursor_pointer_icon, draw_highlighter_icon, draw_laser_icon,
    draw_layout_orientation_icon, draw_line_icon, draw_oval_icon, draw_spotlight_icon,
    draw_trash_icon,
};
use super::settings::{draw_file_icon, draw_folder_icon, draw_settings_icon, SettingsIconKind};
use super::style::{
    draw_corner_radius_icon, draw_mode_brush_icon, draw_mode_rect_icon, draw_opacity_icon,
    draw_shape_ellipse_icon, draw_shape_rect_icon, draw_spacing_icon, draw_text_bold_icon,
    draw_text_italic_icon, draw_text_outline_icon, draw_thickness_icon,
};
use super::toolbar::{draw_qr_icon, draw_toolbar_icon};
use crate::canvas::ToolKind;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::theme::{ACCENT, DANGER, TOOLBAR_HOVER, TOOLBAR_ICON, WHITE};
use din_core::{PhysicalRect, Rgba};

#[test]
fn all_toolbar_icons_render_visible_pixels_and_centered_balance() {
    for &action in &ToolbarAction::ALL {
        let mut buf = vec![0u8; 48 * 48 * 4];
        let mut surface = Surface::new(48, 48, &mut buf);
        surface.fill_rect(0, 0, 48, 48, WHITE);
        draw_toolbar_icon(&mut surface, action, 24.0, 24.0, 1.24, TOOLBAR_ICON);

        let mut count = 0usize;
        let mut min_x = 48usize;
        let mut max_x = 0usize;
        let mut min_y = 48usize;
        let mut max_y = 0usize;
        for y in 0..48 {
            for x in 0..48 {
                let idx = (y * 48 + x) * 4;
                if buf[idx] < 245 || buf[idx + 1] < 245 || buf[idx + 2] < 245 {
                    count += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(count > 30, "{action:?} rendered too few pixels: {count}");
        let w = max_x - min_x + 1;
        let h = max_y - min_y + 1;
        assert!(
                (14..=24).contains(&w) && (12..=24).contains(&h),
                "{action:?} optical bbox out of unified range: {w}x{h} ({min_x}..={max_x}, {min_y}..={max_y})"
            );
    }
}

#[test]
fn screen_draw_icons_render_visible_pixels() {
    type IconDrawer = fn(&mut Surface<'_>, f32, f32, f32, Rgba);
    let drawers: [(&str, IconDrawer); 10] = [
        ("cursor_pointer", draw_cursor_pointer_icon),
        ("highlighter", draw_highlighter_icon),
        ("laser", draw_laser_icon),
        ("board", draw_board_icon),
        ("spotlight", draw_spotlight_icon),
        ("trash", draw_trash_icon),
        ("line", draw_line_icon),
        ("oval", draw_oval_icon),
        ("layout_horizontal", |s, cx, cy, box_px, col| {
            draw_layout_orientation_icon(s, cx, cy, box_px, true, col)
        }),
        ("layout_vertical", |s, cx, cy, box_px, col| {
            draw_layout_orientation_icon(s, cx, cy, box_px, false, col)
        }),
    ];
    for (name, draw_fn) in drawers {
        let mut buf = vec![0u8; 48 * 48 * 4];
        let mut surface = Surface::new(48, 48, &mut buf);
        surface.fill_rect(0, 0, 48, 48, WHITE);
        draw_fn(&mut surface, 24.0, 24.0, 22.0, TOOLBAR_ICON);
        let count = buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 245 || px[1] < 245 || px[2] < 245)
            .count();
        assert!(count > 30, "{name} icon rendered too few pixels: {count}");
    }
}

#[test]
fn copy_icon_stays_transparent_on_hover_background() {
    let mut buf = vec![0u8; 48 * 48 * 4];
    let mut surface = Surface::new(48, 48, &mut buf);
    surface.fill_rect(0, 0, 48, 48, TOOLBAR_HOVER);
    draw_toolbar_icon(
        &mut surface,
        ToolbarAction::Copy,
        24.0,
        24.0,
        1.24,
        TOOLBAR_ICON,
    );
    // 前卡片内部中心 (26, 26) 必须保持 TOOLBAR_HOVER，而不能被硬编码白底污染。
    let idx = (26 * 48 + 26) * 4;
    assert_eq!(
        [buf[idx + 2], buf[idx + 1], buf[idx]],
        [TOOLBAR_HOVER.r, TOOLBAR_HOVER.g, TOOLBAR_HOVER.b]
    );
}

#[test]
fn secondary_and_settings_icons_render_cleanly() {
    type IconDrawFn = fn(&mut Surface<'_>);
    let mut buf = vec![0u8; 48 * 48 * 4];
    let draw_fns: &[(&str, IconDrawFn)] = &[
        ("eye_open", |s| {
            draw_eye_icon(s, 24.0, 24.0, 1.5, true, ACCENT)
        }),
        ("eye_closed", |s| {
            draw_eye_icon(s, 24.0, 24.0, 1.5, false, TOOLBAR_ICON)
        }),
        ("settings_annotation", |s| {
            draw_settings_icon(
                s,
                SettingsIconKind::Annotation,
                24.0,
                24.0,
                1.5,
                TOOLBAR_ICON,
            )
        }),
        ("settings_config_migration", |s| {
            draw_settings_icon(
                s,
                SettingsIconKind::ConfigMigration,
                24.0,
                24.0,
                1.5,
                TOOLBAR_ICON,
            )
        }),
        ("folder", |s| {
            draw_folder_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("file", |s| draw_file_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)),
        ("polyline", |s| {
            draw_toolbar_icon(
                s,
                ToolbarAction::Tool(ToolKind::Polyline),
                24.0,
                24.0,
                1.24,
                TOOLBAR_ICON,
            )
        }),
        ("watermark", |s| {
            draw_toolbar_icon(
                s,
                ToolbarAction::Tool(ToolKind::Watermark),
                24.0,
                24.0,
                1.24,
                TOOLBAR_ICON,
            )
        }),
        ("opacity", |s| {
            draw_opacity_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("spacing", |s| {
            draw_spacing_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("shape_rect", |s| {
            draw_shape_rect_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("shape_ellipse", |s| {
            draw_shape_ellipse_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("corner_radius", |s| {
            draw_corner_radius_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("thickness", |s| {
            draw_thickness_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("text_bold", |s| {
            draw_text_bold_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("text_italic", |s| {
            draw_text_italic_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("text_outline", |s| {
            draw_text_outline_icon(s, 24.0, 24.0, 1.5, ACCENT)
        }),
        ("mode_rect", |s| {
            draw_mode_rect_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("mode_brush", |s| {
            draw_mode_brush_icon(s, 24.0, 24.0, 1.5, ACCENT)
        }),
        ("vertical_resize", |s| {
            draw_vertical_resize_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("horizontal_resize", |s| {
            draw_horizontal_resize_icon(s, 24.0, 24.0, 1.5, TOOLBAR_ICON)
        }),
        ("autoscroll_v", |s| {
            draw_autoscroll_icon(s, 24.0, 24.0, 1.24, false, None, TOOLBAR_ICON)
        }),
        ("autoscroll_h", |s| {
            draw_autoscroll_icon(s, 24.0, 24.0, 1.24, true, Some(0.25), ACCENT)
        }),
        ("audio_on", |s| {
            draw_audio_icon(s, 24.0, 24.0, 1.24, true, ACCENT)
        }),
        ("audio_off", |s| {
            draw_audio_icon(s, 24.0, 24.0, 1.24, false, TOOLBAR_ICON)
        }),
        ("record_toggle", |s| {
            draw_record_toggle_icon(s, 24.0, 24.0, 1.24, false, DANGER)
        }),
        ("pause_toggle", |s| {
            draw_pause_toggle_icon(s, 24.0, 24.0, 1.24, true, ACCENT)
        }),
        ("image_edit", |s| {
            draw_image_edit_icon(s, 24.0, 24.0, 1.24, TOOLBAR_ICON)
        }),
        ("strip_cut", |s| {
            draw_strip_cut_icon(s, 24.0, 24.0, 22.0, TOOLBAR_ICON)
        }),
        ("crop", |s| {
            draw_crop_icon(s, 24.0, 24.0, 22.0, TOOLBAR_ICON)
        }),
        ("redo", |s| {
            draw_redo_icon(s, 24.0, 24.0, 22.0, TOOLBAR_ICON)
        }),
        ("minimize", |s| {
            draw_minimize_icon(s, 24.0, 24.0, 22.0, TOOLBAR_ICON)
        }),
        ("app_icon", |s| {
            draw_app_icon(s, PhysicalRect::new(13, 13, 22, 22))
        }),
        ("qr", |s| draw_qr_icon(s, 24.0, 24.0, 22.0, ACCENT)),
        ("external_link", |s| {
            draw_external_link_icon(s, 24.0, 24.0, 20.0, ACCENT)
        }),
    ];

    for (name, draw_fn) in draw_fns {
        buf.fill(255);
        let mut surface = Surface::new(48, 48, &mut buf);
        draw_fn(&mut surface);
        let painted = buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 245 || px[1] < 245 || px[2] < 245)
            .count();
        assert!(
            painted > 25,
            "icon {name} rendered too few pixels: {painted}"
        );
    }
}
