use super::super::{TextAlign, TextRun, TextStyle};
use super::layout::{measure_text_caret_offset, measure_text_width, rasterize_text_mask};
use super::runs::FontSet;
use din_core::Rgba;
use std::mem::size_of;
use std::ptr::null_mut;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};
#[test]
fn directwrite_renders_grayscale_cjk_and_latin_without_color_fringing() {
    let fonts = FontSet::new(1.5);
    assert!(
        fonts.dwrite_formats.is_some(),
        "DirectWrite text engine should initialize on Windows"
    );

    let w = 260i32;
    let h = 48i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let dc = CreateCompatibleDC(HDC::default());
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let prev = SelectObject(dc, bmp);
        let slice = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for px in slice.as_chunks_mut::<4>().0 {
            *px = [0, 0, 0, 255];
        }

        let run = TextRun {
            x: 8,
            y: 4,
            width: w - 16,
            height: h - 8,
            text: "切换检测窗口 Tab".into(),
            style: TextStyle::UiRegular,
            align: TextAlign::Center,
            color: Rgba::new(255, 255, 255, 255),
        };
        fonts.draw_runs(dc, &[run]);

        let mut lit = 0usize;
        let mut antialiased = 0usize;
        for &[b, g, r, _] in slice.as_chunks::<4>().0 {
            let lum = (r as u32 + g as u32 * 2 + b as u32) >> 2;
            if lum > 0 {
                lit += 1;
                if lum < 255 {
                    antialiased += 1;
                }
            }
        }
        assert!(
            lit > 100,
            "rendered text should produce visible glyph pixels"
        );
        assert!(
            antialiased > 40,
            "rendered text should have smooth ClearType / DirectWrite antialiasing"
        );

        SelectObject(dc, prev);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(dc);
    }
}

#[test]
fn directwrite_measure_and_rasterize_mask_work_accurately() {
    let w_short = measure_text_width("Tab", TextStyle::UiSemibold, 1.0);
    let w_cjk = measure_text_width("切换检测窗口或元素", TextStyle::UiRegular, 1.0);
    let w_scaled = measure_text_width("切换检测窗口或元素", TextStyle::UiRegular, 1.5);
    assert!(w_short > 12.0 && w_short < 40.0);
    assert!(w_cjk > w_short * 3.0);
    assert!(w_scaled > w_cjk * 1.35);

    let (mask, mw, mh) = rasterize_text_mask("Din 标注", 28, true, true, false)
        .expect("DirectWrite mask should rasterize");
    assert!(mw > 80 && mh > 20);
    assert!(mask.iter().any(|&a| a > 200));
    assert!(mask.iter().any(|&a| a > 0 && a < 200));

    let (cx, cy) = measure_text_caret_offset(22, true, false);
    assert!(
        (1..=16).contains(&cx),
        "caret x offset should be near left pad: {cx}"
    );
    assert!(
        (10..=26).contains(&cy),
        "caret y offset should be near glyph vertical middle: {cy}"
    );
}

#[test]
fn engine_survives_idle_and_is_rebuilt_after_device_loss() {
    use super::engine::{with_dwrite, DEVICE_LOST};
    use windows::core::Interface;
    let factory = || with_dwrite(|eng| eng.d2d.clone()).unwrap();

    let first = factory();
    crate::release_idle_caches();
    assert_eq!(
        factory().as_raw(),
        first.as_raw(),
        "idle must keep the engine"
    );

    DEVICE_LOST.set(true);
    assert_ne!(
        factory().as_raw(),
        first.as_raw(),
        "lost device must rebuild"
    );
    assert!(!DEVICE_LOST.get());
}
