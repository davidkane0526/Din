//! 按下、双击、右键与滚轮。

use super::types::{
    ArrowHit, CaptureOutcome, DragMode, HitTarget, PolylineHit, ShapeHit, SliderTarget,
    StyleAction, StylePopover, StyleWidget, ToolbarAction, ToolbarMenu,
};
use super::CaptureSession;
use crate::canvas::{is_ring, StrokeMode, ToolKind};
use crate::size_editor::SizeEditorHit;
use din_core::PhysicalPoint;

impl CaptureSession {
    /// 统一处理滚轮交互：未框选时切换吸附层级；悬停圆角滑块时调圆角；其余情况调画笔/边框粗细。
    pub fn handle_wheel(&mut self, delta: i32) -> bool {
        if self.color_picker.is_some() {
            return self.color_picker_wheel(delta);
        }
        if let Some(ed) = self.size_editor.as_mut() {
            let target_field = match ed.hovered {
                Some(SizeEditorHit::Field(field)) => Some(field),
                _ => Some(ed.focus),
            };
            if let Some(field) = target_field {
                ed.focus = field;
                if ed.step_focused(delta) {
                    self.sync_size_editor_preview();
                    return true;
                }
            }
            return false;
        }
        if self.selection.is_none() {
            return self.cycle_snap_level(delta);
        }
        if self.smart_wheel(delta) {
            return true;
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::CornerRadius)
            || self.hovered_style == Some(StyleWidget::CornerRadiusBtn)
        {
            return self.canvas.adjust_corner_radius(delta);
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::WatermarkOpacity)
            || self.hovered_style == Some(StyleWidget::WatermarkOpacityBtn)
        {
            let next = (self.canvas.watermark_opacity as i32 + delta * 5).clamp(5, 100) as u32;
            let changed = next as u8 != self.canvas.watermark_opacity;
            if changed {
                self.canvas.set_watermark_opacity(next);
            }
            return changed;
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::WatermarkSpacing)
            || self.hovered_style == Some(StyleWidget::WatermarkSpacingBtn)
        {
            let next = (self.canvas.watermark_spacing as i32 + delta * 12).clamp(36, 240) as u32;
            let changed = next != self.canvas.watermark_spacing;
            if changed {
                self.canvas.set_watermark_spacing(next);
            }
            return changed;
        }
        self.canvas.adjust_thickness(delta)
    }

