use super::SharedState;
use crate::canvas::ToolKind;
use crate::session::{CaptureOutcome, CaptureSession};
use din_core::Rgba;
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};
use din_platform::SnapTracker;
use din_ui_core::pin_viewport::PinViewport;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::HWND;

#[test]
fn annotates_the_last_pixels_of_a_scrolled_pin_without_cropping() {
    let monitor = MonitorInfo {
        id: 0,
        name: String::new(),
        bounds: PhysicalRect::new(-320, 40, 320, 240),
        dpi: 96,
        is_primary: false,
    };
    let white = [255; 4];
    let marker = [17, 25, 29, 255];
    let mut frame = CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, 400, 900),
        bgra: white.repeat(400 * 900),
    };
    frame.bgra[400 * 900 * 4 - 4..].copy_from_slice(&marker);

    let viewport = PinViewport::new(frame, &monitor);
    let image_bounds = viewport.frame.bounds;
    let screen_rect = viewport.screen_rect;
    let mut session = CaptureSession::new(
        CapturedFrame {
            transparent: false,
            bounds: monitor.bounds,
            bgra: vec![0; 320 * 240 * 4],
        },
        vec![monitor],
        Vec::new(),
        PhysicalPoint::new(screen_rect.x + 10, screen_rect.y + 10),
    );
    session.pin_image_bounds = Some(image_bounds);
    session.selection = Some(screen_rect);
    viewport.copy_visible_pixels(&mut session.snapshot, screen_rect);
    let mut state = SharedState {
        controller: HWND::default(),
        session,
        pin_viewport: Some(viewport),
        windows: Vec::new(),
        self_invalidated: Vec::new(),
        force_full_blit: Vec::new(),
        render_epoch: 0,
        outcome: None,
        qr_cancel: Arc::new(AtomicBool::new(false)),
        snap_tracker: SnapTracker::start(&[], PhysicalPoint::default()),
        qr_epoch: 0,
        pending_qr: Arc::new(Mutex::new(None)),
        pending_smart: Default::default(),
        panels: None,
        external_dkm_panels: false,
    };

    let start = state.session.cursor;
    state.session.canvas.toggle_tool(ToolKind::Pen);
    state.session.canvas.set_color(Rgba::new(255, 0, 0, 255));
    state.session.on_left_down(start);
    state
        .session
        .on_left_up(PhysicalPoint::new(start.x + 16, start.y));

    state.scroll_pin_view(i32::MAX, i32::MAX);
    let view = state.session.selection.unwrap();
    assert_eq!(view.right(), image_bounds.right());
    assert_eq!(view.bottom(), image_bounds.bottom());
    assert_eq!(
        state
            .session
            .snapshot
            .pixel_at_global(PhysicalPoint::new(view.right() - 1, view.bottom() - 1)),
        Some(Rgba::from_bgra(marker))
    );
    let end = PhysicalPoint::new(view.right() - 32, view.bottom() - 8);
    state.session.on_left_down(end);
    state
        .session
        .on_left_up(PhysicalPoint::new(end.x + 16, end.y));
    assert!(
        matches!(state.session.confirm_copy(), Some(CaptureOutcome::CopyImage(rect)) if rect == image_bounds)
    );

    let mut exported = state.pin_viewport.take().unwrap().frame;
    state.session.canvas.composite_onto_frame(&mut exported);
    assert_eq!(exported.bounds, image_bounds);
    for point in [start, end] {
        let color = exported
            .pixel_at_global(PhysicalPoint::new(point.x + 8, point.y))
            .unwrap();
        assert!(color.g < 200, "missing pen stroke at {point:?}");
    }
    assert_eq!(exported.bgra[exported.bgra.len() - 4..], marker);
}
