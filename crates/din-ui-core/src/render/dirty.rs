//! 脏矩形运算与像素拷贝。

use super::cache::MonitorCache;
use crate::session::CaptureSession;
use crate::theme::ACCENT;
use din_core::{CapturedFrame, PhysicalRect};

#[inline]
pub fn push_clamped(out: &mut Vec<PhysicalRect>, r: PhysicalRect, bounds: PhysicalRect) {
    if let Some(inter) = r.intersect(&bounds) {
        if inter.width > 0 && inter.height > 0 {
            out.push(inter);
        }
    }
}

#[inline]
pub fn copy_rect_from_slice(dst: &mut [u8], src: &[u8], width_px: usize, r: PhysicalRect) {
    if r.width == 0 || r.height == 0 {
        return;
    }
    let stride = width_px * 4;
    let x0 = r.x as usize * 4;
    let x1 = r.right() as usize * 4;
    for y in r.y as usize..r.bottom() as usize {
        let off = y * stride;
        dst[off + x0..off + x1].copy_from_slice(&src[off + x0..off + x1]);
    }
}

/// 计算矩形差集 `a \ b`，最多产生 4 个互不重叠的子矩形（零堆分配）。
pub fn rect_subtract_stack(a: PhysicalRect, b: PhysicalRect, out: &mut [PhysicalRect; 4]) -> usize {
    let Some(inter) = a.intersect(&b) else {
        if a.width > 0 && a.height > 0 {
            out[0] = a;
            return 1;
        }
        return 0;
    };
    let mut n = 0;
    if inter.y > a.y {
        out[n] = PhysicalRect::new(a.x, a.y, a.width, (inter.y - a.y) as u32);
        n += 1;
    }
    if a.bottom() > inter.bottom() {
        out[n] = PhysicalRect::new(
            a.x,
            inter.bottom(),
            a.width,
            (a.bottom() - inter.bottom()) as u32,
        );
        n += 1;
    }
    if inter.x > a.x {
        out[n] = PhysicalRect::new(a.x, inter.y, (inter.x - a.x) as u32, inter.height);
        n += 1;
    }
    if a.right() > inter.right() {
        out[n] = PhysicalRect::new(
            inter.right(),
            inter.y,
            (a.right() - inter.right()) as u32,
            inter.height,
        );
        n += 1;
    }
    n
}

#[inline]
/// 把选区里的原图拷上来；选中物体时，物体以外仍是压暗的，边上描一圈细线。
pub fn copy_rect_from_snapshot(
    dst: &mut [u8],
    session: &CaptureSession,
    cache: &MonitorCache,
    dst_width_px: usize,
    r: PhysicalRect,
) {
    if r.width == 0 || r.height == 0 {
        return;
    }
    let snapshot = &session.snapshot;
    let dst_stride = dst_width_px * 4;
    let src_stride = snapshot.width() as usize * 4;
    let dst_x0 = r.x as usize * 4;
    let src_x0 = (cache.src_x0 + r.x as usize) * 4;
    let row_bytes = r.width as usize * 4;
    for y in r.y as usize..r.bottom() as usize {
        let dst_off = y * dst_stride + dst_x0;
        let src_off = (cache.src_y0 + y) * src_stride + src_x0;
        dst[dst_off..dst_off + row_bytes]
            .copy_from_slice(&snapshot.bgra[src_off..src_off + row_bytes]);
    }
    if let Some(cut) = session.cut() {
        let line = if session.scale_for_rect(cut.bounds) < 1.5 {
            1
        } else {
            2
        };
        // 画布原点在桌面上的位置。
        let ox = snapshot.bounds.x + cache.src_x0 as i32;
        let oy = snapshot.bounds.y + cache.src_y0 as i32;
        veil_outside_cut(
            dst,
            cache,
            dst_width_px,
            cut,
            r.translated(ox, oy),
            (ox, oy),
            line,
        );
    }
}

