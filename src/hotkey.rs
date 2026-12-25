use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC_EX, MOD_ALT, MOD_CONTROL,
    MOD_SHIFT, MOD_WIN, MapVirtualKeyW, VIRTUAL_KEY, VK_CONTROL, VK_F4, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};

const MODIFIER_NAMES: [(HOT_KEY_MODIFIERS, &str); 4] =
    [(MOD_WIN, "Win"), (MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")];

/// A global key combination. Stored as `<modifier flags>,<virtual key>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u16,
}

impl Hotkey {
    /// `None` for keys that can't be bound, or that would break normal typing.
    pub fn new(modifiers: u32, vk: u16) -> Option<Self> {
        let is_modifier_or_lock =
            matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0xA0..=0xA5);
        let is_reserved = matches!(vk, 0 | 0xE5 | 0xFF..)
            || (modifiers == MOD_ALT.0 && vk == VK_F4.0);
        // Pause, F1-F24, scroll lock, browser and media keys.
        let works_alone = matches!(vk, 0x13 | 0x70..=0x87 | 0x91 | 0xA6..=0xB7);
        let has_modifier = modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN).0 != 0;
        (!is_modifier_or_lock && !is_reserved && (works_alone || has_modifier))
            .then_some(Self { modifiers, vk })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (modifiers, vk) = text.split_once(',')?;
        Self::new(modifiers.trim().parse().ok()?, vk.trim().parse().ok()?)
    }

    pub fn serialize(self) -> String {
        format!("{},{}", self.modifiers, self.vk)
    }

    pub fn label(self) -> String {
        let mut parts: Vec<String> = MODIFIER_NAMES
            .iter()
            .filter(|(flag, _)| self.modifiers & flag.0 != 0)
            .map(|(_, name)| name.to_string())
            .collect();
        parts.push(key_name(self.vk));
        parts.join(" + ")
    }
}

pub fn pressed_modifiers() -> u32 {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) } < 0;
    [
        (MOD_CONTROL, down(VK_CONTROL)),
        (MOD_ALT, down(VK_MENU)),
        (MOD_SHIFT, down(VK_SHIFT)),
        (MOD_WIN, down(VK_LWIN) || down(VK_RWIN)),
    ]
    .iter()
    .filter(|(_, pressed)| *pressed)
    .fold(0, |flags, (flag, _)| flags | flag.0)
}

fn key_name(vk: u16) -> String {
    match vk {
        0x13 => return "Pause".to_string(),
        0x30..=0x39 | 0x41..=0x5A => return char::from(vk as u8).to_string(),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        _ => {}
    }
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
    let extended = (scan >> 8 == 0xE0) as u32;
    let mut buf = [0u16; 64];
    let len = unsafe { GetKeyNameTextW((((scan & 0xFF) << 16) | (extended << 24)) as i32, &mut buf) };
    if scan == 0 || len <= 0 {
        return format!("Key {vk}");
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_rules_and_round_trip() {
        let ctrl_alt_d = Hotkey::new((MOD_CONTROL | MOD_ALT).0, 0x44).unwrap();
        assert_eq!(ctrl_alt_d.label(), "Ctrl + Alt + D");
        assert_eq!(Hotkey::parse(&ctrl_alt_d.serialize()), Some(ctrl_alt_d));
        assert!(Hotkey::new(0, 0x78).is_some(), "F9 alone");
        assert!(Hotkey::new(0, 0x44).is_none(), "D alone");
        assert!(Hotkey::new(MOD_SHIFT.0, 0x44).is_none(), "Shift + D");
        assert!(Hotkey::new(MOD_CONTROL.0, VK_CONTROL.0).is_none(), "Ctrl alone");
        assert!(Hotkey::new(MOD_ALT.0, VK_F4.0).is_none(), "Alt + F4");
    }
}
