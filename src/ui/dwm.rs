use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

const DWMSBT_NONE: u32 = 1; // Opaque dark surface (independent of windows behind)
// COLORREF is 0x00BBGGRR: subtle dark glass rim rgb(38, 42, 50)
const GLASS_BORDER_COLORREF: u32 = 0x0032_2A26;

pub fn apply_frosted_glass(hwnd: HWND) {
    unsafe {
        let dark: u32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
        let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const DWM_WINDOW_CORNER_PREFERENCE as *const c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let backdrop: u32 = DWMSBT_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
        let border: u32 = GLASS_BORDER_COLORREF;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MonitorSnapshot {
    pub hmon: isize,
    pub size: (i32, i32),
    pub dpi: u32,
}

pub fn primary_monitor_dpi(hwnd: HWND) -> f32 {
    let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    monitor_dpi(hmon, hwnd)
}

pub fn monitor_dpi(hmon: HMONITOR, hwnd: HWND) -> f32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    if !hmon.0.is_null()
        && unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
        && dpi_x >= 96
    {
        return dpi_x as f32;
    }
    window_dpi(hwnd)
}

pub fn window_dpi(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32
}

pub fn monitor_for_window(hwnd: HWND) -> HMONITOR {
    unsafe {
        let m = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        if m.0.is_null() {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            m
        }
    }
}

pub fn monitor_info(hmon: HMONITOR) -> Option<MONITORINFO> {
    if hmon.0.is_null() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        Some(mi)
    } else {
        None
    }
}

pub fn rect_size(r: RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

pub fn fallback_monitor_info() -> MONITORINFO {
    let rc = RECT {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 800,
    };
    MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: rc,
        rcWork: rc,
        dwFlags: 0,
    }
}

pub fn monitor_snapshot(hwnd: HWND) -> Option<MonitorSnapshot> {
    let hmon = monitor_for_window(hwnd);
    let mi = monitor_info(hmon)?;
    Some(MonitorSnapshot {
        hmon: hmon.0 as isize,
        size: rect_size(mi.rcMonitor),
        dpi: monitor_dpi(hmon, hwnd) as u32,
    })
}

pub fn work_area_for(hwnd: HWND) -> RECT {
    monitor_info(monitor_for_window(hwnd))
        .unwrap_or_else(fallback_monitor_info)
        .rcWork
}

pub fn centered_origin(wa: RECT, width_px: i32, height_px: i32) -> (i32, i32) {
    let x = (wa.left + ((wa.right - wa.left) - width_px) / 2).max(wa.left);
    let y = (wa.top + ((wa.bottom - wa.top) - height_px) / 2).max(wa.top);
    (x, y)
}

pub fn clamped_origin(hwnd: HWND, wa: RECT, width_px: i32, height_px: i32) -> (i32, i32) {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
        let max_x = (wa.right - width_px).max(wa.left);
        let max_y = (wa.bottom - height_px).max(wa.top);
        (r.left.clamp(wa.left, max_x), r.top.clamp(wa.top, max_y))
    } else {
        centered_origin(wa, width_px, height_px)
    }
}
