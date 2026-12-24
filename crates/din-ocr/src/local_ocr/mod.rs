mod detect;
mod pairing;

use crate::cli::{run_cli_ocr, write_temp_png};
use crate::mmmojo_ocr::{recognize_image_native, resolve_native_launch, NativeLaunchSpec};
use crate::{LocalOcrConfig, OcrEngine, OcrError, OcrProviderKind, OcrResult};
use din_core::{tr, CapturedFrame};
use std::fs;
use std::path::Path;
use std::process::Command;

use self::detect::{cached_detection, detect_cached};
pub use self::detect::{detect_local_ocr_paths, prewarm_local_ocr_detection, DetectedLocalOcr};
pub(crate) use self::pairing::natural_path_cmp;
fn spec_from_detected(d: &DetectedLocalOcr) -> Option<NativeLaunchSpec> {
    resolve_native_launch(d.ocr_exe_path.as_deref()?, d.runtime_dir.as_deref()?)
}

fn same_launch(a: &NativeLaunchSpec, b: &NativeLaunchSpec) -> bool {
    a.component_path == b.component_path && a.runtime_dir == b.runtime_dir
}

/// 本地客户端 OCR 适配器：支持外部桥接 CLI 或直接调用兼容本地可执行组件。
pub struct LocalOcrEngine {
    config: LocalOcrConfig,
}

impl LocalOcrEngine {
    pub fn new(config: LocalOcrConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &LocalOcrConfig {
        &self.config
    }

    /// 设置里填写的组件与运行库能否直连。
    fn configured_spec(&self) -> Option<NativeLaunchSpec> {
        let ocr = self.config.ocr_exe_path.as_deref()?;
        let dir = self.config.runtime_dir.as_deref()?;
        resolve_native_launch(ocr, dir)
    }

    /// 实际会用的直连参数：优先用设置里的路径，路径为空或已失效时用自动探测到的最新微信 OCR。
    pub fn native_launch_spec(&self) -> Option<NativeLaunchSpec> {
        self.configured_spec()
            .or_else(|| cached_detection().as_ref().and_then(spec_from_detected))
    }

    /// 直连识别：路径失效或子进程起不来时，重新扫描一次本机微信 OCR 再试。
    fn recognize_native(
        &self,
        temp_png: &Path,
        frame: &CapturedFrame,
    ) -> Option<Result<OcrResult, OcrError>> {
        let first = self
            .configured_spec()
            .or_else(|| spec_from_detected(&detect_cached(false)));
        let run = |spec: &NativeLaunchSpec| {
            recognize_image_native(spec, temp_png, frame.width(), frame.height())
        };
        match first {
            Some(spec) => match run(&spec) {
                Ok(r) => Some(Ok(r)),
                Err(err) => match spec_from_detected(&detect_cached(true)) {
                    Some(fresh) if !same_launch(&fresh, &spec) => Some(run(&fresh)),
                    _ => Some(Err(err)),
                },
            },
            None => spec_from_detected(&detect_cached(true)).map(|spec| run(&spec)),
        }
    }
}

impl OcrEngine for LocalOcrEngine {
    fn kind(&self) -> OcrProviderKind {
        OcrProviderKind::LocalOcr
    }

    fn name(&self) -> &'static str {
        tr!("本地 OCR", "Local OCR")
    }

    fn is_available(&self) -> bool {
        let has_bridge = self
            .config
            .bridge_exe
            .as_ref()
            .is_some_and(|p| is_runnable_cli(p));
        let has_native = self.native_launch_spec().is_some();
        let has_exe = self
            .config
            .ocr_exe_path
            .as_ref()
            .is_some_and(|p| is_runnable_cli(p) && !is_wechat_mojo_exe(p));
        has_bridge || has_native || has_exe
    }

    fn recognize(&self, frame: &CapturedFrame) -> Result<OcrResult, OcrError> {
        if !self.is_available() {
            return Err(OcrError::NotConfigured(
                tr!(
                    "尚未配置可执行的本地 OCR 桥接程序或组件/运行库路径",
                    "No local OCR bridge, component or runtime path is set up"
                )
                .into(),
            ));
        }

        let temp_png = write_temp_png(frame, "local_ocr")?;
        let exec_res = if let Some(bridge) = self
            .config
            .bridge_exe
            .as_ref()
            .filter(|p| is_runnable_cli(p))
        {
            let mut cmd = Command::new(bridge);
            cmd.arg(&temp_png);
            if let Some(exe) = self
                .config
                .ocr_exe_path
                .as_ref()
                .filter(|p| !p.as_os_str().is_empty())
            {
                cmd.arg(exe);
            }
            if let Some(dir) = self
                .config
                .runtime_dir
                .as_ref()
                .filter(|p| !p.as_os_str().is_empty())
            {
                cmd.arg(dir);
            }
            run_cli_ocr(cmd, tr!("本地 OCR 桥接器", "Local OCR bridge"))
        } else if let Some(res) = self.recognize_native(&temp_png, frame) {
            res
        } else if let Some(exe) = self
            .config
            .ocr_exe_path
            .as_ref()
            .filter(|p| is_runnable_cli(p))
        {
            if is_wechat_mojo_exe(exe) {
                Err(OcrError::NotConfigured(
                    tr!("WeChatOCR.exe 需要配合包含 mmmojo_64.dll 的同代微信运行库目录，请检查「本地 OCR 运行库目录」配置", "WeChatOCR.exe needs the matching WeChat runtime folder that contains mmmojo_64.dll. Check the \"Runtime folder\" setting.").into(),
                ))
            } else {
                let mut cmd = Command::new(exe);
                cmd.arg(&temp_png);
                if let Some(dir) = self.config.runtime_dir.as_ref().filter(|p| p.is_dir()) {
                    cmd.current_dir(dir);
                }
                run_cli_ocr(cmd, tr!("本地 OCR 组件", "Local OCR component"))
            }
        } else {
            Err(OcrError::NotConfigured(
                tr!(
                    "未找到可用的本地 OCR 直连组件或可执行文件",
                    "No usable local OCR component or program found"
                )
                .into(),
            ))
        };

        let _ = fs::remove_file(&temp_png);
        exec_res
    }
}

/// 判断路径是否为微信 MMMojo 协议的 `WeChatOCR.exe`（不能直接当作普通 CLI 传入图片路径启动）。
fn is_wechat_mojo_exe(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("WeChatOCR.exe"))
}

/// 仅允许 `.exe` / `.bat` / `.cmd` 直接作为 CLI 启动，避免将 `wxocr.dll` 等动态库误当作可执行程序拉起（os error 193）。
fn is_runnable_cli(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("bat")
                || ext.eq_ignore_ascii_case("cmd")
        })
}

#[cfg(test)]
mod tests;
