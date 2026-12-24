//! 整块画面描边：细化到 1 px 的边缘，去掉文字和噪点，再串成折线。

use crate::field::Field;
use crate::outline::{simplify_open, Pt};
use crate::view::View;

/// 描出画面里的主要边缘，每条是一串化简过的顶点；首尾相同表示闭合。
///
/// 外框不超过 `min_size` 像素的零碎边和文字会去掉；`strength` 越大，留下的边越少。
pub fn trace(v: View, min_size: usize, strength: u8) -> Vec<Vec<Pt>> {
    let (w, h) = (v.width, v.height);
    if w < 3 || h < 3 {
        return Vec::new();
    }
    let f = Field::whole(v);
    let high = strength.max(4 + f.smooth.noise as u8 * 3);
    let low = high / 2;
    let mut mag = vec![0u8; w * h];
    let mut way = vec![0u8; w * h];
    for y in 1..h - 1 {
        // 逐列算好竖向加权和与差，左右滑动时只补一列。
        let col = |x: usize| {
            let i = y * w + x;
            let (a, b, c) = (f.px(i - w), f.px(i), f.px(i + w));
            let mut o = [[0i32; 2]; 3];
            for n in 0..3 {
                o[n] = [
                    a[n] as i32 + 2 * b[n] as i32 + c[n] as i32,
                    c[n] as i32 - a[n] as i32,
                ];
            }
            o
        };
        let (mut l, mut m) = (col(0), col(1));
        for x in 1..w - 1 {
            let r = col(x + 1);
            // 取三通道里最强的一个：同亮度不同颜色的边也能看见，又不必转 Lab。
            let (mut g, mut gx, mut gy) = (0, 0, 0);
            for n in 0..3 {
                let (dx, dy) = (r[n][0] - l[n][0], l[n][1] + 2 * m[n][1] + r[n][1]);
                let k = dx.abs().max(dy.abs()) + dx.abs().min(dy.abs()) / 2;
                if k > g {
                    (g, gx, gy) = (k, dx, dy);
                }
            }
            (l, m) = (m, r);
            let i = y * w + x;
            mag[i] = (g / 4).min(255) as u8;
            let (ax, ay) = (gx.abs(), gy.abs());
            way[i] = if ax.min(ay) * 5 > ax.max(ay) * 2 {
                2 + ((gx > 0) == (gy > 0)) as u8
            } else {
                (ax > ay) as u8
            };
        }
    }
    // 只留梯度方向上的峰值。
    let step = [w, 1, w - 1, w + 1];
    let mut edge = vec![0u8; w * h];
    for i in w..w * (h - 1) {
        if mag[i] >= low {
            let s = step[way[i] as usize];
            edge[i] = (mag[i] > mag[i - s] && mag[i] >= mag[i + s]) as u8;
        }
    }
    drop(way);
    let mut out = Vec::new();
    let mut group = Vec::new();
    for s in 0..w * h {
        if edge[s] != 1 || mag[s] < high {
            continue;
        }
        // 从强边出发连上弱边；整组太小的是文字或噪点，丢掉。
        group.clear();
        group.push(s);
        edge[s] = 2;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        let mut k = 0;
        while k < group.len() {
            let i = group[k];
            k += 1;
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for j in ring(i, w) {
                if edge[j] == 1 {
                    edge[j] = 2;
                    group.push(j);
                }
            }
        }
        // 连笔的字会凑成一大块：边缘总长远超外框周长，按密度再筛一遍。
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let text = bh.min(bw) < min_size * 2 && group.len() * 2 > (bw + bh) * 5;
        if bw.max(bh) > min_size && !text {
            for &i in &group {
                edge[i] = 3;
            }
            chains(&mut edge, &group, w, min_size, &mut out);
        }
    }
    out
}

fn ring(i: usize, w: usize) -> [usize; 8] {
    [
        i + 1,
        i - 1,
        i + w,
        i - w,
        i + w + 1,
        i + w - 1,
        i - w + 1,
        i - w - 1,
    ]
}

/// 把一组边缘像素拆成首尾相接的链，先从端点开始，剩下的是闭合圈。
fn chains(edge: &mut [u8], group: &[usize], w: usize, min_size: usize, out: &mut Vec<Vec<Pt>>) {
    let ends = |edge: &[u8], i: usize| ring(i, w).iter().filter(|&&j| edge[j] == 3).count();
    for pass in 0..2 {
        for &s in group {
            if edge[s] != 3 || (pass == 0 && ends(edge, s) != 1) {
                continue;
            }
            let mut pts = Vec::new();
            let mut at = s;
            loop {
                edge[at] = 4;
                pts.push(((at % w) as f32 + 0.5, (at / w) as f32 + 0.5));
                let Some(next) = ring(at, w).into_iter().find(|&j| edge[j] == 3) else {
                    break;
                };
                at = next;
            }
            if pts.len() * 3 >= min_size {
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                if pts.len() > 8 && (a.0 - b.0).abs().max((a.1 - b.1).abs()) < 2.5 {
                    pts.push(a);
                }
                out.push(simplify_open(&pts, 0.9));
            }
        }
    }
}
