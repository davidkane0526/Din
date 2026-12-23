//! 可同时写像素和画文字的绘制目标，由各平台的后备缓冲实现。

use crate::text::TextRun;

/// 文字由系统绘制在已有像素之上，所以两者必须指向同一块缓冲。
pub trait PaintTarget {
    fn size(&self) -> (i32, i32);
    /// 自上而下的 BGRA 像素。
    fn pixels_mut(&mut self) -> &mut [u8];
    fn draw_texts(&mut self, runs: &[TextRun]);
}
