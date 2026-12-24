//! 把全部标注画到像素上，并给出内容指纹。

#[cfg(windows)]
use super::d2d;
use super::draw::{draw_annotation, draw_styled_segment, draw_text_label};
use super::types::{Annotation, LineStyle, StrokeMode};
use super::AnnotationCanvas;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub fn hash_annotation(item: &Annotation, h: &mut DefaultHasher) {
    match item {
        Annotation::Shape {
            kind,
            rect,
            color,
            thickness,
            line_style,
            filled,
            corner_radius,
        } => {
            0u8.hash(h);
            (*kind as u8).hash(h);
            (rect.x, rect.y, rect.width, rect.height).hash(h);
            (color.r, color.g, color.b, color.a).hash(h);
            thickness.to_bits().hash(h);
            (*line_style as u8).hash(h);
            filled.hash(h);
            corner_radius.to_bits().hash(h);
        }
        Annotation::Arrow {
            start,
            end,
            control,
            color,
            thickness,
            style,
        } => {
            1u8.hash(h);
            (start.x, start.y, end.x, end.y).hash(h);
            control.map(|c| (c.x, c.y)).hash(h);
            (color.r, color.g, color.b, color.a).hash(h);
            thickness.to_bits().hash(h);
            (*style as u8).hash(h);
        }
        Annotation::Polyline {
            points,
            controls,
            color,
            thickness,
            line_style,
        } => {
            6u8.hash(h);
            points.len().hash(h);
            for p in points {
                (p.x, p.y).hash(h);
            }
            controls.len().hash(h);
            for c in controls {
                c.map(|pt| (pt.x, pt.y)).hash(h);
            }
            (color.r, color.g, color.b, color.a).hash(h);
            thickness.to_bits().hash(h);
            (*line_style as u8).hash(h);
        }
        Annotation::Pen {
            points,
            color,
            thickness,
            line_style,
        } => {
            2u8.hash(h);
            points.len().hash(h);
            for p in points {
                (p.x, p.y).hash(h);
            }
            (color.r, color.g, color.b, color.a).hash(h);
            thickness.to_bits().hash(h);
            (*line_style as u8).hash(h);
        }
        Annotation::Text {
            pos,
            text,
            color,
            font_size,
            bold,
            italic,
            outline,
        } => {
            3u8.hash(h);
            (pos.x, pos.y, font_size, bold, italic, outline).hash(h);
            (color.r, color.g, color.b, color.a).hash(h);
            text.hash(h);
        }
        Annotation::Step {
            center,
            number,
            format,
            color,
            size,
        } => {
            4u8.hash(h);
            (center.x, center.y, number, *format as u8, size).hash(h);
            (color.r, color.g, color.b, color.a).hash(h);
        }
        Annotation::Mosaic {
            mode,
            rect,
            points,
            brush_radius,
            effect,
            strength,
        } => {
            5u8.hash(h);
            (*mode as u8, *effect as u8, strength).hash(h);
            (rect.x, rect.y, rect.width, rect.height).hash(h);
            brush_radius.to_bits().hash(h);
            points.len().hash(h);
            for p in points {
                (p.x, p.y).hash(h);
            }
        }
        Annotation::Watermark {
            text,
            color,
            font_size,
            opacity,
            angle_deg,
            spacing,
            offset_x,
            offset_y,
        } => {
            7u8.hash(h);
            text.hash(h);
            (color.r, color.g, color.b, color.a).hash(h);
            (font_size, opacity, angle_deg, spacing, offset_x, offset_y).hash(h);
        }
    }
}

