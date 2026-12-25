//! 将描边圆点缓存为原生光标，闪烁和移动都无需重绘整张透明画布。

use din_ui_core::screen_draw::render::trace_cursor;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyCursor, GetCursor, LoadCursorW, SetCursor, HCURSOR, ICONINFO,
    IDC_ARROW,
};

pub(super) const FRAME_MS: u32 = 70;
const FRAMES: usize = 24;

pub(super) struct TraceCursor(Vec<HCURSOR>);

impl TraceCursor {
    pub(super) fn new(scale: f32) -> Self {
        let mut frames = Vec::with_capacity(FRAMES);
        for i in 0..FRAMES {
            let (size, pixels) = trace_cursor(scale, i as f32 / FRAMES as f32);
            let n = size as i32;
            let center = (size / 2) as u32;
            unsafe {
                let color = CreateBitmap(n, n, 1, 32, Some(pixels.as_ptr().cast()));
                let mask = CreateBitmap(n, n, 1, 1, None);
                let cursor = if color.is_invalid() || mask.is_invalid() {
                    None
                } else {
                    CreateIconIndirect(&ICONINFO {
                        fIcon: false.into(),
                        xHotspot: center,
                        yHotspot: center,
                        hbmColor: color,
                        hbmMask: mask,
                    })
                    .ok()
                };
                // CreateIconIndirect 已经复制两张位图，失败时也要收回临时句柄。
                let _ = DeleteObject(color);
                let _ = DeleteObject(mask);
                let Some(cursor) = cursor else { break };
                frames.push(HCURSOR(cursor.0));
            }
        }
        Self(frames)
    }

    pub(super) fn frame(&self, now_ms: u64) -> Option<HCURSOR> {
        let i = (now_ms / FRAME_MS as u64) as usize % FRAMES;
        self.0.get(i).or(self.0.first()).copied()
    }

    /// 只更新自己已显示的光标，不能覆盖工具坞、菜单或其他窗口的光标。
    pub(super) fn tick(&self, now_ms: u64) {
        if let Some(next) = self.frame(now_ms) {
            unsafe {
                let current = GetCursor();
                if current != next && self.0.contains(&current) {
                    SetCursor(next);
                }
            }
        }
    }
}

impl Drop for TraceCursor {
    fn drop(&mut self) {
        unsafe {
            if self.0.contains(&GetCursor()) {
                SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
            }
            for cursor in self.0.drain(..) {
                let _ = DestroyCursor(cursor);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::GetIconInfo;

    #[test]
    fn trace_frames_are_native_cursors_with_a_centered_hotspot() {
        let cursor = TraceCursor::new(1.5);
        assert_eq!(cursor.0.len(), FRAMES);
        assert_ne!(cursor.frame(0), cursor.frame(FRAME_MS as u64));
        let mut info = ICONINFO::default();
        unsafe {
            GetIconInfo(cursor.0[0], &mut info).unwrap();
            let _ = DeleteObject(info.hbmColor);
            let _ = DeleteObject(info.hbmMask);
        }
        assert!(!info.fIcon.as_bool());
        assert_eq!((info.xHotspot, info.yHotspot), (21, 21));
    }
}
