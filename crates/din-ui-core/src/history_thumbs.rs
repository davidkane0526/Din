//! 截图历史的缩略图：窗口先打开，图片在后台逐张读，先读眼前看得到的。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use din_core::{CapturedFrame, PhysicalPoint};

use crate::history::HistoryStore;

/// 同时解码的线程数。4K 原图解开后每张三十多兆，再多就占内存了。
const WORKERS: usize = 3;

pub struct ThumbImage {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
}

/// 等待读取的一张：在列表里的位置、记录号与图片路径。
pub struct ThumbJob {
    pub index: usize,
    pub id: u64,
    pub path: PathBuf,
}

/// 读好的一张；图片打不开时没有内容。
pub type LoadedThumb = (u64, Option<ThumbImage>);

#[derive(Default)]
struct Shared {
    waiting: Mutex<Vec<ThumbJob>>,
    done: Mutex<Vec<LoadedThumb>>,
    /// 眼前第一张卡片的位置，离它近的先读。
    focus: AtomicUsize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn next(&self) -> Option<ThumbJob> {
        let focus = self.focus.load(Ordering::Relaxed);
        let mut waiting = lock(&self.waiting);
        // 已经滚过去的排在后面。
        let distance = |j: &ThumbJob| (j.index < focus, j.index.abs_diff(focus));
        let at = (0..waiting.len()).min_by_key(|&i| distance(&waiting[i]))?;
        Some(waiting.swap_remove(at))
    }
}

/// 一批缩略图的后台读取。丢弃它时，还没开始读的不再读。
pub struct ThumbLoader(Arc<Shared>);

impl ThumbLoader {
    /// 每读好一张，在后台线程调用一次 `notify`；界面收到后用 [`Self::take`] 取走。
    pub fn start(
        jobs: Vec<ThumbJob>,
        (max_w, max_h): (usize, usize),
        notify: impl Fn() + Clone + Send + 'static,
    ) -> Self {
        let threads = jobs.len().min(WORKERS);
        let shared = Arc::new(Shared {
            waiting: Mutex::new(jobs),
            ..Default::default()
        });
        for _ in 0..threads {
            let shared = Arc::clone(&shared);
            let notify = notify.clone();
            din_core::background(move || {
                while let Some(job) = shared.next() {
                    let thumb = HistoryStore::load_frame(&job.path)
                        .map(|frame| build_thumbnail(&frame, max_w, max_h));
                    lock(&shared.done).push((job.id, thumb));
                    notify();
                }
            });
        }
        Self(shared)
    }

    pub fn set_focus(&self, index: usize) {
        self.0.focus.store(index, Ordering::Relaxed);
    }

    /// 取走已经读好的。
    pub fn take(&self) -> Vec<LoadedThumb> {
        std::mem::take(&mut *lock(&self.0.done))
    }
}

impl Drop for ThumbLoader {
    fn drop(&mut self) {
        lock(&self.0.waiting).clear();
    }
}

pub fn build_thumbnail(frame: &CapturedFrame, max_w: usize, max_h: usize) -> ThumbImage {
    let sw = frame.width() as usize;
    let sh = frame.height() as usize;
    let ratio = (max_w as f32 / sw.max(1) as f32)
        .min(max_h as f32 / sh.max(1) as f32)
        .min(1.0);
    let tw = ((sw as f32 * ratio).round() as usize).max(1);
    let th = ((sh as f32 * ratio).round() as usize).max(1);
    let mut bgra = vec![0u8; tw * th * 4];
    for y in 0..th {
        let sy = (y * sh / th).min(sh - 1);
        let src_row = sy * sw * 4;
        let dst_row = y * tw * 4;
        for x in 0..tw {
            let sx = (x * sw / tw).min(sw - 1);
            let s_off = src_row + sx * 4;
            let d_off = dst_row + x * 4;
            bgra[d_off..d_off + 4].copy_from_slice(&frame.bgra[s_off..s_off + 4]);
        }
    }
    ThumbImage { w: tw, h: th, bgra }
}

pub fn blit_thumb_clipped(
    dst: &mut [u8],
    dst_size: (usize, usize),
    thumb: &ThumbImage,
    pos: PhysicalPoint,
    clip_y: (i32, i32),
) {
    let (dst_w, dst_h) = dst_size;
    let (clip_top, clip_bottom) = clip_y;
    for ty in 0..thumb.h {
        let py = pos.y + ty as i32;
        if py < clip_top || py >= clip_bottom || py < 0 || py >= dst_h as i32 {
            continue;
        }
        let src_row = ty * thumb.w * 4;
        let dst_row = py as usize * dst_w * 4;
        for tx in 0..thumb.w {
            let px = pos.x + tx as i32;
            if px < 0 || px >= dst_w as i32 {
                continue;
            }
            let s_off = src_row + tx * 4;
            let d_off = dst_row + px as usize * 4;
            dst[d_off] = thumb.bgra[s_off];
            dst[d_off + 1] = thumb.bgra[s_off + 1];
            dst[d_off + 2] = thumb.bgra[s_off + 2];
            dst[d_off + 3] = 255;
        }
    }
}
