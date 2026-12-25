//! 会话里的命中目标、拖动状态与工具栏条目。

use super::Keep;
use crate::canvas::{ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, ToolKind};
use din_core::{tr, PhysicalPoint, PhysicalRect};

pub const HANDLE_HIT_RADIUS: i32 = 8;
pub const MIN_SELECTION_PX: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorFormat {
    Hex,
    Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    pub fn position_on(&self, r: PhysicalRect) -> PhysicalPoint {
        let mid_x = r.x + (r.width as i32) / 2;
        let mid_y = r.y + (r.height as i32) / 2;
        match self {
            Self::TopLeft => PhysicalPoint::new(r.x, r.y),
            Self::Top => PhysicalPoint::new(mid_x, r.y),
            Self::TopRight => PhysicalPoint::new(r.right(), r.y),
            Self::Right => PhysicalPoint::new(r.right(), mid_y),
            Self::BottomRight => PhysicalPoint::new(r.right(), r.bottom()),
            Self::Bottom => PhysicalPoint::new(mid_x, r.bottom()),
            Self::BottomLeft => PhysicalPoint::new(r.x, r.bottom()),
            Self::Left => PhysicalPoint::new(r.x, mid_y),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Outside,
    Inside,
    Handle(ResizeHandle),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderTarget {
    MainSize,
    CornerRadius,
    MosaicStrength,
    WatermarkOpacity,
    WatermarkSpacing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeHit {
    CornerRadius,
    Handle(ResizeHandle),
    Inside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowHit {
    Start,
    End,
    CurveControl,
    Shaft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolylineHit {
    Vertex(usize),
    CurveControl(usize),
    Segment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    Idle,
    Creating {
        anchor: PhysicalPoint,
        snap_candidate: Option<PhysicalRect>,
    },
    Moving {
        origin: PhysicalRect,
        grab: PhysicalPoint,
    },
    Resizing {
        handle: ResizeHandle,
        origin: PhysicalRect,
    },
    Drawing {
        anchor: PhysicalPoint,
    },
    MovingShape {
        origin: PhysicalRect,
        grab: PhysicalPoint,
    },
    ResizingShape {
        handle: ResizeHandle,
        origin: PhysicalRect,
    },
    MovingMosaicRect {
        origin: PhysicalRect,
        grab: PhysicalPoint,
    },
    ResizingMosaicRect {
        handle: ResizeHandle,
        origin: PhysicalRect,
    },
    MovingArrow {
        origin_start: PhysicalPoint,
        origin_end: PhysicalPoint,
        origin_control: Option<PhysicalPoint>,
        grab: PhysicalPoint,
    },
    MovingArrowEndpoint {
        is_end: bool,
        origin_start: PhysicalPoint,
        origin_end: PhysicalPoint,
        origin_control: Option<PhysicalPoint>,
    },
    BendingArrow,
    MovingPolylineVertex {
        index: usize,
        /// 按下时折线是否首尾相接；相接的话两端一起动。
        closed: bool,
    },
    BendingPolylineSegment {
        seg_index: usize,
    },
    MovingPolyline {
        grab: PhysicalPoint,
    },
    MovingWatermark {
        origin_offset: (i32, i32),
        grab: PhysicalPoint,
    },
    AdjustingCornerRadius,
    Sliding(SliderTarget),
    MovingColorPicker {
        origin: PhysicalPoint,
        grab: PhysicalPoint,
    },
    ColorPickerSv,
    ColorPickerHue,
    ColorPickerAlpha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarMenu {
    None,
    ShapeGroup,
    ArrowGroup,
    TextGroup,
    Qr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    Tool(ToolKind),
    ToggleArrowMenu,
    ToggleTextMenu,
    SelectShapeKind(ShapeKind),
    SelectArrowGroupTool(ToolKind),
    SelectTextGroupTool(ToolKind),
    Undo,
    LongScreenshot,
    RecordScreen,
    Translate,
    QrCode,
    QrCopy,
    QrOpenUrl,
    QrPrev,
    QrNext,
    Pin,
    Save,
    Copy,
    Cancel,
}

impl ToolbarAction {
    pub const ALL: [Self; 15] = [
        Self::Tool(ToolKind::Shape),
        Self::Tool(ToolKind::Pen),
        Self::Tool(ToolKind::Arrow),
        Self::Tool(ToolKind::Text),
        Self::Tool(ToolKind::Step),
        Self::Tool(ToolKind::Mosaic),
        Self::Tool(ToolKind::Eraser),
        Self::Undo,
        Self::LongScreenshot,
        Self::RecordScreen,
        Self::Translate,
        Self::Pin,
        Self::Save,
        Self::Cancel,
        Self::Copy,
    ];

    pub fn tooltip_parts(&self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Tool(ToolKind::Shape) => (tr!("形状", "Shape"), &[]),
            Self::Tool(ToolKind::Pen) => (tr!("画笔", "Pen"), &[]),
            Self::Tool(ToolKind::Arrow) => (tr!("箭头", "Arrow"), &["Shift", "3"]),
            Self::Tool(ToolKind::Polyline) => (tr!("折线", "Polyline"), &["Shift", "2"]),
            Self::Tool(ToolKind::Trace) => (tr!("描边", "Outline an object"), &["Shift", "4"]),
            Self::Tool(ToolKind::Text) => (tr!("文本", "Text"), &["Shift", "8"]),
            Self::Tool(ToolKind::Watermark) => (tr!("水印", "Watermark"), &["Shift", "-"]),
            Self::Tool(ToolKind::Step) => (tr!("序列号", "Step number"), &[]),
            Self::Tool(ToolKind::Mosaic) => (tr!("马赛克", "Mosaic"), &[]),
            Self::Tool(ToolKind::Eraser) => (tr!("橡皮擦", "Eraser"), &[]),
            Self::ToggleArrowMenu => (
                tr!("切换箭头 / 折线 / 描边", "Arrow / polyline / outline"),
                &[],
            ),
            Self::ToggleTextMenu => (tr!("切换文本 / 水印", "Text / watermark"), &[]),
            Self::SelectShapeKind(_)
            | Self::SelectArrowGroupTool(_)
            | Self::SelectTextGroupTool(_) => ("", &[]),
            Self::Undo => (tr!("撤销", "Undo"), &["Ctrl", "Z"]),
            Self::LongScreenshot => (tr!("长截图", "Scrolling capture"), &["L"]),
            Self::RecordScreen => (tr!("录屏", "Record screen"), &["G"]),
            Self::Translate => (tr!("翻译", "Translate"), &["T"]),
            Self::QrCode => (tr!("识别到二维码", "QR code found"), &[]),
            Self::QrCopy | Self::QrOpenUrl | Self::QrPrev | Self::QrNext => ("", &[]),
            Self::Pin => (tr!("贴图", "Pin"), &["F2"]),
            Self::Save => (tr!("保存", "Save"), &["Ctrl", "S"]),
            Self::Cancel => (tr!("取消", "Cancel"), &["Esc"]),
            Self::Copy => (tr!("复制", "Copy"), &["Enter"]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarButton {
    pub action: ToolbarAction,
    pub rect: PhysicalRect,
}

pub struct ToolbarLayout {
    pub bar_rect: PhysicalRect,
    pub buttons: [ToolbarButton; 15],
    pub qr_button: Option<PhysicalRect>,
    pub arrow_chevron_rect: PhysicalRect,
    pub text_chevron_rect: PhysicalRect,
    pub dividers: [i32; 2],
}

pub struct ToolbarMenuLayout {
    pub kind: ToolbarMenu,
    pub rect: PhysicalRect,
    pub items: Vec<(ToolKind, &'static str, &'static str, PhysicalRect)>,
}

pub struct ShapeMenuLayout {
    pub rect: PhysicalRect,
    pub items: [(ShapeKind, &'static str, PhysicalRect); 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StylePopover {
    None,
    LineStyle,
    ArrowStyle,
    StepFormat,
    MosaicEffect,
    Slider(SliderTarget),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleWidget {
    ShapeRect,
    ShapeCircle,
    ShapeEllipse,
    ShapeLine,
    ShapeFill,
    LineStylePill,
    ArrowStylePill,
    ThicknessBtn,
    CornerRadiusBtn,
    TextBold,
    TextItalic,
    TextOutline,
    FontSizeBtn,
    WatermarkTextPill,
    WatermarkOpacityBtn,
    WatermarkAnglePill,
    WatermarkSpacingBtn,
    StepPreview,
    StepInc,
    StepDec,
    StepFormatPill,
    StepSizeBtn,
    ModeRect,
    ModeBrush,
    MosaicEffectPill,
    InlineMosaicSlider,
    ClearAllBtn,
    /// 描边之后留整张、只留物体还是只留边线。
    Keep(Keep),
    ActiveSwatch,
    ColorSwatch(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct StyleItem {
    pub widget: StyleWidget,
    pub rect: PhysicalRect,
}

pub struct StyleBarLayout {
    pub bar_rect: PhysicalRect,
    pub items: Vec<StyleItem>,
    pub dividers: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleAction {
    Widget(StyleWidget),
    SelectLineStyle(LineStyle),
    SelectArrowStyle(ArrowStyle),
    SelectStepFormat(StepFormat),
    SelectMosaicEffect(MosaicEffect),
    SetCornerRadius(u32),
    SetCornerRadiusFull,
    DragSlider(SliderTarget),
}

pub enum PopupLayout {
    LineStyles {
        rect: PhysicalRect,
        items: [(LineStyle, PhysicalRect); 5],
    },
    ArrowStyles {
        rect: PhysicalRect,
        items: [(ArrowStyle, PhysicalRect); 7],
    },
    StepFormats {
        rect: PhysicalRect,
        items: [(StepFormat, PhysicalRect); 5],
    },
    MosaicEffects {
        rect: PhysicalRect,
        items: [(MosaicEffect, PhysicalRect); 2],
    },
    Slider {
        target: SliderTarget,
        rect: PhysicalRect,
        anchor_x: i32,
        anchor_above: bool,
        label_rect: PhysicalRect,
        track_rect: PhysicalRect,
        value_rect: PhysicalRect,
        presets: Vec<(&'static str, Option<u32>, PhysicalRect)>,
        hint_rect: PhysicalRect,
        title: &'static str,
        min: u32,
        max: u32,
        value: u32,
    },
}

impl PopupLayout {
    pub fn rect(&self) -> PhysicalRect {
        match *self {
            Self::LineStyles { rect, .. }
            | Self::ArrowStyles { rect, .. }
            | Self::StepFormats { rect, .. }
            | Self::MosaicEffects { rect, .. }
            | Self::Slider { rect, .. } => rect,
        }
    }
}

/// 工具栏二维码图标点击后弹出的紧凑悬浮卡片布局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMenuLayout {
    pub rect: PhysicalRect,
    pub header_rect: Option<PhysicalRect>,
    pub prev_rect: Option<PhysicalRect>,
    pub count_rect: Option<PhysicalRect>,
    pub next_rect: Option<PhysicalRect>,
    pub preview_box: PhysicalRect,
    pub preview_text: PhysicalRect,
    pub copy_rect: PhysicalRect,
    pub open_rect: Option<PhysicalRect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureOutcome {
    CopyImage(PhysicalRect),
    SaveImage(PhysicalRect),
    PinImage(PhysicalRect),
    TranslateImage(PhysicalRect),
    LongScreenshot(PhysicalRect),
    RecordScreen(PhysicalRect),
    CopyColor(String),
    OpenHistory,
    Cancelled,
}

/// 选区尺寸内联编辑条左键点击结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeEditorClickResult {
    /// 点击已聚焦输入框内部落光标并开始拖拽选字（调用方应 `SetCapture`）。
    DragText,
    /// 点击未聚焦输入框（全选）或空白面板体，无选区提交。
    Handled,
    /// 点击确认按钮或面板外部，已提交并关闭编辑条；`changed` 表示选区相较打开前发生变更。
    Confirmed { changed: bool },
}
