#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod display;
mod hotkey;
mod raw_hotkey;
mod settings;
mod start_menu;
mod ui;

use display::DisplayBackend;
use display::brightness::read_brightness_sync;
use display::to_wide;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::PCWSTR;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--dump") {
        run_dump();
        return;
    }

    let self_test = args.iter().any(|a| a == "--self-test");
    let autostart = args.iter().any(|a| a == settings::AUTOSTART_ARG);
    if let Err(err) = ui::run(self_test, autostart) {
        if self_test {
            eprintln!("Goose Control Center error: {err}");
        } else {
            let title = to_wide("Goose Control Center");
            let body = to_wide(&format!("Failed to start:\n\n{err}"));
            unsafe {
                MessageBoxW(None, PCWSTR(body.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR);
            }
        }
        std::process::exit(1);
    }
}

fn run_dump() {
    let backend = DisplayBackend::new();
    println!("NVAPI available: {}", backend.has_nvapi());
    println!("VRR: {:?}", backend.query_vrr());
    for d in backend.enumerate_displays() {
        let brightness = read_brightness_sync(d.hmonitor, d.is_internal);
        println!(
            "[{}] {} ({}) {} primary={} cur={} @ {}Hz modes={} hdr={:?} vrr_supported={:?} dpi={:?} brightness={:?} color={:?}",
            d.index,
            d.friendly_name,
            d.gdi_name,
            d.connector,
            d.is_primary,
            d.current_resolution.label(),
            d.current_refresh_hz,
            d.modes.len(),
            d.hdr,
            d.vrr_supported,
            d.dpi,
            brightness,
            d.color,
        );
    }
}
