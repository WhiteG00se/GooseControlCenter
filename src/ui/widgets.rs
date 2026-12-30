use super::pages::Page;
use super::renderer::{Align, GlassRenderer, Rgba, TextStyle};
use crate::display::DisplayInfo;

pub const ROW_H: f32 = 34.0;
pub const DROPDOWN_MAX_VISIBLE: usize = 6;
pub const DROPDOWN_ITEM_H: f32 = 30.0;

// Opaque dark frosted-glass palette (consistent regardless of background window).
pub const WINDOW_BG: Rgba = Rgba::new(13, 14, 18, 1.0);
pub const WINDOW_FROST_TOP: Rgba = Rgba::new(120, 155, 210, 0.025);
pub const CARD_BG: Rgba = Rgba::new(255, 255, 255, 0.038);
pub const CARD_BORDER: Rgba = Rgba::new(255, 255, 255, 0.075);
pub const CTRL_BG: Rgba = Rgba::new(255, 255, 255, 0.048);
pub const CTRL_HOVER: Rgba = Rgba::new(255, 255, 255, 0.105);
pub const CTRL_ACTIVE_BG: Rgba = Rgba::new(125, 200, 255, 0.22);
pub const CTRL_ACTIVE_BORDER: Rgba = Rgba::new(155, 218, 255, 0.58);
pub const TEXT_PRIMARY: Rgba = Rgba::new(255, 255, 255, 0.94);
pub const TEXT_SECONDARY: Rgba = Rgba::new(255, 255, 255, 0.56);
pub const TEXT_MUTED: Rgba = Rgba::new(255, 255, 255, 0.32);
pub const ACCENT: Rgba = Rgba::new(130, 205, 255, 0.95);
/// Warm brightness color, set apart from the blue accents.
pub const SUN: Rgba = Rgba::new(255, 200, 92, 1.0);
const SUN_DIM: Rgba = Rgba::new(176, 84, 24, 1.0);
pub const ERROR_TEXT: Rgba = Rgba::new(255, 145, 138, 0.95);
pub const WARN_BG: Rgba = Rgba::new(255, 195, 90, 0.16);
pub const WARN_BORDER: Rgba = Rgba::new(255, 205, 110, 0.42);
pub const POPUP_BG: Rgba = Rgba::new(16, 18, 24, 0.98);

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitId {
    MinimizeButton,
    FocusButton,
    BackButton,
    OpenPage(Page),
    StartWithWindowsToggle,
    HotkeyButton,
    MonitorTab(usize),
    RevertKeep,
    RevertUndo,
    DropdownBackdrop,
    ResolutionDropdown,
    ResolutionOption(usize),
    RefreshDropdown,
    RefreshOption(usize),
    AdvancedToggle,
    DpiDropdown,
    DpiOption(usize),
    DpiPill(u32),
    BrightnessTrack,
    HdrToggle,
    VrrToggle,
    ColorDepthPill(usize),
    ColorFormatPill(usize),
    DynamicRangePill(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenDropdown {
    Resolution,
    RefreshRate,
    DpiScale,
}

#[derive(Debug, Clone)]
pub struct HitZone {
    pub id: HitId,
    pub rect: Rect,
    pub enabled: bool,
}

/// The buttons on the right fill their whole rect, so they also work at the very edge of the screen.
pub fn draw_header_button(
    r: &GlassRenderer,
    hovered_id: Option<HitId>,
    zones: &mut Vec<HitZone>,
    rect: Rect,
    active: bool,
    id: HitId,
) {
    let hovered = hovered_id == Some(id);
    if id == HitId::BackButton {
        let bg = if hovered { CTRL_HOVER } else { CTRL_BG };
        r.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 7.0, bg);
    } else if hovered {
        r.fill_rect(rect.x, rect.y, rect.w, rect.h, CTRL_HOVER);
    }

    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let col = if active {
        ACCENT
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    let d = 4.5;
    match id {
        HitId::FocusButton => {
            r.stroke_round_rect(cx - 6.0, cy - 6.0, 12.0, 12.0, 6.0, 1.4, col);
            r.fill_circle(cx, cy, 2.0, col);
        }
        HitId::BackButton => {
            r.draw_line(cx + 2.0, cy - d, cx - 2.5, cy, 1.4, col);
            r.draw_line(cx - 2.5, cy, cx + 2.0, cy + d, 1.4, col);
        }
        _ => r.draw_line(cx - d, cy, cx + d, cy, 1.4, col),
    }
    zones.push(HitZone {
        id,
        rect,
        enabled: true,
    });
}

pub fn draw_pill(
    r: &GlassRenderer,
    hovered_id: Option<HitId>,
    zones: &mut Vec<HitZone>,
    rect: Rect,
    label: &str,
    active: bool,
    enabled: bool,
    id: HitId,
) {
    let hovered = enabled && hovered_id == Some(id);
    let bg = if active {
        CTRL_ACTIVE_BG
    } else if hovered {
        CTRL_HOVER
    } else {
        CTRL_BG
    };
    let border = if active {
        CTRL_ACTIVE_BORDER
    } else if hovered {
        Rgba::new(255, 255, 255, 0.18)
    } else {
        Rgba::new(255, 255, 255, 0.06)
    };
    let text_col = if active {
        TEXT_PRIMARY
    } else if enabled {
        TEXT_SECONDARY
    } else {
        TEXT_MUTED
    };

    r.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, bg);
    r.stroke_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, 1.0, border);
    r.draw_text(
        label,
        rect.x + 2.0,
        rect.y,
        rect.w - 4.0,
        rect.h,
        TextStyle::Small,
        Align::Center,
        text_col,
    );
    zones.push(HitZone { id, rect, enabled });
}

