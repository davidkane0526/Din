mod choice;
mod render;

pub use self::choice::{ChoiceEffect, ChoiceNotice};
pub use self::render::RenderEnv;
use super::*;
use crate::record::hud::is_modifier_vk;
use crate::update::UpdateCheckResult;
use din_core::hotkey::format_hotkey;
use din_core::{tr, trf, PhysicalRect, Plugin, MAX_EXTRA_CAPTURE_HOTKEYS};

/// 录制快捷键时一次按键的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyInput {
    Cancelled,
    /// 还没按下主键。
    Pending,
    /// 已写入配置，需要保存。
    Assigned,
    Rejected {
        notice: String,
        auto_hide: bool,
    },
}

pub enum UpdateEvent {
    Checked(UpdateCheckResult),
    AutoInstalling { latest: String, url: String },
    Progress(DownloadProgress),
    Installed(Result<(), String>),
}

/// 设置中心的全部界面状态，不含窗口句柄。
pub struct SettingsModel {
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub config: AppConfig,
    pub active_hotkeys: ActiveHotkeys,
    pub recording_hotkey: Option<HotkeyTarget>,
    pub tab: SettingsTab,
    pub scroll_y: i32,
    pub max_scroll: i32,
    pub scrollbar_track: Option<PhysicalRect>,
    pub scrollbar_thumb: Option<PhysicalRect>,
    pub dragging_scrollbar: Option<(i32, i32)>,
    pub hovered: Option<ControlId>,
    pub open_dropdown: Option<(DropdownId, PhysicalRect)>,
    pub focused_input: Option<InputId>,
    pub tracking: bool,
    pub confirm_reset: bool,
    pub show_ai_api_key: bool,
    /// 导出配置时是否带上 AI Key；每次打开设置都从不带开始。
    pub export_api_key: bool,
    pub saved_notice: Option<(NoticeKind, String)>,
    pub ai_testing: bool,
    pub ai_test_status: Option<(bool, String)>,
    /// 管理员开机自启动切换进行中，防重复点击。
    pub admin_autostart_busy: bool,
    pub update_checking: bool,
    pub update_status: Option<(bool, String, Option<String>)>,
    pub update_available: Option<String>,
    pub update_installing: bool,
    pub download_progress: Option<DownloadProgress>,
    pub update_anim: UpdateAnim,
    /// 侧边栏搜索关键词；非空时内容区显示跨页搜索结果。
    pub search_query: String,
    pub search_focused: bool,
    /// 滑杆拖动中的下拉 id 与上次已落盘档位，避免拖动时重复保存。
    pub dragging_slider: Option<DropdownId>,
    pub slider_last_idx: Option<usize>,
    pub hits: Vec<HitItem>,
    /// 装好的识别与翻译插件，由宿主在打开「文字识别」页时更新。
    pub plugins: Vec<Plugin>,
}

impl SettingsModel {
    pub fn new(config: AppConfig, active_hotkeys: ActiveHotkeys, scale: f32) -> Self {
        Self {
            scale,
            config,
            active_hotkeys,
            tab: SettingsTab::System,
            width: Default::default(),
            height: Default::default(),
            recording_hotkey: Default::default(),
            scroll_y: Default::default(),
            max_scroll: Default::default(),
            scrollbar_track: Default::default(),
            scrollbar_thumb: Default::default(),
            dragging_scrollbar: Default::default(),
            hovered: Default::default(),
            open_dropdown: Default::default(),
            focused_input: Default::default(),
            tracking: Default::default(),
            confirm_reset: Default::default(),
            show_ai_api_key: Default::default(),
            export_api_key: Default::default(),
            saved_notice: Default::default(),
            ai_testing: Default::default(),
            ai_test_status: Default::default(),
            admin_autostart_busy: Default::default(),
            update_checking: Default::default(),
            update_status: Default::default(),
            update_available: Default::default(),
            update_installing: Default::default(),
            download_progress: Default::default(),
            update_anim: Default::default(),
            search_query: Default::default(),
            search_focused: Default::default(),
            dragging_slider: Default::default(),
            slider_last_idx: Default::default(),
            hits: Default::default(),
            plugins: Default::default(),
        }
    }

