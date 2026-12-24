use std::mem::size_of;
use std::ptr::null_mut;

use din_core::Rgba;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};

use crate::text::{FontSet, TextAlign, TextRun, TextStyle};

/// 用 DirectWrite 画一行常见尺寸的小字，交给 Windows 原生 OCR 识别，
/// 验证放大、不透明处理和中文拼接这条链路在真实系统上能跑通。
/// 运行环境没有装 OCR 语言包时跳过。
#[test]
fn windows_native_ocr_reads_small_screen_text() {
    use din_ocr::OcrEngine as _;
    let engine = din_ocr::WindowsOcrEngine::new(din_ocr::SystemOcrConfig::default());
    if !engine.is_available() {
        eprintln!("Windows OCR not available on this machine, skipping");
        return;
    }
    let fonts = FontSet::new(1.0);
    let w = 320i32;
    let h = 40i32;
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
    let bgra = unsafe {
        let dc = CreateCompatibleDC(HDC::default());
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let prev = SelectObject(dc, bmp);
        let slice = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for px in slice.as_chunks_mut::<4>().0 {
            *px = [255, 255, 255, 255];
        }
        let run = TextRun {
            x: 6,
            y: 6,
            width: w - 12,
            height: h - 12,
            text: "Din OCR 2026 文字识别".into(),
            style: TextStyle::UiRegular,
            align: TextAlign::Left,
            color: Rgba::new(0, 0, 0, 255),
        };
        fonts.draw_runs(dc, &[run]);
        // 和 GDI 截图一样把 alpha 清零，检验识别前会补成不透明。
        let mut out = slice.to_vec();
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 0;
        }
        SelectObject(dc, prev);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(dc);
        out
    };
    let frame = din_core::CapturedFrame {
        transparent: false,
        bounds: din_core::PhysicalRect::new(0, 0, w as u32, h as u32),
        bgra,
    };
    let result = engine.recognize(&frame).expect("Windows OCR should run");
    let text = result.full_text();
    eprintln!("Windows OCR read: {text:?}");
    assert!(
        text.contains("2026"),
        "expected digits in OCR output, got {text:?}"
    );
    assert!(
        !text.contains("文 字"),
        "CJK characters should not be space separated: {text:?}"
    );
    for line in &result.lines {
        assert!(line.bounds.right() <= w + 2 && line.bounds.bottom() <= h + 2);
    }
}
