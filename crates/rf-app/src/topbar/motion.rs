//! Motion of the top bar's panels (the Control Center, the power panel, the notification Center and the Wi-Fi / Bluetooth detail
//! views). With "Android style sliding panels" on (the default) a panel slides down from the bar while it fades in (about 300 ms, the
//! mockup's spring), and slides back up while it fades out (about 160 ms) before its window is put away. A window has no scale, so
//! the slide carries the spring. With the setting off, or when animations are off (the app's switch or Windows' own), the panels keep
//! their older behaviour. Nothing here runs by itself: a panel animates only through `with_animation` while it is moving.

use crate::settings::Settings;

/// The slide in, milliseconds (the mockup's `pop`, 300 ms of its 900 ms spring are the part that moves).
pub const IN_MS: u64 = 300;
/// The slide out: quicker than the way in.
pub const OUT_MS: u64 = 160;
/// How far a panel travels, logical px: it starts this far above its place (the window clips it under the bar).
pub const SLIDE_PX: f32 = 26.0;
/// How far a detail view (Wi-Fi, Bluetooth) travels sideways.
pub const DETAIL_PX: f32 = 22.0;

/// Whether the panels slide now: the setting is on and animations are allowed. Reads the settings file, so a panel asks once when it
/// opens and keeps the answer.
pub fn slide_on() -> bool {
    crate::settings::animations() && Settings::load_readonly().unwrap_or_default().topbar_slide_panels
}

/// The spring of the mockup (`--sp`) reduced to one number per frame: quick start, a small overshoot, then rest. 0 at 0, 1 at 1.
pub fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.2f32, 2.2f32);
    let x = t - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

/// One frame of the way in at progress `t` (0..1): the opacity and the offset from its place (logical px, up is negative; never
/// below its place, so the overshoot of the spring does not push the panel past the bottom of its window).
pub fn enter_frame(t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    ((t * 2.0).min(1.0), (-SLIDE_PX * (1.0 - spring(t))).min(0.0))
}

/// One frame of the way out at progress `t` (0..1): fades and rises a little.
pub fn exit_frame(t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (1.0 - t * t, -SLIDE_PX * 0.6 * t * (2.0 - t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_starts_at_zero_and_ends_at_one() {
        assert!(spring(0.0).abs() < 1e-4);
        assert!((spring(1.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_way_in_never_goes_below_its_place() {
        for i in 0..=100 {
            let (o, y) = enter_frame(i as f32 / 100.0);
            assert!((0.0..=1.0).contains(&o) && y <= 0.0);
        }
        assert_eq!(enter_frame(1.0), (1.0, 0.0));
    }

    #[test]
    fn the_way_out_ends_invisible() {
        assert_eq!(exit_frame(0.0), (1.0, 0.0));
        assert!(exit_frame(1.0).0.abs() < 1e-4);
    }
}
