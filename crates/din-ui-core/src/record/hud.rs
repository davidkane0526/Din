//! 录屏键鼠提示的状态：按键合并、单独修饰键识别与点击波纹。按键编号沿用 Windows 虚拟键码。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use din_core::{PhysicalPoint, PhysicalRect};

pub const RIPPLE_LIFETIME_MS: u64 = 480;

pub const KEY_LIFETIME_MS: u64 = 1500;

pub const KEY_REPEAT_MERGE_MS: u64 = 1100;

pub const MAX_VISIBLE_KEYS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone)]
pub struct ClickRipple {
    pub x: f32,
    pub y: f32,
    pub button: ClickButton,
    pub created: Instant,
}

#[derive(Debug, Clone)]
pub struct KeyBubble {
    pub base_label: String,
    pub count: u32,
    pub updated: Instant,
}

impl KeyBubble {
    pub fn display_text(&self) -> String {
        if self.count > 1 {
            format!("{} ×{}", self.base_label, self.count)
        } else {
            self.base_label.clone()
        }
    }
}

/// 供渲染器消费的一帧不可变 HUD 快照（脱锁渲染，零阻塞钩子与编码线程）。
#[derive(Debug, Clone, Default)]
pub struct HudSnapshot {
    pub ripples: Vec<ClickRipple>,
    pub keys: Vec<KeyBubble>,
}

impl HudSnapshot {
    pub fn is_empty(&self) -> bool {
        self.ripples.is_empty() && self.keys.is_empty()
    }
}

pub struct InputHudInner {
    pub rect: PhysicalRect,
    pub excluded_rects: [PhysicalRect; 2],
    pub held_keys: [bool; 256],
    pub pending_solo_modifier: Option<u16>,
    pub ripples: Vec<ClickRipple>,
    pub keys: VecDeque<KeyBubble>,
}

impl InputHudInner {
    pub fn new(rect: PhysicalRect) -> Self {
        Self {
            rect,
            excluded_rects: [PhysicalRect::default(); 2],
            held_keys: [false; 256],
            pending_solo_modifier: None,
            ripples: Vec::with_capacity(8),
            keys: VecDeque::with_capacity(MAX_VISIBLE_KEYS + 1),
        }
    }

    pub fn reset(&mut self) {
        self.held_keys = [false; 256];
        self.pending_solo_modifier = None;
        self.ripples.clear();
        self.keys.clear();
    }

