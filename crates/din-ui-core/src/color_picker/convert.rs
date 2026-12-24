//! 颜色空间换算与文字解析。

use din_core::Rgba;

/// 将 RGB 转换为 HSV（`h: [0, 360)`, `s: [0, 1]`, `v: [0, 1]`）。
pub fn rgba_to_hsv(c: Rgba) -> (f32, f32, f32) {
    let r = c.r as f32 / 255.0;
    let g = c.g as f32 / 255.0;
    let b = c.b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

/// 将 HSVA（`h_deg: 0..360`, `s: 0..1`, `v: 0..1`, `alpha: 0..255`）转换为 `Rgba`。
pub fn hsv_to_rgba(h_deg: f32, s: f32, v: f32, alpha: u8) -> Rgba {
    let h6 = (h_deg.rem_euclid(360.0)) / 60.0;
    let c = v.clamp(0.0, 1.0) * s.clamp(0.0, 1.0);
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v.clamp(0.0, 1.0) - c;
    let (r, g, b) = match h6 as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Rgba::new(
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        alpha,
    )
}

pub fn parse_hex_color(raw: &str) -> Option<(u8, u8, u8, Option<u8>)> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some((r, g, b, None))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some((r, g, b, None))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some((r, g, b, Some(a)))
        }
        _ => None,
    }
}

pub fn parse_rgb_triplet(raw: &str) -> Option<(u8, u8, u8)> {
    let inner = raw
        .trim()
        .strip_prefix("rgb(")
        .or_else(|| raw.trim().strip_prefix("RGB("))
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(raw.trim());
    let nums: Vec<u8> = inner
        .split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u8>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() == 3 {
        Some((nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

pub fn parse_hsv_triplet(raw: &str) -> Option<(f32, f32, f32)> {
    let parts: Vec<&str> = raw
        .trim()
        .split([',', ' '])
        .map(|s| s.trim().trim_end_matches(['%', '°']))
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    let h = parts[0].parse::<f32>().ok()?;
    let s = parts[1].parse::<f32>().ok()?;
    let v = parts[2].parse::<f32>().ok()?;
    if !(0.0..=360.0).contains(&h) || !(0.0..=100.0).contains(&s) || !(0.0..=100.0).contains(&v) {
        return None;
    }
    Some((h.rem_euclid(360.0), s / 100.0, v / 100.0))
}

pub fn parse_any_color_string(raw: &str) -> Option<(u8, u8, u8, Option<u8>)> {
    if let Some(hex) = parse_hex_color(raw) {
        return Some(hex);
    }
    if let Some((r, g, b)) = parse_rgb_triplet(raw) {
        return Some((r, g, b, None));
    }
    if let Some((h, s, v)) = parse_hsv_triplet(raw) {
        let c = hsv_to_rgba(h, s, v, 255);
        return Some((c.r, c.g, c.b, None));
    }
    None
}
