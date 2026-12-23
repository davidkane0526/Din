//! 悬浮工具条与提示气泡的摆放。坐标都是桌面物理像素。

use din_core::PhysicalRect;

fn overlaps(a: PhysicalRect, b: PhysicalRect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// 悬浮栏默认贴在选区右下方，触底时翻到上方。
pub fn floating_bar_pos(
    anchor: PhysicalRect,
    (bar_w, bar_h): (i32, i32),
    scale: f32,
    (screen_w, screen_h): (i32, i32),
) -> (i32, i32) {
    let margin = (10.0 * scale).round() as i32;
    let x = (anchor.right() - bar_w).clamp(8, (screen_w - bar_w - 8).max(8));
    let y = if anchor.bottom() + margin + bar_h + 8 <= screen_h {
        anchor.bottom() + margin
    } else if anchor.y - margin - bar_h >= 8 {
        anchor.y - margin - bar_h
    } else {
        (anchor.bottom() - margin - bar_h).max(8)
    };
    (x, y)
}

/// 提示弹在工具条上方，放不下时弹在下方；有 `avoid` 时优先选不遮住它的一侧。
pub fn tooltip_pos(
    bar: PhysicalRect,
    btn: PhysicalRect,
    avoid: Option<PhysicalRect>,
    (tip_w, tip_h): (i32, i32),
    gap: i32,
    (screen_w, screen_h): (i32, i32),
) -> (i32, i32) {
    let center = bar.x + btn.x + btn.width as i32 / 2;
    let x = (center - tip_w / 2).clamp(8, (screen_w - tip_w - 8).max(8));
    let above = bar.y - gap - tip_h;
    let below = bar.bottom() + gap;
    let fits_above = above >= 4;
    let fits_below = below + tip_h <= screen_h - 4;
    let clear = |y: i32| {
        avoid.is_none_or(|a| !overlaps(PhysicalRect::new(x, y, tip_w as u32, tip_h as u32), a))
    };
    let y = if fits_above && clear(above) {
        above
    } else if fits_below && clear(below) {
        below
    } else if fits_above {
        above
    } else {
        below.min((screen_h - tip_h - 4).max(4))
    };
    (x, y)
}

/// 提示贴在按钮侧边并与按钮垂直居中：工具条在屏幕右半时向左弹，否则向右。
pub fn tooltip_beside_pos(
    bar: PhysicalRect,
    btn: PhysicalRect,
    (tip_w, tip_h): (i32, i32),
    gap: i32,
    work: PhysicalRect,
) -> (i32, i32) {
    let left = bar.x - gap - tip_w;
    let right = bar.right() + gap;
    let prefer_left = (bar.x + bar.right()) / 2 > (work.x + work.right()) / 2;
    let x = if prefer_left && left >= work.x + 4 {
        left
    } else if !prefer_left && right + tip_w <= work.right() - 4 {
        right
    } else if left >= work.x + 4 {
        left
    } else {
        right.min((work.right() - tip_w - 4).max(work.x + 4))
    };
    let center = bar.y + btn.y + btn.height as i32 / 2;
    let y = (center - tip_h / 2).clamp(work.y + 4, (work.bottom() - tip_h - 4).max(work.y + 4));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32) = (1920, 1080);

    #[test]
    fn bar_flips_above_a_selection_near_the_bottom() {
        let at = |y| floating_bar_pos(PhysicalRect::new(400, y, 600, 200), (300, 40), 1.0, SCREEN);
        assert_eq!(at(300), (700, 510));
        assert_eq!(at(860), (700, 810));
        // 选区占满屏幕时放在选区内侧。
        let full = PhysicalRect::new(0, 0, 1920, 1080);
        assert_eq!(floating_bar_pos(full, (300, 40), 1.0, SCREEN), (1612, 1030));
    }

    #[test]
    fn tooltip_avoids_covering_the_selection() {
        let bar = PhysicalRect::new(600, 500, 400, 40);
        let btn = PhysicalRect::new(100, 4, 32, 32);
        let tip = (80, 30);
        assert_eq!(tooltip_pos(bar, btn, None, tip, 6, SCREEN), (676, 464));
        let above = PhysicalRect::new(400, 200, 700, 295);
        assert_eq!(
            tooltip_pos(bar, btn, Some(above), tip, 6, SCREEN),
            (676, 546)
        );
    }

    #[test]
    fn side_tooltip_points_away_from_the_nearest_edge() {
        let work = PhysicalRect::new(0, 0, 1920, 1040);
        let btn = PhysicalRect::new(4, 100, 32, 32);
        let at = |x| tooltip_beside_pos(PhysicalRect::new(x, 200, 40, 500), btn, (80, 30), 6, work);
        assert_eq!(at(1860), (1774, 301));
        assert_eq!(at(20), (66, 301));
    }
}
