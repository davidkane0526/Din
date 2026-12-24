//! BGRA 转 NV12，硬件视频编码器普遍要求这种输入。

/// 将顶向下 BGRA 画面转换为 Media Foundation 通用 NV12（YUV 4:2:0，BT.601），自动对齐偶数宽高。
///
/// 契约：`dst_w <= src_w` 且 `dst_h <= src_h`（`Mp4Recorder::create` 只把宽高向下对齐到偶数，
/// 绝不会放大）。因此按行切片直接索引，不做逐像素边界钳制——旧实现每像素两次 `min`，
/// 1080p 下单帧 12.4 ms，占掉 30 FPS 预算的三分之一。
pub fn bgra_to_nv12(
    bgra: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    nv12: &mut [u8],
) {
    let y_plane_len = dst_w * dst_h;
    debug_assert!(nv12.len() >= y_plane_len + y_plane_len / 2);
    debug_assert!(dst_w <= src_w && dst_h <= src_h, "dst 不得大于 src");
    let copy_w = dst_w.min(src_w);
    let copy_h = dst_h.min(src_h);
    if copy_w == 0 || copy_h == 0 {
        return;
    }

    let (y_plane, uv_plane) = nv12.split_at_mut(y_plane_len);

    // 小画面或单核机器上开作用域线程得不偿失，直接串行。
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(4);
    if threads <= 1 || y_plane_len < 480_000 {
        convert_y_rows(bgra, src_w, copy_w, dst_w, 0, copy_h, y_plane);
        convert_uv_rows(bgra, src_w, src_h, dst_w, 0, copy_h.div_ceil(2), uv_plane);
        return;
    }

    // Y 与 UV 各自独立分块：两个平面互不重叠，分别 split 不会互相干扰。
    let rows_per = copy_h.div_ceil(threads);
    let uv_rows = copy_h.div_ceil(2);
    let uv_per = uv_rows.div_ceil(threads);
    std::thread::scope(|scope| {
        let mut y_rest = y_plane;
        let mut y0 = 0usize;
        for t in 0..threads {
            let y1 = ((t + 1) * rows_per).min(copy_h);
            if y0 >= y1 {
                break;
            }
            let (y_chunk, y_tail) = y_rest.split_at_mut((y1 - y0) * dst_w);
            y_rest = y_tail;
            scope.spawn(move || convert_y_rows(bgra, src_w, copy_w, dst_w, y0, y1, y_chunk));
            y0 = y1;
        }

        let mut uv_rest = uv_plane;
        let mut uv0 = 0usize;
        for t in 0..threads {
            let uv1 = ((t + 1) * uv_per).min(uv_rows);
            if uv0 >= uv1 {
                break;
            }
            let (uv_chunk, uv_tail) = uv_rest.split_at_mut((uv1 - uv0) * dst_w);
            uv_rest = uv_tail;
            scope.spawn(move || convert_uv_rows(bgra, src_w, src_h, dst_w, uv0, uv1, uv_chunk));
            uv0 = uv1;
        }
    });
}

/// 把 [y0, y1) 行的 BGRA 转成 Y 分量，写入调用方切好的连续缓冲。
#[inline]
fn convert_y_rows(
    bgra: &[u8],
    src_w: usize,
    copy_w: usize,
    dst_w: usize,
    y0: usize,
    y1: usize,
    out: &mut [u8],
) {
    for (i, y) in (y0..y1).enumerate() {
        let src_start = y * src_w * 4;
        let row = &bgra[src_start..src_start + copy_w * 4];
        let dst_row = i * dst_w;
        for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
            let b = px[0] as i32;
            let g = px[1] as i32;
            let r = px[2] as i32;
            let y_val = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            out[dst_row + x] = y_val.clamp(16, 235) as u8;
        }
    }
}

