//! 文字识别与翻译窗口的选字状态、布局与绘制。

use din_core::{tr, trf, CapturedFrame, OcrLine, PhysicalPoint, PhysicalRect, Rgba};

use crate::appearance::active_palette;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, ACCENT, DANGER};
use crate::widgets::fit_width;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnId {
    CopySelection,
    ToggleTranslate,
    ToggleOverlay,
    ToggleCompare,
    CardCopySource,
    CardCopyTrans,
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

pub fn blit_scaled_frame(
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    frame: &CapturedFrame,
    rc: PhysicalRect,
) {
    let sw = frame.width() as usize;
    let sh = frame.height() as usize;
    let dw = rc.width as usize;
    let dh = rc.height as usize;
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return;
    }
    for y in 0..dh {
        let py = rc.y + y as i32;
        if py < 0 || py >= dst_h as i32 {
            continue;
        }
        let sy = (y * sh / dh).min(sh - 1);
        let src_row = sy * sw * 4;
        let dst_row = py as usize * dst_w * 4;
        for x in 0..dw {
            let px = rc.x + x as i32;
            if px < 0 || px >= dst_w as i32 {
                continue;
            }
            let sx = (x * sw / dw).min(sw - 1);
            let s_off = src_row + sx * 4;
            let d_off = dst_row + px as usize * 4;
            dst[d_off] = frame.bgra[s_off];
            dst[d_off + 1] = frame.bgra[s_off + 1];
            dst[d_off + 2] = frame.bgra[s_off + 2];
            dst[d_off + 3] = 255;
        }
    }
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
    pub show_compare_pane: bool,
    pub show_translation_pane: bool,
    pub show_translation_overlay: bool,
    pub source_full_text: String,
    pub full_translated: String,
    pub line_translations: Vec<String>,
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
            show_compare_pane: true,
            show_translation_pane: false,
            show_translation_overlay: false,
            source_full_text: String::new(),
            full_translated: String::new(),
            line_translations: Vec::new(),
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
        let mut out = String::new();
        let mut last_line: Option<usize> = None;
        let mut last_ascii = false;
        for (i, w) in self.words.iter().enumerate() {
            if any_sel && !self.selected_words.get(i).copied().unwrap_or(false) {
                continue;
            }
            if let Some(prev) = last_line {
                if prev != w.line_idx {
                    out.push('\n');
                } else {
                    let cur_ascii = w.text.chars().next().is_some_and(|c| c.is_ascii());
                    if last_ascii && cur_ascii {
                        out.push(' ');
                    }
                }
            }
            out.push_str(&w.text);
            last_line = Some(w.line_idx);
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

    /// 纯几何计算右侧「原文 / 译文对照栏」布局（译文默认隐藏，开启时再一分为二）。
    pub fn compute_compare_layout(&self) -> Option<(i32, PhysicalRect, Option<PhysicalRect>)> {
        if !self.show_compare_pane {
            return None;
        }
        let s = self.scale;
        let footer_h = (64.0 * s).round() as i32;
        let pane_w = ((self.width as f32 * 0.38).round() as i32)
            .clamp((280.0 * s).round() as i32, (420.0 * s).round() as i32);
        let pane_x = (self.width - pane_w).max(200);
        let pad = (14.0 * s).round() as i32;
        let gap = (12.0 * s).round() as i32;
        let card_w = (pane_w - pad * 2).max(120);
        let full_h = (self.height - footer_h - pad * 2).max(160);

        if !self.show_translation_pane {
            let card1 = PhysicalRect::new(pane_x + pad, pad, card_w as u32, full_h as u32);
            return Some((pane_x, card1, None));
        }

        let avail_h = (full_h - gap).max(160);
        let card_h = avail_h / 2;
        let card1 = PhysicalRect::new(pane_x + pad, pad, card_w as u32, card_h as u32);
        let card2 = PhysicalRect::new(
            pane_x + pad,
            pad + card_h + gap,
            card_w as u32,
            (avail_h - card_h) as u32,
        );
        Some((pane_x, card1, Some(card2)))
    }

    /// 画整个窗口并更新图片位置与按钮命中区，返回待绘文字。`bgra` 须为窗口大小。
    pub fn render(&mut self, bgra: &mut [u8], translucent: bool) -> Vec<TextRun> {
        let w = self.width;
        let h = self.height;
        let pt = PanelTheme::for_scale(self.scale);
        let s = pt.scale;
        let palette = active_palette(translucent);
        let footer_h = (64.0 * s).round() as i32;
        let pad = (16.0 * s).round() as i32;
        let compare_layout = self.compute_compare_layout();
        let left_area_w = compare_layout.map(|(px, _, _)| px).unwrap_or(w);
        let stage_w = (left_area_w - pad * 2).max(60);
        let stage_h = (h - footer_h - pad * 2).max(60);

        let fw = self.frame.width().max(1) as f32;
        let fh = self.frame.height().max(1) as f32;
        let ratio = (stage_w as f32 / fw).min(stage_h as f32 / fh).min(1.0);
        let draw_w = ((fw * ratio).round() as i32).max(1);
        let draw_h = ((fh * ratio).round() as i32).max(1);
        let img_x = pad + (stage_w - draw_w) / 2;
        let img_y = pad + (stage_h - draw_h) / 2;
        self.img_rect = PhysicalRect::new(img_x, img_y, draw_w as u32, draw_h as u32);

        self.btns.clear();
        let mut texts = Vec::with_capacity(40);

        // 1. 铺底画布与左侧原图
        {
            let mut surface = if translucent {
                let mut surf = Surface::new_premultiplied(w as usize, h as usize, bgra);
                surf.clear_transparent();
                surf
            } else {
                Surface::new(w as usize, h as usize, bgra)
            };
            surface.fill_rect(0, 0, w, h, palette.canvas_bg);
            surface.draw_soft_shadow(self.img_rect, 6.0 * s, (3.0 * s).round() as i32);
        }
        blit_scaled_frame(bgra, w as usize, h as usize, &self.frame, self.img_rect);

        // 2. 叠加原图文字选中高亮 / 右侧对照栏卡片 / 底部现代操作栏
        let img_rect = self.img_rect;
        let frame_w = self.frame.width();
        let frame_h = self.frame.height();
        let has_sel = self.has_selection();
        {
            let mut surface = if translucent {
                Surface::new_premultiplied(w as usize, h as usize, bgra)
            } else {
                Surface::new(w as usize, h as usize, bgra)
            };
            surface.stroke_rounded_rect(img_rect, 2.0, 1.0, palette.border);

            if self.show_translation_overlay && !self.full_translated.is_empty() {
                let has_line_boxes = self
                    .lines
                    .iter()
                    .any(|l| l.bounds.width > 0 && l.bounds.height > 0);
                if has_line_boxes && self.line_translations.len() == self.lines.len() {
                    for (line, trans) in self.lines.iter().zip(&self.line_translations) {
                        let cr = map_img_to_client(img_rect, frame_w, frame_h, line.bounds);
                        let box_rc = PhysicalRect::new(
                            cr.x - 3,
                            cr.y - 2,
                            (cr.width + 6).max(40),
                            (cr.height + 4).max((22.0 * s).round() as u32),
                        );
                        surface.fill_rounded_rect(box_rc, 4.0 * s, palette.card_elevated_bg);
                        surface.stroke_rounded_rect(box_rc, 4.0 * s, 1.0, palette.border);
                        texts.push(TextRun {
                            x: box_rc.x + 4,
                            y: box_rc.y,
                            width: (box_rc.width as i32 - 8).max(20),
                            height: box_rc.height as i32,
                            text: trans.clone(),
                            style: TextStyle::UiSemibold,
                            align: TextAlign::LeftEllipsis,
                            color: palette.text_primary,
                        });
                    }
                }
            } else {
                for (i, w_item) in self.words.iter().enumerate() {
                    let cr = map_img_to_client(img_rect, frame_w, frame_h, w_item.img_bounds);
                    let is_sel = self.selected_words.get(i).copied().unwrap_or(false);
                    let is_hov = self.hovered_word == Some(i);
                    if is_sel {
                        surface.fill_rounded_rect(cr, 3.0 * s, Rgba::new(0x25, 0x89, 0xFF, 0x62));
                    } else if is_hov {
                        surface.fill_rounded_rect(cr, 3.0 * s, Rgba::new(0x25, 0x89, 0xFF, 0x22));
                        surface.stroke_rounded_rect(
                            cr,
                            3.0 * s,
                            1.0,
                            Rgba::new(0x25, 0x89, 0xFF, 0x88),
                        );
                    }
                }
                if let (Some(a), Some(b)) = (self.drag_anchor, self.drag_current) {
                    let drag_rc = PhysicalRect::from_points(a, b);
                    if drag_rc.width > 3 || drag_rc.height > 3 {
                        surface.stroke_rounded_rect(drag_rc, 2.0, 1.0, ACCENT);
                    }
                }
            }

            // 右侧「原文 / 译文对照栏」圆角卡片外框（译文默认不显示）
            if let Some((pane_x, card1, card2_opt)) = compare_layout {
                surface.fill_rect(pane_x, 0, 1, h - footer_h, palette.border);
                let hdr_h = (34.0 * s).round() as i32;
                let mini_w = button_width(54.0, &[tr!("复制", "Copy")], s);
                let mini_h = (24.0 * s).round() as i32;

                let mut cards = vec![(
                    card1,
                    tr!("识别原文", "Original text"),
                    BtnId::CardCopySource,
                    !self.source_full_text.trim().is_empty(),
                )];
                if let Some(card2) = card2_opt {
                    cards.push((
                        card2,
                        tr!("翻译结果", "Translation"),
                        BtnId::CardCopyTrans,
                        !self.full_translated.trim().is_empty(),
                    ));
                }
                for (card, title, btn_id, enabled) in cards {
                    draw_panel_card_themed(&mut surface, card, pt, &palette);
                    surface.fill_rect(
                        card.x + (10.0 * s).round() as i32,
                        card.y + hdr_h,
                        (card.width as i32 - (20.0 * s).round() as i32).max(20),
                        1,
                        palette.border,
                    );
                    texts.push(TextRun {
                        x: card.x + (12.0 * s).round() as i32,
                        y: card.y,
                        width: (card.width as i32 - mini_w - (28.0 * s).round() as i32).max(60),
                        height: hdr_h,
                        text: title.into(),
                        style: TextStyle::UiBodySemibold,
                        align: TextAlign::Left,
                        color: palette.text_primary,
                    });
                    let brc = PhysicalRect::new(
                        card.right() - (10.0 * s).round() as i32 - mini_w,
                        card.y + (hdr_h - mini_h) / 2,
                        mini_w as u32,
                        mini_h as u32,
                    );
                    draw_modern_button_themed(
                        &mut surface,
                        brc,
                        tr!("复制", "Copy"),
                        ButtonStyle {
                            variant: ButtonVariant::Secondary,
                            hovered: self.hovered_btn == Some(btn_id),
                            disabled: !enabled,
                        },
                        pt,
                        &palette,
                        &mut texts,
                    );
                    self.btns.push(BtnHit {
                        id: btn_id,
                        rect: brc,
                    });
                }
            }

            // 底部统一操作栏
            let fy = h - footer_h;
            surface.replace_rect(0, fy, w, footer_h, palette.header_bg);
            surface.fill_rect(0, fy, w, 1, palette.border);

            let b_gap = (8.0 * s).round() as i32;
            let by = fy + (footer_h - pt.btn_h) / 2;
            let has_words = !self.words.is_empty() || !self.source_full_text.trim().is_empty();

            let copy_labels = [
                tr!("复制选中", "Copy selected"),
                tr!("复制全文", "Copy all"),
            ];
            let trans_labels = [
                tr!("隐藏译文", "Hide translation"),
                tr!("显示译文", "Show translation"),
            ];
            let ovl_labels = [
                tr!("原图选字", "Select on image"),
                tr!("译文覆盖", "Overlay"),
            ];
            let cmp_labels = [
                tr!("隐藏原文", "Hide original"),
                tr!("显示原文", "Show original"),
            ];
            let cmp_w = button_width(94.0, &cmp_labels, s);
            let ovl_w = button_width(94.0, &ovl_labels, s);
            let trans_w = button_width(92.0, &trans_labels, s);
            let copy_w = button_width(102.0, &copy_labels, s);

            let cmp_rc = PhysicalRect::new(w - pad - cmp_w, by, cmp_w as u32, pt.btn_h as u32);
            let ovl_rc =
                PhysicalRect::new(cmp_rc.x - b_gap - ovl_w, by, ovl_w as u32, pt.btn_h as u32);
            let trans_rc = PhysicalRect::new(
                ovl_rc.x - b_gap - trans_w,
                by,
                trans_w as u32,
                pt.btn_h as u32,
            );
            let copy_rc = PhysicalRect::new(
                trans_rc.x - b_gap - copy_w,
                by,
                copy_w as u32,
                pt.btn_h as u32,
            );

            let copy_label = copy_labels[usize::from(!has_sel)];
            let trans_label = trans_labels[usize::from(!self.show_translation_pane)];
            let ovl_label = ovl_labels[usize::from(!self.show_translation_overlay)];
            let cmp_label = cmp_labels[usize::from(!self.show_compare_pane)];

            draw_modern_button_themed(
                &mut surface,
                copy_rc,
                copy_label,
                ButtonStyle {
                    variant: ButtonVariant::Primary,
                    hovered: self.hovered_btn == Some(BtnId::CopySelection),
                    disabled: !has_words,
                },
                pt,
                &palette,
                &mut texts,
            );
            draw_modern_button_themed(
                &mut surface,
                trans_rc,
                trans_label,
                ButtonStyle {
                    variant: ButtonVariant::Secondary,
                    hovered: self.hovered_btn == Some(BtnId::ToggleTranslate),
                    disabled: !has_words,
                },
                pt,
                &palette,
                &mut texts,
            );
            draw_modern_button_themed(
                &mut surface,
                ovl_rc,
                ovl_label,
                ButtonStyle {
                    variant: ButtonVariant::Secondary,
                    hovered: self.hovered_btn == Some(BtnId::ToggleOverlay),
                    disabled: !has_words,
                },
                pt,
                &palette,
                &mut texts,
            );
            draw_modern_button_themed(
                &mut surface,
                cmp_rc,
                cmp_label,
                ButtonStyle {
                    variant: ButtonVariant::Secondary,
                    hovered: self.hovered_btn == Some(BtnId::ToggleCompare),
                    disabled: false,
                },
                pt,
                &palette,
                &mut texts,
            );

            self.btns.push(BtnHit {
                id: BtnId::CopySelection,
                rect: copy_rc,
            });
            self.btns.push(BtnHit {
                id: BtnId::ToggleTranslate,
                rect: trans_rc,
            });
            self.btns.push(BtnHit {
                id: BtnId::ToggleOverlay,
                rect: ovl_rc,
            });
            self.btns.push(BtnHit {
                id: BtnId::ToggleCompare,
                rect: cmp_rc,
            });

            // 左侧状态 / 错误原因 / 复制成功 Toast
            if let Some(toast) = self.toast {
                let toast = format!("✓ {toast}");
                let tw = fit_width(
                    (156.0 * s).round() as i32,
                    &[&toast],
                    TextStyle::UiCaption,
                    20.0,
                    s,
                );
                let th = (28.0 * s).round() as i32;
                let tr = PhysicalRect::new(pad, fy + (footer_h - th) / 2, tw as u32, th as u32);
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
            } else {
                let (status, color) = if self.ocr_loading {
                    (
                        tr!("正在识别图中文字...", "Reading the text in the image...").to_string(),
                        palette.text_hint,
                    )
                } else if let Some(err) = &self.ocr_error {
                    (trf!("识别失败：{err}", "Recognition failed: {err}"), DANGER)
                } else if self.lines.is_empty() {
                    (
                        tr!("未在截图中识别到文字", "No text found in the screenshot").to_string(),
                        palette.text_hint,
                    )
                } else {
                    (
                        trf!(
                            "已识别 {} 行 · 左侧原图拖拽划选或右侧直接复制",
                            "{} lines found · Drag to select",
                            self.lines.len()
                        ),
                        palette.text_hint,
                    )
                };
                texts.push(TextRun {
                    x: pad,
                    y: fy,
                    width: (copy_rc.x - pad - (12.0 * s).round() as i32).max(60),
                    height: footer_h,
                    text: status,
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color,
                });
            }
        }

        texts
    }
}
