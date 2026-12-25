use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, HTCLIENT, HTCAPTION, IDC_ARROW, IDC_HAND,
    KillTimer, LoadCursorW, LoadIconW, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WM_APP, WM_CAPTURECHANGED, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
};
use windows::core::PCWSTR;

use super::dwm::{
    apply_frosted_glass, centered_origin, clamped_origin, primary_monitor_dpi, work_area_for,
};
use super::paint::{compute_content_height, paint};
use super::renderer::GlassRenderer;
use super::state::{AppState, ClickOutcome, WINDOW_WIDTH_DIP};
use crate::display::brightness::WM_APP_BRIGHTNESS;

const TIMER_REVERT_ID: usize = 1;
const WM_APP_DEFERRED_REFRESH: u32 = WM_APP + 11;

struct WindowContext {
    state: AppState,
    renderer: Option<GlassRenderer>,
    dpi: f32,
    viewport_h_dip: f32,
    tracking_mouse: bool,
}

impl WindowContext {
    fn compute_size(&self, hwnd: HWND) -> (i32, i32, f32) {
        let scale = self.dpi / 96.0;
        let wa = work_area_for(hwnd);
        let max_h_dip = (((wa.bottom - wa.top) as f32 / scale) - 24.0).max(280.0);
        let viewport_h_dip = compute_content_height(&self.state).min(max_h_dip);
        let w_px = (WINDOW_WIDTH_DIP * scale).round() as i32;
        let h_px = (viewport_h_dip * scale).round() as i32;
        (w_px, h_px, viewport_h_dip)
    }

    fn resize_renderer(&mut self, w_px: u32, h_px: u32, dpi: f32) {
        if let Some(r) = &mut self.renderer {
            if r.resize(w_px, h_px, dpi).is_err() {
                self.renderer = None;
            }
        }
    }

    fn redraw(&mut self, hwnd: HWND) -> Result<(), String> {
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

enum PostAction {
    None,
    Close,
    Resize { recenter: bool },
    StartCapture { resize: bool },
    EndCapture,
}

pub fn run_window(self_test: bool) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let result = run_window_inner(self_test);

    unsafe {
        CoUninitialize();
    }
    result
}

fn run_window_inner(self_test: bool) -> Result<(), String> {
    let hinstance =
        unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW: {e}"))?;
    let class_name: Vec<u16> = "GooseControlCenterWindow\0".encode_utf16().collect();
    let title: Vec<u16> = "Goose Control Center\0".encode_utf16().collect();

    let app_icon = unsafe { LoadIconW(hinstance, PCWSTR(1 as *const u16)).unwrap_or_default() };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        hIcon: app_icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let state = AppState::new();
    let style = WS_POPUP;
    let ex_style = WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            -32000,
            -32000,
            WINDOW_WIDTH_DIP as i32,
            500,
            None,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW: {e}"))?;

    apply_frosted_glass(hwnd);

    let dpi = primary_monitor_dpi(hwnd);
    let scale = dpi / 96.0;
    let wa = work_area_for(hwnd);
    let max_h_dip = (((wa.bottom - wa.top) as f32 / scale) - 24.0).max(280.0);
    let viewport_h_dip = compute_content_height(&state).min(max_h_dip);
    let w_px = (WINDOW_WIDTH_DIP * scale).round() as i32;
    let h_px = (viewport_h_dip * scale).round() as i32;

    if !self_test {
        let (x, y) = centered_origin(wa, w_px, h_px);
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, w_px, h_px, SWP_NOZORDER);
        }
    } else {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                w_px,
                h_px,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    let renderer = GlassRenderer::new(hwnd, w_px as u32, h_px as u32, dpi)?;
    let mut ctx = WindowContext {
        state,
        renderer: Some(renderer),
        dpi,
        viewport_h_dip,
        tracking_mouse: false,
    };
    if !self_test {
        ctx.state.attach_window(hwnd.0 as isize);
    }
    ctx.redraw(hwnd)?;

    let cell_ptr = Rc::into_raw(Rc::new(RefCell::new(ctx)));
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cell_ptr as isize);
    }

    if self_test {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Ok(());
    }

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_REVERT_ID, 250, None);
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    Ok(())
}

