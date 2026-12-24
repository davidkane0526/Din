//! 诊断日志的排版。内容由宿主收集，配置须先脱敏。

use std::fmt::Write as _;

use din_core::{tr, trf, MonitorInfo, SnapReport};

pub const ERROR_LOG_FILE: &str = "error.log";

#[allow(clippy::too_many_arguments)]
pub fn format_diagnostic_log(
    exported_at: &str,
    version: &str,
    build_mode: &str,
    arch: &str,
    data_dir: &str,
    monitors: Result<&[MonitorInfo], &str>,
    redacted_config: &str,
    error_log: Result<Option<&str>, &str>,
) -> String {
    let mut out = String::with_capacity(2048);
    let _ = writeln!(
        out,
        "{}",
        tr!("=== Din 诊断日志 ===", "=== Din diagnostic log ===")
    );
    let _ = writeln!(
        out,
        "{}",
        trf!("导出时间: {exported_at}", "Exported at: {exported_at}")
    );
    let _ = writeln!(
        out,
        "{}",
        trf!("软件版本: v{version}", "Version: v{version}")
    );
    let _ = writeln!(
        out,
        "{}",
        trf!(
            "构建信息: {build_mode} ({arch})",
            "Build: {build_mode} ({arch})"
        )
    );
    let _ = writeln!(
        out,
        "{}",
        trf!("数据目录: {data_dir}", "Data folder: {data_dir}")
    );
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "{}",
        tr!("=== 显示器与 DPI ===", "=== Displays and DPI ===")
    );
    match monitors {
        Ok(list) if !list.is_empty() => {
            for m in list {
                let scale_pct = ((m.dpi as f32 / 96.0) * 100.0).round() as u32;
                let primary = if m.is_primary {
                    tr!(" [主屏]", " [primary]")
                } else {
                    ""
                };
                let _ = writeln!(
                    out,
                    "#{}: {} {}x{} @ ({},{}) DPI={} ({}%){primary}",
                    m.id,
                    m.name,
                    m.bounds.width,
                    m.bounds.height,
                    m.bounds.x,
                    m.bounds.y,
                    m.dpi,
                    scale_pct
                );
            }
        }
        Ok(_) => {
            let _ = writeln!(out, "{}", tr!("(未检测到显示器)", "(no display detected)"));
        }
        Err(err) => {
            let _ = writeln!(
                out,
                "{}",
                trf!("(枚举显示器失败: {err})", "(couldn't list displays: {err})")
            );
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "{}",
        tr!(
            "=== 当前配置（已脱敏） ===",
            "=== Current config (secrets removed) ==="
        )
    );
    out.push_str(redacted_config.trim_end());
    let _ = writeln!(out);
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "{}",
        trf!(
            "=== 运行日志 ({ERROR_LOG_FILE}) ===",
            "=== Runtime log ({ERROR_LOG_FILE}) ==="
        )
    );
    match error_log {
        Ok(Some(text)) if !text.trim().is_empty() => {
            out.push_str(text.trim_end());
            let _ = writeln!(out);
        }
        Ok(_) => {
            let _ = writeln!(
                out,
                "{}",
                tr!("(暂无错误或警告日志记录)", "(no errors or warnings logged)")
            );
        }
        Err(err) => {
            let _ = writeln!(
                out,
                "{}",
                trf!(
                    "(读取日志文件失败: {err})",
                    "(couldn't read the log file: {err})"
                )
            );
        }
    }

    out
}

/// 排出最近几次截图的元素识别过程，附在诊断日志末尾；没有记录时为空。
pub fn format_snap_reports(reports: &[SnapReport]) -> String {
    let mut out = String::new();
    if reports.is_empty() {
        return out;
    }
    out.push_str(tr!(
        "\n=== 元素识别（本次运行） ===\n",
        "\n=== Element detection (this run) ===\n"
    ));
    for r in reports {
        let app = if r.app.is_empty() { "?" } else { &r.app };
        let result = match r.found_ms {
            Some(ms) => trf!("{ms} ms, {} 层", "{ms} ms, {} levels", r.levels),
            None => trf!(
                "只认到整窗, 停留 {} ms",
                "window only, stayed {} ms",
                r.stayed_ms
            ),
        };
        let _ = writeln!(
            out,
            "[{}] {app}: {result} (nodes={} probes={} scans={})",
            r.time, r.nodes, r.probes, r.scans
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use din_core::PhysicalRect;

    use crate::config::AppConfig;

    use super::*;

    #[test]
    fn diagnostic_log_includes_metadata_redacted_config_and_error_log() {
        let cfg = AppConfig {
            ai_ocr_api_key: "sk-super-secret-value".into(),
            ..Default::default()
        };
        let monitors = [MonitorInfo {
            id: 0,
            name: r"\\.\DISPLAY1".into(),
            bounds: PhysicalRect::new(0, 0, 2560, 1440),
            dpi: 144,
            is_primary: true,
        }];
        let report = format_diagnostic_log(
            "2026-12-14_15-30-00",
            "0.4.0",
            "release",
            "x86_64",
            r"C:\Users\demo\AppData\Roaming\Din",
            Ok(&monitors),
            &cfg.to_toml_string_redacted(),
            Ok(Some("[2026-12-14_15-20-00] [ERROR] din: sample error\n")),
        );

        assert!(report.contains("软件版本: v0.4.0"));
        assert!(report.contains("2560x1440"));
        assert!(report.contains("150%"));
        assert!(report.contains("[主屏]"));
        assert!(report.contains("sample error"));
        assert!(!report.contains("sk-super-secret-value"));
    }

    #[test]
    fn diagnostic_log_handles_missing_error_log_gracefully() {
        let cfg = AppConfig::default();
        let report = format_diagnostic_log(
            "2026-12-14_15-30-00",
            "0.4.0",
            "debug",
            "x86_64",
            r"C:\Din",
            Ok(&[]),
            &cfg.to_toml_string_redacted(),
            Ok(None),
        );

        assert!(report.contains("(未检测到显示器)"));
        assert!(report.contains("(暂无错误或警告日志记录)"));
    }

    #[test]
    fn snap_reports_show_app_timing_and_levels() {
        assert_eq!(format_snap_reports(&[]), "");
        let found = SnapReport {
            time: "2026-12-24_14-00-00".into(),
            app: "chrome.exe".into(),
            found_ms: Some(620),
            stayed_ms: 1500,
            levels: 4,
            nodes: 310,
            probes: 6,
            scans: 2,
        };
        let missed = SnapReport {
            app: String::new(),
            found_ms: None,
            ..found.clone()
        };
        let text = format_snap_reports(&[found, missed]);
        assert!(text.contains("chrome.exe: 620 ms, 4 层 (nodes=310 probes=6 scans=2)"));
        assert!(text.contains("?: 只认到整窗, 停留 1500 ms"));
    }
}
