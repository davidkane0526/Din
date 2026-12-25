use super::*;

/// 测试画面：整块底色，再往上画矩形。
struct Canvas {
    px: Vec<u8>,
    w: usize,
    h: usize,
}

type Rgb = [u8; 3];

impl Canvas {
    fn new(w: usize, h: usize, color: Rgb) -> Self {
        let mut c = Self {
            px: vec![255; w * h * 4],
            w,
            h,
        };
        c.rect(0, 0, w, h, color);
        c
    }

    fn rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, color: Rgb) {
        self.shape(
            |x, y| (x >= x0 && x < x1 && y >= y0 && y < y1) as u8 as f32,
            |_, _| color,
        );
    }

    /// 按覆盖率混合，覆盖率介于 0 和 1 之间就是抗锯齿边。
    fn shape(&mut self, cover: impl Fn(usize, usize) -> f32, color: impl Fn(usize, usize) -> Rgb) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (a, new) = (cover(x, y), color(x, y));
                let p = &mut self.px[(y * self.w + x) * 4..][..3];
                for (old, new) in p.iter_mut().zip([new[2], new[1], new[0]]) {
                    *old = (*old as f32 + (new as f32 - *old as f32) * a).round() as u8;
                }
            }
        }
    }

    /// 假文字：一排 2 px 宽的竖笔画。
    fn text(&mut self, x: usize, y: usize, strokes: usize, color: Rgb) {
        for k in 0..strokes {
            self.rect(x + k * 5, y, x + k * 5 + 2, y + 9, color);
        }
    }

    /// 每个像素随机加减几级，模拟显微图和照片。
    fn noise(&mut self, amount: i32) {
        let mut rng = Rng(7);
        for v in &mut self.px {
            let d = rng.next() as i32 % (amount * 2 + 1) - amount;
            *v = (*v as i32 + d).clamp(0, 255) as u8;
        }
    }

    fn view(&self) -> View<'_> {
        View::new(&self.px, self.w, self.h).unwrap()
    }

    fn click(&self, x: usize, y: usize) -> Cutout {
        Selector::click(self.view(), x, y)
            .unwrap()
            .cutout(self.view(), true)
    }
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }
}

/// 到圆边的覆盖率。
fn disc(cx: f32, cy: f32, r: f32) -> impl Fn(usize, usize) -> f32 {
    move |x, y| {
        let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
        (r + 0.5 - d).clamp(0.0, 1.0)
    }
}

/// 选区占用的范围（右下不含）与像素数。
fn extent(c: &Cutout) -> ([i32; 4], usize) {
    let (mut b, mut n) = ([i32::MAX, i32::MAX, 0, 0], 0);
    for (i, _) in c.alpha.iter().enumerate().filter(|(_, &a)| a >= 128) {
        let (x, y) = ((i % c.width) as i32 + c.x, (i / c.width) as i32 + c.y);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        n += 1;
    }
    (b, n)
}

fn assert_rect(c: &Cutout, want: [i32; 4]) {
    let area = (want[2] - want[0]) * (want[3] - want[1]);
    assert_eq!(extent(c), (want, area as usize));
}

const WHITE: Rgb = [255, 255, 255];
const BLUE: Rgb = [0, 103, 192];

#[test]
fn click_selects_button_and_fills_its_text() {
    let mut c = Canvas::new(200, 120, WHITE);
    c.rect(40, 30, 140, 62, BLUE);
    c.text(60, 41, 9, WHITE);
    assert_rect(&c.click(45, 35), [40, 30, 140, 62]);
}

#[test]
fn click_on_text_selects_what_is_behind_it() {
    let mut c = Canvas::new(200, 120, WHITE);
    c.rect(40, 30, 140, 62, BLUE);
    c.text(60, 41, 9, WHITE);
    assert_rect(&c.click(65, 45), [40, 30, 140, 62]);
}

#[test]
fn faint_item_in_dark_theme() {
    // 深色界面里，选中项和背景常常只差几级。
    let mut c = Canvas::new(200, 120, [32, 32, 32]);
    c.rect(20, 40, 180, 72, [38, 38, 38]);
    c.text(40, 51, 12, [230, 230, 230]);
    assert_rect(&c.click(30, 45), [20, 40, 180, 72]);
}

