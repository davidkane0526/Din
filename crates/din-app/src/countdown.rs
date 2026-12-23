//! 录屏开始前的屏幕中央倒计时（3 → 2 → 1）。
//!
//! 无边框、点击穿透、置顶的圆形浮窗：与其他浮窗同一套 DKMaterial 材质，
//! 圆底 + 细描边 + 大号细字数字，外圈一道强调色进度环表示本秒剩余比例。
//! 由 `record_ui` 在进入 / 递减 / 退出倒计时阶段时驱动。

use std::cell::RefCell;
use std::sync::Once;
use std::time::Instant;

use din_core::{tr, PhysicalPoint, PhysicalRect, Rgba};
use din_platform::SurfaceRole;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassW, SetTimer,
    ShowWindow, CS_HREDRAW, CS_VREDRAW, SW_SHOWNOACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::floating_ui::{present_layered_premultiplied, window_scale_factor};
use crate::material_host::{active_palette, WindowMaterial};
use crate::render::Surface;
use crate::text::{FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::ACCENT;

const CLASS: PCWSTR = w!("Din.CountdownWindow");
/// 圆的直径（DIP）。
const SIZE: f32 = 132.0;
const TIMER_TICK: usize = 1;

static REGISTER: Once = Once::new();

struct State {
    hwnd: HWND,
    material: WindowMaterial,
    remaining: u32,
    size: i32,
    scale: f32,
    fonts: FontSet,
    bgra: Vec<u8>,
    since: Instant,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// 在指定屏幕点显示（或更新）倒计时大数字。
pub fn show(remaining: u32, center: PhysicalPoint) {
    let updated = STATE.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.remaining = remaining;
        st.since = Instant::now();
        present(st);
        Some(())
    });
    if updated.is_some() {
        return;
    }

    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinstance: HINSTANCE = module.into();
    REGISTER.call_once(|| {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
    });

    let scale = window_scale_factor(HWND::default());
    let size = (SIZE * scale).round() as i32;
    let x = center.x - size / 2;
    let y = center.y - size / 2;
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            CLASS,
            trw!("Din 倒计时", "Din countdown"),
            WS_POPUP,
            x,
            y,
            size,
            size,
            None,
            None,
            hinstance,
            None,
        )
    }) else {
        tracing::warn!("countdown window creation failed");
        return;
    };

    let material = WindowMaterial::new_floating(hwnd, SurfaceRole::Tooltip, SIZE * 0.5, 24.0, true);
    let mut st = State {
        hwnd,
        material,
        remaining,
        size,
        scale,
        fonts: FontSet::new(scale),
        bgra: vec![0u8; (size as usize) * (size as usize) * 4],
        since: Instant::now(),
    };
    present_at(&mut st, Some((x, y)));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TIMER_TICK, 33, None);
    }
    st.material
        .on_resize(size as u32, size as u32, 96.0 * scale);
    st.material.set_visible(true);
    STATE.with(|slot| *slot.borrow_mut() = Some(st));
}

/// 关闭倒计时窗口（如有）。
pub fn hide() {
    let old = STATE.with(|slot| slot.borrow_mut().take());
    if let Some(mut st) = old {
        st.material.set_visible(false);
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_TICK);
            let _ = DestroyWindow(st.hwnd);
        }
    }
}

/// 材质或主题变化后刷新。
pub fn refresh_material_if_open() {
    STATE.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.material.refresh();
                present(st);
            }
        }
    });
}

fn present(st: &mut State) {
    present_at(st, None);
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba::new(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), l(a.a, b.a))
}

fn present_at(st: &mut State, pos: Option<(i32, i32)>) {
    let n = st.size;
    let s = st.scale;
    let palette = active_palette(st.material.is_translucent());
    // 本秒已过去的比例（0→1），进度环随之收拢。
    let frac = st.since.elapsed().as_secs_f32().clamp(0.0, 1.0);
    {
        let mut surface = Surface::new_premultiplied(n as usize, n as usize, &mut st.bgra);
        surface.clear_transparent();
        let rect = PhysicalRect::new(0, 0, n as u32, n as u32);
        let r = n as f32 * 0.5;
        surface.fill_rounded_rect(rect, r, palette.pill_bg);
        surface.stroke_rounded_rect(rect, r, (1.0 * s).max(1.0), palette.pill_border);

        // 进度环：底环为淡色，剩余部分为强调色，从 12 点方向顺时针。
        let ring_r = r - 9.0 * s;
        let ring_w = (3.0 * s).max(2.0);
        let track = mix(palette.pill_bg, palette.pill_text, 0.22);
        let steps = 120;
        let left = 1.0 - frac;
        for i in 0..steps {
            let t0 = i as f32 / steps as f32;
            let t1 = (i + 1) as f32 / steps as f32;
            let color = if t0 < left { ACCENT } else { track };
            let a0 = -std::f32::consts::FRAC_PI_2 + t0 * std::f32::consts::TAU;
            let a1 = -std::f32::consts::FRAC_PI_2 + t1 * std::f32::consts::TAU;
            surface.draw_line_aa(
                r + ring_r * a0.cos(),
                r + ring_r * a0.sin(),
                r + ring_r * a1.cos(),
                r + ring_r * a1.sin(),
                ring_w,
                color,
            );
        }
    }
    let line_h = (88.0 * s).round() as i32;
    let caption_h = (18.0 * s).round() as i32;
    let texts = vec![
        TextRun {
            x: 0,
            y: (n - line_h) / 2 - (8.0 * s).round() as i32,
            width: n,
            height: line_h,
            text: st.remaining.to_string(),
            style: TextStyle::UiDisplay,
            align: TextAlign::Center,
            color: palette.pill_text,
        },
        TextRun {
            x: 0,
            y: n / 2 + (24.0 * s).round() as i32,
            width: n,
            height: caption_h,
            text: tr!("即将开始录制", "Starting soon").into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: mix(palette.pill_text, palette.pill_bg, 0.35),
        },
    ];
    present_layered_premultiplied(st.hwnd, pos, n, n, &st.bgra, &st.fonts, &texts);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_TICK => {
            STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.since.elapsed().as_secs_f32() <= 1.05 {
                            present(st);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
