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
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, HTCAPTION, HTCLIENT, IDC_ARROW, IDC_HAND,
    KillTimer, LoadCursorW, LoadIconW, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SC_MINIMIZE, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOZORDER, SW_MINIMIZE,
    SW_SHOW, SW_SHOWMINNOACTIVE, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE, WM_SYSCOMMAND,
    WM_TIMER, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_MINIMIZEBOX, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::dwm::{apply_frosted_glass, centered_origin, primary_monitor_dpi, work_area_for};
use super::pages::Page;
use super::renderer::GlassRenderer;
use super::state::{AppState, ClickOutcome, WINDOW_WIDTH_DIP};
use super::tray::{self, TrayCommand, WM_APP_TRAY};
use super::window_context::{
    CLASS_NAME, WM_APP_DEFERRED_REFRESH, WM_APP_RESTORE, WindowContext, apply_resize_outside_borrow,
    close, lparam_dip, minimize, restore, show_running_instance, window_size,
};
use crate::display::brightness::WM_APP_BRIGHTNESS;

const TIMER_REVERT_ID: usize = 1;

enum PostAction {
    None,
    Close,
    Minimize,
    Restore,
    TrayMenu,
    Resize { recenter: bool },
    StartCapture { resize: bool },
    EndCapture,
}

pub fn run_window(self_test: bool, autostart: bool) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let result = run_window_inner(self_test, autostart);

    unsafe {
        CoUninitialize();
    }
    result
}

fn run_window_inner(self_test: bool, autostart: bool) -> Result<(), String> {
    if !self_test && show_running_instance() {
        return Ok(());
    }
    let hinstance =
        unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW: {e}"))?;

    let app_icon = unsafe { LoadIconW(hinstance, PCWSTR(1 as *const u16)).unwrap_or_default() };
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        hIcon: app_icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    // The minimize box lets a click on the taskbar button minimize the window.
    let style = WS_POPUP | WS_MINIMIZEBOX;
    let ex_style = WS_EX_NOREDIRECTIONBITMAP;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            w!("Goose Control Center"),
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
    // Queried after creating the window, so a second start finds it right away.
    let state = AppState::new();

    apply_frosted_glass(hwnd);

    let dpi = primary_monitor_dpi(hwnd);
    let (w_px, h_px, viewport_h_dip) = window_size(&state, hwnd, dpi);

    if !self_test {
        let (x, y) = centered_origin(work_area_for(hwnd), w_px, h_px);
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
        in_tray: false,
        was_minimized: false,
        taskbar_created_msg: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    if !self_test {
        ctx.state.attach_window(hwnd.0 as isize);
        if let Err(e) = ctx.state.settings.refresh_autostart() {
            ctx.state.set_error(e);
        }
    }
    ctx.redraw(hwnd)?;

    let cell = Rc::new(RefCell::new(ctx));
    let cell_ptr = Rc::into_raw(cell.clone());
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cell_ptr as isize);
    }

    if self_test {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Ok(());
    }

    if autostart {
        minimize(hwnd, &cell, SW_SHOWMINNOACTIVE);
    } else {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }
    drop(cell);
    unsafe {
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
        tray::remove_icon(hwnd);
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
            WM_SYSCOMMAND
                if (wparam.0 & 0xFFF0) as u32 == SC_MINIMIZE
                    && ctx.state.settings.minimize_to_tray =>
            {
                post = PostAction::Minimize;
                handled_result = Some(LRESULT(0));
            }
            // Alt+F4 or closing from the taskbar.
            WM_CLOSE => {
                post = PostAction::Close;
                handled_result = Some(LRESULT(0));
            }
            WM_SIZE => {
                let minimized = wparam.0 as u32 == SIZE_MINIMIZED;
                if ctx.was_minimized && !minimized {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_APP_DEFERRED_REFRESH, WPARAM(0), LPARAM(0));
                    }
                }
                ctx.was_minimized = minimized;
            }
            WM_APP_TRAY => {
                match lparam.0 as u32 {
                    WM_LBUTTONUP => post = PostAction::Restore,
                    WM_RBUTTONUP => post = PostAction::TrayMenu,
                    _ => {}
                }
                handled_result = Some(LRESULT(0));
            }
            WM_APP_RESTORE => {
                post = PostAction::Restore;
                handled_result = Some(LRESULT(0));
            }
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
                    ClickOutcome::Minimize => {
                        ctx.state.hovered = None;
                        let _ = ctx.redraw(hwnd);
                        post = PostAction::Minimize;
                    }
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
                    } else if ctx.state.page != Page::Home {
                        ctx.state.open_page(Page::Home);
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
            _ if msg == ctx.taskbar_created_msg && ctx.in_tray => {
                tray::add_icon(hwnd);
            }
            _ => {}
        }
    }

    // Execute re-entrant Win32 calls only after the RefCell borrow is released.
    match post {
        PostAction::None => {}
        PostAction::Close => close(hwnd, cell),
        PostAction::Minimize => minimize(hwnd, cell, SW_MINIMIZE),
        PostAction::Restore => restore(hwnd, cell),
        PostAction::TrayMenu => match tray::show_menu(hwnd) {
            Some(TrayCommand::Open) => restore(hwnd, cell),
            Some(TrayCommand::Exit) => unsafe {
                let _ = DestroyWindow(hwnd);
            },
            None => {}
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
