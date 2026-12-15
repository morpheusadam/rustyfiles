//! The Win32 side of the top bar (`rustyfiles --topbar`, rf-app `topbar/`): the band it reserves at the top of the primary monitor
//! and the readings it shows (CPU, memory, network speed, keyboard layout, battery). Every reading is one cheap call; the bar asks
//! once a second.

use windows::Win32::Foundation::{FILETIME, HWND, RECT};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::{ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage};

/// One second's readings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Processor use, 0..=100.
    pub cpu: u8,
    /// Memory in use, 0..=100.
    pub ram: u8,
    /// Installed memory in bytes.
    pub ram_total: u64,
    /// Bytes a second received and sent, summed over the network cards that are up.
    pub down: u64,
    pub up: u64,
}

/// Remembers the counters of the last call, because every reading is a difference.
#[derive(Default)]
pub struct Sampler {
    cpu: Option<(u64, u64, u64)>,
    net: Option<(std::time::Instant, u64, u64)>,
}

fn ticks(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

impl Sampler {
    pub fn new() -> Sampler {
        Sampler::default()
    }

    pub fn sample(&mut self) -> Sample {
        let (down, up) = self.network();
        let (ram, ram_total) = ram();
        Sample { cpu: self.cpu(), ram, ram_total, down, up }
    }

    fn cpu(&mut self) -> u8 {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0;
        }
        // (the kernel time includes the idle time)
        let now = (ticks(idle), ticks(kernel), ticks(user));
        let out = match self.cpu {
            Some((i0, k0, u0)) => {
                let total = now.1.wrapping_sub(k0).wrapping_add(now.2.wrapping_sub(u0));
                let idle = now.0.wrapping_sub(i0);
                if total == 0 { 0 } else { (100 - (idle.min(total) * 100 / total)) as u8 }
            }
            None => 0,
        };
        self.cpu = Some(now);
        out
    }

    fn network(&mut self) -> (u64, u64) {
        let (rx, tx) = octets();
        let now = std::time::Instant::now();
        let out = match self.net {
            Some((t0, rx0, tx0)) => {
                let secs = now.duration_since(t0).as_secs_f64().max(0.001);
                ((rx.saturating_sub(rx0) as f64 / secs) as u64, (tx.saturating_sub(tx0) as f64 / secs) as u64)
            }
            None => (0, 0),
        };
        self.net = Some((now, rx, tx));
        out
    }
}

/// Memory in use (percent) and installed (bytes).
fn ram() -> (u8, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { (m.dwMemoryLoad.min(100) as u8, m.ullTotalPhys) } else { (0, 0) }
}

/// Bytes received and sent so far by the cards that are up (Ethernet, Wi-Fi, mobile broadband).
fn octets() -> (u64, u64) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.0 != 0 || table.is_null() {
        return (0, 0);
    }
    let (mut rx, mut tx) = (0u64, 0u64);
    unsafe {
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            // IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_WWANPP, IF_TYPE_WWANPP2; operational status 1 = up
            // (HardwareInterface, bit 0 of the flags: a card, not a virtual switch, VPN or loopback adapter that would count the same bytes again)
            let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if hardware && r.OperStatus.0 == 1 && matches!(r.Type, 6 | 71 | 243 | 244) {
                rx = rx.saturating_add(r.InOctets);
                tx = tx.saturating_add(r.OutOctets);
            }
        }
        FreeMibTable(table as *const _);
    }
    (rx, tx)
}

/// "FA", "EN"...: the keyboard layout of the window in front.
pub fn layout_code() -> String {
    let Some((_, layout)) = crate::inputlang::of_foreground() else { return String::new() };
    match crate::inputlang::lang_id(layout) & 0x3ff {
        0x29 => "FA".into(),
        0x09 => "EN".into(),
        _ => crate::inputlang::code(layout).chars().take(3).collect(),
    }
}

/// The battery (percent, charging); None on a machine without one.
pub fn battery() -> Option<(u8, bool)> {
    let b = crate::sysstatus::power::read();
    if !b.present {
        return None;
    }
    Some((b.percent?, b.charging))
}

