//! 文字识别与翻译窗口的选字状态、布局与绘制。

use din_core::{tr, trf, CapturedFrame, OcrLine, PhysicalPoint, PhysicalRect, Rgba};

use crate::appearance::active_palette;
use crate::button_spacing::{text_button_width, PadDensity};
use crate::controls::{
    button_width, draw_modern_button_themed, draw_toolbar_button_bg_themed,
    toolbar_icon_color_themed, ButtonStyle, ButtonVariant,
};
use crate::icons::{draw_eye_icon, draw_toolbar_icon_sized, ui_icon_box_px};
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, ToolbarTheme, UiPalette, ACCENT, DANGER};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnId {
    Copy,
    ShowSource,
    ShowTranslation,
    ToggleOverlay,
    ToggleText,
}

#[derive(Clone, Copy)]
pub struct BtnHit {
    pub id: BtnId,
    pub rect: PhysicalRect,
}

pub struct SelectableWord {
    pub line_idx: usize,
    pub text: String,
    pub img_bounds: PhysicalRect,
}

pub fn map_img_to_client(
    img_rect: PhysicalRect,
    frame_w: u32,
    frame_h: u32,
    r: PhysicalRect,
) -> PhysicalRect {
    if frame_w == 0 || frame_h == 0 {
        return PhysicalRect::default();
    }
    let sx = img_rect.width as f32 / frame_w as f32;
    let sy = img_rect.height as f32 / frame_h as f32;
    PhysicalRect::new(
        img_rect.x + (r.x as f32 * sx).floor() as i32,
        img_rect.y + (r.y as f32 * sy).floor() as i32,
        ((r.width as f32 * sx).ceil() as u32).max(2),
        ((r.height as f32 * sy).ceil() as u32).max(2),
    )
}

/// 四周与各块之间的留白、底栏高度（DIP）。
const PAD: f32 = 12.0;
const BAR: f32 = 44.0;

/// 图片明显偏宽时文字放在下面，否则放在右边。
fn is_wide(w: u32, h: u32) -> bool {
    w * 5 >= h * 6
}

/// 窗口内容最小能缩到多大；英文按钮更宽。
pub fn min_size(scale: f32) -> (i32, i32) {
    let w = if din_core::is_english() { 520.0 } else { 400.0 };
    ((w * scale).round() as i32, (260.0 * scale).round() as i32)
}

/// 按图片大小定窗口内容的大小：小图小窗，大图缩小显示。
pub fn preferred_size(frame: &CapturedFrame, scale: f32) -> (i32, i32) {
    let px = |v: f32| (v * scale).round() as i32;
    let (fw, fh) = (frame.width().max(1), frame.height().max(1));
    let (w, h) = fit(fw, fh, px(620.0), px(400.0));
    let (w, h) = if is_wide(fw, fh) {
        (w, h + px(PAD + 150.0))
    } else {
        (w + px(PAD + 280.0), h)
    };
    let (min_w, min_h) = min_size(scale);
    let (w, h) = (w + px(PAD * 2.0), h + px(PAD * 2.0 + BAR));
    (w.max(min_w), h.max(min_h))
}

/// 放进给定范围后的大小，只缩小不放大。
fn fit(w: u32, h: u32, max_w: i32, max_h: i32) -> (i32, i32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let ratio = (max_w as f32 / w).min(max_h as f32 / h).min(1.0);
    let size = |v: f32| ((v * ratio).round() as i32).max(1);
    (size(w), size(h))
}

/// 窗口内容的全部状态，不含窗口句柄与编辑框。
pub struct TranslateModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub frame: CapturedFrame,
    pub img_rect: PhysicalRect,
    pub ocr_loading: bool,
    pub trans_loading: bool,
    pub ocr_error: Option<String>,
    pub lines: Vec<OcrLine>,
    pub words: Vec<SelectableWord>,
    pub selected_words: Vec<bool>,
    pub drag_anchor: Option<PhysicalPoint>,
    pub drag_current: Option<PhysicalPoint>,
    pub hovered_word: Option<usize>,
    pub hovered_btn: Option<BtnId>,
    /// 是否显示文字框。
    pub show_text: bool,
    /// 文字框里是译文还是原文。
    pub show_translation: bool,
    pub show_translation_overlay: bool,
    pub source_full_text: String,
    pub full_translated: String,
    pub line_translations: Vec<String>,
    pub trans_error: Option<String>,
    /// 缩小后的图片，大小不变就不用重算。
    scaled: Option<(i32, i32, Vec<u8>)>,
    pub toast: Option<&'static str>,
    pub btns: Vec<BtnHit>,
}

