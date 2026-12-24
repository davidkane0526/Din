mod api;
mod callbacks;
mod launch;
mod messages;
mod protobuf;
mod session;

use crate::{OcrError, OcrResult};
use din_core::tr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use self::api::load_mojo_api;
pub(crate) use self::launch::{find_v4_host_exe, platform_mojo_dll_name};
pub use self::launch::{resolve_native_launch, NativeLaunchSpec, NativeOcrProtocol};
use self::messages::{
    encode_v3_request, encode_v4_request, normalize_bounds, REQ_V3_OCR_PUSH, REQ_V4_OCR_REQ,
};
use self::session::{
    send_pb, start_session, wait_ready, wait_task_result, MojoOcrSession, SessionPhase,
};
static GLOBAL_SESSION: OnceLock<Mutex<Option<MojoOcrSession>>> = OnceLock::new();

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(2);

/// 通过内置 MMMojo IPC 直接调用本地 OCR 组件识别指定图片路径。
pub fn recognize_image_native(
    spec: &NativeLaunchSpec,
    image_path: &Path,
    img_width: u32,
    img_height: u32,
) -> Result<OcrResult, OcrError> {
    let api = load_mojo_api(&spec.mojo_dll).map_err(OcrError::Failed)?;
    let session_lock = GLOBAL_SESSION.get_or_init(|| Mutex::new(None));
    let mut guard = session_lock.lock().map_err(|_| {
        OcrError::Failed(tr!("本地 OCR 会话锁异常", "Local OCR session lock error").into())
    })?;

    let key = (spec.component_path.clone(), spec.runtime_dir.clone());
    let abs_path = canonical_windows_path(image_path);

    for attempt in 0..2 {
        let reused = match guard.as_ref() {
            Some(session) if session.key == key => {
                let st = session.shared.state.lock().ok();
                !matches!(st.map(|s| s.phase), Some(SessionPhase::Failed) | None)
            }
            _ => false,
        };

        if !reused {
            *guard = None;
            let session = start_session(api, spec, key.clone())?;
            *guard = Some(session);
        }

        let session = guard.as_mut().ok_or_else(|| {
            OcrError::Failed(
                tr!(
                    "本地 OCR 会话初始化失败",
                    "Couldn't start the local OCR session"
                )
                .into(),
            )
        })?;
        session.last_used = Instant::now();

        if let Err(err) = wait_ready(
            &session.shared,
            Duration::from_secs(if reused { 6 } else { 12 }),
        ) {
            *guard = None;
            if reused && attempt == 0 {
                continue;
            }
            return Err(err);
        }

        let task_id = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut st) = session.shared.state.lock() {
            st.pending_dims.insert(task_id, (img_width, img_height));
        }

        let (request_id, payload) = match session.protocol {
            NativeOcrProtocol::V4Dll => (REQ_V4_OCR_REQ, encode_v4_request(task_id, &abs_path)),
            NativeOcrProtocol::V3Exe => (REQ_V3_OCR_PUSH, encode_v3_request(task_id, &abs_path)),
        };

        if !send_pb(session.api, session.env, request_id, &payload) {
            if let Ok(mut st) = session.shared.state.lock() {
                st.pending_dims.remove(&task_id);
            }
            *guard = None;
            if reused && attempt == 0 {
                continue;
            }
            return Err(OcrError::Failed(
                tr!(
                    "发送本地 OCR 识别请求失败",
                    "Couldn't send the local OCR request"
                )
                .into(),
            ));
        }

        match wait_task_result(
            &session.shared,
            task_id,
            result_timeout(img_width, img_height),
        ) {
            Ok(mut ocr) => {
                if let Some(s) = guard.as_mut() {
                    s.last_used = Instant::now();
                }
                normalize_bounds(&mut ocr, img_width, img_height);
                return Ok(ocr);
            }
            Err(err) => {
                if let Ok(mut st) = session.shared.state.lock() {
                    st.pending_dims.remove(&task_id);
                }
                let disconnected = err.contains(tr!("超时", "timeout"))
                    || err.contains(tr!("断开", "disconnected"));
                if disconnected {
                    *guard = None;
                }
                if reused && disconnected && attempt == 0 {
                    continue;
                }
                return Err(OcrError::Failed(err));
            }
        }
    }

    Err(OcrError::Failed(
        tr!(
            "本地 OCR 重试后仍未成功",
            "Local OCR still failed after a retry"
        )
        .into(),
    ))
}

/// 识别等待时间随图片大小增加：普通截图 12 秒，长截图最多 30 秒。
fn result_timeout(w: u32, h: u32) -> Duration {
    let mpix = (w as u64 * h as u64) / 1_000_000;
    Duration::from_secs((12 + mpix * 3).min(30))
}

/// 若本地 OCR 长驻子进程已闲置超过 `max_idle`，主动断开并释放后台内存；返回是否执行了释放。
pub fn shutdown_idle_session(max_idle: Duration) -> bool {
    let Some(session_lock) = GLOBAL_SESSION.get() else {
        return false;
    };
    let Ok(mut guard) = session_lock.try_lock() else {
        return false;
    };
    let expired = guard
        .as_ref()
        .is_some_and(|s| s.last_used.elapsed() >= max_idle);
    if expired {
        *guard = None;
        true
    } else {
        false
    }
}

fn canonical_windows_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

#[cfg(test)]
mod tests;
