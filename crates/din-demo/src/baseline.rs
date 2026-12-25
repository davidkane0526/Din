//! 界面标准图：把设置、截图工具栏、历史和翻译窗口画出来，与仓库里的标准图逐像素比较。
//!
//! 画面全部由软件绘制，不带玻璃材质，同样的代码在哪台机器上都画得一样；
//! 只依赖 `fonts-dejavu-core` 与 `fonts-wqy-microhei` 两种字体。
//!
//! - 核对：`cargo run -p din-demo -- check 输出目录`，不一致时在输出目录放对比图并以失败退出；
//! - 有意改了界面：`cargo run -p din-demo -- update`，把新图和代码一起提交。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use din_core::{
    set_lang, CapturedFrame, Lang, OcrLine, PhysicalPoint, PhysicalRect, ScreenCapture,
};
use din_ui_core::appearance::{set_active_config, MaterialConfig};
use din_ui_core::canvas::ToolKind;
use din_ui_core::config::AppConfig;
use din_ui_core::history::HistoryStore;
use din_ui_core::history_view::HistoryModel;
use din_ui_core::paint::PaintTarget;
use din_ui_core::render::{
    render_monitor_incremental_with_external_panels, MonitorCache, MonitorRenderState,
};
use din_ui_core::session::{CaptureSession, StylePopover, ToolbarMenu};
use din_ui_core::settings::{
    ActiveHotkeys, OcrEngineStatus, RenderEnv, SettingsModel, SettingsTab,
};
use din_ui_core::theme::ThemeMode;
use din_ui_core::translate::{preferred_size, TranslateModel};

use crate::canvas::{save_png, Canvas};
use crate::desktop::{DemoScreen, DESKTOP, WINDOW};

type Error = Box<dyn std::error::Error>;
type Scene = (String, Canvas);

/// 单个颜色通道相差超过这个值才算不同。
const TOLERANCE: u8 = 16;
/// 允许的不同像素数，只够容忍个别抗锯齿边缘。
const MAX_CHANGED: usize = 12;

fn baseline_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline")
}

/// 重新生成全部标准图。
pub fn update() -> Result<(), Error> {
    let dir = baseline_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    for (name, canvas) in scenes()? {
        canvas.save(&dir.join(format!("{name}.png")))?;
    }
    Ok(())
}

/// 与标准图比较，返回全部不一致之处；对比图存进 `out`。
pub fn check(out: &Path) -> Result<Vec<String>, Error> {
    let dir = baseline_dir();
    let scenes = scenes()?;
    let mut problems = Vec::new();
    for (name, canvas) in &scenes {
        let Some(want) = std::fs::read(dir.join(format!("{name}.png")))
            .ok()
            .and_then(|png| CapturedFrame::decode_png(PhysicalPoint::new(0, 0), &png))
        else {
            problems.push(format!("{name}: 没有标准图"));
            canvas.save(&out.join(format!("{name}.png")))?;
            continue;
        };
        if let Some(problem) = compare(&want, canvas) {
            problems.push(format!("{name}: {problem}"));
            save_comparison(&out.join(format!("{name}.png")), &want, canvas)?;
        }
    }
    for file in std::fs::read_dir(&dir)?.flatten() {
        let file = file.file_name().to_string_lossy().into_owned();
        if !scenes.iter().any(|(name, _)| file == format!("{name}.png")) {
            problems.push(format!("{file}: 有标准图，但没有画出对应的界面"));
        }
    }
    Ok(problems)
}

fn differs(a: &[u8], b: &[u8]) -> bool {
    a[..3]
        .iter()
        .zip(&b[..3])
        .any(|(a, b)| a.abs_diff(*b) > TOLERANCE)
}

