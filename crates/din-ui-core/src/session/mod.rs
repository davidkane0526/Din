//! 截图会话交互状态机模块（与 Win32 窗口完全解耦）。
//!
//! 职责划分：
//! - mod.rs：在全局物理像素坐标系下维护选区框选、窗口/UI 元素吸附层级、拖拽状态机、
//!   标注样式持久化恢复/导出以及键盘与滚轮快捷键响应；
//! - [layout]：负责 DPI 自适应的主工具栏、PixPin 风格下拉菜单、各工具专属二级样式条与
//!   悬浮滑块/下拉弹层的动态布局、命中检测及点击触发。

mod color_picker;
mod confirm;
mod drag;
mod hit;
mod keep;
mod keyboard;
mod layout;
mod prefs;
mod press;
mod qr;
mod size_editor;
mod smart;
mod snap;
pub(crate) mod trace;
mod types;
mod wheel;

pub use self::types::{
    ArrowHit, CaptureOutcome, ColorFormat, DragMode, HitTarget, PolylineHit, PopupLayout,
    QrMenuLayout, ResizeHandle, ShapeHit, ShapeMenuLayout, SizeEditorClickResult, SliderTarget,
    StyleAction, StyleBarLayout, StyleItem, StylePopover, StyleWidget, ToolbarAction,
    ToolbarButton, ToolbarLayout, ToolbarMenu, ToolbarMenuLayout,
};
use crate::canvas::{AnnotationCanvas, ToolKind};
use crate::color_picker::ColorPickerState;
use crate::size_editor::SizeEditorState;
use din_core::SnapWindow;
use din_core::{trf, CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};
pub use keep::Keep;
pub use keyboard::KeyAction;
pub use layout::compute_region_pill_local_rect;
pub use smart::{SmartJob, SmartResult};

/// 截图交互纯状态机（与 Win32 窗口解耦），统一在全局物理像素坐标系下处理框选、吸附与矢量标注。
pub struct CaptureSession {
    pub snapshot: CapturedFrame,
    pub monitors: Vec<MonitorInfo>,
    pub snap_windows: Vec<SnapWindow>,
    pub snap_window_only: bool,
    pub show_guide_enabled: bool,
    pub show_ruler: bool,
    /// 一键框选直拷模式（默认 F4 触发）：框选/点选完区域立即复制到剪贴板并关闭，不弹出任何工具栏。
    pub quick_copy_mode: bool,
    pub last_selection: Option<PhysicalRect>,
    snap_probe: snap::ProbeChain,
    snap_pick: Option<snap::SnapPick>,
    pub hovered_snap: Option<PhysicalRect>,
    pub cursor: PhysicalPoint,
    pub selection: Option<PhysicalRect>,
    pub pin_image_bounds: Option<PhysicalRect>,
    pub drag: DragMode,
    pub color_format: ColorFormat,
    pub arrow_group_tool: ToolKind,
    pub text_group_tool: ToolKind,
    pub toolbar_menu: ToolbarMenu,
    pub hovered_action: Option<ToolbarAction>,
    pub hovered_style: Option<StyleWidget>,
    pub style_popover: StylePopover,
    pub color_picker: Option<ColorPickerState>,
    pub size_editor: Option<SizeEditorState>,
    pub hovered_size_badge: bool,
    pub qr_results: Vec<din_core::QrDetection>,
    pub qr_index: usize,
    pub qr_copied: bool,
    pub shift_down: bool,
    polyline_drag_origin: Vec<PhysicalPoint>,
    polyline_drag_controls: Vec<Option<PhysicalPoint>>,
    pub canvas: AnnotationCanvas,
    smart: smart::SmartState,
}

impl CaptureSession {
    /// 矩形中心所在显示器的缩放，找不到时用第一台。
    pub fn scale_for_rect(&self, rect: PhysicalRect) -> f32 {
        let center = PhysicalPoint::new(
            rect.x + rect.width as i32 / 2,
            rect.y + rect.height as i32 / 2,
        );
        self.monitors
            .iter()
            .find(|m| m.bounds.contains(center))
            .or_else(|| self.monitors.first())
            .map(|m| m.scale_factor().clamp(1.0, 3.0))
            .unwrap_or(1.0)
    }

