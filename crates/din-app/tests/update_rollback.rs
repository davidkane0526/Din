//! 用真实的更新脚本和真实的 `din.exe` 走一遍更新：成功、新版打不开、校验值不对。
#![cfg(windows)]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use din_ui_core::config::AppConfig;
use din_ui_core::update_script::{pending_path, UpdatePlan};

const NO_WINDOW: u32 = 0x0800_0000;

fn powershell(args: &[&str]) -> Command {
    let mut command = Command::new("powershell.exe");
    command.args(["-NoProfile", "-ExecutionPolicy", "Bypass"]);
    command.args(args).creation_flags(NO_WINDOW);
    command
}

fn output(command: &str) -> String {
    let out = powershell(&["-Command", command]).output().unwrap();
    assert!(
        out.status.success(),
        "{command}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// 一次更新用的文件夹，测试结束时收掉里面还在运行的程序。
struct Update {
    dir: PathBuf,
    exe: PathBuf,
    staged: PathBuf,
}

impl Update {
    fn new(name: &str) -> Self {
        // 路径里带单引号和空格，脚本里的引号要转义正确。
        let dir = std::env::temp_dir().join(format!("din's update {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // CI 的临时目录是 8.3 短路径，而系统报告的进程路径是完整的。
        let dir = std::fs::canonicalize(dir).unwrap();
        let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));
        let update = Self {
            exe: dir.join("din.exe"),
            staged: dir.join("din.new.exe"),
            dir,
        };
        update.compile("old", "", &update.exe);
        update
    }

    /// 编译一个小程序：启动时记下自己的名字和参数，再执行 `behaviour`。
    fn compile(&self, name: &str, behaviour: &str, to: &Path) {
        let source = format!(
            r#"using System; using System.IO; class P {{ static void Main(string[] a) {{
                var dir = AppDomain.CurrentDomain.BaseDirectory;
                File.AppendAllText(Path.Combine(dir, "log.txt"), "{name} " + string.Join(" ", a) + "\n");
                {behaviour} }} }}"#
        );
        let file = self.dir.join(format!("{name}.cs"));
        std::fs::write(&file, source).unwrap();
        let quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
        output(&format!(
            "Add-Type -TypeDefinition ([IO.File]::ReadAllText('{}')) -OutputAssembly '{}' -OutputType ConsoleApplication",
            quote(&file),
            quote(to)
        ));
    }

    /// 像 Din 那样写出脚本并运行到结束，返回用时。
    fn run(&self, tag: &str, sha256: Option<&str>) -> Duration {
        let quoted = self.staged.to_string_lossy().replace('\'', "''");
        let actual = output(&format!(
            "[BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes('{quoted}'))).Replace('-', '')"
        ));
        // 旧进程还要过一秒才退出，脚本必须等它。
        let mut parent = Command::new("ping")
            .args(["-n", "2", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let old = self.dir.join("din.old.exe");
        let script = UpdatePlan {
            exe: &self.exe,
            staged: &self.staged,
            old: &old,
            sha256: sha256.unwrap_or(&actual.to_ascii_lowercase()),
            tag,
            parent_pid: parent.id(),
        }
        .script();
        let file = self.dir.join("din.update.ps1");
        std::fs::write(&file, format!("\u{feff}{script}")).unwrap();

        let started = Instant::now();
        let waiter = std::thread::spawn(move || parent.wait());
        let out = powershell(&["-File", &file.to_string_lossy()])
            .env("APPDATA", self.dir.join("appdata"))
            .output()
            .unwrap();
        let took = started.elapsed();
        waiter.join().unwrap().unwrap();
        println!(
            "{tag}: {took:?} {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );

        // 不管成败，中间文件都要收拾干净。
        for left in [&self.staged, &old, &file, &pending_path(&self.exe)] {
            assert!(!left.exists(), "残留 {}", left.display());
        }
        // 最后启动的程序可能还没来得及写日志。
        std::thread::sleep(Duration::from_secs(1));
        took
    }

    fn log(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default();
        text.lines().map(|l| l.trim().to_string()).collect()
    }

    fn running(&self) -> usize {
        self.each_running("").parse().unwrap()
    }

    fn each_running(&self, then: &str) -> String {
        let exe = self.exe.to_string_lossy().replace('\'', "''");
        output(&format!(
            "$p = @(Get-Process -Name din -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{exe}' }}); {then}; $p.Count"
        ))
    }
}

impl Drop for Update {
    fn drop(&mut self) {
        self.each_running("$p | Stop-Process -Force");
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn working_version_replaces_the_old_one_and_keeps_settings() {
    let update = Update::new("ok");
    let din = Path::new(env!("CARGO_BIN_EXE_din"));
    std::fs::copy(din, &update.staged).unwrap();
    let config = update.dir.join("appdata/Din/config.toml");
    let settings = AppConfig {
        file_prefix: "Keep".into(),
        auto_check_update: false,
        ..Default::default()
    };
    settings.save_to(&config).unwrap();

    let took = update.run("v0.7.0", None);
    // 真的 Din 报到后脚本立即收尾，不用等满时限。
    assert!(took < Duration::from_secs(20), "{took:?}");
    assert_eq!(
        std::fs::read(&update.exe).unwrap(),
        std::fs::read(din).unwrap()
    );
    assert_eq!(update.running(), 1);
    assert_eq!(update.log(), [""; 0]);
    assert_eq!(AppConfig::load_from(&config), settings);
}

#[test]
fn version_that_exits_at_once_is_rolled_back() {
    let update = Update::new("crash");
    let old = std::fs::read(&update.exe).unwrap();
    update.compile("new", "Environment.Exit(3);", &update.staged);
    let took = update.run("v0.7.0", None);
    assert!(took < Duration::from_secs(30), "{took:?}");
    assert_eq!(std::fs::read(&update.exe).unwrap(), old);
    assert_eq!(update.log(), ["new --after-update", "old --update-failed"]);
}

#[test]
fn version_stuck_before_starting_is_rolled_back() {
    let update = Update::new("stuck");
    let old = std::fs::read(&update.exe).unwrap();
    let sleep = "System.Threading.Thread.Sleep(90000);";
    update.compile("new", sleep, &update.staged);
    let took = update.run("v0.7.0", None);
    assert!(took < Duration::from_secs(30), "{took:?}");
    assert_eq!(std::fs::read(&update.exe).unwrap(), old);
    assert_eq!(update.running(), 0);
    assert_eq!(update.log(), ["new --after-update", "old --update-failed"]);
}

#[test]
fn version_too_old_to_report_is_kept_while_it_runs() {
    let update = Update::new("older");
    let sleep = "System.Threading.Thread.Sleep(90000);";
    update.compile("new", sleep, &update.staged);
    update.run("v0.6.34", None);
    assert_eq!(update.running(), 1);
    assert_eq!(update.log(), ["new --after-update"]);
}

#[test]
fn wrong_checksum_leaves_the_program_untouched() {
    let update = Update::new("checksum");
    let old = std::fs::read(&update.exe).unwrap();
    update.compile("new", "", &update.staged);
    update.run("v0.7.0", Some(&"0".repeat(64)));
    assert_eq!(std::fs::read(&update.exe).unwrap(), old);
    assert_eq!(update.log(), ["old --update-failed"]);
}
