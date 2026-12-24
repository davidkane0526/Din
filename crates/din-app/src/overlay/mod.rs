mod backbuffer;
mod input;
mod window;

use self::backbuffer::BackBuffer;
use self::window::overlay_wnd_proc;
use crate::config::AnnotationPrefs;
use crate::overlay_panels::OverlayPanels;
use crate::render::{
    render_monitor_incremental_with_external_panels, MonitorCache, MonitorRenderState,
};
use crate::session::{CaptureOutcome, CaptureSession, SmartResult};
use crate::text::FontSet;
use din_core::{CapturedFrame, MonitorInfo, PhysicalPoint, PhysicalRect};
use din_platform::SnapTracker;
use din_ui_core::pin_viewport::PinViewport;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetUpdateRect, InvalidateRect, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DestroyWindow, GetCursorPos, PostMessageW, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_DBLCLKS, GWLP_USERDATA,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, WM_USER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_CAPTURE_DONE: u32 = WM_USER + 201;
const WM_SNAP_READY: u32 = WM_USER + 202;
const WM_QR_READY: u32 = WM_USER + 207;
const WM_SMART_READY: u32 = WM_USER + 208;
const HOTKEY_ESC_OVERLAY: i32 = 0x5100;
const OVERLAY_CLASS: PCWSTR = w!("Din.OverlayWindow");
static REGISTER_CLASS: Once = Once::new();

type PendingQrResult = Arc<Mutex<Option<(u64, Vec<din_core::QrDetection>)>>>;
type PendingSmartResult = Arc<Mutex<Vec<SmartResult>>>;

struct SharedState {
    controller: HWND,
    session: CaptureSession,
    pin_viewport: Option<PinViewport>,
    windows: Vec<HWND>,
    panels: Option<OverlayPanels>,
    external_dkm_panels: bool,
    self_invalidated: Vec<bool>,
    force_full_blit: Vec<bool>,
    render_epoch: u64,
    outcome: Option<CaptureOutcome>,
    /// 二维码后台任务的取消标志。
    qr_cancel: Arc<AtomicBool>,
    snap_tracker: SnapTracker,
    qr_epoch: u64,
    pending_qr: PendingQrResult,
    pending_smart: PendingSmartResult,
}

