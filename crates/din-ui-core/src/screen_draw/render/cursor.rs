//! 描边光标。纯色圆点固定取样位置，只有四周的蓝色辉光缓慢明暗变化。

/// 返回奇数边长和原生光标使用的直通 BGRA，热点在正中。phase 是一次呼吸的进度。
pub fn trace_cursor(scale: f32, phase: f32) -> (usize, Vec<u8>) {
    let scale = scale.clamp(1.0, 4.0);
    let mid = (14.0 * scale).ceil() as i32;
    let size = (2 * mid + 1) as usize;
    let mut pixels = Vec::with_capacity(size * size * 4);
    let light = 0.5 - 0.5 * (std::f32::consts::TAU * phase).cos();
    for y in -mid..=mid {
        for x in -mid..=mid {
            let (x, y) = (x as f32 / scale, y as f32 / scale);
            let d2 = x * x + y * y;
            let dot = ((2.25 - d2.sqrt()) * scale + 0.5).clamp(0.0, 1.0);
            // 两层光晕共用圆心，近处集中、远处柔和，边缘自然过渡到全透明。
            let fade = |radius: f32| (1.0 - d2 / (radius * radius)).max(0.0).powi(4);
            let glow = (170.0 + 45.0 * light) * fade(7.0) + (50.0 + 66.0 * light) * fade(14.0);
            let alpha = (255.0 * dot + glow * (1.0 - dot)).round() as u8;
            if alpha == 0 {
                pixels.extend([0; 4]);
                continue;
            }
            // 圆点内部颜色完全一致，仅在一个物理像素宽的抗锯齿边缘混色。
            let green = 124.0 + 109.0 * dot;
            let red = 100.0 * dot;
            pixels.extend([255, green as u8, red as u8, alpha]);
        }
    }
    (size, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_soft_glow_breathes_around_the_sample_point() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0, 4.0] {
            let (size, a) = trace_cursor(scale, 0.0);
            let (_, b) = trace_cursor(scale, 0.5);
            assert_ne!(a, b);
            assert_eq!(size % 2, 1);
            assert_eq!(a, trace_cursor(scale, 1.0).1);
            let center = size * size / 2 * 4;
            assert_eq!(&a[center..center + 4], &b[center..center + 4]);
            assert_eq!(a[center + 3], 255);
            for pixels in [&a, &b] {
                assert_eq!(&pixels[..4], &[0; 4]);
                let step = scale.round() as usize * 4;
                for pos in [
                    center,
                    center - step,
                    center + step,
                    center - size * step,
                    center + size * step,
                ] {
                    assert_eq!(&pixels[pos..pos + 4], &[255, 233, 100, 255]);
                }
                let points = pixels.as_chunks::<4>().0;
                assert!(points.iter().eq(points.iter().rev()));
                let radius = &pixels[center..center + size.div_ceil(2) * 4];
                assert!(radius
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .rev()
                    .is_sorted_by_key(|p| p[3]));
            }
        }
    }
}