#[test]
fn gradient_does_not_split_an_object() {
    let mut c = Canvas::new(240, 120, WHITE);
    let inside =
        |x: usize, y: usize| ((30..210).contains(&x) && (30..90).contains(&y)) as u8 as f32;
    c.shape(inside, |x, _| [40, 60 + (x / 3) as u8, 200]);
    assert_rect(&c.click(60, 50), [30, 30, 210, 90]);
}

#[test]
fn grow_and_shrink_walk_through_nested_layers() {
    let mut c = Canvas::new(300, 200, [243, 243, 243]);
    c.rect(20, 20, 280, 180, WHITE);
    c.rect(60, 60, 160, 100, BLUE);
    let v = c.view();
    let mut s = Selector::click(v, 70, 70).unwrap();
    assert_rect(&s.cutout(v, false), [60, 60, 160, 100]);
    // 蓝色到白色之间差得很远，淹出按钮后整张画面一起连通。
    let mut card = Selector::click(v, 30, 30).unwrap();
    assert_rect(&card.cutout(v, false), [20, 20, 280, 180]);
    assert!(card.grow(v));
    assert_rect(&card.cutout(v, false), [0, 0, 300, 200]);
    assert!(card.shrink(v));
    assert_rect(&card.cutout(v, false), [20, 20, 280, 180]);
    while s.shrink(v) {}
    assert!(!s.shrink(v));
    assert_rect(&s.cutout(v, false), [60, 60, 160, 100]);
}

#[test]
fn noisy_flake_like_the_original_tool() {
    let mut c = Canvas::new(300, 240, [150, 120, 160]);
    let (cx, cy, r) = (150.0, 120.0, 60.0);
    c.shape(disc(cx, cy, r), |_, _| [138, 118, 168]);
    c.noise(3);
    let cut = c.click(150, 120);
    let area = extent(&cut).1 as f32;
    let want = std::f32::consts::PI * r * r;
    assert!((area / want - 1.0).abs() < 0.03, "{area} / {want}");
    let rings = cut.outline();
    assert_eq!(rings.len(), 1);
    // 噪声让边缘有起伏，化简又偏爱留下最突出的点，所以放宽到两三个像素。
    let off = |p: &Pt| ((p.0 - cx).hypot(p.1 - cy) - r).abs();
    let mean = rings[0].iter().map(off).sum::<f32>() / rings[0].len() as f32;
    let most = rings[0].iter().map(off).fold(0.0, f32::max);
    assert!(mean < 1.5 && most < 3.0, "{mean} {most}");
}

#[test]
fn flake_on_noisy_substrate_keeps_the_tip_and_excludes_other_colors() {
    let mut c = Canvas::new(320, 240, [120, 90, 132]);
    let inside = |x: usize, y: usize| (60..260).contains(&x) && y.abs_diff(120) * 3 < 260 - x;
    c.shape(
        |x, y| inside(x, y) as u8 as f32,
        |x, _| [92 + (x / 24) as u8, 78, 123],
    );
    c.rect(70, 94, 90, 124, [42, 142, 168]);
    c.noise(3);
    let (layers, best) = objects(c.view(), 126, 124, 1.0, true);
    let cut = &layers[best].cut;
    assert!(cut.contains(247, 120));
    assert!(!cut.contains(80, 110));
    let (mut intersection, mut union) = (0, 0);
    for y in 0..c.h {
        for x in 0..c.w {
            let expected = inside(x, y) && !((70..90).contains(&x) && (94..124).contains(&y));
            let picked = cut.contains(x as i32, y as i32);
            intersection += (expected && picked) as usize;
            union += (expected || picked) as usize;
        }
    }
    assert!(intersection * 100 > union * 96);
}

#[test]
fn box_select_keeps_objects_apart_from_background() {
    let mut c = Canvas::new(300, 200, WHITE);
    c.rect(60, 50, 110, 90, BLUE);
    c.rect(130, 60, 190, 120, [200, 40, 40]);
    let v = c.view();
    let area = Bounds {
        x0: 40,
        y0: 30,
        x1: 210,
        y1: 140,
    };
    let cut = Selector::boxed(v, area).unwrap().cutout(v, false);
    let (b, n) = extent(&cut);
    assert_eq!(b, [60, 50, 190, 120]);
    assert_eq!(n, 50 * 40 + 60 * 60);
    assert_eq!(cut.outline().len(), 2);
}

