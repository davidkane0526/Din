//! 与 OCR 子进程的一次会话：启动、等待就绪、收发。

use super::api::{MojoApi, MM_METHOD_PUSH};
use super::callbacks::{
    cb_launch_failed, cb_mojo_error, cb_process_launched, cb_read_noop, cb_read_push,
    cb_remote_connect, cb_remote_disconnect,
};
use super::launch::{NativeLaunchSpec, NativeOcrProtocol};
use crate::{OcrError, OcrResult};
use din_core::tr;
use std::collections::HashMap;
use std::ffi::{c_int, c_void, CString};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const CB_USER_DATA: c_int = 0;

pub const CB_READ_PUSH: c_int = 1;

pub const CB_READ_PULL: c_int = 2;

pub const CB_READ_SHARED: c_int = 3;

pub const CB_REMOTE_CONNECT: c_int = 4;

pub const CB_REMOTE_DISCONNECT: c_int = 5;

pub const CB_REMOTE_PROCESS_LAUNCHED: c_int = 6;

pub const CB_REMOTE_PROCESS_LAUNCH_FAILED: c_int = 7;

pub const CB_REMOTE_MOJO_ERROR: c_int = 8;

pub const PARAM_HOST_PROCESS: c_int = 0;

pub const PARAM_EXE_PATH: c_int = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPhase {
    Pending,
    Ready,
    Failed,
}

pub struct SessionShared {
    pub protocol: NativeOcrProtocol,
    pub api: MojoApi,
    pub state: Mutex<SessionState>,
    pub cv: Condvar,
}

pub const V3_POST_CONNECT_INIT_GRACE: Duration = Duration::from_millis(300);

pub struct SessionState {
    pub phase: SessionPhase,
    pub connected: bool,
    pub connected_at: Option<Instant>,
    pub last_error: Option<String>,
    pub pending_dims: HashMap<u64, (u32, u32)>,
    pub completed: HashMap<u64, Result<OcrResult, String>>,
}

pub struct MojoOcrSession {
    pub key: (PathBuf, PathBuf),
    pub protocol: NativeOcrProtocol,
    pub api: MojoApi,
    pub env: *mut c_void,
    pub shared: Arc<SessionShared>,
    pub raw_user_data: *mut c_void,
    /// 保持传入 `SetMMMojoEnvironmentInitParams` / `AppendMMSubProcessSwitchNative` 的缓冲存活至会话结束，
    /// 避免部分版本 `mmmojo_64.dll` 异步拉起子进程时读取到已释放的悬空指针。
    pub _exe_wide: Vec<u16>,
    pub _switch_bufs: Vec<(CString, Vec<u16>)>,
    pub last_used: Instant,
}

// 仅在全局互斥锁保护下访问环境句柄
unsafe impl Send for MojoOcrSession {}

impl Drop for MojoOcrSession {
    fn drop(&mut self) {
        unsafe {
            if !self.env.is_null() {
                (self.api.stop_env)(self.env);
                (self.api.remove_env)(self.env);
                self.env = std::ptr::null_mut();
            }
            if !self.raw_user_data.is_null() {
                let _ = Arc::from_raw(self.raw_user_data as *const SessionShared);
                self.raw_user_data = std::ptr::null_mut();
            }
        }
    }
}

pub fn start_session(
    api: MojoApi,
    spec: &NativeLaunchSpec,
    key: (PathBuf, PathBuf),
) -> Result<MojoOcrSession, OcrError> {
    let env = unsafe { (api.create_env)() };
    if env.is_null() {
        return Err(OcrError::Failed(
            tr!(
                "CreateMMMojoEnvironment 返回空指针",
                "CreateMMMojoEnvironment returned a null pointer"
            )
            .into(),
        ));
    }

    let shared = Arc::new(SessionShared {
        protocol: spec.protocol,
        api,
        state: Mutex::new(SessionState {
            phase: SessionPhase::Pending,
            connected: false,
            connected_at: None,
            last_error: None,
            pending_dims: HashMap::new(),
            completed: HashMap::new(),
        }),
        cv: Condvar::new(),
    });
    let raw_user_data = Arc::into_raw(shared.clone()) as *mut c_void;

    let exe_wide = to_wide_null(&spec.host_exe.to_string_lossy());
    let mut switch_bufs: Vec<(CString, Vec<u16>)> = Vec::with_capacity(spec.switches.len());
    for (k, v) in &spec.switches {
        if let Ok(ck) = CString::new(k.as_str()) {
            let vw = to_wide_null(&v.to_string_lossy());
            switch_bufs.push((ck, vw));
        }
    }

    unsafe {
        (api.set_callbacks)(env, CB_USER_DATA, raw_user_data);
        (api.set_callbacks)(env, CB_READ_PUSH, cb_read_push as *const c_void);
        (api.set_callbacks)(env, CB_READ_PULL, cb_read_noop as *const c_void);
        (api.set_callbacks)(env, CB_READ_SHARED, cb_read_noop as *const c_void);
        (api.set_callbacks)(env, CB_REMOTE_CONNECT, cb_remote_connect as *const c_void);
        (api.set_callbacks)(
            env,
            CB_REMOTE_DISCONNECT,
            cb_remote_disconnect as *const c_void,
        );
        (api.set_callbacks)(
            env,
            CB_REMOTE_PROCESS_LAUNCHED,
            cb_process_launched as *const c_void,
        );
        (api.set_callbacks)(
            env,
            CB_REMOTE_PROCESS_LAUNCH_FAILED,
            cb_launch_failed as *const c_void,
        );
        (api.set_callbacks)(env, CB_REMOTE_MOJO_ERROR, cb_mojo_error as *const c_void);

        (api.set_init_params)(env, PARAM_HOST_PROCESS, 1_i32);
        (api.set_init_params)(env, PARAM_EXE_PATH, exe_wide.as_ptr());

        for (ck, vw) in &switch_bufs {
            (api.append_switch)(env, ck.as_ptr(), vw.as_ptr());
        }

        (api.start_env)(env);
    }

    Ok(MojoOcrSession {
        key,
        protocol: spec.protocol,
        api,
        env,
        shared,
        raw_user_data,
        _exe_wide: exe_wide,
        _switch_bufs: switch_bufs,
        last_used: Instant::now(),
    })
}

