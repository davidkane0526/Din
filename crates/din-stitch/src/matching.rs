//! 相邻两帧的重合位置。

#[allow(clippy::too_many_arguments)]
pub fn choose_best_seam(
    prev: &[u8],
    curr: &[u8],
    w: usize,
    active_top: usize,
    overlap_end: usize,
    dy: usize,
    x0: usize,
    x1: usize,
) -> usize {
    let overlap_h = overlap_end - active_top;
    if overlap_h <= 4 {
        return active_top + overlap_h / 2;
    }

    let bottom_margin = (overlap_h / 3).min(24);
    let top_margin = (overlap_h / 4).min(12);
    let hi = overlap_end.saturating_sub(bottom_margin).max(active_top);
    let lo = (active_top + top_margin)
        .min(hi)
        .max(hi.saturating_sub(120));

    let last_valid = overlap_end - 1;
    let mut best_y = hi;
    let mut best_cost = f32::MAX;
    for y in lo..=hi {
        let y_prev = y.saturating_sub(1).max(active_top);
        let y_next = (y + 1).min(last_valid);
        let d0 = row_mean_diff(prev, curr, w, y_prev + dy, y_prev, x0, x1, 2);
        let d1 = row_mean_diff(prev, curr, w, y + dy, y, x0, x1, 2);
        let d2 = row_mean_diff(prev, curr, w, y_next + dy, y_next, x0, x1, 2);
        let local_diff = (d0 + d1 * 2.0 + d2) * 0.25;
        let activity = row_horizontal_activity(curr, w, y, x0, x1);
        let cost = local_diff * 8.0 + activity * 0.25;
        if cost < best_cost {
            best_cost = cost;
            best_y = y;
        }
    }
    best_y
}

