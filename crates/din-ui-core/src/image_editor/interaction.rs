//! 图像编辑窗口的交互：按钮、拖动裁切与标注。需要系统配合的操作以 [`DeferredAction`] 交给宿主。

use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};

use super::render::{EditorControl, EditorLayout, RenderScope};
use super::state::{CropHandle, ImageEditorDoc, StripAxisMode, StripOrientation, StripSelection};
use crate::canvas::{MosaicEffect, ShapeKind, StrokeMode, ToolKind};

#[derive(Debug, Clone, Copy)]
pub enum DragAction {
    Idle,
    Panning {
        start_client: PhysicalPoint,
        orig_pan_x: f32,
        orig_pan_y: f32,
    },
    NewStrip {
        anchor_img: PhysicalPoint,
        anchor_client: PhysicalPoint,
        locked: Option<StripOrientation>,
        had_existing: bool,
    },
    AdjustStrip {
        handle: CropHandle,
        orig: StripSelection,
        anchor_img: PhysicalPoint,
    },
    NewCrop {
        anchor_img: PhysicalPoint,
    },
    AdjustCrop {
        handle: CropHandle,
        orig: PhysicalRect,
        anchor_img: PhysicalPoint,
    },
    Annotating {
        anchor_img: PhysicalPoint,
    },
}

pub enum DeferredAction {
    None,
    Close,
    Minimize,
    SetTopmost(bool),
    Pin(CapturedFrame),
    Save(CapturedFrame),
    Copy(CapturedFrame),
}

/// 编辑窗口的全部交互状态，不含窗口句柄与绘图缓冲。
pub struct EditorModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub topmost: bool,
    pub doc: ImageEditorDoc,
    pub layout: EditorLayout,
    pub hovered: Option<EditorControl>,
    pub hovered_handle: Option<CropHandle>,
    pub drag: DragAction,
}

impl EditorModel {
    pub fn new(frame: CapturedFrame, scale: f32, width: i32, height: i32) -> Self {
        let mut doc = ImageEditorDoc::new(frame);
        let layout = EditorLayout::compute(width, height, scale, &doc);
        doc.viewport
            .fit_to_canvas(doc.width(), doc.height(), layout.canvas_rect, scale);
        let layout = EditorLayout::compute(width, height, scale, &doc);
        Self {
            scale,
            width,
            height,
            topmost: true,
            doc,
            layout,
            hovered: None,
            hovered_handle: None,
            drag: DragAction::Idle,
        }
    }

    pub fn relayout(&mut self) {
        self.layout = EditorLayout::compute(self.width, self.height, self.scale, &self.doc);
    }

    pub fn sync_cut_confirm_button(&mut self) {
        self.layout.sync_cut_confirm_button(&self.doc);
    }

    pub fn fit_to_canvas(&mut self) {
        let w = self.doc.width();
        let h = self.doc.height();
        let canvas_rc = self.layout.canvas_rect;
        let scale = self.scale;
        self.doc.viewport.fit_to_canvas(w, h, canvas_rc, scale);
    }

