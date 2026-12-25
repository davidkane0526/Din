//! 点一下，给出点中的物体：从里到外几层，和最像完整物体的那一层。
//!
//! 先从外往里淹（[`crate::island`]），图标、贴纸这类里面颜色杂的物体靠它；
//! 再从点中的颜色往外长（[`Selector`]），大块的面和显微图里的薄片靠它。两边的结果合成一串。

use crate::field::Field;
use crate::flake::flake;
use crate::island::{best, islands, spread, Island};
use crate::mask::{Mask, PAD};
use crate::matte::{matte, Cutout};
use crate::selector::Selector;
use crate::view::{Bounds, View};

/// 先在多大的范围里找（半边长，按 100% 缩放算），再放大到三倍找一遍。
const HALF: f32 = 54.0;
/// 图标之间、图标和文字之间粘着的细脖子有多粗。
const NECK: f32 = 2.0;
/// 清楚到不用再看外面更大的。
const CLEAR: f32 = 0.4;
/// 像样，可以当默认；勉强，只留作别的层。
const GOOD: f32 = 0.05;
const FAIR: f32 = 0.03;
/// 往外最多再找几层大块的面。
const WIDER: usize = 2;

/// 一层物体。
pub struct Object {
    pub cut: Cutout,
    size: usize,
}

/// 找出 `(x, y)` 所在的物体，从小到大排；后一项是最像完整物体的那一层。
/// `scale` 是屏幕缩放，`image` 决定要不要连抠好的图一起给。
pub fn objects(view: View, x: usize, y: usize, scale: f32, image: bool) -> (Vec<Object>, usize) {
    let mut found: Vec<Object> = Vec::new();
    if x >= view.width || y >= view.height || view.stopped() {
        return (found, 0);
    }
    let flake = flake(view, x, y, image);
    let mut main = None;
    let mut all: Vec<Island> = Vec::new();
    for k in [1.0, 3.0] {
        let half = (HALF * scale * k) as usize;
        // 已经找到像样的，外面几层看个大概就行。
        let brushes = if main.is_some() || flake.is_some() {
            1..=1
        } else {
            1..=3
        };
        let neck = ((NECK * scale).round() as usize).max(3);
        let mut more = islands(view, (x, y), half, neck, brushes);
        if let Some(i) = best(&more).filter(|&i| more[i].quality >= GOOD) {
            // 近处已经有清清楚楚的一个，就不换成外面更大的。
            let better = |m: &Island| m.quality < CLEAR && more[i].score > m.score;
            if main.as_ref().is_none_or(better) {
                all.extend(main.replace(more.swap_remove(i)));
            }
        }
        // 放大范围后又找到一遍的不再留。
        more.retain(|m| {
            let again = |o: &Island| o.size * 100 >= m.size * 95 && m.size * 100 >= o.size * 95;
            m.quality >= FAIR && !all.iter().chain(&main).any(again)
        });
        all.append(&mut more);
    }
    let pick = main.is_some();
    all.splice(0..0, main);
    if let Some(first) = all.first() {
        let mut field = Field::new(view, first.middle(&view), 25);
        found.extend(all.iter().map(|i| Object {
            cut: matte(&mut field, &i.mask, image),
            size: i.size,
        }));
    }
    let mut pick = pick.then_some(0);
    // 干净的界面图上再补几层大块的面；带噪声的画面算起来慢，没找到时才用。
    let again = flake.is_none() && (pick.is_none() || Field::near(view, x, y).smooth.noise == 0);
    if let Some(mut s) = again.then(|| Selector::foreground(view, x, y)).flatten() {
        for depth in 0..=WIDER {
            if s.is_backdrop() || view.stopped() {
                break;
            }
            let clear = s.is_clear();
            let cut = s.cutout(view, image);
            let size = cut.alpha.iter().filter(|&&a| a > 127).count();
            // 两块紧贴的矩形也会被外圈包成一个，点选先取其中一块，滚轮仍能取整条。
            let tile = depth == 0
                && pick.is_some()
                && cut.contains(x as i32, y as i32)
                && is_tile(&found[0].cut, s.bounds(view), size);
            if clear && (pick.is_none() || tile) {
                pick = Some(found.len());
            }
            found.push(Object { cut, size });
            if depth == WIDER || !s.grow(view) {
                break;
            }
        }
    }
    if let Some(cut) = flake {
        let size = cut.alpha.iter().filter(|&&a| a > 127).count();
        pick = Some(found.len());
        found.push(Object { cut, size });
    }
    if found.is_empty() {
        return (found, 0);
    }
    nest(found, pick.unwrap_or(0))
}