/// 估算某一行在水平方向的像素跳变强度（纯背景行间空白为 0，穿过文字笔画的行明显偏高）。
pub fn row_horizontal_activity(buf: &[u8], w: usize, row: usize, x0: usize, x1: usize) -> f32 {
    if x1 <= x0 + 2 {
        return 0.0;
    }
    let off = row * w * 4;
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut x = x0;
    while x + 2 < x1 {
        let p0 = off + x * 4;
        let p1 = off + (x + 2) * 4;
        sum += (buf[p0] as i32 - buf[p1] as i32).unsigned_abs() as u64;
        sum += (buf[p0 + 1] as i32 - buf[p1 + 1] as i32).unsigned_abs() as u64;
        sum += (buf[p0 + 2] as i32 - buf[p1 + 2] as i32).unsigned_abs() as u64;
        count += 3;
        x += 2;
    }
    if count == 0 {
        0.0
    } else {
        sum as f32 / count as f32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn row_mean_diff(
    a: &[u8],
    b: &[u8],
    w: usize,
    row_a: usize,
    row_b: usize,
    x0: usize,
    x1: usize,
    step: usize,
) -> f32 {
    let off_a = row_a * w * 4;
    let off_b = row_b * w * 4;
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut x = x0;
    while x < x1 {
        let pa = off_a + x * 4;
        let pb = off_b + x * 4;
        sum += (a[pa] as i32 - b[pb] as i32).unsigned_abs() as u64;
        sum += (a[pa + 1] as i32 - b[pb + 1] as i32).unsigned_abs() as u64;
        sum += (a[pa + 2] as i32 - b[pb + 2] as i32).unsigned_abs() as u64;
        count += 3;
        x += step;
    }
    if count == 0 {
        0.0
    } else {
        sum as f32 / count as f32
    }
}

pub fn detect_static_top(
    a: &[u8],
    b: &[u8],
    w: usize,
    max_rows: usize,
    x0: usize,
    x1: usize,
) -> usize {
    let mut top = 0;
    while top < max_rows && row_mean_diff(a, b, w, top, top, x0, x1, 2) < 0.25 {
        top += 1;
    }
    top
}

pub fn detect_static_bottom(
    a: &[u8],
    b: &[u8],
    w: usize,
    h: usize,
    max_rows: usize,
    x0: usize,
    x1: usize,
) -> usize {
    let mut bottom = 0;
    while bottom < max_rows {
        let y = h - 1 - bottom;
        if row_mean_diff(a, b, w, y, y, x0, x1, 2) < 0.25 {
            bottom += 1;
        } else {
            break;
        }
    }
    bottom
}

#[allow(clippy::too_many_arguments)]
pub fn find_best_vertical_offset(
    prev: &[u8],
    curr: &[u8],
    w: usize,
    active_top: usize,
    active_bottom: usize,
    x0: usize,
    x1: usize,
    max_dy: usize,
) -> Option<usize> {
    let active_h = active_bottom - active_top;
    // 预先抽取紧凑的 L2 缓存友好 BGR 行指纹，使逐像素 1..=max_dy 搜索提速近 10 倍，同时保留完整 1px 精度。
    let strip_x_step = (x1 - x0).div_ceil(96).max(3);
    let (prev_strip, row_len) =
        extract_row_strip(prev, w, active_top, active_h, x0, x1, strip_x_step);
    let (curr_strip, _) = extract_row_strip(curr, w, active_top, active_h, x0, x1, strip_x_step);
    if row_len == 0 {
        return None;
    }

    let zero_shift_score = strip_overlap_score(&prev_strip, &curr_strip, row_len, 0, active_h, 48);
    if zero_shift_score < 0.12 {
        return None;
    }

    // 逐像素搜索，避免略过文字页中尖锐的奇数像素匹配峰。
    let mut best_dy = 0;
    let mut best_score = f32::MAX;
    let mut runner_up = f32::MAX;
    for dy in 1..=max_dy {
        let error = strip_overlap_score(&prev_strip, &curr_strip, row_len, dy, active_h - dy, 40);
        if error < best_score {
            runner_up = best_score;
            best_score = error;
            best_dy = dy;
        } else {
            runner_up = runner_up.min(error);
        }
    }

    // 重复行和空白页常有多个近似解，只接受有明确优势的对齐。
    if runner_up - best_score < (best_score * 0.15).max(0.04) {
        return None;
    }

    let score = |dy, x_step, rows| {
        overlap_score(
            prev,
            curr,
            w,
            active_top,
            dy,
            active_h - dy,
            x0,
            x1,
            x_step,
            rows,
        )
    };
    let verify_rows = active_h.min(180);
    let verified_score = score(best_dy, 2, verify_rows);
    let verified_zero = score(0, 2, verify_rows);
    if verified_score < 8.0 && verified_score * 1.45 + 0.08 < verified_zero {
        return Some(best_dy);
    }

    // 若帧底边存在短暂局部遮挡（如悬浮按钮或提示气泡），整块均值会被底边拉高；
    // 此时若重叠区前 75% 主体几乎像素级吻合且显著优于零偏移，则仍接受该对齐，由最优接缝避开底边遮挡。
    let overlap = active_h - best_dy;
    let core_overlap = overlap * 3 / 4;
    if core_overlap >= 24 {
        let core_rows = core_overlap.min(160);
        let core_score = overlap_score(
            prev,
            curr,
            w,
            active_top,
            best_dy,
            core_overlap,
            x0,
            x1,
            2,
            core_rows,
        );
        let core_zero = overlap_score(
            prev,
            curr,
            w,
            active_top,
            0,
            core_overlap,
            x0,
            x1,
            2,
            core_rows,
        );
        if core_score < 1.5 && core_score * 1.45 + 0.08 < core_zero {
            return Some(best_dy);
        }
    }
    None
}

/// 抽取指定行区间的紧凑 BGR 采样条带，供 `find_best_vertical_offset` 顺序访存并触发 SIMD 向量化。
pub fn extract_row_strip(
    buf: &[u8],
    w: usize,
    active_top: usize,
    active_h: usize,
    x0: usize,
    x1: usize,
    x_step: usize,
) -> (Vec<u8>, usize) {
    let cols = if x1 > x0 {
        (x1 - x0).div_ceil(x_step)
    } else {
        0
    };
    let row_len = cols * 3;
    let mut strip = Vec::with_capacity(active_h * row_len);
    for r in 0..active_h {
        let row_off = (active_top + r) * w * 4;
        let mut x = x0;
        while x < x1 {
            let p = row_off + x * 4;
            strip.push(buf[p]);
            strip.push(buf[p + 1]);
            strip.push(buf[p + 2]);
            x += x_step;
        }
    }
    (strip, row_len)
}

#[inline]
pub fn strip_overlap_score(
    prev_strip: &[u8],
    curr_strip: &[u8],
    row_len: usize,
    dy: usize,
    overlap: usize,
    sample_rows: usize,
) -> f32 {
    if overlap == 0 || row_len == 0 {
        return f32::MAX;
    }
    let stride = (overlap / sample_rows).max(1);
    let mut sum = 0u64;
    let mut rows_checked = 0u64;
    let mut r = 0;
    while r < overlap {
        let a_off = (dy + r) * row_len;
        let b_off = r * row_len;
        let a_row = &prev_strip[a_off..a_off + row_len];
        let b_row = &curr_strip[b_off..b_off + row_len];
        let mut row_sum = 0u32;
        for (&pa, &pb) in a_row.iter().zip(b_row.iter()) {
            row_sum += pa.abs_diff(pb) as u32;
        }
        sum += row_sum as u64;
        rows_checked += 1;
        r += stride;
    }
    if rows_checked == 0 {
        f32::MAX
    } else {
        sum as f32 / (rows_checked * row_len as u64) as f32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn overlap_score(
    prev: &[u8],
    curr: &[u8],
    w: usize,
    active_top: usize,
    dy: usize,
    overlap: usize,
    x0: usize,
    x1: usize,
    x_step: usize,
    sample_rows: usize,
) -> f32 {
    let stride = (overlap / sample_rows).max(1);
    let mut sum = 0.0f32;
    let mut count = 0u32;
    let mut r = 0;
    while r < overlap {
        sum += row_mean_diff(
            prev,
            curr,
            w,
            active_top + dy + r,
            active_top + r,
            x0,
            x1,
            x_step,
        );
        count += 1;
        r += stride;
    }
    if count == 0 {
        f32::MAX
    } else {
        sum / count as f32
    }
}
