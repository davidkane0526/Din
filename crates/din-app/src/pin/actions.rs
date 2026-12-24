//! 贴图的各项操作。

use super::render::present_layered_pin;
use super::{CLICK_THROUGH_HWNDS, CONTROLLER_HWND, WM_PIN_ANNOTATE};
use din_core::{tr, trf, CapturedFrame};
use din_platform::{save_png_with_dialog, write_image_to_clipboard, write_text_to_clipboard};
use din_ui_core::pin::*;
use std::sync::atomic::Ordering;
use tracing::{error, info};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GetWindowRect, PostMessageW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE,
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TRANSPARENT,
};

pub fn ocr_pin(state: &PinState) {
    let ocr_cfg = crate::ocr_config::ocr_config(&crate::config::AppConfig::load());
    match crate::translate_ui::spawn_translate_window(state.frame.clone(), ocr_cfg) {
        Ok(()) => info!("opened OCR window from pinned image"),
        Err(err) => error!("failed to open OCR window for pin: {err}"),
    }
}

pub fn scan_pin_qr(state: &PinState) {
    let results =
        din_ocr::decode_qr_bgra(&state.frame.bgra, state.frame.width(), state.frame.height());
    if results.is_empty() {
        crate::toast::show_pill_toast(tr!("未检测到二维码", "No QR code found").into());
        return;
    }
    let copied = if results.len() == 1 {
        results[0].text.clone()
    } else {
        results
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    if let Err(err) = write_text_to_clipboard(&copied) {
        error!("failed to copy pin QR text: {err}");
        crate::toast::show_pill_toast(
            tr!("复制二维码内容失败", "Couldn't copy the QR code content").into(),
        );
        return;
    }
    let preview: String = copied
        .replace(['\r', '\n', '\t'], " ")
        .chars()
        .take(48)
        .collect();
    let title = if results.len() == 1 {
        tr!("已识别并复制二维码", "QR code read and copied").to_string()
    } else {
        trf!(
            "已识别 {} 个二维码并复制",
            "{} QR codes read and copied",
            results.len()
        )
    };
    crate::toast::show_toast(title, preview, None);
    info!(
        count = results.len(),
        "decoded QR code(s) from pinned image"
    );
}

pub unsafe fn request_annotate_pin(hwnd: HWND, state: &PinState) {
    let m = state.metrics();
    let mut frame = state.frame.clone();
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        frame.bounds.x = rc.left + m.img_offset_x();
        frame.bounds.y = rc.top + m.img_offset_y();
    }
    if let Err(err) = post_annotation_request(hwnd, frame) {
        error!("failed to open pin annotation editor: {err}");
    }
}

pub fn post_annotation_request(hwnd: HWND, frame: CapturedFrame) -> windows::core::Result<()> {
    let controller = HWND(CONTROLLER_HWND.load(Ordering::Relaxed) as *mut _);
    if controller.0.is_null() {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_HANDLE,
        ));
    }
    let payload = Box::into_raw(Box::new((hwnd, frame)));
    unsafe {
        let result = PostMessageW(
            controller,
            WM_PIN_ANNOTATE,
            WPARAM(0),
            LPARAM(payload as isize),
        );
        if result.is_err() {
            drop(Box::from_raw(payload));
        }
        result
    }
}

pub unsafe fn reset_pin_view(hwnd: HWND, state: &mut PinState) {
    state.scale = 1.0;
    state.opacity = 255;
    state.collapsed = false;
    resize_centered(hwnd, state);
}

pub unsafe fn toggle_pin_topmost(hwnd: HWND, state: &mut PinState) {
    state.topmost = !state.topmost;
    let insert_after = if state.topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let _ = SetWindowPos(
        hwnd,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    present_layered_pin(hwnd, state, None);
}

pub fn copy_pin(state: &PinState) {
    match write_image_to_clipboard(&state.frame) {
        Ok(()) => info!("copied pinned image to clipboard"),
        Err(err) => error!("clipboard write failed: {err}"),
    }
}

pub fn save_pin(hwnd: HWND, state: &PinState) {
    match save_png_with_dialog(hwnd, &state.frame) {
        Ok(Some(path)) => info!(path = %path.display(), "saved pinned image"),
        Ok(None) => {}
        Err(err) => error!("failed to save pinned image: {err}"),
    }
}

pub unsafe fn enable_click_through(hwnd: HWND, state: &mut PinState) {
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TRANSPARENT.0) as i32);
    state.opacity = state.opacity.min(178);
    state.hovered = false;
    present_layered_pin(hwnd, state, None);
    CLICK_THROUGH_HWNDS.with(|v| v.borrow_mut().push(hwnd));
}

pub unsafe fn toggle_collapse(hwnd: HWND, state: &mut PinState) {
    state.collapsed = !state.collapsed;
    let mut rc = RECT::default();
    let pos = if GetWindowRect(hwnd, &mut rc).is_ok() {
        Some(POINT {
            x: rc.left,
            y: rc.top,
        })
    } else {
        None
    };
    present_layered_pin(hwnd, state, pos);
}

pub unsafe fn rotate_pin_cw(hwnd: HWND, state: &mut PinState) {
    if let Some(new_frame) = rotate_frame_cw(&state.frame) {
        state.frame = new_frame;
        state.image_id = 0;
        if !state.collapsed {
            resize_centered(hwnd, state);
        } else {
            present_layered_pin(hwnd, state, None);
        }
    }
}

pub unsafe fn rotate_pin_ccw(hwnd: HWND, state: &mut PinState) {
    if let Some(new_frame) = rotate_frame_ccw(&state.frame) {
        state.frame = new_frame;
        state.image_id = 0;
        if !state.collapsed {
            resize_centered(hwnd, state);
        } else {
            present_layered_pin(hwnd, state, None);
        }
    }
}

pub unsafe fn flip_pin_horizontal(hwnd: HWND, state: &mut PinState) {
    flip_frame_horizontal(&mut state.frame);
    state.image_id = 0;
    present_layered_pin(hwnd, state, None);
}

pub unsafe fn flip_pin_vertical(hwnd: HWND, state: &mut PinState) {
    flip_frame_vertical(&mut state.frame);
    state.image_id = 0;
    present_layered_pin(hwnd, state, None);
}

pub unsafe fn resize_centered(hwnd: HWND, state: &PinState) {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        present_layered_pin(hwnd, state, None);
        return;
    }
    let m = state.metrics();
    let (img_w, img_h) = state.display_image_size();
    let new_w = m.total_w(img_w);
    let new_h = m.total_h(img_h);
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    present_layered_pin(
        hwnd,
        state,
        Some(POINT {
            x: cx - new_w / 2,
            y: cy - new_h / 2,
        }),
    );
}
