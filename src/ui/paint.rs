use super::pages::{Page, draw_home, draw_settings, home_height, settings_height};
use super::renderer::{Align, GlassRenderer, Rgba, TextStyle};
use super::state::{AppState, WINDOW_WIDTH_DIP};
use super::widgets::{
    ACCENT, CARD_BG, CARD_BORDER, CTRL_ACTIVE_BG, CTRL_ACTIVE_BORDER, CTRL_HOVER, ERROR_TEXT,
    HitId, HitZone, OpenDropdown, ROW_H, Rect, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARN_BG,
    WARN_BORDER, WINDOW_BG, WINDOW_FROST_TOP, draw_dropdown_button, draw_dropdown_popup,
    draw_header_button, draw_pill, draw_toggle_row,
};
use crate::display::DisplayInfo;

pub const PAD: f32 = 18.0;
const HEADER_BOTTOM: f32 = PAD + 30.0 + 10.0;
pub const CARD_PAD: f32 = 14.0;
pub const CARD_GAP: f32 = 10.0;
pub const ROW_GAP: f32 = 8.0;
const ADVANCED_HEADER_H: f32 = 38.0;
const REVERT_BANNER_H: f32 = 44.0;
/// Mode, Brightness, HDR, VRR
const DISPLAY_ROWS: usize = 4;

pub fn compute_content_height(state: &AppState) -> f32 {
    let mut h = HEADER_BOTTOM;
    if state.pending_revert.is_some() {
        h += REVERT_BANNER_H + CARD_GAP;
    }
    h += match state.page {
        Page::Home => home_height(),
        Page::Display => display_height(state),
        Page::Settings => settings_height(),
    };
    if state.error_text.is_some() {
        h += 10.0 + 20.0;
    }
    h += PAD;
    h.ceil()
}

fn display_height(state: &AppState) -> f32 {
    monitor_strip_height(state)
        + CARD_GAP
        + card_height(DISPLAY_ROWS)
        + CARD_GAP
        + advanced_card_height(state.advanced_expanded)
}

fn monitor_strip_height(state: &AppState) -> f32 {
    if state.displays.len() > 1 { 42.0 } else { 34.0 }
}

pub fn card_height(rows: usize) -> f32 {
    CARD_PAD * 2.0 + (rows as f32) * ROW_H + ((rows.saturating_sub(1)) as f32) * ROW_GAP
}

fn advanced_card_height(expanded: bool) -> f32 {
    if expanded {
        ADVANCED_HEADER_H + 4.0 + 4.0 * ROW_H + 3.0 * ROW_GAP + CARD_PAD
    } else {
        ADVANCED_HEADER_H
    }
}

