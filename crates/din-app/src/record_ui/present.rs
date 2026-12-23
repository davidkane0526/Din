use din_ui_core::record::layout::{
    rasterize_record_bar, RecordBarLayout, RecordBarRenderView, RecordPopupKind,
};
use windows::Win32::Foundation::HWND;

use crate::floating_ui::Win32Window;
use crate::floating_ui::{render_popover_menu_layered, PopoverMenuSpec, PopoverPlacement};
use crate::text::FontSet;
use crate::theme::UiPalette;
use din_ui_core::window::FloatingWindow;

pub(super) fn present_record_bar(
    bar_hwnd: HWND,
    pos: Option<(i32, i32)>,
    layout: &RecordBarLayout,
    view: &RecordBarRenderView,
    palette: &UiPalette,
    bar_bgra: &mut [u8],
    fonts: &FontSet,
) {
    let texts = rasterize_record_bar(bar_bgra, layout, view, palette);
    let (w, h) = (layout.width, layout.m.bar_h);
    Win32Window(bar_hwnd).present(pos, (w, h), bar_bgra, fonts, &texts);
}

pub(super) fn render_record_popup(
    popup_hwnd: HWND,
    kind: RecordPopupKind,
    placement: &PopoverPlacement,
    selected: usize,
    hovered: Option<usize>,
    fonts: &FontSet,
    scale: f32,
) {
    let spec = PopoverMenuSpec {
        title: kind.title(),
        items: kind.items(),
        selected,
        hovered,
    };
    render_popover_menu_layered(popup_hwnd, placement, &spec, fonts, scale);
}
