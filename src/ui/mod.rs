mod display_actions;
mod dwm;
mod icon;
mod keyboard;
mod pages;
pub mod paint;
pub mod renderer;
pub mod state;
mod tray;
pub mod widgets;
pub mod window;
mod window_context;

pub fn run(self_test: bool, autostart: bool) -> Result<(), String> {
    window::run_window(self_test, autostart)
}
