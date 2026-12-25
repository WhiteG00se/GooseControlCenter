use std::cell::RefCell;
use std::mem::size_of;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, INPUT, INPUT_MOUSE, MOD_NOREPEAT, RegisterHotKey, SendInput,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, PostMessageW, SW_HIDE,
    SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP, WS_EX_TOOLWINDOW,
};
use windows::core::{PCWSTR, w};

use super::dwm::{centered_origin, clamped_origin, window_dpi, work_area_for};
use super::pages::Page;
use super::paint::{compute_content_height, paint};
use super::renderer::GlassRenderer;
use super::state::{AppState, WINDOW_WIDTH_DIP};
use crate::hotkey::Hotkey;
use crate::raw_hotkey::RawHotkey;
use crate::settings::Settings;

pub const WM_APP_DEFERRED_REFRESH: u32 = WM_APP + 11;
/// Sent by a second app start, so the running window shows up instead.
pub const WM_APP_RESTORE: u32 = WM_APP + 13;
/// Posted when the window loses activation.
pub const WM_APP_DEACTIVATED: u32 = WM_APP + 14;
/// Posted after every size change, including ones made by Windows.
pub const WM_APP_RESIZED: u32 = WM_APP + 15;
pub const CLASS_NAME: PCWSTR = w!("GooseControlCenterWindow");

const HOTKEY_ID: i32 = 1;

pub struct WindowContext {
    pub state: AppState,
    pub renderer: Option<GlassRenderer>,
    pub dpi: f32,
    pub viewport_h_dip: f32,
    pub tracking_mouse: bool,
    /// The window is hidden; the tray icon itself is always there.
    pub in_tray: bool,
    pub tray_icon_added: bool,
    /// The hotkey last passed to Windows, even if that failed.
    pub applied_hotkey: Option<Hotkey>,
    pub raw_hotkey: RawHotkey,
    pub was_minimized: bool,
    /// Broadcast when Explorer (re)starts and tray icons must be added again.
    pub taskbar_created_msg: u32,
}

impl WindowContext {
    pub fn compute_size(&self, hwnd: HWND) -> (i32, i32, f32) {
        window_size(&self.state, hwnd, self.dpi)
    }

    /// Registers the configured hotkey, or none while recording a new one.
    /// Returns true if that failed and an error was set.
    pub fn sync_hotkey(&mut self, hwnd: HWND) -> bool {
        let wanted =
            if self.state.recording_hotkey { None } else { self.state.settings.display_hotkey };
        if wanted == self.applied_hotkey {
            return false;
        }
        // Wait for the release of a just recorded key, so it doesn't trigger right away.
        if wanted.is_some_and(|key| unsafe { GetAsyncKeyState(key.vk as i32) } < 0) {
            return false;
        }
        unsafe {
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        }
        RawHotkey::listen(hwnd, false);
        self.applied_hotkey = wanted;
        if self.state.recording_hotkey {
            return false;
        }
        let replaced = self.state.replaced_hotkey.take();
        let Some(key) = wanted else {
            return false;
        };
        let modifiers = HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT;
        let failed = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, modifiers, key.vk as u32) }.is_err();
        if !failed {
            RawHotkey::listen(hwnd, true);
        } else {
            if let Some(display_hotkey) = replaced {
                self.state.change_settings(Settings { display_hotkey, ..self.state.settings });
            }
            self.state.set_error(format!("{} is already used by Windows or another app", key.label()));
        }
        failed
    }

    /// Windows can restore the previous window size after a display scale change.
    pub fn has_wrong_size(&self, hwnd: HWND) -> bool {
        let mut rect = RECT::default();
        if unsafe { IsIconic(hwnd) }.as_bool() || unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return false;
        }
        let (w_px, h_px, _) = window_size(&self.state, hwnd, window_dpi(hwnd));
        (rect.right - rect.left, rect.bottom - rect.top) != (w_px, h_px)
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

/// Hides the window in the tray.
pub fn minimize(hwnd: HWND, cell: &RefCell<WindowContext>) {
    {
        let mut ctx = cell.borrow_mut();
        ctx.in_tray = true;
        ctx.state.hovered = None;
        ctx.state.open_dropdown = None;
        ctx.state.recording_hotkey = false;
        let _ = ctx.redraw(hwnd);
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn restore(hwnd: HWND, cell: &RefCell<WindowContext>) {
    show(hwnd, cell);
    // Display settings may have changed while the window was hidden.
    unsafe {
        let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
    }
}

/// Brings up Display Config, or hides it if it's already in front.
pub fn toggle_by_hotkey(hwnd: HWND, cell: &RefCell<WindowContext>) {
    let in_front = {
        let ctx = cell.borrow();
        let s = &ctx.state;
        !ctx.in_tray
            && s.page == Page::Display
            && s.pending_revert.is_none()
            && unsafe { GetForegroundWindow() } == hwnd
    };
    if in_front {
        minimize(hwnd, cell);
        return;
    }
    cell.borrow_mut().state.open_page(Page::Display);
    apply_resize_outside_borrow(hwnd, cell, false);
    // Windows only lets the app that received the last input come to the front.
    let no_movement = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    unsafe {
        SendInput(&[no_movement], size_of::<INPUT>() as i32);
    }
    restore(hwnd, cell);
}

/// Shows and activates the window with the taskbar button and z-order of the current mode.
pub fn show(hwnd: HWND, cell: &RefCell<WindowContext>) {
    let focus_mode = {
        let mut ctx = cell.borrow_mut();
        ctx.in_tray = false;
        ctx.state.focus_mode
    };
    unsafe {
        let tool = WS_EX_TOOLWINDOW.0 as isize;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if focus_mode { ex_style | tool } else { ex_style & !tool };
        if next != ex_style {
            // The taskbar only picks up this style while the window is hidden.
            let _ = ShowWindow(hwnd, SW_HIDE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
        let z_order = if focus_mode { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(hwnd, z_order, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn apply_dpi_change(hwnd: HWND, cell: &RefCell<WindowContext>, new_dpi: f32, suggested: &RECT) {
    let (w_px, h_px) = {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
            }
            return;
        };
        ctx.dpi = new_dpi;
        let (w_px, h_px, vp) = ctx.compute_size(hwnd);
        ctx.viewport_h_dip = vp;
        (w_px, h_px)
    };
    let wa = work_area_for(hwnd);
    let max_x = (wa.right - w_px).max(wa.left);
    let max_y = (wa.bottom - h_px).max(wa.top);
    let x = suggested.left.clamp(wa.left, max_x);
    let y = suggested.top.clamp(wa.top, max_y);
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    if let Ok(mut ctx) = cell.try_borrow_mut() {
        ctx.resize_renderer(w_px as u32, h_px as u32, new_dpi);
        let _ = ctx.redraw(hwnd);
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
        // Changing the scale in the app can send WM_DPICHANGED while the state is borrowed.
        ctx.dpi = window_dpi(hwnd);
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
