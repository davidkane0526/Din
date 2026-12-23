//! 设置中心通用表单控件与顶层浮层绘制模块。
//!
//! 职责划分：
//! - [`PageCtx`]：封装当前页渲染上下文（像素画布、文本队列、命中列表、面板主题与交互状态），
//!   提供高复用的复选框行、下拉选择行、只读路径预览行、右侧操作按钮行、带小眼睛扩展的输入框行以及分组标题；
//! - [`draw_overlay_layer`]：在第二阶段覆盖绘制吸顶标题栏、分色自动淡出提示胶囊、
//!   现代半透明滚动条及全部下拉浮层菜单，彻底杜绝滚动文字穿透。

use din_core::{tr, trf, PhysicalRect, Rgba};

use crate::config::AppConfig;
use crate::floating_ui::{
    button_width, draw_modern_button_themed, draw_modern_dropdown_themed, draw_modern_input_themed,
    ButtonStyle, ButtonVariant,
};
use crate::icons::{draw_eye_icon, draw_file_icon, draw_folder_icon};
use crate::render::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{PanelTheme, UiPalette, ACCENT, ACCENT_HOVER, DANGER, WHITE};

use super::{
    draw_tab_icon, language_index, ControlId, DropdownId, HitItem, InputId, NoticeKind,
    SettingsTab, AI_PROTOCOL_OPTIONS, ANNO_CORNER_RADIUS_OPTIONS, ANNO_TEXT_SIZE_OPTIONS,
    ANNO_THICKNESS_OPTIONS, FLOATING_DOCK_LAYOUT_OPTIONS, HISTORY_LIMIT_OPTIONS, LANGUAGE_OPTIONS,
    MATERIAL_BLEND_POLICY_OPTIONS, MATERIAL_BLUR_OPTIONS, MATERIAL_BRIGHTNESS_OPTIONS,
    MATERIAL_CORNER_RADIUS_OPTIONS, MATERIAL_EDGE_INTENSITY_OPTIONS, MATERIAL_EDGE_LIGHT_OPTIONS,
    MATERIAL_EDGE_THICKNESS_OPTIONS, MATERIAL_GLASS_TONE_OPTIONS, MATERIAL_KIND_OPTIONS,
    MATERIAL_LUMINOSITY_OPTIONS, MATERIAL_OPACITY_OPTIONS, MATERIAL_OVERLAY_OPTIONS,
    MATERIAL_SATURATION_OPTIONS, MATERIAL_SHADOW_OPTIONS, MATERIAL_STYLE_OPTIONS,
    MATERIAL_STYLE_PERCENT_OPTIONS, MATERIAL_STYLE_THICKNESS_OPTIONS, MATERIAL_TINT_OPTIONS,
    MATERIAL_TINT_STRENGTH_OPTIONS, OCR_OPTIONS, PIN_CARD_STYLE_OPTIONS, PIN_DBLCLK_OPTIONS,
    PIN_GLOW_BRIGHTNESS_OPTIONS, PIN_GLOW_COLOR_OPTIONS, PIN_GLOW_DISPLAY_OPTIONS,
    PIN_GLOW_THICKNESS_OPTIONS, SAVE_NAME_FORMAT_OPTIONS, SNAP_MODE_OPTIONS, THEME_MODE_OPTIONS,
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

    /// 分组标题：组上方一行小号次要色文字；标题槽高 48 DIP，
    /// 文字与下方卡片轮廓之间留约 12 DIP 间距（David 反馈原间距太近）。
    pub fn draw_section_title(&mut self, y: i32, title: &str) {
        let s = self.scale();
        self.texts.push(TextRun {
            x: self.content_x + (4.0 * s).round() as i32,
            y: y + (12.0 * s).round() as i32,
            width: self.content_w,
            height: (24.0 * s).round() as i32,
            text: title.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Left,
            color: self.palette.text_muted,
        });
    }

    /// 行左侧「标题 + 灰色说明行」：有说明时标题上移、说明小字在下；无说明时标题垂直居中。
    pub fn row_label(&mut self, row_y: i32, width: i32, label: &str, desc: Option<&str>) {
        let s = self.scale();
        let ix = self.inner_x();
        match desc {
            Some(desc) => {
                let title_h = (30.0 * s).round() as i32;
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y + (6.0 * s).round() as i32,
                    width,
                    height: title_h,
                    text: label.into(),
                    style: TextStyle::UiBody,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_primary,
                });
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y + title_h,
                    width,
                    height: self.pt.row_h - title_h,
                    text: desc.into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_muted,
                });
            }
            None => {
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y,
                    width,
                    height: self.pt.row_h,
                    text: label.into(),
                    style: TextStyle::UiBody,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_primary,
                });
            }
        }
    }

    /// 开关行：左侧标题+说明，右侧拨动开关；整行可点。
    #[allow(clippy::too_many_arguments)]
    pub fn checkbox_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        checked: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let iw = self.inner_w();
        let row_rect = PhysicalRect::new(ix, row_y, iw as u32, self.pt.row_h as u32);
        let is_hov = self.hovered == Some(id);
        let sw_w = (42.0 * s).round() as i32;
        let sw_h = (24.0 * s).round() as i32;
        let sw = PhysicalRect::new(
            ix + iw - sw_w,
            row_y + (self.pt.row_h - sw_h) / 2,
            sw_w as u32,
            sw_h as u32,
        );
        draw_toggle_switch(self.surface, sw, checked, is_hov, s, &self.palette);
        self.row_label(
            row_y,
            (iw - sw_w - (16.0 * s).round() as i32).max(80),
            label,
            desc,
        );
        self.hits.push(HitItem { id, rect: row_rect });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 只读状态行：左侧标签，右侧状态点 + 状态文字（与其它行的值右对齐、同字号）。
    pub fn status_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        value: &str,
        ok: bool,
    ) {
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
        self.row_label(
            row_y,
            (dot_cx as i32 - ix - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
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

    #[allow(clippy::too_many_arguments)]
    pub fn dropdown_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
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
        self.row_label(
            row_y,
            (dd_x - ix - (12.0 * s).round() as i32).max(80),
            label,
            desc,
        );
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
        desc: Option<&str>,
        btn_label: &str,
        btn_width_dp: f32,
        variant: ButtonVariant,
        disabled: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let btn_w = button_width(btn_width_dp, &[btn_label], s);
        let btn_x = self.content_x + self.content_w - self.pt.card_pad_x - btn_w;
        let btn_rc = PhysicalRect::new(
            btn_x,
            row_y + (self.pt.row_h - self.pt.btn_h) / 2,
            btn_w as u32,
            self.pt.btn_h as u32,
        );
        self.row_label(
            row_y,
            (btn_x - ix - (12.0 * s).round() as i32).max(80),
            label,
            desc,
        );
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
        desc: Option<&str>,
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
            total_btns_w += button_width(act.width_dp, &[act.label], s);
        }
        let header_y = row_y + top_pad;
        let btns_start_x = ix + iw - total_btns_w;

        // 路径行高度固定：说明以灰色小字接在标题后，不额外占高。
        let label_text = match desc {
            Some(desc) => format!("{label} · {desc}"),
            None => label.to_string(),
        };
        self.texts.push(TextRun {
            x: ix,
            y: header_y,
            width: (btns_start_x - ix - (12.0 * s).round() as i32).max(80),
            height: header_h,
            text: label_text,
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: self.palette.text_primary,
        });

        let mut bx = btns_start_x;
        for act in actions {
            let bw = button_width(act.width_dp, &[act.label], s);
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
        desc: Option<&str>,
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
        self.row_label(row_y, lbl_w, label, desc);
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

    /// 分段控件行：二选一/三选一直接点选，不再开下拉（设计稿）。
    #[allow(clippy::too_many_arguments)]
    pub fn segmented_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        options: &[&str],
        selected: usize,
        divider_below: bool,
    ) {
        let s = self.scale();
        let pad = (3.0 * s).round() as i32;
        let seg_h = (32.0 * s).round() as i32;
        let gap = (2.0 * s).round() as i32;
        let widths: Vec<i32> = options
            .iter()
            .map(|o| {
                measure_text_width(o, TextStyle::UiBody, s).ceil() as i32
                    + (28.0 * s).round() as i32
            })
            .collect();
        let total_w =
            pad * 2 + widths.iter().sum::<i32>() + gap * (options.len() as i32 - 1).max(0);
        let track_x = self.content_x + self.content_w - self.pt.card_pad_x - total_w;
        let track = PhysicalRect::new(
            track_x,
            row_y + (self.pt.row_h - seg_h) / 2,
            total_w as u32,
            seg_h as u32,
        );
        self.row_label(
            row_y,
            (track_x - self.inner_x() - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        self.surface
            .fill_rounded_rect(track, 10.0 * s, self.palette.input_bg);
        self.surface
            .stroke_rounded_rect(track, 10.0 * s, 1.0, self.palette.control_border);
        let mut x = track_x + pad;
        for (i, (opt, w)) in options.iter().zip(&widths).enumerate() {
            let rc = PhysicalRect::new(x, track.y + pad, *w as u32, (seg_h - pad * 2) as u32);
            let id = ControlId::Segment(dd_id, i);
            if i == selected {
                self.surface
                    .fill_rounded_rect(rc, 7.0 * s, self.palette.card_elevated_bg);
                self.surface
                    .stroke_rounded_rect(rc, 7.0 * s, 1.0, self.palette.border);
            } else if self.hovered == Some(id) {
                self.surface
                    .fill_rounded_rect(rc, 7.0 * s, self.palette.hover);
            }
            self.texts.push(TextRun {
                x: rc.x,
                y: rc.y,
                width: *w,
                height: rc.height as i32,
                text: (*opt).into(),
                style: if i == selected {
                    TextStyle::UiBodySemibold
                } else {
                    TextStyle::UiBody
                },
                align: TextAlign::Center,
                color: if i == selected {
                    self.palette.text_primary
                } else {
                    self.palette.text_muted
                },
            });
            self.hits.push(HitItem { id, rect: rc });
            x += w + gap;
        }
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 滑杆行：数值型设置拖动/点击吸附到离散档位，右侧实时显示当前值。
    #[allow(clippy::too_many_arguments)]
    pub fn slider_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        count: usize,
        selected: usize,
        value_label: &str,
        divider_below: bool,
    ) {
        let s = self.scale();
        // 数值列固定宽度，换档时滑轨不会左右跳；英文的方位名更长，留宽一些。
        let val_w = (if din_core::is_english() { 90.0 } else { 56.0 } * s).round() as i32;
        let track_w = (190.0 * s).round() as i32;
        let right = self.content_x + self.content_w - self.pt.card_pad_x;
        let track_x = right - val_w - track_w;
        let hit_h = (28.0 * s).round() as i32;
        let hit = PhysicalRect::new(
            track_x,
            row_y + (self.pt.row_h - hit_h) / 2,
            track_w as u32,
            hit_h as u32,
        );
        self.row_label(
            row_y,
            (track_x - self.inner_x() - (16.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        let cy = hit.y as f32 + hit_h as f32 * 0.5;
        let frac = if count > 1 {
            selected as f32 / (count - 1) as f32
        } else {
            0.0
        };
        let thumb_x = track_x as f32 + frac * track_w as f32;
        let track_h = (4.0 * s).round().max(3.0) as i32;
        let track_y = (cy - track_h as f32 * 0.5).round() as i32;
        self.surface.fill_rounded_rect(
            PhysicalRect::new(track_x, track_y, track_w as u32, track_h as u32),
            track_h as f32 * 0.5,
            self.palette.input_bg,
        );
        let fill_w = (thumb_x - track_x as f32).round().max(0.0) as i32;
        if fill_w > 0 {
            self.surface.fill_rounded_rect(
                PhysicalRect::new(track_x, track_y, fill_w as u32, track_h as u32),
                track_h as f32 * 0.5,
                ACCENT,
            );
        }
        // 档位刻度点，帮助看出吸附位置。
        if count > 1 && count <= 9 {
            for i in 0..count {
                let tx = track_x as f32 + i as f32 / (count - 1) as f32 * track_w as f32;
                self.surface
                    .fill_circle(tx, cy, 1.6 * s, self.palette.control_border);
            }
        }
        let hovered = self.hovered == Some(ControlId::Slider(dd_id));
        let thumb_r = if hovered { 9.0 * s } else { 8.0 * s };
        self.surface
            .fill_circle(thumb_x, cy, thumb_r + 1.0, self.palette.border);
        self.surface.fill_circle(thumb_x, cy, thumb_r, WHITE);
        self.texts.push(TextRun {
            x: right - val_w,
            y: row_y,
            width: val_w,
            height: self.pt.row_h,
            text: value_label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Center,
            color: self.palette.text_muted,
        });
        self.hits.push(HitItem {
            id: ControlId::Slider(dd_id),
            rect: hit,
        });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 色板圆点行（光晕颜色）：直接点颜色，选中项白圈描边。
    #[allow(clippy::too_many_arguments)]
    pub fn swatch_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        colors: &[Rgba],
        selected: usize,
        divider_below: bool,
    ) {
        let s = self.scale();
        let d = (26.0 * s).round() as i32;
        let gap = (9.0 * s).round() as i32;
        let total_w = d * colors.len() as i32 + gap * (colors.len() as i32 - 1).max(0);
        let start_x = self.content_x + self.content_w - self.pt.card_pad_x - total_w;
        self.row_label(
            row_y,
            (start_x - self.inner_x() - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        let cy = row_y as f32 + self.pt.row_h as f32 * 0.5;
        for (i, color) in colors.iter().enumerate() {
            let cx = start_x as f32 + d as f32 * 0.5 + i as f32 * (d + gap) as f32;
            let id = ControlId::Segment(dd_id, i);
            if i == selected {
                self.surface
                    .fill_circle(cx, cy, d as f32 * 0.5 + 2.5 * s, WHITE);
            } else if self.hovered == Some(id) {
                self.surface.fill_circle(
                    cx,
                    cy,
                    d as f32 * 0.5 + 2.0 * s,
                    self.palette.control_border,
                );
            }
            self.surface.fill_circle(cx, cy, d as f32 * 0.5, *color);
            let rc = PhysicalRect::new(
                (cx - d as f32 * 0.5) as i32,
                (cy - d as f32 * 0.5) as i32,
                d as u32,
                d as u32,
            );
            self.hits.push(HitItem { id, rect: rc });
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
    pub sidebar_w: i32,
    pub scale: f32,
    pub palette: UiPalette,
    pub tab: SettingsTab,
    pub has_update_badge: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub update_available: Option<String>,
    pub saved_notice: Option<(NoticeKind, String)>,
    pub scrollbar_track: Option<PhysicalRect>,
    pub scrollbar_thumb: Option<PhysicalRect>,
    pub dragging_sb: bool,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub hovered: Option<ControlId>,
    pub config: &'a AppConfig,
}

/// 第二阶段顶层合成：依次绘制左侧边栏、保存提示、现代半透明滚动条与悬浮下拉菜单。
pub(super) fn draw_overlay_layer(
    snap: &OverlaySnapshot<'_>,
    overlay_surface: &mut Surface<'_>,
    overlay_texts: &mut Vec<TextRun>,
    overlay_hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;

    // 1. 左侧边栏：搜索框 + 分页导航 + 底部版本状态，整列盖住滚动到其下方的内容。
    draw_sidebar(snap, overlay_surface, overlay_texts, overlay_hits);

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
                MATERIAL_KIND_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_KIND_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialTint(dark) => {
            let cur = cfg.material_set(dark).tint;
            (
                MATERIAL_TINT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_TINT_OPTIONS
                    .iter()
                    .position(|(k, _)| *k == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::Language => (
            LANGUAGE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            language_index(cfg),
        ),
        DropdownId::ThemeMode => (
            THEME_MODE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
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
        DropdownId::MaterialEdgeThickness(dark) => {
            let cur = cfg.material_set(dark).edge_thickness;
            (
                MATERIAL_EDGE_THICKNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_EDGE_THICKNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialStyle(dark) => {
            let cur = cfg.material_set(dark).style_new;
            (
                MATERIAL_STYLE_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialStyleThickness(dark) => {
            let cur = cfg.material_set(dark).style_thickness;
            (
                MATERIAL_STYLE_THICKNESS_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_THICKNESS_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialStyleAccent(dark) => {
            let cur = cfg.material_set(dark).style_accent;
            (
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialStyleFill(dark) => {
            let cur = cfg.material_set(dark).style_fill;
            (
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_STYLE_PERCENT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(0),
            )
        }
        DropdownId::MaterialEdgeLight(dark) => {
            let cur = cfg.material_set(dark).edge_light;
            (
                MATERIAL_EDGE_LIGHT_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_EDGE_LIGHT_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(7),
            )
        }
        DropdownId::MaterialEdgeIntensity(dark) => {
            let cur = cfg.material_set(dark).edge_intensity;
            (
                MATERIAL_EDGE_INTENSITY_OPTIONS
                    .iter()
                    .map(|(_, l)| *l)
                    .collect(),
                MATERIAL_EDGE_INTENSITY_OPTIONS
                    .iter()
                    .position(|(v, _)| *v == cur)
                    .unwrap_or(3),
            )
        }
        DropdownId::MaterialGlassTone(dark) => {
            let cur = cfg.material_set(dark).glass_tone;
            (
                MATERIAL_GLASS_TONE_OPTIONS
                    .iter()
                    .map(|(_, l)| l.text())
                    .collect(),
                MATERIAL_GLASS_TONE_OPTIONS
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
                    .map(|(_, l)| l.text())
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
                .map(|(_, l)| l.text())
                .collect(),
            FLOATING_DOCK_LAYOUT_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.floating_dock_layout)
                .unwrap_or(0),
        ),
        DropdownId::HistoryLimit => (
            HISTORY_LIMIT_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            HISTORY_LIMIT_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.history_limit)
                .unwrap_or(1),
        ),
        DropdownId::SnapMode => (
            SNAP_MODE_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            usize::from(cfg.default_window_snap),
        ),
        DropdownId::PinCardStyle => (
            PIN_CARD_STYLE_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_CARD_STYLE_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_card_style)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowColor => (
            PIN_GLOW_COLOR_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_COLOR_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_color)
                .unwrap_or(0),
        ),
        DropdownId::PinGlowThickness => (
            PIN_GLOW_THICKNESS_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_THICKNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_thickness)
                .unwrap_or(1),
        ),
        DropdownId::PinGlowBrightness => (
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_BRIGHTNESS_OPTIONS
                .iter()
                .position(|(v, _)| *v == cfg.pin_glow_brightness)
                .unwrap_or(2),
        ),
        DropdownId::PinGlowDisplay => (
            PIN_GLOW_DISPLAY_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
            PIN_GLOW_DISPLAY_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_glow_display)
                .unwrap_or(0),
        ),
        DropdownId::PinDoubleClick => (
            PIN_DBLCLK_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            PIN_DBLCLK_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.pin_double_click)
                .unwrap_or(0),
        ),
        DropdownId::SaveNameFormat => (
            SAVE_NAME_FORMAT_OPTIONS
                .iter()
                .map(|(_, l)| l.text())
                .collect(),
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
            OCR_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            OCR_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.ocr_engine)
                .unwrap_or(0),
        ),
        DropdownId::AiProtocol => (
            AI_PROTOCOL_OPTIONS.iter().map(|(_, l)| l.text()).collect(),
            AI_PROTOCOL_OPTIONS
                .iter()
                .position(|(k, _)| *k == cfg.ai_ocr_protocol)
                .unwrap_or(0),
        ),
    };

    let pad = (6.0 * s).round() as i32;
    let row_h = (30.0 * s).round() as i32;
    let pop_h = pad * 2 + row_h * labels.len() as i32;
    let pop_y = if anchor.bottom() + 4 + pop_h <= snap.height - 8 {
        anchor.bottom() + 4
    } else {
        (anchor.y - 4 - pop_h).max(8)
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

/// 左侧边栏：搜索框 + 8 个分页导航（条目间距按 David 要求加大）+ 底部版本/更新状态。
fn draw_sidebar(
    snap: &OverlaySnapshot<'_>,
    surface: &mut Surface<'_>,
    texts: &mut Vec<TextRun>,
    hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;
    let sw = snap.sidebar_w;
    // 侧栏底色比内容区略深一层，右侧一条分隔线。
    surface.replace_rect(0, 0, sw, snap.height.max(0), p.sidebar_bg);
    surface.fill_rect(sw - 1, 0, 1, snap.height.max(0), p.border);

    let pad_x = (12.0 * s).round() as i32;
    let mut y = (18.0 * s).round() as i32;

    // 搜索框
    let search_h = (34.0 * s).round() as i32;
    let search_rc = PhysicalRect::new(pad_x, y, (sw - pad_x * 2).max(40) as u32, search_h as u32);
    surface.fill_rounded_rect(search_rc, 9.0 * s, p.input_bg);
    surface.stroke_rounded_rect(
        search_rc,
        9.0 * s,
        1.0,
        if snap.search_focused {
            ACCENT
        } else {
            p.control_border
        },
    );
    // 放大镜图标：圆 + 斜柄。
    let icon_cx = search_rc.x as f32 + 16.0 * s;
    let icon_cy = search_rc.y as f32 + search_h as f32 * 0.5;
    let ring = 5.0 * s;
    surface.fill_circle(icon_cx, icon_cy, ring + 1.4 * s, p.text_hint);
    surface.fill_circle(icon_cx, icon_cy, ring - 0.6 * s, p.input_bg);
    for i in 0..5 {
        let t = i as f32 / 4.0;
        surface.fill_circle(
            icon_cx + (ring + 1.0 * s) * 0.75 + t * 4.0 * s,
            icon_cy + (ring + 1.0 * s) * 0.75 + t * 4.0 * s,
            1.3 * s,
            p.text_hint,
        );
    }
    let searching = !snap.search_query.is_empty();
    let search_text = if searching {
        format!(
            "{}{}",
            snap.search_query,
            if snap.search_focused { "▏" } else { "" }
        )
    } else if snap.search_focused {
        "▏".to_string()
    } else {
        tr!("搜索设置", "Search settings").to_string()
    };
    texts.push(TextRun {
        x: search_rc.x + (30.0 * s).round() as i32,
        y: search_rc.y,
        width: (search_rc.width as i32 - (40.0 * s).round() as i32).max(30),
        height: search_h,
        text: search_text,
        style: TextStyle::UiRegular,
        align: TextAlign::LeftEllipsis,
        color: if searching {
            p.text_primary
        } else {
            p.text_hint
        },
    });
    hits.push(HitItem {
        id: ControlId::SearchBox,
        rect: search_rc,
    });
    y += search_h + (20.0 * s).round() as i32;

    // 分页导航：内边距约 11 DIP、条目间隔约 7 DIP（David 明确要求间距大一点）。
    let item_h = (42.0 * s).round() as i32;
    let item_gap = (7.0 * s).round() as i32;
    let idle = if p.is_dark {
        let (a, b) = (p.text_muted, p.text_primary);
        let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * 0.65).round() as u8;
        Rgba::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), 0xFF)
    } else {
        p.text_muted
    };
    for tab in SettingsTab::ALL {
        let rect = PhysicalRect::new(pad_x, y, (sw - pad_x * 2).max(40) as u32, item_h as u32);
        let active = snap.tab == tab && !searching;
        let hovered = snap.hovered == Some(ControlId::Tab(tab));
        if active {
            let bg = Rgba::new(ACCENT.r, ACCENT.g, ACCENT.b, 0x2E);
            surface.fill_rounded_rect(rect, 9.0 * s, bg);
        } else if hovered {
            surface.fill_rounded_rect(rect, 9.0 * s, p.hover);
        }
        let fg = if active { p.text_primary } else { idle };
        let icon = 16.0 * s;
        let icon_cx = rect.x as f32 + (12.0 * s) + icon * 0.5;
        draw_tab_icon(
            surface,
            tab,
            icon_cx,
            rect.y as f32 + item_h as f32 * 0.5,
            s * 0.92,
            if active { ACCENT } else { idle },
        );
        let tx =
            rect.x + (12.0 * s).round() as i32 + icon.round() as i32 + (11.0 * s).round() as i32;
        texts.push(TextRun {
            x: tx,
            y: rect.y,
            width: (rect.right() - tx - (8.0 * s).round() as i32).max(30),
            height: item_h,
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
            let label_w = measure_text_width(tab.label(), TextStyle::UiBody, s).ceil() as i32;
            surface.fill_circle(
                (tx + label_w) as f32 + 9.0 * s,
                rect.y as f32 + item_h as f32 * 0.5,
                3.5 * s,
                Rgba::new(0xEF, 0x44, 0x44, 0xFF),
            );
        }
        hits.push(HitItem {
            id: ControlId::Tab(tab),
            rect,
        });
        y += item_h + item_gap;
    }

    // 底部常驻版本与更新状态，行距大（约 2 倍行高，David 要求）。
    let line_h = (25.0 * s).round() as i32;
    let foot_y = snap.height - line_h * 2 - (14.0 * s).round() as i32;
    surface.fill_rect(
        pad_x,
        foot_y - (12.0 * s).round() as i32,
        (sw - pad_x * 2).max(0),
        1,
        p.divider,
    );
    texts.push(TextRun {
        x: pad_x + (2.0 * s).round() as i32,
        y: foot_y,
        width: (sw - pad_x * 2).max(40),
        height: line_h,
        text: format!("Din v{}", crate::updater::CURRENT_VERSION),
        style: TextStyle::UiRegular,
        align: TextAlign::Left,
        color: p.text_muted,
    });
    let status = match &snap.update_available {
        Some(latest) => trf!("可更新至 {latest}", "{latest} available"),
        None => tr!("已是最新版本", "Up to date").to_string(),
    };
    texts.push(TextRun {
        x: pad_x + (2.0 * s).round() as i32,
        y: foot_y + line_h,
        width: (sw - pad_x * 2).max(40),
        height: line_h,
        text: status,
        style: TextStyle::UiRegular,
        align: TextAlign::LeftEllipsis,
        color: if snap.update_available.is_some() {
            p.success_text
        } else {
            p.text_hint
        },
    });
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
