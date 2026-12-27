//! 用真实的 `din.exe` 核对：资源管理器重启后，托盘图标会自己回来。
//!
//! 会结束并重启资源管理器，关掉开着的文件夹窗口，所以只在 CI 上运行，本机直接跳过。
#![cfg(windows)]

use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use din_ui_core::config::AppConfig;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

const NO_WINDOW: u32 = 0x0800_0000;

/// 测试结束时收掉启动的程序和临时文件夹。
struct Din {
    child: Child,
    dir: PathBuf,
}

impl Drop for Din {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait_for<T>(what: &str, seconds: u64, mut probe: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = probe() {
            println!("{what}: {:?}", started.elapsed());
            return found;
        }
        assert!(
            started.elapsed() < Duration::from_secs(seconds),
            "等不到：{what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn icon_shown(hwnd: HWND) -> bool {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconGetRect(&id) }.is_ok()
}

/// 任务栏所属的进程；任务栏不在时返回 `None`。
fn taskbar_pid() -> Option<u32> {
    let mut pid = 0;
    unsafe {
        let hwnd = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    (pid != 0).then_some(pid)
}

#[test]
fn icon_returns_after_explorer_restarts() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        println!("只在 CI 上运行，跳过");
        return;
    }
    let dir = std::env::temp_dir().join(format!("din-tray-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = AppConfig {
        auto_check_update: false,
        ..Default::default()
    };
    settings.save_to(&dir.join("Din/config.toml")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_din"))
        .env("APPDATA", &dir)
        .spawn()
        .unwrap();
    let din = Din { child, dir };

    let hwnd = wait_for("Din 的窗口", 30, || unsafe {
        FindWindowW(w!("Din.ControllerWindow"), None).ok()
    });
    wait_for("启动后的图标", 30, || icon_shown(hwnd).then_some(()));

    let old = taskbar_pid().expect("没有任务栏");
    let killed = Command::new("taskkill")
        .args(["/F", "/PID", &old.to_string()])
        .creation_flags(NO_WINDOW)
        .status()
        .unwrap();
    assert!(killed.success());
    wait_for("图标消失", 10, || (!icon_shown(hwnd)).then_some(()));

    // 系统通常会自己重启资源管理器，没有的话手动启动。
    let started = Instant::now();
    let mut launched = false;
    wait_for("新的任务栏", 60, || {
        if !launched && started.elapsed() > Duration::from_secs(10) {
            launched = true;
            let _ = Command::new("explorer.exe").spawn();
        }
        taskbar_pid().filter(|pid| *pid != old)
    });
    wait_for("图标回来", 60, || icon_shown(hwnd).then_some(()));
    drop(din);
}
