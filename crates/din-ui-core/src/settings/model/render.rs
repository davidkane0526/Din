//! 内容区与浮层的绘制。

use super::super::controls::{draw_overlay_layer, OverlaySnapshot, PageCtx};
use super::super::pages::{render_active_tab, render_search_results, TabView};
use super::super::*;
use super::SettingsModel;
use crate::appearance::active_palette;
use crate::text::{TextAlign, TextRun, TextStyle};
use din_core::{tr, trf, PhysicalRect};

/// 绘制时由宿主提供的当前环境。
pub struct RenderEnv<'a> {
    pub translucent: bool,
    pub material_status: &'a str,
    pub material_ok: bool,
    /// 「关于」页显示的版本号，正式界面传 `CURRENT_VERSION`。
    pub version: &'a str,
    pub ocr: OcrEngineStatus,
}

impl SettingsModel {
    /// 画可滚动的内容区，并更新命中区域与滚动条位置。`bgra` 须为窗口大小。
    pub fn render_content(&mut self, bgra: &mut [u8], env: &RenderEnv<'_>) -> Vec<TextRun> {
        let w = self.width;
        let h = self.height;
        let pt = settings_theme(self.scale);
        let s = pt.scale;
        let palette = active_palette(env.translucent);
        let sidebar_w = settings_sidebar_w(s);
        let (content_x, content_w) = settings_column(w, pt);

        self.hits.clear();
        let mut texts = Vec::with_capacity(56);

        {
            let mut surface = if env.translucent {
                let mut s = Surface::new_premultiplied(w as usize, h as usize, bgra);
                s.clear_transparent();
                s
            } else {
                Surface::new(w as usize, h as usize, bgra)
            };

            let content_hit_start = self.hits.len();
            let tab = self.tab;
            // 窗口变大或换页后滚动位置可能超出新的内容高度：先按当前位置画一遍，
            // 超出就夹紧后重画一次，避免整页空白。
            let mut pass = 0;
            loop {
                pass += 1;
                self.hits.truncate(content_hit_start);
                texts.clear();
                // 1. 整窗一层底色；侧边栏在第二阶段顶层绘制，盖住滚动到其下方的命中与文字。
                //    用覆写而不是混合：第二遍重画时要彻底盖掉第一遍的内容。
                surface.replace_rect(0, 0, w, h, palette.canvas_bg);

                // 2. 侧边栏右侧的可滚动内容：页标题 + 描述 + 分组卡片。
                let start_y = (26.0 * s).round() as i32 - self.scroll_y;
                let view = TabView {
                    config: &self.config,
                    active_hotkeys: &self.active_hotkeys,
                    recording_hotkey: self.recording_hotkey,
                    show_ai_api_key: self.show_ai_api_key,
                    export_api_key: self.export_api_key,
                    ai_testing: self.ai_testing,
                    ai_test_status: self.ai_test_status.as_ref(),
                    update_checking: self.update_checking,
                    update_installing: self.update_installing,
                    update_available: self.update_available.as_deref(),
                    download_progress: self.download_progress,
                    update_anim: self.update_anim,
                    update_status: self.update_status.as_ref(),
                    ocr: env.ocr,
                    plugins: &self.plugins,
                    material_status: (env.material_status, env.material_ok),
                    version: env.version,
                    confirm_reset: self.confirm_reset,
                };
                let cy = {
                    let mut ctx = PageCtx {
                        surface: &mut surface,
                        texts: &mut texts,
                        hits: &mut self.hits,
                        pt,
                        palette,
                        content_x,
                        content_w,
                        hovered: self.hovered,
                        open_dropdown: self.open_dropdown,
                        focused_input: self.focused_input,
                    };
                    let title_h = (30.0 * s).round() as i32;
                    let desc_h = (22.0 * s).round() as i32;
                    let searching = !self.search_query.trim().is_empty();
                    ctx.texts.push(TextRun {
                        x: content_x,
                        y: start_y,
                        width: content_w,
                        height: title_h,
                        text: if searching {
                            tr!("搜索结果", "Search results").into()
                        } else {
                            tab.label().into()
                        },
                        style: TextStyle::UiTitle,
                        align: TextAlign::Left,
                        color: palette.text_primary,
                    });
                    ctx.texts.push(TextRun {
                        x: content_x,
                        y: start_y + title_h,
                        width: content_w,
                        height: desc_h,
                        text: if searching {
                            trf!(
                                "与「{}」相关的设置项，点击跳到对应分页",
                                "Settings that match \"{}\". Click one to go to its page.",
                                self.search_query.trim()
                            )
                        } else {
                            tab.description().into()
                        },
                        style: TextStyle::UiRegular,
                        align: TextAlign::LeftEllipsis,
                        color: palette.text_muted,
                    });
                    let body_y = start_y + title_h + desc_h + (18.0 * s).round() as i32;
                    if searching {
                        render_search_results(&mut ctx, self.search_query.trim(), body_y)
                    } else {
                        render_active_tab(tab, &mut ctx, &view, body_y)
                    }
                };

                let total_content_h = cy + self.scroll_y + (28.0 * s).round() as i32;
                self.max_scroll = (total_content_h - h).max(0);
                if self.scroll_y > self.max_scroll && pass < 2 {
                    self.scroll_y = self.max_scroll;
                    continue;
                }
                break;
            }

            // 内容区命中矩形裁切到侧边栏右侧，滚出可视区的控件不能被点到。
            let clip_vp =
                PhysicalRect::new(sidebar_w, 0, (w - sidebar_w).max(0) as u32, h.max(0) as u32);
            let mut idx = content_hit_start;
            while idx < self.hits.len() {
                if let Some(inter) = self.hits[idx].rect.intersect(&clip_vp) {
                    self.hits[idx].rect = inter;
                    idx += 1;
                } else {
                    self.hits.remove(idx);
                }
            }

            // 右侧细滚动条（内容超出时才显示）。
            if self.max_scroll > 0 {
                let sb_w = (6.0 * s).round().max(5.0) as i32;
                let sb_x = w - sb_w - (5.0 * s).round() as i32;
                let sb_y = (8.0 * s).round() as i32;
                let sb_h = (h - sb_y - (10.0 * s).round() as i32).max(32);
                let viewport_h = h.max(1) as f32;
                let total_h = (viewport_h + self.max_scroll as f32).max(viewport_h);
                let thumb_h = ((viewport_h / total_h) * sb_h as f32)
                    .round()
                    .clamp(32.0 * s, sb_h as f32) as i32;
                let travel = (sb_h - thumb_h).max(1);
                let frac = (self.scroll_y as f32 / self.max_scroll.max(1) as f32).clamp(0.0, 1.0);
                let thumb_y = sb_y + (frac * travel as f32).round() as i32;
                self.scrollbar_track = Some(PhysicalRect::new(
                    sb_x - 3,
                    sb_y,
                    (sb_w + 6) as u32,
                    sb_h as u32,
                ));
                self.scrollbar_thumb = Some(PhysicalRect::new(
                    sb_x,
                    thumb_y,
                    sb_w as u32,
                    thumb_h as u32,
                ));
            } else {
                self.scrollbar_track = None;
                self.scrollbar_thumb = None;
                self.dragging_scrollbar = None;
            }
        }
        texts
    }

