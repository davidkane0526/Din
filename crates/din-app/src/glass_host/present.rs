//! 把标题栏、内容与子控件合成后上屏。

use super::canvas::{copy_into, dib_info, round_corners, DibCanvas, Pixels};
use super::frame::Frame;
use super::{
    key, CARET_VISIBLE, CHROME_FONTS, IN_PRESENT, PANELS, PANEL_CORNER_DIP, PRF_CHECKVISIBLE,
    PRF_CHILDREN, PRF_CLIENT, PRF_ERASEBKGND, PRF_NONCLIENT,
};
use crate::floating_ui::Win32Window;
use crate::material_host::active_palette;
use crate::render::Surface;
use crate::text::{FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::UiPalette;
use din_core::{PhysicalRect, Rgba};
use din_ui_core::caption::{self, caption_button_rect, caption_height, CaptionButton, CaptionLook};
use din_ui_core::window::FloatingWindow;
use std::cell::Cell;
use std::mem::size_of;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
    GetTextMetricsW, GetWindowDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP,
    BLENDFUNCTION, DIB_RGB_COLORS, HDC, HFONT, SRCCOPY, TEXTMETRICW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCaretPos, GetClientRect, GetForegroundWindow, GetIconInfo, GetWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, IsZoomed, SendMessageW,
    UpdateLayeredWindow, GW_CHILD, GW_HWNDNEXT, HICON, ICONINFO, ICON_SMALL, ICON_SMALL2,
    ULW_ALPHA, WM_GETFONT, WM_GETICON, WM_PRINT, WM_PRINTCLIENT,
};

/// 合成整窗位图（自绘标题栏 + 面板客户区 + 子控件截图）并用 `UpdateLayeredWindow` 提交。
pub unsafe fn present(hwnd: HWND, scale: f32) {
    if IsIconic(hwnd).as_bool() || IN_PRESENT.with(Cell::get) {
        return;
    }
    IN_PRESENT.with(|f| f.set(true));
    present_inner(hwnd, scale);
    IN_PRESENT.with(|f| f.set(false));
}

