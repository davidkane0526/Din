//! 运行插件：每次识别或翻译启动一次插件程序，用完即退出，不常驻内存。

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use din_core::{
    tr, trf, CapturedFrame, OcrEngine, OcrError, OcrProviderKind, OcrResult, Plugin,
    TranslateError, TranslateRequest, Translator, TranslatorKind,
};

use crate::cli::{parse_cli_output, run_cli, write_temp_png};

/// 组好命令。参数里的 `slot` 换成实际的值；没写的话在最后加上 `flag 值`。
fn command(plugin: &Plugin, slot: &str, flag: &str, value: &str) -> Command {
    let own = plugin.dir.join(&plugin.run);
    let mut cmd = match own.is_file() {
        true => Command::new(own),
        false => Command::new(&plugin.run),
    };
    cmd.args(plugin.args.iter().map(|a| a.replace(slot, value)));
    if !plugin.args.iter().any(|a| a.contains(slot)) {
        cmd.args([flag, value]);
    }
    // Python 在中文系统上默认按 GBK 读写，换成 UTF-8。
    cmd.env("PYTHONUTF8", "1").current_dir(&plugin.dir);
    cmd
}

/// 用插件识别文字；设置里选的插件已经删掉时为空。
pub struct PluginOcr(pub Option<Plugin>);

impl OcrEngine for PluginOcr {
    fn kind(&self) -> OcrProviderKind {
        OcrProviderKind::Plugin
    }

    fn name(&self) -> &str {
        let missing = tr!("识别插件", "OCR plugin");
        self.0.as_ref().map_or(missing, |p| p.name())
    }

    fn is_available(&self) -> bool {
        // 只写了命令名的要到运行时才知道有没有；写了完整路径的先看文件在不在。
        self.0.as_ref().is_some_and(|p| {
            let run = Path::new(&p.run);
            !run.is_absolute() || run.is_file()
        })
    }

    fn recognize(&self, frame: &CapturedFrame) -> Result<OcrResult, OcrError> {
        let Some(plugin) = &self.0 else {
            return Err(OcrError::NotConfigured(self.name().into()));
        };
        let png = write_temp_png(frame, "plugin")?;
        let cmd = command(plugin, "{image}", "--image", &png.to_string_lossy());
        let limit = Duration::from_secs(plugin.timeout_secs);
        let out = run_cli(cmd, plugin.name(), None, limit);
        let _ = std::fs::remove_file(&png);
        Ok(parse_cli_output(&out.map_err(OcrError::Failed)?))
    }
}

/// 用插件翻译：原文从标准输入给，译文从标准输出读。
pub struct PluginTranslator(pub Plugin);

impl Translator for PluginTranslator {
    fn kind(&self) -> TranslatorKind {
        TranslatorKind::Plugin
    }

    fn name(&self) -> &str {
        self.0.name()
    }

    fn is_available(&self) -> bool {
        true
    }

    fn translate(&self, req: &TranslateRequest) -> Result<String, TranslateError> {
        let mut cmd = command(&self.0, "{to}", "--to", &req.target_lang);
        cmd.stdin(Stdio::piped());
        let limit = Duration::from_secs(self.0.timeout_secs);
        let out = run_cli(cmd, self.name(), Some(req.text.clone()), limit);
        let out = out.map_err(TranslateError::Failed)?;
        let text = out.trim();
        if text.is_empty() {
            let name = self.name();
            return Err(TranslateError::Failed(trf!(
                "{name} 没有返回译文",
                "{name} returned nothing"
            )));
        }
        Ok(text.replace("\r\n", "\n"))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use din_core::{find_plugins, PhysicalRect};
    use std::time::Instant;

    /// 建一个只有批处理的插件。
    fn plugin(id: &str, manifest: &str, script: &str) -> Plugin {
        let root = std::env::temp_dir().join(format!("din_plugin_{id}_{}", std::process::id()));
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.toml"),
            format!("run = \"go.cmd\"\n{manifest}"),
        )
        .unwrap();
        std::fs::write(dir.join("go.cmd"), format!("@echo off\r\n{script}\r\n")).unwrap();
        find_plugins(&root).remove(0)
    }

    fn done(p: &Plugin) {
        let _ = std::fs::remove_dir_all(p.dir.parent().unwrap());
    }

    fn frame() -> CapturedFrame {
        CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, 4, 4),
            bgra: vec![255; 64],
        }
    }

    #[test]
    fn an_ocr_plugin_gets_the_image_and_returns_boxes() {
        let p = plugin(
            "ocr",
            "kind = \"ocr\"",
            "if not exist %2 exit /b 3\r\n\
             echo {\"lines\":[{\"text\":\"%~1\",\"x\":1,\"y\":2.0,\"width\":30,\"height\":4}]}",
        );
        let result = PluginOcr(Some(p.clone())).recognize(&frame());
        done(&p);
        let line = &result.unwrap().lines[0];
        assert_eq!(line.text, "--image");
        assert_eq!(line.bounds, PhysicalRect::new(1, 2, 30, 4));
    }

    #[test]
    fn a_translate_plugin_reads_the_text_from_stdin() {
        let p = plugin(
            "translate",
            "kind = \"translate\"\nargs = [\"{to}\"]",
            "echo %1\r\nfindstr .",
        );
        let request = TranslateRequest {
            text: "hello\nworld\n".into(),
            source_lang: "auto".into(),
            target_lang: "fr".into(),
        };
        let result = PluginTranslator(p.clone()).translate(&request);
        done(&p);
        assert_eq!(result.unwrap(), "fr\nhello\nworld");
    }

    #[test]
    fn a_stuck_plugin_is_stopped_and_errors_are_passed_on() {
        let stuck = plugin("stuck", "kind = \"ocr\"\ntimeout = 1", ":a\r\ngoto a");
        let start = Instant::now();
        let result = PluginOcr(Some(stuck.clone())).recognize(&frame());
        assert!(result.is_err() && start.elapsed() < Duration::from_secs(10));
        done(&stuck);

        let broken = plugin(
            "broken",
            "kind = \"ocr\"",
            "echo no model 1>&2\r\nexit /b 2",
        );
        let error = PluginOcr(Some(broken.clone())).recognize(&frame());
        done(&broken);
        assert!(error.unwrap_err().to_string().contains("no model"));
    }
}
