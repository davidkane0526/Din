//! 截图时的键盘操作。键值沿用 Windows 虚拟键码，其他平台由宿主换算。

use din_core::PhysicalPoint;

use super::{CaptureOutcome, CaptureSession, StylePopover, ToolbarMenu};
use crate::canvas::ToolKind;

const BACK: u16 = 0x08;
const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;
const SHIFT: u16 = 0x10;
const ESC: u16 = 0x1B;
const PAGE_UP: u16 = 0x21;
const PAGE_DOWN: u16 = 0x22;
const END: u16 = 0x23;
const HOME: u16 = 0x24;
const LEFT: u16 = 0x25;
const UP: u16 = 0x26;
const RIGHT: u16 = 0x27;
const DOWN: u16 = 0x28;
const DELETE: u16 = 0x2E;
const F2: u16 = 0x71;
const COMMA: u16 = 0xBC;
const MINUS: u16 = 0xBD;
const PERIOD: u16 = 0xBE;

const A: u16 = b'A' as u16;
const C: u16 = b'C' as u16;
const D: u16 = b'D' as u16;
const G: u16 = b'G' as u16;
const L: u16 = b'L' as u16;
const M: u16 = b'M' as u16;
const Q: u16 = b'Q' as u16;
const R: u16 = b'R' as u16;
const S: u16 = b'S' as u16;
const T: u16 = b'T' as u16;
const V: u16 = b'V' as u16;
const W: u16 = b'W' as u16;
const Y: u16 = b'Y' as u16;
const Z: u16 = b'Z' as u16;

/// 按键处理完后需要宿主做的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    None,
    Redraw,
    /// 选区变了：重新识别二维码并重绘。
    SelectionChanged,
    /// 吸附方式变了：重新查询光标下的窗口并重绘。
    QuerySnap,
    /// 把系统光标移到这里（桌面坐标）并重绘。
    MoveCursor(PhysicalPoint),
    /// 滚动正在标注的贴图。
    ScrollPin(i32, i32),
    CopyText(String),
    /// 读取剪贴板文字后调用 [`CaptureSession::paste_text`]。
    Paste,
    Finish(CaptureOutcome),
}

fn redraw_if(changed: bool) -> KeyAction {
    if changed {
        KeyAction::Redraw
    } else {
        KeyAction::None
    }
}

fn finish_if(outcome: Option<CaptureOutcome>) -> KeyAction {
    outcome.map_or(KeyAction::None, KeyAction::Finish)
}

impl CaptureSession {
    /// 处理按键。`scrollable` 表示正在标注一张比屏幕大的贴图。
    pub fn key_down(&mut self, vk: u16, ctrl: bool, shift: bool, scrollable: bool) -> KeyAction {
        self.shift_down = shift;
        // 弹窗与文字输入依次优先拦截键盘。
        if self.color_picker.is_some() {
            return self.color_picker_key(vk, ctrl);
        }
        if self.size_editor.is_some() {
            return self.size_editor_key(vk, ctrl, shift);
        }
        // 正在输入文字时，屏蔽单键快捷键，Esc 仅结束本次文字输入。
        if self.canvas.is_editing_text() {
            if vk == ESC {
                self.canvas.commit_text();
                return KeyAction::Redraw;
            }
            return KeyAction::None;
        }
        // 正在连续绘制折线时：Enter 结束提交、Esc 取消草稿、Backspace 撤回上一个折点。
        if self.canvas.is_drawing_polyline() {
            match vk {
                ESC => {
                    self.canvas.cancel_polyline();
                }
                ENTER => {
                    self.canvas.commit_polyline();
                }
                BACK => {
                    self.canvas.pop_polyline_vertex();
                }
                SHIFT => self.on_mouse_move(self.cursor),
                _ => return self.shortcut_key(vk, ctrl, shift, scrollable),
            }
            return KeyAction::Redraw;
        }
        self.shortcut_key(vk, ctrl, shift, scrollable)
    }

    /// 把剪贴板文字粘贴到当前打开的输入框，返回是否需要重绘。
    pub fn paste_text(&mut self, text: &str) -> bool {
        if let Some(picker) = self.color_picker.as_mut() {
            let changed = picker.paste_text(text);
            if changed {
                self.sync_color_picker_preview();
            }
            changed
        } else if let Some(editor) = self.size_editor.as_mut() {
            let changed = editor.paste_text(text);
            if changed {
                self.sync_size_editor_preview();
            }
            changed
        } else {
            false
        }
    }

    fn color_picker_key(&mut self, vk: u16, ctrl: bool) -> KeyAction {
        let eyedropper = self.is_color_picker_eyedropper();
        let Some(picker) = self.color_picker.as_mut() else {
            return KeyAction::None;
        };
        // 吸管模式仅放行 Esc 与 Shift 切换颜色格式。
        if eyedropper {
            match vk {
                ESC => picker.eyedropper_active = false,
                SHIFT => self.toggle_color_format(),
                _ => return KeyAction::None,
            }
            return KeyAction::Redraw;
        }
        match vk {
            ESC if picker.format_menu_open => picker.format_menu_open = false,
            ESC => self.cancel_color_picker(),
            ENTER => self.confirm_color_picker(),
            BACK => {
                if !picker.backspace() {
                    return KeyAction::None;
                }
                self.sync_color_picker_preview();
            }
            A if ctrl => picker.select_all_focused(),
            V if ctrl => return KeyAction::Paste,
            _ => return KeyAction::None,
        }
        KeyAction::Redraw
    }

