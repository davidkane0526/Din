use super::layout::compute_region_pill_local_rect;
use super::types::{
    CaptureOutcome, DragMode, PolylineHit, ResizeHandle, ShapeHit, SizeEditorClickResult,
    StyleAction, StyleWidget, ToolbarAction, ToolbarMenu,
};
use super::CaptureSession;
use crate::canvas::{ShapeKind, StrokeMode, ToolKind};
use din_core::SnapElement;
use din_core::SnapWindow;
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect, Rgba};

fn test_session() -> CaptureSession {
    let bounds = PhysicalRect::new(0, 0, 1920, 1080);
    let frame = CapturedFrame::new(bounds, vec![0x80; 1920 * 1080 * 4]).unwrap();
    let monitor = MonitorInfo {
        id: 0,
        name: "DISPLAY1".into(),
        bounds,
        dpi: 96,
        is_primary: true,
    };
    CaptureSession::new(
        frame,
        vec![monitor],
        vec![SnapWindow {
            hwnd: 1,
            bounds: PhysicalRect::new(200, 200, 600, 400),
            elements: vec![
                SnapElement {
                    rect: PhysicalRect::new(200, 200, 180, 400),
                    parent: None,
                },
                SnapElement {
                    rect: PhysicalRect::new(380, 200, 420, 400),
                    parent: None,
                },
            ],
            is_popup: false,
        }],
        PhysicalPoint::new(100, 100),
    )
}

#[test]
fn click_snaps_smallest_ui_element() {
    let mut s = test_session();
    s.on_mouse_move(PhysicalPoint::new(250, 300));
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(200, 200, 180, 400)));

    s.on_mouse_move(PhysicalPoint::new(500, 300));
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(380, 200, 420, 400)));

    s.on_left_down(PhysicalPoint::new(500, 300));
    s.on_left_up(PhysicalPoint::new(500, 300));
    assert_eq!(s.selection, Some(PhysicalRect::new(380, 200, 420, 400)));
    assert_eq!(s.hovered_snap, None);
}

#[test]
fn create_move_and_resize_selection() {
    let mut s = test_session();

    s.on_left_down(PhysicalPoint::new(100, 100));
    s.on_mouse_move(PhysicalPoint::new(300, 250));
    s.on_left_up(PhysicalPoint::new(300, 250));
    assert_eq!(s.selection, Some(PhysicalRect::new(100, 100, 200, 150)));

    s.on_left_down(PhysicalPoint::new(150, 150));
    s.on_mouse_move(PhysicalPoint::new(200, 170));
    s.on_left_up(PhysicalPoint::new(200, 170));
    assert_eq!(s.selection, Some(PhysicalRect::new(150, 120, 200, 150)));

    s.on_left_down(PhysicalPoint::new(350, 270));
    s.on_mouse_move(PhysicalPoint::new(400, 300));
    s.on_left_up(PhysicalPoint::new(400, 300));
    assert_eq!(s.selection, Some(PhysicalRect::new(150, 120, 250, 180)));
}

#[test]
fn right_click_clears_first_then_cancels() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(10, 10, 100, 100));

    assert_eq!(s.on_right_click(), None);
    assert_eq!(s.selection, None);
    assert_eq!(s.on_right_click(), Some(CaptureOutcome::Cancelled));
}

#[test]
fn wheel_cycles_snap_hierarchy_and_tab_toggles_window_mode() {
    let mut s = test_session();
    s.on_mouse_move(PhysicalPoint::new(250, 300));
    // 默认先吸附最小子元素
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(200, 200, 180, 400)));

    // 向上滚动切换到上层整窗
    assert!(s.cycle_snap_level(1));
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(200, 200, 600, 400)));

    // 向下滚动回到子元素
    assert!(s.cycle_snap_level(-1));
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(200, 200, 180, 400)));

    // Tab 切换仅窗口检测模式
    assert!(s.toggle_snap_mode());
    assert!(s.snap_window_only);
    assert_eq!(s.hovered_snap, Some(PhysicalRect::new(200, 200, 600, 400)));
}