impl SharedState {
    fn finish(&mut self, outcome: CaptureOutcome) {
        if self.outcome.is_none() {
            self.outcome = Some(outcome);
            unsafe {
                let _ = PostMessageW(self.controller, WM_CAPTURE_DONE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn invalidate_all(&mut self) {
        // 仅标记脏区异步重绘，避免高频鼠标移动期间同步触发 WM_PAINT 造成 RefCell 重入与多余渲染；
        // 同一帧合并多次事件时跳过重复 InvalidateRect，并在外部系统暴露脏区时回退全量 BitBlt。
        self.render_epoch = self.render_epoch.wrapping_add(1);
        for (i, &hwnd) in self.windows.iter().enumerate() {
            if !self.self_invalidated[i] {
                unsafe {
                    let mut existing = RECT::default();
                    if GetUpdateRect(hwnd, Some(&mut existing), false).as_bool() {
                        self.force_full_blit[i] = true;
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                self.self_invalidated[i] = true;
            }
        }
    }

    fn pin_view_offset(&self) -> PhysicalPoint {
        if let Some((viewport, visible)) = self.pin_viewport.as_ref().zip(self.session.selection) {
            PhysicalPoint::new(
                visible.x - viewport.screen_rect.x,
                visible.y - viewport.screen_rect.y,
            )
        } else {
            PhysicalPoint::default()
        }
    }

    fn scroll_pin_view(&mut self, dx: i32, dy: i32) {
        let Some(viewport) = self.pin_viewport.as_ref() else {
            return;
        };
        if viewport.scroll(&mut self.session, dx, dy) {
            self.invalidate_all();
        }
    }

    /// 选区定型后异步裁剪选区像素并在后台线程扫描二维码，旧请求通过 `qr_epoch` 自动丢弃。
    fn schedule_qr_scan(&mut self) {
        self.qr_epoch = self.qr_epoch.wrapping_add(1);
        self.session.clear_qr();
        if self.session.quick_copy_mode || self.pin_viewport.is_some() || self.windows.is_empty() {
            return;
        }
        let Some(sel) = self.session.selection else {
            return;
        };
        if sel.width < 24 || sel.height < 24 {
            return;
        }
        let Some(cropped) = self.session.snapshot.crop_global(sel) else {
            return;
        };
        let epoch = self.qr_epoch;
        let pending = Arc::clone(&self.pending_qr);
        let cancel = Arc::clone(&self.qr_cancel);
        let notify_raw = self.windows[0].0 as isize;
        din_core::background(move || {
            let results = din_ocr::decode_qr_bgra(&cropped.bgra, cropped.width(), cropped.height());
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(mut guard) = pending.lock() {
                *guard = Some((epoch, results));
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(notify_raw as *mut _),
                    WM_QR_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }
}

impl SharedState {
    /// 看画面找物体、去背景、描边有新的计算时放到后台，结果经 `WM_SMART_READY` 回传。
    fn run_smart_job(&mut self) {
        let (Some(job), Some(&hwnd)) = (self.session.take_smart_job(), self.windows.first()) else {
            return;
        };
        let pending = Arc::clone(&self.pending_smart);
        let notify_raw = hwnd.0 as isize;
        din_core::background(move || {
            let result = job.run();
            if let Ok(mut guard) = pending.lock() {
                guard.push(result);
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(notify_raw as *mut _),
                    WM_SMART_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    /// 算完了：合入结果，直拷模式下直接完成。
    fn on_smart_ready(&mut self) {
        // 连着点两下会有两个结果，先后不一定，过时的由会话丢弃。
        let results = self
            .pending_smart
            .lock()
            .map(|mut g| std::mem::take(&mut *g));
        for result in results.unwrap_or_default() {
            if self.session.finish_smart_job(result) {
                if let Some(outcome) = self.session.finish_quick_copy_if_ready() {
                    self.finish(outcome);
                    return;
                }
                self.schedule_qr_scan();
            }
        }
        // 接着算下一件：鼠标已经到了别处，或者还要找外面几层。
        self.run_smart_job();
        self.invalidate_all();
    }

    /// 请求后台查询光标下的元素，结果经 `WM_SNAP_READY` 回传。
    fn query_snap(&self) {
        if let Some((hwnd, bounds)) = self.session.snap_query_target() {
            self.snap_tracker.query(hwnd, bounds, self.session.cursor);
        }
    }
}

struct WindowCtx {
    monitor_index: usize,
    shared: Rc<RefCell<SharedState>>,
    backbuffer: BackBuffer,
    cache: MonitorCache,
    fonts: FontSet,
    render_state: MonitorRenderState,
    last_monitor_bounds: PhysicalRect,
    last_rendered_epoch: u64,
    presented_once: bool,
}

struct OverlayInner {
    shared: Rc<RefCell<SharedState>>,
    // 使用定长堆切片确保各元素地址稳定，供 Win32 窗口的 GWLP_USERDATA 长期安全引用。
    ctxs: Box<[WindowCtx]>,
}

impl OverlayInner {
    fn destroy_windows(&mut self) {
        self.shared
            .borrow()
            .qr_cancel
            .store(true, Ordering::Relaxed);
        if let Some(mut panels) = self.shared.borrow_mut().panels.take() {
            panels.destroy_all();
        }
        let hwnds = std::mem::take(&mut self.shared.borrow_mut().windows);
        for hwnd in hwnds {
            unsafe {
                let _ = UnregisterHotKey(hwnd, HOTKEY_ESC_OVERLAY);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                // 先立即隐藏再销毁，协助 Win10 DWM 尽快移除全屏蒙层，避免后续长截图首帧抓到残影。
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

/// 截图蒙层启动偏好与初始状态配置。
pub struct OverlayOptions {
    pub show_shortcut_guide: bool,
    pub default_window_snap: bool,
    pub quick_copy_mode: bool,
    pub last_selection: Option<PhysicalRect>,
    pub initial_selection: Option<PhysicalRect>,
    /// 给抠出来的贴图补标注时，把它的透明形状带进来。
    pub initial_cut: Option<CapturedFrame>,
    pub annotation_prefs: AnnotationPrefs,
    pub pin_viewport: Option<PinViewport>,
}

/// 为每块显示器独立创建物理像素 1:1 贴合的全屏无边框 Overlay，规避混合 DPI 跨屏模糊与错位。
pub struct ActiveOverlay {
    inner: Option<OverlayInner>,
}

impl ActiveOverlay {
    pub fn start(
        controller: HWND,
        monitors: Vec<MonitorInfo>,
        snapshot: CapturedFrame,
        snap_windows: Vec<din_core::SnapWindow>,
        snap_tracker: SnapTracker,
        options: OverlayOptions,
    ) -> Result<Self, windows::core::Error> {
        register_overlay_class();

        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }

        let mut session = CaptureSession::new(
            snapshot,
            monitors.clone(),
            snap_windows,
            PhysicalPoint::new(cursor.x, cursor.y),
        );
        session.apply_preferences(
            options.show_shortcut_guide,
            options.default_window_snap,
            options.last_selection,
        );
        session.quick_copy_mode = options.quick_copy_mode;
        session.apply_annotation_prefs(&options.annotation_prefs);
        if let Some(viewport) = &options.pin_viewport {
            viewport.copy_visible_pixels(&mut session.snapshot, viewport.screen_rect);
        }
        // 压暗底图、后备缓冲和字体与元素无关，先备好再等元素采集：两段时间重叠，不累加到首帧。
        let mut prepared = Vec::with_capacity(monitors.len());
        for monitor in &monitors {
            let b = monitor.bounds;
            prepared.push((
                MonitorCache::build(&session.snapshot, monitor),
                BackBuffer::new(b.width as i32, b.height as i32)?,
                FontSet::new(monitor.scale_factor().clamp(1.0, 3.0)),
            ));
        }
        // 首帧渲染前合入已就绪的结果，光标下的元素一出现就是正确的高亮。
        snap_tracker.wait_initial();
        session.apply_snap_updates(snap_tracker.drain());
        if let Some(sel) = options.initial_selection {
            session.selection = Some(sel);
            session.hovered_snap = None;
        }
        if let Some(cut) = options.initial_cut {
            session.set_cut(cut);
        }
        if let Some(viewport) = &options.pin_viewport {
            session.pin_image_bounds = Some(viewport.frame.bounds);
            session.selection = Some(viewport.screen_rect);
        }

        let external_dkm_panels = !crate::ui_snapshot::enabled();
        let shared = Rc::new(RefCell::new(SharedState {
            controller,
            session,
            pin_viewport: options.pin_viewport,
            windows: Vec::with_capacity(monitors.len()),
            panels: None,
            external_dkm_panels,
            self_invalidated: vec![false; monitors.len()],
            force_full_blit: vec![false; monitors.len()],
            render_epoch: 0,
            outcome: None,
            qr_cancel: Arc::new(AtomicBool::new(false)),
            snap_tracker,
            qr_epoch: 0,
            pending_qr: Arc::new(Mutex::new(None)),
            pending_smart: Arc::default(),
        }));

        let mut ctx_vec = Vec::with_capacity(monitors.len());
        for ((idx, monitor), (cache, mut backbuffer, fonts)) in
            monitors.iter().enumerate().zip(prepared)
        {
            let b = monitor.bounds;
            let mut render_state = MonitorRenderState::default();
            let output = render_monitor_incremental_with_external_panels(
                &shared.borrow().session,
                monitor,
                &cache,
                backbuffer.pixels_mut(),
                &mut render_state,
                external_dkm_panels,
            );
            fonts.draw_runs(backbuffer.mem_dc, &output.texts);
            ctx_vec.push(WindowCtx {
                monitor_index: idx,
                shared: Rc::clone(&shared),
                backbuffer,
                cache,
                fonts,
                render_state,
                last_monitor_bounds: b,
                last_rendered_epoch: 0,
                presented_once: false,
            });
        }
        let mut ctxs = ctx_vec.into_boxed_slice();

        let hinstance = unsafe { GetModuleHandleW(None)? };
        let mut focus_hwnd = HWND::default();

        for (idx, monitor) in monitors.iter().enumerate() {
            let b = monitor.bounds;
            let ctx_ptr = &mut ctxs[idx] as *mut WindowCtx as isize;
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    OVERLAY_CLASS,
                    w!("Din Overlay"),
                    WS_POPUP,
                    b.x,
                    b.y,
                    b.width as i32,
                    b.height as i32,
                    None,
                    None,
                    hinstance,
                    None,
                )?
            };

            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr);
                let _ = ShowWindow(hwnd, SW_SHOW);
            }

            if monitor
                .bounds
                .contains(PhysicalPoint::new(cursor.x, cursor.y))
                || focus_hwnd.0.is_null()
            {
                focus_hwnd = hwnd;
            }
            shared.borrow_mut().windows.push(hwnd);
        }
        // 不等鼠标动，先看看光标下有没有物体。
        shared.borrow_mut().run_smart_job();

        // 立即把已渲染好的首帧画上屏。WM_PAINT 要等本函数返回、消息循环空闲后才会派发，
        // 若留到那时，下面抢前台和挂载材质浮窗（建窗口、建合成层）的耗时都会算进首帧。
        let hwnds = shared.borrow().windows.clone();
        for &hwnd in &hwnds {
            unsafe {
                let _ = UpdateWindow(hwnd);
            }
        }

        if !focus_hwnd.0.is_null() {
            unsafe {
                let _ = RegisterHotKey(
                    focus_hwnd,
                    HOTKEY_ESC_OVERLAY,
                    HOT_KEY_MODIFIERS(0),
                    VK_ESCAPE.0 as u32,
                );
                // 全部遮罩窗口显示后重新断言 topmost 并抢前台：
                // 创建顺序与前台锁可能让其他 topmost 窗口仍压在遮罩之上。
                // 注意任务管理器开启「始终置顶」时位于更高的系统窗口带
                // （ZBID_SYSTEM_TOOLS），普通 topmost 遮罩按 Windows 设计
                // 无法盖住它，管理员权限也不改变窗口带，见 README 说明。
                for &hwnd in &hwnds {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                let _ = BringWindowToTop(focus_hwnd);
                let _ = SetForegroundWindow(focus_hwnd);
                let _ = SetFocus(focus_hwnd);
            }

            if external_dkm_panels {
                let mut state = shared.borrow_mut();
                let mut panels = OverlayPanels::new(focus_hwnd);
                panels.sync(&state.session);
                state.panels = Some(panels);
            }

            shared
                .borrow()
                .snap_tracker
                .set_notify(focus_hwnd, WM_SNAP_READY);
        }

        if shared.borrow().session.selection.is_some() && shared.borrow().pin_viewport.is_none() {
            shared.borrow_mut().schedule_qr_scan();
        }

        Ok(Self {
            inner: Some(OverlayInner { shared, ctxs }),
        })
    }

    /// 界面快照脚本用：直接改截图会话的状态（选中工具、展开菜单等）并重绘。
    #[cfg(feature = "ui-snapshots")]
    pub fn debug_with_session(&self, f: impl FnOnce(&mut CaptureSession)) {
        if let Some(inner) = &self.inner {
            let mut shared = inner.shared.borrow_mut();
            f(&mut shared.session);
            shared.invalidate_all();
        }
    }

    /// 确认复制当前选区（或当前悬停吸附区域 / 全屏）到剪贴板并结束蒙层。
    pub fn confirm_copy(&self) -> bool {
        let Some(inner) = &self.inner else {
            return false;
        };
        let mut shared = inner.shared.borrow_mut();
        if let Some(outcome) = shared.session.confirm_copy() {
            shared.finish(outcome);
            true
        } else {
            false
        }
    }

    pub fn take_result(mut self) -> (CapturedFrame, Option<CaptureOutcome>, AnnotationPrefs) {
        let mut inner = self.inner.take().expect("active overlay already consumed");
        inner.destroy_windows();
        drop(inner.ctxs);
        let mut state = Rc::try_unwrap(inner.shared)
            .unwrap_or_else(|_| unreachable!("all overlay windows are destroyed"))
            .into_inner();
        let prefs = state.session.export_annotation_prefs();
        let cut = (state.outcome.as_ref()).and_then(|o| state.session.take_cut_for(o));
        let mut snapshot = match (cut, state.pin_viewport) {
            (Some(cut), _) => cut,
            (None, Some(view)) => view.frame,
            (None, None) => state.session.snapshot,
        };
        if !matches!(state.outcome, None | Some(CaptureOutcome::Cancelled)) {
            state.session.canvas.composite_onto_frame(&mut snapshot);
        }
        (snapshot, state.outcome, prefs)
    }
}

impl Drop for ActiveOverlay {
    fn drop(&mut self) {
        if let Some(mut inner) = self.inner.take() {
            inner.destroy_windows();
        }
    }
}

fn register_overlay_class() {
    REGISTER_CLASS.call_once(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: OVERLAY_CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

#[cfg(test)]
mod tests;
