use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    CDS_RESET, CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
    ENUM_DISPLAY_SETTINGS_FLAGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayMonitors,
    EnumDisplaySettingsExW, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::PCWSTR;

use super::{
    BrightnessState, ColorControlState, DisplayInfo, DpiState, HdrState, Resolution, to_wide,
};

struct MonitorSlot {
    gdi_name: String,
    hmonitor: isize,
    is_primary: bool,
}

unsafe extern "system" fn enum_monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorSlot>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _) }.as_bool() {
        let gdi_name = utf16_to_string(&info.szDevice);
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        list.push(MonitorSlot {
            gdi_name,
            hmonitor: hmon.0 as isize,
            is_primary,
        });
    }
    BOOL(1)
}

fn enumerate_hmonitors() -> Vec<MonitorSlot> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor_cb),
            LPARAM(&mut list as *mut Vec<MonitorSlot> as isize),
        );
    }
    list
}

fn utf16_to_string(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}

fn connector_label(tech: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> (&'static str, bool) {
    if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI {
        ("HDMI", false)
    } else if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL {
        ("DisplayPort", false)
    } else if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
        || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
        || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
    {
        ("Internal", true)
    } else if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI {
        ("DVI", false)
    } else if tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15 {
        ("VGA", false)
    } else {
        ("Display", false)
    }
}

pub fn enumerate_active_displays() -> Vec<DisplayInfo> {
    let mut paths = Vec::new();
    let mut queried = false;
    for _ in 0..4 {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        } != ERROR_SUCCESS
        {
            return Vec::new();
        }
        paths.resize(path_count as usize, DISPLAYCONFIG_PATH_INFO::default());
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let st = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if st == ERROR_SUCCESS {
            paths.truncate(path_count as usize);
            queried = true;
            break;
        }
        if st != ERROR_INSUFFICIENT_BUFFER {
            return Vec::new();
        }
    }
    if !queried {
        return Vec::new();
    }

    let hmonitors = enumerate_hmonitors();
    let mut displays = Vec::new();

    for path in &paths {
        let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo((&raw mut src_name).cast()) } != 0 {
            continue;
        }
        let gdi_name = utf16_to_string(&src_name.viewGdiDeviceName);
        if gdi_name.is_empty() || displays.iter().any(|d: &DisplayInfo| d.gdi_name == gdi_name) {
            continue;
        }

        let mut tgt_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        let (friendly_name, connector, is_internal) =
            if unsafe { DisplayConfigGetDeviceInfo((&raw mut tgt_name).cast()) } == 0 {
                let raw = utf16_to_string(&tgt_name.monitorFriendlyDeviceName);
                let (conn, internal) = connector_label(tgt_name.outputTechnology);
                let name = if raw.trim().is_empty() {
                    format!("Display {}", displays.len() + 1)
                } else {
                    raw.trim().to_string()
                };
                (name, conn.to_string(), internal)
            } else {
                (format!("Display {}", displays.len() + 1), "Display".to_string(), false)
            };

        let slot = hmonitors.iter().find(|m| m.gdi_name == gdi_name);
        let hmonitor = slot.map(|s| s.hmonitor).unwrap_or(0);
        let is_primary = slot.map(|s| s.is_primary).unwrap_or(false);

        let cur_dm = get_current_devmode(&gdi_name).unwrap_or_default();
        let current_resolution = Resolution {
            width: cur_dm.dmPelsWidth,
            height: cur_dm.dmPelsHeight,
        };
        let current_refresh_hz = cur_dm.dmDisplayFrequency;
        let supported_modes = enumerate_modes(&gdi_name, current_resolution, current_refresh_hz);

        displays.push(DisplayInfo {
            index: displays.len(),
            gdi_name,
            friendly_name,
            connector,
            is_primary,
            is_internal,
            adapter_id: path.targetInfo.adapterId,
            source_id: path.sourceInfo.id,
            target_id: path.targetInfo.id,
            hmonitor,
            current_resolution,
            current_refresh_hz,
            modes: supported_modes,
            hdr: HdrState::default(),
            vrr_supported: None,
            dpi: DpiState::default(),
            brightness: BrightnessState::default(),
            color: ColorControlState::default(),
        });
    }

    // Put primary monitor first for nicer UX.
    displays.sort_by_key(|d| (!d.is_primary, d.gdi_name.clone()));
    for (idx, d) in displays.iter_mut().enumerate() {
        d.index = idx;
    }
    displays
}