/// 只拆长条中三边对齐、面积相近的实心矩形，避免把多色图标或细装饰线当作独立按钮。
fn is_tile(outer: &Cutout, b: Bounds, size: usize) -> bool {
    let (w, h) = (outer.width - 2, outer.height - 2);
    if outer.soft || w.max(h) < 2 * w.min(h) || size != (b.x1 - b.x0) * (b.y1 - b.y0) {
        return false;
    }
    if size * 3 < w * h || size * 3 > w * h * 2 {
        return false;
    }
    let (x, y) = ((outer.x + 1) as usize, (outer.y + 1) as usize);
    let aligned = if w > h {
        b.y0 == y && b.y1 == y + h && (b.x0 == x || b.x1 == x + w)
    } else {
        b.x0 == x && b.x1 == x + w && (b.y0 == y || b.y1 == y + h)
    };
    aligned
        && outer
            .alpha
            .chunks_exact(outer.width)
            .skip(1)
            .take(h)
            .all(|row| row[1..=w].iter().all(|&a| a > 127))
}

/// 以 `pick` 为准，只留层层相套又看得出差别的。
fn nest(all: Vec<Object>, pick: usize) -> (Vec<Object>, usize) {
    let mut left: Vec<Object> = all;
    let main = left.swap_remove(pick);
    left.sort_by_key(|o| o.size);
    let at = left.partition_point(|o| o.size < main.size);
    let outer = left.split_off(at);
    let mut chain = vec![main];
    for o in left.into_iter().rev() {
        if chain[0].covers(&o) {
            chain.insert(0, o);
        }
    }
    let pick = chain.len() - 1;
    for o in outer {
        if o.covers(&chain[chain.len() - 1]) {
            chain.push(o);
        }
    }
    (chain, pick)
}

impl Object {
    /// 基本包住 `inner`，而且明显更大。
    pub fn covers(&self, inner: &Self) -> bool {
        if inner.size * 100 >= self.size * 88 {
            return false;
        }
        let (o, i) = (&self.cut, &inner.cut);
        let (mut shared, mut all) = (0, 0);
        for (y, row) in i.alpha.chunks_exact(i.width).enumerate() {
            let yy = y as i32 + i.y - o.y;
            let on = yy >= 0 && yy < o.height as i32;
            for (x, _) in row.iter().enumerate().filter(|(_, &a)| a > 127) {
                let xx = x as i32 + i.x - o.x;
                let on = on && xx >= 0 && xx < o.width as i32;
                all += 1;
                shared += (on && o.alpha[yy as usize * o.width + xx as usize] > 127) as usize;
            }
        }
        shared * 100 >= all * 92
    }
}

/// 合并后算同一个物体的缝隙有多宽，按 100% 缩放算。
const GAP: f32 = 2.0;

/// 把几个物体并成一个：相邻处的细缝和中间的洞都填上，只剩外面一圈。
pub fn merge(view: View, parts: &[&Cutout], scale: f32) -> Option<Cutout> {
    let gap = (GAP * scale).round().max(1.0) as usize;
    let pad = (PAD + gap) as i32;
    let x0 = parts.iter().map(|c| c.x).min()? - pad;
    let y0 = parts.iter().map(|c| c.y).min()? - pad;
    let x1 = parts.iter().map(|c| c.x + c.width as i32).max()? + pad;
    let y1 = parts.iter().map(|c| c.y + c.height as i32).max()? + pad;
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut data = vec![0u8; w * h];
    for c in parts {
        for (y, row) in c.alpha.chunks_exact(c.width).enumerate() {
            let at = ((c.y - y0) as usize + y) * w + (c.x - x0) as usize;
            for (to, &a) in data[at..].iter_mut().zip(row) {
                *to |= (a > 127) as u8;
            }
        }
    }
    let data = spread(&spread(&data, w, h, gap, true), w, h, gap, false);
    let mut mask = Mask {
        x: x0,
        y: y0,
        width: w,
        height: h,
        data,
    };
    mask.fill_holes();
    let on = |v: i32, max: usize| v.clamp(0, max as i32) as usize;
    let near = Bounds {
        x0: on(x0, view.width),
        y0: on(y0, view.height),
        x1: on(x1, view.width),
        y1: on(y1, view.height),
    };
    Some(matte(&mut Field::new(view, near, 25), &mask, false))
}
