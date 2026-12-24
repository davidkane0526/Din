//! 标注调色板弹窗状态机与色彩空间转换模块（参考 PixPin「选择颜色」面板）。
//!
//! 职责：
//! - 维护 HSVA 连续取色状态、原始颜色备份（供取消回滚）与目标色板槽位；
//! - 提供 RGB <-> HSV 精确互转以及 Hex / RGB / HSV / 百分比透明度双向解析与格式化；
//! - 计算 DPI 自适应的面板各区域几何布局、命中测试、拖拽更新与键盘输入编辑；
//! - 保持与 Win32 窗口和软件光栅化完全解耦，便于单元测试覆盖。

mod convert;
mod input;
mod layout;

pub use self::convert::{hsv_to_rgba, rgba_to_hsv};
pub use self::layout::panel_dimensions;
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

/// 调色板底部数值输入框支持的色彩表示格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickerColorFormat {
    Hex,
    Rgb,
    Hsv,
}

impl PickerColorFormat {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Rgb, Self::Hsv];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "Hex",
            Self::Rgb => "RGB",
            Self::Hsv => "HSV",
        }
    }
}

/// 调色板当前获得键盘焦点的文本输入区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickerFocus {
    None,
    ColorInput,
    AlphaInput,
}

/// 调色板命中区域枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickerHit {
    TitleBar,
    CloseBtn,
    SvBox,
    EyedropperBtn,
    HueTrack,
    AlphaTrack,
    FormatBtn,
    FormatMenuItem(PickerColorFormat),
    ColorInput,
    AlphaInput,
    ConfirmBtn,
    CancelBtn,
    PanelBody,
}

/// 调色板各子控件在全局物理坐标系下的完整布局。
#[derive(Debug, Clone)]
pub struct ColorPickerLayout {
    pub panel_rect: PhysicalRect,
    pub header_rect: PhysicalRect,
    pub icon_rect: PhysicalRect,
    pub title_rect: PhysicalRect,
    pub close_rect: PhysicalRect,
    pub sv_rect: PhysicalRect,
    pub eyedropper_rect: PhysicalRect,
    pub hue_track_rect: PhysicalRect,
    pub alpha_track_rect: PhysicalRect,
    pub format_btn_rect: PhysicalRect,
    pub format_menu_rect: Option<PhysicalRect>,
    pub format_menu_items: [(PickerColorFormat, PhysicalRect); 3],
    pub input_group_rect: PhysicalRect,
    pub color_input_rect: PhysicalRect,
    pub alpha_input_rect: PhysicalRect,
    pub input_divider_x: i32,
    pub bottom_divider_y: i32,
    pub confirm_rect: PhysicalRect,
    pub cancel_rect: PhysicalRect,
}

/// 调色板交互状态机。
#[derive(Debug, Clone)]
pub struct ColorPickerState {
    /// 打开时若点击的是 6 个快捷色块之一，则记录其索引，确认时同步更新该色块。
    pub target_swatch: Option<usize>,
    /// 打开前的原始颜色，点击「取消」/「×」/ Esc / 右键时恢复。
    pub original_color: Rgba,
    /// 色相 `[0.0, 360.0)`。
    pub hue: f32,
    /// 饱和度 `[0.0, 1.0]`。
    pub sat: f32,
    /// 明度 `[0.0, 1.0]`。
    pub val: f32,
    /// 不透明度 `0..=255`。
    pub alpha: u8,
    pub format: PickerColorFormat,
    pub format_menu_open: bool,
    pub focus: PickerFocus,
    pub color_text: String,
    pub alpha_text: String,
    /// 输入框处于全选态时，下一次字符输入直接替换全部文本。
    pub select_all_pending: bool,
    /// 是否正在使用屏幕吸管从冻结画面取色。
    pub eyedropper_active: bool,
    /// 面板左上角在全局物理坐标系中的位置（支持拖动标题栏移动）。
    pub origin: PhysicalPoint,
    /// 创建时的显示器 DPI 缩放因子。
    pub scale: f32,
    pub hovered: Option<PickerHit>,
}

