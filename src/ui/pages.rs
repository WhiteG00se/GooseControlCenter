use super::paint::{CARD_GAP, CARD_PAD, PAD, ROW_GAP, card_height};
use super::renderer::{Align, GlassRenderer, TextStyle};
use super::state::{AppState, WINDOW_WIDTH_DIP};
use super::widgets::{
    CARD_BG, CARD_BORDER, CTRL_HOVER, HitId, HitZone, ROW_H, Rect, TEXT_PRIMARY, TEXT_SECONDARY,
    draw_pill, draw_toggle_row,
};
use crate::hotkey::Hotkey;

const FOLDER_H: f32 = 48.0;
const FOLDERS: [Page; 2] = [Page::Display, Page::Settings];
const SETTINGS_ROWS: usize = 2;
const CARD_W: f32 = WINDOW_WIDTH_DIP - PAD * 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Display,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Home => "Goose Control Center",
            Page::Display => "Display Config",
            Page::Settings => "Settings",
        }
    }
}

pub fn home_height() -> f32 {
    let n = FOLDERS.len() as f32;
    n * FOLDER_H + (n - 1.0) * CARD_GAP
}

pub fn draw_home(r: &GlassRenderer, state: &mut AppState, mut y: f32) {
    for page in FOLDERS {
        let id = HitId::OpenPage(page);
        let rect = Rect::new(PAD, y, CARD_W, FOLDER_H);
        let bg = if state.hovered == Some(id) { CTRL_HOVER } else { CARD_BG };
        r.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 14.0, bg);
        r.stroke_round_rect(rect.x, rect.y, rect.w, rect.h, 14.0, 1.0, CARD_BORDER);
        r.draw_text(page.title(), rect.x + CARD_PAD, y, rect.w - 60.0, FOLDER_H, TextStyle::BodyMedium, Align::Left, TEXT_PRIMARY);
        let (cx, cy) = (rect.x + rect.w - 22.0, y + FOLDER_H * 0.5);
        r.draw_line(cx - 2.5, cy - 5.0, cx + 2.5, cy, 1.5, TEXT_SECONDARY);
        r.draw_line(cx + 2.5, cy, cx - 2.5, cy + 5.0, 1.5, TEXT_SECONDARY);
        state.hit_zones.push(HitZone { id, rect, enabled: true });
        y += FOLDER_H + CARD_GAP;
    }
}

pub fn settings_height() -> f32 {
    card_height(SETTINGS_ROWS)
}

pub fn draw_settings(r: &GlassRenderer, state: &mut AppState, y: f32) {
    let card_h = settings_height();
    r.fill_round_rect(PAD, y, CARD_W, card_h, 14.0, CARD_BG);
    r.stroke_round_rect(PAD, y, CARD_W, card_h, 14.0, 1.0, CARD_BORDER);

    let label_w = 220.0;
    let cx = PAD + CARD_PAD;
    let ctrl_x = cx + label_w;
    let ctrl_w = CARD_W - CARD_PAD * 2.0 - label_w;
    let hov = state.hovered;
    let mut ry = y + CARD_PAD;

    r.draw_text("Start With Windows", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let on = state.settings.start_with_windows;
    let hint = if on { "On" } else { "Off" };
    draw_toggle_row(r, hov, &mut state.hit_zones, ctrl_x, ry, ctrl_w, hint, on, true, HitId::StartWithWindowsToggle);
    ry += ROW_H + ROW_GAP;

    r.draw_text("Display Config Hotkey", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let recording = state.recording_hotkey;
    let label = if recording {
        "Press keys (Esc: cancel, Del: clear)".to_string()
    } else {
        state.settings.display_hotkey.map_or_else(|| "Not set".to_string(), Hotkey::label)
    };
    let rect = Rect::new(ctrl_x, ry + 2.0, ctrl_w, ROW_H - 4.0);
    draw_pill(r, hov, &mut state.hit_zones, rect, &label, recording, true, HitId::HotkeyButton);
}
