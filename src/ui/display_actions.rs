use std::time::Duration;

use super::state::{AppState, REVERT_TIMEOUT_SECS};
use crate::display::{ColorDepth, ColorFormat, DynamicRange, Resolution};

impl AppState {
    pub fn apply_resolution_index(&mut self, idx: usize) {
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

    pub fn apply_mode(&mut self, res: Resolution, hz: u32) {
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

    pub fn apply_dpi(&mut self, pct: u32) {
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

    pub fn toggle_hdr(&mut self) {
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

    pub fn toggle_vrr(&mut self) {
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

    pub fn apply_color(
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
