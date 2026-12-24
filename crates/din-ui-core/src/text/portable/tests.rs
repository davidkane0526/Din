//! 依赖本机字体：Windows 用微软雅黑，CI 的 Linux 会先安装中文字体。

use din_core::{PhysicalRect, Rgba};

use super::super::{TextAlign, TextRun, TextStyle};
use super::fonts::{chain, pick, Role};
use super::{
    draw_multiline_text, measure_multiline_text, measure_text_caret_offset, measure_text_width,
    rasterize_text_mask, FontSet, TextSurface,
};

const W: i32 = 240;
const H: i32 = 60;

fn paint(draw: impl FnOnce(&mut TextSurface)) -> Vec<u8> {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    draw(&mut TextSurface {
        pixels: &mut pixels,
        width: W,
        height: H,
    });
    pixels
}

/// 有内容的横向范围。
fn span(pixels: &[u8]) -> (i32, i32) {
    let lit = |x: &i32| (0..H).any(|y| pixels[((y * W + x) * 4 + 3) as usize] > 40);
    let left = (0..W).find(lit).expect("应画出文字");
    (left, (0..W).rev().find(lit).unwrap())
}

fn run(text: &str, align: TextAlign, width: i32) -> TextRun {
    TextRun {
        x: 20,
        y: 10,
        width,
        height: 40,
        text: text.into(),
        style: TextStyle::UiBody,
        align,
        color: Rgba::new(255, 0, 0, 255),
    }
}

#[test]
fn system_has_latin_and_chinese_glyphs() {
    let faces = chain(Role::Regular);
    for ch in ['A', '截', '图'] {
        let (_, id) = pick(&faces, ch).expect("系统中应有可用字体");
        assert_ne!(id.0, 0, "缺少字形 {ch}");
    }
}

#[test]
fn width_grows_with_text_and_scale() {
    let one = measure_text_width("截图", TextStyle::UiBody, 1.0);
    let two = measure_text_width("截图截图", TextStyle::UiBody, 1.0);
    let big = measure_text_width("截图", TextStyle::UiBody, 2.0);
    assert!((two - one * 2.0).abs() < 1.0);
    assert!(big > one * 1.8);
    // 中文字宽等于字号，说明字号换算正确。
    let px = TextStyle::UiBody.spec(1.0).1;
    assert!((one - px * 2.0).abs() < 1.0, "{one} / {px}");
}

#[test]
fn mask_covers_text_and_italic_leans_right() {
    let (plain, w, h) = rasterize_text_mask("l", 40, false, false, false).unwrap();
    assert_eq!(plain.len(), w * h);
    let (slanted, iw, ih) = rasterize_text_mask("l", 40, false, true, false).unwrap();
    let center = |mask: &[u8], w: usize, rows: std::ops::Range<usize>| {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in rows {
            for x in 0..w {
                let v = mask[y * w + x] as f32;
                sum += v * x as f32;
                n += v;
            }
        }
        sum / f32::max(n, 1.0)
    };
    let mid = ih / 2;
    let lean = center(&slanted, iw, 0..mid) - center(&slanted, iw, mid..ih);
    let upright = center(&plain, w, 0..h / 2) - center(&plain, w, h / 2..h);
    assert!(lean > upright + 2.0, "{lean} / {upright}");
    let (cx, cy) = measure_text_caret_offset(40, false, false);
    assert!(cx > 0 && (cy as usize) < h);
}

#[test]
fn runs_follow_alignment_color_and_ellipsis() {
    let fonts = FontSet::new(1.0);
    let left = paint(|s| fonts.draw_runs(s, &[run("文字", TextAlign::Left, 200)]));
    let center = paint(|s| fonts.draw_runs(s, &[run("文字", TextAlign::Center, 200)]));
    let (l, r) = span(&left);
    assert!((19..=24).contains(&l), "{l}");
    let (cl, cr) = span(&center);
    assert!(((cl + cr) / 2 - 120).abs() <= 2, "{cl}..{cr}");
    assert!(r < cl + 40);
    assert!(left
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] == 0 && p[2] == p[3]));

    let long = "很长很长很长很长很长的文字";
    let cut = paint(|s| fonts.draw_runs(s, &[run(long, TextAlign::LeftEllipsis, 60)]));
    assert!(span(&cut).1 <= 81);
}

#[test]
fn multiline_wraps_within_width() {
    let text = "Din 截图工具 screenshot\n第二行";
    let (w1, h1) = measure_multiline_text(text, 1000.0, 16.0, false);
    let (w2, h2) = measure_multiline_text(text, 90.0, 16.0, false);
    assert!(w2 <= 90 && w2 < w1 && h2 > h1);
    let rect = PhysicalRect::new(10, 5, 90, 50);
    let color = Rgba::new(0, 0, 0, 255);
    let pixels = paint(|s| draw_multiline_text(s, rect, text, 16.0, true, color));
    let (l, r) = span(&pixels);
    assert!(l >= 10 && r < 100);
}
