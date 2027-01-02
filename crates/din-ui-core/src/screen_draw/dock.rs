//! 悬浮画笔工具坞的状态与交互：展开收起、摆放、拖动、闲置变淡、按键与菜单。
//! 创建窗口、定时器与鼠标穿透由宿主完成。

use din_core::{tr, PhysicalPoint, PhysicalRect};

use super::state::{BoardMode, DockOrientation, DrawShapeKind, DrawTool, ScreenDrawState};
use super::toolbar::{
    render_toolbar_themed, toolbar_tooltip_spec, ScreenDrawBarLayout, ToolbarBtn,
};
use crate::popup_menu::{PopupEntry, PopupIcon};
use crate::text::TextRun;
use crate::theme::UiPalette;
use crate::widgets::step_option;

/// 工具坞与屏幕边缘的最小间距。
const EDGE: i32 = 8;
const DRAG_THRESHOLD_PX: i32 = 5;
const CARET_BLINK_MS: u64 = 530;
const FADE_IDLE_ALPHA: f32 = 0.45;
const FADE_STEP: f32 = 0.06;

const CMD_TOGGLE_EXPAND: usize = 1;
const CMD_TOGGLE_ORIENTATION: usize = 2;
const CMD_HIDE_DOCK: usize = 3;
/// 形状菜单的命令号：基数 + 形状序号。
const CMD_SHAPE_BASE: usize = 0x5100;

/// 快捷键或菜单触发、需要宿主执行的操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockCommand {
    /// 切到光标（鼠标穿透）；已经是光标时不变。
    EnterCursor,
    ToggleClickThrough,
    ToggleOrientation,
    Hide,
    Press(ToolbarBtn),
    PickShape(DrawShapeKind),
    /// 只需重绘，正在输入的文字有变化。
    Redraw,
}

/// 在工具坞上按下左键的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPress {
    /// 开始拖动整条工具坞，或点击收起的图标。
    Drag,
    Button(ToolbarBtn),
    None,
}

/// 在工具坞上点右键的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockRightClick {
    ShapeMenu,
    /// 已切换该颜色的显隐，需要重绘。
    ColorLayer,
    DockMenu,
}

/// 闲置计时到点后的处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadeStep {
    /// 不该变淡，停掉计时；`redraw` 表示刚恢复不透明。
    Stop { redraw: bool },
    /// 变淡了一步。`started` 表示刚开始，宿主改用逐帧间隔；`done` 表示已淡到底。
    Fade { started: bool, done: bool },
}

/// 所有显示器矩形的并集，即虚拟桌面；画布覆盖这一整块，一笔可跨屏。
/// 含负坐标与上下排列；没有显示器时返回 `None`。
pub fn virtual_desktop_bounds(monitors: &[PhysicalRect]) -> Option<PhysicalRect> {
    let mut iter = monitors.iter();
    let first = *iter.next()?;
    let (mut left, mut top) = (first.x, first.y);
    let (mut right, mut bottom) = (first.right(), first.bottom());
    for m in iter {
        left = left.min(m.x);
        top = top.min(m.y);
        right = right.max(m.right());
        bottom = bottom.max(m.bottom());
    }
    Some(PhysicalRect::from_ltrb(left, top, right, bottom))
}

pub struct DockModel {
    pub expanded: bool,
    pub orientation: DockOrientation,
    /// 画布状态；`state.bounds` 是虚拟桌面矩形，笔迹为画布本地坐标。
    pub state: ScreenDrawState,
    /// 工具坞当前所在显示器，决定首次出现位置与缩放。
    pub monitor_bounds: PhysicalRect,
    pub layout: ScreenDrawBarLayout,
    pub hovered: Option<ToolbarBtn>,
    /// 等待悬停延迟到点后再弹出提示的按钮。
    pub tip_pending: Option<ToolbarBtn>,
    pub dragging: bool,
    pub drag_moved: bool,
    /// 展开前图标的位置，收起时放回原处；拖动过就作废。
    collapsed_anchor: Option<PhysicalPoint>,
    drag_origin: PhysicalPoint,
    drag_window: PhysicalPoint,
    last_caret_visible: bool,
    /// 收起图标的整体不透明度（1.0 = 正常，闲置时淡到 [`FADE_IDLE_ALPHA`]）。
    fade: f32,
    /// 正在逐帧变淡（而不是还在等闲置计时）。
    fading: bool,
}