pub unsafe fn present_inner(hwnd: HWND, scale: f32) {
    let mut wr = RECT::default();
    let mut cr = RECT::default();
    if GetWindowRect(hwnd, &mut wr).is_err() || GetClientRect(hwnd, &mut cr).is_err() {
        return;
    }
    let ww = wr.right - wr.left;
    let wh = wr.bottom - wr.top;
    let mut origin = POINT::default();
    let _ = ClientToScreen(hwnd, &mut origin);
    let cx = origin.x - wr.left;
    let cy = origin.y - wr.top;
    let cw = cr.right - cr.left;
    let ch = cr.bottom - cr.top;

    let Some(mut win) = DibCanvas::new(ww, wh) else {
        return;
    };
    let palette = active_palette(caption_translucent(hwnd));
    let zoomed = IsZoomed(hwnd).as_bool();

    // 1) 面板客户区：让面板把平时 WM_PAINT 的内容画进离屏 DC。
    print_content(hwnd, &mut win, (cx, cy), (cw, ch));

    // 2) 子控件（EDIT 等）：WM_PRINT 截图后不透明地贴回，并补画光标。
    let clip = (cx, cy, cx + cw, cy + ch);
    let mut child = GetWindow(hwnd, GW_CHILD).unwrap_or_default();
    while !child.0.is_null() {
        if IsWindowVisible(child).as_bool() {
            compose_child(
                &mut win,
                (wr.left, wr.top),
                child,
                clip,
                palette.edit_fg_colorref,
            );
        }
        child = GetWindow(child, GW_HWNDNEXT).unwrap_or_default();
    }

    // 3) 自绘标题栏。
    let title_run = draw_caption(hwnd, &mut win, scale, zoomed, &palette);

    // 4) 圆角与描边（最大化时贴边，不做圆角）。
    let radius = if zoomed {
        0
    } else {
        (PANEL_CORNER_DIP * scale).round() as i32
    };
    round_corners(win.pixels(), ww, wh, radius);
    if radius > 0 {
        let mut surface = Surface::new_premultiplied(ww as usize, wh as usize, win.pixels());
        surface.stroke_rounded_rect(
            PhysicalRect::new(0, 0, ww as u32, wh as u32),
            radius as f32,
            1.0,
            palette.border,
        );
    }

    // 5) 标题文字最后画，按预乘灰度抗锯齿写进位图。
    draw_title(&win, scale, &title_run);
    crate::ui_snapshot::dump(hwnd, ww, wh, win.pixels(), true);

    let pt_dst = POINT {
        x: wr.left,
        y: wr.top,
    };
    let size = SIZE { cx: ww, cy: wh };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        Some(&pt_dst),
        Some(&size),
        win.dc,
        Some(&pt_src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

/// 标题栏底色是否半透明：伴生玻璃或 DWM 材质会从背后透出来。
pub fn caption_translucent(hwnd: HWND) -> bool {
    PANELS.with(|m| {
        m.borrow()
            .get(&key(hwnd))
            .is_some_and(|st| st.active == Frame::Layered || st.translucent)
    })
}

/// 让面板把 `size` 大小的内容画进离屏 DC，再贴到整窗位图的 `at`。
pub unsafe fn print_content(hwnd: HWND, win: &mut DibCanvas, at: (i32, i32), size: (i32, i32)) {
    let Some(mut content) = DibCanvas::new(size.0, size.1) else {
        return;
    };
    SendMessageW(
        hwnd,
        WM_PRINTCLIENT,
        WPARAM(content.dc.0 as usize),
        LPARAM(PRF_CLIENT),
    );
    let (ww, wh) = (win.width, win.height);
    let src = Pixels {
        data: content.pixels(),
        width: size.0,
        height: size.1,
    };
    copy_into(win.pixels(), ww, wh, &src, at, (0, 0, ww, wh), false);
}

/// 标准窗口模式：合成标题栏 + 内容并贴到窗口 DC。子控件由系统自己画，不参与合成。
pub unsafe fn paint_standard(hwnd: HWND, hdc: HDC, scale: f32) {
    let mut cr = RECT::default();
    if IN_PRESENT.with(Cell::get) || GetClientRect(hwnd, &mut cr).is_err() {
        return;
    }
    let (w, h) = (cr.right, cr.bottom);
    let Some(mut win) = DibCanvas::new(w, h) else {
        return;
    };
    let cap = caption_height(scale);
    let translucent = caption_translucent(hwnd);
    let palette = active_palette(translucent);
    print_content(hwnd, &mut win, (0, cap), (w, h - cap));
    let title_run = draw_caption(hwnd, &mut win, scale, IsZoomed(hwnd).as_bool(), &palette);
    draw_title(&win, scale, &title_run);
    crate::ui_snapshot::dump(hwnd, w, h, win.pixels(), translucent);
    let _ = BitBlt(hdc, 0, 0, w, h, win.dc, 0, 0, SRCCOPY);
}

/// 画标题栏底色、按钮与图标，返回留到最后再画的标题文字。
pub unsafe fn draw_caption(
    hwnd: HWND,
    win: &mut DibCanvas,
    scale: f32,
    zoomed: bool,
    palette: &UiPalette,
) -> TextRun {
    let (ww, wh) = (win.width, win.height);
    let active = GetForegroundWindow() == hwnd;
    let cap = caption_height(scale).min(wh);
    let mut look = CaptionLook {
        active,
        maximized: zoomed,
        ..Default::default()
    };
    PANELS.with(|m| {
        if let Some(st) = m.borrow().get(&key(hwnd)) {
            look.hover = st.hover;
            look.pressed = st.pressed;
        }
    });
    let mut surface = Surface::new_premultiplied(ww as usize, wh as usize, win.pixels());
    caption::draw_caption(&mut surface, ww, cap, scale, &look, palette);
    let icon_size = (16.0 * scale).round() as i32;
    let pad = (12.0 * scale).round() as i32;
    let icon_drawn = draw_window_icon(&mut surface, hwnd, (pad, (cap - icon_size) / 2), icon_size);
    let text_x = if icon_drawn {
        pad + icon_size + (8.0 * scale).round() as i32
    } else {
        pad
    };
    let buttons_left = caption_button_rect(CaptionButton::Minimize, ww, scale).x;
    TextRun {
        x: text_x,
        y: 0,
        width: (buttons_left - text_x - pad).max(0),
        height: cap,
        text: window_title(hwnd),
        style: TextStyle::UiBody,
        align: TextAlign::LeftEllipsis,
        color: if active {
            palette.text_primary
        } else {
            palette.text_muted
        },
    }
}

/// 标题文字按预乘灰度抗锯齿写进位图。
pub unsafe fn draw_title(win: &DibCanvas, scale: f32, run: &TextRun) {
    let font_key = (scale * 100.0).round() as u32;
    CHROME_FONTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let fonts = cache.entry(font_key).or_insert_with(|| FontSet::new(scale));
        fonts.draw_runs_premultiplied(win.dc, std::slice::from_ref(run));
    });
}

