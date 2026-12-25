pub mod brightness;
pub mod hdr_dpi;
pub mod monitor;
pub mod nvapi;
mod nvapi_types;
pub mod vrr;

use std::time::{Duration, Instant};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Gdi::DEVMODEW;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub fn label(self) -> String {
        format!("{} x {}", self.width, self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorDepth {
    Bpc6,
    Bpc8,
    Bpc10,
    Bpc12,
    Bpc16,
}

impl ColorDepth {
    pub fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            6 => Some(Self::Bpc6),
            8 => Some(Self::Bpc8),
            10 => Some(Self::Bpc10),
            12 => Some(Self::Bpc12),
            16 => Some(Self::Bpc16),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bpc6 => "6-bit",
            Self::Bpc8 => "8-bit",
            Self::Bpc10 => "10-bit",
            Self::Bpc12 => "12-bit",
            Self::Bpc16 => "16-bit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorFormat {
    Rgb,
    YCbCr422,
    YCbCr444,
    YCbCr420,
}

impl ColorFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::YCbCr422 => "YCbCr422",
            Self::YCbCr444 => "YCbCr444",
            Self::YCbCr420 => "YCbCr420",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicRange {
    Full,
    Limited,
}

impl DynamicRange {
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Limited => "Limited",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ColorControlState {
    pub depth: Option<ColorDepth>,
    pub format: Option<ColorFormat>,
    pub dynamic_range: Option<DynamicRange>,
    pub supported_depths: Vec<ColorDepth>,
    pub supported_formats: Vec<ColorFormat>,
    pub supported_ranges: Vec<DynamicRange>,
    pub can_change: bool,
}

#[derive(Debug, Clone)]
pub struct BrightnessState {
    pub supported: bool,
    pub loading: bool,
    pub value: u32,
}

impl Default for BrightnessState {
    fn default() -> Self {
        Self {
            supported: false,
            loading: true,
            value: 50,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HdrState {
    pub supported: bool,
    pub enabled: bool,
    pub force_disabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DpiState {
    pub supported: bool,
    pub current_percent: u32,
    pub recommended_percent: u32,
    pub options: Vec<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct VrrState {
    pub windows_vrr: Option<bool>,
    pub gsync_enabled: Option<bool>,
}

impl VrrState {
    pub fn enabled(&self) -> bool {
        if let Some(gsync) = self.gsync_enabled {
            gsync && self.windows_vrr.unwrap_or(true)
        } else {
            self.windows_vrr.unwrap_or(false)
        }
    }
}

#[derive(Debug, Clone)]
pub struct DisplayInfo {
    pub index: usize,
    pub gdi_name: String,
    pub friendly_name: String,
    pub connector: String,
    pub is_primary: bool,
    pub is_internal: bool,
    pub adapter_id: LUID,
    pub source_id: u32,
    pub target_id: u32,
    pub hmonitor: isize,
    pub current_resolution: Resolution,
    pub current_refresh_hz: u32,
    pub modes: Vec<(Resolution, Vec<u32>)>,
    pub hdr: HdrState,
    pub vrr_supported: Option<bool>,
    pub dpi: DpiState,
    pub brightness: BrightnessState,
    pub color: ColorControlState,
}

impl DisplayInfo {
    pub fn refresh_rates_for(&self, res: Resolution) -> &[u32] {
        self.modes
            .iter()
            .find(|(r, _)| *r == res)
            .map(|(_, rates)| rates.as_slice())
            .unwrap_or(&[])
    }
}

pub struct PendingRevert {
    pub gdi_name: String,
    pub previous_mode: DEVMODEW,
    pub pending_mode: DEVMODEW,
    pub deadline: Instant,
    pub summary: String,
}

impl PendingRevert {
    pub fn remaining_secs(&self) -> u64 {
        let now = Instant::now();
        if now >= self.deadline {
            0
        } else {
            (self.deadline - now).as_secs() + 1
        }
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

pub struct DisplayBackend {
    nvapi: Option<nvapi::NvApi>,
}

impl DisplayBackend {
    pub fn new() -> Self {
        Self {
            nvapi: nvapi::NvApi::load(),
        }
    }

    pub fn has_nvapi(&self) -> bool {
        self.nvapi.is_some()
    }

    pub fn enumerate_displays(&self) -> Vec<DisplayInfo> {
        let mut displays = monitor::enumerate_active_displays();
        for d in &mut displays {
            let (hdr, win_depth, win_format) =
                hdr_dpi::query_hdr_and_color(d.adapter_id, d.target_id);
            d.hdr = hdr;
            d.dpi = hdr_dpi::query_dpi_scale(d.adapter_id, d.source_id);

            let mut color = ColorControlState {
                depth: win_depth,
                format: win_format,
                dynamic_range: None,
                supported_depths: win_depth.into_iter().collect(),
                supported_formats: win_format.into_iter().collect(),
                supported_ranges: Vec::new(),
                can_change: false,
            };

            if let Some(nv) = &self.nvapi {
                d.vrr_supported = nv.query_vrr_supported(&d.gdi_name);
                if let Some(nv_color) = nv.query_color_control(&d.gdi_name) {
                    color = nv_color;
                    if color.depth.is_none() {
                        color.depth = win_depth;
                    }
                    if color.format.is_none() {
                        color.format = win_format;
                    }
                }
            }
            d.color = color;
        }
        displays
    }

    pub fn query_vrr(&self) -> VrrState {
        vrr::query_vrr(self.nvapi.as_ref())
    }

    pub fn set_vrr(&self, enable: bool) -> Result<VrrState, String> {
        vrr::set_vrr(self.nvapi.as_ref(), enable)
    }

    pub fn apply_mode_with_revert(
        &self,
        display: &DisplayInfo,
        res: Resolution,
        hz: u32,
        timeout: Duration,
    ) -> Result<PendingRevert, String> {
        let (previous_mode, pending_mode) =
            monitor::apply_mode_temporary(&display.gdi_name, res.width, res.height, hz)?;
        Ok(PendingRevert {
            gdi_name: display.gdi_name.clone(),
            previous_mode,
            pending_mode,
            deadline: Instant::now() + timeout,
            summary: format!("{} @ {} Hz", res.label(), hz),
        })
    }

    pub fn keep_pending_mode(&self, pending: &PendingRevert) -> Result<(), String> {
        monitor::commit_mode(&pending.gdi_name, &pending.pending_mode)
    }

    pub fn revert_pending_mode(&self, pending: &PendingRevert) -> Result<(), String> {
        monitor::revert_mode(&pending.gdi_name, &pending.previous_mode)
    }

    pub fn set_hdr(&self, display: &DisplayInfo, enable: bool) -> Result<(), String> {
        hdr_dpi::set_hdr(display.adapter_id, display.target_id, enable)
    }

    pub fn set_dpi_scale(&self, display: &DisplayInfo, percent: u32) -> Result<(), String> {
        hdr_dpi::set_dpi_scale(display.adapter_id, display.source_id, percent)
    }

    pub fn set_color(
        &self,
        display: &DisplayInfo,
        format: ColorFormat,
        depth: ColorDepth,
        range: DynamicRange,
    ) -> Result<(ColorFormat, ColorDepth, DynamicRange), String> {
        let nv = self
            .nvapi
            .as_ref()
            .ok_or_else(|| "Color controls require an NVIDIA GPU driver".to_string())?;
        nv.set_color_control(&display.gdi_name, format, depth, range)
    }
}
