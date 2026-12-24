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
    /// 0 表示里面没有界面元素可查，比如 Din 自己的贴图。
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

/// 命中区域超过窗口面积的这一百分比时视为过粗：多半是整页或整个客户区，还没认到具体元素。
const COARSE_PERCENT: u64 = 35;

/// 点查询命中的区域是否过粗。
pub fn is_coarse_hit(hit: &PhysicalRect, window: &PhysicalRect) -> bool {
    let area = |r: &PhysicalRect| r.width as u64 * r.height as u64;
    area(hit) * 100 > area(window) * COARSE_PERCENT
}

/// 一次截图里在某个窗口上的识别过程，供导出诊断日志。
///
/// 只记软件文件名、耗时和数量，不记窗口标题、文字和坐标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapReport {
    /// 截图时的本地时间。
    pub time: String,
    /// 软件的文件名（如 `chrome.exe`），查不到时为空。
    pub app: String,
    /// 光标进入窗口后多少毫秒认出元素；`None` 表示只认到整窗。
    pub found_ms: Option<u32>,
    /// 光标在这个窗口上停留的毫秒数。
    pub stayed_ms: u32,
    /// 认出时可选的层级数。
    pub levels: u32,
    /// 元素树的节点数。
    pub nodes: u32,
    pub probes: u32,
    pub scans: u32,
}
