//! MMMojo 从它自己的线程调用的回调。

use super::launch::NativeOcrProtocol;
use super::messages::{
    decode_v3_response, decode_v4_handshake, decode_v4_response, peek_v3_task_id, peek_v4_task_id,
    V3Message, REQ_V3_OCR_PUSH, REQ_V4_HAND_SHAKE, REQ_V4_OCR_RESP,
};
use super::session::{SessionPhase, SessionShared};
use din_core::{tr, trf};
use std::ffi::{c_int, c_void};
use std::time::Instant;

pub unsafe extern "C" fn cb_read_push(
    request_id: u32,
    request_info: *const c_void,
    user_data: *mut c_void,
) {
    if user_data.is_null() || request_info.is_null() {
        return;
    }
    let shared = &*(user_data as *const SessionShared);
    let mut size: u32 = 0;
    let ptr = (shared.api.get_read_request)(request_info, &mut size);
    let bytes = if !ptr.is_null() && size > 0 {
        std::slice::from_raw_parts(ptr as *const u8, size as usize)
    } else {
        &[]
    };
    handle_push_message(shared, request_id, bytes);
    (shared.api.remove_read_info)(request_info);
}

pub unsafe extern "C" fn cb_read_noop(
    _request_id: u32,
    request_info: *const c_void,
    user_data: *mut c_void,
) {
    if !user_data.is_null() && !request_info.is_null() {
        let shared = &*(user_data as *const SessionShared);
        (shared.api.remove_read_info)(request_info);
    }
}

pub unsafe extern "C" fn cb_remote_connect(is_connected: u8, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let shared = &*(user_data as *const SessionShared);
    if let Ok(mut st) = shared.state.lock() {
        if is_connected != 0 {
            st.connected = true;
            st.connected_at.get_or_insert_with(Instant::now);
        } else {
            st.phase = SessionPhase::Failed;
            if st.last_error.is_none() {
                st.last_error = Some(
                    tr!(
                        "本地 OCR IPC 通道连接失败",
                        "Couldn't open the local OCR IPC channel"
                    )
                    .into(),
                );
            }
        }
        shared.cv.notify_all();
    }
}

pub unsafe extern "C" fn cb_remote_disconnect(user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let shared = &*(user_data as *const SessionShared);
    if let Ok(mut st) = shared.state.lock() {
        st.phase = SessionPhase::Failed;
        if st.last_error.is_none() {
            st.last_error = Some(
                tr!(
                    "本地 OCR 子进程连接已断开",
                    "The local OCR process connection was lost"
                )
                .into(),
            );
        }
        shared.cv.notify_all();
    }
}

pub unsafe extern "C" fn cb_process_launched(_user_data: *mut c_void) {}

pub unsafe extern "C" fn cb_launch_failed(error_code: c_int, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let shared = &*(user_data as *const SessionShared);
    if let Ok(mut st) = shared.state.lock() {
        st.phase = SessionPhase::Failed;
        st.last_error = Some(trf!(
            "本地 OCR 子进程启动失败（错误码 {error_code}）",
            "The local OCR process couldn't start (error {error_code})"
        ));
        shared.cv.notify_all();
    }
}

pub unsafe extern "C" fn cb_mojo_error(
    error_buf: *const c_void,
    error_size: c_int,
    user_data: *mut c_void,
) {
    if user_data.is_null() {
        return;
    }
    let shared = &*(user_data as *const SessionShared);
    let detail = if !error_buf.is_null() && error_size > 0 {
        let slice = std::slice::from_raw_parts(error_buf as *const u8, error_size as usize);
        String::from_utf8_lossy(slice).trim().to_string()
    } else {
        tr!("未知 Mojo 错误", "Unknown Mojo error").to_string()
    };
    if let Ok(mut st) = shared.state.lock() {
        st.last_error = Some(detail);
        shared.cv.notify_all();
    }
}

pub fn handle_push_message(shared: &SessionShared, request_id: u32, payload: &[u8]) {
    if payload.is_empty() {
        return;
    }
    match shared.protocol {
        NativeOcrProtocol::V4Dll => {
            if request_id == REQ_V4_HAND_SHAKE {
                let supported = decode_v4_handshake(payload);
                if let Ok(mut st) = shared.state.lock() {
                    if supported {
                        st.phase = SessionPhase::Ready;
                    } else {
                        st.phase = SessionPhase::Failed;
                        st.last_error = Some(
                            tr!(
                                "本地 OCR 组件报告不支持当前环境",
                                "The local OCR component doesn't support this environment"
                            )
                            .into(),
                        );
                    }
                    shared.cv.notify_all();
                }
            } else if request_id == REQ_V4_OCR_RESP {
                let task_hint = peek_v4_task_id(payload);
                let fallback_dims = task_hint
                    .and_then(|id| shared.state.lock().ok()?.pending_dims.remove(&id))
                    .unwrap_or((0, 0));
                if let Some((task_id, res)) = decode_v4_response(payload, fallback_dims) {
                    if let Ok(mut st) = shared.state.lock() {
                        st.completed.insert(task_id, res);
                        shared.cv.notify_all();
                    }
                }
            }
        }
        NativeOcrProtocol::V3Exe => {
            if request_id == REQ_V3_OCR_PUSH {
                let task_hint = peek_v3_task_id(payload);
                let fallback_dims = task_hint
                    .and_then(|id| shared.state.lock().ok()?.pending_dims.remove(&id))
                    .unwrap_or((0, 0));
                match decode_v3_response(payload, fallback_dims) {
                    Some(V3Message::Init(err_code)) => {
                        if let Ok(mut st) = shared.state.lock() {
                            if err_code == 0 {
                                st.phase = SessionPhase::Ready;
                            } else {
                                st.phase = SessionPhase::Failed;
                                st.last_error = Some(trf!(
                                    "本地 OCR v3 初始化失败（错误码 {err_code}）",
                                    "Local OCR v3 couldn't start (error {err_code})"
                                ));
                            }
                            shared.cv.notify_all();
                        }
                    }
                    Some(V3Message::Result(task_id, res)) => {
                        if let Ok(mut st) = shared.state.lock() {
                            st.completed.insert(task_id, res);
                            shared.cv.notify_all();
                        }
                    }
                    None => {}
                }
            }
        }
    }
}