/// 把 UV 行 [uv0, uv1)（每行对应两个 Y 行的 2x2 均值）写入调用方切好的连续缓冲。
#[inline]
fn convert_uv_rows(
    bgra: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    uv0: usize,
    uv1: usize,
    out: &mut [u8],
) {
    let copy_w = dst_w.min(src_w);
    for (i, uv_y) in (uv0..uv1).enumerate() {
        let y = uv_y * 2;
        let row0 = y.min(src_h - 1) * src_w * 4;
        let row1 = (y + 1).min(src_h - 1) * src_w * 4;
        let dst_row = i * dst_w;
        let mut x = 0;
        while x < copy_w {
            let nx = (x + 1).min(src_w - 1);
            let o00 = row0 + x * 4;
            let o01 = row0 + nx * 4;
            let o10 = row1 + x * 4;
            let o11 = row1 + nx * 4;
            let b =
                (bgra[o00] as i32 + bgra[o01] as i32 + bgra[o10] as i32 + bgra[o11] as i32) >> 2;
            let g = (bgra[o00 + 1] as i32
                + bgra[o01 + 1] as i32
                + bgra[o10 + 1] as i32
                + bgra[o11 + 1] as i32)
                >> 2;
            let r = (bgra[o00 + 2] as i32
                + bgra[o01 + 2] as i32
                + bgra[o10 + 2] as i32
                + bgra[o11 + 2] as i32)
                >> 2;
            let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
            out[dst_row + x] = u.clamp(16, 240) as u8;
            if x + 1 < copy_w {
                out[dst_row + x + 1] = v.clamp(16, 240) as u8;
            }
            x += 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 优化前的逐像素钳制实现，仅用于对拍，不参与编译进发布物。
    fn bgra_to_nv12_reference(
        bgra: &[u8],
        src_w: usize,
        src_h: usize,
        dst_w: usize,
        dst_h: usize,
        nv12: &mut [u8],
    ) {
        let y_plane_len = dst_w * dst_h;
        for y in 0..dst_h {
            let sy = y.min(src_h - 1);
            let src_row = sy * src_w * 4;
            let dst_row = y * dst_w;
            for x in 0..dst_w {
                let sx = x.min(src_w - 1);
                let off = src_row + sx * 4;
                let b = bgra[off] as i32;
                let g = bgra[off + 1] as i32;
                let r = bgra[off + 2] as i32;
                let y_val = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
                nv12[dst_row + x] = y_val.clamp(16, 235) as u8;
            }
        }
        let uv_base = y_plane_len;
        for y in (0..dst_h).step_by(2) {
            let sy0 = y.min(src_h - 1);
            let sy1 = (y + 1).min(src_h - 1);
            let row0 = sy0 * src_w * 4;
            let row1 = sy1 * src_w * 4;
            let uv_row = uv_base + (y / 2) * dst_w;
            for x in (0..dst_w).step_by(2) {
                let sx0 = x.min(src_w - 1);
                let sx1 = (x + 1).min(src_w - 1);
                let offs = [
                    row0 + sx0 * 4,
                    row0 + sx1 * 4,
                    row1 + sx0 * 4,
                    row1 + sx1 * 4,
                ];
                let mut r_sum = 0i32;
                let mut g_sum = 0i32;
                let mut b_sum = 0i32;
                for off in offs {
                    b_sum += bgra[off] as i32;
                    g_sum += bgra[off + 1] as i32;
                    r_sum += bgra[off + 2] as i32;
                }
                let r = r_sum >> 2;
                let g = g_sum >> 2;
                let b = b_sum >> 2;
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                nv12[uv_row + x] = u.clamp(16, 240) as u8;
                nv12[uv_row + x + 1] = v.clamp(16, 240) as u8;
            }
        }
    }

    #[test]
    fn bgra_to_nv12_matches_reference_byte_for_byte() {
        let cases = [
            (2usize, 2usize, 2usize, 2usize),
            (16, 8, 16, 8),
            (33, 17, 32, 16),
            (37, 19, 36, 18),
            (1920, 1080, 1920, 1080),
            (1921, 1081, 1920, 1080),
        ];
        for (sw, sh, dw, dh) in cases {
            let mut bgra = vec![0u8; sw * sh * 4];
            for (i, byte) in bgra.iter_mut().enumerate() {
                *byte = ((i * 37 + 11) % 251) as u8;
            }
            let mut fast = vec![0u8; dw * dh * 3 / 2];
            let mut reference = vec![0u8; dw * dh * 3 / 2];
            bgra_to_nv12(&bgra, sw, sh, dw, dh, &mut fast);
            bgra_to_nv12_reference(&bgra, sw, sh, dw, dh, &mut reference);
            assert_eq!(
                fast, reference,
                "尺寸 {sw}x{sh} -> {dw}x{dh} 的输出与优化前实现不一致"
            );
        }
    }

    #[test]
    fn bgra_to_nv12_converts_white_and_black_accurately() {
        // 2x2 纯白 BGRA -> Y=235, U=128, V=128
        let white = vec![255u8; 2 * 2 * 4];
        let mut nv12 = vec![0u8; 2 * 2 * 3 / 2];
        bgra_to_nv12(&white, 2, 2, 2, 2, &mut nv12);
        assert_eq!(&nv12[..4], &[235, 235, 235, 235]);
        assert_eq!(&nv12[4..6], &[128, 128]);

        // 2x2 纯黑 BGRA -> Y=16, U=128, V=128
        let black = vec![0u8; 2 * 2 * 4];
        bgra_to_nv12(&black, 2, 2, 2, 2, &mut nv12);
        assert_eq!(&nv12[..4], &[16, 16, 16, 16]);
        assert_eq!(&nv12[4..6], &[128, 128]);
    }
}
