//! 现代化自绘设置中心窗口模块。
//!
//! 职责划分：
//! - `mod.rs`：窗口生命周期、Win32 消息循环、滚动条拖拽、热键录制、定时器（提示淡出与重置二次确认）、
//!   模态文件/目录浏览与配置导入导出调度，以及单行原生 `EDIT` 子类化；
//! - [`controls`]：复选框/下拉/输入框/只读路径预览公共表单控件、吸顶标题栏、现代半透明滚动条与下拉浮层绘制；
//! - [`pages`]：8 个侧边栏分页（系统、截图与贴图、标注、保存、文字识别、快捷键、配置迁移、关于）的内容布局与绘制。

mod controls;
mod pages;

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use din_core::{tr, trf, PhysicalPoint, PhysicalRect, Rgba, Tr};
use din_ocr::{detect_local_ocr_paths, AiVisionOcrEngine};
use din_platform::{
    format_hotkey, parse_hotkey, pick_file_dialog, pick_folder_dialog, save_file_dialog,
    PlatformError, SurfaceRole, DEFAULT_CAPTURE_HOTKEY, DEFAULT_PIN_HOTKEY,
    DEFAULT_QUICK_COPY_HOTKEY, DEFAULT_SCREEN_DRAW_HOTKEY, DEFAULT_TOGGLE_PINS_HOTKEY,
    MAX_EXTRA_CAPTURE_HOTKEYS,
};
use tracing::{error, info};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, GetStockObject,
    InvalidateRect, SetBkColor, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::Ime::ImmGetVirtualKey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MapVirtualKeyW, ReleaseCapture, SetCapture, SetFocus, MAPVK_VSC_TO_VK, VK_CONTROL,
    VK_ESCAPE, VK_MENU, VK_PROCESSKEY, VK_RETURN, VK_SHIFT, VK_SNAPSHOT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallWindowProcW, CreateWindowExW, DefWindowProcW, GetClientRect, GetParent,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IsIconic, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, CS_HREDRAW, CS_VREDRAW, EN_CHANGE,
    EN_KILLFOCUS, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, HTCLIENT, HWND_NOTOPMOST,
    HWND_TOPMOST, MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SW_HIDE, SW_RESTORE, SW_SHOW, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_PRINTCLIENT, WM_SETCURSOR, WM_SETFONT, WM_SIZE,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_USER, WNDCLASSW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN,
    WS_OVERLAPPEDWINDOW,
};

use crate::canvas::COLOR_PALETTE;
use crate::config::{apply_auto_start, AnnotationPrefs, AppConfig, DataDirSwitchOutcome};
use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_overlay_mode, mouse_point,
    track_mouse_leave, window_scale_factor, CursorKind, WM_MOUSELEAVE,
};
use crate::icons::{draw_settings_icon, SettingsIconKind};
use crate::material_host::{
    active_palette, flush_composition, set_active_config, MaterialConfig, WindowMaterial,
};
use crate::render::Surface;
use crate::text::FontSet;
use crate::theme::PanelTheme;
use crate::updater::{
    cached_available_update, check_latest_release, download_and_install,
    set_cached_available_update, sync_cached_from_check_result, DownloadProgress,
    UpdateCheckResult,
};

use self::controls::{draw_overlay_layer, OverlaySnapshot, PageCtx};
use self::pages::{render_active_tab, TabView};

const SETTINGS_CLASS: windows::core::PCWSTR = w!("Din.SettingsWindow");
const WM_AI_TEST_DONE: u32 = WM_USER + 61;
const WM_ADMIN_AUTOSTART_DONE: u32 = WM_USER + 62;
/// 设置页内检查更新导致新版本状态变化时，通知主控制器刷新托盘提示。
pub const WM_UPDATE_STATE_CHANGED: u32 = WM_USER + 142;
const TIMER_UPDATE: usize = 103;
/// 更新进行中的轮询间隔，同时驱动按钮内的进度动画。
const UPDATE_TICK_MS: u32 = 33;
const TIMER_ENSURE_VISIBLE: usize = 104;
const EM_SETSEL: u32 = 0x00B1;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const TIMER_NOTICE_HIDE: usize = 101;
const TIMER_RESET_CONFIRM: usize = 102;
const NOTICE_DURATION_MS: u32 = 3500;
const RESET_CONFIRM_DURATION_MS: u32 = 3500;

/// 更新按钮内的进度动画；位置均为占按钮宽度的比例。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct UpdateAnim {
    /// 已知总大小时，平滑追赶真实下载进度的填充量。
    fill: f32,
    /// 总大小未知（检查中、刚开始下载）时流光的循环位置。
    phase: f32,
    determinate: bool,
}

impl UpdateAnim {
    const BAND: f32 = 0.7;

    fn tick(&mut self, target: Option<f32>) {
        self.determinate = target.is_some();
        match target {
            Some(t) => self.fill += (t.clamp(0.0, 1.0) - self.fill) * 0.25,
            None => self.phase = (self.phase + 0.025) % 1.0,
        }
    }

    pub(super) fn flowing(&self) -> bool {
        !self.determinate
    }

    /// 当前高亮区间的左右端，可能超出 0..1，由绘制端裁切。
    pub(super) fn span(&self) -> (f32, f32) {
        if self.determinate {
            (0.0, self.fill)
        } else {
            let start = self.phase * (1.0 + Self::BAND) - Self::BAND;
            (start, start + Self::BAND)
        }
    }
}

enum UpdateEvent {
    Checked(UpdateCheckResult),
    AutoInstalling { latest: String, url: String },
    Progress(DownloadProgress),
    Installed(Result<(), String>),
}

pub(super) const AI_PROTOCOL_OPTIONS: [(&str, Tr); 3] = [
    ("openai", Tr("OpenAI 兼容协议", "OpenAI-compatible")),
    ("ollama", Tr("Ollama 原生协议", "Ollama native")),
    ("anthropic", Tr("Anthropic 协议", "Anthropic")),
];

pub(super) const HISTORY_LIMIT_OPTIONS: [(usize, Tr); 4] = [
    (20, Tr("保留 20 条", "Keep 20")),
    (50, Tr("保留 50 条", "Keep 50")),
    (100, Tr("保留 100 条", "Keep 100")),
    (200, Tr("保留 200 条", "Keep 200")),
];

pub(super) const FLOATING_DOCK_LAYOUT_OPTIONS: [(&str, Tr); 2] = [
    ("vertical", Tr("竖向工具坞", "Vertical dock")),
    ("horizontal", Tr("横向工具栏", "Horizontal toolbar")),
];

pub(super) const MATERIAL_KIND_OPTIONS: [(&str, Tr); 9] = [
    ("desktop_acrylic", Tr("桌面亚克力", "Desktop acrylic")),
    ("mica", Tr("Mica 云母", "Mica")),
    ("mica_alt", Tr("Mica Alt 深层云母", "Mica Alt")),
    ("persistent_acrylic", Tr("持久亚克力", "Persistent acrylic")),
    ("gaussian_blur", Tr("高斯模糊", "Gaussian blur")),
    ("liquid_glass", Tr("光学液态玻璃", "Liquid glass")),
    ("aero", Tr("Aero 毛玻璃", "Aero glass")),
    ("alpha", Tr("透明混合", "Transparent")),
    ("solid", Tr("纯色", "Solid color")),
];

pub(super) const MATERIAL_TINT_OPTIONS: [(&str, Tr); 7] = [
    ("auto", Tr("中性", "Neutral")),
    ("slate", Tr("冷灰", "Slate")),
    ("graphite", Tr("石墨", "Graphite")),
    ("indigo", Tr("靛蓝", "Indigo")),
    ("teal", Tr("青绿", "Teal")),
    ("amber", Tr("琥珀", "Amber")),
    ("rose", Tr("玫瑰", "Rose")),
];

pub(super) fn language_index(cfg: &AppConfig) -> usize {
    LANGUAGE_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.language)
        .unwrap_or(0)
}

/// 语言名各用自己的文字写，切到看不懂的语言也能认出来换回去。
pub(super) const LANGUAGE_OPTIONS: [(&str, Tr); 3] = [
    ("system", Tr("跟随系统", "System")),
    ("zh", Tr::same("中文")),
    ("en", Tr::same("English")),
];

pub(super) const THEME_MODE_OPTIONS: [(&str, Tr); 3] = [
    ("light", Tr("浅色", "Light")),
    ("dark", Tr("深色", "Dark")),
    ("system", Tr("跟随系统", "System")),
];

pub(super) const MATERIAL_BLUR_OPTIONS: [(u32, &str); 8] = [
    (6, "6"),
    (12, "12"),
    (20, "20"),
    (28, "28"),
    (40, "40"),
    (56, "56"),
    (72, "72"),
    (96, "96"),
];

pub(super) const MATERIAL_OPACITY_OPTIONS: [(u32, &str); 8] = [
    (25, "25%"),
    (35, "35%"),
    (45, "45%"),
    (55, "55%"),
    (68, "68%"),
    (75, "75%"),
    (82, "82%"),
    (90, "90%"),
];

pub(super) const MATERIAL_TINT_STRENGTH_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (8, "8%"),
    (14, "14%"),
    (24, "24%"),
    (40, "40%"),
    (65, "65%"),
    (85, "85%"),
];

pub(super) const MATERIAL_OVERLAY_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (12, "12%"),
    (24, "24%"),
    (36, "36%"),
    (50, "50%"),
    (70, "70%"),
    (90, "90%"),
];

pub(super) const MATERIAL_SATURATION_OPTIONS: [(u32, &str); 7] = [
    (0, "0%"),
    (60, "60%"),
    (100, "100%"),
    (115, "115%"),
    (135, "135%"),
    (165, "165%"),
    (200, "200%"),
];

pub(super) const MATERIAL_BRIGHTNESS_OPTIONS: [(u32, &str); 7] = [
    (60, "60%"),
    (80, "80%"),
    (100, "100%"),
    (115, "115%"),
    (135, "135%"),
    (165, "165%"),
    (200, "200%"),
];

/// 80 是浅色主题默认值（v0.6.20 起），必须是一个档位，否则滑杆会停在最左。
pub(super) const MATERIAL_LUMINOSITY_OPTIONS: [(u32, &str); 7] = [
    (20, "20%"),
    (40, "40%"),
    (65, "65%"),
    (72, "72%"),
    (80, "80%"),
    (85, "85%"),
    (100, "100%"),
];

pub(super) const MATERIAL_CORNER_RADIUS_OPTIONS: [(u32, &str); 6] = [
    (0, "0 DIP"),
    (4, "4 DIP"),
    (8, "8 DIP"),
    (12, "12 DIP"),
    (16, "16 DIP"),
    (24, "24 DIP"),
];

pub(super) const MATERIAL_SHADOW_OPTIONS: [(u32, &str); 6] = [
    (0, "0%"),
    (15, "15%"),
    (30, "30%"),
    (50, "50%"),
    (75, "75%"),
    (100, "100%"),
];

pub(super) const MATERIAL_EDGE_THICKNESS_OPTIONS: [(u32, Tr); 8] = [
    (0, Tr("关", "Off")),
    (2, Tr::same("2 DIP")),
    (3, Tr::same("3 DIP")),
    (4, Tr::same("4 DIP")),
    (6, Tr::same("6 DIP")),
    (8, Tr::same("8 DIP")),
    (12, Tr::same("12 DIP")),
    (16, Tr::same("16 DIP")),
];

pub(super) const MATERIAL_STYLE_OPTIONS: [(bool, Tr); 2] =
    [(false, Tr("经典", "Classic")), (true, Tr("新样式", "New"))];

/// 新样式的厚度：四个名称对应 DKMaterial 的预设档位。
pub(super) const MATERIAL_STYLE_THICKNESS_OPTIONS: [(u32, Tr); 7] = [
    (0, Tr("超薄", "Thinnest")),
    (17, Tr::same("17%")),
    (33, Tr("薄", "Thin")),
    (50, Tr::same("50%")),
    (67, Tr("标准", "Normal")),
    (83, Tr::same("83%")),
    (100, Tr("厚", "Thick")),
];

/// 新样式的强调色浓度与卡片底色共用的档位。
pub(super) const MATERIAL_STYLE_PERCENT_OPTIONS: [(u32, Tr); 9] = [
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
/// （见 `WindowMaterial::effective_kind`），所以亚克力参数对它们仍然有效。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MaterialRows {
    /// 色调与材质不透明度。
    pub base: bool,
    pub style: bool,
    /// 新样式自己的参数。
    pub style_params: bool,
    pub style_accent: bool,
    /// 模糊、染色、叠层、饱和度、亮度。
    pub classic: bool,
    pub luminosity: bool,
    pub glass_tone: bool,
    /// 窗口圆角、阴影、玻璃厚度。
    pub shape: bool,
    /// 光照方向与边缘高光，厚度为 0 时没有边可照。
    pub edge_light: bool,
    pub blend: bool,
}

impl MaterialRows {
    pub fn of(set: &crate::config::MaterialSet<'_>) -> Self {
        let kind = set.kind;
        let style = crate::material_host::style_supported(kind);
        let new_style = style && set.style_new;
        let popup_acrylic = matches!(kind, "desktop_acrylic" | "mica" | "mica_alt" | "aero");
        let classic = !new_style && !matches!(kind, "alpha" | "solid");
        let shape = !matches!(kind, "alpha" | "solid" | "gaussian_blur");
        Self {
            base: kind != "solid",
            style,
            style_params: new_style,
            style_accent: new_style && set.tint != "auto",
            classic,
            // DKMaterial 不支持高斯模糊，由截图浮层的软件模糊绘制，会用到系统亮度。
            luminosity: classic && (popup_acrylic || kind == "gaussian_blur"),
            glass_tone: classic && (popup_acrylic || kind == "persistent_acrylic"),
            shape,
            edge_light: shape && set.edge_thickness > 0,
            // 悬浮窗口固定单层直出，Mica 主窗口由系统绘制，两者都不读混合策略。
            blend: classic && shape && !matches!(kind, "mica" | "mica_alt"),
        }
    }

    pub fn count(&self) -> i32 {
        1 + 2 * i32::from(self.base)
            + i32::from(self.style)
            + 2 * i32::from(self.style_params)
            + i32::from(self.style_accent)
            + 5 * i32::from(self.classic)
            + i32::from(self.luminosity)
            + i32::from(self.glass_tone)
            + 3 * i32::from(self.shape)
            + 2 * i32::from(self.edge_light)
            + i32::from(self.blend)
    }
}

/// 光照方向：滑杆从正上方顺时针转一圈。
pub(super) const MATERIAL_EDGE_LIGHT_OPTIONS: [(u32, Tr); 8] = [
    (0, Tr("上方", "Top")),
    (45, Tr("右上", "Top right")),
    (90, Tr("右侧", "Right")),
    (135, Tr("右下", "Bottom right")),
    (180, Tr("下方", "Bottom")),
    (225, Tr("左下", "Bottom left")),
    (270, Tr("左侧", "Left")),
    (315, Tr("左上", "Top left")),
];