#[test]
fn box_select_grows_outward() {
    // 灰色托盘上放一个蓝块：滚轮往外应当变大，往里应当变小。
    let mut c = Canvas::new(200, 200, WHITE);
    c.rect(30, 30, 170, 170, [225, 225, 225]);
    c.rect(70, 70, 130, 130, BLUE);
    let v = c.view();
    let all = Bounds {
        x0: 0,
        y0: 0,
        x1: 200,
        y1: 200,
    };
    let mut s = Selector::boxed(v, all).unwrap();
    while s.shrink(v) {}
    let mut last = extent(&s.cutout(v, false)).1;
    let mut seen = vec![last];
    while s.grow(v) {
        let n = extent(&s.cutout(v, false)).1;
        assert!(n > last, "{n} <= {last}");
        last = n;
        seen.push(n);
    }
    assert!(
        seen.contains(&(60 * 60)) && seen.contains(&(140 * 140)),
        "{seen:?}"
    );
}

#[test]
fn soft_edge_becomes_transparency_without_fringe() {
    let mut c = Canvas::new(160, 160, WHITE);
    let cover = disc(80.0, 80.0, 40.3);
    c.shape(&cover, |_, _| BLUE);
    let cut = c.click(80, 80);
    let (mut partial, mut worst) = (0, 0f32);
    for (i, &a) in cut.alpha.iter().enumerate() {
        let (x, y) = (
            (i % cut.width) as i32 + cut.x,
            (i / cut.width) as i32 + cut.y,
        );
        let want = cover(x as usize, y as usize) * 255.0;
        // 只在边界两侧各 1 px 求透明度，再往外偏差不到一成的像素会当成全透明或不透明。
        worst = worst.max((a as f32 - want).abs());
        let p = &cut.bgra[i * 4..i * 4 + 4];
        assert_eq!(p[3], a);
        if a == 0 {
            // 选区外不能带出原画面。
            assert_eq!(p, [255, 255, 255, 0]);
        } else {
            partial += (a < 255) as usize;
            let far = p
                .iter()
                .zip([BLUE[2], BLUE[1], BLUE[0]])
                .any(|(&p, b)| p.abs_diff(b) > 25);
            assert!(!far, "({x}, {y}) 混进了白底：{p:?}");
        }
    }
    assert!(partial > 100);
    assert!(worst < 26.0, "{worst}");
}

#[test]
fn outline_of_square_is_four_exact_corners() {
    let mut c = Canvas::new(400, 400, WHITE);
    c.rect(100, 100, 300, 300, BLUE);
    let rings = c.click(200, 200).outline();
    assert_eq!(rings.len(), 1);
    assert_eq!(rings[0].len(), 4, "{:?}", rings[0]);
    for p in &rings[0] {
        let near = |v: f32| (v - 100.0).abs().min((v - 300.0).abs()) < 0.05;
        assert!(near(p.0) && near(p.1), "{p:?}");
    }
}

#[test]
fn very_long_outline_is_not_cut_short() {
    // 梳子形状的周长超过四万步，原版走到这里会提前停下。
    let mut c = Canvas::new(500, 400, WHITE);
    c.shape(
        |x, y| {
            ((10..490).contains(&x) && (10..390).contains(&y) && (y < 14 || x % 4 < 2)) as u8 as f32
        },
        |_, _| BLUE,
    );
    let cut = c.click(200, 12);
    let steps: usize = outline::contours(&cut).iter().map(Vec::len).sum();
    assert!(steps > 40_000, "{steps}");
    let rings = cut.outline();
    assert_eq!(rings.len(), 1);
    let (lo, hi) = rings[0]
        .iter()
        .fold((f32::MAX, 0f32), |(a, b), p| (a.min(p.1), b.max(p.1)));
    assert!(
        (lo - 10.0).abs() < 0.1 && (hi - 390.0).abs() < 0.1,
        "{lo} {hi}"
    );
}

