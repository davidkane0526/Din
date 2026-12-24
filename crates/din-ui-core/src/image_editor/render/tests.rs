use super::super::state::{EditorTool, ImageEditorDoc, StripOrientation};
use super::cache::CompositeCache;
use super::layout::EditorLayout;
use super::viewport::blit_viewport_image;
use super::{rasterize_editor_pixels, RenderScope};
use crate::canvas::ToolKind;
use crate::surface::Surface;
use din_core::CapturedFrame;
use din_core::{PhysicalPoint, PhysicalRect};

fn make_gradient_frame(w: u32, h: u32) -> CapturedFrame {
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let off = ((y * w + x) * 4) as usize;
            bgra[off] = (x * 255 / w.max(1)) as u8;
            bgra[off + 1] = (y * 255 / h.max(1)) as u8;
            bgra[off + 2] = 0x80;
            bgra[off + 3] = 255;
        }
    }
    CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, w, h),
        bgra,
    }
}

#[test]
fn blit_viewport_image_preserves_aspect_ratio_and_alignment_at_all_zooms() {
    // 源图大于视口，专门验证 100%、150%、250% 放大超过画布尺寸时不发生裁切偏移或拉伸变形
    let frame = make_gradient_frame(400, 300);
    let canvas_rc = PhysicalRect::new(10, 10, 180, 140);

    for with_annotation in [false, true] {
        let mut doc = ImageEditorDoc::new(frame.clone());
        if with_annotation {
            // 在左上角 (2, 2) 放置一个不影响中心采样点的小标注，覆盖带标注与无标注双缓存路径
            doc.select_tool(Some(EditorTool::Annotate(ToolKind::Step)));
            doc.canvas.begin_draw(PhysicalPoint::new(2, 2));
        }
        let mut cache = CompositeCache::default();

        for zoom in [0.5f32, 1.0, 1.5, 1.76, 2.5] {
            doc.viewport.zoom = zoom;
            doc.viewport.pan_x = -25.0;
            doc.viewport.pan_y = 18.0;

            let mut buf = vec![0u8; 200 * 160 * 4];
            let mut surface = Surface::new(200, 160, &mut buf);
            let (sx, sy, sw, sh) =
                doc.viewport
                    .image_screen_rect(canvas_rc, doc.width(), doc.height());
            blit_viewport_image(&mut surface, &doc, &mut cache, canvas_rc, sx, sy, sw, sh);

            // 校验视口内多个采样点精确对应原图 (x, y) 渐变值（右侧与底侧绝不被错误钳制）
            for &(px, py) in &[(40i32, 40i32), (100, 80), (165, 130)] {
                let fx = (px as f32 + 0.5 - sx) / zoom;
                let fy = (py as f32 + 0.5 - sy) / zoom;
                if fx < 30.0 || fy < 30.0 || fx >= 398.0 || fy >= 298.0 {
                    continue;
                }
                let exp_b = (fx * 255.0 / 400.0).round() as i32;
                let exp_g = (fy * 255.0 / 300.0).round() as i32;
                let off = (py as usize * 200 + px as usize) * 4;
                let got_b = buf[off] as i32;
                let got_g = buf[off + 1] as i32;
                assert!(
                        (got_b - exp_b).abs() <= 3 && (got_g - exp_g).abs() <= 3,
                        "mismatch at zoom={zoom} ann={with_annotation} pt=({px},{py}): got=({got_b},{got_g}) exp=({exp_b},{exp_g})"
                    );
            }
        }
    }
}

#[test]
fn viewport_scroll_cache_matches_fresh_resample_after_panning() {
    let frame = make_gradient_frame(420, 680);
    let canvas_rc = PhysicalRect::new(14, 42, 220, 180);
    let steps: &[(f32, f32)] = &[
        (0.0, 0.0),
        (11.0, 7.0),
        (-8.0, 20.0),
        (-3.0, -3.0),
        (-17.0, -12.0),
        (23.0, -12.0),
        (23.0, -47.0),
        (180.0, 150.0),
        (-160.0, -140.0),
    ];

    for with_annotation in [false, true] {
        let mut doc = ImageEditorDoc::new(frame.clone());
        if with_annotation {
            doc.select_tool(Some(EditorTool::Annotate(ToolKind::Step)));
            doc.canvas.begin_draw(PhysicalPoint::new(120, 160));
            doc.select_tool(None);
        }
        let mut cached = CompositeCache::default();

        for zoom in [0.35f32, 0.72, 1.0, 1.45, 2.5] {
            doc.viewport.zoom = zoom;
            for &(px, py) in steps {
                doc.viewport.pan_x = px;
                doc.viewport.pan_y = py;

                let (sx, sy, sw, sh) =
                    doc.viewport
                        .image_screen_rect(canvas_rc, doc.width(), doc.height());
                let mut got = vec![0xCCu8; 260 * 240 * 4];
                {
                    let mut surf = Surface::new(260, 240, &mut got);
                    blit_viewport_image(&mut surf, &doc, &mut cached, canvas_rc, sx, sy, sw, sh);
                }

                let mut fresh = CompositeCache::default();
                let mut expected = vec![0xCCu8; 260 * 240 * 4];
                {
                    let mut surf = Surface::new(260, 240, &mut expected);
                    blit_viewport_image(&mut surf, &doc, &mut fresh, canvas_rc, sx, sy, sw, sh);
                }

                assert_eq!(
                    got, expected,
                    "scroll cache mismatch at zoom={zoom} ann={with_annotation} pan=({px},{py})"
                );
            }
        }
    }
}