impl DockModel {
    pub fn new(
        virtual_bounds: PhysicalRect,
        monitor_bounds: PhysicalRect,
        scale: f32,
        orientation: DockOrientation,
    ) -> Self {
        Self {
            expanded: false,
            orientation,
            state: ScreenDrawState::new(virtual_bounds, scale),
            monitor_bounds,
            layout: ScreenDrawBarLayout::compute(scale, false, orientation),
            hovered: None,
            tip_pending: None,
            dragging: false,
            drag_moved: false,
            collapsed_anchor: None,
            drag_origin: PhysicalPoint::default(),
            drag_window: PhysicalPoint::default(),
            last_caret_visible: false,
            fade: 1.0,
            fading: false,
        }
    }

    /// 记下工具坞所在显示器与当前虚拟桌面。笔迹始终保留：只换显示器时
    /// 画布不变；虚拟桌面变了（拓扑变化）才需要宿主重建画布，返回 `true`。
    pub fn enter_monitor(
        &mut self,
        monitor_bounds: PhysicalRect,
        virtual_bounds: PhysicalRect,
        scale: f32,
    ) -> bool {
        let canvas_changed = self.state.bounds != virtual_bounds;
        if canvas_changed {
            self.state.resize_bounds(virtual_bounds);
        }
        self.monitor_bounds = monitor_bounds;
        self.state.scale = scale;
        canvas_changed
    }

    /// 首次显示的位置：所在显示器右侧、上三分之一处。
    pub fn initial_pos(&self) -> (i32, i32) {
        let b = self.monitor_bounds;
        let margin = (24.0 * self.state.scale).round() as i32;
        (
            b.right() - self.layout.width - margin,
            b.y + ((b.height as i32 - self.layout.height) / 3).max(margin),
        )
    }

    fn clamp_pos(&self, x: i32, y: i32) -> (i32, i32) {
        // 按虚拟桌面钳制：工具坞被拖到哪块屏就留在哪块屏，不拽回原显示器。
        let b = self.state.bounds;
        (
            x.clamp(
                b.x + EDGE,
                (b.right() - self.layout.width - EDGE).max(b.x + EDGE),
            ),
            y.clamp(
                b.y + EDGE,
                (b.bottom() - self.layout.height - EDGE).max(b.y + EDGE),
            ),
        )
    }

    fn on_right_half(&self, dock: PhysicalRect) -> bool {
        let b = self.monitor_bounds;
        (dock.x + dock.right()) / 2 > b.x + b.width as i32 / 2
    }

    /// 展开成工具栏，返回新位置。`dock` 是图标当前的屏幕矩形。
    pub fn expand(&mut self, dock: PhysicalRect) -> (i32, i32) {
        self.collapsed_anchor = Some(PhysicalPoint::new(dock.x, dock.y));
        self.expanded = true;
        self.hovered = None;
        self.state.click_through = false;
        self.state.static_dirty = true;
        self.layout = ScreenDrawBarLayout::compute(self.state.scale, true, self.orientation);
        let right_aligned = dock.right() - self.layout.width;
        match self.orientation {
            DockOrientation::Vertical => self.clamp_pos(right_aligned, dock.y),
            DockOrientation::Horizontal => {
                let x = if self.on_right_half(dock) {
                    right_aligned
                } else {
                    dock.x
                };
                let y = dock.y + (dock.height as i32 - self.layout.height) / 2;
                self.clamp_pos(x, y)
            }
        }
    }

