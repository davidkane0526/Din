//! 识别与翻译插件：数据目录的 `plugins` 里每个文件夹一个，内含 `plugin.toml` 和要运行的程序。
//!
//! 这里只读清单，不运行任何东西；怎么调用见 `din-ocr` 的 `plugin` 模块和 `docs/plugins.md`。

use std::path::{Path, PathBuf};

use crate::is_english;

/// 设置里选中的插件记作 `plugin:文件夹名`。
pub const PLUGIN_PREFIX: &str = "plugin:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    Ocr,
    Translate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub kind: PluginKind,
    /// 设置里存的值，带前缀。
    pub key: String,
    name: String,
    name_en: String,
    pub dir: PathBuf,
    /// 插件文件夹里的程序，或者系统里能直接运行的命令。
    pub run: String,
    pub args: Vec<String>,
    pub timeout_secs: u64,
}

impl Plugin {
    pub fn name(&self) -> &str {
        match is_english() && !self.name_en.is_empty() {
            true => &self.name_en,
            false => &self.name,
        }
    }

    fn read(dir: &Path) -> Option<Self> {
        let id = dir.file_name()?.to_str()?;
        let text = std::fs::read_to_string(dir.join("plugin.toml")).ok()?;
        Self::parse(&text, id, dir)
    }

    fn parse(text: &str, id: &str, dir: &Path) -> Option<Self> {
        let value = |key: &str| {
            text.trim_start_matches('\u{feff}').lines().find_map(|l| {
                let (k, v) = l.split_once('=')?;
                (k.trim() == key).then_some(v.trim())
            })
        };
        let word = |key| value(key).and_then(|v| strings(v).into_iter().next());
        Some(Self {
            kind: match word("kind")?.as_str() {
                "ocr" => PluginKind::Ocr,
                "translate" => PluginKind::Translate,
                _ => return None,
            },
            key: format!("{PLUGIN_PREFIX}{id}"),
            name: word("name").unwrap_or_else(|| id.into()),
            name_en: word("name_en").unwrap_or_default(),
            dir: dir.into(),
            run: word("run").filter(|r| !r.trim().is_empty())?,
            args: value("args").map(strings).unwrap_or_default(),
            timeout_secs: value("timeout")
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
                .unwrap_or(60)
                .clamp(1, 600),
        })
    }
}

/// 取出一行里的全部字符串：双引号里 `\` 是转义，单引号里原样照抄。
fn strings(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars();
    while let Some(quote) = chars.next() {
        if quote == '#' {
            break;
        }
        if quote != '"' && quote != '\'' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next().filter(|&c| c != quote) {
            match c {
                '\\' if quote == '"' => s.extend(chars.next()),
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

/// 找出文件夹里的全部插件，按文件夹名排；清单不完整的跳过。
pub fn find_plugins(root: &Path) -> Vec<Plugin> {
    let entries = std::fs::read_dir(root).into_iter().flatten().flatten();
    let mut all: Vec<Plugin> = entries.filter_map(|e| Plugin::read(&e.path())).collect();
    all.sort_by(|a, b| a.key.cmp(&b.key));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_is_read_and_broken_ones_are_skipped() {
        let text = "\u{feff}# 说明\nname = \"识字\" # 名字\nkind = \"ocr\"\n\
                    run = 'C:\\Tools\\a b.exe'\nargs = [\"{image}\", \"C:\\\\x\", '-l'] # \"不算\"\ntimeout = 5 # 秒\n";
        let p = Plugin::parse(text, "demo", Path::new("demo")).unwrap();
        assert_eq!((p.kind, p.key.as_str()), (PluginKind::Ocr, "plugin:demo"));
        assert_eq!(p.name(), "识字");
        assert_eq!(p.run, r"C:\Tools\a b.exe");
        assert_eq!(p.args, ["{image}", r"C:\x", "-l"]);
        assert_eq!(p.timeout_secs, 5);
        for bad in ["", "kind = \"ocr\"", "kind = \"other\"\nrun = \"a\""] {
            assert!(Plugin::parse(bad, "demo", Path::new("demo")).is_none());
        }
    }
}
