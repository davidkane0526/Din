//! 二值选区：填洞、去掉零碎块。

/// 选区四周留的空边：求透明度时要在外面取得到底色，形状最靠边的那几行也不例外。
pub const PAD: usize = 6;

/// 二值选区，只存外接矩形，四周各留 [`PAD`] 像素空边。
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Mask {
    /// 从 `start` 出发把连通的 `from` 改成 `to`，返回像素数。
    pub(crate) fn repaint(&mut self, start: usize, from: u8, to: u8) -> usize {
        let (w, len) = (self.width, self.data.len());
        let mut stack = vec![start];
        self.data[start] = to;
        let mut n = 0;
        while let Some(i) = stack.pop() {
            n += 1;
            // 左右越界会落到相邻行的空边上，空边与外部相连，不影响结果。
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w] {
                if j < len && self.data[j] == from {
                    self.data[j] = to;
                    stack.push(j);
                }
            }
        }
        n
    }

    /// 四周有一圈空边，从左上角淹一遍，没淹到的空白就是洞。
    pub fn fill_holes(&mut self) {
        self.repaint(0, 0, 2);
        for v in &mut self.data {
            *v = (*v != 2) as u8;
        }
    }

    /// 只留不小于最大块 1/8 的部分。
    pub fn keep_large(&mut self) {
        let mut most = 0;
        for i in 0..self.data.len() {
            if self.data[i] == 1 {
                most = most.max(self.repaint(i, 1, 3));
            }
        }
        for i in 0..self.data.len() {
            if self.data[i] == 3 && self.repaint(i, 3, 4) * 8 < most {
                self.repaint(i, 4, 0);
            }
        }
        for v in &mut self.data {
            *v = (*v != 0) as u8;
        }
    }
}
