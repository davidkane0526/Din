//! 界面文字。

use super::super::{TextAlign, TextRun, TextStyle, WEIGHT_SEMI_BOLD};
use super::engine::{end_draw, with_dwrite};
use super::layout::measure_text_width;
use super::{rgba_to_d2d, TEXT_AUDIT};
use din_core::Rgba;
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, DrawTextW, GetCurrentObject, GetObjectW, SelectObject, SetBkMode,
    SetTextColor, BACKGROUND_MODE, BITMAP, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOCLIP, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OBJ_BITMAP, OUT_DEFAULT_PRECIS, TRANSPARENT,
};

/// 查询当前内存 DC 选入位图的宽高；若无法查询则返回 `None`。
pub unsafe fn dc_bitmap_size(hdc: HDC) -> Option<(i32, i32)> {
    let hbmp = GetCurrentObject(hdc, OBJ_BITMAP);
    if hbmp.0.is_null() {
        return None;
    }
    let mut bm = BITMAP::default();
    let n = GetObjectW(
        hbmp,
        size_of::<BITMAP>() as i32,
        Some((&mut bm as *mut BITMAP).cast()),
    );
    if n > 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
        Some((bm.bmWidth, bm.bmHeight))
    } else {
        None
    }
}

/// 将空间上邻近的 `TextRun` 聚类成少量局部绑定矩形，避免 4K 蒙层上跨屏两点强行绑定全屏 DC。
pub fn cluster_run_bounds(
    runs: &[TextRun],
    dc_size: Option<(i32, i32)>,
) -> Vec<(RECT, Vec<usize>)> {
    let mut clusters: Vec<(RECT, Vec<usize>)> = Vec::with_capacity(4);
    for (idx, run) in runs.iter().enumerate() {
        if run.text.is_empty() {
            continue;
        }
        let (pad_l, pad_r) = match run.align {
            TextAlign::LeftEllipsis => (2, 2),
            TextAlign::Left => (4, 24),
            TextAlign::Center => (20, 20),
        };
        let mut r = RECT {
            left: run.x - pad_l,
            top: run.y - 6,
            right: run.x + run.width.max(1) + pad_r,
            bottom: run.y + run.height.max(1) + 6,
        };
        if let Some((w, h)) = dc_size {
            r.left = r.left.clamp(0, w);
            r.top = r.top.clamp(0, h);
            r.right = r.right.clamp(r.left, w);
            r.bottom = r.bottom.clamp(r.top, h);
            if r.right <= r.left || r.bottom <= r.top {
                continue;
            }
        }
        clusters.push((r, vec![idx]));
    }

    const MERGE_GAP: i32 = 64;
    let mut changed = true;
    while changed && clusters.len() > 1 {
        changed = false;
        'outer: for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                let a = clusters[i].0;
                let b = clusters[j].0;
                let near = a.left - MERGE_GAP <= b.right
                    && b.left - MERGE_GAP <= a.right
                    && a.top - MERGE_GAP <= b.bottom
                    && b.top - MERGE_GAP <= a.bottom;
                if near {
                    clusters[i].0 = RECT {
                        left: a.left.min(b.left),
                        top: a.top.min(b.top),
                        right: a.right.max(b.right),
                        bottom: a.bottom.max(b.bottom),
                    };
                    let moved = clusters.swap_remove(j).1;
                    clusters[i].1.extend(moved);
                    changed = true;
                    break 'outer;
                }
            }
        }
    }
    clusters
}

/// 字体集合：优先使用 DirectWrite 预创建的 `IDWriteTextFormat` 矩阵（9 种样式 × 3 种对齐），
/// 并在极端系统环境下提供平滑灰度 GDI 回退。
pub struct FontSet {
    pub scale: f32,
    pub dwrite_formats: Option<[[IDWriteTextFormat; 3]; TextStyle::COUNT]>,
    pub gdi_fallback: Option<[HFONT; TextStyle::COUNT]>,
}