pub fn get_current_devmode(gdi_name: &str) -> Result<DEVMODEW, String> {
    let wide = to_wide(gdi_name);
    let mut dm = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm) };
    if ok.as_bool() {
        Ok(dm)
    } else {
        Err(format!("Failed to read current mode for {gdi_name}"))
    }
}

fn enumerate_modes(
    gdi_name: &str,
    current_res: Resolution,
    current_hz: u32,
) -> Vec<(Resolution, Vec<u32>)> {
    let wide = to_wide(gdi_name);
    let mut grouped: BTreeMap<(u64, u32, u32), BTreeSet<u32>> = BTreeMap::new();
    let mut idx = 0u32;

    loop {
        let mut dm = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(wide.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(idx),
                &mut dm,
                ENUM_DISPLAY_SETTINGS_FLAGS(0),
            )
        };
        if !ok.as_bool() {
            break;
        }
        idx += 1;

        if dm.dmBitsPerPel != 32 || dm.dmPelsWidth == 0 || dm.dmPelsHeight == 0 {
            continue;
        }
        let hz = dm.dmDisplayFrequency;
        if hz == 0 {
            continue;
        }
        let area = dm.dmPelsWidth as u64 * dm.dmPelsHeight as u64;
        grouped
            .entry((area, dm.dmPelsWidth, dm.dmPelsHeight))
            .or_default()
            .insert(hz);
    }

    if current_res.width > 0 && current_res.height > 0 && current_hz > 0 {
        let area = current_res.width as u64 * current_res.height as u64;
        grouped
            .entry((area, current_res.width, current_res.height))
            .or_default()
            .insert(current_hz);
    }

    grouped
        .into_iter()
        .rev()
        .map(|((_, width, height), rates)| {
            let desc_rates: Vec<u32> = rates.into_iter().rev().collect();
            (Resolution { width, height }, desc_rates)
        })
        .collect()
}

pub fn apply_mode_temporary(
    gdi_name: &str,
    width: u32,
    height: u32,
    hz: u32,
) -> Result<(DEVMODEW, DEVMODEW), String> {
    let prev = get_current_devmode(gdi_name)?;
    let mut next = prev;
    next.dmPelsWidth = width;
    next.dmPelsHeight = height;
    next.dmDisplayFrequency = hz;
    next.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;

    let wide = to_wide(gdi_name);
    let res = unsafe {
        ChangeDisplaySettingsExW(PCWSTR(wide.as_ptr()), Some(&next), None, CDS_RESET, None)
    };
    if res == DISP_CHANGE_SUCCESSFUL {
        Ok((prev, next))
    } else {
        Err(format!("Display mode change failed (code {})", res.0))
    }
}

pub fn commit_mode(gdi_name: &str, mode: &DEVMODEW) -> Result<(), String> {
    let wide = to_wide(gdi_name);
    let res = unsafe {
        ChangeDisplaySettingsExW(
            PCWSTR(wide.as_ptr()),
            Some(mode),
            None,
            CDS_UPDATEREGISTRY,
            None,
        )
    };
    if res == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(format!("Failed to save display mode (code {})", res.0))
    }
}

pub fn revert_mode(gdi_name: &str, prev: &DEVMODEW) -> Result<(), String> {
    let wide = to_wide(gdi_name);
    let res = unsafe {
        ChangeDisplaySettingsExW(PCWSTR(wide.as_ptr()), Some(prev), None, CDS_RESET, None)
    };
    if res == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(format!("Failed to revert display mode (code {})", res.0))
    }
}
