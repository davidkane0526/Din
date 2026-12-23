//! 长截图的自动滚动节奏、预览定位与工具栏绘制。

use std::time::{Duration, Instant};

use din_core::{tr, PhysicalPoint, PhysicalRect, Tr};
use din_stitch::{ScrollStitcher, StitchDirection};

use crate::controls::{
    draw_toolbar_button_bg_themed, draw_toolbar_divider_themed, draw_toolbar_shell_themed,
    toolbar_icon_color_themed,
};
use crate::icons::{
    draw_autoscroll_icon, draw_chevron_icon, draw_horizontal_resize_icon, draw_image_edit_icon,
    draw_vertical_resize_icon,
};
use crate::render::draw_toolbar_icon;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, UiPalette, ACCENT, SUCCESS_GREEN};
use crate::widgets::fit_width;

pub const DIRECTION_OPTIONS: [StitchDirection; 2] =
    [StitchDirection::Vertical, StitchDirection::Horizontal];

pub const DIRECTION_MENU_ITEMS: [Tr; 2] = [
    Tr("纵向（向下）", "Vertical (down)"),
    Tr("横向（向右）", "Horizontal (right)"),
];

pub const DIRECTION_POPUP_WIDTH_BASE: f32 = 136.0;

pub const AUTO_SCROLL_TICK_MS: u64 = 16;

pub const SMOOTH_WHEEL_DELTA: i16 = 10;

pub const COARSE_FULL_DELTA: i16 = 120;

pub const COARSE_POST_DELAY: Duration = Duration::from_millis(550);

