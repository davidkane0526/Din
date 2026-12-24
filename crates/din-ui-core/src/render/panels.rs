//! 截图时浮在选区旁的面板：哪些该显示、在哪里、内容是否变化，以及怎么画。
//! 宿主按 [`PanelKind::ALL`] 的顺序从底到顶各用一个窗口显示。

use std::collections::hash_map::DefaultHasher;
use std::fmt::{self, Write as _};
use std::hash::Hasher;

use din_core::PhysicalRect;

use super::{
    compute_shortcut_guide_layout, draw_shortcut_guide_with_layout, draw_style_bar_only,
    draw_style_popup, draw_toolbar_bar_only, draw_toolbar_menu_only, magnifier_panel_rect,
    ShortcutGuideLayout, Surface,
};
use crate::session::{CaptureSession, PopupLayout, ToolbarMenu};
use crate::text::TextRun;
use crate::theme::ToolbarTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ShortcutGuide,
    Toolbar,
    StyleBar,
    /// 主工具栏的下拉选单（图形、箭头折线、文本水印、二维码）。
    ToolbarMenu,
    /// 样式条的下拉与滑块弹层。
    StylePopover,
}

impl PanelKind {
    pub const ALL: [Self; 5] = [
        Self::ShortcutGuide,
        Self::Toolbar,
        Self::StyleBar,
        Self::ToolbarMenu,
        Self::StylePopover,
    ];

    /// 菜单类面板使用菜单材质。
    pub const fn is_menu(self) -> bool {
        matches!(self, Self::ToolbarMenu | Self::StylePopover)
    }

    /// 投影强度（DIP）。
    pub const fn shadow(self) -> f32 {
        match self {
            Self::ShortcutGuide | Self::StylePopover => 20.0,
            Self::Toolbar => 18.0,
            Self::StyleBar => 16.0,
            Self::ToolbarMenu => 22.0,
        }
    }
}

/// 一个需要显示的面板。
pub struct PanelView {
    kind: PanelKind,
    /// 桌面坐标。
    pub rect: PhysicalRect,
    pub scale: f32,
    pub radius_dip: f32,
    /// 与上次相同就不必重画。
    pub fingerprint: u64,
    guide: Option<ShortcutGuideLayout>,
}

impl PanelView {
    /// 判断面板当前是否该显示。`material` 是材质配置的指纹，换材质后要重画。
    pub fn of(kind: PanelKind, session: &CaptureSession, material: u64) -> Option<Self> {
        if kind == PanelKind::ShortcutGuide {
            return Self::shortcut_guide(session, material);
        }
        session.selection?;
        match kind {
            PanelKind::ShortcutGuide => None,
            PanelKind::Toolbar => Self::toolbar(session, material),
            PanelKind::StyleBar => Self::style_bar(session, material),
            PanelKind::ToolbarMenu => Self::toolbar_menu(session, material),
            PanelKind::StylePopover => Self::style_popover(session, material),
        }
    }

    pub fn draw(
        &self,
        session: &CaptureSession,
        surface: &mut Surface<'_>,
        texts: &mut Vec<TextRun>,
    ) {
        let (rect, scale) = (self.rect, self.scale);
        match self.kind {
            PanelKind::ShortcutGuide => {
                if let Some(layout) = &self.guide {
                    draw_shortcut_guide_with_layout(surface, layout, scale, texts);
                }
            }
            PanelKind::Toolbar => {
                let _ = draw_toolbar_bar_only(surface, session, rect, scale);
            }
            PanelKind::StyleBar => draw_style_bar_only(surface, session, rect, scale, texts),
            PanelKind::ToolbarMenu => {
                let _ = draw_toolbar_menu_only(surface, session, rect, scale, texts);
            }
            PanelKind::StylePopover => {
                draw_style_popup(surface, session, rect, scale, texts);
            }
        }
    }

    fn new(
        kind: PanelKind,
        rect: PhysicalRect,
        scale: f32,
        radius_dip: f32,
        mut hash: Fingerprint,
    ) -> Self {
        hash.push(&(rect, scale.to_bits()));
        Self {
            kind,
            rect,
            scale,
            radius_dip,
            fingerprint: hash.finish(),
            guide: None,
        }
    }

    fn shortcut_guide(session: &CaptureSession, material: u64) -> Option<Self> {
        if !session.show_shortcut_guide() {
            return None;
        }
        let mon = session
            .monitors
            .iter()
            .find(|m| m.bounds.contains(session.cursor))?;
        let scale = mon.scale_factor().clamp(1.0, 3.0);
        let magnifier = session
            .show_magnifier()
            .then(|| magnifier_panel_rect(session, mon.bounds, scale));
        let mut layout = compute_shortcut_guide_layout(session, mon.bounds, scale, magnifier)?;
        let local = layout.panel_rect;
        layout.panel_rect = PhysicalRect::new(0, 0, local.width, local.height);
        let mut hash = Fingerprint::new(material);
        hash.push(&session.snap_window_only);
        let mut view = Self::new(
            PanelKind::ShortcutGuide,
            local.translated(mon.bounds.x, mon.bounds.y),
            scale,
            ToolbarTheme::for_scale(scale).bar_radius / scale,
            hash,
        );
        view.guide = Some(layout);
        Some(view)
    }

