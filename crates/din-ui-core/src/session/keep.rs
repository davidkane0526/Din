//! 描边之后只留物体，或者只留边线：复制、保存和贴图不再是整张截图。
//!
//! 以画出来的闭合折线为准，线里面的算物体。手工调过的线、手画的闭合折线同样算数。

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};

use super::CaptureSession;
use crate::canvas::{is_ring, sample_quad_bezier, Annotation, Ring};

/// 截下来的内容留哪些。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Keep {
    #[default]
    All,
    Object,
    Edge,
}

impl Keep {
    pub const ALL: [Self; 3] = [Self::All, Self::Object, Self::Edge];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr!("整张", "Everything"),
            Self::Object => tr!("只留物体", "Object only"),
            Self::Edge => tr!("只留边线", "Edge only"),
        }
    }
}

/// 换成物体之前的选区，和当时的抠图。
pub(super) struct Kept {
    pub(super) area: PhysicalRect,
    found: Vec<CapturedFrame>,
    level: Option<usize>,
    plain: bool,
}

type Lines = Vec<(Ring, f32)>;

#[derive(Default)]
pub(super) struct KeepState {
    keep: Keep,
    pub(super) kept: Option<Kept>,
    /// 上次照着哪些线抠的，线变了就重抠。
    lines: Lines,
}

impl CaptureSession {
    pub fn keep(&self) -> Keep {
        self.smart.keep.keep
    }

    /// 只留物体时，原来的选区；工具栏仍按它摆放，标注也仍能画满它。
    pub(super) fn kept_area(&self) -> Option<PhysicalRect> {
        self.object()?;
        self.smart.keep.kept.as_ref().map(|k| k.area)
    }

    /// 标注能画到的范围。
    pub(super) fn draw_area(&self) -> PhysicalRect {
        self.pin_image_bounds
            .or_else(|| self.kept_area())
            .or(self.selection)
            .unwrap_or_else(|| self.desktop_bounds())
    }

    /// 重新框选了，回到整张。
    pub(super) fn forget_keep(&mut self) {
        self.smart.keep = KeepState::default();
    }

    pub(super) fn set_keep(&mut self, keep: Keep) {
        self.smart.keep.keep = keep;
        self.apply_keep(self.closed_lines());
    }

    /// 描了新的边、拖动、撤销或改了粗细之后，照新的线重抠。
    pub(super) fn sync_keep(&mut self) {
        self.sync_trace_style();
        if self.smart.keep.keep != Keep::All {
            let lines = self.closed_lines();
            if lines != self.smart.keep.lines {
                self.apply_keep(lines);
            }
        }
    }

    fn closed_lines(&self) -> Lines {
        let line = |item: &Annotation| match item {
            Annotation::Polyline {
                points,
                controls,
                thickness,
                ..
            } if is_ring(points) => Some(((points.clone(), controls.clone()), *thickness)),
            _ => None,
        };
        self.canvas.items.iter().filter_map(line).collect()
    }

    /// 换回原来的选区，描边总是从那里开始。
    pub(super) fn restore_area(&mut self) {
        let active = self.kept_area().is_some();
        if let (Some(k), true) = (self.smart.keep.kept.take(), active) {
            self.selection = Some(k.area);
            self.put_cut(k.found, k.level, k.plain);
        }
    }

    fn apply_keep(&mut self, lines: Lines) {
        self.restore_area();
        let area = self.selection.filter(|_| self.keep() != Keep::All);
        let cut = area.and_then(|a| {
            let frame = self.cut_out(a, &lines)?;
            Some((a, frame))
        });
        self.smart.keep.lines = lines;
        if let Some((area, frame)) = cut {
            self.selection = Some(frame.bounds);
            let (found, level, plain) = self.put_cut(vec![frame], Some(0), false);
            self.smart.keep.kept = Some(Kept {
                area,
                found,
                level,
                plain,
            });
        }
    }