pub(super) const MATERIAL_EDGE_INTENSITY_OPTIONS: [(u32, &str); 7] = [
    (25, "25%"),
    (50, "50%"),
    (75, "75%"),
    (100, "100%"),
    (125, "125%"),
    (150, "150%"),
    (200, "200%"),
];

/// 防发灰强度：浅色主题抬高黑底上的亮度（地板），深色主题压低白底上的亮度（天花板）；0 = 关。
pub(super) const MATERIAL_GLASS_TONE_OPTIONS: [(u32, Tr); 8] = [
    (0, Tr("关", "Off")),
    (20, Tr::same("20%")),
    (40, Tr::same("40%")),
    (50, Tr::same("50%")),
    (60, Tr::same("60%")),
    (70, Tr::same("70%")),
    (85, Tr::same("85%")),
    (100, Tr::same("100%")),
];

pub(super) const MATERIAL_BLEND_POLICY_OPTIONS: [(&str, Tr); 3] = [
    ("multi_layer", Tr("多层合成", "Layered")),
    ("single_layer", Tr("单层直出", "Single layer")),
    ("calibrated_acrylic", Tr("校准亚克力", "Calibrated")),
];

pub(super) const SNAP_MODE_OPTIONS: [(bool, Tr); 2] = [
    (false, Tr("智能最小元素", "Smallest element")),
    (true, Tr("仅检测顶层窗口", "Windows only")),
];

pub(super) const PIN_CARD_STYLE_OPTIONS: [(&str, Tr); 2] = [
    ("elevated", Tr("蓝光晕", "Blue glow")),
    ("minimal", Tr("极简灰影", "Subtle gray")),
];

pub(super) const PIN_GLOW_COLOR_OPTIONS: [(&str, Tr); 7] = [
    ("blue", Tr("蓝色", "Blue")),
    ("cyan", Tr("青色", "Cyan")),
    ("purple", Tr("紫色", "Purple")),
    ("pink", Tr("粉色", "Pink")),
    ("orange", Tr("橙色", "Orange")),
    ("green", Tr("绿色", "Green")),
    ("white", Tr("白色", "White")),
];

pub(super) const PIN_GLOW_THICKNESS_OPTIONS: [(u32, Tr); 4] = [
    (60, Tr("细", "Thin")),
    (100, Tr("标准", "Normal")),
    (150, Tr("粗", "Thick")),
    (200, Tr("特粗", "Extra thick")),
];

pub(super) const PIN_GLOW_BRIGHTNESS_OPTIONS: [(u32, Tr); 5] = [
    (50, Tr("柔和", "Soft")),
    (75, Tr("偏柔和", "Softer")),
    (100, Tr("标准", "Normal")),
    (125, Tr("明亮", "Bright")),
    (150, Tr("醒目", "Vivid")),
];

pub(super) const PIN_GLOW_DISPLAY_OPTIONS: [(&str, Tr); 2] = [
    ("always", Tr("始终显示", "Always")),
    ("hover", Tr("悬停时", "On hover")),
];

pub(super) const PIN_DBLCLK_OPTIONS: [(&str, Tr); 3] = [
    ("close", Tr("关闭贴图", "Close the pin")),
    ("reset", Tr("还原原始尺寸", "Restore original size")),
    ("none", Tr("无动作", "Do nothing")),
];

pub(super) const SAVE_NAME_FORMAT_OPTIONS: [(&str, Tr); 2] = [
    ("datetime", Tr("日期时间", "Date and time")),
    ("timestamp", Tr("Unix 时间戳", "Unix timestamp")),
];

pub(super) const ANNO_THICKNESS_OPTIONS: [(u32, &str); 5] = [
    (2, "2 px"),
    (4, "4 px"),
    (6, "6 px"),
    (10, "10 px"),
    (16, "16 px"),
];

pub(super) const ANNO_TEXT_SIZE_OPTIONS: [(u32, &str); 5] = [
    (16, "16 px"),
    (22, "22 px"),
    (36, "36 px"),
    (50, "50 px"),
    (64, "64 px"),
];

pub(super) const ANNO_CORNER_RADIUS_OPTIONS: [(u32, &str); 4] =
    [(0, "0 px"), (6, "6 px"), (12, "12 px"), (24, "24 px")];

pub(super) const WATERMARK_ANGLE_OPTIONS: [(i32, &str); 4] =
    [(-30, "-30°"), (-45, "-45°"), (0, "0°"), (30, "30°")];

pub(super) const WATERMARK_OPACITY_OPTIONS: [(u8, &str); 4] =
    [(15, "15%"), (28, "28%"), (45, "45%"), (65, "65%")];

