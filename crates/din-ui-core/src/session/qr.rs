//! 二维码结果。

use super::types::ToolbarMenu;
use super::CaptureSession;

impl CaptureSession {
    /// 清空当前选区的二维码识别结果并自动收起二维码菜单。
    pub fn clear_qr(&mut self) {
        self.qr_results.clear();
        self.qr_index = 0;
        self.qr_copied = false;
        if self.toolbar_menu == ToolbarMenu::Qr {
            self.toolbar_menu = ToolbarMenu::None;
        }
    }

    /// 写入后台线程解码得到的二维码结果并刷新工具栏悬浮态。
    pub fn set_qr_results(&mut self, results: Vec<din_core::QrDetection>) {
        self.qr_results = results;
        self.qr_index = 0;
        self.qr_copied = false;
        if self.qr_results.is_empty() && self.toolbar_menu == ToolbarMenu::Qr {
            self.toolbar_menu = ToolbarMenu::None;
        }
        self.hovered_action = self.hit_toolbar(self.cursor);
    }

    /// 返回当前展示的二维码识别项。
    pub fn current_qr(&self) -> Option<&din_core::QrDetection> {
        self.qr_results.get(self.qr_index)
    }

    /// 在多枚二维码之间循环切换。
    pub fn step_qr(&mut self, delta: isize) {
        let len = self.qr_results.len();
        if len <= 1 {
            return;
        }
        let next = (self.qr_index as isize + delta).rem_euclid(len as isize) as usize;
        self.qr_index = next;
        self.qr_copied = false;
    }
}
