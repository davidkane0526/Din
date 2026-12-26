//! 设置中心的界面状态与绘制。窗口、系统对话框与保存由各平台宿主负责。

mod controls;
mod model;
mod options;
mod pages;

pub use model::{ChoiceEffect, ChoiceNotice, HotkeyInput, RenderEnv, SettingsModel, UpdateEvent};
pub use options::*;
pub use pages::OcrEngineStatus;

use din_core::{
    parse_hotkey, tr, PhysicalPoint, PhysicalRect, Rgba, DEFAULT_CAPTURE_HOTKEY,
    DEFAULT_PIN_HOTKEY, DEFAULT_QUICK_COPY_HOTKEY, DEFAULT_SCREEN_DRAW_HOTKEY,
    DEFAULT_TOGGLE_PINS_HOTKEY,
};

use crate::config::AppConfig;
use crate::icons::{draw_settings_icon, SettingsIconKind};
use crate::surface::Surface;
use crate::theme::PanelTheme;

/// 所有 crate 共用工作区版本号，这里就是程序版本。
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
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
    pub const ALL: [Self; 8] = [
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
    pub fn description(self) -> &'static str {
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

    pub fn label(self) -> &'static str {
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
pub enum DropdownId {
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
    MaterialShadow(bool),
    MaterialEdgeThickness(bool),
    MaterialStyleThickness(bool),
    MaterialStyleAccent(bool),
    MaterialStyleFill(bool),
    MaterialEdgeLight(bool),
    MaterialEdgeIntensity(bool),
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
    UpdateChannel,
    AnnoThickness,
    AnnoTextSize,
    AnnoCornerRadius,
    WatermarkAngle,
    WatermarkOpacity,
    OcrEngine,
    TranslateEngine,
    AiProtocol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputId {
    FilePrefix,
    WatermarkText,
    AiOcrEndpoint,
    AiOcrModel,
    AiOcrApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathField {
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
pub enum HotkeyTarget {
    Capture,
    CaptureExtra(usize),
    NewCaptureExtra,
    QuickCopy,
    Pin,
    TogglePins,
    ScreenDraw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlId {
    Tab(SettingsTab),
    ResetDefaults,
    CheckAutoStart,
    CheckRunAsAdmin,
    CheckAdminAutoStart,
    CheckShowFloatingDock,
    CheckAutoSave,
    CheckShowGuide,
    CheckPinTopmost,
    CheckRestorePins,
    CheckPopupElevation,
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
    CheckExportApiKey,
    ImportConfig,
    ExportLog,
    OpenConfigDir,
    OpenPluginsDir,
    OpenSaveDir,
    OpenRepository,
    AutoDetectLocalOcr,
    TestAiOcr,
    CheckUpdate,
    ScrollbarTrack,
    ScrollbarThumb,
}

#[derive(Clone, Copy)]
pub struct HitItem {
    pub id: ControlId,
    pub rect: PhysicalRect,
}

/// 更新按钮内的进度动画；位置均为占按钮宽度的比例。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UpdateAnim {
    /// 已知总大小时，平滑追赶真实下载进度的填充量。
    fill: f32,
    /// 总大小未知（检查中、刚开始下载）时流光的循环位置。
    phase: f32,
    determinate: bool,
}

impl UpdateAnim {
    const BAND: f32 = 0.7;

    /// 停在指定进度的动画，`None` 为进度未知。界面快照用。
    pub fn fixed(progress: Option<f32>) -> Self {
        Self {
            fill: progress.unwrap_or(0.0),
            phase: 0.5,
            determinate: progress.is_some(),
        }
    }

    pub fn tick(&mut self, target: Option<f32>) {
        self.determinate = target.is_some();
        match target {
            Some(t) => self.fill += (t.clamp(0.0, 1.0) - self.fill) * 0.25,
            None => self.phase = (self.phase + 0.025) % 1.0,
        }
    }

    pub fn flowing(&self) -> bool {
        !self.determinate
    }

    /// 当前高亮区间的左右端，可能超出 0..1，由绘制端裁切。
    pub fn span(&self) -> (f32, f32) {
        if self.determinate {
            (0.0, self.fill)
        } else {
            let start = self.phase * (1.0 + Self::BAND) - Self::BAND;
            (start, start + Self::BAND)
        }
    }
}

/// 下载进度（字节）。
#[derive(Debug, Clone, Copy)]
pub struct DownloadProgress {
    pub received: u64,
    pub total: Option<u64>,
}

impl DownloadProgress {
    /// 完成比例（0..=1）；服务器未给出总大小时为 `None`。
    pub fn fraction(&self) -> Option<f32> {
        self.total
            .map(|t| (self.received as f32 / t.max(1) as f32).min(1.0))
    }
}

pub fn input_field_mut(cfg: &mut AppConfig, id: InputId) -> &mut String {
    match id {
        InputId::FilePrefix => &mut cfg.file_prefix,
        InputId::WatermarkText => &mut cfg.annotation.watermark_text,
        InputId::AiOcrEndpoint => &mut cfg.ai_ocr_endpoint,
        InputId::AiOcrModel => &mut cfg.ai_ocr_model,
        InputId::AiOcrApiKey => &mut cfg.ai_ocr_api_key,
    }
}

pub fn path_field_mut(cfg: &mut AppConfig, field: PathField) -> &mut String {
    match field {
        PathField::SaveDir => &mut cfg.save_dir,
        PathField::LocalOcrBridge => &mut cfg.local_ocr_bridge,
        PathField::LocalOcrExe => &mut cfg.local_ocr_exe,
        PathField::LocalOcrDir => &mut cfg.local_ocr_dir,
        PathField::PpOcrWorker => &mut cfg.pp_ocr_worker,
        PathField::PpOcrModels => &mut cfg.pp_ocr_models,
    }
}

pub fn draw_tab_icon(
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
pub fn settings_theme(scale: f32) -> PanelTheme {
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
pub fn settings_sidebar_w(scale: f32) -> i32 {
    (204.0 * scale).round() as i32
}

/// 内容列：侧边栏右侧，左右各留 content_pad，最宽 680 DIP。
pub fn settings_column(w: i32, pt: PanelTheme) -> (i32, i32) {
    let s = pt.scale;
    let sidebar_w = settings_sidebar_w(s);
    let max_w = (680.0 * s).round() as i32;
    let avail = (w - sidebar_w - pt.content_pad * 2 - (12.0 * s).round() as i32).max(320);
    let cw = avail.min(max_w);
    (sidebar_w + pt.content_pad, cw)
}

/// 滑杆档位总数：滑杆按轨道位置吸附到离散选项，配置值语义与下拉完全一致。
pub fn dropdown_option_count(dd_id: DropdownId) -> usize {
    match dd_id {
        DropdownId::MaterialBlur(_) => MATERIAL_BLUR_OPTIONS.len(),
        DropdownId::MaterialOpacity(_) => MATERIAL_OPACITY_OPTIONS.len(),
        DropdownId::MaterialTintStrength(_) => MATERIAL_TINT_STRENGTH_OPTIONS.len(),
        DropdownId::MaterialOverlay(_) => MATERIAL_OVERLAY_OPTIONS.len(),
        DropdownId::MaterialSaturation(_) => MATERIAL_SATURATION_OPTIONS.len(),
        DropdownId::MaterialBrightness(_) => MATERIAL_BRIGHTNESS_OPTIONS.len(),
        DropdownId::MaterialLuminosity(_) => MATERIAL_LUMINOSITY_OPTIONS.len(),
        DropdownId::MaterialShadow(_) => MATERIAL_SHADOW_OPTIONS.len(),
        DropdownId::MaterialEdgeThickness(_) => MATERIAL_EDGE_THICKNESS_OPTIONS.len(),
        DropdownId::MaterialStyleThickness(_) => MATERIAL_STYLE_THICKNESS_OPTIONS.len(),
        DropdownId::MaterialStyleAccent(_) | DropdownId::MaterialStyleFill(_) => {
            MATERIAL_STYLE_PERCENT_OPTIONS.len()
        }
        DropdownId::MaterialEdgeLight(_) => MATERIAL_EDGE_LIGHT_OPTIONS.len(),
        DropdownId::MaterialEdgeIntensity(_) => MATERIAL_EDGE_INTENSITY_OPTIONS.len(),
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
pub fn slider_idx_at(x: i32, track: PhysicalRect, count: usize) -> usize {
    if count <= 1 || track.width == 0 {
        return 0;
    }
    let frac = ((x - track.x) as f32 / track.width as f32).clamp(0.0, 1.0);
    (frac * (count - 1) as f32).round() as usize
}

pub fn hit_control(hits: &[HitItem], pt: PhysicalPoint) -> Option<ControlId> {
    hits.iter()
        .rev()
        .find(|h| h.rect.contains(pt))
        .map(|h| h.id)
}

pub fn canonical_hotkey_label(spec: &str, default_spec: &str) -> String {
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

pub fn is_hotkey_taken(cfg: &AppConfig, candidate: &str, exclude: HotkeyTarget) -> bool {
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

#[cfg(test)]
mod tests {
    use din_core::Tr;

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
        let mut rows = |kind: &str| {
            cfg.set_material_kind(false, kind);
            MaterialRows::of(&cfg.material_set(false))
        };
        assert_eq!(rows("solid").count(), 1);
        assert_eq!(rows("alpha").count(), 3);
        // 亚克力与 Mica 只列材质厚度、强调色浓度、底色浓度这一套。
        for kind in ["desktop_acrylic", "persistent_acrylic", "mica", "mica_alt"] {
            let r = rows(kind);
            assert!(r.style && r.style_accent && !r.optics && !r.tinting && !r.blend);
            assert_eq!(r.count(), 10, "{kind}");
        }
        let aero = rows("aero");
        assert!(aero.style && aero.tinting && !aero.optics && aero.blend);
        let liquid = rows("liquid_glass");
        assert!(!liquid.style && liquid.optics && liquid.tinting && !liquid.luminosity);
        let blur = rows("gaussian_blur");
        assert!(!blur.shape && blur.optics && blur.luminosity && !blur.blend);
        cfg.set_material_tint(false, "auto");
        cfg.set_material_kind(false, "desktop_acrylic");
        assert!(!MaterialRows::of(&cfg.material_set(false)).style_accent);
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
            assert!(MATERIAL_EDGE_INTENSITY_OPTIONS
                .iter()
                .any(|(v, _)| *v == set.edge_intensity));
        }
    }
}
