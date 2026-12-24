use super::{ScrollStitcher, StitchDirection, StitchUpdate};
use din_core::{CapturedFrame, PhysicalRect};
fn make_synthetic_page(w: u32, h: u32) -> Vec<u8> {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            // 非周期纹理，确保偏移唯一可辨识
            let stripe = ((y * 7 + (y * y / 19)) % 251) as u8;
            let wave = ((x * 3 + y * 5) % 239) as u8;
            bgra[idx] = stripe;
            bgra[idx + 1] = wave;
            bgra[idx + 2] = ((y * 11 + x) % 241) as u8;
            bgra[idx + 3] = 255;
        }
    }
    bgra
}

fn crop_window(page: &[u8], w: u32, y_offset: u32, win_h: u32) -> CapturedFrame {
    let row_bytes = (w * 4) as usize;
    let start = y_offset as usize * row_bytes;
    let end = (y_offset + win_h) as usize * row_bytes;
    CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, w, win_h),
        bgra: page[start..end].to_vec(),
    }
}

#[test]
fn stitches_scrolling_frames_accurately() {
    let w = 120;
    let win_h = 100;
    let page = make_synthetic_page(w, 260);

    let f0 = crop_window(&page, w, 0, win_h);
    let f1 = crop_window(&page, w, 40, win_h);
    let f2 = crop_window(&page, w, 85, win_h);

    let mut stitcher = ScrollStitcher::new(&f0);
    assert_eq!(
        stitcher.add_frame(&f1),
        StitchUpdate::Appended {
            added_rows: 40,
            total_height: 140
        }
    );
    assert_eq!(
        stitcher.add_frame(&f2),
        StitchUpdate::Appended {
            added_rows: 45,
            total_height: 185
        }
    );

    let out = stitcher.snapshot();
    assert_eq!(out.width(), w);
    assert_eq!(out.height(), 185);
    assert_eq!(out.bgra, crop_window(&page, w, 0, 185).bgra);
}

#[test]
fn keeps_text_sharp_at_odd_pixel_seams() {
    let w = 144;
    let win_h = 110;
    let mut page = vec![255; (w * 230 * 4) as usize];
    for line in 0..15 {
        for glyph in 0..13 {
            let gx = 10 + glyph * 7;
            let gy = 5 + line * 14;
            for y in 0..8 {
                for x in 0..5 {
                    if (x + y * (line + 3) + glyph * glyph) % (3 + line % 5) <= 1 {
                        let pixel = ((gy + y) * w + gx + x) as usize * 4;
                        page[pixel..pixel + 3].fill(24);
                    }
                }
            }
        }
    }

    let frame_with_clipped_text = |offset| {
        let mut frame = crop_window(&page, w, offset, win_h);
        for y in win_h - 5..win_h {
            let row = y as usize * w as usize * 4;
            frame.bgra[row..row + w as usize * 4].fill(255);
        }
        frame
    };
    let mut stitcher = ScrollStitcher::new(&frame_with_clipped_text(0));
    for (frame, shift) in [
        (frame_with_clipped_text(29), 29),
        (crop_window(&page, w, 60, win_h), 31),
    ] {
        assert!(matches!(
            stitcher.add_frame(&frame),
            StitchUpdate::Appended { added_rows, .. } if added_rows == shift
        ));
    }
    assert_eq!(stitcher.snapshot().bgra, crop_window(&page, w, 0, 170).bgra);
}

#[test]
fn seam_avoids_transient_bottom_overlay_artifact() {
    let w = 160;
    let win_h = 140;
    let mut page = vec![255; (w * 280 * 4) as usize];
    for line in 0..18 {
        for glyph in 0..15 {
            let gx = 10 + glyph * 8;
            let gy = 6 + line * 15;
            for y in 0..8 {
                for x in 0..5 {
                    if (x + y * (line + 2) + glyph * 3) % (3 + line % 4) <= 1 {
                        let pixel = ((gy + y) * w + gx + x) as usize * 4;
                        page[pixel..pixel + 3].fill(28);
                    }
                }
            }
        }
    }

    // 模拟上一帧底部局部被悬浮文字气泡短暂遮挡（例如“停止滚动”提示）
    let mut f0 = crop_window(&page, w, 0, win_h);
    for y in (win_h - 24)..(win_h - 2) {
        for x in 45..115 {
            let p = (y * w + x) as usize * 4;
            f0.bgra[p..p + 4].copy_from_slice(&[20, 20, 20, 255]);
        }
    }
    let f1 = crop_window(&page, w, 42, win_h);

    let mut stitcher = ScrollStitcher::new(&f0);
    assert_eq!(
        stitcher.add_frame(&f1),
        StitchUpdate::Appended {
            added_rows: 42,
            total_height: 182
        }
    );
    // 接缝应自动避开 f0 底部遮挡区并切换到干净的 f1，最终结果与原页面完全一致
    assert_eq!(stitcher.snapshot().bgra, crop_window(&page, w, 0, 182).bgra);
}

