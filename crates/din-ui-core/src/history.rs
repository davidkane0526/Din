use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use din_core::{insert_by_key, CapturedFrame, PhysicalPoint};

use crate::config::AppConfig;
use crate::safe_file::write_atomic;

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

/// 只读首尾就能知道 PNG 的宽高，以及文件有没有写完。
fn png_size(path: &Path) -> Option<(u32, u32)> {
    const TAIL: &[u8] = b"IEND\xAE\x42\x60\x82";
    let mut file = fs::File::open(path).ok()?;
    let mut head = [0u8; 24];
    file.read_exact(&mut head).ok()?;
    let mut tail = [0u8; 8];
    file.seek(SeekFrom::End(-(TAIL.len() as i64))).ok()?;
    file.read_exact(&mut tail).ok()?;
    let side = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
    (head.starts_with(b"\x89PNG\r\n\x1a\n") && tail == TAIL).then(|| (side(16), side(20)))
}

/// 索引的最后一行，用来看出索引有没有写完；更早的版本读到这一行会跳过。
const INDEX_END: &str = "end";

/// 从文件夹里找回来的截图。它们不算进保留张数，也不会被自动清理，只能由用户删除。
pub const RECOVERED: &str = "找回";

/// 索引是否完整。更早的版本没有结束标记，只要每一行都完整就算数：
/// 升级时去扫文件夹，会冒出一批早已不在列表里的旧图。
fn is_complete(index: &str) -> bool {
    index.lines().any(|line| line == INDEX_END)
        || (index.ends_with('\n') && index.lines().all(|line| parse_line(line).is_some()))
}