/// One binary value of the current user's registry, `None` when it is not there.
fn reg_binary(key: &str, value: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    let (key, value) = (crate::wide::wide(key), crate::wide::wide(value));
    let (key, value) = (windows::core::PCWSTR(key.as_ptr()), windows::core::PCWSTR(value.as_ptr()));
    let mut len = 0u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_BINARY, None, None, Some(&mut len)) }.ok().ok()?;
    let mut buf = vec![0u8; len as usize];
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) }.ok().ok()?;
    buf.truncate(len as usize);
    Some(buf)
}

/// The virtual desktops: how many there are and which one (counted from 0) is in front. Read from the registry, where the shell keeps
/// the list in order (a documented place, unlike the desktop COM interfaces); `None` when Windows has not written it yet.
pub fn desktops() -> Option<(usize, usize)> {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    let base = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
    let mut session = 0u32;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    for key in [format!(r"{base}\VirtualDesktops"), format!(r"{base}\SessionInfo\{session}\VirtualDesktops")] {
        let Some(ids) = reg_binary(&key, "VirtualDesktopIDs") else { continue };
        if ids.is_empty() || ids.len() % 16 != 0 {
            continue;
        }
        let count = ids.len() / 16;
        let current = reg_binary(&key, "CurrentVirtualDesktop").filter(|c| c.len() == 16);
        let at = current.and_then(|c| ids.chunks(16).position(|id| id == c.as_slice())).unwrap_or(0);
        return Some((count, at));
    }
    None
}

/// Moves to another virtual desktop: Ctrl+Win+Left or Right as many times as the two positions differ.
pub fn switch_desktop(from: usize, to: usize) -> bool {
    use crate::dock::triggers::{KeyStep, VK_LWIN, send};
    const VK_CONTROL: u16 = 0x11;
    if from == to {
        return true;
    }
    let key = if to > from { 0x27 } else { 0x25 };
    let mut steps = vec![KeyStep { vk: VK_CONTROL, up: false }, KeyStep { vk: VK_LWIN, up: false }];
    for _ in 0..from.abs_diff(to) {
        steps.push(KeyStep { vk: key, up: false });
        steps.push(KeyStep { vk: key, up: true });
    }
    steps.push(KeyStep { vk: VK_LWIN, up: true });
    steps.push(KeyStep { vk: VK_CONTROL, up: true });
    send(&steps)
}

/// A new virtual desktop (Ctrl+Win+D); Windows goes to it.
pub fn new_desktop() -> bool {
    use crate::dock::triggers::{KeyStep, VK_LWIN, send};
    send(&[
        KeyStep { vk: 0x11, up: false },
        KeyStep { vk: VK_LWIN, up: false },
        KeyStep { vk: 0x44, up: false },
        KeyStep { vk: 0x44, up: true },
        KeyStep { vk: VK_LWIN, up: true },
        KeyStep { vk: 0x11, up: true },
    ])
}

fn data(hwnd: isize) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: HWND(hwnd as *mut _), ..Default::default() }
}

/// Registers the window as a toolbar on the top edge of `monitor` (device px) and asks for a band of `height`; returns the band
/// Windows gives (the maximised windows stay below it).
pub fn reserve_top(hwnd: isize, monitor: (i32, i32, i32, i32), height: i32) -> (i32, i32, i32, i32) {
    let mut d = data(hwnd);
    unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
    d.uEdge = ABE_TOP;
    d.rc = RECT { left: monitor.0, top: monitor.1, right: monitor.2, bottom: monitor.1 + height };
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut d) };
    d.rc.bottom = d.rc.top + height;
    unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
    (d.rc.left, d.rc.top, d.rc.right, d.rc.bottom)
}

/// Shows or hides a bar window (hidden while a full-screen app is in front; never takes the focus).
pub fn set_visible(hwnd: isize, show: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow};
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut _), if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

/// Gives the band back (on exit).
pub fn release(hwnd: isize) {
    let mut d = data(hwnd);
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
}