    /// 收起成图标，返回新位置。标注不再显示但仍保留，再次展开时恢复。
    pub fn collapse(&mut self, dock: PhysicalRect) -> (i32, i32) {
        self.state.commit_text();
        self.state.draft = None;
        self.state.laser_strokes.clear();
        self.state.cancel_trace();
        self.state.board = BoardMode::Transparent;
        self.state.click_through = true;
        self.state.spotlight.enabled = false;
        self.expanded = false;
        self.hovered = None;
        self.layout = ScreenDrawBarLayout::compute(self.state.scale, false, self.orientation);
        let (x, y) = match self.collapsed_anchor.take() {
            Some(anchor) => (anchor.x, anchor.y),
            None => match self.orientation {
                DockOrientation::Vertical => (dock.right() - self.layout.width, dock.y),
                DockOrientation::Horizontal => (dock.x, dock.y),
            },
        };
        self.clamp_pos(x, y)
    }

    /// 换成横向或竖向，返回展开状态下的新位置（收起时位置不变，返回 `None`）。
    pub fn set_orientation(
        &mut self,
        next: DockOrientation,
        dock: PhysicalRect,
    ) -> Option<(i32, i32)> {
        self.orientation = next;
        self.hovered = None;
        self.layout = ScreenDrawBarLayout::compute(self.state.scale, self.expanded, next);
        self.expanded.then(|| {
            let x = if self.on_right_half(dock) {
                dock.right() - self.layout.width
            } else {
                dock.x
            };
            self.clamp_pos(x, dock.y)
        })
    }

    /// 画出工具栏或图标，`bgra` 会调整到当前尺寸。
    pub fn render_toolbar(
        &mut self,
        palette: &UiPalette,
        bgra: &mut Vec<u8>,
        texts: &mut Vec<TextRun>,
    ) {
        bgra.resize(
            self.layout.width as usize * self.layout.height as usize * 4,
            0,
        );
        render_toolbar_themed(
            &self.layout,
            &self.state,
            self.expanded,
            self.hovered,
            palette,
            bgra,
            texts,
        );
        if self.expanded {
            self.fade = 1.0;
            self.fading = false;
        } else if self.fade < 0.999 {
            // 预乘 Alpha：四个通道一起乘，整个图标均匀变淡。
            let k = (self.fade.clamp(0.0, 1.0) * 256.0) as u32;
            for b in bgra.iter_mut() {
                *b = ((*b as u32 * k) >> 8) as u8;
            }
        }
    }

