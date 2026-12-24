use super::convert::{hsv_to_rgba, rgba_to_hsv};
use super::{ColorPickerState, PickerColorFormat, PickerFocus};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};
#[test]
fn rgb_hsv_roundtrip_accuracy() {
    let samples = [
        Rgba::new(0xD8, 0x4A, 0x2F, 0xFF),
        Rgba::new(0x25, 0x89, 0xFF, 0xC0),
        Rgba::new(0x68, 0xAD, 0x64, 0x80),
        Rgba::new(0x1F, 0x23, 0x29, 0xFF),
        Rgba::new(0xFF, 0xFF, 0xFF, 0xFF),
        Rgba::new(0x00, 0x00, 0x00, 0xFF),
    ];
    for c in samples {
        let (h, s, v) = rgba_to_hsv(c);
        let back = hsv_to_rgba(h, s, v, c.a);
        assert!(
            (back.r as i32 - c.r as i32).abs() <= 1
                && (back.g as i32 - c.g as i32).abs() <= 1
                && (back.b as i32 - c.b as i32).abs() <= 1
                && back.a == c.a,
            "roundtrip mismatch: {c:?} -> ({h}, {s}, {v}) -> {back:?}"
        );
    }
}

#[test]
fn picker_hex_rgb_alpha_editing_and_sliders() {
    let mut picker = ColorPickerState::open(
        Rgba::new(0xD8, 0x4A, 0x2F, 0xFF),
        Some(0),
        PhysicalRect::new(400, 500, 30, 30),
        PhysicalRect::new(0, 0, 1920, 1080),
        1.0,
    );
    assert_eq!(picker.color_text, "#d84a2f");
    assert_eq!(picker.alpha_text, "100%");

    // 粘贴 Hex 颜色
    picker.focus_input(PickerFocus::ColorInput);
    assert!(picker.paste_text("#12ab34"));
    assert_eq!(picker.current_rgba(), Rgba::new(0x12, 0xAB, 0x34, 0xFF));

    // 切换到 RGB 并输入
    picker.set_format(PickerColorFormat::Rgb);
    assert_eq!(picker.color_text, "18, 171, 52");
    picker.focus_input(PickerFocus::AlphaInput);
    for ch in "50".chars() {
        assert!(picker.push_char(ch));
    }
    assert_eq!(picker.alpha_percent(), 50);

    // 拖动 SV 到右上角纯色
    let l = picker.layout();
    picker.update_sv_from_point(PhysicalPoint::new(l.sv_rect.right() - 1, l.sv_rect.y));
    assert!((picker.sat - 1.0).abs() < 0.02);
    assert!((picker.val - 1.0).abs() < 0.02);
}
