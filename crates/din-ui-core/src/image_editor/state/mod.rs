//! 图像编辑器纯状态机、视口缩放平移变换、条带裁切与框选裁剪像素算法。
//!
//! 刻意与 Win32 窗口消息和软件光栅化彻底解耦，确保坐标映射、裁切拼接与跨标注撤销栈均可独立单元测试。

mod cut;
mod viewport;

pub use self::cut::{
    crop_frame, excise_strip, CropHandle, StripAxisMode, StripOrientation, StripSelection,
};
pub use self::viewport::{ViewportTransform, MAX_ZOOM, MIN_ZOOM};
use crate::canvas::{Annotation, AnnotationCanvas, ToolKind};
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};

const MAX_IMAGE_UNDO: usize = 12;

/// 编辑器工具集合（未选中任何工具时默认处于鼠标拖拽平移 + 滚轮缩放模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTool {
    /// 条带裁切：拖拽或单击删减纵向整列 / 横向整行并无缝拼接。
    StripCut,
    /// 框选裁剪：拖拽矩形保留框内图像并支持 8 向控点微调。
    RectCrop,
    /// 矢量标注工具（复用 `AnnotationCanvas`）。
    Annotate(ToolKind),
}

struct ImageSnapshot {
    frame: CapturedFrame,
    items: Vec<Annotation>,
    next_step: u32,
}

/// 图像编辑器核心文档状态（像素缓冲 + 矢量标注 + 裁切选区 + 统一撤销/重做栈）。
pub struct ImageEditorDoc {
    pub frame: CapturedFrame,
    pub orig_origin: PhysicalPoint,
    pub frame_epoch: u64,
    /// 当前选中的工具；`None` 表示未选中任何工具（直接鼠标左键拖拽平移 + 滚轮缩放）。
    pub active_tool: Option<EditorTool>,
    pub strip_axis: StripAxisMode,
    pub viewport: ViewportTransform,
    pub canvas: AnnotationCanvas,
    pub strip: Option<StripSelection>,
    pub crop_rect: Option<PhysicalRect>,
    image_undo: Vec<ImageSnapshot>,
    image_redo: Vec<ImageSnapshot>,
}

impl ImageEditorDoc {
    pub fn new(mut frame: CapturedFrame) -> Self {
        let orig_origin = PhysicalPoint::new(frame.bounds.x, frame.bounds.y);
        frame.bounds.x = 0;
        frame.bounds.y = 0;
        Self {
            frame,
            orig_origin,
            frame_epoch: 1,
            // 打开后默认不选中任何工具，直接左键拖拽平移 + 滚轮缩放。
            active_tool: None,
            strip_axis: StripAxisMode::Auto,
            viewport: ViewportTransform::default(),
            canvas: AnnotationCanvas::default(),
            strip: None,
            crop_rect: None,
            image_undo: Vec::new(),
            image_redo: Vec::new(),
        }
    }

    pub fn width(&self) -> u32 {
        self.frame.width()
    }

    pub fn height(&self) -> u32 {
        self.frame.height()
    }

    /// 选中指定工具进入对应裁剪/标注模式；若传入 `None` 则取消选中并回到拖动模式。
    pub fn select_tool(&mut self, tool: Option<EditorTool>) {
        self.canvas.commit_text();
        self.canvas.commit_polyline();
        self.active_tool = tool;
        match tool {
            None => {
                self.canvas.active_tool = None;
                self.strip = None;
                self.crop_rect = None;
            }
            Some(EditorTool::StripCut) => {
                self.canvas.active_tool = None;
                self.crop_rect = None;
            }
            Some(EditorTool::RectCrop) => {
                self.canvas.active_tool = None;
                self.strip = None;
            }
            Some(EditorTool::Annotate(kind)) => {
                self.strip = None;
                self.crop_rect = None;
                self.canvas.select_tool(kind);
            }
        }
    }

    /// 点击工具栏图标：若该工具已选中则取消选中回到拖动模式，否则切换为该工具。
    pub fn toggle_tool(&mut self, tool: EditorTool) {
        if self.active_tool == Some(tool) {
            self.select_tool(None);
        } else {
            self.select_tool(Some(tool));
        }
    }

    pub fn can_undo(&self) -> bool {
        self.canvas.can_undo() || !self.image_undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.canvas.redo_stack.is_empty() || !self.image_redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if self.canvas.undo() {
            return true;
        }
        let Some(prev) = self.image_undo.pop() else {
            return false;
        };
        self.canvas.commit_text();
        self.canvas.commit_polyline();
        let current = ImageSnapshot {
            frame: self.frame.clone(),
            items: self.canvas.items.clone(),
            next_step: self.canvas.next_step,
        };
        self.image_redo.push(current);

        self.frame = prev.frame;
        self.canvas.clear_annotations();
        self.canvas.items = prev.items;
        self.canvas.next_step = prev.next_step;
        self.strip = None;
        self.crop_rect = None;
        self.frame_epoch = self.frame_epoch.wrapping_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.canvas.redo() {
            return true;
        }
        let Some(next) = self.image_redo.pop() else {
            return false;
        };
        self.canvas.commit_text();
        self.canvas.commit_polyline();
        let current = ImageSnapshot {
            frame: self.frame.clone(),
            items: self.canvas.items.clone(),
            next_step: self.canvas.next_step,
        };
        self.image_undo.push(current);

        self.frame = next.frame;
        self.canvas.clear_annotations();
        self.canvas.items = next.items;
        self.canvas.next_step = next.next_step;
        self.strip = None;
        self.crop_rect = None;
        self.frame_epoch = self.frame_epoch.wrapping_add(1);
        true
    }

    /// 导出包含全部矢量标注的原始分辨率图像帧。
    pub fn export_frame(&mut self) -> CapturedFrame {
        let mut out = self.frame.clone();
        out.bounds.x = 0;
        out.bounds.y = 0;
        self.canvas.composite_onto_frame(&mut out);
        out.bounds.x = self.orig_origin.x;
        out.bounds.y = self.orig_origin.y;
        out
    }
}

#[cfg(test)]
mod tests;
