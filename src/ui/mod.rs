mod dwm;
mod icon;
pub mod paint;
pub mod renderer;
pub mod state;
pub mod widgets;
pub mod window;

pub fn run(self_test: bool) -> Result<(), String> {
    window::run_window(self_test)
}
