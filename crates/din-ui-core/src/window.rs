//! 悬浮窗口接口：工具栏、菜单与提示都把预乘 BGRA 画好后交给窗口显示。

use crate::text::{FontSet, TextRun};

/// 由各平台实现的无边框透明悬浮窗口。
pub trait FloatingWindow {
    /// 窗口所在显示器的缩放，1.0 ~ 3.0。
    fn scale_factor(&self) -> f32;
    /// 显示一帧内容。`pos` 为 `None` 时保持原位，避免打断用户拖动。
    fn present(
        &self,
        pos: Option<(i32, i32)>,
        size: (i32, i32),
        premul_bgra: &[u8],
        fonts: &FontSet,
        texts: &[TextRun],
    );
    /// 让截图和录屏拍不到这个窗口，返回系统是否支持。
    fn exclude_from_capture(&self) -> bool;
}
