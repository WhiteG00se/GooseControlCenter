use std::ffi::{c_char, c_void};
use std::mem::size_of;

use super::{ColorDepth, ColorFormat, DynamicRange};

pub const NVAPI_OK: i32 = 0;
pub const NVAPI_SETTING_NOT_FOUND: i32 = -160;

// Documented NVAPI QueryInterface IDs.
pub const ID_INITIALIZE: u32 = 0x0150_E828;
pub const ID_UNLOAD: u32 = 0xD22B_DD7E;
pub const ID_GET_DISPLAY_ID_BY_NAME: u32 = 0xAE45_7190;
pub const ID_DISP_COLOR_CONTROL: u32 = 0x92F9_D80D;
pub const ID_DISP_GET_MONITOR_CAPS: u32 = 0x3B05_C7E1;
pub const ID_DRS_CREATE_SESSION: u32 = 0x0694_D52E;
pub const ID_DRS_DESTROY_SESSION: u32 = 0xDAD9_CFF8;
pub const ID_DRS_LOAD_SETTINGS: u32 = 0x375D_BD6B;
pub const ID_DRS_SAVE_SETTINGS: u32 = 0xFCBC_7E14;
pub const ID_DRS_GET_CURRENT_GLOBAL_PROFILE: u32 = 0x617B_FF9F;
pub const ID_DRS_GET_BASE_PROFILE: u32 = 0xDA84_66A0;
pub const ID_DRS_GET_SETTING: u32 = 0x73BF_8338;
pub const ID_DRS_SET_SETTING: u32 = 0x577D_D202;

// NvApiDriverSettings.h G-SYNC / VRR setting IDs.
pub const VRRFEATUREINDICATOR_ID: u32 = 0x1094_F157;
pub const VRR_MODE_ID: u32 = 0x1194_F158;

// NV_COLOR_CMD
pub const NV_COLOR_CMD_GET: u8 = 1;
pub const NV_COLOR_CMD_SET: u8 = 2;
pub const NV_COLOR_CMD_IS_SUPPORTED_COLOR: u8 = 3;

// NV_COLOR_FORMAT
pub const NV_COLOR_FORMAT_RGB: u8 = 0;
pub const NV_COLOR_FORMAT_YUV422: u8 = 1;
pub const NV_COLOR_FORMAT_YUV444: u8 = 2;
pub const NV_COLOR_FORMAT_YUV420: u8 = 3;

// NV_COLOR_COLORIMETRY
pub const NV_COLOR_COLORIMETRY_AUTO: u8 = 0xFF;

// NV_DYNAMIC_RANGE
pub const NV_DYNAMIC_RANGE_VESA: u8 = 0;
pub const NV_DYNAMIC_RANGE_CEA: u8 = 1;

// NV_BPC
pub const NV_BPC_DEFAULT: u32 = 0;
pub const NV_BPC_6: u32 = 1;
pub const NV_BPC_8: u32 = 2;
pub const NV_BPC_10: u32 = 3;
pub const NV_BPC_12: u32 = 4;
pub const NV_BPC_16: u32 = 5;

// NV_MONITOR_CAPS_TYPE
pub const NV_MONITOR_CAPS_TYPE_GENERIC: u32 = 0x1002;

// NV_COLOR_SELECTION_POLICY & NVDRS_SETTING_TYPE
pub const NV_COLOR_SELECTION_POLICY_USER: u32 = 0;
pub const NVDRS_DWORD_TYPE: u32 = 0;

pub type QueryInterfaceFn = unsafe extern "C" fn(u32) -> *const c_void;
pub type InitFn = unsafe extern "C" fn() -> i32;
pub type UnloadFn = unsafe extern "C" fn() -> i32;
pub type GetDisplayIdByNameFn = unsafe extern "C" fn(*const c_char, *mut u32) -> i32;
pub type DispColorControlFn = unsafe extern "C" fn(u32, *mut NvColorDataV5) -> i32;
pub type DispGetMonitorCapsFn = unsafe extern "C" fn(u32, *mut NvMonitorCapabilities) -> i32;