impl TranslateModel {
    pub fn new(frame: CapturedFrame, scale: f32, width: i32, height: i32) -> Self {
        Self {
            scale,
            width,
            height,
            frame,
            img_rect: PhysicalRect::default(),
            ocr_loading: true,
            trans_loading: false,
            ocr_error: None,
            lines: Vec::new(),
            words: Vec::new(),
            selected_words: Vec::new(),
            drag_anchor: None,
            drag_current: None,
            hovered_word: None,
            hovered_btn: None,
            show_text: true,
            show_translation: false,
            show_translation_overlay: false,
            source_full_text: String::new(),
            full_translated: String::new(),
            line_translations: Vec::new(),
            trans_error: None,
            scaled: None,
            toast: None,
            btns: Vec::with_capacity(8),
        }
    }

    pub fn img_to_client(&self, r: PhysicalRect) -> PhysicalRect {
        map_img_to_client(self.img_rect, self.frame.width(), self.frame.height(), r)
    }

    pub fn hit_word(&self, pt: PhysicalPoint) -> Option<usize> {
        self.words.iter().enumerate().find_map(|(i, w)| {
            let cr = self.img_to_client(w.img_bounds);
            let padded = PhysicalRect::new(cr.x - 2, cr.y - 2, cr.width + 4, cr.height + 4);
            padded.contains(pt).then_some(i)
        })
    }

    pub fn has_selection(&self) -> bool {
        self.selected_words.iter().any(|&s| s)
    }

