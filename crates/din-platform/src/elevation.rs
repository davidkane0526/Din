//! 进程提权（管理员授权）相关 Win32 集成。
//!
//! Din 默认以普通权限运行（manifest 不声明 `requireAdministrator`），只在用户
//! 明确选择时才通过 UAC 以管理员身份重启自身：
//! - 托盘菜单「以管理员身份重启 Din」；
//! - 设置里开启「启动时以管理员身份运行」后，每次启动请求一次授权；
//! - 启用「管理员开机自启动」时，一次性提权创建最高权限计划任务，
//!   之后开机由任务以管理员身份拉起，不再弹 UAC。
//!
//! 提权重启会给新进程带上 [`ELEVATED_HANDOFF_ARG`]，新进程据此等待旧进程
//! 释放单实例锁，避免误判「已在运行」直接退出；用户在 UAC 点取消时旧进程
//! 继续以普通权限运行，不退出、不循环弹窗。

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::error::PlatformError;

/// 提权重启时传给新进程的内部参数：表示这是管理员交接启动，
/// 单实例锁需要等待旧进程退出，且不要再次请求提权。
pub const ELEVATED_HANDOFF_ARG: &str = "--din-elevated-handoff";

/// 当前进程是否以管理员（已提权）身份运行。
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// 当前进程是否由提权重启交接拉起。
pub fn has_elevated_handoff_arg() -> bool {
    std::env::args().any(|arg| arg == ELEVATED_HANDOFF_ARG)
}

/// 启动时是否应该请求管理员授权：用户开启了开关、当前未提权，
/// 且不是提权交接的新进程（避免 UAC 取消/失败后循环弹窗）。
pub const fn should_request_admin_on_startup(
    run_as_admin: bool,
    elevated: bool,
    handoff: bool,
) -> bool {
    run_as_admin && !elevated && !handoff
}

/// 以管理员身份重启自身（弹 UAC），保留原启动参数并追加交接参数。
///
/// 返回 `Ok(true)` 表示新进程已拉起，调用方应退出旧进程；
/// `Ok(false)` 表示用户在 UAC 取消，旧进程继续运行。
pub fn relaunch_as_admin() -> Result<bool, PlatformError> {
    let mut args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg != ELEVATED_HANDOFF_ARG)
        .collect();
    args.push(ELEVATED_HANDOFF_ARG.to_string());
    Ok(shell_execute_runas(&args, false)?.is_some())
}

/// 以管理员身份运行自身的一个内部辅助模式并等待其结束。
///
/// 用于一次性提权操作（如创建/删除管理员开机自启动计划任务）。
/// 返回 `Ok(Some(exit_code))` 表示辅助进程已运行结束；
/// `Ok(None)` 表示用户在 UAC 取消，辅助进程没有运行。
pub fn run_as_admin_and_wait(args: &[&str]) -> Result<Option<u32>, PlatformError> {
    let owned: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    shell_execute_runas(&owned, true)
}

/// `ShellExecuteExW(runas)` 公共实现。`wait` 为 true 时等待子进程结束并
/// 返回退出码，否则子进程一拉起就返回 `Some(0)`；UAC 取消返回 `None`。
fn shell_execute_runas(args: &[String], wait: bool) -> Result<Option<u32>, PlatformError> {
    let exe = std::env::current_exe()?;
    let verb = wide("runas");
    let file = wide_os(exe.as_os_str());
    let params = wide(&join_quoted_args(args));
    let dir = exe
        .parent()
        .map(|parent| wide_os(parent.as_os_str()))
        .unwrap_or_else(|| wide("."));

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    let result = unsafe { ShellExecuteExW(&mut info) };
    if let Err(err) = result {
        // 用户在 UAC 点「否」/关闭弹窗不是错误，旧进程继续运行即可。
        if unsafe { GetLastError() } == ERROR_CANCELLED
            || err.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0)
        {
            return Ok(None);
        }
        return Err(PlatformError::Win32(err));
    }

    let process = info.hProcess;
    if process.is_invalid() {
        return Ok(Some(0));
    }
    let exit_code = if wait {
        unsafe {
            let _ = WaitForSingleObject(process, INFINITE);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(process, &mut code);
            code
        }
    } else {
        0
    };
    unsafe {
        let _ = CloseHandle(process);
    }
    Ok(Some(exit_code))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_os(text: &std::ffi::OsStr) -> Vec<u16> {
    let owned = OsString::from(text);
    owned.encode_wide().chain(std::iter::once(0)).collect()
}

/// 按 Windows 命令行规则拼接参数：含空格/引号的参数加引号并转义反斜杠。
fn join_quoted_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_admin_request_decision() {
        assert!(should_request_admin_on_startup(true, false, false));
        assert!(!should_request_admin_on_startup(false, false, false));
        assert!(!should_request_admin_on_startup(true, true, false));
        assert!(!should_request_admin_on_startup(true, false, true));
    }

    #[test]
    fn quote_arg_follows_windows_rules() {
        assert_eq!(
            quote_arg("--din-elevated-handoff"),
            "--din-elevated-handoff"
        );
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(
            quote_arg(r"C:\Program Files\Din\"),
            r#""C:\Program Files\Din\\""#
        );
        assert_eq!(
            join_quoted_args(&["--flag".into(), "a b".into()]),
            "--flag \"a b\""
        );
    }
}