#[test]
fn drag_on_canvas_corner_handle_and_wheel_adjust_radius() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(100, 100, 800, 600));
    s.canvas.toggle_tool(ToolKind::Shape);
    s.canvas.set_shape_kind(ShapeKind::Rect);

    // 画一个 300x160 矩形
    s.on_left_down(PhysicalPoint::new(200, 200));
    s.on_mouse_move(PhysicalPoint::new(500, 360));
    s.on_left_up(PhysicalPoint::new(500, 360));

    let handle = s.active_shape_corner_handle().expect("corner handle");
    assert_eq!(s.hit_active_shape(handle), Some(ShapeHit::CornerRadius));

    // 拖拽圆角控点向左 60px，应同步更新矩形圆角
    s.on_left_down(handle);
    assert_eq!(s.drag, DragMode::AdjustingCornerRadius);
    s.on_mouse_move(PhysicalPoint::new(500 - 60, handle.y));
    s.on_left_up(PhysicalPoint::new(500 - 60, handle.y));
    assert_eq!(s.canvas.shape_corner_radius, 60);

    // 悬停圆角按钮时滚轮应调整圆角而非线宽
    s.hovered_style = Some(StyleWidget::CornerRadiusBtn);
    assert!(s.handle_wheel(1));
    assert!(s.canvas.shape_corner_radius > 60);
}

#[test]
fn restore_and_repeat_last_selection_clamps_to_desktop() {
    let mut s = test_session();
    assert_eq!(s.restore_last_selection(), None);

    // 超出屏幕右边界的历史选区应自动裁剪到桌面范围内
    s.apply_preferences(true, false, Some(PhysicalRect::new(1700, 100, 400, 300)));
    let restored = s.restore_last_selection().unwrap();
    assert_eq!(restored, PhysicalRect::new(1700, 100, 220, 300));
    assert_eq!(s.selection, Some(restored));
    assert_eq!(s.hovered_snap, None);

    assert_eq!(
        s.repeat_last_selection(),
        Some(CaptureOutcome::CopyImage(restored))
    );
}

