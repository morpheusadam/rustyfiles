//! Wi-Fi for the control centre's detail panel: the list in range, joining (with a typed password when it is needed), leaving, and
//! forgetting a saved network.
//!
//! The list, the connect calls and the WPA2/WPA3-personal profile XML are `sysstatus::wifi` (its `profile_xml` is covered by tests
//! there and again here). What this module adds: the panel-shaped rows ([`AccessPoint`]), the decision of what a click on a row
//! does ([`plan`]), and [`forget`], which `sysstatus` does not have.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanDeleteProfile, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanScan, wlan_interface_state_connected};
use windows::core::{GUID, PCWSTR};

use crate::sysstatus::radio::{self, Kind, Power};
use crate::sysstatus::wifi::{self as sys, Listing, Network, Wifi, WifiSnapshot};

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPoint {
    pub ssid: String,
    /// 0..=100.
    pub signal: u8,
    /// 0..=5, for the signal icon.
    pub bars: u8,
    pub secured: bool,
    pub connected: bool,
    /// Windows has it saved (it can be forgotten, and joins without asking).
    pub has_profile: bool,
    /// The panel can ask for the password itself (WPA2/WPA3 personal).
    pub typed_password: bool,
    /// The name Windows saved it under, for [`forget`].
    pub profile: Option<String>,
}

pub fn from_network(n: &Network) -> AccessPoint {
    AccessPoint {
        ssid: n.ssid.clone(),
        signal: (u32::from(n.bars.min(5)) * 20) as u8,
        bars: n.bars.min(5),
        secured: n.secured,
        connected: n.connected,
        has_profile: n.known(),
        typed_password: n.takes_typed_password(),
        profile: n.profile.clone(),
    }
}

/// Connected network first, then saved ones, then the strongest.
pub fn sorted(mut list: Vec<AccessPoint>) -> Vec<AccessPoint> {
    list.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.has_profile.cmp(&a.has_profile)).then(b.signal.cmp(&a.signal)).then(a.ssid.cmp(&b.ssid)));
    list
}

/// What the panel draws.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WifiState {
    pub available: bool,
    pub on: bool,
    /// Switched off by hardware or policy: the panel cannot turn it on.
    pub blocked: bool,
    /// Windows refuses the list because location is off for desktop programs.
    pub location_denied: bool,
    pub networks: Vec<AccessPoint>,
}

pub fn state_of(s: &WifiSnapshot) -> WifiState {
    WifiState {
        available: s.available,
        on: s.power == Power::On,
        blocked: s.power == Power::Disabled,
        location_denied: s.listing == Listing::Denied,
        networks: sorted(s.networks.iter().map(from_network).collect()),
    }
}

/// What a click on a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Already connected: the click leaves it.
    Leave,
    /// Saved or open: connect at once.
    Join,
    /// Needs a password the panel can take.
    AskPassword,
    /// A kind this panel does not connect (a company sign-in, old WEP): Windows' own page.
    Settings,
}

pub fn plan(p: &AccessPoint) -> Plan {
    if p.connected {
        Plan::Leave
    } else if p.has_profile || !p.secured {
        Plan::Join
    } else if p.typed_password {
        Plan::AskPassword
    } else {
        Plan::Settings
    }
}

pub use sys::valid_password;

/// Reads the list once (blocks: a worker thread only).
pub fn networks() -> Vec<AccessPoint> {
    state_of(&sys::read_once()).networks
}

/// The follower of the panel: dropping it ends the thread. Nothing runs while the panel is closed.
pub struct Session(Wifi);

/// Starts following. `on_state` is called from the follower's own thread, first with the current list, then at every change.
pub fn open(on_state: impl Fn(WifiState) + Send + Sync + 'static) -> Session {
    Session(sys::subscribe(move |s| on_state(state_of(s))))
}

impl Session {
    /// Asks Windows to look again (the Refresh button, and once when the panel opens); the list follows by itself.
    pub fn scan(&self) {
        self.0.scan();
    }
}

/// Joins `ssid`. `password`: what the user typed, for a network Windows has no password for; `None` for a saved or open one.
pub fn connect(ssid: &str, password: Option<&str>) {
    match password {
        Some(pw) => sys::connect_with_password(ssid, pw, true),
        None => sys::connect(ssid),
    }
}

pub fn disconnect() {
    sys::disconnect();
}

pub fn set_power(on: bool) {
    radio::set(Kind::WiFi, on);
}

pub fn open_settings() {
    super::open_settings("ms-settings:network-wifi");
}

