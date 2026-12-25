//! 选区边缘：按「像内色还是像外色」估透明度，再从透明度里取半值线当矢量轮廓。
//!
//! 截图的抗锯齿边只有 1 px 宽，原算法的梯度峰值吸附会偏；这里用两侧颜色直接解出覆盖率，
//! 抠图边缘和描边轮廓共用同一份结果。

use crate::field::Field;
use crate::mask::Mask;
use crate::view::Bounds;

/// 选区的边缘透明度，四周各多留 1 px 透明边，所以 `x`、`y` 可能是 -1。
pub struct Cutout {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub alpha: Vec<u8>,
    /// 去掉了边缘底色的 BGRA 图（直通 Alpha），没要就是空的。选区外一律写成白色，不带出原画面。
    pub bgra: Vec<u8>,
    /// 画面有噪声，边缘是平滑过的。
    pub(crate) soft: bool,
}

/// 求选区边缘的透明度，`image` 决定要不要同时给出抠好的图。
pub(crate) fn matte(f: &mut Field, m: &Mask, image: bool) -> Cutout {
    let v = f.view;
    let edge = |a: i32, max: usize| a.clamp(0, max as i32) as usize;
    f.prepare(Bounds {
        x0: edge(m.x - 8, v.width),
        y0: edge(m.y - 8, v.height),
        x1: edge(m.x + m.width as i32 + 8, v.width),
        y1: edge(m.y + m.height as i32 + 8, v.height),
    });
    let noisy = f.smooth.noise > 0;
    // 过渡带半宽：清晰的界面图 1 px；噪声图平滑过，边缘更宽。
    let reach = if noisy { 3 } else { 1 };
    let unit = if noisy { 4 } else { 1 };
    let (w, h) = (m.width, m.height);
    // 到边界的棋盘距离，封顶 reach + 1：选区内为正，选区外为负。
    let far = reach as i8 + 1;
    let mut dist: Vec<i8> = m
        .data
        .iter()
        .map(|&d| if d != 0 { far } else { -far })
        .collect();
    let mut band = Vec::new();
    // 最外几圈总是空边，不用管越界。
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let edge = [i - 1, i + 1, i - w, i + w]
                .iter()
                .any(|&j| m.data[j] != m.data[i]);
            if edge {
                band.push(i as u32);
                dist[i] = dist[i].signum();
            }
        }
    }
    let mut from = 0;
    for d in 1..reach as i8 {
        let to = band.len();
        for k in from..to {
            let i = band[k] as usize;
            let (x, y) = (i % w, i / w);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let j = yy * w + xx;
                    if dist[j].abs() == far && dist[j].signum() == dist[i].signum() {
                        dist[j] = dist[j].signum() * (d + 1);
                        band.push(j as u32);
                    }
                }
            }
        }
        from = to;
    }

    let mut alpha: Vec<u8> = m.data.iter().map(|&d| (d != 0) as u8 * 255).collect();
    let mut bgra = Vec::new();
    if image {
        bgra = vec![0; w * h * 4];
        // 选区外一圈里也可能有半透明像素，先整块拷进来，最后再按透明度清掉。
        for y in edge(-m.y, h)..edge(v.height as i32 - m.y, h) {
            let (x0, x1) = (edge(-m.x, w), edge(v.width as i32 - m.x, w));
            let from = ((y as i32 + m.y) as usize * v.width + (x0 as i32 + m.x) as usize) * 4;
            bgra[(y * w + x0) * 4..(y * w + x1) * 4]
                .copy_from_slice(&v.bgra[from..from + (x1 - x0) * 4]);
        }
    }
    let r = reach + 2;
    for &i in &band {
        let i = i as usize;
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let mut sums = [[0i32; 4]; 2];
        for yy in (y - r).max(0)..(y + r + 1).min(h as i32) {
            for xx in (x - r).max(0)..(x + r + 1).min(w as i32) {
                let d = dist[yy as usize * w + xx as usize];
                let (gx, gy) = (xx + m.x, yy + m.y);
                let inside = gx >= 0 && gy >= 0 && gx < v.width as i32 && gy < v.height as i32;
                if d.abs() != far || !inside {
                    continue;
                }
                // 离得近的权重大，拐角和渐变处不会被远处带偏。
                let k = r * 2 + 1 - (xx - x).abs() - (yy - y).abs();
                if k <= 0 {
                    continue;
                }
                let p = f.px(gy as usize * v.width + gx as usize);
                let s = &mut sums[(d > 0) as usize];
                for c in 0..3 {
                    s[c] += p[c] as i32 * k;
                }
                s[3] += k;
            }
        }
        let [bg, fg] = sums;
        let (gx, gy) = (x + m.x, y + m.y);
        let on_image = gx >= 0 && gy >= 0 && gx < v.width as i32 && gy < v.height as i32;
        if fg[3] == 0 || bg[3] == 0 || !on_image {
            continue;
        }
        let g = gy as usize * v.width + gx as usize;
        let here = f.px(g);
        let (mut num, mut den) = (0i32, 0i32);
        for c in 0..3 {
            let (f, b) = (fg[c] / fg[3], bg[c] / bg[3]);
            num += (here[c] as i32 - b) * (f - b);
            den += (f - b) * (f - b);
        }
        // 两侧颜色几乎一样时没法判断，保持硬边。
        if den < 75 * unit * unit / 2 {
            continue;
        }
        let a = num * 255 / den;
        // 平滑把边缘摊宽了一倍，这里收回来；半值位置不变，轮廓不受影响。
        let a = if noisy { a * 2 - 127 } else { a }.clamp(0, 255);
        alpha[i] = a as u8;
        if image && a > 0 && a < 255 {
            for c in 0..3 {
                bgra[i * 4 + c] = (fg[c] / fg[3] / unit) as u8;
            }
        }
    }
    for (p, &a) in bgra.as_chunks_mut::<4>().0.iter_mut().zip(&alpha) {
        if a == 0 {
            // 白色：不认透明度的程序打开时看到的是白底，不是黑块，也不会露出原画面。
            p.fill(255);
        }
        p[3] = a;
    }
    let mut cut = Cutout {
        x: m.x,
        y: m.y,
        width: w,
        height: h,
        alpha,
        bgra,
        soft: noisy,
    };
    cut.trim();
    cut
}