pub const SEND_INPUT_FALLBACK_DELAY: Duration = Duration::from_millis(1050);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollStepMode {
    SmoothPost,
    CoarsePost,
    SendInputFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollCommand {
    PostMessage(i16),
    SendInput(i16),
}

/// 独立 60Hz 三级自适应滚动步进状态机。
///
/// 仅在拼接引擎实际产生有效位移（`note_appended`）后才锁定档位，防止闪烁光标/时钟动画误锁微步档：
/// - 一档（0..550ms）：60Hz `PostMessageW` 微步滚动，全程不触碰光标，覆盖现代浏览器/VS Code/Electron；
/// - 二档（550..1050ms）：`PostMessageW` 标准 120 步长，兼容忽略小增量的传统 Win32 控件；
/// - 三档（>=1050ms 或消息投递失败）：自动升级至硬件级 `SendInput` 滚轮兜底，兼容 Win10 UWP、
///   资源管理器、微信/Qt、Firefox 或在滚轮处理中校验真实光标位置的窗口。
pub struct AutoScrollDriver {
    pub active: bool,
    pub started_at: Instant,
    pub locked_mode: Option<ScrollStepMode>,
    pub current_mode: ScrollStepMode,
    pub ticks: u32,
    pub post_failures: u32,
}

impl AutoScrollDriver {
    pub fn new(now: Instant) -> Self {
        Self {
            active: false,
            started_at: now,
            locked_mode: None,
            current_mode: ScrollStepMode::SmoothPost,
            ticks: 0,
            post_failures: 0,
        }
    }

    pub fn start(&mut self, now: Instant) {
        self.active = true;
        self.started_at = now;
        self.locked_mode = None;
        self.current_mode = ScrollStepMode::SmoothPost;
        self.ticks = 0;
        self.post_failures = 0;
    }

    pub fn note_appended(&mut self) {
        if self.active && self.locked_mode.is_none() {
            self.locked_mode = Some(self.current_mode);
        }
    }

    pub fn note_post_failed(&mut self) {
        if self.active && self.locked_mode.is_none() {
            self.post_failures = self.post_failures.saturating_add(1);
        }
    }

    pub fn next_wheel_step(&mut self, now: Instant) -> Option<ScrollCommand> {
        if !self.active {
            return None;
        }
        self.ticks = self.ticks.saturating_add(1);
        let mode = if let Some(locked) = self.locked_mode {
            locked
        } else if self.post_failures >= 3 {
            ScrollStepMode::SendInputFallback
        } else {
            let elapsed = now.saturating_duration_since(self.started_at);
            if elapsed < COARSE_POST_DELAY {
                ScrollStepMode::SmoothPost
            } else if elapsed < SEND_INPUT_FALLBACK_DELAY {
                ScrollStepMode::CoarsePost
            } else {
                ScrollStepMode::SendInputFallback
            }
        };
        self.current_mode = mode;

        match mode {
            ScrollStepMode::SmoothPost => Some(ScrollCommand::PostMessage(match self.ticks {
                1 => 6,
                2 => 8,
                _ => SMOOTH_WHEEL_DELTA,
            })),
            ScrollStepMode::CoarsePost => self
                .ticks
                .is_multiple_of(8)
                .then_some(ScrollCommand::PostMessage(COARSE_FULL_DELTA)),
            ScrollStepMode::SendInputFallback => self
                .ticks
                .is_multiple_of(10)
                .then_some(ScrollCommand::SendInput(COARSE_FULL_DELTA)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchBtn {
    Direction,
    AutoScroll,
    Annotate,
    Pin,
    Save,
    Cancel,
    Copy,
}

impl StitchBtn {
    pub fn tooltip_parts(
        self,
        direction: StitchDirection,
        auto_scrolling: bool,
    ) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Direction => (tr!("切换拼接方向", "Change stitching direction"), &[]),
            Self::AutoScroll => {
                if auto_scrolling {
                    (tr!("停止滚动", "Stop scrolling"), &[])
                } else {
                    match direction {
                        StitchDirection::Vertical => (tr!("自动向下滚动", "Auto-scroll down"), &[]),
                        StitchDirection::Horizontal => {
                            (tr!("自动向右滚动", "Auto-scroll right"), &[])
                        }
                    }
                }
            }
            Self::Annotate => (tr!("编辑图片", "Edit image"), &[]),
            Self::Pin => (tr!("贴图", "Pin"), &[]),
            Self::Save => (tr!("保存", "Save"), &[]),
            Self::Cancel => (tr!("取消", "Cancel"), &["Esc"]),
            Self::Copy => (tr!("复制", "Copy"), &[]),
        }
    }
}

#[derive(Clone, Copy)]
pub struct StitchBtnRect {
    pub kind: StitchBtn,
    pub rect: PhysicalRect,
}

pub struct StitchBarLayout {
    pub m: ToolbarTheme,
    pub width: i32,
    pub grip_rect: PhysicalRect,
    pub size_rect: PhysicalRect,
    pub arrow_cx: f32,
    pub divider_x: i32,
    pub dir_pill_rect: PhysicalRect,
    pub buttons: [StitchBtnRect; 6],
}

impl StitchBarLayout {
    pub fn compute(scale: f32) -> Self {
        let m = ToolbarTheme::for_scale(scale);
        let s = m.scale;
        let div_w = m.divider_w;
        let size_w = (114.0 * s).round() as i32;
        let arrow_w = (22.0 * s).round() as i32;
        let dir_w = fit_width(
            (76.0 * s).round() as i32,
            &DIRECTION_OPTIONS.map(StitchDirection::label),
            TextStyle::UiRegular,
            38.0,
            s,
        );
        let dir_h = (32.0 * s).round() as i32;
        let by = m.pad_y;

        let mut cx = m.pad_x;
        let grip_rect = PhysicalRect::new(cx, by, m.grip_w as u32, m.btn_size as u32);
        cx += m.grip_w + m.gap;

        let size_rect = PhysicalRect::new(cx, by, size_w as u32, m.btn_size as u32);
        cx += size_w;

        let arrow_cx = cx as f32 + arrow_w as f32 * 0.5;
        cx += arrow_w;

        let divider_x = cx + div_w / 2;
        cx += div_w;

        let dir_y = (m.bar_h - dir_h) / 2;
        let dir_pill_rect = PhysicalRect::new(cx, dir_y, dir_w as u32, dir_h as u32);
        cx += dir_w + (8.0 * s).round() as i32;

        let kinds = [
            StitchBtn::AutoScroll,
            StitchBtn::Annotate,
            StitchBtn::Pin,
            StitchBtn::Save,
            StitchBtn::Cancel,
            StitchBtn::Copy,
        ];
        let mut buttons = [StitchBtnRect {
            kind: StitchBtn::Copy,
            rect: PhysicalRect::default(),
        }; 6];
        for (i, kind) in kinds.into_iter().enumerate() {
            buttons[i] = StitchBtnRect {
                kind,
                rect: PhysicalRect::new(cx, by, m.btn_size as u32, m.btn_size as u32),
            };
            cx += m.btn_size + m.gap;
        }
        let width = cx - m.gap + m.pad_x;

        Self {
            m,
            width,
            grip_rect,
            size_rect,
            arrow_cx,
            divider_x,
            dir_pill_rect,
            buttons,
        }
    }

    pub fn hit_button(&self, pt: PhysicalPoint) -> Option<StitchBtnRect> {
        if self.dir_pill_rect.contains(pt) {
            return Some(StitchBtnRect {
                kind: StitchBtn::Direction,
                rect: self.dir_pill_rect,
            });
        }
        self.buttons.iter().copied().find(|b| b.rect.contains(pt))
    }
}

pub struct PreviewMetrics {
    pub direction: StitchDirection,
    pub x: i32,
    pub y: i32,
    pub bottom_anchor: i32,
    pub width: i32,
    pub height: i32,
    pub max_width: i32,
    pub max_height: i32,
}

impl PreviewMetrics {
    pub fn compute(
        rect: PhysicalRect,
        direction: StitchDirection,
        scale: f32,
        bar_rect: PhysicalRect,
        screen_w: i32,
        screen_h: i32,
    ) -> Self {
        let gap = (10.0 * scale).round() as i32;
        match direction {
            StitchDirection::Vertical => {
                let width = (rect.width as f32 * 0.22)
                    .round()
                    .clamp(150.0 * scale, 220.0 * scale) as i32;

                // 优先停靠在选区左侧底齐，左侧空间不足时自动切到右侧
                let x = if rect.x - gap - width >= 8 {
                    rect.x - gap - width
                } else if rect.right() + gap + width + 8 <= screen_w {
                    rect.right() + gap
                } else if rect.x > screen_w - rect.right() {
                    8
                } else {
                    (screen_w - width - 8).max(8)
                };

                let bottom_anchor = rect.bottom().min(screen_h - 8);
                let max_height = (rect.height as i32)
                    .min((bottom_anchor - 8).max(120))
                    .max(120);

                let init_h =
                    ((rect.height as u64 * width as u64) / rect.width.max(1) as u64) as i32;
                let height = init_h.clamp((64.0 * scale).round() as i32, max_height);
                let y = (bottom_anchor - height).max(8);

                Self {
                    direction,
                    x,
                    y,
                    bottom_anchor,
                    width,
                    height,
                    max_width: width,
                    max_height,
                }
            }
            StitchDirection::Horizontal => {
                let height = (rect.height as f32 * 0.22)
                    .round()
                    .clamp(100.0 * scale, 150.0 * scale) as i32;
                let bar_above = bar_rect.y < rect.y;

                // 避开悬浮工具栏：默认停靠在选区正上方，空间不足或工具栏在上方时自动避让至下方
                let y = if !bar_above {
                    if rect.y - gap - height >= 8 {
                        rect.y - gap - height
                    } else if bar_rect.bottom() + gap + height + 8 <= screen_h {
                        bar_rect.bottom() + gap
                    } else {
                        8
                    }
                } else if rect.bottom() + gap + height + 8 <= screen_h {
                    rect.bottom() + gap
                } else if bar_rect.y - gap - height >= 8 {
                    bar_rect.y - gap - height
                } else {
                    (screen_h - height - 8).max(8)
                };

                let x = rect.x.clamp(8, (screen_w - 120 - 8).max(8));
                let max_width = (rect.width as i32)
                    .min((screen_w - x - 8).max(120))
                    .max(120);
                let init_w =
                    ((rect.width as u64 * height as u64) / rect.height.max(1) as u64) as i32;
                let width = init_w.clamp((80.0 * scale).round() as i32, max_width);

                Self {
                    direction,
                    x,
                    y,
                    bottom_anchor: y + height,
                    width,
                    height,
                    max_width,
                    max_height: height,
                }
            }
        }
    }

    pub fn desired_rect(&self, total_w: u32, total_h: u32, scale: f32) -> (i32, i32, i32, i32) {
        match self.direction {
            StitchDirection::Vertical => {
                let scaled_h =
                    ((total_h as u64 * self.width as u64) / total_w.max(1) as u64) as i32;
                let height = scaled_h.clamp((64.0 * scale).round() as i32, self.max_height);
                let top_y = (self.bottom_anchor - height).max(8);
                (self.x, top_y, self.width, height)
            }
            StitchDirection::Horizontal => {
                let scaled_w =
                    ((total_w as u64 * self.height as u64) / total_h.max(1) as u64) as i32;
                let width = scaled_w.clamp((80.0 * scale).round() as i32, self.max_width);
                (self.x, self.y, width, self.height)
            }
        }
    }

    pub fn max_buffer_bytes(&self) -> usize {
        (self.max_width.max(1) as usize) * (self.max_height.max(1) as usize) * 4
    }
}

/// 画已拼接内容的缩略图，绿框标出当前采集区。`bgra` 须为预览窗口大小。
pub fn rasterize_preview(
    bgra: &mut [u8],
    preview: &PreviewMetrics,
    stitcher: &ScrollStitcher,
    scale: f32,
) {
    let w = preview.width;
    let h = preview.height;
    let border = (2.0 * scale).round().max(2.0) as i32;

    let total_w = stitcher.total_width().max(1) as usize;
    let total_h = stitcher.total_height().max(1) as usize;
    let frame_w = stitcher.frame_width().max(1) as usize;
    let frame_h = stitcher.frame_height().max(1) as usize;

    let (src_axis_start, src_axis_len) = match preview.direction {
        StitchDirection::Vertical => {
            let visible_src_h = ((h as u64 * total_w as u64) / w.max(1) as u64).max(1) as usize;
            if total_h <= visible_src_h {
                (0, total_h)
            } else {
                (total_h - visible_src_h, visible_src_h)
            }
        }
        StitchDirection::Horizontal => {
            let visible_src_w = ((w as u64 * total_h as u64) / h.max(1) as u64).max(1) as usize;
            if total_w <= visible_src_w {
                (0, total_w)
            } else {
                (total_w - visible_src_w, visible_src_w)
            }
        }
    };

    // 铺满纯画面缩略图（无标题栏、无白边）
    stitcher.render_preview_into(
        bgra,
        w as usize,
        0,
        0,
        w as usize,
        h as usize,
        src_axis_start,
        src_axis_len,
    );

    {
        let mut surface = Surface::new(w as usize, h as usize, bgra);
        // 外围蓝色边框（已拼接区域）
        surface.fill_rect(0, 0, w, border, ACCENT);
        surface.fill_rect(0, h - border, w, border, ACCENT);
        surface.fill_rect(0, 0, border, h, ACCENT);
        surface.fill_rect(w - border, 0, border, h, ACCENT);

        // 当前可视采集区绿色高亮框（纵向位于底部，横向位于右侧）
        match preview.direction {
            StitchDirection::Vertical => {
                let cur_h = ((frame_h as u64 * h as u64) / src_axis_len.max(1) as u64)
                    .clamp(border as u64 * 4, h as u64) as i32;
                let cur_y = (h - cur_h).max(0);
                surface.fill_rect(0, cur_y, w, border, SUCCESS_GREEN);
                surface.fill_rect(0, h - border, w, border, SUCCESS_GREEN);
                surface.fill_rect(0, cur_y, border, cur_h, SUCCESS_GREEN);
                surface.fill_rect(w - border, cur_y, border, cur_h, SUCCESS_GREEN);
            }
            StitchDirection::Horizontal => {
                let cur_w = ((frame_w as u64 * w as u64) / src_axis_len.max(1) as u64)
                    .clamp(border as u64 * 4, w as u64) as i32;
                let cur_x = (w - cur_w).max(0);
                surface.fill_rect(cur_x, 0, cur_w, border, SUCCESS_GREEN);
                surface.fill_rect(cur_x, h - border, cur_w, border, SUCCESS_GREEN);
                surface.fill_rect(cur_x, 0, border, h, SUCCESS_GREEN);
                surface.fill_rect(w - border, 0, border, h, SUCCESS_GREEN);
            }
        }
    }
}

/// 绘制工具栏所需的会话状态。
pub struct StitchBarView {
    pub direction: StitchDirection,
    pub total_size: (u32, u32),
    pub hovered: Option<StitchBtn>,
    pub popup_open: bool,
    /// 自动滚动中的动画相位，`None` 为未在滚动。
    pub scroll_phase: Option<f32>,
}

/// 画工具栏，返回待绘文字。
pub fn rasterize_bar(
    bgra: &mut [u8],
    layout: &StitchBarLayout,
    view: &StitchBarView,
    palette: &UiPalette,
) -> Vec<TextRun> {
    let m = layout.m;
    let w = layout.width;
    let h = m.bar_h;
    let s = m.scale;
    let horizontal = view.direction == StitchDirection::Horizontal;

    let mut texts = Vec::with_capacity(4);
    {
        let mut surface = Surface::new_premultiplied(w as usize, h as usize, bgra);
        draw_toolbar_shell_themed(&mut surface, w, h, layout.grip_rect, m, palette);

        let cy = h as f32 * 0.5;
        let size_text = format!("{} x {}", view.total_size.0, view.total_size.1);
        texts.push(TextRun {
            x: layout.size_rect.x,
            y: layout.size_rect.y,
            width: layout.size_rect.width as i32,
            height: layout.size_rect.height as i32,
            text: size_text,
            style: TextStyle::UiValue,
            align: TextAlign::Center,
            color: palette.text_muted,
        });

        let ax = layout.arrow_cx;
        if horizontal {
            draw_horizontal_resize_icon(&mut surface, ax, cy, s, palette.text_primary);
        } else {
            draw_vertical_resize_icon(&mut surface, ax, cy, s, palette.text_primary);
        }

        draw_toolbar_divider_themed(&mut surface, layout.divider_x, h, s, palette);

        let pill = layout.dir_pill_rect;
        let pill_r = pill.height as f32 * 0.5;
        let dir_active = view.popup_open;
        let dir_hovered = view.hovered == Some(StitchBtn::Direction);
        if dir_active {
            surface.fill_rounded_rect(pill, pill_r, palette.active_bg);
            surface.stroke_rounded_rect(pill, pill_r, 1.0, ACCENT);
        } else {
            surface.fill_rounded_rect(pill, pill_r, palette.hover);
            if dir_hovered {
                surface.stroke_rounded_rect(pill, pill_r, 1.0, palette.border);
            }
        }
        let dir_fg = toolbar_icon_color_themed(dir_active, false, palette);
        texts.push(TextRun {
            x: pill.x + (6.0 * s).round() as i32,
            y: pill.y,
            width: (pill.width as i32 - (22.0 * s).round() as i32).max(24),
            height: pill.height as i32,
            text: view.direction.label().into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: dir_fg,
        });
        draw_chevron_icon(
            &mut surface,
            pill.right() as f32 - 12.0 * s,
            cy,
            s,
            dir_active,
            dir_fg,
        );

        for btn in layout.buttons {
            let active = btn.kind == StitchBtn::AutoScroll && view.scroll_phase.is_some();
            let hovered = view.hovered == Some(btn.kind);
            draw_toolbar_button_bg_themed(
                &mut surface,
                btn.rect,
                active,
                hovered,
                false,
                m,
                palette,
            );
            let icon_color = toolbar_icon_color_themed(active, false, palette);
            let is = m.icon_scale;
            let bcx = btn.rect.x as f32 + btn.rect.width as f32 * 0.5;
            let bcy = btn.rect.y as f32 + btn.rect.height as f32 * 0.5;
            match btn.kind {
                StitchBtn::AutoScroll => {
                    draw_autoscroll_icon(
                        &mut surface,
                        bcx,
                        bcy,
                        is,
                        horizontal,
                        view.scroll_phase,
                        icon_color,
                    );
                }
                StitchBtn::Annotate => draw_image_edit_icon(&mut surface, bcx, bcy, is, icon_color),
                StitchBtn::Pin => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Pin, bcx, bcy, is, icon_color)
                }
                StitchBtn::Save => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Save, bcx, bcy, is, icon_color)
                }
                StitchBtn::Cancel => draw_toolbar_icon(
                    &mut surface,
                    ToolbarAction::Cancel,
                    bcx,
                    bcy,
                    is,
                    icon_color,
                ),
                StitchBtn::Copy => {
                    draw_toolbar_icon(&mut surface, ToolbarAction::Copy, bcx, bcy, is, icon_color)
                }
                StitchBtn::Direction => {}
            }
        }
    }

    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_metrics_supports_vertical_and_horizontal_growth() {
        let rect = PhysicalRect::new(400, 300, 600, 400);
        let bar = PhysicalRect::new(450, 710, 460, 50);

        let v = PreviewMetrics::compute(rect, StitchDirection::Vertical, 1.0, bar, 1920, 1080);
        assert!(v.x + v.width <= rect.x);
        let (_, y1, w1, h1) = v.desired_rect(600, 400, 1.0);
        let (_, y2, w2, h2) = v.desired_rect(600, 1200, 1.0);
        assert_eq!(w1, w2);
        assert!(h2 > h1);
        assert!(y2 < y1);

        let h = PreviewMetrics::compute(rect, StitchDirection::Horizontal, 1.0, bar, 1920, 1080);
        assert!(h.y + h.height <= rect.y);
        let (hx1, hy1, hw1, hh1) = h.desired_rect(600, 400, 1.0);
        let (hx2, hy2, hw2, hh2) = h.desired_rect(1800, 400, 1.0);
        assert_eq!(hx1, hx2);
        assert_eq!(hy1, hy2);
        assert_eq!(hh1, hh2);
        assert!(hw2 > hw1);
        assert!(hw2 <= h.max_width);
    }

    #[test]
    fn auto_scroll_driver_locks_smooth_mode_and_falls_back_to_send_input() {
        let t0 = Instant::now();
        let mut drv = AutoScrollDriver::new(t0);
        drv.start(t0);

        // 起步 2 帧柔和斜坡后立即进入 60Hz 均匀微步模式
        assert_eq!(drv.next_wheel_step(t0), Some(ScrollCommand::PostMessage(6)));
        assert_eq!(
            drv.next_wheel_step(t0 + Duration::from_millis(16)),
            Some(ScrollCommand::PostMessage(8))
        );
        assert_eq!(
            drv.next_wheel_step(t0 + Duration::from_millis(32)),
            Some(ScrollCommand::PostMessage(SMOOTH_WHEEL_DELTA))
        );

        // 拼接实际产生位移后永久锁定 SmoothPost，即使超过 1050ms 也不降档卡顿
        drv.note_appended();
        assert_eq!(
            drv.next_wheel_step(t0 + Duration::from_millis(2000)),
            Some(ScrollCommand::PostMessage(SMOOTH_WHEEL_DELTA))
        );

        // 忽略 PostMessage 的 Win10 窗口（如 UWP/微信/Firefox）依次升级至 CoarsePost 与 SendInput 兜底
        let mut legacy = AutoScrollDriver::new(t0);
        legacy.start(t0);
        let mut hit_coarse_post = false;
        let mut hit_send_input = false;
        for tick in 1..=100 {
            let now = t0 + Duration::from_millis(tick * AUTO_SCROLL_TICK_MS);
            match legacy.next_wheel_step(now) {
                Some(ScrollCommand::PostMessage(COARSE_FULL_DELTA)) => hit_coarse_post = true,
                Some(ScrollCommand::SendInput(COARSE_FULL_DELTA)) => {
                    hit_send_input = true;
                    legacy.note_appended();
                }
                _ => {}
            }
        }
        assert!(hit_coarse_post);
        assert!(hit_send_input);
        assert_eq!(legacy.locked_mode, Some(ScrollStepMode::SendInputFallback));

        // 若 PostMessage 连续投递失败（如 UIPI 或窗口过滤），立即切换至 SendInput 兜底
        let mut blocked = AutoScrollDriver::new(t0);
        blocked.start(t0);
        blocked.note_post_failed();
        blocked.note_post_failed();
        blocked.note_post_failed();
        let mut escalated = false;
        for tick in 1..=12 {
            if matches!(
                blocked.next_wheel_step(t0 + Duration::from_millis(tick * AUTO_SCROLL_TICK_MS)),
                Some(ScrollCommand::SendInput(COARSE_FULL_DELTA))
            ) {
                escalated = true;
                break;
            }
        }
        assert!(escalated);
    }
}
