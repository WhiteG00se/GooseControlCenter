use std::mem::size_of;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::RI_KEY_BREAK;

use crate::hotkey::{Hotkey, pressed_modifiers};

/// Slightly longer than the longest key repeat delay of Windows.
const MAX_REPEAT_GAP_MS: u32 = 1100;
/// `WM_HOTKEY` and `WM_INPUT` of the same key press are at most this far apart.
const SAME_PRESS_MS: u32 = 150;

/// Sees the hotkey in games that block `WM_HOTKEY` while they are in front.
/// All times are message times.
#[derive(Default)]
pub struct RawHotkey {
    last_down: Option<u32>,
    last_trigger: Option<u32>,
}

impl RawHotkey {
    /// Starts or stops receiving `WM_INPUT` for the keyboard.
    pub fn listen(hwnd: HWND, enable: bool) {
        let keyboard = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: if enable { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if enable { hwnd } else { HWND::default() },
        };
        unsafe {
            let _ = RegisterRawInputDevices(&[keyboard], size_of::<RAWINPUTDEVICE>() as u32);
        }
    }

    /// Handles `WM_INPUT`. Returns true if the hotkey was just pressed.
    pub fn is_pressed(&mut self, lparam: LPARAM, hotkey: Hotkey, time: u32) -> bool {
        let Some((vk, released)) = read_key(lparam) else {
            return false;
        };
        vk == hotkey.vk
            && self.is_new_press(released, time)
            && pressed_modifiers() == hotkey.modifiers
    }

    /// False if the same key press already triggered through the other message.
    pub fn accept(&mut self, time: u32) -> bool {
        let is_new = self
            .last_trigger
            .is_none_or(|last| (time.wrapping_sub(last) as i32).unsigned_abs() > SAME_PRESS_MS);
        if is_new {
            self.last_trigger = Some(time);
        }
        is_new
    }

    fn is_new_press(&mut self, released: bool, time: u32) -> bool {
        if released {
            self.last_down = None;
            return false;
        }
        // The release can be missing, e.g. if an elevated window was in front.
        let last_down = self.last_down.replace(time);
        last_down.is_none_or(|last| time.wrapping_sub(last) > MAX_REPEAT_GAP_MS)
    }
}

/// The virtual key and whether it was released.
fn read_key(lparam: LPARAM) -> Option<(u16, bool)> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let read = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some((&raw mut input).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || read == 0 || input.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let key = unsafe { input.data.keyboard };
    Some((key.VKey, key.Flags as u32 & RI_KEY_BREAK != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_trigger_per_key_press() {
        let mut raw = RawHotkey::default();
        assert!(raw.is_new_press(false, 1000));
        assert!(raw.accept(1000));
        assert!(!raw.accept(1010), "WM_HOTKEY of the same press");
        assert!(!raw.is_new_press(false, 1500), "key repeat");
        assert!(!raw.is_new_press(false, 1530), "key repeat");
        assert!(!raw.is_new_press(true, 1600), "release");
        assert!(raw.is_new_press(false, 1700));
        assert!(raw.accept(1700));
        assert!(raw.is_new_press(false, 5000), "missed release");
    }
}
