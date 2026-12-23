use din_core::{tr, trf, CapturedFrame, PhysicalRect, Tr};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine as WinRtOcrEngine;
use windows::Storage::Streams::DataWriter;

use crate::{OcrEngine, OcrError, OcrLine, OcrProviderKind, OcrResult, OcrWord};

const MISSING_PACK_HINT: Tr = Tr("系统没有可用的 OCR 语言包。请在 Windows 设置 → 时间和语言 → 语言和区域 → 中文（简体）→ 语言选项里安装「光学字符识别」后重试", "Windows has no OCR language pack installed. In Windows Settings → Time & language → Language & region, open the options of your language, install \"Optical character recognition\", then try again");

/// 屏幕上的 12~14px 小字对 Windows OCR 偏小，放大后识别率明显更高；超过这个像素量就不再放大。
const UPSCALE_MAX_PIXELS: u64 = 2_000_000;
/// 长图分段识别时相邻两段的重叠高度（放大后的像素），避免一行字被切成两半。
const STRIP_OVERLAP: u32 = 120;

#[derive(Debug, Clone, Default)]
pub struct WindowsOcrConfig {
    /// 可选 BCP-47 语言标签（如 `"zh-Hans-CN"`、`"en-US"`）；为 `None` 时自动挑选：
    /// 已安装简体中文识别包就用简体中文（同样能认英文），否则用繁体中文，再否则用系统用户语言。
    pub language_tag: Option<String>,
}

/// Windows 10/11 系统原生离线 OCR 实现（基于 WinRT `Windows.Media.Ocr`）。
pub struct WindowsOcrEngine {
    config: WindowsOcrConfig,
}

impl WindowsOcrEngine {
    pub fn new(config: WindowsOcrConfig) -> Self {
        Self { config }
    }

    fn build_winrt_engine(&self) -> Result<WinRtOcrEngine, OcrError> {
        if let Some(tag) = &self.config.language_tag {
            let lang = Language::CreateLanguage(&HSTRING::from(tag.as_str())).map_err(|e| {
                OcrError::Unavailable(trf!(
                    "创建语言 {tag} 失败: {e}",
                    "Couldn't create language {tag}: {e}"
                ))
            })?;
            return WinRtOcrEngine::TryCreateFromLanguage(&lang).map_err(|_| {
                OcrError::Unavailable(trf!(
                    "系统未安装 {tag} OCR 语言包",
                    "The {tag} OCR language pack isn't installed"
                ))
            });
        }
        if let Some(lang) = preferred_installed_language() {
            if let Ok(engine) = WinRtOcrEngine::TryCreateFromLanguage(&lang) {
                return Ok(engine);
            }
        }
        WinRtOcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| OcrError::Unavailable(MISSING_PACK_HINT.text().into()))
    }
}

/// 在系统已安装的 OCR 识别语言里优先挑中文：简体 > 繁体。用户界面语言是英文、
/// 但装了中文识别包时，默认的「按用户语言」会选到英文引擎，中文全部认错。
fn preferred_installed_language() -> Option<Language> {
    let langs = WinRtOcrEngine::AvailableRecognizerLanguages().ok()?;
    let mut best: Option<(u8, Language)> = None;
    for lang in langs {
        let Ok(tag) = lang.LanguageTag() else {
            continue;
        };
        let Some(rank) = chinese_rank(&tag.to_string()) else {
            continue;
        };
        if best.as_ref().is_none_or(|(r, _)| rank < *r) {
            best = Some((rank, lang));
        }
    }
    best.map(|(_, l)| l)
}

fn chinese_rank(tag: &str) -> Option<u8> {
    let t = tag.to_ascii_lowercase();
    if t.starts_with("zh-hans") || t == "zh-cn" || t == "zh-sg" || t == "zh" {
        Some(0)
    } else if t.starts_with("zh") {
        Some(1)
    } else {
        None
    }
}

/// 识别前的缩放倍数：小图放大 2 倍；宽度超过引擎上限时等比缩小；其余保持原样。
fn plan_scale(w: u32, h: u32, max_dim: u32) -> f32 {
    if w.max(h).saturating_mul(2) <= max_dim && (w as u64 * h as u64) <= UPSCALE_MAX_PIXELS {
        2.0
    } else if w > max_dim {
        max_dim as f32 / w as f32
    } else {
        1.0
    }
}

/// 把高度超过引擎上限的长图切成相互重叠的横条：返回 (起始行, 高度, 归属上界, 归属下界)。
/// 一行字只在中心落在「归属区间」的那一段里保留，重叠部分不会重复。
fn plan_strips(height: u32, max_dim: u32) -> Vec<(u32, u32, u32, u32)> {
    if height <= max_dim {
        return vec![(0, height, 0, height)];
    }
    let overlap = STRIP_OVERLAP.min(max_dim / 4);
    let step = max_dim - overlap;
    let mut strips = Vec::new();
    let mut y = 0u32;
    loop {
        let end = (y + max_dim).min(height);
        let last = end == height;
        let own_top = if y == 0 { 0 } else { y + overlap / 2 };
        let own_bottom = if last { height } else { end - overlap / 2 };
        strips.push((y, end - y, own_top, own_bottom));
        if last {
            break;
        }
        y += step;
    }
    strips
}