    /// 把录制到的快捷键写进对应的设置项。
    /// 正在录制快捷键时的按键。
    pub fn record_hotkey(&mut self, vk: u16, ctrl: bool, alt: bool, shift: bool) -> HotkeyInput {
        let Some(target) = self.recording_hotkey else {
            return HotkeyInput::Pending;
        };
        if vk == 0x1B {
            self.recording_hotkey = None;
            self.saved_notice = None;
            return HotkeyInput::Cancelled;
        }
        if let Some(label) = format_hotkey(ctrl, alt, shift, vk) {
            if is_hotkey_taken(&self.config, &label, target) {
                return HotkeyInput::Rejected {
                    notice: trf!(
                        "{label} 已被其他全局快捷键使用，请换一个组合",
                        "{label} is already used by another global shortcut. Try a different one."
                    ),
                    auto_hide: true,
                };
            }
            self.assign_hotkey(target, label);
            self.recording_hotkey = None;
            return HotkeyInput::Assigned;
        }
        // 只按下修饰键，继续等主键。
        if is_modifier_vk(vk) {
            return HotkeyInput::Pending;
        }
        HotkeyInput::Rejected {
            notice: tr!("字母/数字键需搭配 Ctrl / Alt / Shift 组合使用（单键支持 ~ / F1~F24 / PrintScreen / 小键盘）", "Letters and digits need Ctrl, Alt or Shift (~, F1–F24, PrintScreen and numpad keys work alone)").into(),
            auto_hide: false,
        }
    }

    /// Esc：收起下拉框并清空搜索。
    pub fn dismiss(&mut self) {
        self.open_dropdown = None;
        if self.search_focused || !self.search_query.is_empty() {
            self.search_query.clear();
            self.search_focused = false;
            self.scroll_y = 0;
        }
    }

    /// 更新后台检查、下载的进展。
    pub fn on_update_event(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::Checked(res) => {
                self.update_checking = false;
                self.update_available = None;
                self.update_status = Some(match res {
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
                        let status = trf!(
                            "发现新版本 {latest}（当前 v{current}）",
                            "{latest} is available (you have v{current})"
                        );
                        self.update_available = Some(latest);
                        (true, status, Some(url))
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
                self.update_checking = false;
                self.update_installing = true;
                self.download_progress = None;
                self.update_status = Some((
                    true,
                    trf!("正在更新至 {latest}", "Updating to {latest}"),
                    Some(url),
                ));
                self.update_available = Some(latest);
            }
            UpdateEvent::Progress(p) => self.download_progress = Some(p),
            UpdateEvent::Installed(Ok(())) => {}
            UpdateEvent::Installed(Err(err)) => {
                self.update_status =
                    Some((false, trf!("更新失败：{err}", "Update failed: {err}"), None));
            }
        }
    }

    pub fn assign_hotkey(&mut self, target: HotkeyTarget, label: String) {
        let cfg = &mut self.config;
        match target {
            HotkeyTarget::Capture => cfg.hotkey_capture = label,
            HotkeyTarget::CaptureExtra(idx) => {
                if let Some(slot) = cfg.hotkey_capture_extra.get_mut(idx) {
                    *slot = label;
                }
            }
            HotkeyTarget::NewCaptureExtra => {
                if cfg.hotkey_capture_extra.len() < MAX_EXTRA_CAPTURE_HOTKEYS {
                    cfg.hotkey_capture_extra.push(label);
                }
            }
            HotkeyTarget::QuickCopy => cfg.hotkey_quick_copy = label,
            HotkeyTarget::Pin => cfg.hotkey_pin = label,
            HotkeyTarget::TogglePins => cfg.hotkey_toggle_pins = label,
            HotkeyTarget::ScreenDraw => cfg.hotkey_screen_draw = label,
        }
    }
}

#[cfg(test)]
mod tests;
