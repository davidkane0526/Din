use super::data_dir::migrate_data_dir_files;
use super::material::DEFAULT_STYLE_ACCENT;
use super::{normalize_extra_capture_hotkeys, AppConfig};
use crate::canvas::AnnotationPrefs;
use crate::canvas::{ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, StrokeMode};
use din_core::{PhysicalRect, Rgba};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
#[test]
fn language_defaults_to_system_but_upgrades_keep_chinese() {
    assert_eq!(AppConfig::default().language, "system");
    // 旧版本留下的配置没有这一项，升级后仍是中文。
    assert_eq!(
        AppConfig::from_toml_str("auto_start = true\n").language,
        "zh"
    );
    // 导入旧配置时沿用当前语言；写了的以文件为准，写错的当没写。
    let import = |src: &str| AppConfig::from_toml_str_with_language(src, "en").language;
    assert_eq!(import("auto_start = true\n"), "en");
    assert_eq!(import("language = \"system\"\n"), "system");
    assert_eq!(import("language = \"fr\"\n"), "en");
    for language in ["system", "zh", "en"] {
        let cfg = AppConfig {
            language: language.into(),
            ..AppConfig::default()
        };
        let parsed = AppConfig::from_toml_str(&cfg.to_toml_string());
        assert_eq!(parsed.language, language);
    }
}

#[test]
fn classic_style_config_keeps_its_tint_visible() {
    let old = "material_tint = \"teal\"\nmaterial_style_new = false\nmaterial_style_accent = 0\n\
                   dark_material_style_new = true\ndark_material_style_accent = 0\n";
    let cfg = AppConfig::from_toml_str(old);
    assert_eq!(cfg.material_style_accent, DEFAULT_STYLE_ACCENT);
    assert_eq!(
        cfg.dark_material_style_accent, 0,
        "用户在新样式里选的「关」要保留"
    );
    // 保存后不再写旧开关，之后再选「关」也不会被改回默认浓度。
    let saved = AppConfig {
        material_style_accent: 0,
        ..cfg
    }
    .to_toml_string();
    assert!(!saved.contains("material_style_new"));
    assert_eq!(AppConfig::from_toml_str(&saved).material_style_accent, 0);
}

#[test]
fn removed_update_source_key_is_ignored() {
    let cfg = AppConfig::from_toml_str("update_source = \"cnb\"\nauto_check_update = false\n");
    assert!(!cfg.auto_check_update);
    assert!(!cfg.to_toml_string().contains("update_source"));
}