fn compare(want: &CapturedFrame, got: &Canvas) -> Option<String> {
    let size = (want.width() as i32, want.height() as i32);
    if size != (got.width, got.height) {
        return Some(format!(
            "大小从 {}×{} 变成 {}×{}",
            size.0, size.1, got.width, got.height
        ));
    }
    let (want, got) = (want.bgra.as_chunks::<4>().0, got.bgra.as_chunks::<4>().0);
    let changed: Vec<usize> = (0..want.len())
        .filter(|&i| differs(&want[i], &got[i]))
        .collect();
    if changed.len() <= MAX_CHANGED {
        return None;
    }
    let xs = changed.iter().map(|i| *i as i32 % size.0);
    let (left, right) = (xs.clone().min()?, xs.max()?);
    let (top, bottom) = (changed[0] as i32 / size.0, *changed.last()? as i32 / size.0);
    Some(format!(
        "{} 个像素不同，范围 ({left}, {top}) 到 ({right}, {bottom})",
        changed.len()
    ))
}

/// 左边标准图，中间现在的样子，右边把不同之处标红。
fn save_comparison(path: &Path, want: &CapturedFrame, got: &Canvas) -> Result<(), Error> {
    let (gw, gh) = (got.width as usize, got.height as usize);
    let (ww, wh) = (want.width() as usize, want.height() as usize);
    let (cell, h) = (gw.max(ww), gh.max(wh));
    let mut sheet = vec![0u8; cell * 3 * h * 4];
    for y in 0..h {
        for x in 0..cell {
            let old = (x < ww && y < wh).then(|| &want.bgra[(y * ww + x) * 4..][..4]);
            let new = (x < gw && y < gh).then(|| &got.bgra[(y * gw + x) * 4..][..4]);
            let mark = match (old, new) {
                (Some(a), Some(b)) if !differs(a, b) => {
                    let gray = |c: u8| 200 + c / 5;
                    [gray(a[0]), gray(a[1]), gray(a[2]), 255]
                }
                _ => [40, 40, 230, 255],
            };
            let cells = [old, new, Some(mark.as_slice())];
            for (i, pixel) in cells.into_iter().enumerate() {
                if let Some(pixel) = pixel {
                    let at = (y * cell * 3 + i * cell + x) * 4;
                    sheet[at..at + 4].copy_from_slice(pixel);
                }
            }
        }
    }
    save_png(path, (cell * 3) as u32, h as u32, &sheet)
}

fn set_theme(theme_mode: ThemeMode) {
    set_active_config(MaterialConfig {
        theme_mode,
        ..Default::default()
    });
}

fn scenes() -> Result<Vec<Scene>, Error> {
    let mut out = Vec::new();
    let looks = [
        ("zh_light", Lang::Zh, ThemeMode::Light),
        ("zh_dark", Lang::Zh, ThemeMode::Dark),
        ("en_light", Lang::En, ThemeMode::Light),
    ];
    for (look, lang, theme) in looks {
        set_lang(lang);
        set_theme(theme);
        // 深色只换颜色，设置页挑一页就够。
        let tabs = if theme == ThemeMode::Dark {
            &SettingsTab::ALL[..1]
        } else {
            &SettingsTab::ALL[..]
        };
        for (i, tab) in tabs.iter().enumerate() {
            out.push((format!("{look}_settings_{i}"), settings(*tab)));
        }
        out.push((format!("{look}_history"), history()?));
        out.push((format!("{look}_translate"), translate()));
        out.push((format!("{look}_toolbar"), toolbar(ToolbarMenu::None)?));
        if theme == ThemeMode::Light {
            let menu = toolbar(ToolbarMenu::ArrowGroup)?;
            out.push((format!("{look}_toolbar_menu"), menu));
        }
    }
    set_lang(Lang::Zh);
    set_theme(ThemeMode::Light);
    Ok(out)
}

/// 整页设置，不分屏滚动。
fn settings(tab: SettingsTab) -> Canvas {
    let config = AppConfig {
        save_dir: r"C:\Users\Demo\Pictures\Din".into(),
        ..Default::default()
    };
    let mut model = SettingsModel::new(config, ActiveHotkeys::default(), 1.0);
    model.tab = tab;
    let env = RenderEnv {
        translucent: false,
        material_status: "",
        material_ok: true,
        // 每次发版都会变，标准图固定用一个。
        version: "0.0.0",
        ocr: OcrEngineStatus {
            ready: true,
            native_direct: false,
        },
    };
    (model.width, model.height) = (920, 640);
    let mut canvas = Canvas::new(920, 640, 1.0);
    model.render_content(canvas.pixels_mut(), &env);
    model.height += model.max_scroll;
    let mut canvas = Canvas::new(920, model.height, 1.0);
    let texts = model.render_content(canvas.pixels_mut(), &env);
    canvas.draw_texts(&texts);
    canvas
}

