//! 截图分割与描边：点选、框选物体，求边缘透明度和矢量轮廓，以及整块画面描边。
//!
//! 只做像素计算，不碰系统接口，也没有依赖。算法改自作者的 2D-Flake-Trace，
//! 原版面向显微图，这里改成先照顾界面截图。

mod edges;
mod field;
mod flake;
mod island;
mod mask;
mod matte;
mod object;
mod outline;
mod picker;
mod selector;
mod view;

pub use edges::trace;
pub use matte::Cutout;
pub use object::{merge, objects, Object};
pub use outline::Pt;
pub use selector::Selector;
pub use view::{Bounds, View};

#[cfg(test)]
mod tests;
