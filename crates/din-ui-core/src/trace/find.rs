//! 在画面里找出点中或滑过的物体，换成可以画的轮廓。

use din_core::{PhysicalPoint, PhysicalRect};
use din_segment::{merge, Cutout, Object, View};

use super::sweep::along;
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
        self.rings.len() == other.rings.len()
            && near(a.x, b.x)
            && near(a.y, b.y)
            && near(a.right(), b.right())
            && near(a.bottom(), b.bottom())
    }
}

/// `path` 只有一点是点选，多于一点就把滑过的物体并成一个。`frame` 是画面在桌面上的位置。
pub fn find(view: View, frame: PhysicalRect, path: &[PhysicalPoint], limit: Limit) -> Found {
    let mut parts = along(view, frame, path, limit);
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

/// 描出一层物体的边缘，全在范围外面时返回 `None`。
fn outline(mut c: Cutout, frame: PhysicalRect, limit: Limit) -> Option<Outline> {
    if limit.clip != frame {
        for (i, a) in c.alpha.iter_mut().enumerate() {
            let x = frame.x + c.x + (i % c.width) as i32;
            let y = frame.y + c.y + (i / c.width) as i32;
            if !limit.clip.contains(PhysicalPoint::new(x, y)) {
                *a = 0;
            }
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
