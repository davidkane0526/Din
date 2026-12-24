//! 假桌面：渐变背景上放一个“窗口”。真实平台在这里调用系统截屏接口。

use din_core::{
    CapturedFrame, MonitorInfo, PhysicalRect, RegionCapture, Rgba, ScreenCapture, SnapWindow,
};
use din_ui_core::paint::PaintTarget;
use din_ui_core::surface::Surface;
use din_ui_core::text::{TextAlign, TextRun, TextStyle};

use crate::canvas::Canvas;

pub const DESKTOP: PhysicalRect = PhysicalRect::new(0, 0, 1280, 800);
pub const WINDOW: PhysicalRect = PhysicalRect::new(260, 140, 640, 400);

pub struct DemoScreen;

fn paint_desktop() -> CapturedFrame {
    let (w, h) = (DESKTOP.width as usize, DESKTOP.height as usize);
    let mut canvas = Canvas::new(w as i32, h as i32, 1.0);
    for (i, px) in canvas.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *px = [200, (90 + y * 100 / h) as u8, (40 + x * 90 / w) as u8, 255];
    }
    let mut surface = Surface::new(w, h, &mut canvas.bgra);
    surface.fill_rounded_rect(WINDOW, 10.0, Rgba::new(250, 250, 252, 255));
    let line = |row: i32, text: &str, style| TextRun {
        x: WINDOW.x + 32,
        y: WINDOW.y + 24 + row * 40,
        width: WINDOW.width as i32 - 64,
        height: 32,
        text: text.into(),
        style,
        align: TextAlign::Left,
        color: Rgba::new(30, 34, 42, 255),
    };
    canvas.draw_texts(&[
        line(0, "Din 示例窗口", TextStyle::UiTitle),
        line(1, "这段文字由跨平台文字实现绘制。", TextStyle::UiBody),
        line(2, "The quick brown fox 0123456789", TextStyle::MonoRegular),
    ]);
    CapturedFrame {
        transparent: false,
        bounds: DESKTOP,
        bgra: canvas.bgra,
    }
}

impl ScreenCapture for DemoScreen {
    type Error = String;
    type Region = MovingRegion;

    fn monitors(&self) -> Result<Vec<MonitorInfo>, String> {
        Ok(vec![MonitorInfo {
            id: 0,
            name: "DEMO".into(),
            bounds: DESKTOP,
            dpi: 96,
            is_primary: true,
        }])
    }

    fn primary_work_area(&self) -> PhysicalRect {
        DESKTOP
    }

    fn windows(&self, _: PhysicalRect) -> Vec<SnapWindow> {
        vec![SnapWindow {
            hwnd: 1,
            bounds: WINDOW,
            elements: Vec::new(),
            is_popup: false,
        }]
    }

    fn capture_desktop(&self, _: &[MonitorInfo]) -> Result<CapturedFrame, String> {
        Ok(paint_desktop())
    }

    fn capture_region(&self, rect: PhysicalRect) -> Result<CapturedFrame, String> {
        paint_desktop()
            .crop_global(rect)
            .ok_or_else(|| "区域在桌面外".into())
    }

    fn open_region(&self, rect: PhysicalRect) -> Result<MovingRegion, String> {
        Ok(MovingRegion {
            base: self.capture_region(rect)?,
            step: 0,
        })
    }
}

/// 每帧有一个方块向右移动，保证录屏画面在变。
pub struct MovingRegion {
    base: CapturedFrame,
    step: i32,
}

impl RegionCapture for MovingRegion {
    type Error = String;

    fn capture_into(&mut self, dst: &mut CapturedFrame, _: bool) -> Result<bool, String> {
        dst.bgra.copy_from_slice(&self.base.bgra);
        let (w, h) = (dst.width(), dst.height());
        let x = self.step * 8 % (w as i32 - 24).max(1);
        self.step += 1;
        Surface::new(w as usize, h as usize, &mut dst.bgra).fill_rounded_rect(
            PhysicalRect::new(x, h as i32 - 40, 24, 24),
            6.0,
            Rgba::new(230, 60, 60, 255),
        );
        Ok(true)
    }
}
