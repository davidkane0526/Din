//! 文字识别与翻译页。

use super::super::controls::{InputAccessory, PageCtx, PathAction, PathKind};
use super::super::{
    ocr_options, translate_options, ControlId, DropdownId, HitItem, InputId, PathField,
    AI_PROTOCOL_OPTIONS,
};
use super::TabView;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::DANGER;
use crate::widgets::fit_width;
use din_core::{tr, trf, PhysicalRect};

pub fn ocr_path_actions(field: PathField, is_folder: bool, has_value: bool) -> Vec<PathAction> {
    let browse_id = if is_folder {
        ControlId::BrowseFolder(field)
    } else {
        ControlId::BrowseFile(field)
    };
    let mut actions = vec![PathAction {
        label: tr!("选择...", "Choose..."),
        id: browse_id,
        variant: ButtonVariant::Secondary,
        disabled: false,
        width_dp: 68.0,
    }];
    if has_value {
        actions.push(PathAction {
            label: tr!("清除", "Clear"),
            id: ControlId::ClearPath(field),
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 56.0,
        });
    }
    actions
}

pub fn render_ocr_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();
    let path_h = ctx.path_row_height();

    // 卡片 1：默认 OCR 引擎与实时就绪状态
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 5;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    let label = |options: Vec<(&str, &'_ str)>, key: &str| {
        let found = options.iter().find(|(k, _)| *k == key);
        let missing = tr!("插件已不在", "Plugin not found");
        found.map_or(missing.to_string(), |(_, l)| l.to_string())
    };
    let ocr_label = label(ocr_options(view.plugins), &cfg.ocr_engine);
    ctx.dropdown_row(
        ry,
        tr!("默认文字识别引擎", "Default OCR engine"),
        None,
        &ocr_label,
        DropdownId::OcrEngine,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        tr!(
            "失败时回退到 Windows OCR",
            "Fall back to Windows OCR on failure"
        ),
        Some(tr!(
            "首选引擎未配置或不可用时自动回退",
            "Used when the chosen engine isn't set up or available"
        )),
        cfg.ocr_fallback_windows,
        ControlId::CheckOcrFallback,
        true,
    );
    ry += pt.row_h;

    let engine_ready = view.ocr.ready;
    let is_native_direct = view.ocr.native_direct;
    let status_text = if is_native_direct {
        tr!("已就绪 · 内置直连", "Ready · Built-in connection")
    } else if engine_ready {
        tr!("已就绪", "Ready")
    } else if cfg.ocr_fallback_windows {
        tr!(
            "待配置 · 先用 Windows OCR",
            "Not set up · Using Windows OCR"
        )
    } else {
        tr!("待配置", "Not set up")
    };
    ctx.status_row(
        ry,
        tr!("当前引擎状态", "Engine status"),
        None,
        status_text,
        engine_ready || is_native_direct,
    );
    ctx.draw_row_divider(ry, pt.row_h);
    ry += pt.row_h;

    let translate_label = label(translate_options(view.plugins), &cfg.translate_engine);
    ctx.dropdown_row(
        ry,
        tr!("翻译方式", "Translation"),
        None,
        &translate_label,
        DropdownId::TranslateEngine,
        true,
    );
    ry += pt.row_h;

    let count = view.plugins.len();
    let found = if count == 0 {
        tr!(
            "放进文件夹就能在上面选到",
            "Add one to the folder to choose it above"
        )
        .to_string()
    } else {
        trf!("已装 {count} 个", "{count} installed")
    };
    ctx.action_row(
        ry,
        tr!("识别与翻译插件", "OCR and translation plugins"),
        Some(&found),
        tr!("打开文件夹", "Open folder"),
        96.0,
        ButtonVariant::Secondary,
        false,
        ControlId::OpenPluginsDir,
        false,
    );
    cy += card1_h;

    if !matches!(cfg.ocr_engine.as_str(), "local" | "pp_ocr" | "ai") {
        return cy;
    }

    // 卡片 2：当前引擎专属参数配置（Windows 原生 OCR 无需参数，不展示空说明卡片）
    cy += (22.0 * s).round() as i32;
    ctx.draw_section_title(cy, tr!("引擎参数配置", "Engine settings"));
    cy += (48.0 * s).round() as i32;

    match cfg.ocr_engine.as_str() {
        "local" => {
            let c2_h = pt.card_pad_y * 2 + pt.row_h + path_h * 3;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            ctx.action_row(
                r2,
                tr!(
                    "扫描本机 OCR 组件与运行库",
                    "Look for OCR components on this PC"
                ),
                None,
                tr!("自动检测路径", "Detect paths"),
                124.0,
                ButtonVariant::Primary,
                false,
                ControlId::AutoDetectLocalOcr,
                true,
            );
            r2 += pt.row_h;

            let bridge_actions = ocr_path_actions(
                PathField::LocalOcrBridge,
                false,
                !cfg.local_ocr_bridge.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                tr!("桥接程序路径", "Bridge program path"),
                None,
                PathKind::File,
                &cfg.local_ocr_bridge,
                tr!("未设置（可选）", "Not set (optional)"),
                &bridge_actions,
                true,
            );

            let exe_actions = ocr_path_actions(
                PathField::LocalOcrExe,
                false,
                !cfg.local_ocr_exe.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                tr!("OCR 组件路径", "OCR component path"),
                None,
                PathKind::File,
                &cfg.local_ocr_exe,
                tr!("未设置", "Not set"),
                &exe_actions,
                true,
            );

            let dir_actions = ocr_path_actions(
                PathField::LocalOcrDir,
                true,
                !cfg.local_ocr_dir.trim().is_empty(),
            );
            ctx.path_preview_row(
                r2,
                tr!("运行库目录", "Runtime folder"),
                None,
                PathKind::Folder,
                &cfg.local_ocr_dir,
                tr!("未设置（可选）", "Not set (optional)"),
                &dir_actions,
                false,
            );
            cy + c2_h
        }
        "pp_ocr" => {
            let c2_h = pt.card_pad_y * 2 + path_h * 2;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            let worker_actions = ocr_path_actions(
                PathField::PpOcrWorker,
                false,
                !cfg.pp_ocr_worker.trim().is_empty(),
            );
            r2 += ctx.path_preview_row(
                r2,
                tr!("推理子进程路径", "Worker program path"),
                None,
                PathKind::File,
                &cfg.pp_ocr_worker,
                tr!("未设置", "Not set"),
                &worker_actions,
                true,
            );

            let models_actions = ocr_path_actions(
                PathField::PpOcrModels,
                true,
                !cfg.pp_ocr_models.trim().is_empty(),
            );
            ctx.path_preview_row(
                r2,
                tr!("模型目录路径", "Model folder"),
                None,
                PathKind::Folder,
                &cfg.pp_ocr_models,
                tr!("未设置", "Not set"),
                &models_actions,
                false,
            );
            cy + c2_h
        }
        "ai" => {
            let c2_h = pt.card_pad_y * 2 + pt.row_h * 5;
            draw_panel_card_themed(
                ctx.surface,
                PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, c2_h as u32),
                pt,
                &ctx.palette,
            );
            let mut r2 = cy + pt.card_pad_y;

            let proto_label = AI_PROTOCOL_OPTIONS
                .iter()
                .find(|(k, _)| *k == cfg.ai_ocr_protocol)
                .map(|(_, l)| l.text())
                .unwrap_or(tr!("OpenAI 兼容协议", "OpenAI-compatible"));
            ctx.dropdown_row(
                r2,
                tr!("接口协议", "API protocol"),
                None,
                proto_label,
                DropdownId::AiProtocol,
                true,
            );
            r2 += pt.row_h;

            let (ep_hint, model_hint, key_hint) = match cfg.ai_ocr_protocol.as_str() {
                "ollama" => (
                    tr!(
                        "例如 http://127.0.0.1:11434（支持填基础地址或 /api/chat）",
                        "e.g. http://127.0.0.1:11434 (base URL or /api/chat)"
                    ),
                    tr!(
                        "填写本机视觉模型名称（如 qwen2.5vl / llava）",
                        "Local vision model name (e.g. qwen2.5vl / llava)"
                    ),
                    tr!("本地 Ollama 通常可留空", "Usually empty for local Ollama"),
                ),
                "anthropic" => (
                    tr!(
                        "填写兼容 Anthropic Messages 协议的地址（如 .../v1/messages）",
                        "Anthropic Messages-compatible URL (e.g. .../v1/messages)"
                    ),
                    tr!(
                        "填写支持视觉输入的模型名称",
                        "Name of a model that accepts images"
                    ),
                    tr!(
                        "点击输入或粘贴 API Key",
                        "Click to type or paste the API key"
                    ),
                ),
                _ => (
                    tr!(
                        "填写 OpenAI 兼容地址（支持填 /v1 或 /v1/chat/completions）",
                        "OpenAI-compatible URL (/v1 or /v1/chat/completions)"
                    ),
                    tr!(
                        "填写支持视觉输入的模型名称",
                        "Name of a model that accepts images"
                    ),
                    tr!(
                        "点击输入或粘贴 API Key（本地接口可留空）",
                        "Click to type or paste the API key (optional for local)"
                    ),
                ),
            };

            ctx.input_row(
                r2,
                "API Endpoint",
                None,
                &cfg.ai_ocr_endpoint,
                ep_hint,
                false,
                InputId::AiOcrEndpoint,
                InputAccessory::None,
                true,
            );
            r2 += pt.row_h;
            ctx.input_row(
                r2,
                tr!("视觉模型名称", "Vision model name"),
                None,
                &cfg.ai_ocr_model,
                model_hint,
                false,
                InputId::AiOcrModel,
                InputAccessory::None,
                true,
            );
            r2 += pt.row_h;
            ctx.input_row(
                r2,
                "API Key",
                None,
                &cfg.ai_ocr_api_key,
                key_hint,
                !view.show_ai_api_key,
                InputId::AiOcrApiKey,
                InputAccessory::EyeToggle {
                    visible: view.show_ai_api_key,
                    id: ControlId::ToggleAiKeyVisibility,
                },
                true,
            );
            r2 += pt.row_h;

            let test_w = button_width(
                120.0,
                &[
                    tr!("正在测试...", "Testing..."),
                    tr!("测试 AI 连接", "Test connection"),
                ],
                s,
            );
            let test_rc = PhysicalRect::new(
                ctx.content_x + ctx.content_w - pt.card_pad_x - test_w,
                r2 + (pt.row_h - pt.btn_h) / 2,
                test_w as u32,
                pt.btn_h as u32,
            );
            let test_disabled = view.ai_testing || !engine_ready;
            let test_label = if view.ai_testing {
                tr!("正在测试...", "Testing...")
            } else {
                tr!("测试 AI 连接", "Test connection")
            };
            let lbl_w = fit_width(
                (88.0 * s).round() as i32,
                &[tr!("连接测试", "Connection")],
                TextStyle::UiBody,
                12.0,
                s,
            );
            ctx.texts.push(TextRun {
                x: ix,
                y: r2,
                width: lbl_w,
                height: pt.row_h,
                text: tr!("连接测试", "Connection").into(),
                style: TextStyle::UiBody,
                align: TextAlign::Left,
                color: ctx.palette.text_primary,
            });
            if view.ai_testing {
                let status_x = ix + lbl_w + (8.0 * s).round() as i32;
                ctx.texts.push(TextRun {
                    x: status_x,
                    y: r2,
                    width: (test_rc.x - status_x - (12.0 * s).round() as i32).max(60),
                    height: pt.row_h,
                    text: tr!("正在发送握手测试...", "Sending a test request...").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: ctx.palette.text_hint,
                });
            } else if let Some((ok, msg)) = view.ai_test_status {
                let status_x = ix + lbl_w + (8.0 * s).round() as i32;
                ctx.texts.push(TextRun {
                    x: status_x,
                    y: r2,
                    width: (test_rc.x - status_x - (12.0 * s).round() as i32).max(60),
                    height: pt.row_h,
                    text: msg.clone(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: if *ok {
                        ctx.palette.success_text
                    } else {
                        DANGER
                    },
                });
            }
            draw_modern_button_themed(
                ctx.surface,
                test_rc,
                test_label,
                ButtonStyle {
                    variant: ButtonVariant::Primary,
                    hovered: ctx.hovered == Some(ControlId::TestAiOcr),
                    disabled: test_disabled,
                },
                pt,
                &ctx.palette,
                ctx.texts,
            );
            if !test_disabled {
                ctx.hits.push(HitItem {
                    id: ControlId::TestAiOcr,
                    rect: test_rc,
                });
            }
            cy + c2_h
        }
        _ => cy,
    }
}
