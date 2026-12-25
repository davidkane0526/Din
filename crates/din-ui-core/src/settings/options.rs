//! 设置页各下拉、滑杆与分段控件的可选档位。

use crate::update::UpdateChannel;
use din_core::{Plugin, PluginKind, Tr};

use crate::config::AppConfig;

pub const AI_PROTOCOL_OPTIONS: [(&str, Tr); 3] = [
    ("openai", Tr("OpenAI 兼容协议", "OpenAI-compatible")),
    ("ollama", Tr("Ollama 原生协议", "Ollama native")),
    ("anthropic", Tr("Anthropic 协议", "Anthropic")),
];

pub const HISTORY_LIMIT_OPTIONS: [(usize, Tr); 4] = [
    (20, Tr("保留 20 条", "Keep 20")),
    (50, Tr("保留 50 条", "Keep 50")),
    (100, Tr("保留 100 条", "Keep 100")),
    (200, Tr("保留 200 条", "Keep 200")),
];

pub const FLOATING_DOCK_LAYOUT_OPTIONS: [(&str, Tr); 2] = [
    ("vertical", Tr("竖向工具坞", "Vertical dock")),
    ("horizontal", Tr("横向工具栏", "Horizontal toolbar")),
];

pub const MATERIAL_KIND_OPTIONS: [(&str, Tr); 9] = [
    ("desktop_acrylic", Tr("桌面亚克力", "Desktop acrylic")),
    ("mica", Tr("云母", "Mica")),
    ("mica_alt", Tr("云母 Alt", "Mica Alt")),
    ("persistent_acrylic", Tr("常驻亚克力", "Persistent acrylic")),
    ("gaussian_blur", Tr("高斯模糊", "Gaussian blur")),
    ("liquid_glass", Tr("液态玻璃", "Liquid glass")),
    ("aero", Tr("Aero 玻璃", "Aero glass")),
    ("alpha", Tr("纯透明", "Transparent")),
    ("solid", Tr("纯色", "Solid color")),
];

pub const MATERIAL_TINT_OPTIONS: [(&str, Tr); 7] = [
    ("auto", Tr("中性", "Neutral")),
    ("slate", Tr("冷灰", "Slate")),
    ("graphite", Tr("石墨", "Graphite")),
    ("indigo", Tr("靛蓝", "Indigo")),
    ("teal", Tr("青绿", "Teal")),
    ("amber", Tr("琥珀", "Amber")),
    ("rose", Tr("玫瑰", "Rose")),
];

pub fn language_index(cfg: &AppConfig) -> usize {
    LANGUAGE_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.language)
        .unwrap_or(0)
}

/// 语言名各用自己的文字写，切到看不懂的语言也能认出来换回去。
pub const LANGUAGE_OPTIONS: [(&str, Tr); 3] = [
    ("system", Tr("跟随系统", "System")),
    ("zh", Tr::same("中文")),
    ("en", Tr::same("English")),
];

pub const THEME_MODE_OPTIONS: [(&str, Tr); 3] = [
    ("light", Tr("浅色", "Light")),
    ("dark", Tr("深色", "Dark")),
    ("system", Tr("跟随系统", "System")),
];

pub const MATERIAL_BLUR_OPTIONS: [(u32, &str); 8] = [
    (6, "6"),
    (12, "12"),
    (20, "20"),
    (28, "28"),
    (40, "40"),
    (56, "56"),
    (72, "72"),
    (96, "96"),
];

pub const MATERIAL_OPACITY_OPTIONS: [(u32, &str); 8] = [
    (25, "25%"),
    (35, "35%"),
    (45, "45%"),
    (55, "55%"),
    (68, "68%"),
    (75, "75%"),
    (82, "82%"),
    (90, "90%"),
];

pub const MATERIAL_TINT_STRENGTH_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (8, "8%"),
    (14, "14%"),
    (24, "24%"),
    (40, "40%"),
    (65, "65%"),
    (85, "85%"),
];

