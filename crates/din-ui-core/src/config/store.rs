//! 配置文件的保存与恢复。

use std::fs;
use std::io;
use std::path::Path;

use crate::safe_file::{with_suffix, write_atomic};

/// 写在文件最后一行，读到它就说明内容完整。
pub const END_MARK: &str = "# 配置结束\n";
/// 加入结束标记之前的版本，最后一行都是这一项。
const OLD_LAST_KEY: &str = "anno_text_group_watermark = ";

/// 内容是否完整。被截断、清空或变成全零的文件都没有结尾。
fn is_complete(text: &str) -> bool {
    // 最后一行没有换行，说明没写完，不算数。
    text.split_inclusive('\n')
        .any(|l| l == END_MARK || (l.starts_with(OLD_LAST_KEY) && l.ends_with('\n')))
}

fn key_line(text: &str) -> Option<&str> {
    text.lines().find(|l| l.starts_with("ai_ocr_api_key = "))
}

fn read_complete(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().filter(|t| is_complete(t))
}

/// 保存配置，并把上一份完整的内容留作备份。
pub fn save(path: &Path, text: &str) -> io::Result<()> {
    if let Some(old) = read_complete(path) {
        if old == text {
            return Ok(());
        }
        // 换掉或清除 AI Key 后，旧的不能还留在备份里。
        let same_key = key_line(&old) == key_line(text);
        let backup = if same_key { old.as_str() } else { text };
        if !same_key {
            let _ = fs::remove_file(with_suffix(path, ".bad"));
        }
        write_atomic(&with_suffix(path, ".bak"), backup.as_bytes())?;
    }
    write_atomic(path, text.as_bytes())
}

/// 读取配置。文件写坏时改用备份并写回去，坏的那份另存为 `.bad`。
pub fn load(path: &Path) -> Option<String> {
    let text = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&text).into_owned();
    if is_complete(&text) {
        return Some(text);
    }
    // 没有备份说明还没用这个版本保存过，可能是更早的版本或手写的，能读多少算多少。
    let Some(backup) = read_complete(&with_suffix(path, ".bak")) else {
        return Some(text);
    };
    let _ = fs::rename(path, with_suffix(path, ".bad"));
    let _ = write_atomic(path, backup.as_bytes());
    Some(backup)
}

#[cfg(test)]
mod tests {
    use super::super::AppConfig;
    use super::*;
    use std::path::PathBuf;

    /// 每个测试用自己的文件夹，返回其中的配置路径。
    fn config_in(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("din_store_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.toml")
    }

    fn config(prefix: &str, key: &str) -> AppConfig {
        AppConfig {
            file_prefix: prefix.into(),
            ai_ocr_api_key: key.into(),
            ..Default::default()
        }
    }

    fn files_with(path: &Path, needle: &str) -> usize {
        let dir = fs::read_dir(path.parent().unwrap()).unwrap();
        dir.filter(|e| {
            let text = fs::read(e.as_ref().unwrap().path()).unwrap();
            String::from_utf8_lossy(&text).contains(needle)
        })
        .count()
    }

    #[test]
    fn broken_file_is_restored_from_the_previous_copy() {
        let path = config_in("broken");
        config("First", "").save_to(&path).unwrap();
        config("Second", "").save_to(&path).unwrap();
        let good = fs::read(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path).file_prefix, "Second");

        let half = good[..good.len() / 2].to_vec();
        // 最后一项没写完也算坏；全零是断电后常见的样子。
        let nearly = good[..good.len() - 20].to_vec();
        for broken in [Vec::new(), half, nearly, vec![0; good.len()]] {
            fs::write(&path, &broken).unwrap();
            assert_eq!(AppConfig::load_from(&path).file_prefix, "First");
            // 已经写回，再读一次不用靠备份。
            assert!(is_complete(&fs::read_to_string(&path).unwrap()));
            assert_eq!(
                fs::read(with_suffix(&path, ".bad")).unwrap(),
                broken,
                "坏文件要留着"
            );
        }
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn older_or_handwritten_file_is_still_read() {
        let path = config_in("older");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "file_prefix = \"Mine\"\n").unwrap();
        assert_eq!(AppConfig::load_from(&path).file_prefix, "Mine");

        // 旧版写的文件没有结束标记，但有最后一项，不能当成写坏而换成更早的备份。
        config("Newer", "").save_to(&path).unwrap();
        config("Newest", "").save_to(&path).unwrap();
        let old_format = config("FromOldVersion", "").to_toml_string();
        fs::write(&path, old_format.replace(END_MARK, "")).unwrap();
        assert_eq!(AppConfig::load_from(&path).file_prefix, "FromOldVersion");
        // 用户删掉配置文件是想恢复默认，不从备份找回。
        fs::remove_file(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path), AppConfig::default());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn replaced_api_key_does_not_linger_in_the_backup() {
        let path = config_in("key");
        config("A", "sk-old").save_to(&path).unwrap();
        config("B", "sk-old").save_to(&path).unwrap();
        assert_eq!(files_with(&path, "sk-old"), 2);
        config("C", "").save_to(&path).unwrap();
        assert_eq!(files_with(&path, "sk-old"), 0);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