#[test]
fn pixpin_polyline_dropdown_draw_edit_and_commit() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(100, 100, 800, 600));

    // 1. 点击箭头槽位右侧下拉三角展开菜单，并选择「折线」
    let bar = s.toolbar_layout().expect("toolbar");
    let chev_center = PhysicalPoint::new(
        bar.arrow_chevron_rect.x + bar.arrow_chevron_rect.width as i32 / 2,
        bar.arrow_chevron_rect.y + bar.arrow_chevron_rect.height as i32 / 2,
    );
    assert_eq!(
        s.hit_toolbar(chev_center),
        Some(ToolbarAction::ToggleArrowMenu)
    );
    let _ = s.trigger_toolbar(ToolbarAction::ToggleArrowMenu);
    assert_eq!(s.toolbar_menu, ToolbarMenu::ArrowGroup);

    let menu = s.toolbar_menu_layout().expect("dropdown menu");
    let poly_rect = menu.items[1].3;
    let poly_pt = PhysicalPoint::new(
        poly_rect.x + poly_rect.width as i32 / 2,
        poly_rect.y + poly_rect.height as i32 / 2,
    );
    assert_eq!(
        s.hit_toolbar(poly_pt),
        Some(ToolbarAction::SelectArrowGroupTool(ToolKind::Polyline))
    );
    let _ = s.trigger_toolbar(ToolbarAction::SelectArrowGroupTool(ToolKind::Polyline));
    assert_eq!(s.toolbar_menu, ToolbarMenu::None);
    assert_eq!(s.arrow_group_tool, ToolKind::Polyline);
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Polyline));

    // 2. 连续点击 3 个顶点画折线（含 Shift 45° 吸附与双击提交）
    for pt in [
        PhysicalPoint::new(200, 200),
        PhysicalPoint::new(360, 280),
        PhysicalPoint::new(500, 210),
    ] {
        s.on_left_down(pt);
        s.on_left_up(pt);
    }
    assert!(s.canvas.is_drawing_polyline());
    assert_eq!(s.canvas.polyline_draft.as_ref().unwrap().points.len(), 3);

    // 撤回最后一个折点再补一个正交吸附点
    assert!(s.canvas.pop_polyline_vertex());
    assert_eq!(s.canvas.polyline_draft.as_ref().unwrap().points.len(), 2);
    s.shift_down = true;
    s.on_left_down(PhysicalPoint::new(480, 290));
    s.on_left_up(PhysicalPoint::new(480, 290));
    s.shift_down = false;

    // 双击提交折线，不触发复制截图
    assert_eq!(s.on_double_click(PhysicalPoint::new(480, 280)), None);
    assert!(!s.canvas.is_drawing_polyline());
    let active = s.canvas.active_polyline().expect("committed polyline");
    assert_eq!(active.len(), 3);
    assert_eq!(active[2].y, 280); // Shift 水平吸附

    // 3. 拖拽第 2 个顶点微调位置，并支持滚轮调整粗细
    let v1 = active[1];
    assert_eq!(s.hit_active_polyline(v1), Some(PolylineHit::Vertex(1)));
    s.on_left_down(v1);
    s.on_mouse_move(PhysicalPoint::new(390, 320));
    s.on_left_up(PhysicalPoint::new(390, 320));
    assert_eq!(
        s.canvas.active_polyline().unwrap()[1],
        PhysicalPoint::new(390, 320)
    );
    assert!(s.handle_wheel(1));

    // 4. 按压并直接拖动一段后松开：直接提交为单段折线，不再停留在连续折线模式
    s.on_left_down(PhysicalPoint::new(220, 420));
    s.on_mouse_move(PhysicalPoint::new(420, 460));
    s.on_left_up(PhysicalPoint::new(420, 460));
    assert!(!s.canvas.is_drawing_polyline());
    let dragged = s.canvas.active_polyline().expect("dragged single segment");
    assert_eq!(dragged.len(), 2);
    assert_eq!(dragged[0], PhysicalPoint::new(220, 420));
    assert_eq!(dragged[1], PhysicalPoint::new(420, 460));

    // 5. 点击模式继续连续折线，右键结束并退出连续折线态
    s.on_left_down(PhysicalPoint::new(240, 500));
    s.on_left_up(PhysicalPoint::new(240, 500));
    assert!(s.canvas.is_drawing_polyline());
    s.on_left_down(PhysicalPoint::new(340, 520));
    s.on_left_up(PhysicalPoint::new(340, 520));
    assert!(s.canvas.is_drawing_polyline());
    assert_eq!(s.on_right_click(), None);
    assert!(!s.canvas.is_drawing_polyline());
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Polyline));
}

#[test]
fn pixpin_watermark_dropdown_edit_style_and_drag_offset() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(100, 100, 800, 600));

    // 1. 点击文本槽位右侧下拉三角展开菜单，并选择「水印」
    let bar = s.toolbar_layout().expect("toolbar");
    let chev_center = PhysicalPoint::new(
        bar.text_chevron_rect.x + bar.text_chevron_rect.width as i32 / 2,
        bar.text_chevron_rect.y + bar.text_chevron_rect.height as i32 / 2,
    );
    assert_eq!(
        s.hit_toolbar(chev_center),
        Some(ToolbarAction::ToggleTextMenu)
    );
    let _ = s.trigger_toolbar(ToolbarAction::ToggleTextMenu);
    assert_eq!(s.toolbar_menu, ToolbarMenu::TextGroup);

    let menu = s.toolbar_menu_layout().expect("text dropdown menu");
    let wm_rect = menu.items[1].3;
    let wm_pt = PhysicalPoint::new(
        wm_rect.x + wm_rect.width as i32 / 2,
        wm_rect.y + wm_rect.height as i32 / 2,
    );
    assert_eq!(
        s.hit_toolbar(wm_pt),
        Some(ToolbarAction::SelectTextGroupTool(ToolKind::Watermark))
    );
    let _ = s.trigger_toolbar(ToolbarAction::SelectTextGroupTool(ToolKind::Watermark));
    assert_eq!(s.toolbar_menu, ToolbarMenu::None);
    assert_eq!(s.text_group_tool, ToolKind::Watermark);
    assert_eq!(s.canvas.active_tool, Some(ToolKind::Watermark));
    assert!(s.canvas.has_renderables());

    // 2. 点击样式条文字框实时编辑水印文案、调整角度/不透明度/间距
    s.trigger_style_action(
        StyleAction::Widget(StyleWidget::WatermarkTextPill),
        PhysicalPoint::new(0, 0),
    );
    assert!(s.canvas.editing_watermark);
    assert!(s.canvas.push_text_char('!'));
    assert!(s.canvas.watermark_text.ends_with('!'));
    s.canvas.commit_text();
    assert!(!s.canvas.editing_watermark);

    s.trigger_style_action(
        StyleAction::Widget(StyleWidget::WatermarkAnglePill),
        PhysicalPoint::new(0, 0),
    );
    assert_eq!(s.canvas.watermark_angle, -45);

    s.hovered_style = Some(StyleWidget::WatermarkOpacityBtn);
    assert!(s.handle_wheel(1));
    assert!(s.canvas.watermark_opacity > 28);

    // 3. 在选区内拖拽平移水印平铺偏移，并验证可渲染到目标帧中
    s.on_left_down(PhysicalPoint::new(300, 300));
    s.on_mouse_move(PhysicalPoint::new(345, 325));
    s.on_left_up(PhysicalPoint::new(345, 325));
    assert_eq!(s.canvas.current_watermark_offset(), (45, 25));

    let mut frame = CapturedFrame::new(
        PhysicalRect::new(100, 100, 400, 300),
        vec![255u8; 400 * 300 * 4],
    )
    .unwrap();
    s.canvas.composite_onto_frame(&mut frame);
    let darkened = frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
        .count();
    assert!(
        darkened > 200,
        "watermark should render visible tiled pixels"
    );
}

