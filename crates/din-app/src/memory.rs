//! 空闲常驻内存回收协调模块。
//!
//! 统一在截屏、贴图、录屏、长截图、设置与历史等瞬态界面关闭，或进入托盘空闲巡检时：
//! 1. 关闭超时闲置的本地 OCR（MMMojo）后台子进程会话；
//! 2. 在完全无活跃浮窗与贴图时释放线程级 Direct2D / DirectWrite 渲染目标与缓存；
//! 3. 紧缩进程默认堆并修剪工作集，使静默托盘常驻内存及时回落至低位。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const OCR_IDLE_TTL: Duration = Duration::from_secs(180);

/// private bytes 相对上次记录变化超过该阈值才再记一条诊断日志。
///
/// 冷启动待机 private 约 12 MB、用后高水位可达约 205 MB，8 MB 阈值既能
/// 画出回落/增长曲线，又不会在每次巡检时刷屏：平台高水位只记几条，
/// 持续增长则每涨 8 MB 记一条，跑几天即可从日志区分两者。
const PRIVATE_LOG_THRESHOLD_BYTES: usize = 8 * 1024 * 1024;

/// 上次已记录的 private bytes，0 表示尚未记录。
static LAST_LOGGED_PRIVATE: AtomicUsize = AtomicUsize::new(0);

/// 回收后记录 private bytes 与工作集（变化超阈值时）。
///
/// 用 WARN 级别是因为 Release 构建只把 WARN/ERROR 写入 `error.log`
/// （256 KB 自动截断），诊断导出也会带上该文件；INFO 在 Release 被
/// 编译期裁剪，记了也看不到。这不是警告事件，只是借道现有日志落点。
fn log_private_bytes_if_changed() {
    let Some((private_bytes, working_set)) = din_platform::process_memory_usage() else {
        return;
    };
    let last = LAST_LOGGED_PRIVATE.load(Ordering::Relaxed);
    if last != 0 && private_bytes.abs_diff(last) < PRIVATE_LOG_THRESHOLD_BYTES {
        return;
    }
    LAST_LOGGED_PRIVATE.store(private_bytes, Ordering::Relaxed);
    tracing::warn!(
        "空闲内存诊断 private={:.1}MB working_set={:.1}MB",
        private_bytes as f64 / (1024.0 * 1024.0),
        working_set as f64 / (1024.0 * 1024.0)
    );
}

/// 判断所有瞬态窗口与贴图是否均已关闭（纯托盘待机状态）。
pub fn is_fully_idle(has_active_overlay: bool) -> bool {
    !has_active_overlay
        && crate::pin::active_pin_count() == 0
        && !crate::settings_ui::is_open()
        && !crate::history_ui::is_open()
        && crate::translate_ui::active_count() == 0
        && crate::image_editor::active_count() == 0
        && !crate::stitch_ui::is_active()
        && !crate::record_ui::is_active()
}

/// 瞬态窗口（设置、历史、贴图、翻译、长截图、录屏等）关闭后触发内存回收。
pub fn reclaim_after_transient_close() {
    reclaim_with_overlay_state(false);
}

/// 截屏 Overlay 结束或定时巡检时按当前活跃状态回收空闲缓存与工作集。
pub fn reclaim_with_overlay_state(has_active_overlay: bool) {
    let _ = din_ocr::mmmojo_ocr::shutdown_idle_session(OCR_IDLE_TTL);
    if is_fully_idle(has_active_overlay) {
        crate::text::release_dwrite_cache();
    }
    din_platform::trim_working_set();
    log_private_bytes_if_changed();
}

/// 低频托盘空闲巡检（如每 60 秒一次）：仅在回收过期 OCR 会话或彻底空闲时修剪工作集。
pub fn periodic_idle_maintenance(has_active_overlay: bool) {
    let ocr_closed = din_ocr::mmmojo_ocr::shutdown_idle_session(OCR_IDLE_TTL);
    if is_fully_idle(has_active_overlay) {
        crate::text::release_dwrite_cache();
        din_platform::trim_working_set();
        log_private_bytes_if_changed();
    } else if ocr_closed {
        din_platform::trim_working_set();
        log_private_bytes_if_changed();
    }
}
