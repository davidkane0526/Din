//! 设置中心通用表单控件与顶层浮层绘制模块。
//!
//! 职责划分：
//! - [`PageCtx`]：封装当前页渲染上下文（像素画布、文本队列、命中列表、面板主题与交互状态），
//!   提供高复用的复选框行、下拉选择行、只读路径预览行、右侧操作按钮行、带小眼睛扩展的输入框行以及分组标题；
//! - [`draw_overlay_layer`]：在第二阶段覆盖绘制吸顶标题栏、分色自动淡出提示胶囊、
//!   现代半透明滚动条及全部下拉浮层菜单，彻底杜绝滚动文字穿透。

use din_core::{PhysicalRect, Rgba};

use crate::config::AppConfig;
use crate::floating_ui::{
    draw_modern_button_themed, draw_modern_dropdown_themed, draw_modern_input_themed, ButtonStyle,
    ButtonVariant,
};
use crate::icons::{draw_eye_icon, draw_file_icon, draw_folder_icon};
use crate::render::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, UiPalette, ACCENT, ACCENT_HOVER, DANGER, WHITE};

use super::{
    draw_tab_icon, ControlId, DropdownId, HitItem, InputId, NoticeKind, SettingsTab,
    AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS, ANNO_TEXT_SIZE_OPTIONS,
    ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS, HISTORY_LIMIT_OPTIONS,
    MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS, MATERIAL_BRIGHTNESS_OPTIONS,
    MATERIAL_CORNER_RADIUS_OPTIONS, MATERIAL_KIND_OPTIONS, MATERIAL_LUMINOSITY_OPTIONS,
    MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS, MATERIAL_SATURATION_OPTIONS,
    MATERIAL_SHADOW_OPTIONS, MATERIAL_TINT_OPTIONS, MATERIAL_TINT_STRENGTH_OPTIONS, OCR_OPTIONS,
    PIN_CARD_STYLE_OPTIONS, PIN_DBLCLK_OPTIONS, PIN_GLOW_BRIGHTNESS_OPTIONS,
    PIN_GLOW_COLOR_OPTIONS, PIN_GLOW_DISPLAY_OPTIONS, PIN_GLOW_THICKNESS_OPTIONS,
    SAVE_NAME_FORMAT_OPTIONS, SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS, UPDATE_SOURCE_OPTIONS,
    WATERMARK_ANGLE_OPTIONS, WATERMARK_OPACITY_OPTIONS,
};

/// 输入框行右侧可选附属控件（目前仅用于 API Key 明文显示/隐藏切换）。
#[derive(Debug, Clone, Copy)]
pub(super) enum InputAccessory {
    None,
    EyeToggle { visible: bool, id: ControlId },
}

/// 路径预览控件对应的目标类型（区分目录与文件图标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PathKind {
    Folder,
    File,
}

/// 路径预览行右上角操作按钮描述。
#[derive(Debug, Clone, Copy)]
pub(super) struct PathAction {
    pub label: &'static str,
    pub id: ControlId,
    pub variant: ButtonVariant,
    pub disabled: bool,
    pub width_dp: f32,
}

/// 表单行共享上下文，消除各分页重复传递 10+ 绘图参数的样板代码。
pub(super) struct PageCtx<'a, 'b> {
    pub surface: &'a mut Surface<'b>,
    pub texts: &'a mut Vec<TextRun>,
    pub hits: &'a mut Vec<HitItem>,
    pub pt: PanelTheme,
    pub palette: UiPalette,
    pub content_x: i32,
    pub content_w: i32,
    pub hovered: Option<ControlId>,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub focused_input: Option<InputId>,
}

impl PageCtx<'_, '_> {
    #[inline]
    pub fn scale(&self) -> f32 {
        self.pt.scale
    }

    #[inline]
    pub fn inner_x(&self) -> i32 {
        self.content_x + self.pt.card_pad_x
    }

    #[inline]
    pub fn inner_w(&self) -> i32 {
        self.content_w - self.pt.card_pad_x * 2
    }

    /// 两行式只读路径预览控件的总行高（顶部标题+按钮，底部全宽柔和预览槽）。
    pub fn path_row_height(&self) -> i32 {
        let s = self.scale();
        (8.0 * s).round() as i32
            + (32.0 * s).round() as i32
            + (8.0 * s).round() as i32
            + (34.0 * s).round() as i32
            + (12.0 * s).round() as i32
    }

    pub fn draw_row_divider(&mut self, row_y: i32, row_h: i32) {
        self.surface.fill_rect(
            self.inner_x(),
            row_y + row_h - 1,
            self.inner_w(),
            1,
            self.palette.divider,
        );
    }

