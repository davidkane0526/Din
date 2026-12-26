//! 跨页搜索的索引与结果。

use super::super::controls::PageCtx;
use super::super::{ControlId, HitItem, SettingsTab};
use crate::controls::draw_panel_card_themed;
use crate::text::{TextAlign, TextRun, TextStyle};
use din_core::{trf, PhysicalRect, Tr};

/// 搜索索引条目：标题 + 说明 + 所属分页。新增设置项时同步登记，否则搜不到。
pub struct SearchEntry {
    pub tab: SettingsTab,
    pub title: Tr,
    pub desc: Tr,
}

pub const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("开机后自动启动 Din", "Start Din when Windows starts"),
        desc: Tr(
            "登录当前用户后自动运行 自启",
            "Runs after you sign in, autostart",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("启动时以管理员身份运行", "Run as administrator"),
        desc: Tr(
            "每次启动请求 UAC 授权 管理员 提权",
            "Asks for UAC approval at each start, admin",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("管理员开机自启动", "Start as administrator at sign-in"),
        desc: Tr(
            "计划任务 登录时免 UAC 管理员 自启",
            "Scheduled task, no UAC at sign-in, admin autostart",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("显示悬浮画笔图标", "Show the floating pen icon"),
        desc: Tr(
            "桌面边缘常驻画笔入口 悬浮",
            "Pen at the edge of the desktop",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("展开方向", "Opens as"),
        desc: Tr(
            "竖向工具坞 横向工具栏 悬浮画笔",
            "Vertical dock, horizontal toolbar, floating pen",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("截图历史保留条数", "Screenshot history limit"),
        desc: Tr("历史记录保留数量", "How many screenshots to keep"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("配置与数据目录", "Config and data folder"),
        desc: Tr(
            "存放配置 截图历史 日志 路径",
            "Config, screenshot history, logs, path",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("界面语言", "Display language"),
        desc: Tr("中文 英文 English 切换语言", "Chinese, English, 中文"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("主题", "Theme"),
        desc: Tr("浅色 深色 跟随系统 外观", "Light, dark, system, appearance"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质引擎状态", "Material status"),
        desc: Tr("材质激活状态", "Whether the material is active"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("浮起效果", "Raised popups"),
        desc: Tr(
            "菜单 对话框 提示 描边 阴影 立体",
            "Menus, dialogs, tooltips, outline, shadow, elevation",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("背景材质", "Background material"),
        desc: Tr(
            "桌面亚克力 常驻亚克力 持久亚克力 Mica 云母 高斯模糊 液态玻璃 Aero 毛玻璃 纯透明 纯色",
            "Desktop acrylic, persistent acrylic, Mica, Gaussian blur, liquid glass, Aero, solid color",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("强调色", "Accent color"),
        desc: Tr(
            "色调 中性 冷灰 石墨 靛蓝 青绿 琥珀 玫瑰",
            "Neutral, slate, graphite, indigo, teal, amber, rose",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("模糊强度", "Blur strength"),
        desc: Tr("材质模糊", "Material blur"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质不透明度", "Material opacity"),
        desc: Tr("蒙版浓度 透明度", "Mask strength, transparency"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("染色强度", "Tint amount"),
        desc: Tr::same("Tint"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("叠层浓度", "Overlay strength"),
        desc: Tr::same("Overlay"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("色彩饱和度", "Color saturation"),
        desc: Tr::same("Saturation"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("画面亮度", "Brightness"),
        desc: Tr::same("Brightness"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("系统亮度", "System luminosity"),
        desc: Tr::same("Luminosity"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("材质厚度", "Material thickness"),
        desc: Tr(
            "超薄 薄 标准 厚 亚克力",
            "Thinnest, thin, normal, thick, acrylic",
        ),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("强调色浓度", "Accent color strength"),
        desc: Tr("着色 色调浓度", "Color, tint"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("底色浓度", "Surface color strength"),
        desc: Tr("叠加 卡片底色 发灰", "Overlay, fill, graying"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("阴影强度", "Shadow strength"),
        desc: Tr::same("Shadow"),
    },
    SearchEntry {
        tab: SettingsTab::System,
        title: Tr("混合策略", "Blending"),
        desc: Tr(
            "多层合成 单层直出 校准亚克力 Blend",
            "Layered, single layer, calibrated, blend",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("显示快捷键提示卡", "Show the shortcut card"),
        desc: Tr(
            "唤起截图时屏幕角落提示",
            "Hint in a screen corner while capturing",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("默认元素吸附模式", "Snap to by default"),
        desc: Tr(
            "智能最小元素 仅顶层窗口 吸附",
            "Smallest element, windows only, snapping",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("边框样式", "Border style"),
        desc: Tr("蓝光晕 极简灰影 贴图", "Blue glow, subtle gray, pin"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕颜色", "Glow color"),
        desc: Tr(
            "蓝色 青色 紫色 粉色 橙色 绿色 白色 贴图",
            "Blue, cyan, purple, pink, orange, green, white, pin",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕粗细", "Glow width"),
        desc: Tr("贴图光晕", "Pin glow"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕亮度", "Glow brightness"),
        desc: Tr("贴图光晕", "Pin glow"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("光晕显示", "Show glow"),
        desc: Tr("始终显示 悬停时显示 贴图", "Always, on hover, pin"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("双击贴图操作", "Double-click a pin to"),
        desc: Tr(
            "关闭贴图 还原原始尺寸",
            "Close the pin, restore original size",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("新建贴图时默认窗口置顶", "Keep new pins on top"),
        desc: Tr("贴图置顶", "Pin on top"),
    },
    SearchEntry {
        tab: SettingsTab::Capture,
        title: Tr("重启后恢复贴图", "Restore pins after a restart"),
        desc: Tr("退出 更新 重新打开", "Exit, update, reopen"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("自定义快捷色板", "Quick colors"),
        desc: Tr("标注颜色 色板", "Annotation colors, palette"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("线条粗细", "Line width"),
        desc: Tr(
            "默认画笔与图形线宽 标注",
            "Default for pen and shapes, annotation",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("默认文本标注字号", "Default text size"),
        desc: Tr("文字大小 标注", "Font size, annotation"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("矩形默认圆角半径", "Default rectangle corner radius"),
        desc: Tr("标注形状圆角", "Corner radius of shapes"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("文字描边", "Text outline"),
        desc: Tr("文本标注描边", "Outline for text annotations"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("默认水印文案", "Watermark text"),
        desc: Tr("平铺水印文字", "Text of the tiled watermark"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("水印倾斜角度", "Watermark angle"),
        desc: Tr("平铺水印", "Tiled watermark"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("水印不透明度", "Watermark opacity"),
        desc: Tr("平铺水印透明度", "Tiled watermark transparency"),
    },
    SearchEntry {
        tab: SettingsTab::Annotation,
        title: Tr("恢复标注默认参数", "Reset annotation defaults"),
        desc: Tr("重置标注偏好", "Reset annotation"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("自动保存", "Auto-save"),
        desc: Tr(
            "截图复制或贴图时自动保存 PNG",
            "Saves a PNG when you copy or pin a screenshot",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("默认保存目录", "Default save folder"),
        desc: Tr("保存路径 文件夹", "Save path, folder"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("文件命名格式", "File name format"),
        desc: Tr("日期时间 Unix 时间戳", "Date and time, Unix timestamp"),
    },
    SearchEntry {
        tab: SettingsTab::Save,
        title: Tr("文件名前缀", "File name prefix"),
        desc: Tr("命名前缀 示例", "Name prefix, example"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("默认文字识别引擎", "Default OCR engine"),
        desc: Tr(
            "本地 OCR Windows 原生 PP-OCR AI 多模态",
            "Local OCR, Windows, PP-OCR, AI vision",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr(
            "失败时回退到 Windows OCR",
            "Fall back to Windows OCR on failure",
        ),
        desc: Tr("引擎不可用时回退", "Used when the engine isn't available"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("翻译方式", "Translation"),
        desc: Tr("在线翻译 AI 翻译插件", "Web, AI or a plugin"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("识别与翻译插件", "OCR and translation plugins"),
        desc: Tr("插件文件夹 扩展", "Plugin folder, extensions"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("当前引擎状态", "Engine status"),
        desc: Tr("OCR 就绪状态", "Whether OCR is ready"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr(
            "扫描本机 OCR 组件与运行库",
            "Look for OCR components on this PC",
        ),
        desc: Tr("自动检测路径 本地 OCR", "Detect paths, local OCR"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("桥接程序路径", "Bridge program path"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("OCR 组件路径", "OCR component path"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("运行库目录", "Runtime folder"),
        desc: Tr("本地 OCR 路径", "Local OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("推理子进程路径", "Worker program path"),
        desc: Tr("PP-OCR 路径", "PP-OCR path"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("模型目录路径", "Model folder"),
        desc: Tr("PP-OCR 模型", "PP-OCR models"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("接口协议", "API protocol"),
        desc: Tr::same("OpenAI Ollama Anthropic AI OCR"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr::same("API Endpoint"),
        desc: Tr("AI OCR 接口地址", "AI OCR address"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("视觉模型名称", "Vision model name"),
        desc: Tr("AI OCR 模型", "AI OCR model"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr::same("API Key"),
        desc: Tr("AI OCR 密钥", "AI OCR key"),
    },
    SearchEntry {
        tab: SettingsTab::Ocr,
        title: Tr("连接测试", "Connection"),
        desc: Tr("测试 AI 连接", "Test connection"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("全局唤起截图", "Start a capture"),
        desc: Tr("全局快捷键 热键", "Global shortcut, hotkey"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("附加截图快捷键", "Extra capture shortcuts"),
        desc: Tr("添加自定义截图快捷键", "Add your own capture shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("一键框选复制到剪贴板", "Select and copy to clipboard"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("剪贴板一键贴图", "Pin the clipboard"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("隐藏 / 显示全部贴图", "Hide / show all pins"),
        desc: Tr("全局快捷键", "Global shortcuts"),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("屏幕画笔", "Screen pen"),
        desc: Tr(
            "白板 聚光灯 全局快捷键",
            "Whiteboard, spotlight, global shortcut",
        ),
    },
    SearchEntry {
        tab: SettingsTab::Shortcuts,
        title: Tr("内置快捷键参考", "Built-in shortcut list"),
        desc: Tr(
            "截图 标注 贴图快捷键表",
            "Shortcuts for capture, annotation and pins",
        ),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("导出当前配置", "Export current config"),
        desc: Tr("备份导出 AI Key", "Backup, export, AI key"),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("导入配置文件", "Import a config file"),
        desc: Tr("备份导入", "Backup, import"),
    },
    SearchEntry {
        tab: SettingsTab::ConfigMigration,
        title: Tr("恢复全部默认设置", "Restore all default settings"),
        desc: Tr("重置默认", "Reset to defaults"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("启动时自动检查更新", "Check for updates at startup"),
        desc: Tr("自动更新提醒", "Update reminders"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("更新通道", "Update channel"),
        desc: Tr("稳定版 测试版", "Stable, beta"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("版本更新", "Updates"),
        desc: Tr("检查更新 立即更新", "Check for updates, update now"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("项目主页", "Project page"),
        desc: Tr("访问 GitHub 源码", "GitHub source code"),
    },
    SearchEntry {
        tab: SettingsTab::About,
        title: Tr("诊断与排错", "Diagnostics"),
        desc: Tr("导出诊断日志", "Export diagnostic log"),
    },
];

/// 跨页搜索结果：按标题/说明/关键词过滤，点击结果跳到对应分页。
pub fn render_search_results(ctx: &mut PageCtx<'_, '_>, query: &str, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let q = query.to_ascii_lowercase();
    let matches: Vec<&SearchEntry> = SEARCH_INDEX
        .iter()
        .filter(|e| {
            // 两种语言都能搜到，切换界面语言后不用重新记关键词。
            [e.title.0, e.title.1, e.desc.0, e.desc.1, e.tab.label()]
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(&q))
        })
        .collect();
    if matches.is_empty() {
        ctx.texts.push(TextRun {
            x: ctx.content_x + (4.0 * s).round() as i32,
            y: cy,
            width: ctx.content_w,
            height: pt.row_h,
            text: trf!(
                "没有与「{query}」相关的设置项",
                "No settings match \"{query}\""
            ),
            style: TextStyle::UiBody,
            align: TextAlign::Left,
            color: ctx.palette.text_muted,
        });
        return cy + pt.row_h;
    }
    let card_h = pt.card_pad_y * 2 + pt.row_h * matches.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    for (i, entry) in matches.iter().enumerate() {
        let row_rc = PhysicalRect::new(ctx.inner_x(), ry, ctx.inner_w() as u32, pt.row_h as u32);
        if ctx.hovered == Some(ControlId::SearchResult(entry.tab)) {
            // 同分页多条结果 hover 时整组高亮，提示点击去向。
            ctx.surface
                .fill_rounded_rect(row_rc, 8.0 * s, ctx.palette.hover);
        }
        let tab_w = (110.0 * s).round() as i32;
        ctx.row_label(
            ry,
            (ctx.inner_w() - tab_w - (12.0 * s).round() as i32).max(80),
            entry.title.text(),
            Some(entry.desc.text()),
        );
        ctx.texts.push(TextRun {
            x: ctx.content_x + ctx.content_w - pt.card_pad_x - tab_w,
            y: ry,
            width: tab_w,
            height: pt.row_h,
            text: format!("{} ›", entry.tab.label()),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: ctx.palette.text_hint,
        });
        ctx.hits.push(HitItem {
            id: ControlId::SearchResult(entry.tab),
            rect: row_rc,
        });
        if i + 1 < matches.len() {
            ctx.draw_row_divider(ry, pt.row_h);
        }
        ry += pt.row_h;
    }
    cy + card_h
}
