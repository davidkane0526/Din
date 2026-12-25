//! 沿拖动路径取色。移动消息会被合并，取样位置由画面和线段决定。

use super::Limit;
use din_core::{PhysicalPoint, PhysicalRect};
use din_segment::{objects, Cutout, Object, View};

const MOST: usize = 12;
const AT_ONCE: usize = 3;
type Point = (i32, i32);
type Part = (Vec<Object>, usize);

/// 逐像素走过线段，在连续同色段的中间取样，少点到抗锯齿边和细缝。
fn samples(
    view: View,
    frame: PhysicalRect,
    path: &[PhysicalPoint],
    clip: PhysicalRect,
) -> Vec<Point> {
    let mut line = Vec::new();
    let mut push = |p: PhysicalPoint| {
        if frame.contains(p) && clip.contains(p) {
            line.push((p.x - frame.x, p.y - frame.y));
        }
    };
    if let Some(&p) = path.first() {
        push(p);
    }
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let n = dx.abs().max(dy.abs());
        for i in 1..=n {
            let t = i as f32 / n as f32;
            push(PhysicalPoint::new(
                a.x + (dx as f32 * t).round() as i32,
                a.y + (dy as f32 * t).round() as i32,
            ));
        }
    }
    let color = |(x, y): Point| view.bgr(x as usize, y as usize).unwrap_or_default();
    let mut runs = Vec::new();
    let mut start = 0;
    while start < line.len() {
        let base = color(line[start]);
        let mut end = start + 1;
        while end < line.len() {
            let p = color(line[end]);
            if (0..3).any(|c| base[c].abs_diff(p[c]) > 12) {
                break;
            }
            end += 1;
        }
        // 先保住起笔、落笔所在的色段，其余优先取宽的。噪声很重时也要照顾中途。
        let edge = start == 0 || end == line.len();
        if edge || end - start >= 3 {
            runs.push((edge, end - start, line[(start + end) / 2]));
        }
        start = end;
    }
    runs.sort_by_key(|&(edge, len, _)| std::cmp::Reverse((edge, len)));
    let mut seeds: Vec<_> = runs.into_iter().take(MOST).map(|r| r.2).collect();
    if seeds.len() == 2 && line.len() >= 12 {
        let mid = line[line.len() / 2];
        if !seeds.iter().any(|&p| color(p) == color(mid)) {
            seeds.push(mid);
        }
    }
    seeds
}

/// 同时铺满四角才算整幅底色。横贯屏幕的窄条、贴边物体和紧贴选区的物体都保留。
fn backdrop(c: &Cutout, frame: PhysicalRect, clip: PhysicalRect, sweep: bool) -> bool {
    let Some(r) = frame.intersect(&clip) else {
        return true;
    };
    let (x, y) = (r.x - frame.x, r.y - frame.y);
    let (w, h) = (r.width as i32, r.height as i32);
    let corners = |x: i32, y: i32, w: i32, h: i32, dx, dy| {
        [x + dx, x + w - 1 - dx].into_iter().all(|xx| {
            [y + dy, y + h - 1 - dy]
                .into_iter()
                .all(|yy| c.contains(xx, yy))
        })
    };
    let (fw, fh) = (frame.width as i32, frame.height as i32);
    // 先按物体选好再描边时，选区就是物体的外框，四角也会铺满。没怎么伸出选区的不算底色。
    let hugs = c.x + 1 >= x - 4
        && c.y + 1 >= y - 4
        && c.x + c.width as i32 - 1 <= x + w + 4
        && c.y + c.height as i32 - 1 <= y + h + 4;
    corners(0, 0, fw, fh, fw / 16, fh / 16)
        || (!hugs && corners(x, y, w, h, w / 16, h / 16))
        // 拖动时也不让占去大半画面的矩形底板把上面的颜色吞掉。
        || (sweep && c.width * c.height * 2 > frame.width as usize * frame.height as usize
            && corners(c.x, c.y, c.width as i32, c.height as i32, 3, 3))
}

/// 点选沿用默认物体，拖动从实际经过的局部色块开始，外层留给滚轮。
pub(super) fn along(
    view: View,
    frame: PhysicalRect,
    path: &[PhysicalPoint],
    limit: Limit,
) -> Vec<Part> {
    let sweep = path.len() > 1;
    let look = |(x, y): Point| {
        let (mut layers, best) = objects(view, x as usize, y as usize, limit.scale, false);
        layers.retain(|o| !backdrop(&o.cut, frame, limit.clip, sweep));
        let best = if sweep {
            layers.iter().position(|o| o.cut.contains(x, y))?
        } else {
            best.min(layers.len().checked_sub(1)?)
        };
        Some((layers, best))
    };
    let seeds = samples(view, frame, path, limit.clip);
    let mut parts: Vec<Part> = Vec::new();
    for batch in seeds.chunks(AT_ONCE) {
        let new = std::thread::scope(|s| {
            let rest: Vec<_> = batch[1..]
                .iter()
                .map(|&p| s.spawn(move || look(p)))
                .collect();
            let first = look(batch[0]);
            let rest = rest.into_iter().filter_map(|t| t.join().ok().flatten());
            first.into_iter().chain(rest).collect::<Vec<_>>()
        });
        for (layers, best) in new {
            let b = &layers[best].cut;
            if parts.iter().any(|(old, i)| {
                let a = &old[*i].cut;
                (a.x, a.y, a.width, a.height) == (b.x, b.y, b.width, b.height)
            }) {
                continue;
            }
            parts.push((layers, best));
        }
    }
    // 填洞后的底板可能包住多个色块。等各色都找到再去掉它，仍允许从单个图案拖到外层卡片。
    let outer: Vec<_> = parts
        .iter()
        .map(|(layers, i)| {
            parts
                .iter()
                .filter(|(inner, j)| layers[*i].covers(&inner[*j]))
                .nth(1)
                .is_some()
        })
        .collect();
    parts
        .into_iter()
        .zip(outer)
        .filter_map(|(p, skip)| (!skip).then_some(p))
        .collect()
}