#[test]
fn config_round_trip_preserves_fields() {
    let cfg = AppConfig {
        auto_save: true,
        save_dir: r"C:\Users\Demo\Pictures\Din".into(),
        file_prefix: "Shot".into(),
        save_name_format: "timestamp".into(),
        pin_card_style: "minimal".into(),
        pin_glow_color: "purple".into(),
        pin_glow_thickness: 150,
        pin_glow_brightness: 75,
        pin_glow_display: "hover".into(),
        pin_double_click: "reset".into(),
        pin_default_topmost: false,
        restore_pins: false,
        popup_elevation: false,
        record_format: "gif".into(),
        record_fps: 15,
        material_kind: "persistent_acrylic".into(),
        theme_mode: "dark".into(),
        material_blur: 48,
        material_opacity: 55,
        material_tint: "teal".into(),
        dark_material_kind: "liquid_glass".into(),
        dark_material_blur: 72,
        dark_material_opacity: 82,
        dark_material_tint: "indigo".into(),
        material_edge_thickness: 8,
        material_style_thickness: 33,
        material_style_accent: 40,
        material_style_fill: 20,
        dark_material_style_thickness: 100,
        dark_material_style_accent: 10,
        dark_material_style_fill: 60,
        material_edge_light: 0,
        material_edge_intensity: 150,
        dark_material_edge_thickness: 0,
        dark_material_edge_light: 270,
        ocr_engine: "plugin:demo".into(),
        translate_engine: "plugin:words".into(),
        ocr_fallback_windows: false,
        local_ocr_bridge: r"C:\Tools\ocr_bridge.exe".into(),
        local_ocr_exe: r"C:\Tools\WeChatOCR.exe".into(),
        local_ocr_dir: r"C:\Tools\runtime".into(),
        pp_ocr_worker: r"C:\Tools\ppocr.exe".into(),
        pp_ocr_models: r"C:\Tools\models".into(),
        ai_ocr_protocol: "ollama".into(),
        ai_ocr_endpoint: "https://api.example.com/v1/chat/completions".into(),
        ai_ocr_model: "gpt-4o-mini".into(),
        ai_ocr_api_key: "sk-test-123".into(),
        auto_start: true,
        run_as_admin: true,
        admin_auto_start: true,
        show_floating_dock: false,
        floating_dock_layout: "horizontal".into(),
        auto_check_update: false,
        update_channel: crate::update::UpdateChannel::Beta,
        ignored_update_version: "v0.4.0".into(),
        show_shortcut_guide: false,
        default_window_snap: true,
        history_limit: 80,
        hotkey_capture: "Ctrl+Alt+A".into(),
        hotkey_capture_extra: vec!["PrintScreen".into(), "Ctrl+Shift+S".into()],
        hotkey_quick_copy: "Ctrl+~".into(),
        hotkey_pin: "Ctrl+Alt+P".into(),
        hotkey_toggle_pins: "Ctrl+Shift+H".into(),
        hotkey_screen_draw: "Ctrl+Shift+D".into(),
        recent_colors: vec!["#2589FF".into(), "rgb(255, 71, 87)".into()],
        last_selection: Some(PhysicalRect::new(100, 200, 640, 480)),
        annotation: AnnotationPrefs {
            palette: [
                Rgba::new(0xD8, 0x4A, 0x2F, 0xCC),
                Rgba::new(0xE5, 0xC1, 0x58, 0xFF),
                Rgba::new(0x68, 0xAD, 0x64, 0xFF),
                Rgba::new(0x5D, 0x92, 0xE8, 0xFF),
                Rgba::new(0x1F, 0x23, 0x29, 0xFF),
                Rgba::new(0xFF, 0xFF, 0xFF, 0xFF),
            ],
            color: Rgba::new(0x5D, 0x92, 0xE8, 0xCC),
            thickness: 14,
            shape_kind: ShapeKind::Ellipse,
            shape_filled: true,
            shape_corner_radius: 18,
            line_style: LineStyle::DashDot,
            arrow_style: ArrowStyle::FilledDouble,
            text_size: 32,
            text_bold: false,
            text_italic: true,
            text_outline: false,
            step_format: StepFormat::Roman,
            step_size: 48,
            mosaic_mode: StrokeMode::Brush,
            mosaic_effect: MosaicEffect::Blur,
            mosaic_strength: 24,
            mosaic_brush_size: 36,
            eraser_mode: StrokeMode::Rect,
            eraser_size: 28,
            watermark_text: "机密文档".into(),
            watermark_color: Rgba::new(0x1F, 0x23, 0x29, 0xFF),
            watermark_size: 30,
            watermark_opacity: 42,
            watermark_angle: -45,
            watermark_spacing: 120,
            arrow_group_polyline: true,
            text_group_watermark: true,
        },
        ..AppConfig::default()
    };
    let toml = cfg.to_toml_string();
    let parsed = AppConfig::from_toml_str(&toml);
    assert_eq!(cfg, parsed);

    let redacted = AppConfig::from_toml_str(&cfg.to_toml_string_redacted());
    assert!(redacted.ai_ocr_api_key.is_empty());
    assert_eq!(redacted.ai_ocr_endpoint, cfg.ai_ocr_endpoint);
}

#[test]
fn push_recent_color_deduplicates_and_caps_at_ten() {
    let mut cfg = AppConfig::default();
    for i in 0..12 {
        cfg.push_recent_color(&format!("#0000{i:02X}"));
    }
    assert_eq!(cfg.recent_colors.len(), 10);
    assert_eq!(cfg.recent_colors[0], "#00000B");
    cfg.push_recent_color("#000005");
    assert_eq!(cfg.recent_colors.len(), 10);
    assert_eq!(cfg.recent_colors[0], "#000005");
}

#[test]
fn extra_capture_hotkeys_deduplicate_and_exclude_primary() {
    let out = normalize_extra_capture_hotkeys(
        "",
        vec![
            "f1".into(),
            "printscreen".into(),
            "Ctrl+Alt+A".into(),
            "alt+ctrl+a".into(),
            "A".into(),
            "F4".into(),
            "F5".into(),
            "F6".into(),
            "F7".into(),
        ],
    );
    assert_eq!(out, vec!["PrintScreen", "Ctrl+Alt+A", "F4", "F5", "F6"]);
}

