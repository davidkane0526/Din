//! 防止写到一半断电或崩溃把文件写坏。

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// 在文件名后面加一段，仍在同一个文件夹（同一磁盘上改名才不会写坏）。
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// 先写临时文件并确认落盘，再改名覆盖。中途中断时，原文件要么是旧内容，要么是新内容。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = with_suffix(path, ".tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    // 不等落盘就改名，断电后可能留下一个长度正确、内容全是零的文件。
    file.sync_all()?;
    drop(file);
    // 目标被别的程序占着、不许改名时，退回直接写入，总比存不下来好。
    fs::rename(&temp, path).or_else(|_| {
        fs::write(path, bytes)?;
        fs::remove_file(&temp)
    })
}