fn history() -> Result<Canvas, Error> {
    let dir = std::env::temp_dir().join(format!("din-baseline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let desktop = DemoScreen.capture_desktop(&[])?;
    let mut store = HistoryStore::open(dir.clone());
    for kind in ["复制", "保存", "贴图", "复制"] {
        store.record_frame(&desktop, kind, 50)?;
    }
    let mut model = HistoryModel::new(store, 1.0, (860, 600), Arc::new(|| {}));
    while model.missing_thumbs() > 0 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        model.take_thumbs();
    }
    let mut canvas = Canvas::new(860, 600, 1.0);
    let texts = model.render(canvas.pixels_mut(), false);
    canvas.draw_texts(&texts);
    std::fs::remove_dir_all(dir)?;
    Ok(canvas)
}

fn translate() -> Canvas {
    let frame = CapturedFrame {
        transparent: false,
        bounds: PhysicalRect::new(0, 0, 480, 280),
        bgra: [250, 248, 246, 255].repeat(480 * 280),
    };
    let (w, h) = preferred_size(&frame, 1.0);
    let mut model = TranslateModel::new(frame, 1.0, w, h);
    model.ocr_loading = false;
    model.lines = vec![OcrLine {
        text: "Hello Din".into(),
        words: Vec::new(),
        bounds: PhysicalRect::new(40, 40, 160, 28),
    }];
    model.source_full_text = "Hello Din".into();
    model.show_translation = true;
    model.full_translated = "你好 Din".into();
    let mut canvas = Canvas::new(w, h, 1.0);
    let texts = model.render(canvas.pixels_mut(), false);
    canvas.draw_texts(&texts);
    canvas
}

/// 选好一块区域后的截图画面，工具栏和样式条都展开。
fn toolbar(menu: ToolbarMenu) -> Result<Canvas, Error> {
    let monitors = DemoScreen.monitors()?;
    let desktop = DemoScreen.capture_desktop(&monitors)?;
    let windows = DemoScreen.windows(DESKTOP);
    let at = PhysicalPoint::new(WINDOW.x + 80, WINDOW.y + 300);
    let mut session = CaptureSession::new(desktop, monitors.clone(), windows, at);
    session.on_mouse_move(at);
    session.on_left_down(at);
    session.on_left_up(at);
    session.canvas.active_tool = Some(ToolKind::Shape);
    session.toolbar_menu = menu;
    session.style_popover = StylePopover::None;

    let cache = MonitorCache::build(&session.snapshot, &monitors[0]);
    let mut screen = Canvas::new(DESKTOP.width as i32, DESKTOP.height as i32, 1.0);
    let output = render_monitor_incremental_with_external_panels(
        &session,
        &monitors[0],
        &cache,
        &mut screen.bgra,
        &mut MonitorRenderState::default(),
        false,
    );
    screen.draw_texts(&output.texts);
    Ok(screen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_of(canvas: &Canvas) -> CapturedFrame {
        CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, canvas.width as u32, canvas.height as u32),
            bgra: canvas.bgra.clone(),
        }
    }

    /// 同样的代码连画 5 次都算一致；把一个按钮挪开 8 像素就算不一致。
    #[test]
    fn repeat_runs_match_and_a_moved_button_does_not() {
        set_lang(Lang::Zh);
        set_theme(ThemeMode::Light);
        let want = frame_of(&translate());
        for _ in 0..5 {
            assert_eq!(compare(&want, &translate()), None);
        }

        let mut moved = translate();
        // 底栏右下角的“复制”按钮。
        let (w, h) = (92, 40);
        let (x, y) = (moved.width - w - 4, moved.height - h - 2);
        for row in y..y + h {
            let line = ((row * moved.width + x) * 4) as usize;
            let len = (w * 4) as usize;
            moved.bgra.copy_within(line..line + len, line - 8 * 4);
        }
        let problem = compare(&want, &moved).expect("应该看出按钮挪了位置");
        assert!(problem.contains("个像素不同"), "{problem}");
    }
}
