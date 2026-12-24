use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::thread;
use std::time::{Duration, Instant};

use din_core::{AudioSource, CapturedFrame, PhysicalRect, RecordFormat, RegionCapture};

use super::{RecordHost, RecordOutcome, RecordSession};
use crate::EncoderSettings;

/// 每次采集换一种颜色，模拟一直在变的画面。
struct FakeCapture(u8);

impl RegionCapture for FakeCapture {
    type Error = String;

    fn capture_into(&mut self, dst: &mut CapturedFrame, _: bool) -> Result<bool, String> {
        self.0 = self.0.wrapping_add(40);
        dst.bgra.fill(self.0);
        Ok(true)
    }
}

struct FakeHost {
    path: PathBuf,
    fail: bool,
    done: Sender<RecordOutcome>,
}

impl RecordHost for FakeHost {
    type Capture = FakeCapture;

    fn open_capture(&self) -> Result<FakeCapture, String> {
        if self.fail {
            return Err("denied".into());
        }
        Ok(FakeCapture(0))
    }

    fn output_path(&self, _: RecordFormat) -> PathBuf {
        self.path.clone()
    }

    fn decorate(&mut self, _: &mut CapturedFrame, _: Instant) {}

    fn finished(self, outcome: RecordOutcome) {
        let _ = self.done.send(outcome);
    }
}

fn start(
    name: &str,
    fail: bool,
) -> (
    RecordSession,
    std::sync::mpsc::Receiver<RecordOutcome>,
    PathBuf,
) {
    let path = std::env::temp_dir().join(format!("din_session_{name}_{}.gif", std::process::id()));
    let (done, rx) = channel();
    let host = FakeHost {
        path: path.clone(),
        fail,
        done,
    };
    let settings = EncoderSettings {
        format: RecordFormat::Gif,
        width: 16,
        height: 8,
        fps: 15,
        audio: AudioSource::None,
    };
    let session = RecordSession::spawn(PhysicalRect::new(0, 0, 16, 8), settings, host);
    (session, rx, path)
}

#[test]
fn saves_a_playable_gif_when_stopped() {
    let (session, rx, path) = start("save", false);
    thread::sleep(Duration::from_millis(400));
    session.stop_and_save();
    let outcome = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let RecordOutcome::Saved(saved) = outcome else {
        panic!("{outcome:?}");
    };
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(bytes.starts_with(b"GIF89a"));
    assert!(saved.frames >= 2 && saved.duration_ms > 0);
    assert_eq!((saved.format, saved.path), (RecordFormat::Gif, path));
}

#[test]
fn dropping_the_session_discards_the_recording() {
    let (session, rx, path) = start("cancel", false);
    thread::sleep(Duration::from_millis(200));
    drop(session);
    assert!(rx.recv_timeout(Duration::from_secs(10)).is_err());
    assert!(!path.exists());
}

#[test]
fn capture_failure_is_reported() {
    let (_session, rx, _) = start("fail", true);
    let outcome = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(outcome, RecordOutcome::CaptureFailed(err) if err == "denied"));
}
