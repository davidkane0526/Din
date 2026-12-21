//! 进程堆紧缩与工作集修剪封装。
//!
//! 截屏/设置/录屏等大缓冲释放后，Windows 堆与工作集管理器默认延迟归还已释放内存页，
//! 导致托盘静默待机时任务管理器长期显示 25–40 MB。空闲时调用 [`trim_working_set`]
//! 可立即压缩进程堆并将空闲页交还给操作系统。

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Memory::{
    GetProcessHeap, HeapCompact, HeapOptimizeResources, HeapSetInformation,
    SetProcessWorkingSetSizeEx, HEAP_FLAGS, SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::SystemServices::{
    HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// 紧缩进程默认堆并修剪当前进程空闲工作集。
pub fn trim_working_set() {
    unsafe {
        if let Ok(heap) = GetProcessHeap() {
            let _ = HeapCompact(heap, HEAP_FLAGS(0));
        }
        // HeapCompact 只合并空闲块、不强制归还堆页；大帧缓冲释放后堆段容易
        // 停在高水位，private bytes 长期不回落。HeapOptimizeResources
        // （Win8.1+，旧系统直接失败忽略）让堆管理器把空闲页真正还给系统。
        // 传空句柄表示优化进程内全部堆，与 Daste 的做法一致。
        let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
            Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
            Flags: 0,
        };
        let _ = HeapSetInformation(
            HANDLE::default(),
            HeapOptimizeResources,
            Some(&info as *const _ as *const core::ffi::c_void),
            core::mem::size_of::<HEAP_OPTIMIZE_RESOURCES_INFORMATION>(),
        );
        let _ = SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

/// 当前进程的 (private bytes, working set) 字节数，查询失败返回 `None`。
///
/// private bytes 是进程独占的提交内存（`PrivateUsage`），与任务管理器
/// 显示的工作集不同：工作集被修剪后可以很小，private 仍可能停在使用
/// 峰值的高水位。空闲诊断日志用它区分平台高水位与持续增长。
pub fn process_memory_usage() -> Option<(usize, usize)> {
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: core::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX
                as *mut windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
        .ok()?;
        Some((counters.PrivateUsage, counters.WorkingSetSize))
    }
}
