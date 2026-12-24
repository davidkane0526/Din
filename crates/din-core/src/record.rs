use std::io;

use crate::{tr, CapturedFrame};

/// 录屏导出格式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordFormat {
    Mp4,
    Gif,
}

impl RecordFormat {
    pub const ALL: [Self; 2] = [Self::Mp4, Self::Gif];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Gif => "GIF",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4 (H.264)",
            Self::Gif => tr!("GIF 动图", "GIF"),
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
        }
    }
}

/// 录屏音频采集模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSource {
    None,
    System,
    Microphone,
    Both,
}

impl AudioSource {
    pub const ALL: [Self; 4] = [Self::None, Self::System, Self::Microphone, Self::Both];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => tr!("不录制声音", "No sound"),
            Self::System => tr!("系统声音", "System sound"),
            Self::Microphone => tr!("麦克风", "Microphone"),
            Self::Both => tr!("系统 + 麦克风", "System + microphone"),
        }
    }
}

/// 一次录制的编码器。部分系统的编码接口不能跨线程，所以创建和使用都在编码线程里。
pub trait RecordEncoder {
    fn format(&self) -> RecordFormat;
    /// `duration_ms` 为距上一帧的时长。
    fn push_frame(&mut self, frame: &CapturedFrame, duration_ms: u32) -> io::Result<()>;
    fn frame_count(&self) -> usize;
    fn has_audio(&self) -> bool {
        false
    }
    /// 暂停期间不应收录声音。
    fn set_paused(&mut self, _paused: bool) {}
    /// 封装并落盘。
    fn finish(self: Box<Self>) -> io::Result<()>;
    /// 放弃录制，并清掉已写出的文件。
    fn cancel(self: Box<Self>);
}