    pub fn tooltip(&self, btn: ToolbarBtn) -> (&'static str, &'static [&'static str]) {
        toolbar_tooltip_spec(btn, &self.state, self.expanded, self.orientation)
    }

    /// 提示贴在按钮侧边（竖向工具坞与图标），否则弹在上下方。
    pub fn tooltip_beside(&self) -> bool {
        !self.expanded || self.orientation == DockOrientation::Vertical
    }

    fn caret_visible(&self, now_ms: u64) -> bool {
        self.state.text_draft.is_some() && (now_ms / CARET_BLINK_MS).is_multiple_of(2)
    }

    /// 即将画一帧画布：返回这一帧是否画输入光标。
    pub fn begin_frame(&mut self, now_ms: u64) -> bool {
        self.last_caret_visible = self.caret_visible(now_ms);
        self.last_caret_visible
    }

    /// 画布上是否有会自己变化的内容。
    pub fn needs_animation(&self) -> bool {
        !self.state.laser_strokes.is_empty()
            || self.state.spotlight.enabled
            || self.state.text_draft.is_some()
    }

    /// 推进动画，返回画布是否需要重画。
    pub fn tick(&mut self, now_ms: u64, cursor: PhysicalPoint) -> bool {
        let laser = self.state.tick_laser(now_ms);
        let spotlight = self.state.update_spotlight_cursor(cursor);
        let caret = self.state.text_draft.is_some()
            && self.caret_visible(now_ms) != self.last_caret_visible;
        laser || spotlight || caret
    }

    /// 重新开始等待闲置。
    pub fn restart_idle(&mut self) {
        self.fading = false;
    }

    /// 恢复不透明，返回是否需要重绘。
    pub fn wake(&mut self) -> bool {
        self.fading = false;
        let redraw = self.fade < 0.999;
        self.fade = 1.0;
        redraw
    }

    pub fn fade_tick(&mut self, cursor_over: bool) -> FadeStep {
        if self.expanded || self.dragging || cursor_over {
            return FadeStep::Stop {
                redraw: self.wake(),
            };
        }
        let started = !self.fading;
        self.fading = true;
        self.fade = (self.fade - FADE_STEP).max(FADE_IDLE_ALPHA);
        FadeStep::Fade {
            started,
            done: self.fade <= FADE_IDLE_ALPHA,
        }
    }

    /// 更新悬停的按钮，返回是否有变化。
    pub fn hover(&mut self, pt: PhysicalPoint) -> bool {
        let next = self.layout.hit_test(pt);
        let changed = next != self.hovered;
        self.hovered = next;
        changed
    }

    /// 按下左键。`pt` 为窗口内坐标，`cursor` 与 `window` 为屏幕坐标。
    pub fn press(
        &mut self,
        pt: PhysicalPoint,
        cursor: PhysicalPoint,
        window: PhysicalPoint,
    ) -> DockPress {
        self.tip_pending = None;
        if !self.expanded || self.layout.header_rect.contains(pt) {
            self.dragging = true;
            self.drag_moved = false;
            self.drag_origin = cursor;
            self.drag_window = window;
            return DockPress::Drag;
        }
        self.layout
            .hit_test(pt)
            .map_or(DockPress::None, DockPress::Button)
    }

    /// 拖动中：超过阈值后返回窗口的新位置。
    pub fn drag_to(&mut self, cursor: PhysicalPoint) -> Option<(i32, i32)> {
        let (dx, dy) = (cursor.x - self.drag_origin.x, cursor.y - self.drag_origin.y);
        if dx.abs() > DRAG_THRESHOLD_PX || dy.abs() > DRAG_THRESHOLD_PX {
            self.drag_moved = true;
            self.collapsed_anchor = None;
        }
        self.drag_moved
            .then(|| (self.drag_window.x + dx, self.drag_window.y + dy))
    }

    /// 松开左键，返回这次是否算点击（没有拖动过）。
    pub fn release(&mut self) -> bool {
        let click = self.dragging && !self.drag_moved;
        self.dragging = false;
        self.drag_moved = false;
        click
    }

    pub fn right_click(&mut self, pt: PhysicalPoint) -> DockRightClick {
        if self.expanded {
            match self.layout.hit_test(pt) {
                Some(ToolbarBtn::Tool(DrawTool::Shape)) => return DockRightClick::ShapeMenu,
                Some(ToolbarBtn::Color(idx)) => {
                    self.state.toggle_color_layer(idx);
                    return DockRightClick::ColorLayer;
                }
                _ => {}
            }
        }
        DockRightClick::DockMenu
    }

    /// 执行只影响画笔状态的按钮；展开、收起与换方向由宿主处理。
    pub fn apply_button(&mut self, btn: ToolbarBtn, cursor: PhysicalPoint) {
        let state = &mut self.state;
        match btn {
            ToolbarBtn::ClickThrough => {
                if !state.click_through {
                    state.toggle_click_through();
                }
            }
            ToolbarBtn::Tool(DrawTool::Shape) => state.activate_or_cycle_shape(),
            ToolbarBtn::Marker => state.activate_or_swap_marker(),
            ToolbarBtn::Tool(tool) => state.select_tool(tool),
            ToolbarBtn::Size(idx) => state.select_size(idx),
            ToolbarBtn::Color(idx) => state.select_or_toggle_color(idx),
            ToolbarBtn::BoardCycle => state.cycle_board(),
            ToolbarBtn::ToggleInkVisible => state.toggle_ink_visible(),
            ToolbarBtn::Spotlight => state.toggle_spotlight(cursor),
            ToolbarBtn::Undo => {
                state.undo();
            }
            ToolbarBtn::Redo => {
                state.redo();
            }
            ToolbarBtn::Clear => {
                state.clear_all();
            }
            ToolbarBtn::ToggleExpand | ToolbarBtn::ToggleOrientation | ToolbarBtn::Collapse => {}
        }
    }

    /// 滚轮：刚描的边换层，聚光灯开启时调半径，否则换笔粗。返回工具栏是否需要重绘。
    pub fn wheel(&mut self, up: bool) -> bool {
        if self.state.trace_wheel(up) {
            false
        } else if self.state.spotlight.enabled {
            self.state.adjust_spotlight_radius(if up { 1 } else { -1 });
            false
        } else {
            self.state.step_size(up);
            true
        }
    }

    /// 滚轮停在工具坞的按钮上：图形、荧光笔 / 激光渐隐笔和画板按钮换选项，粗细按钮换粗细。返回是否有变化。
    pub fn wheel_button(&mut self, up: bool) -> bool {
        let delta = if up { 1 } else { -1 };
        let s = &mut self.state;
        let before = (s.shape_kind, s.tool, s.board, s.size_idx, s.click_through);
        match self.hovered {
            Some(ToolbarBtn::Tool(DrawTool::Shape)) => {
                s.select_shape_kind(step_option(&DrawShapeKind::ALL, s.shape_kind, delta));
            }
            Some(ToolbarBtn::Marker) => {
                let pens = [DrawTool::Highlighter, DrawTool::Laser];
                s.select_tool(step_option(&pens, s.marker, delta));
            }
            Some(ToolbarBtn::BoardCycle) => {
                s.set_board(step_option(&BoardMode::ALL, s.board, delta));
            }
            Some(ToolbarBtn::Size(_)) => s.step_size(up),
            _ => return false,
        }
        before != (s.shape_kind, s.tool, s.board, s.size_idx, s.click_through)
    }

    /// 画布上的按键（Windows 虚拟键码）。返回 `None` 表示不处理。
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool) -> Option<DockCommand> {
        const BACK: u16 = 0x08;
        const TAB: u16 = 0x09;
        const ENTER: u16 = 0x0D;
        const ESC: u16 = 0x1B;
        if self.state.text_draft.is_some() {
            match vk {
                ESC => {
                    self.state.commit_text();
                }
                ENTER if ctrl => {
                    self.state.commit_text();
                }
                ENTER => {
                    self.state.newline_text();
                }
                BACK => {
                    self.state.backspace_text();
                }
                _ => return None,
            }
            return Some(DockCommand::Redraw);
        }
        // 再按一次正在用的工具的键会回到光标。
        let tool = |t: DrawTool| {
            if !self.state.click_through && self.state.tool == t {
                DockCommand::EnterCursor
            } else {
                DockCommand::Press(ToolbarBtn::Tool(t))
            }
        };
        Some(match vk {
            // Epic Pen 式：Esc 回到光标（鼠标操作桌面），墨迹与工具栏都保留。
            ESC => DockCommand::EnterCursor,
            TAB => DockCommand::ToggleClickThrough,
            0x5A if ctrl && shift => DockCommand::Press(ToolbarBtn::Redo),
            0x5A if ctrl => DockCommand::Press(ToolbarBtn::Undo),
            0x59 if ctrl => DockCommand::Press(ToolbarBtn::Redo),
            0x31 => tool(DrawTool::Pen),
            0x32 => tool(DrawTool::Highlighter),
            0x33 => tool(DrawTool::Laser),
            // 形状键重复按是在各形状间轮换。
            0x34 => DockCommand::Press(ToolbarBtn::Tool(DrawTool::Shape)),
            0x35 => tool(DrawTool::Text),
            0x36 => tool(DrawTool::Eraser),
            0x37 => tool(DrawTool::Trace),
            0x42 => DockCommand::Press(ToolbarBtn::BoardCycle),
            0x48 => DockCommand::Press(ToolbarBtn::ToggleInkVisible),
            0x53 => DockCommand::Press(ToolbarBtn::Spotlight),
            0x43 => DockCommand::Press(ToolbarBtn::Clear),
            _ => return None,
        })
    }

