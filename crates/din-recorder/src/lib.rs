//! 区域录屏：采集与编码线程、GIF 编码器，以及各平台的 MP4 编码器。
//!
//! 新平台只需实现 `din_core::RecordEncoder`（MP4）与 [`RecordHost`]，录制流程本身不依赖系统。

#[cfg(windows)]
pub mod audio;
mod encoder;
mod gif;
#[cfg(windows)]
pub mod mp4;
pub mod nv12;
mod session;

pub use encoder::{open_encoder, EncoderSettings, GIF_MAX_FPS};
pub use gif::{GifRecorder, RecordConfig};
#[cfg(windows)]
pub use mp4::Mp4Recorder;
pub use session::{RecordHost, RecordOutcome, RecordSession, SavedRecording};

pub use din_core::{AudioSource, RecordEncoder, RecordFormat};
