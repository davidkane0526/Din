//! 压暗底图与每个显示器的图层状态。

use crate::canvas::{
    ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, StrokeMode, ToolKind,
};
use crate::color_picker::{PickerColorFormat, PickerFocus, PickerHit};
use crate::session::{ColorFormat, Keep, StylePopover, StyleWidget, ToolbarAction, ToolbarMenu};
use crate::size_editor::{SizeEditorHit, SizeField};
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect, Rgba};

/// 预计算单块显示器的压暗底图，原始高亮像素直接从 `session.snapshot` 零拷贝读取，
/// 兼顾高刷屏拖拽纯 memcpy 流畅度与较低截屏峰值内存（省去一整份全屏原图副本）。
pub struct MonitorCache {
    pub veiled_bgra: Vec<u8>,
    pub src_x0: usize,
    pub src_y0: usize,
}

impl MonitorCache {
    pub fn build(snapshot: &CapturedFrame, monitor: &MonitorInfo) -> Self {
        let mb = monitor.bounds;
        let w = mb.width as usize;
        let h = mb.height as usize;
        let src_x0 = (mb.x - snapshot.bounds.x).max(0) as usize;
        let src_y0 = (mb.y - snapshot.bounds.y).max(0) as usize;
        let byte_len = w * h * 4;

        let mut veiled_bgra = vec![0u8; byte_len];
        let row_bytes = w * 4;
        let threads = if h >= 256 {
            std::thread::available_parallelism()
                .map(|n| n.get().min(4))
                .unwrap_or(1)
        } else {
            1
        };

        let dim_rows = |start_y: usize, dst_chunk: &mut [u8]| {
            let chunk_h = dst_chunk.len() / row_bytes;
            for local_y in 0..chunk_h {
                let y = start_y + local_y;
                let Some(src_row) = snapshot.row_bytes((src_y0 + y) as u32) else {
                    continue;
                };
                let src_slice = &src_row[src_x0 * 4..(src_x0 + w) * 4];
                let dst_range = local_y * row_bytes..(local_y + 1) * row_bytes;
                for (&[b, g, r, _], d) in src_slice
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(dst_chunk[dst_range].as_chunks_mut::<4>().0.iter_mut())
                {
                    *d = [
                        ((b as u32 * 138) >> 8) as u8,
                        ((g as u32 * 138) >> 8) as u8,
                        ((r as u32 * 138) >> 8) as u8,
                        255,
                    ];
                }
            }
        };

        if threads <= 1 {
            dim_rows(0, &mut veiled_bgra);
        } else {
            let rows_per_chunk = h.div_ceil(threads);
            let chunk_bytes = rows_per_chunk * row_bytes;
            std::thread::scope(|scope| {
                for (i, dst_chunk) in veiled_bgra.chunks_mut(chunk_bytes).enumerate() {
                    let start_y = i * rows_per_chunk;
                    scope.spawn(move || dim_rows(start_y, dst_chunk));
                }
            });
        }

        Self {
            veiled_bgra,
            src_x0,
            src_y0,
        }
    }
}

