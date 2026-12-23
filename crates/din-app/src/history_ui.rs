use std::cell::RefCell;

use din_core::{tr, trf, CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};
use din_platform::{save_png_with_dialog, write_image_to_clipboard, PlatformError, SurfaceRole};
use tracing::error;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, HDC, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetSystemMetrics, RegisterClassW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW,
    MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_texts_mode, button_width,
    draw_modern_button_themed, draw_panel_card_themed, fit_width, mouse_point, track_mouse_leave,
    window_scale_factor, ButtonStyle, ButtonVariant, CursorKind, WM_MOUSELEAVE,
};
use crate::history::HistoryStore;
use crate::material_host::{active_palette, WindowMaterial};
use crate::pin;
use crate::render::Surface;
use crate::text::{FontSet, TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, ACCENT};

const HISTORY_CLASS: windows::core::PCWSTR = w!("Din.HistoryWindow");

struct ThumbImage {
    w: usize,
    h: usize,
    bgra: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryControl {
    Card(usize),
    Refresh,
    ClearAll,
    Pin,
    Copy,
    Save,
    Delete,
}

#[derive(Clone, Copy)]
struct HistoryHit {
    id: HistoryControl,
    rect: PhysicalRect,
}

struct HistoryWinState {
    hwnd: HWND,
    material: WindowMaterial,
    scale: f32,
    width: i32,
    height: i32,
    fonts: FontSet,
    bgra: Vec<u8>,
    store: HistoryStore,
    thumbs: Vec<Option<ThumbImage>>,
    selected: Option<usize>,
    hovered: Option<HistoryControl>,
    scroll_y: i32,
    max_scroll: i32,
    tracking: bool,
    toast: Option<&'static str>,
    hits: Vec<HistoryHit>,
}

thread_local! {
    static HISTORY_WIN: RefCell<Option<HistoryWinState>> = const { RefCell::new(None) };
}

/// 当前历史记录窗口是否处于打开状态。
/// 历史记录里存的来源固定为中文（旧记录也是），显示时再换成当前语言。
fn kind_label(kind: &str) -> &str {
    match kind {
        "复制" => tr!("复制", "Copy"),
        "保存" => tr!("保存", "Save"),
        "贴图" => tr!("贴图", "Pin"),
        other => other,
    }
}

pub fn is_open() -> bool {
    HISTORY_WIN.with(|slot| slot.borrow().is_some())
}

/// 当全局材质或深浅主题变更时，若历史窗口已打开则同步刷新背景材质并重绘。
pub fn refresh_material_if_open() {
    let hwnd_opt = HISTORY_WIN.with(|slot| {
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

/// 界面语言切换后更新窗口标题；重绘由材质刷新统一完成。
pub fn refresh_language_if_open() {
    if let Some(hwnd) = HISTORY_WIN.with(|slot| slot.borrow().as_ref().map(|st| st.hwnd)) {
        unsafe {
            let _ = SetWindowTextW(hwnd, trw!("Din 截图历史", "Din screenshot history"));
        }
    }
}

/// 数据目录迁移或切换后，若历史窗口当前已打开则重新绑定至新目录并刷新视图。
pub fn refresh_if_open() {
    let hwnd_opt = HISTORY_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.store = HistoryStore::open_default();
        reload_store_and_thumbs(st);
        st.toast = None;
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn build_thumbnail(frame: &CapturedFrame, max_w: usize, max_h: usize) -> ThumbImage {
    let sw = frame.width() as usize;
    let sh = frame.height() as usize;
    let ratio = (max_w as f32 / sw.max(1) as f32)
        .min(max_h as f32 / sh.max(1) as f32)
        .min(1.0);
    let tw = ((sw as f32 * ratio).round() as usize).max(1);
    let th = ((sh as f32 * ratio).round() as usize).max(1);
    let mut bgra = vec![0u8; tw * th * 4];
    for y in 0..th {
        let sy = (y * sh / th).min(sh - 1);
        let src_row = sy * sw * 4;
        let dst_row = y * tw * 4;
        for x in 0..tw {
            let sx = (x * sw / tw).min(sw - 1);
            let s_off = src_row + sx * 4;
            let d_off = dst_row + x * 4;
            bgra[d_off..d_off + 4].copy_from_slice(&frame.bgra[s_off..s_off + 4]);
        }
    }
    ThumbImage { w: tw, h: th, bgra }
}

fn reload_store_and_thumbs(st: &mut HistoryWinState) {
    st.store.reload();
    let max_w = (260.0 * st.scale).round() as usize;
    let max_h = (150.0 * st.scale).round() as usize;
    st.thumbs = st
        .store
        .entries()
        .iter()
        .map(|e| HistoryStore::load_frame(&e.path).map(|f| build_thumbnail(&f, max_w, max_h)))
        .collect();
    if st.store.entries().is_empty() {
        st.selected = None;
    } else if st
        .selected
        .is_none_or(|idx| idx >= st.store.entries().len())
    {
        st.selected = Some(0);
    }
    st.scroll_y = 0;
}

/// 打开或前置统一主题自绘的现代化缩略图截图历史中心。
pub fn open_history_window() -> Result<(), PlatformError> {
    let existing = HISTORY_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        HISTORY_WIN.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                reload_store_and_thumbs(st);
                st.toast = None;
            }
        });
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
        return Ok(());
    }

    let hinst = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(history_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: HISTORY_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let scale = window_scale_factor(HWND::default());
    let win_w = ((860.0 * scale).round() as i32).min(sx - 64).max(700);
    let win_h = ((600.0 * scale).round() as i32).min(sy - 80).max(480);
    let x = ((sx - win_w) / 2).max(16);
    let y = ((sy - win_h) / 2).max(16);

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            HISTORY_CLASS,
            trw!("Din 截图历史", "Din screenshot history"),
            // 先隐藏创建：换成自绘标题栏并备好首帧后再显示，不会先闪一下系统标题栏。
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )?
    };
    apply_window_app_icon(hwnd);

