//! 在画面里找出点中或滑过的物体，换成可以画的轮廓。

use din_core::{PhysicalPoint, PhysicalRect};
use din_segment::{merge, objects, Cutout, Object, View};

use crate::canvas::Ring;

/// 画在什么范围里，按多大的屏幕缩放取顶点。
#[derive(Clone, Copy)]
pub struct Limit {
    pub clip: PhysicalRect,
    pub scale: f32,
}

/// 一层轮廓：几圈首尾相接的顶点，和每段的弯曲控制点。
pub struct Outline {
    pub rings: Vec<Ring>,
    bounds: PhysicalRect,
}

/// 找到的物体，由内到外几层；`level` 是默认画的那一层。
#[derive(Default)]
pub struct Found {
    pub outlines: Vec<Outline>,
    pub level: usize,
}

impl Outline {
    /// 看上去是同一圈。
    pub fn same(&self, other: &Self) -> bool {
        let (a, b) = (self.bounds, other.bounds);
        let near = |a: i32, b: i32| (a - b).abs() <= 3;
        near(a.x, b.x)
            && near(a.y, b.y)
            && near(a.right(), b.right())
            && near(a.bottom(), b.bottom())
    }
}

/// 滑动时最多认几处，一次同时算几处。
const MOST: usize = 12;
const AT_ONCE: usize = 3;

/// `path` 只有一点是点选，多于一点就把滑过的物体并成一个。`frame` 是画面在桌面上的位置。
pub fn find(view: View, frame: PhysicalRect, path: &[PhysicalPoint], limit: Limit) -> Found {
    let mut parts = along(view, frame, path, limit);
    // 滑出物体时会带上整片底色，有别的可选就不要它。
    let spans = |(o, best): &(Vec<Object>, usize)| {
        let c = &o[*best].cut;
        c.width * 100 >= frame.width as usize * 95 || c.height * 100 >= frame.height as usize * 95
    };
    if !parts.iter().all(spans) {
        parts.retain(|p| !spans(p));
    }
    let mut cuts = Vec::new();
    let mut level = 0;
    if parts.len() == 1 {
        let (layers, best) = parts.remove(0);
        level = best;
        cuts.extend(layers.into_iter().map(|o| Some(o.cut)));
    } else {
        // 各处一起往里、往外换层，已经到头的留在原处。
        let inner = parts.iter().map(|p| p.1).max().unwrap_or(0) as i32;
        let outer = parts.iter().map(|p| p.0.len() - 1 - p.1).max();
        for step in -inner..=outer.map_or(-1, |n| n as i32) {
            let at = |(o, best): &(Vec<Object>, usize)| {
                (*best as i32 + step).clamp(0, o.len() as i32 - 1) as usize
            };
            let picks: Vec<&Cutout> = parts.iter().map(|p| &p.0[at(p)].cut).collect();
            cuts.push(merge(view, &picks, limit.scale));
        }
        level += inner as usize;
    }
    let mut found = Found::default();
    for (i, cut) in cuts.into_iter().enumerate() {
        let line = cut.and_then(|c| outline(c, frame, limit));
        // 裁到选区以后可能和里面一层一样，或者什么也不剩。
        let line = line.filter(|l| found.outlines.last().is_none_or(|o| !o.same(l)));
        found.outlines.extend(line);
        if i == level {
            found.level = found.outlines.len().saturating_sub(1);
        }
    }
    found
}

/// 沿路取点，已经包在找到的物体里的不再算。
fn along(
    view: View,
    frame: PhysicalRect,
    path: &[PhysicalPoint],
    limit: Limit,
) -> Vec<(Vec<Object>, usize)> {
    let scale = limit.scale;
    let mut seeds: Vec<(i32, i32)> = Vec::new();
    let inside = |p: &&PhysicalPoint| frame.contains(**p) && limit.clip.contains(**p);
    for p in path.iter().filter(inside) {
        let at = (p.x - frame.x, p.y - frame.y);
        let step = (8.0 * scale) as i32;
        let far = |s: &(i32, i32)| (s.0 - at.0).abs().max((s.1 - at.1).abs()) >= step;
        if seeds.last().is_none_or(far) {
            seeds.push(at);
        }
    }
    let mut parts: Vec<(Vec<Object>, usize)> = Vec::new();
    let mut tried = 0;
    while !seeds.is_empty() && tried < MOST {
        // 一批取散开的几处，挨着的多半是同一个物体。
        let gap = seeds.len().div_ceil(AT_ONCE);
        let batch: Vec<(i32, i32)> = seeds.iter().step_by(gap).copied().collect();
        tried += batch.len();
        seeds.retain(|s| !batch.contains(s));
        let look = |(x, y): (i32, i32)| objects(view, x as usize, y as usize, scale, false);
        let new = std::thread::scope(|s| {
            let rest: Vec<_> = batch[1..]
                .iter()
                .map(|&p| s.spawn(move || look(p)))
                .collect();
            let first = look(batch[0]);
            let rest = rest.into_iter().filter_map(|t| t.join().ok());
            std::iter::once(first).chain(rest).collect::<Vec<_>>()
        });
        parts.extend(new.into_iter().filter(|(o, _)| !o.is_empty()));
        seeds.retain(|&(x, y)| !parts.iter().any(|(o, best)| o[*best].cut.contains(x, y)));
    }
    parts
}

/// 描出一层物体的边缘，全在范围外面时返回 `None`。
fn outline(mut c: Cutout, frame: PhysicalRect, limit: Limit) -> Option<Outline> {
    for (i, a) in c.alpha.iter_mut().enumerate() {
        let x = frame.x + c.x + (i % c.width) as i32;
        let y = frame.y + c.y + (i / c.width) as i32;
        if !limit.clip.contains(PhysicalPoint::new(x, y)) {
            *a = 0;
        }
    }
    let to_px = |v: f32, from: i32, len: u32| from + (v.round() as i32).clamp(0, len as i32 - 1);
    let to_pt = |p: din_segment::Pt| {
        PhysicalPoint::new(
            to_px(p.0, frame.x, frame.width),
            to_px(p.1, frame.y, frame.height),
        )
    };
    let mut rings: Vec<Ring> = Vec::new();
    // 高分屏上控点画得大，顶点也要相应稀一些。
    for ring in c.curves(2.5 * limit.scale) {
        let (mut points, controls): (Vec<_>, Vec<_>) = ring
            .into_iter()
            .map(|(p, ctrl)| (to_pt(p), ctrl.map(to_pt)))
            .unzip();
        if points.len() > 1 {
            points.extend(points.first().copied());
            rings.push((points, controls));
        }
    }
    let all = || rings.iter().flat_map(|r| &r.0);
    let bounds = PhysicalRect::from_ltrb(
        all().map(|p| p.x).min()?,
        all().map(|p| p.y).min()?,
        all().map(|p| p.x).max()?,
        all().map(|p| p.y).max()?,
    );
    Some(Outline { rings, bounds })
}
