use super::cache::{MonitorCache, MonitorRenderState};
use super::unmask::unmask_local_rounded_rect;
use super::{render_monitor, render_monitor_incremental};
use crate::canvas::{ShapeKind, StrokeMode, ToolKind};
use crate::session::{CaptureSession, StyleWidget, ToolbarAction};
use crate::surface::Surface;
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};
#[test]
fn incremental_render_matches_full_render_pixel_for_pixel() {
    use din_core::{SnapElement, SnapWindow};
    let bounds = PhysicalRect::new(0, 0, 1280, 800);
    let mut pixels = vec![0u8; 1280 * 800 * 4];
    for y in 0..800usize {
        for x in 0..1280usize {
            let off = (y * 1280 + x) * 4;
            pixels[off] = (x % 251) as u8;
            pixels[off + 1] = (y % 241) as u8;
            pixels[off + 2] = ((x + y) % 233) as u8;
            pixels[off + 3] = 255;
        }
    }
    let frame = CapturedFrame::new(bounds, pixels).unwrap();
    let monitor = MonitorInfo {
        id: 0,
        name: "Test".into(),
        bounds,
        dpi: 120,
        is_primary: true,
    };
    let mut session = CaptureSession::new(
        frame,
        vec![monitor.clone()],
        vec![SnapWindow {
            hwnd: 1,
            bounds: PhysicalRect::new(120, 80, 900, 620),
            elements: vec![
                SnapElement {
                    rect: PhysicalRect::new(140, 100, 320, 400),
                    parent: None,
                },
                SnapElement {
                    rect: PhysicalRect::new(500, 120, 460, 460),
                    parent: None,
                },
            ],
            is_popup: false,
        }],
        PhysicalPoint::new(600, 300),
    );
    let cache = MonitorCache::build(&session.snapshot, &monitor);
    let mut inc_buf = vec![0u8; 1280 * 800 * 4];
    let mut ref_buf = vec![0u8; 1280 * 800 * 4];
    let mut state = MonitorRenderState::default();

    let assert_step = |step: &str,
                       session: &CaptureSession,
                       inc_buf: &mut [u8],
                       ref_buf: &mut [u8],
                       state: &mut MonitorRenderState| {
        let prev_snapshot = inc_buf.to_vec();
        let out = render_monitor_incremental(session, &monitor, &cache, inc_buf, state);
        let _ = render_monitor(session, &monitor, &cache, ref_buf);
        assert_eq!(inc_buf, ref_buf, "pixel mismatch at step: {step}");

        // 验证每一颗实际发生变化的像素均落入返回的 dirty_rects 中，保证局部 BitBlt 无残影。
        for y in 0..800i32 {
            let row = y as usize * 1280 * 4;
            if inc_buf[row..row + 1280 * 4] == prev_snapshot[row..row + 1280 * 4] {
                continue;
            }
            for x in 0..1280i32 {
                let off = row + x as usize * 4;
                if inc_buf[off..off + 4] != prev_snapshot[off..off + 4] {
                    let pt = PhysicalPoint::new(x, y);
                    assert!(
                        out.dirty_rects.iter().any(|r| r.contains(pt)),
                        "changed pixel ({x}, {y}) missing from dirty_rects at step: {step}"
                    );
                }
            }
        }
    };

    // 1. 首帧 + 悬停在吸附区域间切换 + 触发快捷键卡避让
    assert_step("initial", &session, &mut inc_buf, &mut ref_buf, &mut state);
    session.on_mouse_move(PhysicalPoint::new(620, 310));
    assert_step(
        "hover-same-snap",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_mouse_move(PhysicalPoint::new(200, 200));
    assert_step(
        "hover-other-snap",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_mouse_move(PhysicalPoint::new(80, 740));
    assert_step(
        "guide-dodge-up",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.toggle_snap_mode();
    assert_step(
        "toggle-snap-mode",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 2. 拖拽创建选区（扩张 & 收缩）
    session.on_left_down(PhysicalPoint::new(300, 200));
    assert_step(
        "drag-down",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    for &(x, y) in &[(420, 310), (760, 520), (650, 440), (920, 580)] {
        session.on_mouse_move(PhysicalPoint::new(x, y));
        assert_step(
            "drag-create",
            &session,
            &mut inc_buf,
            &mut ref_buf,
            &mut state,
        );
    }
    session.on_left_up(PhysicalPoint::new(920, 580));
    assert_step(
        "drag-up-toolbar",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 3. 选区后悬停空白与工具栏按钮（触发气泡出现、切换、消失）
    session.on_mouse_move(PhysicalPoint::new(500, 350));
    assert_step(
        "idle-inside-sel",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let toolbar = session.toolbar_layout().expect("toolbar should exist");
    for btn in [toolbar.buttons[0], toolbar.buttons[12], toolbar.buttons[15]] {
        session.on_mouse_move(PhysicalPoint::new(
            btn.rect.x + btn.rect.width as i32 / 2,
            btn.rect.y + btn.rect.height as i32 / 2,
        ));
        assert_step(
            "toolbar-hover",
            &session,
            &mut inc_buf,
            &mut ref_buf,
            &mut state,
        );
    }
    session.on_mouse_move(PhysicalPoint::new(100, 100));
    assert_step(
        "toolbar-leave",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 4. 移动选区与缩放选区
    session.on_left_down(PhysicalPoint::new(500, 350));
    session.on_mouse_move(PhysicalPoint::new(540, 380));
    assert_step(
        "move-selection",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_up(PhysicalPoint::new(540, 380));
    assert_step(
        "move-selection-up",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5. 激活形状工具（二级样式条 + 滑块弹层 + 活动图形控点 + 标注层）
    let _ = session.trigger_toolbar(ToolbarAction::Tool(ToolKind::Shape));
    session.canvas.set_shape_kind(ShapeKind::Rect);
    assert_step(
        "activate-shape",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_down(PhysicalPoint::new(400, 280));
    session.on_mouse_move(PhysicalPoint::new(620, 420));
    assert_step(
        "draw-shape-draft",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_up(PhysicalPoint::new(620, 420));
    assert_step(
        "draw-shape-commit",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    let style_bar = session.style_bar_layout().expect("style bar should exist");
    let corner_btn = style_bar
        .items
        .iter()
        .find(|it| it.widget == StyleWidget::CornerRadiusBtn)
        .unwrap();
    session.on_mouse_move(PhysicalPoint::new(
        corner_btn.rect.x + corner_btn.rect.width as i32 / 2,
        corner_btn.rect.y + corner_btn.rect.height as i32 / 2,
    ));
    assert_step(
        "style-slider-popover",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.5 箭头/折线组合下拉菜单 + 折线实时绘制与顶点控点增量渲染校验
    let _ = session.trigger_toolbar(ToolbarAction::ToggleArrowMenu);
    assert_step(
        "arrow-polyline-dropdown-open",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let _ = session.trigger_toolbar(ToolbarAction::SelectArrowGroupTool(ToolKind::Polyline));
    assert_step(
        "activate-polyline",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_down(PhysicalPoint::new(410, 300));
    session.on_left_up(PhysicalPoint::new(410, 300));
    session.on_mouse_move(PhysicalPoint::new(560, 390));
    assert_step(
        "polyline-draft-preview",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_down(PhysicalPoint::new(560, 390));
    session.on_left_up(PhysicalPoint::new(560, 390));
    let _ = session.on_double_click(PhysicalPoint::new(560, 390));
    assert_step(
        "polyline-committed-handles",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.6 文本/水印下拉菜单 + 倾斜平铺水印与样式条增量渲染校验
    let _ = session.trigger_toolbar(ToolbarAction::ToggleTextMenu);
    assert_step(
        "text-watermark-dropdown-open",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let _ = session.trigger_toolbar(ToolbarAction::SelectTextGroupTool(ToolKind::Watermark));
    assert_step(
        "activate-watermark-tiled",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.7 标注调色板浮窗弹出、拖拽 SV、展开格式菜单与确认关闭的增量渲染校验
    session.open_color_picker(Some(0), PhysicalRect::new(420, 520, 30, 30));
    assert_step(
        "color-picker-open",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let sv_center = {
        let l = session.color_picker.as_ref().unwrap().layout();
        PhysicalPoint::new(
            l.sv_rect.x + l.sv_rect.width as i32 * 3 / 4,
            l.sv_rect.y + l.sv_rect.height as i32 / 3,
        )
    };
    let _ = session.color_picker_left_down(sv_center);
    session.on_left_up(sv_center);
    if let Some(p) = session.color_picker.as_mut() {
        p.format_menu_open = true;
    }
    assert_step(
        "color-picker-sv-and-format-menu",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.confirm_color_picker();
    assert_step(
        "color-picker-confirmed-closed",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.8 工具栏二维码图标出现、点击展开悬浮菜单、切换与复制反馈及收起增量渲染校验
    session.set_qr_results(vec![
        din_core::QrDetection {
            text: "https://github.com/davidkane0526/Din".into(),
            is_url: true,
        },
        din_core::QrDetection {
            text: "Din 二维码纯文本内容".into(),
            is_url: false,
        },
    ]);
    assert_step(
        "qr-toolbar-icon-shown",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let _ = session.trigger_toolbar(ToolbarAction::QrCode);
    assert_step(
        "qr-toolbar-menu-open",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.step_qr(1);
    session.qr_copied = true;
    assert_step(
        "qr-toolbar-menu-next-copied",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.clear_qr();
    assert_step(
        "qr-toolbar-icon-cleared",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.9 马赛克框选拖拽实时虚线框线与二次调整控点增量渲染校验
    let _ = session.trigger_toolbar(ToolbarAction::Tool(ToolKind::Mosaic));
    session.canvas.mosaic_mode = StrokeMode::Rect;
    session.on_left_down(PhysicalPoint::new(380, 260));
    session.on_mouse_move(PhysicalPoint::new(520, 340));
    assert_step(
        "mosaic-rect-draft-outline",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_up(PhysicalPoint::new(520, 340));
    assert!(session.canvas.active_mosaic_rect().is_some());
    assert_step(
        "mosaic-rect-active-handles",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.10 箭头绘制、中点拖拽弯曲与句柄增量渲染校验
    let _ = session.trigger_toolbar(ToolbarAction::SelectArrowGroupTool(ToolKind::Arrow));
    session.on_left_down(PhysicalPoint::new(380, 420));
    session.on_mouse_move(PhysicalPoint::new(600, 420));
    session.on_left_up(PhysicalPoint::new(600, 420));
    assert!(session.canvas.active_arrow().is_some());
    assert_step(
        "arrow-straight-handles",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_down(PhysicalPoint::new(490, 420));
    session.on_mouse_move(PhysicalPoint::new(490, 350));
    assert_step(
        "arrow-bent-curve-dragging",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_left_up(PhysicalPoint::new(490, 350));
    assert!(session.canvas.active_arrow().unwrap().2.is_some());
    assert_step(
        "arrow-bent-curve-committed",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 5.11 点击选区左上角尺寸徽标弹出位置与宽高编辑器并确认更新选区
    let badge_rect = {
        let sel = session.selection.unwrap();
        let scale = monitor.scale_factor().clamp(1.0, 3.0);
        let local = crate::session::compute_region_pill_local_rect(
            sel,
            monitor.bounds,
            scale,
            &session.region_label(sel),
        )
        .expect("size badge should exist");
        PhysicalRect::new(
            monitor.bounds.x + local.x,
            monitor.bounds.y + local.y,
            local.width,
            local.height,
        )
    };
    session.open_size_editor(badge_rect);
    assert_step(
        "size-editor-open",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    if let Some(ed) = session.size_editor.as_mut() {
        let _ = ed.push_char('3');
        let _ = ed.push_char('6');
        let _ = ed.push_char('0');
        ed.cycle_focus(false);
    }
    assert_step(
        "size-editor-typed",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    assert!(session.confirm_size_editor());
    assert_step(
        "size-editor-confirmed",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );

    // 6. 像素标尺开关 + 取消选区
    session.toggle_ruler();
    assert_step(
        "ruler-on-with-sel",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    let _ = session.on_right_click();
    assert_step(
        "cancel-to-hover-with-ruler",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.on_mouse_move(PhysicalPoint::new(450, 260));
    assert_step(
        "ruler-crosshair-move",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
    session.toggle_ruler();
    assert_step(
        "ruler-off",
        &session,
        &mut inc_buf,
        &mut ref_buf,
        &mut state,
    );
}

/// 面板轮廓的抗锯齿像素底下必须仍是压暗后的画面，否则圆角会露出一圈浅色。
#[test]
fn veil_opening_stays_inside_panel_edge() {
    let (w, h) = (80usize, 60usize);
    let orig = vec![255u8; w * h * 4];
    let mut veiled = vec![100u8; w * h * 4];
    let rect = PhysicalRect::new(10, 10, 60, 40);
    let radius = 12.0;
    let mut surface = Surface::new(w, h, &mut veiled).with_unmasked_backdrop(&orig, w, 0, 0, None);
    unmask_local_rounded_rect(&mut surface, rect, radius, None);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5 - 40.0).abs() - (30.0 - radius);
            let dy = (y as f32 + 0.5 - 30.0).abs() - (20.0 - radius);
            if crate::surface::sd_rounded_box(dx, dy, radius) > -0.5 {
                assert_eq!(veiled[(y * w + x) * 4], 100, "({x},{y}) 露出了原图");
            }
        }
    }
    assert_eq!(veiled[(30 * w + 40) * 4], 255);
}
