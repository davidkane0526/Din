use super::pairing::{natural_path_cmp, pick_best_ocr_pair};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
#[test]
fn natural_path_cmp_orders_wechat_versions_numerically() {
    let v_392 = Path::new(r"C:\Program Files (x86)\Tencent\WeChat\[3.9.2.23]");
    let v_3912 = Path::new(r"C:\Program Files (x86)\Tencent\WeChat\[3.9.12.51]");
    assert_eq!(natural_path_cmp(v_392, v_3912), Ordering::Less);

    let p_7079 = Path::new(r"C:\Users\a\WeChatOCR\7079\extracted\WeChatOCR.exe");
    let p_70100 = Path::new(r"C:\Users\a\WeChatOCR\70100\extracted\WeChatOCR.exe");
    assert_eq!(natural_path_cmp(p_7079, p_70100), Ordering::Less);
}

#[test]
fn pick_best_ocr_pair_avoids_cross_generation_v3_v4_mismatch() {
    // 同时残留 4.x wxocr.dll 与 3.9.2.23 运行库时，应配对同代 3.x WeChatOCR.exe 与 [3.9.12.51]/[3.9.2.23]，
    // 绝不把 wxocr.dll 错配给 3.x WeChat 目录。
    let ocrs = vec![
        PathBuf::from(
            r"C:\Users\u\AppData\Roaming\Tencent\WeChat\XPlugin\Plugins\WeChatOCR\7057\extracted\WeChatOCR.exe",
        ),
        PathBuf::from(
            r"C:\Users\u\AppData\Roaming\Tencent\xwechat\xplugin\plugins\WeChatOcr\7079\extracted\wxocr.dll",
        ),
    ];
    let dirs = vec![
        PathBuf::from(r"C:\Program Files (x86)\Tencent\WeChat\[3.9.2.23]"),
        PathBuf::from(r"C:\Program Files (x86)\Tencent\WeChat\[3.9.12.51]"),
    ];
    let (ocr, dir) = pick_best_ocr_pair(&ocrs, &dirs);
    assert_eq!(
        ocr.as_deref(),
        Some(Path::new(
            r"C:\Users\u\AppData\Roaming\Tencent\WeChat\XPlugin\Plugins\WeChatOCR\7057\extracted\WeChatOCR.exe"
        ))
    );
    assert_eq!(
        dir.as_deref(),
        Some(Path::new(
            r"C:\Program Files (x86)\Tencent\WeChat\[3.9.12.51]"
        ))
    );
}