    let scale = window_scale_factor(hwnd);
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let mut state = HistoryWinState {
        hwnd,
        material,
        scale,
        width: cw,
        height: ch,
        fonts: FontSet::new(scale),
        bgra: vec![0u8; (cw as usize) * (ch as usize) * 4],
        store: HistoryStore::open_default(),
        thumbs: Vec::new(),
        selected: None,
        hovered: None,
        scroll_y: 0,
        max_scroll: 0,
        tracking: false,
        toast: None,
        hits: Vec::with_capacity(32),
    };
    reload_store_and_thumbs(&mut state);

    HISTORY_WIN.with(|slot| {
        *slot.borrow_mut() = Some(state);
    });

    crate::glass_host::prepare_for_show(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    HISTORY_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.material.on_shown(st.width, st.height, st.scale);
        }
    });
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
    Ok(())
}

fn blit_thumb_clipped(
    dst: &mut [u8],
    dst_size: (usize, usize),
    thumb: &ThumbImage,
    pos: PhysicalPoint,
    clip_y: (i32, i32),
) {
    let (dst_w, dst_h) = dst_size;
    let (clip_top, clip_bottom) = clip_y;
    for ty in 0..thumb.h {
        let py = pos.y + ty as i32;
        if py < clip_top || py >= clip_bottom || py < 0 || py >= dst_h as i32 {
            continue;
        }
        let src_row = ty * thumb.w * 4;
        let dst_row = py as usize * dst_w * 4;
        for tx in 0..thumb.w {
            let px = pos.x + tx as i32;
            if px < 0 || px >= dst_w as i32 {
                continue;
            }
            let s_off = src_row + tx * 4;
            let d_off = dst_row + px as usize * 4;
            dst[d_off] = thumb.bgra[s_off];
            dst[d_off + 1] = thumb.bgra[s_off + 1];
            dst[d_off + 2] = thumb.bgra[s_off + 2];
            dst[d_off + 3] = 255;
        }
    }
}

