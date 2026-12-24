//! 屏幕像素标尺。

use super::super::push_clamped;
use crate::session::CaptureSession;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ACCENT, TEXT_PRIMARY as RULER_TEXT};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

pub fn collect_ruler_bounds(
    sel_local: Option<PhysicalRect>,
    cursor_local: Option<PhysicalPoint>,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let mw = mb.width as i32;
    let mh = mb.height as i32;
    let strip = (20.0 * scale).round() as i32;

    if let Some(sel) = sel_local {
        let sx = sel.x;
        let sy = sel.y;
        let sw = sel.width as i32;
        let sh = sel.height as i32;
        let top_y = if sy >= strip + 4 {
            sy - strip - 2
        } else {
            sy + 2
        };
        push_clamped(
            out,
            PhysicalRect::new(
                sx - 2,
                top_y - 2,
                (sw + 6).max(0) as u32,
                (strip + 4) as u32,
            ),
            mon_local,
        );
        let left_x = if sx >= strip + 4 {
            sx - strip - 2
        } else {
            sx + 2
        };
        push_clamped(
            out,
            PhysicalRect::new(
                left_x - 2,
                sy - 2,
                (strip + 4) as u32,
                (sh + 6).max(0) as u32,
            ),
            mon_local,
        );
    } else if let Some(cur) = cursor_local {
        push_clamped(
            out,
            PhysicalRect::new(0, 0, mw as u32, (strip + 2) as u32),
            mon_local,
        );
        push_clamped(
            out,
            PhysicalRect::new(0, strip, (strip + 2) as u32, (mh - strip).max(0) as u32),
            mon_local,
        );
        push_clamped(
            out,
            PhysicalRect::new(0, cur.y - 2, mw as u32, 5),
            mon_local,
        );
        push_clamped(
            out,
            PhysicalRect::new(cur.x - 2, 0, 5, mh as u32),
            mon_local,
        );
    }
}

/// 屏幕像素标尺：未框选时绘制全屏十字测距线与顶/左侧像素刻度条；框选后沿选区上/左边缘标出相对像素刻度。
pub fn draw_pixel_ruler(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let mw = mb.width as i32;
    let mh = mb.height as i32;
    let strip = (20.0 * scale).round() as i32;
    let bg = Rgba::new(15, 23, 42, 215);
    let tick_minor = Rgba::new(203, 213, 225, 165);
    let tick_major = Rgba::new(248, 250, 252, 240);
    let guide_line = Rgba::new(56, 189, 248, 175);

    if let Some(sel) = session.selection.and_then(|s| s.intersect(&mb)) {
        let sx = sel.x - mb.x;
        let sy = sel.y - mb.y;
        let sw = sel.width as i32;
        let sh = sel.height as i32;

        // 顶部水平像素标尺条
        let top_y = if sy >= strip + 4 {
            sy - strip - 2
        } else {
            sy + 2
        };
        surface.fill_rect(sx, top_y, sw, strip, bg);
        let mut x = 0;
        while x <= sw {
            let major = x % 100 == 0;
            let mid = x % 50 == 0;
            let len = if major {
                (10.0 * scale).round() as i32
            } else if mid {
                (7.0 * scale).round() as i32
            } else {
                (4.0 * scale).round() as i32
            };
            surface.fill_rect(
                sx + x,
                top_y + strip - len,
                1,
                len,
                if major { tick_major } else { tick_minor },
            );
            if major && x + 28 < sw {
                texts.push(TextRun {
                    x: sx + x + 3,
                    y: top_y + 1,
                    width: (36.0 * scale).round() as i32,
                    height: (12.0 * scale).round() as i32,
                    text: x.to_string(),
                    style: TextStyle::MonoRegular,
                    align: TextAlign::Left,
                    color: RULER_TEXT,
                });
            }
            x += 10;
        }

        // 左侧垂直像素标尺条
        let left_x = if sx >= strip + 4 {
            sx - strip - 2
        } else {
            sx + 2
        };
        surface.fill_rect(left_x, sy, strip, sh, bg);
        let mut y = 0;
        while y <= sh {
            let major = y % 100 == 0;
            let mid = y % 50 == 0;
            let len = if major {
                (10.0 * scale).round() as i32
            } else if mid {
                (7.0 * scale).round() as i32
            } else {
                (4.0 * scale).round() as i32
            };
            surface.fill_rect(
                left_x + strip - len,
                sy + y,
                len,
                1,
                if major { tick_major } else { tick_minor },
            );
            if major && y > 0 && y + 14 < sh {
                texts.push(TextRun {
                    x: left_x + 1,
                    y: sy + y + 2,
                    width: strip - 2,
                    height: (12.0 * scale).round() as i32,
                    text: y.to_string(),
                    style: TextStyle::MonoRegular,
                    align: TextAlign::Left,
                    color: RULER_TEXT,
                });
            }
            y += 10;
        }
    } else if mb.contains(session.cursor) {
        let cx = session.cursor.x - mb.x;
        let cy = session.cursor.y - mb.y;

        // 全屏十字准星测距参考线
        surface.fill_rect(0, cy, mw, 1, guide_line);
        surface.fill_rect(cx, 0, 1, mh, guide_line);

        // 屏幕顶部与左侧全局像素标尺
        surface.fill_rect(0, 0, mw, strip, bg);
        surface.fill_rect(0, strip, strip, (mh - strip).max(0), bg);
        let mut x = 0;
        while x < mw {
            let major = x % 100 == 0;
            let mid = x % 50 == 0;
            let len = if major {
                (10.0 * scale).round() as i32
            } else if mid {
                (7.0 * scale).round() as i32
            } else {
                (4.0 * scale).round() as i32
            };
            surface.fill_rect(
                x,
                strip - len,
                1,
                len,
                if major { tick_major } else { tick_minor },
            );
            if major && x > 0 && x + 36 < mw {
                texts.push(TextRun {
                    x: x + 3,
                    y: 1,
                    width: (36.0 * scale).round() as i32,
                    height: (12.0 * scale).round() as i32,
                    text: x.to_string(),
                    style: TextStyle::MonoRegular,
                    align: TextAlign::Left,
                    color: RULER_TEXT,
                });
            }
            x += 10;
        }
        let mut y = 0;
        while y < mh {
            let major = y % 100 == 0;
            let mid = y % 50 == 0;
            let len = if major {
                (10.0 * scale).round() as i32
            } else if mid {
                (7.0 * scale).round() as i32
            } else {
                (4.0 * scale).round() as i32
            };
            surface.fill_rect(
                strip - len,
                y,
                len,
                1,
                if major { tick_major } else { tick_minor },
            );
            y += 10;
        }
        // 高亮当前光标在标尺上的投影刻度
        surface.fill_rect(cx - 1, 0, 3, strip, ACCENT);
        surface.fill_rect(0, cy - 1, strip, 3, ACCENT);
    }
}
