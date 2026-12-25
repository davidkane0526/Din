//! 从外往里淹：点一下，找出被一圈清晰边缘围住的东西，不管里面有几种颜色。
//!
//! 图标、贴纸这类物体里外颜色都杂，从点中的颜色往外长只能得到其中一块。
//! 反过来从四周往里淹：壁纸、底色是渐变的，相邻像素差得少，一路淹得过去；
//! 淹到物体的边缘被挡住，剩下没淹到的就是物体。

use std::ops::RangeInclusive;

use crate::mask::{Mask, PAD};
use crate::view::{around, diff, Bounds, Px, View};

/// 一个候选物体。
pub(crate) struct Island {
    pub mask: Mask,
    /// 掩膜坐标的外框，和像素数。
    pub frame: Bounds,
    pub size: usize,
    /// 0 到 1：形状规整、整圈边缘都清楚的接近 1。
    pub quality: f32,
    /// 质量加上大小，用来挑默认的那个：同样清楚时要完整的，不要里面的一小块。
    pub score: f32,
}

/// 依次试的容差。
const STEPS: [u8; 19] = [
    1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 19, 24, 30, 38, 48, 62, 84, 120, 170,
];

/// 点在缝里或边缘外时，在多远以内找物体。
const NEAR: usize = 9;

/// 局部画面里每个像素要多大容差才淹得到。
struct Flood {
    area: Bounds,
    w: usize,
    h: usize,
    cost: Vec<u8>,
}

/// 半径 `r` 的圆形邻域里取最大（或最小）值。
pub(crate) fn spread(v: &[u8], w: usize, h: usize, r: usize, max: bool) -> Vec<u8> {
    if r == 0 {
        return v.to_vec();
    }
    // 同一偏移只裁一次边界，整段连续像素一起比较，仍用原来的圆形邻域。
    let mut out = v.to_vec();
    let r = r as isize;
    for dy in -r..=r {
        for dx in -r..=r {
            if (dx == 0 && dy == 0) || dx * dx + dy * dy > r * r + r / 2 {
                continue;
            }
            let len = w.saturating_sub(dx.unsigned_abs());
            let rows = h.saturating_sub(dy.unsigned_abs());
            if len == 0 || rows == 0 {
                continue;
            }
            let from = dy.max(0) as usize * w + dx.max(0) as usize;
            let to = (-dy).max(0) as usize * w + (-dx).max(0) as usize;
            for y in 0..rows {
                let src = &v[from + y * w..][..len];
                let dst = &mut out[to + y * w..][..len];
                for (p, &q) in dst.iter_mut().zip(src) {
                    *p = if max { (*p).max(q) } else { (*p).min(q) };
                }
            }
        }
    }
    out
}

