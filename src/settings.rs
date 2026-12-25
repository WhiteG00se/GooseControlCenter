use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
};
use windows::core::PCWSTR;

use crate::display::to_wide;
use crate::hotkey::Hotkey;

/// Passed by the Windows autostart entry, so the app starts in the tray.
pub const AUTOSTART_ARG: &str = "--autostart";

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "GooseControlCenter";
const KEY_START_WITH_WINDOWS: &str = "start_with_windows";
const KEY_FOCUS_MODE: &str = "focus_mode";
const KEY_DISPLAY_HOTKEY: &str = "display_config_hotkey";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    pub start_with_windows: bool,
    pub focus_mode: bool,
    /// Opens Display Config in focus mode.
    pub display_hotkey: Option<Hotkey>,
}

impl Settings {
    /// Missing or unreadable settings fall back to the defaults.
    pub fn load() -> Self {
        settings_path()
            .and_then(|p| std::fs::read_to_string(p).map_err(|e| e.to_string()))
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Saves `next` and updates the Windows autostart entry if it changed.
    pub fn change_to(&mut self, next: Self) -> Result<(), String> {
        next.save()?;
        if next.start_with_windows != self.start_with_windows {
            if let Err(e) = write_autostart(next.start_with_windows) {
                let _ = self.save();
                return Err(e);
            }
        }
        *self = next;
        Ok(())
    }

    /// Points an enabled autostart entry at this exe, in case it was moved.
    pub fn refresh_autostart(&self) -> Result<(), String> {
        if self.start_with_windows {
            write_autostart(true)?;
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let path = settings_path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create userdata: {e}"))?;
        }
        std::fs::write(path, self.serialize()).map_err(|e| format!("Failed to save settings: {e}"))
    }

    fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let on = value.trim() == "true";
            match key.trim() {
                KEY_START_WITH_WINDOWS => out.start_with_windows = on,
                KEY_FOCUS_MODE => out.focus_mode = on,
                KEY_DISPLAY_HOTKEY => out.display_hotkey = Hotkey::parse(value),
                _ => {}
            }
        }
        out
    }

    fn serialize(&self) -> String {
        format!(
            "{KEY_START_WITH_WINDOWS}={}\n{KEY_FOCUS_MODE}={}\n{KEY_DISPLAY_HOTKEY}={}\n",
            self.start_with_windows,
            self.focus_mode,
            self.display_hotkey.map(Hotkey::serialize).unwrap_or_default()
        )
    }
}

/// Uses `userdata` next to the exe, or the repo's one when run from `build\main`.
fn settings_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed to locate the exe: {e}"))?;
    let candidates: Vec<PathBuf> =
        exe.ancestors().skip(1).take(3).map(|dir| dir.join("userdata")).collect();
    candidates
        .iter()
        .find(|dir| dir.is_dir())
        .or(candidates.first())
        .map(|dir| dir.join("settings.ini"))
        .ok_or_else(|| "Failed to locate userdata".to_string())
}

fn write_autostart(enabled: bool) -> Result<(), String> {
    let key = to_wide(RUN_KEY);
    let name = to_wide(RUN_VALUE);
    let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
    let result: WIN32_ERROR = if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("Failed to locate the exe: {e}"))?;
        let command = to_wide(&format!("\"{}\" {AUTOSTART_ARG}", exe.display()));
        let bytes = (command.len() * size_of::<u16>()) as u32;
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(command.as_ptr().cast()), bytes)
        }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) } {
            ERROR_FILE_NOT_FOUND => WIN32_ERROR(0),
            other => other,
        }
    };
    result.ok().map_err(|e| format!("Failed to update Windows autostart: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            start_with_windows: true,
            focus_mode: false,
            display_hotkey: Hotkey::new(0, 0x78),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse(&Settings::default().serialize()), Settings::default());
        assert_eq!(
            Settings::parse("junk\nfocus_mode = true\r\n"),
            Settings { focus_mode: true, ..Settings::default() }
        );
    }
}
