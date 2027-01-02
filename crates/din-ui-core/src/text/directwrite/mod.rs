//! DirectWrite / Direct2D 文字实现（Windows），极端环境下回退到 GDI。

mod engine;
mod layout;
mod runs;

pub(crate) use self::engine::end_draw;
pub use self::engine::release_dwrite_cache;
pub(crate) use self::layout::{create_canvas_text_layout, with_canvas_d2d};
pub use self::layout::{
    draw_multiline_text, ink_bounds_y, line_metrics, measure_multiline_text,
    measure_text_caret_offset, measure_text_width, rasterize_text_mask,
};
pub use self::runs::FontSet;
use din_core::Rgba;
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[inline]
fn rgba_to_d2d(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

static TEXT_AUDIT: OnceLock<fn(&str, i32, f32)> = OnceLock::new();

/// 注册文字宽度核对函数（文字、留给它的宽度、实际需要的宽度），仅界面快照模式使用。
pub fn set_text_audit(audit: fn(&str, i32, f32)) {
    let _ = TEXT_AUDIT.set(audit);
}

#[cfg(test)]
mod tests;