#[test]
fn clicking_selected_swatch_opens_color_picker_cancel_confirm_and_eyedropper() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(100, 100, 500, 350));
    s.canvas.toggle_tool(ToolKind::Pen);

    let bar = s.style_bar_layout().expect("style bar for pen");
    let swatch1_rect = bar
        .items
        .iter()
        .find(|it| it.widget == StyleWidget::ColorSwatch(1))
        .expect("swatch 1")
        .rect;
    let swatch1_pt = PhysicalPoint::new(
        swatch1_rect.x + swatch1_rect.width as i32 / 2,
        swatch1_rect.y + swatch1_rect.height as i32 / 2,
    );

    let active_rect = bar
        .items
        .iter()
        .find(|it| it.widget == StyleWidget::ActiveSwatch)
        .expect("active swatch")
        .rect;
    let active_pt = PhysicalPoint::new(
        active_rect.x + active_rect.width as i32 / 2,
        active_rect.y + active_rect.height as i32 / 2,
    );

    // 1. 首次点击未选中色块切换颜色，不弹出调色板
    let orig_swatch1 = s.canvas.palette[1];
    s.trigger_style_action(StyleAction::Widget(StyleWidget::ColorSwatch(1)), swatch1_pt);
    assert_eq!(s.canvas.color, orig_swatch1);
    assert!(s.color_picker.is_none());
    assert!(!s.canvas.hidden_colors[1]);

    // 2. 再次点击已选中的色块，隐藏该颜色图层；再点一次恢复显示
    s.trigger_style_action(StyleAction::Widget(StyleWidget::ColorSwatch(1)), swatch1_pt);
    assert!(s.canvas.hidden_colors[1]);
    assert!(s.color_picker.is_none());
    s.trigger_style_action(StyleAction::Widget(StyleWidget::ColorSwatch(1)), swatch1_pt);
    assert!(!s.canvas.hidden_colors[1]);

    // 3. 点击当前色块（ActiveSwatch），弹出调色板并绑定对应槽位
    s.trigger_style_action(StyleAction::Widget(StyleWidget::ActiveSwatch), active_pt);
    assert!(s.color_picker.is_some());
    assert_eq!(s.color_picker.as_ref().unwrap().target_swatch, Some(1));

    // 4. 在调色板修改颜色后点击取消，恢复原始颜色
    {
        let picker = s.color_picker.as_mut().unwrap();
        assert!(picker.paste_text("#112233"));
    }
    s.sync_color_picker_preview();
    assert_eq!(s.canvas.color, Rgba::new(0x11, 0x22, 0x33, 0xFF));
    let cancel_rect = s.color_picker.as_ref().unwrap().layout().cancel_rect;
    let cancel_pt = PhysicalPoint::new(
        cancel_rect.x + cancel_rect.width as i32 / 2,
        cancel_rect.y + cancel_rect.height as i32 / 2,
    );
    let _ = s.color_picker_left_down(cancel_pt);
    assert!(s.color_picker.is_none());
    assert_eq!(s.canvas.color, orig_swatch1);
    assert_eq!(s.canvas.palette[1], orig_swatch1);

    // 5. 再次打开，使用吸管从画布采样并确认，应更新当前颜色及对应快捷色块并支持持久化导出
    s.trigger_style_action(StyleAction::Widget(StyleWidget::ActiveSwatch), active_pt);
    let eye_rect = s.color_picker.as_ref().unwrap().layout().eyedropper_rect;
    let eye_pt = PhysicalPoint::new(
        eye_rect.x + eye_rect.width as i32 / 2,
        eye_rect.y + eye_rect.height as i32 / 2,
    );
    let _ = s.color_picker_left_down(eye_pt);
    assert!(s.is_color_picker_eyedropper());
    assert!(s.show_magnifier());

    // 冻结快照中 (200, 200) 的颜色被吸管采样
    let expected_px = s
        .snapshot
        .pixel_at_global(PhysicalPoint::new(200, 200))
        .unwrap();
    let _ = s.color_picker_left_down(PhysicalPoint::new(200, 200));
    assert!(!s.is_color_picker_eyedropper());
    assert_eq!(
        s.canvas.color,
        Rgba::new(expected_px.r, expected_px.g, expected_px.b, 255)
    );

    // 调整透明度为 80% 并点击确认
    s.color_picker.as_mut().unwrap().set_alpha_percent(80);
    s.sync_color_picker_preview();
    let confirm_rect = s.color_picker.as_ref().unwrap().layout().confirm_rect;
    let confirm_pt = PhysicalPoint::new(
        confirm_rect.x + confirm_rect.width as i32 / 2,
        confirm_rect.y + confirm_rect.height as i32 / 2,
    );
    let _ = s.color_picker_left_down(confirm_pt);
    assert!(s.color_picker.is_none());
    let expected_final = Rgba::new(expected_px.r, expected_px.g, expected_px.b, 204);
    assert_eq!(s.canvas.color, expected_final);
    assert_eq!(s.canvas.palette[1], expected_final);

    // 验证导出偏好包含自定义色块
    let prefs = s.export_annotation_prefs();
    assert_eq!(prefs.palette[1], expected_final);
}