impl FontSet {
    pub fn new(scale: f32) -> Self {
        let s = scale.clamp(1.0, 3.0);
        let dwrite_formats = with_dwrite(|eng| {
            let mut matrix: Vec<[IDWriteTextFormat; 3]> = Vec::with_capacity(TextStyle::COUNT);
            for style in TextStyle::ALL {
                let (family, size, weight) = style.spec(s);
                let f_left = eng.create_format(
                    family,
                    size,
                    DWRITE_FONT_WEIGHT(weight),
                    false,
                    TextAlign::Left,
                    false,
                )?;
                let f_ellip = eng.create_format(
                    family,
                    size,
                    DWRITE_FONT_WEIGHT(weight),
                    false,
                    TextAlign::LeftEllipsis,
                    false,
                )?;
                let f_center = eng.create_format(
                    family,
                    size,
                    DWRITE_FONT_WEIGHT(weight),
                    false,
                    TextAlign::Center,
                    false,
                )?;
                matrix.push([f_left, f_ellip, f_center]);
            }
            matrix.try_into().ok()
        })
        .flatten();

        let gdi_fallback = if dwrite_formats.is_none() {
            Some(std::array::from_fn(|i| {
                let (family, size, weight) = TextStyle::ALL[i].spec(s);
                let gdi_weight = if weight == WEIGHT_SEMI_BOLD {
                    FW_SEMIBOLD.0 as i32
                } else {
                    FW_NORMAL.0 as i32
                };
                create_gdi_font(family, size.round() as i32, gdi_weight)
            }))
        } else {
            None
        };

        Self {
            scale: s,
            dwrite_formats,
            gdi_fallback,
        }
    }

    /// 界面快照模式下逐段核对文字宽度，平时直接返回。
    pub fn audit_runs(&self, runs: &[TextRun]) {
        let Some(audit) = TEXT_AUDIT.get() else {
            return;
        };
        for run in runs {
            let needed = measure_text_width(&run.text, run.style, self.scale);
            audit(&run.text, run.width, needed);
        }
    }

    pub fn draw_runs(&self, hdc: HDC, runs: &[TextRun]) {
        if runs.is_empty() {
            return;
        }
        self.audit_runs(runs);
        if let Some(formats) = &self.dwrite_formats {
            let draw = || {
                with_dwrite(|eng| unsafe {
                    draw_runs_on_d2d_target(hdc, runs, formats, &eng.dc_rt, &eng.brush, || {
                        eng.apply_ui_text_mode()
                    })
                })
            };
            // 设备丢失时引擎会重建，马上重画一次，免得这一帧缺文字。
            let drawn = draw().and_then(|ok| if ok { Some(ok) } else { draw() });
            if drawn.is_some() {
                return;
            }
        }

        if let Some(fonts) = &self.gdi_fallback {
            draw_runs_gdi(hdc, fonts, runs);
        }
    }

    /// 将文本以预乘 Alpha + 灰度抗锯齿绘制到半透明 32 位 DIB 上，避免 ClearType 清零背景 Alpha 导致文字发虚或透明破洞。
    pub fn draw_runs_premultiplied(&self, hdc: HDC, runs: &[TextRun]) {
        if runs.is_empty() {
            return;
        }
        self.audit_runs(runs);
        if let Some(formats) = &self.dwrite_formats {
            // 外层 `None` 表示没有可用的预乘渲染目标，内层是是否画成功。
            let draw = || {
                with_dwrite(|eng| {
                    let (rt, brush) = (eng.dc_rt_premul.as_ref()?, eng.brush_premul.as_ref()?);
                    Some(unsafe {
                        draw_runs_on_d2d_target(hdc, runs, formats, rt, brush, || {
                            eng.apply_premul_text_mode(rt);
                        })
                    })
                })
                .flatten()
            };
            let drawn = draw().and_then(|ok| if ok { Some(ok) } else { draw() });
            if drawn.is_some() {
                return;
            }
        }
        self.draw_runs(hdc, runs);
    }
}