    pub fn handle_control_click(&mut self, ctrl: EditorControl) -> DeferredAction {
        match ctrl {
            EditorControl::ToggleTopmost => {
                self.topmost = !self.topmost;
                DeferredAction::SetTopmost(self.topmost)
            }
            EditorControl::Minimize => DeferredAction::Minimize,
            EditorControl::Close => DeferredAction::Close,
            EditorControl::ZoomReset => {
                if (self.doc.viewport.zoom - 1.0).abs() < 0.02 {
                    self.fit_to_canvas();
                } else {
                    self.doc.viewport.reset_actual_size();
                }
                self.relayout();
                DeferredAction::None
            }
            EditorControl::Tool(tool) => {
                self.doc.toggle_tool(tool);
                self.relayout();
                DeferredAction::None
            }
            EditorControl::Undo => {
                if self.doc.undo() {
                    self.relayout();
                }
                DeferredAction::None
            }
            EditorControl::Redo => {
                if self.doc.redo() {
                    self.relayout();
                }
                DeferredAction::None
            }
            EditorControl::ConfirmCut => {
                if self.doc.apply_pending_cut() {
                    self.relayout();
                }
                DeferredAction::None
            }
            EditorControl::Pin => DeferredAction::Pin(self.doc.export_frame()),
            EditorControl::Save => DeferredAction::Save(self.doc.export_frame()),
            EditorControl::Copy => DeferredAction::Copy(self.doc.export_frame()),
            EditorControl::StyleColor(idx) => {
                if let Some(&c) = self.doc.canvas.palette.get(idx) {
                    self.doc.canvas.set_color(c);
                }
                DeferredAction::None
            }
            EditorControl::StyleShapeRect => {
                self.doc.canvas.set_shape_kind(ShapeKind::Rect);
                DeferredAction::None
            }
            EditorControl::StyleShapeEllipse => {
                self.doc.canvas.set_shape_kind(ShapeKind::Ellipse);
                DeferredAction::None
            }
            EditorControl::StyleShapeFilled => {
                self.doc.canvas.toggle_shape_filled();
                DeferredAction::None
            }
            EditorControl::StyleMosaicRect => {
                self.doc.canvas.mosaic_mode = StrokeMode::Rect;
                DeferredAction::None
            }
            EditorControl::StyleMosaicBrush => {
                self.doc.canvas.mosaic_mode = StrokeMode::Brush;
                DeferredAction::None
            }
            EditorControl::StyleMosaicPixelate => {
                self.doc.canvas.set_mosaic_effect(MosaicEffect::Pixelate);
                DeferredAction::None
            }
            EditorControl::StyleMosaicBlur => {
                self.doc.canvas.set_mosaic_effect(MosaicEffect::Blur);
                DeferredAction::None
            }
            EditorControl::StyleTextBold => {
                self.doc.canvas.toggle_text_bold();
                DeferredAction::None
            }
            EditorControl::StyleSizeMinus => {
                self.doc.canvas.adjust_thickness(-1);
                DeferredAction::None
            }
            EditorControl::StyleSizePlus => {
                self.doc.canvas.adjust_thickness(1);
                DeferredAction::None
            }
            EditorControl::StyleStripAuto => {
                self.doc.set_strip_axis(StripAxisMode::Auto);
                self.relayout();
                DeferredAction::None
            }
            EditorControl::StyleStripRow => {
                self.doc.set_strip_axis(StripAxisMode::Row);
                self.relayout();
                DeferredAction::None
            }
            EditorControl::StyleStripColumn => {
                self.doc.set_strip_axis(StripAxisMode::Column);
                self.relayout();
                DeferredAction::None
            }
        }
    }

