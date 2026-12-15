//! Backend of the Control Centre's extra tiles (flashlight, rotate, screenshot, power mode, read-aloud, app launchers).
//!
//! Everything here is plain functions with no interface. Nothing runs, spawns a thread or allocates a static until it is
//! called: the only statics are `const`-built `Mutex<Option<..>>` that stay empty. The caller (the interface) runs them off the
//! interface thread, because several of them wait on Windows (WMI, DDC/CI, the clipboard, a screen capture).

pub mod adaptive_brightness;
pub mod flashlight;
pub mod power_mode;
pub mod providers;
pub mod rotate;
pub mod screenshot;
pub mod speak_selection;
mod util;