/// 逐段绘制文字；中途设备丢失时返回 `false`，由调用方用重建后的引擎重画。
pub unsafe fn draw_runs_on_d2d_target(
    hdc: HDC,
    runs: &[TextRun],
    formats: &[[IDWriteTextFormat; 3]; TextStyle::COUNT],
    rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    configure_mode: impl Fn(),
) -> bool {
    let dc_size = dc_bitmap_size(hdc);
    let clusters = cluster_run_bounds(runs, dc_size);
    let mut wide: Vec<u16> = Vec::with_capacity(64);

    for (subrect, indices) in clusters {
        if rt.BindDC(hdc, &subrect).is_err() {
            continue;
        }
        configure_mode();
        rt.BeginDraw();
        let mut current_color: Option<Rgba> = None;
        for idx in indices {
            let run = &runs[idx];
            if current_color != Some(run.color) {
                brush.SetColor(&rgba_to_d2d(run.color));
                current_color = Some(run.color);
            }
            wide.clear();
            wide.extend(run.text.encode_utf16());
            let fmt = &formats[run.style.index()][run.align.index()];
            let layout_rect = D2D_RECT_F {
                left: (run.x - subrect.left) as f32,
                top: (run.y - subrect.top) as f32,
                right: (run.x + run.width - subrect.left) as f32,
                bottom: (run.y + run.height - subrect.top) as f32,
            };
            let options = if run.align == TextAlign::LeftEllipsis {
                D2D1_DRAW_TEXT_OPTIONS_CLIP
            } else {
                D2D1_DRAW_TEXT_OPTIONS_NONE
            };
            rt.DrawText(
                &wide,
                fmt,
                &layout_rect,
                brush,
                options,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        if !end_draw(rt) {
            return false;
        }
    }
    true
}

impl Drop for FontSet {
    fn drop(&mut self) {
        if let Some(fonts) = self.gdi_fallback.take() {
            unsafe {
                for font in fonts {
                    let _ = DeleteObject(font);
                }
            }
        }
    }
}

pub fn draw_runs_gdi(hdc: HDC, fonts: &[HFONT; TextStyle::COUNT], runs: &[TextRun]) {
    unsafe {
        let prev_bk = SetBkMode(hdc, TRANSPARENT);
        let mut orig_font = None;
        let mut current_style: Option<TextStyle> = None;
        let mut current_color: Option<Rgba> = None;
        let mut wide: Vec<u16> = Vec::with_capacity(64);
        for run in runs {
            if current_style != Some(run.style) {
                let prev = SelectObject(hdc, fonts[run.style.index()]);
                if orig_font.is_none() {
                    orig_font = Some(prev);
                }
                current_style = Some(run.style);
            }
            if current_color != Some(run.color) {
                let colorref = COLORREF(
                    (run.color.r as u32)
                        | ((run.color.g as u32) << 8)
                        | ((run.color.b as u32) << 16),
                );
                SetTextColor(hdc, colorref);
                current_color = Some(run.color);
            }
            wide.clear();
            wide.extend(run.text.encode_utf16());
            let mut rect = RECT {
                left: run.x,
                top: run.y,
                right: run.x + run.width,
                bottom: run.y + run.height,
            };
            let flags = match run.align {
                TextAlign::Left => DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
                TextAlign::LeftEllipsis => DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                TextAlign::Center => DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
            };
            DrawTextW(hdc, &mut wide, &mut rect, flags);
        }
        if let Some(prev) = orig_font {
            SelectObject(hdc, prev);
        }
        SetBkMode(hdc, BACKGROUND_MODE(prev_bk as u32));
    }
}

pub fn create_gdi_font(family: &str, pixel_height: i32, weight: i32) -> HFONT {
    let wide: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        CreateFontW(
            -pixel_height.max(10),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(wide.as_ptr()),
        )
    }
}