/// Takes the saved profile of `ssid` away. Returns at once; the list that follows shows it gone.
pub fn forget(ssid: &str) {
    let ssid = ssid.to_string();
    let spawned = std::thread::Builder::new().name("rf-wifi-forget".into()).spawn(move || {
        if let Err(e) = forget_blocking(&ssid) {
            log::warn!("wifi: forget {ssid}: {e}");
        }
    });
    if let Err(e) = spawned {
        log::warn!("wifi: the thread did not start: {e}");
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}

fn forget_blocking(ssid: &str) -> Result<(), String> {
    // (the profile can carry another name than the network's: use the one Windows reports)
    let name = sys::read_once().networks.iter().find(|n| n.ssid == ssid).and_then(|n| n.profile.clone()).unwrap_or_else(|| ssid.to_string());
    let (mut version, mut raw) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut version, &mut raw) } != 0 {
        return Err("the Wi-Fi service did not answer".into());
    }
    let wlan = Handle(raw);
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(wlan.0, None, &mut list) } != 0 || list.is_null() {
        return Err("no Wi-Fi interface".into());
    }
    // SAFETY: Windows wrote `dwNumberOfItems` entries after the header; the block is ours until it is freed below
    let guids: Vec<GUID> = unsafe {
        let items: &[WLAN_INTERFACE_INFO] = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), (*list).dwNumberOfItems as usize);
        let mut v: Vec<GUID> = items.iter().filter(|i| i.isState == wlan_interface_state_connected).map(|i| i.InterfaceGuid).collect();
        v.extend(items.iter().filter(|i| i.isState != wlan_interface_state_connected).map(|i| i.InterfaceGuid));
        v
    };
    unsafe { WlanFreeMemory(list as *const c_void) };
    let name_w = crate::wide::wide(&name);
    let mut last = 0u32;
    for guid in guids {
        last = unsafe { WlanDeleteProfile(wlan.0, &guid, PCWSTR(name_w.as_ptr()), None) };
        if last == 0 {
            return Ok(());
        }
    }
    Err(format!("Windows refused ({last})"))
}

/// Asks Windows to look for networks once, without a follower (a probe). Blocks for a moment.
pub fn scan_once() {
    let (mut version, mut raw) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut version, &mut raw) } != 0 {
        return;
    }
    let wlan = Handle(raw);
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(wlan.0, None, &mut list) } == 0 && !list.is_null() {
        // SAFETY: as in `forget_blocking`
        unsafe {
            let items: &[WLAN_INTERFACE_INFO] = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), (*list).dwNumberOfItems as usize);
            for i in items {
                WlanScan(wlan.0, &i.InterfaceGuid, None, None, None);
            }
            WlanFreeMemory(list as *const c_void);
        }
    }
    std::thread::sleep(Duration::from_millis(50));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysstatus::wifi::{Auth, profile_xml};

    fn net(ssid: &str, bars: u8, secured: bool, profile: Option<&str>, connected: bool, auth: Auth) -> Network {
        Network { ssid: ssid.into(), bars, secured, profile: profile.map(String::from), connected, auth }
    }

    #[test]
    fn rows_carry_signal_lock_and_saved_state() {
        let ap = from_network(&net("Home", 4, true, Some("Home"), false, Auth::Wpa2));
        assert_eq!((ap.signal, ap.bars, ap.secured, ap.has_profile, ap.typed_password), (80, 4, true, true, false));
        let new = from_network(&net("Cafe", 2, true, None, false, Auth::Wpa3));
        assert!(new.typed_password && !new.has_profile);
    }

    #[test]
    fn list_order_is_connected_saved_then_strongest() {
        let rows = sorted(vec![
            from_network(&net("weak", 1, false, None, false, Auth::Other)),
            from_network(&net("strong", 5, true, None, false, Auth::Wpa2)),
            from_network(&net("saved", 2, true, Some("saved"), false, Auth::Wpa2)),
            from_network(&net("now", 1, true, Some("now"), true, Auth::Wpa2)),
        ]);
        let names: Vec<&str> = rows.iter().map(|r| r.ssid.as_str()).collect();
        assert_eq!(names, ["now", "saved", "strong", "weak"]);
    }

    #[test]
    fn a_click_does_the_right_thing() {
        assert_eq!(plan(&from_network(&net("a", 3, true, Some("a"), true, Auth::Wpa2))), Plan::Leave);
        assert_eq!(plan(&from_network(&net("a", 3, true, Some("a"), false, Auth::Wpa2))), Plan::Join);
        assert_eq!(plan(&from_network(&net("a", 3, false, None, false, Auth::Other))), Plan::Join);
        assert_eq!(plan(&from_network(&net("a", 3, true, None, false, Auth::Wpa3))), Plan::AskPassword);
        assert_eq!(plan(&from_network(&net("a", 3, true, None, false, Auth::Other))), Plan::Settings);
    }

    #[test]
    fn profile_xml_for_wpa2_and_wpa3_and_escaping() {
        let x = profile_xml("My <Net> & Co", Auth::Wpa2, "pa\"ss&word1", true).unwrap();
        assert!(x.contains("<authentication>WPA2PSK</authentication>"));
        assert!(x.contains("My &lt;Net&gt; &amp; Co"));
        assert!(!x.contains("My <Net>"));
        assert!(x.contains("<connectionMode>auto</connectionMode>"));
        let y = profile_xml("Home", Auth::Wpa3, "password123", false).unwrap();
        assert!(y.contains("WPA3SAE") && y.contains("<connectionMode>manual</connectionMode>"));
        assert!(profile_xml("Corp", Auth::Other, "x", true).is_none());
    }

    #[test]
    fn password_length_rule() {
        assert!(valid_password("12345678"));
        assert!(!valid_password("1234567"));
        assert!(!valid_password(&"a".repeat(64)));
    }
}
