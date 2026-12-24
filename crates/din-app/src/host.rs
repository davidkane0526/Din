use std::path::{Path, PathBuf};

use din_capture::{gdi::capture_gdi, CaptureError, RecordingCapturer};
use din_core::{CapturedFrame, MonitorInfo, PhysicalRect, ScreenCapture, SnapWindow};
use din_platform::{enumerate_monitors, enumerate_visible_windows, PlatformError};
use din_ui_core::host::HostSystem;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// 用 Win32 与注册表回答界面核心的系统查询。
pub struct WindowsHost;

impl HostSystem for WindowsHost {
    fn is_dark_mode(&self) -> bool {
        din_platform::is_system_dark_mode()
    }

    fn ui_is_chinese(&self) -> bool {
        din_platform::system_ui_is_chinese()
    }

    fn local_datetime_stamp(&self) -> String {
        din_platform::local_datetime_stamp()
    }

    fn local_time(&self, unix_secs: u64) -> String {
        din_platform::local_time(unix_secs)
    }

    fn custom_data_dir(&self) -> Option<PathBuf> {
        din_platform::read_custom_data_dir()
    }

    fn set_custom_data_dir(&self, dir: Option<&Path>) -> std::io::Result<()> {
        din_platform::write_custom_data_dir(dir)
    }
}

/// Win32、DXGI 与 GDI 截屏。
pub struct Screen;

impl ScreenCapture for Screen {
    type Error = CaptureError;
    type Region = RecordingCapturer;

    fn monitors(&self) -> Result<Vec<MonitorInfo>, CaptureError> {
        enumerate_monitors().map_err(|err| match err {
            PlatformError::Win32(err) => CaptureError::Win32(err),
            _ => CaptureError::NoMonitors,
        })
    }

    fn primary_work_area(&self) -> PhysicalRect {
        let mut rc = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut rc as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
        };
        if ok && rc.right > rc.left && rc.bottom > rc.top {
            return PhysicalRect::new(
                rc.left,
                rc.top,
                (rc.right - rc.left) as u32,
                (rc.bottom - rc.top) as u32,
            );
        }
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        PhysicalRect::new(0, 0, w.max(0) as u32, h.max(0) as u32)
    }

    fn windows(&self, desktop: PhysicalRect) -> Vec<SnapWindow> {
        enumerate_visible_windows(desktop)
    }

    fn capture_desktop(&self, monitors: &[MonitorInfo]) -> Result<CapturedFrame, CaptureError> {
        din_capture::capture_desktop(monitors)
    }

    fn capture_region(&self, rect: PhysicalRect) -> Result<CapturedFrame, CaptureError> {
        capture_gdi(rect)
    }

    fn open_region(&self, rect: PhysicalRect) -> Result<RecordingCapturer, CaptureError> {
        RecordingCapturer::new(rect)
    }
}
