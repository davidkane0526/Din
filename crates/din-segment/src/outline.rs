//! 从透明度取半值线（亚像素），再化简成少量顶点、拉直长边。

use crate::matte::Cutout;

/// 画面坐标，以左上角像素的左上角为原点。
pub type Pt = (f32, f32);

impl Cutout {
    /// 选区的矢量轮廓（含分开的几块），每条首尾相接，坐标与画面一致。
    pub fn outline(&self) -> Vec<Vec<Pt>> {
        // 平滑过的边缘本来就有起伏，化简可以松一点。
        let eps = if self.soft { 1.2 } else { 0.6 };
        let mut all = contours(self);
        // 一两个像素的碎块不值得画。
        all.retain(|p| p.len() > 12);
        all.iter()
            .map(|p| straighten(p, &simplify(p, eps), 12.0))
            .collect()
    }

    /// 适合手工调整的轮廓：顶点尽量少，弧线由每段的二次贝塞尔控制点补回来。
    /// 每一项是一个顶点，以及它到下一个顶点那一段的控制点（直段为空）。
    pub fn curves(&self, eps: f32) -> Vec<Vec<(Pt, Option<Pt>)>> {
        self.outline().iter().map(|p| bend(p, eps)).collect()
    }
}

/// 再化简一遍，长直边的两端原样留下，否则直边会歪向拐角里的顶点。每段弧与弦之间的有向面积不变，由此直接得出控制点偏多远。
pub(crate) fn bend(pts: &[Pt], eps: f32) -> Vec<(Pt, Option<Pt>)> {
    let n = pts.len();
    let mut kept = vec![false; n];
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a.0 - b.0).hypot(a.1 - b.1) >= eps * 10.0 {
            kept[i] = true;
            kept[(i + 1) % n] = true;
        }
    }
    let ends = picked(&kept);
    let keep = if ends.is_empty() {
        simplify(pts, eps)
    } else {
        for (k, &s) in ends.iter().enumerate() {
            let e = ends.get(k + 1).map_or(ends[0] + n, |&i| i);
            split(pts, s, e, eps, &mut kept);
        }
        picked(&kept)
    };
    let next = |k: usize| keep.get(k + 1).map_or(keep[0] + n, |&i| i);
    (0..keep.len())
        .map(|k| {
            let (s, e) = (keep[k], next(k));
            let (a, b) = (pts[s], pts[e % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(1e-6);
            let twice: f32 = (s..e)
                .map(|i| {
                    let (p, q) = (pts[i % n], pts[(i + 1) % n]);
                    (p.0 - a.0) * (q.1 - a.1) - (q.0 - a.0) * (p.1 - a.1)
                })
                .sum();
            // 抛物线弓形的面积是弦长乘拱高的三分之二，控制点离弦是拱高的两倍。
            let off = (1.5 * twice / len).clamp(-2.0 * eps, 2.0 * eps);
            let ctrl = (
                (a.0 + b.0) * 0.5 + off * dy / len,
                (a.1 + b.1) * 0.5 - off * dx / len,
            );
            (a, (off.abs() > 1.0).then_some(ctrl))
        })
        .collect()
}

/// 所有闭合轮廓。
pub(crate) fn contours(c: &Cutout) -> Vec<Vec<Pt>> {
    let (w, h) = (c.width, c.height);
    let on = |i: usize| c.alpha[i] >= 128;
    // 每条轮廓只从「上方为空的上边」开始，访问过就不再重复。
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for y in 1..h {
        for x in 0..w {
            let i = y * w + x;
            if on(i) && !on(i - w) && !seen[i] {
                out.push(follow(c, x, y, &mut seen));
            }
        }
    }
    out
}

/// 沿像素边界走一圈，选区始终在右手边；每经过一条边界就按两侧透明度插值出半值点。
fn follow(c: &Cutout, x0: usize, y0: usize, seen: &mut [bool]) -> Vec<Pt> {
    const STEP: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let w = c.width as i32;
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= c.height as i32 {
            0
        } else {
            c.alpha[(y * w + x) as usize]
        }
    };
    // (x, y) 是格点；dir 0 向右，此时右手边（下方）是选区。
    let (mut x, mut y, mut dir) = (x0 as i32, y0 as i32, 0usize);
    let mut pts = Vec::new();
    loop {
        let (dx, dy) = STEP[dir];
        // 当前边两侧的像素：右侧在选区内，左侧在外。
        let (rx, ry) = match dir {
            0 => (x, y),
            1 => (x - 1, y),
            2 => (x - 1, y - 1),
            _ => (x, y - 1),
        };
        let (lx, ly) = (rx + dy, ry - dx);
        let (a, b) = (at(rx, ry) as f32, at(lx, ly) as f32);
        let t = (a - 127.5) / (a - b).max(1.0);
        pts.push((
            c.x as f32 + rx as f32 + 0.5 + (lx - rx) as f32 * t,
            c.y as f32 + ry as f32 + 0.5 + (ly - ry) as f32 * t,
        ));
        if dir == 0 {
            seen[(ry * w + rx) as usize] = true;
        }
        x += dx;
        y += dy;
        // 先试右转（只有对角相连的像素因此断开），再直行，最后左转。
        let front = |d: usize| match d {
            0 => (at(x, y) >= 128, at(x, y - 1) >= 128),
            1 => (at(x - 1, y) >= 128, at(x, y) >= 128),
            2 => (at(x - 1, y - 1) >= 128, at(x - 1, y) >= 128),
            _ => (at(x, y - 1) >= 128, at(x - 1, y - 1) >= 128),
        };
        dir = [(dir + 1) % 4, dir, (dir + 3) % 4]
            .into_iter()
            .find(|&d| front(d) == (true, false))
            .unwrap_or((dir + 2) % 4);
        if (x, y, dir) == (x0 as i32, y0 as i32, 0) {
            return pts;
        }
    }
}