fn apply_resize_outside_borrow(hwnd: HWND, cell: &RefCell<WindowContext>, recenter: bool) {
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

fn lparam_dip(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = dpi / 96.0;
    (x_px / scale, y_px / scale)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCALCSIZE && wparam.0 != 0 {
        return LRESULT(0);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<WindowContext>;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_DESTROY {
        unsafe {
            let _ = KillTimer(hwnd, TIMER_REVERT_ID);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        let rc = unsafe { Rc::from_raw(ptr) };
        if let Ok(mut ctx) = rc.try_borrow_mut() {
            if ctx.state.pending_revert.is_some() {
                ctx.state.revert_pending_change();
            }
        }
        drop(rc);
        unsafe {
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }

    // Hold a strong Rc for the duration of this wnd_proc frame so nested WM_DESTROY cannot free it.
    let rc = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let cell = rc.as_ref();

    if msg == WM_DPICHANGED {
        let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96) as f32;
        let suggested = unsafe { &*(lparam.0 as *const RECT) };
        let (w_px, h_px) = {
            let Ok(mut ctx) = cell.try_borrow_mut() else {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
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
        return LRESULT(0);
    }

    let mut post = PostAction::None;
    let mut handled_result: Option<LRESULT> = None;

    {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            if matches!(msg, WM_DISPLAYCHANGE | WM_PAINT) {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
                }
            }
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        };

        match msg {
            WM_NCHITTEST => {
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut pt);
                }
                let scale = ctx.dpi / 96.0;
                let (x, y) = (pt.x as f32 / scale, pt.y as f32 / scale);
                let hit = if ctx.state.header_drag_rect.contains(x, y)
                    && ctx.state.open_dropdown.is_none()
                {
                    HTCAPTION
                } else {
                    HTCLIENT
                };
                handled_result = Some(LRESULT(hit as isize));
            }
            WM_PAINT => {
                let _ = ctx.redraw(hwnd);
                unsafe {
                    let _ = ValidateRect(hwnd, None);
                }
                handled_result = Some(LRESULT(0));
            }
            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                    let cursor = if ctx.state.hovered.is_some() || ctx.state.dragging_brightness {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    };
                    unsafe {
                        if let Ok(hcur) = LoadCursorW(None, cursor) {
                            SetCursor(hcur);
                        }
                    }
                    handled_result = Some(LRESULT(1));
                }
            }
            WM_MOUSEMOVE => {
                if !ctx.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    ctx.tracking_mouse = true;
                }
                let (x, y) = lparam_dip(lparam, ctx.dpi);
                if ctx.state.dragging_brightness {
                    ctx.state.update_brightness_from_x(x);
                    let _ = ctx.redraw(hwnd);
                } else {
                    let next_hover = ctx.state.hit_test(x, y);
                    if next_hover != ctx.state.hovered {
                        ctx.state.hovered = next_hover;
                        let _ = ctx.redraw(hwnd);
                    }
                }
                handled_result = Some(LRESULT(0));
            }
            WM_MOUSELEAVE => {
                ctx.tracking_mouse = false;
                if ctx.state.hovered.take().is_some() {
                    let _ = ctx.redraw(hwnd);
                }
                handled_result = Some(LRESULT(0));
            }
            WM_CAPTURECHANGED => {
                if ctx.state.dragging_brightness {
                    ctx.state.dragging_brightness = false;
                    let _ = ctx.redraw(hwnd);
                }
                handled_result = Some(LRESULT(0));
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_dip(lparam, ctx.dpi);
                let prev_revert = ctx.state.pending_revert.is_some();
                let prev_err = ctx.state.error_text.is_some();
                match ctx.state.handle_click(x, y) {
                    ClickOutcome::Close => post = PostAction::Close,
                    ClickOutcome::StartDrag => {
                        let resize = prev_err != ctx.state.error_text.is_some();
                        if !resize {
                            let _ = ctx.redraw(hwnd);
                        }
                        post = PostAction::StartCapture { resize };
                    }
                    ClickOutcome::Resize => {
                        post = PostAction::Resize { recenter: false };
                    }
                    ClickOutcome::Repaint => {
                        if prev_revert != ctx.state.pending_revert.is_some()
                            || prev_err != ctx.state.error_text.is_some()
                        {
                            post = PostAction::Resize { recenter: false };
                        } else {
                            let _ = ctx.redraw(hwnd);
                        }
                    }
                    ClickOutcome::None => {}
                }
                handled_result = Some(LRESULT(0));
            }
            WM_LBUTTONUP => {
                if ctx.state.dragging_brightness {
                    ctx.state.dragging_brightness = false;
                    let _ = ctx.redraw(hwnd);
                    post = PostAction::EndCapture;
                }
                handled_result = Some(LRESULT(0));
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if ctx.state.handle_scroll(delta) {
                    let _ = ctx.redraw(hwnd);
                }
                handled_result = Some(LRESULT(0));
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_ESCAPE.0 {
                    if ctx.state.open_dropdown.is_some() {
                        ctx.state.open_dropdown = None;
                        let _ = ctx.redraw(hwnd);
                    } else if ctx.state.pending_revert.is_some() {
                        ctx.state.revert_pending_change();
                        post = PostAction::Resize { recenter: false };
                    } else {
                        post = PostAction::Close;
                    }
                } else if vk == VK_RETURN.0 && ctx.state.pending_revert.is_some() {
                    ctx.state.keep_pending_change();
                    post = PostAction::Resize { recenter: false };
                }
                handled_result = Some(LRESULT(0));
            }
            WM_TIMER => {
                if wparam.0 == TIMER_REVERT_ID {
                    let had_revert = ctx.state.pending_revert.is_some();
                    let prev_err = ctx.state.error_text.is_some();
                    if ctx.state.tick_revert_timer() {
                        if (had_revert && ctx.state.pending_revert.is_none())
                            || prev_err != ctx.state.error_text.is_some()
                        {
                            post = PostAction::Resize { recenter: false };
                        } else {
                            let _ = ctx.redraw(hwnd);
                        }
                    }
                }
                handled_result = Some(LRESULT(0));
            }
            WM_APP_BRIGHTNESS => {
                let prev_err = ctx.state.error_text.is_some();
                if ctx.state.poll_brightness_events() {
                    if prev_err != ctx.state.error_text.is_some() {
                        post = PostAction::Resize { recenter: false };
                    } else {
                        let _ = ctx.redraw(hwnd);
                    }
                }
                handled_result = Some(LRESULT(0));
            }
            WM_DISPLAYCHANGE | WM_APP_DEFERRED_REFRESH => {
                ctx.state.refresh_all();
                post = PostAction::Resize { recenter: false };
                handled_result = Some(LRESULT(0));
            }
            _ => {}
        }
    }

    // Execute re-entrant Win32 calls only after the RefCell borrow is released.
    match post {
        PostAction::None => {}
        PostAction::Close => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        PostAction::Resize { recenter } => apply_resize_outside_borrow(hwnd, cell, recenter),
        PostAction::StartCapture { resize } => {
            if resize {
                apply_resize_outside_borrow(hwnd, cell, false);
            }
            unsafe {
                SetCapture(hwnd);
            }
        }
        PostAction::EndCapture => unsafe {
            let _ = ReleaseCapture();
        },
    }

    match handled_result {
        Some(res) => res,
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
