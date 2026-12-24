//! 调用外部识别程序：传入临时图片，从标准输出读取纯文本或 JSON。

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use din_core::{trf, CapturedFrame, OcrError, OcrLine, OcrResult, PhysicalRect};

/// 不让命令行程序弹出黑色控制台窗口。
pub fn hide_console(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn write_temp_png(frame: &CapturedFrame, prefix: &str) -> Result<PathBuf, OcrError> {
    let png_bytes = frame
        .encode_png()
        .map_err(|e| OcrError::Failed(trf!("PNG 编码失败：{e}", "Couldn't encode the PNG: {e}")))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("din_{prefix}_{nanos}.png"));
    fs::write(&path, png_bytes).map_err(|e| {
        OcrError::Failed(trf!(
            "写入临时图失败：{e}",
            "Couldn't write the temporary image: {e}"
        ))
    })?;
    Ok(path)
}

pub fn run_cli_ocr(mut cmd: Command, label: &str) -> Result<OcrResult, OcrError> {
    let output = hide_console(&mut cmd).output().map_err(|e| {
        OcrError::Failed(trf!("{label} 启动失败：{e}", "{label} couldn't start: {e}"))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let code = output.status.code().unwrap_or(-1);
        let detail = if stderr.is_empty() {
            trf!("退出码 {code}", "exit code {code}")
        } else {
            stderr
        };
        return Err(OcrError::Failed(trf!(
            "{label} 执行失败：{detail}",
            "{label} failed: {detail}"
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_cli_output(&stdout))
}

pub fn parse_cli_output(stdout: &str) -> OcrResult {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return OcrResult::default();
    }

    // 优先尝试解析 JSON 中的 `"text": "..."` 字段，否则按纯文本多行直接返回
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let extracted = extract_json_string_fields(trimmed, "text");
        if !extracted.is_empty() {
            return lines_to_result(extracted);
        }
    }

    let lines = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    lines_to_result(lines)
}

pub fn lines_to_result(lines: Vec<String>) -> OcrResult {
    OcrResult {
        lines: lines
            .into_iter()
            .map(|text| OcrLine {
                text,
                bounds: PhysicalRect::default(),
                words: Vec::new(),
            })
            .collect(),
    }
}

pub fn extract_json_string_fields(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut results = Vec::new();
    let mut rest = json;
    while let Some(pos) = rest.find(&needle) {
        let after_key = &rest[pos + needle.len()..];
        let Some(colon) = after_key.find(':') else {
            break;
        };
        let after_colon = after_key[colon + 1..].trim_start();
        if let Some(after_quote) = after_colon.strip_prefix('"') {
            let (val, consumed) = unescape_json_str(after_quote);
            if !val.trim().is_empty() {
                results.push(val);
            }
            rest = &after_quote[consumed..];
        } else {
            rest = after_colon;
        }
    }
    results
}

pub fn unescape_json_str(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((idx, ch)) = chars.next() {
        if ch == '"' {
            return (out, idx + 1);
        }
        if ch == '\\' {
            if let Some((_, esc)) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            if let Some((_, h)) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(decoded) = char::from_u32(code) {
                                out.push(decoded);
                            }
                        }
                    }
                    other => out.push(other),
                }
            }
        } else {
            out.push(ch);
        }
    }
    (out, s.len())
}
