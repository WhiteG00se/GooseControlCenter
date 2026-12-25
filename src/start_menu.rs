use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SLGP_RAWPATH, ShellLink,
};
use windows::core::{Interface, PCWSTR};

use crate::display::to_wide;

const SHORTCUT_NAME: &str = "Goose Control Center.lnk";

/// Lets Windows Search find the app, also on a new PC or after the exe was moved.
/// Needs COM to be initialized.
pub fn refresh_shortcut() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed to locate the exe: {e}"))?;
    programs_folder()
        .and_then(|dir| ensure_shortcut(&dir.join(SHORTCUT_NAME), &exe))
        .map_err(|e| format!("Failed to update the Start Menu shortcut: {e}"))
}

fn programs_folder() -> windows::core::Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        Ok(PathBuf::from(path?))
    }
}

fn ensure_shortcut(link_path: &Path, exe: &Path) -> windows::core::Result<()> {
    if shortcut_target(link_path).is_ok_and(|target| target == exe) {
        return Ok(());
    }
    let target = to_wide(&exe.display().to_string());
    let file = to_wide(&link_path.display().to_string());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(target.as_ptr()))?;
        link.cast::<IPersistFile>()?.Save(PCWSTR(file.as_ptr()), true)
    }
}

fn shortcut_target(link_path: &Path) -> windows::core::Result<PathBuf> {
    let file = to_wide(&link_path.display().to_string());
    let mut buf = [0u16; 1024];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(PCWSTR(file.as_ptr()), STGM_READ)?;
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    #[test]
    fn creates_and_repairs_shortcut() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let link = std::env::temp_dir().join(format!("goose-test-{}.lnk", std::process::id()));
        for exe in ["C:\\Old Folder\\Goose.exe", "C:\\Neuer Ordner Ü\\Goose.exe"] {
            ensure_shortcut(&link, Path::new(exe)).unwrap();
            assert_eq!(shortcut_target(&link).unwrap(), Path::new(exe));
        }
        let written = std::fs::metadata(&link).unwrap().modified().unwrap();
        ensure_shortcut(&link, Path::new("C:\\Neuer Ordner Ü\\Goose.exe")).unwrap();
        assert_eq!(std::fs::metadata(&link).unwrap().modified().unwrap(), written);
        std::fs::remove_file(link).unwrap();
    }
}