#[test]
fn qr_toolbar_icon_and_popover_menu_interaction() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(120, 100, 420, 300));
    assert!(s.toolbar_layout().unwrap().qr_button.is_none());
    assert!(s.qr_menu_layout().is_none());

    s.set_qr_results(vec![
        din_core::QrDetection {
            text: "https://example.com/qr".into(),
            is_url: true,
        },
        din_core::QrDetection {
            text: "纯文本二维码".into(),
            is_url: false,
        },
    ]);

    let center =
        |r: PhysicalRect| PhysicalPoint::new(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    let toolbar = s.toolbar_layout().expect("toolbar layout");
    let qr_btn = toolbar
        .qr_button
        .expect("qr icon should appear inside toolbar");
    assert_eq!(s.hit_toolbar(center(qr_btn)), Some(ToolbarAction::QrCode));

    // 点击二维码图标弹出悬浮卡片菜单
    assert!(s.trigger_toolbar(ToolbarAction::QrCode).is_none());
    assert_eq!(s.toolbar_menu, ToolbarMenu::Qr);
    let menu = s.qr_menu_layout().expect("qr popover menu");
    assert!(menu.rect.intersect(&toolbar.bar_rect).is_none());
    assert!(menu.open_rect.is_some());
    assert!(menu.prev_rect.is_some());
    assert!(menu.next_rect.is_some());
    assert!(s.point_in_toolbar_menu(center(menu.preview_box)));

    assert_eq!(
        s.hit_toolbar(center(menu.copy_rect)),
        Some(ToolbarAction::QrCopy)
    );
    assert_eq!(
        s.hit_toolbar(center(menu.open_rect.unwrap())),
        Some(ToolbarAction::QrOpenUrl)
    );
    assert_eq!(
        s.hit_toolbar(center(menu.next_rect.unwrap())),
        Some(ToolbarAction::QrNext)
    );

    // 切换到纯文本结果后不再显示「打开链接」项并重置已复制状态
    s.qr_copied = true;
    assert!(s.trigger_toolbar(ToolbarAction::QrNext).is_none());
    assert_eq!(s.qr_index, 1);
    assert!(!s.qr_copied);
    let menu2 = s.qr_menu_layout().expect("qr popover menu after step");
    assert!(menu2.open_rect.is_none());

    // 移动选区时清空旧二维码结果并收起菜单、隐藏工具栏图标
    s.nudge(4, 0);
    assert!(s.qr_results.is_empty());
    assert_eq!(s.toolbar_menu, ToolbarMenu::None);
    assert!(s.toolbar_layout().unwrap().qr_button.is_none());
}

