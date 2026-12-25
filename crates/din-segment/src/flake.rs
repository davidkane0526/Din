//! 均匀衬底上的薄片。用衬底到点击处的色差方向区分薄片、衬底和相邻的异色区域。

use crate::field::Field;
use crate::mask::{Mask, PAD};
use crate::matte::{matte, Cutout};
use crate::view::View;

type Color = [f32; 3];

/// 稀疏采样估计衬底色。要求大部分画面颜色接近且有细微起伏，跳过纯色界面和杂乱背景。
fn substrate(view: View) -> Option<Color> {
    let (w, h) = (view.width, view.height);
    if w < 64 || h < 48 {
        return None;
    }
    let mut hist = [[0; 256]; 3];
    let mut samples = Vec::with_capacity(64 * 48);
    let mut jitter = 0;
    for y in (0..h).step_by(h.div_ceil(48)) {
        for x in (0..w - 1).step_by(w.div_ceil(64)) {
            let p = &view.bgra[(y * w + x) * 4..];
            let mut d = 0;
            for c in 0..3 {
                hist[c][p[c] as usize] += 1;
                d = d.max(p[c].abs_diff(p[c + 4]));
            }
            jitter += (1..=8).contains(&d) as usize;
            samples.push([p[0], p[1], p[2]]);
        }
    }
    if jitter * 2 < samples.len() {
        return None;
    }
    let bg = hist.map(|counts| {
        let mut n = 0;
        counts
            .iter()
            .position(|&count| {
                n += count;
                n > samples.len() / 2
            })
            .unwrap_or(0) as u8
    });
    let near = samples
        .iter()
        .filter(|p| (0..3).all(|i| p[i].abs_diff(bg[i]) <= 16))
        .count();
    (near * 2 >= samples.len()).then(|| bg.map(f32::from))
}

/// 点击附近取平均，减小单个噪点对整个薄片判定的影响。
fn mean(view: View, x: usize, y: usize, r: usize) -> Color {
    let mut sum = [0u32; 3];
    let mut n = 0;
    for y in y.saturating_sub(r)..=(y + r).min(view.height - 1) {
        for x in x.saturating_sub(r)..=(x + r).min(view.width - 1) {
            let p = &view.bgra[(y * view.width + x) * 4..];
            for c in 0..3 {
                sum[c] += p[c] as u32;
            }
            n += 1;
        }
    }
    sum.map(|s| s as f32 / n as f32)
}

/// 只取与点击位置连通的同色薄片，保留尖角和薄片内的异色区域。
pub(crate) fn flake(view: View, x: usize, y: usize, image: bool) -> Option<Cutout> {
    let bg = substrate(view)?;
    let delta = |p: Color| [p[0] - bg[0], p[1] - bg[1], p[2] - bg[2]];
    let dot = |a: Color, b: Color| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let v = delta(mean(view, x, y, 2));
    let len2 = dot(v, v);
    if len2 < 12.0 * 12.0 {
        return None;
    }
    // 弱对比时才平滑。沿色差方向允许亮度变化，垂直方向的偏差过大通常是另一块材料。
    let r = usize::from(len2 < 40.0 * 40.0);
    let belongs = |x, y| {
        let p = delta(mean(view, x, y, r));
        let projection = dot(p, v) / len2;
        (0.5..=1.6).contains(&projection)
            && dot(p, p) - projection * projection * len2 <= (0.3 * len2).max(64.0)
    };
    if !belongs(x, y) {
        return None;
    }
    let (w, h) = (view.width, view.height);
    let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
    let mut visited = vec![false; w * h];
    let mut points = vec![(y * w + x) as u32];
    visited[y * w + x] = true;
    let mut k = 0;
    while k < points.len() {
        if view.stopped() || points.len() > w * h / 2 {
            return None;
        }
        let i = points[k] as usize;
        k += 1;
        let (x, y) = (i % w, i / w);
        (x0, x1) = (x0.min(x), x1.max(x));
        (y0, y1) = (y0.min(y), y1.max(y));
        for (xx, yy) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if xx >= w || yy >= h {
                continue;
            }
            let j = yy * w + xx;
            if !visited[j] {
                visited[j] = true;
                if belongs(xx, yy) {
                    points.push(j as u32);
                }
            }
        }
    }
    if points.len() < 24 || x1 - x0 < 3 || y1 - y0 < 3 {
        return None;
    }
    let width = x1 - x0 + 1 + 2 * PAD;
    let height = y1 - y0 + 1 + 2 * PAD;
    let mut mask = Mask {
        x: x0 as i32 - PAD as i32,
        y: y0 as i32 - PAD as i32,
        width,
        height,
        data: vec![0; width * height],
    };
    for i in points {
        let (x, y) = (i as usize % w - x0, i as usize / w - y0);
        mask.data[(y + PAD) * width + x + PAD] = 1;
    }
    let mut field = Field {
        view,
        smooth: Default::default(),
    };
    Some(matte(&mut field, &mask, image))
}
