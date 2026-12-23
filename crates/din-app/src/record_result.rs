//! 录屏完成后的结果窗口。
//!
//! 形态对齐飞书的录屏预览窗：独立的可缩放 / 可最大化窗口，标题「编辑录屏」，
//! 画面区展示录屏首帧，底部固定操作条 —— 播放（交给系统播放器）、打开文件夹、
//! 复制到剪贴板（右侧主按钮）。最大化后底部操作条仍在。
//!
//! 刻意不内置视频播放器：接入 Media Foundation 拓扑会显著增大单文件体积，
//! 与 Din 的体积目标冲突。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use din_core::{tr, trf, PhysicalPoint, PhysicalRect, Rgba};
use din_platform::SurfaceRole;
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, RestoreDC, SaveDC, SetViewportOrgEx, HDC, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW,
    SetForegroundWindow, ShowWindow, SystemParametersInfoW, CS_HREDRAW, CS_VREDRAW, SM_CXSCREEN,
    SM_CYSCREEN, SPI_GETWORKAREA, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
};

use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_texts_mode, button_width, mouse_point,
    track_mouse_leave, window_scale_factor, CursorKind, WM_MOUSELEAVE,
};
use crate::material_host::{active_palette, WindowMaterial};
use crate::render::Surface;
use crate::text::{FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::{ACCENT, WHITE};

const CARD_CLASS: windows::core::PCWSTR = w!("Din.RecordResultWindow");
static REGISTER_CARD: Once = Once::new();

/// 窗口初始逻辑尺寸与底部操作条高度（按 DPI 缩放）。
const CARD_W: f32 = 960.0;
const CARD_H: f32 = 620.0;
const BAR_H: f32 = 64.0;

/// 录屏结果窗口的数据来源。
pub struct RecordResult {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub bytes: u64,
    pub frames: u32,
    pub dropped: u32,
    /// 首帧缩略图（BGRA，`width x height`），按窗口等比铺满画面区。
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardAction {
    Play,
    Copy,
    Reveal,
}

struct CardState {
    hwnd: HWND,
    material: WindowMaterial,
    width: i32,
    height: i32,
    scale: f32,
    path: PathBuf,
    name: String,
    meta: String,
    thumbnail: Option<(u32, u32, Vec<u8>)>,
    fonts: FontSet,
    bar_bgra: Vec<u8>,
    hovered: Option<CardAction>,
    tracking: bool,
    copied: bool,
}

thread_local! {
    static ACTIVE_CARD: RefCell<Option<CardState>> = const { RefCell::new(None) };
}

/// 当全局材质或深浅主题变更时，若录屏结果窗已打开则同步刷新背景材质并重绘。
pub fn refresh_material_if_open() {
    let hwnd_opt = ACTIVE_CARD.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.material.refresh();
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn scaled(v: f32, scale: f32) -> i32 {
    (v * scale).round() as i32
}

fn bar_top(st: &CardState) -> i32 {
    st.height - scaled(BAR_H, st.scale)
}

fn bar_rect(st: &CardState) -> PhysicalRect {
    PhysicalRect::new(0, 0, st.width as u32, scaled(BAR_H, st.scale) as u32)
}

fn play_rect(st: &CardState) -> PhysicalRect {
    let size = scaled(34.0, st.scale);
    PhysicalRect::new(
        scaled(16.0, st.scale),
        (scaled(BAR_H, st.scale) - size) / 2,
        size as u32,
        size as u32,
    )
}

fn copy_rect(st: &CardState) -> PhysicalRect {
    let w = button_width(150.0, &[tr!("复制到剪贴板", "Copy to clipboard")], st.scale);
    let h = scaled(34.0, st.scale);
    PhysicalRect::new(
        st.width - w - scaled(16.0, st.scale),
        (scaled(BAR_H, st.scale) - h) / 2,
        w as u32,
        h as u32,
    )
}

fn reveal_rect(st: &CardState) -> PhysicalRect {
    let copy = copy_rect(st);
    let w = button_width(110.0, &[tr!("打开文件夹", "Open folder")], st.scale);
    PhysicalRect::new(
        copy.x - w - scaled(10.0, st.scale),
        copy.y,
        w as u32,
        copy.height,
    )
}

/// 画面区：客户区去掉底部条，缩略图按 16:9 等比居中。
fn stage_rect(st: &CardState) -> PhysicalRect {
    PhysicalRect::new(0, 0, st.width as u32, bar_top(st).max(1) as u32)
}

fn hit_test(st: &CardState, pt: PhysicalPoint) -> Option<CardAction> {
    if bar_top(st) > 0 && pt.y < bar_top(st) {
        return None;
    }
    let local = PhysicalPoint::new(pt.x, pt.y - bar_top(st));
    if play_rect(st).contains(local) {
        return Some(CardAction::Play);
    }
    if copy_rect(st).contains(local) {
        return Some(CardAction::Copy);
    }
    if reveal_rect(st).contains(local) {
        return Some(CardAction::Reveal);
    }
    None
}

fn format_ms(ms: u64) -> String {
    let total = ms / 1000;
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// 显示录屏结果窗口；已有窗口会被替换。
pub fn show(result: RecordResult) {
    close_card();

    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinstance: HINSTANCE = module.into();
    REGISTER_CARD.call_once(|| {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(card_wnd_proc),
            hInstance: hinstance,
            lpszClassName: CARD_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });

    let work = primary_work_area();
    let scale = window_scale_factor(HWND::default());
    let width = scaled(CARD_W, scale).min((work.right - work.left) - scaled(40.0, scale));
    let height = scaled(CARD_H, scale).min((work.bottom - work.top) - scaled(80.0, scale));
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) - height) / 2;

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            CARD_CLASS,
            trw!("编辑录屏", "Screen recording"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(&hinstance),
            None,
        )
    }) else {
        return;
    };

    let name = result
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| result.path.display().to_string());
    let mut meta = trf!(
        "{} · {} · {} 帧",
        "{} · {} · {} frames",
        format_ms(result.duration_ms),
        format_bytes(result.bytes),
        result.frames
    );
    if result.dropped > 0 {
        meta.push_str(&trf!(" · 丢 {} 帧", " · {} dropped", result.dropped));
    }

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let state = CardState {
        hwnd,
        material,
        width,
        height,
        scale,
        path: result.path,
        name,
        meta,
        thumbnail: result.thumbnail,
        fonts: FontSet::new(scale),
        bar_bgra: vec![0u8; width as usize * scaled(BAR_H, scale) as usize * 4],
        hovered: None,
        tracking: false,
        copied: false,
    };
    ACTIVE_CARD.with(|slot| *slot.borrow_mut() = Some(state));

    unsafe {
        apply_window_app_icon(hwnd);
        // 先换成自绘标题栏并备好首帧再显示，不会先闪一下系统标题栏。
        crate::glass_host::prepare_for_show(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    ACTIVE_CARD.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.material.refresh();
        }
    });
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn close_card() {
    let old = ACTIVE_CARD.with(|slot| slot.borrow_mut().take());
    if let Some(st) = old {
        let hwnd = st.hwnd;
        drop(st);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        crate::memory::reclaim_after_transient_close();
    }
}

