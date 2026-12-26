//! 截图遮罩独立 `DKMaterial` 悬浮窗管理器。
//!
//! 将截图主工具栏、二级样式条、快捷键提示卡以及工具栏/样式条下拉弹层拆分为
//! 独立的无焦点穿透顶层窗口（`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`），
//! 直接挂载与设置中心/托盘菜单同源的 `WindowMaterial`（`DKMaterial` GPU 伴生材质），
//! 同时保持所有鼠标点击、拖拽、滚轮与键盘输入仍 100% 透传给底层截图遮罩窗口。

use std::collections::HashMap;
use std::sync::Once;

use din_core::PhysicalRect;
use din_platform::SurfaceRole;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::floating_ui::Win32Window;
use crate::material_host::{active_config, WindowMaterial};
use crate::render::Surface;
use crate::session::CaptureSession;
use crate::text::FontSet;
use din_ui_core::render::panels::{fingerprint, PanelKind, PanelView};
use din_ui_core::window::FloatingWindow;

const PANEL_CLASS: PCWSTR = w!("Din.OverlayMaterialPanel");
static REGISTER_PANEL_CLASS: Once = Once::new();

fn register_panel_class() {
    REGISTER_PANEL_CLASS.call_once(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(panel_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PANEL_CLASS,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct DkmPanelSlot {
    role: SurfaceRole,
    shadow_strength: f32,
    hwnd: Option<HWND>,
    material: Option<WindowMaterial>,
    visible: bool,
    last_rect: PhysicalRect,
    last_fingerprint: u64,
    bgra: Vec<u8>,
}

impl DkmPanelSlot {
    fn new(kind: PanelKind) -> Self {
        Self {
            role: if kind.is_menu() {
                SurfaceRole::Menu
            } else {
                SurfaceRole::MainPanel
            },
            shadow_strength: kind.shadow(),
            hwnd: None,
            material: None,
            visible: false,
            last_rect: PhysicalRect::default(),
            last_fingerprint: 0,
            bgra: Vec::new(),
        }
    }

    fn ensure_window(
        &mut self,
        owner: HWND,
        rect: PhysicalRect,
        corner_radius_dip: f32,
    ) -> Option<HWND> {
        if let Some(hwnd) = self.hwnd {
            return Some(hwnd);
        }
        register_panel_class();
        let hinstance = unsafe { GetModuleHandleW(None).ok()? };
        let ex_style =
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                PANEL_CLASS,
                w!("Din Overlay Panel"),
                WS_POPUP,
                rect.x,
                rect.y,
                rect.width.max(1) as i32,
                rect.height.max(1) as i32,
                owner,
                None,
                hinstance,
                None,
            )
            .ok()?
        };
        let mat = WindowMaterial::new_floating_unhidden(
            hwnd,
            self.role,
            corner_radius_dip,
            self.shadow_strength,
            false,
        );
        self.hwnd = Some(hwnd);
        self.material = Some(mat);
        Some(hwnd)
    }

    /// 提前建好隐藏的窗口和玻璃。玻璃特效由 DWM 异步编译，要几十毫秒；等面板要出现时才建，
    /// 面板就会晚到好几帧。
    fn prepare(&mut self, owner: HWND, monitor: PhysicalRect, scale: f32) {
        let px = |dip: f32| (dip * scale).round() as u32;
        // 尺寸只是占位，显示时会改；太小会让玻璃厚度停用，到时又要重新编译。
        let rect = PhysicalRect::new(monitor.x, monitor.y, px(400.0), px(120.0));
        let _ = self.ensure_window(owner, rect, 10.0);
        if let Some(mat) = self.material.as_mut() {
            mat.on_resize(rect.width, rect.height, 96.0 * scale);
            mat.set_visible(false);
        }
    }

    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        if let Some(mat) = self.material.as_mut() {
            mat.set_visible(false);
        }
        if let Some(hwnd) = self.hwnd {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        self.visible = false;
        self.last_fingerprint = 0;
    }

    fn destroy(&mut self) {
        self.material = None;
        if let Some(hwnd) = self.hwnd.take() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
        self.visible = false;
        self.last_rect = PhysicalRect::default();
        self.last_fingerprint = 0;
        self.bgra.clear();
    }

    fn update(&mut self, owner: HWND, session: &CaptureSession, view: &PanelView, fonts: &FontSet) {
        let PanelView {
            rect,
            scale,
            radius_dip: corner_radius_dip,
            fingerprint,
            ..
        } = *view;
        if rect.width == 0 || rect.height == 0 {
            self.hide();
            return;
        }
        if self.visible && self.last_rect == rect && self.last_fingerprint == fingerprint {
            return;
        }
        let Some(hwnd) = self.ensure_window(owner, rect, corner_radius_dip) else {
            return;
        };

        let w = rect.width as usize;
        let h = rect.height as usize;
        let need = w * h * 4;
        if self.bgra.len() != need {
            self.bgra.resize(need, 0);
        }

        let mut texts = Vec::with_capacity(16);
        {
            let mut surface = Surface::new_premultiplied(w, h, &mut self.bgra);
            surface.clear_transparent();
            view.draw(session, &mut surface, &mut texts);
        }
        if let Some(mat) = self.material.as_mut() {
            mat.set_corner_radius_dip(corner_radius_dip);
            mat.reveal_outline(&mut self.bgra, (w as i32, h as i32), scale);
        }

        let moved_or_shown = !self.visible || self.last_rect != rect;
        if !self.visible {
            if let Some(mat) = self.material.as_ref() {
                mat.hide_until_ready();
            }
        }
        if moved_or_shown {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    rect.x,
                    rect.y,
                    rect.width as i32,
                    rect.height as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        Win32Window(hwnd).present(
            Some((rect.x, rect.y)),
            (rect.width as i32, rect.height as i32),
            &self.bgra,
            fonts,
            &texts,
        );

        if let Some(mat) = self.material.as_mut() {
            if moved_or_shown {
                mat.on_resize(rect.width, rect.height, 96.0 * scale);
                mat.set_visible(true);
            } else {
                mat.sync();
            }
        }

        self.visible = true;
        self.last_rect = rect;
        self.last_fingerprint = fingerprint;
    }
}

/// 持有截图期间所有独立 `DKMaterial` 浮窗，内容与显示条件由界面核心的 [`PanelView`] 决定。
pub(crate) struct OverlayPanels {
    owner: HWND,
    slots: [DkmPanelSlot; PanelKind::ALL.len()],
    fonts: HashMap<u32, FontSet>,
}

impl OverlayPanels {
    pub(crate) fn new(owner: HWND) -> Self {
        Self {
            owner,
            slots: PanelKind::ALL.map(DkmPanelSlot::new),
            fonts: HashMap::new(),
        }
    }

    pub(crate) fn destroy_all(&mut self) {
        for slot in self.slots.iter_mut().rev() {
            slot.destroy();
        }
        self.fonts.clear();
    }

    fn toolbar(&self) -> &DkmPanelSlot {
        &self.slots[PanelKind::Toolbar as usize]
    }

    /// 同步所有独立 `DKMaterial` 浮窗的位置、可见性与渲染内容（按 Z 序从底到顶刷新）。
    pub(crate) fn sync(&mut self, session: &CaptureSession) {
        if self.owner.0.is_null() {
            return;
        }
        let material = fingerprint(&active_config());
        let toolbar_was_shown = self.toolbar().visible;
        for (kind, slot) in PanelKind::ALL.into_iter().zip(&mut self.slots) {
            match PanelView::of(kind, session, material) {
                Some(view) => {
                    let key = (view.scale * 100.0).round() as u32;
                    let fonts = self
                        .fonts
                        .entry(key)
                        .or_insert_with(|| FontSet::new(view.scale));
                    slot.update(self.owner, session, &view, fonts);
                }
                None => slot.hide(),
            }
        }
        self.restack();
        self.prepare_next(session, toolbar_was_shown);
    }

    /// 把各面板的玻璃贴回面板后面。
    ///
    /// 在已激活的遮罩上按下鼠标，系统会把遮罩提到最前。面板从属于遮罩，仍在它上面；玻璃是
    /// 独立窗口，会被压到遮罩后面，内容没变的面板（如快捷键提示卡）就一直没有材质。
    pub(crate) fn restack(&self) {
        for slot in self.slots.iter().filter(|s| s.visible) {
            if let Some(mat) = &slot.material {
                mat.restack();
            }
        }
    }

    /// 备好一个还没建的面板。截图一开始先备工具栏；其余的在工具栏出现之后的刷新里
    /// 每次备一个，不挤在同一帧里。
    fn prepare_next(&mut self, session: &CaptureSession, toolbar_was_shown: bool) {
        let first = PanelKind::Toolbar as usize;
        // 快捷键提示卡随截图立即出现，不需要预备。
        let candidates = if toolbar_was_shown {
            &mut self.slots[first..]
        } else {
            &mut self.slots[first..=first]
        };
        let Some(next) = candidates.iter_mut().find(|p| p.hwnd.is_none()) else {
            return;
        };
        let Some(mon) = session
            .monitors
            .iter()
            .find(|m| m.bounds.contains(session.cursor))
            .or(session.monitors.first())
        else {
            return;
        };
        next.prepare(self.owner, mon.bounds, mon.scale_factor().clamp(1.0, 3.0));
    }
}

impl Drop for OverlayPanels {
    fn drop(&mut self) {
        self.destroy_all();
    }
}