#[test]
fn rect_mosaic_supports_drag_box_and_post_draw_reedit() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(100, 100, 500, 360));
    s.canvas.select_tool(ToolKind::Mosaic);
    s.canvas.mosaic_mode = StrokeMode::Rect;

    // 绘制第一个框选马赛克
    s.on_left_down(PhysicalPoint::new(140, 140));
    s.on_mouse_move(PhysicalPoint::new(240, 220));
    assert!(matches!(
        s.canvas.draft,
        Some(crate::canvas::Annotation::Mosaic {
            mode: StrokeMode::Rect,
            ..
        })
    ));
    s.on_left_up(PhysicalPoint::new(240, 220));
    assert_eq!(
        s.canvas.active_mosaic_rect(),
        Some(PhysicalRect::new(140, 140, 100, 80))
    );

    // 拖拽移动该框选马赛克
    s.on_left_down(PhysicalPoint::new(180, 180));
    s.on_mouse_move(PhysicalPoint::new(210, 200));
    s.on_left_up(PhysicalPoint::new(210, 200));
    assert_eq!(
        s.canvas.active_mosaic_rect(),
        Some(PhysicalRect::new(170, 160, 100, 80))
    );

    // 绘制第二个框选马赛克后再点选第一个，应重新激活第一个
    s.on_left_down(PhysicalPoint::new(340, 260));
    s.on_mouse_move(PhysicalPoint::new(460, 340));
    s.on_left_up(PhysicalPoint::new(460, 340));
    assert_eq!(
        s.canvas.active_mosaic_rect(),
        Some(PhysicalRect::new(340, 260, 120, 80))
    );

    s.on_left_down(PhysicalPoint::new(200, 190));
    s.on_left_up(PhysicalPoint::new(200, 190));
    assert_eq!(
        s.canvas.active_mosaic_rect(),
        Some(PhysicalRect::new(170, 160, 100, 80))
    );

    // 拖拽右下角控点缩放第一个框选马赛克
    let br = ResizeHandle::BottomRight.position_on(s.canvas.active_mosaic_rect().unwrap());
    s.on_left_down(br);
    s.on_mouse_move(PhysicalPoint::new(br.x + 30, br.y + 20));
    s.on_left_up(PhysicalPoint::new(br.x + 30, br.y + 20));
    assert_eq!(
        s.canvas.active_mosaic_rect(),
        Some(PhysicalRect::new(170, 160, 130, 100))
    );
}

