//! 一次录制的控制句柄与采集线程。编码在 [`encode`] 的另一个线程里进行，编码变慢时只丢帧，不拖慢采集。

mod encode;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use din_core::{CapturedFrame, PhysicalRect, RecordFormat, RegionCapture};
use tracing::{error, info};

use self::encode::{run_encode_loop, CaptureJob};
use crate::{EncoderSettings, GIF_MAX_FPS};

/// 录制流程需要平台提供的部分。
pub trait RecordHost: Send + 'static {
    type Capture: RegionCapture;

    /// 在采集线程里调用。
    fn open_capture(&self) -> Result<Self::Capture, String>;
    fn output_path(&self, format: RecordFormat) -> PathBuf;
    /// 编码前在画面上补画内容（如按键提示）。
    fn decorate(&mut self, frame: &mut CapturedFrame, captured_at: Instant);
    /// 录制结束；取消或一帧未录时不会调用。
    fn finished(self, outcome: RecordOutcome);
}

#[derive(Debug)]
pub enum RecordOutcome {
    CaptureFailed(String),
    Saved(SavedRecording),
    SaveFailed(RecordFormat, String),
}

#[derive(Debug)]
pub struct SavedRecording {
    pub format: RecordFormat,
    pub path: PathBuf,
    pub has_audio: bool,
    /// 成片时长，不含暂停段。
    pub duration_ms: u64,
    pub frames: u32,
    /// 因编码落后于采集而丢弃的帧数。
    pub dropped: u32,
}

/// 帧队列容量。1080p 单帧 8.3 MB，4 帧常驻约 33 MB，上限固定以免无界堆积。
const FRAME_QUEUE_CAPACITY: usize = 4;

#[derive(Clone, Default)]
struct Signals {
    stop: Arc<AtomicBool>,
    save: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    dropped: Arc<AtomicU32>,
}

/// 后台录制的控制句柄。直接丢弃等于取消，不保存成品。
pub struct RecordSession {
    signals: Signals,
}

impl RecordSession {
    pub fn spawn<H: RecordHost>(rect: PhysicalRect, settings: EncoderSettings, host: H) -> Self {
        let signals = Signals::default();
        let shared = signals.clone();
        let _ = thread::Builder::new()
            .name("din-recorder".into())
            .spawn(move || run_capture_loop(rect, settings, host, shared));
        Self { signals }
    }

    pub fn set_paused(&self, paused: bool) {
        self.signals.paused.store(paused, Ordering::Release);
    }

    /// 停止并在后台保存，立即返回；完成后调用 [`RecordHost::finished`]。
    pub fn stop_and_save(self) {
        self.signals.save.store(true, Ordering::Release);
    }
}

impl Drop for RecordSession {
    fn drop(&mut self) {
        self.signals.stop.store(true, Ordering::Release);
    }
}

fn run_capture_loop<H: RecordHost>(
    rect: PhysicalRect,
    settings: EncoderSettings,
    host: H,
    signals: Signals,
) {
    let mut capturer = match host.open_capture() {
        Ok(capturer) => capturer,
        Err(err) => {
            error!("failed to create recording capturer: {err}");
            host.finished(RecordOutcome::CaptureFailed(err));
            return;
        }
    };

    let frame_bytes = rect.width as usize * rect.height as usize * 4;
    let (job_tx, job_rx) = mpsc::sync_channel::<CaptureJob>(FRAME_QUEUE_CAPACITY);
    let (free_tx, free_rx) = mpsc::channel::<Vec<u8>>();
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let shared = signals.clone();
    let encoder_thread = thread::Builder::new()
        .name("din-encoder".into())
        .spawn(move || run_encode_loop(rect, settings, host, shared, job_rx, free_tx, ready_tx))
        .ok();

    // 系统编码器初始化约百毫秒；先等它就绪，避免开头几帧撞进空队列后被丢弃。
    let _ = ready_rx.recv_timeout(Duration::from_secs(3));

    // GIF 没有帧间压缩：采集节拍按格式压上限，MP4 仍用用户选的帧率。
    let fps = match settings.format {
        RecordFormat::Gif => settings.fps.clamp(5, GIF_MAX_FPS),
        RecordFormat::Mp4 => settings.fps.clamp(5, 60),
    };
    let frame_interval = Duration::from_secs_f64(1.0 / fps as f64);
    let mut frame = CapturedFrame {
        transparent: false,
        bounds: rect,
        bgra: vec![0u8; frame_bytes],
    };
    let mut was_paused = false;
    let mut last_frame_at: Option<Instant> = None;
    let mut next_deadline = Instant::now();
    let mut stale_frames = 0u32;
    let mut sent_frames = 0u32;
    let mut pts_ms = 0u32;

    while !signals.stop.load(Ordering::Acquire) {
        let now_paused = signals.paused.load(Ordering::Acquire);
        if now_paused != was_paused {
            was_paused = now_paused;
            if !now_paused {
                let now = Instant::now();
                last_frame_at = Some(now);
                next_deadline = now;
            }
        }

        if now_paused {
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        let now = Instant::now();
        if now < next_deadline {
            let remain = next_deadline - now;
            thread::sleep(remain.min(Duration::from_millis(12)));
            continue;
        }

        match capturer.capture_into(&mut frame, true) {
            Ok(true) => {
                let captured_at = Instant::now();
                // 时间戳只在真正产出帧时推进；静默期时长由下一帧的 duration 覆盖，
                // 避免成片在静止段被压缩成等长的假帧。
                let delay_ms = last_frame_at
                    .map(|t| captured_at.saturating_duration_since(t).as_millis() as u32)
                    .unwrap_or((1000 / fps).max(16));
                last_frame_at = Some(captured_at);
                pts_ms = pts_ms.saturating_add(delay_ms);

                let job = CaptureJob {
                    bgra: std::mem::take(&mut frame.bgra),
                    captured_at,
                    pts_ms,
                };
                match job_tx.try_send(job) {
                    Ok(()) => sent_frames += 1,
                    Err(TrySendError::Full(job)) => {
                        // 编码落后于采集：丢弃当前帧并计数，绝不阻塞采集线程。
                        signals.dropped.fetch_add(1, Ordering::Relaxed);
                        frame.bgra = job.bgra;
                    }
                    Err(TrySendError::Disconnected(_)) => break,
                }
                if frame.bgra.is_empty() {
                    frame.bgra = free_rx
                        .try_recv()
                        .unwrap_or_else(|_| vec![0u8; frame_bytes]);
                }
            }
            // 画面无变化：保留上一帧内容，不推进时间戳。
            Ok(false) => stale_frames += 1,
            Err(err) => {
                error!("capture failed: {err}");
                stale_frames += 1;
            }
        }

        next_deadline += frame_interval;
        let after = Instant::now();
        if next_deadline + frame_interval < after {
            // 若采集偶发滞后超过 1 帧，丢弃追赶债务防止后续连续爆帧
            next_deadline = after;
        }
    }

    drop(job_tx);
    info!(
        sent = sent_frames,
        dropped = signals.dropped.load(Ordering::Relaxed),
        stale = stale_frames,
        "recording capture loop stopped"
    );
    if let Some(handle) = encoder_thread {
        let _ = handle.join();
    }
}
