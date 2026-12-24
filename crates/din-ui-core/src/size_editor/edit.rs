//! 文字光标、选择与增删。

use super::{SizeEditorState, SizeField};

pub fn is_valid_field_text(field: SizeField, s: &str) -> bool {
    let max_len = if s.starts_with('-') { 6 } else { 5 };
    if s.len() > max_len {
        return false;
    }
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        if first == '-' {
            if !field.allows_negative() {
                return false;
            }
        } else if !first.is_ascii_digit() {
            return false;
        }
    }
    chars.all(|c| c.is_ascii_digit())
}

pub fn parse_two_ints(s: &str, seps: &[char]) -> Option<(i32, i32)> {
    let idx = s.find(|c| seps.contains(&c))?;
    let sep_len = s[idx..].chars().next()?.len_utf8();
    let left = s[..idx].trim();
    let right = s[idx + sep_len..].trim();
    let a = left.parse::<i32>().ok()?;
    let b = right.parse::<i32>().ok()?;
    Some((a, b))
}

impl SizeEditorState {
    /// 响应数字或负号键入（X/Y 允许前导负号以兼容副屏负坐标），存在选中区间时直接替换。
    pub fn push_char(&mut self, ch: char) -> bool {
        let field = self.focus;
        let is_digit = ch.is_ascii_digit();
        let is_minus = ch == '-' && field.allows_negative();
        if !is_digit && !is_minus {
            return false;
        }
        let (start, end) = self.selection_range();
        let cur = self.field_text(field);
        let mut candidate = String::with_capacity(cur.len() + 1);
        candidate.push_str(&cur[..start]);
        candidate.push(ch);
        candidate.push_str(&cur[end..]);

        if !is_valid_field_text(field, &candidate) {
            return false;
        }
        *self.field_text_mut(field) = candidate;
        self.caret = start + 1;
        self.sel_anchor = self.caret;
        true
    }

    pub fn backspace(&mut self) -> bool {
        let field = self.focus;
        let (start, end) = self.selection_range();
        if start < end {
            self.field_text_mut(field).replace_range(start..end, "");
            self.caret = start;
            self.sel_anchor = start;
            return true;
        }
        if start == 0 {
            return false;
        }
        let prev = start - 1;
        self.field_text_mut(field).replace_range(prev..start, "");
        self.caret = prev;
        self.sel_anchor = prev;
        true
    }

    pub fn delete(&mut self) -> bool {
        let field = self.focus;
        let (start, end) = self.selection_range();
        if start < end {
            self.field_text_mut(field).replace_range(start..end, "");
            self.caret = start;
            self.sel_anchor = start;
            return true;
        }
        let len = self.field_text(field).len();
        if start >= len {
            return false;
        }
        self.field_text_mut(field)
            .replace_range(start..start + 1, "");
        true
    }

    pub fn move_caret_left(&mut self, extend: bool) -> bool {
        let (start, end) = self.selection_range();
        let old = (self.sel_anchor, self.caret);
        if !extend && start < end {
            self.caret = start;
            self.sel_anchor = start;
        } else {
            self.caret = self.caret.saturating_sub(1);
            if !extend {
                self.sel_anchor = self.caret;
            }
        }
        (self.sel_anchor, self.caret) != old
    }

    pub fn move_caret_right(&mut self, extend: bool) -> bool {
        let len = self.focused_text().len();
        let (start, end) = self.selection_range();
        let old = (self.sel_anchor, self.caret);
        if !extend && start < end {
            self.caret = end;
            self.sel_anchor = end;
        } else {
            self.caret = (self.caret + 1).min(len);
            if !extend {
                self.sel_anchor = self.caret;
            }
        }
        (self.sel_anchor, self.caret) != old
    }

    pub fn move_caret_home(&mut self, extend: bool) -> bool {
        let old = (self.sel_anchor, self.caret);
        self.caret = 0;
        if !extend {
            self.sel_anchor = 0;
        }
        (self.sel_anchor, self.caret) != old
    }