pub fn paint(r: &GlassRenderer, state: &mut AppState, viewport_h: f32) -> Result<(), String> {
    let w = WINDOW_WIDTH_DIP;
    let content_h = compute_content_height(state);
    state.max_scroll_y = (content_h - viewport_h).max(0.0);
    state.scroll_y = state.scroll_y.clamp(0.0, state.max_scroll_y);
    state.hit_zones.clear();

    r.begin_frame();
    // Opaque dark frosted surface (consistent regardless of background window).
    r.fill_rect(0.0, 0.0, w, viewport_h, WINDOW_BG);
    r.fill_rect(0.0, 0.0, w, viewport_h, WINDOW_FROST_TOP);
    r.fill_rect(0.0, 0.0, w, 1.0, Rgba::new(255, 255, 255, 0.09));

    draw_header(r, state, w, PAD);

    let body_top = HEADER_BOTTOM;
    let body_h = (viewport_h - body_top).max(1.0);
    r.push_clip(0.0, body_top, w, body_h);

    let mut y = body_top - state.scroll_y;
    if state.pending_revert.is_some() {
        draw_revert_banner(r, state, w, y);
        y += REVERT_BANNER_H + CARD_GAP;
    }

    let mut dropdown_anchor = Rect::default();
    match state.page {
        Page::Home => {
            draw_home(r, state, y);
            y += home_height();
        }
        Page::Display => {
            dropdown_anchor = draw_display(r, state, w, y).unwrap_or_default();
            y += display_height(state);
        }
        Page::Settings => {
            draw_settings(r, state, y);
            y += settings_height();
        }
    }

    if let Some(err) = &state.error_text {
        r.draw_text(err, PAD + 2.0, y + 10.0, w - PAD * 2.0 - 4.0, 20.0, TextStyle::Caption, Align::Left, ERROR_TEXT);
    }

    state.hit_zones.retain_mut(|z| {
        if matches!(z.id, HitId::CloseButton | HitId::MinimizeButton | HitId::BackButton) {
            return true;
        }
        let top = z.rect.y.max(body_top);
        let bottom = (z.rect.y + z.rect.h).min(viewport_h);
        if bottom <= top {
            return false;
        }
        z.rect.y = top;
        z.rect.h = bottom - top;
        true
    });

    if state.max_scroll_y > 0.5 {
        let ratio = (body_h / (content_h - body_top).max(1.0)).clamp(0.15, 1.0);
        let thumb_h = (body_h * ratio).max(28.0);
        let progress = state.scroll_y / state.max_scroll_y;
        let thumb_y = body_top + (body_h - thumb_h - 8.0) * progress;
        r.fill_round_rect(w - 6.0, thumb_y, 3.0, thumb_h, 1.5, Rgba::new(255, 255, 255, 0.25));
    }

    r.pop_clip();

    if let (Some(open), Some(display)) = (state.open_dropdown, state.current_display().cloned()) {
        draw_dropdown_popup(
            r,
            state.hovered,
            &mut state.hit_zones,
            &mut state.dropdown_scroll,
            &mut state.dropdown_visible_rows,
            &display,
            open,
            dropdown_anchor,
            HEADER_BOTTOM,
            viewport_h,
        );
    }

    r.end_frame()
}

/// Returns the button rect of the open dropdown, if any.
fn draw_display(r: &GlassRenderer, state: &mut AppState, w: f32, mut y: f32) -> Option<Rect> {
    let strip_h = monitor_strip_height(state);
    draw_monitor_strip(r, state, w, y, strip_h);
    y += strip_h + CARD_GAP;

    let Some(display) = state.current_display().cloned() else {
        r.draw_text("No active displays detected", PAD, y + 20.0, w - PAD * 2.0, 30.0, TextStyle::Body, Align::Center, TEXT_SECONDARY);
        return None;
    };
    let main_h = card_height(DISPLAY_ROWS);
    let main_anchor = draw_main_card(r, state, &display, w, y, main_h);
    y += main_h + CARD_GAP;
    let adv_h = advanced_card_height(state.advanced_expanded);
    draw_advanced_card(r, state, &display, w, y, adv_h).or(main_anchor)
}

fn draw_header(r: &GlassRenderer, state: &mut AppState, w: f32, y: f32) {
    let btn_size = 28.0;
    let hov = state.hovered;
    let mut right_rect = Rect::new(w - PAD - btn_size, y, btn_size, btn_size);
    // Closing only hides the window in tray mode, so "-" takes the slot of the X.
    if !state.settings.minimize_to_tray {
        draw_header_button(r, hov, &mut state.hit_zones, right_rect, HitId::CloseButton);
        right_rect.x -= btn_size + 6.0;
    }
    draw_header_button(r, hov, &mut state.hit_zones, right_rect, HitId::MinimizeButton);

    let (left_w, drag_x) = if state.page == Page::Home {
        let icon_size = 32.0;
        r.draw_app_icon(PAD, y + (btn_size - icon_size) / 2.0, icon_size);
        (icon_size, 0.0)
    } else {
        let back_rect = Rect::new(PAD, y, btn_size, btn_size);
        draw_header_button(r, hov, &mut state.hit_zones, back_rect, HitId::BackButton);
        (btn_size, PAD + btn_size + 4.0)
    };
    state.header_drag_rect = Rect::new(drag_x, 0.0, right_rect.x - 8.0 - drag_x, y + 32.0);
    let title_x = PAD + left_w + 8.0;
    r.draw_text(state.page.title(), title_x, y, right_rect.x - title_x - 10.0, btn_size, TextStyle::Title, Align::Left, TEXT_PRIMARY);
}

