//! 截图历史窗口的列表状态、布局与绘制。

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use din_core::{tr, trf, CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};

use crate::appearance::active_palette;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::history::HistoryStore;
use crate::history_thumbs::{blit_thumb_clipped, ThumbImage, ThumbJob, ThumbLoader};
use crate::host::host;
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, ACCENT};
use crate::widgets::fit_width;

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

/// 卡片上的时间：今天的只写几点，今年的写月日，更早的写年月日。两者格式都是 `YYYY-MM-DD HH:MM`。
fn time_label(then: &str, now: &str) -> String {
    let (Some(day), Some(clock)) = (then.get(..10), then.get(11..)) else {
        return then.to_string();
    };
    if now.starts_with(day) {
        trf!("今天 {}", "Today {}", clock)
    } else if now.get(..5) == day.get(..5) {
        then[5..].to_string()
    } else {
        day.to_string()
    }
}

/// 窗口内容的全部状态，不含窗口句柄。
pub struct HistoryModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub store: HistoryStore,
    /// 已读好的缩略图，按记录号对应；打不开的也记下，不再反复读。
    thumbs: Vec<(u64, Option<ThumbImage>)>,
    loader: Option<ThumbLoader>,
    /// 后台读好一张时调用，由窗口安排重绘。
    notify: Arc<dyn Fn() + Send + Sync>,
    pub selected: Option<usize>,
    pub hovered: Option<HistoryControl>,
    pub scroll_y: i32,
    pub max_scroll: i32,
    pub toast: Option<&'static str>,
    pub hits: Vec<HistoryHit>,
}