impl Flood {
    fn new(view: &View, area: Bounds, brush: usize) -> Self {
        let (w, h) = (area.x1 - area.x0, area.y1 - area.y0);
        let px = |x: usize, y: usize| {
            let i = ((y + area.y0) * view.width + x + area.x0) * 4;
            let p = &view.bgra[i..i + 3];
            [p[0] as u16, p[1] as u16, p[2] as u16]
        };
        let mut step = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let p = px(x, y);
                let left = if x > 0 { diff(p, px(x - 1, y)) } else { 0 };
                let up = if y > 0 { diff(p, px(x, y - 1)) } else { 0 };
                step[y * w + x] = left.max(up).min(254) as u8;
            }
        }
        let step = spread(&step, w, h, brush, true);
        let mut cost = vec![255u8; w * h];
        let mut later: Vec<Vec<u32>> = vec![Vec::new(); 255];
        let ring = (0..w)
            .flat_map(|x| [x, (h - 1) * w + x])
            .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
        for i in ring {
            if cost[i] != 0 {
                cost[i] = 0;
                later[0].push(i as u32);
            }
        }
        for t in 0..255 {
            while let Some(i) = later[t].pop() {
                let i = i as usize;
                if cost[i] as usize != t {
                    continue;
                }
                let x = i % w;
                for (ok, j) in [
                    (x > 0, i.wrapping_sub(1)),
                    (x + 1 < w, i + 1),
                    (i >= w, i.wrapping_sub(w)),
                    (i + w < w * h, i + w),
                ] {
                    if !ok {
                        continue;
                    }
                    let c = step[j].max(t as u8);
                    if c < cost[j] {
                        cost[j] = c;
                        later[c as usize].push(j as u32);
                    }
                }
            }
        }
        let cost = spread(&cost, w, h, brush, false);
        Self { area, w, h, cost }
    }

    /// 容差为 `t` 时没淹到、又挨着 `(x, y)` 的那几块，填好洞。`near` 是找多远以内的。
    fn left(&self, t: u8, x: usize, y: usize, near: usize) -> Option<(Mask, u8)> {
        let w = self.w;
        let mut seen = vec![false; w * self.h];
        let (cx, cy) = (x - self.area.x0, y - self.area.y0);
        let mut todo = Vec::new();
        for y in cy.saturating_sub(near)..(cy + near + 1).min(self.h) {
            for x in cx.saturating_sub(near)..(cx + near + 1).min(w) {
                todo.push(y * w + x);
            }
        }
        todo.retain(|&i| self.cost[i] > t);
        for &i in &todo {
            seen[i] = true;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (w, self.h, 0, 0);
        let mut next = u8::MAX;
        while let Some(i) = todo.pop() {
            next = next.min(self.cost[i]);
            let (x, y) = (i % w, i / w);
            (x0, x1) = (x0.min(x), x1.max(x + 1));
            (y0, y1) = (y0.min(y), y1.max(y + 1));
            // 最外一圈总是淹到的，不会越界。
            for j in [i - 1, i + 1, i - w, i + w] {
                if self.cost[j] > t && !seen[j] {
                    seen[j] = true;
                    todo.push(j);
                }
            }
        }
        if x0 >= x1 {
            return None;
        }
        let (width, height) = (x1 - x0 + PAD * 2, y1 - y0 + PAD * 2);
        let mut data = vec![0; width * height];
        for y in y0..y1 {
            let row = (y - y0 + PAD) * width + PAD;
            for x in x0..x1 {
                data[row + x - x0] = seen[y * w + x] as u8;
            }
        }
        let mut m = Mask {
            x: (self.area.x0 + x0) as i32 - PAD as i32,
            y: (self.area.y0 + y0) as i32 - PAD as i32,
            width,
            height,
            data,
        };
        m.fill_holes();
        Some((m, next))
    }
}