#[test]
fn shapes_arrows_and_lines_support_post_draw_reedit_and_curve_bending() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(80, 80, 620, 420));

    // 1. 画两个形状后，再次点击第一个形状的边框可重新选中并缩放移动
    s.canvas.select_tool(ToolKind::Shape);
    s.canvas.set_shape_kind(ShapeKind::Rect);
    s.on_left_down(PhysicalPoint::new(120, 120));
    s.on_mouse_move(PhysicalPoint::new(280, 240));
    s.on_left_up(PhysicalPoint::new(280, 240));
    assert_eq!(
        s.canvas.active_shape().map(|(_, r, _)| r),
        Some(PhysicalRect::new(120, 120, 160, 120))
    );

    s.on_left_down(PhysicalPoint::new(360, 260));
    s.on_mouse_move(PhysicalPoint::new(540, 380));
    s.on_left_up(PhysicalPoint::new(540, 380));
    assert_eq!(
        s.canvas.active_shape().map(|(_, r, _)| r),
        Some(PhysicalRect::new(360, 260, 180, 120))
    );

    // 点击第一个形状顶边 -> 重新选中并拖拽平移 (+20, +10)
    s.on_left_down(PhysicalPoint::new(200, 120));
    s.on_mouse_move(PhysicalPoint::new(220, 130));
    s.on_left_up(PhysicalPoint::new(220, 130));
    assert_eq!(
        s.canvas.active_shape().map(|(_, r, _)| r),
        Some(PhysicalRect::new(140, 130, 160, 120))
    );

    // 2. 画箭头后拖拽中点弯曲为二次贝塞尔曲线，并支持端点微调与二次点选
    s.canvas.select_tool(ToolKind::Arrow);
    s.on_left_down(PhysicalPoint::new(150, 320));
    s.on_mouse_move(PhysicalPoint::new(350, 320));
    s.on_left_up(PhysicalPoint::new(350, 320));
    let (st, ed, ctrl) = s.canvas.active_arrow().expect("arrow should be active");
    assert_eq!(
        (st, ed, ctrl),
        (
            PhysicalPoint::new(150, 320),
            PhysicalPoint::new(350, 320),
            None
        )
    );

    // 拖拽箭头中点 (250, 320) 向上弯曲至 (250, 260)
    s.on_left_down(PhysicalPoint::new(250, 320));
    s.on_mouse_move(PhysicalPoint::new(250, 260));
    s.on_left_up(PhysicalPoint::new(250, 260));
    let (st, ed, ctrl) = s.canvas.active_arrow().unwrap();
    assert!(ctrl.is_some());
    assert_eq!(
        crate::canvas::quad_bezier_midpoint(st, ctrl, ed),
        PhysicalPoint::new(250, 260)
    );

    // 再画第二条箭头，然后点击第一条弯曲箭头的拱顶重新选中它
    s.on_left_down(PhysicalPoint::new(400, 150));
    s.on_mouse_move(PhysicalPoint::new(560, 180));
    s.on_left_up(PhysicalPoint::new(560, 180));
    assert_eq!(
        s.canvas.active_arrow().unwrap().0,
        PhysicalPoint::new(400, 150)
    );

    s.on_left_down(PhysicalPoint::new(250, 260));
    s.on_left_up(PhysicalPoint::new(250, 260));
    assert_eq!(
        s.canvas.active_arrow().unwrap().0,
        PhysicalPoint::new(150, 320)
    );

    // 把中点拖回弦中点附近，应自动吸附恢复为直线
    s.on_left_down(PhysicalPoint::new(250, 260));
    s.on_mouse_move(PhysicalPoint::new(252, 319));
    s.on_left_up(PhysicalPoint::new(252, 319));
    assert_eq!(s.canvas.active_arrow().unwrap().2, None);

    // 3. 直线/折线同样支持拖拽中点变为平滑曲线并正确光栅化到拱顶像素
    s.canvas.select_tool(ToolKind::Polyline);
    s.canvas.set_color(Rgba::new(255, 0, 0, 255));
    s.on_left_down(PhysicalPoint::new(160, 420));
    s.on_mouse_move(PhysicalPoint::new(360, 420));
    s.on_left_up(PhysicalPoint::new(360, 420));
    let (_, ctrls) = s
        .canvas
        .active_polyline_with_controls()
        .expect("line active");
    assert_eq!(ctrls, &[None]);

    s.on_left_down(PhysicalPoint::new(260, 420));
    s.on_mouse_move(PhysicalPoint::new(260, 360));
    s.on_left_up(PhysicalPoint::new(260, 360));
    let (pts, ctrls) = s.canvas.active_polyline_with_controls().unwrap();
    assert_eq!(
        crate::canvas::quad_bezier_midpoint(pts[0], ctrls[0], pts[1]),
        PhysicalPoint::new(260, 360)
    );

    let mut frame = CapturedFrame::new(
        PhysicalRect::new(80, 80, 620, 420),
        vec![255u8; 620 * 420 * 4],
    )
    .unwrap();
    s.canvas.composite_onto_frame(&mut frame);
    let apex_px = frame.pixel_at_global(PhysicalPoint::new(260, 360)).unwrap();
    assert!(
        apex_px.r > 200 && apex_px.g < 120,
        "curved polyline apex should render red pixels, got {apex_px:?}"
    );
}

