pub mod background;
pub mod color;
pub mod error;
pub mod frame;
pub mod geometry;
pub mod hotkey;
pub mod http;
pub mod lang;
pub mod lazy_png;
pub mod link;
pub mod material;
pub mod ocr;
pub mod order;
pub mod platform;
pub mod plugin;
pub mod record;
pub mod snap;
pub mod translate;
pub mod tray;

pub use background::background;
pub use color::Rgba;
pub use error::CoreError;
pub use frame::CapturedFrame;
pub use geometry::{virtual_bounds, MonitorInfo, PhysicalPoint, PhysicalRect};
pub use hotkey::{
    format_hotkey, parse_hotkey, HotkeyAction, ParsedHotKey, DEFAULT_CAPTURE_HOTKEY,
    DEFAULT_PIN_HOTKEY, DEFAULT_QUICK_COPY_HOTKEY, DEFAULT_SCREEN_DRAW_HOTKEY,
    DEFAULT_TOGGLE_PINS_HOTKEY, MAX_EXTRA_CAPTURE_HOTKEYS,
};
pub use http::{HttpClient, HttpError, HttpRequest, HttpResponse, HttpTimeouts};
pub use lang::{is_english, lang, pick, set_lang, Lang, Tr};
pub use lazy_png::LazyPng;
pub use link::{is_safe_http_url, QrDetection};
pub use material::{BlendPolicy, GlassEdge, GlassStyle, MaterialKind};
pub use ocr::{OcrEngine, OcrError, OcrLine, OcrProviderKind, OcrResult, OcrWord};
pub use order::insert_by_key;
pub use platform::{HotkeyBackend, RegionCapture, ScreenCapture, Tray};
pub use plugin::{find_plugins, Plugin, PluginKind, PLUGIN_PREFIX};
pub use record::{AudioSource, RecordEncoder, RecordFormat};
pub use snap::{is_coarse_hit, SnapElement, SnapReport, SnapUpdate, SnapWindow};
pub use translate::{
    TranslateError, TranslateLine, TranslateRequest, TranslateResult, Translator, TranslatorKind,
};
pub use tray::{
    TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY,
    CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{f16_hdr_to_srgb_u8, f16_to_f32};

    #[test]
    fn rect_normalization_and_intersection() {
        let r = PhysicalRect::from_points(PhysicalPoint::new(100, 200), PhysicalPoint::new(40, 80));
        assert_eq!(r, PhysicalRect::new(40, 80, 60, 120));

        let other = PhysicalRect::new(70, 150, 100, 100);
        assert_eq!(
            r.intersect(&other),
            Some(PhysicalRect::new(70, 150, 30, 50))
        );
        assert_eq!(r.intersect(&PhysicalRect::new(200, 200, 10, 10)), None);
    }

    #[test]
    fn rect_clamp_preserves_size_within_bounds() {
        let bounds = PhysicalRect::new(-1920, 0, 3840, 1080);
        let outside = PhysicalRect::new(-2000, 1000, 200, 200);
        assert_eq!(
            outside.clamp_within(&bounds),
            PhysicalRect::new(-1920, 880, 200, 200)
        );
    }

    #[test]
    fn color_formatting_and_hdr_tonemapping() {
        let c = Rgba::new(0x1A, 0x9B, 0xFF, 0xFF);
        assert_eq!(c.to_hex(), "#1A9BFF");
        assert_eq!(c.to_rgb_string(), "rgb(26, 155, 255)");

        assert!((f16_to_f32(0x3C00) - 1.0).abs() < 1e-5);
        assert!((f16_to_f32(0x0000)).abs() < 1e-6);
        assert_eq!(f16_hdr_to_srgb_u8(0x0000), 0);
        assert!(f16_hdr_to_srgb_u8(0x3C00) > 200);
        assert!(f16_hdr_to_srgb_u8(0x4800) > f16_hdr_to_srgb_u8(0x3C00));
    }

    #[test]
    fn frame_crop_and_png_encoding() {
        let bounds = PhysicalRect::new(-100, 50, 4, 4);
        let mut bgra = vec![0u8; 4 * 4 * 4];
        let idx = (2 * 4 + 1) * 4;
        bgra[idx..idx + 4].copy_from_slice(&[0x33, 0x22, 0x11, 0xFF]);

        let frame = CapturedFrame::new(bounds, bgra).unwrap();
        assert_eq!(
            frame.pixel_at_global(PhysicalPoint::new(-99, 52)),
            Some(Rgba::new(0x11, 0x22, 0x33, 0xFF))
        );

        let cropped = frame.crop_global(PhysicalRect::new(-99, 52, 2, 2)).unwrap();
        assert_eq!(cropped.width(), 2);
        assert_eq!(cropped.height(), 2);
        assert_eq!(
            cropped.pixel_at_local(0, 0),
            Some(Rgba::new(0x11, 0x22, 0x33, 0xFF))
        );

        let png_bytes = cropped.encode_png().unwrap();
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn png_keeps_alpha_only_when_the_frame_says_so() {
        let bounds = PhysicalRect::new(0, 0, 2, 1);
        let bgra = vec![10, 20, 30, 128, 255, 255, 255, 0];
        let mut frame = CapturedFrame::new(bounds, bgra.clone()).unwrap();
        let read = |f: &CapturedFrame| {
            CapturedFrame::decode_png(PhysicalPoint::new(0, 0), &f.encode_png().unwrap()).unwrap()
        };
        // 屏幕截图的第四个字节常常是 0，不能当成透明。
        let back = read(&frame);
        assert!(!back.transparent);
        assert_eq!(back.bgra, [10, 20, 30, 255, 255, 255, 255, 255]);

        frame.transparent = true;
        let back = read(&frame);
        assert!(back.transparent);
        assert_eq!(back.bgra, bgra);
        assert!(
            frame
                .crop_global(PhysicalRect::new(0, 0, 1, 1))
                .unwrap()
                .transparent
        );
    }
}
