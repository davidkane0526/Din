//! 覆盖窗口的消息。

use super::input::{
    handle_key_down, on_char, on_double_click, on_ime_start, on_left_down, on_left_up, on_wheel,
};
use super::{
    SharedState, WindowCtx, HOTKEY_ESC_OVERLAY, WM_QR_READY, WM_SMART_READY, WM_SNAP_READY,
};
use crate::canvas::ToolKind;
use crate::color_picker::PickerHit;
use crate::render::{render_monitor_incremental_with_external_panels, MonitorRenderState};
use crate::session::{ArrowHit, HitTarget, PolylineHit, ResizeHandle, ShapeHit};
use crate::size_editor::SizeEditorHit;
use din_core::PhysicalPoint;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, BitBlt, EndPaint, PAINTSTRUCT, SRCCOPY};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_ESCAPE, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowLongPtrW, LoadCursorW, SetCursor, GWLP_USERDATA,
    IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, WM_CHAR, WM_ERASEBKGND, WM_HOTKEY, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_WINDOWPOSCHANGED,
};

// 跨屏拖拽时鼠标捕获窗可能收到负客户区坐标，必须先按 i16 符号扩展再换算为全局坐标。
pub fn lparam_to_global(ctx: &WindowCtx, lparam: LPARAM) -> PhysicalPoint {
    let lx = (lparam.0 & 0xFFFF) as i16 as i32;
    let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let mb = ctx.shared.borrow().session.monitors[ctx.monitor_index].bounds;
    PhysicalPoint::new(mb.x + lx, mb.y + ly)
}

pub fn cursor_for_hit(hit: HitTarget) -> PCWSTR {
    match hit {
        HitTarget::Outside => IDC_CROSS,
        HitTarget::Inside => IDC_SIZEALL,
        HitTarget::Handle(ResizeHandle::TopLeft | ResizeHandle::BottomRight) => IDC_SIZENWSE,
        HitTarget::Handle(ResizeHandle::TopRight | ResizeHandle::BottomLeft) => IDC_SIZENESW,
        HitTarget::Handle(ResizeHandle::Top | ResizeHandle::Bottom) => IDC_SIZENS,
        HitTarget::Handle(ResizeHandle::Left | ResizeHandle::Right) => IDC_SIZEWE,
    }
}

