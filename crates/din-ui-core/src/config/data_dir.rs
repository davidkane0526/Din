//! 数据目录的位置与迁移。

use super::AppConfig;
use crate::host::host;
use crate::safe_file::with_suffix;
use din_core::{tr, trf};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

pub static ACTIVE_DATA_DIR: OnceLock<RwLock<PathBuf>> = OnceLock::new();

/// 切换配置与数据目录的结果。
#[derive(Debug, Clone)]
pub enum DataDirSwitchOutcome {
    Unchanged,
    Migrated(AppConfig),
    SwitchedExisting(AppConfig),
}

pub fn normalize_dir_key(path: &Path) -> String {
    let s = path.to_string_lossy().trim().replace('/', "\\");
    s.trim_end_matches('\\').to_ascii_lowercase()
}

pub fn resolve_initial_data_dir() -> PathBuf {
    if let Some(custom) = host().custom_data_dir() {
        if !custom.as_os_str().is_empty() {
            return custom;
        }
    }
    AppConfig::default_app_data_dir()
}

/// 将 `old_dir` 下的 `config.toml`、`history/`、`pins/` 与 `error.log` 迁移到 `new_dir`。
///
/// 返回 `Ok(true)` 表示目标目录已存在 `config.toml`（直接切换而不覆盖原有备份）；
/// 返回 `Ok(false)` 表示已完成迁移并清理旧目录文件。
pub fn migrate_data_dir_files(old_dir: &Path, new_dir: &Path) -> std::io::Result<bool> {
    fs::create_dir_all(new_dir)?;
    // 校验目标目录可写权限后再执行迁移，避免切换后无法保存配置与历史截图
    let probe = new_dir.join(".din_write_probe");
    fs::write(&probe, b"ok")?;
    let _ = fs::remove_file(&probe);

    if new_dir.join("config.toml").is_file() {
        return Ok(true);
    }

    let old_cfg = old_dir.join("config.toml");
    if old_cfg.is_file() {
        fs::copy(&old_cfg, new_dir.join("config.toml"))?;
    }

    let old_log = old_dir.join("error.log");
    if old_log.is_file() {
        let _ = fs::copy(&old_log, new_dir.join("error.log"));
    }

    let old_hist = old_dir.join("history");
    let new_hist = new_dir.join("history");
    if old_hist.is_dir() {
        fs::create_dir_all(&new_hist)?;
        for entry in fs::read_dir(&old_hist)? {
            let entry = entry?;
            let src = entry.path();
            if src.is_file() {
                let file_name = entry.file_name();
                if file_name == "index.tsv" {
                    continue;
                }
                fs::copy(&src, new_hist.join(&file_name))?;
            }
        }
        let old_index = old_hist.join("index.tsv");
        if old_index.is_file() {
            if let Ok(content) = fs::read_to_string(&old_index) {
                let mut rewritten = String::new();
                for line in content.lines() {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 6 {
                        let fname = Path::new(parts[5])
                            .file_name()
                            .map(|n| new_hist.join(n))
                            .unwrap_or_else(|| PathBuf::from(parts[5]));
                        rewritten.push_str(&format!(
                            "{}\t{}\t{}\t{}\t{}\t{}\n",
                            parts[0],
                            parts[1],
                            parts[2],
                            parts[3],
                            parts[4],
                            fname.display()
                        ));
                    }
                }
                fs::write(new_hist.join("index.tsv"), rewritten)?;
            }
        }
        let _ = fs::remove_dir_all(&old_hist);
    }

    let old_pins = old_dir.join("pins");
    if old_pins.is_dir() {
        let new_pins = new_dir.join("pins");
        fs::create_dir_all(&new_pins)?;
        for entry in fs::read_dir(&old_pins)?.flatten() {
            if entry.path().is_file() {
                fs::copy(entry.path(), new_pins.join(entry.file_name()))?;
            }
        }
        let _ = fs::remove_dir_all(&old_pins);
    }

    let _ = fs::remove_file(&old_cfg);
    // 备份里也有 AI Key，不能留在旧目录。
    for suffix in [".bak", ".bad", ".tmp"] {
        let _ = fs::remove_file(with_suffix(&old_cfg, suffix));
    }
    let _ = fs::remove_file(&old_log);
    let _ = fs::remove_dir(old_dir);

    Ok(false)
}