    /// 分组标题：组上方一行小号次要色文字，贴近下面的分组。
    pub fn draw_section_title(&mut self, y: i32, title: &str) {
        let s = self.scale();
        self.texts.push(TextRun {
            x: self.content_x + (4.0 * s).round() as i32,
            y: y + (14.0 * s).round() as i32,
            width: self.content_w,
            height: (24.0 * s).round() as i32,
            text: title.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Left,
            color: self.palette.text_muted,
        });
    }

    /// 开关行：左侧说明文字，右侧拨动开关；整行可点。
    pub fn checkbox_row(
        &mut self,
        row_y: i32,
        label: &str,
        _bold: bool,
        checked: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let iw = self.inner_w();
        let row_rect = PhysicalRect::new(ix, row_y, iw as u32, self.pt.row_h as u32);
        let is_hov = self.hovered == Some(id);
        let sw_w = (40.0 * s).round() as i32;
        let sw_h = (20.0 * s).round() as i32;
        let sw = PhysicalRect::new(
            ix + iw - sw_w,
            row_y + (self.pt.row_h - sw_h) / 2,
            sw_w as u32,
            sw_h as u32,
        );
        draw_toggle_switch(self.surface, sw, checked, is_hov, s, &self.palette);
        self.texts.push(TextRun {
            x: ix,
            y: row_y,
            width: (iw - sw_w - (16.0 * s).round() as i32).max(80),
            height: self.pt.row_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: self.palette.text_primary,
        });
        self.hits.push(HitItem { id, rect: row_rect });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 只读状态行：左侧标签，右侧状态点 + 状态文字（与其它行的值右对齐、同字号）。
    pub fn status_row(&mut self, row_y: i32, label: &str, value: &str, ok: bool) {
        let s = self.scale();
        let ix = self.inner_x();
        let right = ix + self.inner_w();
        let max_val_w = (self.inner_w() as f32 * 0.62) as i32;
        let tw = (measure_text_width(value, TextStyle::UiBody, s).ceil() as i32).min(max_val_w);
        let tx = right - tw;
        let dot_r = 3.5 * s;
        let dot_cx = tx as f32 - 8.0 * s - dot_r;
        let cy = row_y as f32 + self.pt.row_h as f32 * 0.5;
        let dot_col = if ok {
            Rgba::new(0x22, 0xC5, 0x5E, 0xFF)
        } else {
            Rgba::new(0xF5, 0x9E, 0x0B, 0xFF)
        };
        self.surface.fill_circle(dot_cx, cy, dot_r, dot_col);
        self.texts.push(TextRun {
            x: ix,
            y: row_y,
            width: (dot_cx as i32 - ix - (12.0 * s).round() as i32).max(60),
            height: self.pt.row_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: self.palette.text_primary,
        });
        self.texts.push(TextRun {
            x: tx,
            y: row_y,
            width: tw + 2,
            height: self.pt.row_h,
            text: value.into(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: self.palette.text_muted,
        });
    }

    pub fn dropdown_row(
        &mut self,
        row_y: i32,
        label: &str,
        val_label: &str,
        dd_id: DropdownId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let dd_w = self.pt.dropdown_w.min(self.inner_w() / 2);
        let dd_x = self.content_x + self.content_w - self.pt.card_pad_x - dd_w;
        let dd_rect = PhysicalRect::new(
            dd_x,
            row_y + (self.pt.row_h - self.pt.dropdown_h) / 2,
            dd_w as u32,
            self.pt.dropdown_h as u32,
        );
        self.texts.push(TextRun {
            x: ix,
            y: row_y,
            width: (dd_x - ix - (12.0 * s).round() as i32).max(80),
            height: self.pt.row_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: self.palette.text_primary,
        });
        let is_open = self.open_dropdown.is_some_and(|(id, _)| id == dd_id);
        let is_hov = self.hovered == Some(ControlId::Dropdown(dd_id));
        draw_modern_dropdown_themed(
            self.surface,
            dd_rect,
            val_label,
            is_open,
            is_hov,
            self.pt,
            &self.palette,
            self.texts,
        );
        self.hits.push(HitItem {
            id: ControlId::Dropdown(dd_id),
            rect: dd_rect,
        });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 左侧标签 + 右侧单个操作按钮的标准行。
    #[allow(clippy::too_many_arguments)]
    pub fn action_row(
        &mut self,
        row_y: i32,
        label: &str,
        btn_label: &str,
        btn_width_dp: f32,
        variant: ButtonVariant,
        disabled: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let btn_w = (btn_width_dp * s).round() as i32;
        let btn_x = self.content_x + self.content_w - self.pt.card_pad_x - btn_w;
        let btn_rc = PhysicalRect::new(
            btn_x,
            row_y + (self.pt.row_h - self.pt.btn_h) / 2,
            btn_w as u32,
            self.pt.btn_h as u32,
        );
        self.texts.push(TextRun {
            x: ix,
            y: row_y,
            width: (btn_x - ix - (12.0 * s).round() as i32).max(80),
            height: self.pt.row_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: self.palette.text_primary,
        });
        draw_modern_button_themed(
            self.surface,
            btn_rc,
            btn_label,
            ButtonStyle {
                variant,
                hovered: self.hovered == Some(id),
                disabled,
            },
            self.pt,
            &self.palette,
            self.texts,
        );
        if !disabled {
            self.hits.push(HitItem { id, rect: btn_rc });
        }
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 两行式只读路径预览控件：上排为标签与右侧操作按钮，下排为全宽灰底带图标的只读路径预览槽。
    #[allow(clippy::too_many_arguments)]
    pub fn path_preview_row(
        &mut self,
        row_y: i32,
        label: &str,
        kind: PathKind,
        value: &str,
        placeholder: &str,
        actions: &[PathAction],
        divider_below: bool,
    ) -> i32 {
        let s = self.scale();
        let ix = self.inner_x();
        let iw = self.inner_w();
        let top_pad = (8.0 * s).round() as i32;
        let header_h = (32.0 * s).round() as i32;
        let mid_gap = (8.0 * s).round() as i32;
        let well_h = (34.0 * s).round() as i32;
        let total_h = self.path_row_height();

        let btn_gap = (8.0 * s).round() as i32;
        let mut total_btns_w = 0i32;
        for (i, act) in actions.iter().enumerate() {
            if i > 0 {
                total_btns_w += btn_gap;
            }
            total_btns_w += (act.width_dp * s).round() as i32;
        }
        let header_y = row_y + top_pad;
        let btns_start_x = ix + iw - total_btns_w;

        self.texts.push(TextRun {
            x: ix,
            y: header_y,
            width: (btns_start_x - ix - (12.0 * s).round() as i32).max(80),
            height: header_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: self.palette.text_primary,
        });

        let mut bx = btns_start_x;
        for act in actions {
            let bw = (act.width_dp * s).round() as i32;
            let brc = PhysicalRect::new(bx, header_y, bw as u32, header_h as u32);
            draw_modern_button_themed(
                self.surface,
                brc,
                act.label,
                ButtonStyle {
                    variant: act.variant,
                    hovered: self.hovered == Some(act.id),
                    disabled: act.disabled,
                },
                self.pt,
                &self.palette,
                self.texts,
            );
            if !act.disabled {
                self.hits.push(HitItem {
                    id: act.id,
                    rect: brc,
                });
            }
            bx += bw + btn_gap;
        }

        // 下排：不可编辑的柔和浅底路径预览槽 + 左侧文件夹/文档图标
        let well_y = header_y + header_h + mid_gap;
        let well_rc = PhysicalRect::new(ix, well_y, iw as u32, well_h as u32);
        self.surface
            .fill_rounded_rect(well_rc, self.pt.ctrl_radius, self.palette.canvas_bg);
        self.surface
            .stroke_rounded_rect(well_rc, self.pt.ctrl_radius, 1.0, self.palette.border);

        let trimmed = value.trim();
        let is_empty = trimmed.is_empty();
        let icon_color = if is_empty {
            self.palette.icon_disabled
        } else {
            self.palette.text_hint
        };
        let icon_cx = ix as f32 + 18.0 * s;
        let icon_cy = well_y as f32 + well_h as f32 * 0.5;
        match kind {
            PathKind::Folder => draw_folder_icon(self.surface, icon_cx, icon_cy, s, icon_color),
            PathKind::File => draw_file_icon(self.surface, icon_cx, icon_cy, s, icon_color),
        }

        let text_x = ix + (34.0 * s).round() as i32;
        self.texts.push(TextRun {
            x: text_x,
            y: well_y,
            width: (ix + iw - text_x - (12.0 * s).round() as i32).max(60),
            height: well_h,
            text: if is_empty {
                placeholder.to_string()
            } else {
                trimmed.to_string()
            },
            style: if is_empty {
                TextStyle::UiCaption
            } else {
                TextStyle::UiRegular
            },
            align: TextAlign::LeftEllipsis,
            color: if is_empty {
                self.palette.text_hint
            } else {
                self.palette.text_muted
            },
        });

        if divider_below {
            self.draw_row_divider(row_y, total_h);
        }
        total_h
    }

    #[allow(clippy::too_many_arguments)]
    pub fn input_row(
        &mut self,
        row_y: i32,
        label: &str,
        value: &str,
        placeholder: &str,
        masked: bool,
        inp_id: InputId,
        accessory: InputAccessory,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let lbl_w = (140.0 * s).round() as i32;
        let (acc_w, gap) = match accessory {
            InputAccessory::None => (0, 0),
            InputAccessory::EyeToggle { .. } => (self.pt.dropdown_h, (8.0 * s).round() as i32),
        };
        let inp_w = (self.inner_w() - lbl_w - acc_w - gap).max(140);
        self.texts.push(TextRun {
            x: ix,
            y: row_y,
            width: lbl_w,
            height: self.pt.row_h,
            text: label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: self.palette.text_primary,
        });
        let inp_rc = PhysicalRect::new(
            ix + lbl_w,
            row_y + (self.pt.row_h - self.pt.dropdown_h) / 2,
            inp_w as u32,
            self.pt.dropdown_h as u32,
        );
        let is_foc = self.focused_input == Some(inp_id);
        let is_hov = self.hovered == Some(ControlId::Input(inp_id));
        let display = if value.is_empty() && !is_foc {
            placeholder.to_string()
        } else if masked && !is_foc && !value.is_empty() {
            "•".repeat(value.chars().count().min(20))
        } else {
            value.to_string()
        };
        draw_modern_input_themed(
            self.surface,
            inp_rc,
            &display,
            is_foc,
            is_hov,
            self.pt,
            &self.palette,
            self.texts,
        );
        if value.is_empty() && !is_foc {
            if let Some(last) = self.texts.last_mut() {
                last.color = self.palette.text_hint;
            }
        }
        self.hits.push(HitItem {
            id: ControlId::Input(inp_id),
            rect: inp_rc,
        });

        match accessory {
            InputAccessory::None => {}
            InputAccessory::EyeToggle { visible, id } => {
                let erc = PhysicalRect::new(
                    inp_rc.right() + gap,
                    inp_rc.y,
                    acc_w as u32,
                    self.pt.dropdown_h as u32,
                );
                let is_hov = self.hovered == Some(id);
                let bg = if is_hov {
                    self.palette.hover
                } else {
                    self.palette.input_bg
                };
                let border = if is_hov || visible {
                    ACCENT
                } else {
                    self.palette.control_border
                };
                self.surface.fill_rounded_rect(erc, self.pt.ctrl_radius, bg);
                self.surface
                    .stroke_rounded_rect(erc, self.pt.ctrl_radius, 1.0, border);
                draw_eye_icon(
                    self.surface,
                    erc.x as f32 + erc.width as f32 * 0.5,
                    erc.y as f32 + erc.height as f32 * 0.5,
                    s,
                    visible,
                    if visible || is_hov {
                        ACCENT
                    } else {
                        self.palette.text_primary
                    },
                );
                self.hits.push(HitItem { id, rect: erc });
            }
        }

        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }
}

/// 顶层覆盖合成所需快照参数（供 `blit_surface_with_overlay` 回调安全读取）。
pub(super) struct OverlaySnapshot<'a> {
    pub width: i32,
    pub height: i32,
    pub header_h: i32,
    pub content_x: i32,
    pub content_w: i32,
    pub scale: f32,
    pub palette: UiPalette,
    pub tab: SettingsTab,
    pub has_update_badge: bool,
    pub scroll_y: i32,
    pub saved_notice: Option<(NoticeKind, String)>,
    pub scrollbar_track: Option<PhysicalRect>,
    pub scrollbar_thumb: Option<PhysicalRect>,
    pub dragging_sb: bool,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub hovered: Option<ControlId>,
    pub config: &'a AppConfig,
}

/// 第二阶段顶层合成：依次绘制吸顶标题栏、现代半透明滚动条与悬浮下拉菜单。
pub(super) fn draw_overlay_layer(
    snap: &OverlaySnapshot<'_>,
    overlay_surface: &mut Surface<'_>,
    overlay_texts: &mut Vec<TextRun>,
    overlay_hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;

    // 1. 吸顶分页条：整条盖住下方滚动内容，居中一组分段式标签。
    // 与内容区同一底色，分页条区域和下面的内容看起来是一整块，滚动后才出现分隔线。
    overlay_surface.replace_rect(0, 0, snap.width.max(0), snap.header_h, p.canvas_bg);
    if snap.scroll_y > 0 {
        overlay_surface.fill_rect(0, snap.header_h - 1, snap.width.max(0), 1, p.border);
    }
    draw_tab_strip(snap, overlay_surface, overlay_texts, overlay_hits);

    // 保存提示：底部居中的小胶囊，不挡分页条。
    if let Some((kind, notice)) = snap.saved_notice.as_ref() {
        let (bg, fg, prefix) = match kind {
            NoticeKind::Success => (p.success_soft, p.success_text, "✓"),
            NoticeKind::Warning => (p.danger_soft, DANGER, "!"),
        };
        let text = format!("{prefix}  {notice}");
        let tw = measure_text_width(&text, TextStyle::UiCaption, s).ceil() as i32;
        let nh = (30.0 * s).round() as i32;
        let nw = (tw + (32.0 * s).round() as i32).min(snap.width - (32.0 * s).round() as i32);
        let nr = PhysicalRect::new(
            (snap.width - nw) / 2,
            snap.height - nh - (18.0 * s).round() as i32,
            nw.max(1) as u32,
            nh as u32,
        );
        overlay_surface.fill_rounded_rect(nr, nh as f32 * 0.5, p.dropdown_bg);
        overlay_surface.fill_rounded_rect(nr, nh as f32 * 0.5, bg);
        overlay_surface.stroke_rounded_rect(nr, nh as f32 * 0.5, 1.0, p.border);
        overlay_texts.push(TextRun {
            x: nr.x,
            y: nr.y,
            width: nw,
            height: nh,
            text,
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: fg,
        });
    }

    // 2. 右侧现代半透明滚动条
    if let (Some(track), Some(thumb)) = (snap.scrollbar_track, snap.scrollbar_thumb) {
        let active_sb = snap.dragging_sb
            || matches!(
                snap.hovered,
                Some(ControlId::ScrollbarThumb | ControlId::ScrollbarTrack)
            );
        if active_sb {
            let tr_vis = PhysicalRect::new(thumb.x, track.y, thumb.width, track.height);
            overlay_surface.fill_rounded_rect(tr_vis, thumb.width as f32 * 0.5, p.scrollbar_track);
        }
        let thumb_col = if snap.dragging_sb {
            p.scrollbar_thumb_drag
        } else if active_sb {
            p.scrollbar_thumb_hover
        } else {
            p.scrollbar_thumb
        };
        overlay_surface.fill_rounded_rect(thumb, thumb.width as f32 * 0.5, thumb_col);
        overlay_hits.push(HitItem {
            id: ControlId::ScrollbarTrack,
            rect: track,
        });
        let hit_thumb = PhysicalRect::new(thumb.x - 4, thumb.y, thumb.width + 8, thumb.height);
        overlay_hits.push(HitItem {
            id: ControlId::ScrollbarThumb,
            rect: hit_thumb,
        });
    }

    // 3. 顶层悬浮下拉选项菜单
    let Some((dd_id, anchor)) = snap.open_dropdown else {
        return;
    };
    let cfg = snap.config;
    let (labels, selected_idx): (Vec<&str>, usize) = match dd_id {
        DropdownId::MaterialKind(dark) => {
            let cur = cfg.material_set(dark).kind;
            (
                MATERIAL_KIND_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_KIND_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialTint(dark) => {
            let cur = cfg.material_set(dark).tint;
            (
                MATERIAL_TINT_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_TINT_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::ThemeMode => (
            THEME_MODE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            THEME_MODE_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.theme_mode)
                .unwrap_or(0),
        ),
        DropdownId::MaterialBlur(dark) => {
            let cur = cfg.material_set(dark).blur;
            (
                MATERIAL_BLUR_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_BLUR_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialOpacity(dark) => {
            let cur = cfg.material_set(dark).opacity;
            (
                MATERIAL_OPACITY_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_OPACITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(4),
            )
        }
        DropdownId::MaterialTintStrength(dark) => {
            let cur = cfg.material_set(dark).tint_strength;
            (
                MATERIAL_TINT_STRENGTH_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_TINT_STRENGTH_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialOverlay(dark) => {
            let cur = cfg.material_set(dark).overlay;
            (
                MATERIAL_OVERLAY_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_OVERLAY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialSaturation(dark) => {
            let cur = cfg.material_set(dark).saturation;
            (
                MATERIAL_SATURATION_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_SATURATION_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialBrightness(dark) => {
            let cur = cfg.material_set(dark).brightness;
            (
                MATERIAL_BRIGHTNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_BRIGHTNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialLuminosity(dark) => {
            let cur = cfg.material_set(dark).luminosity;
            (
                MATERIAL_LUMINOSITY_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_LUMINOSITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialCornerRadius(dark) => {
            let cur = cfg.material_set(dark).corner_radius;
            (
                MATERIAL_CORNER_RADIUS_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_CORNER_RADIUS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(2),
            )
        }
        DropdownId::MaterialShadow(dark) => {
            let cur = cfg.material_set(dark).shadow;
            (
                MATERIAL_SHADOW_OPTIONS.iter().map(|(_, l)| *l).collect(),
                MATERIAL_SHADOW_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialBlendPolicy(dark) => {
            let cur = cfg.material_set(dark).blend_policy;
            (
                MATERIAL_BLEND_POLICY_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_BLEND_POLICY_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::FloatingDockLayout => (
            FLOATING_DOCK_LAYOUT_OPTIONS
                .iter()
                .map(|(_, l)| *l)
                .collect(),
            FLOATING_DOCK_LAYOUT_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.floating_dock_layout)
                .unwrap_or(0),
        ),
        DropdownId::HistoryLimit => (
            HISTORY_LIMIT_OPTIONS.iter().map(|(_, l)| *l).collect(),
            HISTORY_LIMIT_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.history_limit)
                .unwrap_or(1),
        ),
        DropdownId::SnapMode => (
            SNAP_MODE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            usize::from(cfg.default_window_snap),
        ),
        DropdownId::PinCardStyle => (
            PIN_CARD_STYLE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            PIN_CARD_STYLE_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_card_style)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowColor => (
            PIN_GLOW_COLOR_OPTIONS.iter().map(|(_, l)| *l).collect(),
            PIN_GLOW_COLOR_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_color)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowThickness => (
            PIN_GLOW_THICKNESS_OPTIONS.iter().map(|(_, l)| *l).collect(),
            PIN_GLOW_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_thickness)
                .unwrap_or(1),
        ),
        DropdownId::PinGlowBrightness => (
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .map(|(_, l)| *l)
                .collect(),
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_brightness)
                .unwrap_or(2),
        ),
        DropdownId::PinGlowDisplay => (
            PIN_GLOW_DISPLAY_OPTIONS.iter().map(|(_, l)| *l).collect(),
            PIN_GLOW_DISPLAY_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_display)
                .unwrap_or(0),
        ),
        DropdownId::PinDoubleClick => (
            PIN_DBLCLK_OPTIONS.iter().map(|(_, l)| *l).collect(),
            PIN_DBLCLK_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_double_click)
                .unwrap_or(0),
        ),
        DropdownId::SaveNameFormat => (
            SAVE_NAME_FORMAT_OPTIONS.iter().map(|(_, l)| *l).collect(),
            SAVE_NAME_FORMAT_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.save_name_format)
                .unwrap_or(0),
        ),
        DropdownId::AnnoThickness => (
            ANNO_THICKNESS_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.thickness)
                .unwrap_or(2),
        ),
        DropdownId::AnnoTextSize => (
            ANNO_TEXT_SIZE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_TEXT_SIZE_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.text_size)
                .unwrap_or(1),
        ),
        DropdownId::AnnoCornerRadius => (
            ANNO_CORNER_RADIUS_OPTIONS.iter().map(|(_, l)| *l).collect(),
            ANNO_CORNER_RADIUS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.shape_corner_radius)
                .unwrap_or(0),
        ),
        DropdownId::WatermarkAngle => (
            WATERMARK_ANGLE_OPTIONS.iter().map(|(_, l)| *l).collect(),
            WATERMARK_ANGLE_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.watermark_angle)
                .unwrap_or(0),
        ),
        DropdownId::WatermarkOpacity => (
            WATERMARK_OPACITY_OPTIONS.iter().map(|(_, l)| *l).collect(),
            WATERMARK_OPACITY_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.annotation.watermark_opacity)
                .unwrap_or(1),
        ),
        DropdownId::OcrEngine => (
            OCR_OPTIONS.iter().map(|(_, l)| *l).collect(),
            OCR_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.ocr_engine)
                .unwrap_or(0),
        ),
        DropdownId::AiProtocol => (
            AI_PROTOCOL_OPTIONS.iter().map(|(_, l)| *l).collect(),
            AI_PROTOCOL_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.ai_ocr_protocol)
                .unwrap_or(0),
        ),
        DropdownId::UpdateSource => (
            UPDATE_SOURCE_OPTIONS
                .iter()
                .map(|(_, label)| *label)
                .collect(),
            UPDATE_SOURCE_OPTIONS
                .iter()
                .position(|(key, _)| *key == cfg.update_source)
                .unwrap_or(0),
        ),
    };

    let pad = (6.0 * s).round() as i32;
    let row_h = (30.0 * s).round() as i32;
    let pop_h = pad * 2 + row_h * labels.len() as i32;
    let pop_y = if anchor.bottom() + 4 + pop_h <= snap.height - 8 {
        anchor.bottom() + 4
    } else {
        (anchor.y - 4 - pop_h).max(snap.header_h + 4)
    };
    let pop_rect = PhysicalRect::new(anchor.x, pop_y, anchor.width, pop_h as u32);
    overlay_surface.draw_soft_shadow(pop_rect, 8.0 * s, (3.0 * s).round() as i32);
    overlay_surface.fill_rounded_rect(pop_rect, 8.0 * s, p.dropdown_bg);
    overlay_surface.stroke_rounded_rect(pop_rect, 8.0 * s, 1.0, p.border);

    for (i, label) in labels.iter().enumerate() {
        let opt_rect = PhysicalRect::new(
            pop_rect.x + pad,
            pop_rect.y + pad + i as i32 * row_h,
            (pop_rect.width as i32 - pad * 2).max(20) as u32,
            row_h as u32,
        );
        let id = ControlId::DropdownOption(dd_id, i);
        let is_sel = i == selected_idx;
        let is_hov = snap.hovered == Some(id);
        if is_sel {
            overlay_surface.fill_rounded_rect(opt_rect, 6.0 * s, ACCENT);
        } else if is_hov {
            overlay_surface.fill_rounded_rect(opt_rect, 6.0 * s, p.hover);
        }
        // 色调选项前画一个色点，方便直观挑选。
        let mut text_x = opt_rect.x + (10.0 * s).round() as i32;
        if let DropdownId::MaterialTint(dark) = dd_id {
            if let Some((key, _)) = MATERIAL_TINT_OPTIONS.get(i) {
                let rgb = crate::theme::MaterialTint::from_key(key).glass_rgb(dark);
                let c = Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0xFF);
                let r = 5.5 * s;
                let cx = text_x as f32 + r;
                let cy = opt_rect.y as f32 + row_h as f32 * 0.5;
                let ring = if is_sel { WHITE } else { p.control_border };
                overlay_surface.fill_circle(cx, cy, r + 1.0, ring);
                overlay_surface.fill_circle(cx, cy, r, c);
                text_x += (r * 2.0 + 8.0 * s).round() as i32;
            }
        }
        overlay_texts.push(TextRun {
            x: text_x,
            y: opt_rect.y,
            width: (opt_rect.right() - text_x - (10.0 * s).round() as i32).max(20),
            height: row_h,
            text: (*label).into(),
            style: if is_sel {
                TextStyle::UiBodySemibold
            } else {
                TextStyle::UiBody
            },
            align: TextAlign::LeftEllipsis,
            color: if is_sel { WHITE } else { p.text_primary },
        });
        overlay_hits.push(HitItem { id, rect: opt_rect });
    }
}

/// 在圆角小色块底部绘制轻量棋盘格（用于展示半透明自定义色板颜色）。
/// 拨动开关：开为强调色轨道 + 右侧白色圆钮，关为描边轨道 + 左侧灰色圆钮。
pub(super) fn draw_toggle_switch(
    surface: &mut Surface<'_>,
    r: PhysicalRect,
    on: bool,
    hovered: bool,
    s: f32,
    p: &UiPalette,
) {
    let h = r.height as f32;
    let radius = h * 0.5;
    let cy = r.y as f32 + radius;
    if on {
        surface.fill_rounded_rect(r, radius, if hovered { ACCENT_HOVER } else { ACCENT });
        let kr = radius - 4.0 * s;
        surface.fill_circle(r.right() as f32 - radius, cy, kr, WHITE);
    } else {
        surface.fill_rounded_rect(r, radius, p.input_bg);
        surface.stroke_rounded_rect(
            r,
            radius,
            (1.2 * s).max(1.0),
            if hovered {
                p.text_muted
            } else {
                p.control_border
            },
        );
        let kr = radius - 5.0 * s;
        surface.fill_circle(r.x as f32 + radius, cy, kr, p.text_muted);
    }
}

/// 顶部现代玻璃态分页导航条：柔和圆角容器 + 精致选中态浮层与底部强调指示条。
fn draw_tab_strip(
    snap: &OverlaySnapshot<'_>,
    surface: &mut Surface<'_>,
    texts: &mut Vec<TextRun>,
    hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;
    let strip_h = super::settings_strip_h(s);
    let pad = (4.0 * s).round() as i32;
    let tab_h = strip_h - pad * 2;
    let gap = (4.0 * s).round() as i32;
    let icon = 14.5 * s;
    let icon_gap = (5.0 * s).round() as i32;
    let strip_w = snap.content_w.max(1);
    let inner_w = strip_w - pad * 2 - gap * (SettingsTab::ALL.len() as i32 - 1);

    let measure = |with_icons: bool, pad_x: i32| -> Vec<i32> {
        SettingsTab::ALL
            .iter()
            .map(|t| {
                let tw = measure_text_width(t.label(), TextStyle::UiBodySemibold, s).ceil() as i32;
                let iw = if with_icons {
                    icon.round() as i32 + icon_gap
                } else {
                    0
                };
                tw + iw + pad_x * 2
            })
            .collect()
    };
    let min_pad = (6.0 * s).round() as i32;
    let mut with_icons = true;
    let mut widths = measure(true, min_pad);
    if widths.iter().sum::<i32>() > inner_w {
        with_icons = false;
        widths = measure(false, min_pad);
    }
    let natural: i32 = widths.iter().sum();
    let n = widths.len() as i32;
    let extra = (inner_w - natural).max(0);
    for (i, w) in widths.iter_mut().enumerate() {
        *w += extra / n + i32::from((i as i32) < extra % n);
    }

    let strip = PhysicalRect::new(
        snap.content_x,
        super::settings_strip_gap(s),
        strip_w as u32,
        strip_h as u32,
    );
    let track_radius = 10.0 * s;
    let item_radius = 7.0 * s;
    let track_bg = if p.is_dark {
        Rgba::new(0xFF, 0xFF, 0xFF, 0x10)
    } else {
        Rgba::new(0xFF, 0xFF, 0xFF, 0x7A)
    };
    surface.fill_rounded_rect(strip, track_radius, track_bg);
    surface.stroke_rounded_rect(strip, track_radius, 1.0, p.border);

    let idle = if p.is_dark {
        let (a, b) = (p.text_muted, p.text_primary);
        let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * 0.65).round() as u8;
        Rgba::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), 0xFF)
    } else {
        p.text_muted
    };
    let mut x = strip.x + pad;
    for (tab, tw) in SettingsTab::ALL.iter().copied().zip(widths) {
        let rect = PhysicalRect::new(x, strip.y + pad, tw as u32, tab_h as u32);
        let active = snap.tab == tab;
        let hovered = snap.hovered == Some(ControlId::Tab(tab));
        if active {
            surface.fill_rounded_rect(rect, item_radius, p.card_elevated_bg);
            surface.stroke_rounded_rect(rect, item_radius, 1.0, p.border);
            // 底部精致强调指示条，取代厚重全胶囊，增强层次感与定位清晰度。
            let ind_w = ((tw as f32 * 0.36).clamp(14.0 * s, 26.0 * s)).round() as i32;
            let ind_h = (2.5 * s).round().max(2.0) as i32;
            let ind_rect = PhysicalRect::new(
                rect.x + (tw - ind_w) / 2,
                rect.bottom() - ind_h - (2.0 * s).round() as i32,
                ind_w as u32,
                ind_h as u32,
            );
            surface.fill_rounded_rect(ind_rect, ind_h as f32 * 0.5, ACCENT);
        } else if hovered {
            surface.fill_rounded_rect(rect, item_radius, p.hover);
        }
        let fg = if active { p.text_primary } else { idle };
        let label_w = measure_text_width(
            tab.label(),
            if active {
                TextStyle::UiBodySemibold
            } else {
                TextStyle::UiBody
            },
            s,
        )
        .ceil() as i32;
        let group_w = label_w
            + if with_icons {
                icon.round() as i32 + icon_gap
            } else {
                0
            };
        let mut tx = rect.x + (tw - group_w) / 2;
        let content_y_off = if active { -(1.0 * s).round() as i32 } else { 0 };
        if with_icons {
            let ic = if active { ACCENT } else { idle };
            draw_tab_icon(
                surface,
                tab,
                tx as f32 + icon * 0.5,
                rect.y as f32 + tab_h as f32 * 0.5 + content_y_off as f32,
                s * 0.84,
                ic,
            );
            tx += icon.round() as i32 + icon_gap;
        }
        texts.push(TextRun {
            x: tx,
            y: rect.y + content_y_off,
            width: (label_w + (4.0 * s).round() as i32)
                .min(rect.right() - tx)
                .max(10),
            height: tab_h,
            text: tab.label().into(),
            style: if active {
                TextStyle::UiBodySemibold
            } else {
                TextStyle::UiBody
            },
            align: TextAlign::Left,
            color: fg,
        });
        if tab == SettingsTab::About && snap.has_update_badge {
            let r = 3.5 * s;
            let dcx = (tx + label_w) as f32 + 5.0 * s;
            let dcy = rect.y as f32 + 8.0 * s;
            surface.fill_circle(dcx, dcy, r, Rgba::new(0xEF, 0x44, 0x44, 0xFF));
        }
        hits.push(HitItem {
            id: ControlId::Tab(tab),
            rect,
        });
        x += tw + gap;
    }
}

pub(super) fn draw_mini_checkerboard(surface: &mut Surface<'_>, rect: PhysicalRect, scale: f32) {
    let cell = (4.0 * scale).round().max(3.0) as i32;
    let dark = Rgba::new(0xD4, 0xD8, 0xE2, 0xFF);
    let mut y = rect.y;
    let mut row = 0;
    while y < rect.bottom() {
        let ch = (rect.bottom() - y).min(cell);
        let mut x = rect.x;
        let mut col = 0;
        while x < rect.right() {
            let cw = (rect.right() - x).min(cell);
            let c = if (row + col) % 2 == 0 { WHITE } else { dark };
            surface.fill_rect(x, y, cw, ch, c);
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}