    /// 线里面的留下，外面变透明；四周多留半条线宽。
    fn cut_out(&self, area: PhysicalRect, lines: &Lines) -> Option<CapturedFrame> {
        let mut edges = Vec::new();
        let mut around: Option<PhysicalRect> = None;
        for ((points, controls), thickness) in lines {
            let pad = (thickness / 2.0).ceil() as i32 + 1;
            for (i, w) in points.windows(2).enumerate() {
                let curve = match controls.get(i).copied().flatten() {
                    Some(c) => sample_quad_bezier(w[0], c, w[1]),
                    None => w.to_vec(),
                };
                for p in curve.windows(2) {
                    let r = PhysicalRect::from_points(p[0], p[1]);
                    let (l, t) = (r.x - pad, r.y - pad);
                    let r = PhysicalRect::from_ltrb(l, t, r.right() + pad, r.bottom() + pad);
                    around = Some(around.map_or(r, |a| a.union(&r)));
                    edges.push((p[0], p[1]));
                }
            }
        }
        area.intersect(&around?)?;
        let mut frame = self.snapshot.crop_global(around?)?;
        let (b, object) = (frame.bounds, self.keep() == Keep::Object);
        let rows = frame.bgra.chunks_exact_mut(b.width as usize * 4);
        let lines = crossings(&edges, b);
        for (row, lines) in rows.zip(lines.chunks(STEPS as usize)) {
            let cover = coverage(lines, b.width);
            for (px, c) in row.as_chunks_mut::<4>().0.iter_mut().zip(cover) {
                let alpha = (c * 255.0).round() as u8;
                *px = match object && alpha > 0 {
                    true => [px[0], px[1], px[2], alpha],
                    false => [255, 255, 255, 0],
                };
            }
        }
        frame.transparent = true;
        Some(frame)
    }
}

/// 每行像素分几条细行来采样，边缘才平滑。
const STEPS: i32 = 4;

/// 每条细行从左到右和线交在哪里，线在那里往下还是往上。
fn crossings(edges: &[(PhysicalPoint, PhysicalPoint)], b: PhysicalRect) -> Vec<Vec<(f32, i32)>> {
    let mut rows = vec![Vec::new(); b.height as usize * STEPS as usize];
    for &(p, q) in edges {
        let (top, end, dir) = if p.y < q.y { (p, q, 1) } else { (q, p, -1) };
        // 顶点在像素中心，细行错开半格，不会正好落在顶点上。
        let from = (top.y - b.y) * STEPS + STEPS / 2;
        let count = (end.y - top.y) * STEPS;
        let slope = (end.x - top.x) as f32 / count.max(1) as f32;
        for i in 0..count {
            let x = (top.x - b.x) as f32 + 0.5 + slope * (i as f32 + 0.5);
            if let Some(row) = rows.get_mut((from + i) as usize) {
                // 边插边排：一行只有几个交点，比通用排序省 4 KB 代码。
                let at = row.partition_point(|c: &(f32, i32)| c.0 < x);
                row.insert(at, (x, dir));
            }
        }
    }
    rows
}

/// 一行像素各有多少落在线里面。里外两圈方向相反，中间的洞不算；先后描的两个物体叠在一起都算。
fn coverage(rows: &[Vec<(f32, i32)>], width: u32) -> Vec<f32> {
    let mut cover = vec![0.0; width as usize];
    for row in rows {
        let mut winding = 0;
        for w in row.windows(2) {
            winding += w[0].1;
            if winding != 0 {
                let (from, to) = (w[0].0.max(0.0), w[1].0.min(width as f32));
                let first = from as usize;
                let span = (to.ceil() as usize).saturating_sub(first);
                for (i, c) in cover.iter_mut().skip(first).take(span).enumerate() {
                    let x = (first + i) as f32;
                    *c += (to.min(x + 1.0) - from.max(x)).max(0.0) / STEPS as f32;
                }
            }
        }
    }
    cover
}
