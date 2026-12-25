//! 点选 / 框选分割：从种子往外淹，容差从小到大，面积长时间不变的那几档就是候选区域。
//!
//! 与原算法（全图 Lab + 固定 ΔE 区域生长）的区别：
//! - 直接在 BGRA 上取三通道最大差，不建浮点 Lab，不预处理整张图；
//! - 容差不用猜：找面积平台自动定，滚轮换层时接着淹，不必重算；
//! - 只在照片、显微图这类有噪声的画面上平滑，文字和 1 px 线条不受影响。

use crate::field::Field;
use crate::mask::{Mask, PAD};
use crate::view::{around, diff, Bounds, Px};

/// 点在文字或细线上时，改从周围占比最大的颜色出发，等于点了它的底色。
fn anchor(f: &Field, x: usize, y: usize) -> (usize, usize) {
    let b = around(&f.view, x, y, 7);
    let w = f.view.width;
    let count = |p: Px| {
        let mut n = 0;
        for y in (b.y0..b.y1).step_by(2) {
            for x in (b.x0..b.x1).step_by(2) {
                n += (diff(p, f.px(y * w + x)) <= 6) as usize;
            }
        }
        n
    };
    let here = count(f.px(y * w + x));
    let mut best = (here, x, y);
    for y in (b.y0..b.y1).step_by(2) {
        for x in (b.x0..b.x1).step_by(2) {
            let n = count(f.px(y * w + x));
            if n > best.0 {
                best = (n, x, y);
            }
        }
    }
    // 自己的颜色已占四成，说明点中的就是一块面。
    if here * 10 >= best.0 * 4 {
        (x, y)
    } else {
        (best.1, best.2)
    }
}

const UNREACHED: u8 = 255;
/// 最大容差。取满，白底上的深色按钮才能继续换到外面那一层。
const MAX_COST: usize = 254;

/// 找到一条连通画面三边的路径，得到背景容差的上界。每步代价和区域生长相同，
/// 绕路即使能更早到达，也不会提前丢掉前景。仅用于无需返回背景的干净画面。
fn backdrop_cost(f: &Field, x: usize, y: usize) -> usize {
    let (w, h) = (f.view.width, f.view.height);
    let start = y * w + x;
    let seed = f.px(start);
    let ray = |from: usize, step: isize, len: usize| {
        let (mut prev, mut cost) = (f.px(from), 0);
        for k in 1..=len {
            let p = f.px(from.wrapping_add_signed(step * k as isize));
            cost = cost.max(diff(prev, p)).max(diff(seed, p) / 2);
            prev = p;
        }
        cost
    };
    let row = w as isize;
    let mut sides = [
        (ray(start, -1, x), y * w, row, y, h),
        (ray(start, 1, w - 1 - x), y * w + w - 1, row, y, h),
        (ray(start, -row, y), x, 1, x, w),
        (ray(start, row, h - 1 - y), (h - 1) * w + x, 1, x, w),
    ];
    sides.sort_unstable_by_key(|s| s.0);
    // 多色图标可能挡住两条直线。从最容易到达的那条边沿边走到两角，也能连通三边。
    let (cost, at, step, pos, len) = sides[0];
    if cost == sides[2].0 {
        return cost;
    }
    let along = cost
        .max(ray(at, -step, pos))
        .max(ray(at, step, len - 1 - pos));
    sides[2].0.min(along)
}

/// 一个候选区域。
pub struct Level {
    /// 选区由代价不超过它的像素组成。
    pub cost: u8,
    /// 平台有多宽，越大越像一个完整物体。
    pub score: f32,
}

/// 正在进行的分割。每个像素记着「从种子走到这里至少要多大容差」，各层天然嵌套。
pub struct Picker {
    cost: Vec<u8>,
    later: Vec<Vec<u32>>,
    front: Vec<u32>,
    at: usize,
    colors: Vec<Px>,
    /// 框选：层数越往后，留下的物体越小。
    pub boxed: bool,
    /// 只找物体时，到这个容差后可以放弃背景。普通点选仍需保留背景层。
    pub backdrop: Option<usize>,
    /// 每档容差结束时已连通的外框，取历史层时不用重扫整张代价图。
    reached: Bounds,
    bounds: Vec<Bounds>,
    /// 当前平台：起点容差与面积。
    start: usize,
    base: usize,
    /// 淹到当前容差之前、以及到此刻的面积。
    before: usize,
    area: usize,
    pub levels: Vec<Level>,
    pub best: usize,
}

fn pack(x: usize, y: usize) -> u32 {
    (y << 16 | x) as u32
}

