//! 按版本把 OCR 组件与运行库配成同一代。

use crate::mmmojo_ocr::find_v4_host_exe;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// 按自然数字顺序比较两个路径字符串，确保 `[3.9.12.51] > [3.9.2.23]`、`70100 > 7079`。
pub(crate) fn natural_path_cmp(a: &Path, b: &Path) -> Ordering {
    natural_str_cmp(&a.to_string_lossy(), &b.to_string_lossy())
}

pub fn natural_str_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i0 = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let j0 = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let da = &ab[i0..i];
            let db = &bb[j0..j];
            let ta = trim_leading_zeros(da);
            let tb = trim_leading_zeros(db);
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != Ordering::Equal {
                return ord;
            }
            let raw_ord = da.len().cmp(&db.len());
            if raw_ord != Ordering::Equal {
                return raw_ord;
            }
        } else {
            let ord = ab[i].to_ascii_lowercase().cmp(&bb[j].to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

pub fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_non_zero = digits
        .iter()
        .position(|&c| c != b'0')
        .unwrap_or(digits.len());
    &digits[first_non_zero..]
}

pub fn is_v4_ocr_component(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
}

pub fn is_v3_ocr_component(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

pub fn is_v4_runtime_dir(dir: &Path) -> bool {
    if find_v4_host_exe(dir).is_some() {
        return true;
    }
    let lower = dir.to_string_lossy().to_ascii_lowercase();
    lower.contains("\\weixin\\") || lower.ends_with("\\weixin")
}

/// 优先返回同代且版本最新的有效配对（v4 `wxocr.dll` 配 4.x `Weixin` 目录，v3 `WeChatOCR.exe` 配 3.x `WeChat` 目录），
/// 彻底避免跨代错配引发子进程立即断开。
pub fn pick_best_ocr_pair(
    ocr_candidates: &[PathBuf],
    runtime_candidates: &[PathBuf],
) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut v4_ocrs: Vec<&PathBuf> = ocr_candidates
        .iter()
        .filter(|p| is_v4_ocr_component(p))
        .collect();
    v4_ocrs.sort_by(|a, b| natural_path_cmp(a, b));

    let mut v3_ocrs: Vec<&PathBuf> = ocr_candidates
        .iter()
        .filter(|p| is_v3_ocr_component(p))
        .collect();
    v3_ocrs.sort_by(|a, b| natural_path_cmp(a, b));

    let mut v4_dirs: Vec<&PathBuf> = runtime_candidates
        .iter()
        .filter(|d| is_v4_runtime_dir(d))
        .collect();
    v4_dirs.sort_by(|a, b| natural_path_cmp(a, b));

    let mut v3_dirs: Vec<&PathBuf> = runtime_candidates
        .iter()
        .filter(|d| !is_v4_runtime_dir(d))
        .collect();
    v3_dirs.sort_by(|a, b| natural_path_cmp(a, b));

    // 1. 优先完整配对的微信 4.x（Weixin.exe + wxocr.dll）
    if let (Some(ocr), Some(dir)) = (v4_ocrs.last(), v4_dirs.last()) {
        return (Some((*ocr).clone()), Some((*dir).clone()));
    }
    // 2. 其次完整配对的微信 3.x（WeChatOCR.exe + [3.9.x.x]）
    if let (Some(ocr), Some(dir)) = (v3_ocrs.last(), v3_dirs.last()) {
        return (Some((*ocr).clone()), Some((*dir).clone()));
    }
    // 3. 若某一代运行库缺失但存在其它含 mmmojo 的目录，v3 组件也可尝试复用最新运行库目录
    if let Some(ocr) = v3_ocrs.last() {
        let mut all_dirs: Vec<&PathBuf> = runtime_candidates.iter().collect();
        all_dirs.sort_by(|a, b| natural_path_cmp(a, b));
        return (Some((*ocr).clone()), all_dirs.last().map(|d| (*d).clone()));
    }

    let mut all_ocrs: Vec<&PathBuf> = ocr_candidates.iter().collect();
    all_ocrs.sort_by(|a, b| natural_path_cmp(a, b));
    let mut all_dirs: Vec<&PathBuf> = runtime_candidates.iter().collect();
    all_dirs.sort_by(|a, b| natural_path_cmp(a, b));
    (
        all_ocrs.last().map(|p| (*p).clone()),
        all_dirs.last().map(|p| (*p).clone()),
    )
}
