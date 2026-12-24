//! 自动滚动的节奏。

use std::time::{Duration, Instant};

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
