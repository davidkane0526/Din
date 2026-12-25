//! 待分析的画面与基本几何。

use std::sync::atomic::{AtomicBool, Ordering};

/// 待分析的一块 BGRA 画面，不看 Alpha。
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub(crate) bgra: &'a [u8],
    pub(crate) width: usize,
    pub(crate) height: usize,
    stop: Option<&'a AtomicBool>,
}

impl<'a> View<'a> {
    /// 尺寸对不上、为空或单边超过 65535 时返回 `None`（坐标压在一个 `u32` 里）。
    pub fn new(bgra: &'a [u8], width: usize, height: usize) -> Option<Self> {
        let side = 1..=0xFFFF;
        (side.contains(&width) && side.contains(&height) && bgra.len() == width * height * 4)
            .then_some(Self {
                bgra,
                width,
                height,
                stop: None,
            })
    }

    /// 中途可以叫停：`stop` 变成真以后尽快返回，结果作废。鼠标已经移走时用。
    pub fn stoppable(mut self, stop: &'a AtomicBool) -> Self {
        self.stop = Some(stop);
        self
    }

    /// 读取原图上的颜色，供滑动选取时寻找颜色分界。
    pub fn bgr(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y * self.width + x) * 4;
        Some([self.bgra[i], self.bgra[i + 1], self.bgra[i + 2]])
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stop.is_some_and(|s| s.load(Ordering::Relaxed))
    }
}

/// 局部矩形，右下不含。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

/// 三个颜色通道；平滑过的画面放大了 4 倍。
pub(crate) type Px = [u16; 3];

/// 三通道最大差，封顶 255。
#[inline]
pub(crate) fn diff(a: Px, b: Px) -> usize {
    let d = |c: usize| a[c].abs_diff(b[c]);
    d(0).max(d(1)).max(d(2)).min(255) as usize
}

/// 以 `(x, y)` 为中心、半径 `r` 的方块，裁到画面内。
pub(crate) fn around(v: &View, x: usize, y: usize, r: usize) -> Bounds {
    Bounds {
        x0: x.max(r) - r,
        y0: y.max(r) - r,
        x1: (x + r + 1).min(v.width),
        y1: (y + r + 1).min(v.height),
    }
}