pub unsafe fn window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd).max(0) as usize;
    if len == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len + 1];
    let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
    String::from_utf16_lossy(&buf[..n.min(len)])
}

/// 把窗口小图标（32 位带 Alpha）画到标题栏。成功返回 true。
pub unsafe fn draw_window_icon(
    surface: &mut Surface<'_>,
    hwnd: HWND,
    at: (i32, i32),
    size: i32,
) -> bool {
    let get =
        |kind: u32| HICON(SendMessageW(hwnd, WM_GETICON, WPARAM(kind as usize), LPARAM(0)).0 as _);
    let mut icon = get(ICON_SMALL2);
    if icon.is_invalid() {
        icon = get(ICON_SMALL);
    }
    if icon.is_invalid() {
        return false;
    }
    let mut info = ICONINFO::default();
    if GetIconInfo(icon, &mut info).is_err() {
        return false;
    }
    let mut drawn = false;
    if !info.hbmColor.is_invalid() {
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            info.hbmColor,
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        );
        if got > 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
            let (iw, ih) = (bm.bmWidth, bm.bmHeight);
            let mut bmi = dib_info(iw, ih);
            let mut px = vec![0u8; (iw as usize) * (ih as usize) * 4];
            let dc = CreateCompatibleDC(None);
            if !dc.is_invalid() {
                let rows = GetDIBits(
                    dc,
                    info.hbmColor,
                    0,
                    ih as u32,
                    Some(px.as_mut_ptr().cast()),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                let _ = DeleteDC(dc);
                if rows == ih && px.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
                    let src = Pixels {
                        data: &px,
                        width: iw,
                        height: ih,
                    };
                    blit_icon_scaled(surface, &src, at, size);
                    drawn = true;
                }
            }
        }
    }
    if !info.hbmColor.is_invalid() {
        let _ = DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(info.hbmMask);
    }
    drawn
}

/// 最近邻缩放（系统小图标通常就是 1:1）并按直通 Alpha 混合。
pub fn blit_icon_scaled(surface: &mut Surface<'_>, src: &Pixels<'_>, at: (i32, i32), size: i32) {
    for dy in 0..size {
        let sy = (((dy as f32 + 0.5) * src.height as f32 / size as f32) as i32).min(src.height - 1);
        for dx in 0..size {
            let sx =
                (((dx as f32 + 0.5) * src.width as f32 / size as f32) as i32).min(src.width - 1);
            let i = ((sy * src.width + sx) * 4) as usize;
            let a = src.data[i + 3];
            if a == 0 {
                continue;
            }
            let c = Rgba::new(src.data[i + 2], src.data[i + 1], src.data[i], a);
            surface.blend_pixel(at.0 + dx, at.1 + dy, c, 1.0);
        }
    }
}