pub type DrsCreateSessionFn = unsafe extern "C" fn(*mut *mut c_void) -> i32;
pub type DrsDestroySessionFn = unsafe extern "C" fn(*mut c_void) -> i32;
pub type DrsLoadSettingsFn = unsafe extern "C" fn(*mut c_void) -> i32;
pub type DrsSaveSettingsFn = unsafe extern "C" fn(*mut c_void) -> i32;
pub type DrsGetProfileFn = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;
pub type DrsGetSettingFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut NvDrsSetting) -> i32;
pub type DrsSetSettingFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *const NvDrsSetting) -> i32;

/// Inner 4-byte-aligned payload of NVIDIA `NV_COLOR_DATA_V5`.
/// Starts at offset 8 inside `NvColorDataV5` (colorFormat=8, colorimetry=9, dynamicRange=10, bpc=12).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NvColorDataPayload {
    pub color_format: u8,
    pub colorimetry: u8,
    pub dynamic_range: u8,
    pub bpc: u32,
    pub color_selection_policy: u32,
    pub depth: u32,
}

/// Exact 24-byte layout of NVIDIA `NV_COLOR_DATA_V5`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NvColorDataV5 {
    pub version: u32,
    pub size: u16,
    pub cmd: u8,
    pub data: NvColorDataPayload,
}

/// Exact 68-byte layout of NVIDIA `NV_MONITOR_CAPABILITIES` (V1).
/// `data` is a union of `NvU8` bitfields (1-byte alignment), so `generic_caps_bits` is at offset 17.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NvMonitorCapabilities {
    pub version: u32,
    pub size: u16,
    pub info_type: u32,
    pub connector_type: u32,
    pub b_is_valid_info: u8,
    pub generic_caps_bits: u8,
    pub _reserved: [u8; 50],
}

impl NvMonitorCapabilities {
    pub fn new_generic() -> Self {
        let sz = size_of::<Self>();
        Self {
            version: (1u32 << 16) | (sz as u32),
            size: sz as u16,
            info_type: NV_MONITOR_CAPS_TYPE_GENERIC,
            connector_type: 0,
            b_is_valid_info: 0,
            generic_caps_bits: 0,
            _reserved: [0; 50],
        }
    }

    pub fn is_valid(&self) -> bool {
        (self.b_is_valid_info & 1) != 0
    }