/// 直通 Alpha 的颜色叠在灰度为 `bg` 的底色上。
fn over(color: u8, alpha: u8, bg: u8) -> u8 {
    let a = alpha as u32;
    ((color as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8
}

impl AnnotationCanvas {
    /// 当前画布是否存在任意需要渲染的已提交/草稿/编辑中标注。
    pub fn has_renderables(&self) -> bool {
        !self.items.is_empty()
            || self.draft.is_some()
            || self.polyline_draft.is_some()
            || self.editing_text.is_some()
            || self.eraser_rect.is_some()
    }

    /// 计算当前可见标注内容的轻量指纹，供增量渲染器判断标注层是否发生变化。
    pub fn render_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hidden_colors.hash(&mut h);
        self.items.len().hash(&mut h);
        for item in &self.items {
            hash_annotation(item, &mut h);
        }
        self.draft.is_some().hash(&mut h);
        if let Some(d) = &self.draft {
            hash_annotation(d, &mut h);
        }
        self.polyline_draft.is_some().hash(&mut h);
        if let Some(pd) = &self.polyline_draft {
            pd.points.len().hash(&mut h);
            for p in &pd.points {
                (p.x, p.y).hash(&mut h);
            }
            (pd.preview.x, pd.preview.y).hash(&mut h);
            (pd.color.r, pd.color.g, pd.color.b, pd.color.a).hash(&mut h);
            pd.thickness.to_bits().hash(&mut h);
            (pd.line_style as u8).hash(&mut h);
        }
        self.editing_text.is_some().hash(&mut h);
        if let Some(e) = &self.editing_text {
            (e.pos.x, e.pos.y, e.font_size, e.bold, e.italic, e.outline).hash(&mut h);
            (e.color.r, e.color.g, e.color.b, e.color.a).hash(&mut h);
            e.text.hash(&mut h);
        }
        if let Some(r) = self.eraser_rect {
            (1u8, r.x, r.y, r.width, r.height).hash(&mut h);
        } else {
            0u8.hash(&mut h);
        }
        h.finish()
    }

    /// 将全部已提交与正在绘制的标注渲染到目标 BGRA 像素缓冲区。
    /// 优先使用 Direct2D 高精度解析抗锯齿与 DirectWrite 原生矢量文字合成，极端环境自动回退软件渲染。
    pub fn render_onto(
        &self,
        bgra: &mut [u8],
        width: usize,
        height: usize,
        origin: PhysicalPoint,
        clip: Option<PhysicalRect>,
        watermark_origin: Option<PhysicalPoint>,
    ) {
        #[cfg(windows)]
        if d2d::render_canvas_d2d(self, bgra, width, height, origin, clip, watermark_origin) {
            return;
        }
        for item in self
            .items
            .iter()
            .filter(|it| !self.is_annotation_hidden(it))
            .chain(self.draft.iter())
        {
            draw_annotation(item, bgra, width, height, origin, clip, watermark_origin);
        }
        // 框选拖拽打码过程中实时绘制高对比度虚线引导框线（导出合成时 draft 为 None，不会写入成图）。
        if let Some(Annotation::Mosaic {
            mode: StrokeMode::Rect,
            rect,
            ..
        }) = &self.draft
        {
            if rect.width >= 2 && rect.height >= 2 {
                let tl = PhysicalPoint::new(rect.x, rect.y);
                let tr = PhysicalPoint::new(rect.right(), rect.y);
                let br = PhysicalPoint::new(rect.right(), rect.bottom());
                let bl = PhysicalPoint::new(rect.x, rect.bottom());
                let guide = Rgba::new(0x25, 0x89, 0xFF, 0xE6);
                let p = draw_styled_segment(
                    tl,
                    tr,
                    guide,
                    1.6,
                    LineStyle::Dash,
                    0.0,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
                let p = draw_styled_segment(
                    tr,
                    br,
                    guide,
                    1.6,
                    LineStyle::Dash,
                    p,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
                let p = draw_styled_segment(
                    br,
                    bl,
                    guide,
                    1.6,
                    LineStyle::Dash,
                    p,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
                let _ = draw_styled_segment(
                    bl,
                    tl,
                    guide,
                    1.6,
                    LineStyle::Dash,
                    p,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
            }
        }
        if let Some(pd) = &self.polyline_draft {
            let mut phase = 0.0f32;
            for w in pd.points.windows(2) {
                phase = draw_styled_segment(
                    w[0],
                    w[1],
                    pd.color,
                    pd.thickness,
                    pd.line_style,
                    phase,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
            }
            if let Some(&last) = pd.points.last() {
                if (pd.preview.x - last.x).abs() >= 2 || (pd.preview.y - last.y).abs() >= 2 {
                    let preview_color = Rgba::new(pd.color.r, pd.color.g, pd.color.b, 200);
                    let _ = draw_styled_segment(
                        last,
                        pd.preview,
                        preview_color,
                        pd.thickness,
                        pd.line_style,
                        phase,
                        bgra,
                        width,
                        height,
                        origin,
                        clip,
                    );
                }
            }
        }
        if let Some(edit) = &self.editing_text {
            let display = format!("{}|", edit.text);
            draw_text_label(
                edit.pos,
                &display,
                edit.color,
                edit.font_size,
                edit.bold,
                edit.italic,
                edit.outline,
                bgra,
                width,
                height,
                origin,
                clip,
            );
        }
        if let Some(area) = self.eraser_rect {
            let tl = PhysicalPoint::new(area.x, area.y);
            let tr = PhysicalPoint::new(area.right(), area.y);
            let br = PhysicalPoint::new(area.right(), area.bottom());
            let bl = PhysicalPoint::new(area.x, area.bottom());
            let c = Rgba::new(0xFF, 0x3B, 0x30, 0xCC);
            draw_styled_segment(
                tl,
                tr,
                c,
                1.5,
                LineStyle::Dash,
                0.0,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_styled_segment(
                tr,
                br,
                c,
                1.5,
                LineStyle::Dash,
                0.0,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_styled_segment(
                br,
                bl,
                c,
                1.5,
                LineStyle::Dash,
                0.0,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_styled_segment(
                bl,
                tl,
                c,
                1.5,
                LineStyle::Dash,
                0.0,
                bgra,
                width,
                height,
                origin,
                clip,
            );
        }
    }

    /// 将标注合成到裁剪后的导出帧中。
    pub fn composite_onto_frame(&mut self, frame: &mut CapturedFrame) {
        self.commit_text();
        self.commit_polyline();
        if self.items.is_empty() {
            return;
        }
        let origin = PhysicalPoint::new(frame.bounds.x, frame.bounds.y);
        let w = frame.width() as usize;
        let h = frame.height() as usize;
        if !frame.transparent {
            self.render_onto(&mut frame.bgra, w, h, origin, None, None);
            return;
        }
        // 绘图接口不认直通 Alpha。在黑底和白底上各画一遍，从两者之差解出颜色和透明度，
        // 画到透明处的标注也能完整保留。
        let on = |bg: u8| -> Vec<u8> {
            let mut out = frame.bgra.clone();
            for p in out.as_chunks_mut::<4>().0 {
                let a = p[3];
                for c in &mut p[..3] {
                    *c = over(*c, a, bg);
                }
            }
            self.render_onto(&mut out, w, h, origin, None, None);
            out
        };
        let (black, white) = (on(0), on(255));
        let drawn = black
            .as_chunks::<4>()
            .0
            .iter()
            .zip(white.as_chunks::<4>().0);
        for (p, (b, w)) in frame.bgra.as_chunks_mut::<4>().0.iter_mut().zip(drawn) {
            // 没画到的像素原样保留，不因来回换算损失精度。
            let a = p[3];
            if (0..3).all(|c| b[c] == over(p[c], a, 0) && w[c] == over(p[c], a, 255)) {
                continue;
            }
            let gap = (0..3).map(|c| w[c].saturating_sub(b[c])).max().unwrap_or(0);
            let a = 255 - gap;
            for c in 0..3 {
                p[c] = match a {
                    0 => 255,
                    _ => (b[c] as u32 * 255 / a as u32).min(255) as u8,
                };
            }
            p[3] = a;
        }
    }
}