    fn toolbar(session: &CaptureSession, material: u64) -> Option<Self> {
        let layout = session.toolbar_layout()?;
        let scale = session.scale_for_rect(layout.bar_rect);
        let mut hash = Fingerprint::new(material);
        hash.push(&(
            session.canvas.active_tool,
            session.canvas.shape_kind,
            session.arrow_group_tool,
            session.text_group_tool,
            session.toolbar_menu,
            session.hovered_action,
            session.canvas.can_undo(),
            layout.qr_button.is_some(),
        ));
        Some(Self::new(
            PanelKind::Toolbar,
            layout.bar_rect,
            scale,
            ToolbarTheme::for_scale(scale).bar_radius / scale,
            hash,
        ))
    }

    fn style_bar(session: &CaptureSession, material: u64) -> Option<Self> {
        let canvas = &session.canvas;
        canvas.active_tool?;
        let rect = session.style_bar_layout()?.bar_rect;
        let mut hash = Fingerprint::new(material);
        hash.push(&(
            canvas.active_tool,
            session.hovered_style,
            session.style_popover,
            canvas.render_fingerprint(),
            canvas.palette,
            canvas.active_display_color(),
            canvas.thickness.to_bits(),
        ));
        hash.push(&(
            canvas.shape_kind,
            canvas.shape_filled,
            canvas.shape_corner_radius,
            canvas.line_style,
            canvas.arrow_style,
            canvas.text_size,
            canvas.text_bold,
            canvas.text_italic,
            canvas.text_outline,
            canvas.watermark_text.as_str(),
        ));
        hash.push(&(
            canvas.watermark_size,
            canvas.watermark_opacity,
            canvas.watermark_angle,
            canvas.watermark_spacing,
            canvas.editing_watermark,
            canvas.step_format,
            canvas.step_size,
            canvas.next_step,
            canvas.mosaic_mode,
            canvas.mosaic_effect,
        ));
        hash.push(&(
            canvas.mosaic_strength,
            canvas.mosaic_brush_size,
            canvas.eraser_mode,
            canvas.eraser_size,
            session.keep(),
        ));
        let scale = session.scale_for_rect(rect);
        Some(Self::new(PanelKind::StyleBar, rect, scale, 10.0, hash))
    }

    fn toolbar_menu(session: &CaptureSession, material: u64) -> Option<Self> {
        let (rect, radius_dip) = session
            .shape_menu_layout()
            .map(|m| (m.rect, 12.0))
            .or_else(|| session.toolbar_menu_layout().map(|m| (m.rect, 12.0)))
            .or_else(|| session.qr_menu_layout().map(|m| (m.rect, 11.0)))?;
        let qr_text = if session.toolbar_menu == ToolbarMenu::Qr {
            session.current_qr().map_or("", |q| q.text.as_str())
        } else {
            ""
        };
        let mut hash = Fingerprint::new(material);
        hash.push(&(
            session.toolbar_menu,
            session.canvas.active_tool,
            session.canvas.shape_kind,
            session.arrow_group_tool,
            session.text_group_tool,
            session.hovered_action,
        ));
        hash.push(&(
            session.qr_index,
            session.qr_results.len(),
            session.qr_copied,
            qr_text,
        ));
        let scale = session.scale_for_rect(rect);
        Some(Self::new(
            PanelKind::ToolbarMenu,
            rect,
            scale,
            radius_dip,
            hash,
        ))
    }

    fn style_popover(session: &CaptureSession, material: u64) -> Option<Self> {
        let canvas = &session.canvas;
        canvas.active_tool?;
        let popup = session.popup_layout()?;
        let preset_hover = match &popup {
            PopupLayout::Slider { presets, .. } => presets
                .iter()
                .position(|&(_, _, r)| r.contains(session.cursor)),
            _ => None,
        };
        let mut hash = Fingerprint::new(material);
        hash.push(&(
            session.style_popover,
            preset_hover,
            canvas.line_style,
            canvas.arrow_style,
            canvas.step_format,
            canvas.mosaic_effect,
            canvas.thickness.to_bits(),
        ));
        hash.push(&(
            canvas.shape_corner_radius,
            canvas.text_size,
            canvas.step_size,
            canvas.mosaic_strength,
            canvas.mosaic_brush_size,
            canvas.eraser_size,
            canvas.watermark_size,
            canvas.watermark_opacity,
            canvas.watermark_angle,
            canvas.watermark_spacing,
        ));
        let rect = popup.rect();
        let scale = session.scale_for_rect(rect);
        Some(Self::new(PanelKind::StylePopover, rect, scale, 10.0, hash))
    }
}

/// 用 `Debug` 输出算指纹，省得给每个状态类型都实现 `Hash`（里面有浮点数）。
struct Fingerprint(DefaultHasher);

impl Fingerprint {
    fn new(material: u64) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write_u64(material);
        Self(hasher)
    }

    fn push<T: fmt::Debug>(&mut self, value: &T) {
        let _ = write!(self, "{value:?}|");
    }

    fn finish(self) -> u64 {
        self.0.finish()
    }
}

impl fmt::Write for Fingerprint {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}

/// 任意配置的指纹。
pub fn fingerprint<T: fmt::Debug>(value: &T) -> u64 {
    let mut hash = Fingerprint::new(0);
    hash.push(value);
    hash.finish()
}
