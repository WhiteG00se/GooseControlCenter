use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyWindow, FindWindowW, GetWindowThreadProcessId, IsIconic, PostMessageW,
    SHOW_WINDOW_CMD, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, SetWindowPos, ShowWindow, WM_APP,
};
use windows::core::{PCWSTR, w};

use super::dwm::{centered_origin, clamped_origin, work_area_for};
use super::paint::{compute_content_height, paint};
use super::renderer::GlassRenderer;
use super::state::{AppState, WINDOW_WIDTH_DIP};
use super::tray;

pub const WM_APP_DEFERRED_REFRESH: u32 = WM_APP + 11;
/// Sent by a second app start, so the running window shows up instead.
pub const WM_APP_RESTORE: u32 = WM_APP + 13;
pub const CLASS_NAME: PCWSTR = w!("GooseControlCenterWindow");

pub struct WindowContext {
    pub state: AppState,
    pub renderer: Option<GlassRenderer>,
    pub dpi: f32,
    pub viewport_h_dip: f32,
    pub tracking_mouse: bool,
    pub in_tray: bool,
    pub was_minimized: bool,
    /// Broadcast when Explorer (re)starts and tray icons must be added again.
    pub taskbar_created_msg: u32,
}

impl WindowContext {
    pub fn compute_size(&self, hwnd: HWND) -> (i32, i32, f32) {
        window_size(&self.state, hwnd, self.dpi)
    }

    pub fn resize_renderer(&mut self, w_px: u32, h_px: u32, dpi: f32) {
        if let Some(r) = &mut self.renderer {
            if r.resize(w_px, h_px, dpi).is_err() {
                self.renderer = None;
            }
        }
    }

    pub fn redraw(&mut self, hwnd: HWND) -> Result<(), String> {
        if let Some(r) = &self.renderer {
            if paint(r, &mut self.state, self.viewport_h_dip).is_ok() {
                return Ok(());
            }
        }
        // Release the previous IDCompositionTarget before creating a replacement.
        self.renderer = None;
        let (w_px, h_px, _) = self.compute_size(hwnd);
        let rebuilt = GlassRenderer::new(hwnd, w_px as u32, h_px as u32, self.dpi)?;
        let res = paint(&rebuilt, &mut self.state, self.viewport_h_dip);
        self.renderer = Some(rebuilt);
        res
    }
}

/// Width and height in pixels, and the height in DIPs.
pub fn window_size(state: &AppState, hwnd: HWND, dpi: f32) -> (i32, i32, f32) {
    let scale = dpi / 96.0;
    let wa = work_area_for(hwnd);
    let max_h_dip = (((wa.bottom - wa.top) as f32 / scale) - 24.0).max(280.0);
    let viewport_h_dip = compute_content_height(state).min(max_h_dip);
    let w_px = (WINDOW_WIDTH_DIP * scale).round() as i32;
    let h_px = (viewport_h_dip * scale).round() as i32;
    (w_px, h_px, viewport_h_dip)
}

/// Asks an already running app to show its window.
pub fn show_running_instance() -> bool {
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS_NAME, None) else {
            return false;
        };
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(hwnd, WM_APP_RESTORE, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Hides the window in the tray if that setting is on, else minimizes it to the taskbar.
pub fn minimize(hwnd: HWND, cell: &RefCell<WindowContext>, taskbar_cmd: SHOW_WINDOW_CMD) {
    let to_tray = {
        let mut ctx = cell.borrow_mut();
        ctx.in_tray = ctx.state.settings.minimize_to_tray && tray::add_icon(hwnd);
        ctx.in_tray
    };
    unsafe {
        let _ = ShowWindow(hwnd, if to_tray { SW_HIDE } else { taskbar_cmd });
    }
}

/// Quits, or only hides the window when closing to the tray is on.
pub fn close(hwnd: HWND, cell: &RefCell<WindowContext>) {
    if cell.borrow().state.settings.minimize_to_tray {
        minimize(hwnd, cell, SW_MINIMIZE);
    } else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn restore(hwnd: HWND, cell: &RefCell<WindowContext>) {
    if std::mem::take(&mut cell.borrow_mut().in_tray) {
        tray::remove_icon(hwnd);
    }
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
        // Display settings may have changed while the window was hidden.
        let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
    }
}

pub fn apply_resize_outside_borrow(hwnd: HWND, cell: &RefCell<WindowContext>, recenter: bool) {
    // A minimized window has no usable position; restoring it triggers a refresh.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return;
    }
    let (w_px, h_px, viewport_h_dip, dpi) = {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            return;
        };
        let (w_px, h_px, vp) = ctx.compute_size(hwnd);
        ctx.viewport_h_dip = vp;
        (w_px, h_px, vp, ctx.dpi)
    };
    let wa = work_area_for(hwnd);
    let (x, y) = if recenter {
        centered_origin(wa, w_px, h_px)
    } else {
        clamped_origin(hwnd, wa, w_px, h_px)
    };
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    if let Ok(mut ctx) = cell.try_borrow_mut() {
        ctx.viewport_h_dip = viewport_h_dip;
        ctx.resize_renderer(w_px as u32, h_px as u32, dpi);
        let _ = ctx.redraw(hwnd);
    }
}

pub fn lparam_dip(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = dpi / 96.0;
    (x_px / scale, y_px / scale)
}
