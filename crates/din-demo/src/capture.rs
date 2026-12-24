//! 截图：吸附窗口、画线与文字标注，再导出选区。

use std::path::Path;

use din_core::{PhysicalPoint, ScreenCapture};
use din_ui_core::canvas::ToolKind;
use din_ui_core::paint::PaintTarget;
use din_ui_core::render::{
    render_monitor_incremental_with_external_panels, MonitorCache, MonitorRenderState,
};
use din_ui_core::session::{CaptureOutcome, CaptureSession};

use crate::canvas::{save_png, Canvas};
use crate::desktop::{DemoScreen, DESKTOP, WINDOW};

fn drag(session: &mut CaptureSession, from: (i32, i32), to: (i32, i32)) {
    session.on_mouse_move(PhysicalPoint::new(from.0, from.1));
    session.on_left_down(PhysicalPoint::new(from.0, from.1));
    session.on_mouse_move(PhysicalPoint::new(to.0, to.1));
    session.on_left_up(PhysicalPoint::new(to.0, to.1));
}

pub fn run(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let monitors = DemoScreen.monitors()?;
    let desktop = DemoScreen.capture_desktop(&monitors)?;
    let windows = DemoScreen.windows(DESKTOP);
    let start = PhysicalPoint::new(WINDOW.x + 80, WINDOW.y + 300);
    let mut session = CaptureSession::new(desktop, monitors.clone(), windows, start);

    // 点一下窗口，选区应吸附到窗口边界。
    drag(&mut session, (start.x, start.y), (start.x, start.y));
    if session.selection != Some(WINDOW) {
        return Err(format!("选区没有吸附到窗口：{:?}", session.selection).into());
    }
    session.canvas.active_tool = Some(ToolKind::Shape);
    drag(&mut session, (290, 155), (620, 240));
    session.canvas.active_tool = Some(ToolKind::Text);
    let at = PhysicalPoint::new(330, 320);
    session.on_left_down(at);
    session.on_left_up(at);
    for ch in "跨平台标注 Din".chars() {
        session.canvas.push_text_char(ch);
    }
    session.canvas.commit_text();

    let monitor = &monitors[0];
    let cache = MonitorCache::build(&session.snapshot, monitor);
    let mut screen = Canvas::new(DESKTOP.width as i32, DESKTOP.height as i32, 1.0);
    let output = render_monitor_incremental_with_external_panels(
        &session,
        monitor,
        &cache,
        &mut screen.bgra,
        &mut MonitorRenderState::default(),
        false,
    );
    screen.draw_texts(&output.texts);
    screen.save(&out.join("capture.png"))?;

    let Some(CaptureOutcome::SaveImage(rect)) = session.confirm_save() else {
        return Err("没有得到保存结果".into());
    };
    let mut image = session.snapshot.crop_global(rect).ok_or("选区在桌面外")?;
    session.render_annotations(&mut image.bgra, rect, rect);
    save_png(&out.join("saved.png"), rect.width, rect.height, &image.bgra)
}
