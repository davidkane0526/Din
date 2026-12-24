//! 帧间差异与尺寸换算。

/// 已量化的一帧 GIF 数据
pub struct QuantizedFrame {
    pub left: u16,
    pub top: u16,
    pub width: u16,
    pub height: u16,
    pub indices: Vec<u8>,
    /// 该帧变化区域按实际内容量化出的 ≤256 色调色板（RGB）。
    pub palette: Vec<[u8; 3]>,
    pub delay_cs: u16,
}

/// 计算变化包围盒；无变化时返回 `min_x > max_x`。
pub fn diff_bounds(prev: &[u8], cur: &[u8], w: usize, h: usize) -> (usize, usize, usize, usize) {
    let mut min_x = w;
    let mut max_x = 0usize;
    let mut min_y = h;
    let mut max_y = 0usize;
    for y in 0..h {
        let row = y * w * 4;
        let a = &prev[row..row + w * 4];
        let b = &cur[row..row + w * 4];
        if a == b {
            continue;
        }
        let a4 = a.as_chunks::<4>().0;
        let b4 = b.as_chunks::<4>().0;
        let mut first = None;
        let mut last = 0usize;
        for (x, (pa, pb)) in a4.iter().zip(b4.iter()).enumerate() {
            if pa != pb {
                if first.is_none() {
                    first = Some(x);
                }
                last = x;
            }
        }
        if let Some(first) = first {
            min_x = min_x.min(first);
            max_x = max_x.max(last);
            min_y = min_y.min(y);
            max_y = y;
        }
    }
    (min_x, max_x, min_y, max_y)
}

/// BGRA 双线性缩放到目标尺寸。
pub fn scale_bgra(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 4];
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return out;
    }
    let xr = sw as f32 / dw as f32;
    let yr = sh as f32 / dh as f32;
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * yr - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * xr - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let p00 = (y0 * sw + x0) * 4;
            let p10 = (y0 * sw + x1) * 4;
            let p01 = (y1 * sw + x0) * 4;
            let p11 = (y1 * sw + x1) * 4;
            let o = (y * dw + x) * 4;
            for c in 0..3 {
                let top = src[p00 + c] as f32 * (1.0 - fx) + src[p10 + c] as f32 * fx;
                let bottom = src[p01 + c] as f32 * (1.0 - fx) + src[p11 + c] as f32 * fx;
                out[o + c] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}
