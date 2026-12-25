//! 一次选取：点一下或框一下得到物体，滚轮再往外、往里换层。

use crate::field::{Field, Smooth};
use crate::matte::{matte, Cutout};
use crate::picker::Picker;
use crate::view::{Bounds, View};

/// 选取结果。不借用画面，可以直接存进界面状态；后续调用要传入同一幅画面。
pub struct Selector {
    picker: Picker,
    smooth: Smooth,
    level: usize,
    /// 分析过的那块画面，点选时是整幅。
    area: Bounds,
    /// 从里面哪个物体换层上来的，以及换上来时在第几层；往里滚到那一层就还回去。
    inner: Option<(Box<Selector>, usize)>,
}

impl Selector {
    /// 点选 `(x, y)` 所在的物体，点在画面外或什么也没找到时返回 `None`。
    pub fn click(view: View, x: usize, y: usize) -> Option<Self> {
        Self::pick(view, x, y, false)
    }

    fn pick(view: View, x: usize, y: usize, foreground: bool) -> Option<Self> {
        if x >= view.width || y >= view.height || view.stopped() {
            return None;
        }
        let mut f = Field::near(view, x, y);
        let picker = Picker::click(&mut f, x, y, foreground)?;
        let area = Bounds {
            x0: 0,
            y0: 0,
            x1: view.width,
            y1: view.height,
        };
        Self::found(picker, f.smooth, area)
    }

    /// 只找前景。点在文字的抗锯齿边上时，试试周围的底色。
    pub(crate) fn foreground(view: View, x: usize, y: usize) -> Option<Self> {
        let spot = Bounds {
            x0: x,
            y0: y,
            x1: x + 1,
            y1: y + 1,
        };
        Self::pick(view, x, y, true)
            .filter(|s| !s.is_backdrop())
            .or_else(|| Self::around(view, spot, true))
    }

    /// 选出框里的物体，框会先裁到画面内；框里没有明显物体时返回 `None`。
    pub fn boxed(view: View, area: Bounds) -> Option<Self> {
        let (x1, y1) = (area.x1.min(view.width), area.y1.min(view.height));
        if area.x0 >= x1 || area.y0 >= y1 {
            return None;
        }
        let area = Bounds { x1, y1, ..area };
        // 只拷出框内的部分：框外的颜色不参与判断，占用的内存也只跟框的大小有关。
        let mut part = Vec::with_capacity((x1 - area.x0) * (y1 - area.y0) * 4);
        for y in area.y0..y1 {
            let row = y * view.width;
            part.extend_from_slice(&view.bgra[(row + area.x0) * 4..(row + x1) * 4]);
        }
        let mut f = Field::whole(View::new(&part, x1 - area.x0, y1 - area.y0)?);
        let picker = Picker::boxed(&mut f);
        drop(f);
        // 求透明度要看框外一点点，改用整幅画面。
        Self::found(picker, Field::new(view, area, 25).smooth, area)
    }

    fn found(picker: Picker, smooth: Smooth, area: Bounds) -> Option<Self> {
        let level = picker.best;
        (!picker.levels.is_empty()).then_some(Self {
            picker,
            smooth,
            level,
            area,
            inner: None,
        })
    }

    /// 换到更大的一层，没有更大的就返回 `false`。
    pub fn grow(&mut self, view: View) -> bool {
        if self.picker.boxed {
            return self.back();
        }
        let level = self.level;
        let from = self.picker.bounds(level);
        // 外框没变的层多半只是多吞了几个字，滚一下看不出区别，跳过。
        let mut more = false;
        while !more && self.next(view) {
            more = self.picker.bounds(self.level) != from;
        }
        if more && !self.picker.is_backdrop(self.level) {
            return true;
        }
        // 颜色反差大的按钮一放宽容差就漏满全屏，跳过了它所在的卡片。
        // 这时改从物体外面紧挨着的底色出发，再找一次。
        // 平滑结果和整幅画面一样大，先放掉，免得同时占两份；还用得到时再算。
        self.smooth.release();
        let outer = Self::around(view, from, self.picker.backdrop.is_some());
        if outer.is_none() && more {
            return true;
        }
        self.level = level;
        let Some(mut outer) = outer else {
            return false;
        };
        std::mem::swap(self, &mut outer);
        self.inner = Some((Box::new(outer), self.level));
        true
    }

    /// 换到更小的一层，没有更小的就返回 `false`。
    pub fn shrink(&mut self, view: View) -> bool {
        if self.picker.boxed {
            return self.next(view);
        }
        if let Some((inner, _)) = self.inner.take_if(|(_, from)| *from == self.level) {
            *self = *inner;
            return true;
        }
        let level = self.level;
        let from = self.picker.bounds(level);
        while self.back() {
            if self.picker.bounds(self.level) != from {
                return true;
            }
        }
        self.level = level;
        false
    }

    /// 从 `b` 的四边外侧各点一下，直到找出把它整个包住的物体。
    fn around(view: View, b: Bounds, foreground: bool) -> Option<Self> {
        let (cx, cy) = ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2);
        // 隔开几个像素，越过描边和抗锯齿。
        const GAP: usize = 4;
        for (x, y) in [
            (b.x0.wrapping_sub(GAP), cy),
            (b.x1 + GAP, cy),
            (cx, b.y0.wrapping_sub(GAP)),
            (cx, b.y1 + GAP),
        ] {
            let Some(s) = Self::pick(view, x, y, foreground) else {
                continue;
            };
            // 外面已经是整片背景，换一边也一样；背景最费时，不再试。
            if s.picker.is_backdrop(s.level) {
                return None;
            }
            let o = s.picker.bounds(s.level);
            if o != b && o.x0 <= b.x0 && o.y0 <= b.y0 && o.x1 >= b.x1 && o.y1 >= b.y1 {
                return Some(s);
            }
        }
        None
    }

    /// 容差更大的一层，还没算过就接着淹。
    fn next(&mut self, view: View) -> bool {
        if self.level + 1 == self.picker.levels.len() {
            let mut f = self.field(view);
            let more = self.picker.advance(&mut f);
            self.smooth = f.smooth;
            if !more {
                return false;
            }
        }
        self.level += 1;
        true
    }

    fn back(&mut self) -> bool {
        let more = self.level > 0;
        self.level -= more as usize;
        more
    }

    /// 当前这一层是整片背景，不是物体。
    pub fn is_backdrop(&self) -> bool {
        self.picker.is_backdrop(self.level)
    }

    /// 边界够明确，像一个完整的物体。按实图定的：弱对比单层薄片约 0.5 到 0.6，
    /// 照片里的阴影、衣褶大多在 0.45 以下。
    pub fn is_clear(&self) -> bool {
        self.picker.levels[self.level].score >= 0.5
    }

    /// 当前这一层的外框。
    pub fn bounds(&self, _view: View) -> Bounds {
        self.picker.bounds(self.level)
    }

    /// 取当前这一层的选区。`image` 为真时连抠好的图一起给出。
    pub fn cutout(&mut self, view: View, image: bool) -> Cutout {
        let mut m = self.picker.mask(self.area.x1 - self.area.x0, self.level);
        m.x += self.area.x0 as i32;
        m.y += self.area.y0 as i32;
        let mut f = self.field(view);
        let cut = matte(&mut f, &m, image);
        self.smooth = f.smooth;
        cut
    }

    fn field<'a>(&mut self, view: View<'a>) -> Field<'a> {
        let mut smooth = std::mem::take(&mut self.smooth);
        smooth.restore(&view);
        Field { view, smooth }
    }
}
