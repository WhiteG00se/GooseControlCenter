use std::ffi::{CString, c_void};
use std::mem::{size_of, transmute};

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use super::nvapi_types::*;
use super::{ColorControlState, ColorDepth, ColorFormat, DynamicRange};

struct ModuleGuard {
    module: HMODULE,
    unload: Option<UnloadFn>,
    armed: bool,
}

impl ModuleGuard {
    fn new(module: HMODULE) -> Self {
        Self {
            module,
            unload: None,
            armed: true,
        }
    }

    fn disarm(mut self) -> HMODULE {
        self.armed = false;
        self.module
    }
}

impl Drop for ModuleGuard {
    fn drop(&mut self) {
        if self.armed {
            if let Some(u) = self.unload {
                unsafe {
                    let _ = u();
                }
            }
            unsafe {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

pub struct NvApi {
    module: HMODULE,
    unload: Option<UnloadFn>,
    get_display_id_by_name: GetDisplayIdByNameFn,
    disp_color_control: DispColorControlFn,
    disp_get_monitor_caps: Option<DispGetMonitorCapsFn>,
    drs_create: Option<DrsCreateSessionFn>,
    drs_destroy: Option<DrsDestroySessionFn>,
    drs_load: Option<DrsLoadSettingsFn>,
    drs_save: Option<DrsSaveSettingsFn>,
    drs_global_profile: Option<DrsGetProfileFn>,
    drs_base_profile: Option<DrsGetProfileFn>,
    drs_get_setting: Option<DrsGetSettingFn>,
    drs_set_setting: Option<DrsSetSettingFn>,
}

impl NvApi {
    pub fn load() -> Option<Self> {
        let dll: Vec<u16> = "nvapi64.dll\0".encode_utf16().collect();
        let module = unsafe {
            LoadLibraryExW(PCWSTR(dll.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?
        };
        let mut guard = ModuleGuard::new(module);

        let qi_ptr =
            unsafe { GetProcAddress(module, PCSTR(c"nvapi_QueryInterface".as_ptr().cast())) }?;
        let qi: QueryInterfaceFn = unsafe { transmute(qi_ptr) };

        let resolve = |id: u32| -> Option<*const c_void> {
            let p = unsafe { qi(id) };
            (!p.is_null()).then_some(p)
        };

        let init: InitFn = unsafe { transmute(resolve(ID_INITIALIZE)?) };
        if unsafe { init() } != NVAPI_OK {
            return None;
        }
        let unload: Option<UnloadFn> = resolve(ID_UNLOAD).map(|p| unsafe { transmute(p) });
        guard.unload = unload;

        let get_display_id_by_name: GetDisplayIdByNameFn =
            unsafe { transmute(resolve(ID_GET_DISPLAY_ID_BY_NAME)?) };
        let disp_color_control: DispColorControlFn =
            unsafe { transmute(resolve(ID_DISP_COLOR_CONTROL)?) };

        Some(Self {
            module: guard.disarm(),
            unload,
            get_display_id_by_name,
            disp_color_control,
            disp_get_monitor_caps: resolve(ID_DISP_GET_MONITOR_CAPS)
                .map(|p| unsafe { transmute(p) }),
            drs_create: resolve(ID_DRS_CREATE_SESSION).map(|p| unsafe { transmute(p) }),
            drs_destroy: resolve(ID_DRS_DESTROY_SESSION).map(|p| unsafe { transmute(p) }),
            drs_load: resolve(ID_DRS_LOAD_SETTINGS).map(|p| unsafe { transmute(p) }),
            drs_save: resolve(ID_DRS_SAVE_SETTINGS).map(|p| unsafe { transmute(p) }),
            drs_global_profile: resolve(ID_DRS_GET_CURRENT_GLOBAL_PROFILE)
                .map(|p| unsafe { transmute(p) }),
            drs_base_profile: resolve(ID_DRS_GET_BASE_PROFILE).map(|p| unsafe { transmute(p) }),
            drs_get_setting: resolve(ID_DRS_GET_SETTING).map(|p| unsafe { transmute(p) }),
            drs_set_setting: resolve(ID_DRS_SET_SETTING).map(|p| unsafe { transmute(p) }),
        })
    }

    fn display_id(&self, gdi_name: &str) -> Option<u32> {
        let c_name = CString::new(gdi_name).ok()?;
        let mut id = 0u32;
        let st = unsafe { (self.get_display_id_by_name)(c_name.as_ptr(), &mut id) };
        (st == NVAPI_OK).then_some(id)
    }

    fn make_color_data(cmd: u8) -> NvColorDataV5 {
        let sz = size_of::<NvColorDataV5>();
        NvColorDataV5 {
            version: (5u32 << 16) | (sz as u32),
            size: sz as u16,
            cmd,
            data: NvColorDataPayload {
                color_format: 0,
                colorimetry: NV_COLOR_COLORIMETRY_AUTO,
                dynamic_range: 0,
                bpc: NV_BPC_DEFAULT,
                color_selection_policy: NV_COLOR_SELECTION_POLICY_USER,
                depth: 0,
            },
        }
    }

    fn get_color_raw(&self, display_id: u32) -> Option<NvColorDataV5> {
        let mut data = Self::make_color_data(NV_COLOR_CMD_GET);
        let st = unsafe { (self.disp_color_control)(display_id, &mut data) };
        (st == NVAPI_OK).then_some(data)
    }

    fn is_color_supported(
        &self,
        display_id: u32,
        base: &NvColorDataV5,
        format: ColorFormat,
        depth: ColorDepth,
        range: DynamicRange,
    ) -> bool {
        let mut probe = *base;
        probe.version = (5u32 << 16) | (size_of::<NvColorDataV5>() as u32);
        probe.size = size_of::<NvColorDataV5>() as u16;
        probe.cmd = NV_COLOR_CMD_IS_SUPPORTED_COLOR;
        probe.data.color_format = format_to_nv(format);
        probe.data.colorimetry = NV_COLOR_COLORIMETRY_AUTO;
        probe.data.bpc = depth_to_nv(depth);
        probe.data.dynamic_range = range_to_nv(range);
        probe.data.color_selection_policy = NV_COLOR_SELECTION_POLICY_USER;
        unsafe { (self.disp_color_control)(display_id, &mut probe) == NVAPI_OK }
    }

    pub fn query_vrr_supported(&self, gdi_name: &str) -> Option<bool> {
        let get_caps = self.disp_get_monitor_caps?;
        let display_id = self.display_id(gdi_name)?;
        let mut caps = NvMonitorCapabilities::new_generic();
        let st = unsafe { get_caps(display_id, &mut caps) };
        if st == NVAPI_OK && caps.is_valid() {
            Some(caps.supports_vrr())
        } else {
            None
        }
    }

    pub fn query_color_control(&self, gdi_name: &str) -> Option<ColorControlState> {
        let display_id = self.display_id(gdi_name)?;
        let cur = self.get_color_raw(display_id)?;

        let cur_format = nv_to_format(cur.data.color_format);
        let cur_depth = nv_to_depth(cur.data.bpc);
        let cur_range = nv_to_range(cur.data.dynamic_range);

        let all_formats = [
            ColorFormat::Rgb,
            ColorFormat::YCbCr422,
            ColorFormat::YCbCr444,
        ];
        let all_depths = [ColorDepth::Bpc8, ColorDepth::Bpc10, ColorDepth::Bpc12];
        let all_ranges = [DynamicRange::Full, DynamicRange::Limited];

        let active_fmt = cur_format.unwrap_or(ColorFormat::Rgb);
        let active_bpc = cur_depth.unwrap_or(ColorDepth::Bpc8);
        let active_rng = cur_range.unwrap_or(DynamicRange::Full);

        let mut supported_formats: Vec<ColorFormat> = all_formats
            .into_iter()
            .filter(|&f| {
                all_ranges.iter().any(|&r| {
                    all_depths
                        .iter()
                        .any(|&d| self.is_color_supported(display_id, &cur, f, d, r))
                })
            })
            .collect();
        if let Some(f) = cur_format {
            if !supported_formats.contains(&f) {
                supported_formats.insert(0, f);
            }
        }
        if supported_formats.is_empty() {
            supported_formats = all_formats.to_vec();
        }

        let mut supported_depths: Vec<ColorDepth> = all_depths
            .into_iter()
            .filter(|&d| {
                self.is_color_supported(display_id, &cur, active_fmt, d, active_rng)
                    || all_ranges
                        .iter()
                        .any(|&r| self.is_color_supported(display_id, &cur, active_fmt, d, r))
            })
            .collect();
        if let Some(d) = cur_depth {
            if !supported_depths.contains(&d) {
                supported_depths.push(d);
            }
        }
        if supported_depths.is_empty() {
            supported_depths = vec![ColorDepth::Bpc8, ColorDepth::Bpc10];
        }

        let mut supported_ranges: Vec<DynamicRange> = all_ranges
            .into_iter()
            .filter(|&r| self.is_color_supported(display_id, &cur, active_fmt, active_bpc, r))
            .collect();
        if let Some(r) = cur_range {
            if !supported_ranges.contains(&r) {
                supported_ranges.push(r);
            }
        }
        if supported_ranges.is_empty() {
            supported_ranges = all_ranges.to_vec();
        }

        Some(ColorControlState {
            depth: cur_depth,
            format: cur_format,
            dynamic_range: cur_range,
            supported_depths,
            supported_formats,
            supported_ranges,
            can_change: true,
        })
    }

    pub fn set_color_control(
        &self,
        gdi_name: &str,
        format: ColorFormat,
        depth: ColorDepth,
        range: DynamicRange,
    ) -> Result<(ColorFormat, ColorDepth, DynamicRange), String> {
        let display_id = self
            .display_id(gdi_name)
            .ok_or_else(|| format!("NVAPI could not match {gdi_name}"))?;
        let mut data = self
            .get_color_raw(display_id)
            .ok_or_else(|| "NVAPI failed to read current color state".to_string())?;

        let mut chosen_depth = depth;
        let mut chosen_range = range;
        if !self.is_color_supported(display_id, &data, format, chosen_depth, chosen_range) {
            let alt_range = match range {
                DynamicRange::Full => DynamicRange::Limited,
                DynamicRange::Limited => DynamicRange::Full,
            };
            let ranges = [range, alt_range];
            let depths = [depth, ColorDepth::Bpc10, ColorDepth::Bpc8, ColorDepth::Bpc12];
            'search: for &r in &ranges {
                for &d in &depths {
                    if self.is_color_supported(display_id, &data, format, d, r) {
                        chosen_range = r;
                        chosen_depth = d;
                        break 'search;
                    }
                }
            }
        }

        data.version = (5u32 << 16) | (size_of::<NvColorDataV5>() as u32);
        data.size = size_of::<NvColorDataV5>() as u16;
        data.cmd = NV_COLOR_CMD_SET;
        data.data.color_format = format_to_nv(format);
        data.data.colorimetry = NV_COLOR_COLORIMETRY_AUTO;
        data.data.bpc = depth_to_nv(chosen_depth);
        data.data.dynamic_range = range_to_nv(chosen_range);
        data.data.color_selection_policy = NV_COLOR_SELECTION_POLICY_USER;

        let st = unsafe { (self.disp_color_control)(display_id, &mut data) };
        if st == NVAPI_OK {
            Ok((format, chosen_depth, chosen_range))
        } else {
            Err(format!(
                "Driver rejected {} / {} / {} (NVAPI {st})",
                format.label(),
                chosen_depth.label(),
                chosen_range.label()
            ))
        }
    }

    fn open_global_profile(&self, session: *mut c_void) -> Option<*mut c_void> {
        let mut profile: *mut c_void = std::ptr::null_mut();
        if let Some(f) = self.drs_global_profile {
            if unsafe { f(session, &mut profile) } == NVAPI_OK && !profile.is_null() {
                return Some(profile);
            }
        }
        if let Some(f) = self.drs_base_profile {
            if unsafe { f(session, &mut profile) } == NVAPI_OK && !profile.is_null() {
                return Some(profile);
            }
        }
        None
    }

    pub fn query_gsync(&self) -> Option<bool> {
        let (create, destroy, load, get_set) = (
            self.drs_create?,
            self.drs_destroy?,
            self.drs_load?,
            self.drs_get_setting?,
        );
        let mut session: *mut c_void = std::ptr::null_mut();
        if unsafe { create(&mut session) } != NVAPI_OK {
            return None;
        }
        let result = (|| {
            if unsafe { load(session) } != NVAPI_OK {
                return None;
            }
            let profile = self.open_global_profile(session)?;
            let mut feat = NvDrsSetting::default();
            let st_feat = unsafe { get_set(session, profile, VRRFEATUREINDICATOR_ID, &mut feat) };
            let mut mode = NvDrsSetting::default();
            let st_mode = unsafe { get_set(session, profile, VRR_MODE_ID, &mut mode) };

            match (st_feat, st_mode) {
                (NVAPI_OK, _) => Some(feat.current_u32() != 0),
                (_, NVAPI_OK) => Some(mode.current_u32() != 0),
                (NVAPI_SETTING_NOT_FOUND, NVAPI_SETTING_NOT_FOUND) => None,
                _ => None,
            }
        })();
        unsafe {
            let _ = destroy(session);
        }
        result
    }

    pub fn set_gsync(&self, enable: bool) -> Result<(), String> {
        let (create, destroy, load, save, set_set) = (
            self.drs_create.ok_or("NVAPI DRS unavailable")?,
            self.drs_destroy.ok_or("NVAPI DRS unavailable")?,
            self.drs_load.ok_or("NVAPI DRS unavailable")?,
            self.drs_save.ok_or("NVAPI DRS unavailable")?,
            self.drs_set_setting.ok_or("NVAPI DRS unavailable")?,
        );
        let mut session: *mut c_void = std::ptr::null_mut();
        let st = unsafe { create(&mut session) };
        if st != NVAPI_OK {
            return Err(format!("NVAPI DRS create session failed ({st})"));
        }
        let res = (|| -> Result<(), String> {
            let st = unsafe { load(session) };
            if st != NVAPI_OK {
                return Err(format!("NVAPI DRS load failed ({st})"));
            }
            let profile = self
                .open_global_profile(session)
                .ok_or("NVAPI DRS global profile failed")?;

            let mut feat = NvDrsSetting::default();
            feat.setting_id = VRRFEATUREINDICATOR_ID;
            feat.setting_type = NVDRS_DWORD_TYPE;
            feat.set_current_u32(u32::from(enable));
            let st_feat = unsafe { set_set(session, profile, &feat) };

            let mut mode = NvDrsSetting::default();
            mode.setting_id = VRR_MODE_ID;
            mode.setting_type = NVDRS_DWORD_TYPE;
            mode.set_current_u32(if enable { 2 } else { 0 });
            let st_mode = unsafe { set_set(session, profile, &mode) };

            if st_feat != NVAPI_OK || st_mode != NVAPI_OK {
                return Err(format!(
                    "NVAPI DRS G-SYNC update failed ({st_feat}, {st_mode})"
                ));
            }

            let st = unsafe { save(session) };
            if st != NVAPI_OK {
                return Err(format!("NVAPI DRS save failed ({st})"));
            }
            Ok(())
        })();
        unsafe {
            let _ = destroy(session);
        }
        res
    }
}

impl Drop for NvApi {
    fn drop(&mut self) {
        if let Some(unload) = self.unload {
            unsafe {
                let _ = unload();
            }
        }
        unsafe {
            let _ = FreeLibrary(self.module);
        }
    }
}
