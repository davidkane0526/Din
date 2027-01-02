//! DirectWrite 与 Direct2D 对象，每个线程各一份。

use super::super::{fallback_estimate_width, TextAlign, TextStyle};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::D2DERR_RECREATE_TARGET;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteRenderingParams, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_PIXEL_GEOMETRY_FLAT,
    DWRITE_PIXEL_GEOMETRY_RGB, DWRITE_RENDERING_MODE_DEFAULT, DWRITE_RENDERING_MODE_NATURAL,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

pub struct DwriteEngine {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    pub dc_rt: ID2D1DCRenderTarget,
    pub brush: ID2D1SolidColorBrush,
    /// 供半透明玻璃/分层窗口使用的预乘 Alpha DC 渲染目标（灰度抗锯齿，不破坏背景 Alpha）。
    pub dc_rt_premul: Option<ID2D1DCRenderTarget>,
    pub brush_premul: Option<ID2D1SolidColorBrush>,
    /// 不透明桌面 UI（设置中心/工具栏/历史/提示）专用的原生 ClearType 渲染参数：
    /// 保留水平 3× 子像素清晰度与纵向像素网格对齐，消除 100%~150% DPI 下中文横画发糊问题。
    pub ui_params: Option<IDWriteRenderingParams>,
    /// 导出画布文字（中小字号）专用的无彩边灰度清晰参数（纵向网格对齐，适合任意底色与缩放）。
    pub canvas_text_crisp: Option<IDWriteRenderingParams>,
    /// 导出画布文字（大字号）专用的二维对称平滑灰度参数。
    pub canvas_text_smooth: Option<IDWriteRenderingParams>,
    /// 离屏线性 Alpha 遮罩参数（gamma=1.0 避免与软件混合产生双重伽马发胖毛边）。
    pub mask_params: Option<IDWriteRenderingParams>,
    pub measure_formats: HashMap<(TextStyle, u16), IDWriteTextFormat>,
    pub width_cache: HashMap<(TextStyle, u16, String), f32>,
    pub caret_offset_cache: HashMap<(i32, bool, bool), (i32, i32)>,
    pub line_metrics_cache: HashMap<(TextStyle, u16), Option<(f32, f32)>>,
}

