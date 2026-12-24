//! 录屏在 Windows 上的宿主：打开区域采集、烧录按键提示、决定保存位置，
//! 并通过 `WM_RECORD_FINISHED` 通知主控制器弹出完成卡片。录制流程在 `din-recorder`。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use din_capture::RecordingCapturer;
use din_core::{tr, trf, CapturedFrame, PhysicalRect, RecordFormat, ScreenCapture};
use din_platform::local_datetime_stamp;
use din_recorder::{RecordHost, RecordOutcome, SavedRecording};
use din_ui_core::record::hud_render::{draw_hud_onto_frame, HudGlyphCache};
use din_ui_core::record::result::{downscale_bgra, THUMB_H, THUMB_W};
use tracing::warn;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_USER};

use super::hud_state::InputHudShared;
use crate::config::AppConfig;
use crate::host::Screen;

pub const WM_RECORD_FINISHED: u32 = WM_USER + 206;

/// 录屏落盘完成后的主线程通知载荷（由 `WM_RECORD_FINISHED` 接收并释放）。
#[derive(Default)]
pub struct RecordFinishNotice {
    pub title: String,
    pub subtitle: String,
    pub saved_path: Option<PathBuf>,
    /// 成片时长（毫秒，按采集 pts 累计，不含暂停段）。
    pub duration_ms: u64,
    /// 成片字节数。
    pub bytes: u64,
    /// 实际写入的帧数。
    pub frames: u32,
    /// 因编码落后于采集而被丢弃的帧数。
    pub dropped: u32,
    /// 首帧缩略图（BGRA，`width x height`），供完成卡片直接显示。
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
}

pub(super) struct RecordingHost {
    pub(super) rect: PhysicalRect,
    pub(super) scale: f32,
    pub(super) burn_hud: bool,
    pub(super) hud: Arc<InputHudShared>,
    pub(super) glyphs: Arc<HudGlyphCache>,
    pub(super) controller_hwnd: isize,
    /// 首帧缩略图，录制开始后填入。
    pub(super) thumbnail: Option<(u32, u32, Vec<u8>)>,
}

impl RecordHost for RecordingHost {
    type Capture = RecordingCapturer;

    fn open_capture(&self) -> Result<RecordingCapturer, String> {
        let capturer = Screen.open_region(self.rect).map_err(|e| e.to_string())?;
        warn!(
            backend = capturer.backend(),
            outputs = capturer.output_count(),
            "recording capture backend selected"
        );
        Ok(capturer)
    }

    fn output_path(&self, format: RecordFormat) -> PathBuf {
        build_record_save_path(format)
    }

    fn decorate(&mut self, frame: &mut CapturedFrame, captured_at: Instant) {
        if self.burn_hud && self.hud.is_enabled() {
            let snap = self.hud.snapshot(captured_at);
            draw_hud_onto_frame(frame, &snap, &self.glyphs, self.scale, captured_at);
        }
        if self.thumbnail.is_none() {
            let (w, h) = (frame.width(), frame.height());
            let pixels = downscale_bgra(&frame.bgra, w, h, THUMB_W, THUMB_H);
            self.thumbnail = Some((THUMB_W, THUMB_H, pixels));
        }
    }

    fn finished(self, outcome: RecordOutcome) {
        post_notice(self.controller_hwnd, build_notice(outcome, self.thumbnail));
    }
}

fn build_notice(
    outcome: RecordOutcome,
    thumbnail: Option<(u32, u32, Vec<u8>)>,
) -> RecordFinishNotice {
    match outcome {
        RecordOutcome::CaptureFailed(err) => RecordFinishNotice {
            title: tr!("录屏初始化失败", "Couldn't start recording").into(),
            subtitle: err,
            ..Default::default()
        },
        RecordOutcome::SaveFailed(format, err) => {
            let name = format.label();
            RecordFinishNotice {
                title: trf!("{name} 录屏保存失败", "Couldn't save the {name} recording"),
                subtitle: err,
                ..Default::default()
            }
        }
        RecordOutcome::Saved(saved) => saved_notice(saved, thumbnail),
    }
}

fn saved_notice(
    saved: SavedRecording,
    thumbnail: Option<(u32, u32, Vec<u8>)>,
) -> RecordFinishNotice {
    let name = saved.format.label();
    let audio_hint = if saved.has_audio {
        tr!("（含音频）", " (with audio)")
    } else {
        ""
    };
    let frames = saved.frames;
    let file_name = saved
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| saved.path.display().to_string());
    RecordFinishNotice {
        title: trf!(
            "{name} 录屏已保存{audio_hint}",
            "{name} recording saved{audio_hint}"
        ),
        subtitle: trf!(
            "共 {frames} 帧 · 点击查看 {file_name}",
            "{frames} frames · Click to view {file_name}"
        ),
        duration_ms: saved.duration_ms,
        bytes: std::fs::metadata(&saved.path).map(|m| m.len()).unwrap_or(0),
        saved_path: Some(saved.path),
        frames,
        dropped: saved.dropped,
        thumbnail,
    }
}

fn build_record_save_path(format: RecordFormat) -> PathBuf {
    let cfg = AppConfig::load();
    let prefix = if cfg.file_prefix.trim().is_empty() {
        "Din"
    } else {
        cfg.file_prefix.trim()
    };
    let stamp = if cfg.save_name_format == "timestamp" {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs().to_string())
            .unwrap_or_else(|_| "0".into())
    } else {
        local_datetime_stamp()
    };
    let filename = format!("{prefix}_Record_{stamp}.{}", format.extension());

    let configured_dir = PathBuf::from(&cfg.save_dir);
    if !cfg.save_dir.trim().is_empty() && std::fs::create_dir_all(&configured_dir).is_ok() {
        return configured_dir.join(filename);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let pics = PathBuf::from(&profile).join("Pictures");
        if pics.is_dir() {
            return pics.join(filename);
        }
        return PathBuf::from(profile).join(filename);
    }
    PathBuf::from(filename)
}

fn post_notice(controller_hwnd: isize, notice: RecordFinishNotice) {
    if controller_hwnd == 0 {
        return;
    }
    let payload = Box::into_raw(Box::new(notice));
    unsafe {
        let _ = PostMessageW(
            HWND(controller_hwnd as *mut _),
            WM_RECORD_FINISHED,
            WPARAM(0),
            LPARAM(payload as isize),
        );
    }
}