pub fn draw_toggle_row(
    r: &GlassRenderer,
    hovered_id: Option<HitId>,
    zones: &mut Vec<HitZone>,
    ctrl_x: f32,
    ry: f32,
    ctrl_w: f32,
    hint: &str,
    on: bool,
    enabled: bool,
    id: HitId,
) {
    let sw_w = 42.0;
    let sw_h = 22.0;
    let sw_rect = Rect::new(ctrl_x + ctrl_w - sw_w, ry + (ROW_H - sw_h) * 0.5, sw_w, sw_h);
    let hovered = enabled && hovered_id == Some(id);

    r.draw_text(
        hint,
        ctrl_x,
        ry,
        ctrl_w - sw_w - 10.0,
        ROW_H,
        TextStyle::Small,
        Align::Right,
        if enabled { TEXT_SECONDARY } else { TEXT_MUTED },
    );

    let bg = if !enabled {
        Rgba::new(255, 255, 255, 0.04)
    } else if on {
        if hovered {
            Rgba::new(145, 212, 255, 0.42)
        } else {
            Rgba::new(125, 200, 255, 0.32)
        }
    } else if hovered {
        CTRL_HOVER
    } else {
        CTRL_BG
    };
    let border = if on && enabled { CTRL_ACTIVE_BORDER } else { CARD_BORDER };
    r.fill_round_rect(sw_rect.x, sw_rect.y, sw_rect.w, sw_rect.h, sw_h * 0.5, bg);
    r.stroke_round_rect(sw_rect.x, sw_rect.y, sw_rect.w, sw_rect.h, sw_h * 0.5, 1.0, border);

    let knob_cx = if on {
        sw_rect.x + sw_rect.w - sw_h * 0.5
    } else {
        sw_rect.x + sw_h * 0.5
    };
    let knob_col = if !enabled {
        TEXT_MUTED
    } else if on {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    r.fill_circle(knob_cx, sw_rect.y + sw_h * 0.5, 7.0, knob_col);
    zones.push(HitZone {
        id,
        rect: sw_rect,
        enabled,
    });
}

/// Returns the range the knob's center moves in.
pub fn draw_brightness_slider(r: &GlassRenderer, track: Rect, percent: u32, active: bool) -> Rect {
    let radius = track.h * 0.5;
    let range = Rect::new(track.x + radius, track.y, track.w - track.h, track.h);
    let knob_x = range.x + range.w * percent.min(100) as f32 / 100.0;
    let cy = track.y + radius;

    r.fill_round_rect(track.x, track.y, track.w, track.h, radius, CTRL_HOVER);
    let filled = Rect { w: knob_x + radius - track.x, ..track };
    r.fill_round_rect_gradient(filled, radius, track.x + track.w, SUN_DIM, SUN);

    let knob_r = radius + if active { 2.0 } else { 1.0 };
    r.fill_circle(knob_x, cy, knob_r, Rgba::new(255, 255, 255, 1.0));

    // Sun icon
    let ink = Rgba::new(190, 105, 20, 1.0);
    r.fill_circle(knob_x, cy, 3.0, ink);
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        r.draw_line(knob_x + cos * 4.8, cy + sin * 4.8, knob_x + cos * 7.0, cy + sin * 7.0, 1.3, ink);
    }
    range
}

