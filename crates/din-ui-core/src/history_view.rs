//! 截图历史窗口的列表状态、布局与绘制。

use din_core::{tr, trf, CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};

use crate::appearance::active_palette;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::history::HistoryStore;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, ACCENT};
use crate::widgets::fit_width;

pub struct ThumbImage {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryControl {
    Card(usize),
    Refresh,
    ClearAll,
    Pin,
    Copy,
    Save,
    Delete,
}

#[derive(Clone, Copy)]
pub struct HistoryHit {
    pub id: HistoryControl,
    pub rect: PhysicalRect,
}

/// 历史记录里存的来源固定为中文（旧记录也是），显示时再换成当前语言。
pub fn kind_label(kind: &str) -> &str {
    match kind {
        "复制" => tr!("复制", "Copy"),
        "保存" => tr!("保存", "Save"),
        "贴图" => tr!("贴图", "Pin"),
        "截图" => tr!("截图", "Capture"),
        crate::history::RECOVERED => tr!("找回", "Found"),
        other => other,
    }
}

pub fn build_thumbnail(frame: &CapturedFrame, max_w: usize, max_h: usize) -> ThumbImage {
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

pub fn blit_thumb_clipped(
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

/// 窗口内容的全部状态，不含窗口句柄。
pub struct HistoryModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub store: HistoryStore,
    pub thumbs: Vec<Option<ThumbImage>>,
    pub selected: Option<usize>,
    pub hovered: Option<HistoryControl>,
    pub scroll_y: i32,
    pub max_scroll: i32,
    pub toast: Option<&'static str>,
    pub hits: Vec<HistoryHit>,
}

impl HistoryModel {
    pub fn new(store: HistoryStore, scale: f32, width: i32, height: i32) -> Self {
        let mut model = Self {
            scale,
            width,
            height,
            store,
            thumbs: Vec::new(),
            selected: None,
            hovered: None,
            scroll_y: 0,
            max_scroll: 0,
            toast: None,
            hits: Vec::with_capacity(32),
        };
        model.reload();
        model
    }

    /// 重新读取仓库并生成缩略图，选中项失效时回到第一条。
    pub fn reload(&mut self) {
        self.store.reload();
        let max_w = (260.0 * self.scale).round() as usize;
        let max_h = (150.0 * self.scale).round() as usize;
        self.thumbs = self
            .store
            .entries()
            .iter()
            .map(|e| HistoryStore::load_frame(&e.path).map(|f| build_thumbnail(&f, max_w, max_h)))
            .collect();
        if self.store.entries().is_empty() {
            self.selected = None;
        } else if self
            .selected
            .is_none_or(|idx| idx >= self.store.entries().len())
        {
            self.selected = Some(0);
        }
        self.scroll_y = 0;
    }

    pub fn hit(&self, pt: PhysicalPoint) -> Option<HistoryControl> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(pt))
            .map(|h| h.id)
    }

    pub fn selected_frame(&self) -> Option<CapturedFrame> {
        let entry = self.store.entries().get(self.selected?)?;
        HistoryStore::load_frame(&entry.path)
    }

    /// 画整个窗口并更新滚动范围与命中区，返回待绘文字。`bgra` 须为窗口大小。
    pub fn render(&mut self, bgra: &mut [u8], translucent: bool) -> Vec<TextRun> {
        let w = self.width;
        let h = self.height;
        let pt = PanelTheme::for_scale(self.scale);
        let s = pt.scale;
        let palette = active_palette(translucent);
        let header_h = (60.0 * s).round() as i32;
        let footer_h = (66.0 * s).round() as i32;
        let pad = (22.0 * s).round() as i32;
        self.hits.clear();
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
                let mut surf = Surface::new_premultiplied(w as usize, h as usize, bgra);
                surf.clear_transparent();
                surf
            } else {
                Surface::new(w as usize, h as usize, bgra)
            };
            surface.fill_rect(0, 0, w, h, palette.canvas_bg);