pub fn wait_ready(shared: &SessionShared, timeout: Duration) -> Result<(), OcrError> {
    let deadline = Instant::now() + timeout;
    let mut guard = shared
        .state
        .lock()
        .map_err(|_| OcrError::Failed(tr!("状态锁异常", "State lock error").into()))?;

    while guard.phase == SessionPhase::Pending {
        let now = Instant::now();
        // 微信 3.9 部分旧版 WeChatOCR.exe 建立 IPC 后不主动推送 Init 握手包：
        // 若 RemoteConnect(true) 已成功且短暂宽限期内未收到 Init 错误，即视为就绪可直接派发任务。
        if shared.protocol == NativeOcrProtocol::V3Exe && guard.connected {
            if let Some(conn_at) = guard.connected_at {
                if now.saturating_duration_since(conn_at) >= V3_POST_CONNECT_INIT_GRACE {
                    guard.phase = SessionPhase::Ready;
                    break;
                }
            }
        }
        if now >= deadline {
            return Err(OcrError::Failed(
                tr!(
                    "等待本地 OCR 子进程握手超时",
                    "Timed out waiting for the local OCR process to connect"
                )
                .into(),
            ));
        }
        let mut wait_dur = deadline - now;
        if shared.protocol == NativeOcrProtocol::V3Exe && guard.connected {
            if let Some(conn_at) = guard.connected_at {
                let grace_left = V3_POST_CONNECT_INIT_GRACE
                    .saturating_sub(now.saturating_duration_since(conn_at));
                if !grace_left.is_zero() && grace_left < wait_dur {
                    wait_dur = grace_left;
                }
            }
        }
        let (next, _) = shared.cv.wait_timeout(guard, wait_dur).map_err(|_| {
            OcrError::Failed(tr!("等待状态异常", "Error while waiting for a state change").into())
        })?;
        guard = next;
    }

    match guard.phase {
        SessionPhase::Ready => Ok(()),
        SessionPhase::Failed => Err(OcrError::Failed(guard.last_error.clone().unwrap_or_else(
            || {
                tr!(
                    "本地 OCR 子进程初始化失败",
                    "The local OCR process couldn't start up"
                )
                .into()
            },
        ))),
        SessionPhase::Pending => Err(OcrError::Failed(
            tr!("本地 OCR 子进程未就绪", "The local OCR process isn't ready").into(),
        )),
    }
}

pub fn wait_task_result(
    shared: &SessionShared,
    task_id: u64,
    timeout: Duration,
) -> Result<OcrResult, String> {
    let deadline = Instant::now() + timeout;
    let mut guard = shared
        .state
        .lock()
        .map_err(|_| tr!("任务状态锁异常", "Task state lock error").to_string())?;

    loop {
        if let Some(res) = guard.completed.remove(&task_id) {
            return res;
        }
        if guard.phase == SessionPhase::Failed {
            return Err(guard.last_error.clone().unwrap_or_else(|| {
                tr!(
                    "本地 OCR 子进程已断开",
                    "The local OCR process disconnected"
                )
                .into()
            }));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(tr!("本地 OCR 识别超时", "Local OCR timed out").into());
        }
        let (next, _) = shared.cv.wait_timeout(guard, deadline - now).map_err(|_| {
            tr!("等待识别结果异常", "Error while waiting for the result").to_string()
        })?;
        guard = next;
    }
}

pub fn send_pb(api: MojoApi, env: *mut c_void, request_id: u32, payload: &[u8]) -> bool {
    let Ok(len) = u32::try_from(payload.len()) else {
        return false;
    };
    if env.is_null() || len == 0 {
        return false;
    }
    unsafe {
        let write_info = (api.create_write_info)(MM_METHOD_PUSH, 0, request_id);
        if write_info.is_null() {
            return false;
        }
        let buf = (api.get_write_request)(write_info, len);
        if buf.is_null() {
            (api.remove_write_info)(write_info);
            return false;
        }
        std::ptr::copy_nonoverlapping(payload.as_ptr(), buf as *mut u8, payload.len());
        (api.send_write_info)(env, write_info)
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
