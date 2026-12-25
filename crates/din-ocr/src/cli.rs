//! 调用外部识别程序：传入临时图片，从标准输出读取纯文本或 JSON。

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use din_core::{trf, CapturedFrame, OcrError, OcrLine, OcrResult, PhysicalRect};

use crate::ai::json::{JsonVal, MiniJson};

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

/// 运行外部识别程序。`label` 用在报错里。
pub fn run_cli_ocr(cmd: Command, label: &str) -> Result<OcrResult, OcrError> {
    // 第一次加载模型可能很慢，给足时间。
    let out = run_cli(cmd, label, None, Duration::from_secs(180));
    Ok(parse_cli_output(&out.map_err(OcrError::Failed)?))
}

/// 运行一个命令行程序并返回标准输出；`input` 从标准输入给它，超过 `limit` 就结束它。
pub fn run_cli(
    mut cmd: Command,
    label: &str,
    input: Option<String>,
    limit: Duration,
) -> Result<String, String> {
    if input.is_none() {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = hide_console(&mut cmd)
        .spawn()
        .map_err(|e| trf!("{label} 启动失败：{e}", "{label} couldn't start: {e}"))?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        // 对方不读也不能卡住这里。
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    // 边运行边读，输出太多时程序才不会堵住。
    let out = read_all(child.stdout.take());
    let err = read_all(child.stderr.take());
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let secs = limit.as_secs();
                return Err(trf!(
                    "{label} 超过 {secs} 秒没有结束，已停止",
                    "{label} was stopped after {secs} seconds"
                ));
            }
        }
    };
    let text = |r: Receiver<Vec<u8>>| {
        // 程序留下的后台进程可能一直占着输出，不等它。
        let bytes = r.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    if status.success() {
        return Ok(text(out));
    }
    let stderr = text(err).trim().to_string();
    let code = status.code().unwrap_or(-1);
    let detail = if stderr.is_empty() {
        trf!("退出码 {code}", "exit code {code}")
    } else {
        stderr
    };
    Err(trf!(
        "{label} 执行失败：{detail}",
        "{label} failed: {detail}"
    ))
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    receive
}

pub fn parse_cli_output(stdout: &str) -> OcrResult {
    let trimmed = stdout.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return OcrResult::default();
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Some(lines) = parse_lines(trimmed) {
            return OcrResult { lines };
        }
        // 别的结构里只取 `"text": "..."`，没有位置。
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

/// `{"lines": [{"text", "x", "y", "width", "height"}]}`，也可以直接是数组。没有位置的行照样算。
fn parse_lines(json: &str) -> Option<Vec<OcrLine>> {
    let root = MiniJson::new(json).parse_value()?;
    let lines = root.get("lines").unwrap_or(&root).as_array()?;
    let line = |v: &JsonVal| {
        let size = |key| v.get(key).and_then(JsonVal::as_i32).unwrap_or(0);
        Some(OcrLine {
            text: v.get("text")?.as_str()?.to_string(),
            bounds: PhysicalRect::new(
                size("x"),
                size("y"),
                size("width").max(0) as u32,
                size("height").max(0) as u32,
            ),
            words: Vec::new(),
        })
    };
    lines.iter().map(line).collect()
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