pub(super) const OCR_OPTIONS: [(&str, Tr); 4] = [
    ("local", Tr("本地 OCR", "Local OCR")),
    ("windows", Tr("Windows 原生 OCR", "Windows OCR")),
    ("pp_ocr", Tr("PP-OCR 离线引擎", "PP-OCR offline engine")),
    ("ai", Tr("AI 多模态 OCR", "AI vision OCR")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoticeKind {
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsTab {
    System,
    Capture,
    Annotation,
    Save,
    Ocr,
    Shortcuts,
    ConfigMigration,
    About,
}

impl SettingsTab {
    const ALL: [Self; 8] = [
        Self::System,
        Self::Capture,
        Self::Annotation,
        Self::Save,
        Self::Ocr,
        Self::Shortcuts,
        Self::ConfigMigration,
        Self::About,
    ];

    /// 页标题下的一行描述（设计稿：页标题 + 描述 + 分组卡片）。
    pub(super) fn description(self) -> &'static str {
        match self {
            Self::System => tr!(
                "启动方式、权限与桌面悬浮画笔",
                "Startup, permissions and the floating pen"
            ),
            Self::Capture => tr!(
                "选区行为与桌面贴图外观",
                "Selection behavior and how pins look"
            ),
            Self::Annotation => tr!(
                "画笔、形状与文字的默认样式",
                "Default styles for pen, shapes and text"
            ),
            Self::Save => tr!(
                "截图的保存位置与命名",
                "Where screenshots are saved and how they're named"
            ),
            Self::Ocr => tr!("OCR 引擎与 AI 接口", "OCR engine and AI connection"),
            Self::Shortcuts => tr!(
                "点击右侧按键重新录制",
                "Click a shortcut on the right to record a new one"
            ),
            Self::ConfigMigration => tr!(
                "导出、导入配置与恢复默认",
                "Export or import your config, or restore defaults"
            ),
            Self::About => tr!("版本、更新与诊断", "Version, updates and diagnostics"),
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::System => tr!("系统", "System"),
            Self::Capture => tr!("截图与贴图", "Capture and pins"),
            Self::Annotation => tr!("标注", "Annotation"),
            Self::Save => tr!("保存", "Save"),
            Self::Ocr => tr!("文字识别", "Text recognition"),
            Self::Shortcuts => tr!("快捷键", "Shortcuts"),
            Self::ConfigMigration => tr!("备份与重置", "Backup and reset"),
            Self::About => tr!("关于", "About"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DropdownId {
    Language,
    ThemeMode,
    /// 背景材质；`true` 为深色主题那一套。
    MaterialKind(bool),
    MaterialTint(bool),
    MaterialBlur(bool),
    MaterialOpacity(bool),
    MaterialTintStrength(bool),
    MaterialOverlay(bool),
    MaterialSaturation(bool),
    MaterialBrightness(bool),
    MaterialLuminosity(bool),
    MaterialCornerRadius(bool),
    MaterialShadow(bool),
    MaterialEdgeThickness(bool),
    MaterialStyle(bool),
    MaterialStyleThickness(bool),
    MaterialStyleAccent(bool),
    MaterialStyleFill(bool),
    MaterialEdgeLight(bool),
    MaterialEdgeIntensity(bool),
    MaterialGlassTone(bool),
    MaterialBlendPolicy(bool),
    FloatingDockLayout,
    HistoryLimit,
    SnapMode,
    PinCardStyle,
    PinGlowColor,
    PinGlowThickness,
    PinGlowBrightness,
    PinGlowDisplay,
    PinDoubleClick,
    SaveNameFormat,
    AnnoThickness,
    AnnoTextSize,
    AnnoCornerRadius,
    WatermarkAngle,
    WatermarkOpacity,
    OcrEngine,
    AiProtocol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputId {
    FilePrefix,
    WatermarkText,
    AiOcrEndpoint,
    AiOcrModel,
    AiOcrApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PathField {
    SaveDir,
    LocalOcrBridge,
    LocalOcrExe,
    LocalOcrDir,
    PpOcrWorker,
    PpOcrModels,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveHotkeys {
    pub capture: String,
    pub capture_extra: Vec<Option<String>>,
    pub quick_copy: Option<String>,
    pub pin: Option<String>,
    pub toggle_pins: Option<String>,
    pub screen_draw: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HotkeyTarget {
    Capture,
    CaptureExtra(usize),
    NewCaptureExtra,
    QuickCopy,
    Pin,
    TogglePins,
    ScreenDraw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ControlId {
    Tab(SettingsTab),
    ResetDefaults,
    CheckAutoStart,
    CheckRunAsAdmin,
    CheckAdminAutoStart,
    CheckShowFloatingDock,
    CheckAutoSave,
    CheckShowGuide,
    CheckPinTopmost,
    CheckTextOutline,
    CheckOcrFallback,
    CheckAutoCheckUpdate,
    Dropdown(DropdownId),
    DropdownOption(DropdownId, usize),
    /// 分段控件/色板圆点：与下拉选项共用 apply_dropdown_choice 落盘逻辑。
    Segment(DropdownId, usize),
    /// 滑杆轨道：点击/拖动按位置吸附到离散选项档位。
    Slider(DropdownId),
    /// 侧边栏搜索框：点击后键盘输入过滤设置项。
    SearchBox,
    /// 搜索结果行：点击跳到对应分页。
    SearchResult(SettingsTab),
    Input(InputId),
    BrowseFolder(PathField),
    BrowseFile(PathField),
    ClearPath(PathField),
    BrowseDataDir,
    ResetDataDir,
    ToggleAiKeyVisibility,
    RecordHotkey(HotkeyTarget),
    ResetHotkey(HotkeyTarget),
    AddCaptureHotkey,
    RemoveCaptureHotkey(usize),
    ResetPalette,
    ResetAnnotationPrefs,
    ExportConfig,
    ImportConfig,
    ExportLog,
    OpenConfigDir,
    OpenSaveDir,
    OpenRepository,
    AutoDetectLocalOcr,
    TestAiOcr,
    CheckUpdate,
    ScrollbarTrack,
    ScrollbarThumb,
}

fn input_field_mut(cfg: &mut AppConfig, id: InputId) -> &mut String {
    match id {
        InputId::FilePrefix => &mut cfg.file_prefix,
        InputId::WatermarkText => &mut cfg.annotation.watermark_text,
        InputId::AiOcrEndpoint => &mut cfg.ai_ocr_endpoint,
        InputId::AiOcrModel => &mut cfg.ai_ocr_model,
        InputId::AiOcrApiKey => &mut cfg.ai_ocr_api_key,
    }
}

fn path_field_mut(cfg: &mut AppConfig, field: PathField) -> &mut String {
    match field {
        PathField::SaveDir => &mut cfg.save_dir,
        PathField::LocalOcrBridge => &mut cfg.local_ocr_bridge,
        PathField::LocalOcrExe => &mut cfg.local_ocr_exe,
        PathField::LocalOcrDir => &mut cfg.local_ocr_dir,
        PathField::PpOcrWorker => &mut cfg.pp_ocr_worker,
        PathField::PpOcrModels => &mut cfg.pp_ocr_models,
    }
}

enum ModalDialogAction {
    BrowseFolder {
        field: PathField,
        title: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseFile {
        field: PathField,
        title: &'static str,
        filter: &'static str,
        initial: Option<PathBuf>,
    },
    BrowseDataDir {
        initial: Option<PathBuf>,
    },
    ResetDataDir,
    ExportConfig {
        toml: String,
    },
    ImportConfig,
    ExportLog {
        config: Box<AppConfig>,
    },
}

#[derive(Clone, Copy)]
pub(super) struct HitItem {
    pub id: ControlId,
    pub rect: PhysicalRect,
}

struct SettingsState {
    hwnd: HWND,
    inline_edit: HWND,
    inline_edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    material: WindowMaterial,
    /// 伴生材质首帧未合成上屏前先不透明呈现，避免透明到磨砂的可见过渡。
    material_first_frame_pending: bool,
    syncing_edit: bool,
    scale: f32,
    width: i32,
    height: i32,
    fonts: FontSet,
    bgra: Vec<u8>,
    config: AppConfig,
    active_hotkeys: ActiveHotkeys,
    recording_hotkey: Option<HotkeyTarget>,
    tab: SettingsTab,
    scroll_y: i32,
    max_scroll: i32,
    scrollbar_track: Option<PhysicalRect>,
    scrollbar_thumb: Option<PhysicalRect>,
    dragging_scrollbar: Option<(i32, i32)>,
    hovered: Option<ControlId>,
    open_dropdown: Option<(DropdownId, PhysicalRect)>,
    focused_input: Option<InputId>,
    tracking: bool,
    confirm_reset: bool,
    show_ai_api_key: bool,
    saved_notice: Option<(NoticeKind, String)>,
    ai_testing: bool,
    ai_test_status: Option<(bool, String)>,
    /// 管理员开机自启动切换进行中（后台线程提权创建/删除计划任务），防重复点击。
    admin_autostart_busy: bool,
    update_checking: bool,
    update_status: Option<(bool, String, Option<String>)>,
    update_available: Option<String>,
    update_installing: bool,
    download_progress: Option<DownloadProgress>,
    update_anim: UpdateAnim,
    update_events: Option<Receiver<UpdateEvent>>,
    /// 侧边栏搜索关键词；非空时内容区显示跨页搜索结果。
    search_query: String,
    search_focused: bool,
    /// 滑杆拖动中的下拉 id 与上次已落盘档位，避免拖动时重复保存。
    dragging_slider: Option<DropdownId>,
    slider_last_idx: Option<usize>,
    hits: Vec<HitItem>,
    on_saved: Box<dyn Fn(AppConfig) -> (ActiveHotkeys, Option<String>)>,
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
    static CONTROLLER_HWND: RefCell<HWND> = const { RefCell::new(HWND(std::ptr::null_mut())) };
}

/// 绑定主控制器窗口句柄，用于更新状态变更后同步刷新托盘提示。
pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.with(|slot| *slot.borrow_mut() = hwnd);
}

fn notify_controller_update_state() {
    let target = CONTROLLER_HWND.with(|slot| *slot.borrow());
    if !target.0.is_null() {
        unsafe {
            let _ = PostMessageW(target, WM_UPDATE_STATE_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/// 后台静默发现新版本后，若设置窗口已打开，立刻同步红点与“关于”页提示。
pub fn refresh_update_badge() {
    let cached = cached_available_update();
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if !st.update_checking && !st.update_installing {
            if st.config.auto_check_update {
                if let Some(info) = cached {
                    st.update_available = Some(info.latest.clone());
                    if st.update_status.is_none() {
                        st.update_status = Some((
                            true,
                            trf!(
                                "发现新版本 {}，点击右侧按钮一键更新",
                                "{} is available. Click the button to update.",
                                info.latest
                            ),
                            Some(info.url),
                        ));
                    }
                } else {
                    st.update_available = None;
                }
            } else {
                st.update_available = None;
            }
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 当用户在托盘菜单中忽略或关闭更新提醒时，若设置窗口已打开则同步刷新配置与红点。
pub fn sync_external_update_prefs(auto_check_update: bool, ignored_version: &str) {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.config.auto_check_update = auto_check_update;
        st.config.ignored_update_version = ignored_version.to_string();
        if !st.update_checking && !st.update_installing {
            st.update_available = None;
            st.update_status = None;
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn create_edit_bg_brush(translucent: bool) -> HBRUSH {
    let colorref = active_palette(translucent).edit_bg_colorref;
    unsafe { CreateSolidBrush(COLORREF(colorref)) }
}

fn sync_settings_material(st: &mut SettingsState) {
    set_active_config(MaterialConfig::from_app_config(&st.config));
    st.material.refresh();
    let new_brush = create_edit_bg_brush(st.material.is_translucent());
    let old = std::mem::replace(&mut st.edit_bg_brush, new_brush);
    if !old.is_invalid() {
        unsafe {
            let _ = DeleteObject(old);
        }
    }
}

/// 当全局材质或深浅主题变更时，若设置中心窗口已打开则同步刷新背景材质与画刷。
pub fn refresh_material_if_open() {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.material.refresh();
        let new_brush = create_edit_bg_brush(st.material.is_translucent());
        let old = std::mem::replace(&mut st.edit_bg_brush, new_brush);
        if !old.is_invalid() {
            unsafe {
                let _ = DeleteObject(old);
            }
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面语言切换后更新窗口标题，并清掉用旧语言生成的状态文字；重绘由材质刷新统一完成。
pub fn refresh_language_if_open() {
    let hwnd_opt = SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        st.ai_test_status = None;
        st.update_status = match &st.update_available {
            Some(tag) if st.update_installing => {
                Some((true, trf!("正在更新至 {tag}", "Updating to {tag}"), None))
            }
            _ => None,
        };
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = SetWindowTextW(hwnd, trw!("Din 配置", "Din settings"));
        }
        refresh_update_badge();
    }
}

/// 当前设置中心窗口是否处于打开状态。
pub fn is_open() -> bool {
    SETTINGS_WIN.with(|slot| slot.borrow().is_some())
}

/// 当前设置中心是否正在录制全局快捷键。
pub fn is_recording_hotkey() -> bool {
    SETTINGS_WIN.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|st| st.recording_hotkey.is_some())
    })
}

/// 打开或前置统一主题自绘的现代化设置中心窗口。
pub fn open_settings_window(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    open_settings_window_inner(current, active_hotkeys, None, false, on_saved)
}

/// 打开设置中心并直接定位至“关于”页；`auto_start_update = true` 时立即开始一键下载更新。
pub fn open_settings_about(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    auto_start_update: bool,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    open_settings_window_inner(
        current,
        active_hotkeys,
        Some(SettingsTab::About),
        auto_start_update,
        on_saved,
    )
}

fn open_settings_window_inner(
    current: &AppConfig,
    active_hotkeys: ActiveHotkeys,
    initial_tab: Option<SettingsTab>,
    auto_start_update: bool,
    on_saved: impl Fn(AppConfig) -> (ActiveHotkeys, Option<String>) + 'static,
) -> Result<(), PlatformError> {
    let existing = SETTINGS_WIN.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = existing {
        SETTINGS_WIN.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                st.config = current.clone();
                st.active_hotkeys = active_hotkeys;
                st.recording_hotkey = None;
                st.confirm_reset = false;
                st.saved_notice = None;
                if let Some(tab) = initial_tab {
                    st.tab = tab;
                    st.scroll_y = 0;
                    st.open_dropdown = None;
                }
                sync_settings_material(st);
                sync_cached_update_into_state(st);
                if auto_start_update {
                    start_check_or_install_update(hwnd, st);
                }
            }
        });
        bring_settings_to_front(hwnd);
        return Ok(());
    }

    let hinst = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: SETTINGS_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let scale = window_scale_factor(HWND::default());
    let win_w = ((920.0 * scale).round() as i32).min(sx - 64).max(760);
    let win_h = ((640.0 * scale).round() as i32).min(sy - 80).max(520);
    let x = ((sx - win_w) / 2).max(16);
    let y = ((sy - win_h) / 2).max(16);

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            SETTINGS_CLASS,
            trw!("Din 配置", "Din settings"),
            // 先隐藏创建：状态、材质、分层模式都就绪后再一次性显示，避免第一次打开时
            // 窗口还没画好就出现（或落在其他窗口后面），用户只能再点一次。
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )?
    };
    apply_window_app_icon(hwnd);

    let scale = window_scale_factor(hwnd);
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let inline_edit_font = unsafe {
        CreateFontW(
            -(14.5 * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        )
    };
    let inline_edit = unsafe {
        let edit_style =
            WS_CHILD | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let ed = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            edit_style,
            0,
            0,
            100,
            24,
            hwnd,
            None,
            hinst,
            None,
        )?;
        SendMessageW(
            ed,
            WM_SETFONT,
            WPARAM(inline_edit_font.0 as usize),
            LPARAM(1),
        );
        let orig_proc = SetWindowLongPtrW(ed, GWLP_WNDPROC, inline_edit_proc as *const () as isize);
        SetWindowLongPtrW(ed, GWLP_USERDATA, orig_proc);
        // 宿主切到分层透明叠加层后，系统 EDIT 的 GDI 像素需回写 Alpha 才不会被材质"透穿"。
        crate::glass_host::install_opaque_child(ed);
        ed
    };

    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let edit_bg_brush = create_edit_bg_brush(material.is_translucent());

    SETTINGS_WIN.with(|slot| {
        *slot.borrow_mut() = Some(SettingsState {
            hwnd,
            inline_edit,
            inline_edit_font,
            edit_bg_brush,
            material,
            material_first_frame_pending: true,
            syncing_edit: false,
            scale,
            width: cw,
            height: ch,
            fonts: FontSet::new(scale),
            bgra: vec![0u8; (cw as usize) * (ch as usize) * 4],
            config: current.clone(),
            active_hotkeys,
            recording_hotkey: None,
            tab: initial_tab.unwrap_or(SettingsTab::System),
            scroll_y: 0,
            max_scroll: 0,
            scrollbar_track: None,
            scrollbar_thumb: None,
            dragging_scrollbar: None,
            hovered: None,
            open_dropdown: None,
            focused_input: None,
            tracking: false,
            confirm_reset: false,
            show_ai_api_key: false,
            saved_notice: None,
            ai_testing: false,
            ai_test_status: None,
            admin_autostart_busy: false,
            update_checking: false,
            update_status: None,
            update_available: None,
            update_installing: false,
            download_progress: None,
            update_anim: UpdateAnim::default(),
            update_events: None,
            search_query: String::new(),
            search_focused: false,
            dragging_slider: None,
            slider_last_idx: None,
            hits: Vec::with_capacity(48),
            on_saved: Box::new(on_saved),
        });
        if let Some(st) = slot.borrow_mut().as_mut() {
            sync_cached_update_into_state(st);
            if auto_start_update {
                start_check_or_install_update(hwnd, st);
            }
        }
    });

    // 首帧不透明：伴生材质合成是异步的，先以实色呈现，
    // 等材质首帧上屏后再切回半透明，避免透明到磨砂的可见过渡。
    crate::glass_host::set_first_frame_opaque(hwnd, true);
    crate::glass_host::prepare_for_show(hwnd);
    bring_settings_to_front(hwnd);
    Ok(())
}

/// 显示设置窗口并切到前台（最小化时先还原），随后立即重绘一帧。
fn bring_settings_to_front(hwnd: HWND) {
    unsafe {
        let cmd = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, cmd);
        // 无论 SetForegroundWindow 是否返回 true，先做一次瞬时置顶再取消，
        // 彻底避免从托盘菜单关闭瞬间唤起设置窗时被压在原前台窗口后面导致“要点两次”。
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        let _ = BringWindowToTop(hwnd);
        if !SetForegroundWindow(hwnd).as_bool() {
            let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            let fg_tid =
                windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, None);
            let my_tid = windows::Win32::System::Threading::GetCurrentThreadId();
            if fg_tid != 0 && fg_tid != my_tid {
                use windows::Win32::System::Threading::AttachThreadInput;
                let _ = AttachThreadInput(my_tid, fg_tid, true);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = AttachThreadInput(my_tid, fg_tid, false);
            }
        }
        let _ = InvalidateRect(hwnd, None, false);
        let _ = UpdateWindow(hwnd);
        // 托盘菜单随后关闭或 DWM 伴生玻璃首帧异步就绪时，50ms 后补一次同步与前置兜底。
        let _ = SetTimer(hwnd, TIMER_ENSURE_VISIBLE, 50, None);
    }
    // 首次 ShowWindow 期间 WM_SHOWWINDOW 到达时 IsWindowVisible 仍为 false，
    // 伴生 BackdropHost 会跳过展示；窗口正式可见后再补一次尺寸与分层提交，确保单次点击即见界面。
    crate::glass_host::present_now(hwnd);
    let first_frame_pending = SETTINGS_WIN.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if st.width > 0 && st.height > 0 {
                    st.material
                        .on_resize(st.width as u32, st.height as u32, 96.0 * st.scale);
                }
                st.material.sync();
                return st.material_first_frame_pending;
            }
        }
        false
    });
    if first_frame_pending {
        // 等伴生材质首帧真正合成上屏，再切回半透明调色板重绘。
        flush_composition();
        SETTINGS_WIN.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.material_first_frame_pending = false;
                }
            }
        });
        crate::glass_host::set_first_frame_opaque(hwnd, false);
        crate::glass_host::present_now(hwnd);
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn sync_cached_update_into_state(st: &mut SettingsState) {
    if st.update_checking || st.update_installing {
        return;
    }
    if !st.config.auto_check_update {
        st.update_available = None;
        return;
    }
    if let Some(info) = cached_available_update() {
        if info.latest == st.config.ignored_update_version {
            st.update_available = None;
            return;
        }
        st.update_available = Some(info.latest.clone());
        if st.update_status.is_none() {
            st.update_status = Some((
                true,
                trf!(
                    "发现新版本 {}，点击右侧按钮一键更新",
                    "{} is available. Click the button to update.",
                    info.latest
                ),
                Some(info.url),
            ));
        }
    }
}

/// 一键检查并自动热更新：
/// - 若已缓存新版本，直接开始下载校验并重启替换；
/// - 否则先检测最新版本，若发现新版本则在同一后台线程紧接着自动下载并安装，无需二次点击。
fn start_check_or_install_update(hwnd: HWND, st: &mut SettingsState) {
    if st.update_checking || st.update_installing {
        return;
    }
    st.download_progress = None;
    st.update_anim = UpdateAnim::default();
    let (tx, rx) = mpsc::channel();
    st.update_events = Some(rx);
    unsafe {
        let _ = SetTimer(hwnd, TIMER_UPDATE, UPDATE_TICK_MS, None);
    }

    if let Some(tag) = st.update_available.clone() {
        st.update_installing = true;
        st.update_status = Some((true, trf!("正在更新至 {tag}", "Updating to {tag}"), None));
        std::thread::spawn(move || install_in_background(&tag, &tx));
        return;
    }

    st.update_checking = true;
    st.update_installing = false;
    // 检查状态由按钮自身呈现，清掉上一次的结果文字。
    st.update_status = None;
    std::thread::spawn(move || {
        let res = check_latest_release();
        sync_cached_from_check_result(&res);
        match res {
            UpdateCheckResult::UpdateAvailable { latest, url, .. } => {
                let _ = tx.send(UpdateEvent::AutoInstalling {
                    latest: latest.clone(),
                    url,
                });
                install_in_background(&latest, &tx);
            }
            other => {
                let _ = tx.send(UpdateEvent::Checked(other));
            }
        }
    });
}

fn install_in_background(tag: &str, tx: &mpsc::Sender<UpdateEvent>) {
    let result = download_and_install(tag, &mut |p| {
        let _ = tx.send(UpdateEvent::Progress(p));
    });
    let _ = tx.send(UpdateEvent::Installed(result));
}

fn set_notice(st: &mut SettingsState, kind: NoticeKind, msg: impl Into<String>, auto_hide: bool) {
    st.saved_notice = Some((kind, msg.into()));
    unsafe {
        if auto_hide {
            let _ = SetTimer(st.hwnd, TIMER_NOTICE_HIDE, NOTICE_DURATION_MS, None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_NOTICE_HIDE);
        }
    }
}

fn clear_reset_confirm(st: &mut SettingsState) {
    if st.confirm_reset {
        st.confirm_reset = false;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_RESET_CONFIRM);
        }
    }
}

/// 切换「管理员开机自启动」：创建/删除最高权限计划任务需要管理员权限，
/// 当前未提权时一次性提权运行辅助模式（弹一次 UAC）；取消或失败则保持原开关。
///
/// 提权与等待必须在后台线程做：点击处理持有 SETTINGS_WIN 的 RefCell 借用，
/// 在借用期间调用 ShellExecuteExW(runas) 并阻塞等待，会让 UAC/外壳派发的
/// 重入消息再次借用同一 RefCell 而 panic，release 版 panic=abort 直接闪退
/// （v0.6.16 实测 0xc0000409）。结果经 WM_ADMIN_AUTOSTART_DONE 回到 UI 线程落盘。
fn toggle_admin_auto_start(st: &mut SettingsState) {
    if st.admin_autostart_busy {
        return;
    }
    st.admin_autostart_busy = true;
    let desired = !st.config.admin_auto_start;
    let hwnd_raw = st.hwnd.0 as isize;
    set_notice(
        st,
        NoticeKind::Success,
        if desired {
            tr!(
                "正在开启管理员开机自启动…",
                "Turning on administrator startup…"
            )
        } else {
            tr!(
                "正在关闭管理员开机自启动…",
                "Turning off administrator startup…"
            )
        },
        false,
    );
    std::thread::spawn(move || {
        let result = apply_admin_auto_start(desired);
        let payload = Box::new((desired, result));
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut std::ffi::c_void),
                WM_ADMIN_AUTOSTART_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(payload) as isize),
            );
        }
    });
}