    pub fn prune_expired(&mut self, now: Instant) {
        let ripple_ttl = Duration::from_millis(RIPPLE_LIFETIME_MS);
        let key_ttl = Duration::from_millis(KEY_LIFETIME_MS);
        self.ripples
            .retain(|r| now.saturating_duration_since(r.created) < ripple_ttl);
        while let Some(front) = self.keys.front() {
            if now.saturating_duration_since(front.updated) >= key_ttl {
                self.keys.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn push_key_label(&mut self, label: String, now: Instant) {
        self.prune_expired(now);
        if let Some(last) = self.keys.back_mut() {
            if last.base_label == label
                && now.saturating_duration_since(last.updated)
                    <= Duration::from_millis(KEY_REPEAT_MERGE_MS)
            {
                last.count = last.count.saturating_add(1);
                last.updated = now;
                return;
            }
        }
        if self.keys.len() >= MAX_VISIBLE_KEYS {
            self.keys.pop_front();
        }
        self.keys.push_back(KeyBubble {
            base_label: label,
            count: 1,
            updated: now,
        });
    }

    pub fn on_key_down(
        &mut self,
        vk: u16,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        now: Instant,
    ) {
        let idx = vk as usize;
        if idx >= self.held_keys.len() {
            return;
        }
        if self.held_keys[idx] {
            // 忽略按住不放产生的系统自动重复事件
            return;
        }
        self.held_keys[idx] = true;

        if is_modifier_vk(vk) {
            // 记录单独轻点修饰键；若期间按下其他主键则取消单修饰输出
            self.pending_solo_modifier = Some(vk);
            return;
        }

        self.pending_solo_modifier = None;
        if let Some(label) = format_key_combo(ctrl, alt, shift, win, vk) {
            self.push_key_label(label, now);
        }
    }

    pub fn on_key_up(&mut self, vk: u16, now: Instant) {
        let idx = vk as usize;
        if idx < self.held_keys.len() {
            self.held_keys[idx] = false;
        }
        if self.pending_solo_modifier == Some(vk) {
            self.pending_solo_modifier = None;
            if let Some(name) = modifier_name(vk) {
                self.push_key_label(name.to_string(), now);
            }
        }
    }

    pub fn on_mouse_click(&mut self, pt: PhysicalPoint, button: ClickButton, now: Instant) {
        if !self.rect.contains(pt) {
            return;
        }
        if self
            .excluded_rects
            .iter()
            .any(|ex| !ex.is_empty() && ex.contains(pt))
        {
            return;
        }
        self.prune_expired(now);
        self.ripples.push(ClickRipple {
            x: (pt.x - self.rect.x) as f32,
            y: (pt.y - self.rect.y) as f32,
            button,
            created: now,
        });
    }
}

#[inline]
pub const fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[inline]
pub const fn modifier_name(vk: u16) -> Option<&'static str> {
    match vk {
        0x10 | 0xA0 | 0xA1 => Some("Shift"),
        0x11 | 0xA2 | 0xA3 => Some("Ctrl"),
        0x12 | 0xA4 | 0xA5 => Some("Alt"),
        0x5B | 0x5C => Some("Win"),
        _ => None,
    }
}

/// 将虚拟键码与修饰键组合格式化为易读按键标签（覆盖字母、数字、F1–F24、小键盘、标点与导航键）。
pub fn format_key_combo(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u16) -> Option<String> {
    let key = format_primary_vk(vk)?;
    let mut parts = Vec::with_capacity(5);
    if win {
        parts.push("Win");
    }
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(&key);
    Some(parts.join(" + "))
}

pub fn format_primary_vk(vk: u16) -> Option<String> {
    let fixed: Option<&'static str> = match vk {
        0x08 => Some("Backspace"),
        0x09 => Some("Tab"),
        0x0D => Some("Enter"),
        0x13 => Some("Pause"),
        0x14 => Some("Caps"),
        0x1B => Some("Esc"),
        0x20 => Some("Space"),
        0x21 => Some("PgUp"),
        0x22 => Some("PgDn"),
        0x23 => Some("End"),
        0x24 => Some("Home"),
        0x25 => Some("←"),
        0x26 => Some("↑"),
        0x27 => Some("→"),
        0x28 => Some("↓"),
        0x2C => Some("PrtSc"),
        0x2D => Some("Ins"),
        0x2E => Some("Del"),
        0x6A => Some("Num*"),
        0x6B => Some("Num+"),
        0x6D => Some("Num-"),
        0x6E => Some("Num."),
        0x6F => Some("Num/"),
        0x90 => Some("NumLock"),
        0x91 => Some("ScrLock"),
        0xBA => Some(";"),
        0xBB => Some("="),
        0xBC => Some(","),
        0xBD => Some("-"),
        0xBE => Some("."),
        0xBF => Some("/"),
        0xC0 => Some("`"),
        0xDB => Some("["),
        0xDC => Some("\\"),
        0xDD => Some("]"),
        0xDE => Some("'"),
        _ => None,
    };
    if let Some(s) = fixed {
        return Some(s.to_string());
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x70 + 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VK_LCONTROL: u16 = 0xA2;
    const VK_LWIN: u16 = 0x5B;

    #[test]
    fn formats_combos_oem_punctuation_and_numpad() {
        assert_eq!(
            format_key_combo(true, false, true, false, b'S' as u16).as_deref(),
            Some("Ctrl + Shift + S")
        );
        assert_eq!(
            format_key_combo(false, false, false, true, b'D' as u16).as_deref(),
            Some("Win + D")
        );
        assert_eq!(
            format_key_combo(false, false, false, false, 0xBF).as_deref(),
            Some("/")
        );
        assert_eq!(
            format_key_combo(false, false, false, false, 0x65).as_deref(),
            Some("Num5")
        );
    }

    #[test]
    fn collapses_repeated_taps_and_supports_solo_modifier() {
        let mut st = InputHudInner::new(PhysicalRect::new(0, 0, 800, 600));
        let t0 = Instant::now();

        // 连续两次敲击 Ctrl + C 合并为 ×2
        st.on_key_down(b'C' as u16, true, false, false, false, t0);
        st.on_key_up(b'C' as u16, t0 + Duration::from_millis(40));
        st.on_key_down(
            b'C' as u16,
            true,
            false,
            false,
            false,
            t0 + Duration::from_millis(120),
        );
        st.on_key_up(b'C' as u16, t0 + Duration::from_millis(160));
        assert_eq!(st.keys.len(), 1);
        assert_eq!(st.keys[0].display_text(), "Ctrl + C ×2");

        // 单独轻点 Win 键松开后输出 Win
        st.on_key_down(
            VK_LWIN,
            false,
            false,
            false,
            true,
            t0 + Duration::from_millis(200),
        );
        st.on_key_up(VK_LWIN, t0 + Duration::from_millis(250));
        assert_eq!(st.keys.len(), 2);
        assert_eq!(st.keys[1].display_text(), "Win");

        // 组合键期间按下修饰键不额外输出单修饰气泡
        st.on_key_down(
            VK_LCONTROL,
            true,
            false,
            false,
            false,
            t0 + Duration::from_millis(300),
        );
        st.on_key_down(
            b'V' as u16,
            true,
            false,
            false,
            false,
            t0 + Duration::from_millis(320),
        );
        st.on_key_up(b'V' as u16, t0 + Duration::from_millis(350));
        st.on_key_up(VK_LCONTROL, t0 + Duration::from_millis(380));
        assert_eq!(st.keys.len(), 3);
        assert_eq!(st.keys[2].display_text(), "Ctrl + V");
    }

    #[test]
    fn filters_mouse_clicks_outside_rect_or_inside_excluded_toolbar() {
        let mut st = InputHudInner::new(PhysicalRect::new(100, 100, 400, 300));
        st.excluded_rects[0] = PhysicalRect::new(120, 120, 200, 40);
        let now = Instant::now();

        st.on_mouse_click(PhysicalPoint::new(50, 50), ClickButton::Left, now);
        st.on_mouse_click(PhysicalPoint::new(150, 135), ClickButton::Left, now);
        assert!(st.ripples.is_empty());

        st.on_mouse_click(PhysicalPoint::new(260, 240), ClickButton::Right, now);
        assert_eq!(st.ripples.len(), 1);
        assert_eq!(st.ripples[0].button, ClickButton::Right);
        assert_eq!(st.ripples[0].x, 160.0);
        assert_eq!(st.ripples[0].y, 140.0);
    }
}