    /// 画盖在内容之上的侧边栏、提示、滚动条与下拉菜单，返回它们的命中区域。
    pub fn render_overlay(
        &self,
        translucent: bool,
        has_cached_update: bool,
        surface: &mut Surface<'_>,
        texts: &mut Vec<TextRun>,
    ) -> Vec<HitItem> {
        let s = settings_theme(self.scale).scale;
        // 3. 第二阶段顶层：吸顶分页条 + 提示胶囊 + 滚动条 + 下拉菜单
        let has_update_badge =
            self.config.auto_check_update && (self.update_available.is_some() || has_cached_update);
        let snap = OverlaySnapshot {
            width: self.width,
            height: self.height,
            sidebar_w: settings_sidebar_w(s),
            scale: s,
            palette: active_palette(translucent),
            tab: self.tab,
            has_update_badge,
            search_query: self.search_query.clone(),
            search_focused: self.search_focused,
            update_available: self.update_available.clone(),
            saved_notice: self.saved_notice.clone(),
            scrollbar_track: self.scrollbar_track,
            scrollbar_thumb: self.scrollbar_thumb,
            dragging_sb: self.dragging_scrollbar.is_some(),
            open_dropdown: self.open_dropdown,
            hovered: self.hovered,
            plugins: &self.plugins,
            config: &self.config,
        };
        let mut hits = Vec::new();
        draw_overlay_layer(&snap, surface, texts, &mut hits);
        hits
    }
}
