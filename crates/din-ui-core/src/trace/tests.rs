use super::*;
use din_core::PhysicalRect;
use din_segment::View;

const FRAME: PhysicalRect = PhysicalRect::new(0, 0, 360, 240);

/// 白底上并排三个色块，中间隔 2 px，右边另有一个远处的方块。
fn picture() -> Vec<u8> {
    let colors = [[60, 60, 210], [60, 190, 80], [220, 130, 40]];
    let mut px = Vec::new();
    for y in 0..240 {
        for x in 0..360 {
            let block = (0..3).find(|i| (40 + i * 52..90 + i * 52).contains(&x));
            let [b, g, r] = match block {
                Some(i) if (80..160).contains(&y) => colors[i as usize],
                _ if (260..320).contains(&x) && (90..150).contains(&y) => [30, 30, 30],
                _ => [250, 250, 250],
            };
            px.extend([b, g, r, 255]);
        }
    }
    px
}

fn found(path: &[(i32, i32)], clip: PhysicalRect) -> Found {
    let px = picture();
    let path: Vec<_> = path
        .iter()
        .map(|&(x, y)| PhysicalPoint::new(x, y))
        .collect();
    let limit = Limit { clip, scale: 1.0 };
    find(View::new(&px, 360, 240).unwrap(), FRAME, &path, limit)
}

fn span(f: &Found) -> (i32, i32) {
    let points = f.outlines[f.level].rings.iter().flat_map(|r| &r.0);
    let xs: Vec<i32> = points.map(|p| p.x).collect();
    (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
}

fn close(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() <= 3 && (a.1 - b.1).abs() <= 3
}

fn sweep(from: i32, to: i32) -> Vec<(i32, i32)> {
    (from..=to).step_by(6).map(|x| (x, 120)).collect()
}

#[test]
fn a_fast_sweep_samples_the_middle_in_both_directions() {
    for path in [[(60, 120), (170, 120)], [(170, 120), (60, 120)]] {
        let f = found(&path, FRAME);
        assert!(close(span(&f), (40, 194)), "{:?}", span(&f));
        assert_eq!(f.outlines[f.level].rings.len(), 1);
    }
}

#[test]
fn touching_colors_stop_at_the_last_color_crossed() {
    let mut px = picture();
    for row in &mut px.as_chunks_mut::<{ 360 * 4 }>().0[80..160] {
        for x in [90, 142] {
            row.copy_within((x - 2) * 4..x * 4, x * 4);
        }
    }
    let path = [70, 120].map(|x| PhysicalPoint::new(x, 120));
    let limit = Limit {
        clip: FRAME,
        scale: 1.0,
    };
    let f = find(View::new(&px, 360, 240).unwrap(), FRAME, &path, limit);
    assert!(close(span(&f), (40, 144)), "{:?}", span(&f));
    assert_eq!(f.outlines[f.level].rings.len(), 1);
}

#[test]
fn a_sweep_skips_the_image_border_even_when_it_starts_on_it() {
    let mut px = picture();
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if (15..245).contains(&(i % 360)) && (45..195).contains(&(i / 360)) && p[0] == 250 {
            p[..3].fill(200);
        }
    }
    let path = [30, 220].map(|x| PhysicalPoint::new(x, 120));
    let limit = Limit {
        clip: FRAME,
        scale: 1.0,
    };
    let f = find(View::new(&px, 360, 240).unwrap(), FRAME, &path, limit);
    assert!(close(span(&f), (40, 194)), "{:?}", span(&f));
    assert_eq!(f.outlines[f.level].rings.len(), 1);
}

#[test]
fn a_nearly_full_screen_rectangle_alone_is_not_a_target() {
    let mut px = vec![255; 360 * 240 * 4];
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if (4..356).contains(&(i % 360)) && (4..236).contains(&(i / 360)) {
            p[..3].fill(150);
        }
    }
    let path = [40, 310].map(|x| PhysicalPoint::new(x, 130));
    let limit = Limit {
        clip: FRAME,
        scale: 1.0,
    };
    for len in [1, 2] {
        let f = find(
            View::new(&px, 360, 240).unwrap(),
            FRAME,
            &path[..len],
            limit,
        );
        assert!(f.outlines.is_empty());
    }
}

#[test]
fn a_sweep_joins_touching_blocks_into_one_ring() {
    let f = found(&sweep(60, 170), FRAME);
    let line = &f.outlines[f.level];
    assert_eq!(line.rings.len(), 1, "中间的缝要合上");
    assert!(close(span(&f), (40, 194)), "{:?}", span(&f));
}

/// 滑过空白处不会把整片背景也算进去，离得远的各自成圈，仍算一次描边。
#[test]
fn a_sweep_over_a_gap_ignores_the_background() {
    let f = found(&sweep(170, 290), FRAME);
    assert_eq!(f.outlines[f.level].rings.len(), 2);
    assert!(close(span(&f), (144, 320)), "{:?}", span(&f));
}

/// 先按物体选好再描边时，选区和物体一样大，不能把物体当成底色。
#[test]
fn an_object_that_fills_the_selection_is_not_the_background() {
    let block = PhysicalRect::new(40, 80, 50, 80);
    for grow in -2..=3 {
        let clip = PhysicalRect::from_ltrb(
            block.x - grow,
            block.y - grow,
            block.right() + grow,
            block.bottom() + grow,
        );
        let f = found(&[(60, 120)], clip);
        assert_eq!(f.outlines.len(), 1, "选区外扩 {grow}");
        assert!(close(span(&f), (40, 90)), "{:?}", span(&f));
    }
    // 选区整个落在色块里面，四周看不到边，仍算底色。
    let f = found(&[(65, 120)], PhysicalRect::new(50, 95, 30, 50));
    assert!(f.outlines.is_empty());
}

/// 滑出选区的部分不算。
#[test]
fn a_sweep_stops_at_the_selection() {
    let f = found(&sweep(60, 170), PhysicalRect::new(20, 20, 71, 200));
    assert!(close(span(&f), (40, 90)), "{:?}", span(&f));
}

#[test]
fn a_shaky_click_is_still_a_click() {
    let mut t = Tracer::default();
    t.press(PhysicalPoint::new(10, 10));
    t.drag(PhysicalPoint::new(15, 11));
    t.release(1.0);
    t.press(PhysicalPoint::new(10, 10));
    t.drag(PhysicalPoint::new(40, 10));
    t.release(1.0);
    assert_eq!(t.next().unwrap().len(), 1);
    t.running = true;
    assert!(t.next().is_none(), "上一个没回来时先等着");
    t.running = false;
    assert_eq!(t.next().unwrap().len(), 2);
    assert!(t.next().is_none());
}