    pub fn selected_text(&self) -> String {
        if self.words.is_empty() {
            return self.source_full_text.clone();
        }
        let any_sel = self.has_selection();
        let is_selected =
            |i: usize| !any_sel || self.selected_words.get(i).copied().unwrap_or(false);
        let mut out = String::new();
        let mut i = 0;
        while i < self.words.len() {
            // 同一行的词连续存放，按行成组拼接，行与行之间换行。
            let line_idx = self.words[i].line_idx;
            let start = i;
            while i < self.words.len() && self.words[i].line_idx == line_idx {
                i += 1;
            }
            let group: Vec<usize> = (start..i).filter(|&j| is_selected(j)).collect();
            if group.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&self.line_selected_text(line_idx, start..i, &group));
        }
        out
    }

    /// 拼一行里选中的词。本地 OCR 逐字给词框，按词拼接时启发式插空格会把
    /// 英文/数字拆成「2 0 2 6」，所以优先以行文本为准对齐：词的非空白字符
    /// 与行文本逐一对应，空格只保留行文本里真实存在的那一个。对齐不上
    /// （行文本缺失、字符对不上）时回退旧的 ASCII 相邻插空格拼接。
    fn line_selected_text(
        &self,
        line_idx: usize,
        line_words: std::ops::Range<usize>,
        selected: &[usize],
    ) -> String {
        if let Some(line) = self.lines.get(line_idx) {
            if let Some(text) =
                align_selected_with_line(&line.text, &self.words, line_words, selected)
            {
                return text;
            }
        }
        let mut out = String::new();
        let mut last_ascii = false;
        for &j in selected {
            let w = &self.words[j];
            let cur_ascii = w.text.chars().next().is_some_and(|c| c.is_ascii());
            if last_ascii && cur_ascii {
                out.push(' ');
            }
            out.push_str(&w.text);
            last_ascii = w.text.chars().last().is_some_and(|c| c.is_ascii());
        }
        out
    }

    pub fn update_drag_selection(&mut self) {
        let (Some(a), Some(b)) = (self.drag_anchor, self.drag_current) else {
            return;
        };
        let drag_rc = PhysicalRect::from_points(a, b);
        let start_idx = self.hit_word(a);
        let end_idx = self.hit_word(b);
        let range = match (start_idx, end_idx) {
            (Some(i), Some(j)) => Some(i.min(j)..=i.max(j)),
            _ => None,
        };
        let img_rect = self.img_rect;
        let fw = self.frame.width();
        let fh = self.frame.height();
        for (i, sel) in self.selected_words.iter_mut().enumerate() {
            let in_range = range.as_ref().is_some_and(|r| r.contains(&i));
            let in_box = map_img_to_client(img_rect, fw, fh, self.words[i].img_bounds)
                .intersect(&drag_rc)
                .is_some();
            *sel = in_range || in_box;
        }
    }

    pub fn select_all(&mut self) {
        self.selected_words.fill(true);
    }

    fn has_text(&self) -> bool {
        !self.source_full_text.trim().is_empty()
    }

    /// 识别结果带位置时才能把译文盖在图上。
    fn can_overlay(&self) -> bool {
        self.lines
            .iter()
            .any(|l| l.bounds.width > 0 && l.bounds.height > 0)
    }

    /// 「复制」会得到什么：图上选中的字优先，否则是文字框里正显示的那一份。
    pub fn copy_text(&self) -> (String, &'static str) {
        if self.has_selection() {
            let done = tr!("已复制选中文字", "Selected text copied");
            return (self.selected_text(), done);
        }
        if self.show_text && self.show_translation {
            let done = tr!("已复制译文", "Translation copied");
            return (self.full_translated.clone(), done);
        }
        let done = tr!("已复制原文", "Original text copied");
        (self.source_full_text.clone(), done)
    }

    /// 文字框里的内容，没有结果时是提示。
    pub fn text_content(&self) -> String {
        if self.ocr_loading {
            return tr!("正在识别图中文字...", "Reading the text in the image...").into();
        }
        if let Some(e) = &self.ocr_error {
            return trf!(
                "识别失败：{e}\n\n可以在「设置中心 → 文字识别」打开「失败时回退到 Windows OCR」，或者换一个引擎。",
                "Recognition failed: {e}\n\nIn \"Settings → Text recognition\", turn on \"Fall back to Windows OCR on failure\" or choose another engine."
            );
        }
        if !self.has_text() {
            return tr!(
                "没有认出文字。框大一点，或者换一处更清晰的地方再试。",
                "No text found. Try a larger selection or an area with clearer text."
            )
            .into();
        }
        if !self.show_translation {
            return self.source_full_text.clone();
        }
        match &self.trans_error {
            Some(e) => trf!("翻译失败：{e}", "Translation failed: {e}"),
            None if self.full_translated.is_empty() => tr!("正在翻译...", "Translating...").into(),
            None => self.full_translated.clone(),
        }
    }

    /// 图片与文字框的位置。右边和下面都试一遍，取图片能显示得更大的那种。
    fn layout(&self) -> (PhysicalRect, Option<PhysicalRect>) {
        let s = PanelTheme::for_scale(self.scale).scale;
        let px = |v: f32| (v * s).round() as i32;
        let pad = px(PAD);
        let (fw, fh) = (self.frame.width(), self.frame.height());
        let w = (self.width - pad * 2).max(1);
        let h = (self.height - px(BAR) - pad * 2).max(1);
        let rect = |x, y, w: i32, h: i32| {
            PhysicalRect::new(pad + x, pad + y, w.max(1) as u32, h.max(1) as u32)
        };
        if !self.show_text {
            let (iw, ih) = fit(fw, fh, w, h);
            return (rect((w - iw) / 2, (h - ih) / 2, iw, ih), None);
        }
        let text_w = px(200.0).max(w * 3 / 10);
        let text_h = px(96.0).max(h / 4);
        let right = fit(fw, fh, (w - pad - text_w).max(1), h);
        let below = fit(fw, fh, w, (h - pad - text_h).max(1));
        if right.0 > below.0 || (right.0 == below.0 && !is_wide(fw, fh)) {
            let (iw, ih) = right;
            let x = iw + pad;
            return (rect(0, (h - ih) / 2, iw, ih), Some(rect(x, 0, w - x, h)));
        }
        let (iw, ih) = below;
        let y = ih + pad;
        (rect((w - iw) / 2, 0, iw, ih), Some(rect(0, y, w, h - y)))
    }

    /// 文字框里放字的区域，隐藏时为空。
    pub fn text_area(&self) -> Option<PhysicalRect> {
        let (_, card) = self.layout();
        let card = card?;
        let inset = (10.0 * PanelTheme::for_scale(self.scale).scale).round() as i32;
        Some(PhysicalRect::new(
            card.x + inset,
            card.y + inset,
            (card.width as i32 - inset * 2).max(1) as u32,
            (card.height as i32 - inset * 2).max(1) as u32,
        ))
    }

    fn blit_image(&mut self, dst: &mut [u8]) {
        let r = self.img_rect;
        let (w, h) = (r.width as i32, r.height as i32);
        let (fw, fh) = (self.frame.width(), self.frame.height());
        if fw == 0 || fh == 0 {
            return;
        }
        let full = (w as u32, h as u32) == (fw, fh);
        if !full && !matches!(&self.scaled, Some((a, b, _)) if (*a, *b) == (w, h)) {
            let small = shrink(&self.frame, w as usize, h as usize);
            self.scaled = Some((w, h, small));
        }
        let src = match &self.scaled {
            Some((_, _, small)) if !full => small,
            _ => &self.frame.bgra,
        };
        let cols = w.min(self.width - r.x).max(0) as usize * 4;
        for y in 0..h.min(self.height - r.y).max(0) {
            let from = (y * w) as usize * 4;
            let to = ((r.y + y) * self.width + r.x) as usize * 4;
            dst[to..to + cols].copy_from_slice(&src[from..from + cols]);
            for px in dst[to..to + cols].as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }

    /// 画整个窗口并更新图片位置与按钮命中区，返回待绘文字。`bgra` 须为窗口大小。
    pub fn render(&mut self, bgra: &mut [u8], translucent: bool) -> Vec<TextRun> {
        let (w, h) = (self.width, self.height);
        let s = PanelTheme::for_scale(self.scale).scale;
        let palette = active_palette(translucent);
        let (img, card) = self.layout();
        self.img_rect = img;
        self.btns.clear();
        let mut texts = Vec::with_capacity(16);

        {
            let mut surface = canvas(bgra, w, h, translucent);
            if translucent {
                surface.clear_transparent();
            }
            surface.fill_rect(0, 0, w, h, palette.canvas_bg);
            surface.draw_soft_shadow(img, 4.0 * s, (3.0 * s).round() as i32);
        }
        self.blit_image(bgra);

        let mut surface = canvas(bgra, w, h, translucent);
        surface.stroke_rounded_rect(img, 2.0, 1.0, palette.border);
        self.draw_marks(&mut surface, s, &palette, &mut texts);
        if let Some(card) = card {
            // 与系统文本框同色，看起来是一整块。
            let [r, g, b, _] = palette.edit_bg_colorref.to_le_bytes();
            surface.fill_rounded_rect(card, 8.0 * s, Rgba::new(r, g, b, 255));
            surface.stroke_rounded_rect(card, 8.0 * s, 1.0, palette.border);
        }
        self.draw_bar(&mut surface, s, &palette, &mut texts);
        texts
    }

    /// 图上的选字高亮，或者盖在原处的译文。
    fn draw_marks(
        &self,
        surface: &mut Surface<'_>,
        s: f32,
        palette: &UiPalette,
        texts: &mut Vec<TextRun>,
    ) {
        if self.show_translation_overlay && self.overlay_fits() {
            for (line, trans) in self.lines.iter().zip(&self.line_translations) {
                if line.bounds.width == 0 {
                    continue;
                }
                let r = self.img_to_client(line.bounds);
                let r = PhysicalRect::new(
                    r.x - 3,
                    r.y - 2,
                    (r.width + 6).max(40),
                    (r.height + 4).max((22.0 * s).round() as u32),
                );
                surface.fill_rounded_rect(r, 4.0 * s, palette.card_elevated_bg);
                surface.stroke_rounded_rect(r, 4.0 * s, 1.0, palette.border);
                texts.push(TextRun {
                    x: r.x + 4,
                    y: r.y,
                    width: (r.width as i32 - 8).max(20),
                    height: r.height as i32,
                    text: trans.clone(),
                    style: TextStyle::UiSemibold,
                    align: TextAlign::LeftEllipsis,
                    color: palette.text_primary,
                });
            }
            return;
        }
        let blue = |a| Rgba::new(ACCENT.r, ACCENT.g, ACCENT.b, a);
        for (i, word) in self.words.iter().enumerate() {
            let selected = self.selected_words.get(i).copied().unwrap_or(false);
            if selected || self.hovered_word == Some(i) {
                let r = self.img_to_client(word.img_bounds);
                surface.fill_rounded_rect(r, 3.0 * s, blue(if selected { 0x62 } else { 0x22 }));
            }
        }
        if let (Some(a), Some(b)) = (self.drag_anchor, self.drag_current) {
            let drag = PhysicalRect::from_points(a, b);
            if drag.width > 3 || drag.height > 3 {
                surface.stroke_rounded_rect(drag, 2.0, 1.0, ACCENT);
            }
        }
    }

    /// 译文逐行对得上，能盖到原处。
    fn overlay_fits(&self) -> bool {
        !self.full_translated.is_empty() && self.line_translations.len() == self.lines.len()
    }

    /// 底栏：原文 / 译文、两个图标开关、状态、复制。
    fn draw_bar(
        &mut self,
        surface: &mut Surface<'_>,
        s: f32,
        palette: &UiPalette,
        texts: &mut Vec<TextRun>,
    ) {
        let px = |v: f32| (v * s).round() as i32;
        let (w, bar, pad) = (self.width, px(BAR), px(PAD));
        let top = self.height - bar;
        surface.replace_rect(0, top, w, bar, palette.header_bg);
        surface.fill_rect(0, top, w, 1, palette.border);
        let size = px(28.0);
        let y = top + (bar - size) / 2;
        let ready = self.has_text();

        // 原文 / 译文
        let tabs = [
            (BtnId::ShowSource, tr!("原文", "Original"), false),
            (BtnId::ShowTranslation, tr!("译文", "Translation"), true),
        ];
        let inset = px(2.0);
        // 按内容定宽：左右留白随字号推导（Compact 档 14 字号左右各 9）。
        let widths = tabs.map(|(_, label, _)| {
            text_button_width(
                &[label],
                TextStyle::UiBodySemibold,
                PadDensity::Compact,
                s,
                0,
            )
        });
        let track = PhysicalRect::new(
            pad,
            y,
            (widths[0] + widths[1] + inset * 2) as u32,
            size as u32,
        );
        surface.fill_rounded_rect(track, 7.0 * s, palette.key_bg);
        surface.stroke_rounded_rect(track, 7.0 * s, 1.0, palette.border);
        let mut x = pad + inset;
        for ((id, label, translation), tab_w) in tabs.into_iter().zip(widths) {
            let r = PhysicalRect::new(x, y + inset, tab_w as u32, (size - inset * 2) as u32);
            let active = self.show_text && self.show_translation == translation;
            if active {
                surface.fill_rounded_rect(r, 5.0 * s, palette.card_elevated_bg);
                surface.stroke_rounded_rect(r, 5.0 * s, 1.0, palette.border);
            } else if ready && self.hovered_btn == Some(id) {
                surface.fill_rounded_rect(r, 5.0 * s, palette.hover);
            }
            texts.push(TextRun {
                x: r.x,
                y: r.y,
                width: tab_w,
                height: r.height as i32,
                text: label.into(),
                style: if active {
                    TextStyle::UiBodySemibold
                } else {
                    TextStyle::UiBody
                },
                align: TextAlign::Center,
                color: if active {
                    palette.text_primary
                } else if ready {
                    palette.text_muted
                } else {
                    palette.icon_disabled
                },
            });
            if ready {
                self.btns.push(BtnHit { id, rect: r });
            }
            x += tab_w;
        }
        x += inset + px(8.0);

        // 图标开关
        let toggles = [
            (
                BtnId::ToggleOverlay,
                self.show_translation_overlay,
                self.can_overlay(),
            ),
            (BtnId::ToggleText, false, true),
        ];
        for (id, active, enabled) in toggles {
            let r = PhysicalRect::new(x, y, size as u32, size as u32);
            let hovered = self.hovered_btn == Some(id);
            let theme = ToolbarTheme::for_scale(self.scale);
            draw_toolbar_button_bg_themed(surface, r, active, hovered, !enabled, theme, palette);
            let color = toolbar_icon_color_themed(active, !enabled, palette);
            let (cx, cy) = (
                r.x as f32 + r.width as f32 * 0.5,
                r.y as f32 + r.height as f32 * 0.5,
            );
            if id == BtnId::ToggleOverlay {
                let icon = ToolbarAction::Translate;
                draw_toolbar_icon_sized(surface, icon, cx, cy, ui_icon_box_px(s), color);
            } else {
                draw_eye_icon(surface, cx, cy, s, self.show_text, color);
            }
            if enabled {
                self.btns.push(BtnHit { id, rect: r });
            }
            x += size + px(2.0);
        }
        x += px(8.0);

        // 复制
        let labels = [tr!("复制选中", "Copy selected"), tr!("复制", "Copy")];
        let copy_w = button_width(76.0, &labels, s);
        let copy = PhysicalRect::new(w - pad - copy_w, y, copy_w as u32, size as u32);
        let enabled = !self.copy_text().0.trim().is_empty();
        draw_modern_button_themed(
            surface,
            copy,
            labels[usize::from(!self.has_selection())],
            ButtonStyle {
                variant: ButtonVariant::Primary,
                hovered: self.hovered_btn == Some(BtnId::Copy),
                disabled: !enabled,
            },
            PanelTheme::for_scale(self.scale),
            palette,
            texts,
        );
        if enabled {
            let id = BtnId::Copy;
            self.btns.push(BtnHit { id, rect: copy });
        }

        let (text, color) = self.status(palette);
        texts.push(TextRun {
            x,
            y: top,
            width: (copy.x - x - px(8.0)).max(20),
            height: bar,
            text,
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color,
        });
    }

    /// 底栏中间的一句话：停在图标上时说明它做什么，其余时候说当前状态。
    fn status(&self, palette: &UiPalette) -> (String, Rgba) {
        let hint = |text: &str| (text.to_string(), palette.text_hint);
        match self.hovered_btn {
            Some(BtnId::ToggleOverlay) if self.show_translation_overlay => {
                return hint(tr!("收起图上的译文", "Remove from image"));
            }
            Some(BtnId::ToggleOverlay) => {
                return hint(tr!("把译文盖在图上", "Show on the image"));
            }
            Some(BtnId::ToggleText) if self.show_text => {
                return hint(tr!("只看图片", "Image only"));
            }
            Some(BtnId::ToggleText) => return hint(tr!("显示文字", "Show text")),
            _ => {}
        }
        if let Some(toast) = self.toast {
            return (format!("✓ {toast}"), palette.success_text);
        }
        if self.ocr_loading {
            return hint(tr!("识别中...", "Reading..."));
        }
        if self.ocr_error.is_some() {
            return (tr!("识别失败", "Recognition failed").into(), DANGER);
        }
        if self.show_translation_overlay && !self.overlay_fits() {
            if self.trans_loading {
                return hint(tr!("正在翻译...", "Translating..."));
            }
            let text = if self.trans_error.is_some() {
                tr!("翻译失败", "Translation failed")
            } else {
                tr!("译文行数对不上，盖不到图上", "Lines don't match the image")
            };
            return (text.into(), DANGER);
        }
        if !self.has_text() {
            return hint(tr!("没有认出文字", "No text found"));
        }
        if self.words.is_empty() || self.show_translation_overlay {
            return (
                trf!("{} 行", "{} lines", self.lines.len()),
                palette.text_hint,
            );
        }
        (
            trf!(
                "{} 行 · 可在图上划选",
                "{} lines · Drag to select",
                self.lines.len()
            ),
            palette.text_hint,
        )
    }
}