    pub fn shape_menu(&self) -> Vec<PopupEntry> {
        DrawShapeKind::ALL
            .iter()
            .enumerate()
            .map(|(idx, &kind)| PopupEntry::Item {
                cmd: CMD_SHAPE_BASE + idx,
                label: kind.label().to_string(),
                checked: kind == self.state.shape_kind,
                icon: Some(match kind {
                    DrawShapeKind::Line => PopupIcon::ShapeLine,
                    DrawShapeKind::Arrow => PopupIcon::ShapeArrow,
                    DrawShapeKind::Circle => PopupIcon::ShapeCircle,
                    DrawShapeKind::Ellipse => PopupIcon::ShapeEllipse,
                    DrawShapeKind::Rect => PopupIcon::ShapeRect,
                }),
            })
            .collect()
    }

    pub fn dock_menu(&self) -> Vec<PopupEntry> {
        let item = |cmd: usize, label: &str| PopupEntry::Item {
            cmd,
            label: label.to_string(),
            checked: false,
            icon: None,
        };
        vec![
            item(
                CMD_TOGGLE_EXPAND,
                if self.expanded {
                    tr!("收起为悬浮图标", "Collapse to floating icon")
                } else {
                    tr!("展开画笔面板", "Open pen panel")
                },
            ),
            item(
                CMD_TOGGLE_ORIENTATION,
                match self.orientation {
                    DockOrientation::Vertical => {
                        tr!("切换为横向工具栏", "Switch to horizontal toolbar")
                    }
                    DockOrientation::Horizontal => {
                        tr!("切换为竖向工具坞", "Switch to vertical dock")
                    }
                },
            ),
            PopupEntry::Separator,
            item(CMD_HIDE_DOCK, tr!("隐藏桌面悬浮图标", "Hide floating icon")),
        ]
    }
}

