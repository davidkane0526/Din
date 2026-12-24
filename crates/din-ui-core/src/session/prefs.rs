//! 标注偏好、标尺与上次选区。

use super::types::{CaptureOutcome, DragMode, StylePopover, MIN_SELECTION_PX};
use super::CaptureSession;
use crate::canvas::AnnotationPrefs;
use crate::canvas::ToolKind;
use din_core::PhysicalRect;

impl CaptureSession {
    /// 开关屏幕像素标尺与十字参考线。
    pub fn toggle_ruler(&mut self) {
        self.show_ruler = !self.show_ruler;
    }

    /// 恢复持久化的标注样式偏好（粗细、颜色、调色板、线型、字号、圆角、水印与工具组上次子项）。
    pub fn apply_annotation_prefs(&mut self, prefs: &AnnotationPrefs) {
        let c = &mut self.canvas;
        c.palette = prefs.palette;
        c.color = prefs.color;
        c.thickness = prefs.thickness.clamp(1, 100) as f32;
        c.shape_kind = prefs.shape_kind;
        c.shape_filled = prefs.shape_filled;
        c.shape_corner_radius = prefs.shape_corner_radius.min(200);
        c.line_style = prefs.line_style;
        c.arrow_style = prefs.arrow_style;
        c.text_size = prefs.text_size.clamp(12, 80);
        c.text_bold = prefs.text_bold;
        c.text_italic = prefs.text_italic;
        c.text_outline = prefs.text_outline;
        c.step_format = prefs.step_format;
        c.step_size = prefs.step_size.clamp(18, 90);
        c.mosaic_mode = prefs.mosaic_mode;
        c.mosaic_effect = prefs.mosaic_effect;
        c.mosaic_strength = prefs.mosaic_strength.clamp(4, 48);
        c.mosaic_brush_size = prefs.mosaic_brush_size.clamp(6, 100);
        c.eraser_mode = prefs.eraser_mode;
        c.eraser_size = prefs.eraser_size.clamp(6, 100);
        if !prefs.watermark_text.trim().is_empty() {
            c.watermark_text = prefs.watermark_text.clone();
        }
        c.watermark_color = prefs.watermark_color;
        c.watermark_size = prefs.watermark_size.clamp(12, 64);
        c.watermark_opacity = prefs.watermark_opacity.clamp(5, 100);
        c.watermark_angle = prefs.watermark_angle;
        c.watermark_spacing = prefs.watermark_spacing.clamp(36, 240);
        self.arrow_group_tool = if prefs.arrow_group_polyline {
            ToolKind::Polyline
        } else {
            ToolKind::Arrow
        };
        self.text_group_tool = if prefs.text_group_watermark {
            ToolKind::Watermark
        } else {
            ToolKind::Text
        };
    }

    /// 导出本次截图会话后的标注样式偏好，供落盘复用。
    pub fn export_annotation_prefs(&self) -> AnnotationPrefs {
        let c = &self.canvas;
        AnnotationPrefs {
            palette: c.palette,
            color: c.color,
            thickness: c.thickness.round().clamp(1.0, 100.0) as u32,
            shape_kind: c.shape_kind,
            shape_filled: c.shape_filled,
            shape_corner_radius: c.shape_corner_radius,
            line_style: c.line_style,
            arrow_style: c.arrow_style,
            text_size: c.text_size,
            text_bold: c.text_bold,
            text_italic: c.text_italic,
            text_outline: c.text_outline,
            step_format: c.step_format,
            step_size: c.step_size,
            mosaic_mode: c.mosaic_mode,
            mosaic_effect: c.mosaic_effect,
            mosaic_strength: c.mosaic_strength,
            mosaic_brush_size: c.mosaic_brush_size,
            eraser_mode: c.eraser_mode,
            eraser_size: c.eraser_size,
            watermark_text: c.watermark_text.clone(),
            watermark_color: c.watermark_color,
            watermark_size: c.watermark_size,
            watermark_opacity: c.watermark_opacity,
            watermark_angle: c.watermark_angle,
            watermark_spacing: c.watermark_spacing,
            arrow_group_polyline: self.arrow_group_tool == ToolKind::Polyline,
            text_group_watermark: self.text_group_tool == ToolKind::Watermark,
        }
    }

    pub fn apply_preferences(
        &mut self,
        show_guide: bool,
        window_only: bool,
        last_selection: Option<PhysicalRect>,
    ) {
        self.show_guide_enabled = show_guide;
        self.snap_window_only = window_only;
        self.last_selection = last_selection;
        if self.selection.is_none() {
            self.hover_snap(self.cursor);
        }
    }

    /// 恢复上一次成功截图的选区（自动裁剪至当前虚拟桌面边界内）。
    pub fn restore_last_selection(&mut self) -> Option<PhysicalRect> {
        if self.pin_image_bounds.is_some() {
            return None;
        }
        let clamped = self.last_selection?.intersect(&self.desktop_bounds())?;
        if clamped.width < MIN_SELECTION_PX || clamped.height < MIN_SELECTION_PX {
            return None;
        }
        self.selection = Some(clamped);
        self.hovered_snap = None;
        self.drag = DragMode::Idle;
        self.style_popover = StylePopover::None;
        self.clear_qr();
        self.hovered_action = self.hit_toolbar(self.cursor);
        Some(clamped)
    }

    /// 一键框选直拷模式下，一旦选区确定立即产出复制结果（不展示工具栏与样式条）。
    pub fn finish_quick_copy_if_ready(&self) -> Option<CaptureOutcome> {
        if self.quick_copy_mode {
            self.selection.map(CaptureOutcome::CopyImage)
        } else {
            None
        }
    }

    /// 立即按上次选区执行一次快速复制截图。
    pub fn repeat_last_selection(&mut self) -> Option<CaptureOutcome> {
        self.restore_last_selection().map(CaptureOutcome::CopyImage)
    }
}