/// 闭合折线化简：保留偏离超过 `eps` 的点。用显式栈，长轮廓不会爆栈。
pub(crate) fn simplify(pts: &[Pt], eps: f32) -> Vec<usize> {
    let n = pts.len();
    if n < 4 {
        return (0..n).collect();
    }
    let farthest = |from: usize| {
        let mut best = (0.0, 0);
        for (i, p) in pts.iter().enumerate() {
            let d = (p.0 - pts[from].0).hypot(p.1 - pts[from].1);
            if d > best.0 {
                best = (d, i);
            }
        }
        best.1
    };
    // 从最远的两点切开，起点必是真正的拐点，不会在直边中间多出一个顶点。
    let a = farthest(0);
    let b = farthest(a);
    let (a, b) = (a.min(b), a.max(b));
    let mut keep = vec![false; n];
    keep[a] = true;
    keep[b] = true;
    split(pts, a, b, eps, &mut keep);
    split(pts, b, a + n, eps, &mut keep);
    picked(&keep)
}

fn picked(keep: &[bool]) -> Vec<usize> {
    (0..keep.len()).filter(|&i| keep[i]).collect()
}

/// 在 `s..e`（可越过末尾绕回）之间不断取偏离最远的点，在 `keep` 里标出来。
fn split(pts: &[Pt], s: usize, e: usize, eps: f32, keep: &mut [bool]) {
    let n = pts.len();
    let mut stack = vec![(s, e)];
    while let Some((s, e)) = stack.pop() {
        let (p, q) = (pts[s % n], pts[e % n]);
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let mut far = (eps, 0);
        for i in s + 1..e {
            let c = pts[i % n];
            // 量到线段而不是直线：细长的尖角会顺着直线伸出去再折回来，不能丢。
            let (cx, cy) = (c.0 - p.0, c.1 - p.1);
            let t = ((cx * dx + cy * dy) / len2).clamp(0.0, 1.0);
            let d = (cx - t * dx).hypot(cy - t * dy);
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.1 != 0 {
            keep[far.1 % n] = true;
            stack.push((s, far.1));
            stack.push((far.1, e));
        }
    }
}

/// 长边用最小二乘重新拟合，相邻两条直边求交得到尖角；圆角处的短边原样保留。
pub(crate) fn straighten(pts: &[Pt], keep: &[usize], min_len: f32) -> Vec<Pt> {
    let (n, m) = (pts.len(), keep.len());
    let line = |e: usize| -> Option<(f32, f32, f32)> {
        let (s, mut t) = (keep[e], keep[(e + 1) % m]);
        if t <= s {
            t += n;
        }
        let (a, b) = (pts[s], pts[t % n]);
        if (a.0 - b.0).hypot(a.1 - b.1) < min_len {
            return None;
        }
        // 两端各去掉一小段，避开拐角的圆化。
        let trim = ((t - s) / 8).clamp(1, 6);
        let (mut k, mut mx, mut my) = (0.0f32, 0.0f32, 0.0f32);
        for i in s + trim..=t - trim {
            k += 1.0;
            mx += pts[i % n].0 - a.0;
            my += pts[i % n].1 - a.1;
        }
        let (mx, my) = (mx / k + a.0, my / k + a.1);
        let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
        for i in s + trim..=t - trim {
            let (dx, dy) = (pts[i % n].0 - mx, pts[i % n].1 - my);
            xx += dx * dx;
            xy += dx * dy;
            yy += dy * dy;
        }
        let ang = 0.5 * (2.0 * xy).atan2(xx - yy);
        let (nx, ny) = (-ang.sin(), ang.cos());
        Some((nx, ny, nx * mx + ny * my))
    };
    let lines: Vec<_> = (0..m).map(line).collect();
    (0..m)
        .map(|i| {
            let p = pts[keep[i]];
            let (Some(a), Some(b)) = (lines[(i + m - 1) % m], lines[i]) else {
                return p;
            };
            let det = a.0 * b.1 - a.1 * b.0;
            if det.abs() < 0.17 {
                return p;
            }
            let q = ((a.2 * b.1 - a.1 * b.2) / det, (a.0 * b.2 - a.2 * b.0) / det);
            if (q.0 - p.0).hypot(q.1 - p.1) <= 4.0 {
                q
            } else {
                p
            }
        })
        .collect()
}

/// 开口折线化简，两端保留。
pub(crate) fn simplify_open(pts: &[Pt], eps: f32) -> Vec<Pt> {
    let n = pts.len();
    if n < 3 || pts[0] == pts[n - 1] {
        let mut out: Vec<Pt> = simplify(&pts[..n.max(1) - 1], eps)
            .iter()
            .map(|&i| pts[i])
            .collect();
        out.extend(out.first().copied());
        return out;
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    split(pts, 0, n - 1, eps, &mut keep);
    picked(&keep).into_iter().map(|i| pts[i]).collect()
}
