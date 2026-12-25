use std::time::Duration;

use super::widgets::{DROPDOWN_MAX_VISIBLE, HitId, HitZone, OpenDropdown, Rect};
use crate::display::brightness::{BrightnessEvent, BrightnessTarget, BrightnessWorker};
use crate::display::{
    ColorDepth, ColorFormat, DisplayBackend, DisplayInfo, DynamicRange, PendingRevert, Resolution,
    VrrState,
};

pub const REVERT_TIMEOUT_SECS: u64 = 15;
pub const WINDOW_WIDTH_DIP: f32 = 520.0;

pub struct AppState {
    pub backend: DisplayBackend,
    pub displays: Vec<DisplayInfo>,
    pub selected_display: usize,
    pub vrr: VrrState,
    pub pending_revert: Option<PendingRevert>,
    pub advanced_expanded: bool,
    pub open_dropdown: Option<OpenDropdown>,
    pub dropdown_scroll: usize,
    pub dropdown_visible_rows: usize,
    pub scroll_y: f32,
    pub max_scroll_y: f32,
    pub hovered: Option<HitId>,
    pub dragging_brightness: bool,
    pub brightness_track_rect: Rect,
    pub header_drag_rect: Rect,
    pub hit_zones: Vec<HitZone>,
    pub error_text: Option<String>,
    brightness_worker: Option<BrightnessWorker>,
}

impl AppState {
    pub fn new() -> Self {
        let backend = DisplayBackend::new();
        let displays = backend.enumerate_displays();
        let vrr = backend.query_vrr();
        Self {
            backend,
            displays,
            selected_display: 0,
            vrr,
            pending_revert: None,
            advanced_expanded: false,
            open_dropdown: None,
            dropdown_scroll: 0,
            dropdown_visible_rows: DROPDOWN_MAX_VISIBLE,
            scroll_y: 0.0,
            max_scroll_y: 0.0,
            hovered: None,
            dragging_brightness: false,
            brightness_track_rect: Rect::default(),
            header_drag_rect: Rect::default(),
            hit_zones: Vec::new(),
            error_text: None,
            brightness_worker: None,
        }
    }

    pub fn attach_window(&mut self, hwnd: isize) {
        let worker = BrightnessWorker::start(hwnd);
        self.brightness_worker = Some(worker);
        self.request_brightness_refresh();
    }

    pub fn current_display(&self) -> Option<&DisplayInfo> {
        self.displays.get(self.selected_display)
    }

    pub fn refresh_all(&mut self) {
        let prev_gdi = self
            .current_display()
            .map(|d| d.gdi_name.clone())
            .unwrap_or_default();
        let prev_brightness: Vec<(String, crate::display::BrightnessState)> = self
            .displays
            .iter()
            .map(|d| (d.gdi_name.clone(), d.brightness.clone()))
            .collect();

        self.displays = self.backend.enumerate_displays();
        self.vrr = self.backend.query_vrr();
        self.open_dropdown = None;
        self.dropdown_scroll = 0;

        for d in &mut self.displays {
            if let Some((_, b)) = prev_brightness.iter().find(|(g, _)| *g == d.gdi_name) {
                d.brightness = b.clone();
            }
        }
        self.selected_display = self
            .displays
            .iter()
            .position(|d| d.gdi_name == prev_gdi)
            .unwrap_or(0);
        self.request_brightness_refresh();
    }

    fn request_brightness_refresh(&self) {
        let Some(worker) = &self.brightness_worker else {
            return;
        };
        let targets: Vec<BrightnessTarget> = self
            .displays
            .iter()
            .map(|d| BrightnessTarget {
                gdi_name: d.gdi_name.clone(),
                hmonitor: d.hmonitor,
                is_internal: d.is_internal,
            })
            .collect();
        worker.request_read_all(targets);
    }

    pub fn poll_brightness_events(&mut self) -> bool {
        let Some(worker) = &self.brightness_worker else {
            return false;
        };
        let events = worker.poll_events();
        let changed = !events.is_empty();
        let selected_gdi = self
            .current_display()
            .map(|d| d.gdi_name.clone())
            .unwrap_or_default();

        for ev in events {
            match ev {
                BrightnessEvent::Loaded { gdi_name, state } => {
                    if let Some(d) = self.displays.iter_mut().find(|d| d.gdi_name == gdi_name) {
                        if !self.dragging_brightness || gdi_name != selected_gdi {
                            d.brightness = state;
                        }
                    }
                }
                BrightnessEvent::SetFailed { gdi_name, message } => {
                    if gdi_name == selected_gdi {
                        self.set_error(message);
                    }
                }
            }
        }
        changed
    }