impl Picker {
    fn new(f: &Field, seeds: impl Iterator<Item = (usize, usize)>, boxed: bool) -> Self {
        let (w, h) = (f.view.width, f.view.height);
        let mut cost = vec![UNREACHED; w * h];
        let mut front = Vec::new();
        for (x, y) in seeds {
            if cost[y * w + x] != 0 {
                cost[y * w + x] = 0;
                front.push(pack(x, y));
            }
        }
        Self {
            cost,
            later: vec![Vec::new(); MAX_COST + 1],
            front,
            at: 0,
            colors: Vec::new(),
            boxed,
            backdrop: None,
            reached: Bounds {
                x0: w,
                y0: h,
                x1: 0,
                y1: 0,
            },
            bounds: Vec::with_capacity(MAX_COST + 1),
            start: 0,
            base: 0,
            before: 0,
            area: 0,
            levels: Vec::new(),
            best: 0,
        }
    }

    /// 点选。找到第一个明确的物体就停，不会把整个桌面淹一遍。
    pub fn click(f: &mut Field, x: usize, y: usize, foreground: bool) -> Option<Self> {
        f.prepare(around(&f.view, x, y, 8));
        let (x, y) = anchor(f, x, y);
        let backdrop = foreground.then(|| {
            if f.smooth.noise == 0 {
                backdrop_cost(f, x, y)
            } else {
                // 平滑按块惰性计算，跳过跨整幅画面的探测。
                MAX_COST + 1
            }
        });
        if backdrop == Some(0) {
            return None;
        }
        let mut p = Self::new(f, std::iter::once((x, y)), false);
        p.backdrop = backdrop;
        p.colors.push(f.px(y * f.view.width + x));
        p.search(f);
        Some(p)
    }

    /// 框选：`f` 只含框内画面，从四边往里淹，淹不到的就是物体。
    pub fn boxed(f: &mut Field) -> Self {
        let (w, h) = (f.view.width, f.view.height);
        let ring = (0..w)
            .flat_map(|x| [(x, 0), (x, h - 1)])
            .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
        let mut p = Self::new(f, ring, true);
        // 框边的主要颜色当背景样本（沿用原算法「多样本取最近」的思路）。
        let mut palette: Vec<(Px, usize)> = Vec::new();
        for &s in &p.front {
            let c = f.px((s >> 16) as usize * w + (s & 0xFFFF) as usize);
            if let Some(hit) = palette.iter_mut().find(|e| diff(e.0, c) <= 12) {
                hit.1 += 1;
            } else if palette.len() < 64 {
                palette.push((c, 1));
            }
        }
        // 占比不到 2% 的零星颜色可能属于物体，不算背景。
        for &(c, n) in &palette {
            if n * 50 >= p.front.len() && p.colors.len() < 12 {
                p.colors.push(c);
            }
        }
        while p.advance(f) {}
        p
    }

    /// 一直淹到出现足够明确的物体；都不明确就看完全部容差再选最好的。
    fn search(&mut self, f: &mut Field) {
        while self.advance(f) {
            if self.levels[self.best].score >= 1.0 {
                break;
            }
        }
    }

    /// 继续淹到下一个候选区域，没有更多时返回 `false`。滚轮向外换层时调用。
    pub fn advance(&mut self, f: &mut Field) -> bool {
        let found = self.levels.len();
        while self.at <= MAX_COST {
            // 先让面积突增前的平台正常结算，再跳过必定是背景的剩余容差。
            if self.base == 0 && self.backdrop.is_some_and(|t| self.at >= t) {
                return false;
            }
            if self.front.is_empty() {
                self.front = std::mem::take(&mut self.later[self.at]);
            }
            let mut next = Vec::new();
            while !self.front.is_empty() {
                if f.view.stopped() {
                    return false;
                }
                self.spread(f, &mut next);
                std::mem::swap(&mut self.front, &mut next);
                next.clear();
                // 面积突然变大，说明从这个容差起漏到外面去了，上一段平台到此为止。
                if self.base > 0 && self.area > self.base + self.base / 6 + 8 {
                    self.close(f, self.at);
                    self.base = 0;
                    if self.levels.len() > found || self.backdrop.is_some_and(|t| self.at >= t) {
                        return self.levels.len() > found;
                    }
                }
            }
            if self.base == 0 {
                self.start = self.at;
                self.base = self.area;
            }
            self.before = self.area;
            self.bounds.push(self.reached);
            self.at += 1;
        }
        if self.base > 0 {
            self.close(f, MAX_COST + 1);
            self.base = 0;
        }
        self.levels.len() > found
    }

