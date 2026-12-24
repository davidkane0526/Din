use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use din_core::{CapturedFrame, PhysicalPoint};

use crate::config::AppConfig;

/// 单条截图历史记录元数据。
#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub id: u64,
    pub timestamp: u64,
    pub width: u32,
    pub height: u32,
    pub kind: String,
    pub path: PathBuf,
}

/// 后台归档和历史窗口各开各的仓库，改索引时必须先拿到它，再读最新内容、改、写回。
static INDEX: Mutex<()> = Mutex::new(());

fn lock_index() -> MutexGuard<'static, ()> {
    INDEX.lock().unwrap_or_else(|e| e.into_inner())
}

/// 本地轻量截图历史仓库：图片以 PNG 落盘，元数据以 TSV 索引维护并自动按上限清理旧文件。
pub struct HistoryStore {
    root: PathBuf,
    entries: Vec<HistoryEntry>,
}

impl HistoryStore {
    pub fn default_dir() -> PathBuf {
        AppConfig::app_data_dir().join("history")
    }

    pub fn open_default() -> Self {
        Self::open(Self::default_dir())
    }

    pub fn open(root: PathBuf) -> Self {
        let mut store = Self {
            root,
            entries: Vec::new(),
        };
        store.reload();
        store
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("index.tsv")
    }

    pub fn reload(&mut self) {
        let _index = lock_index();
        self.read_index();
    }

    fn read_index(&mut self) {
        self.entries.clear();
        let Ok(content) = fs::read_to_string(self.index_path()) else {
            return;
        };
        let mut any_remapped = false;
        for line in content.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 6 {
                continue;
            }
            let (Ok(id), Ok(ts), Ok(w), Ok(h)) = (
                parts[0].parse::<u64>(),
                parts[1].parse::<u64>(),
                parts[2].parse::<u32>(),
                parts[3].parse::<u32>(),
            ) else {
                continue;
            };
            let raw_path = PathBuf::from(parts[5]);
            let path = if raw_path.is_file() {
                raw_path
            } else if let Some(name) = raw_path.file_name() {
                let relocated = self.root.join(name);
                if relocated.is_file() {
                    any_remapped = true;
                }
                relocated
            } else {
                raw_path
            };
            if path.is_file() {
                self.entries.push(HistoryEntry {
                    id,
                    timestamp: ts,
                    width: w,
                    height: h,
                    kind: parts[4].to_string(),
                    path,
                });
            }
        }
        if any_remapped {
            self.save_index();
        }
    }

    fn save_index(&self) {
        let _ = fs::create_dir_all(&self.root);
        let mut out = String::new();
        for e in &self.entries {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                e.id,
                e.timestamp,
                e.width,
                e.height,
                e.kind,
                e.path.display()
            ));
        }
        let _ = fs::write(self.index_path(), out);
    }

    /// 归档一条新的截图记录并按 `limit` 裁剪过期记录。
    pub fn record_frame(
        &mut self,
        frame: &CapturedFrame,
        kind: &str,
        limit: usize,
    ) -> std::io::Result<HistoryEntry> {
        let png = frame
            .encode_png()
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        self.record_png(&png, (frame.width(), frame.height()), kind, limit)
    }

    /// 归档一张已经压缩好的截图。
    pub fn record_png(
        &mut self,
        png: &[u8],
        (width, height): (u32, u32),
        kind: &str,
        limit: usize,
    ) -> std::io::Result<HistoryEntry> {
        fs::create_dir_all(&self.root)?;
        let _index = lock_index();
        self.read_index();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        // 同一毫秒内的两张也要各有各的文件。
        let last = self.entries.first().map_or(0, |e| e.id);
        let id = (now.as_millis() as u64).max(last.saturating_add(1));
        let ts = now.as_secs();
        let path = self.root.join(format!("shot_{id}.png"));
        fs::write(&path, png)?;

        let entry = HistoryEntry {
            id,
            timestamp: ts,
            width,
            height,
            kind: kind.to_string(),
            path,
        };
        self.entries.insert(0, entry.clone());

        let max_keep = limit.max(5);
        while self.entries.len() > max_keep {
            if let Some(old) = self.entries.pop() {
                let _ = fs::remove_file(old.path);
            }
        }
        self.save_index();
        Ok(entry)
    }

    pub fn delete(&mut self, id: u64) {
        let _index = lock_index();
        self.read_index();
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            let removed = self.entries.remove(pos);
            let _ = fs::remove_file(removed.path);
            self.save_index();
        }
    }

    pub fn clear(&mut self) {
        let _index = lock_index();
        self.read_index();
        for e in self.entries.drain(..) {
            let _ = fs::remove_file(e.path);
        }
        self.save_index();
    }

    /// 从历史 PNG 解码还原为 BGRA `CapturedFrame`（用于一键重新贴图/复制）。
    pub fn load_frame(path: &Path) -> Option<CapturedFrame> {
        let bytes = fs::read(path).ok()?;
        CapturedFrame::decode_png(PhysicalPoint::new(0, 0), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::PhysicalRect;

    #[test]
    fn history_record_trim_and_reload_frame() {
        let dir = std::env::temp_dir().join(format!(
            "din_hist_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut store = HistoryStore::open(dir.clone());
        let frame = CapturedFrame::new(
            PhysicalRect::new(0, 0, 8, 6),
            [0x44, 0x88, 0xCC, 0xFF].repeat(48),
        )
        .unwrap();

        let entry = store.record_frame(&frame, "复制", 5).unwrap();
        assert_eq!(store.entries().len(), 1);
        let decoded = HistoryStore::load_frame(&entry.path).unwrap();
        assert_eq!(decoded.width(), 8);
        assert_eq!(decoded.height(), 6);
        assert_eq!(&decoded.bgra[..4], &[0x44, 0x88, 0xCC, 0xFF]);

        store.clear();
        assert!(store.entries().is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