    pub fn clear_error(&mut self) {
        self.error_text = None;
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.error_text = Some(msg.into());
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<HitId> {
        // Iterate in reverse so floating dropdowns win over controls underneath.
        for z in self.hit_zones.iter().rev() {
            if z.enabled && z.rect.contains(x, y) {
                return Some(z.id);
            }
        }
        None
    }

    pub fn tick_revert_timer(&mut self) -> bool {
        if let Some(pending) = &self.pending_revert {
            if pending.expired() {
                self.revert_pending_change();
                return true;
            }
            return true;
        }
        false
    }

    pub fn keep_pending_change(&mut self) {
        if let Some(pending) = self.pending_revert.take() {
            match self.backend.keep_pending_mode(&pending) {
                Ok(()) => self.clear_error(),
                Err(e) => {
                    self.set_error(e);
                    self.pending_revert = Some(pending);
                }
            }
            self.refresh_all();
        }
    }

    pub fn revert_pending_change(&mut self) {
        let Some(pending) = self.pending_revert.as_ref() else {
            return;
        };
        match self.backend.revert_pending_mode(pending) {
            Ok(()) => {
                self.pending_revert = None;
                self.clear_error();
                self.refresh_all();
            }
            Err(e) => {
                self.set_error(e);
            }
        }
    }

    pub fn update_brightness_from_x(&mut self, x: f32) {
        let track = self.brightness_track_rect;
        if track.w <= 1.0 {
            return;
        }
        let ratio = ((x - track.x) / track.w).clamp(0.0, 1.0);
        let pct = (((ratio * 100.0) / 5.0).round() as u32 * 5).min(100);
        let Some(d) = self.displays.get_mut(self.selected_display) else {
            return;
        };
        if !d.brightness.supported || d.brightness.value == pct {
            return;
        }
        d.brightness.value = pct;
        let target = BrightnessTarget {
            gdi_name: d.gdi_name.clone(),
            hmonitor: d.hmonitor,
            is_internal: d.is_internal,
        };
        if let Some(worker) = &self.brightness_worker {
            worker.request_set(&target, pct);
        }
        self.clear_error();
    }

    pub fn handle_click(&mut self, x: f32, y: f32) -> ClickOutcome {
        let hit = self.hit_test(x, y);

        // When a dropdown is open, clicking outside always dismisses it without activating underlying controls.
        if let Some(open) = self.open_dropdown {
            let inside_dropdown = matches!(
                (open, hit),
                (_, Some(HitId::DropdownBackdrop))
                    | (OpenDropdown::Resolution, Some(HitId::ResolutionOption(_)))
                    | (OpenDropdown::RefreshRate, Some(HitId::RefreshOption(_)))
                    | (OpenDropdown::DpiScale, Some(HitId::DpiOption(_)))
            );
            if !inside_dropdown {
                self.open_dropdown = None;
                self.dropdown_scroll = 0;
                return ClickOutcome::Repaint;
            }
        }

        let Some(id) = hit else {
            return ClickOutcome::None;
        };

        match id {
            HitId::DropdownBackdrop => return ClickOutcome::None,
            HitId::CloseButton => return ClickOutcome::Close,
            HitId::MonitorTab(idx) => {
                if idx < self.displays.len() {
                    self.selected_display = idx;
                    self.open_dropdown = None;
                    self.dropdown_scroll = 0;
                }
            }
            HitId::RevertKeep => self.keep_pending_change(),
            HitId::RevertUndo => self.revert_pending_change(),
            HitId::ResolutionDropdown => {
                self.open_dropdown = Some(OpenDropdown::Resolution);
                self.dropdown_scroll = 0;
            }
            HitId::RefreshDropdown => {
                self.open_dropdown = Some(OpenDropdown::RefreshRate);
                self.dropdown_scroll = 0;
            }
            HitId::DpiDropdown => {
                self.open_dropdown = Some(OpenDropdown::DpiScale);
                self.dropdown_scroll = 0;
            }
            HitId::ResolutionOption(idx) => {
                self.open_dropdown = None;
                self.apply_resolution_index(idx);
            }
            HitId::RefreshOption(idx) => {
                self.open_dropdown = None;
                if let Some(d) = self.current_display() {
                    let rates = d.refresh_rates_for(d.current_resolution);
                    if let Some(&hz) = rates.get(idx) {
                        self.apply_mode(d.current_resolution, hz);
                    }
                }
            }
            HitId::DpiOption(idx) => {
                self.open_dropdown = None;
                if let Some(&pct) = self
                    .current_display()
                    .and_then(|d| d.dpi.options.get(idx))
                {
                    self.apply_dpi(pct);
                }
            }
            HitId::AdvancedToggle => {
                self.advanced_expanded = !self.advanced_expanded;
                if !self.advanced_expanded {
                    self.open_dropdown = None;
                    self.dropdown_scroll = 0;
                }
                return ClickOutcome::Resize;
            }
            HitId::DpiPill(pct) => self.apply_dpi(pct),
            HitId::BrightnessTrack => {
                if self
                    .current_display()
                    .map(|d| d.brightness.supported)
                    .unwrap_or(false)
                {
                    self.dragging_brightness = true;
                    self.update_brightness_from_x(x);
                    return ClickOutcome::StartDrag;
                }
            }
            HitId::HdrToggle => self.toggle_hdr(),
            HitId::VrrToggle => self.toggle_vrr(),
            HitId::ColorDepthPill(idx) => {
                if let Some(depth) = self
                    .current_display()
                    .and_then(|d| d.color.supported_depths.get(idx).copied())
                {
                    self.apply_color(None, Some(depth), None);
                }
            }
            HitId::ColorFormatPill(idx) => {
                if let Some(fmt) = self
                    .current_display()
                    .and_then(|d| d.color.supported_formats.get(idx).copied())
                {
                    self.apply_color(Some(fmt), None, None);
                }
            }
            HitId::DynamicRangePill(idx) => {
                if let Some(rng) = self
                    .current_display()
                    .and_then(|d| d.color.supported_ranges.get(idx).copied())
                {
                    self.apply_color(None, None, Some(rng));
                }
            }
        }
        ClickOutcome::Repaint
    }

    pub fn handle_scroll(&mut self, delta: i32) -> bool {
        if let Some(open) = self.open_dropdown {
            let total = match (open, self.current_display()) {
                (OpenDropdown::Resolution, Some(d)) => d.modes.len(),
                (OpenDropdown::RefreshRate, Some(d)) => {
                    d.refresh_rates_for(d.current_resolution).len()
                }
                (OpenDropdown::DpiScale, Some(d)) => d.dpi.options.len(),
                _ => 0,
            };
            let max_scroll = total.saturating_sub(self.dropdown_visible_rows.max(1));
            if delta < 0 {
                self.dropdown_scroll = (self.dropdown_scroll + 1).min(max_scroll);
            } else if delta > 0 {
                self.dropdown_scroll = self.dropdown_scroll.saturating_sub(1);
            }
            return true;
        }
        if self.max_scroll_y > 0.5 {
            let step = 36.0;
            let next = if delta < 0 {
                (self.scroll_y + step).min(self.max_scroll_y)
            } else {
                (self.scroll_y - step).max(0.0)
            };
            if (next - self.scroll_y).abs() > 0.1 {
                self.scroll_y = next;
                return true;
            }
        }
        false
    }

    fn apply_resolution_index(&mut self, idx: usize) {
        let Some(d) = self.current_display() else {
            return;
        };
        let Some((res, rates)) = d.modes.get(idx) else {
            return;
        };
        let target_hz = if rates.contains(&d.current_refresh_hz) {
            d.current_refresh_hz
        } else {
            *rates.first().unwrap_or(&60)
        };
        self.apply_mode(*res, target_hz);
    }

    fn apply_mode(&mut self, res: Resolution, hz: u32) {
        let Some(d) = self.current_display().cloned() else {
            return;
        };
        if d.current_resolution == res && d.current_refresh_hz == hz {
            return;
        }
        if self.pending_revert.is_some() {
            self.revert_pending_change();
            if self.pending_revert.is_some() {
                return;
            }
        }
        let Some(d) = self.current_display().cloned() else {
            return;
        };
        match self.backend.apply_mode_with_revert(
            &d,
            res,
            hz,
            Duration::from_secs(REVERT_TIMEOUT_SECS),
        ) {
            Ok(pending) => {
                self.pending_revert = Some(pending);
                self.clear_error();
                self.refresh_all();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn apply_dpi(&mut self, pct: u32) {
        let Some(d) = self.current_display().cloned() else {
            return;
        };
        if d.dpi.current_percent == pct {
            return;
        }
        match self.backend.set_dpi_scale(&d, pct) {
            Ok(()) => {
                self.clear_error();
                self.refresh_all();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn toggle_hdr(&mut self) {
        let Some(d) = self.current_display().cloned() else {
            return;
        };
        if !d.hdr.supported || d.hdr.force_disabled {
            return;
        }
        let target = !d.hdr.enabled;
        match self.backend.set_hdr(&d, target) {
            Ok(()) => {
                self.clear_error();
                self.refresh_all();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn toggle_vrr(&mut self) {
        let supported = self
            .current_display()
            .and_then(|d| d.vrr_supported)
            .unwrap_or(false);
        if !supported {
            return;
        }
        let target = !self.vrr.enabled();
        match self.backend.set_vrr(target) {
            Ok(next) => {
                self.vrr = next;
                self.clear_error();
            }
            Err(e) => {
                self.vrr = self.backend.query_vrr();
                self.set_error(e);
            }
        }
    }

    fn apply_color(
        &mut self,
        new_fmt: Option<ColorFormat>,
        new_depth: Option<ColorDepth>,
        new_range: Option<DynamicRange>,
    ) {
        let Some(d) = self.current_display().cloned() else {
            return;
        };
        if !d.color.can_change {
            return;
        }
        let fmt = new_fmt.or(d.color.format).unwrap_or(ColorFormat::Rgb);
        let depth = new_depth.or(d.color.depth).unwrap_or(ColorDepth::Bpc8);
        let range = new_range.or(d.color.dynamic_range).unwrap_or(DynamicRange::Full);

        match self.backend.set_color(&d, fmt, depth, range) {
            Ok(_) => {
                self.clear_error();
                self.refresh_all();
            }
            Err(e) => self.set_error(e),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickOutcome {
    None,
    Repaint,
    Resize,
    StartDrag,
    Close,
}