    pub fn on_left_down(&mut self, pt: PhysicalPoint) {
        self.cursor = pt;
        self.toolbar_menu = ToolbarMenu::None;
        if self.pin_image_bounds.is_some() && self.hit_test(pt) == HitTarget::Outside {
            return;
        }
        if self.smart_click(pt) {
            return;
        }
        if self.canvas.active_tool == Some(ToolKind::Shape) {
            if let Some((_, shape_rect, _)) = self.canvas.active_shape() {
                if let Some(hit) = self.hit_active_shape(pt) {
                    match hit {
                        ShapeHit::CornerRadius => {
                            self.drag = DragMode::AdjustingCornerRadius;
                        }
                        ShapeHit::Handle(handle) => {
                            self.drag = DragMode::ResizingShape {
                                handle,
                                origin: shape_rect,
                            };
                        }
                        ShapeHit::Inside => {
                            self.drag = DragMode::MovingShape {
                                origin: shape_rect,
                                grab: pt,
                            };
                        }
                    }
                    return;
                }
            }
            if let Some(shape_rect) = self.canvas.select_shape_at(pt) {
                self.drag = DragMode::MovingShape {
                    origin: shape_rect,
                    grab: pt,
                };
                return;
            }
        }
        if self.canvas.active_tool == Some(ToolKind::Arrow) {
            if let Some((start, end, control)) = self.canvas.active_arrow() {
                if let Some(hit) = self.hit_active_arrow(pt) {
                    match hit {
                        ArrowHit::Start => {
                            self.drag = DragMode::MovingArrowEndpoint {
                                is_end: false,
                                origin_start: start,
                                origin_end: end,
                                origin_control: control,
                            };
                        }
                        ArrowHit::End => {
                            self.drag = DragMode::MovingArrowEndpoint {
                                is_end: true,
                                origin_start: start,
                                origin_end: end,
                                origin_control: control,
                            };
                        }
                        ArrowHit::CurveControl => {
                            self.drag = DragMode::BendingArrow;
                        }
                        ArrowHit::Shaft => {
                            self.drag = DragMode::MovingArrow {
                                origin_start: start,
                                origin_end: end,
                                origin_control: control,
                                grab: pt,
                            };
                        }
                    }
                    return;
                }
            }
            if let Some((start, end, control)) = self.canvas.select_arrow_at(pt) {
                self.drag = DragMode::MovingArrow {
                    origin_start: start,
                    origin_end: end,
                    origin_control: control,
                    grab: pt,
                };
                return;
            }
        }
        if self.canvas.active_tool == Some(ToolKind::Mosaic)
            && self.canvas.mosaic_mode == StrokeMode::Rect
        {
            if let Some(mosaic_rect) = self.canvas.active_mosaic_rect() {
                if let Some(hit) = self.hit_active_mosaic_rect(pt) {
                    match hit {
                        ShapeHit::Handle(handle) => {
                            self.drag = DragMode::ResizingMosaicRect {
                                handle,
                                origin: mosaic_rect,
                            };
                        }
                        ShapeHit::Inside | ShapeHit::CornerRadius => {
                            self.drag = DragMode::MovingMosaicRect {
                                origin: mosaic_rect,
                                grab: pt,
                            };
                        }
                    }
                    return;
                }
            }
            if let Some(mosaic_rect) = self.canvas.select_mosaic_rect_at(pt) {
                self.drag = DragMode::MovingMosaicRect {
                    origin: mosaic_rect,
                    grab: pt,
                };
                return;
            }
        }
        let lines = self
            .canvas
            .active_tool
            .is_some_and(ToolKind::makes_polyline);
        if lines && !self.canvas.is_drawing_polyline() {
            if let Some(hit) = self.hit_active_polyline(pt) {
                match hit {
                    PolylineHit::Vertex(index) => {
                        let closed = self.canvas.active_polyline().is_some_and(is_ring);
                        self.drag = DragMode::MovingPolylineVertex { index, closed };
                    }
                    PolylineHit::CurveControl(seg_index) => {
                        self.drag = DragMode::BendingPolylineSegment { seg_index };
                    }
                    PolylineHit::Segment => {
                        if let Some((pts, ctrls)) = self.canvas.active_polyline_with_controls() {
                            self.polyline_drag_origin = pts.to_vec();
                            self.polyline_drag_controls = ctrls.to_vec();
                            self.drag = DragMode::MovingPolyline { grab: pt };
                        }
                    }
                }
                return;
            }
            if self.canvas.select_polyline_at(pt) {
                if let Some((pts, ctrls)) = self.canvas.active_polyline_with_controls() {
                    self.polyline_drag_origin = pts.to_vec();
                    self.polyline_drag_controls = ctrls.to_vec();
                    self.drag = DragMode::MovingPolyline { grab: pt };
                }
                return;
            }
        }

        match self.hit_test(pt) {
            HitTarget::Handle(handle) => {
                if let Some(origin) = self.selection {
                    self.clear_qr();
                    self.drag = DragMode::Resizing { handle, origin };
                }
            }
            HitTarget::Inside => {
                if self.canvas.active_tool == Some(ToolKind::Watermark) {
                    self.canvas.commit_text();
                    self.canvas.ensure_watermark();
                    self.drag = DragMode::MovingWatermark {
                        origin_offset: self.canvas.current_watermark_offset(),
                        grab: pt,
                    };
                } else if self.canvas.active_tool == Some(ToolKind::Polyline) {
                    self.canvas.click_polyline_point(pt, self.shift_down);
                    self.drag = DragMode::Drawing { anchor: pt };
                } else if self.canvas.active_tool == Some(ToolKind::Trace) {
                    self.trace_click(pt);
                } else if self.canvas.active_tool.is_some() {
                    self.canvas.begin_draw(pt);
                    self.drag = DragMode::Drawing { anchor: pt };
                } else if self.pin_image_bounds.is_none() && self.cut().is_none() {
                    if let Some(origin) = self.selection {
                        self.clear_qr();
                        self.drag = DragMode::Moving { origin, grab: pt };
                    }
                }
            }
            HitTarget::Outside => {
                if self.canvas.is_drawing_polyline() {
                    self.canvas.commit_polyline();
                    return;
                }
                let snap_candidate = if self.selection.is_none() {
                    self.hovered_snap.or_else(|| self.find_snap_rect(pt))
                } else {
                    None
                };
                self.clear_qr();
                self.selection = None;
                self.hovered_snap = snap_candidate;
                self.drag = DragMode::Creating {
                    anchor: pt,
                    snap_candidate,
                };
            }
        }
    }