    /// 处理一圈前沿。同代价的放进 `next`，更贵的留到以后。
    fn spread(&mut self, f: &mut Field, next: &mut Vec<u32>) {
        let (w, h, t) = (f.view.width, f.view.height, self.at);
        for k in 0..self.front.len() {
            let (x, y) = (
                (self.front[k] & 0xFFFF) as usize,
                (self.front[k] >> 16) as usize,
            );
            let i = y * w + x;
            if self.cost[i] as usize != t {
                continue;
            }
            self.area += 1;
            let b = &mut self.reached;
            b.x0 = b.x0.min(x);
            b.y0 = b.y0.min(y);
            b.x1 = b.x1.max(x + 1);
            b.y1 = b.y1.max(y + 1);
            f.touch(x, y);
            let p = f.px(i);
            for (ok, j, s) in [
                (x > 0, i.wrapping_sub(1), pack(x, y).wrapping_sub(1)),
                (x + 1 < w, i + 1, pack(x + 1, y)),
                (y > 0, i.wrapping_sub(w), pack(x, y).wrapping_sub(1 << 16)),
                (y + 1 < h, i + w, pack(x, y + 1)),
            ] {
                if !ok || self.cost[j] as usize <= t {
                    continue;
                }
                let q = f.px(j);
                let mut far = 255;
                for &c in &self.colors {
                    far = far.min(diff(c, q));
                }
                // 相邻差管清晰的边，离种子颜色的距离管模糊的边。
                let c = diff(p, q).max(far / 2).max(t);
                if c < self.cost[j] as usize && c <= MAX_COST {
                    self.cost[j] = c as u8;
                    if c == t {
                        next.push(s);
                    } else {
                        self.later[c].push(s);
                    }
                }
            }
        }
    }

    /// 一段平台结束，够大够稳就记为候选。
    fn close(&mut self, f: &Field, end: usize) {
        let total = self.cost.len();
        let floor = 1.0 + f.smooth.noise as f32;
        let score = ((end as f32 + floor) / (self.start as f32 + floor)).ln();
        let small = if self.boxed {
            total / 20
        } else {
            24 + 40 * f.smooth.noise.min(1)
        };
        if self.base < small || (score < 0.25 && end <= MAX_COST) {
            return;
        }
        // 取平台三分之二处：越过抗锯齿和模糊边，离漏出去的位置又还有余量。
        let cost = ((self.start + end * 2 - 2) / 3) as u8;
        let b = self.bounds[cost as usize];
        let sides = (b.x0 == 0) as u8
            + (b.y0 == 0) as u8
            + (b.x1 == f.view.width) as u8
            + (b.y1 == f.view.height) as u8;
        // 点选时贴着三条边以上的是背景；框选时淹没整个框等于什么也没选到。都不当默认。
        let backdrop = if self.boxed {
            self.before * 20 > total * 19
        } else {
            sides >= 3
        };
        let score = if backdrop { 0.0 } else { score };
        if self.levels.get(self.best).is_some_and(|b| score > b.score) {
            self.best = self.levels.len();
        }
        self.levels.push(Level { cost, score });
    }

    /// 这一层是整片背景，不像一个物体。
    pub fn is_backdrop(&self, level: usize) -> bool {
        self.levels[level].score == 0.0
    }

    /// 某一层的外框。
    pub fn bounds(&self, level: usize) -> Bounds {
        self.bounds[self.levels[level].cost as usize]
    }

    /// 取某一层的选区并填掉内部的洞（文字、图标、针孔）；框选时取没被淹到的部分。
    pub fn mask(&self, w: usize, level: usize) -> Mask {
        let t = self.levels[level].cost;
        let b = if self.boxed {
            Bounds {
                x0: 0,
                y0: 0,
                x1: w,
                y1: self.cost.len() / w,
            }
        } else {
            self.bounds(level)
        };
        let mut m = Mask {
            x: b.x0 as i32 - PAD as i32,
            y: b.y0 as i32 - PAD as i32,
            width: b.x1 - b.x0 + PAD * 2,
            height: b.y1 - b.y0 + PAD * 2,
            data: Vec::new(),
        };
        m.data = vec![0; m.width * m.height];
        for y in b.y0..b.y1 {
            let row = (y - b.y0 + PAD) * m.width + PAD;
            for x in b.x0..b.x1 {
                m.data[row + x - b.x0] = ((self.cost[y * w + x] <= t) != self.boxed) as u8;
            }
        }
        m.fill_holes();
        if self.boxed {
            m.keep_large();
        }
        m
    }
}