/// 后台线程执行计划任务创建/删除并核对状态，返回可直接展示的错误信息。
fn apply_admin_auto_start(desired: bool) -> Result<(), String> {
    let result: Result<(), String> = if din_platform::is_elevated() {
        let op = if desired {
            crate::admin_autostart::install_task()
        } else {
            crate::admin_autostart::remove_task()
        };
        op.map_err(|err| err.to_string())
    } else {
        let arg = if desired {
            crate::admin_autostart::INSTALL_ARG
        } else {
            crate::admin_autostart::REMOVE_ARG
        };
        match din_platform::run_as_admin_and_wait(&[arg]) {
            Ok(Some(0)) => Ok(()),
            Ok(Some(code)) => Err(trf!(
                "辅助进程退出码 {code}",
                "The helper process exited with code {code}"
            )),
            Ok(None) => Err(tr!(
                "已取消管理员授权，未更改设置",
                "Administrator approval was cancelled. Nothing changed."
            )
            .to_string()),
            Err(err) => Err(err.to_string()),
        }
    };
    match result {
        Ok(()) if crate::admin_autostart::task_exists() == desired => Ok(()),
        Ok(()) => Err(tr!(
            "计划任务状态与预期不一致，未更改设置",
            "The scheduled task isn't in the expected state. Nothing changed."
        )
        .to_string()),
        Err(msg) => Err(msg),
    }
}

fn persist_config(st: &mut SettingsState, notice: &str, sync_autostart: bool) {
    if let Err(err) = st.config.save() {
        error!("failed to save config: {err}");
        set_notice(
            st,
            NoticeKind::Warning,
            trf!("保存配置失败：{err}", "Couldn't save the config: {err}"),
            true,
        );
        return;
    }
    if sync_autostart {
        // 管理员开机自启动由计划任务拉起时，普通 Run 注册表项必须移除，
        // 否则普通权限实例可能先抢到单实例锁，管理员实例反而退出。
        let registry_autostart = st.config.auto_start && !st.config.admin_auto_start;
        if let Err(err) = apply_auto_start(registry_autostart) {
            error!("failed to sync auto-start registry: {err}");
        }
    }
    let (active, warning) = (st.on_saved)(st.config.clone());
    st.active_hotkeys = active;
    if let Some(warn_msg) = warning {
        set_notice(st, NoticeKind::Warning, warn_msg, true);
    } else {
        set_notice(st, NoticeKind::Success, notice, true);
    }
    info!(notice, "settings persisted");
}

pub(super) fn draw_tab_icon(
    surface: &mut Surface<'_>,
    tab: SettingsTab,
    cx: f32,
    cy: f32,
    s: f32,
    c: Rgba,
) {
    let kind = match tab {
        SettingsTab::System => SettingsIconKind::System,
        SettingsTab::Capture => SettingsIconKind::Capture,
        SettingsTab::Annotation => SettingsIconKind::Annotation,
        SettingsTab::Save => SettingsIconKind::Save,
        SettingsTab::Ocr => SettingsIconKind::Ocr,
        SettingsTab::Shortcuts => SettingsIconKind::Shortcuts,
        SettingsTab::ConfigMigration => SettingsIconKind::ConfigMigration,
        SettingsTab::About => SettingsIconKind::About,
    };
    draw_settings_icon(surface, kind, cx, cy, s, c);
}

/// 设置中心专用的尺寸：比通用面板更紧凑的列表行、更小的圆角与控件。
pub(super) fn settings_theme(scale: f32) -> PanelTheme {
    let mut pt = PanelTheme::for_scale(scale);
    let s = pt.scale;
    pt.sidebar_w = settings_sidebar_w(s);
    pt.content_pad = (32.0 * s).round() as i32;
    pt.card_radius = 13.0 * s;
    pt.card_pad_x = (18.0 * s).round() as i32;
    pt.card_pad_y = (4.0 * s).round() as i32;
    // 行高容纳「标题 + 灰色说明行」两行文字（设计稿行内边距约 15 DIP）。
    pt.row_h = (60.0 * s).round() as i32;
    pt.ctrl_radius = 9.0 * s;
    pt.btn_h = (34.0 * s).round() as i32;
    pt.dropdown_w = (224.0 * s).round() as i32;
    pt.dropdown_h = (34.0 * s).round() as i32;
    pt
}

/// 左侧边栏宽度（设计稿 204 DIP，含内边距）。
pub(super) fn settings_sidebar_w(scale: f32) -> i32 {
    (204.0 * scale).round() as i32
}

/// 内容列：侧边栏右侧，左右各留 content_pad，最宽 680 DIP。
fn settings_column(w: i32, pt: PanelTheme) -> (i32, i32) {
    let s = pt.scale;
    let sidebar_w = settings_sidebar_w(s);
    let max_w = (680.0 * s).round() as i32;
    let avail = (w - sidebar_w - pt.content_pad * 2 - (12.0 * s).round() as i32).max(320);
    let cw = avail.min(max_w);
    (sidebar_w + pt.content_pad, cw)
}

/// 滑杆档位总数：滑杆按轨道位置吸附到离散选项，配置值语义与下拉完全一致。
pub(super) fn dropdown_option_count(dd_id: DropdownId) -> usize {
    match dd_id {
        DropdownId::MaterialBlur(_) => MATERIAL_BLUR_OPTIONS.len(),
        DropdownId::MaterialOpacity(_) => MATERIAL_OPACITY_OPTIONS.len(),
        DropdownId::MaterialTintStrength(_) => MATERIAL_TINT_STRENGTH_OPTIONS.len(),
        DropdownId::MaterialOverlay(_) => MATERIAL_OVERLAY_OPTIONS.len(),
        DropdownId::MaterialSaturation(_) => MATERIAL_SATURATION_OPTIONS.len(),
        DropdownId::MaterialBrightness(_) => MATERIAL_BRIGHTNESS_OPTIONS.len(),
        DropdownId::MaterialLuminosity(_) => MATERIAL_LUMINOSITY_OPTIONS.len(),
        DropdownId::MaterialCornerRadius(_) => MATERIAL_CORNER_RADIUS_OPTIONS.len(),
        DropdownId::MaterialShadow(_) => MATERIAL_SHADOW_OPTIONS.len(),
        DropdownId::MaterialEdgeThickness(_) => MATERIAL_EDGE_THICKNESS_OPTIONS.len(),
        DropdownId::MaterialStyleThickness(_) => MATERIAL_STYLE_THICKNESS_OPTIONS.len(),
        DropdownId::MaterialStyleAccent(_) | DropdownId::MaterialStyleFill(_) => {
            MATERIAL_STYLE_PERCENT_OPTIONS.len()
        }
        DropdownId::MaterialEdgeLight(_) => MATERIAL_EDGE_LIGHT_OPTIONS.len(),
        DropdownId::MaterialEdgeIntensity(_) => MATERIAL_EDGE_INTENSITY_OPTIONS.len(),
        DropdownId::MaterialGlassTone(_) => MATERIAL_GLASS_TONE_OPTIONS.len(),
        DropdownId::PinGlowBrightness => PIN_GLOW_BRIGHTNESS_OPTIONS.len(),
        DropdownId::AnnoThickness => ANNO_THICKNESS_OPTIONS.len(),
        DropdownId::AnnoTextSize => ANNO_TEXT_SIZE_OPTIONS.len(),
        DropdownId::AnnoCornerRadius => ANNO_CORNER_RADIUS_OPTIONS.len(),
        DropdownId::WatermarkAngle => WATERMARK_ANGLE_OPTIONS.len(),
        DropdownId::WatermarkOpacity => WATERMARK_OPACITY_OPTIONS.len(),
        _ => 0,
    }
}

/// 轨道横坐标 → 最近档位下标（纯函数，便于单测）。
pub(super) fn slider_idx_at(x: i32, track: PhysicalRect, count: usize) -> usize {
    if count <= 1 || track.width == 0 {
        return 0;
    }
    let frac = ((x - track.x) as f32 / track.width as f32).clamp(0.0, 1.0);
    (frac * (count - 1) as f32).round() as usize
}

fn render_settings(st: &mut SettingsState, hdc: HDC) {
    let w = st.width;
    let h = st.height;
    if w <= 0 || h <= 0 {
        return;
    }
    let need_bytes = (w as usize) * (h as usize) * 4;
    if st.bgra.len() != need_bytes {
        st.bgra.resize(need_bytes, 0);
    }

    let pt = settings_theme(st.scale);
    let s = pt.scale;
    let translucent = st.material.is_translucent() && !st.material_first_frame_pending;
    let palette = active_palette(translucent);
    let (material_status, material_ok) = st.material.status_brief();
    let sidebar_w = settings_sidebar_w(s);
    let (content_x, content_w) = settings_column(w, pt);

    st.hits.clear();
    let mut texts = Vec::with_capacity(56);

    {
        let mut surface = if translucent {
            let mut s = Surface::new_premultiplied(w as usize, h as usize, &mut st.bgra);
            s.clear_transparent();
            s
        } else {
            Surface::new(w as usize, h as usize, &mut st.bgra)
        };

        let content_hit_start = st.hits.len();
        let tab = st.tab;
        // 窗口变大或换页后滚动位置可能超出新的内容高度：先按当前位置画一遍，
        // 超出就夹紧后重画一次，避免整页空白。
        let mut pass = 0;
        loop {
            pass += 1;
            st.hits.truncate(content_hit_start);
            texts.clear();
            // 1. 整窗一层底色；侧边栏在第二阶段顶层绘制，盖住滚动到其下方的命中与文字。
            //    用覆写而不是混合：第二遍重画时要彻底盖掉第一遍的内容。
            surface.replace_rect(0, 0, w, h, palette.canvas_bg);

            // 2. 侧边栏右侧的可滚动内容：页标题 + 描述 + 分组卡片。
            let start_y = (26.0 * s).round() as i32 - st.scroll_y;
            let view = TabView {
                config: &st.config,
                active_hotkeys: &st.active_hotkeys,
                recording_hotkey: st.recording_hotkey,
                show_ai_api_key: st.show_ai_api_key,
                ai_testing: st.ai_testing,
                ai_test_status: st.ai_test_status.as_ref(),
                update_checking: st.update_checking,
                update_installing: st.update_installing,
                update_available: st.update_available.as_deref(),
                download_progress: st.download_progress,
                update_anim: st.update_anim,
                update_status: st.update_status.as_ref(),
                material_status: (&material_status, material_ok),
                confirm_reset: st.confirm_reset,
            };
            let cy = {
                let mut ctx = PageCtx {
                    surface: &mut surface,
                    texts: &mut texts,
                    hits: &mut st.hits,
                    pt,
                    palette,
                    content_x,
                    content_w,
                    hovered: st.hovered,
                    open_dropdown: st.open_dropdown,
                    focused_input: st.focused_input,
                };
                let title_h = (30.0 * s).round() as i32;
                let desc_h = (22.0 * s).round() as i32;
                let searching = !st.search_query.trim().is_empty();
                ctx.texts.push(crate::text::TextRun {
                    x: content_x,
                    y: start_y,
                    width: content_w,
                    height: title_h,
                    text: if searching {
                        tr!("搜索结果", "Search results").into()
                    } else {
                        tab.label().into()
                    },
                    style: crate::text::TextStyle::UiTitle,
                    align: crate::text::TextAlign::Left,
                    color: palette.text_primary,
                });
                ctx.texts.push(crate::text::TextRun {
                    x: content_x,
                    y: start_y + title_h,
                    width: content_w,
                    height: desc_h,
                    text: if searching {
                        trf!(
                            "与「{}」相关的设置项，点击跳到对应分页",
                            "Settings that match \"{}\". Click one to go to its page.",
                            st.search_query.trim()
                        )
                    } else {
                        tab.description().into()
                    },
                    style: crate::text::TextStyle::UiRegular,
                    align: crate::text::TextAlign::LeftEllipsis,
                    color: palette.text_muted,
                });
                let body_y = start_y + title_h + desc_h + (18.0 * s).round() as i32;
                if searching {
                    crate::settings_ui::pages::render_search_results(
                        &mut ctx,
                        st.search_query.trim(),
                        body_y,
                    )
                } else {
                    render_active_tab(tab, &mut ctx, &view, body_y)
                }
            };

            let total_content_h = cy + st.scroll_y + (28.0 * s).round() as i32;
            st.max_scroll = (total_content_h - h).max(0);
            if st.scroll_y > st.max_scroll && pass < 2 {
                st.scroll_y = st.max_scroll;
                continue;
            }
            break;
        }

        // 内容区命中矩形裁切到侧边栏右侧，滚出可视区的控件不能被点到。
        let clip_vp =
            PhysicalRect::new(sidebar_w, 0, (w - sidebar_w).max(0) as u32, h.max(0) as u32);
        let mut idx = content_hit_start;
        while idx < st.hits.len() {
            if let Some(inter) = st.hits[idx].rect.intersect(&clip_vp) {
                st.hits[idx].rect = inter;
                idx += 1;
            } else {
                st.hits.remove(idx);
            }
        }

        // 右侧细滚动条（内容超出时才显示）。
        if st.max_scroll > 0 {
            let sb_w = (6.0 * s).round().max(5.0) as i32;
            let sb_x = w - sb_w - (5.0 * s).round() as i32;
            let sb_y = (8.0 * s).round() as i32;
            let sb_h = (h - sb_y - (10.0 * s).round() as i32).max(32);
            let viewport_h = h.max(1) as f32;
            let total_h = (viewport_h + st.max_scroll as f32).max(viewport_h);
            let thumb_h = ((viewport_h / total_h) * sb_h as f32)
                .round()
                .clamp(32.0 * s, sb_h as f32) as i32;
            let travel = (sb_h - thumb_h).max(1);
            let frac = (st.scroll_y as f32 / st.max_scroll.max(1) as f32).clamp(0.0, 1.0);
            let thumb_y = sb_y + (frac * travel as f32).round() as i32;
            st.scrollbar_track = Some(PhysicalRect::new(
                sb_x - 3,
                sb_y,
                (sb_w + 6) as u32,
                sb_h as u32,
            ));
            st.scrollbar_thumb = Some(PhysicalRect::new(
                sb_x,
                thumb_y,
                sb_w as u32,
                thumb_h as u32,
            ));
        } else {
            st.scrollbar_track = None;
            st.scrollbar_thumb = None;
            st.dragging_scrollbar = None;
        }
    }

    // 3. 第二阶段顶层：吸顶分页条 + 提示胶囊 + 滚动条 + 下拉菜单
    let has_update_badge = st.config.auto_check_update
        && (st.update_available.is_some() || cached_available_update().is_some());
    let snap = OverlaySnapshot {
        width: w,
        height: h,
        sidebar_w,
        scale: s,
        palette,
        tab: st.tab,
        has_update_badge,
        search_query: st.search_query.clone(),
        search_focused: st.search_focused,
        update_available: st.update_available.clone(),
        saved_notice: st.saved_notice.clone(),
        scrollbar_track: st.scrollbar_track,
        scrollbar_thumb: st.scrollbar_thumb,
        dragging_sb: st.dragging_scrollbar.is_some(),
        open_dropdown: st.open_dropdown,
        hovered: st.hovered,
        config: &st.config,
    };
    let mut overlay_hits: Vec<HitItem> = Vec::new();

    blit_surface_with_overlay_mode(
        hdc,
        w,
        h,
        &st.bgra,
        &st.fonts,
        &texts,
        translucent,
        |overlay_surface, overlay_texts| {
            draw_overlay_layer(&snap, overlay_surface, overlay_texts, &mut overlay_hits);
        },
    );

    st.hits.extend(overlay_hits);
}