#[test]
fn migrate_data_dir_moves_config_and_rewrites_history_index() {
    let base = std::env::temp_dir().join(format!(
        "din_migrate_test_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let old_dir = base.join("old");
    let new_dir = base.join("new");
    fs::create_dir_all(old_dir.join("history")).unwrap();
    fs::write(old_dir.join("config.toml"), "auto_save = true\n").unwrap();
    fs::write(old_dir.join("error.log"), "warn\n").unwrap();
    let shot_src = old_dir.join("history").join("shot_1.png");
    fs::write(&shot_src, b"pngdata").unwrap();
    fs::write(
        old_dir.join("history").join("index.tsv"),
        format!("1\t100\t10\t10\t复制\t{}\n", shot_src.display()),
    )
    .unwrap();

    fs::create_dir_all(old_dir.join("pins")).unwrap();
    fs::write(old_dir.join("pins/pin_7.png"), b"pin").unwrap();

    let used_existing = migrate_data_dir_files(&old_dir, &new_dir).unwrap();
    assert!(!used_existing);
    assert!(new_dir.join("config.toml").is_file());
    assert!(new_dir.join("error.log").is_file());
    assert!(new_dir.join("history").join("shot_1.png").is_file());
    let idx = fs::read_to_string(new_dir.join("history").join("index.tsv")).unwrap();
    assert!(idx.contains(
        &new_dir
            .join("history")
            .join("shot_1.png")
            .to_string_lossy()
            .to_string()
    ));
    assert_eq!(fs::read(new_dir.join("pins/pin_7.png")).unwrap(), b"pin");
    assert!(!old_dir.exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn material_config_clamps_and_ignores_invalid_values() {
    let def = AppConfig::default();
    assert_eq!(def.material_kind, "desktop_acrylic");
    assert_eq!(def.theme_mode, "light");
    assert_eq!(def.material_blur, 28);
    assert_eq!(def.material_opacity, 68);

    let parsed = AppConfig::from_toml_str(
            "material_kind = \"bogus\"\ntheme_mode = \"invalid\"\nmaterial_blur = 999\nmaterial_opacity = 5\n",
        );
    assert_eq!(parsed.material_kind, "desktop_acrylic");
    assert_eq!(parsed.theme_mode, "light");
    assert_eq!(parsed.material_blur, 100);
    assert_eq!(parsed.material_opacity, 15);
}

#[test]
fn legacy_material_config_copies_light_set_to_dark() {
    let parsed = AppConfig::from_toml_str(
            "material_kind = \"mica\"\nmaterial_blur = 48\nmaterial_opacity = 55\nmaterial_tint = \"rose\"\n",
        );
    assert_eq!(parsed.dark_material_kind, "mica");
    assert_eq!(parsed.dark_material_blur, 48);
    assert_eq!(parsed.dark_material_opacity, 55);
    assert_eq!(parsed.dark_material_tint, "rose");

    let split = AppConfig::from_toml_str(
        "material_kind = \"mica\"\ndark_material_kind = \"aero\"\ndark_material_tint = \"bogus\"\n",
    );
    assert_eq!(split.material_kind, "mica");
    assert_eq!(split.dark_material_kind, "aero");
    assert_eq!(split.dark_material_tint, "auto");
    assert_eq!(split.material_set(true).kind, "aero");
    assert_eq!(split.material_set(false).kind, "mica");
}

#[test]
fn exported_config_leaves_out_the_api_key_unless_asked() {
    let current = AppConfig {
        ai_ocr_api_key: "sk-secret".into(),
        ai_ocr_endpoint: "https://api.example.com/v1".into(),
        file_prefix: "Mine".into(),
        ..Default::default()
    };
    let shared = current.export_toml(false);
    assert!(!shared.contains("sk-secret"));
    assert!(shared.contains("api.example.com"));
    assert!(current.export_toml(true).contains("sk-secret"));

    // 导入自己默认导出的文件，本机的 Key 还在。
    assert_eq!(current.import_toml(&shared), current);
    // 别人的配置指向另一个服务时，不能带着自己的 Key 过去。
    let other = shared.replace("api.example.com", "api.other.test");
    assert_eq!(current.import_toml(&other).ai_ocr_api_key, "");
}