    /// 尺寸与坐标编辑条：全选、光标与选区移动、复制粘贴、Tab 切换、上下步进、确认与回滚。
    fn size_editor_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> KeyAction {
        if vk == TAB {
            self.sync_size_editor_preview();
        }
        let Some(editor) = self.size_editor.as_mut() else {
            return KeyAction::None;
        };
        match vk {
            ESC => {
                self.cancel_size_editor();
                KeyAction::Redraw
            }
            ENTER => {
                if self.confirm_size_editor() {
                    KeyAction::SelectionChanged
                } else {
                    KeyAction::Redraw
                }
            }
            TAB => {
                editor.cycle_focus(shift);
                KeyAction::Redraw
            }
            BACK => redraw_if(editor.backspace()),
            DELETE => redraw_if(editor.delete()),
            LEFT => redraw_if(editor.move_caret_left(shift)),
            RIGHT => redraw_if(editor.move_caret_right(shift)),
            HOME => redraw_if(editor.move_caret_home(shift)),
            END => redraw_if(editor.move_caret_end(shift)),
            A if ctrl => {
                editor.select_all();
                KeyAction::Redraw
            }
            C if ctrl => match editor.copy_text() {
                text if text.is_empty() => KeyAction::None,
                text => KeyAction::CopyText(text),
            },
            V if ctrl => KeyAction::Paste,
            UP | DOWN => {
                let step = if shift { 10 } else { 1 };
                let changed = editor.step_focused(if vk == UP { step } else { -step });
                if changed {
                    self.sync_size_editor_preview();
                }
                redraw_if(changed)
            }
            _ => KeyAction::None,
        }
    }

    fn pin_scroll_delta(&self, vk: u16, shift: bool) -> Option<(i32, i32)> {
        let view = self.selection?;
        let (page_x, page_y) = (view.width as i32 * 9 / 10, view.height as i32 * 9 / 10);
        match vk {
            PAGE_UP if shift => Some((-page_x, 0)),
            PAGE_UP => Some((0, -page_y)),
            PAGE_DOWN if shift => Some((page_x, 0)),
            PAGE_DOWN => Some((0, page_y)),
            HOME => Some((i32::MIN, i32::MIN)),
            END => Some((i32::MAX, i32::MAX)),
            _ => None,
        }
    }

    fn shortcut_key(&mut self, vk: u16, ctrl: bool, shift: bool, scrollable: bool) -> KeyAction {
        if scrollable {
            if let Some((dx, dy)) = self.pin_scroll_delta(vk, shift) {
                return KeyAction::ScrollPin(dx, dy);
            }
        }
        if shift && !ctrl && self.selection.is_some() {
            match vk {
                0x32 => self.select_arrow_group_tool(ToolKind::Polyline),
                0x33 => self.select_arrow_group_tool(ToolKind::Arrow),
                0x34 => {
                    self.toolbar_menu = ToolbarMenu::None;
                    self.style_popover = StylePopover::None;
                    self.canvas.select_tool(ToolKind::Trace);
                }
                0x38 => self.select_text_group_tool(ToolKind::Text),
                MINUS => self.select_text_group_tool(ToolKind::Watermark),
                _ => return self.plain_shortcut(vk, ctrl, shift),
            }
            return KeyAction::Redraw;
        }
        self.plain_shortcut(vk, ctrl, shift)
    }

    fn plain_shortcut(&mut self, vk: u16, ctrl: bool, shift: bool) -> KeyAction {
        match vk {
            ESC if self.toolbar_menu != ToolbarMenu::None => {
                self.toolbar_menu = ToolbarMenu::None;
                KeyAction::Redraw
            }
            ESC => KeyAction::Finish(CaptureOutcome::Cancelled),
            ENTER => finish_if(self.confirm_copy()),
            F2 => finish_if(self.confirm_pin()),
            T if !ctrl => finish_if(self.confirm_translate()),
            L if !ctrl => finish_if(self.confirm_long_screenshot()),
            G if !ctrl => finish_if(self.confirm_record_screen()),
            TAB if !ctrl => {
                if self.toggle_snap_mode() {
                    KeyAction::QuerySnap
                } else {
                    KeyAction::None
                }
            }
            Q if !ctrl && self.toggle_cut() => KeyAction::SelectionChanged,
            Z | Y if ctrl => {
                let changed = if vk == Z {
                    self.canvas.undo()
                } else {
                    self.canvas.redo()
                };
                self.sync_keep();
                redraw_if(changed)
            }
            SHIFT => {
                self.toggle_color_format();
                KeyAction::Redraw
            }
            C if ctrl => finish_if(self.confirm_copy()),
            C => finish_if(self.confirm_copy_color()),
            S if ctrl => finish_if(self.confirm_save()),
            A if ctrl => {
                self.select_all();
                self.finish_quick_copy_if_ready()
                    .map_or(KeyAction::SelectionChanged, KeyAction::Finish)
            }
            R if !ctrl && shift => finish_if(self.repeat_last_selection()),
            R if !ctrl => {
                if self.restore_last_selection().is_none() {
                    return KeyAction::None;
                }
                self.finish_quick_copy_if_ready()
                    .map_or(KeyAction::SelectionChanged, KeyAction::Finish)
            }
            COMMA | PERIOD if !ctrl => KeyAction::Finish(CaptureOutcome::OpenHistory),
            M if !ctrl => {
                self.toggle_ruler();
                KeyAction::Redraw
            }
            // WASD 逐像素微调光标位置，便于精准取色与对齐。
            W if !ctrl => self.nudge_cursor(0, -1),
            S if !ctrl => self.nudge_cursor(0, 1),
            A if !ctrl => self.nudge_cursor(-1, 0),
            D if !ctrl => self.nudge_cursor(1, 0),
            LEFT => self.arrow_key(-1, 0, ctrl, shift),
            RIGHT => self.arrow_key(1, 0, ctrl, shift),
            UP => self.arrow_key(0, -1, ctrl, shift),
            DOWN => self.arrow_key(0, 1, ctrl, shift),
            _ => KeyAction::None,
        }
    }

