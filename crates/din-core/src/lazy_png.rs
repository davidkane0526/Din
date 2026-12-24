//! 一张截图的 PNG，谁先用到谁压缩，其余的人等同一份结果。

use std::sync::{Mutex, OnceLock};

use crate::CapturedFrame;

/// 剪贴板、历史和自动保存共用的 PNG：不管多少处、在哪个线程要，都只压缩一次。
pub struct LazyPng {
    /// 压缩完就丢掉原图，4K 画面有三十多兆，不能跟着剪贴板一直留着。
    frame: Mutex<Option<CapturedFrame>>,
    size: (u32, u32),
    bytes: OnceLock<Option<Vec<u8>>>,
}

impl LazyPng {
    pub fn new(frame: CapturedFrame) -> Self {
        Self {
            size: (frame.width(), frame.height()),
            frame: Mutex::new(Some(frame)),
            bytes: OnceLock::new(),
        }
    }

    pub fn width(&self) -> u32 {
        self.size.0
    }

    pub fn height(&self) -> u32 {
        self.size.1
    }

    /// PNG 字节；还没压缩好时在这里等。压缩失败返回 `None`。
    pub fn bytes(&self) -> Option<&[u8]> {
        self.bytes
            .get_or_init(|| {
                let frame = self.frame.lock().ok()?.take()?;
                frame.encode_png().ok()
            })
            .as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PhysicalPoint, PhysicalRect};

    #[test]
    fn every_user_shares_one_encoding_and_the_frame_is_released() {
        let bounds = PhysicalRect::new(0, 0, 640, 360);
        let frame = CapturedFrame::new(bounds, vec![90; 640 * 360 * 4]).unwrap();
        let png = LazyPng::new(frame);
        // 原图只能取出一次：若有第二次压缩，拿到的就是 `None`。
        let seen: Vec<usize> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..4)
                .map(|_| s.spawn(|| png.bytes().unwrap().as_ptr() as usize))
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(seen.iter().all(|&p| p == seen[0]));
        assert!(png.frame.lock().unwrap().is_none());

        let back = CapturedFrame::decode_png(PhysicalPoint::new(0, 0), png.bytes().unwrap());
        assert_eq!(back.unwrap().bounds, bounds);
        assert_eq!((png.width(), png.height()), (640, 360));
    }
}
