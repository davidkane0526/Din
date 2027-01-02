//! 单行排字、换行与省略号。逐字摆放，不做连字等复杂排版，满足中英文界面。

use ab_glyph::{point, Font, GlyphId, PxScale, ScaleFont};

use super::fonts::{chain, pick, Face, Role};

pub struct Placed {
    pub face: &'static Face,
    pub id: GlyphId,
    pub x: f32,
}

pub struct Line {
    pub glyphs: Vec<Placed>,
    pub width: f32,
}

/// 某个用途与字号下的排字器。
pub struct Setter {
    faces: Vec<&'static Face>,
    /// 每个字的边长，与 DirectWrite 的字号含义一致。
    pub em: f32,
    pub role: Role,
}

/// `ab_glyph` 的缩放以行高计，这里换算成以字身计。
pub fn px_scale(face: &Face, em: f32) -> PxScale {
    let units = face.font.units_per_em().unwrap_or(1000.0);
    PxScale::from(em * face.font.height_unscaled() / units)
}

impl Setter {
    /// 系统里一个可用字体都没有时返回 `None`。
    pub fn new(role: Role, em: f32) -> Option<Self> {
        let faces = chain(role);
        (!faces.is_empty()).then_some(Self { faces, em, role })
    }

    /// 基线以上与以下的高度，取回退链中的最大值，避免中英文混排时行高跳动。
    pub fn ascent_descent(&self) -> (f32, f32) {
        self.faces.iter().fold((0.0, 0.0), |(up, down), face| {
            let font = face.font.as_scaled(px_scale(face, self.em));
            (font.ascent().max(up), (-font.descent()).max(down))
        })
    }

    pub fn line_height(&self) -> f32 {
        let (up, down) = self.ascent_descent();
        up + down
    }

    /// 实际字形墨迹相对基线的上下界（上界为负）：逐字读轮廓 bounds 取并集。
    /// 空白/无轮廓字形不贡献；整行无墨迹时返回 `None`。
    pub fn ink_bounds_y(&self, text: &str) -> Option<(f32, f32)> {
        let line = self.line(text);
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for glyph in &line.glyphs {
            let scale = px_scale(glyph.face, self.em);
            let placed = glyph.id.with_scale_and_position(scale, point(glyph.x, 0.0));
            if let Some(outline) = glyph.face.font.outline_glyph(placed) {
                let bounds = outline.px_bounds();
                top = top.min(bounds.min.y);
                bottom = bottom.max(bounds.max.y);
            }
        }
        (top <= bottom).then_some((top, bottom))
    }

    fn advance(&self, ch: char) -> f32 {
        pick(&self.faces, ch).map_or(0.0, |(face, id)| {
            let font = face.font.as_scaled(px_scale(face, self.em));
            font.h_advance(id)
        })
    }

    pub fn line(&self, text: &str) -> Line {
        let mut glyphs: Vec<Placed> = Vec::new();
        let mut x = 0.0;
        for ch in text.chars().filter(|c| !c.is_control()) {
            let Some((face, id)) = pick(&self.faces, ch) else {
                continue;
            };
            let font = face.font.as_scaled(px_scale(face, self.em));
            if let Some(prev) = glyphs.last().filter(|p| std::ptr::eq(p.face, face)) {
                x += font.kern(prev.id, id);
            }
            glyphs.push(Placed { face, id, x });
            x += font.h_advance(id);
        }
        Line { glyphs, width: x }
    }

    /// 放不下时截断并补上省略号。
    pub fn line_with_ellipsis(&self, text: &str, max_width: f32) -> Line {
        let full = self.line(text);
        if full.width <= max_width {
            return full;
        }
        let room = max_width - self.advance('…');
        let mut kept = String::new();
        let mut width = 0.0;
        for ch in text.chars() {
            width += self.advance(ch);
            if width > room {
                break;
            }
            kept.push(ch);
        }
        kept.push('…');
        self.line(&kept)
    }

    /// 按宽度换行：西文在空格处断开，中文可在任意字后断开。
    pub fn wrap(&self, text: &str, max_width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            let mut width = 0.0;
            for word in words(paragraph) {
                let w: f32 = word.chars().map(|c| self.advance(c)).sum();
                if width + w > max_width && !line.is_empty() && !word.trim().is_empty() {
                    out.push(std::mem::take(&mut line));
                    width = 0.0;
                }
                if w <= max_width {
                    line.push_str(word);
                    width += w;
                    continue;
                }
                // 单词比整行还长：逐字断开。
                for ch in word.chars() {
                    let w = self.advance(ch);
                    if width + w > max_width && !line.is_empty() {
                        out.push(std::mem::take(&mut line));
                        width = 0.0;
                    }
                    line.push(ch);
                    width += w;
                }
            }
            out.push(line);
        }
        out
    }
}

/// 切成不可再断的片段：连续的西文、单个空白或单个中文字。
fn words(text: &str) -> impl Iterator<Item = &str> {
    let joins = |c: char| !c.is_whitespace() && (c as u32) < 0x2E80;
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = if joins(first) {
            rest.find(|c| !joins(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (word, tail) = rest.split_at(end);
        rest = tail;
        Some(word)
    })
}
