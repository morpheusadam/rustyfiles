//! Sizes (and the few colours Palette has no name for) shared by the top bar and the Rufy Center, on rustyfiles' own scale.

use gpui_kit::*;

/// The Rufy Center's slider: a caption line over a pill with a round thumb.
pub const SLIDER_H: f32 = 40.0;
pub const CAP_H: f32 = 22.0;
pub const CAP_GAP: f32 = 4.0;
/// Height of one slider row.
pub const ROW_H: f32 = CAP_H + CAP_GAP + SLIDER_H;
pub const TEXT_VALUE: f32 = 14.0;
pub const TEXT_LABEL: f32 = 13.0;
pub const BUBBLE_H: f32 = 28.0;
/// The volume is written at most every 33 ms while dragging (30 Hz).
pub const VOL_GAP_MS: u64 = 33;
/// How long after a local write the system's echo of the volume is ignored.
pub const ECHO_MS: u64 = 250;

/// The slider's thumb.
pub fn thumb() -> Hsla {
    Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 }
}