/// 把一行全部词的非空白字符与行文本逐一对齐，算出每个词在行文本中的
/// 字符区间，再按选中词的区间取字：相邻选中词之间在行文本里隔着空白时
/// 补一个空格，否则直接相连。任一字符对不上或行文本有剩余非空白字符时
/// 返回 `None`，由调用方回退旧拼接。思路借鉴 RustPin 的行文本对齐修复
/// （just4pepsi/RustPin commit c43ebf6，MIT），此处为独立实现。
fn align_selected_with_line(
    line_text: &str,
    words: &[SelectableWord],
    line_words: std::ops::Range<usize>,
    selected: &[usize],
) -> Option<String> {
    let chars: Vec<char> = line_text.chars().collect();
    // 每个词在行文本中的 [start, end) 字符区间（只覆盖非空白字符）。
    let mut spans: Vec<Option<(usize, usize)>> = vec![None; words.len()];
    let mut pos = 0;
    for j in line_words {
        let mut span: Option<(usize, usize)> = None;
        for c in words[j].text.chars().filter(|c| !c.is_whitespace()) {
            while pos < chars.len() && chars[pos].is_whitespace() {
                pos += 1;
            }
            if chars.get(pos) != Some(&c) {
                return None;
            }
            span = Some((span.map_or(pos, |(s, _)| s), pos + 1));
            pos += 1;
        }
        spans[j] = span;
    }
    // 行文本里不能剩下没被词框覆盖的非空白字符，否则对齐不可信。
    if chars[pos..].iter().any(|c| !c.is_whitespace()) {
        return None;
    }
    let mut out = String::new();
    let mut prev_end: Option<usize> = None;
    for &j in selected {
        // 纯空白词框没有区间，跳过即可，不影响相邻词的空格判断。
        let Some((start, end)) = spans[j] else {
            continue;
        };
        if let Some(prev) = prev_end {
            if chars[prev..start].iter().any(|c| c.is_whitespace()) {
                out.push(' ');
            }
        }
        out.extend(&chars[start..end]);
        prev_end = Some(end);
    }
    Some(out)
}