fn primary_work_area() -> RECT {
    let mut rc = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rc as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if ok && rc.right > rc.left && rc.bottom > rc.top {
        rc
    } else {
        RECT {
            left: 0,
            top: 0,
            right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
            bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
        }
    }
}

fn reveal_in_explorer(path: &Path) {
    let mut arg = String::from("/select,");
    arg.push_str(&path.to_string_lossy());
    let _ = Command::new("explorer.exe").arg(arg).spawn();
}

/// 用系统默认播放器打开成品（不内置播放器以保持单文件体积）。
fn play_external(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// 把文件路径以 `CF_HDROP` 写进剪贴板，可被资源管理器 / 飞书 / 微信粘贴为文件。
fn copy_file_to_clipboard(hwnd: HWND, path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let header = std::mem::size_of::<DROPFILES>();
    let total = header + wide.len() * 2;

    unsafe {
        let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, total) else {
            return false;
        };
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
            return false;
        }
        let drop = ptr as *mut DROPFILES;
        (*drop).pFiles = header as u32;
        (*drop).fWide = true.into();
        std::ptr::copy_nonoverlapping(
            wide.as_ptr().cast::<u8>(),
            (ptr as *mut u8).add(header),
            wide.len() * 2,
        );
        let _ = GlobalUnlock(handle);

        if OpenClipboard(hwnd).is_err() {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_HDROP.0 as u32, HANDLE(handle.0)).is_ok();
        let _ = CloseClipboard();
        if !ok {
            let _ = windows::Win32::Foundation::GlobalFree(handle);
        }
        ok
    }
}

