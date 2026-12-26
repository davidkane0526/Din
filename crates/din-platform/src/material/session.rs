//! 窗口上的材质会话。

use super::abi::{edge_to_abi, DinGlassStyle, DkmControlShapeV1, DkmMaterialResult};
use super::{
    din_attach_material, dkm_detach, dkm_paint_control_v1, dkm_query_result_v1, dkm_remove_control,
    dkm_resize, dkm_set_bubble_beak, dkm_set_opacity, dkm_set_visible, dkm_sync, dkm_update_v1,
};
use super::{GlassParams, MaterialBackend, MaterialFallbackReason, MaterialResult, SurfaceRole};
use din_core::{GlassEdge, GlassStyle, MaterialKind};
use std::sync::{Mutex, PoisonError};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentThreadId;

/// 尚未解除的材质会话：`(挂载线程, HWND)`。
pub static LIVE_SESSIONS: LiveSessions = LiveSessions(Mutex::new(Vec::new()));

pub struct LiveSessions(pub(super) Mutex<Vec<(u32, usize)>>);

impl LiveSessions {
    pub fn with<R>(&self, f: impl FnOnce(&mut Vec<(u32, usize)>) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn add(&self, thread: u32, hwnd: usize) {
        self.with(|live| {
            live.retain(|&(_, h)| h != hwnd);
            live.push((thread, hwnd));
        });
    }

    /// 返回会话此前是否仍挂载；已被统一解除时为 `false`。
    pub fn remove(&self, hwnd: usize) -> bool {
        self.with(|live| {
            let before = live.len();
            live.retain(|&(_, h)| h != hwnd);
            live.len() != before
        })
    }

    pub fn take_thread(&self, thread: u32) -> Vec<usize> {
        self.with(|live| {
            let taken = live.iter().filter(|s| s.0 == thread).map(|s| s.1).collect();
            live.retain(|s| s.0 != thread);
            taken
        })
    }
}

/// 解除当前线程的全部材质会话，必须在主线程退出 `main` 之前调用。
///
/// 窗口状态多存放在 `thread_local!` 中，主线程的线程局部变量要到 `ExitProcess` 才析构，
/// 而 DKMaterial 的全局会话表那时已经释放，再 `dkm_detach` 就会访问失效内存。
/// 这里提前解除后，之后的 [`MaterialSession`] 析构不再调用引擎。
pub fn detach_thread_sessions() {
    for hwnd in LIVE_SESSIONS.take_thread(unsafe { GetCurrentThreadId() }) {
        unsafe { dkm_detach(hwnd) };
    }
}

/// 绑定单个 `HWND` 的 RAII 材质会话，析构时自动 `dkm_detach`。
#[derive(Debug, Default)]
pub struct MaterialSession {
    pub hwnd: usize,
}

impl MaterialSession {
    pub const fn new() -> Self {
        Self { hwnd: 0 }
    }

    #[inline]
    pub const fn is_attached(&self) -> bool {
        self.hwnd != 0
    }

    /// 挂载材质，窗口已有的材质会先解除。
    ///
    /// 立体边和玻璃样式随挂载一起给出，引擎只按最终外观编译一次特效；挂载后再逐项设置，
    /// 每一项都要重新编译。不画立体边或玻璃样式的材质（Mica、Aero 等）忽略对应参数。
    ///
    /// `elevated` 为真时弹窗用引擎自带的 Windows 菜单预设（描边和阴影，跟随深浅主题），
    /// 为假时全部关掉。
    #[allow(clippy::too_many_arguments)]
    pub fn attach(
        &mut self,
        hwnd: HWND,
        role: SurfaceRole,
        kind: MaterialKind,
        params: &GlassParams,
        edge: &GlassEdge,
        style: Option<&GlassStyle>,
        elevated: bool,
    ) -> Result<(), i32> {
        let target = hwnd.0 as usize;
        if target == 0 {
            return Err(-2147024809); // E_INVALIDARG
        }
        if self.hwnd != 0 && self.hwnd != target {
            self.detach();
        }
        let abi = params.to_abi();
        let edge = edge_to_abi(edge);
        let style = style.map(|s| DinGlassStyle {
            thickness: s.thickness,
            accent_rgb: s.accent_rgb,
            accent: s.accent,
            fill: s.fill,
        });
        let hr = unsafe {
            din_attach_material(
                target,
                role as u32,
                kind.to_abi(),
                &abi,
                &edge,
                style.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
                i32::from(!elevated),
            )
        };
        if hr >= 0 {
            self.hwnd = target;
            LIVE_SESSIONS.add(unsafe { GetCurrentThreadId() }, target);
            Ok(())
        } else {
            self.hwnd = 0;
            Err(hr)
        }
    }

    pub fn update(&self, params: &GlassParams) -> Result<(), i32> {
        if self.hwnd == 0 {
            return Err(-2147024890); // E_HANDLE
        }
        let abi = params.to_abi();
        let hr = unsafe { dkm_update_v1(self.hwnd, &abi) };
        if hr >= 0 {
            Ok(())
        } else {
            Err(hr)
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_visible(self.hwnd, i32::from(visible));
            }
        }
    }

    pub fn set_opacity(&self, opacity: f32) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_opacity(self.hwnd, opacity.clamp(0.0, 1.0));
            }
        }
    }

    pub fn set_bubble_beak(&self, beak_height_dip: f32, direction: i32) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_set_bubble_beak(self.hwnd, beak_height_dip, direction);
            }
        }
    }

    pub fn resize(&self, width_px: u32, height_px: u32, dpi: f32) {
        if self.hwnd != 0 && width_px > 0 && height_px > 0 {
            unsafe {
                let _ = dkm_resize(self.hwnd, width_px, height_px, dpi);
            }
        }
    }

    pub fn sync(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = dkm_sync(self.hwnd);
            }
        }
    }

    pub fn paint_control(&self, child_hwnd: HWND, shapes: &[DkmControlShapeV1]) -> bool {
        if self.hwnd == 0 || child_hwnd.0.is_null() || shapes.is_empty() {
            return false;
        }
        let hr = unsafe {
            dkm_paint_control_v1(
                self.hwnd,
                child_hwnd.0 as usize,
                shapes.as_ptr(),
                shapes.len(),
            )
        };
        hr >= 0
    }

    pub fn remove_control(&self, child_hwnd: HWND) {
        if self.hwnd != 0 && !child_hwnd.0.is_null() {
            unsafe {
                let _ = dkm_remove_control(self.hwnd, child_hwnd.0 as usize);
            }
        }
    }

    pub fn query_result(&self) -> Option<MaterialResult> {
        if self.hwnd == 0 {
            return None;
        }
        let mut raw = DkmMaterialResult::default();
        let hr = unsafe { dkm_query_result_v1(self.hwnd, &mut raw) };
        if hr < 0 {
            return None;
        }
        Some(MaterialResult {
            requested: MaterialKind::from_abi(raw.requested),
            actual: MaterialBackend::from_abi(raw.actual),
            fallback_reason: MaterialFallbackReason::from_abi(raw.fallback_reason),
            hresult: raw.hresult,
            state: raw.state,
        })
    }

    pub fn detach(&mut self) {
        if self.hwnd != 0 {
            let target = self.hwnd;
            self.hwnd = 0;
            if LIVE_SESSIONS.remove(target) {
                unsafe { dkm_detach(target) };
            }
        }
    }
}

impl Drop for MaterialSession {
    fn drop(&mut self) {
        self.detach();
    }
}