    pub fn new(
        snapshot: CapturedFrame,
        monitors: Vec<MonitorInfo>,
        snap_windows: Vec<SnapWindow>,
        cursor: PhysicalPoint,
    ) -> Self {
        let mut session = Self {
            snapshot,
            monitors,
            snap_windows,
            snap_window_only: false,
            show_guide_enabled: true,
            show_ruler: false,
            quick_copy_mode: false,
            last_selection: None,
            snap_probe: snap::ProbeChain::default(),
            snap_pick: None,
            hovered_snap: None,
            cursor,
            selection: None,
            pin_image_bounds: None,
            drag: DragMode::Idle,
            color_format: ColorFormat::Hex,
            arrow_group_tool: ToolKind::Arrow,
            text_group_tool: ToolKind::Text,
            toolbar_menu: ToolbarMenu::None,
            hovered_action: None,
            hovered_style: None,
            style_popover: StylePopover::None,
            color_picker: None,
            size_editor: None,
            hovered_size_badge: false,
            qr_results: Vec::new(),
            qr_index: 0,
            qr_copied: false,
            shift_down: false,
            polyline_drag_origin: Vec::new(),
            polyline_drag_controls: Vec::new(),
            canvas: AnnotationCanvas::default(),
            smart: smart::SmartState::default(),
        };
        session.hovered_snap = session.find_snap_rect(cursor);
        session
    }

    pub fn active_highlight(&self) -> Option<PhysicalRect> {
        self.selection.or(self.hovered_snap)
    }

    pub fn region_frame(&self) -> Option<(PhysicalRect, bool)> {
        self.selection
            .map(|rect| {
                let resizable = self.pin_image_bounds.is_none() && self.cut().is_none();
                (rect, resizable)
            })
            .or_else(|| self.hovered_snap.map(|rect| (rect, false)))
    }

    pub fn region_label(&self, rect: PhysicalRect) -> String {
        if let Some(hint) = self.smart_hint() {
            return hint;
        }
        let Some(image) = self.pin_image_bounds else {
            return format!("{} × {}", rect.width, rect.height);
        };
        let mut label = format!("{} × {}", image.width, image.height);
        if image.height > rect.height {
            label.push_str(&trf!(
                "  ·  滚轮上下  ·  {}%",
                "  ·  Wheel: up/down  ·  {}%",
                (rect.y - image.y) as i64 * 100 / (image.height - rect.height) as i64
            ));
        }
        if image.width > rect.width {
            label.push_str(&trf!(
                "  ·  Shift + 滚轮左右  ·  {}%",
                "  ·  Shift + wheel: left/right  ·  {}%",
                (rect.x - image.x) as i64 * 100 / (image.width - rect.width) as i64
            ));
        }
        label
    }

    pub fn render_annotations(&self, dst: &mut [u8], monitor: PhysicalRect, view: PhysicalRect) {
        self.canvas.render_onto(
            dst,
            monitor.width as usize,
            monitor.height as usize,
            PhysicalPoint::new(monitor.x, monitor.y),
            Some(view),
            self.pin_image_bounds
                .map(|image| PhysicalPoint::new(image.x, image.y)),
        );
    }

    pub fn show_shortcut_guide(&self) -> bool {
        self.show_guide_enabled
            && self.color_picker.is_none()
            && self.size_editor.is_none()
            && self.canvas.active_tool.is_none()
            && !self.canvas.is_editing_text()
    }

    pub fn desktop_bounds(&self) -> PhysicalRect {
        self.snapshot.bounds
    }

    pub fn show_magnifier(&self) -> bool {
        if self.is_color_picker_eyedropper() {
            return true;
        }
        if self.color_picker.is_some()
            || self.size_editor.is_some()
            || self.pin_image_bounds.is_some()
            // 选中物体后要看清形状准不准，放大镜会挡住它。
            || (self.selection.is_some() && self.cut().is_some())
        {
            return false;
        }
        !matches!(
            self.drag,
            DragMode::Moving { .. }
                | DragMode::Drawing { .. }
                | DragMode::MovingShape { .. }
                | DragMode::ResizingShape { .. }
                | DragMode::MovingMosaicRect { .. }
                | DragMode::ResizingMosaicRect { .. }
                | DragMode::MovingArrow { .. }
                | DragMode::MovingArrowEndpoint { .. }
                | DragMode::BendingArrow
                | DragMode::MovingPolylineVertex { .. }
                | DragMode::BendingPolylineSegment { .. }
                | DragMode::MovingPolyline { .. }
                | DragMode::MovingWatermark { .. }
                | DragMode::AdjustingCornerRadius
                | DragMode::Sliding(_)
                | DragMode::MovingColorPicker { .. }
                | DragMode::ColorPickerSv
                | DragMode::ColorPickerHue
                | DragMode::ColorPickerAlpha
        ) && self.hovered_action.is_none()
            && !self.hovered_size_badge
            && self.toolbar_menu == ToolbarMenu::None
            && self.canvas.active_tool.is_none()
    }

    fn monitor_for(&self, pt: PhysicalPoint) -> Option<&MonitorInfo> {
        self.monitors
            .iter()
            .find(|m| m.bounds.contains(pt))
            .or_else(|| self.monitors.first())
    }
}

#[cfg(test)]
mod keep_tests;
#[cfg(test)]
mod smart_tests;
#[cfg(test)]
mod tests;