/// 圆角矩形在像素中心处的覆盖率（0..=1），用于给画面四角做抗锯齿裁切。
fn rounded_coverage(px: f32, py: f32, rect: PhysicalRect, r: f32) -> f32 {
    let x0 = rect.x as f32;
    let y0 = rect.y as f32;
    let x1 = x0 + rect.width as f32;
    let y1 = y0 + rect.height as f32;
    let dx = (x0 + r - px).max(px - (x1 - r)).max(0.0);
    let dy = (y0 + r - py).max(py - (y1 - r)).max(0.0);
    if dx <= 0.0 || dy <= 0.0 {
        return 1.0;
    }
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// 画面区：材质底上嵌一块圆角放映区，缩略图等比居中、四角随放映区圆角裁切。
fn blit_stage(st: &mut CardState, hdc: HDC) {
    let stage = stage_rect(st);
    let (w, h) = (stage.width as i32, stage.height as i32);
    if w <= 0 || h <= 0 {
        return;
    }
    let s = st.scale;
    let translucent = st.material.is_translucent();
    let palette = active_palette(translucent);
    let m = scaled(16.0, s);
    let inset = PhysicalRect::new(
        m,
        m,
        (w - 2 * m).max(1) as u32,
        (h - m - scaled(4.0, s)).max(1) as u32,
    );
    let radius = 10.0 * s;
    let letterbox = if palette.is_dark {
        Rgba::new(0x08, 0x0A, 0x0E, 0xB8)
    } else {
        Rgba::new(0x1C, 0x22, 0x30, 0x1E)
    };

    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    {
        let mut surface = if translucent {
            let mut surf = Surface::new_premultiplied(w as usize, h as usize, &mut buf);
            surf.clear_transparent();
            surf
        } else {
            Surface::new(w as usize, h as usize, &mut buf)
        };
        // 与截图历史一致：材质上先铺一层画布色调，再嵌放映区。
        surface.fill_rect(0, 0, w, h, palette.canvas_bg);
        surface.fill_rounded_rect(inset, radius, letterbox);
    }

    if let Some((tw, th, pixels)) = &st.thumbnail {
        let (tw, th) = (*tw as usize, *th as usize);
        if tw > 0 && th > 0 {
            let box_w = inset.width as f32;
            let box_h = inset.height as f32;
            let scale = (box_w / tw as f32).min(box_h / th as f32);
            let dst_w = (tw as f32 * scale).round().max(1.0) as i32;
            let dst_h = (th as f32 * scale).round().max(1.0) as i32;
            let dst_x = inset.x + (inset.width as i32 - dst_w) / 2;
            let dst_y = inset.y + (inset.height as i32 - dst_h) / 2;
            for y in 0..dst_h {
                let by = dst_y + y;
                if by < 0 || by >= h {
                    continue;
                }
                let sy = (y as f32 / scale).min((th - 1) as f32);
                let y0 = sy.floor() as usize;
                let y1 = (y0 + 1).min(th - 1);
                let fy = sy - y0 as f32;
                for x in 0..dst_w {
                    let bx = dst_x + x;
                    if bx < 0 || bx >= w {
                        continue;
                    }
                    let cov = rounded_coverage(bx as f32 + 0.5, by as f32 + 0.5, inset, radius);
                    if cov <= 0.0 {
                        continue;
                    }
                    let sx = (x as f32 / scale).min((tw - 1) as f32);
                    let x0 = sx.floor() as usize;
                    let x1 = (x0 + 1).min(tw - 1);
                    let fx = sx - x0 as f32;
                    let idx = |px: usize, py: usize| (py * tw + px) * 4;
                    let (p00, p10, p01, p11) = (idx(x0, y0), idx(x1, y0), idx(x0, y1), idx(x1, y1));
                    let o = ((by * w + bx) as usize) * 4;
                    for c in 0..3 {
                        let top = pixels[p00 + c] as f32 * (1.0 - fx) + pixels[p10 + c] as f32 * fx;
                        let bottom =
                            pixels[p01 + c] as f32 * (1.0 - fx) + pixels[p11 + c] as f32 * fx;
                        let v = top * (1.0 - fy) + bottom * fy;
                        buf[o + c] = (v * cov + buf[o + c] as f32 * (1.0 - cov))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                    buf[o + 3] = (255.0 * cov + buf[o + 3] as f32 * (1.0 - cov))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    {
        let mut surface = if translucent {
            Surface::new_premultiplied(w as usize, h as usize, &mut buf)
        } else {
            Surface::new(w as usize, h as usize, &mut buf)
        };
        surface.stroke_rounded_rect(inset, radius, (1.0 * s).max(1.0), palette.border);
    }
    blit_surface_with_texts_mode(hdc, w, h, &buf, &st.fonts, &[], translucent);
}

fn render_bar(st: &mut CardState, hdc: HDC) {
    let w = st.width;
    let bar_h = scaled(BAR_H, st.scale);
    let s = st.scale;
    let translucent = st.material.is_translucent();
    let palette = active_palette(translucent);

    if st.bar_bgra.len() < (w as usize) * (bar_h as usize) * 4 {
        st.bar_bgra = vec![0u8; (w as usize) * (bar_h as usize) * 4];
    }

    let play = play_rect(st);
    let copy = copy_rect(st);
    let reveal = reveal_rect(st);

    {
        let mut surface = if translucent {
            let mut surf = Surface::new_premultiplied(w as usize, bar_h as usize, &mut st.bar_bgra);
            surf.clear_transparent();
            surf
        } else {
            Surface::new(w as usize, bar_h as usize, &mut st.bar_bgra)
        };
        surface.replace_rect(0, 0, w, bar_h, palette.header_bg);
        surface.fill_rect(0, 0, w, (1.0 * s).max(1.0) as i32, palette.border);

        // 播放圆钮（点击后交给系统播放器）
        let cx = play.x as f32 + play.width as f32 * 0.5;
        let cy = play.y as f32 + play.height as f32 * 0.5;
        surface.fill_circle(
            cx,
            cy,
            play.width as f32 * 0.5,
            if st.hovered == Some(CardAction::Play) {
                Rgba::new(0x3D, 0x7E, 0xFF, 0xFF)
            } else {
                ACCENT
            },
        );
        // 播放三角：扫描线填充，中间最宽、上下收窄。
        let h = 7.0 * s;
        let rows = (2.0 * h).max(1.0) as i32;
        for i in 0..rows {
            let t = (i as f32 + 0.5) / rows as f32;
            let row_w = h * 1.1 * (1.0 - (2.0 * t - 1.0).abs());
            if row_w < 1.0 {
                continue;
            }
            surface.fill_rect(
                (cx - h * 0.45) as i32,
                (cy - h + t * 2.0 * h) as i32,
                row_w as i32,
                1,
                WHITE,
            );
        }

        if st.hovered == Some(CardAction::Reveal) {
            surface.fill_rounded_rect(reveal, 7.0 * s, palette.hover);
        } else {
            surface.fill_rounded_rect(reveal, 7.0 * s, palette.card_bg);
        }
        surface.stroke_rounded_rect(reveal, 7.0 * s, (1.0 * s).max(1.0), palette.control_border);
        surface.fill_rounded_rect(copy, 7.0 * s, ACCENT);
        let _ = bar_rect(st);
    }

    let text_y = (bar_h - scaled(20.0, s)) / 2;
    let meta = if st.copied {
        tr!("已复制到剪贴板", "Copied to clipboard").to_string()
    } else {
        format!("{} · {}", st.name, st.meta)
    };
    let texts = vec![
        TextRun {
            x: play.x + play.width as i32 + scaled(14.0, s),
            y: text_y,
            width: (reveal.x - play.x - play.width as i32 - scaled(24.0, s)).max(40),
            height: scaled(20.0, s),
            text: meta,
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color: palette.text_muted,
        },
        TextRun {
            x: reveal.x,
            y: text_y,
            width: reveal.width as i32,
            height: scaled(20.0, s),
            text: tr!("打开文件夹", "Open folder").into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: palette.text_primary,
        },
        TextRun {
            x: copy.x,
            y: text_y,
            width: copy.width as i32,
            height: scaled(20.0, s),
            text: tr!("复制到剪贴板", "Copy to clipboard").into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: WHITE,
        },
    ];

    unsafe {
        let saved = SaveDC(hdc);
        let _ = SetViewportOrgEx(hdc, 0, bar_top(st), None);
        blit_surface_with_texts_mode(hdc, w, bar_h, &st.bar_bgra, &st.fonts, &texts, translucent);
        let _ = RestoreDC(hdc, saved);
    }
}

unsafe extern "system" fn card_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                if let Some(st) = slot.as_mut() {
                    blit_stage(st, hdc);
                    render_bar(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下窗口由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            ACTIVE_CARD.with(|slot| match slot.try_borrow_mut() {
                Ok(mut slot) => {
                    if let Some(st) = slot.as_mut() {
                        blit_stage(st, hdc);
                        render_bar(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as i32;
            let h = ((lparam.0) >> 16) as i32;
            if w > 0 && h > 0 {
                ACTIVE_CARD.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    if let Some(st) = slot.as_mut() {
                        st.width = w;
                        st.height = h;
                        st.material.on_resize(w as u32, h as u32, 96.0 * st.scale);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
                // 走默认处理，让客户区重绘一次，避免最大化后残留旧像素。
                let _ = DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            let changed = ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(st) = slot.as_mut() else {
                    return false;
                };
                if !st.tracking {
                    track_mouse_leave(hwnd);
                    st.tracking = true;
                }
                let hit = hit_test(st, pt);
                if st.hovered != hit {
                    st.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = ACTIVE_CARD.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(st) = slot.as_mut() else {
                    return false;
                };
                st.tracking = false;
                let had = st.hovered.is_some();
                st.hovered = None;
                had
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = ACTIVE_CARD.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.hovered.is_some())
            });
            if apply_cursor(if over {
                CursorKind::Hand
            } else {
                CursorKind::Arrow
            }) {
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let action = ACTIVE_CARD.with(|slot| {
                let slot = slot.borrow();
                let st = slot.as_ref()?;
                hit_test(st, pt)
            });
            match action {
                Some(CardAction::Play) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        play_external(&p);
                    }
                }
                Some(CardAction::Reveal) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        reveal_in_explorer(&p);
                    }
                }
                Some(CardAction::Copy) => {
                    let path =
                        ACTIVE_CARD.with(|slot| slot.borrow().as_ref().map(|st| st.path.clone()));
                    if let Some(p) = path {
                        if copy_file_to_clipboard(hwnd, &p) {
                            // 文件已进剪贴板，窗口不再停留；用一条轻提示告知复制成功。
                            close_card();
                            crate::toast::show_pill_toast(
                                tr!("已复制到剪贴板", "Copied to clipboard").into(),
                            );
                        } else {
                            ACTIVE_CARD.with(|slot| {
                                let mut slot = slot.borrow_mut();
                                if let Some(st) = slot.as_mut() {
                                    st.copied = false;
                                    st.meta = tr!(
                                        "复制失败，请用「打开文件夹」",
                                        "Copy failed. Use \"Open folder\" instead."
                                    )
                                    .into();
                                }
                            });
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                None => {}
            }
            LRESULT(0)
        }
        // 仅在结果窗口聚焦时响应 Esc 关闭，避免全局热键拦截其他应用的 Esc。
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_card();
            LRESULT(0)
        }
        WM_CLOSE => {
            close_card();
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
