//! 截图遮罩独立 `DKMaterial` 悬浮窗管理器。
//!
//! 将截图主工具栏、二级样式条、快捷键提示卡以及工具栏/样式条下拉弹层拆分为
//! 独立的无焦点穿透顶层窗口（`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`），
//! 直接挂载与设置中心/托盘菜单同源的 `WindowMaterial`（`DKMaterial` GPU 伴生材质），
//! 同时保持所有鼠标点击、拖拽、滚轮与键盘输入仍 100% 透传给底层截图遮罩窗口。

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::hash::Hasher;
use std::sync::Once;

use din_core::{PhysicalPoint, PhysicalRect};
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

use crate::floating_ui::present_layered_premultiplied;
use crate::material_host::{active_config, WindowMaterial};
use crate::render::{
    compute_shortcut_guide_layout, draw_shortcut_guide_with_layout, draw_style_bar_only,
    draw_style_popup, draw_toolbar_bar_only, draw_toolbar_menu_only, magnifier_panel_rect, Surface,
};
use crate::session::{CaptureSession, PopupLayout, ToolbarMenu};
use crate::text::{FontSet, TextRun};
use crate::theme::ToolbarTheme;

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
    fn new(role: SurfaceRole, shadow_strength: f32) -> Self {
        Self {
            role,
            shadow_strength,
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

    #[allow(clippy::too_many_arguments)]
    fn update<F>(
        &mut self,
        owner: HWND,
        rect: PhysicalRect,
        scale: f32,
        corner_radius_dip: f32,
        fingerprint: u64,
        fonts: &FontSet,
        draw: F,
    ) where
        F: FnOnce(&mut Surface<'_>, &mut Vec<TextRun>),
    {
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
            draw(&mut surface, &mut texts);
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

        present_layered_premultiplied(
            hwnd,
            Some((rect.x, rect.y)),
            rect.width as i32,
            rect.height as i32,
            &self.bgra,
            fonts,
            &texts,
        );

        if let Some(mat) = self.material.as_mut() {
            mat.set_corner_radius_dip(corner_radius_dip);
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

/// 持有截图期间所有独立 `DKMaterial` 浮窗的生命周期与增量同步状态。
pub(crate) struct OverlayPanels {
    owner: HWND,
    shortcut_guide: DkmPanelSlot,
    toolbar: DkmPanelSlot,
    style_bar: DkmPanelSlot,
    toolbar_menu: DkmPanelSlot,
    style_popover: DkmPanelSlot,
    fonts: HashMap<u32, FontSet>,
}

impl OverlayPanels {
    pub(crate) fn new(owner: HWND) -> Self {
        Self {
            owner,
            shortcut_guide: DkmPanelSlot::new(SurfaceRole::MainPanel, 20.0),
            toolbar: DkmPanelSlot::new(SurfaceRole::MainPanel, 18.0),
            style_bar: DkmPanelSlot::new(SurfaceRole::MainPanel, 16.0),
            toolbar_menu: DkmPanelSlot::new(SurfaceRole::Menu, 22.0),
            style_popover: DkmPanelSlot::new(SurfaceRole::Menu, 20.0),
            fonts: HashMap::new(),
        }
    }

    pub(crate) fn destroy_all(&mut self) {
        self.style_popover.destroy();
        self.toolbar_menu.destroy();
        self.style_bar.destroy();
        self.toolbar.destroy();
        self.shortcut_guide.destroy();
        self.fonts.clear();
    }

    fn font_for(&mut self, scale: f32) -> *const FontSet {
        let key = (scale * 100.0).round() as u32;
        let f = self.fonts.entry(key).or_insert_with(|| FontSet::new(scale));
        f as *const FontSet
    }

    /// 同步所有独立 `DKMaterial` 浮窗的位置、可见性与渲染内容（按 Z 序从底到顶刷新）。
    pub(crate) fn sync(&mut self, session: &CaptureSession) {
        if self.owner.0.is_null() {
            return;
        }
        let mat_fp = material_config_fingerprint();
        let toolbar_was_shown = self.toolbar.visible;

        // 1. 快捷键提示卡
        if session.show_shortcut_guide() {
            let mut found = None;
            for mon in &session.monitors {
                if mon.bounds.contains(session.cursor) {
                    let scale = mon.scale_factor().clamp(1.0, 3.0);
                    let mag = if session.show_magnifier() {
                        Some(magnifier_panel_rect(session, mon.bounds, scale))
                    } else {
                        None
                    };
                    if let Some(gl) = compute_shortcut_guide_layout(session, mon.bounds, scale, mag)
                    {
                        let global_rect = PhysicalRect::new(
                            mon.bounds.x + gl.panel_rect.x,
                            mon.bounds.y + gl.panel_rect.y,
                            gl.panel_rect.width,
                            gl.panel_rect.height,
                        );
                        found = Some((gl, global_rect, scale));
                    }
                    break;
                }
            }
            if let Some((mut gl, global_rect, scale)) = found {
                let fp = debug_hash(&(
                    mat_fp,
                    global_rect,
                    scale.to_bits(),
                    session.snap_window_only,
                ));
                let radius_dip = ToolbarTheme::for_scale(scale).bar_radius / scale;
                let fonts_ptr = self.font_for(scale);
                gl.panel_rect = PhysicalRect::new(0, 0, global_rect.width, global_rect.height);
                let owner = self.owner;
                // SAFETY: `self.fonts` 在本次 update 期间不会被修改。
                let fonts = unsafe { &*fonts_ptr };
                self.shortcut_guide.update(
                    owner,
                    global_rect,
                    scale,
                    radius_dip,
                    fp,
                    fonts,
                    |s, t| {
                        draw_shortcut_guide_with_layout(s, &gl, scale, t);
                    },
                );
            } else {
                self.shortcut_guide.hide();
            }
        } else {
            self.shortcut_guide.hide();
        }

        // 2. 主工具栏
        if session.selection.is_some() {
            if let Some(layout) = session.toolbar_layout() {
                let rect = layout.bar_rect;
                let scale = monitor_scale_for_rect(session, rect);
                let radius_dip = ToolbarTheme::for_scale(scale).bar_radius / scale;
                let fp = debug_hash(&(
                    mat_fp,
                    rect,
                    scale.to_bits(),
                    session.canvas.active_tool,
                    session.canvas.shape_kind,
                    session.arrow_group_tool,
                    session.text_group_tool,
                    session.toolbar_menu,
                    session.hovered_action,
                    session.canvas.can_undo(),
                    layout.qr_button.is_some(),
                ));
                let fonts_ptr = self.font_for(scale);
                let owner = self.owner;
                let fonts = unsafe { &*fonts_ptr };
                self.toolbar
                    .update(owner, rect, scale, radius_dip, fp, fonts, |s, _t| {
                        let _ = draw_toolbar_bar_only(s, session, rect, scale);
                    });
            } else {
                self.toolbar.hide();
            }
        } else {
            self.toolbar.hide();
        }

        // 3. 二级样式条
        if session.selection.is_some() && session.canvas.active_tool.is_some() {
            if let Some(layout) = session.style_bar_layout() {
                let rect = layout.bar_rect;
                let scale = monitor_scale_for_rect(session, rect);
                let mut hw = HashWriter::new();
                hw.push(&(
                    mat_fp,
                    rect,
                    scale.to_bits(),
                    session.canvas.active_tool,
                    session.hovered_style,
                    session.style_popover,
                    session.canvas.render_fingerprint(),
                    session.canvas.palette,
                    session.canvas.active_display_color(),
                    session.canvas.thickness.to_bits(),
                ));
                hw.push(&(
                    session.canvas.shape_kind,
                    session.canvas.shape_filled,
                    session.canvas.shape_corner_radius,
                    session.canvas.line_style,
                    session.canvas.arrow_style,
                    session.canvas.text_size,
                    session.canvas.text_bold,
                    session.canvas.text_italic,
                    session.canvas.text_outline,
                    session.canvas.watermark_text.as_str(),
                ));
                hw.push(&(
                    session.canvas.watermark_size,
                    session.canvas.watermark_opacity,
                    session.canvas.watermark_angle,
                    session.canvas.watermark_spacing,
                    session.canvas.editing_watermark,
                    session.canvas.step_format,
                    session.canvas.step_size,
                    session.canvas.next_step,
                    session.canvas.mosaic_mode,
                    session.canvas.mosaic_effect,
                ));
                hw.push(&(
                    session.canvas.mosaic_strength,
                    session.canvas.mosaic_brush_size,
                    session.canvas.eraser_mode,
                    session.canvas.eraser_size,
                ));
                let fp = hw.finish();
                let fonts_ptr = self.font_for(scale);
                let owner = self.owner;
                let fonts = unsafe { &*fonts_ptr };
                self.style_bar
                    .update(owner, rect, scale, 10.0, fp, fonts, |s, t| {
                        draw_style_bar_only(s, session, rect, scale, t);
                    });
            } else {
                self.style_bar.hide();
            }
        } else {
            self.style_bar.hide();
        }

        // 4. 主工具栏下拉选单（图形 / 箭头折线 / 文本水印 / 二维码）
        let toolbar_menu_info = if session.selection.is_some() {
            if let Some(m) = session.shape_menu_layout() {
                Some((m.rect, 12.0f32))
            } else if let Some(m) = session.toolbar_menu_layout() {
                Some((m.rect, 12.0f32))
            } else {
                session.qr_menu_layout().map(|m| (m.rect, 11.0f32))
            }
        } else {
            None
        };
        if let Some((rect, radius_dip)) = toolbar_menu_info {
            let scale = monitor_scale_for_rect(session, rect);
            let qr_text = if session.toolbar_menu == ToolbarMenu::Qr {
                session.current_qr().map(|q| q.text.as_str()).unwrap_or("")
            } else {
                ""
            };
            let mut hw = HashWriter::new();
            hw.push(&(
                mat_fp,
                rect,
                scale.to_bits(),
                session.toolbar_menu,
                session.canvas.active_tool,
                session.canvas.shape_kind,
                session.arrow_group_tool,
                session.text_group_tool,
                session.hovered_action,
            ));
            hw.push(&(
                session.qr_index,
                session.qr_results.len(),
                session.qr_copied,
                qr_text,
            ));
            let fp = hw.finish();
            let fonts_ptr = self.font_for(scale);
            let owner = self.owner;
            let fonts = unsafe { &*fonts_ptr };
            self.toolbar_menu
                .update(owner, rect, scale, radius_dip, fp, fonts, |s, t| {
                    let _ = draw_toolbar_menu_only(s, session, rect, scale, t);
                });
        } else {
            self.toolbar_menu.hide();
        }

        // 5. 二级样式条下拉/滑块弹层
        if session.selection.is_some() && session.canvas.active_tool.is_some() {
            if let Some(pop) = session.popup_layout() {
                let rect = pop.rect();
                let scale = monitor_scale_for_rect(session, rect);
                let preset_hover = match &pop {
                    PopupLayout::Slider { presets, .. } => presets
                        .iter()
                        .position(|&(_, _, pr)| pr.contains(session.cursor)),
                    _ => None,
                };
                let mut hw = HashWriter::new();
                hw.push(&(
                    mat_fp,
                    rect,
                    scale.to_bits(),
                    session.style_popover,
                    preset_hover,
                    session.canvas.line_style,
                    session.canvas.arrow_style,
                    session.canvas.step_format,
                    session.canvas.mosaic_effect,
                    session.canvas.thickness.to_bits(),
                ));
                hw.push(&(
                    session.canvas.shape_corner_radius,
                    session.canvas.text_size,
                    session.canvas.step_size,
                    session.canvas.mosaic_strength,
                    session.canvas.mosaic_brush_size,
                    session.canvas.eraser_size,
                    session.canvas.watermark_size,
                    session.canvas.watermark_opacity,
                    session.canvas.watermark_angle,
                    session.canvas.watermark_spacing,
                ));
                let fp = hw.finish();
                let fonts_ptr = self.font_for(scale);
                let owner = self.owner;
                let fonts = unsafe { &*fonts_ptr };
                self.style_popover
                    .update(owner, rect, scale, 10.0, fp, fonts, |s, t| {
                        draw_style_popup(s, session, rect, scale, t);
                    });
            } else {
                self.style_popover.hide();
            }
        } else {
            self.style_popover.hide();
        }

        self.prepare_next(session, toolbar_was_shown);
    }

    /// 备好一个还没建的面板。截图一开始先备工具栏；其余的在工具栏出现之后的刷新里
    /// 每次备一个，不挤在同一帧里。
    fn prepare_next(&mut self, session: &CaptureSession, toolbar_was_shown: bool) {
        let next = if self.toolbar.hwnd.is_none() {
            &mut self.toolbar
        } else if toolbar_was_shown {
            let rest = [
                &mut self.style_bar,
                &mut self.toolbar_menu,
                &mut self.style_popover,
            ];
            match rest.into_iter().find(|p| p.hwnd.is_none()) {
                Some(p) => p,
                None => return,
            }
        } else {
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

fn monitor_scale_for_rect(session: &CaptureSession, rect: PhysicalRect) -> f32 {
    let center = PhysicalPoint::new(
        rect.x + rect.width as i32 / 2,
        rect.y + rect.height as i32 / 2,
    );
    session
        .monitors
        .iter()
        .find(|m| m.bounds.contains(center))
        .or_else(|| session.monitors.first())
        .map(|m| m.scale_factor().clamp(1.0, 3.0))
        .unwrap_or(1.0)
}

fn material_config_fingerprint() -> u64 {
    debug_hash(&active_config())
}

struct HashWriter(DefaultHasher);

impl HashWriter {
    fn new() -> Self {
        Self(DefaultHasher::new())
    }

    fn push<T: fmt::Debug>(&mut self, value: &T) {
        let _ = write!(self, "{value:?}|");
    }

    fn finish(self) -> u64 {
        self.0.finish()
    }
}

impl fmt::Write for HashWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}

fn debug_hash<T: fmt::Debug>(value: &T) -> u64 {
    let mut hw = HashWriter::new();
    hw.push(value);
    hw.finish()
}
