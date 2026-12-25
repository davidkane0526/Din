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
