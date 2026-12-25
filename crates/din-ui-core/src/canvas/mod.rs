//! 矢量标注画布状态机模块。
//!
//! 职责划分：
//! - mod.rs：定义全部标注图元与样式枚举、画布编辑状态（形状/画笔/箭头/折线/文本/水印/序号/马赛克/橡皮擦）、
//!   撤销/重做栈以及供增量渲染使用的内容指纹；
//! - [draw]：负责所有矢量几何、虚线相位、高斯模糊/马赛克、DirectWrite 文字描边及双线性旋转水印的软件光栅化。

mod compose;
#[cfg(windows)]
mod d2d;
mod draw;
mod pointer;
mod polyline;
mod prefs;
mod select;
mod style;
mod text_edit;
mod types;
mod watermark;

pub use self::types::{
    default_watermark_text, is_default_watermark, Annotation, ArrowStyle, LineStyle, MosaicEffect,
    PolylineDraft, ShapeKind, StepFormat, StrokeMode, TextEdit, ToolKind,
};
#[cfg(windows)]
pub(crate) use d2d::release_d2d_cache;
use din_core::{PhysicalRect, Rgba};
pub use draw::{
    dist_to_quad_bezier, quad_bezier_midpoint, quad_control_from_midpoint, sample_quad_bezier,
    snap_45_degrees,
};
pub use polyline::{bend_handle, is_ring, Ring};
pub use prefs::AnnotationPrefs;

const DEFAULT_COLOR: Rgba = Rgba::new(0xD9, 0x4B, 0x38, 0xFF);
const DEFAULT_WATERMARK_COLOR: Rgba = Rgba::new(0x88, 0x90, 0x9E, 0xFF);
pub(super) const WHITE: Rgba = Rgba::new(0xFF, 0xFF, 0xFF, 0xFF);

pub const COLOR_PALETTE: [Rgba; 6] = [
    Rgba::new(0xD9, 0x4B, 0x38, 0xFF),
    Rgba::new(0xE5, 0xC1, 0x58, 0xFF),
    Rgba::new(0x68, 0xAD, 0x64, 0xFF),
    Rgba::new(0x5D, 0x92, 0xE8, 0xFF),
    Rgba::new(0x1F, 0x23, 0x29, 0xFF),
    Rgba::new(0xFF, 0xFF, 0xFF, 0xFF),
];

pub struct AnnotationCanvas {
    pub items: Vec<Annotation>,
    pub redo_stack: Vec<Annotation>,
    pub active_tool: Option<ToolKind>,
    pub draft: Option<Annotation>,
    pub polyline_draft: Option<PolylineDraft>,
    pub editing_text: Option<TextEdit>,
    pub editing_watermark: bool,
    pub eraser_rect: Option<PhysicalRect>,
    pub palette: [Rgba; 6],
    /// 按色板槽位记录简易颜色图层显隐状态（`true` 表示隐藏该颜色的全部标注，不删除）。
    pub hidden_colors: [bool; 6],
    pub color: Rgba,
    pub thickness: f32,
    pub shape_kind: ShapeKind,
    pub shape_filled: bool,
    pub shape_corner_radius: u32,
    pub line_style: LineStyle,
    pub arrow_style: ArrowStyle,
    pub text_size: u32,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_outline: bool,
    pub watermark_text: String,
    pub watermark_color: Rgba,
    pub watermark_size: u32,
    pub watermark_opacity: u8,
    pub watermark_angle: i32,
    pub watermark_spacing: u32,
    pub step_format: StepFormat,
    pub step_size: u32,
    pub next_step: u32,
    pub mosaic_mode: StrokeMode,
    pub mosaic_effect: MosaicEffect,
    pub mosaic_strength: u32,
    pub mosaic_brush_size: u32,
    pub eraser_mode: StrokeMode,
    pub eraser_size: u32,
    pub(crate) last_drawn_index: Option<usize>,
}

impl Default for AnnotationCanvas {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            redo_stack: Vec::new(),
            active_tool: None,
            draft: None,
            polyline_draft: None,
            editing_text: None,
            editing_watermark: false,
            eraser_rect: None,
            palette: COLOR_PALETTE,
            hidden_colors: [false; 6],
            color: DEFAULT_COLOR,
            thickness: 6.0,
            shape_kind: ShapeKind::Line,
            shape_filled: false,
            shape_corner_radius: 0,
            line_style: LineStyle::Solid,
            arrow_style: ArrowStyle::OpenSingle,
            text_size: 50,
            text_bold: true,
            text_italic: false,
            text_outline: true,
            watermark_text: default_watermark_text().into(),
            watermark_color: DEFAULT_WATERMARK_COLOR,
            watermark_size: 24,
            watermark_opacity: 28,
            watermark_angle: -30,
            watermark_spacing: 90,
            step_format: StepFormat::Arabic,
            step_size: 36,
            next_step: 1,
            mosaic_mode: StrokeMode::Rect,
            mosaic_effect: MosaicEffect::Pixelate,
            mosaic_strength: 14,
            mosaic_brush_size: 24,
            eraser_mode: StrokeMode::Brush,
            eraser_size: 16,
            last_drawn_index: None,
        }
    }
}

impl AnnotationCanvas {
    pub fn toggle_tool(&mut self, tool: ToolKind) {
        self.commit_text();
        self.commit_polyline();
        self.draft = None;
        self.eraser_rect = None;
        self.last_drawn_index = None;
        if self.active_tool == Some(tool) {
            self.active_tool = None;
        } else {
            self.active_tool = Some(tool);
            if tool == ToolKind::Watermark {
                self.ensure_watermark();
            }
        }
    }

    /// 显式切换并激活指定标注工具（不会在已激活时关闭，供工具栏下拉菜单使用）。
    pub fn select_tool(&mut self, tool: ToolKind) {
        if self.active_tool == Some(tool) {
            if tool == ToolKind::Watermark {
                self.ensure_watermark();
            }
            return;
        }
        self.commit_text();
        self.commit_polyline();
        self.draft = None;
        self.eraser_rect = None;
        self.last_drawn_index = None;
        self.active_tool = Some(tool);
        if tool == ToolKind::Watermark {
            self.ensure_watermark();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.items.is_empty() || self.polyline_draft.is_some()
    }

    pub fn undo(&mut self) -> bool {
        if self.pop_polyline_vertex() {
            return true;
        }
        self.commit_text();
        self.draft = None;
        self.last_drawn_index = None;
        let Some(item) = self.items.pop() else {
            return false;
        };
        if matches!(item, Annotation::Step { .. }) {
            self.next_step = self.next_step.saturating_sub(1).max(1);
        }
        self.redo_stack.push(item);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.last_drawn_index = None;
        let Some(item) = self.redo_stack.pop() else {
            return false;
        };
        if matches!(item, Annotation::Step { .. }) {
            self.next_step += 1;
        }
        self.items.push(item);
        true
    }

    pub fn clear_annotations(&mut self) {
        self.editing_text = None;
        self.editing_watermark = false;
        self.draft = None;
        self.polyline_draft = None;
        self.eraser_rect = None;
        self.items.clear();
        self.redo_stack.clear();
        self.last_drawn_index = None;
        self.next_step = 1;
    }

    pub fn clear(&mut self) {
        self.clear_annotations();
        self.active_tool = None;
    }
}

#[cfg(test)]
mod tests;
