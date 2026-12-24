//! 录屏：没有 MP4 编码器的平台会自动改录 GIF。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use din_core::{AudioSource, CapturedFrame, PhysicalRect, RecordFormat, ScreenCapture};
use din_recorder::{EncoderSettings, RecordHost, RecordOutcome, RecordSession};

use crate::desktop::{DemoScreen, MovingRegion, WINDOW};

struct DemoRecording {
    rect: PhysicalRect,
    dir: PathBuf,
    done: Sender<RecordOutcome>,
}

impl RecordHost for DemoRecording {
    type Capture = MovingRegion;

    fn open_capture(&self) -> Result<MovingRegion, String> {
        DemoScreen.open_region(self.rect)
    }

    fn output_path(&self, format: RecordFormat) -> PathBuf {
        self.dir.join(format!("record.{}", format.extension()))
    }

    fn decorate(&mut self, _: &mut CapturedFrame, _: Instant) {}

    fn finished(self, outcome: RecordOutcome) {
        let _ = self.done.send(outcome);
    }
}

pub fn run(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let rect = PhysicalRect::new(WINDOW.x, WINDOW.y, 320, 200);
    let (done, finished) = channel();
    let settings = EncoderSettings {
        format: RecordFormat::Mp4,
        width: rect.width,
        height: rect.height,
        fps: 15,
        audio: AudioSource::None,
    };
    let host = DemoRecording {
        rect,
        dir: out.to_path_buf(),
        done,
    };
    let session = RecordSession::spawn(rect, settings, host);
    std::thread::sleep(Duration::from_secs(1));
    session.stop_and_save();
    match finished.recv_timeout(Duration::from_secs(30))? {
        RecordOutcome::Saved(saved) => {
            println!("录屏：{:?}，{} 帧", saved.format, saved.frames);
            Ok(())
        }
        other => Err(format!("录屏失败：{other:?}").into()),
    }
}