pub const MATERIAL_OVERLAY_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (12, "12%"),
    (24, "24%"),
    (36, "36%"),
    (50, "50%"),
    (70, "70%"),
    (90, "90%"),
];

pub const MATERIAL_SATURATION_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (60, "60%"),
    (100, "100%"),
    (115, "115%"),
    (135, "135%"),
    (165, "165%"),
    (200, "200%"),
];

pub const MATERIAL_BRIGHTNESS_OPTIONS: [(u32, &str); 7] = [
    (60, "60%"),
    (80, "80%"),
    (100, "100%"),
    (115, "115%"),
    (135, "135%"),
    (165, "165%"),
    (200, "200%"),
];

/// 80 是浅色主题默认值（v0.6.20 起），必须是一个档位，否则滑杆会停在最左。
pub const MATERIAL_LUMINOSITY_OPTIONS: [(u32, &str); 7] = [
    (20, "20%"),
    (40, "40%"),
    (65, "65%"),
    (72, "72%"),
    (80, "80%"),
    (85, "85%"),
    (100, "100%"),
];

pub const MATERIAL_SHADOW_OPTIONS: [(u32, &str); 6] = [
    (0, "0%"),
    (15, "15%"),
    (30, "30%"),
    (50, "50%"),
    (75, "75%"),
    (100, "100%"),
];

pub const MATERIAL_EDGE_THICKNESS_OPTIONS: [(u32, Tr); 8] = [
    (0, Tr("关", "Off")),
    (2, Tr::same("2 DIP")),
    (3, Tr::same("3 DIP")),
    (4, Tr::same("4 DIP")),
    (6, Tr::same("6 DIP")),
    (8, Tr::same("8 DIP")),
    (12, Tr::same("12 DIP")),
    (16, Tr::same("16 DIP")),
];

/// 材质厚度：四个名称对应 DKMaterial 的预设档位。
pub const MATERIAL_STYLE_THICKNESS_OPTIONS: [(u32, Tr); 7] = [
    (0, Tr("超薄", "Thinnest")),
    (17, Tr::same("17%")),
    (33, Tr("薄", "Thin")),
    (50, Tr::same("50%")),
    (67, Tr("标准", "Normal")),
    (83, Tr::same("83%")),
    (100, Tr("厚", "Thick")),
];

/// 强调色浓度与底色浓度共用的档位。
pub const MATERIAL_STYLE_PERCENT_OPTIONS: [(u32, Tr); 9] = [
    (0, Tr("关", "Off")),
    (10, Tr::same("10%")),
    (20, Tr::same("20%")),
    (30, Tr::same("30%")),
    (40, Tr::same("40%")),
    (50, Tr::same("50%")),
    (60, Tr::same("60%")),
    (80, Tr::same("80%")),
    (100, Tr::same("100%")),
];

/// 当前材质下真正起作用的参数；其余参数不在设置页显示（取值仍保留在配置里）。
///
/// 依据 DKMaterial 的 `backendParamSpec`。Mica、Aero 的悬浮窗口实际使用桌面亚克力
/// ，所以亚克力参数对它们仍然有效。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaterialRows {
    /// 色调与材质不透明度。
    pub base: bool,
    /// 材质厚度与底色浓度：桌面亚克力、常驻亚克力的参数。
    pub style: bool,
    /// 强调色浓度，强调色为「自动」时不着色。
    pub style_accent: bool,
    /// 模糊、饱和度、亮度：液态玻璃与高斯模糊没有材质厚度，仍单独调节。
    pub optics: bool,
    /// 染色与叠层，Aero 主窗口也用。
    pub tinting: bool,
    pub luminosity: bool,
    /// 阴影、玻璃厚度。
    pub shape: bool,
    /// 光照方向与边缘高光，厚度为 0 时没有边可照。
    pub edge_light: bool,
    pub blend: bool,
}