impl DwriteEngine {
    pub fn create() -> Option<Self> {
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // 文字和标注都画进内存位图，用显卡画完还要读回来；硬件目标还会让整套
                // 显卡驱动常驻进程，待机私有内存多出几十 MB，首次使用也更慢。
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let dc_rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let premul_props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..props
            };
            let dc_rt_premul = d2d.CreateDCRenderTarget(&premul_props).ok();
            let brush_premul = dc_rt_premul.as_ref().and_then(|rt| {
                rt.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                    None,
                )
                .ok()
            });

            // 优先继承系统 ClearType 校准参数（与 Windows 11 原生设置 / PixPin 一致）；
            // 若系统参数获取失败，回退至标准 RGB ClearType + DEFAULT 网格对齐模式。
            let ui_params = dwrite
                .CreateRenderingParams()
                .ok()
                .and_then(|sys| {
                    let gamma = sys.GetGamma().clamp(1.6, 2.2);
                    let contrast = sys.GetEnhancedContrast().clamp(0.4, 0.8);
                    let ct = sys.GetClearTypeLevel().clamp(0.8, 1.0);
                    let geom = if sys.GetPixelGeometry() == DWRITE_PIXEL_GEOMETRY_FLAT {
                        DWRITE_PIXEL_GEOMETRY_RGB
                    } else {
                        sys.GetPixelGeometry()
                    };
                    dwrite
                        .CreateCustomRenderingParams(
                            gamma,
                            contrast,
                            ct,
                            geom,
                            DWRITE_RENDERING_MODE_DEFAULT,
                        )
                        .ok()
                })
                .or_else(|| {
                    dwrite
                        .CreateCustomRenderingParams(
                            1.8,
                            0.5,
                            1.0,
                            DWRITE_PIXEL_GEOMETRY_RGB,
                            DWRITE_RENDERING_MODE_DEFAULT,
                        )
                        .ok()
                });
            let canvas_text_crisp = dwrite
                .CreateCustomRenderingParams(
                    1.8,
                    0.35,
                    0.0,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE_NATURAL,
                )
                .ok();
            let canvas_text_smooth = dwrite
                .CreateCustomRenderingParams(
                    1.8,
                    0.25,
                    0.0,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                )
                .ok();
            let mask_params = dwrite
                .CreateCustomRenderingParams(
                    1.0,
                    0.0,
                    0.0,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE_NATURAL,
                )
                .ok();

            let brush = dc_rt
                .CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                    None,
                )
                .ok()?;

            let eng = Self {
                d2d,
                dwrite,
                dc_rt,
                brush,
                dc_rt_premul,
                brush_premul,
                ui_params,
                canvas_text_crisp,
                canvas_text_smooth,
                mask_params,
                measure_formats: HashMap::with_capacity(24),
                width_cache: HashMap::with_capacity(256),
                caret_offset_cache: HashMap::with_capacity(16),
                line_metrics_cache: HashMap::with_capacity(16),
            };
            eng.apply_ui_text_mode();
            Some(eng)
        }
    }

    pub unsafe fn apply_ui_text_mode(&self) {
        self.dc_rt
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        if let Some(params) = &self.ui_params {
            self.dc_rt.SetTextRenderingParams(params);
        }
    }

    pub unsafe fn apply_premul_text_mode(&self, rt: &ID2D1DCRenderTarget) {
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        if let Some(params) = &self.canvas_text_crisp {
            rt.SetTextRenderingParams(params);
        }
    }

    pub unsafe fn apply_canvas_text_mode(&self, font_px: f32) {
        self.dc_rt
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let chosen = if font_px < 28.0 {
            &self.canvas_text_crisp
        } else {
            &self.canvas_text_smooth
        };
        if let Some(params) = chosen {
            self.dc_rt.SetTextRenderingParams(params);
        }
    }

    pub unsafe fn apply_mask_text_mode(&self) {
        self.dc_rt
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        if let Some(params) = &self.mask_params {
            self.dc_rt.SetTextRenderingParams(params);
        }
    }

    pub fn create_format(
        &self,
        family: &str,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        italic: bool,
        align: TextAlign,
        multiline: bool,
    ) -> Option<IDWriteTextFormat> {
        let wide_family: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(wide_family.as_ptr()),
                    None,
                    weight,
                    if italic {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    },
                    DWRITE_FONT_STRETCH_NORMAL,
                    size.max(8.0),
                    w!("zh-CN"),
                )
                .ok()?;
            let _ = fmt.SetWordWrapping(if multiline {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let _ = fmt.SetParagraphAlignment(if multiline {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            });
            let _ = fmt.SetTextAlignment(match align {
                TextAlign::Left | TextAlign::LeftEllipsis => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            });
            if align == TextAlign::LeftEllipsis {
                if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = fmt.SetTrimming(&trimming, &sign);
                }
            }
            Some(fmt)
        }
    }

    /// 行盒高与基线位置（物理 px）：读字体 face 的 ascent/descent/lineGap。
    /// 供按钮间距推导扣除文字自带空白（见 `text::line_blank`）。
    pub fn line_metrics(&mut self, style: TextStyle, scale: f32) -> Option<(f32, f32)> {
        let scale_key = (scale.clamp(1.0, 3.0) * 100.0).round() as u16;
        if let Some(&cached) = self.line_metrics_cache.get(&(style, scale_key)) {
            return cached;
        }
        let (family, size, weight) = style.spec(scale);
        let result = (|| {
            let wide_family: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                let mut collection = None;
                self.dwrite
                    .GetSystemFontCollection(&mut collection, false)
                    .ok()?;
                let collection = collection?;
                let mut index = 0u32;
                let mut exists = windows::Win32::Foundation::BOOL(0);
                collection
                    .FindFamilyName(PCWSTR(wide_family.as_ptr()), &mut index, &mut exists)
                    .ok()?;
                if !exists.as_bool() {
                    return None;
                }
                let font_family = collection.GetFontFamily(index).ok()?;
                let font = font_family
                    .GetFirstMatchingFont(
                        DWRITE_FONT_WEIGHT(weight),
                        DWRITE_FONT_STRETCH_NORMAL,
                        DWRITE_FONT_STYLE_NORMAL,
                    )
                    .ok()?;
                let face = font.CreateFontFace().ok()?;
                let mut metrics: DWRITE_FONT_METRICS = std::mem::zeroed();
                face.GetMetrics(&mut metrics);
                let upem = f32::from(metrics.designUnitsPerEm.max(1));
                let line_h = (f32::from(metrics.ascent)
                    + f32::from(metrics.descent)
                    + f32::from(metrics.lineGap))
                    / upem
                    * size;
                // DirectWrite 基线：ascent 之上再加半个 lineGap。
                let baseline =
                    (f32::from(metrics.ascent) + f32::from(metrics.lineGap) * 0.5) / upem * size;
                Some((line_h, baseline))
            }
        })();
        self.line_metrics_cache.insert((style, scale_key), result);
        result
    }

    /// 实测墨迹上下界与基线（相对布局盒顶）：按段落居中把单行文字放进
    /// 高 `box_height` 的布局盒，读墨迹相对布局盒上下边的溢出量
    /// （负值即盒内留白）：上界 = -overhang.top，
    /// 下界 = box_height + overhang.bottom。基线 = 行顶 + 行内基线偏移。
    /// 该值不受像素吸附影响，与最终网格拟合的偏差在半像素内。
    pub fn ink_bounds_y(
        &mut self,
        text: &str,
        style: TextStyle,
        scale: f32,
        box_height: i32,
    ) -> Option<(f32, f32, f32)> {
        let scale_key = (scale.clamp(1.0, 3.0) * 100.0).round() as u16;
        let fmt = if let Some(cached) = self.measure_formats.get(&(style, scale_key)) {
            cached.clone()
        } else {
            let (family, size, weight) = style.spec(scale);
            let created = self.create_format(
                family,
                size,
                DWRITE_FONT_WEIGHT(weight),
                false,
                TextAlign::Left,
                false,
            )?;
            self.measure_formats
                .insert((style, scale_key), created.clone());
            created
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dwrite
                .CreateTextLayout(&wide, &fmt, 100_000.0, box_height as f32)
                .ok()?;
            let overhang = layout.GetOverhangMetrics().ok()?;
            let mut metrics = Default::default();
            layout.GetMetrics(&mut metrics).ok()?;
            let mut line_count = 0u32;
            let mut lines = [Default::default(); 1];
            layout
                .GetLineMetrics(Some(&mut lines), &mut line_count)
                .ok()?;
            if line_count == 0 {
                return None;
            }
            Some((
                -overhang.top,
                box_height as f32 + overhang.bottom,
                metrics.top + lines[0].baseline,
            ))
        }
    }

    pub fn measure_width(&mut self, text: &str, style: TextStyle, scale: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let scale_key = (scale.clamp(1.0, 3.0) * 100.0).round() as u16;
        let cache_key = (style, scale_key, text.to_string());
        if let Some(&w) = self.width_cache.get(&cache_key) {
            return w;
        }

        let fmt = if let Some(cached) = self.measure_formats.get(&(style, scale_key)) {
            cached.clone()
        } else {
            let (family, size, weight) = style.spec(scale);
            let Some(created) = self.create_format(
                family,
                size,
                DWRITE_FONT_WEIGHT(weight),
                false,
                TextAlign::Left,
                false,
            ) else {
                return fallback_estimate_width(text, scale);
            };
            self.measure_formats
                .insert((style, scale_key), created.clone());
            created
        };

        let wide: Vec<u16> = text.encode_utf16().collect();
        let width = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &fmt, 100_000.0, 1000.0)
                .ok()
                .and_then(|layout| {
                    let mut metrics = Default::default();
                    layout.GetMetrics(&mut metrics).ok()?;
                    Some(metrics.widthIncludingTrailingWhitespace.max(metrics.width))
                })
                .unwrap_or_else(|| fallback_estimate_width(text, scale))
        };

        if self.width_cache.len() >= 1024 {
            self.width_cache.clear();
        }
        self.width_cache.insert(cache_key, width);
        width
    }
}