pub fn default_save_dir() -> PathBuf {
    crate::dirs::pictures().map_or_else(|| PathBuf::from("DinCaptures"), |dir| dir.join("Din"))
}

impl AppConfig {
    /// 获取默认配置与数据根目录（Windows 上是 `%APPDATA%\Din`）。
    pub fn default_app_data_dir() -> PathBuf {
        crate::dirs::data_root().map_or_else(|| PathBuf::from("DinData"), |root| root.join("Din"))
    }

    /// 获取当前生效的配置与数据根目录（默认 `%APPDATA%\Din`，可通过设置迁移至自定义路径）。
    pub fn app_data_dir() -> PathBuf {
        let lock = ACTIVE_DATA_DIR.get_or_init(|| RwLock::new(resolve_initial_data_dir()));
        lock.read()
            .map(|p| p.clone())
            .unwrap_or_else(|_| Self::default_app_data_dir())
    }

    /// 判断当前是否正在使用自定义配置与数据目录。
    pub fn is_custom_data_dir() -> bool {
        normalize_dir_key(&Self::app_data_dir()) != normalize_dir_key(&Self::default_app_data_dir())
    }

    pub fn config_path() -> PathBuf {
        Self::app_data_dir().join("config.toml")
    }

    /// 切换配置与数据根目录（传入 `None` 表示恢复默认的 `%APPDATA%\Din`）。
    ///
    /// - 若目标目录尚无 `config.toml`，会自动迁移当前 `config.toml`、`history/` 与 `error.log` 并清理旧目录残留；
    /// - 若目标目录已存在 `config.toml`，则直接切换并加载目标目录配置，避免覆盖已有备份。
    pub fn change_data_dir(
        current: &Self,
        target: Option<&Path>,
    ) -> Result<DataDirSwitchOutcome, String> {
        let old_dir = Self::app_data_dir();
        let new_dir = match target {
            Some(p) => {
                let s = p.to_string_lossy().trim().to_string();
                if s.is_empty() {
                    return Err(tr!(
                        "目标目录路径不能为空",
                        "The target folder path can't be empty"
                    )
                    .into());
                }
                PathBuf::from(s)
            }
            None => Self::default_app_data_dir(),
        };

        if normalize_dir_key(&old_dir) == normalize_dir_key(&new_dir) {
            return Ok(DataDirSwitchOutcome::Unchanged);
        }

        // 刚截的图可能还在往旧目录写，等写完再搬。
        crate::archive::wait_idle();
        // 切换前确保当前内存配置至少已落盘（若目标目录尚无配置则随迁移一起带过去）
        let _ = current.save_to(&old_dir.join("config.toml"));

        let used_existing = migrate_data_dir_files(&old_dir, &new_dir)
            .map_err(|e| trf!("迁移目录失败：{e}", "Couldn't move the folder: {e}"))?;

        let custom_reg =
            if normalize_dir_key(&new_dir) == normalize_dir_key(&Self::default_app_data_dir()) {
                None
            } else {
                Some(new_dir.as_path())
            };
        host().set_custom_data_dir(custom_reg).map_err(|e| {
            trf!(
                "保存数据目录路径失败：{e}",
                "Couldn't save the data folder path: {e}"
            )
        })?;

        let lock = ACTIVE_DATA_DIR.get_or_init(|| RwLock::new(new_dir.clone()));
        if let Ok(mut guard) = lock.write() {
            *guard = new_dir.clone();
        }

        if used_existing {
            let loaded = match fs::read_to_string(new_dir.join("config.toml")) {
                Ok(content) => Self::from_toml_str_with_language(&content, &current.language),
                Err(_) => Self::default(),
            };
            Ok(DataDirSwitchOutcome::SwitchedExisting(loaded))
        } else {
            if !new_dir.join("config.toml").is_file() {
                current.save_to(&new_dir.join("config.toml")).map_err(|e| {
                    trf!(
                        "写入新配置文件失败：{e}",
                        "Couldn't write the new config file: {e}"
                    )
                })?;
            }
            Ok(DataDirSwitchOutcome::Migrated(Self::load_from(
                &new_dir.join("config.toml"),
            )))
        }
    }
}