fn draw_monitor_strip(r: &GlassRenderer, state: &mut AppState, w: f32, y: f32, h: f32) {
    let strip_w = w - PAD * 2.0;
    let count = state.displays.len();
    if count == 0 {
        return;
    }

    if count == 1 {
        let d = &state.displays[0];
        r.fill_round_rect(PAD, y, strip_w, h, 10.0, CARD_BG);
        r.stroke_round_rect(PAD, y, strip_w, h, 10.0, 1.0, CARD_BORDER);
        r.fill_circle(PAD + 14.0, y + h * 0.5, 3.5, ACCENT);
        let right_meta = if d.is_primary {
            format!("{}  \u{00B7}  Primary", d.connector)
        } else {
            d.connector.clone()
        };
        r.draw_text(&d.friendly_name, PAD + 26.0, y, strip_w * 0.62, h, TextStyle::BodyMedium, Align::Left, TEXT_PRIMARY);
        r.draw_text(&right_meta, PAD + strip_w * 0.55, y, strip_w * 0.45 - 12.0, h, TextStyle::Caption, Align::Right, TEXT_SECONDARY);
        return;
    }

    let gap = 6.0;
    let tab_w = (strip_w - gap * (count as f32 - 1.0)) / count as f32;
    for i in 0..count {
        let d = &state.displays[i];
        let rect = Rect::new(PAD + i as f32 * (tab_w + gap), y, tab_w, h);
        let active = i == state.selected_display;
        let hovered = state.hovered == Some(HitId::MonitorTab(i));
        let bg = if active { CTRL_ACTIVE_BG } else if hovered { CTRL_HOVER } else { CARD_BG };
        let border = if active { CTRL_ACTIVE_BORDER } else { CARD_BORDER };
        r.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 9.0, bg);
        r.stroke_round_rect(rect.x, rect.y, rect.w, rect.h, 9.0, 1.0, border);

        let title = format!("{} \u{00B7} {}", i + 1, d.friendly_name);
        let meta = if d.is_primary {
            format!("{} \u{00B7} Primary", d.connector)
        } else {
            d.connector.clone()
        };
        r.draw_text(&title, rect.x + 8.0, rect.y + 4.0, rect.w - 16.0, 18.0, TextStyle::Small, Align::Center, if active { TEXT_PRIMARY } else { TEXT_SECONDARY });
        r.draw_text(&meta, rect.x + 8.0, rect.y + 21.0, rect.w - 16.0, 16.0, TextStyle::Caption, Align::Center, if active { ACCENT } else { TEXT_MUTED });
        state.hit_zones.push(HitZone {
            id: HitId::MonitorTab(i),
            rect,
            enabled: true,
        });
    }
}

fn draw_revert_banner(r: &GlassRenderer, state: &mut AppState, w: f32, y: f32) {
    let Some(pending) = &state.pending_revert else {
        return;
    };
    let bw = w - PAD * 2.0;
    let bh = REVERT_BANNER_H;
    r.fill_round_rect(PAD, y, bw, bh, 11.0, WARN_BG);
    r.stroke_round_rect(PAD, y, bw, bh, 11.0, 1.0, WARN_BORDER);

    let msg = format!("Keep {}? Reverting in {}s", pending.summary, pending.remaining_secs());
    let undo_rect = Rect::new(PAD + bw - 74.0, y + 8.0, 64.0, 28.0);
    let keep_rect = Rect::new(undo_rect.x - 66.0, y + 8.0, 58.0, 28.0);
    r.draw_text(&msg, PAD + 12.0, y, keep_rect.x - PAD - 18.0, bh, TextStyle::Small, Align::Left, TEXT_PRIMARY);

    let hov = state.hovered;
    draw_pill(r, hov, &mut state.hit_zones, keep_rect, "Keep", true, true, HitId::RevertKeep);
    draw_pill(r, hov, &mut state.hit_zones, undo_rect, "Revert", false, true, HitId::RevertUndo);
}

