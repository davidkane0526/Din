use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// Windows 的显示语言是否为中文（简繁都算）。
pub fn system_ui_is_chinese() -> bool {
    is_chinese(unsafe { GetUserDefaultUILanguage() })
}

/// LANGID 的低 10 位是主语言，0x04 为中文。
fn is_chinese(langid: u16) -> bool {
    langid & 0x3FF == 0x04
}

#[cfg(test)]
mod tests {
    use super::is_chinese;

    #[test]
    fn primary_language_decides_chinese() {
        // 简体（中国、新加坡）、繁体（台湾、香港）。
        for id in [0x0804, 0x1004, 0x0404, 0x0C04] {
            assert!(is_chinese(id));
        }
        // 美式英语、日语、韩语。
        for id in [0x0409, 0x0411, 0x0412] {
            assert!(!is_chinese(id));
        }
    }
}
