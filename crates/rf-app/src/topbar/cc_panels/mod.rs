//! Control Center parts that talk to the system: the sliders (displays and master volume) and the Wi-Fi and Bluetooth detail views.
//!
//! Each part is a GPUI entity built from a `&'static Tokens` (`cc_theme`), so the shell mounts it and the theme picker restyles it:
//!
//! * `SlidersSection::new(tokens, cx)`: one slider per display and the master volume, drawn as the theme's `SliderShape`.
//! * `WifiPanel::new(tokens, window, cx)`: the networks in range, join with a password, forget.
//! * `BtPanel::new(tokens, cx)`: the paired devices, connect and disconnect.
//!
//! Every entity has `on_open(cx)` and `on_close(cx)`. Nothing runs while it is closed: `on_open` starts the system followers and the
//! task that carries their news to the view, `on_close` drops them (their threads end). All system calls run off the UI thread.

mod bt_panel;
mod common;
mod mixer_panel;
mod sliders;
mod wifi_panel;

#[allow(unused_imports)]
pub use bt_panel::BtPanel;
#[allow(unused_imports)]
pub use mixer_panel::MixerPanel;
#[allow(unused_imports)]
pub use sliders::{BAR_H, OpenMixer, SlidersSection};
#[allow(unused_imports)]
pub use wifi_panel::WifiPanel;
