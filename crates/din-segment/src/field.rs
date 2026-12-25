//! 参与比较的颜色：界面图用原像素，照片和显微图先平滑。

use crate::view::{around, Bounds, Px, View};

/// 平滑按块进行，点选小物体时只算它附近的几块。
const TILE: usize = 64;

/// 参与比较的颜色：界面图直接用原像素；噪声图用平滑后放大 4 倍的值，
/// 单层薄片这类只差几级的边界才不会被取整吃掉。
pub struct Field<'a> {
    pub view: View<'a>,
    pub smooth: Smooth,
}

/// 平滑结果。不借用画面，两次滚轮之间可以单独存着。
#[derive(Default)]
pub struct Smooth {
    fine: Vec<Px>,
    ready: Vec<bool>,
    /// 噪声强度，0 表示干净的界面图。
    pub noise: usize,
}

impl Smooth {
    /// 放掉算好的颜色，只记住噪声强度。
    pub fn release(&mut self) {
        (self.fine, self.ready) = Default::default();
    }

    /// 放掉过就重新备好空位，用到哪块再算哪块。
    pub fn restore(&mut self, view: &View) {
        if self.noise > 0 && self.fine.is_empty() {
            self.fine = vec![[0; 3]; view.width * view.height];
            self.ready = vec![false; view.width.div_ceil(TILE) * view.height.div_ceil(TILE)];
        }
    }
}

impl<'a> Field<'a> {
    /// `near` 是用来判断噪声的范围；抖动像素占到 1/`share` 就算有噪声。
    pub fn new(view: View<'a>, near: Bounds, share: usize) -> Self {
        let mut f = Self {
            view,
            smooth: Smooth::default(),
        };
        let noise = f.local_noise(near, share);
        if noise > 0 {
            f.smooth.noise = noise;
            f.smooth.restore(&view);
        }
        f
    }

    /// 点选用：看点击处周围一片。压缩过的显微图局部会很平，所以范围要大、门槛要低。
    pub fn near(view: View<'a>, x: usize, y: usize) -> Self {
        Self::new(view, around(&view, x, y, 64), 100)
    }

    /// 准备好整块画面，框选和整块描边用。
    pub fn whole(view: View<'a>) -> Self {
        let all = Bounds {
            x0: 0,
            y0: 0,
            x1: view.width,
            y1: view.height,
        };
        let mut f = Self::new(view, all, 25);
        f.prepare(all);
        f
    }

    #[inline]
    fn raw(&self, i: usize) -> Px {
        let p = &self.view.bgra[i * 4..i * 4 + 3];
        [p[0] as u16, p[1] as u16, p[2] as u16]
    }

    #[inline]
    pub fn px(&self, i: usize) -> Px {
        if self.smooth.noise > 0 {
            self.smooth.fine[i]
        } else {
            self.raw(i)
        }
    }

    /// 保证这个范围（外加 1 px）可以用 [`Self::px`] 读取。
    pub fn prepare(&mut self, b: Bounds) {
        if self.smooth.noise > 0 {
            for ty in b.y0 / TILE..b.y1.div_ceil(TILE) {
                for tx in b.x0 / TILE..b.x1.div_ceil(TILE) {
                    self.smooth_tile(tx, ty);
                }
            }
        }
    }

    #[inline]
    pub fn touch(&mut self, x: usize, y: usize) {
        if self.smooth.noise > 0
            && !self.smooth.ready[y / TILE * self.view.width.div_ceil(TILE) + x / TILE]
        {
            self.smooth_tile(x / TILE, y / TILE);
        }
    }

    /// 5×5 平均，先竖后横。多算一圈，相邻像素总是现成的。
    fn smooth_tile(&mut self, tx: usize, ty: usize) {
        let (w, h) = (self.view.width, self.view.height);
        let slot = ty * w.div_ceil(TILE) + tx;
        if slot >= self.smooth.ready.len() || self.smooth.ready[slot] {
            return;
        }
        self.smooth.ready[slot] = true;
        let (x0, x1) = ((tx * TILE).max(1) - 1, (tx * TILE + TILE + 1).min(w));
        let (y0, y1) = ((ty * TILE).max(1) - 1, (ty * TILE + TILE + 1).min(h));
        let mut col = [[0u16; 3]; TILE + 6];
        for y in y0..y1 {
            for (k, c) in col[..x1 - x0 + 4].iter_mut().enumerate() {
                let x = (x0 + k).saturating_sub(2).min(w - 1);
                *c = [0; 3];
                for d in 0..5 {
                    let p = self.raw((y + d).saturating_sub(2).min(h - 1) * w + x);
                    for n in 0..3 {
                        c[n] += p[n];
                    }
                }
            }
            for x in x0..x1 {
                let k = x - x0;
                let out = &mut self.smooth.fine[y * w + x];
                for (n, channel) in out.iter_mut().enumerate() {
                    let s: u16 =
                        col[k][n] + col[k + 1][n] + col[k + 2][n] + col[k + 3][n] + col[k + 4][n];
                    *channel = (s * 4 + 12) / 25;
                }
            }
        }
    }

    /// 噪声强度，0 表示干净的界面图。
    ///
    /// 数横向来回抖动的像素：噪声会让不少像素比左右两边都高或都低，渐变则始终朝一个方向走。
    /// 抖动超过 3 级的多半是文字笔画，不算；噪声再大也总有一部分落在 3 级以内。
    fn local_noise(&self, b: Bounds, share: usize) -> usize {
        let (mut all, mut shaky, mut some, mut sum) = (1, 0, 0, 0);
        // 大画面隔行看就够了。
        let skip = ((b.y1 - b.y0) / 256).max(1);
        for y in (b.y0..b.y1).step_by(skip) {
            for i in y * self.view.width + b.x0 + 1..(y * self.view.width + b.x1).max(1) - 1 {
                let (l, p, r) = (self.raw(i - 1), self.raw(i), self.raw(i + 1));
                all += 1;
                let mut swing = 0;
                for c in 0..3 {
                    if (p[c] > l[c]) == (p[c] > r[c]) {
                        swing = swing.max(p[c].abs_diff(l[c]).min(p[c].abs_diff(r[c])));
                    }
                }
                shaky += (1..=3).contains(&swing) as usize;
                if (1..=12).contains(&swing) {
                    some += 1;
                    sum += swing as usize;
                }
            }
        }
        if shaky * share < all {
            0
        } else {
            sum.div_ceil(some)
        }
    }
}