pub fn draw_dropdown_button(
    r: &GlassRenderer,
    hovered_id: Option<HitId>,
    zones: &mut Vec<HitZone>,
    rect: Rect,
    label: &str,
    open: bool,
    id: HitId,
) {
    let hovered = hovered_id == Some(id);
    let bg = if open || hovered { CTRL_HOVER } else { CTRL_BG };
    let border = if open { CTRL_ACTIVE_BORDER } else { CARD_BORDER };
    r.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, bg);
    r.stroke_round_rect(rect.x, rect.y, rect.w, rect.h, 8.0, 1.0, border);
    r.draw_text(
        label,
        rect.x + 12.0,
        rect.y,
        rect.w - 34.0,
        rect.h,
        TextStyle::BodyMedium,
        Align::Left,
        TEXT_PRIMARY,
    );
    r.draw_text(
        if open { "\u{25B4}" } else { "\u{25BE}" },
        rect.x + rect.w - 26.0,
        rect.y,
        20.0,
        rect.h,
        TextStyle::Small,
        Align::Center,
        TEXT_SECONDARY,
    );
    zones.push(HitZone {
        id,
        rect,
        enabled: true,
    });
}

pub fn draw_dropdown_popup(
    r: &GlassRenderer,
    hovered_id: Option<HitId>,
    zones: &mut Vec<HitZone>,
    scroll: &mut usize,
    visible_out: &mut usize,
    d: &DisplayInfo,
    open: OpenDropdown,
    anchor: Rect,
    min_top: f32,
    window_h: f32,
) {
    let items: Vec<(String, bool)> = match open {
        OpenDropdown::Resolution => d
            .modes
            .iter()
            .map(|(res, _)| (res.label(), *res == d.current_resolution))
            .collect(),
        OpenDropdown::RefreshRate => d
            .refresh_rates_for(d.current_resolution)
            .iter()
            .map(|&hz| (format!("{hz} Hz"), hz == d.current_refresh_hz))
            .collect(),
        OpenDropdown::DpiScale => d
            .dpi
            .options
            .iter()
            .map(|&pct| {
                let label = if pct == d.dpi.recommended_percent {
                    format!("{pct}% (Recommended)")
                } else {
                    format!("{pct}%")
                };
                (label, pct == d.dpi.current_percent)
            })
            .collect(),
    };
    if items.is_empty() {
        return;
    }

    let space_below = ((window_h - 10.0) - (anchor.y + anchor.h + 4.0)).max(0.0);
    let space_above = ((anchor.y - 4.0) - min_top).max(0.0);
    let open_below = space_below >= space_above;
    let avail = if open_below { space_below } else { space_above };
    let max_fit = (((avail - 10.0) / DROPDOWN_ITEM_H).floor() as usize).clamp(1, DROPDOWN_MAX_VISIBLE);
    let visible = items.len().min(max_fit);
    *visible_out = visible;

    let popup_h = visible as f32 * DROPDOWN_ITEM_H + 10.0;
    let popup_y = if open_below {
        anchor.y + anchor.h + 4.0
    } else {
        (anchor.y - popup_h - 4.0).max(min_top)
    };
    let popup_rect = Rect::new(anchor.x, popup_y, anchor.w, popup_h);

    r.fill_round_rect(popup_rect.x, popup_rect.y, popup_rect.w, popup_rect.h, 10.0, POPUP_BG);
    r.stroke_round_rect(popup_rect.x, popup_rect.y, popup_rect.w, popup_rect.h, 10.0, 1.0, CTRL_ACTIVE_BORDER);
    // Block clicks on popup padding/gaps from bleeding through to controls underneath.
    zones.push(HitZone {
        id: HitId::DropdownBackdrop,
        rect: popup_rect,
        enabled: true,
    });
    r.push_clip(popup_rect.x + 2.0, popup_rect.y + 4.0, popup_rect.w - 4.0, popup_rect.h - 8.0);

    let max_scroll = items.len().saturating_sub(visible);
    if *scroll > max_scroll {
        *scroll = max_scroll;
    }

    for row in 0..visible {
        let idx = *scroll + row;
        let (label, selected) = &items[idx];
        let id = match open {
            OpenDropdown::Resolution => HitId::ResolutionOption(idx),
            OpenDropdown::RefreshRate => HitId::RefreshOption(idx),
            OpenDropdown::DpiScale => HitId::DpiOption(idx),
        };
        let ir = Rect::new(
            popup_rect.x + 5.0,
            popup_rect.y + 5.0 + row as f32 * DROPDOWN_ITEM_H,
            popup_rect.w - 10.0,
            DROPDOWN_ITEM_H - 2.0,
        );
        let hovered = hovered_id == Some(id);
        if *selected {
            r.fill_round_rect(ir.x, ir.y, ir.w, ir.h, 6.0, CTRL_ACTIVE_BG);
        } else if hovered {
            r.fill_round_rect(ir.x, ir.y, ir.w, ir.h, 6.0, CTRL_HOVER);
        }
        r.draw_text(
            label,
            ir.x + 10.0,
            ir.y,
            ir.w - 20.0,
            ir.h,
            if *selected { TextStyle::BodyMedium } else { TextStyle::Body },
            Align::Left,
            if *selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
        );
        zones.push(HitZone {
            id,
            rect: ir,
            enabled: true,
        });
    }

    r.pop_clip();
}
