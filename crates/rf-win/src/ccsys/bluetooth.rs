//! Bluetooth for the control centre's detail panel: the paired devices with their connection state, connect/disconnect where Windows
//! lets a program do it, and the radio switch.
//!
//! Reading and following are `sysstatus::bluetooth`. Windows has no public call that connects an arbitrary device; a headset or
//! speaker is connected and let go through its audio endpoint (`sysstatus::btaudio`). Any other device (mouse, keyboard, phone) is
//! not switched from here: the panel opens Windows' Bluetooth page for it ([`open_settings`]).

use crate::sysstatus::Subscription;
use crate::sysstatus::bluetooth::{self as sys, BluetoothSnapshot, Device};
use crate::sysstatus::btaudio;
use crate::sysstatus::radio::{self, Kind, Power};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
    pub address: Option<String>,
    /// 0..=100 when the device reports it.
    pub battery: Option<u8>,
    /// A click can connect or disconnect it from here (a sound device with a known address).
    pub can_toggle: bool,
}

pub fn from_device(d: &Device) -> BtDevice {
    BtDevice { name: d.name.clone(), connected: d.connected, address: d.address.clone(), battery: d.battery, can_toggle: d.audio && d.address.is_some() }
}

/// What the panel draws.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BtState {
    pub available: bool,
    pub on: bool,
    pub blocked: bool,
    /// Connected first (as `sysstatus` already orders them).
    pub devices: Vec<BtDevice>,
}

pub fn state_of(s: &BluetoothSnapshot) -> BtState {
    BtState { available: s.available, on: s.power == Power::On, blocked: s.power == Power::Disabled, devices: s.devices.iter().map(from_device).collect() }
}

/// Reads once (blocks: a worker thread only).
pub fn devices() -> Vec<BtDevice> {
    state_of(&sys::read_once()).devices
}

/// Follows the panel's list; dropping the result ends the thread. `on_state` is called from that thread.
#[must_use = "dropping the Session ends it"]
pub struct Session(#[allow(dead_code)] Subscription);

pub fn open(on_state: impl Fn(BtState) + Send + Sync + 'static) -> Session {
    Session(sys::subscribe(move |s| on_state(state_of(s))))
}

/// Connects or lets go of a device. Returns at once (a thread does it); the list that follows shows the result. A device that cannot
/// be toggled from here opens Windows' Bluetooth page instead.
pub fn set_connected(device: &BtDevice, connect: bool) {
    let Some(address) = device.address.clone().filter(|_| device.can_toggle) else {
        open_settings();
        return;
    };
    let spawned = std::thread::Builder::new().name("rf-bt-do".into()).spawn(move || {
        if let Err(e) = btaudio::set_connected(&address, connect) {
            log::warn!("bluetooth: {} {address}: {e}", if connect { "connect" } else { "disconnect" });
        }
    });
    if let Err(e) = spawned {
        log::warn!("bluetooth: the thread did not start: {e}");
    }
}

pub fn set_power(on: bool) {
    radio::set(Kind::Bluetooth, on);
}

pub fn open_settings() {
    super::open_settings("ms-settings:bluetooth");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, connected: bool, address: Option<&str>, audio: bool) -> Device {
        Device { name: name.into(), connected, address: address.map(String::from), battery: Some(80), audio, ..Default::default() }
    }

    #[test]
    fn only_sound_devices_with_an_address_toggle() {
        assert!(from_device(&dev("Buds", true, Some("AA:BB"), true)).can_toggle);
        assert!(!from_device(&dev("Mouse", true, Some("AA:BB"), false)).can_toggle);
        assert!(!from_device(&dev("Buds", false, None, true)).can_toggle);
    }

    #[test]
    fn power_maps_to_on_and_blocked() {
        let s = BluetoothSnapshot { available: true, power: Power::Disabled, ..Default::default() };
        let st = state_of(&s);
        assert!(st.available && !st.on && st.blocked);
    }
}