pub const LAYER_COUNT: usize = 10;
pub const LAYER_CANVAS: usize = 0;
pub const LAYER_REGION: usize = 1;
pub const LAYER_SHAPE_HANDLES: usize = 2;
pub const LAYER_TOOLBAR: usize = 3;
pub const LAYER_STYLE_BAR: usize = 4;
pub const LAYER_RULER: usize = 5;
pub const LAYER_GUIDE: usize = 6;
pub const LAYER_MAGNIFIER: usize = 7;
pub const LAYER_COLOR_PICKER: usize = 8;
pub const LAYER_SIZE_EDITOR: usize = 9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerKey {
    None,
    Canvas {
        selection_local: PhysicalRect,
        fingerprint: u64,
    },
    Region {
        rect: PhysicalRect,
        with_handles: bool,
        badge_highlighted: bool,
        show_pill: bool,
        label: String,
    },
    ShapeHandles {
        kind: ShapeKind,
        rect: PhysicalRect,
        corner_radius_bits: u32,
        dragging: bool,
        hovering_corner: bool,
    },
    MosaicRectHandles {
        rect: PhysicalRect,
    },
    ArrowHandles {
        start: PhysicalPoint,
        end: PhysicalPoint,
        control: Option<PhysicalPoint>,
        hovering_curve: bool,
    },
    PolylineHandles {
        points: Vec<PhysicalPoint>,
        controls: Vec<Option<PhysicalPoint>>,
        is_draft: bool,
        hovering_curve: Option<usize>,
    },
    Toolbar {
        bar_rect: PhysicalRect,
        active_tool: Option<ToolKind>,
        shape_kind: ShapeKind,
        arrow_group_tool: ToolKind,
        text_group_tool: ToolKind,
        toolbar_menu: ToolbarMenu,
        hovered_action: Option<ToolbarAction>,
        can_undo: bool,
        has_qr: bool,
        qr_text: String,
        qr_is_url: bool,
        qr_index: usize,
        qr_total: usize,
        qr_copied: bool,
    },
    StyleBar {
        bar_rect: PhysicalRect,
        tool: ToolKind,
        hovered_style: Option<StyleWidget>,
        popover: StylePopover,
        palette: [Rgba; 6],
        color: Rgba,
        thickness_bits: u32,
        shape_kind: ShapeKind,
        shape_filled: bool,
        shape_corner_radius: u32,
        line_style: LineStyle,
        arrow_style: ArrowStyle,
        text_size: u32,
        text_bold: bool,
        text_italic: bool,
        text_outline: bool,
        watermark_text: String,
        watermark_size: u32,
        watermark_opacity: u8,
        watermark_angle: i32,
        watermark_spacing: u32,
        editing_watermark: bool,
        step_format: StepFormat,
        step_size: u32,
        next_step: u32,
        mosaic_mode: StrokeMode,
        mosaic_effect: MosaicEffect,
        keep: Keep,
        mosaic_strength: u32,
        mosaic_brush_size: u32,
        eraser_mode: StrokeMode,
        eraser_size: u32,
        preset_hover_idx: Option<usize>,
        active_shape_max_r: u32,
    },
    Ruler {
        selection_local: Option<PhysicalRect>,
        cursor_local: Option<PhysicalPoint>,
    },
    Guide {
        panel_rect: PhysicalRect,
        snap_window_only: bool,
    },
    Magnifier {
        panel_rect: PhysicalRect,
        cursor: PhysicalPoint,
        color_format: ColorFormat,
    },
    ColorPicker {
        origin: PhysicalPoint,
        hue_bits: u32,
        sat_bits: u32,
        val_bits: u32,
        alpha: u8,
        format: PickerColorFormat,
        format_menu_open: bool,
        focus: PickerFocus,
        color_text: String,
        alpha_text: String,
        select_all_pending: bool,
        hovered: Option<PickerHit>,
    },
    SizeEditor {
        panel_rect: PhysicalRect,
        w_text: String,
        h_text: String,
        x_text: String,
        y_text: String,
        focus: SizeField,
        sel_anchor: usize,
        caret: usize,
        hovered: Option<SizeEditorHit>,
    },
}

/// 单块显示器的跨帧增量渲染状态：记录上一帧高光区域与各叠加层的外包矩形和内容指纹，
/// 仅恢复与重绘真正变化或被波及的区域，消除高分屏选区拖拽时的全屏拷贝与全屏 BitBlt 掉帧。
pub struct MonitorRenderState {
    pub initialized: bool,
    pub prev_highlight: Option<PhysicalRect>,
    /// 上一帧抠图的版本，见 [`crate::session::CaptureSession::cut_revision`]。
    pub prev_cut: u32,
    pub prev_keys: [LayerKey; LAYER_COUNT],
    pub prev_rects: [Vec<PhysicalRect>; LAYER_COUNT],
}

impl Default for MonitorRenderState {
    fn default() -> Self {
        Self {
            initialized: false,
            prev_highlight: None,
            prev_cut: 0,
            prev_keys: std::array::from_fn(|_| LayerKey::None),
            prev_rects: std::array::from_fn(|_| Vec::new()),
        }
    }
}