fn draw_pill_strip(
    r: &GlassRenderer,
    state: &mut AppState,
    area: Rect,
    items: &[(String, bool, HitId)],
    enabled: bool,
    gap: f32,
) {
    let n = items.len();
    if n == 0 {
        return;
    }
    let pw = (area.w - gap * (n as f32 - 1.0)) / n as f32;
    let hov = state.hovered;
    for (i, (label, active, id)) in items.iter().enumerate() {
        let pr = Rect::new(area.x + i as f32 * (pw + gap), area.y, pw, area.h);
        draw_pill(r, hov, &mut state.hit_zones, pr, label, *active, enabled, *id);
    }
}

fn draw_main_card(
    r: &GlassRenderer,
    state: &mut AppState,
    d: &DisplayInfo,
    w: f32,
    y: f32,
    h: f32,
) -> Option<Rect> {
    let cw = w - PAD * 2.0;
    r.fill_round_rect(PAD, y, cw, h, 14.0, CARD_BG);
    r.stroke_round_rect(PAD, y, cw, h, 14.0, 1.0, CARD_BORDER);

    let cx = PAD + CARD_PAD;
    let inner_w = cw - CARD_PAD * 2.0;
    let label_w = 104.0;
    let ctrl_x = cx + label_w;
    let ctrl_w = inner_w - label_w;
    let hov = state.hovered;
    let mut ry = y + CARD_PAD;
    let mut open_anchor = None;

    // Row 1: Mode (Resolution @ Refresh Rate dropdowns side by side)
    r.draw_text("Mode", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let at_w = 22.0;
    let res_w = ((ctrl_w - at_w) * 0.62).round();
    let hz_w = ctrl_w - at_w - res_w;
    let res_rect = Rect::new(ctrl_x, ry + 2.0, res_w, ROW_H - 4.0);
    let hz_rect = Rect::new(ctrl_x + res_w + at_w, ry + 2.0, hz_w, ROW_H - 4.0);

    let res_open = state.open_dropdown == Some(OpenDropdown::Resolution);
    draw_dropdown_button(r, hov, &mut state.hit_zones, res_rect, &d.current_resolution.label(), res_open, HitId::ResolutionDropdown);
    if res_open {
        open_anchor = Some(res_rect);
    }

    r.draw_text("@", ctrl_x + res_w, ry, at_w, ROW_H, TextStyle::BodyMedium, Align::Center, TEXT_SECONDARY);

    let hz_open = state.open_dropdown == Some(OpenDropdown::RefreshRate);
    draw_dropdown_button(r, hov, &mut state.hit_zones, hz_rect, &format!("{} Hz", d.current_refresh_hz), hz_open, HitId::RefreshDropdown);
    if hz_open {
        open_anchor = Some(hz_rect);
    }
    ry += ROW_H + ROW_GAP;

    // Row 2: Brightness (steps of 5)
    r.draw_text("Brightness", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    if d.brightness.loading {
        r.draw_text("Reading...", ctrl_x, ry, ctrl_w, ROW_H, TextStyle::Small, Align::Right, TEXT_SECONDARY);
    } else if d.brightness.supported {
        let val_w = 42.0;
        let track_w = ctrl_w - val_w - 8.0;
        let track_y = ry + ROW_H * 0.5 - 3.0;
        state.brightness_track_rect = Rect::new(ctrl_x, track_y, track_w, 6.0);
        let ratio = (d.brightness.value.min(100) as f32) / 100.0;
        r.fill_round_rect(ctrl_x, track_y, track_w, 6.0, 3.0, Rgba::new(255, 255, 255, 0.14));
        r.fill_round_rect(ctrl_x, track_y, (track_w * ratio).max(6.0), 6.0, 3.0, ACCENT);
        let knob_r = if state.dragging_brightness || hov == Some(HitId::BrightnessTrack) { 8.0 } else { 7.0 };
        r.fill_circle(ctrl_x + track_w * ratio, ry + ROW_H * 0.5, knob_r, TEXT_PRIMARY);
        r.draw_text(&format!("{}%", d.brightness.value), ctrl_x + track_w + 8.0, ry, val_w, ROW_H, TextStyle::Small, Align::Right, TEXT_PRIMARY);
        state.hit_zones.push(HitZone {
            id: HitId::BrightnessTrack,
            rect: Rect::new(ctrl_x, ry, track_w, ROW_H),
            enabled: true,
        });
    } else {
        r.draw_text("DDC/CI unavailable", ctrl_x, ry, ctrl_w, ROW_H, TextStyle::Small, Align::Right, TEXT_MUTED);
    }
    ry += ROW_H + ROW_GAP;

    // Row 3: HDR
    r.draw_text("HDR", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let hdr_can_toggle = d.hdr.supported && !d.hdr.force_disabled;
    let hdr_hint = if !d.hdr.supported {
        "Not supported"
    } else if d.hdr.force_disabled {
        "Disabled by policy"
    } else if d.hdr.enabled {
        "On"
    } else {
        "Off"
    };
    draw_toggle_row(r, hov, &mut state.hit_zones, ctrl_x, ry, ctrl_w, hdr_hint, d.hdr.enabled, hdr_can_toggle, HitId::HdrToggle);
    ry += ROW_H + ROW_GAP;

    // Row 4: VRR
    r.draw_text("VRR", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let vrr_supported = d.vrr_supported == Some(true);
    let vrr_on = vrr_supported && state.vrr.enabled();
    let vrr_hint = match d.vrr_supported {
        Some(false) => "Not supported / off on display",
        None => "Not detected",
        Some(true) => match (state.vrr.windows_vrr, state.vrr.gsync_enabled) {
            (Some(true), Some(true)) => "On (Windows + G-SYNC)",
            (Some(true), None) => "On (Windows)",
            (None, Some(true)) => "On (G-SYNC)",
            (Some(false), Some(true)) => "G-SYNC only",
            (Some(true), Some(false)) => "Windows only",
            (None, None) => "Default",
            _ => "Off",
        },
    };
    draw_toggle_row(r, hov, &mut state.hit_zones, ctrl_x, ry, ctrl_w, vrr_hint, vrr_on, vrr_supported, HitId::VrrToggle);

    open_anchor
}

fn draw_advanced_card(
    r: &GlassRenderer,
    state: &mut AppState,
    d: &DisplayInfo,
    w: f32,
    y: f32,
    h: f32,
) -> Option<Rect> {
    let cw = w - PAD * 2.0;
    let header_rect = Rect::new(PAD, y, cw, ADVANCED_HEADER_H);
    let hov = state.hovered;
    let header_hovered = hov == Some(HitId::AdvancedToggle);

    let bg = if !state.advanced_expanded && header_hovered { CTRL_HOVER } else { CARD_BG };
    r.fill_round_rect(PAD, y, cw, h, 14.0, bg);
    r.stroke_round_rect(PAD, y, cw, h, 14.0, 1.0, CARD_BORDER);

    if state.advanced_expanded && header_hovered {
        r.fill_round_rect(PAD + 4.0, y + 4.0, cw - 8.0, ADVANCED_HEADER_H - 6.0, 10.0, Rgba::new(255, 255, 255, 0.05));
    }

    let cx = PAD + CARD_PAD;
    let inner_w = cw - CARD_PAD * 2.0;
    r.draw_text(
        "Advanced",
        cx,
        y,
        inner_w - 28.0,
        ADVANCED_HEADER_H,
        TextStyle::BodyMedium,
        Align::Left,
        if state.advanced_expanded || header_hovered { TEXT_PRIMARY } else { TEXT_SECONDARY },
    );
    r.draw_text(
        if state.advanced_expanded { "\u{25B4}" } else { "\u{25BE}" },
        cx + inner_w - 20.0,
        y,
        20.0,
        ADVANCED_HEADER_H,
        TextStyle::Small,
        Align::Center,
        TEXT_SECONDARY,
    );
    state.hit_zones.push(HitZone {
        id: HitId::AdvancedToggle,
        rect: header_rect,
        enabled: true,
    });

    if !state.advanced_expanded {
        return None;
    }

    let mut open_anchor = None;
    let label_w = 122.0;
    let ctrl_x = cx + label_w;
    let ctrl_w = inner_w - label_w;
    let mut ry = y + ADVANCED_HEADER_H + 4.0;

    r.draw_line(cx, y + ADVANCED_HEADER_H, cx + inner_w, y + ADVANCED_HEADER_H, 1.0, CARD_BORDER);

    // Row 1: DPI Scale
    r.draw_text("Scale", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let dpi_area = Rect::new(ctrl_x, ry + 2.0, ctrl_w, ROW_H - 4.0);
    if d.dpi.supported && !d.dpi.options.is_empty() {
        if d.dpi.options.len() <= 6 {
            let pills: Vec<_> = d
                .dpi
                .options
                .iter()
                .map(|&pct| (format!("{pct}%"), pct == d.dpi.current_percent, HitId::DpiPill(pct)))
                .collect();
            draw_pill_strip(r, state, dpi_area, &pills, true, 4.0);
        } else {
            let open = state.open_dropdown == Some(OpenDropdown::DpiScale);
            draw_dropdown_button(r, hov, &mut state.hit_zones, dpi_area, &format!("{}%", d.dpi.current_percent), open, HitId::DpiDropdown);
            if open {
                open_anchor = Some(dpi_area);
            }
        }
    } else {
        r.draw_text("Unavailable", dpi_area.x, dpi_area.y, dpi_area.w, dpi_area.h, TextStyle::Small, Align::Right, TEXT_MUTED);
    }
    ry += ROW_H + ROW_GAP;

    // Row 2: Color Depth
    r.draw_text("Color Depth", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let depth_area = Rect::new(ctrl_x, ry + 2.0, ctrl_w, ROW_H - 4.0);
    if !d.color.supported_depths.is_empty() {
        let pills: Vec<_> = d
            .color
            .supported_depths
            .iter()
            .enumerate()
            .map(|(i, &dep)| (dep.label().to_string(), d.color.depth == Some(dep), HitId::ColorDepthPill(i)))
            .collect();
        draw_pill_strip(r, state, depth_area, &pills, d.color.can_change, 5.0);
    } else {
        r.draw_text("Unknown", depth_area.x, depth_area.y, depth_area.w, depth_area.h, TextStyle::Small, Align::Right, TEXT_MUTED);
    }
    ry += ROW_H + ROW_GAP;

    // Row 3: Color Format
    r.draw_text("Color Format", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let fmt_area = Rect::new(ctrl_x, ry + 2.0, ctrl_w, ROW_H - 4.0);
    if !d.color.supported_formats.is_empty() {
        let pills: Vec<_> = d
            .color
            .supported_formats
            .iter()
            .enumerate()
            .map(|(i, &fmt)| (fmt.label().to_string(), d.color.format == Some(fmt), HitId::ColorFormatPill(i)))
            .collect();
        draw_pill_strip(r, state, fmt_area, &pills, d.color.can_change, 5.0);
    } else {
        r.draw_text("Unknown", fmt_area.x, fmt_area.y, fmt_area.w, fmt_area.h, TextStyle::Small, Align::Right, TEXT_MUTED);
    }
    ry += ROW_H + ROW_GAP;

    // Row 4: Dynamic Range
    r.draw_text("Dynamic Range", cx, ry, label_w, ROW_H, TextStyle::Body, Align::Left, TEXT_PRIMARY);
    let rng_area = Rect::new(ctrl_x, ry + 2.0, ctrl_w, ROW_H - 4.0);
    if !d.color.supported_ranges.is_empty() {
        let pills: Vec<_> = d
            .color
            .supported_ranges
            .iter()
            .enumerate()
            .map(|(i, &rng)| (rng.label().to_string(), d.color.dynamic_range == Some(rng), HitId::DynamicRangePill(i)))
            .collect();
        draw_pill_strip(r, state, rng_area, &pills, d.color.can_change, 5.0);
    } else {
        r.draw_text("Driver managed", rng_area.x, rng_area.y, rng_area.w, rng_area.h, TextStyle::Small, Align::Right, TEXT_MUTED);
    }

    open_anchor
}