fn render_history(st: &mut HistoryWinState, hdc: HDC) {
    let w = st.width;
    let h = st.height;
    if w <= 0 || h <= 0 {
        return;
    }
    let need = (w as usize) * (h as usize) * 4;
    if st.bgra.len() != need {
        st.bgra.resize(need, 0);
    }

    let pt = PanelTheme::for_scale(st.scale);
    let s = pt.scale;
    let translucent = st.material.is_translucent();
    let palette = active_palette(translucent);
    let header_h = (60.0 * s).round() as i32;
    let footer_h = (66.0 * s).round() as i32;
    let pad = (22.0 * s).round() as i32;
    st.hits.clear();
    let mut texts = Vec::with_capacity(48);

    // 1. 画布主体背景 + 缩略图卡片网格
    let cols = if w >= (760.0 * s).round() as i32 {
        3
    } else {
        2
    };
    let gap = (16.0 * s).round() as i32;
    let card_w = ((w - pad * 2 - gap * (cols - 1)) / cols).max(160);
    let thumb_stage_h = (138.0 * s).round() as i32;
    let card_meta_h = (42.0 * s).round() as i32;
    let card_h = thumb_stage_h + card_meta_h;
    let mut thumb_blits: Vec<(usize, i32, i32)> = Vec::new();

    {
        let mut surface = if translucent {
            let mut surf = Surface::new_premultiplied(w as usize, h as usize, &mut st.bgra);
            surf.clear_transparent();
            surf
        } else {
            Surface::new(w as usize, h as usize, &mut st.bgra)
        };
        surface.fill_rect(0, 0, w, h, palette.canvas_bg);

        let entries = st.store.entries();
        if entries.is_empty() {
            let empty_rc = PhysicalRect::new(
                pad,
                header_h + pad,
                (w - pad * 2).max(200) as u32,
                (h - header_h - footer_h - pad * 2).max(120) as u32,
            );
            draw_panel_card_themed(&mut surface, empty_rc, pt, &palette);
            texts.push(TextRun {
                x: empty_rc.x,
                y: empty_rc.y,
                width: empty_rc.width as i32,
                height: empty_rc.height as i32,
                text: tr!(
                    "暂无截图历史记录（按 F1 完成复制、保存或贴图后会自动归档）",
                    "No screenshots yet. Press F1, then copy, save or pin to add one here."
                )
                .into(),
                style: TextStyle::UiBody,
                align: TextAlign::Center,
                color: palette.text_hint,
            });
            st.max_scroll = 0;
        } else {
            let rows = (entries.len() as i32 + cols - 1) / cols;
            let total_h = pad * 2 + rows * card_h + (rows - 1).max(0) * gap;
            let view_h = (h - header_h - footer_h).max(1);
            st.max_scroll = (total_h - view_h).max(0);
            st.scroll_y = st.scroll_y.clamp(0, st.max_scroll);

            for (i, entry) in entries.iter().enumerate() {
                let col = (i as i32) % cols;
                let row = (i as i32) / cols;
                let cx = pad + col * (card_w + gap);
                let cy = header_h + pad + row * (card_h + gap) - st.scroll_y;
                if cy + card_h < header_h || cy > h - footer_h {
                    continue;
                }

                let card_rc = PhysicalRect::new(cx, cy, card_w as u32, card_h as u32);
                let is_sel = st.selected == Some(i);
                let is_hov = st.hovered == Some(HistoryControl::Card(i));
                surface.fill_rounded_rect(card_rc, 10.0 * s, palette.card_bg);

                let stage_pad = (8.0 * s).round() as i32;
                let stage_rc = PhysicalRect::new(
                    cx + stage_pad,
                    cy + stage_pad,
                    (card_w - stage_pad * 2).max(40) as u32,
                    (thumb_stage_h - stage_pad).max(40) as u32,
                );
                surface.fill_rounded_rect(stage_rc, 7.0 * s, palette.hover);

                if let Some(Some(thumb)) = st.thumbs.get(i) {
                    let tx = stage_rc.x + (stage_rc.width as i32 - thumb.w as i32) / 2;
                    let ty = stage_rc.y + (stage_rc.height as i32 - thumb.h as i32) / 2;
                    thumb_blits.push((i, tx, ty));
                }

                let border_c = if is_sel {
                    ACCENT
                } else if is_hov {
                    Rgba::new(0x9E, 0xC2, 0xF5, 0xFF)
                } else {
                    palette.border
                };
                surface.stroke_rounded_rect(
                    card_rc,
                    10.0 * s,
                    if is_sel { 2.0 * s } else { 1.0 },
                    border_c,
                );

                // 卡片底部来源标签 + 尺寸
                let meta_y = cy + thumb_stage_h;
                let badge_w = (46.0 * s).round() as i32;
                let badge_h = (22.0 * s).round() as i32;
                let badge_rc = PhysicalRect::new(
                    cx + stage_pad + (2.0 * s).round() as i32,
                    meta_y + (card_meta_h - badge_h) / 2,
                    badge_w as u32,
                    badge_h as u32,
                );
                surface.fill_rounded_rect(badge_rc, 5.0 * s, palette.active_bg);
                if meta_y >= header_h && meta_y + card_meta_h <= h - footer_h {
                    texts.push(TextRun {
                        x: badge_rc.x,
                        y: badge_rc.y,
                        width: badge_w,
                        height: badge_h,
                        text: kind_label(&entry.kind).into(),
                        style: TextStyle::UiCaption,
                        align: TextAlign::Center,
                        color: ACCENT,
                    });
                    texts.push(TextRun {
                        x: badge_rc.right() + (8.0 * s).round() as i32,
                        y: meta_y,
                        width: (cx + card_w
                            - stage_pad
                            - badge_rc.right()
                            - (8.0 * s).round() as i32)
                            .max(60),
                        height: card_meta_h,
                        text: format!("{} × {}", entry.width, entry.height),
                        style: TextStyle::UiSemibold,
                        align: TextAlign::LeftEllipsis,
                        color: palette.text_primary,
                    });
                }

                // 仅在可视区域内注册卡片命中
                let vis_top = cy.max(header_h);
                let vis_bot = (cy + card_h).min(h - footer_h);
                if vis_bot > vis_top {
                    st.hits.push(HistoryHit {
                        id: HistoryControl::Card(i),
                        rect: PhysicalRect::new(
                            cx,
                            vis_top,
                            card_w as u32,
                            (vis_bot - vis_top) as u32,
                        ),
                    });
                }
            }
        }
    }

    // 2. 将真实缩略图像素贴入各预览槽位（自动裁剪在顶栏与底栏之间）
    for (idx, tx, ty) in thumb_blits {
        if let Some(Some(thumb)) = st.thumbs.get(idx) {
            blit_thumb_clipped(
                &mut st.bgra,
                (w as usize, h as usize),
                thumb,
                PhysicalPoint::new(tx, ty),
                (header_h, h - footer_h),
            );
        }
    }

    // 3. 绘制固定顶栏与底栏（覆盖滚出视口的卡片边缘）
    {
        let mut surface = if translucent {
            Surface::new_premultiplied(w as usize, h as usize, &mut st.bgra)
        } else {
            Surface::new(w as usize, h as usize, &mut st.bgra)
        };

        // 顶栏
        surface.replace_rect(0, 0, w, header_h, palette.header_bg);
        surface.fill_rect(0, header_h - 1, w, 1, palette.border);
        let title = tr!("截图历史", "Screenshot history");
        // 标题后面紧跟条数胶囊：中文固定在 108 DIP 处，英文标题更长，跟着标题宽度走。
        let count_x = fit_width(
            (108.0 * s).round() as i32,
            &[title],
            TextStyle::UiTitle,
            14.0,
            s,
        );
        let title_w = count_x.max((130.0 * s).round() as i32);
        texts.push(TextRun {
            x: pad,
            y: 0,
            width: title_w,
            height: header_h,
            text: title.into(),
            style: TextStyle::UiTitle,
            align: TextAlign::Left,
            color: palette.text_primary,
        });

        let count_text = trf!("共 {} 条", "{} items", st.store.entries().len());
        let cnt_w = fit_width(
            (72.0 * s).round() as i32,
            &[&count_text],
            TextStyle::UiCaption,
            20.0,
            s,
        );
        let cnt_h = (24.0 * s).round() as i32;
        let cnt_rc = PhysicalRect::new(
            pad + count_x,
            (header_h - cnt_h) / 2,
            cnt_w as u32,
            cnt_h as u32,
        );
        surface.fill_rounded_rect(cnt_rc, cnt_h as f32 * 0.5, palette.hover);
        texts.push(TextRun {
            x: cnt_rc.x,
            y: cnt_rc.y,
            width: cnt_w,
            height: cnt_h,
            text: count_text,
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: palette.text_hint,
        });

        if let Some(toast) = st.toast {
            let toast = format!("✓ {toast}");
            let tw = fit_width(
                (138.0 * s).round() as i32,
                &[&toast],
                TextStyle::UiCaption,
                20.0,
                s,
            );
            let th = (24.0 * s).round() as i32;
            let tr = PhysicalRect::new(
                cnt_rc.right() + (12.0 * s).round() as i32,
                (header_h - th) / 2,
                tw as u32,
                th as u32,
            );
            surface.fill_rounded_rect(tr, th as f32 * 0.5, palette.success_soft);
            texts.push(TextRun {
                x: tr.x,
                y: tr.y,
                width: tw,
                height: th,
                text: toast,
                style: TextStyle::UiCaption,
                align: TextAlign::Center,
                color: palette.success_text,
            });
        }

        let clear_w = button_width(96.0, &[tr!("清空全部", "Clear all")], s);
        let ref_w = button_width(76.0, &[tr!("刷新", "Refresh")], s);
        let btn_y = (header_h - pt.btn_h) / 2;
        let clear_rc = PhysicalRect::new(w - pad - clear_w, btn_y, clear_w as u32, pt.btn_h as u32);
        let ref_rc = PhysicalRect::new(
            clear_rc.x - (10.0 * s).round() as i32 - ref_w,
            btn_y,
            ref_w as u32,
            pt.btn_h as u32,
        );
        draw_modern_button_themed(
            &mut surface,
            ref_rc,
            tr!("刷新", "Refresh"),
            ButtonStyle {
                variant: ButtonVariant::Secondary,
                hovered: st.hovered == Some(HistoryControl::Refresh),
                disabled: false,
            },
            pt,
            &palette,
            &mut texts,
        );
        draw_modern_button_themed(
            &mut surface,
            clear_rc,
            tr!("清空全部", "Clear all"),
            ButtonStyle {
                variant: ButtonVariant::Danger,
                hovered: st.hovered == Some(HistoryControl::ClearAll),
                disabled: st.store.entries().is_empty(),
            },
            pt,
            &palette,
            &mut texts,
        );
        st.hits.push(HistoryHit {
            id: HistoryControl::Refresh,
            rect: ref_rc,
        });
        st.hits.push(HistoryHit {
            id: HistoryControl::ClearAll,
            rect: clear_rc,
        });

        // 底栏
        let fy = h - footer_h;
        surface.replace_rect(0, fy, w, footer_h, palette.header_bg);
        surface.fill_rect(0, fy, w, 1, palette.border);

        let has_sel = st.selected.is_some_and(|i| i < st.store.entries().len());
        let info_str = if let Some(entry) = st.selected.and_then(|i| st.store.entries().get(i)) {
            trf!(
                "已选 [{}] {} × {} · 双击缩略图可快速贴图",
                "Selected [{}] {} × {} · Double-click to pin",
                kind_label(&entry.kind),
                entry.width,
                entry.height
            )
        } else {
            tr!("点击缩略图选中记录", "Click a thumbnail to select it").to_string()
        };

        let del_w = button_width(76.0, &[tr!("删除", "Delete")], s);
        let save_w = button_width(108.0, &[tr!("另存为 PNG", "Save as PNG")], s);
        let copy_w = button_width(96.0, &[tr!("复制图片", "Copy image")], s);
        let pin_w = button_width(104.0, &[tr!("重新贴图", "Pin again")], s);
        let b_gap = (10.0 * s).round() as i32;
        let by = fy + (footer_h - pt.btn_h) / 2;

        let del_rc = PhysicalRect::new(w - pad - del_w, by, del_w as u32, pt.btn_h as u32);
        let save_rc = PhysicalRect::new(
            del_rc.x - b_gap - save_w,
            by,
            save_w as u32,
            pt.btn_h as u32,
        );
        let copy_rc = PhysicalRect::new(
            save_rc.x - b_gap - copy_w,
            by,
            copy_w as u32,
            pt.btn_h as u32,
        );
        let pin_rc =
            PhysicalRect::new(copy_rc.x - b_gap - pin_w, by, pin_w as u32, pt.btn_h as u32);

        texts.push(TextRun {
            x: pad,
            y: fy,
            width: (pin_rc.x - pad - (14.0 * s).round() as i32).max(80),
            height: footer_h,
            text: info_str,
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color: palette.text_hint,
        });

        draw_modern_button_themed(
            &mut surface,
            pin_rc,
            tr!("重新贴图", "Pin again"),
            ButtonStyle {
                variant: ButtonVariant::Primary,
                hovered: st.hovered == Some(HistoryControl::Pin),
                disabled: !has_sel,
            },
            pt,
            &palette,
            &mut texts,
        );
        draw_modern_button_themed(
            &mut surface,
            copy_rc,
            tr!("复制图片", "Copy image"),
            ButtonStyle {
                variant: ButtonVariant::Secondary,
                hovered: st.hovered == Some(HistoryControl::Copy),
                disabled: !has_sel,
            },
            pt,
            &palette,
            &mut texts,
        );
        draw_modern_button_themed(
            &mut surface,
            save_rc,
            tr!("另存为 PNG", "Save as PNG"),
            ButtonStyle {
                variant: ButtonVariant::Secondary,
                hovered: st.hovered == Some(HistoryControl::Save),
                disabled: !has_sel,
            },
            pt,
            &palette,
            &mut texts,
        );
        draw_modern_button_themed(
            &mut surface,
            del_rc,
            tr!("删除", "Delete"),
            ButtonStyle {
                variant: ButtonVariant::Danger,
                hovered: st.hovered == Some(HistoryControl::Delete),
                disabled: !has_sel,
            },
            pt,
            &palette,
            &mut texts,
        );

        st.hits.push(HistoryHit {
            id: HistoryControl::Pin,
            rect: pin_rc,
        });
        st.hits.push(HistoryHit {
            id: HistoryControl::Copy,
            rect: copy_rc,
        });
        st.hits.push(HistoryHit {
            id: HistoryControl::Save,
            rect: save_rc,
        });
        st.hits.push(HistoryHit {
            id: HistoryControl::Delete,
            rect: del_rc,
        });
    }

    blit_surface_with_texts_mode(hdc, w, h, &st.bgra, &st.fonts, &texts, translucent);
}