impl MaterialRows {
    pub fn of(set: &crate::config::MaterialSet<'_>) -> Self {
        let kind = set.kind;
        let style = crate::appearance::uses_style(din_core::MaterialKind::from_key(kind));
        let optics = matches!(kind, "liquid_glass" | "gaussian_blur");
        let shape = !matches!(kind, "alpha" | "solid" | "gaussian_blur");
        Self {
            base: kind != "solid",
            style,
            style_accent: style && set.tint != "auto",
            optics,
            tinting: optics || kind == "aero",
            // DKMaterial 不支持高斯模糊，由截图浮层的软件模糊绘制，会用到系统亮度。
            luminosity: kind == "gaussian_blur",
            shape,
            edge_light: shape && set.edge_thickness > 0,
            // 悬浮窗口固定单层直出，其余材质的主窗口不读混合策略。
            blend: matches!(kind, "liquid_glass" | "aero"),
        }
    }

    pub fn count(&self) -> i32 {
        1 + 2 * i32::from(self.base)
            + 2 * i32::from(self.style)
            + i32::from(self.style_accent)
            + 3 * i32::from(self.optics)
            + 2 * i32::from(self.tinting)
            + i32::from(self.luminosity)
            + 2 * i32::from(self.shape)
            + 2 * i32::from(self.edge_light)
            + i32::from(self.blend)
    }
}

/// 光照方向：滑杆从正上方顺时针转一圈。
pub const MATERIAL_EDGE_LIGHT_OPTIONS: [(u32, Tr); 8] = [
    (0, Tr("上方", "Top")),
    (45, Tr("右上", "Top right")),
    (90, Tr("右侧", "Right")),
    (135, Tr("右下", "Bottom right")),
    (180, Tr("下方", "Bottom")),
    (225, Tr("左下", "Bottom left")),
    (270, Tr("左侧", "Left")),
    (315, Tr("左上", "Top left")),
];

pub const MATERIAL_EDGE_INTENSITY_OPTIONS: [(u32, &str); 7] = [
    (25, "25%"),
    (50, "50%"),
    (75, "75%"),
    (100, "100%"),
    (125, "125%"),
    (150, "150%"),
    (200, "200%"),
];

pub const MATERIAL_BLEND_POLICY_OPTIONS: [(&str, Tr); 3] = [
    ("multi_layer", Tr("多层合成", "Layered")),
    ("single_layer", Tr("单层直出", "Single layer")),
    ("calibrated_acrylic", Tr("校准亚克力", "Calibrated")),
];

pub const SNAP_MODE_OPTIONS: [(bool, Tr); 2] = [
    (false, Tr("智能最小元素", "Smallest element")),
    (true, Tr("仅检测顶层窗口", "Windows only")),
];

pub const PIN_CARD_STYLE_OPTIONS: [(&str, Tr); 2] = [
    ("elevated", Tr("蓝光晕", "Blue glow")),
    ("minimal", Tr("极简灰影", "Subtle gray")),
];

pub const PIN_GLOW_COLOR_OPTIONS: [(&str, Tr); 7] = [
    ("blue", Tr("蓝色", "Blue")),
    ("cyan", Tr("青色", "Cyan")),
    ("purple", Tr("紫色", "Purple")),
    ("pink", Tr("粉色", "Pink")),
    ("orange", Tr("橙色", "Orange")),
    ("green", Tr("绿色", "Green")),
    ("white", Tr("白色", "White")),
];

pub const PIN_GLOW_THICKNESS_OPTIONS: [(u32, Tr); 4] = [
    (60, Tr("细", "Thin")),
    (100, Tr("标准", "Normal")),
    (150, Tr("粗", "Thick")),
    (200, Tr("特粗", "Extra thick")),
];

pub const PIN_GLOW_BRIGHTNESS_OPTIONS: [(u32, Tr); 5] = [
    (50, Tr("柔和", "Soft")),
    (75, Tr("偏柔和", "Softer")),
    (100, Tr("标准", "Normal")),
    (125, Tr("明亮", "Bright")),
    (150, Tr("醒目", "Vivid")),
];

