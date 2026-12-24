//! 在常见安装目录与注册表里寻找本机 OCR 组件，并缓存结果。

use super::pairing::pick_best_ocr_pair;
use crate::cli::hide_console;
use crate::mmmojo_ocr::platform_mojo_dll_name;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 自动探测到的本机 OCR 组件路径结果。
#[derive(Debug, Clone, Default)]
pub struct DetectedLocalOcr {
    pub bridge_exe: Option<PathBuf>,
    pub ocr_exe_path: Option<PathBuf>,
    pub runtime_dir: Option<PathBuf>,
}

/// 扫描本机常见安装目录与注册表，自动发现并同代配对本地 OCR 组件、运行库目录及同目录桥接程序。
pub fn detect_local_ocr_paths() -> DetectedLocalOcr {
    let bridge_exe = detect_bridge_exe();
    let ocr_candidates = detect_ocr_candidates();
    let runtime_candidates = detect_runtime_candidates();
    let (ocr_exe_path, runtime_dir) = pick_best_ocr_pair(&ocr_candidates, &runtime_candidates);
    DetectedLocalOcr {
        bridge_exe,
        ocr_exe_path,
        runtime_dir,
    }
}

/// 自动探测结果缓存：微信升级后插件目录的版本号会变（如 7079 → 7080），
/// 设置里记下的旧路径会失效，所以识别时以缓存的最新探测结果兜底。
pub static DETECT_CACHE: OnceLock<Mutex<Option<(Instant, DetectedLocalOcr)>>> = OnceLock::new();

pub const DETECT_TTL: Duration = Duration::from_secs(10 * 60);

pub fn detect_cache() -> &'static Mutex<Option<(Instant, DetectedLocalOcr)>> {
    DETECT_CACHE.get_or_init(|| Mutex::new(None))
}

/// 只读缓存，不触发探测（可在界面线程调用）。
pub fn cached_detection() -> Option<DetectedLocalOcr> {
    detect_cache()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, d)| d.clone()))
}

/// 读取探测结果；缓存过期或 `force` 时重新扫描（会查注册表，只在后台线程调用）。
pub fn detect_cached(force: bool) -> DetectedLocalOcr {
    if !force {
        if let Ok(g) = detect_cache().lock() {
            if let Some((at, d)) = g.as_ref() {
                if at.elapsed() < DETECT_TTL {
                    return d.clone();
                }
            }
        }
    }
    let fresh = detect_local_ocr_paths();
    if let Ok(mut g) = detect_cache().lock() {
        *g = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

/// 程序启动时在后台探测一次本机 OCR 组件，第一次识别不用再等扫描，
/// 设置页的「当前引擎状态」也能立即显示正确结果。
pub fn prewarm_local_ocr_detection() {
    din_core::background(|| {
        let _ = detect_cached(false);
    });
}

pub fn detect_bridge_exe() -> Option<PathBuf> {
    let names = [
        "local-ocr-bridge.exe",
        "ocr-bridge.exe",
        "wechat-ocr-cli.exe",
        "wcocr.exe",
    ];
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            dirs.push(p.to_path_buf());
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("Din"));
    }
    for dir in dirs {
        for name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn detect_ocr_candidates() -> Vec<PathBuf> {
    let targets = ["WeChatOCR.exe", "wxocr.dll"];
    let mut candidates: Vec<PathBuf> = Vec::new();

    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base_str) = std::env::var(env_key) {
            let base = PathBuf::from(&base_str).join("Tencent");
            // 3.x 插件目录与 4.x xwechat/radium 插件目录
            collect_matching_files(
                &base
                    .join("WeChat")
                    .join("XPlugin")
                    .join("Plugins")
                    .join("WeChatOCR"),
                &targets,
                4,
                &mut candidates,
            );
            collect_matching_files(&base.join("xwechat"), &targets, 8, &mut candidates);
        }
    }

    for root in install_root_candidates() {
        collect_matching_files(&root, &targets, 5, &mut candidates);
    }

    candidates
}

pub fn detect_runtime_candidates() -> Vec<PathBuf> {
    let mojo_name = platform_mojo_dll_name();
    let mut matches: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !matches.contains(&p) {
            matches.push(p);
        }
    };
    for root in install_root_candidates() {
        if root.join(mojo_name).is_file() {
            push_unique(root.clone());
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path.join(mojo_name).is_file() {
                    push_unique(path);
                }
            }
        }
    }
    matches
}

pub fn install_root_candidates() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in [
        r"HKCU\Software\Tencent\WeChat",
        r"HKCU\Software\Tencent\Weixin",
        r"HKLM\Software\Tencent\WeChat",
        r"HKLM\Software\WOW6432Node\Tencent\WeChat",
        r"HKLM\Software\Tencent\Weixin",
        r"HKLM\Software\WOW6432Node\Tencent\Weixin",
    ] {
        if let Some(p) = query_reg_install_path(key, "InstallPath") {
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    for base in [
        r"C:\Program Files\Tencent\WeChat",
        r"C:\Program Files (x86)\Tencent\WeChat",
        r"C:\Program Files\Tencent\Weixin",
        r"D:\Program Files\Tencent\WeChat",
        r"D:\Program Files (x86)\Tencent\WeChat",
        r"D:\Program Files\Tencent\Weixin",
        r"D:\Tencent\WeChat",
        r"E:\Program Files\Tencent\WeChat",
        r"E:\Program Files (x86)\Tencent\WeChat",
        r"E:\Tencent\WeChat",
        r"F:\Program Files\Tencent\WeChat",
        r"F:\Tencent\WeChat",
    ] {
        let p = PathBuf::from(base);
        if p.is_dir() && !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

pub fn query_reg_install_path(key: &str, value: &str) -> Option<PathBuf> {
    let output = hide_console(Command::new("reg").args(["query", key, "/v", value]))
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let path_str = line[idx + "REG_SZ".len()..].trim();
            let p = PathBuf::from(path_str);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

pub fn collect_matching_files(dir: &Path, targets: &[&str], depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| targets.iter().any(|t| n.eq_ignore_ascii_case(t)))
            {
                out.push(path);
            }
        } else if path.is_dir() {
            collect_matching_files(&path, targets, depth - 1, out);
        }
    }
}