/// 复制并缩放 BGRA（双线性），同时把 alpha 统一设为不透明：GDI 截图的 alpha 常为 0，
/// 按预乘 alpha 交给 OCR 会被当成全黑透明图。
fn prepare_pixels(frame: &CapturedFrame, scale: f32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (frame.width(), frame.height());
    let src = &frame.bgra;
    if (scale - 1.0).abs() < f32::EPSILON {
        let mut out = src.clone();
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        return (out, w, h);
    }
    let dw = ((w as f32 * scale).round() as u32).max(1);
    let dh = ((h as f32 * scale).round() as u32).max(1);
    let mut out = vec![0u8; dw as usize * dh as usize * 4];
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    for dy in 0..dh {
        let sy = ((dy as f32 + 0.5) / scale - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(h - 1);
        let fy = sy - y0 as f32;
        for dx in 0..dw {
            let sx = ((dx as f32 + 0.5) / scale - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(w - 1);
            let fx = sx - x0 as f32;
            let at = |x: u32, y: u32, c: usize| {
                src[(y as usize * w as usize + x as usize) * 4 + c] as f32
            };
            let o = (dy as usize * dw as usize + dx as usize) * 4;
            for c in 0..3 {
                let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
                let bot = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
                out[o + c] = (top * (1.0 - fy) + bot * fy).round() as u8;
            }
            out[o + 3] = 255;
        }
    }
    (out, dw, dh)
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2FFF   // 部首
        | 0x3000..=0x303F // 中文标点
        | 0x3040..=0x30FF // 日文假名
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF // 韩文
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF // 全角符号
        | 0x20000..=0x2FFFF)
}

/// Windows OCR 识别中文时把每个字当成一个词，行文本里字与字之间都带空格。
/// 这里按词重新拼接：只有前后两边都不是中日韩文字时才补空格。
fn join_words(words: &[String]) -> String {
    let mut out = String::new();
    for w in words {
        let w = w.trim();
        if w.is_empty() {
            continue;
        }
        if let (Some(prev), Some(next)) = (out.chars().last(), w.chars().next()) {
            if !is_cjk(prev) && !is_cjk(next) {
                out.push(' ');
            }
        }
        out.push_str(w);
    }
    out
}

/// 一个词：文字与它在放大后整图里的 (x, y, 宽, 高)。
type RawWord = (String, f32, f32, f32, f32);
/// 一行：引擎给的原始行文本与行内各词。
type RawLine = (String, Vec<RawWord>);

fn recognize_strip(
    engine: &WinRtOcrEngine,
    pixels: &[u8],
    width: u32,
    y: u32,
    h: u32,
) -> Result<Vec<RawLine>, OcrError> {
    let row = width as usize * 4;
    let slice = &pixels[y as usize * row..(y + h) as usize * row];
    let writer = DataWriter::new().map_err(|e| {
        OcrError::Failed(trf!(
            "创建像素缓冲区失败: {e}",
            "Couldn't create the pixel buffer: {e}"
        ))
    })?;
    writer.WriteBytes(slice).map_err(|e| {
        OcrError::Failed(trf!(
            "写入像素数据失败: {e}",
            "Couldn't write the pixel data: {e}"
        ))
    })?;
    let buffer = writer.DetachBuffer().map_err(|e| {
        OcrError::Failed(trf!(
            "提取像素缓冲失败: {e}",
            "Couldn't get the pixel buffer: {e}"
        ))
    })?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        h as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| {
        OcrError::Failed(trf!(
            "构建 SoftwareBitmap 失败: {e}",
            "Couldn't create the SoftwareBitmap: {e}"
        ))
    })?;
    let win_result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| {
            OcrError::Failed(trf!(
                "启动识别任务失败: {e}",
                "Couldn't start recognition: {e}"
            ))
        })?
        .get()
        .map_err(|e| {
            OcrError::Failed(trf!(
                "等待识别结果失败: {e}",
                "Error while waiting for the result: {e}"
            ))
        })?;
    let win_lines = win_result.Lines().map_err(|e| {
        OcrError::Failed(trf!(
            "读取识别行失败: {e}",
            "Couldn't read the recognized lines: {e}"
        ))
    })?;

    let mut lines = Vec::new();
    for line in win_lines {
        let raw = line.Text().map(|t| t.to_string()).unwrap_or_default();
        let mut words = Vec::new();
        if let Ok(win_words) = line.Words() {
            for word in win_words {
                let (Ok(text), Ok(rc)) = (word.Text(), word.BoundingRect()) else {
                    continue;
                };
                words.push((text.to_string(), rc.X, rc.Y + y as f32, rc.Width, rc.Height));
            }
        }
        lines.push((raw, words));
    }
    Ok(lines)
}

impl OcrEngine for WindowsOcrEngine {
    fn kind(&self) -> OcrProviderKind {
        OcrProviderKind::WindowsNative
    }

