//! 在线更新：GitHub 版本检测 + 应用内一键热更新（下载 → SHA-256 校验 → 原子替换 → 自动重启）。

mod http;
mod install;

use self::http::{https_get, is_redirect_status};
pub use self::install::{cleanup_stale_update_files, download_and_install};
use din_core::{tr, trf};
pub use din_ui_core::settings::{DownloadProgress, CURRENT_VERSION};
pub use din_ui_core::update::{
    cached_available_update, set_cached_available_update, sync_cached_from_check_result,
    UpdateCheckResult,
};
use din_ui_core::update::{
    extract_json_string, extract_tag_from_redirect_location, is_newer_version, is_safe_tag,
    location_points_to_releases_list, release_page_url, GITHUB_HOST, GITHUB_REPO,
};

/// 热更新后新进程的启动参数：等待旧进程释放单实例锁后再接管。
pub const AFTER_UPDATE_ARG: &str = "--after-update";
const GITHUB_API_HOST: &str = "api.github.com";
const MIN_EXE_SIZE: u64 = 64 * 1024;
const MAX_EXE_SIZE: u64 = 256 * 1024 * 1024;

enum ProbeOutcome {
    Found { tag: String, url: String },
    NoRelease,
    Unavailable(String),
}

// ---------------------------------------------------------------------------
// 版本检测
// ---------------------------------------------------------------------------

/// 检查 GitHub 上的最新版本。
pub fn check_latest_release() -> UpdateCheckResult {
    let current = CURRENT_VERSION.to_string();
    match probe_github_latest() {
        ProbeOutcome::Found { tag, url } if is_newer_version(CURRENT_VERSION, &tag) => {
            UpdateCheckResult::UpdateAvailable {
                current,
                latest: tag,
                url,
            }
        }
        ProbeOutcome::Found { .. } => UpdateCheckResult::UpToDate { current },
        ProbeOutcome::NoRelease => UpdateCheckResult::NoReleasePublished { current },
        ProbeOutcome::Unavailable(err) => UpdateCheckResult::Failed(err),
    }
}

fn probe_github_latest() -> ProbeOutcome {
    // 1. 网页 302 重定向（无匿名 60 次/小时 API 限流）
    let redirect_path = format!("/{GITHUB_REPO}/releases/latest");
    match https_get(GITHUB_HOST, 443, &redirect_path, None, false, 7_000) {
        Ok(resp) if is_redirect_status(resp.status) => {
            if let Some(loc) = resp.location.as_deref() {
                if let Some(tag) = extract_tag_from_redirect_location(loc) {
                    if is_safe_tag(&tag) {
                        let url = release_page_url(&tag);
                        return ProbeOutcome::Found { tag, url };
                    }
                }
                if location_points_to_releases_list(loc) {
                    return ProbeOutcome::NoRelease;
                }
            }
        }
        Ok(resp) if resp.status == 404 => return ProbeOutcome::NoRelease,
        Ok(_) | Err(_) => {}
    }

    // 2. REST API 兜底
    let api_path = format!("/repos/{GITHUB_REPO}/releases/latest");
    match https_get(
        GITHUB_API_HOST,
        443,
        &api_path,
        Some("Accept: application/vnd.github+json\r\n"),
        true,
        7_000,
    ) {
        Ok(resp) if resp.status == 200 => match extract_json_string(&resp.body, "tag_name") {
            Some(tag) if is_safe_tag(&tag) => {
                let url = release_page_url(&tag);
                ProbeOutcome::Found { tag, url }
            }
            _ => ProbeOutcome::Unavailable(
                tr!("GitHub 响应格式异常", "Unexpected response from GitHub").to_string(),
            ),
        },
        Ok(resp) if resp.status == 404 => ProbeOutcome::NoRelease,
        Ok(resp) if resp.status == 403 => ProbeOutcome::Unavailable(
            tr!(
                "GitHub API 匿名限流 (HTTP 403)",
                "GitHub API rate limit reached (HTTP 403)"
            )
            .to_string(),
        ),
        Ok(resp) => ProbeOutcome::Unavailable(trf!(
            "GitHub 返回 HTTP {}",
            "GitHub returned HTTP {}",
            resp.status
        )),
        Err(err) => ProbeOutcome::Unavailable(trf!(
            "GitHub 连接失败 ({err})",
            "Couldn't connect to GitHub ({err})"
        )),
    }
}

#[cfg(test)]
mod tests;
