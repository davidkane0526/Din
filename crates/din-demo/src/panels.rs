//! 设置页、托盘菜单与提示卡片。

use std::path::Path;

use din_core::TrayMenuState;
use din_ocr::{create_engine, OcrConfig};
use din_ui_core::appearance::active_palette;
use din_ui_core::config::AppConfig;
use din_ui_core::paint::PaintTarget;
use din_ui_core::popup_menu::{build_entries, PopupMenu};
use din_ui_core::settings::{
    ActiveHotkeys, OcrEngineStatus, RenderEnv, SettingsModel, SettingsTab, CURRENT_VERSION,
};
use din_ui_core::text::FontSet;
use din_ui_core::toast::{rasterize_toast, ToastView};
use din_ui_core::window::FloatingWindow;

use crate::canvas::{Canvas, DemoWindow};

pub fn run(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    settings(&out.join("settings.png"))?;

    let window = DemoWindow::new(720, 460, 1.0);
    menu(&window);
    toast(&window);
    let canvas = window.shown.borrow();
    canvas.save(&out.join("panels.png"))
}

fn settings(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut canvas = Canvas::new(920, 640, 1.0);
    let mut model = SettingsModel::new(AppConfig::default(), ActiveHotkeys::default(), 1.0);
    (model.width, model.height) = canvas.size();
    model.tab = SettingsTab::Ocr;
    let engine = create_engine(&OcrConfig::default());
    let env = RenderEnv {
        translucent: false,
        material_status: "",
        material_ok: false,
        version: CURRENT_VERSION,
        ocr: OcrEngineStatus {
            ready: engine.is_available(),
            native_direct: false,
        },
    };
    let texts = model.render_content(canvas.pixels_mut(), &env);
    canvas.draw_texts(&texts);
    canvas.save(path)
}

fn menu(window: &dyn FloatingWindow) {
    let entries = build_entries(&TrayMenuState {
        capture_hotkey: "F1",
        screen_draw_hotkey: None,
        screen_draw_active: false,
        pin_hotkey: Some("F3"),
        toggle_pins_hotkey: None,
        pins_hidden: false,
        recent_colors: &["#1A9BFF".into(), "#E53935".into()],
        available_update: None,
        is_elevated: false,
    });
    let scale = window.scale_factor();
    let menu = PopupMenu::new(entries, scale, 0.0);
    let mut pixels = vec![0u8; (menu.width * menu.height * 4) as usize];
    let texts = menu.render(&mut pixels, &active_palette(false));
    window.present(
        Some((24, 24)),
        (menu.width, menu.height),
        &pixels,
        &FontSet::new(scale),
        &texts,
    );
}

fn toast(window: &dyn FloatingWindow) {
    let scale = window.scale_factor();
    let view = ToastView {
        width: 320,
        height: 64,
        scale,
        title: "已保存截图",
        subtitle: "点击查看 Din_2026-01-01.png",
        is_update: false,
        clickable: true,
        hovered: false,
        close_hovered: false,
    };
    let mut pixels = vec![0u8; (view.width * view.height * 4) as usize];
    let texts = rasterize_toast(&mut pixels, &view, &active_palette(false));
    window.present(
        Some((370, 24)),
        (view.width, view.height),
        &pixels,
        &FontSet::new(scale),
        &texts,
    );
}
