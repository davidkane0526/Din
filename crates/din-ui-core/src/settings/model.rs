use crate::record::hud::is_modifier_vk;
use crate::update::UpdateCheckResult;
use din_core::hotkey::format_hotkey;
use din_core::{tr, trf, PhysicalRect, MAX_EXTRA_CAPTURE_HOTKEYS};

use super::controls::{draw_overlay_layer, OverlaySnapshot, PageCtx};
use super::pages::{render_active_tab, render_search_results, TabView};
use super::*;
use crate::appearance::{active_config, active_palette};
use crate::text::{TextAlign, TextRun, TextStyle};

/// 录制快捷键时一次按键的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyInput {
    Cancelled,
    /// 还没按下主键。
    Pending,
    /// 已写入配置，需要保存。
    Assigned,
    Rejected {
        notice: String,
        auto_hide: bool,
    },
}

pub enum UpdateEvent {
    Checked(UpdateCheckResult),
    AutoInstalling { latest: String, url: String },
    Progress(DownloadProgress),
    Installed(Result<(), String>),
}

/// 设置中心的全部界面状态，不含窗口句柄。
pub struct SettingsModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub config: AppConfig,
    pub active_hotkeys: ActiveHotkeys,
    pub recording_hotkey: Option<HotkeyTarget>,
    pub tab: SettingsTab,
    pub scroll_y: i32,
    pub max_scroll: i32,
    pub scrollbar_track: Option<PhysicalRect>,
    pub scrollbar_thumb: Option<PhysicalRect>,
    pub dragging_scrollbar: Option<(i32, i32)>,
    pub hovered: Option<ControlId>,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub focused_input: Option<InputId>,
    pub tracking: bool,
    pub confirm_reset: bool,
    pub show_ai_api_key: bool,
    pub saved_notice: Option<(NoticeKind, String)>,
    pub ai_testing: bool,
    pub ai_test_status: Option<(bool, String)>,
    /// 管理员开机自启动切换进行中，防重复点击。
    pub admin_autostart_busy: bool,
    pub update_checking: bool,
    pub update_status: Option<(bool, String, Option<String>)>,
    pub update_available: Option<String>,
    pub update_installing: bool,
    pub download_progress: Option<DownloadProgress>,
    pub update_anim: UpdateAnim,
    /// 侧边栏搜索关键词；非空时内容区显示跨页搜索结果。
    pub search_query: String,
    pub search_focused: bool,
    /// 滑杆拖动中的下拉 id 与上次已落盘档位，避免拖动时重复保存。
    pub dragging_slider: Option<DropdownId>,
    pub slider_last_idx: Option<usize>,
    pub hits: Vec<HitItem>,
}

/// 绘制时由宿主提供的当前环境。
pub struct RenderEnv<'a> {
    pub translucent: bool,
    pub material_status: &'a str,
    pub material_ok: bool,
    pub ocr: OcrEngineStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceNotice {
    Text(&'static str),
    /// 材质改动的提示取决于改的是不是当前主题，要等外观同步后再取文字。
    Material {
        dark: bool,
    },
}

impl ChoiceNotice {
    pub fn text(self) -> &'static str {
        match self {
            Self::Text(text) => text,
            Self::Material { dark } => material_toast(dark),
        }
    }
}

/// 选择生效后宿主要做的事：先按需同步窗口材质，再保存并提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceEffect {
    pub sync_material: bool,
    pub notice: ChoiceNotice,
}

impl ChoiceEffect {
    const fn material(notice: ChoiceNotice) -> Self {
        Self {
            sync_material: true,
            notice,
        }
    }

    const fn saved(text: &'static str) -> Self {
        Self {
            sync_material: false,
            notice: ChoiceNotice::Text(text),
        }
    }
}

/// 改了当前没在用的那套主题材质时，提示什么时候生效。
fn material_toast(dark: bool) -> &'static str {
    let active_dark = active_config().is_dark();
    if dark == active_dark {
        tr!("外观已实时更新", "Appearance updated")
    } else if dark {
        tr!(
            "已保存，切换到深色主题时生效",
            "Saved. Applies when you switch to the dark theme."
        )
    } else {
        tr!(
            "已保存，切换到浅色主题时生效",
            "Saved. Applies when you switch to the light theme."
        )
    }
}

