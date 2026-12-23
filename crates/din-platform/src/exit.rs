//! 收尾完成后的进程退出。

use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// 立即结束当前进程，不再执行线程局部变量与运行库的析构。
///
/// 主线程的 `thread_local!` 要到 `ExitProcess` 里才逐个析构，此时其中的窗口状态还会互相访问：
/// 先析构的已经不能再用，后析构的一访问就 panic，进程以 0xC0000409 崩溃，Windows 收集崩溃
/// 信息时窗口还会残留一会儿。需要保存和释放的都做完之后调用这里，就不会再走到那一步。
pub fn exit_now() -> ! {
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    // 结束自己不会失败，这里只为满足返回类型。
    std::process::exit(0)
}