pub const PIN_GLOW_DISPLAY_OPTIONS: [(&str, Tr); 2] = [
    ("always", Tr("始终显示", "Always")),
    ("hover", Tr("悬停时", "On hover")),
];

pub const PIN_DBLCLK_OPTIONS: [(&str, Tr); 3] = [
    ("close", Tr("关闭贴图", "Close the pin")),
    ("reset", Tr("还原原始尺寸", "Restore original size")),
    ("none", Tr("无动作", "Do nothing")),
];

/// 更新通道选项。
pub const UPDATE_CHANNEL_OPTIONS: [(UpdateChannel, Tr); 2] = [
    (UpdateChannel::Stable, Tr("稳定版", "Stable")),
    (UpdateChannel::Beta, Tr("测试版", "Beta")),
];

pub fn update_channel_index(cfg: &AppConfig) -> usize {
    UPDATE_CHANNEL_OPTIONS
        .iter()
        .position(|(channel, _)| *channel == cfg.update_channel)
        .unwrap_or(0)
}

pub const SAVE_NAME_FORMAT_OPTIONS: [(&str, Tr); 2] = [
    ("datetime", Tr("日期时间", "Date and time")),
    ("timestamp", Tr("Unix 时间戳", "Unix timestamp")),
];

pub const ANNO_THICKNESS_OPTIONS: [(u32, &str); 5] = [
    (2, "2 px"),
    (4, "4 px"),
    (6, "6 px"),
    (10, "10 px"),
    (16, "16 px"),
];

pub const ANNO_TEXT_SIZE_OPTIONS: [(u32, &str); 5] = [
    (16, "16 px"),
    (22, "22 px"),
    (36, "36 px"),
    (50, "50 px"),
    (64, "64 px"),
];

pub const ANNO_CORNER_RADIUS_OPTIONS: [(u32, &str); 4] =
    [(0, "0 px"), (6, "6 px"), (12, "12 px"), (24, "24 px")];

pub const WATERMARK_ANGLE_OPTIONS: [(i32, &str); 4] =
    [(-30, "-30°"), (-45, "-45°"), (0, "0°"), (30, "30°")];

pub const WATERMARK_OPACITY_OPTIONS: [(u8, &str); 4] =
    [(15, "15%"), (28, "28%"), (45, "45%"), (65, "65%")];

pub const OCR_OPTIONS: [(&str, Tr); 4] = [
    ("local", Tr("本地 OCR", "Local OCR")),
    ("windows", Tr("Windows 原生 OCR", "Windows OCR")),
    ("pp_ocr", Tr("PP-OCR 离线引擎", "PP-OCR offline engine")),
    ("ai", Tr("AI 多模态 OCR", "AI vision OCR")),
];

const TRANSLATE_OPTIONS: [(&str, Tr); 1] = [("", Tr("自动（在线或 AI）", "Automatic (web or AI)"))];

/// 内置的几个，后面接上装好的插件。
fn with_plugins<'a>(
    built_in: &[(&'a str, Tr)],
    plugins: &'a [Plugin],
    kind: PluginKind,
) -> Vec<(&'a str, &'a str)> {
    let own = built_in.iter().map(|(k, l)| (*k, l.text()));
    let more = plugins.iter().filter(|p| p.kind == kind);
    own.chain(more.map(|p| (p.key.as_str(), p.name())))
        .collect()
}

pub fn ocr_options(plugins: &[Plugin]) -> Vec<(&str, &str)> {
    with_plugins(&OCR_OPTIONS, plugins, PluginKind::Ocr)
}

pub fn translate_options(plugins: &[Plugin]) -> Vec<(&str, &str)> {
    with_plugins(&TRANSLATE_OPTIONS, plugins, PluginKind::Translate)
}