    pub fn move_caret_end(&mut self, extend: bool) -> bool {
        let len = self.focused_text().len();
        let old = (self.sel_anchor, self.caret);
        self.caret = len;
        if !extend {
            self.sel_anchor = len;
        }
        (self.sel_anchor, self.caret) != old
    }

    /// 返回用于 `Ctrl+C` 复制的文本（有选中区则复制选中片段，否则复制当前框全文）。
    pub fn copy_text(&self) -> String {
        let (start, end) = self.selection_range();
        if start < end {
            self.focused_text()[start..end].to_owned()
        } else {
            self.focused_text().to_owned()
        }
    }

    /// 粘贴文本：智能识别 `1920x1080` / `800×600` / `100, 200` 双值格式，否则按当前框规则替换选中区。
    pub fn paste_text(&mut self, raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        // 智能识别 `宽x高` / `宽×高` / `宽*高`
        if let Some((a, b)) = parse_two_ints(trimmed, &['x', 'X', '×', '*']) {
            if a > 0 && b > 0 {
                self.w_text = a.min(99_999).to_string();
                self.h_text = b.min(99_999).to_string();
                self.select_all();
                return true;
            }
        }
        // 智能识别 `a, b`（按当前聚焦组填入 W/H 或 X/Y）
        if let Some((a, b)) = parse_two_ints(trimmed, &[',', '，']) {
            match self.focus {
                SizeField::Width | SizeField::Height => {
                    if a > 0 && b > 0 {
                        self.w_text = a.min(99_999).to_string();
                        self.h_text = b.min(99_999).to_string();
                        self.select_all();
                        return true;
                    }
                }
                SizeField::X | SizeField::Y => {
                    self.x_text = a.clamp(-99_999, 99_999).to_string();
                    self.y_text = b.clamp(-99_999, 99_999).to_string();
                    self.select_all();
                    return true;
                }
            }
        }

        let field = self.focus;
        let (start, end) = self.selection_range();
        let mut filtered = String::new();
        for (i, ch) in trimmed.chars().enumerate() {
            if ch.is_ascii_digit() {
                filtered.push(ch);
            } else if ch == '-' && i == 0 && start == 0 && field.allows_negative() {
                filtered.push('-');
            }
        }
        if filtered.is_empty() {
            return false;
        }

        let cur = self.field_text(field);
        let prefix = &cur[..start];
        let suffix = &cur[end..];
        let max_len = if prefix.starts_with('-') || (prefix.is_empty() && filtered.starts_with('-'))
        {
            6usize
        } else {
            5usize
        };
        let room = max_len.saturating_sub(prefix.len() + suffix.len());
        if room == 0 {
            return false;
        }
        let insert: String = filtered.chars().take(room).collect();
        let mut candidate = String::with_capacity(prefix.len() + insert.len() + suffix.len());
        candidate.push_str(prefix);
        candidate.push_str(&insert);
        candidate.push_str(suffix);
        if !is_valid_field_text(field, &candidate) {
            return false;
        }
        *self.field_text_mut(field) = candidate;
        self.caret = start + insert.len();
        self.sel_anchor = self.caret;
        true
    }

    /// 使用上下方向键或滚轮对当前聚焦数值框做 ±delta 微调，并保持全选便于直接覆盖键入。
    pub fn step_focused(&mut self, delta: i32) -> bool {
        let field = self.focus;
        let cur = self
            .field_text(field)
            .trim()
            .parse::<i32>()
            .unwrap_or_else(|_| field.original_value(self.original_selection));
        let next = if field.allows_negative() {
            cur.saturating_add(delta).clamp(-99_999, 99_999)
        } else {
            cur.saturating_add(delta).clamp(2, 99_999)
        };
        let next_str = next.to_string();
        let next_len = next_str.len();
        *self.field_text_mut(field) = next_str;
        self.sel_anchor = 0;
        self.caret = next_len;
        true
    }
}