impl SettingsModel {
    pub fn new(config: AppConfig, active_hotkeys: ActiveHotkeys, scale: f32) -> Self {
        Self {
            scale,
            config,
            active_hotkeys,
            tab: SettingsTab::System,
            width: Default::default(),
            height: Default::default(),
            recording_hotkey: Default::default(),
            scroll_y: Default::default(),
            max_scroll: Default::default(),
            scrollbar_track: Default::default(),
            scrollbar_thumb: Default::default(),
            dragging_scrollbar: Default::default(),
            hovered: Default::default(),
            open_dropdown: Default::default(),
            focused_input: Default::default(),
            tracking: Default::default(),
            confirm_reset: Default::default(),
            show_ai_api_key: Default::default(),
            saved_notice: Default::default(),
            ai_testing: Default::default(),
            ai_test_status: Default::default(),
            admin_autostart_busy: Default::default(),
            update_checking: Default::default(),
            update_status: Default::default(),
            update_available: Default::default(),
            update_installing: Default::default(),
            download_progress: Default::default(),
            update_anim: Default::default(),
            search_query: Default::default(),
            search_focused: Default::default(),
            dragging_slider: Default::default(),
            slider_last_idx: Default::default(),
            hits: Default::default(),
        }
    }

    /// 把录制到的快捷键写进对应的设置项。
    /// 正在录制快捷键时的按键。
    pub fn record_hotkey(&mut self, vk: u16, ctrl: bool, alt: bool, shift: bool) -> HotkeyInput {
        let Some(target) = self.recording_hotkey else {
            return HotkeyInput::Pending;
        };
        if vk == 0x1B {
            self.recording_hotkey = None;
            self.saved_notice = None;
            return HotkeyInput::Cancelled;
        }
        if let Some(label) = format_hotkey(ctrl, alt, shift, vk) {
            if is_hotkey_taken(&self.config, &label, target) {
                return HotkeyInput::Rejected {
                    notice: trf!(
                        "{label} 已被其他全局快捷键使用，请换一个组合",
                        "{label} is already used by another global shortcut. Try a different one."
                    ),
                    auto_hide: true,
                };
            }
            self.assign_hotkey(target, label);
            self.recording_hotkey = None;
            return HotkeyInput::Assigned;
        }
        // 只按下修饰键，继续等主键。
        if is_modifier_vk(vk) {
            return HotkeyInput::Pending;
        }
        HotkeyInput::Rejected {
            notice: tr!("字母/数字键需搭配 Ctrl / Alt / Shift 组合使用（单键支持 ~ / F1~F24 / PrintScreen / 小键盘）", "Letters and digits need Ctrl, Alt or Shift (~, F1–F24, PrintScreen and numpad keys work alone)").into(),
            auto_hide: false,
        }
    }

    /// Esc：收起下拉框并清空搜索。
    pub fn dismiss(&mut self) {
        self.open_dropdown = None;
        if self.search_focused || !self.search_query.is_empty() {
            self.search_query.clear();
            self.search_focused = false;
            self.scroll_y = 0;
        }
    }

