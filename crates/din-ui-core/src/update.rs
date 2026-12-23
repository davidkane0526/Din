//! 更新检查：版本比较、发布页地址与响应解析，以及已发现的新版本。网络请求与替换程序由宿主完成。

use std::sync::Mutex;

pub const GITHUB_HOST: &str = "github.com";

pub const GITHUB_REPO: &str = "davidkane0526/Din";

pub const ASSET_NAME: &str = "din.exe";

pub const CHECKSUM_ASSET_NAME: &str = "din.exe.sha256";

static CACHED_UPDATE: Mutex<Option<AvailableUpdate>> = Mutex::new(None);

/// 已检测到但尚未安装的线上新版本信息（供托盘入口、桌面提示和设置“关于”红点共享）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub latest: String,
    pub url: String,
}

pub fn cached_available_update() -> Option<AvailableUpdate> {
    CACHED_UPDATE.lock().ok().and_then(|g| g.clone())
}

pub fn set_cached_available_update(update: Option<AvailableUpdate>) {
    if let Ok(mut guard) = CACHED_UPDATE.lock() {
        *guard = update;
    }
}

/// 根据一次更新检查结果同步全局新版本缓存；网络失败时保留已有缓存，避免误消红点。
pub fn sync_cached_from_check_result(res: &UpdateCheckResult) {
    match res {
        UpdateCheckResult::UpdateAvailable { latest, url, .. } => {
            set_cached_available_update(Some(AvailableUpdate {
                latest: latest.clone(),
                url: url.clone(),
            }))
        }
        UpdateCheckResult::UpToDate { .. } | UpdateCheckResult::NoReleasePublished { .. } => {
            set_cached_available_update(None);
        }
        UpdateCheckResult::Failed(_) => {}
    }
}

pub fn release_page_url(tag: &str) -> String {
    format!("https://{GITHUB_HOST}/{GITHUB_REPO}/releases/tag/{tag}")
}

pub fn asset_url(tag: &str, name: &str) -> String {
    format!("https://{GITHUB_HOST}/{GITHUB_REPO}/releases/download/{tag}/{name}")
}

#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    UpToDate {
        current: String,
    },
    UpdateAvailable {
        current: String,
        latest: String,
        url: String,
    },
    NoReleasePublished {
        current: String,
    },
    Failed(String),
}

/// 解析形如 `v0.2.1` 或 `0.2.1-beta` 的语义化版本号。
pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let cleaned = tag.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// 从重定向 `Location` 头中提取 `/releases/tag/<tag>` 对应的版本标签。
pub fn extract_tag_from_redirect_location(location: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = location.find(marker)?;
    let rest = &location[idx + marker.len()..];
    let raw = rest.split(['?', '#', '/']).next()?.trim();
    if raw.is_empty() {
        return None;
    }
    Some(percent_decode_basic(raw))
}

fn percent_decode_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn location_points_to_releases_list(location: &str) -> bool {
    let clean = location
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    clean.ends_with("/releases")
}

/// 版本标签只允许安全字符，防止被拼接进 URL / 路径时注入。
pub fn is_safe_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