    // 激活标注工具时右键先结束折线/文字或退出工具；已有选区时清空选区；无选区时直接取消本次截图。
    pub fn on_right_click(&mut self) -> Option<CaptureOutcome> {
        if let Some(picker) = self.color_picker.as_mut() {
            if picker.eyedropper_active {
                picker.eyedropper_active = false;
                return None;
            }
            if picker.format_menu_open {
                picker.format_menu_open = false;
                return None;
            }
            self.cancel_color_picker();
            return None;
        }
        if self.size_editor.is_some() {
            self.cancel_size_editor();
            return None;
        }
        if self.toolbar_menu != ToolbarMenu::None {
            self.toolbar_menu = ToolbarMenu::None;
            return None;
        }
        if self.style_popover != StylePopover::None {
            self.style_popover = StylePopover::None;
            return None;
        }
        // 右键主工具栏图形按钮：弹出屏幕画笔风格的图形选择菜单（直线 / 圆形 / 椭圆 / 矩形）。
        if self.hit_toolbar(self.cursor) == Some(ToolbarAction::Tool(ToolKind::Shape)) {
            self.toolbar_menu = if self.toolbar_menu == ToolbarMenu::ShapeGroup {
                ToolbarMenu::None
            } else {
                ToolbarMenu::ShapeGroup
            };
            self.style_popover = StylePopover::None;
            return None;
        }
        // 右键二级样式条上的颜色色块：切换对应颜色标注的简易图层显隐（不删除标注）。
        if let Some(StyleAction::Widget(StyleWidget::ColorSwatch(i))) =
            self.hit_style_bar(self.cursor)
        {
            self.canvas.toggle_color_layer(i);
            return None;
        }
        if self.canvas.is_editing_text() {
            self.canvas.commit_text();
            return None;
        }
        if self.canvas.is_drawing_polyline() {
            self.canvas.commit_polyline();
            self.drag = DragMode::Idle;
            return None;
        }
        if self.canvas.active_tool.is_some() {
            self.canvas.active_tool = None;
            self.canvas.draft = None;
            self.drag = DragMode::Idle;
            None
        } else if self.pin_image_bounds.is_some() {
            Some(CaptureOutcome::Cancelled)
        } else if self.selection.is_some() {
            self.selection = None;
            self.drop_smart();
            self.clear_qr();
            self.canvas.clear();
            self.drag = DragMode::Idle;
            self.hovered_action = None;
            self.hover_snap(self.cursor);
            None
        } else {
            Some(CaptureOutcome::Cancelled)
        }
    }

    pub fn on_double_click(&mut self, pt: PhysicalPoint) -> Option<CaptureOutcome> {
        if self.canvas.is_drawing_polyline() {
            self.canvas.commit_polyline();
            self.drag = DragMode::Idle;
            return None;
        }
        // 刚点了别处、还没算完：这时复制的会是上一个物体。
        if self.canvas.active_tool.is_some() || self.smart_busy() {
            return None;
        }
        let sel = self.selection?;
        sel.contains(pt).then_some(CaptureOutcome::CopyImage(
            self.pin_image_bounds.unwrap_or(sel),
        ))
    }
}
