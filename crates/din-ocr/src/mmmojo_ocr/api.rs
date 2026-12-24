//! MMMojo 动态库的函数表与加载。

use super::launch::platform_mojo_dll_name;
use super::session::to_wide_null;
use din_core::{tr, trf};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LoadLibraryW, LOAD_WITH_ALTERED_SEARCH_PATH,
};

pub const MM_METHOD_PUSH: c_int = 1;

pub type FnInitializeMMMojo = unsafe extern "C" fn(c_int, *const *const c_char);

pub type FnCreateMMMojoEnvironment = unsafe extern "C" fn() -> *mut c_void;

pub type FnSetMMMojoEnvironmentCallbacks = unsafe extern "C" fn(*mut c_void, c_int, ...);

pub type FnSetMMMojoEnvironmentInitParams = unsafe extern "C" fn(*mut c_void, c_int, ...);

pub type FnAppendMMSubProcessSwitchNative =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const u16);

pub type FnStartMMMojoEnvironment = unsafe extern "C" fn(*mut c_void);

pub type FnStopMMMojoEnvironment = unsafe extern "C" fn(*mut c_void);

pub type FnRemoveMMMojoEnvironment = unsafe extern "C" fn(*mut c_void);

pub type FnCreateMMMojoWriteInfo = unsafe extern "C" fn(c_int, c_int, u32) -> *mut c_void;

pub type FnGetMMMojoWriteInfoRequest = unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void;

pub type FnSendMMMojoWriteInfo = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;

pub type FnRemoveMMMojoWriteInfo = unsafe extern "C" fn(*mut c_void);

pub type FnGetMMMojoReadInfoRequest =
    unsafe extern "C" fn(*const c_void, *mut u32) -> *const c_void;

pub type FnRemoveMMMojoReadInfo = unsafe extern "C" fn(*const c_void);

#[derive(Clone, Copy)]
pub struct MojoApi {
    pub initialize: FnInitializeMMMojo,
    pub create_env: FnCreateMMMojoEnvironment,
    pub set_callbacks: FnSetMMMojoEnvironmentCallbacks,
    pub set_init_params: FnSetMMMojoEnvironmentInitParams,
    pub append_switch: FnAppendMMSubProcessSwitchNative,
    pub start_env: FnStartMMMojoEnvironment,
    pub stop_env: FnStopMMMojoEnvironment,
    pub remove_env: FnRemoveMMMojoEnvironment,
    pub create_write_info: FnCreateMMMojoWriteInfo,
    pub get_write_request: FnGetMMMojoWriteInfoRequest,
    pub send_write_info: FnSendMMMojoWriteInfo,
    pub remove_write_info: FnRemoveMMMojoWriteInfo,
    pub get_read_request: FnGetMMMojoReadInfoRequest,
    pub remove_read_info: FnRemoveMMMojoReadInfo,
}

unsafe impl Send for MojoApi {}

unsafe impl Sync for MojoApi {}

pub static LOADED_MOJO: OnceLock<Mutex<Option<(PathBuf, MojoApi)>>> = OnceLock::new();

pub fn load_mojo_api(mojo_dll: &Path) -> Result<MojoApi, String> {
    let lock = LOADED_MOJO.get_or_init(|| Mutex::new(None));
    let mut guard = lock
        .lock()
        .map_err(|_| tr!("本地 OCR 运行库锁异常", "Local OCR runtime lock error").to_string())?;
    if let Some((_, api)) = guard.as_ref() {
        return Ok(*api);
    }

    unsafe {
        let file_name = mojo_dll
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(platform_mojo_dll_name());
        let name_wide = to_wide_null(file_name);
        let full_wide = to_wide_null(&mojo_dll.to_string_lossy());

        let module: HMODULE = match GetModuleHandleW(PCWSTR(name_wide.as_ptr())) {
            Ok(m) if !m.is_invalid() => m,
            // 使用 LOAD_WITH_ALTERED_SEARCH_PATH 优先从微信运行库同目录解析依赖 DLL（如 3.9.x 配套库）。
            _ => LoadLibraryExW(
                PCWSTR(full_wide.as_ptr()),
                None,
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
            .or_else(|_| LoadLibraryW(PCWSTR(full_wide.as_ptr())))
            .map_err(|e| {
                trf!(
                    "加载 {} 失败：{e}",
                    "Couldn't load {}: {e}",
                    mojo_dll.display()
                )
            })?,
        };

        let api = resolve_api(module)?;
        (api.initialize)(0, std::ptr::null());
        *guard = Some((mojo_dll.to_path_buf(), api));
        Ok(api)
    }
}

pub unsafe fn resolve_api(module: HMODULE) -> Result<MojoApi, String> {
    macro_rules! load_sym {
        ($name:literal, $ty:ty) => {{
            let cname = CString::new($name).map_err(|e| e.to_string())?;
            let proc =
                GetProcAddress(module, PCSTR(cname.as_ptr() as *const u8)).ok_or_else(|| {
                    trf!(
                        "mmmojo 缺少导出符号：{}",
                        "mmmojo is missing the export {}",
                        $name
                    )
                })?;
            std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(proc)
        }};
    }

    Ok(MojoApi {
        initialize: load_sym!("InitializeMMMojo", FnInitializeMMMojo),
        create_env: load_sym!("CreateMMMojoEnvironment", FnCreateMMMojoEnvironment),
        set_callbacks: load_sym!(
            "SetMMMojoEnvironmentCallbacks",
            FnSetMMMojoEnvironmentCallbacks
        ),
        set_init_params: load_sym!(
            "SetMMMojoEnvironmentInitParams",
            FnSetMMMojoEnvironmentInitParams
        ),
        append_switch: load_sym!(
            "AppendMMSubProcessSwitchNative",
            FnAppendMMSubProcessSwitchNative
        ),
        start_env: load_sym!("StartMMMojoEnvironment", FnStartMMMojoEnvironment),
        stop_env: load_sym!("StopMMMojoEnvironment", FnStopMMMojoEnvironment),
        remove_env: load_sym!("RemoveMMMojoEnvironment", FnRemoveMMMojoEnvironment),
        create_write_info: load_sym!("CreateMMMojoWriteInfo", FnCreateMMMojoWriteInfo),
        get_write_request: load_sym!("GetMMMojoWriteInfoRequest", FnGetMMMojoWriteInfoRequest),
        send_write_info: load_sym!("SendMMMojoWriteInfo", FnSendMMMojoWriteInfo),
        remove_write_info: load_sym!("RemoveMMMojoWriteInfo", FnRemoveMMMojoWriteInfo),
        get_read_request: load_sym!("GetMMMojoReadInfoRequest", FnGetMMMojoReadInfoRequest),
        remove_read_info: load_sym!("RemoveMMMojoReadInfo", FnRemoveMMMojoReadInfo),
    })
}