#[test]
fn trace_keeps_frames_and_drops_text() {
    let mut c = Canvas::new(320, 240, WHITE);
    c.rect(40, 40, 280, 120, [225, 235, 250]);
    c.text(60, 60, 30, [20, 20, 20]);
    c.text(60, 180, 30, [20, 20, 20]);
    let lines = trace(c.view(), 28, 12);
    assert_eq!(lines.len(), 1);
    let ring = &lines[0];
    assert_eq!(ring.first(), ring.last());
    for p in ring {
        let on = |v: f32, a: f32, b: f32| (v - a).abs() <= 1.0 || (v - b).abs() <= 1.0;
        assert!(on(p.0, 40.0, 280.0) || on(p.1, 40.0, 120.0), "{p:?}");
    }
}

#[test]
fn rejects_bad_input() {
    let c = Canvas::new(20, 10, WHITE);
    assert!(View::new(&c.px, 20, 11).is_none());
    assert!(View::new(&[], 0, 0).is_none());
    assert!(View::new(&vec![0; 70_000 * 4], 70_000, 1).is_none());
    let v = c.view();
    assert!(Selector::click(v, 20, 0).is_none());
    assert!(Selector::boxed(
        v,
        Bounds {
            x0: 5,
            y0: 5,
            x1: 5,
            y1: 9
        }
    )
    .is_none());
    assert!(Selector::boxed(
        v,
        Bounds {
            x0: 30,
            y0: 0,
            x1: 40,
            y1: 9
        }
    )
    .is_none());
}

#[test]
fn any_picture_and_size_is_safe() {
    // din.exe 里一崩就整个退出，所以小图、窄条和乱七八糟的画面都要跑一遍。
    let mut rng = Rng(1);
    for round in 0..400 {
        let mut side = |max: u32| 1 + (rng.next() % max) as usize;
        let (w, h) = if round % 2 == 0 {
            (side(6), side(6))
        } else {
            (side(90), side(90))
        };
        let mut c = Canvas::new(w, h, [128, 128, 128]);
        for _ in 0..rng.next() % 6 {
            let (x, y) = (rng.next() as usize % w, rng.next() as usize % h);
            let color = [rng.next() as u8, rng.next() as u8, rng.next() as u8];
            c.rect(
                x,
                y,
                x + 1 + rng.next() as usize % 40,
                y + 1 + rng.next() as usize % 40,
                color,
            );
        }
        if round % 3 == 0 {
            c.noise(1 + round / 20);
        }
        let v = c.view();
        let (x, y) = (rng.next() as usize % w, rng.next() as usize % h);
        let area = Bounds {
            x0: x,
            y0: y,
            x1: x + 50,
            y1: y + 50,
        };
        for s in [Selector::click(v, x, y), Selector::boxed(v, area)]
            .into_iter()
            .flatten()
        {
            let mut s = s;
            while s.shrink(v) {}
            loop {
                let cut = s.cutout(v, true);
                assert_eq!(cut.alpha.len() * 4, cut.bgra.len());
                cut.outline();
                if !s.grow(v) {
                    break;
                }
            }
        }
        let (all, best) = objects(v, x, y, 1.0 + (round % 3) as f32, true);
        assert!(all.is_empty() || best < all.len());
        trace(v, 1 + round as usize % 30, round as u8);
    }
}