    fn nudge_cursor(&mut self, dx: i32, dy: i32) -> KeyAction {
        let bounds = self.desktop_bounds();
        let to = PhysicalPoint::new(
            (self.cursor.x + dx).clamp(bounds.x, bounds.right() - 1),
            (self.cursor.y + dy).clamp(bounds.y, bounds.bottom() - 1),
        );
        self.on_mouse_move(to);
        KeyAction::MoveCursor(to)
    }

    /// 方向键：有选区时移动选区（Shift 改大小，Ctrl 走 10 像素），否则移动光标。
    fn arrow_key(&mut self, dx: i32, dy: i32, fast: bool, resize: bool) -> KeyAction {
        let step = if fast { 10 } else { 1 };
        let (dx, dy) = (dx * step, dy * step);
        if self.selection.is_none() {
            return self.nudge_cursor(dx, dy);
        }
        if resize {
            self.resize_by(dx, dy);
        } else {
            self.nudge(dx, dy);
        }
        KeyAction::SelectionChanged
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::{CapturedFrame, MonitorInfo, PhysicalRect};

    fn session() -> CaptureSession {
        let bounds = PhysicalRect::new(0, 0, 800, 600);
        let monitor = MonitorInfo {
            id: 1,
            name: String::new(),
            bounds,
            dpi: 96,
            is_primary: true,
        };
        let frame = CapturedFrame::new(bounds, vec![0; 800 * 600 * 4]).unwrap();
        CaptureSession::new(frame, vec![monitor], Vec::new(), PhysicalPoint::new(0, 0))
    }

    #[test]
    fn arrows_move_the_cursor_until_something_is_selected() {
        let mut s = session();
        s.on_mouse_move(PhysicalPoint::new(100, 100));
        assert_eq!(
            s.key_down(RIGHT, true, false, false),
            KeyAction::MoveCursor(PhysicalPoint::new(110, 100))
        );
        s.selection = Some(PhysicalRect::new(50, 50, 200, 100));
        assert_eq!(
            s.key_down(DOWN, false, false, false),
            KeyAction::SelectionChanged
        );
        assert_eq!(s.selection, Some(PhysicalRect::new(50, 51, 200, 100)));
    }

    #[test]
    fn escape_closes_the_open_menu_before_cancelling() {
        let mut s = session();
        s.selection = Some(PhysicalRect::new(50, 50, 200, 100));
        s.toolbar_menu = ToolbarMenu::ShapeGroup;
        assert_eq!(s.key_down(ESC, false, false, false), KeyAction::Redraw);
        assert_eq!(
            s.key_down(ESC, false, false, false),
            KeyAction::Finish(CaptureOutcome::Cancelled)
        );
    }

    #[test]
    fn page_keys_scroll_only_while_annotating_a_large_pin() {
        let mut s = session();
        s.selection = Some(PhysicalRect::new(0, 0, 200, 100));
        assert_eq!(s.key_down(PAGE_DOWN, false, false, false), KeyAction::None);
        assert_eq!(
            s.key_down(PAGE_DOWN, false, false, true),
            KeyAction::ScrollPin(0, 90)
        );
        assert_eq!(
            s.key_down(PAGE_UP, false, true, true),
            KeyAction::ScrollPin(-180, 0)
        );
    }

    #[test]
    fn digits_pick_tools_only_with_shift_and_a_selection() {
        let mut s = session();
        assert_eq!(s.key_down(0x33, false, true, false), KeyAction::None);
        s.selection = Some(PhysicalRect::new(50, 50, 200, 100));
        assert_eq!(s.key_down(0x33, false, false, false), KeyAction::None);
        assert_eq!(s.key_down(0x33, false, true, false), KeyAction::Redraw);
        assert_eq!(s.canvas.active_tool, Some(ToolKind::Arrow));
    }
}