/// 把两个右键菜单的命令号翻译成操作。
pub fn menu_command(cmd: usize) -> Option<DockCommand> {
    match cmd {
        CMD_TOGGLE_EXPAND => Some(DockCommand::Press(ToolbarBtn::ToggleExpand)),
        CMD_TOGGLE_ORIENTATION => Some(DockCommand::ToggleOrientation),
        CMD_HIDE_DOCK => Some(DockCommand::Hide),
        _ => DrawShapeKind::ALL
            .get(cmd.checked_sub(CMD_SHAPE_BASE)?)
            .map(|&kind| DockCommand::PickShape(kind)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dock(orientation: DockOrientation) -> DockModel {
        let screen = PhysicalRect::new(0, 0, 1920, 1080);
        DockModel::new(screen, screen, 1.0, orientation)
    }

    fn rect_at(m: &DockModel, (x, y): (i32, i32)) -> PhysicalRect {
        PhysicalRect::new(x, y, m.layout.width as u32, m.layout.height as u32)
    }

    #[test]
    fn collapsing_returns_to_where_the_icon_was() {
        for orientation in [DockOrientation::Vertical, DockOrientation::Horizontal] {
            let mut m = dock(orientation);
            let start = m.initial_pos();
            let icon = rect_at(&m, start);
            let pos = m.expand(icon);
            let open = rect_at(&m, pos);
            assert!(open.x >= EDGE && open.right() <= 1920 - EDGE);
            assert!(open.y >= EDGE && open.bottom() <= 1080 - EDGE);
            assert_eq!(m.collapse(open), start);
        }
    }

    #[test]
    fn dragging_past_the_threshold_forgets_the_old_icon_position() {
        let mut m = dock(DockOrientation::Vertical);
        let pos = m.expand(rect_at(&m, m.initial_pos()));
        let header = m.layout.header_rect;
        let at = PhysicalPoint::new(header.x + 1, header.y + 1);
        let window = PhysicalPoint::new(pos.0, pos.1);
        let p = |x, y| PhysicalPoint::new(x, y);
        assert_eq!(m.press(at, p(500, 500), window), DockPress::Drag);
        assert_eq!(m.drag_to(p(503, 500)), None);
        assert_eq!(m.drag_to(p(400, 520)), Some((pos.0 - 100, pos.1 + 20)));
        assert!(!m.release());
        let moved = rect_at(&m, (pos.0 - 100, pos.1 + 20));
        let (x, y) = m.collapse(moved);
        assert_eq!((x + m.layout.width, y), (moved.right(), moved.y));
    }

    #[test]
    fn pressing_the_active_tool_key_returns_to_the_cursor() {
        let mut m = dock(DockOrientation::Vertical);
        m.expand(rect_at(&m, m.initial_pos()));
        m.state.select_tool(DrawTool::Laser);
        assert_eq!(m.key(0x33, false, false), Some(DockCommand::EnterCursor));
        assert_eq!(
            m.key(0x31, false, false),
            Some(DockCommand::Press(ToolbarBtn::Tool(DrawTool::Pen)))
        );
        assert_eq!(
            m.key(0x5A, true, true),
            Some(DockCommand::Press(ToolbarBtn::Redo))
        );
        assert_eq!(m.key(0x5A, false, false), None);
    }

    #[test]
    fn wheel_over_a_button_steps_its_options() {
        let mut m = dock(DockOrientation::Vertical);
        m.expand(rect_at(&m, m.initial_pos()));
        m.hovered = Some(ToolbarBtn::Tool(DrawTool::Shape));
        assert!(m.wheel_button(false));
        assert_eq!(m.state.tool, DrawTool::Shape);
        assert_eq!(m.state.shape_kind, DrawShapeKind::Arrow);
        assert!(m.wheel_button(true) && !m.wheel_button(true), "到头就停");
        m.hovered = Some(ToolbarBtn::BoardCycle);
        assert!(m.wheel_button(false) && m.wheel_button(false) && !m.wheel_button(false));
        assert_eq!(m.state.board, BoardMode::Blackboard);
        // 粗细按方向变，不再两个方向都往上循环。
        m.hovered = Some(ToolbarBtn::Size(0));
        m.state.select_size(0);
        assert!(!m.wheel_button(false) && m.wheel_button(true));
        assert_eq!(m.state.size_idx, 1);
        m.wheel(false);
        assert_eq!(m.state.size_idx, 0);
        m.hovered = Some(ToolbarBtn::Clear);
        assert!(!m.wheel_button(true));
    }

    #[test]
    fn highlighter_and_laser_share_one_button() {
        for orientation in [DockOrientation::Vertical, DockOrientation::Horizontal] {
            let mut m = dock(orientation);
            m.expand(rect_at(&m, m.initial_pos()));
            let r = m.layout.rect_of(ToolbarBtn::Marker).unwrap();
            let at = PhysicalPoint::new(r.x + 3, r.y + 3);
            let press = |m: &mut DockModel, btn| m.apply_button(btn, PhysicalPoint::default());

            // 第一下只是选中，再点才换。
            press(&mut m, ToolbarBtn::Marker);
            assert_eq!(m.state.tool, DrawTool::Highlighter);
            press(&mut m, ToolbarBtn::Marker);
            assert_eq!(m.state.tool, DrawTool::Laser);
            // 换去别的工具再回来，还是上次那支。
            press(&mut m, ToolbarBtn::Tool(DrawTool::Trace));
            press(&mut m, ToolbarBtn::Marker);
            assert_eq!(m.state.tool, DrawTool::Laser);

            m.hover(at);
            assert!(m.wheel_button(true));
            assert_eq!(m.state.tool, DrawTool::Highlighter);
            assert!(!m.wheel_button(true), "到头就停");
            assert!(m.wheel_button(false));
            assert_eq!(m.state.tool, DrawTool::Laser);
        }
    }

    #[test]
    fn idle_icon_fades_and_wakes() {
        let mut m = dock(DockOrientation::Vertical);
        assert_eq!(
            m.fade_tick(false),
            FadeStep::Fade {
                started: true,
                done: false
            }
        );
        let mut steps = 1;
        while m.fade_tick(false)
            != (FadeStep::Fade {
                started: false,
                done: true,
            })
        {
            steps += 1;
            assert!(steps < 20);
        }
        assert_eq!(m.fade_tick(true), FadeStep::Stop { redraw: true });
        assert_eq!(m.fade_tick(true), FadeStep::Stop { redraw: false });
    }

    #[test]
    fn virtual_bounds_cover_negative_and_stacked_monitors() {
        let left = PhysicalRect::new(-1920, 0, 1920, 1080);
        let primary = PhysicalRect::new(0, 0, 1920, 1080);
        let below = PhysicalRect::new(0, 1080, 1280, 720);
        assert_eq!(
            virtual_desktop_bounds(&[left, primary]),
            Some(PhysicalRect::new(-1920, 0, 3840, 1080))
        );
        assert_eq!(
            virtual_desktop_bounds(&[primary, below]),
            Some(PhysicalRect::new(0, 0, 1920, 1800))
        );
        assert_eq!(virtual_desktop_bounds(&[primary]), Some(primary));
        assert_eq!(virtual_desktop_bounds(&[]), None);
    }

    #[test]
    fn stroke_crosses_the_seam_and_survives_monitor_switch() {
        // 左副屏负坐标 + 主屏：虚拟桌面 (-1920,0) 起，宽 3840，接缝在本地 x=1920。
        let left = PhysicalRect::new(-1920, 0, 1920, 1080);
        let primary = PhysicalRect::new(0, 0, 1920, 1080);
        let desktop = virtual_desktop_bounds(&[left, primary]).unwrap();
        let mut m = DockModel::new(desktop, primary, 1.0, DockOrientation::Vertical);
        // 一笔从副屏（本地 100）跨过接缝画到主屏（本地 2000），点列不被钳制。
        m.state.begin_pointer(PhysicalPoint::new(100, 100), 0);
        m.state
            .move_pointer(PhysicalPoint::new(1900, 100), false, 1);
        m.state
            .move_pointer(PhysicalPoint::new(2000, 100), false, 2);
        assert!(m.state.end_pointer());
        assert_eq!(m.state.items.len(), 1);
        let before = format!("{:?}", m.state.items[0]);

        // 工具坞拖到副屏再展开：虚拟桌面没变，画布不用重建，笔迹原样保留。
        assert!(!m.enter_monitor(left, desktop, 1.5));
        assert_eq!(format!("{:?}", m.state.items[0]), before);
        assert_eq!(m.monitor_bounds, left);

        // 拔掉副屏：虚拟桌面缩小，笔迹按全局坐标平移，主屏上的部分位置不变。
        assert!(m.enter_monitor(primary, primary, 1.0));
        match &m.state.items[0] {
            super::super::state::DrawItem::Pen { points, .. } => {
                assert_eq!(
                    points,
                    &[
                        PhysicalPoint::new(-1820, 100),
                        PhysicalPoint::new(-20, 100),
                        PhysicalPoint::new(80, 100),
                    ]
                );
            }
            other => panic!("expected pen stroke, got {other:?}"),
        }
    }

    #[test]
    fn menu_commands_round_trip() {
        let m = dock(DockOrientation::Vertical);
        for (entry, &kind) in m.shape_menu().iter().zip(DrawShapeKind::ALL.iter()) {
            let PopupEntry::Item { cmd, .. } = entry else {
                panic!("shape menu has only items");
            };
            assert_eq!(menu_command(*cmd), Some(DockCommand::PickShape(kind)));
        }
        assert_eq!(menu_command(0), None);
        assert_eq!(menu_command(CMD_SHAPE_BASE + 99), None);
    }
}
