use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR,
    SetMonitorBrightness, SetVCPFeature,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::PCWSTR;

use super::BrightnessState;

pub const WM_APP_BRIGHTNESS: u32 = WM_APP + 10;

const VCP_LUMINANCE: u8 = 0x10;
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

#[repr(C)]
#[derive(Default)]
struct DisplayBrightness {
    display_policy: u8,
    ac_brightness: u8,
    dc_brightness: u8,
}

#[derive(Debug, Clone)]
pub struct BrightnessTarget {
    pub gdi_name: String,
    pub hmonitor: isize,
    pub is_internal: bool,
}

pub enum BrightnessCommand {
    ReadAll(Vec<BrightnessTarget>),
    Set {
        gdi_name: String,
        hmonitor: isize,
        is_internal: bool,
        percent: u32,
    },
    Shutdown,
}

pub enum BrightnessEvent {
    Loaded {
        gdi_name: String,
        state: BrightnessState,
    },
    SetFailed {
        gdi_name: String,
        message: String,
    },
}

pub struct BrightnessWorker {
    tx: Sender<BrightnessCommand>,
    rx: Receiver<BrightnessEvent>,
    handle: Option<thread::JoinHandle<()>>,
}

impl BrightnessWorker {
    pub fn start(notify_hwnd: isize) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<BrightnessCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<BrightnessEvent>();
        let handle = thread::spawn(move || worker_loop(cmd_rx, evt_tx, notify_hwnd));
        Self {
            tx: cmd_tx,
            rx: evt_rx,
            handle: Some(handle),
        }
    }

    pub fn request_read_all(&self, targets: Vec<BrightnessTarget>) {
        let _ = self.tx.send(BrightnessCommand::ReadAll(targets));
    }

    pub fn request_set(&self, target: &BrightnessTarget, percent: u32) {
        let _ = self.tx.send(BrightnessCommand::Set {
            gdi_name: target.gdi_name.clone(),
            hmonitor: target.hmonitor,
            is_internal: target.is_internal,
            percent: percent.min(100),
        });
    }

    pub fn poll_events(&self) -> Vec<BrightnessEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        events
    }
}

impl Drop for BrightnessWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(BrightnessCommand::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn notify_ui(hwnd: isize) {
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd as *mut c_void),
                WM_APP_BRIGHTNESS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn worker_loop(
    cmd_rx: Receiver<BrightnessCommand>,
    evt_tx: Sender<BrightnessEvent>,
    notify_hwnd: isize,
) {
    while let Ok(first) = cmd_rx.recv() {
        let mut pending_sets: HashMap<String, (isize, bool, u32)> = HashMap::new();
        let mut pending_reads: Option<Vec<BrightnessTarget>> = None;
        let mut shutdown = false;

        let mut ingest = |cmd: BrightnessCommand| match cmd {
            BrightnessCommand::ReadAll(list) => pending_reads = Some(list),
            BrightnessCommand::Set {
                gdi_name,
                hmonitor,
                is_internal,
                percent,
            } => {
                pending_sets.insert(gdi_name, (hmonitor, is_internal, percent));
            }
            BrightnessCommand::Shutdown => shutdown = true,
        };

        ingest(first);
        while let Ok(more) = cmd_rx.try_recv() {
            ingest(more);
        }

        // Flush pending writes BEFORE reads and BEFORE shutdown so the last drag value is never lost.
        for (gdi_name, (hmonitor, is_internal, percent)) in pending_sets {
            if let Err(message) = write_brightness_sync(hmonitor, is_internal, percent) {
                let _ = evt_tx.send(BrightnessEvent::SetFailed { gdi_name, message });
                notify_ui(notify_hwnd);
            }
        }

        if shutdown {
            break;
        }

        if let Some(targets) = pending_reads {
            for t in targets {
                let state = read_brightness_sync(t.hmonitor, t.is_internal);
                let _ = evt_tx.send(BrightnessEvent::Loaded {
                    gdi_name: t.gdi_name,
                    state,
                });
                notify_ui(notify_hwnd);
            }
        }
    }
}

pub fn read_brightness_sync(hmonitor: isize, is_internal: bool) -> BrightnessState {
    if is_internal {
        if let Some(val) = read_internal_lcd_brightness() {
            return BrightnessState {
                supported: true,
                loading: false,
                value: val,
            };
        }
    }

    if let Some(val) = read_ddcci_brightness(hmonitor) {
        return BrightnessState {
            supported: true,
            loading: false,
            value: val,
        };
    }

    BrightnessState {
        supported: false,
        loading: false,
        value: 0,
    }
}

pub fn write_brightness_sync(hmonitor: isize, is_internal: bool, percent: u32) -> Result<(), String> {
    let clamped = percent.min(100);
    if is_internal && write_internal_lcd_brightness(clamped).is_ok() {
        return Ok(());
    }
    if write_ddcci_brightness(hmonitor, clamped).is_ok() {
        return Ok(());
    }
    Err("Monitor did not accept brightness change (check DDC/CI)".to_string())
}

fn with_physical_monitors<T>(
    hmonitor: isize,
    f: impl FnOnce(&[PHYSICAL_MONITOR]) -> Option<T>,
) -> Option<T> {
    if hmonitor == 0 {
        return None;
    }
    let hmon = HMONITOR(hmonitor as *mut c_void);
    let mut count = 0u32;
    unsafe {
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }
        let result = f(&monitors);
        let _ = DestroyPhysicalMonitors(&monitors);
        result
    }
}