    pub fn update_drag(&mut self, pt: PhysicalPoint, shift: bool) -> bool {
        let canvas_rc = self.layout.canvas_rect;
        let img_w = self.doc.width() as i32;
        let img_h = self.doc.height() as i32;

        match self.drag {
            DragAction::Idle => false,
            DragAction::Panning {
                start_client,
                orig_pan_x,
                orig_pan_y,
            } => {
                let prev_x = self.doc.viewport.pan_x;
                let prev_y = self.doc.viewport.pan_y;
                self.doc.viewport.pan_x = orig_pan_x + (pt.x - start_client.x) as f32;
                self.doc.viewport.pan_y = orig_pan_y + (pt.y - start_client.y) as f32;
                let (iw, ih) = (self.doc.width(), self.doc.height());
                self.doc.viewport.clamp_pan(canvas_rc, iw, ih);
                if (self.doc.viewport.pan_x - prev_x).abs() < 1e-4
                    && (self.doc.viewport.pan_y - prev_y).abs() < 1e-4
                {
                    return false;
                }
                if self.doc.strip.is_some() || self.doc.crop_rect.is_some() {
                    self.layout.sync_cut_confirm_button(&self.doc);
                }
                true
            }
            DragAction::NewStrip {
                anchor_img,
                anchor_client,
                mut locked,
                had_existing,
            } => {
                let dx = (pt.x - anchor_client.x).abs();
                let dy = (pt.y - anchor_client.y).abs();
                if locked.is_none() && (dx >= 6 || dy >= 6) {
                    locked = Some(match self.doc.strip_axis {
                        StripAxisMode::Row => StripOrientation::Horizontal,
                        StripAxisMode::Column => StripOrientation::Vertical,
                        StripAxisMode::Auto => {
                            if dx >= dy {
                                StripOrientation::Vertical
                            } else {
                                StripOrientation::Horizontal
                            }
                        }
                    });
                    self.drag = DragAction::NewStrip {
                        anchor_img,
                        anchor_client,
                        locked,
                        had_existing,
                    };
                }
                if let Some(orientation) = locked {
                    let cur = self.doc.viewport.client_to_image_clamped(
                        pt,
                        canvas_rc,
                        self.doc.width(),
                        self.doc.height(),
                    );
                    let (start, end) = match orientation {
                        StripOrientation::Vertical => (anchor_img.x, cur.x),
                        StripOrientation::Horizontal => (anchor_img.y, cur.y),
                    };
                    let next = Some(StripSelection {
                        orientation,
                        start,
                        end,
                    });
                    if self.doc.strip == next {
                        return false;
                    }
                    self.doc.strip = next;
                    self.layout.sync_cut_confirm_button(&self.doc);
                    return true;
                }
                false
            }
            DragAction::AdjustStrip {
                handle,
                orig,
                anchor_img,
            } => {
                let cur = self.doc.viewport.client_to_image_clamped(
                    pt,
                    canvas_rc,
                    self.doc.width(),
                    self.doc.height(),
                );
                let (orig_a, orig_b) = orig.normalized();
                let limit = match orig.orientation {
                    StripOrientation::Vertical => img_w,
                    StripOrientation::Horizontal => img_h,
                };
                let delta = match orig.orientation {
                    StripOrientation::Vertical => cur.x - anchor_img.x,
                    StripOrientation::Horizontal => cur.y - anchor_img.y,
                };
                let (next_a, next_b) = match handle {
                    CropHandle::StripStart => ((orig_a + delta).clamp(0, orig_b - 4), orig_b),
                    CropHandle::StripEnd => (orig_a, (orig_b + delta).clamp(orig_a + 4, limit)),
                    CropHandle::StripMove => {
                        let span = orig_b - orig_a;
                        let a = (orig_a + delta).clamp(0, (limit - span).max(0));
                        (a, a + span)
                    }
                    _ => (orig_a, orig_b),
                };
                let next = Some(StripSelection {
                    orientation: orig.orientation,
                    start: next_a,
                    end: next_b,
                });
                if self.doc.strip == next {
                    return false;
                }
                self.doc.strip = next;
                self.layout.sync_cut_confirm_button(&self.doc);
                true
            }
            DragAction::NewCrop { anchor_img } => {
                let cur = self.doc.viewport.client_to_image_clamped(
                    pt,
                    canvas_rc,
                    self.doc.width(),
                    self.doc.height(),
                );
                let next = Some(PhysicalRect::from_points(anchor_img, cur));
                if self.doc.crop_rect == next {
                    return false;
                }
                self.doc.crop_rect = next;
                self.layout.sync_cut_confirm_button(&self.doc);
                true
            }
            DragAction::AdjustCrop {
                handle,
                orig,
                anchor_img,
            } => {
                let cur = self.doc.viewport.client_to_image_clamped(
                    pt,
                    canvas_rc,
                    self.doc.width(),
                    self.doc.height(),
                );
                let dx = cur.x - anchor_img.x;
                let dy = cur.y - anchor_img.y;
                let min_sz = 12;
                let mut l = orig.x;
                let mut t = orig.y;
                let mut r = orig.right();
                let mut b = orig.bottom();
                match handle {
                    CropHandle::Move => {
                        let w = orig.width as i32;
                        let h = orig.height as i32;
                        l = (orig.x + dx).clamp(0, (img_w - w).max(0));
                        t = (orig.y + dy).clamp(0, (img_h - h).max(0));
                        r = l + w;
                        b = t + h;
                    }
                    CropHandle::Left => l = (orig.x + dx).clamp(0, r - min_sz),
                    CropHandle::Right => r = (orig.right() + dx).clamp(l + min_sz, img_w),
                    CropHandle::Top => t = (orig.y + dy).clamp(0, b - min_sz),
                    CropHandle::Bottom => b = (orig.bottom() + dy).clamp(t + min_sz, img_h),
                    CropHandle::TopLeft => {
                        l = (orig.x + dx).clamp(0, r - min_sz);
                        t = (orig.y + dy).clamp(0, b - min_sz);
                    }
                    CropHandle::TopRight => {
                        r = (orig.right() + dx).clamp(l + min_sz, img_w);
                        t = (orig.y + dy).clamp(0, b - min_sz);
                    }
                    CropHandle::BottomRight => {
                        r = (orig.right() + dx).clamp(l + min_sz, img_w);
                        b = (orig.bottom() + dy).clamp(t + min_sz, img_h);
                    }
                    CropHandle::BottomLeft => {
                        l = (orig.x + dx).clamp(0, r - min_sz);
                        b = (orig.bottom() + dy).clamp(t + min_sz, img_h);
                    }
                    _ => {}
                }
                let next = Some(PhysicalRect::new(
                    l,
                    t,
                    (r - l).max(min_sz) as u32,
                    (b - t).max(min_sz) as u32,
                ));
                if self.doc.crop_rect == next {
                    return false;
                }
                self.doc.crop_rect = next;
                self.layout.sync_cut_confirm_button(&self.doc);
                true
            }
            DragAction::Annotating { anchor_img } => {
                let mut cur = self.doc.viewport.client_to_image_clamped(
                    pt,
                    canvas_rc,
                    self.doc.width(),
                    self.doc.height(),
                );
                if shift && self.doc.canvas.active_tool == Some(ToolKind::Arrow) {
                    cur = crate::canvas::snap_45_degrees(anchor_img, cur);
                }
                self.doc.canvas.update_draw(anchor_img, cur);
                true
            }
        }
    }

