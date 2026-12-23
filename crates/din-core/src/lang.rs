//! 界面语言：全程序共用一个当前语言，文字在使用处成对写出中文和英文。
//!
//! 两种文字写在同一行（[`tr!`](crate::tr)、[`trf!`](crate::trf)、[`Tr`]），新增界面文字时
//! 少写一种就编译不过，不需要另外维护词条表。切换语言只改一个原子量，下次重绘就生效。

use std::sync::atomic::{AtomicU8, Ordering};

/// 界面语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    Zh = 0,
    En = 1,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::Zh as u8);

/// 切换当前界面语言。
pub fn set_lang(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// 当前界面语言。
#[inline]
pub fn lang() -> Lang {
    if is_english() {
        Lang::En
    } else {
        Lang::Zh
    }
}

/// 当前是否为英文界面。
#[inline]
pub fn is_english() -> bool {
    CURRENT.load(Ordering::Relaxed) == Lang::En as u8
}

/// 一段中英文成对的文字，用于常量表；取用时再按当前语言选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tr(pub &'static str, pub &'static str);

impl Tr {
    /// 两种语言写法相同的文字（数值、单位等）。
    pub const fn same(text: &'static str) -> Self {
        Self(text, text)
    }

    /// 取当前语言的文字。
    #[inline]
    pub fn text(self) -> &'static str {
        if is_english() {
            self.1
        } else {
            self.0
        }
    }
}

/// 按当前界面语言取文字：`tr!("复制", "Copy")`。
///
/// 两种文字编译成一段、中间用 U+001F 隔开，用时再切：全程序上千处调用，
/// 每处只传一个字符串，比各带两个能省下几十 KB 体积。
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal $(,)?) => {
        $crate::pick(::core::concat!($zh, "\u{1f}", $en))
    };
}

/// [`tr!`](crate::tr) 的实现：从 `中文\u{1f}English` 里取当前语言那一半。
#[inline(never)]
pub fn pick(pair: &'static str) -> &'static str {
    let (zh, en) = pair.split_once('\u{1f}').unwrap_or((pair, pair));
    if is_english() {
        en
    } else {
        zh
    }
}

/// `format!` 的双语版本：`trf!("共 {} 条", "{} items", n)`。
#[macro_export]
macro_rules! trf {
    ($zh:literal, $en:literal $($args:tt)*) => {
        if $crate::is_english() {
            ::std::format!($en $($args)*)
        } else {
            ::std::format!($zh $($args)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_follows_the_current_language() {
        let n = 3;
        let label = Tr("保存", "Save");
        assert_eq!(lang(), Lang::Zh);
        assert_eq!(label.text(), "保存");
        assert_eq!(crate::tr!("复制", "Copy"), "复制");
        assert_eq!(crate::trf!("共 {} 条", "{} items", n), "共 3 条");

        set_lang(Lang::En);
        assert_eq!(lang(), Lang::En);
        assert_eq!(label.text(), "Save");
        assert_eq!(crate::tr!("复制", "Copy"), "Copy");
        assert_eq!(crate::trf!("共 {n} 条", "{n} items"), "3 items");
        set_lang(Lang::Zh);
    }
}
