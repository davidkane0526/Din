//! 移植到新平台时需要实现的系统接口。Windows 版在 `din-platform` 与 `din-app/src/host.rs`。
//!
//! 界面侧的接口（窗口、系统查询）在 `din-ui-core` 的 `window` 与 `host` 模块。

use std::fmt::Display;

use crate::{CapturedFrame, HotkeyAction, MonitorInfo, PhysicalRect, SnapWindow};

/// 全局快捷键。触发后由各平台的事件循环换算回 [`HotkeyAction`]。
pub trait HotkeyBackend {
    /// 注册并返回规范化的显示文字；写法无效或被其他程序占用时返回 `None`。
    fn register(&self, action: HotkeyAction, spec: &str) -> Option<String>;
    fn unregister(&self, action: HotkeyAction);
}

/// 托盘或菜单栏图标，析构时移除。菜单内容见 `din-ui-core` 的 `popup_menu`。
pub trait Tray {
    fn set_tooltip(&self, tooltip: &str);
    /// 返回系统是否接受了通知。
    fn notify(&self, title: &str, message: &str) -> bool;
}

/// 显示器信息与截屏，坐标均为全局物理像素。
pub trait ScreenCapture {
    type Error: Display;
    type Region: RegionCapture<Error = Self::Error>;

    fn monitors(&self) -> Result<Vec<MonitorInfo>, Self::Error>;
    /// 主显示器去掉任务栏等系统占用后的区域。
    fn primary_work_area(&self) -> PhysicalRect;
    /// 从前到后列出可见窗口，供选区吸附。
    fn windows(&self, desktop: PhysicalRect) -> Vec<SnapWindow>;
    /// 截取全部显示器拼成的桌面。
    fn capture_desktop(&self, monitors: &[MonitorInfo]) -> Result<CapturedFrame, Self::Error>;
    fn capture_region(&self, rect: PhysicalRect) -> Result<CapturedFrame, Self::Error>;
    /// 为录屏建立可反复抓帧的采集器，在使用它的线程上创建。
    fn open_region(&self, rect: PhysicalRect) -> Result<Self::Region, Self::Error>;
}

pub trait RegionCapture {
    type Error: Display;

    /// 抓一帧到 `dst`；画面没有变化时返回 `false`，`dst` 保持上一帧。
    fn capture_into(
        &mut self,
        dst: &mut CapturedFrame,
        draw_cursor: bool,
    ) -> Result<bool, Self::Error>;
}
