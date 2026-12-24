//! 水印。

use super::types::Annotation;
use super::AnnotationCanvas;

impl AnnotationCanvas {
    /// 激活水印工具时若尚无水印则立即创建一条全选区斜铺水印，做到即点即见。
    pub fn ensure_watermark(&mut self) {
        if self
            .items
            .iter()
            .any(|item| matches!(item, Annotation::Watermark { .. }))
        {
            return;
        }
        self.redo_stack.clear();
        self.items.push(Annotation::Watermark {
            text: self.watermark_text.clone(),
            color: self.watermark_color,
            font_size: self.watermark_size,
            opacity: self.watermark_opacity,
            angle_deg: self.watermark_angle,
            spacing: self.watermark_spacing,
            offset_x: 0,
            offset_y: 0,
        });
    }

    pub fn sync_active_watermark(&mut self) {
        if let Some(Annotation::Watermark {
            text,
            color,
            font_size,
            opacity,
            angle_deg,
            spacing,
            ..
        }) = self
            .items
            .iter_mut()
            .rev()
            .find(|item| matches!(item, Annotation::Watermark { .. }))
        {
            *text = self.watermark_text.clone();
            *color = self.watermark_color;
            *font_size = self.watermark_size;
            *opacity = self.watermark_opacity;
            *angle_deg = self.watermark_angle;
            *spacing = self.watermark_spacing;
        }
    }

    pub fn set_watermark_opacity(&mut self, value: u32) {
        self.watermark_opacity = value.clamp(5, 100) as u8;
        self.ensure_watermark();
        self.sync_active_watermark();
    }

    pub fn set_watermark_spacing(&mut self, value: u32) {
        self.watermark_spacing = value.clamp(36, 240);
        self.ensure_watermark();
        self.sync_active_watermark();
    }

    pub fn cycle_watermark_angle(&mut self) {
        self.watermark_angle = match self.watermark_angle {
            -30 => -45,
            -45 => 0,
            0 => 30,
            _ => -30,
        };
        self.ensure_watermark();
        self.sync_active_watermark();
    }

    pub fn current_watermark_offset(&self) -> (i32, i32) {
        self.items
            .iter()
            .rev()
            .find_map(|item| match item {
                Annotation::Watermark {
                    offset_x, offset_y, ..
                } => Some((*offset_x, *offset_y)),
                _ => None,
            })
            .unwrap_or((0, 0))
    }

    pub fn shift_watermark_offset(&mut self, origin: (i32, i32), dx: i32, dy: i32) {
        self.ensure_watermark();
        if let Some(Annotation::Watermark {
            offset_x, offset_y, ..
        }) = self
            .items
            .iter_mut()
            .rev()
            .find(|item| matches!(item, Annotation::Watermark { .. }))
        {
            *offset_x = origin.0 + dx;
            *offset_y = origin.1 + dy;
        }
    }
}