            let entries = self.store.entries();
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
                self.max_scroll = 0;
            } else {
                let rows = (entries.len() as i32 + cols - 1) / cols;
                let total_h = pad * 2 + rows * card_h + (rows - 1).max(0) * gap;
                let view_h = (h - header_h - footer_h).max(1);
                self.max_scroll = (total_h - view_h).max(0);
                self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

                for (i, entry) in entries.iter().enumerate() {
                    let col = (i as i32) % cols;
                    let row = (i as i32) / cols;
                    let cx = pad + col * (card_w + gap);
                    let cy = header_h + pad + row * (card_h + gap) - self.scroll_y;
                    if cy + card_h < header_h || cy > h - footer_h {
                        continue;
                    }

                    let card_rc = PhysicalRect::new(cx, cy, card_w as u32, card_h as u32);
                    let is_sel = self.selected == Some(i);
                    let is_hov = self.hovered == Some(HistoryControl::Card(i));
                    surface.fill_rounded_rect(card_rc, 10.0 * s, palette.card_bg);

                    let stage_pad = (8.0 * s).round() as i32;
                    let stage_rc = PhysicalRect::new(
                        cx + stage_pad,
                        cy + stage_pad,
                        (card_w - stage_pad * 2).max(40) as u32,
                        (thumb_stage_h - stage_pad).max(40) as u32,
                    );
                    surface.fill_rounded_rect(stage_rc, 7.0 * s, palette.hover);

                    if let Some(Some(thumb)) = self.thumbs.get(i) {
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
                        self.hits.push(HistoryHit {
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
            if let Some(Some(thumb)) = self.thumbs.get(idx) {
                blit_thumb_clipped(
                    bgra,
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
                Surface::new_premultiplied(w as usize, h as usize, bgra)
            } else {
                Surface::new(w as usize, h as usize, bgra)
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

            let count_text = trf!("共 {} 条", "{} items", self.store.entries().len());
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

            if let Some(toast) = self.toast {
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
            let clear_rc =
                PhysicalRect::new(w - pad - clear_w, btn_y, clear_w as u32, pt.btn_h as u32);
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
                    hovered: self.hovered == Some(HistoryControl::Refresh),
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
                    hovered: self.hovered == Some(HistoryControl::ClearAll),
                    disabled: self.store.entries().is_empty(),
                },
                pt,
                &palette,
                &mut texts,
            );
            self.hits.push(HistoryHit {
                id: HistoryControl::Refresh,
                rect: ref_rc,
            });
            self.hits.push(HistoryHit {
                id: HistoryControl::ClearAll,
                rect: clear_rc,
            });

            // 底栏
            let fy = h - footer_h;
            surface.replace_rect(0, fy, w, footer_h, palette.header_bg);
            surface.fill_rect(0, fy, w, 1, palette.border);

            let has_sel = self
                .selected
                .is_some_and(|i| i < self.store.entries().len());
            let info_str =
                if let Some(entry) = self.selected.and_then(|i| self.store.entries().get(i)) {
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
                    hovered: self.hovered == Some(HistoryControl::Pin),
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
                    hovered: self.hovered == Some(HistoryControl::Copy),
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
                    hovered: self.hovered == Some(HistoryControl::Save),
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
                    hovered: self.hovered == Some(HistoryControl::Delete),
                    disabled: !has_sel,
                },
                pt,
                &palette,
                &mut texts,
            );

            self.hits.push(HistoryHit {
                id: HistoryControl::Pin,
                rect: pin_rc,
            });
            self.hits.push(HistoryHit {
                id: HistoryControl::Copy,
                rect: copy_rc,
            });
            self.hits.push(HistoryHit {
                id: HistoryControl::Save,
                rect: save_rc,
            });
            self.hits.push(HistoryHit {
                id: HistoryControl::Delete,
                rect: del_rc,
            });
        }

        texts
    }
}
