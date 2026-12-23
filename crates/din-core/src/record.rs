use crate::tr;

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
