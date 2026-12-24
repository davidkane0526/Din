//! 按画面内容生成 256 色调色板，并把像素量化为下标。

/// 从指定矩形的 BGRA 像素采样，生成该区域的 256 色调色板 + 5-5-5 查表。
pub fn palette_and_lut(
    bgra: &[u8],
    stride: usize,
    x0: usize,
    y0: usize,
    cw: usize,
    ch: usize,
) -> (Vec<[u8; 3]>, Vec<u8>) {
    const MAX_SAMPLES: usize = 4096;
    let total = cw * ch;
    let step = (total / MAX_SAMPLES).max(1);
    let mut samples = Vec::with_capacity(MAX_SAMPLES.min(total));
    let mut index = 0usize;
    let mut next = 0usize;
    for y in y0..y0 + ch {
        let row = y * stride;
        for x in x0..x0 + cw {
            if index == next {
                let o = (row + x) * 4;
                samples.push([bgra[o + 2], bgra[o + 1], bgra[o]]);
                next = index + step;
            }
            index += 1;
        }
    }
    let palette = median_cut(&samples, 256);

    // 每个 5-5-5 颜色格子预计算最近的调色板下标，量化时 O(1)。
    let mut lut = vec![0u8; 32768];
    for r in 0..32usize {
        for g in 0..32usize {
            for b in 0..32usize {
                let cr = (r * 255 / 31) as u8;
                let cg = (g * 255 / 31) as u8;
                let cb = (b * 255 / 31) as u8;
                let idx = nearest_index(&palette, cr, cg, cb);
                lut[(r << 10) | (g << 5) | b] = idx as u8;
            }
        }
    }
    (palette, lut)
}

/// 用查表把矩形区域量化为调色板索引。
pub fn quantize(
    bgra: &[u8],
    stride: usize,
    x0: usize,
    y0: usize,
    cw: usize,
    ch: usize,
    lut: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(cw * ch);
    for y in y0..y0 + ch {
        let row = y * stride;
        for x in x0..x0 + cw {
            let o = (row + x) * 4;
            let idx = ((bgra[o + 2] as usize) >> 3) << 10
                | ((bgra[o + 1] as usize) >> 3) << 5
                | ((bgra[o] as usize) >> 3);
            out.push(lut[idx]);
        }
    }
    out
}

/// 对颜色样本做 median cut，产出至多 `max_colors` 个代表色。
pub fn median_cut(samples: &[[u8; 3]], max_colors: usize) -> Vec<[u8; 3]> {
    if samples.is_empty() {
        return vec![[0, 0, 0]];
    }
    let mut boxes: Vec<Vec<[u8; 3]>> = vec![samples.to_vec()];
    while boxes.len() < max_colors {
        let mut best: Option<(usize, u32)> = None;
        for (i, b) in boxes.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let range = channel_range(b);
            if best.is_none_or(|(_, r)| range > r) {
                best = Some((i, range));
            }
        }
        let Some((idx, range)) = best else { break };
        if range == 0 {
            break;
        }
        let b = &mut boxes[idx];
        let ch = max_range_channel(b);
        b.sort_unstable_by_key(|c| c[ch]);
        let mid = b.len() / 2;
        let right = b.split_off(mid);
        boxes.push(right);
    }
    boxes
        .iter()
        .map(|b| {
            let mut sum = [0u32; 3];
            for c in b {
                for (i, v) in c.iter().enumerate() {
                    sum[i] += *v as u32;
                }
            }
            let n = b.len().max(1) as u32;
            [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
        })
        .collect()
}

pub fn channel_range(b: &[[u8; 3]]) -> u32 {
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    for c in b {
        for i in 0..3 {
            lo[i] = lo[i].min(c[i]);
            hi[i] = hi[i].max(c[i]);
        }
    }
    (0..3).map(|i| (hi[i] - lo[i]) as u32).max().unwrap_or(0)
}

pub fn max_range_channel(b: &[[u8; 3]]) -> usize {
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    for c in b {
        for i in 0..3 {
            lo[i] = lo[i].min(c[i]);
            hi[i] = hi[i].max(c[i]);
        }
    }
    (0..3).max_by_key(|&i| (hi[i] - lo[i]) as u32).unwrap_or(0)
}

pub fn nearest_index(palette: &[[u8; 3]], r: u8, g: u8, b: u8) -> usize {
    let mut best = 0usize;
    let mut best_d = u32::MAX;
    for (i, p) in palette.iter().enumerate() {
        let dr = p[0] as i32 - r as i32;
        let dg = p[1] as i32 - g as i32;
        let db = p[2] as i32 - b as i32;
        let d = (dr * dr + dg * dg + db * db) as u32;
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}