/// 截取一个子控件（不带 Alpha），焦点在其上时补画光标；同时返回它的屏幕矩形。
pub unsafe fn capture_child(child: HWND, caret_colorref: u32) -> Option<(DibCanvas, RECT)> {
    let mut cr = RECT::default();
    if GetWindowRect(child, &mut cr).is_err() {
        return None;
    }
    let w = cr.right - cr.left;
    let h = cr.bottom - cr.top;
    let mut canvas = DibCanvas::new(w, h)?;
    SendMessageW(
        child,
        WM_PRINT,
        WPARAM(canvas.dc.0 as usize),
        LPARAM(PRF_CHECKVISIBLE | PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN),
    );

    if GetFocus() == child && CARET_VISIBLE.with(Cell::get) {
        let mut caret = POINT::default();
        if GetCaretPos(&mut caret).is_ok() {
            let mut client_origin = POINT::default();
            let _ = ClientToScreen(child, &mut client_origin);
            let ox = client_origin.x - cr.left + caret.x;
            let oy = client_origin.y - cr.top + caret.y;
            let caret_h = child_font_height(child).max(8);
            let caret_w = Win32Window(child).scale_factor().round().max(1.0) as i32;
            // COLORREF 是 0x00BBGGRR，位图是 BGRA。
            let color = [
                ((caret_colorref >> 16) & 0xFF) as u8,
                ((caret_colorref >> 8) & 0xFF) as u8,
                (caret_colorref & 0xFF) as u8,
                0xFF,
            ];
            let px = canvas.pixels();
            for yy in oy.max(0)..(oy + caret_h).min(h) {
                for xx in ox.max(0)..(ox + caret_w).min(w) {
                    let i = ((yy * w + xx) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&color);
                }
            }
        }
    }
    Some((canvas, cr))
}

/// 截取一个子控件并不透明地贴进整窗位图。
pub unsafe fn compose_child(
    win: &mut DibCanvas,
    win_origin: (i32, i32),
    child: HWND,
    clip: (i32, i32, i32, i32),
    caret_colorref: u32,
) {
    let Some((mut canvas, cr)) = capture_child(child, caret_colorref) else {
        return;
    };
    let (ww, wh) = (win.width, win.height);
    let src = Pixels {
        data: canvas.pixels(),
        width: cr.right - cr.left,
        height: cr.bottom - cr.top,
    };
    copy_into(
        win.pixels(),
        ww,
        wh,
        &src,
        (cr.left - win_origin.0, cr.top - win_origin.1),
        clip,
        true,
    );
}

/// Mica / Aero 下客户区带 Alpha，GDI 画出来的像素 Alpha 为 0，深色文字会被背后的材质盖掉。
/// 把子控件整个重画成不透明的再贴回去。
pub unsafe fn paint_child_opaque(child: HWND) {
    if !IsWindowVisible(child).as_bool() || IN_PRESENT.with(Cell::get) {
        return;
    }
    IN_PRESENT.with(|f| f.set(true));
    if let Some((mut canvas, _)) = capture_child(child, active_palette(true).edit_fg_colorref) {
        for px in canvas.pixels().as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let (w, h) = (canvas.width, canvas.height);
        let dc = GetWindowDC(child);
        let _ = BitBlt(dc, 0, 0, w, h, canvas.dc, 0, 0, SRCCOPY);
        ReleaseDC(child, dc);
    }
    IN_PRESENT.with(|f| f.set(false));
}

pub unsafe fn child_font_height(child: HWND) -> i32 {
    let font = HFONT(SendMessageW(child, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _);
    let dc = CreateCompatibleDC(None);
    if dc.is_invalid() {
        return 16;
    }
    let prev = (!font.is_invalid()).then(|| SelectObject(dc, font));
    let mut tm = TEXTMETRICW::default();
    let ok = GetTextMetricsW(dc, &mut tm).as_bool();
    if let Some(prev) = prev {
        SelectObject(dc, prev);
    }
    let _ = DeleteDC(dc);
    if ok {
        tm.tmHeight
    } else {
        16
    }
}
