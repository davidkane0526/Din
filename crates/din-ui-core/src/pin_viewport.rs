//! 标注已钉住的长图时的滚动视口：画布坐标固定在原图上，只移动可见区域。

use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};

use crate::session::{CaptureSession, DragMode};

pub struct PinViewport {
    pub frame: CapturedFrame,
    pub screen_rect: PhysicalRect,
}

impl PinViewport {
    pub fn new(mut frame: CapturedFrame, monitor: &MonitorInfo) -> Self {
        let mb = monitor.bounds;
        let scale = monitor.scale_factor().clamp(1.0, 3.0);
        let side = ((16.0 * scale).round() as u32).min(mb.width / 8);
        let top = ((34.0 * scale).round() as u32).min(mb.height / 8);
        let bottom = ((124.0 * scale).round() as u32).min(mb.height / 3);
        let available_w = mb.width - side * 2;
        let available_h = mb.height - top - bottom;
        let width = frame.width().min(available_w);
        let height = frame.height().min(available_h);
        let x = mb.x + (side + (available_w - width) / 2) as i32;
        let y = mb.y + (top + (available_h - height) / 2) as i32;
        frame.bounds.x = x;
        frame.bounds.y = y;
        Self {
            frame,
            screen_rect: PhysicalRect::new(x, y, width, height),
        }
    }

    pub fn copy_visible_pixels(&self, snapshot: &mut CapturedFrame, visible: PhysicalRect) {
        let source_x = (visible.x - self.frame.bounds.x) as usize * 4;
        let source_y = (visible.y - self.frame.bounds.y) as usize;
        let dest_x = (visible.x - snapshot.bounds.x) as usize * 4;
        let dest_y = (visible.y - snapshot.bounds.y) as usize;
        let source_stride = self.frame.width() as usize * 4;
        let dest_stride = snapshot.width() as usize * 4;
        let row_bytes = visible.width as usize * 4;
        for row in 0..visible.height as usize {
            let src = (source_y + row) * source_stride + source_x;
            let dst = (dest_y + row) * dest_stride + dest_x;
            snapshot.bgra[dst..dst + row_bytes]
                .copy_from_slice(&self.frame.bgra[src..src + row_bytes]);
        }
    }

    /// 滚动可见区域，返回是否真的移动了。
    pub fn scroll(&self, session: &mut CaptureSession, dx: i32, dy: i32) -> bool {
        if session.drag != DragMode::Idle || session.color_picker.is_some() {
            return false;
        }
        let Some(visible) = session.selection else {
            return false;
        };
        let target = PhysicalRect::new(
            visible.x.saturating_add(dx),
            visible.y.saturating_add(dy),
            visible.width,
            visible.height,
        )
        .clamp_within(&self.frame.bounds);
        if visible == target {
            return false;
        }

        // 保留画布坐标，只移动显示器的绘制原点和视口，标注在滚动前后始终指向同一原图像素。
        let (dx, dy) = (target.x - visible.x, target.y - visible.y);
        session.monitors[0].bounds = session.monitors[0].bounds.translated(dx, dy);
        session.snapshot.bounds = session.snapshot.bounds.translated(dx, dy);
        session.selection = Some(target);
        self.copy_visible_pixels(&mut session.snapshot, target);
        session.on_mouse_move(PhysicalPoint::new(
            session.cursor.x + dx,
            session.cursor.y + dy,
        ));
        true
    }
}
