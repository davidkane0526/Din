//! 识别过程的诊断记录：只留在内存里，用户导出诊断日志时才写进文件。
//!
//! 不记窗口标题、元素文字、坐标和程序所在目录。

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use din_core::SnapReport;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

use crate::local_datetime_stamp;

/// 够覆盖连续试几十次再导出。
const MAX_REPORTS: usize = 100;
/// 鼠标路过的窗口停留很短，没认出也说明不了问题。
const MIN_STAY: Duration = Duration::from_millis(300);

static REPORTS: Mutex<VecDeque<SnapReport>> = Mutex::new(VecDeque::new());

/// 光标在一个窗口上的识别过程。
pub(super) struct Visit {
    pub hwnd: isize,
    since: Instant,
    /// 光标移到别的窗口时的停留时间；还没离开时为空。
    stayed: Option<Duration>,
    found: Option<Duration>,
    levels: u32,
    pub nodes: u32,
    pub probes: u32,
    pub scans: u32,
}

impl Visit {
    pub fn new(hwnd: isize) -> Self {
        Self {
            hwnd,
            since: Instant::now(),
            stayed: None,
            found: None,
            levels: 0,
            nodes: 0,
            probes: 0,
            scans: 0,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.since.elapsed()
    }

    pub fn leave(&mut self) {
        self.stayed.get_or_insert(self.since.elapsed());
    }

    pub fn recognised(&mut self, levels: usize) {
        self.found.get_or_insert(self.since.elapsed());
        self.levels = self.levels.max(levels as u32);
    }

    /// 整理成一条记录；一晃而过又没认出的不记。
    fn report(&self, time: &str, app: impl FnOnce(isize) -> String) -> Option<SnapReport> {
        let stayed = self.stayed.unwrap_or_default();
        if self.found.is_none() && stayed < MIN_STAY {
            return None;
        }
        Some(SnapReport {
            time: time.into(),
            app: app(self.hwnd),
            found_ms: self.found.map(|d| d.as_millis() as u32),
            stayed_ms: stayed.as_millis() as u32,
            levels: self.levels,
            nodes: self.nodes,
            probes: self.probes,
            scans: self.scans,
        })
    }
}

/// 会话结束时存下各窗口的识别过程。
pub(super) fn save(mut visits: Vec<Visit>) {
    if let Some(last) = visits.last_mut() {
        last.leave();
    }
    let time = local_datetime_stamp();
    let mut reports = REPORTS.lock().unwrap_or_else(|e| e.into_inner());
    reports.extend(visits.iter().filter_map(|v| v.report(&time, app_name)));
    while reports.len() > MAX_REPORTS {
        reports.pop_front();
    }
}

/// 本次运行以来的识别记录，由旧到新。
pub fn snap_reports() -> Vec<SnapReport> {
    let reports = REPORTS.lock().unwrap_or_else(|e| e.into_inner());
    reports.iter().cloned().collect()
}

/// 窗口所属程序的文件名。只取文件名：完整路径里常带用户名。
fn app_name(hwnd: isize) -> String {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let path = PWSTR(buf.as_mut_ptr());
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path, &mut len);
        let _ = CloseHandle(process);
        if read.is_err() {
            return String::new();
        }
    }
    file_name(&String::from_utf16_lossy(&buf[..len as usize]))
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_the_first_recognition_and_skips_windows_passed_by() {
        let mut visit = Visit::new(7);
        visit.leave();
        assert_eq!(visit.report("t", |_| "a.exe".into()), None);

        visit.stayed = Some(Duration::from_millis(1400));
        let missed = visit.report("t", |_| "a.exe".into()).unwrap();
        assert_eq!((missed.found_ms, missed.stayed_ms), (None, 1400));

        visit.found = Some(Duration::from_millis(620));
        visit.recognised(3);
        visit.recognised(2);
        let found = visit.report("t", |_| "a.exe".into()).unwrap();
        assert_eq!((found.found_ms, found.levels), (Some(620), 3));
    }

    #[test]
    fn keeps_only_the_file_name_of_a_program() {
        assert_eq!(file_name(r"C:\Users\demo\App\chrome.exe"), "chrome.exe");
        assert_eq!(file_name(""), "");
    }
}
