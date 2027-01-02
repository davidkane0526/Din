//! 悬浮工具条与提示气泡的摆放。坐标都是桌面物理像素。

use din_core::{PhysicalPoint, PhysicalRect};

fn overlaps(a: PhysicalRect, b: PhysicalRect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// 恢复窗口位置用：在任一屏幕上还看得见、抓得到就不动，否则挪进最近的屏幕。
pub fn keep_on_screen(rect: PhysicalRect, screens: &[PhysicalRect]) -> PhysicalPoint {
    const GRIP: u32 = 48;
    let here = PhysicalPoint::new(rect.x, rect.y);
    let reachable = |s: &PhysicalRect| {
        rect.intersect(s)
            .is_some_and(|v| v.width >= GRIP.min(rect.width) && v.height >= GRIP.min(rect.height))
    };
    if screens.iter().any(reachable) {
        return here;
    }
    let inside = |s: &PhysicalRect| {
        // 比屏幕还大时对齐左上角。
        let fit =
            |at: i32, size: u32, lo: i32, len: u32| at.min(lo + len as i32 - size as i32).max(lo);
        PhysicalPoint::new(
            fit(rect.x, rect.width, s.x, s.width),
            fit(rect.y, rect.height, s.y, s.height),
        )
    };
    screens
        .iter()
        .map(inside)
        .min_by_key(|p| i64::from(p.x.abs_diff(here.x)) + i64::from(p.y.abs_diff(here.y)))
        .unwrap_or(here)
}

/// 悬浮栏默认贴在选区右下方，触底时翻到上方。`work` 是锚点所在显示器的工作区，
/// 副屏负坐标与侧边任务栏都靠它钳制，不能用主屏尺寸代替。
pub fn floating_bar_pos(
    anchor: PhysicalRect,
    (bar_w, bar_h): (i32, i32),
    scale: f32,
    work: PhysicalRect,
) -> (i32, i32) {
    let margin = (10.0 * scale).round() as i32;
    let min_x = work.x + 8;
    let x = (anchor.right() - bar_w).clamp(min_x, (work.right() - bar_w - 8).max(min_x));
    let min_y = work.y + 8;
    let y = if anchor.bottom() + margin + bar_h + 8 <= work.bottom() {
        anchor.bottom() + margin
    } else if anchor.y - margin - bar_h >= min_y {
        anchor.y - margin - bar_h
    } else {
        (anchor.bottom() - margin - bar_h).clamp(min_y, (work.bottom() - bar_h - 8).max(min_y))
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
    work: PhysicalRect,
) -> (i32, i32) {
    let center = bar.x + btn.x + btn.width as i32 / 2;
    let min_x = work.x + 8;
    let x = (center - tip_w / 2).clamp(min_x, (work.right() - tip_w - 8).max(min_x));
    let above = bar.y - gap - tip_h;
    let below = bar.bottom() + gap;
    let fits_above = above >= work.y + 4;
    let fits_below = below + tip_h <= work.bottom() - 4;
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
        below.min((work.bottom() - tip_h - 4).max(work.y + 4))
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

    const SCREEN: PhysicalRect = PhysicalRect::new(0, 0, 1920, 1080);

    #[test]
    fn a_window_from_an_unplugged_screen_moves_into_view() {
        let main = PhysicalRect::new(0, 0, 1920, 1080);
        let side = PhysicalRect::new(1920, 0, 2560, 1440);
        let pin = |x, y| PhysicalRect::new(x, y, 400, 300);
        let at = |rect, screens: &[PhysicalRect]| {
            let p = keep_on_screen(rect, screens);
            (p.x, p.y)
        };
        assert_eq!(at(pin(3000, 900), &[main, side]), (3000, 900));
        // 副屏拔掉后挪到主屏右边缘，纵向不变或收进屏幕。
        assert_eq!(at(pin(3000, 200), &[main]), (1520, 200));
        assert_eq!(at(pin(3000, 900), &[main]), (1520, 780));
        // 半露在外、还抓得到的不动；只剩一条边的收回来。
        assert_eq!(at(pin(-200, 100), &[main]), (-200, 100));
        assert_eq!(at(pin(-390, 100), &[main]), (0, 100));
        // 比屏幕大的对齐左上角；没有屏幕信息时不动。
        let huge = PhysicalRect::new(5000, 5000, 3000, 2000);
        assert_eq!(at(huge, &[main]), (0, 0));
        assert_eq!(at(huge, &[]), (5000, 5000));
    }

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

    #[test]
    fn bar_and_tooltip_stay_on_a_negative_coordinate_screen() {
        // 副屏在主屏左侧（负坐标），底部任务栏占 40px：工作区 -1920..0 × 0..1040。
        let work = PhysicalRect::new(-1920, 0, 1920, 1040);
        let sel = PhysicalRect::new(-1600, 300, 600, 200);
        assert_eq!(floating_bar_pos(sel, (300, 40), 1.0, work), (-1300, 510));
        // 选区贴工作区底边：翻到选区上方，不压任务栏。
        let low = PhysicalRect::new(-1600, 800, 600, 200);
        assert_eq!(floating_bar_pos(low, (300, 40), 1.0, work), (-1300, 750));
        // 选区占满副屏工作区：钳在工作区内侧。
        assert_eq!(floating_bar_pos(work, (300, 40), 1.0, work), (-308, 990));
        // 提示气泡同样不被钳回主屏。
        let bar = PhysicalRect::new(-1300, 510, 300, 40);
        let btn = PhysicalRect::new(100, 4, 32, 32);
        assert_eq!(tooltip_pos(bar, btn, None, (80, 30), 6, work), (-1224, 474));
    }
}
