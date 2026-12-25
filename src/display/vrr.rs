use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use super::{VrrState, nvapi::NvApi, to_wide};

const DX_PREFS_KEY: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";
const GLOBAL_SETTINGS_VAL: &str = "DirectXUserGlobalSettings";
const VRR_TOKEN: &str = "VRROptimizeEnable";

fn read_global_dx_string() -> Result<Option<String>, String> {
    let subkey = to_wide(DX_PREFS_KEY);
    let val_name = to_wide(GLOBAL_SETTINGS_VAL);
    let mut hkey = HKEY::default();
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if open.is_err() {
        return Err(format!("Failed to read DirectX preferences key (code {})", open.0));
    }

    let mut byte_len = 0u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    let out = if res == ERROR_FILE_NOT_FOUND {
        Ok(None)
    } else if res.is_err() {
        Err(format!("Failed to query DirectX global settings (code {})", res.0))
    } else if byte_len < 2 {
        Ok(Some(String::new()))
    } else {
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let res2 = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut byte_len),
            )
        };
        if res2.is_ok() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Ok(Some(String::from_utf16_lossy(&buf[..end])))
        } else {
            Err(format!("Failed to read DirectX global settings (code {})", res2.0))
        }
    };

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn write_global_dx_string(content: &str) -> Result<(), String> {
    let subkey = to_wide(DX_PREFS_KEY);
    let val_name = to_wide(GLOBAL_SETTINGS_VAL);
    let mut hkey = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    }
    .ok()
    .map_err(|e| format!("Failed to open DirectX preferences key: {e}"))?;

    let wide = to_wide(content);
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * size_of::<u16>())
    };
    let res = unsafe { RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res.ok()
        .map_err(|e| format!("Failed to save Windows VRR setting: {e}"))
}

fn parse_vrr_flag(raw: &str) -> Option<bool> {
    for part in raw.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            if k.eq_ignore_ascii_case(VRR_TOKEN) {
                return Some(v.trim() == "1");
            }
        }
    }
    None
}

fn update_vrr_flag(raw: &str, enable: bool) -> String {
    let mut entries: Vec<String> = Vec::new();
    let mut replaced = false;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, _)) = trimmed.split_once('=') {
            if k.eq_ignore_ascii_case(VRR_TOKEN) {
                entries.push(format!("{VRR_TOKEN}={}", u8::from(enable)));
                replaced = true;
                continue;
            }
        }
        entries.push(trimmed.to_string());
    }
    if !replaced {
        entries.push(format!("{VRR_TOKEN}={}", u8::from(enable)));
    }
    let mut out = entries.join(";");
    out.push(';');
    out
}

pub fn query_vrr(nvapi: Option<&NvApi>) -> VrrState {
    let windows_vrr = read_global_dx_string()
        .ok()
        .flatten()
        .and_then(|raw| parse_vrr_flag(&raw));
    let gsync_enabled = nvapi.and_then(|nv| nv.query_gsync());
    VrrState {
        windows_vrr,
        gsync_enabled,
    }
}

pub fn set_vrr(nvapi: Option<&NvApi>, enable: bool) -> Result<VrrState, String> {
    let current = read_global_dx_string()?.unwrap_or_default();
    if let Some(nv) = nvapi {
        nv.set_gsync(enable)?;
    }
    let updated = update_vrr_flag(&current, enable);
    write_global_dx_string(&updated)?;
    Ok(query_vrr(nvapi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_and_preserves_other_dx_flags() {
        let raw = "SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;";
        assert_eq!(parse_vrr_flag(raw), Some(false));
        let next = update_vrr_flag(raw, true);
        assert_eq!(next, "SwapEffectUpgradeEnable=1;VRROptimizeEnable=1;");
        assert_eq!(parse_vrr_flag(&next), Some(true));
    }

    #[test]
    fn appends_vrr_flag_when_missing() {
        let next = update_vrr_flag("SwapEffectUpgradeEnable=1;", true);
        assert_eq!(next, "SwapEffectUpgradeEnable=1;VRROptimizeEnable=1;");
    }
}
