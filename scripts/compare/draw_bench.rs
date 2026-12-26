//! 对比用：量标注和文字的绘制耗时，量完停住，等外面读内存。
use din_core::{PhysicalPoint, PhysicalRect, Rgba};
use din_ui_core::canvas::{Annotation, AnnotationCanvas, ArrowStyle, LineStyle, ShapeKind};
use std::time::Instant;

const W: usize = 3840;
const H: usize = 2160;

fn canvas(n: i32) -> AnnotationCanvas {
    let mut c = AnnotationCanvas::default();
    let color = Rgba::new(0xD9, 0x4B, 0x38, 0xFF);
    for i in 0..n {
        let (x, y) = (60 + (i * 397) % 3300, 60 + (i * 211) % 1800);
        c.items.push(match i % 4 {
            0 => Annotation::Shape {
                kind: ShapeKind::Rect,
                rect: PhysicalRect::new(x, y, 420, 260),
                color,
                thickness: 6.0,
                line_style: LineStyle::Solid,
                filled: false,
                corner_radius: 12.0,
            },
            1 => Annotation::Arrow {
                start: PhysicalPoint::new(x, y),
                end: PhysicalPoint::new(x + 400, y + 240),
                control: None,
                color,
                thickness: 8.0,
                style: ArrowStyle::FilledSingle,
            },
            2 => Annotation::Pen {
                points: (0..200)
                    .map(|k| PhysicalPoint::new(x + k * 2, y + ((k as f32 * 0.2).sin() * 80.0) as i32))
                    .collect(),
                color,
                thickness: 6.0,
                line_style: LineStyle::Solid,
            },
            _ => Annotation::Text {
                pos: PhysicalPoint::new(x, y),
                text: "对比文字 Din 0123".into(),
                color,
                font_size: 50,
                bold: true,
                italic: false,
                outline: true,
            },
        });
    }
    c
}

fn run(c: &mut AnnotationCanvas, px: &mut [u8], frames: i32, w: u32, h: u32) -> (f64, f64) {
    let mut ms = Vec::new();
    for f in 0..frames {
        let clip = PhysicalRect::new(f % 40, f % 30, w - 40, h - 30);
        c.draft = Some(Annotation::Shape {
            kind: ShapeKind::Rect,
            rect: PhysicalRect::new(20, 20, w - 200 + (f % 60) as u32, h - 160 + (f % 60) as u32),
            color: Rgba::new(0x5D, 0x92, 0xE8, 0xFF),
            thickness: 6.0,
            line_style: LineStyle::Solid,
            filled: false,
            corner_radius: 0.0,
        });
        let t = Instant::now();
        c.render_onto(px, W, H, PhysicalPoint::new(0, 0), Some(clip), None);
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    ms.sort_by(|a, b| a.total_cmp(b));
    (ms[ms.len() / 2], ms[ms.len() * 95 / 100])
}

fn main() {
    let mut px = vec![0xF0u8; W * H * 4];
    let mut c = canvas(1);
    let t = Instant::now();
    c.render_onto(&mut px, W, H, PhysicalPoint::new(0, 0), Some(PhysicalRect::new(0, 0, 400, 300)), None);
    println!("first={:.1}", t.elapsed().as_secs_f64() * 1000.0);
    let mut c = canvas(24);
    for (name, w, h, n) in [("small", 640, 480, 200), ("hd", 1920, 1080, 120), ("uhd", 3840, 2160, 60)] {
        let (m, p) = run(&mut c, &mut px, n, w, h);
        println!("{name}={m:.1}/{p:.1}");
    }
    drop(px);
    din_ui_core::release_idle_caches();
    println!("ready");
    let _ = std::io::stdin().read_line(&mut String::new());
}
