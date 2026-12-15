//! Brightness per monitor for the control centre's sliders.
//!
//! The laptop's own panel (the display driver's backlight) and every external monitor (DDC/CI over dxva2) are read and written by
//! `sysstatus::brightness`; this module adds the friendly names ("DELL U2419"), the percent the slider draws, and the write
//! throttle: while a slider is dragged a monitor is written at most once per 100 ms, and [`Brightness::commit`] (the end of the
//! drag) flushes the newest value so the monitor always ends where the slider stopped.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint};
use windows::core::{BOOL, PCWSTR};

use super::throttle::{Throttle, WRITE_EVERY};
use crate::sysstatus::brightness::{self as raw, BrightnessSnapshot, Screens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The laptop's own panel.
    Internal,
    /// A monitor on a cable (DDC/CI).
    External,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// What [`Brightness::set`] takes.
    pub id: usize,
    pub name: String,
    pub kind: Kind,
    /// 0..=100.
    pub value: u8,
}

/// A name Windows gives every monitor it knows nothing about says nothing to the user.
pub fn friendly(text: &str, n: usize) -> String {
    let t = text.trim();
    if t.is_empty() || t.starts_with("Generic") {
        format!("Display {}", n + 1)
    } else {
        t.to_string()
    }
}

/// The list the panel draws, from the readings of `sysstatus` (laptop panel first when it answered) and the names of the displays
/// that are asked over DDC/CI (same order). A display that did not answer is left out.
pub fn monitors_from(snaps: &[BrightnessSnapshot], names: &[String]) -> Vec<Monitor> {
    let lcd = snaps.len().saturating_sub(names.len()).min(1);
    snaps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.available)
        .map(|(i, s)| {
            let (kind, name) = if i < lcd { (Kind::Internal, "Laptop".to_string()) } else { (Kind::External, names.get(i - lcd).cloned().unwrap_or_else(|| format!("Display {}", i - lcd + 1))) };
            Monitor { id: i, name, kind, value: (s.fraction() * 100.0).round().clamp(0.0, 100.0) as u8 }
        })
        .collect()
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector `display_names` passes for the time of the call
    unsafe { (*(list.0 as *mut Vec<isize>)).push(monitor.0 as isize) };
    BOOL(1)
}

fn text_of(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}

/// The names of the displays in the order `sysstatus::brightness` asks them (the primary one first).
fn display_names() -> Vec<String> {
    let mut all: Vec<isize> = Vec::new();
    let primary = unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut all as *mut Vec<isize> as isize));
        MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY).0 as isize
    };
    raw::primary_first(all, primary)
        .into_iter()
        .enumerate()
        .map(|(n, h)| {
            // SAFETY: both structs are plain data Windows fills; their size fields are set as the calls want
            let text = unsafe {
                let mut info: MONITORINFOEXW = std::mem::zeroed();
                info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(HMONITOR(h as *mut _), &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
                    let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
                    dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
                    if EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut dd, 0).as_bool() { text_of(&dd.DeviceString) } else { String::new() }
                } else {
                    String::new()
                }
            };
            friendly(&text, n)
        })
        .collect()
}

#[derive(Default)]
struct Writes {
    throttles: HashMap<usize, Throttle>,
    pending: HashMap<usize, u32>,
}

/// The open displays. Dropping it ends the thread of `sysstatus::brightness`.
pub struct Brightness {
    screens: Screens,
    snaps: Arc<Mutex<Vec<BrightnessSnapshot>>>,
    writes: Mutex<Writes>,
}

/// Opens the displays on a thread of its own; `on_change` gets the list once they are read (never on the caller's thread).
pub fn open(on_change: impl Fn(Vec<Monitor>) + Send + 'static) -> Brightness {
    let snaps: Arc<Mutex<Vec<BrightnessSnapshot>>> = Arc::default();
    let shared = snaps.clone();
    let screens = raw::open_all(move |all| {
        if let Ok(mut s) = shared.lock() {
            *s = all.to_vec();
        }
        on_change(monitors_from(all, &display_names()));
    });
    Brightness { screens, snaps, writes: Mutex::default() }
}

/// Reads the list once and lets the displays go. Blocks up to 5 s: call it from a worker thread.
pub fn list() -> Vec<Monitor> {
    let (tx, rx) = channel();
    let handle = open(move |m| {
        let _ = tx.send(m);
    });
    let out = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    drop(handle);
    out
}

impl Brightness {
    /// The slider of monitor `id` is at `pct`. Returns at once; written now when the 100 ms gap has passed, else kept for [`commit`](Self::commit).
    pub fn set(&self, id: usize, pct: u8) {
        let Some(value) = self.snaps.lock().ok().and_then(|s| s.get(id).map(|s| s.value_at(f32::from(pct.min(100)) / 100.0))) else { return };
        let Ok(mut w) = self.writes.lock() else { return };
        if w.throttles.entry(id).or_insert_with(|| Throttle::new(WRITE_EVERY)).ready(Instant::now()) {
            w.pending.remove(&id);
            self.screens.set(id, value);
        } else {
            w.pending.insert(id, value);
        }
    }

    /// The drag ended: writes the newest value that was held back.
    pub fn commit(&self) {
        let Ok(mut w) = self.writes.lock() else { return };
        let held: Vec<(usize, u32)> = w.pending.drain().collect();
        for (id, value) in held {
            self.screens.set(id, value);
        }
        w.throttles.values_mut().for_each(Throttle::reset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(available: bool, value: u32) -> BrightnessSnapshot {
        BrightnessSnapshot { available, min: 0, value, max: 100 }
    }

    #[test]
    fn laptop_panel_comes_first_and_externals_are_named() {
        let names = vec!["DELL U2419".to_string()];
        let list = monitors_from(&[snap(true, 72), snap(true, 55)], &names);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].kind, list[0].name.as_str(), list[0].value), (Kind::Internal, "Laptop", 72));
        assert_eq!((list[1].kind, list[1].name.as_str(), list[1].value, list[1].id), (Kind::External, "DELL U2419", 55, 1));
    }

    #[test]
    fn desktop_has_no_laptop_row_and_silent_displays_are_left_out() {
        let names = vec!["A".to_string(), "B".to_string()];
        let list = monitors_from(&[snap(false, 0), snap(true, 30)], &names);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].kind, list[0].name.as_str(), list[0].id), (Kind::External, "B", 1));
    }

    #[test]
    fn generic_names_become_display_numbers() {
        assert_eq!(friendly("Generic PnP Monitor", 1), "Display 2");
        assert_eq!(friendly("  ", 0), "Display 1");
        assert_eq!(friendly("LG 27UK", 0), "LG 27UK");
    }
}
