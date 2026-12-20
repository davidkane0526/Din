use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

use crate::error::PlatformError;

/// 通过 Win32 命名互斥锁确保单实例运行，Drop 时自动释放句柄。
pub struct SingleInstance {
    handle: HANDLE,
}

impl SingleInstance {
    /// 在超时内重试获取单实例锁。
    ///
    /// 提权重启交接时新进程可能先于旧进程退出而启动，旧进程还握着锁；
    /// 直接判定「已在运行」会让管理员新进程退出、旧进程又已决定退出，
    /// 结果 Din 整个消失。这里短暂等待旧进程释放锁再接管。
    pub fn acquire_with_retry(timeout: std::time::Duration) -> Result<Self, PlatformError> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match Self::acquire() {
                Err(PlatformError::AlreadyRunning) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                result => return result,
            }
        }
    }

    pub fn acquire() -> Result<Self, PlatformError> {
        let handle = unsafe { CreateMutexW(None, false, w!("Local\\Din.SingleInstance"))? };
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(PlatformError::AlreadyRunning);
        }
        Ok(Self { handle })
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}
