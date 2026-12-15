//! Backends of the control centre's sliders and its Wi-Fi and Bluetooth detail panels.
//!
//! Most of the work already lives in `sysstatus` (readers, followers, connect). These modules are the thin, panel-shaped face of it:
//! plain data the panels draw (percent, signal, "saved") and the few writes `sysstatus` does not have (forget a network, flush a
//! slider drag). Nothing here starts a thread of its own until a panel opens its follower, and dropping the follower ends it.

pub mod bluetooth;
pub mod brightness;
pub mod throttle;
pub mod wifi;

use std::path::Path;
use std::time::Duration;

/// Opens a Windows Settings page (`ms-settings:...`) as the shell does for a click; returns at once, the work is on a thread.
pub fn open_settings(uri: &'static str) {
    std::thread::spawn(move || {
        let ok = crate::sta::call(Duration::from_secs(15), move || crate::shell::open(Path::new(uri))).and_then(Result::ok);
        if ok.is_none() {
            log::warn!("ccsys: cannot open {uri}");
        }
    });
}
