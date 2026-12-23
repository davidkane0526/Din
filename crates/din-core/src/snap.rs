//! 截图吸附用的窗口与界面元素数据，由各平台的采集代码填写。

use crate::PhysicalRect;

/// 窗口内单个可吸附元素；父节点下标总小于自身下标（广度优先写入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapElement {
    pub rect: PhysicalRect,
    /// 在所属 `SnapWindow::elements` 中的父节点下标；`None` 表示直接挂在顶层窗口下。
    pub parent: Option<usize>,
}

/// 按 Z 轴顺序保存的顶层窗口及其内部 UI 元素树。
#[derive(Debug, Clone)]
pub struct SnapWindow {
    /// 系统窗口标识（Windows 上是 `HWND`），只用来把后续结果对应回同一个窗口。
    pub hwnd: isize,
    pub bounds: PhysicalRect,
    pub elements: Vec<SnapElement>,
    /// 失去焦点就会消失的菜单 / 下拉列表，必须在蒙层抢占前台之前采完内部元素。
    pub is_popup: bool,
}

/// 后台线程产出的增量结果，按 `hwnd` 关联窗口，不依赖列表下标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapUpdate {
    /// 某个窗口的完整元素树。
    Elements {
        hwnd: isize,
        elements: Vec<SnapElement>,
    },
    /// 某点下由内到外的元素链（不含顶层窗口自身）。
    Probe {
        hwnd: isize,
        chain: Vec<PhysicalRect>,
    },
}