#[test]
fn clicking_size_badge_opens_popover_and_updates_selection() {
    let mut s = test_session();
    s.selection = Some(PhysicalRect::new(160, 140, 320, 240));

    // 命中左上角尺寸徽标并打开编辑弹层
    let sel = s.selection.unwrap();
    let pill_local =
        compute_region_pill_local_rect(sel, s.monitors[0].bounds, 1.0, &s.region_label(sel))
            .expect("pill rect");
    let badge_pt = PhysicalPoint::new(
        s.monitors[0].bounds.x + pill_local.x + pill_local.width as i32 / 2,
        s.monitors[0].bounds.y + pill_local.y + pill_local.height as i32 / 2,
    );
    let hit_badge = s.hit_size_badge(badge_pt).expect("should hit size badge");
    s.open_size_editor(hit_badge);
    assert!(s.size_editor.is_some());
    assert!(!s.show_magnifier());

    // 编辑宽=500、高=280、X=200、Y=180 并点击「确定」
    {
        let ed = s.size_editor.as_mut().unwrap();
        for ch in ['5', '0', '0'] {
            assert!(ed.push_char(ch));
        }
        ed.cycle_focus(false);
        for ch in ['2', '8', '0'] {
            assert!(ed.push_char(ch));
        }
        ed.cycle_focus(false);
        for ch in ['2', '0', '0'] {
            assert!(ed.push_char(ch));
        }
        ed.cycle_focus(false);
        for ch in ['1', '8', '0'] {
            assert!(ed.push_char(ch));
        }
    }
    let confirm_rc = s.size_editor.as_ref().unwrap().layout().confirm_rect;
    let confirm_pt = PhysicalPoint::new(
        confirm_rc.x + confirm_rc.width as i32 / 2,
        confirm_rc.y + confirm_rc.height as i32 / 2,
    );
    assert_eq!(
        s.size_editor_left_down(confirm_pt),
        SizeEditorClickResult::Confirmed { changed: true }
    );
    assert!(s.size_editor.is_none());
    assert_eq!(s.selection, Some(PhysicalRect::new(200, 180, 500, 280)));

    // 再次打开后修改宽度并按 Esc 取消，应完整回滚至原始选区
    let badge2 = s
        .hit_size_badge(PhysicalPoint::new(210, 156))
        .expect("updated badge hit");
    s.open_size_editor(badge2);
    assert!(s.size_editor.is_some());
    s.size_editor.as_mut().unwrap().step_focused(40);
    s.sync_size_editor_preview();
    assert_eq!(s.selection, Some(PhysicalRect::new(200, 180, 540, 280)));
    s.cancel_size_editor();
    assert!(s.size_editor.is_none());
    assert_eq!(s.selection, Some(PhysicalRect::new(200, 180, 500, 280)));

    // 未作修改时点击外部关闭，不视为变更
    s.open_size_editor(badge2);
    assert_eq!(
        s.size_editor_left_down(PhysicalPoint::new(5, 5)),
        SizeEditorClickResult::Confirmed { changed: false }
    );
    assert!(s.size_editor.is_none());
    assert_eq!(s.selection, Some(PhysicalRect::new(200, 180, 500, 280)));
}

#[test]
fn quick_copy_mode_hides_toolbar_and_finishes_on_region_selection() {
    let mut s = test_session();
    s.quick_copy_mode = true;

    // 拖拽框选一段区域
    s.on_left_down(PhysicalPoint::new(100, 120));
    s.on_mouse_move(PhysicalPoint::new(420, 360));
    s.on_left_up(PhysicalPoint::new(420, 360));

    // 直拷模式下绝不展示主工具栏、样式条与尺寸编辑徽标
    assert!(s.toolbar_layout().is_none());
    assert!(s.style_bar_layout().is_none());
    assert!(s.hit_size_badge(PhysicalPoint::new(110, 96)).is_none());
    assert_eq!(
        s.finish_quick_copy_if_ready(),
        Some(CaptureOutcome::CopyImage(PhysicalRect::new(
            100, 120, 320, 240
        )))
    );
}