/// `r` 是桌面坐标，`origin` 是画布左上角在桌面上的位置，`line` 是描边宽度。
fn veil_outside_cut(
    dst: &mut [u8],
    cache: &MonitorCache,
    dst_width_px: usize,
    cut: &CapturedFrame,
    r: PhysicalRect,
    origin: (i32, i32),
    line: i32,
) {
    let Some(r) = r.intersect(&cut.bounds) else {
        return;
    };
    let (w, h) = (cut.width() as i32, cut.height() as i32);
    let alpha = |x: i32, y: i32| {
        let inside = x >= 0 && y >= 0 && x < w && y < h;
        if inside {
            cut.bgra[(y * w + x) as usize * 4 + 3]
        } else {
            0
        }
    };
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            let (cx, cy) = (x - cut.bounds.x, y - cut.bounds.y);
            let a = alpha(cx, cy) as u32;
            if a == 255 {
                continue;
            }
            let i = ((y - origin.1) as usize * dst_width_px + (x - origin.0) as usize) * 4;
            let edge = a < 128
                && (1..=line).any(|d| {
                    alpha(cx - d, cy) >= 128
                        || alpha(cx + d, cy) >= 128
                        || alpha(cx, cy - d) >= 128
                        || alpha(cx, cy + d) >= 128
                });
            if edge {
                dst[i..i + 3].copy_from_slice(&[ACCENT.b, ACCENT.g, ACCENT.r]);
                continue;
            }
            for c in i..i + 3 {
                let (raw, veil) = (dst[c] as u32, cache.veiled_bgra[c] as u32);
                dst[c] = ((raw * a + veil * (255 - a)) / 255) as u8;
            }
        }
    }
}

pub fn restore_base_rect(
    dst: &mut [u8],
    session: &CaptureSession,
    cache: &MonitorCache,
    width_px: usize,
    curr_highlight: Option<PhysicalRect>,
    r: PhysicalRect,
) {
    if let Some(hl) = curr_highlight {
        if let Some(inter) = r.intersect(&hl) {
            copy_rect_from_snapshot(dst, session, cache, width_px, inter);
        }
        let mut strips = [PhysicalRect::default(); 4];
        let n = rect_subtract_stack(r, hl, &mut strips);
        for &s in &strips[..n] {
            copy_rect_from_slice(dst, &cache.veiled_bgra, width_px, s);
        }
    } else {
        copy_rect_from_slice(dst, &cache.veiled_bgra, width_px, r);
    }
}

#[inline]
pub fn rects_any_intersect(a: &[PhysicalRect], b: &[PhysicalRect]) -> bool {
    for ra in a {
        for rb in b {
            if ra.intersect(rb).is_some() {
                return true;
            }
        }
    }
    false
}

#[inline]
pub fn rect_union(a: PhysicalRect, b: PhysicalRect) -> PhysicalRect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    PhysicalRect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
}

/// 合并重叠或紧邻的局部脏区，减少 `BitBlt` 调用次数，同时避免将远距离小块错误合并为全屏大块。
pub fn coalesce_dirty_rects(raw: Vec<PhysicalRect>, bounds: PhysicalRect) -> Vec<PhysicalRect> {
    let mut list: Vec<PhysicalRect> = Vec::with_capacity(raw.len());
    for r in raw {
        if let Some(clamped) = r.intersect(&bounds) {
            if clamped.width > 0 && clamped.height > 0 {
                list.push(clamped);
            }
        }
    }
    if list.len() <= 1 {
        return list;
    }

    // 贪心合并：仅当两个矩形重叠，或合并后新增浪费面积很小（<= 8192 px）时合并。
    let mut changed = true;
    while changed && list.len() > 1 {
        changed = false;
        'outer: for i in 0..list.len() {
            for j in (i + 1)..list.len() {
                let a = list[i];
                let b = list[j];
                let u = rect_union(a, b);
                let ua = u.width as u64 * u.height as u64;
                let sa = a.width as u64 * a.height as u64 + b.width as u64 * b.height as u64;
                if a.intersect(&b).is_some() || ua <= sa + 8192 {
                    list[i] = u;
                    list.swap_remove(j);
                    changed = true;
                    break 'outer;
                }
            }
        }
    }

    let total_area: u64 = list.iter().map(|r| r.width as u64 * r.height as u64).sum();
    let full_area = bounds.width as u64 * bounds.height as u64;
    if total_area * 100 >= full_area * 65 {
        return vec![bounds];
    }
    list
}

pub fn blit_cached_background(
    session: &CaptureSession,
    mb: PhysicalRect,
    cache: &MonitorCache,
    dst_bgra: &mut [u8],
) {
    dst_bgra.copy_from_slice(&cache.veiled_bgra);

    let Some(sel) = session.active_highlight().and_then(|s| s.intersect(&mb)) else {
        return;
    };

    let local = PhysicalRect::new(sel.x - mb.x, sel.y - mb.y, sel.width, sel.height);
    copy_rect_from_snapshot(dst_bgra, session, cache, mb.width as usize, local);
}
