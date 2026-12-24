//! 确认动作并给出结果。

use super::types::CaptureOutcome;
use super::CaptureSession;
use din_core::PhysicalRect;

impl CaptureSession {
    pub fn target_rect_or_desktop(&self) -> PhysicalRect {
        self.pin_image_bounds
            .or(self.selection)
            .or(self.hovered_snap)
            .unwrap_or_else(|| self.desktop_bounds())
    }

    pub fn confirm_copy(&self) -> Option<CaptureOutcome> {
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::CopyImage(rect))
    }

    pub fn confirm_save(&self) -> Option<CaptureOutcome> {
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::SaveImage(rect))
    }

    pub fn confirm_pin(&self) -> Option<CaptureOutcome> {
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::PinImage(rect))
    }

    pub fn confirm_translate(&self) -> Option<CaptureOutcome> {
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::TranslateImage(rect))
    }

    pub fn confirm_long_screenshot(&self) -> Option<CaptureOutcome> {
        if self.pin_image_bounds.is_some() {
            return None;
        }
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::LongScreenshot(rect))
    }

    pub fn confirm_record_screen(&self) -> Option<CaptureOutcome> {
        if self.pin_image_bounds.is_some() {
            return None;
        }
        let rect = self.target_rect_or_desktop();
        (!rect.is_empty()).then_some(CaptureOutcome::RecordScreen(rect))
    }

    pub fn confirm_copy_color(&self) -> Option<CaptureOutcome> {
        self.formatted_color().map(CaptureOutcome::CopyColor)
    }
}