    pub fn finish_drag(&mut self) -> Option<RenderScope> {
        let scope = match self.drag {
            DragAction::Idle => None,
            DragAction::Panning { .. } => None,
            DragAction::Annotating { .. } => {
                self.doc.canvas.finish_draw();
                // 标注落笔后底部「撤销/重做」图标可用态可能变化，刷新整窗状态栏。
                Some(RenderScope::Full)
            }
            DragAction::NewStrip {
                anchor_img,
                had_existing,
                ..
            } => {
                if !self
                    .doc
                    .strip
                    .is_some_and(|s| s.is_valid(self.doc.width(), self.doc.height()))
                {
                    self.doc.strip = None;
                    // 若原先无选区且用户直接单击画布，在点击处立即落下一个可拖拽调节的裁切行/列
                    if !had_existing {
                        self.doc.select_default_strip_at(anchor_img);
                    }
                }
                self.layout.sync_cut_confirm_button(&self.doc);
                Some(RenderScope::CanvasOnly)
            }
            DragAction::NewCrop { .. } => {
                if !self
                    .doc
                    .crop_rect
                    .is_some_and(|r| r.width >= 8 && r.height >= 8)
                {
                    self.doc.crop_rect = None;
                }
                self.layout.sync_cut_confirm_button(&self.doc);
                Some(RenderScope::CanvasOnly)
            }
            DragAction::AdjustStrip { .. } | DragAction::AdjustCrop { .. } => None,
        };
        self.drag = DragAction::Idle;
        scope
    }
}
