//! 查找并校验本机 OCR 组件，得出启动参数。

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeOcrProtocol {
    V3Exe,
    V4Dll,
}

#[derive(Debug, Clone)]
pub struct NativeLaunchSpec {
    pub protocol: NativeOcrProtocol,
    pub mojo_dll: PathBuf,
    pub host_exe: PathBuf,
    pub runtime_dir: PathBuf,
    pub component_path: PathBuf,
    pub switches: Vec<(String, PathBuf)>,
}

/// 校验本地 OCR 组件与运行库目录是否满足内置直连条件，并解析启动参数。
pub fn resolve_native_launch(ocr_path: &Path, runtime_dir: &Path) -> Option<NativeLaunchSpec> {
    if !ocr_path.is_file() || !runtime_dir.is_dir() {
        return None;
    }

    let effective_runtime = resolve_effective_runtime_dir(runtime_dir)?;
    let mojo_dll = effective_runtime.join(platform_mojo_dll_name());
    if !mojo_dll.is_file() {
        return None;
    }

    let clean_ocr = clean_windows_path(ocr_path);
    let clean_runtime = clean_windows_path(&effective_runtime);
    let ext = clean_ocr
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())?;

    if ext == "dll" {
        let app_dir = clean_ocr.parent()?.to_path_buf();
        let app_name = clean_ocr.file_stem()?.to_str()?.to_string();
        let host_exe = find_v4_host_exe(&clean_runtime)?;
        let switches = vec![
            ("no-sandbox".to_string(), PathBuf::new()),
            ("user-lib-dir".to_string(), clean_runtime.clone()),
            ("type".to_string(), PathBuf::from(app_name)),
            ("app-path".to_string(), app_dir),
        ];
        Some(NativeLaunchSpec {
            protocol: NativeOcrProtocol::V4Dll,
            mojo_dll,
            host_exe,
            runtime_dir: clean_runtime,
            component_path: clean_ocr,
            switches,
        })
    } else if ext == "exe" {
        // 微信 3.9.x 的 WeChatOCR.exe 仅需传递 user-lib-dir，无需 Chromium 4.x 的空值 no-sandbox 开关。
        let switches = vec![("user-lib-dir".to_string(), clean_runtime.clone())];
        Some(NativeLaunchSpec {
            protocol: NativeOcrProtocol::V3Exe,
            mojo_dll,
            host_exe: clean_ocr.clone(),
            runtime_dir: clean_runtime,
            component_path: clean_ocr,
            switches,
        })
    } else {
        None
    }
}

pub(crate) const fn platform_mojo_dll_name() -> &'static str {
    if cfg!(target_pointer_width = "64") {
        "mmmojo_64.dll"
    } else {
        "mmmojo.dll"
    }
}

/// 若用户选择了微信安装根目录（如 `...\Tencent\WeChat`），自动向下探测一级版本目录（如 `[3.9.2.23]`）。
pub(crate) fn resolve_effective_runtime_dir(dir: &Path) -> Option<PathBuf> {
    let mojo_name = platform_mojo_dll_name();
    if dir.join(mojo_name).is_file() {
        return Some(dir.to_path_buf());
    }
    let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join(mojo_name).is_file())
        .collect();
    subdirs.sort_by(|a, b| crate::local_ocr::natural_path_cmp(a, b));
    subdirs.pop()
}

/// 仅匹配微信 4.x 的宿主页程序，禁止将 3.x 的 `WeChat.exe` 误配给 `wxocr.dll` 导致子进程秒退断开。
pub(crate) fn find_v4_host_exe(runtime_dir: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(parent) = runtime_dir.parent() {
        candidates.push(parent.join("Weixin.exe"));
        candidates.push(parent.join("weixin.exe"));
    }
    candidates.push(runtime_dir.join("Weixin.exe"));
    candidates.push(runtime_dir.join("WeixinExt.exe"));
    candidates.into_iter().find(|p| p.is_file())
}

pub fn clean_windows_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let trimmed = if stripped.len() > 3 {
        stripped.trim_end_matches(['\\', '/'])
    } else {
        stripped
    };
    PathBuf::from(trimmed)
}