/// 一行索引，图片路径原样返回。
fn parse_line(line: &str) -> Option<HistoryEntry> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 6 {
        return None;
    }
    Some(HistoryEntry {
        id: parts[0].parse().ok()?,
        timestamp: parts[1].parse().ok()?,
        width: parts[2].parse().ok()?,
        height: parts[3].parse().ok()?,
        kind: parts[4].to_string(),
        path: PathBuf::from(parts[5]),
    })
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
        let content = fs::read_to_string(self.index_path()).unwrap_or_default();
        let mut any_remapped = false;
        for mut entry in content.lines().filter_map(parse_line) {
            if !entry.path.is_file() {
                // 数据目录搬过，图片在现在的文件夹里。
                let Some(name) = entry.path.file_name() else {
                    continue;
                };
                entry.path = self.root.join(name);
                if !entry.path.is_file() {
                    continue;
                }
                any_remapped = true;
            }
            self.entries.push(entry);
        }
        // 索引丢了或写坏了，图片还在：从文件夹里找回来。
        let recovered = !is_complete(&content) && self.recover_from_folder();
        if any_remapped || recovered {
            self.save_index();
        }
    }

    /// 把文件夹里没登记的截图补进列表，返回是否找到。
    fn recover_from_folder(&mut self) -> bool {
        let known = self.entries.len();
        for file in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let path = file.path();
            let name = file.file_name();
            let id = name
                .to_str()
                .and_then(|n| n.strip_prefix("shot_")?.strip_suffix(".png")?.parse().ok());
            let Some(id) = id.filter(|id| self.entries.iter().all(|e| e.id != *id)) else {
                continue;
            };
            // 写到一半的图片打不开，不放进列表。
            if let Some((width, height)) = png_size(&path) {
                let entry = HistoryEntry {
                    id,
                    timestamp: id / 1000,
                    width,
                    height,
                    kind: RECOVERED.into(),
                    path,
                };
                insert_by_key(&mut self.entries, entry, |e| std::cmp::Reverse(e.id));
            }
        }
        self.entries.len() > known
    }

    fn save_index(&self) {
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
        out.push_str(INDEX_END);
        out.push('\n');
        let _ = write_atomic(&self.index_path(), out.as_bytes());
    }

    /// 归档一条新的截图记录并按 `limit` 裁剪过期记录（找回的不算）。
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
        let mut kept = 0;
        self.entries.retain(|e| {
            if e.kind == RECOVERED {
                return true;
            }
            kept += 1;
            if kept > max_keep {
                let _ = fs::remove_file(&e.path);
            }
            kept <= max_keep
        });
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

    #[test]
    fn lost_or_broken_index_is_rebuilt_from_the_images() {
        let dir = std::env::temp_dir().join(format!("din_hist_rebuild_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = HistoryStore::open(dir.clone());
        let bounds = PhysicalRect::new(0, 0, 8, 6);
        let frame = CapturedFrame::new(bounds, vec![9; 8 * 6 * 4]).unwrap();
        for _ in 0..7 {
            store.record_frame(&frame, "复制", 50).unwrap();
        }
        let ids = |s: &HistoryStore| s.entries().iter().map(|e| e.id).collect::<Vec<_>>();
        let before = ids(&store);
        // 写到一半的图片和别的文件都不算。
        let half = fs::read(&store.entries()[0].path).unwrap();
        fs::write(dir.join("shot_1.png"), &half[..half.len() / 2]).unwrap();
        fs::write(dir.join("notes.png"), &half).unwrap();

        let index = dir.join("index.tsv");
        let good = fs::read_to_string(&index).unwrap();
        fs::remove_file(&index).unwrap();
        let rebuilt = HistoryStore::open(dir.clone());
        assert_eq!(ids(&rebuilt), before);
        let first = &rebuilt.entries()[0];
        assert_eq!(
            (first.width, first.height, first.kind.as_str()),
            (8, 6, RECOVERED)
        );

        // 清空、截断一半、变成全零。
        for broken in ["", &good[..good.len() / 2], &"\0".repeat(good.len())] {
            fs::write(&index, broken).unwrap();
            assert_eq!(ids(&HistoryStore::open(dir.clone())), before);
        }
        // 重建后的索引已经写回，来源还在的记录保持原样。
        assert!(fs::read_to_string(&index).unwrap().ends_with("end\n"));

        // 正常删除、清空后不会又冒出来。
        let mut store = HistoryStore::open(dir.clone());
        store.delete(before[0]);
        assert_eq!(ids(&HistoryStore::open(dir.clone())), before[1..]);
        store.clear();
        assert!(HistoryStore::open(dir.clone()).entries().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    /// v0.6.35 及更早版本写的索引没有结束标记。
    fn as_old_index(dir: &Path) -> String {
        let index = fs::read_to_string(dir.join("index.tsv")).unwrap();
        let old = index.replace("end\n", "");
        fs::write(dir.join("index.tsv"), &old).unwrap();
        old
    }

    #[test]
    fn upgrading_keeps_unlisted_and_recovered_images() {
        let dir = std::env::temp_dir().join(format!("din_hist_upgrade_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let bounds = PhysicalRect::new(0, 0, 8, 6);
        let frame = CapturedFrame::new(bounds, vec![9; 8 * 6 * 4]).unwrap();
        let mut store = HistoryStore::open(dir.clone());
        for _ in 0..5 {
            store.record_frame(&frame, "复制", 5).unwrap();
        }
        // 很久以前就不在列表里的图片。
        let stray: Vec<PathBuf> = (1..=8).map(|i| dir.join(format!("shot_{i}.png"))).collect();
        for path in &stray {
            fs::copy(&store.entries()[0].path, path).unwrap();
        }
        let on_disk = || stray.iter().filter(|p| p.is_file()).count();

        // 旧索引是完整的：列表不变，再截图也不碰列表外的图片。
        let old = as_old_index(&dir);
        let mut store = HistoryStore::open(dir.clone());
        assert_eq!(store.entries().len(), 5);
        store.record_frame(&frame, "复制", 5).unwrap();
        assert_eq!((store.entries().len(), on_disk()), (5, 8));

        // 旧索引少了一截：图片全部找回，之后再截图也不会自动删掉它们。
        fs::write(dir.join("index.tsv"), &old[..old.len() - 9]).unwrap();
        let mut store = HistoryStore::open(dir.clone());
        let recovered =
            |s: &HistoryStore| s.entries().iter().filter(|e| e.kind == RECOVERED).count();
        let found = recovered(&store);
        assert!(found >= 8, "{found}");
        for _ in 0..9 {
            store.record_frame(&frame, "复制", 5).unwrap();
        }
        assert_eq!((recovered(&store), on_disk()), (found, 8));
        assert_eq!(store.entries().len(), found + 5);

        // 用户自己清空时一并删掉。
        store.clear();
        assert_eq!(on_disk(), 0);
        let _ = fs::remove_dir_all(dir);
    }
}
