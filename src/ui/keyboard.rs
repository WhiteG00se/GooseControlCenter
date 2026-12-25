use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DELETE, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT};

use super::pages::Page;
use super::state::{AppState, ClickOutcome};
use crate::hotkey::Hotkey;
use crate::settings::Settings;

impl AppState {
    /// `is_repeat`: the key was already down, e.g. held since before the window got focus.
    pub fn handle_key(&mut self, vk: u16, modifiers: u32, is_repeat: bool) -> ClickOutcome {
        let is_arrow = vk == VK_LEFT.0 || vk == VK_RIGHT.0;
        if is_arrow && !self.recording_hotkey {
            if self.page != Page::Display || self.open_dropdown.is_some() {
                return ClickOutcome::None;
            }
            self.step_brightness(vk == VK_RIGHT.0);
            return ClickOutcome::Repaint;
        }
        if is_repeat {
            return ClickOutcome::None;
        }
        if self.recording_hotkey {
            return self.record_hotkey(vk, modifiers);
        }
        let is_escape = vk == VK_ESCAPE.0;
        if !is_escape && vk != VK_RETURN.0 {
            return ClickOutcome::None;
        }
        if self.open_dropdown.take().is_some() {
            return ClickOutcome::Repaint;
        }
        if self.pending_revert.is_some() {
            if is_escape {
                self.revert_pending_change();
            } else {
                self.keep_pending_change();
            }
            return ClickOutcome::Resize;
        }
        if self.focus_mode {
            return ClickOutcome::Minimize;
        }
        if !is_escape {
            return ClickOutcome::None;
        }
        if self.page == Page::Home {
            return ClickOutcome::Minimize;
        }
        self.open_page(Page::Home);
        ClickOutcome::Resize
    }

    fn record_hotkey(&mut self, vk: u16, modifiers: u32) -> ClickOutcome {
        let next = if modifiers == 0 && vk == VK_ESCAPE.0 {
            self.settings.display_hotkey
        } else if modifiers == 0 && (vk == VK_DELETE.0 || vk == VK_BACK.0) {
            None
        } else if let Some(hotkey) = Hotkey::new(modifiers, vk) {
            Some(hotkey)
        } else {
            return ClickOutcome::None;
        };
        self.recording_hotkey = false;
        if next != self.settings.display_hotkey {
            self.replaced_hotkey = Some(self.settings.display_hotkey);
            self.change_settings(Settings { display_hotkey: next, ..self.settings });
        }
        ClickOutcome::Resize
    }
}
