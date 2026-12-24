//! 编码线程：补画内容、写入编码器，结束时保存或丢弃。

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use din_core::{CapturedFrame, PhysicalRect, RecordEncoder};
use tracing::{error, warn};

use super::{RecordHost, RecordOutcome, SavedRecording, Signals};
use crate::{open_encoder, EncoderSettings};

/// 采集线程投递给编码线程的一帧。`bgra` 的所有权随 job 转移，编码完成后归还采集线程复用，
/// 避免每帧再复制一份 8–33 MB 的像素缓冲。
pub struct CaptureJob {
    pub bgra: Vec<u8>,
    pub captured_at: Instant,
    pub pts_ms: u32,
}

pub fn run_encode_loop<H: RecordHost>(
    rect: PhysicalRect,
    settings: EncoderSettings,
    mut host: H,
    signals: Signals,
    job_rx: Receiver<CaptureJob>,
    free_tx: Sender<Vec<u8>>,
    ready_tx: Sender<()>,
) {
    let (mut encoder, path) = open_encoder(&settings, |format| host.output_path(format));
    let _ = ready_tx.send(());

    let mut last_pts = 0u32;
    let mut was_paused = signals.paused.load(Ordering::Acquire);
    encoder.set_paused(was_paused);

    loop {
        let now_paused = signals.paused.load(Ordering::Acquire);
        if now_paused != was_paused {
            encoder.set_paused(now_paused);
            was_paused = now_paused;
        }

        match job_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(job) => {
                let duration_ms = job.pts_ms.saturating_sub(last_pts).max(10);
                last_pts = job.pts_ms;
                let mut frame = CapturedFrame {
                    transparent: false,
                    bounds: rect,
                    bgra: job.bgra,
                };
                host.decorate(&mut frame, job.captured_at);
                if let Err(err) = encoder.push_frame(&frame, duration_ms) {
                    error!("encoder push_frame error: {err}");
                }
                // 归还像素缓冲给采集线程复用；接收端已关闭说明录制结束，忽略即可。
                let _ = free_tx.send(frame.bgra);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    if !signals.save.load(Ordering::Acquire) || encoder.frame_count() == 0 {
        encoder.cancel();
        return;
    }
    let dropped = signals.dropped.load(Ordering::Relaxed);
    host.finished(save(encoder, path, last_pts as u64, dropped));
}

fn save(
    encoder: Box<dyn RecordEncoder>,
    path: PathBuf,
    duration_ms: u64,
    dropped: u32,
) -> RecordOutcome {
    let format = encoder.format();
    let frames = encoder.frame_count() as u32;
    let has_audio = encoder.has_audio();
    match encoder.finish() {
        Ok(()) => {
            warn!(?path, ?format, frames, has_audio, "saved recording");
            RecordOutcome::Saved(SavedRecording {
                format,
                path,
                has_audio,
                duration_ms,
                frames,
                dropped,
            })
        }
        Err(err) => {
            error!("failed to save {format:?} recording: {err}");
            RecordOutcome::SaveFailed(format, err.to_string())
        }
    }
}
