//! Colours and small pure helpers the panels share.

use gpui_kit::*;

use crate::topbar::cc_theme::Tokens;

/// The colours of one theme in one mode, ready to paint with.
#[derive(Clone, Copy)]
pub(super) struct Pal {
    pub text: Hsla,
    pub dim: Hsla,
    /// A row or a track.
    pub module: Hsla,
    /// A thin separator.
    pub line: Hsla,
    pub accent: Hsla,
    pub danger: Hsla,
}

fn tint((c, a): (u32, u8)) -> Hsla {
    rgba((c << 8) | u32::from(a)).into()
}

pub(super) fn pal(t: &Tokens, dark: bool) -> Pal {
    let text: Hsla = if dark { rgba(0xFFFF_FFFF).into() } else { rgba(0x1114_18FF).into() };
    let mut dim = text;
    dim.a = 0.6;
    let mut line = text;
    line.a = f32::from(t.border_alpha) / 255.0 * 0.5;
    Pal {
        text,
        dim,
        module: tint(if dark { t.module_dark } else { t.module_light }),
        line,
        accent: rgba((t.accent << 8) | 0xFF).into(),
        danger: rgba(0xE811_23FF).into(),
    }
}

/// Where along a track the pointer is, 0.0 to 1.0. `inverted` is for a vertical track (the top is full).
pub(super) fn fraction_at(pos: f32, start: f32, len: f32, inverted: bool) -> f32 {
    if len <= 0.0 {
        return 0.0;
    }
    let f = ((pos - start) / len).clamp(0.0, 1.0);
    if inverted { 1.0 - f } else { f }
}

/// The signal icon for 0..=5 bars.
pub(super) fn wifi_icon(bars: u8) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName as L;
    match bars {
        0 => L::WifiZero,
        1 | 2 => L::WifiLow,
        3 | 4 => L::WifiHigh,
        _ => L::Wifi,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_is_clamped() {
        assert_eq!(fraction_at(50.0, 0.0, 100.0, false), 0.5);
        assert_eq!(fraction_at(-10.0, 0.0, 100.0, false), 0.0);
        assert_eq!(fraction_at(500.0, 0.0, 100.0, false), 1.0);
        assert_eq!(fraction_at(5.0, 5.0, 0.0, false), 0.0);
    }

    #[test]
    fn vertical_is_full_at_the_top() {
        assert_eq!(fraction_at(0.0, 0.0, 100.0, true), 1.0);
        assert_eq!(fraction_at(100.0, 0.0, 100.0, true), 0.0);
        assert_eq!(fraction_at(25.0, 0.0, 100.0, true), 0.75);
    }

    #[test]
    fn bars_pick_an_icon() {
        use gpui_kit::assets::IconName as L;
        assert!(matches!(wifi_icon(0), L::WifiZero));
        assert!(matches!(wifi_icon(2), L::WifiLow));
        assert!(matches!(wifi_icon(5), L::Wifi));
    }
}