impl Mask {
    /// 每个像素到最近的 `value` 像素有多远，按 3 / 4 近似的欧氏距离，封顶 255。
    fn distance(&self, value: u8) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let mut d: Vec<u8> = self
            .data
            .iter()
            .map(|&v| if v == value { 0 } else { 255 })
            .collect();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                if d[i] == 0 {
                    continue;
                }
                let near = (d[i - 1].min(d[i - w])).saturating_add(3);
                d[i] = d[i]
                    .min(near)
                    .min(d[i - w - 1].min(d[i - w + 1]).saturating_add(4));
            }
        }
        for y in (1..h - 1).rev() {
            for x in (1..w - 1).rev() {
                let i = y * w + x;
                if d[i] == 0 {
                    continue;
                }
                let near = (d[i + 1].min(d[i + w])).saturating_add(3);
                d[i] = d[i]
                    .min(near)
                    .min(d[i + w - 1].min(d[i + w + 1]).saturating_add(4));
            }
        }
        d
    }

    /// 断开细脖子，只留 `(x, y)` 所在的一块；点在缝里时取旁边最近的。`depth` 是到边缘的距离。
    fn without_necks(&self, depth: &[u8], x: usize, y: usize, neck: usize) -> Option<Self> {
        let deep = (neck * 3) as u8;
        let mut core = Mask {
            data: depth.iter().map(|&d| (d > deep) as u8).collect(),
            ..*self
        };
        let w = self.width;
        // 画面坐标换到掩膜里；点可能在外框外面一点。
        let (x, y) = (x as i32 - self.x, y as i32 - self.y);
        let mut start = None;
        let mut best = neck * 3 + NEAR * 2 + 1;
        // 距离至少是横纵偏移较大值的三倍，只在可能命中的小方块里找。
        let r = (best / 3) as i32;
        for yy in (y - r).max(0)..=(y + r).min(self.height as i32 - 1) {
            for xx in (x - r).max(0)..=(x + r).min(w as i32 - 1) {
                let i = yy as usize * w + xx as usize;
                let (dx, dy) = (x.abs_diff(xx) as usize, y.abs_diff(yy) as usize);
                let d = dx.max(dy) * 3 + dx.min(dy);
                if d < best && core.data[i] != 0 {
                    best = d;
                    start = Some(i);
                }
            }
        }
        core.repaint(start?, 1, 2);
        let back = core.distance(2);
        let kept = self.data.iter().zip(&back);
        Some(Mask {
            data: kept
                .map(|(&v, &d)| (v != 0 && d <= deep + 4) as u8)
                .collect(),
            ..*self
        })
    }

    /// 边上多带进来的一两个像素去掉：看着更像外面，不像里面的，就不算物体。
    fn tighten(&mut self, view: &View, size: usize) {
        let w = self.width;
        let mut drop = Vec::new();
        for _ in 0..2 {
            let from = drop.len();
            for (i, _) in self.data.iter().enumerate().filter(|(_, &v)| v != 0) {
                if [i - 1, i + 1, i - w, i + w]
                    .iter()
                    .all(|&j| self.data[j] != 0)
                {
                    continue;
                }
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                let here = self.px(view, x, y);
                let more = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| {
                        let out = self.data[((y + dy) * w as i32 + x + dx) as usize] == 0;
                        out && {
                            let outer = diff(here, self.px(view, x + dx, y + dy));
                            let inner = diff(here, self.px(view, x - dx, y - dy));
                            outer * 2 < inner
                        }
                    });
                if more {
                    drop.push(i);
                }
            }
            if drop.len() == from {
                break;
            }
            for &i in &drop[from..] {
                self.data[i] = 0;
            }
        }
        // 细线条可能整个被当成边，那就不动。
        if drop.len() * 2 > size {
            for i in drop {
                self.data[i] = 1;
            }
        }
    }

    /// 掩膜坐标处的颜色，出了画面取最近的。
    fn px(&self, view: &View, x: i32, y: i32) -> Px {
        let x = (x + self.x).clamp(0, view.width as i32 - 1) as usize;
        let y = (y + self.y).clamp(0, view.height as i32 - 1) as usize;
        let p = &view.bgra[(y * view.width + x) * 4..][..3];
        [p[0] as u16, p[1] as u16, p[2] as u16]
    }

    /// 外框，画面坐标可以是负的，所以用掩膜自己的坐标。
    pub(crate) fn frame(&self) -> Option<(Bounds, usize)> {
        let w = self.width;
        let mut b = Bounds {
            x0: w,
            y0: usize::MAX,
            x1: 0,
            y1: 0,
        };
        let mut area = 0;
        for (y, row) in self.data.chunks_exact(w).enumerate() {
            let Some(l) = row.iter().position(|&v| v != 0) else {
                continue;
            };
            b.x0 = b.x0.min(l);
            b.x1 = b.x1.max(row.iter().rposition(|&v| v != 0).unwrap_or(l) + 1);
            b.y0 = b.y0.min(y);
            b.y1 = y + 1;
            area += row.iter().filter(|&&v| v != 0).count();
        }
        (area > 0).then_some((b, area))
    }

    /// 形状规整程度，和整圈边缘从弱到强排，排在一成、三成半的地方两侧差多少。
    fn looks(&self, view: &View, b: Bounds) -> (f32, [f32; 2]) {
        let w = self.width;
        let px = |x, y| self.px(view, x, y);
        let (mut crack, mut steps) = (0usize, [0usize; 256]);
        for y in b.y0..b.y1 {
            for x in b.x0..b.x1 {
                if self.data[y * w + x] == 0 {
                    continue;
                }
                for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if self.data[yy as usize * w + xx as usize] != 0 {
                        continue;
                    }
                    crack += 1;
                    let inner = px(x as i32 - dx, y as i32 - dy);
                    let outer = px(xx + dx, yy + dy);
                    steps[diff(inner, outer)] += 1;
                }
            }
        }
        let round = 2 * (b.x1 - b.x0 + b.y1 - b.y0);
        let at = |share: usize| {
            let mut left = crack * share / 100;
            let found = steps.iter().position(|&n| {
                let here = n > left;
                left -= n.min(left);
                here
            });
            found.unwrap_or(0) as f32
        };
        (round as f32 / crack.max(1) as f32, [at(10), at(35)])
    }
}

