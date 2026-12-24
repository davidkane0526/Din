//! 无窗口的示例宿主：在非 Windows 平台上用假桌面把截图、标注、设置页、菜单、提示和录屏走一遍，
//! 把画面存成 PNG。它既是移植新平台时的参考写法，也供 CI 检查各接口真的能用。
//!
//! 用法：`cargo run -p din-demo -- 输出目录`

#[cfg(not(windows))]
mod canvas;
#[cfg(not(windows))]
mod capture;
#[cfg(not(windows))]
mod desktop;
#[cfg(not(windows))]
mod host;
#[cfg(not(windows))]
mod panels;
#[cfg(not(windows))]
mod record;

#[cfg(not(windows))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "demo-out".into());
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out)?;
    din_ui_core::host::install(&host::DemoHost);
    din_core::set_lang(din_core::Lang::Zh);

    capture::run(&out)?;
    panels::run(&out)?;
    record::run(&out)?;
    println!("ok: {}", out.display());
    Ok(())
}

#[cfg(windows)]
fn main() {
    eprintln!("示例宿主用于非 Windows 平台；Windows 请运行 din-app。");
}