fn hit_history(hits: &[HistoryHit], pt: PhysicalPoint) -> Option<HistoryControl> {
    hits.iter()
        .rev()
        .find(|h| h.rect.contains(pt))
        .map(|h| h.id)
}

fn load_selected_frame(st: &HistoryWinState) -> Option<CapturedFrame> {
    let idx = st.selected?;
    let entry = st.store.entries().get(idx)?;
    HistoryStore::load_frame(&entry.path)
}

unsafe extern "system" fn history_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let s = HISTORY_WIN
                .with(|slot| slot.borrow().as_ref().map(|st| st.scale))
                .unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (680.0 * s).round() as i32;
            mmi.ptMinTrackSize.y = (460.0 * s).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as i16 as i32;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if nw > 0 && nh > 0 {
                        st.width = nw;
                        st.height = nh;
                        st.material.on_resize(nw as u32, nh as u32, 96.0 * st.scale);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    render_history(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            HISTORY_WIN.with(|slot| match slot.try_borrow_mut() {
                Ok(mut st) => {
                    if let Some(st) = st.as_mut() {
                        render_history(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if !st.tracking {
                        track_mouse_leave(hwnd);
                        st.tracking = true;
                    }
                    let next = hit_history(&st.hits, pt);
                    if next != st.hovered {
                        st.hovered = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.tracking = false;
                    if st.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = HISTORY_WIN.with(|slot| {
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
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            HISTORY_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let step = (56.0 * st.scale).round() as i32;
                    let next = (st.scroll_y - delta.signum() * step).clamp(0, st.max_scroll);
                    if next != st.scroll_y {
                        st.scroll_y = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let pt = mouse_point(lparam);
            let frame = HISTORY_WIN.with(|slot| {
                let mut borrow = slot.borrow_mut();
                let st = borrow.as_mut()?;
                if let Some(HistoryControl::Card(i)) = hit_history(&st.hits, pt) {
                    st.selected = Some(i);
                    return load_selected_frame(st);
                }
                None
            });
            if let Some(f) = frame {
                if let Err(err) = pin::spawn_pin_window(f) {
                    error!("failed to pin history image: {err}");
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let action = HISTORY_WIN.with(|slot| {
                let mut borrow = slot.borrow_mut();
                let st = borrow.as_mut()?;
                let hit = hit_history(&st.hits, pt)?;
                match hit {
                    HistoryControl::Card(i) => {
                        st.selected = Some(i);
                        st.toast = None;
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::Refresh => {
                        reload_store_and_thumbs(st);
                        st.toast = Some(tr!("已刷新历史列表", "History refreshed"));
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::ClearAll => {
                        st.store.clear();
                        st.thumbs.clear();
                        st.selected = None;
                        st.toast = Some(tr!("已清空历史记录", "History cleared"));
                        let _ = InvalidateRect(hwnd, None, false);
                        None
                    }
                    HistoryControl::Delete => {
                        if let Some(idx) = st.selected {
                            if let Some(id) = st.store.entries().get(idx).map(|e| e.id) {
                                st.store.delete(id);
                                if idx < st.thumbs.len() {
                                    st.thumbs.remove(idx);
                                }
                                if st.store.entries().is_empty() {
                                    st.selected = None;
                                } else {
                                    st.selected = Some(idx.min(st.store.entries().len() - 1));
                                }
                                st.toast = Some(tr!("已删除选中记录", "Screenshot deleted"));
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        None
                    }
                    HistoryControl::Pin | HistoryControl::Copy | HistoryControl::Save => {
                        load_selected_frame(st).map(|f| (hit, f))
                    }
                }
            });

            if let Some((act, frame)) = action {
                match act {
                    HistoryControl::Pin => {
                        if let Err(err) = pin::spawn_pin_window(frame) {
                            error!("failed to pin history image: {err}");
                        }
                    }
                    HistoryControl::Copy => {
                        if let Err(err) = write_image_to_clipboard(&frame) {
                            error!("failed to copy history image: {err}");
                        } else {
                            HISTORY_WIN.with(|slot| {
                                if let Some(st) = slot.borrow_mut().as_mut() {
                                    st.toast = Some(tr!("已复制到剪贴板", "Copied to clipboard"));
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            });
                        }
                    }
                    HistoryControl::Save => {
                        if let Err(err) = save_png_with_dialog(hwnd, &frame) {
                            error!("failed to save history image: {err}");
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            HISTORY_WIN.with(|slot| {
                slot.borrow_mut().take();
            });
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