    pub fn supports_vrr(&self) -> bool {
        // NV_MONITOR_CAPS_GENERIC: bit 0 = supportVRR, bit 4 = currentlyCapableOfVRR
        const MASK: u8 = (1 << 0) | (1 << 4);
        (self.generic_caps_bits & MASK) == MASK
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NvDrsSetting {
    pub version: u32,
    pub setting_name: [u16; 2048],
    pub setting_id: u32,
    pub setting_type: u32,
    pub setting_location: u32,
    pub is_current_predefined: u32,
    pub is_predefined_valid: u32,
    pub predefined_value: [u8; 4100],
    pub current_value: [u8; 4100],
}

impl Default for NvDrsSetting {
    fn default() -> Self {
        let mut s = Self {
            version: 0,
            setting_name: [0; 2048],
            setting_id: 0,
            setting_type: NVDRS_DWORD_TYPE,
            setting_location: 0,
            is_current_predefined: 0,
            is_predefined_valid: 0,
            predefined_value: [0; 4100],
            current_value: [0; 4100],
        };
        s.version = (1u32 << 16) | (size_of::<Self>() as u32);
        s
    }
}

impl NvDrsSetting {
    pub fn current_u32(&self) -> u32 {
        u32::from_le_bytes([
            self.current_value[0],
            self.current_value[1],
            self.current_value[2],
            self.current_value[3],
        ])
    }

    pub fn set_current_u32(&mut self, val: u32) {
        let bytes = val.to_le_bytes();
        self.current_value[0..4].copy_from_slice(&bytes);
    }
}

pub fn format_to_nv(f: ColorFormat) -> u8 {
    match f {
        ColorFormat::Rgb => NV_COLOR_FORMAT_RGB,
        ColorFormat::YCbCr422 => NV_COLOR_FORMAT_YUV422,
        ColorFormat::YCbCr444 => NV_COLOR_FORMAT_YUV444,
        ColorFormat::YCbCr420 => NV_COLOR_FORMAT_YUV420,
    }
}

pub fn nv_to_format(v: u8) -> Option<ColorFormat> {
    match v {
        NV_COLOR_FORMAT_RGB => Some(ColorFormat::Rgb),
        NV_COLOR_FORMAT_YUV422 => Some(ColorFormat::YCbCr422),
        NV_COLOR_FORMAT_YUV444 => Some(ColorFormat::YCbCr444),
        NV_COLOR_FORMAT_YUV420 => Some(ColorFormat::YCbCr420),
        _ => None,
    }
}

pub fn depth_to_nv(d: ColorDepth) -> u32 {
    match d {
        ColorDepth::Bpc6 => NV_BPC_6,
        ColorDepth::Bpc8 => NV_BPC_8,
        ColorDepth::Bpc10 => NV_BPC_10,
        ColorDepth::Bpc12 => NV_BPC_12,
        ColorDepth::Bpc16 => NV_BPC_16,
    }
}

pub fn nv_to_depth(v: u32) -> Option<ColorDepth> {
    match v {
        NV_BPC_6 => Some(ColorDepth::Bpc6),
        NV_BPC_8 => Some(ColorDepth::Bpc8),
        NV_BPC_10 => Some(ColorDepth::Bpc10),
        NV_BPC_12 => Some(ColorDepth::Bpc12),
        NV_BPC_16 => Some(ColorDepth::Bpc16),
        _ => None,
    }
}

pub fn range_to_nv(r: DynamicRange) -> u8 {
    match r {
        DynamicRange::Full => NV_DYNAMIC_RANGE_VESA,
        DynamicRange::Limited => NV_DYNAMIC_RANGE_CEA,
    }
}

pub fn nv_to_range(v: u8) -> Option<DynamicRange> {
    match v {
        NV_DYNAMIC_RANGE_VESA => Some(DynamicRange::Full),
        NV_DYNAMIC_RANGE_CEA => Some(DynamicRange::Limited),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn nv_color_data_v5_matches_nvapi_abi() {
        assert_eq!(size_of::<NvColorDataV5>(), 24);
        assert_eq!(offset_of!(NvColorDataV5, version), 0);
        assert_eq!(offset_of!(NvColorDataV5, size), 4);
        assert_eq!(offset_of!(NvColorDataV5, cmd), 6);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, color_format), 8);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, colorimetry), 9);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, dynamic_range), 10);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, bpc), 12);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, color_selection_policy), 16);
        assert_eq!(offset_of!(NvColorDataV5, data) + offset_of!(NvColorDataPayload, depth), 20);
    }

    #[test]
    fn nv_monitor_capabilities_matches_nvapi_abi() {
        assert_eq!(size_of::<NvMonitorCapabilities>(), 68);
        assert_eq!(offset_of!(NvMonitorCapabilities, version), 0);
        assert_eq!(offset_of!(NvMonitorCapabilities, size), 4);
        assert_eq!(offset_of!(NvMonitorCapabilities, info_type), 8);
        assert_eq!(offset_of!(NvMonitorCapabilities, connector_type), 12);
        assert_eq!(offset_of!(NvMonitorCapabilities, b_is_valid_info), 16);
        assert_eq!(offset_of!(NvMonitorCapabilities, generic_caps_bits), 17);

        let mut caps = NvMonitorCapabilities::new_generic();
        caps.generic_caps_bits = 0b1_0001; // supportVRR + currentlyCapableOfVRR
        assert!(caps.supports_vrr());
        caps.generic_caps_bits = 0b0_0001; // supportVRR only, not currently capable
        assert!(!caps.supports_vrr());
        caps.generic_caps_bits = 0b0_0010; // ULMB only
        assert!(!caps.supports_vrr());
    }
}
