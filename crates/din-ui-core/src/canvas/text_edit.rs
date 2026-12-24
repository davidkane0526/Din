//! 文字输入。

use super::types::{default_watermark_text, Annotation};
use super::AnnotationCanvas;
use din_core::PhysicalPoint;

pub fn compute_text_edit_pos(
    anchor: PhysicalPoint,
    font_size: u32,
    bold: bool,
    italic: bool,
) -> PhysicalPoint {
    let (ox, oy) = crate::text::measure_text_caret_offset(font_size as i32, bold, italic);
    PhysicalPoint::new(anchor.x - ox, anchor.y - oy)
}

impl AnnotationCanvas {
    pub fn is_editing_text(&self) -> bool {
        self.editing_text.is_some() || self.editing_watermark
    }

    pub fn toggle_text_bold(&mut self) {
        self.text_bold = !self.text_bold;
        self.sync_active_text();
    }

    pub fn toggle_text_italic(&mut self) {
        self.text_italic = !self.text_italic;
        self.sync_active_text();
    }

    pub fn toggle_text_outline(&mut self) {
        self.text_outline = !self.text_outline;
        self.sync_active_text();
    }

    pub fn sync_active_text(&mut self) {
        if let Some(edit) = self.editing_text.as_mut() {
            edit.bold = self.text_bold;
            edit.italic = self.text_italic;
            edit.outline = self.text_outline;
            edit.font_size = self.text_size;
            edit.color = self.color;
            edit.pos = compute_text_edit_pos(edit.anchor, edit.font_size, edit.bold, edit.italic);
        } else if let Some(Annotation::Text {
            bold,
            italic,
            outline,
            font_size,
            color,
            ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *bold = self.text_bold;
            *italic = self.text_italic;
            *outline = self.text_outline;
            *font_size = self.text_size;
            *color = self.color;
        }
    }

    pub fn push_text_char(&mut self, ch: char) -> bool {
        if self.editing_watermark {
            if ch == '\x08' {
                self.watermark_text.pop();
                self.ensure_watermark();
                self.sync_active_watermark();
                return true;
            }
            if ch == '\r' || ch == '\n' {
                self.commit_text();
                return true;
            }
            if !ch.is_control() && self.watermark_text.chars().count() < 32 {
                self.watermark_text.push(ch);
                self.ensure_watermark();
                self.sync_active_watermark();
                return true;
            }
            return true;
        }
        let Some(edit) = self.editing_text.as_mut() else {
            return false;
        };
        if ch == '\x08' {
            edit.text.pop();
            return true;
        }
        if ch == '\r' || ch == '\n' {
            self.commit_text();
            return true;
        }
        if !ch.is_control() {
            edit.text.push(ch);
            return true;
        }
        false
    }

    pub fn commit_text(&mut self) {
        if self.editing_watermark {
            self.editing_watermark = false;
            if self.watermark_text.trim().is_empty() {
                self.watermark_text = default_watermark_text().into();
                self.sync_active_watermark();
            }
        }
        let Some(edit) = self.editing_text.take() else {
            return;
        };
        if !edit.text.trim().is_empty() {
            self.redo_stack.clear();
            self.items.push(Annotation::Text {
                pos: edit.pos,
                text: edit.text,
                color: edit.color,
                font_size: edit.font_size,
                bold: edit.bold,
                italic: edit.italic,
                outline: edit.outline,
            });
            self.last_drawn_index = Some(self.items.len() - 1);
        }
    }
}