    /// 更新后台检查、下载的进展。
    pub fn on_update_event(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::Checked(res) => {
                self.update_checking = false;
                self.update_available = None;
                self.update_status = Some(match res {
                    UpdateCheckResult::UpToDate { current } => (
                        true,
                        trf!(
                            "✓ 当前已是最新版本 (v{current})",
                            "✓ You have the latest version (v{current})"
                        ),
                        None,
                    ),
                    UpdateCheckResult::UpdateAvailable {
                        current,
                        latest,
                        url,
                    } => {
                        let status = trf!(
                            "发现新版本 {latest}（当前 v{current}）",
                            "{latest} is available (you have v{current})"
                        );
                        self.update_available = Some(latest);
                        (true, status, Some(url))
                    }
                    UpdateCheckResult::NoReleasePublished { current } => (
                        true,
                        trf!(
                            "暂未发布线上 Release（当前 v{current}）",
                            "No release has been published yet (you have v{current})"
                        ),
                        None,
                    ),
                    UpdateCheckResult::Failed(err) => (false, format!("✗ {err}"), None),
                });
            }
            UpdateEvent::AutoInstalling { latest, url } => {
                self.update_checking = false;
                self.update_installing = true;
                self.download_progress = None;
                self.update_status = Some((
                    true,
                    trf!("正在更新至 {latest}", "Updating to {latest}"),
                    Some(url),
                ));
                self.update_available = Some(latest);
            }
            UpdateEvent::Progress(p) => self.download_progress = Some(p),
            UpdateEvent::Installed(Ok(())) => {}
            UpdateEvent::Installed(Err(err)) => {
                self.update_status =
                    Some((false, trf!("更新失败：{err}", "Update failed: {err}"), None));
            }
        }
    }

    pub fn assign_hotkey(&mut self, target: HotkeyTarget, label: String) {
        let cfg = &mut self.config;
        match target {
            HotkeyTarget::Capture => cfg.hotkey_capture = label,
            HotkeyTarget::CaptureExtra(idx) => {
                if let Some(slot) = cfg.hotkey_capture_extra.get_mut(idx) {
                    *slot = label;
                }
            }
            HotkeyTarget::NewCaptureExtra => {
                if cfg.hotkey_capture_extra.len() < MAX_EXTRA_CAPTURE_HOTKEYS {
                    cfg.hotkey_capture_extra.push(label);
                }
            }
            HotkeyTarget::QuickCopy => cfg.hotkey_quick_copy = label,
            HotkeyTarget::Pin => cfg.hotkey_pin = label,
            HotkeyTarget::TogglePins => cfg.hotkey_toggle_pins = label,
            HotkeyTarget::ScreenDraw => cfg.hotkey_screen_draw = label,
        }
    }

    /// 应用一次下拉、滑杆或分段选择；档位不存在时返回 `None`，不需要保存。
    pub fn apply_choice(&mut self, dd_id: DropdownId, idx: usize) -> Option<ChoiceEffect> {
        Some(match dd_id {
            DropdownId::MaterialKind(dark) => {
                let &(k, _) = MATERIAL_KIND_OPTIONS.get(idx)?;
                self.config.set_material_kind(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialTint(dark) => {
                let &(k, _) = MATERIAL_TINT_OPTIONS.get(idx)?;
                self.config.set_material_tint(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::Language => {
                let (k, _) = LANGUAGE_OPTIONS.get(idx)?;
                self.config.language = k.to_string();
                self.config.apply_language();
                ChoiceEffect::saved(tr!("界面语言已切换", "Display language changed"))
            }
            DropdownId::ThemeMode => {
                let &(k, _) = THEME_MODE_OPTIONS.get(idx)?;
                self.config.theme_mode = k.to_string();
                ChoiceEffect::material(ChoiceNotice::Text(tr!(
                    "深浅外观已实时更新",
                    "Theme updated"
                )))
            }
            DropdownId::MaterialBlur(dark) => {
                let &(v, _) = MATERIAL_BLUR_OPTIONS.get(idx)?;
                self.config.set_material_blur(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialOpacity(dark) => {
                let &(v, _) = MATERIAL_OPACITY_OPTIONS.get(idx)?;
                self.config.set_material_opacity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialTintStrength(dark) => {
                let &(v, _) = MATERIAL_TINT_STRENGTH_OPTIONS.get(idx)?;
                self.config.set_material_tint_strength(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialOverlay(dark) => {
                let &(v, _) = MATERIAL_OVERLAY_OPTIONS.get(idx)?;
                self.config.set_material_overlay(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialSaturation(dark) => {
                let &(v, _) = MATERIAL_SATURATION_OPTIONS.get(idx)?;
                self.config.set_material_saturation(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialBrightness(dark) => {
                let &(v, _) = MATERIAL_BRIGHTNESS_OPTIONS.get(idx)?;
                self.config.set_material_brightness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialLuminosity(dark) => {
                let &(v, _) = MATERIAL_LUMINOSITY_OPTIONS.get(idx)?;
                self.config.set_material_luminosity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialShadow(dark) => {
                let &(v, _) = MATERIAL_SHADOW_OPTIONS.get(idx)?;
                self.config.set_material_shadow(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeThickness(dark) => {
                let &(v, _) = MATERIAL_EDGE_THICKNESS_OPTIONS.get(idx)?;
                self.config.set_material_edge_thickness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleThickness(dark) => {
                let &(v, _) = MATERIAL_STYLE_THICKNESS_OPTIONS.get(idx)?;
                self.config.set_material_style_thickness(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleAccent(dark) => {
                let &(v, _) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx)?;
                self.config.set_material_style_accent(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialStyleFill(dark) => {
                let &(v, _) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx)?;
                self.config.set_material_style_fill(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeLight(dark) => {
                let &(v, _) = MATERIAL_EDGE_LIGHT_OPTIONS.get(idx)?;
                self.config.set_material_edge_light(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialEdgeIntensity(dark) => {
                let &(v, _) = MATERIAL_EDGE_INTENSITY_OPTIONS.get(idx)?;
                self.config.set_material_edge_intensity(dark, v);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::MaterialBlendPolicy(dark) => {
                let &(k, _) = MATERIAL_BLEND_POLICY_OPTIONS.get(idx)?;
                self.config.set_material_blend_policy(dark, k);
                ChoiceEffect::material(ChoiceNotice::Material { dark })
            }
            DropdownId::FloatingDockLayout => {
                let &(k, _) = FLOATING_DOCK_LAYOUT_OPTIONS.get(idx)?;
                self.config.floating_dock_layout = k.to_string();
                ChoiceEffect::saved(tr!("悬浮画笔展开方向已更新", "Floating pen layout updated"))
            }
            DropdownId::HistoryLimit => {
                let &(v, _) = HISTORY_LIMIT_OPTIONS.get(idx)?;
                self.config.history_limit = v;
                ChoiceEffect::saved(tr!("设置已自动保存", "Settings saved"))
            }
            DropdownId::SnapMode => {
                let &(v, _) = SNAP_MODE_OPTIONS.get(idx)?;
                self.config.default_window_snap = v;
                ChoiceEffect::saved(tr!("设置已自动保存", "Settings saved"))
            }
            DropdownId::PinCardStyle => {
                let &(k, _) = PIN_CARD_STYLE_OPTIONS.get(idx)?;
                self.config.pin_card_style = k.to_string();
                ChoiceEffect::saved(tr!("贴图光晕外观已实时更新", "Pin border updated"))
            }
            DropdownId::PinGlowColor => {
                let &(k, _) = PIN_GLOW_COLOR_OPTIONS.get(idx)?;
                self.config.pin_glow_color = k.to_string();
                ChoiceEffect::saved(tr!("贴图光晕颜色已实时更新", "Pin glow color updated"))
            }
            DropdownId::PinGlowThickness => {
                let &(v, _) = PIN_GLOW_THICKNESS_OPTIONS.get(idx)?;
                self.config.pin_glow_thickness = v;
                ChoiceEffect::saved(tr!("贴图光晕粗细已实时更新", "Pin glow width updated"))
            }
            DropdownId::PinGlowBrightness => {
                let &(v, _) = PIN_GLOW_BRIGHTNESS_OPTIONS.get(idx)?;
                self.config.pin_glow_brightness = v;
                ChoiceEffect::saved(tr!("贴图光晕亮度已实时更新", "Pin glow brightness updated"))
            }
            DropdownId::PinGlowDisplay => {
                let &(k, _) = PIN_GLOW_DISPLAY_OPTIONS.get(idx)?;
                self.config.pin_glow_display = k.to_string();
                ChoiceEffect::saved(tr!(
                    "贴图光晕显示方式已实时更新",
                    "Pin glow display updated"
                ))
            }
            DropdownId::PinDoubleClick => {
                let &(k, _) = PIN_DBLCLK_OPTIONS.get(idx)?;
                self.config.pin_double_click = k.to_string();
                ChoiceEffect::saved(tr!("贴图双击操作已保存", "Pin double-click action saved"))
            }
            DropdownId::SaveNameFormat => {
                let &(k, _) = SAVE_NAME_FORMAT_OPTIONS.get(idx)?;
                self.config.save_name_format = k.to_string();
                ChoiceEffect::saved(tr!("文件命名格式已保存", "File name format saved"))
            }
            DropdownId::AnnoThickness => {
                let &(v, _) = ANNO_THICKNESS_OPTIONS.get(idx)?;
                self.config.annotation.thickness = v;
                ChoiceEffect::saved(tr!("默认线宽已保存", "Default line width saved"))
            }
            DropdownId::AnnoTextSize => {
                let &(v, _) = ANNO_TEXT_SIZE_OPTIONS.get(idx)?;
                self.config.annotation.text_size = v;
                ChoiceEffect::saved(tr!("默认字号已保存", "Default text size saved"))
            }
            DropdownId::AnnoCornerRadius => {
                let &(v, _) = ANNO_CORNER_RADIUS_OPTIONS.get(idx)?;
                self.config.annotation.shape_corner_radius = v;
                ChoiceEffect::saved(tr!("默认圆角已保存", "Default corner radius saved"))
            }
            DropdownId::WatermarkAngle => {
                let &(v, _) = WATERMARK_ANGLE_OPTIONS.get(idx)?;
                self.config.annotation.watermark_angle = v;
                ChoiceEffect::saved(tr!("水印角度已保存", "Watermark angle saved"))
            }
            DropdownId::WatermarkOpacity => {
                let &(v, _) = WATERMARK_OPACITY_OPTIONS.get(idx)?;
                self.config.annotation.watermark_opacity = v;
                ChoiceEffect::saved(tr!("水印不透明度已保存", "Watermark opacity saved"))
            }
            DropdownId::OcrEngine => {
                let &(k, _) = OCR_OPTIONS.get(idx)?;
                self.config.ocr_engine = k.to_string();
                ChoiceEffect::saved(tr!("OCR 引擎已保存", "OCR engine saved"))
            }
            DropdownId::AiProtocol => {
                let &(k, _) = AI_PROTOCOL_OPTIONS.get(idx)?;
                self.config.ai_ocr_protocol = k.to_string();
                self.ai_test_status = None;
                ChoiceEffect::saved(tr!("接口协议已保存", "API protocol saved"))
            }
        })
    }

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
                    ai_testing: self.ai_testing,
                    ai_test_status: self.ai_test_status.as_ref(),
                    update_checking: self.update_checking,
                    update_installing: self.update_installing,
                    update_available: self.update_available.as_deref(),
                    download_progress: self.download_progress,
                    update_anim: self.update_anim,
                    update_status: self.update_status.as_ref(),
                    ocr: env.ocr,
                    material_status: (env.material_status, env.material_ok),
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
            config: &self.config,
        };
        let mut hits = Vec::new();
        draw_overlay_layer(&snap, surface, texts, &mut hits);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_recording_waits_for_a_main_key_and_rejects_conflicts() {
        let mut m = SettingsModel::new(AppConfig::default(), ActiveHotkeys::default(), 1.0);
        assert_eq!(
            m.record_hotkey(0x41, true, false, false),
            HotkeyInput::Pending
        );
        m.recording_hotkey = Some(HotkeyTarget::Capture);
        assert_eq!(
            m.record_hotkey(0x11, true, false, false),
            HotkeyInput::Pending
        );
        assert!(matches!(
            m.record_hotkey(0x41, false, false, false),
            HotkeyInput::Rejected {
                auto_hide: false,
                ..
            }
        ));
        assert_eq!(
            m.record_hotkey(0x4B, true, true, true),
            HotkeyInput::Assigned
        );
        assert_eq!(m.recording_hotkey, None);
        assert_eq!(m.config.hotkey_capture, "Ctrl+Alt+Shift+K");

        m.recording_hotkey = Some(HotkeyTarget::QuickCopy);
        assert!(matches!(
            m.record_hotkey(0x4B, true, true, true),
            HotkeyInput::Rejected {
                auto_hide: true,
                ..
            }
        ));
        assert_eq!(
            m.record_hotkey(0x1B, false, false, false),
            HotkeyInput::Cancelled
        );
    }

    #[test]
    fn update_events_drive_the_status_line() {
        let mut m = SettingsModel::new(AppConfig::default(), ActiveHotkeys::default(), 1.0);
        m.update_checking = true;
        m.on_update_event(UpdateEvent::AutoInstalling {
            latest: "v9.0.0".into(),
            url: "u".into(),
        });
        assert!(!m.update_checking && m.update_installing);
        assert_eq!(m.update_available.as_deref(), Some("v9.0.0"));
        m.on_update_event(UpdateEvent::Installed(Err("x".into())));
        assert!(matches!(&m.update_status, Some((false, _, None))));
        m.on_update_event(UpdateEvent::Checked(UpdateCheckResult::UpToDate {
            current: "1".into(),
        }));
        assert_eq!(m.update_available, None);
    }
}