    fn name(&self) -> &'static str {
        tr!("Windows 原生离线 OCR", "Windows offline OCR")
    }

    fn is_available(&self) -> bool {
        self.build_winrt_engine().is_ok()
    }

    fn recognize(&self, frame: &CapturedFrame) -> Result<OcrResult, OcrError> {
        let engine = self.build_winrt_engine()?;
        let (w, h) = (frame.width(), frame.height());
        if w == 0 || h == 0 || frame.bgra.len() != w as usize * h as usize * 4 {
            return Err(OcrError::InvalidImage(
                tr!(
                    "图像尺寸与像素数据不匹配",
                    "The image size doesn't match its pixel data"
                )
                .into(),
            ));
        }
        let max_dim = WinRtOcrEngine::MaxImageDimension()
            .unwrap_or(2600)
            .clamp(1000, 10_000);
        let scale = plan_scale(w, h, max_dim);
        let (pixels, pw, ph) = prepare_pixels(frame, scale);

        let mut lines = Vec::new();
        for (sy, sh, own_top, own_bottom) in plan_strips(ph, max_dim) {
            for (raw, words) in recognize_strip(&engine, &pixels, pw, sy, sh)? {
                if words.is_empty() {
                    continue;
                }
                let top = words.iter().map(|w| w.2).fold(f32::MAX, f32::min);
                let bottom = words.iter().map(|w| w.2 + w.4).fold(f32::MIN, f32::max);
                let center = (top + bottom) * 0.5;
                if center < own_top as f32 || center >= own_bottom as f32 {
                    continue;
                }

                let mut out_words = Vec::with_capacity(words.len());
                let (mut min_x, mut min_y, mut max_r, mut max_b) =
                    (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
                for (text, x, y, ww, wh) in &words {
                    let x = (x / scale).floor() as i32;
                    let y = (y / scale).floor() as i32;
                    let bw = (ww / scale).ceil().max(1.0) as u32;
                    let bh = (wh / scale).ceil().max(1.0) as u32;
                    let bounds = PhysicalRect::new(x, y, bw, bh);
                    min_x = min_x.min(bounds.x);
                    min_y = min_y.min(bounds.y);
                    max_r = max_r.max(bounds.right());
                    max_b = max_b.max(bounds.bottom());
                    out_words.push(OcrWord {
                        text: text.clone(),
                        bounds,
                    });
                }
                let texts: Vec<String> = out_words.iter().map(|w| w.text.clone()).collect();
                let joined = join_words(&texts);
                lines.push(OcrLine {
                    text: if joined.is_empty() { raw } else { joined },
                    bounds: PhysicalRect::new(
                        min_x,
                        min_y,
                        (max_r - min_x).max(1) as u32,
                        (max_b - min_y).max(1) as u32,
                    ),
                    words: out_words,
                });
            }
        }
        Ok(OcrResult { lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_words_drops_spaces_between_chinese_only() {
        let words: Vec<String> = ["设置", "中", "心", "Din", "v0.6.5", "，", "OK"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(join_words(&words), "设置中心Din v0.6.5，OK");
    }

    #[test]
    fn chinese_language_preference() {
        assert_eq!(chinese_rank("zh-Hans-CN"), Some(0));
        assert_eq!(chinese_rank("zh-CN"), Some(0));
        assert_eq!(chinese_rank("zh-Hant-TW"), Some(1));
        assert_eq!(chinese_rank("en-US"), None);
    }

    #[test]
    fn scale_plan_upscales_small_and_shrinks_wide() {
        assert_eq!(plan_scale(800, 200, 2600), 2.0);
        assert_eq!(plan_scale(2000, 1000, 2600), 1.0);
        assert!((plan_scale(5200, 300, 2600) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn long_image_strips_cover_everything_once() {
        let strips = plan_strips(6000, 2600);
        assert_eq!(strips.first().unwrap().0, 0);
        let last = strips.last().unwrap();
        assert_eq!(last.0 + last.1, 6000);
        for pair in strips.windows(2) {
            // 归属区间首尾相接，不漏不重
            assert_eq!(pair[0].3, pair[1].2);
            // 相邻两段有重叠
            assert!(pair[1].0 < pair[0].0 + pair[0].1);
        }
        assert!(strips.iter().all(|s| s.1 <= 2600));
        assert_eq!(plan_strips(1000, 2600), vec![(0, 1000, 0, 1000)]);
    }

    #[test]
    fn prepare_pixels_makes_opaque_and_scales() {
        let frame = CapturedFrame {
            bounds: PhysicalRect::new(0, 0, 2, 1),
            bgra: vec![10, 20, 30, 0, 50, 60, 70, 0],
        };
        let (px, w, h) = prepare_pixels(&frame, 1.0);
        assert_eq!((w, h), (2, 1));
        assert_eq!(px[3], 255);
        let (px2, w2, h2) = prepare_pixels(&frame, 2.0);
        assert_eq!((w2, h2), (4, 2));
        assert!(px2.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}