#[test]
fn ignores_fixed_header_and_footer() {
    let w = 120;
    let win_h = 120;
    let header_h = 16u32;
    let footer_h = 16u32;
    let page = make_synthetic_page(w, 300);

    let make_frame = |scroll_y: u32| {
        let mut f = crop_window(&page, w, scroll_y, win_h);
        let row_bytes = (w * 4) as usize;
        // 固定顶栏（深灰）
        for y in 0..header_h as usize {
            for x in 0..w as usize {
                let p = y * row_bytes + x * 4;
                f.bgra[p..p + 4].copy_from_slice(&[40, 40, 40, 255]);
            }
        }
        // 固定底栏（浅灰）
        for y in (win_h - footer_h) as usize..win_h as usize {
            for x in 0..w as usize {
                let p = y * row_bytes + x * 4;
                f.bgra[p..p + 4].copy_from_slice(&[220, 220, 220, 255]);
            }
        }
        f
    };

    let f0 = make_frame(0);
    let f1 = make_frame(30);

    let mut stitcher = ScrollStitcher::new(&f0);
    assert_eq!(
        stitcher.add_frame(&f1),
        StitchUpdate::Appended {
            added_rows: 30,
            total_height: 150
        }
    );
}

#[test]
fn does_not_expand_when_static_with_local_blink() {
    let w = 120u32;
    let win_h = 100u32;
    let mut f0 = CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, w, win_h),
        bgra: vec![30u8; (w * win_h * 4) as usize],
    };
    // 模拟深色编辑器中几行稀疏代码文字
    for line in [15usize, 35, 55, 75] {
        for x in 16..80 {
            let p = (line * w as usize + x) * 4;
            f0.bgra[p..p + 4].copy_from_slice(&[210, 200, 190, 255]);
        }
    }

    // 模拟触底静止但局部光标/高亮区域发生小范围变化
    let mut f1 = f0.clone();
    for y in 40..52 {
        for x in 30..45 {
            let p = (y * w as usize + x) * 4;
            f1.bgra[p..p + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }

    let mut stitcher = ScrollStitcher::new(&f0);
    assert_eq!(stitcher.add_frame(&f1), StitchUpdate::Unchanged);
    assert_eq!(stitcher.total_height(), win_h);
}

fn crop_horizontal_window(
    page: &[u8],
    page_w: u32,
    page_h: u32,
    x_offset: u32,
    win_w: u32,
) -> CapturedFrame {
    let mut bgra = vec![0u8; (win_w * page_h * 4) as usize];
    for y in 0..page_h as usize {
        let src_start = (y * page_w as usize + x_offset as usize) * 4;
        let dst_start = y * win_w as usize * 4;
        bgra[dst_start..dst_start + win_w as usize * 4]
            .copy_from_slice(&page[src_start..src_start + win_w as usize * 4]);
    }
    CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, win_w, page_h),
        bgra,
    }
}

#[test]
fn stitches_horizontal_scrolling_frames_and_fixed_sidebars() {
    let page_w = 320u32;
    let h = 110u32;
    let win_w = 120u32;
    let page = make_synthetic_page(page_w, h);

    let f0 = crop_horizontal_window(&page, page_w, h, 0, win_w);
    let f1 = crop_horizontal_window(&page, page_w, h, 36, win_w);
    let f2 = crop_horizontal_window(&page, page_w, h, 78, win_w);

    let mut stitcher = ScrollStitcher::with_direction(&f0, StitchDirection::Horizontal);
    assert_eq!(stitcher.direction(), StitchDirection::Horizontal);
    assert_eq!(
        stitcher.add_frame(&f1),
        StitchUpdate::Appended {
            added_rows: 36,
            total_height: 156,
        }
    );
    assert_eq!(
        stitcher.add_frame(&f2),
        StitchUpdate::Appended {
            added_rows: 42,
            total_height: 198,
        }
    );

    let out = stitcher.snapshot();
    assert_eq!(out.width(), 198);
    assert_eq!(out.height(), h);
    assert_eq!(
        out.bgra,
        crop_horizontal_window(&page, page_w, h, 0, 198).bgra
    );
    assert_eq!(stitcher.total_width(), 198);
    assert_eq!(stitcher.total_height(), h);

    // 验证横向缩略图渲染无越界且填充非零可见像素
    let mut prev = vec![0u8; 80 * 44 * 4];
    stitcher.render_preview_into(&mut prev, 80, 0, 0, 80, 44, 0, 198);
    assert!(prev.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    // 额外验证固定左侧栏与固定右侧栏不产生重影
    let make_fixed = |scroll_x: u32| {
        let mut f = crop_horizontal_window(&page, page_w, h, scroll_x, win_w);
        for y in 0..h as usize {
            for x in 0..14 {
                let p = (y * win_w as usize + x) * 4;
                f.bgra[p..p + 4].copy_from_slice(&[50, 50, 50, 255]);
            }
            for x in (win_w as usize - 14)..win_w as usize {
                let p = (y * win_w as usize + x) * 4;
                f.bgra[p..p + 4].copy_from_slice(&[215, 215, 215, 255]);
            }
        }
        f
    };
    let mut fixed_stitcher =
        ScrollStitcher::with_direction(&make_fixed(0), StitchDirection::Horizontal);
    assert_eq!(
        fixed_stitcher.add_frame(&make_fixed(28)),
        StitchUpdate::Appended {
            added_rows: 28,
            total_height: 148,
        }
    );
    assert_eq!(fixed_stitcher.total_width(), 148);
}
