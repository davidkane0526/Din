//! 截图归档：历史和自动保存都在后台完成，复制、贴图不用等压缩和写盘。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use din_core::LazyPng;

use crate::history::HistoryStore;

/// 一张截图要归档到哪里。文件名等在提交时就定好，不受之后改设置的影响。
pub struct ArchiveJob {
    pub png: Arc<LazyPng>,
    pub kind: &'static str,
    pub history_dir: PathBuf,
    pub history_limit: usize,
    /// 自动保存的完整路径；没有开启时为空。
    pub auto_save: Option<PathBuf>,
}

impl ArchiveJob {
    fn run(&self) -> Result<(), String> {
        let bytes = self.png.bytes().ok_or("PNG encoding failed")?;
        let mut store = HistoryStore::open(self.history_dir.clone());
        let size = (self.png.width(), self.png.height());
        let history = store
            .record_png(bytes, size, self.kind, self.history_limit)
            .map(|_| ())
            .map_err(|e| format!("history: {e}"));
        // 历史写不进去也要自动保存，两处互不影响。
        let saved = self.auto_save.as_deref().map_or(Ok(()), |path| {
            save_new(path, bytes).map_err(|e| format!("auto-save: {e}"))
        });
        history.and(saved)
    }
}

fn save_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)
}

/// 还没做完的归档数。
static PENDING: Mutex<usize> = Mutex::new(0);
static IDLE: Condvar = Condvar::new();
/// 连续截图时一张一张写，历史索引才不会互相覆盖。
static TURN: Mutex<()> = Mutex::new(());

fn pending() -> MutexGuard<'static, usize> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// 交给后台归档；出错时在后台线程调用 `on_error`。
pub fn submit(job: ArchiveJob, on_error: fn(&str)) {
    run(move || job.run(), on_error);
}

/// 在后台写盘，一件做完再做下一件；退出前的 [`wait_idle`] 会等它们全部完成。
pub fn run(job: impl FnOnce() -> Result<(), String> + Send + 'static, on_error: fn(&str)) {
    *pending() += 1;
    din_core::background(move || {
        let result = {
            let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            job()
        };
        if let Err(err) = result {
            on_error(&err);
        }
        *pending() -= 1;
        IDLE.notify_all();
    });
}

/// 已提交的归档是否都写完了。
pub fn is_idle() -> bool {
    *pending() == 0
}

/// 等已提交的归档全部写完。退出和迁移数据目录之前都要先等它。
pub fn wait_idle() {
    drop(IDLE.wait_while(pending(), |n| *n > 0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::{CapturedFrame, PhysicalRect};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("din_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn everything_submitted_is_complete_after_waiting() {
        let dir = temp_dir("archive");
        let mut pngs = Vec::new();
        for i in 0..6u8 {
            let bounds = PhysicalRect::new(0, 0, 320, 200);
            let frame = CapturedFrame::new(bounds, vec![i * 30; 320 * 200 * 4]).unwrap();
            let png = Arc::new(LazyPng::new(frame));
            pngs.push(Arc::clone(&png));
            submit(
                ArchiveJob {
                    png,
                    kind: "复制",
                    history_dir: dir.join("history"),
                    history_limit: 50,
                    auto_save: Some(dir.join(format!("auto/{i}.png"))),
                },
                |err| eprintln!("{err}"),
            );
        }
        // 相当于复制后马上退出：退出前只等这一步。
        wait_idle();

        let store = HistoryStore::open(dir.join("history"));
        assert_eq!(store.entries().len(), 6);
        for (i, png) in pngs.iter().enumerate() {
            // 历史、自动保存用的是同一份压缩结果。
            let bytes = png.bytes().unwrap();
            assert_eq!(
                std::fs::read(dir.join(format!("auto/{i}.png"))).unwrap(),
                bytes
            );
            let same = |e: &&crate::history::HistoryEntry| std::fs::read(&e.path).unwrap() == bytes;
            assert_eq!(store.entries().iter().filter(same).count(), 1);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
