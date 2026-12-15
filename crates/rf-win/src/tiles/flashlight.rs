//! "Flashlight": every screen to full brightness, then back to what it was.
//!
//! The laptop's own panel is read and set through WMI (`WmiMonitorBrightness` / `WmiMonitorBrightnessMethods`, run by a hidden
//! PowerShell: the WMI COM features are not in the workspace's `windows` build); external monitors through DDC/CI (dxva2
//! `GetMonitorBrightness` / `SetMonitorBrightness`), the same calls `sysstatus::brightness` uses for one monitor. `on()` keeps the
//! old levels in a static until `off()` puts them back. Calls block for a while (DDC/CI is slow): run them off the interface thread.

use std::sync::Mutex;

use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
    SetMonitorBrightness,
};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::core::BOOL;

use super::util::powershell;

/// One level to put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// The built-in panel, percent.
    Internal(u32),
    /// An external monitor: its number in the order of `EnumDisplayMonitors` + the raw DDC/CI value + the range it reported.
    External { index: usize, value: u32, max: u32 },
}

static SAVED: Mutex<Option<Vec<Saved>>> = Mutex::new(None);

/// Whether the flashlight is on (the old levels are held).
pub fn is_on() -> bool {
    SAVED.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Remembers every screen's level and sets all to 100%. Does nothing when already on. Errors only when no screen could be read.
pub fn on() -> anyhow::Result<()> {
    let mut g = SAVED.lock().map_err(|_| anyhow::anyhow!("flashlight lock"))?;
    if g.is_some() {
        return Ok(());
    }
    let mut saved = Vec::new();
    if let Some(p) = internal_get() {
        saved.push(Saved::Internal(p));
        let _ = internal_set(100);
    }
    for (index, value, max) in external_read() {
        saved.push(Saved::External { index, value, max });
        external_write(index, max);
    }
    anyhow::ensure!(!saved.is_empty(), "no screen answers a brightness request");
    *g = Some(saved);
    Ok(())
}

/// Puts the levels `on()` saved back. Does nothing when off.
pub fn off() -> anyhow::Result<()> {
    let mut g = SAVED.lock().map_err(|_| anyhow::anyhow!("flashlight lock"))?;
    let Some(saved) = g.take() else { return Ok(()) };
    for s in saved {
        match s {
            Saved::Internal(p) => {
                let _ = internal_set(p);
            }
            Saved::External { index, value, .. } => external_write(index, value),
        }
    }
    Ok(())
}

fn internal_get() -> Option<u32> {
    let out = powershell("(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness").ok()?;
    parse_percent(&out)
}

fn internal_set(percent: u32) -> anyhow::Result<()> {
    let p = percent.min(100);
    powershell(&format!(
        "Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0;Brightness=[byte]{p}}} | Out-Null"
    ))?;
    Ok(())
}

/// A percent from a PowerShell answer; `None` for anything else.
pub fn parse_percent(s: &str) -> Option<u32> {
    let v: u32 = s.trim().parse().ok()?;
    (v <= 100).then_some(v)
}

unsafe extern "system" fn collect(hmon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
    unsafe { (*(lp.0 as *mut Vec<HMONITOR>)).push(hmon) };
    BOOL(1)
}

fn monitors() -> Vec<HMONITOR> {
    let mut all: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut all as *mut Vec<HMONITOR> as isize));
    }
    all
}

/// Every physical monitor of one display, with the handles released by the caller.
fn physical(hmon: HMONITOR) -> Vec<PHYSICAL_MONITOR> {
    unsafe {
        let mut n = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut n).is_err() || n == 0 {
            return Vec::new();
        }
        let mut all = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut all).is_err() {
            return Vec::new();
        }
        all
    }
}

/// (index, current, max) of every monitor that answers DDC/CI brightness. The built-in panel usually does not (it is WMI).
fn external_read() -> Vec<(usize, u32, u32)> {
    let mut out = Vec::new();
    for (index, hmon) in monitors().into_iter().enumerate() {
        let all = physical(hmon);
        for m in &all {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            // (a nonzero return is success)
            if unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 && max > min {
                out.push((index, cur, max));
                break;
            }
        }
        unsafe {
            let _ = DestroyPhysicalMonitors(&all);
        }
    }
    out
}

fn external_write(index: usize, value: u32) {
    let Some(hmon) = monitors().into_iter().nth(index) else { return };
    let all = physical(hmon);
    for m in &all {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 && max > min {
            unsafe {
                let _ = SetMonitorBrightness(m.hPhysicalMonitor, value.clamp(min, max));
            }
            break;
        }
    }
    unsafe {
        let _ = DestroyPhysicalMonitors(&all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_off_and_off_without_on_is_harmless() {
        assert!(!is_on());
        assert!(off().is_ok());
        assert!(!is_on());
    }

    #[test]
    fn a_percent_is_read_from_powershell_output_and_bad_text_is_refused() {
        assert_eq!(parse_percent("75\r\n"), Some(75));
        assert_eq!(parse_percent(" 100 "), Some(100));
        assert_eq!(parse_percent("101"), None);
        assert_eq!(parse_percent(""), None);
        assert_eq!(parse_percent("abc"), None);
    }
}
