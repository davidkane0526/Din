//! 写配置的途中强制结束进程，配置仍要能完整读出。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use din_ui_core::config::AppConfig;

const CHILD_PATH: &str = "DIN_TEST_CONFIG_PATH";
const KILLS: u32 = 100;

/// 两项设置总是一起改，读到不同步的值就说明内容是拼起来的。
fn config(n: u32) -> AppConfig {
    AppConfig {
        file_prefix: format!("P{n}"),
        ai_ocr_model: format!("M{n}-{}", "x".repeat(n as usize % 900)),
        ..Default::default()
    }
}

/// 只在被下面的测试当作子进程启动时才干活：不停地写配置，直到被强制结束。
#[test]
fn writer_process() {
    let Some(path) = std::env::var_os(CHILD_PATH).map(PathBuf::from) else {
        return;
    };
    let mut n = 0;
    loop {
        config(n).save_to(&path).unwrap();
        n += 1;
    }
}

fn assert_consistent(path: &Path, round: u32) {
    let loaded = AppConfig::load_from(path);
    let n: u32 = loaded
        .file_prefix
        .strip_prefix('P')
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("第 {round} 次：设置变回了默认值"));
    assert_eq!(loaded, config(n), "第 {round} 次：设置不完整");
}

#[test]
fn killed_while_saving_never_loses_the_settings() {
    let dir = std::env::temp_dir().join(format!("din_kill_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("config.toml");
    config(0).save_to(&path).unwrap();

    for round in 0..KILLS {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "writer_process"])
            .env(CHILD_PATH, &path)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // 错开时机，让结束落在写临时文件、备份、改名的不同时刻。
        std::thread::sleep(Duration::from_micros(15_000 + u64::from(round) * 370));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_consistent(&path, round);
    }
    let _ = std::fs::remove_dir_all(dir);
}
