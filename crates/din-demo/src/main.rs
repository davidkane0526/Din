//! 无窗口的示例宿主：在非 Windows 平台上用假桌面把截图、标注、设置页、菜单、提示和录屏走一遍，
//! 把画面存成 PNG。它既是移植新平台时的参考写法，也供 CI 检查各接口真的能用。
//!
//! 用法：`cargo run -p din-demo -- 输出目录`；界面标准图的核对与更新见 `baseline.rs`。

#[cfg(not(windows))]
mod baseline;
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
    let mut args = std::env::args().skip(1);
    let mut first = args.next();
    din_ui_core::host::install(&host::DemoHost);
    din_core::set_lang(din_core::Lang::Zh);
    if first.as_deref() == Some("update") {
        return baseline::update();
    }
    let check = first.as_deref() == Some("check");
    if check {
        first = args.next();
    }
    let out = std::path::PathBuf::from(first.unwrap_or_else(|| "demo-out".into()));
    std::fs::create_dir_all(&out)?;
    if check {
        let problems = baseline::check(&out)?;
        for problem in &problems {
            println!("{problem}");
        }
        if !problems.is_empty() {
            return Err(
                "界面和标准图不一致；有意改动时运行 cargo run -p din-demo -- update".into(),
            );
        }
        println!("ok: 界面与标准图一致");
        return Ok(());
    }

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