impl Cutout {
    /// 画面上的这一点在不在选区里。
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x - self.x, y - self.y);
        let inside = x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32;
        inside && self.alpha[y as usize * self.width + x as usize] > 127
    }

    /// 裁掉多余的透明边，只留 1 px 给轮廓跟踪用。
    fn trim(&mut self) {
        let w = self.width;
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, usize::MAX, 0);
        for (y, row) in self.alpha.chunks_exact(w).enumerate() {
            if let Some(l) = row.iter().position(|&a| a > 0) {
                x0 = x0.min(l);
                x1 = x1.max(row.iter().rposition(|&a| a > 0).unwrap_or(l));
                y0 = y0.min(y);
                y1 = y;
            }
        }
        if x0 > x1 {
            return;
        }
        // 选区外有 PAD 圈空边，往外让 1 px 不会越界。
        let (x0, x1, y0, y1) = (x0 - 1, x1 + 2, y0 - 1, y1 + 2);
        let crop = |v: &[u8], n: usize| {
            let rows = v.chunks_exact(w * n).take(y1).skip(y0);
            rows.flat_map(|r| &r[x0 * n..x1 * n]).copied().collect()
        };
        self.alpha = crop(&self.alpha, 1);
        self.bgra = crop(&self.bgra, 4);
        self.x += x0 as i32;
        self.y += y0 as i32;
        (self.width, self.height) = (x1 - x0, y1 - y0);
    }
}