/// 缩小图片，每个点取它盖住的那一片的平均，字才不会缺笔画。
fn shrink(frame: &CapturedFrame, w: usize, h: usize) -> Vec<u8> {
    let (fw, fh) = (frame.width() as usize, frame.height() as usize);
    let span = |i: usize, from: usize, to: usize| {
        let start = i * from / to;
        start..((i + 1) * from).div_ceil(to).clamp(start + 1, from)
    };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let rows = span(y, fh, h);
        for x in 0..w {
            let cols = span(x, fw, w);
            let n = (rows.len() * cols.len()) as u32;
            let mut sum = [0u32; 4];
            for row in rows.clone() {
                let line = &frame.bgra[(row * fw + cols.start) * 4..][..cols.len() * 4];
                for px in line.as_chunks::<4>().0 {
                    for (total, c) in sum.iter_mut().zip(px) {
                        *total += u32::from(*c);
                    }
                }
            }
            out.extend(sum.map(|c| (c / n) as u8));
        }
    }
    out
}

fn canvas(bgra: &mut [u8], w: i32, h: i32, translucent: bool) -> Surface<'_> {
    if translucent {
        Surface::new_premultiplied(w as usize, h as usize, bgra)
    } else {
        Surface::new(w as usize, h as usize, bgra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(w: u32, h: u32, scale: f32) -> TranslateModel {
        let frame = CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, w, h),
            bgra: vec![200; (w * h * 4) as usize],
        };
        let (cw, ch) = preferred_size(&frame, scale);
        let mut m = TranslateModel::new(frame, scale, cw, ch);
        m.ocr_loading = false;
        m.lines = vec![OcrLine {
            text: "hi".into(),
            bounds: PhysicalRect::new(0, 0, w, h),
            words: Vec::new(),
        }];
        m.source_full_text = "hi".into();
        m
    }

    #[test]
    fn nothing_overlaps_at_any_size() {
        for (w, h) in [(20, 12), (560, 320), (300, 700), (2400, 300), (900, 1600)] {
            for scale in [1.0, 1.5] {
                let mut m = model(w, h, scale);
                let least = min_size(scale);
                for (cw, ch) in [(m.width, m.height), least, (least.0 * 3, least.1)] {
                    (m.width, m.height) = (cw, ch);
                    m.render(&mut vec![0; (cw * ch * 4) as usize], false);
                    let text = m.layout().1.unwrap();
                    let bar = (BAR * scale).round() as i32;
                    let body = PhysicalRect::new(0, 0, cw as u32, (ch - bar) as u32);
                    assert_eq!(m.img_rect.intersect(&text), None);
                    assert_eq!(m.img_rect.intersect(&body), Some(m.img_rect));
                    assert_eq!(text.intersect(&body), Some(text));
                    assert_eq!(m.btns.len(), 5);
                    for (i, a) in m.btns.iter().enumerate() {
                        let apart = |b: &BtnHit| a.rect.intersect(&b.rect).is_none();
                        assert!(m.btns[..i].iter().all(apart), "{w}×{h}");
                    }
                }
            }
        }
    }

    /// 按行文本与逐字词框造一个模型，`selected` 为选中的词下标。
    fn ocr_model(lines: &[&str], selected: &[usize]) -> TranslateModel {
        let mut m = model(400, 200, 1.0);
        m.lines.clear();
        m.words.clear();
        for (line_idx, text) in lines.iter().enumerate() {
            m.lines.push(OcrLine {
                text: (*text).into(),
                bounds: PhysicalRect::new(0, 0, 400, 20),
                words: Vec::new(),
            });
            // 本地 OCR 逐字给词框，空格没有词框。
            for c in text.chars().filter(|c| !c.is_whitespace()) {
                m.words.push(SelectableWord {
                    line_idx,
                    text: c.to_string(),
                    img_bounds: PhysicalRect::new(0, 0, 10, 20),
                });
            }
        }
        m.selected_words = (0..m.words.len()).map(|i| selected.contains(&i)).collect();
        m.source_full_text = lines.join("\n");
        m
    }

    #[test]
    fn selected_text_keeps_only_real_spaces() {
        // 逐字词框的数字/英文不再被拆成「2 0 2 6」。
        let m = ocr_model(&["2026"], &[0, 1, 2, 3]);
        assert_eq!(m.selected_text(), "2026");
        // 行文本里真实存在的词间空格保留，词内不插。
        let m = ocr_model(&["hello world"], &(0..10).collect::<Vec<_>>());
        assert_eq!(m.selected_text(), "hello world");
        // 中文混排：中文与英文之间行文本没空格就不补。
        let m = ocr_model(&["你好Din世界"], &(0..7).collect::<Vec<_>>());
        assert_eq!(m.selected_text(), "你好Din世界");
        let m = ocr_model(&["版本 v2 发布"], &(0..6).collect::<Vec<_>>());
        assert_eq!(m.selected_text(), "版本 v2 发布");
        // 部分划选：只选后半，空格判断以行文本为准。
        let m = ocr_model(&["hello world"], &[5, 6, 7, 8, 9]);
        assert_eq!(m.selected_text(), "world");
        let m = ocr_model(&["hello brave world"], &[0, 1, 2, 3, 4, 10, 11, 12, 13, 14]);
        assert_eq!(m.selected_text(), "hello world");
        // 多行之间换行，行内不乱加空格。
        let m = ocr_model(&["abc", "def"], &[0, 1, 2, 3, 4, 5]);
        assert_eq!(m.selected_text(), "abc\ndef");
    }

    #[test]
    fn selected_text_falls_back_when_alignment_fails() {
        // 行文本与词框字符对不上时回退旧拼接，不丢字。
        let mut m = ocr_model(&["hello"], &[0, 1, 2, 3, 4]);
        m.lines[0].text = "hallo".into();
        assert_eq!(m.selected_text(), "h e l l o");
        // 没有对应行文本时同样回退。
        let mut m = ocr_model(&["hi"], &[0, 1]);
        m.lines.clear();
        assert_eq!(m.selected_text(), "h i");
    }

    #[test]
    fn copy_follows_what_is_on_screen() {
        let mut m = model(100, 40, 1.0);
        assert_eq!(m.copy_text().0, "hi");
        m.show_translation = true;
        assert_eq!(m.copy_text().0, "", "还没有译文");
        m.trans_error = Some("断网".into());
        assert_eq!(m.copy_text().0, "", "报错不能当译文复制");
        assert!(m.text_content().contains("断网"));
        m.trans_error = None;
        m.full_translated = "你好".into();
        assert_eq!(m.copy_text().0, "你好");
        m.show_text = false;
        assert_eq!(m.copy_text().0, "hi");
    }
}