thread_local! {
    pub static DWRITE_ENGINE: RefCell<Option<Option<DwriteEngine>>> = const { RefCell::new(None) };
    /// 渲染目标已失效（`EndDraw` 要求重建），下次使用前要重建引擎。
    pub(super) static DEVICE_LOST: Cell<bool> = const { Cell::new(false) };
}

/// 结束一次绘制；渲染目标失效时返回 `false`，并让下次 [`with_dwrite`] 重建引擎。
pub unsafe fn end_draw(rt: &ID2D1DCRenderTarget) -> bool {
    let lost = rt
        .EndDraw(None, None)
        .is_err_and(|err| err.code() == D2DERR_RECREATE_TARGET);
    if lost {
        DEVICE_LOST.set(true);
    }
    !lost
}

/// 释放线程级 Direct2D / DirectWrite 渲染目标与字宽缓存，下次使用时自动重建。
/// 重建要花时间，会拖慢下一次截图，只在退出时调用，空闲时不要释放。
pub fn release_dwrite_cache() {
    DWRITE_ENGINE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

pub fn with_dwrite<R>(f: impl FnOnce(&mut DwriteEngine) -> R) -> Option<R> {
    DWRITE_ENGINE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if DEVICE_LOST.take() {
            *slot = None;
        }
        if slot.is_none() {
            *slot = Some(DwriteEngine::create());
        }
        slot.as_mut().and_then(|opt| opt.as_mut().map(f))
    })
}