/// 在边长 `2 * half` 的一块里找点中的物体，从小到大排，差不多大的只留最好的。
/// 比 `neck` 的一半还细的脖子当作粘连，断开。
pub(crate) fn islands(
    view: View,
    (x, y): (usize, usize),
    half: usize,
    neck: usize,
    brushes: RangeInclusive<usize>,
) -> Vec<Island> {
    let area = around(&view, x, y, half);
    let mut all: Vec<Island> = Vec::new();
    // 刷子粗一些才能合上断开的边，细一些才能保住尖角和细柄，都试一遍再比。
    for brush in brushes {
        if view.stopped() {
            return Vec::new();
        }
        let flood = Flood::new(&view, area, brush);
        let mut last = usize::MAX;
        let mut next = 0;
        for t in STEPS {
            // 容差只增不减。当前连通块还没失去任何像素，下一档就不必再走一遍。
            if t < next {
                continue;
            }
            if view.stopped() {
                return Vec::new();
            }
            let Some((m, change)) = flood.left(t, x, y, neck * 2 + NEAR) else {
                break;
            };
            next = change;
            // 容差越大剩得越少，没变少就是同一块。
            let n = m.data.iter().filter(|&&v| v != 0).count();
            if n == last {
                continue;
            }
            last = n;
            let depth = m.distance(0);
            for neck in [neck, neck * 2] {
                let part = m.without_necks(&depth, x, y, neck);
                all.extend(part.and_then(|m| Island::new(&view, area, m, brush)));
            }
        }
    }
    all.sort_by_key(|i| std::cmp::Reverse(i.size));
    let mut out: Vec<Island> = Vec::new();
    let mut largest = usize::MAX;
    for i in all {
        if out.last().is_some() && i.size * 100 >= largest * 88 {
            if let Some(last) = out.last_mut().filter(|l| i.score > l.score) {
                *last = i;
            }
        } else {
            largest = i.size;
            out.push(i);
        }
    }
    out.reverse();
    out
}

/// 默认该选哪一个。
pub(crate) fn best(all: &[Island]) -> Option<usize> {
    (0..all.len()).max_by(|&a, &b| all[a].score.total_cmp(&all[b].score))
}

impl Island {
    /// 物体中间的一半，画面坐标。看有没有噪声时只看这里：
    /// 背后的壁纸再花，图标的边缘也是清晰的，不用平滑。
    pub fn middle(&self, view: &View) -> Bounds {
        let part = |at: i32, a: usize, b: usize, max: usize| {
            let quarter = (b - a) / 4;
            let on = |v: usize| (at + v as i32).clamp(0, max as i32) as usize;
            (on(a + quarter), on(b - quarter))
        };
        let (m, f) = (&self.mask, self.frame);
        let (x0, x1) = part(m.x, f.x0, f.x1, view.width);
        let (y0, y1) = part(m.y, f.y0, f.y1, view.height);
        Bounds { x0, y0, x1, y1 }
    }

    fn new(view: &View, area: Bounds, mut mask: Mask, brush: usize) -> Option<Self> {
        let (b, size) = mask.frame()?;
        // 碰到这块画面的边，说明还没和外面分开。
        const GAP: i32 = 2;
        let left = mask.x + b.x0 as i32 - GAP < area.x0 as i32;
        let top = mask.y + b.y0 as i32 - GAP < area.y0 as i32;
        let right = mask.x + b.x1 as i32 + GAP > area.x1 as i32;
        let bottom = mask.y + b.y1 as i32 + GAP > area.y1 as i32;
        if left || top || right || bottom || size < 60 {
            return None;
        }
        // 带细边框的控件在收边前反差更明显，阶梯状斜边则可能带进一圈底色。
        // 原先量不到反差时，再用收紧后的边缘量一次。
        let (round, mut steps) = mask.looks(view, b);
        mask.tighten(view, size);
        let (b, size) = mask.frame()?;
        if steps[0] == 0.0 {
            let refined = mask.looks(view, b).1;
            steps[0] = steps[0].max(refined[0]);
            steps[1] = steps[1].max(refined[1]);
        }
        // 权重按桌面上一百多个图标、五种点法拟合，留出四分之一验证过。
        let fill = size as f32 / ((b.x1 - b.x0) * (b.y1 - b.y0)) as f32;
        let clear = steps.map(|s| (s.clamp(1.0, 20.0) / 20.0).ln());
        let look = 2.8 * round.ln() + 2.2 * fill.ln() + 1.3 * clear[0] + 2.2 * clear[1];
        Some(Self {
            mask,
            frame: b,
            size,
            quality: look.exp(),
            score: look + (size as f32).ln() - 0.55 * brush as f32,
        })
    }
}