fn hit_control(hits: &[HitItem], pt: PhysicalPoint) -> Option<ControlId> {
    hits.iter()
        .rev()
        .find(|h| h.rect.contains(pt))
        .map(|h| h.id)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let (bg_col, fg_col, brush_opt) = SETTINGS_WIN.with(|slot| {
                if let Ok(guard) = slot.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        let p = active_palette(st.material.is_translucent());
                        let b = (!st.edit_bg_brush.is_invalid()).then_some(st.edit_bg_brush);
                        return (p.edit_bg_colorref, p.edit_fg_colorref, b);
                    }
                }
                (0x00FF_FFFF, 0x0029_231F, None)
            });
            SetBkColor(hdc, COLORREF(bg_col));
            SetTextColor(hdc, COLORREF(fg_col));
            let ret = brush_opt
                .map(|b| b.0 as isize)
                .unwrap_or_else(|| GetStockObject(WHITE_BRUSH).0 as isize);
            LRESULT(ret)
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let ctrl = HWND(lparam.0 as *mut _);
            let mut hide_edit: Option<HWND> = None;
            SETTINGS_WIN.with(|slot| {
                let Ok(mut guard) = slot.try_borrow_mut() else {
                    return;
                };
                if let Some(st) = guard.as_mut() {
                    if ctrl == st.inline_edit {
                        if code == EN_CHANGE && !st.syncing_edit {
                            if let Some(inp) = st.focused_input {
                                apply_edit_text(st, inp);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        } else if code == EN_KILLFOCUS && !st.syncing_edit {
                            if let Some(inp) = st.focused_input.take() {
                                apply_edit_text(st, inp);
                                hide_edit = Some(st.inline_edit);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    }
                }
            });
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let s = SETTINGS_WIN
                .with(|slot| slot.borrow().as_ref().map(|st| st.scale))
                .unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (780.0 * s).round() as i32;
            mmi.ptMinTrackSize.y = (520.0 * s).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as i16 as i32;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut hide_edit: Option<HWND> = None;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if nw > 0 && nh > 0 {
                        st.width = nw;
                        st.height = nh;
                        st.open_dropdown = None;
                        st.material.on_resize(nw as u32, nh as u32, 96.0 * st.scale);
                        if let Some(inp) = st.focused_input.take() {
                            apply_edit_text(st, inp);
                            hide_edit = Some(st.inline_edit);
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    render_settings(st, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            let hdc = HDC(wparam.0 as _);
            SETTINGS_WIN.with(|slot| match slot.try_borrow_mut() {
                Ok(mut st) => {
                    if let Some(st) = st.as_mut() {
                        render_settings(st, hdc);
                    }
                }
                Err(_) => {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if !st.tracking {
                        track_mouse_leave(hwnd);
                        st.tracking = true;
                    }
                    if let Some(dd_id) = st.dragging_slider {
                        // 拖动滑杆：按当前指针位置吸附档位，档位变化才落盘，避免刷爆保存提示。
                        if let Some(hit) = st
                            .hits
                            .iter()
                            .find(|h| h.id == ControlId::Slider(dd_id))
                            .copied()
                        {
                            let idx = slider_idx_at(pt.x, hit.rect, dropdown_option_count(dd_id));
                            if st.slider_last_idx != Some(idx) {
                                st.slider_last_idx = Some(idx);
                                apply_dropdown_choice(st, dd_id, idx);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        return;
                    }
                    if let Some((grab_y, start_scroll)) = st.dragging_scrollbar {
                        if let (Some(track), Some(thumb)) = (st.scrollbar_track, st.scrollbar_thumb)
                        {
                            let travel = (track.height as i32 - thumb.height as i32).max(1);
                            let delta_scroll = ((pt.y - grab_y) as f32 / travel as f32
                                * st.max_scroll as f32)
                                .round() as i32;
                            let next = (start_scroll + delta_scroll).clamp(0, st.max_scroll);
                            if next != st.scroll_y {
                                st.scroll_y = next;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        return;
                    }
                    let next = hit_control(&st.hits, pt);
                    if next != st.hovered {
                        st.hovered = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut released = false;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.dragging_scrollbar.take().is_some() {
                        released = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    if st.dragging_slider.take().is_some() {
                        st.slider_last_idx = None;
                        released = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if released {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let timer_id = wparam.0;
            if timer_id == TIMER_UPDATE {
                return poll_update_events(hwnd);
            }
            if timer_id == TIMER_ENSURE_VISIBLE {
                let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                let vis = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool();
                if !vis || fg != hwnd {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    let _ = BringWindowToTop(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                }
                crate::glass_host::present_now(hwnd);
                SETTINGS_WIN.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.width > 0 && st.height > 0 {
                                st.material.on_resize(
                                    st.width as u32,
                                    st.height as u32,
                                    96.0 * st.scale,
                                );
                            }
                            st.material.sync();
                        }
                    }
                });
                return LRESULT(0);
            }
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if timer_id == TIMER_NOTICE_HIDE {
                        let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
                        if st.recording_hotkey.is_none() && st.saved_notice.take().is_some() {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    } else if timer_id == TIMER_RESET_CONFIRM {
                        let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
                        if st.confirm_reset {
                            st.confirm_reset = false;
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.tracking = false;
                    if st.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_AI_TEST_DONE => {
            if lparam.0 != 0 {
                let res = Box::from_raw(lparam.0 as *mut Result<String, String>);
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.ai_testing = false;
                        st.ai_test_status = Some(match *res {
                            Ok(reply) => {
                                let preview: String = reply.chars().take(24).collect();
                                (
                                    true,
                                    trf!(
                                        "✓ 连接成功（模型响应：{preview}）",
                                        "✓ Connected (reply: {preview})"
                                    ),
                                )
                            }
                            Err(err) => (false, format!("✗ {err}")),
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
            }
            LRESULT(0)
        }
        WM_ADMIN_AUTOSTART_DONE => {
            if lparam.0 != 0 {
                let payload = Box::from_raw(lparam.0 as *mut (bool, Result<(), String>));
                let (desired, result) = *payload;
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.admin_autostart_busy = false;
                        match result {
                            Ok(()) => {
                                st.config.admin_auto_start = desired;
                                let notice = if desired {
                                    tr!(
                                        "已开启管理员开机自启动（登录时免 UAC）",
                                        "Administrator startup is on (no UAC prompt at sign-in)"
                                    )
                                } else {
                                    tr!("已关闭管理员开机自启动", "Administrator startup is off")
                                };
                                persist_config(st, notice, true);
                            }
                            Err(msg) => {
                                set_notice(st, NoticeKind::Warning, msg, true);
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE
            if SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.update_installing)
            }) =>
        {
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_test = (lparam.0 & 0xFFFF) as u32;
            if wparam.0 == hwnd.0 as usize && hit_test == HTCLIENT {
                let kind = SETTINGS_WIN.with(|slot| {
                    slot.borrow().as_ref().map(|st| match st.hovered {
                        Some(ControlId::Input(_) | ControlId::SearchBox) => CursorKind::IBeam,
                        Some(_) => CursorKind::Hand,
                        None => CursorKind::Arrow,
                    })
                });
                if let Some(k) = kind {
                    if apply_cursor(k) {
                        return LRESULT(1);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let mut hide_edit: Option<HWND> = None;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.open_dropdown.is_some() {
                        st.open_dropdown = None;
                    }
                    let step = (44.0 * st.scale).round() as i32;
                    let next = (st.scroll_y - delta.signum() * step).clamp(0, st.max_scroll);
                    if next != st.scroll_y {
                        if let Some(inp) = st.focused_input.take() {
                            apply_edit_text(st, inp);
                            hide_edit = Some(st.inline_edit);
                        }
                        st.scroll_y = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let mut open_edit: Option<(HWND, String, PhysicalRect, f32, bool)> = None;
            let mut hide_edit: Option<HWND> = None;
            let mut modal_action: Option<ModalDialogAction> = None;
            let mut start_sb_capture = false;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let hit = st.hits.iter().rev().find(|h| h.rect.contains(pt)).copied();
                    if let Some(prev_inp) = st.focused_input.take() {
                        apply_edit_text(st, prev_inp);
                        hide_edit = Some(st.inline_edit);
                    }
                    if !matches!(
                        hit.map(|h| h.id),
                        Some(ControlId::RecordHotkey(_) | ControlId::AddCaptureHotkey)
                    ) {
                        st.recording_hotkey = None;
                    }
                    if !matches!(hit.map(|h| h.id), Some(ControlId::ResetDefaults)) {
                        clear_reset_confirm(st);
                    }

                    match hit.map(|h| (h.id, h.rect)) {
                        Some((ControlId::ScrollbarThumb, _)) => {
                            st.open_dropdown = None;
                            st.dragging_scrollbar = Some((pt.y, st.scroll_y));
                            start_sb_capture = true;
                        }
                        Some((ControlId::ScrollbarTrack, _)) => {
                            st.open_dropdown = None;
                            if let (Some(track), Some(thumb)) =
                                (st.scrollbar_track, st.scrollbar_thumb)
                            {
                                let travel = (track.height as i32 - thumb.height as i32).max(1);
                                let rel =
                                    (pt.y - track.y - thumb.height as i32 / 2).clamp(0, travel);
                                st.scroll_y = ((rel as f32 / travel as f32) * st.max_scroll as f32)
                                    .round() as i32;
                                st.dragging_scrollbar = Some((pt.y, st.scroll_y));
                                start_sb_capture = true;
                            }
                        }
                        Some((ControlId::DropdownOption(dd_id, idx), _)) => {
                            st.open_dropdown = None;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::Dropdown(dd_id), rect)) => {
                            if st.open_dropdown.is_some_and(|(cur, _)| cur == dd_id) {
                                st.open_dropdown = None;
                            } else {
                                st.open_dropdown = Some((dd_id, rect));
                            }
                        }
                        Some((ControlId::Tab(tab), _)) => {
                            st.open_dropdown = None;
                            st.search_query.clear();
                            st.search_focused = false;
                            if st.tab != tab {
                                st.tab = tab;
                                st.scroll_y = 0;
                            }
                        }
                        Some((ControlId::SearchBox, _)) => {
                            st.open_dropdown = None;
                            st.search_focused = true;
                        }
                        Some((ControlId::SearchResult(tab), _)) => {
                            st.open_dropdown = None;
                            st.search_query.clear();
                            st.search_focused = false;
                            st.tab = tab;
                            st.scroll_y = 0;
                        }
                        Some((ControlId::Segment(dd_id, idx), _)) => {
                            st.open_dropdown = None;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::Slider(dd_id), rect)) => {
                            st.open_dropdown = None;
                            let idx = slider_idx_at(pt.x, rect, dropdown_option_count(dd_id));
                            st.dragging_slider = Some(dd_id);
                            st.slider_last_idx = Some(idx);
                            start_sb_capture = true;
                            apply_dropdown_choice(st, dd_id, idx);
                        }
                        Some((ControlId::CheckAutoStart, _)) => {
                            st.open_dropdown = None;
                            st.config.auto_start = !st.config.auto_start;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), true);
                        }
                        Some((ControlId::CheckRunAsAdmin, _)) => {
                            st.open_dropdown = None;
                            st.config.run_as_admin = !st.config.run_as_admin;
                            let notice = if st.config.run_as_admin {
                                tr!("已开启：下次启动时将请求管理员授权", "On: Din will ask for administrator approval at next start")
                            } else {
                                tr!("已关闭启动时管理员授权", "Din will no longer ask for administrator approval")
                            };
                            persist_config(st, notice, false);
                        }
                        Some((ControlId::CheckAdminAutoStart, _)) => {
                            st.open_dropdown = None;
                            toggle_admin_auto_start(st);
                        }
                        Some((ControlId::CheckShowFloatingDock, _)) => {
                            st.open_dropdown = None;
                            st.config.show_floating_dock = !st.config.show_floating_dock;
                            persist_config(st, tr!("桌面悬浮画笔设置已保存", "Floating pen setting saved"), false);
                        }
                        Some((ControlId::CheckAutoSave, _)) => {
                            st.open_dropdown = None;
                            st.config.auto_save = !st.config.auto_save;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckShowGuide, _)) => {
                            st.open_dropdown = None;
                            st.config.show_shortcut_guide = !st.config.show_shortcut_guide;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckPinTopmost, _)) => {
                            st.open_dropdown = None;
                            st.config.pin_default_topmost = !st.config.pin_default_topmost;
                            persist_config(st, tr!("贴图默认置顶设置已保存", "Default for new pins saved"), false);
                        }
                        Some((ControlId::CheckTextOutline, _)) => {
                            st.open_dropdown = None;
                            st.config.annotation.text_outline = !st.config.annotation.text_outline;
                            persist_config(st, tr!("文本描边默认设置已保存", "Text outline default saved"), false);
                        }
                        Some((ControlId::CheckOcrFallback, _)) => {
                            st.open_dropdown = None;
                            st.config.ocr_fallback_windows = !st.config.ocr_fallback_windows;
                            persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
                        }
                        Some((ControlId::CheckAutoCheckUpdate, _)) => {
                            st.open_dropdown = None;
                            st.config.auto_check_update = !st.config.auto_check_update;
                            if st.config.auto_check_update {
                                st.config.ignored_update_version.clear();
                                persist_config(st, tr!("已开启自动更新提醒", "Update reminders are on"), false);
                            } else {
                                set_cached_available_update(None);
                                if !st.update_checking && !st.update_installing {
                                    st.update_available = None;
                                    st.update_status = None;
                                }
                                crate::toast::close_toast();
                                persist_config(
                                    st,
                                    tr!("已关闭自动更新提醒（仍可随时手动检查更新）", "Update reminders are off (you can still check manually)"),
                                    false,
                                );
                            }
                            notify_controller_update_state();
                        }
                        Some((ControlId::ToggleAiKeyVisibility, _)) => {
                            st.open_dropdown = None;
                            st.show_ai_api_key = !st.show_ai_api_key;
                        }
                        Some((ControlId::ResetPalette, _)) => {
                            st.open_dropdown = None;
                            if st.config.annotation.palette != COLOR_PALETTE {
                                st.config.annotation.palette = COLOR_PALETTE;
                                persist_config(st, tr!("已恢复默认 6 格色板", "Default colors restored"), false);
                            }
                        }
                        Some((ControlId::ResetAnnotationPrefs, _)) => {
                            st.open_dropdown = None;
                            if st.config.annotation != AnnotationPrefs::default() {
                                st.config.annotation = AnnotationPrefs::default();
                                persist_config(st, tr!("已重置标注偏好", "Annotation settings reset"), false);
                            }
                        }
                        Some((ControlId::BrowseFolder(field), _)) => {
                            st.open_dropdown = None;
                            let cur = path_field_mut(&mut st.config, field).trim().to_string();
                            let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                            let title = match field {
                                PathField::SaveDir => tr!("选择截图默认保存目录", "Choose the default screenshot folder"),
                                PathField::LocalOcrDir => tr!("选择本地 OCR 运行库目录", "Choose the local OCR runtime folder"),
                                PathField::PpOcrModels => tr!("选择 PP-OCR 模型文件目录", "Choose the PP-OCR model folder"),
                                _ => tr!("选择文件夹", "Choose a folder"),
                            };
                            modal_action = Some(ModalDialogAction::BrowseFolder {
                                field,
                                title,
                                initial,
                            });
                        }
                        Some((ControlId::BrowseFile(field), _)) => {
                            st.open_dropdown = None;
                            let cur = path_field_mut(&mut st.config, field).trim().to_string();
                            let initial = (!cur.is_empty()).then(|| PathBuf::from(cur));
                            let (title, filter) = match field {
                                PathField::LocalOcrBridge => (
                                    tr!("选择本地 OCR 桥接程序", "Choose the local OCR bridge program"),
                                    tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                                ),
                                PathField::LocalOcrExe => (
                                    tr!("选择本地 OCR 组件", "Choose the local OCR component"),
                                    tr!("OCR 组件 (*.exe;*.bin)\0*.exe;*.bin\0所有文件 (*.*)\0*.*\0\0", "OCR components (*.exe;*.bin)\0*.exe;*.bin\0All files (*.*)\0*.*\0\0"),
                                ),
                                _ => (
                                    tr!("选择 PP-OCR 推理子进程", "Choose the PP-OCR worker program"),
                                    tr!("可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0", "Programs (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0"),
                                ),
                            };
                            modal_action = Some(ModalDialogAction::BrowseFile {
                                field,
                                title,
                                filter,
                                initial,
                            });
                        }
                        Some((ControlId::ClearPath(field), _)) => {
                            st.open_dropdown = None;
                            let slot = path_field_mut(&mut st.config, field);
                            if !slot.is_empty() {
                                slot.clear();
                                persist_config(st, tr!("路径已清除", "Path cleared"), false);
                            }
                        }
                        Some((ControlId::ExportConfig, _)) => {
                            st.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ExportConfig {
                                toml: st.config.to_toml_string(),
                            });
                        }
                        Some((ControlId::ImportConfig, _)) => {
                            st.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ImportConfig);
                        }
                        Some((ControlId::ExportLog, _)) => {
                            st.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::ExportLog {
                                config: Box::new(st.config.clone()),
                            });
                        }
                        Some((ControlId::Input(inp), rect)) => {
                            st.open_dropdown = None;
                            st.focused_input = Some(inp);
                            st.syncing_edit = true;
                            hide_edit = None;
                            let val = input_field_mut(&mut st.config, inp).clone();
                            let mask = inp == InputId::AiOcrApiKey && !st.show_ai_api_key;
                            open_edit = Some((st.inline_edit, val, rect, st.scale, mask));
                        }
                        Some((ControlId::RecordHotkey(target), _)) => {
                            st.open_dropdown = None;
                            if st.recording_hotkey == Some(target) {
                                st.recording_hotkey = None;
                                st.saved_notice = None;
                            } else {
                                st.recording_hotkey = Some(target);
                                set_notice(
                                    st,
                                    NoticeKind::Success,
                                    tr!("请按下新的全局快捷键（Esc 取消）", "Press the new global shortcut (Esc to cancel)"),
                                    false,
                                );
                            }
                        }
                        Some((ControlId::AddCaptureHotkey, _)) => {
                            st.open_dropdown = None;
                            if st.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra) {
                                st.recording_hotkey = None;
                                st.saved_notice = None;
                            } else if st.config.hotkey_capture_extra.len()
                                < MAX_EXTRA_CAPTURE_HOTKEYS
                            {
                                st.recording_hotkey = Some(HotkeyTarget::NewCaptureExtra);
                                set_notice(
                                    st,
                                    NoticeKind::Success,
                                    tr!("请按下要添加的全局截图快捷键（Esc 取消）", "Press the capture shortcut to add (Esc to cancel)"),
                                    false,
                                );
                            }
                        }
                        Some((ControlId::RemoveCaptureHotkey(idx), _)) => {
                            st.open_dropdown = None;
                            st.recording_hotkey = None;
                            if idx < st.config.hotkey_capture_extra.len() {
                                st.config.hotkey_capture_extra.remove(idx);
                                persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                            }
                        }
                        Some((ControlId::ResetHotkey(target), _)) => {
                            st.open_dropdown = None;
                            st.recording_hotkey = None;
                            match target {
                                HotkeyTarget::Capture => {
                                    if !st.config.hotkey_capture.is_empty() {
                                        st.config.hotkey_capture.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::QuickCopy => {
                                    if !st.config.hotkey_quick_copy.is_empty() {
                                        st.config.hotkey_quick_copy.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::Pin => {
                                    if !st.config.hotkey_pin.is_empty() {
                                        st.config.hotkey_pin.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::TogglePins => {
                                    if !st.config.hotkey_toggle_pins.is_empty() {
                                        st.config.hotkey_toggle_pins.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::ScreenDraw => {
                                    if !st.config.hotkey_screen_draw.is_empty() {
                                        st.config.hotkey_screen_draw.clear();
                                        persist_config(st, tr!("已恢复默认快捷键", "Default shortcut restored"), false);
                                    }
                                }
                                HotkeyTarget::CaptureExtra(idx) => {
                                    if idx < st.config.hotkey_capture_extra.len() {
                                        st.config.hotkey_capture_extra.remove(idx);
                                        persist_config(st, tr!("已移除附加截图快捷键", "Extra capture shortcut removed"), false);
                                    }
                                }
                                HotkeyTarget::NewCaptureExtra => {}
                            }
                        }
                        Some((ControlId::BrowseDataDir, _)) => {
                            st.open_dropdown = None;
                            modal_action = Some(ModalDialogAction::BrowseDataDir {
                                initial: Some(AppConfig::app_data_dir()),
                            });
                        }
                        Some((ControlId::ResetDataDir, _)) => {
                            st.open_dropdown = None;
                            if AppConfig::is_custom_data_dir() {
                                modal_action = Some(ModalDialogAction::ResetDataDir);
                            }
                        }
                        Some((ControlId::CheckUpdate, _)) => {
                            st.open_dropdown = None;
                            start_check_or_install_update(hwnd, st);
                        }
                        Some((ControlId::OpenConfigDir, _)) => {
                            st.open_dropdown = None;
                            let dir = AppConfig::app_data_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = Command::new("explorer").arg(dir).spawn();
                        }
                        Some((ControlId::OpenSaveDir, _)) => {
                            st.open_dropdown = None;
                            let dir = PathBuf::from(&st.config.save_dir);
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = Command::new("explorer").arg(dir).spawn();
                        }
                        Some((ControlId::OpenRepository, _)) => {
                            st.open_dropdown = None;
                            let _ = Command::new("explorer")
                                .arg("https://github.com/davidkane0526/Din")
                                .spawn();
                        }
                        Some((ControlId::AutoDetectLocalOcr, _)) => {
                            st.open_dropdown = None;
                            let detected = detect_local_ocr_paths();
                            let mut found_any = false;
                            if let Some(p) = detected.bridge_exe {
                                st.config.local_ocr_bridge = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if let Some(p) = detected.ocr_exe_path {
                                st.config.local_ocr_exe = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if let Some(p) = detected.runtime_dir {
                                st.config.local_ocr_dir = p.to_string_lossy().into_owned();
                                found_any = true;
                            }
                            if found_any {
                                persist_config(st, tr!("已自动填充检测路径", "Detected paths filled in"), false);
                            } else {
                                set_notice(st, NoticeKind::Warning, tr!("未检测到本地组件", "No local components found"), true);
                            }
                        }
                        Some((ControlId::TestAiOcr, _)) => {
                            st.open_dropdown = None;
                            let ocr_cfg = st.config.to_ocr_config();
                            let engine = AiVisionOcrEngine::new(ocr_cfg.ai_vision);
                            if !st.ai_testing && din_ocr::OcrEngine::is_available(&engine) {
                                st.ai_testing = true;
                                st.ai_test_status = None;
                                let hwnd_raw = hwnd.0 as isize;
                                std::thread::spawn(move || {
                                    let res = engine.test_connection().map_err(|e| e.to_string());
                                    let payload = Box::into_raw(Box::new(res));
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_AI_TEST_DONE,
                                            WPARAM(0),
                                            LPARAM(payload as isize),
                                        );
                                    }
                                });
                            }
                        }
                        Some((ControlId::ResetDefaults, _)) => {
                            st.open_dropdown = None;
                            if st.confirm_reset {
                                clear_reset_confirm(st);
                                st.config = AppConfig::default();
                                st.config.apply_language();
                                st.ai_test_status = None;
                                sync_settings_material(st);
                                persist_config(st, tr!("已恢复全部默认设置", "All settings restored to defaults"), true);
                            } else {
                                st.confirm_reset = true;
                                let _ = SetTimer(
                                    hwnd,
                                    TIMER_RESET_CONFIRM,
                                    RESET_CONFIRM_DURATION_MS,
                                    None,
                                );
                                set_notice(
                                    st,
                                    NoticeKind::Warning,
                                    tr!("请再次点击左下角按钮确认恢复默认", "Click the button again to restore the defaults"),
                                    true,
                                );
                            }
                        }
                        None => {
                            st.open_dropdown = None;
                            st.search_focused = false;
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            if start_sb_capture {
                SetCapture(hwnd);
            }
            if let Some(ed) = hide_edit {
                let _ = ShowWindow(ed, SW_HIDE);
            }
            if let Some(action) = modal_action {
                run_modal_dialog(hwnd, action);
            }
            if let Some((ed, val, rect, scale, mask)) = open_edit {
                let pad_x = (10.0 * scale).round() as i32;
                let edit_h = (20.0 * scale).round() as i32;
                let edit_y = rect.y + ((rect.height as i32 - edit_h) / 2).max(2);
                SendMessageW(
                    ed,
                    EM_SETPASSWORDCHAR,
                    WPARAM(if mask { 0x2022 } else { 0 }),
                    LPARAM(0),
                );
                let _ = SetWindowTextW(ed, &HSTRING::from(val));
                crate::glass_host::move_child(
                    ed,
                    rect.x + pad_x,
                    edit_y,
                    (rect.width as i32 - pad_x * 2).max(20),
                    edit_h,
                );
                let _ = ShowWindow(ed, SW_SHOW);
                let _ = SetFocus(ed);
                SendMessageW(ed, EM_SETSEL, WPARAM(0), LPARAM(-1));
                SETTINGS_WIN.with(|slot| {
                    if let Some(st) = slot.borrow_mut().as_mut() {
                        st.syncing_edit = false;
                    }
                });
            }
            LRESULT(0)
        }
        WM_CHAR => {
            // 侧边栏搜索输入：WM_CHAR 拿到的是输入法合成后的字符，中文可直接输入。
            let ch = char::from_u32(wparam.0 as u32);
            let mut handled = false;
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.search_focused && st.recording_hotkey.is_none() {
                        handled = true;
                        match ch {
                            Some('\u{8}') => {
                                st.search_query.pop();
                                st.scroll_y = 0;
                            }
                            Some('\u{1b}') => {
                                st.search_query.clear();
                                st.search_focused = false;
                                st.scroll_y = 0;
                            }
                            Some(c) if !c.is_control() && st.search_query.chars().count() < 32 => {
                                st.search_query.push(c);
                                st.scroll_y = 0;
                            }
                            _ => {}
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let raw_vk = wparam.0 as u16;
            // 中文输入法激活时按下字母或 ~ 会收到 VK_PROCESSKEY (0xE5)，需还原真实物理虚拟键码。
            let vk = if raw_vk == VK_PROCESSKEY.0 {
                let imm_vk = ImmGetVirtualKey(hwnd);
                if imm_vk != 0 && imm_vk != VK_PROCESSKEY.0 as u32 {
                    imm_vk as u16
                } else {
                    let scan = ((lparam.0 >> 16) & 0xFF) as u32;
                    let mapped = MapVirtualKeyW(scan, MAPVK_VSC_TO_VK);
                    if mapped != 0 {
                        mapped as u16
                    } else {
                        raw_vk
                    }
                }
            } else {
                raw_vk
            };
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let handled = handle_settings_key(hwnd, vk, ctrl, alt, shift);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        // Windows 下 PrintScreen (VK_SNAPSHOT) 仅触发 WM_KEYUP / WM_SYSKEYUP，不会触发 WM_KEYDOWN。
        WM_KEYUP | WM_SYSKEYUP if wparam.0 as u16 == VK_SNAPSHOT.0 => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let handled = SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|st| st.recording_hotkey.is_some())
            }) && handle_settings_key(hwnd, VK_SNAPSHOT.0, ctrl, alt, shift);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_UPDATE);
            let _ = KillTimer(hwnd, TIMER_ENSURE_VISIBLE);
            let _ = KillTimer(hwnd, TIMER_NOTICE_HIDE);
            let _ = KillTimer(hwnd, TIMER_RESET_CONFIRM);
            let handles = SETTINGS_WIN.with(|slot| {
                slot.borrow_mut()
                    .take()
                    .map(|st| (st.inline_edit_font, st.edit_bg_brush))
            });
            if let Some((f, b)) = handles {
                let _ = DeleteObject(f);
                if !b.is_invalid() {
                    let _ = DeleteObject(b);
                }
            }
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_settings_key(hwnd: HWND, vk: u16, ctrl: bool, alt: bool, shift: bool) -> bool {
    let mut handled = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if let Some(target) = st.recording_hotkey {
                handled = true;
                if vk == VK_ESCAPE.0 {
                    st.recording_hotkey = None;
                    st.saved_notice = None;
                } else if let Some(formatted) = format_hotkey(ctrl, alt, shift, vk) {
                    if is_hotkey_taken(&st.config, &formatted, target) {
                        set_notice(
                            st,
                            NoticeKind::Warning,
                            trf!("{formatted} 已被其他全局快捷键使用，请换一个组合", "{formatted} is already used by another global shortcut. Try a different one."),
                            true,
                        );
                    } else {
                        match target {
                            HotkeyTarget::Capture => st.config.hotkey_capture = formatted,
                            HotkeyTarget::CaptureExtra(idx) => {
                                if let Some(slot) = st.config.hotkey_capture_extra.get_mut(idx) {
                                    *slot = formatted;
                                }
                            }
                            HotkeyTarget::NewCaptureExtra => {
                                if st.config.hotkey_capture_extra.len() < MAX_EXTRA_CAPTURE_HOTKEYS
                                {
                                    st.config.hotkey_capture_extra.push(formatted);
                                }
                            }
                            HotkeyTarget::QuickCopy => st.config.hotkey_quick_copy = formatted,
                            HotkeyTarget::Pin => st.config.hotkey_pin = formatted,
                            HotkeyTarget::TogglePins => st.config.hotkey_toggle_pins = formatted,
                            HotkeyTarget::ScreenDraw => st.config.hotkey_screen_draw = formatted,
                        }
                        st.recording_hotkey = None;
                        persist_config(st, tr!("全局快捷键已生效", "Global shortcut is active"), false);
                    }
                } else if !matches!(vk as u32, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                    set_notice(
                        st,
                        NoticeKind::Warning,
                        tr!("字母/数字键需搭配 Ctrl / Alt / Shift 组合使用（单键支持 ~ / F1~F24 / PrintScreen / 小键盘）", "Letters and digits need Ctrl, Alt or Shift (~, F1–F24, PrintScreen and numpad keys work alone)"),
                        false,
                    );
                }
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if vk == VK_ESCAPE.0 {
                handled = true;
                st.open_dropdown = None;
                if st.search_focused || !st.search_query.is_empty() {
                    st.search_query.clear();
                    st.search_focused = false;
                    st.scroll_y = 0;
                }
                clear_reset_confirm(st);
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
        }
    });
    handled
}

unsafe fn poll_update_events(hwnd: HWND) -> LRESULT {
    let mut installed = false;
    let mut state_changed = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            let mut finished = false;
            if let Some(rx) = &st.update_events {
                for event in rx.try_iter() {
                    match event {
                        UpdateEvent::Checked(res) => {
                            finished = true;
                            state_changed = true;
                            st.update_checking = false;
                            st.update_available = None;
                            st.update_status = Some(match res {
                                UpdateCheckResult::UpToDate { current } => (
                                    true,
                                    trf!(
                                        "✓ 当前已是最新版本 (v{current})",
                                        "✓ You have the latest version (v{current})"
                                    ),
                                    None,
                                ),
                                UpdateCheckResult::UpdateAvailable {
                                    current,
                                    latest,
                                    url,
                                } => {
                                    st.update_available = Some(latest.clone());
                                    (
                                        true,
                                        trf!(
                                            "发现新版本 {latest}（当前 v{current}）",
                                            "{latest} is available (you have v{current})"
                                        ),
                                        Some(url),
                                    )
                                }
                                UpdateCheckResult::NoReleasePublished { current } => (
                                    true,
                                    trf!(
                                        "暂未发布线上 Release（当前 v{current}）",
                                        "No release has been published yet (you have v{current})"
                                    ),
                                    None,
                                ),
                                UpdateCheckResult::Failed(err) => (false, format!("✗ {err}"), None),
                            });
                        }
                        UpdateEvent::AutoInstalling { latest, url } => {
                            state_changed = true;
                            st.update_checking = false;
                            st.update_installing = true;
                            st.download_progress = None;
                            st.update_status = Some((
                                true,
                                trf!("正在更新至 {latest}", "Updating to {latest}"),
                                Some(url),
                            ));
                            st.update_available = Some(latest);
                        }
                        UpdateEvent::Progress(p) => st.download_progress = Some(p),
                        UpdateEvent::Installed(Ok(())) => {
                            installed = true;
                            finished = true;
                        }
                        UpdateEvent::Installed(Err(err)) => {
                            st.update_status = Some((
                                false,
                                trf!("更新失败：{err}", "Update failed: {err}"),
                                None,
                            ));
                            finished = true;
                        }
                    }
                }
            }
            st.update_anim
                .tick(st.download_progress.and_then(|p| p.fraction()));
            if finished {
                st.update_checking = false;
                st.update_installing = false;
                st.update_events = None;
                let _ = KillTimer(hwnd, TIMER_UPDATE);
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    });
    if state_changed {
        notify_controller_update_state();
    }
    if installed {
        PostQuitMessage(0);
    }
    LRESULT(0)
}

/// 改了当前没在用的那套主题材质时，提示什么时候生效。
fn material_toast(dark: bool) -> &'static str {
    let active_dark = crate::material_host::active_config().is_dark();
    if dark == active_dark {
        tr!("外观已实时更新", "Appearance updated")
    } else if dark {
        tr!(
            "已保存，切换到深色主题时生效",
            "Saved. Applies when you switch to the dark theme."
        )
    } else {
        tr!(
            "已保存，切换到浅色主题时生效",
            "Saved. Applies when you switch to the light theme."
        )
    }
}

fn apply_dropdown_choice(st: &mut SettingsState, dd_id: DropdownId, idx: usize) {
    match dd_id {
        DropdownId::MaterialKind(dark) => {
            if let Some(&(k, _)) = MATERIAL_KIND_OPTIONS.get(idx) {
                st.config.set_material_kind(dark, k);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialTint(dark) => {
            if let Some(&(k, _)) = MATERIAL_TINT_OPTIONS.get(idx) {
                st.config.set_material_tint(dark, k);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::Language => {
            if let Some((k, _)) = LANGUAGE_OPTIONS.get(idx) {
                st.config.language = k.to_string();
                st.config.apply_language();
                persist_config(st, tr!("界面语言已切换", "Display language changed"), false);
            }
        }
        DropdownId::ThemeMode => {
            if let Some(&(k, _)) = THEME_MODE_OPTIONS.get(idx) {
                st.config.theme_mode = k.to_string();
                sync_settings_material(st);
                persist_config(st, tr!("深浅外观已实时更新", "Theme updated"), false);
            }
        }
        DropdownId::MaterialBlur(dark) => {
            if let Some(&(v, _)) = MATERIAL_BLUR_OPTIONS.get(idx) {
                st.config.set_material_blur(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialOpacity(dark) => {
            if let Some(&(v, _)) = MATERIAL_OPACITY_OPTIONS.get(idx) {
                st.config.set_material_opacity(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialTintStrength(dark) => {
            if let Some(&(v, _)) = MATERIAL_TINT_STRENGTH_OPTIONS.get(idx) {
                st.config.set_material_tint_strength(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialOverlay(dark) => {
            if let Some(&(v, _)) = MATERIAL_OVERLAY_OPTIONS.get(idx) {
                st.config.set_material_overlay(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialSaturation(dark) => {
            if let Some(&(v, _)) = MATERIAL_SATURATION_OPTIONS.get(idx) {
                st.config.set_material_saturation(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialBrightness(dark) => {
            if let Some(&(v, _)) = MATERIAL_BRIGHTNESS_OPTIONS.get(idx) {
                st.config.set_material_brightness(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialLuminosity(dark) => {
            if let Some(&(v, _)) = MATERIAL_LUMINOSITY_OPTIONS.get(idx) {
                st.config.set_material_luminosity(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialCornerRadius(dark) => {
            if let Some(&(v, _)) = MATERIAL_CORNER_RADIUS_OPTIONS.get(idx) {
                st.config.set_material_corner_radius(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialShadow(dark) => {
            if let Some(&(v, _)) = MATERIAL_SHADOW_OPTIONS.get(idx) {
                st.config.set_material_shadow(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialEdgeThickness(dark) => {
            if let Some(&(v, _)) = MATERIAL_EDGE_THICKNESS_OPTIONS.get(idx) {
                st.config.set_material_edge_thickness(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialStyle(dark) => {
            if let Some(&(v, _)) = MATERIAL_STYLE_OPTIONS.get(idx) {
                st.config.set_material_style_new(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialStyleThickness(dark) => {
            if let Some(&(v, _)) = MATERIAL_STYLE_THICKNESS_OPTIONS.get(idx) {
                st.config.set_material_style_thickness(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialStyleAccent(dark) => {
            if let Some(&(v, _)) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx) {
                st.config.set_material_style_accent(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialStyleFill(dark) => {
            if let Some(&(v, _)) = MATERIAL_STYLE_PERCENT_OPTIONS.get(idx) {
                st.config.set_material_style_fill(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialEdgeLight(dark) => {
            if let Some(&(v, _)) = MATERIAL_EDGE_LIGHT_OPTIONS.get(idx) {
                st.config.set_material_edge_light(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialEdgeIntensity(dark) => {
            if let Some(&(v, _)) = MATERIAL_EDGE_INTENSITY_OPTIONS.get(idx) {
                st.config.set_material_edge_intensity(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialGlassTone(dark) => {
            if let Some(&(v, _)) = MATERIAL_GLASS_TONE_OPTIONS.get(idx) {
                st.config.set_material_glass_tone(dark, v);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::MaterialBlendPolicy(dark) => {
            if let Some(&(k, _)) = MATERIAL_BLEND_POLICY_OPTIONS.get(idx) {
                st.config.set_material_blend_policy(dark, k);
                sync_settings_material(st);
                persist_config(st, material_toast(dark), false);
            }
        }
        DropdownId::FloatingDockLayout => {
            if let Some(&(k, _)) = FLOATING_DOCK_LAYOUT_OPTIONS.get(idx) {
                st.config.floating_dock_layout = k.to_string();
                persist_config(
                    st,
                    tr!("悬浮画笔展开方向已更新", "Floating pen layout updated"),
                    false,
                );
            }
        }
        DropdownId::HistoryLimit => {
            if let Some(&(v, _)) = HISTORY_LIMIT_OPTIONS.get(idx) {
                st.config.history_limit = v;
                persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
            }
        }
        DropdownId::SnapMode => {
            if let Some(&(v, _)) = SNAP_MODE_OPTIONS.get(idx) {
                st.config.default_window_snap = v;
                persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
            }
        }
        DropdownId::PinCardStyle => {
            if let Some(&(k, _)) = PIN_CARD_STYLE_OPTIONS.get(idx) {
                st.config.pin_card_style = k.to_string();
                persist_config(
                    st,
                    tr!("贴图光晕外观已实时更新", "Pin border updated"),
                    false,
                );
            }
        }
        DropdownId::PinGlowColor => {
            if let Some(&(k, _)) = PIN_GLOW_COLOR_OPTIONS.get(idx) {
                st.config.pin_glow_color = k.to_string();
                persist_config(
                    st,
                    tr!("贴图光晕颜色已实时更新", "Pin glow color updated"),
                    false,
                );
            }
        }
        DropdownId::PinGlowThickness => {
            if let Some(&(v, _)) = PIN_GLOW_THICKNESS_OPTIONS.get(idx) {
                st.config.pin_glow_thickness = v;
                persist_config(
                    st,
                    tr!("贴图光晕粗细已实时更新", "Pin glow width updated"),
                    false,
                );
            }
        }
        DropdownId::PinGlowBrightness => {
            if let Some(&(v, _)) = PIN_GLOW_BRIGHTNESS_OPTIONS.get(idx) {
                st.config.pin_glow_brightness = v;
                persist_config(
                    st,
                    tr!("贴图光晕亮度已实时更新", "Pin glow brightness updated"),
                    false,
                );
            }
        }
        DropdownId::PinGlowDisplay => {
            if let Some(&(k, _)) = PIN_GLOW_DISPLAY_OPTIONS.get(idx) {
                st.config.pin_glow_display = k.to_string();
                persist_config(
                    st,
                    tr!("贴图光晕显示方式已实时更新", "Pin glow display updated"),
                    false,
                );
            }
        }
        DropdownId::PinDoubleClick => {
            if let Some(&(k, _)) = PIN_DBLCLK_OPTIONS.get(idx) {
                st.config.pin_double_click = k.to_string();
                persist_config(
                    st,
                    tr!("贴图双击操作已保存", "Pin double-click action saved"),
                    false,
                );
            }
        }
        DropdownId::SaveNameFormat => {
            if let Some(&(k, _)) = SAVE_NAME_FORMAT_OPTIONS.get(idx) {
                st.config.save_name_format = k.to_string();
                persist_config(
                    st,
                    tr!("文件命名格式已保存", "File name format saved"),
                    false,
                );
            }
        }
        DropdownId::AnnoThickness => {
            if let Some(&(v, _)) = ANNO_THICKNESS_OPTIONS.get(idx) {
                st.config.annotation.thickness = v;
                persist_config(st, tr!("默认线宽已保存", "Default line width saved"), false);
            }
        }
        DropdownId::AnnoTextSize => {
            if let Some(&(v, _)) = ANNO_TEXT_SIZE_OPTIONS.get(idx) {
                st.config.annotation.text_size = v;
                persist_config(st, tr!("默认字号已保存", "Default text size saved"), false);
            }
        }
        DropdownId::AnnoCornerRadius => {
            if let Some(&(v, _)) = ANNO_CORNER_RADIUS_OPTIONS.get(idx) {
                st.config.annotation.shape_corner_radius = v;
                persist_config(
                    st,
                    tr!("默认圆角已保存", "Default corner radius saved"),
                    false,
                );
            }
        }
        DropdownId::WatermarkAngle => {
            if let Some(&(v, _)) = WATERMARK_ANGLE_OPTIONS.get(idx) {
                st.config.annotation.watermark_angle = v;
                persist_config(st, tr!("水印角度已保存", "Watermark angle saved"), false);
            }
        }
        DropdownId::WatermarkOpacity => {
            if let Some(&(v, _)) = WATERMARK_OPACITY_OPTIONS.get(idx) {
                st.config.annotation.watermark_opacity = v;
                persist_config(
                    st,
                    tr!("水印不透明度已保存", "Watermark opacity saved"),
                    false,
                );
            }
        }
        DropdownId::OcrEngine => {
            if let Some(&(k, _)) = OCR_OPTIONS.get(idx) {
                st.config.ocr_engine = k.to_string();
                persist_config(st, tr!("OCR 引擎已保存", "OCR engine saved"), false);
            }
        }
        DropdownId::AiProtocol => {
            if let Some(&(k, _)) = AI_PROTOCOL_OPTIONS.get(idx) {
                st.config.ai_ocr_protocol = k.to_string();
                st.ai_test_status = None;
                persist_config(st, tr!("接口协议已保存", "API protocol saved"), false);
            }
        }
    }
}

/// 在释放 `SETTINGS_WIN` 借用后执行模态系统文件/目录对话框，彻底规避嵌套消息循环重入 panic。
fn run_modal_dialog(hwnd: HWND, action: ModalDialogAction) {
    match action {
        ModalDialogAction::BrowseFolder {
            field,
            title,
            initial,
        } => {
            let Some(chosen) = pick_folder_dialog(hwnd, title, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.config, field) = path_str;
                    persist_config(st, tr!("目录路径已更新", "Folder updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseFile {
            field,
            title,
            filter,
            initial,
        } => {
            let Some(chosen) = pick_file_dialog(hwnd, title, filter, initial.as_deref()) else {
                return;
            };
            let path_str = chosen.to_string_lossy().into_owned();
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    *path_field_mut(&mut st.config, field) = path_str;
                    persist_config(st, tr!("文件路径已更新", "File path updated"), false);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::BrowseDataDir { initial } => {
            let Some(chosen) = pick_folder_dialog(
                hwnd,
                tr!(
                    "选择程序配置与数据目录（存放配置、截图历史与日志）",
                    "Choose the config and data folder (config, screenshot history and logs)"
                ),
                initial.as_deref(),
            ) else {
                return;
            };
            switch_data_dir(hwnd, Some(chosen.as_path()));
        }
        ModalDialogAction::ResetDataDir => {
            switch_data_dir(hwnd, None);
        }
        ModalDialogAction::ExportConfig { toml } => {
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出配置文件", "Export config file"),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                "toml",
                "Din_config.toml",
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let write_res = std::fs::write(&dest, toml);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("配置文件已导出", "Config exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出失败：{err}", "Export failed: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ImportConfig => {
            let Some(src) = pick_file_dialog(
                hwnd,
                tr!(
                    "选择要导入的 Din 配置文件",
                    "Choose a Din config file to import"
                ),
                tr!(
                    "TOML 配置文件 (*.toml)\0*.toml\0所有文件 (*.*)\0*.*\0\0",
                    "TOML config files (*.toml)\0*.toml\0All files (*.*)\0*.*\0\0"
                ),
                Some(&AppConfig::app_data_dir()),
            ) else {
                return;
            };
            let read_res = std::fs::read_to_string(&src);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match read_res {
                        Ok(content) => {
                            st.config = AppConfig::from_toml_str_with_language(
                                &content,
                                &st.config.language,
                            );
                            st.config.apply_language();
                            st.ai_test_status = None;
                            sync_settings_material(st);
                            persist_config(
                                st,
                                tr!("配置文件已导入并生效", "Config imported and applied"),
                                true,
                            );
                        }
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("读取失败：{err}", "Couldn't read the file: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
        ModalDialogAction::ExportLog { config } => {
            let default_name = crate::logging::default_export_log_filename();
            let initial_dir = crate::logging::default_export_log_dir();
            let Some(dest) = save_file_dialog(
                hwnd,
                tr!("导出诊断日志", "Export diagnostic log"),
                tr!(
                    "日志文件 (*.log)\0*.log\0文本文件 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0\0",
                    "Log files (*.log)\0*.log\0Text files (*.txt)\0*.txt\0All files (*.*)\0*.*\0\0"
                ),
                "log",
                &default_name,
                Some(&initial_dir),
            ) else {
                return;
            };
            let report = crate::logging::build_diagnostic_log(&config);
            let write_res = std::fs::write(&dest, report);
            SETTINGS_WIN.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    match write_res {
                        Ok(()) => set_notice(
                            st,
                            NoticeKind::Success,
                            tr!("诊断日志已导出", "Diagnostic log exported"),
                            true,
                        ),
                        Err(err) => {
                            set_notice(
                                st,
                                NoticeKind::Warning,
                                trf!("导出日志失败：{err}", "Couldn't export the log: {err}"),
                                true,
                            );
                        }
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
        }
    }
}

fn canonical_hotkey_label(spec: &str, default_spec: &str) -> String {
    let trimmed = spec.trim();
    let effective = if trimmed.is_empty() {
        default_spec
    } else {
        trimmed
    };
    parse_hotkey(effective)
        .map(|p| p.label)
        .unwrap_or_else(|| effective.to_string())
}

fn is_hotkey_taken(cfg: &AppConfig, candidate: &str, exclude: HotkeyTarget) -> bool {
    if exclude != HotkeyTarget::Capture
        && canonical_hotkey_label(&cfg.hotkey_capture, DEFAULT_CAPTURE_HOTKEY)
            .eq_ignore_ascii_case(candidate)
    {
        return true;
    }
    for (idx, extra) in cfg.hotkey_capture_extra.iter().enumerate() {
        if exclude != HotkeyTarget::CaptureExtra(idx) && extra.eq_ignore_ascii_case(candidate) {
            return true;
        }
    }
    if exclude != HotkeyTarget::QuickCopy
        && canonical_hotkey_label(&cfg.hotkey_quick_copy, DEFAULT_QUICK_COPY_HOTKEY)
            .eq_ignore_ascii_case(candidate)
    {
        return true;
    }
    if exclude != HotkeyTarget::Pin
        && canonical_hotkey_label(&cfg.hotkey_pin, DEFAULT_PIN_HOTKEY)
            .eq_ignore_ascii_case(candidate)
    {
        return true;
    }
    if exclude != HotkeyTarget::TogglePins
        && canonical_hotkey_label(&cfg.hotkey_toggle_pins, DEFAULT_TOGGLE_PINS_HOTKEY)
            .eq_ignore_ascii_case(candidate)
    {
        return true;
    }
    if exclude != HotkeyTarget::ScreenDraw
        && canonical_hotkey_label(&cfg.hotkey_screen_draw, DEFAULT_SCREEN_DRAW_HOTKEY)
            .eq_ignore_ascii_case(candidate)
    {
        return true;
    }
    false
}

fn switch_data_dir(hwnd: HWND, target: Option<&std::path::Path>) {
    let current = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|st| st.config.clone()));
    let Some(current) = current else {
        return;
    };
    let result = AppConfig::change_data_dir(&current, target);
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            match result {
                Ok(DataDirSwitchOutcome::Unchanged) => {
                    set_notice(
                        st,
                        NoticeKind::Success,
                        tr!("当前已使用该配置目录", "Already using this folder"),
                        true,
                    );
                }
                Ok(DataDirSwitchOutcome::Migrated(loaded)) => {
                    st.config = loaded;
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.config.clone());
                    st.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已迁移配置、截图历史与日志到新目录",
                                "Config, history and logs moved to the new folder"
                            ),
                            true,
                        );
                    }
                }
                Ok(DataDirSwitchOutcome::SwitchedExisting(loaded)) => {
                    st.config = loaded;
                    st.config.apply_language();
                    sync_settings_material(st);
                    let (active, warn_msg) = (st.on_saved)(st.config.clone());
                    st.active_hotkeys = active;
                    if let Some(w) = warn_msg {
                        set_notice(st, NoticeKind::Warning, w, true);
                    } else {
                        set_notice(
                            st,
                            NoticeKind::Success,
                            tr!(
                                "已切换至目标目录中的已有配置",
                                "Switched to the config already in that folder"
                            ),
                            true,
                        );
                    }
                }
                Err(err) => {
                    set_notice(st, NoticeKind::Warning, err, true);
                }
            }
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
}

fn read_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let written = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

fn apply_edit_text(st: &mut SettingsState, inp: InputId) {
    let mut text = read_edit_text(st.inline_edit);
    if inp == InputId::FilePrefix {
        text.retain(|ch| !matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    }
    let trimmed = text.trim_matches('"').to_string();
    let slot = input_field_mut(&mut st.config, inp);
    if *slot != trimmed {
        *slot = trimmed;
        if matches!(
            inp,
            InputId::AiOcrEndpoint | InputId::AiOcrModel | InputId::AiOcrApiKey
        ) {
            st.ai_test_status = None;
        }
        persist_config(st, tr!("设置已自动保存", "Settings saved"), false);
    }
}

/// 单行原生 EDIT 子类过程：补齐 Ctrl+A 全选，并拦截 Enter/Esc 结束编辑且消除系统提示音。
unsafe extern "system" fn inline_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == b'A' as u16 && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 || vk == VK_ESCAPE.0 {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = SetFocus(parent);
                }
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            if matches!(wparam.0, 0x01 | 0x0D | 0x1B) {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    let orig_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    let orig_proc: WNDPROC = std::mem::transmute::<isize, WNDPROC>(orig_ptr);
    CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam)
}

/// 界面快照脚本用：切到第 `index` 个标签页并滚动到 `scroll_y`。返回窗口是否存在。
pub fn debug_select_tab(index: usize, scroll_y: i32) -> bool {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        st.tab = SettingsTab::ALL[index.min(SettingsTab::ALL.len() - 1)];
        st.scroll_y = scroll_y.max(0);
        st.open_dropdown = None;
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
        true
    } else {
        false
    }
}

/// 界面快照脚本用：展开当前页上第 `nth` 个下拉框。
pub fn debug_open_dropdown(nth: usize) {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        let found = st
            .hits
            .iter()
            .filter_map(|h| match h.id {
                ControlId::Dropdown(id) => Some((id, h.rect)),
                _ => None,
            })
            .nth(nth)?;
        st.open_dropdown = Some(found);
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面快照脚本用：走和点击分段按钮一样的流程切换界面语言。
pub fn debug_pick_language(key: &str) {
    SETTINGS_WIN.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            if let Some(idx) = LANGUAGE_OPTIONS.iter().position(|(k, _)| *k == key) {
                apply_dropdown_choice(st, DropdownId::Language, idx);
            }
        }
    });
}

/// 界面快照脚本用：临时改设置里的某一项（不保存），用来展示平时看不到的选项。
pub fn debug_with_config(f: fn(&mut AppConfig)) {
    SETTINGS_WIN.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            f(&mut st.config);
        }
    });
}

/// 界面快照脚本用：在搜索框里填入文字。
pub fn debug_search(query: &str) {
    let hwnd = SETTINGS_WIN.with(|s| {
        let mut guard = s.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        st.search_query = query.into();
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

/// 界面快照脚本用：在「关于」页展示更新进行中的按钮；`percent` 为 `None` 时展示检查中。
pub fn debug_show_update(percent: Option<u64>) {
    SETTINGS_WIN.with(|s| {
        if let Ok(mut guard) = s.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.update_checking = percent.is_none();
                st.update_installing = percent.is_some();
                st.update_status = percent.map(|_| {
                    (
                        true,
                        tr!("正在更新至 v9.9.9", "Updating to v9.9.9").into(),
                        None,
                    )
                });
                st.download_progress = percent.map(|received| DownloadProgress {
                    received,
                    total: Some(100),
                });
                st.update_anim = UpdateAnim {
                    fill: percent.unwrap_or(0) as f32 / 100.0,
                    phase: 0.5,
                    determinate: percent.is_some(),
                };
            }
        }
    });
    debug_select_tab(SettingsTab::ALL.len() - 1, 0);
}

/// 界面快照脚本用：标签页数量。
pub fn debug_tab_count() -> usize {
    SettingsTab::ALL.len()
}

/// 界面快照脚本用：关闭设置窗口。
pub fn debug_close() {
    let hwnd = SETTINGS_WIN.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_anim_fills_toward_progress_and_loops_when_unknown() {
        let mut a = UpdateAnim::default();
        let mut last = 0.0;
        for _ in 0..60 {
            a.tick(Some(0.6));
            let (start, end) = a.span();
            assert_eq!(start, 0.0);
            assert!(end >= last && end <= 0.6);
            last = end;
        }
        assert!(last > 0.599);

        let mut b = UpdateAnim::default();
        let starts: Vec<f32> = (0..100)
            .map(|_| {
                b.tick(None);
                let (start, end) = b.span();
                assert!(start < 1.0 && end > 0.0 && end > start);
                start
            })
            .collect();
        assert!(starts.windows(2).any(|w| w[1] < w[0]), "流光应循环");
    }

    #[test]
    fn style_defaults_sit_on_slider_stops() {
        let cfg = AppConfig::default();
        for dark in [false, true] {
            let set = cfg.material_set(dark);
            assert!(!set.style_new, "默认保持经典样式");
            let has = |opts: &[(u32, Tr)], v| opts.iter().any(|(o, _)| *o == v);
            assert!(has(&MATERIAL_STYLE_THICKNESS_OPTIONS, set.style_thickness));
            assert!(has(&MATERIAL_STYLE_PERCENT_OPTIONS, set.style_accent));
            assert!(has(&MATERIAL_STYLE_PERCENT_OPTIONS, set.style_fill));
        }
    }

    #[test]
    fn material_card_lists_only_effective_params() {
        let mut cfg = AppConfig::default();
        cfg.set_material_tint(false, "indigo");
        let mut rows = |kind: &str, new_style: bool| {
            cfg.set_material_kind(false, kind);
            cfg.set_material_style_new(false, new_style);
            MaterialRows::of(&cfg.material_set(false))
        };
        assert_eq!(rows("solid", true).count(), 1);
        assert_eq!(rows("alpha", true).count(), 3);
        let acrylic = rows("desktop_acrylic", false);
        assert!(acrylic.classic && acrylic.luminosity && acrylic.glass_tone && acrylic.blend);
        assert_eq!(acrylic.count(), 17);
        let styled = rows("desktop_acrylic", true);
        assert!(styled.style_params && !styled.classic && !styled.glass_tone && !styled.blend);
        assert_eq!(styled.count(), 12);
        assert!(!rows("persistent_acrylic", false).luminosity);
        let liquid = rows("liquid_glass", true);
        assert!(!liquid.style && liquid.classic && !liquid.luminosity && !liquid.glass_tone);
        let mica = rows("mica", true);
        assert!(!mica.style && mica.classic && !mica.blend);
        assert!(!rows("gaussian_blur", false).shape);
    }

    #[test]
    fn slider_snaps_to_nearest_option() {
        let track = PhysicalRect::new(100, 0, 200, 28);
        assert_eq!(slider_idx_at(100, track, 5), 0);
        assert_eq!(slider_idx_at(150, track, 5), 1);
        assert_eq!(slider_idx_at(200, track, 5), 2);
        assert_eq!(slider_idx_at(300, track, 5), 4);
        // 拖出轨道两端时夹紧，不越界。
        assert_eq!(slider_idx_at(0, track, 5), 0);
        assert_eq!(slider_idx_at(999, track, 5), 4);
        assert_eq!(slider_idx_at(200, track, 1), 0);
    }

    #[test]
    fn default_material_values_are_slider_stops() {
        // 默认值不在档位里时滑杆会停在最左，和右边显示的数值对不上。
        let cfg = crate::config::AppConfig::default();
        for dark in [false, true] {
            let set = cfg.material_set(dark);
            assert!(MATERIAL_LUMINOSITY_OPTIONS
                .iter()
                .any(|(v, _)| *v == set.luminosity));
            assert!(MATERIAL_GLASS_TONE_OPTIONS
                .iter()
                .any(|(v, _)| *v == set.glass_tone));
            assert!(MATERIAL_EDGE_INTENSITY_OPTIONS
                .iter()
                .any(|(v, _)| *v == set.edge_intensity));
        }
    }
}