#[test]
fn curves_keep_round_shapes_round_with_few_points() {
    let ring: Vec<Pt> = (0..64)
        .map(|i| (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos())
        .map(|(s, c)| (50.0 + 40.0 * c, 50.0 + 40.0 * s))
        .collect();
    let bent = outline::bend(&ring, 2.5);
    assert!(bent.len() <= 16, "{} 个顶点", bent.len());
    for (i, (a, ctrl)) in bent.iter().enumerate() {
        let b = bent[(i + 1) % bent.len()].0;
        let c = ctrl.expect("弧段应有控制点");
        let mid = ((a.0 + 2.0 * c.0 + b.0) / 4.0, (a.1 + 2.0 * c.1 + b.1) / 4.0);
        let r = (mid.0 - 50.0).hypot(mid.1 - 50.0);
        assert!((r - 40.0).abs() < 0.2, "弧中点半径 {r}");
    }
    // 直边不弯，也不被圆角拉歪：长边两端正好落在边上。
    let mut card = Vec::new();
    for (cx, cy, from) in [
        (90.0, 10.0, 3),
        (90.0, 60.0, 0),
        (10.0, 60.0, 1),
        (10.0, 10.0, 2),
    ] {
        for i in 0..=4 {
            let a = (from as f32 + i as f32 / 4.0) * std::f32::consts::FRAC_PI_2;
            card.push((cx + 10.0 * a.cos(), cy + 10.0 * a.sin()));
        }
    }
    let card = outline::bend(&card, 2.5);
    assert_eq!(card.len(), 12, "{card:?}");
    for (i, (a, ctrl)) in card.iter().enumerate() {
        let b = card[(i + 1) % 12].0;
        if (a.0 - b.0).hypot(a.1 - b.1) > 40.0 {
            assert!(ctrl.is_none());
            assert!(
                (a.0 - b.0).abs().min((a.1 - b.1).abs()) < 0.01,
                "{a:?} {b:?}"
            );
        }
    }
    let square = [(0.0, 0.0), (30.0, 0.0), (30.0, 30.0), (0.0, 30.0)];
    let square = outline::bend(&square, 1.5);
    assert_eq!(square.len(), 4);
    assert!(square.iter().all(|(_, c)| c.is_none()));
}

/// 白页上的灰卡片，卡片里一个颜色反差很大的按钮：滚一下应到卡片，不是整屏。
#[test]
fn growing_from_a_strong_button_stops_at_its_card() {
    let (w, h) = (300usize, 200usize);
    let mut px = vec![250u8; w * h * 4];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3]| {
        for y in y0..y1 {
            for x in x0..x1 {
                px[(y * w + x) * 4..][..3].copy_from_slice(&c);
            }
        }
    };
    fill(40, 30, 220, 160, [225, 225, 225]);
    fill(80, 100, 150, 130, [10, 10, 10]);
    let view = View::new(&px, w, h).unwrap();
    let mut s = Selector::click(view, 100, 110).unwrap();
    let area = |s: &mut Selector| {
        s.cutout(view, false)
            .alpha
            .iter()
            .filter(|&&a| a > 127)
            .count()
    };
    assert_eq!(area(&mut s), 70 * 30);
    assert!(s.grow(view));
    assert_eq!(area(&mut s), 180 * 130);
    assert!(s.shrink(view));
    assert_eq!(area(&mut s), 70 * 30);
    assert!(!s.shrink(view));
}

/// 花背景上一个里外颜色都杂的图标，下面隔几个像素是文字。
fn icon_on_wallpaper() -> Canvas {
    let mut c = Canvas::new(420, 320, [120, 150, 180]);
    c.shape(
        |_, _| 1.0,
        |x, y| {
            let wave = ((x as f32 / 23.0).sin() + (y as f32 / 31.0).cos()) * 25.0;
            [120, 150, 180].map(|v| (v as f32 + wave) as u8)
        },
    );
    c.shape(disc(210.0, 150.0, 28.0), |x, _| match x {
        0..=200 => [230, 60, 40],
        201..=219 => [250, 250, 250],
        _ => [40, 90, 220],
    });
    c.text(185, 186, 10, [255, 255, 255]);
    c
}

#[test]
fn a_many_colored_icon_is_one_object() {
    let c = icon_on_wallpaper();
    for (x, y) in [(210, 150), (190, 150), (230, 160), (212, 130)] {
        let (all, best) = objects(c.view(), x, y, 1.0, true);
        let cut = &all[best].cut;
        let (frame, area) = extent(cut);
        assert_eq!(frame, [182, 122, 238, 178]);
        assert!((2380..2560).contains(&area), "{area}");
        // 从小到大一层套一层；四角透明，中间不透。
        assert!(all
            .windows(2)
            .all(|w| extent(&w[0].cut).1 < extent(&w[1].cut).1));
        let at = |x: i32, y: i32| {
            let i = (y - cut.y) as usize * cut.width + (x - cut.x) as usize;
            cut.bgra[i * 4 + 3]
        };
        assert_eq!((at(210, 150), at(184, 124)), (255, 0));
    }
}