fn read_ddcci_brightness(hmonitor: isize) -> Option<u32> {
    with_physical_monitors(hmonitor, |monitors| {
        for pm in monitors {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if unsafe { GetMonitorBrightness(pm.hPhysicalMonitor, &mut min, &mut cur, &mut max) }
                != 0
                && max > min
            {
                let pct = ((cur.saturating_sub(min) as f64 / (max - min) as f64) * 100.0).round();
                return Some((pct as u32).min(100));
            }
            let mut cur_vcp = 0u32;
            let mut max_vcp = 0u32;
            if unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    pm.hPhysicalMonitor,
                    VCP_LUMINANCE,
                    None,
                    &mut cur_vcp,
                    Some(&mut max_vcp),
                )
            } != 0
                && max_vcp > 0
            {
                let pct = ((cur_vcp as f64 / max_vcp as f64) * 100.0).round();
                return Some((pct as u32).min(100));
            }
        }
        None
    })
}

fn write_ddcci_brightness(hmonitor: isize, percent: u32) -> Result<(), String> {
    let ok = with_physical_monitors(hmonitor, |monitors| {
        let mut any_ok = false;
        for pm in monitors {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if unsafe { GetMonitorBrightness(pm.hPhysicalMonitor, &mut min, &mut cur, &mut max) }
                != 0
                && max > min
            {
                let raw = min + (((max - min) as f64 * (percent as f64 / 100.0)).round() as u32);
                if unsafe { SetMonitorBrightness(pm.hPhysicalMonitor, raw.clamp(min, max)) } != 0 {
                    any_ok = true;
                    continue;
                }
            }
            let mut cur_vcp = 0u32;
            let mut max_vcp = 100u32;
            let vcp_val = if unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    pm.hPhysicalMonitor,
                    VCP_LUMINANCE,
                    None,
                    &mut cur_vcp,
                    Some(&mut max_vcp),
                )
            } != 0
                && max_vcp > 0
            {
                ((max_vcp as f64 * (percent as f64 / 100.0)).round() as u32).min(max_vcp)
            } else {
                percent
            };
            if unsafe { SetVCPFeature(pm.hPhysicalMonitor, VCP_LUMINANCE, vcp_val) } != 0 {
                any_ok = true;
            }
        }
        any_ok.then_some(())
    });
    ok.ok_or_else(|| "DDC/CI write failed".to_string())
}

fn open_lcd_device() -> Option<windows::Win32::Foundation::HANDLE> {
    let path: Vec<u16> = "\\\\.\\LCD\0".encode_utf16().collect();
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()
    }
}

fn read_internal_lcd_brightness() -> Option<u32> {
    let handle = open_lcd_device()?;
    let mut data = DisplayBrightness::default();
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some(&mut data as *mut _ as *mut c_void),
            size_of::<DisplayBrightness>() as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok.is_ok() {
        let val = if data.display_policy == 2 {
            data.dc_brightness
        } else {
            data.ac_brightness
        };
        Some((val as u32).min(100))
    } else {
        None
    }
}

fn write_internal_lcd_brightness(percent: u32) -> Result<(), String> {
    let handle = open_lcd_device().ok_or_else(|| "Internal LCD handle unavailable".to_string())?;
    let val = percent.min(100) as u8;
    let data = DisplayBrightness {
        display_policy: 3, // AC + DC
        ac_brightness: val,
        dc_brightness: val,
    };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some(&data as *const _ as *const c_void),
            size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    ok.map_err(|e| format!("Internal LCD brightness write failed: {e}"))
}
