mod esc_guard;
mod hollow_frame;
mod layered;
mod system;
mod tooltip;

pub(crate) use self::esc_guard::GlobalEscGuard;
pub(crate) use self::hollow_frame::HollowFrameWindow;
pub(crate) use self::layered::{
    apply_rounded_window_region, blit_surface_with_overlay_mode, blit_surface_with_texts,
    blit_surface_with_texts_mode, render_popover_menu_layered, Win32Window,
};
use self::system::window_rect;
pub(crate) use self::system::{
    apply_cursor, apply_window_app_icon, begin_window_drag, exclude_window_from_capture,
    include_window_in_capture, monitor_work_area_at_cursor, monitor_work_area_for_rect,
    mouse_point, track_mouse_leave, CursorKind,
};
pub(crate) use self::tooltip::FloatingTooltip;
use din_core::PhysicalRect;
use din_ui_core::placement;
pub(crate) use din_ui_core::popover::{
    compute_popover_placement_in_bounds, popover_card_width, PopoverMenuSpec, PopoverPlacement,
};
use windows::Win32::Foundation::HWND;

pub(crate) const WM_MOUSELEAVE: u32 = 0x02A3;

/// 根据目标选区计算悬浮栏的屏幕坐标（默认贴选区右下下方，触底时自动上翻）。
pub(crate) fn compute_floating_bar_pos(
    anchor: PhysicalRect,
    bar_w: i32,
    bar_h: i32,
    scale: f32,
) -> (i32, i32) {
    placement::floating_bar_pos(
        anchor,
        (bar_w, bar_h),
        scale,
        monitor_work_area_for_rect(anchor),
    )
}

/// 根据宿主工具栏位置与触发按钮矩形，计算带指向箭头弹窗的屏幕定位与翻转方向。
pub(crate) fn compute_popover_placement(
    bar_hwnd: HWND,
    anchor_btn: PhysicalRect,
    card_w: i32,
    item_count: usize,
    scale: f32,
) -> Option<PopoverPlacement> {
    let bar_rc = window_rect(bar_hwnd)?;
    Some(compute_popover_placement_in_bounds(
        bar_rc,
        anchor_btn,
        card_w,
        item_count,
        scale,
        monitor_work_area_for_rect(bar_rc),
    ))
}

#[cfg(test)]
mod tests;
