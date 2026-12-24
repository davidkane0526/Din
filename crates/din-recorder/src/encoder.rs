//! 按格式打开编码器。MP4 不可用时改录 GIF，保证录制总能进行。

use std::io;
use std::path::PathBuf;

use din_core::{AudioSource, CapturedFrame, RecordEncoder, RecordFormat};

use crate::{GifRecorder, RecordConfig};

/// GIF 没有帧间压缩，采集/编码帧率上限（体积约束）。
pub const GIF_MAX_FPS: u32 = 15;

#[derive(Debug, Clone, Copy)]
pub struct EncoderSettings {
    pub format: RecordFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub audio: AudioSource,
}

/// 返回编码器与它的输出路径；实际格式以编码器的 `format` 为准。
pub fn open_encoder(
    settings: &EncoderSettings,
    output_path: impl Fn(RecordFormat) -> PathBuf,
) -> (Box<dyn RecordEncoder>, PathBuf) {
    let mut fps = settings.fps;
    if settings.format == RecordFormat::Mp4 {
        let path = output_path(RecordFormat::Mp4);
        match open_mp4(settings, path.clone()) {
            Ok(encoder) => return (encoder, path),
            Err(err) => tracing::error!("MP4 recorder init failed, falling back to GIF: {err}"),
        }
        fps = fps.min(GIF_MAX_FPS);
    }
    let path = output_path(RecordFormat::Gif);
    let config = RecordConfig {
        fps,
        max_frames: fps as usize * 60,
    };
    let encoder = GifFile {
        recorder: GifRecorder::new(settings.width, settings.height, config),
        path: path.clone(),
    };
    (Box::new(encoder), path)
}

#[cfg(windows)]
fn open_mp4(settings: &EncoderSettings, path: PathBuf) -> io::Result<Box<dyn RecordEncoder>> {
    let recorder = crate::Mp4Recorder::create(
        &path,
        settings.width,
        settings.height,
        settings.fps,
        settings.audio,
    )?;
    Ok(Box::new(Mp4File { recorder, path }))
}

#[cfg(not(windows))]
fn open_mp4(_: &EncoderSettings, _: PathBuf) -> io::Result<Box<dyn RecordEncoder>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 帧先留在内存里，结束时才写文件。
struct GifFile {
    recorder: GifRecorder,
    path: PathBuf,
}

impl RecordEncoder for GifFile {
    fn format(&self) -> RecordFormat {
        RecordFormat::Gif
    }

    fn push_frame(&mut self, frame: &CapturedFrame, duration_ms: u32) -> io::Result<()> {
        // 达到帧数上限后忽略后续帧，已录内容照常保存。
        self.recorder.push_frame(frame, duration_ms);
        Ok(())
    }

    fn frame_count(&self) -> usize {
        self.recorder.frame_count()
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        self.recorder.save_gif(&self.path)
    }

    fn cancel(self: Box<Self>) {}
}

/// 边录边写文件，所以放弃时要删掉半成品。
#[cfg(windows)]
struct Mp4File {
    recorder: crate::Mp4Recorder,
    path: PathBuf,
}

#[cfg(windows)]
impl RecordEncoder for Mp4File {
    fn format(&self) -> RecordFormat {
        RecordFormat::Mp4
    }

    fn push_frame(&mut self, frame: &CapturedFrame, duration_ms: u32) -> io::Result<()> {
        self.recorder.push_frame(frame, duration_ms)
    }

    fn frame_count(&self) -> usize {
        self.recorder.frame_count()
    }

    fn has_audio(&self) -> bool {
        self.recorder.has_audio()
    }

    fn set_paused(&mut self, paused: bool) {
        self.recorder.set_paused(paused);
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        self.recorder.finish()
    }

    fn cancel(self: Box<Self>) {
        // 先关闭写入器，文件才删得掉。
        drop(self.recorder);
        let _ = std::fs::remove_file(self.path);
    }
}