impl ColorPickerState {
    /// 按初始颜色、目标色块与触发锚点创建调色板，并自动将其停靠在显示器边界内。
    pub fn open(
        initial: Rgba,
        target_swatch: Option<usize>,
        anchor_rect: PhysicalRect,
        monitor_bounds: PhysicalRect,
        scale: f32,
    ) -> Self {
        let scale = scale.clamp(1.0, 3.0);
        let (pw, ph) = panel_dimensions(scale);
        let gap = (8.0 * scale).round() as i32;
        let margin = (10.0 * scale).round() as i32;

        let desired_x = anchor_rect.x + anchor_rect.width as i32 / 2 - pw / 2;
        let x = desired_x.clamp(
            monitor_bounds.x + margin,
            (monitor_bounds.right() - pw - margin).max(monitor_bounds.x + margin),
        );
        // 优先放在样式条下方或上方不遮挡样式条的位置；空间不足时在显示器内居中夹紧。
        let y = if anchor_rect.bottom() + gap + ph + margin <= monitor_bounds.bottom() {
            anchor_rect.bottom() + gap
        } else if anchor_rect.y - gap - ph >= monitor_bounds.y + margin {
            anchor_rect.y - gap - ph
        } else {
            (monitor_bounds.y + (monitor_bounds.height as i32 - ph) / 2).clamp(
                monitor_bounds.y + margin,
                (monitor_bounds.bottom() - ph - margin).max(monitor_bounds.y + margin),
            )
        };

        let (hue, sat, val) = rgba_to_hsv(initial);
        let mut state = Self {
            target_swatch,
            original_color: initial,
            hue,
            sat,
            val,
            alpha: initial.a,
            format: PickerColorFormat::Hex,
            format_menu_open: false,
            focus: PickerFocus::None,
            color_text: String::new(),
            alpha_text: String::new(),
            select_all_pending: false,
            eyedropper_active: false,
            origin: PhysicalPoint::new(x, y),
            scale,
            hovered: None,
        };
        state.sync_text_from_hsva();
        state
    }

    pub fn current_rgba(&self) -> Rgba {
        hsv_to_rgba(self.hue, self.sat, self.val, self.alpha)
    }

    pub fn current_opaque_rgb(&self) -> Rgba {
        hsv_to_rgba(self.hue, self.sat, self.val, 255)
    }

    pub fn alpha_percent(&self) -> u32 {
        ((self.alpha as f32 / 255.0) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32
    }

    pub fn set_alpha_percent(&mut self, pct: u32) {
        let clamped = pct.min(100);
        self.alpha = ((clamped as f32 / 100.0) * 255.0).round().clamp(0.0, 255.0) as u8;
        self.sync_text_from_hsva();
    }

    /// 用吸管或外部 RGB 颜色更新当前选色（若原透明度为 0 则自动恢复 100%，避免取色不可见）。
    pub fn set_sampled_rgb(&mut self, c: Rgba) {
        let (h, s, v) = rgba_to_hsv(c);
        if s > 0.001 && v > 0.001 {
            self.hue = h;
        }
        self.sat = s;
        self.val = v;
        if self.alpha == 0 {
            self.alpha = 255;
        }
        self.eyedropper_active = false;
        self.focus = PickerFocus::None;
        self.select_all_pending = false;
        self.sync_text_from_hsva();
    }

    /// 根据鼠标坐标更新二维饱和度/明度方格。
    pub fn update_sv_from_point(&mut self, pt: PhysicalPoint) {
        let layout = self.layout();
        let r = layout.sv_rect;
        let w = (r.width as f32 - 1.0).max(1.0);
        let h = (r.height as f32 - 1.0).max(1.0);
        self.sat = ((pt.x - r.x) as f32 / w).clamp(0.0, 1.0);
        self.val = (1.0 - (pt.y - r.y) as f32 / h).clamp(0.0, 1.0);
        self.focus = PickerFocus::None;
        self.select_all_pending = false;
        self.sync_text_from_hsva();
    }

    /// 根据鼠标水平坐标更新色相滑块（`0..360°`）。
    pub fn update_hue_from_x(&mut self, x: i32) {
        let layout = self.layout();
        let r = layout.hue_track_rect;
        let frac = ((x - r.x) as f32 / (r.width as f32 - 1.0).max(1.0)).clamp(0.0, 1.0);
        self.hue = (frac * 360.0).min(359.99);
        self.focus = PickerFocus::None;
        self.select_all_pending = false;
        self.sync_text_from_hsva();
    }

    /// 根据鼠标水平坐标更新透明度滑块（`0..255`）。
    pub fn update_alpha_from_x(&mut self, x: i32) {
        let layout = self.layout();
        let r = layout.alpha_track_rect;
        let frac = ((x - r.x) as f32 / (r.width as f32 - 1.0).max(1.0)).clamp(0.0, 1.0);
        self.alpha = (frac * 255.0).round().clamp(0.0, 255.0) as u8;
        self.focus = PickerFocus::None;
        self.select_all_pending = false;
        self.sync_text_from_hsva();
    }
}

#[cfg(test)]
mod tests;