#[test]
fn a_pixelated_round_icon_keeps_its_outer_edge_and_inner_stripe() {
    // 阶梯状的硬边会把一圈底色带进初始掩膜。中心的白条也应能单独选到。
    let mut c = Canvas::new(360, 240, [127, 142, 155]);
    let inside = |x: usize, y: usize| x.abs_diff(180).pow(2) + y.abs_diff(120).pow(2) <= 32 * 32;
    c.shape(
        |x, y| inside(x, y) as u8 as f32,
        |x, _| match x {
            0..170 => [232, 60, 30],
            170..190 => [246; 3],
            _ => [10, 100, 195],
        },
    );
    for scale in [1.0, 1.5, 2.0] {
        let (layers, best) = objects(c.view(), 180, 120, scale, false);
        let cut = &layers[best].cut;
        let mut errors = 0;
        for y in 0..c.h {
            for x in 0..c.w {
                errors += (cut.contains(x as i32, y as i32) != inside(x, y)) as usize;
            }
        }
        assert!(errors < 32, "缩放 {scale} 时错选或漏选 {errors} 个像素");
        assert!(layers[..best].iter().any(|o| {
            o.cut.contains(180, 120) && !o.cut.contains(160, 120) && !o.cut.contains(200, 120)
        }));
    }
}

#[test]
fn touching_tiles_pick_the_clicked_side_and_keep_the_whole_strip() {
    for vertical in [false, true] {
        let mut c = Canvas::new(240, 240, [250; 3]);
        let rect = |a, b| {
            if vertical {
                [92, a, 148, b]
            } else {
                [a, 92, b, 148]
            }
        };
        for (a, b, color) in [(34, 120, [10, 100, 195]), (120, 206, [45, 194, 45])] {
            let [x0, y0, x1, y1] = rect(a, b);
            c.rect(x0, y0, x1, y1, color);
        }
        for (p, a, b) in [(119, 34, 120), (120, 120, 206)] {
            let (x, y) = if vertical { (120, p) } else { (p, 120) };
            let (layers, best) = objects(c.view(), x, y, 1.0, false);
            assert_rect(&layers[best].cut, rect(a, b).map(|v| v as i32));
            assert_rect(&layers[best + 1].cut, rect(34, 206).map(|v| v as i32));
        }
    }
}

#[test]
fn skipping_background_keeps_nested_layers_and_two_sided_objects() {
    let mut c = Canvas::new(300, 200, [250; 3]);
    c.rect(0, 0, 220, 160, [225; 3]);
    c.rect(80, 100, 150, 130, [10; 3]);
    let v = c.view();
    let mut s = Selector::foreground(v, 100, 110).unwrap();
    assert_rect(&s.cutout(v, false), [80, 100, 150, 130]);
    assert!(s.grow(v));
    assert_rect(&s.cutout(v, false), [0, 0, 220, 160]);
    assert!(!s.grow(v));
    assert!(s.shrink(v));
    assert_rect(&s.cutout(v, false), [80, 100, 150, 130]);
    assert!(Selector::foreground(v, 260, 170).is_none());
    assert!(Selector::click(v, 260, 170).unwrap().is_backdrop());
}

#[test]
fn circular_min_and_max_match_a_pixel_search_at_image_edges() {
    let mut rng = Rng(29);
    for (w, h) in [(1, 1), (1, 9), (13, 2), (17, 11)] {
        let data: Vec<_> = (0..w * h).map(|_| rng.next() as u8).collect();
        for radius in 0..=4 {
            for max in [false, true] {
                let result = island::spread(&data, w, h, radius, max);
                for (i, &v) in result.iter().enumerate() {
                    let mut want = data[i];
                    for (j, &other) in data.iter().enumerate() {
                        let dx = (i % w).abs_diff(j % w);
                        let dy = (i / w).abs_diff(j / w);
                        if dx * dx + dy * dy <= radius * radius + radius / 2 {
                            want = if max {
                                want.max(other)
                            } else {
                                want.min(other)
                            };
                        }
                    }
                    assert_eq!(v, want);
                }
            }
        }
    }
}

#[test]
fn searching_can_be_stopped_and_bad_points_find_nothing() {
    let c = icon_on_wallpaper();
    assert!(objects(c.view(), 420, 10, 1.0, true).0.is_empty());
    let stop = std::sync::atomic::AtomicBool::new(true);
    let (all, _) = objects(c.view().stoppable(&stop), 210, 150, 1.0, true);
    assert!(all.is_empty());
}
