use std::mem::size_of;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_DEVICE_INFO_TYPE,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
    DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0, DisplayConfigGetDeviceInfo,
    DisplayConfigSetDeviceInfo,
};
use windows::Win32::Foundation::LUID;

use super::{ColorDepth, ColorFormat, DpiState, HdrState};

const DPI_STEPS: &[u32] = &[
    100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500,
];

const DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE: i32 = -3;
const DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE: i32 = -4;
const DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO_2: i32 = 15;
const DISPLAYCONFIG_DEVICE_INFO_SET_HDR_STATE: i32 = 16;

#[repr(C)]
struct DisplayConfigGetAdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    value: u32,
    color_encoding: i32,
    bits_per_color_channel: u32,
    active_color_mode: i32,
}

#[repr(C)]
struct DisplayConfigSetHdrState {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    value: u32,
}

#[repr(C)]
struct DisplayConfigGetDpiScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    min_scale_rel: i32,
    cur_scale_rel: i32,
    max_scale_rel: i32,
}

#[repr(C)]
struct DisplayConfigSetDpiScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    scale_rel: i32,
}

fn map_color_encoding(enc: i32) -> Option<ColorFormat> {
    match enc {
        0 => Some(ColorFormat::Rgb),
        1 => Some(ColorFormat::YCbCr444),
        2 => Some(ColorFormat::YCbCr422),
        3 => Some(ColorFormat::YCbCr420),
        _ => None,
    }
}

pub fn query_hdr_and_color(
    adapter_id: LUID,
    target_id: u32,
) -> (HdrState, Option<ColorDepth>, Option<ColorFormat>) {
    // Try Windows 11 24H2+ API first (separates HDR from Auto Color Management).
    let mut info2 = DisplayConfigGetAdvancedColorInfo2 {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO_2),
            size: size_of::<DisplayConfigGetAdvancedColorInfo2>() as u32,
            adapterId: adapter_id,
            id: target_id,
        },
        value: 0,
        color_encoding: 0,
        bits_per_color_channel: 0,
        active_color_mode: 0,
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut info2).cast()) } == 0 {
        let hdr_supported = (info2.value & (1 << 4)) != 0;
        let hdr_user_enabled = (info2.value & (1 << 5)) != 0;
        let force_disabled = (info2.value & (1 << 3)) != 0;
        let hdr_active = info2.active_color_mode == 2 || hdr_user_enabled;
        let hdr = HdrState {
            supported: hdr_supported,
            enabled: hdr_supported && hdr_active,
            force_disabled,
        };
        let depth = ColorDepth::from_bits(info2.bits_per_color_channel);
        let format = map_color_encoding(info2.color_encoding);
        return (hdr, depth, format);
    }

    // Fallback to classic Windows 10 / 11 23H2 API.
    let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            size: size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
            adapterId: adapter_id,
            id: target_id,
        },
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut info).cast()) } == 0 {
        let bits = unsafe { info.Anonymous.value };
        let supported = (bits & 1) != 0;
        let enabled = (bits & (1 << 1)) != 0;
        let force_disabled = (bits & (1 << 3)) != 0;
        let hdr = HdrState {
            supported,
            enabled: supported && enabled,
            force_disabled,
        };
        let depth = ColorDepth::from_bits(info.bitsPerColorChannel);
        let format = map_color_encoding(info.colorEncoding.0);
        return (hdr, depth, format);
    }

    (HdrState::default(), None, None)
}

pub fn set_hdr(adapter_id: LUID, target_id: u32, enable: bool) -> Result<(), String> {
    // Try Windows 11 24H2+ SET_HDR_STATE first.
    let hdr_req = DisplayConfigSetHdrState {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_SET_HDR_STATE),
            size: size_of::<DisplayConfigSetHdrState>() as u32,
            adapterId: adapter_id,
            id: target_id,
        },
        value: u32::from(enable),
    };
    if unsafe { DisplayConfigSetDeviceInfo((&raw const hdr_req).cast()) } == 0 {
        return Ok(());
    }

    // Fallback to classic SET_ADVANCED_COLOR_STATE.
    let legacy_req = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            size: size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32,
            adapterId: adapter_id,
            id: target_id,
        },
        Anonymous: DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0 {
            value: u32::from(enable),
        },
    };
    let status = unsafe { DisplayConfigSetDeviceInfo((&raw const legacy_req).cast()) };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("Failed to toggle HDR (Win32 error {status})"))
    }
}

pub fn query_dpi_scale(adapter_id: LUID, source_id: u32) -> DpiState {
    let mut req = DisplayConfigGetDpiScale {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_GET_DPI_SCALE),
            size: size_of::<DisplayConfigGetDpiScale>() as u32,
            adapterId: adapter_id,
            id: source_id,
        },
        min_scale_rel: 0,
        cur_scale_rel: 0,
        max_scale_rel: 0,
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut req).cast()) } != 0 {
        return DpiState::default();
    }

    let rec_idx = (-req.min_scale_rel).clamp(0, (DPI_STEPS.len() - 1) as i32);
    let max_idx = (rec_idx + req.max_scale_rel).clamp(0, (DPI_STEPS.len() - 1) as i32);
    let cur_idx = (rec_idx + req.cur_scale_rel).clamp(0, max_idx);

    let options = DPI_STEPS[0..=(max_idx as usize)].to_vec();
    DpiState {
        supported: !options.is_empty(),
        current_percent: DPI_STEPS[cur_idx as usize],
        recommended_percent: DPI_STEPS[rec_idx as usize],
        options,
    }
}

pub fn set_dpi_scale(adapter_id: LUID, source_id: u32, target_percent: u32) -> Result<(), String> {
    let state = query_dpi_scale(adapter_id, source_id);
    if !state.supported {
        return Err("DPI scaling is not supported for this display".to_string());
    }
    let rec_idx = DPI_STEPS
        .iter()
        .position(|&p| p == state.recommended_percent)
        .ok_or_else(|| "Unknown recommended DPI scale".to_string())? as i32;
    let target_idx = DPI_STEPS
        .iter()
        .position(|&p| p == target_percent)
        .ok_or_else(|| format!("Unsupported DPI scale {target_percent}%"))? as i32;

    let req = DisplayConfigSetDpiScale {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(DISPLAYCONFIG_DEVICE_INFO_SET_DPI_SCALE),
            size: size_of::<DisplayConfigSetDpiScale>() as u32,
            adapterId: adapter_id,
            id: source_id,
        },
        scale_rel: target_idx - rec_idx,
    };
    let status = unsafe { DisplayConfigSetDeviceInfo((&raw const req).cast()) };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("Failed to set DPI scaling (Win32 error {status})"))
    }
}