pub unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SNAP_READY => {
            let mut state = ctx.shared.borrow_mut();
            let updates = state.snap_tracker.drain();
            if state.session.apply_snap_updates(updates) {
                state.invalidate_all();
            }
            LRESULT(0)
        }
        WM_QR_READY => {
            let mut state = ctx.shared.borrow_mut();
            let ready = state.pending_qr.lock().ok().and_then(|mut g| g.take());
            if let Some((epoch, results)) = ready {
                if epoch == state.qr_epoch && state.session.selection.is_some() {
                    state.session.set_qr_results(results);
                    state.invalidate_all();
                }
            }
            LRESULT(0)
        }
        WM_SMART_READY => {
            ctx.shared.borrow_mut().on_smart_ready();
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            // 遮罩层级一变就立即排回玻璃，不等下次重绘，免得材质闪一下。
            // 正在更新会话时借不到，随后的重绘会补上。
            if let Ok(state) = ctx.shared.try_borrow() {
                if let Some(panels) = &state.panels {
                    panels.restack();
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => on_paint(ctx, hwnd),
        WM_SETCURSOR => on_set_cursor(ctx),
        WM_LBUTTONDOWN => on_left_down(ctx, hwnd, lparam),
        WM_MOUSEMOVE => {
            let pt = lparam_to_global(ctx, lparam);
            let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let mut shared = ctx.shared.borrow_mut();
            if pt == shared.session.cursor && shift_down == shared.session.shift_down {
                return LRESULT(0);
            }
            shared.session.shift_down = shift_down;
            shared.session.on_mouse_move(pt);
            shared.query_snap();
            shared.run_smart_job();
            shared.invalidate_all();
            LRESULT(0)
        }
        WM_LBUTTONUP => on_left_up(ctx, lparam),
        WM_LBUTTONDBLCLK => on_double_click(ctx, lparam),
        WM_RBUTTONUP => {
            let mut shared = ctx.shared.borrow_mut();
            if let Some(outcome) = shared.session.on_right_click() {
                shared.finish(outcome);
            } else {
                shared.invalidate_all();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => on_wheel(ctx, msg, wparam),
        WM_IME_STARTCOMPOSITION => on_ime_start(ctx, hwnd, msg, wparam, lparam),
        WM_CHAR => on_char(ctx, wparam),
        WM_HOTKEY if wparam.0 == HOTKEY_ESC_OVERLAY as usize => {
            handle_key_down(ctx, VK_ESCAPE.0);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            handle_key_down(ctx, wparam.0 as u16);
            LRESULT(0)
        }
        WM_KEYUP if wparam.0 as u16 == VK_SHIFT.0 => {
            let mut shared = ctx.shared.borrow_mut();
            if shared.session.shift_down {
                shared.session.shift_down = false;
                if shared.session.canvas.is_drawing_polyline() {
                    let pt = shared.session.cursor;
                    shared.session.on_mouse_move(pt);
                    shared.invalidate_all();
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 增量绘制当前显示器。
pub unsafe fn on_paint(ctx: &mut WindowCtx, hwnd: HWND) -> LRESULT {
    let (was_self, force_full, dirty_rects, full_redraw, synced_epoch) = {
        let mut shared = ctx.shared.borrow_mut();
        let idx = ctx.monitor_index;
        let was_self = shared.self_invalidated.get(idx).copied().unwrap_or(false);
        let force_full = shared.force_full_blit.get(idx).copied().unwrap_or(false);
        if let Some(slot) = shared.self_invalidated.get_mut(idx) {
            *slot = false;
        }
        if let Some(slot) = shared.force_full_blit.get_mut(idx) {
            *slot = false;
        }
        let epoch = shared.render_epoch;
        let external_dkm_panels = shared.external_dkm_panels;
        if ctx.last_rendered_epoch != epoch {
            let monitor = &shared.session.monitors[idx];
            if ctx.last_monitor_bounds != monitor.bounds {
                ctx.render_state = MonitorRenderState::default();
                ctx.last_monitor_bounds = monitor.bounds;
            }
            let output = render_monitor_incremental_with_external_panels(
                &shared.session,
                monitor,
                &ctx.cache,
                ctx.backbuffer.pixels_mut(),
                &mut ctx.render_state,
                external_dkm_panels,
            );
            ctx.fonts.draw_runs(ctx.backbuffer.mem_dc, &output.texts);
            ctx.last_rendered_epoch = epoch;
            (
                was_self,
                force_full,
                output.dirty_rects,
                output.full_redraw,
                true,
            )
        } else {
            (was_self, force_full, Vec::new(), false, false)
        }
    };

    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    if !ctx.presented_once || !was_self || force_full || full_redraw {
        let x = ps.rcPaint.left.clamp(0, ctx.backbuffer.width);
        let y = ps.rcPaint.top.clamp(0, ctx.backbuffer.height);
        let r = ps.rcPaint.right.clamp(x, ctx.backbuffer.width);
        let b = ps.rcPaint.bottom.clamp(y, ctx.backbuffer.height);
        if r > x && b > y {
            let _ = BitBlt(
                hdc,
                x,
                y,
                r - x,
                b - y,
                ctx.backbuffer.mem_dc,
                x,
                y,
                SRCCOPY,
            );
        }
    } else {
        for rect in &dirty_rects {
            let _ = BitBlt(
                hdc,
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                ctx.backbuffer.mem_dc,
                rect.x,
                rect.y,
                SRCCOPY,
            );
        }
    }
    let _ = EndPaint(hwnd, &ps);
    if synced_epoch {
        let mut shared = ctx.shared.borrow_mut();
        let SharedState {
            panels, session, ..
        } = &mut *shared;
        if let Some(panels) = panels.as_mut() {
            panels.sync(session);
        }
    }
    if crate::ui_snapshot::enabled() {
        let (bw, bh) = (ctx.backbuffer.width, ctx.backbuffer.height);
        crate::ui_snapshot::dump(hwnd, bw, bh, ctx.backbuffer.pixels_mut(), false);
    }
    ctx.presented_once = true;
    LRESULT(0)
}

/// 按悬停位置换光标。
pub unsafe fn on_set_cursor(ctx: &WindowCtx) -> LRESULT {
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let shared = ctx.shared.borrow();
    let offset = shared.pin_view_offset();
    let gp = PhysicalPoint::new(pt.x + offset.x, pt.y + offset.y);
    let cursor_id = if let Some(picker) = &shared.session.color_picker {
        if picker.eyedropper_active {
            IDC_CROSS
        } else {
            match picker.hit_test(gp) {
                Some(PickerHit::TitleBar) => IDC_SIZEALL,
                Some(PickerHit::SvBox) => IDC_CROSS,
                Some(PickerHit::ColorInput | PickerHit::AlphaInput) => IDC_IBEAM,
                Some(
                    PickerHit::CloseBtn
                    | PickerHit::EyedropperBtn
                    | PickerHit::HueTrack
                    | PickerHit::AlphaTrack
                    | PickerHit::FormatBtn
                    | PickerHit::FormatMenuItem(_)
                    | PickerHit::ConfirmBtn
                    | PickerHit::CancelBtn,
                ) => IDC_HAND,
                _ => IDC_ARROW,
            }
        }
    } else if let Some(ed) = &shared.session.size_editor {
        match ed.hit_test(gp) {
            Some(SizeEditorHit::Field(_)) => IDC_IBEAM,
            Some(SizeEditorHit::ConfirmBtn) => IDC_HAND,
            _ => IDC_ARROW,
        }
    } else if shared.session.hit_toolbar(gp).is_some()
        || shared.session.hit_style_bar(gp).is_some()
        || shared.session.hit_size_badge(gp).is_some()
    {
        IDC_HAND
    } else if shared.session.point_in_toolbar_menu(gp) {
        IDC_ARROW
    } else if let Some(hit) = shared
        .session
        .hit_active_shape(gp)
        .or_else(|| shared.session.hit_active_mosaic_rect(gp))
    {
        match hit {
            ShapeHit::CornerRadius => IDC_HAND,
            ShapeHit::Handle(h) => cursor_for_hit(HitTarget::Handle(h)),
            ShapeHit::Inside => IDC_SIZEALL,
        }
    } else if let Some(hit) = shared.session.hit_active_arrow(gp) {
        match hit {
            ArrowHit::Start | ArrowHit::End | ArrowHit::CurveControl => IDC_HAND,
            ArrowHit::Shaft => IDC_SIZEALL,
        }
    } else if let Some(hit) = shared.session.hit_active_polyline(gp) {
        match hit {
            PolylineHit::Vertex(_) | PolylineHit::CurveControl(_) => IDC_HAND,
            PolylineHit::Segment => IDC_SIZEALL,
        }
    } else if shared.session.canvas.active_tool == Some(ToolKind::Text)
        && shared.session.hit_test(gp) == HitTarget::Inside
    {
        IDC_IBEAM
    } else if shared.session.canvas.active_tool == Some(ToolKind::Watermark)
        && shared.session.hit_test(gp) == HitTarget::Inside
    {
        IDC_SIZEALL
    } else if shared.session.canvas.active_tool.is_some()
        && shared.session.hit_test(gp) == HitTarget::Inside
    {
        IDC_CROSS
    } else {
        cursor_for_hit(shared.session.hit_test(gp))
    };
    if let Ok(cursor) = LoadCursorW(None, cursor_id) {
        SetCursor(cursor);
    }
    LRESULT(1)
}