/// 从 JSON 对象顶层提取指定字符串字段（零外部依赖，忽略嵌套对象中的同名键）。
pub fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                brace_depth += 1;
                i += 1;
            }
            b'}' => {
                brace_depth = brace_depth.saturating_sub(1);
                i += 1;
            }
            b'[' => {
                bracket_depth += 1;
                i += 1;
            }
            b']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                let (parsed, next_idx) = parse_json_string_at(json, i)?;
                i = next_idx;

                if brace_depth == 1 && bracket_depth == 0 {
                    let mut j = i;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b':' {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if parsed == key {
                            if j < bytes.len() && bytes[j] == b'"' {
                                let (val, _) = parse_json_string_at(json, j)?;
                                return Some(val);
                            }
                            return None;
                        }
                        i = j;
                    }
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

fn parse_json_string_at(json: &str, start_quote: usize) -> Option<(String, usize)> {
    let rest = json.get(start_quote + 1..)?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((rel_idx, ch)) = chars.next() {
        match ch {
            '"' => return Some((out, start_quote + 1 + rel_idx + 1)),
            '\\' => {
                let (_, esc) = chars.next()?;
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

/// 解析 `https://host[:port]/path` 形式的 URL。
pub fn parse_https_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok()?),
        None => (authority, 443),
    };
    Some((host.to_string(), port, path.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DownloadProgress;

    #[test]
    fn semver_comparison_handles_prefixes_and_prerelease() {
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("0.2.0-rc1"), Some((0, 2, 0)));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }

    #[test]
    fn extracts_top_level_json_fields_ignoring_nested_objects() {
        let json = r#"{
            "author": {"html_url": "https://github.com/someone", "tag_name": "wrong"},
            "tag_name": "v0.2.1",
            "html_url": "https:\/\/github.com\/davidkane0526\/Din\/releases\/tag\/v0.2.1",
            "assets": [{"name": "din.exe", "html_url": "https://wrong.example"}]
        }"#;
        assert_eq!(
            extract_json_string(json, "tag_name").as_deref(),
            Some("v0.2.1")
        );
        assert_eq!(
            extract_json_string(json, "html_url").as_deref(),
            Some("https://github.com/davidkane0526/Din/releases/tag/v0.2.1")
        );
    }

    #[test]
    fn extracts_tag_from_github_redirects() {
        assert_eq!(
            extract_tag_from_redirect_location(
                "https://github.com/davidkane0526/Din/releases/tag/v0.2.1"
            )
            .as_deref(),
            Some("v0.2.1")
        );
        assert_eq!(
            extract_tag_from_redirect_location("/davidkane0526/Din/releases/tag/v0.3.0?ref=main")
                .as_deref(),
            Some("v0.3.0")
        );
        assert_eq!(
            extract_tag_from_redirect_location(
                "https://github.com/davidkane0526/Din/releases/tag/v0.2.1%2Bbuild1"
            )
            .as_deref(),
            Some("v0.2.1+build1")
        );
        assert_eq!(
            extract_tag_from_redirect_location("https://github.com/davidkane0526/Din/releases"),
            None
        );
        assert!(location_points_to_releases_list(
            "https://github.com/davidkane0526/Din/releases/"
        ));
    }

    #[test]
    fn rejects_unsafe_tags() {
        assert!(is_safe_tag("v0.2.1"));
        assert!(is_safe_tag("v1.0.0-rc.1+build_5"));
        assert!(!is_safe_tag(""));
        assert!(!is_safe_tag("../../evil"));
        assert!(!is_safe_tag("v1 0"));
        assert!(!is_safe_tag("v1?x=1"));
    }

    #[test]
    fn builds_asset_urls_and_parses_them() {
        assert_eq!(
            asset_url("v0.3.0", ASSET_NAME),
            "https://github.com/davidkane0526/Din/releases/download/v0.3.0/din.exe"
        );
        assert_eq!(
            asset_url("v0.3.0", CHECKSUM_ASSET_NAME),
            "https://github.com/davidkane0526/Din/releases/download/v0.3.0/din.exe.sha256"
        );
        assert_eq!(
            parse_https_url("https://github.com/a/b/releases/download/v1/din.exe"),
            Some((
                "github.com".to_string(),
                443,
                "/a/b/releases/download/v1/din.exe".to_string()
            ))
        );
        assert_eq!(
            parse_https_url("https://example.com:8443"),
            Some(("example.com".to_string(), 8443, "/".to_string()))
        );
        assert_eq!(parse_https_url("http://example.com/x"), None);
    }

    #[test]
    fn download_fraction_is_bounded_and_unknown_without_total() {
        let p = |received, total| DownloadProgress { received, total }.fraction();
        assert_eq!(p(50, Some(200)), Some(0.25));
        assert_eq!(p(300, Some(200)), Some(1.0));
        assert_eq!(p(0, Some(0)), Some(0.0));
        assert_eq!(p(50, None), None);
    }

    #[test]
    fn cached_update_sync_preserves_on_failure_and_clears_on_up_to_date() {
        set_cached_available_update(None);
        sync_cached_from_check_result(&UpdateCheckResult::UpdateAvailable {
            current: "0.3.0".into(),
            latest: "v0.4.0".into(),
            url: "https://github.com/davidkane0526/Din/releases/tag/v0.4.0".into(),
        });
        assert_eq!(
            cached_available_update().map(|u| u.latest),
            Some("v0.4.0".to_string())
        );

        // 临时网络失败不应抹除已发现的新版本提示
        sync_cached_from_check_result(&UpdateCheckResult::Failed("timeout".into()));
        assert_eq!(
            cached_available_update().map(|u| u.latest),
            Some("v0.4.0".to_string())
        );

        sync_cached_from_check_result(&UpdateCheckResult::UpToDate {
            current: "0.4.0".into(),
        });
        assert_eq!(cached_available_update(), None);
    }
}