impl HistoryModel {
    pub fn new(
        store: HistoryStore,
        scale: f32,
        (width, height): (i32, i32),
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut model = Self {
            scale,
            width,
            height,
            store,
            thumbs: Vec::new(),
            loader: None,
            notify,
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

    /// 重新读取仓库并回到顶部。
    pub fn reload(&mut self) {
        self.sync();
        self.scroll_y = 0;
    }

    /// 与仓库对上：选中的仍是同一张（没了就选原位置），缺的缩略图交给后台读。
    pub fn sync(&mut self) {
        let id_at = |store: &HistoryStore, i: usize| store.entries().get(i).map(|e| e.id);
        let was = self.selected.and_then(|i| id_at(&self.store, i));
        self.store.reload();
        let entries = self.store.entries();
        self.selected = entries
            .iter()
            .position(|e| Some(e.id) == was)
            .or(Some(
                self.selected.unwrap_or(0).min(entries.len().max(1) - 1),
            ))
            .filter(|_| !entries.is_empty());

        self.take_thumbs();
        let entries = self.store.entries();
        self.thumbs
            .retain(|(id, _)| entries.iter().any(|e| e.id == *id));
        let missing: Vec<ThumbJob> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.thumb(e.id).is_none())
            .map(|(index, e)| ThumbJob {
                index,
                id: e.id,
                path: e.path.clone(),
            })
            .collect();
        // 比预览槽位略小，四周留一圈底色，不压住卡片边框。
        let max = |dip: f32| (dip * self.scale).round() as usize;
        let notify = Arc::clone(&self.notify);
        self.loader = Some(ThumbLoader::start(
            missing,
            (max(236.0), max(122.0)),
            move || notify(),
        ));
    }

    fn thumb(&self, id: u64) -> Option<&Option<ThumbImage>> {
        self.thumbs.iter().find(|(t, _)| *t == id).map(|(_, t)| t)
    }

    /// 收下后台刚读好的缩略图。
    pub fn take_thumbs(&mut self) {
        if let Some(loader) = &self.loader {
            self.thumbs.extend(loader.take());
        }
    }

    /// 还没读到的缩略图张数。
    pub fn missing_thumbs(&self) -> usize {
        let entries = self.store.entries();
        entries
            .iter()
            .filter(|e| self.thumb(e.id).is_none())
            .count()
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self
            .selected
            .and_then(|i| self.store.entries().get(i))
            .map(|e| e.id)
        else {
            return false;
        };
        self.store.delete(id);
        // 窗口开着时又截过图，列表也会变，一并对上。
        self.sync();
        true
    }

    pub fn clear(&mut self) {
        self.store.clear();
        self.sync();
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
        let mut thumb_blits: Vec<(u64, i32, i32)> = Vec::new();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let now = host().local_time(now);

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
                if let Some(loader) = &self.loader {
                    loader.set_focus((self.scroll_y / (card_h + gap) * cols) as usize);
                }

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

                    if let Some(Some(thumb)) = self.thumb(entry.id) {
                        let tx = stage_rc.x + (stage_rc.width as i32 - thumb.w as i32) / 2;
                        let ty = stage_rc.y + (stage_rc.height as i32 - thumb.h as i32) / 2;
                        thumb_blits.push((entry.id, tx, ty));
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
                        let time = time_label(&host().local_time(entry.timestamp), &now);
                        let time_w =
                            measure_text_width(&time, TextStyle::UiCaption, s).ceil() as i32 + 2;
                        let time_x = cx + card_w - stage_pad - time_w;
                        let size_x = badge_rc.right() + (8.0 * s).round() as i32;
                        texts.push(TextRun {
                            x: time_x,
                            y: meta_y,
                            width: time_w,
                            height: card_meta_h,
                            text: time,
                            style: TextStyle::UiCaption,
                            align: TextAlign::Left,
                            color: palette.text_hint,
                        });
                        texts.push(TextRun {
                            x: size_x,
                            y: meta_y,
                            width: (time_x - size_x - (6.0 * s).round() as i32).max(40),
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
        for (id, tx, ty) in thumb_blits {
            if let Some(Some(thumb)) = self.thumb(id) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn card_time_is_short_for_recent_shots() {
        din_core::set_lang(din_core::Lang::Zh);
        let label = |t| time_label(t, "2026-12-24 14:30");
        assert_eq!(label("2026-12-24 09:05"), "今天 09:05");
        assert_eq!(label("2026-12-23 23:59"), "12-23 23:59");
        assert_eq!(label("2025-12-24 14:30"), "2025-12-24");
    }

    /// 50 张 4K 原图：列表要马上能画，缩略图随后补齐，期间可以滚动、删除和关闭。
    #[test]
    fn window_is_ready_before_the_thumbnails() {
        let dir = std::env::temp_dir().join(format!("din_hist_view_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bounds = PhysicalRect::new(0, 0, 3840, 2160);
        let frame = CapturedFrame::new(bounds, vec![0x80; 3840 * 2160 * 4]).unwrap();
        let png = frame.encode_png().unwrap();
        let mut store = HistoryStore::open(dir.clone());
        for _ in 0..50 {
            store.record_png(&png, (3840, 2160), "复制", 50).unwrap();
        }

        let started = Instant::now();
        let mut model = HistoryModel::new(store, 1.0, (860, 600), Arc::new(|| {}));
        let elapsed = started.elapsed();
        let mut pixels = vec![0u8; 860 * 600 * 4];
        let texts = model.render(&mut pixels, false);
        assert!(model.missing_thumbs() > 40, "没有等缩略图就画出来");
        assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
        assert!(texts.iter().any(|t| t.text == "3840 × 2160"));

        // 滚到底部，那里的先读。
        model.scroll_y = i32::MAX;
        model.render(&mut pixels, false);
        let wait = |model: &mut HistoryModel, left: usize| {
            let deadline = Instant::now() + Duration::from_secs(120);
            while model.missing_thumbs() > left {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
                model.take_thumbs();
            }
        };
        wait(&mut model, 35);
        let ids: Vec<u64> = model.store.entries().iter().map(|e| e.id).collect();
        assert!(ids[41..].iter().all(|id| model.thumb(*id).is_some()));

        // 删掉一张后，其余缩略图仍对得上，也不会重读。
        let had = 50 - model.missing_thumbs();
        model.selected = Some(45);
        assert!(model.delete_selected());
        assert_eq!(
            (model.store.entries().len(), model.selected),
            (49, Some(45))
        );
        assert!(49 - model.missing_thumbs() + 1 >= had);
        assert!(model.thumb(ids[45]).is_none() && model.thumb(ids[46]).is_some());
        drop(model);
        let _ = std::fs::remove_dir_all(dir);
    }
}
