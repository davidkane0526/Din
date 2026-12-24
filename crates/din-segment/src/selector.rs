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
}

impl Selector {
    /// 点选 `(x, y)` 所在的物体，点在画面外或什么也没找到时返回 `None`。
    pub fn click(view: View, x: usize, y: usize) -> Option<Self> {
        if x >= view.width || y >= view.height {
            return None;
        }
        let mut f = Field::near(view, x, y);
        let picker = Picker::click(&mut f, x, y);
        let area = Bounds {
            x0: 0,
            y0: 0,
            x1: view.width,
            y1: view.height,
        };
        Self::found(picker, f.smooth, area)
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
        })
    }

    /// 换到更大的一层，没有更大的就返回 `false`。
    pub fn grow(&mut self, view: View) -> bool {
        if self.picker.boxed {
            self.back()
        } else {
            self.next(view)
        }
    }

    /// 换到更小的一层，没有更小的就返回 `false`。
    pub fn shrink(&mut self, view: View) -> bool {
        if self.picker.boxed {
            self.next(view)
        } else {
            self.back()
        }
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
        Field {
            view,
            smooth: std::mem::take(&mut self.smooth),
        }
    }
}