#[test]
fn canvas_only_repaint_matches_full_repaint_byte_for_byte() {
    let w = 480i32;
    let h = 360i32;
    let frame = make_gradient_frame(640, 1200);
    let mut doc = ImageEditorDoc::new(frame);
    let mut layout = EditorLayout::compute(w, h, 1.0, &doc);
    doc.viewport
        .fit_to_canvas(doc.width(), doc.height(), layout.canvas_rect, 1.0);
    doc.viewport.zoom = 0.65;
    layout = EditorLayout::compute(w, h, 1.0, &doc);

    let mut inc_cache = CompositeCache::default();
    let mut inc_buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut texts = Vec::new();
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut inc_buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut inc_cache,
            true,
            None,
            RenderScope::Full,
            &mut texts,
        );
    }

    // 模拟连续拖拽平移与条带裁切交互，均仅执行 CanvasOnly 增量重绘
    for &(dx, dy) in &[(15.0f32, -24.0f32), (-32.0, 18.0), (9.0, 41.0)] {
        doc.viewport.pan_x += dx;
        doc.viewport.pan_y += dy;
        texts.clear();
        let mut surf = Surface::new(w as usize, h as usize, &mut inc_buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut inc_cache,
            true,
            None,
            RenderScope::CanvasOnly,
            &mut texts,
        );
        assert!(
            texts.is_empty(),
            "panning without overlays should emit zero text runs"
        );
    }

    // 对比同一终态下的全量重绘结果，确保零残留与零边框叠加变深
    let mut ref_cache = CompositeCache::default();
    let mut ref_buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut ref_texts = Vec::new();
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut ref_buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut ref_cache,
            true,
            None,
            RenderScope::Full,
            &mut ref_texts,
        );
    }
    assert_eq!(inc_buf, ref_buf);

    // 额外验证：开启条带裁切（含悬浮样式条与移动中的「裁剪」胶囊）后增量重绘仍与全量重绘逐字节一致
    doc.select_tool(Some(EditorTool::StripCut));
    doc.strip = Some(crate::image_editor::state::StripSelection {
        orientation: StripOrientation::Horizontal,
        start: 100,
        end: 260,
    });
    layout = EditorLayout::compute(w, h, 1.0, &doc);
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut inc_buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut inc_cache,
            true,
            None,
            RenderScope::Full,
            &mut texts,
        );
    }
    doc.strip = Some(crate::image_editor::state::StripSelection {
        orientation: StripOrientation::Horizontal,
        start: 600,
        end: 1120,
    });
    layout.sync_cut_confirm_button(&doc);
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut inc_buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut inc_cache,
            true,
            None,
            RenderScope::CanvasOnly,
            &mut texts,
        );
    }
    let mut ref_cache2 = CompositeCache::default();
    let mut ref_buf2 = vec![0u8; (w as usize) * (h as usize) * 4];
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut ref_buf2);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut ref_cache2,
            true,
            None,
            RenderScope::Full,
            &mut ref_texts,
        );
    }
    assert_eq!(inc_buf, ref_buf2);
}

#[test]
fn titlebar_renders_din_app_icon() {
    let w = 480i32;
    let h = 360i32;
    let doc = ImageEditorDoc::new(make_gradient_frame(200, 200));
    let layout = EditorLayout::compute(w, h, 1.0, &doc);
    let mut cache = CompositeCache::default();
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut texts = Vec::new();
    {
        let mut surf = Surface::new(w as usize, h as usize, &mut buf);
        rasterize_editor_pixels(
            &mut surf,
            &layout,
            &doc,
            &mut cache,
            true,
            None,
            RenderScope::Full,
            &mut texts,
        );
    }

    // 检查标题栏左上角图标区（x: 14..36, y: 10..32）出现 Din 深海蓝黑底（#0B1730）与白色图钉像素，而非旧版橙色图标
    let mut navy_pixels = 0usize;
    let mut pin_pixels = 0usize;
    let mut legacy_orange_pixels = 0usize;
    for py in 10..32 {
        for px in 14..36 {
            let off = (py * w as usize + px) * 4;
            let b = buf[off];
            let g = buf[off + 1];
            let r = buf[off + 2];
            if r < 70 && g < 80 && b < 100 {
                navy_pixels += 1;
            }
            if r > 220 && g > 220 && b > 220 {
                pin_pixels += 1;
            }
            if r > 200 && (60..170).contains(&g) && b < 90 {
                legacy_orange_pixels += 1;
            }
        }
    }
    assert!(
        navy_pixels >= 150,
        "expected Din navy dark base pixels in titlebar icon, got {navy_pixels}"
    );
    assert!(
        pin_pixels >= 10,
        "expected white pin pixels in titlebar icon, got {pin_pixels}"
    );
    assert_eq!(
        legacy_orange_pixels, 0,
        "titlebar icon should not contain legacy orange pixels"
    );
}
