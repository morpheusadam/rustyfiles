//! The Control Center's looks. Every tile and widget reads its colours, shapes and sizes from [`Tokens`]; nothing in them is styled by
//! hand, so a theme is one more row of constants here and switching is instant: the tokens are `const` data, nothing stays loaded per
//! theme. The setting is `Settings::cc_theme` (0 iOS, 1 Material, 2 Rice).
//!
//! The looks are drawn from scratch from their general character (rounded glass; tonal surfaces and pill toggles; dark flat dense panels
//! with one vivid accent and thin borders); no code or asset of any other project is used.

/// How a toggle is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleShape {
    /// A big round button.
    Round,
    /// A wide pill with the label inside.
    Pill,
    /// A flat rounded square.
    Square,
}

/// How a slider (volume, brightness) is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderShape {
    /// A tall pill filled from the bottom, the icon inside the track.
    TallPill,
    /// A thick horizontal bar with a round handle.
    WideBar,
    /// A thin line with a small square handle.
    Hairline,
}

/// The design tokens of one theme. Colours are 0xRRGGBB; alphas are 0..=255.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub name: &'static str,
    /// Panel and module fills (dark and light system theme): colour and alpha.
    pub panel_dark: (u32, u8),
    pub panel_light: (u32, u8),
    pub module_dark: (u32, u8),
    pub module_light: (u32, u8),
    /// Border width in pixels (0: none) and its alpha over the text colour.
    pub border: f32,
    pub border_alpha: u8,
    /// A soft glow around the accent parts, in pixels (0: none).
    pub glow: f32,
    /// Corner radii: panel, module, tile.
    pub radius_panel: f32,
    pub radius_module: f32,
    pub radius_tile: f32,
    /// Padding inside a module and the gap between modules.
    pub pad: f32,
    pub gap: f32,
    /// Text sizes: body, small, big (the clock and numerals).
    pub text_body: f32,
    pub text_small: f32,
    pub text_big: f32,
    /// Bold type (Material), and monospace numerals (Rice).
    pub bold: bool,
    pub mono_numerals: bool,
    /// The accent is taken from the system (`true`) or is this theme's own `accent`.
    pub system_accent: bool,
    pub accent: u32,
    pub toggle: ToggleShape,
    pub slider: SliderShape,
    /// Opening: milliseconds and whether it springs (iOS) or just fades (the others).
    pub open_ms: u16,
    pub spring: bool,
}

/// The v6 (mockup section 7) look, measured from `mockup.html` (`.qp.cc2`, `.m`, `.m.hp`, `.pwr3`): every number the Control Center
/// draws with in the default theme. Sizes are logical px, colours 0xRRGGBB, alphas 0..=255.
pub mod v6 {
    pub const PANEL_W: f32 = 372.0;
    pub const PANEL_PAD: f32 = 14.0;
    pub const PANEL_RADIUS: f32 = 36.0;
    pub const GAP: f32 = 10.0;
    /// The glass: the mockup's two white-over-navy layers flattened, and its 1px light border (rgba(255,255,255,.22)).
    pub const PANEL_FILL: (u32, u8) = (0x23283A, 226);
    pub const BORDER_ALPHA: u8 = 56;
    /// A module (`.m`): radius 26, fill rgba(255,255,255,.14).
    pub const MODULE_RADIUS: f32 = 26.0;
    pub const MODULE_FILL: (u32, u8) = (0xFFFFFF, 36);
    /// The connectivity and the Now Playing cards: 164 high, spanning two of the four columns.
    pub const TOP_H: f32 = 164.0;
    pub const ROUND_BTN: f32 = 56.0;
    pub const ROUND_ICON: f32 = 22.0;
    pub const OFF_FILL: (u32, u8) = (0xFFFFFF, 41);
    pub const BLUE: u32 = 0x0A84FF;
    pub const PURPLE: u32 = 0x5E5CE6;
    pub const GREY: u32 = 0x8E8E93;
    pub const MEDIA_FROM: (u32, u8) = (0xFF78A0, 140);
    pub const MEDIA_TO: (u32, u8) = (0x785AFF, 128);
    pub const MEDIA_FILL: (u32, u8) = (0xA566D0, 230);
    pub const MEDIA_PAD: f32 = 14.0;
    pub const MEDIA_TITLE: f32 = 13.0;
    pub const MEDIA_ARTIST: f32 = 11.0;
    /// A slider pill (`.m.hp`): 44 high, radius 22, 14px side padding, 10px icon gap, 12.5px text, weight 600, dark text on the white fill.
    pub const SLIDER_H: f32 = 44.0;
    pub const SLIDER_PAD: f32 = 14.0;
    pub const SLIDER_GAP: f32 = 10.0;
    pub const SLIDER_TEXT: f32 = 12.5;
    pub const SLIDER_FILL: (u32, u8) = (0xFFFFFF, 242);
    pub const SLIDER_REST: (u32, u8) = (0x4A4C58, 255);
    pub const SLIDER_ON_FILL: u32 = 0x1B1B24;
    /// Clock and weather cards: 92 high, 12px padding.
    pub const CARD_H: f32 = 92.0;
    pub const CARD_PAD: f32 = 12.0;
    pub const CLOCK_FACE: f32 = 58.0;
    pub const CLOCK_TIME: f32 = 26.0;
    pub const CLOCK_DATE: f32 = 11.0;
    pub const ORANGE: u32 = 0xFF9F0A;
    pub const WX_FROM: (u32, u8) = (0x50A0FF, 90);
    pub const WX_TO: (u32, u8) = (0xFFFFFF, 31);
    pub const WX_FILL: (u32, u8) = (0x4C86D8, 150);
    pub const WX_TEMP: f32 = 30.0;
    pub const WX_SMALL: f32 = 11.0;
    pub const WX_ICON: f32 = 28.0;
    /// The feed card: 12px/14px padding, 7px row gap, 13px header with a 16px orange icon, 12px rows, 6px blue dots, 10.5px times.
    pub const FEED_H: f32 = 110.0;
    pub const FEED_PAD_Y: f32 = 12.0;
    pub const FEED_PAD_X: f32 = 14.0;
    pub const FEED_GAP: f32 = 7.0;
    pub const FEED_HEAD: f32 = 13.0;
    pub const FEED_ICON: f32 = 16.0;
    pub const FEED_ROW: f32 = 12.0;
    pub const FEED_DOT: f32 = 6.0;
    pub const FEED_TIME: f32 = 10.5;
    /// The power row (`.pwr3`): five 48px round buttons on rgba(255,255,255,.16), the shutdown one rgba(255,69,58,.45), 4px above.
    pub const POWER_BTN: f32 = 48.0;
    pub const POWER_PAD_TOP: f32 = 4.0;
    pub const POWER_PAD_X: f32 = 6.0;
    pub const POWER_FILL: (u32, u8) = (0xFFFFFF, 41);
    pub const POWER_OFF_FILL: (u32, u8) = (0xFF453A, 115);
    /// Motion: open spring 300ms, close 150ms, press bounce 120ms; the panel starts at 96% scale, 8px above.
    pub const OPEN_MS: u64 = 300;
    pub const CLOSE_MS: u64 = 150;
    pub const PRESS_MS: u64 = 120;
    pub const OPEN_SCALE: f32 = 0.96;
    pub const OPEN_SLIDE: f32 = 8.0;
    pub const PRESS_SCALE: f32 = 0.94;
    pub const FADE_MS: u64 = 180;
    /// The scroll value bubble (HUD) of the sliders and how long it stays after the last wheel notch.
    pub const HUD_MS: u64 = 1000;
    pub const HUD_FADE_MS: u64 = 220;
    pub const WHEEL_STEP: f32 = 0.02;
    pub const WHEEL_STEP_FINE: f32 = 0.005;
    pub const WRITE_GAP_MS: u64 = 120;
    pub const SLIDER_EASE_MS: u64 = 140;
}

pub const IOS: Tokens = Tokens {
    name: "iOS cam",
    panel_dark: v6::PANEL_FILL,
    panel_light: (0xF2F2F7, 230),
    module_dark: v6::MODULE_FILL,
    module_light: (0xFFFFFF, 190),
    border: 1.0,
    border_alpha: v6::BORDER_ALPHA,
    glow: 0.0,
    radius_panel: v6::PANEL_RADIUS,
    radius_module: v6::MODULE_RADIUS,
    radius_tile: 999.0,
    pad: v6::PANEL_PAD,
    gap: v6::GAP,
    text_body: 13.0,
    text_small: 11.0,
    text_big: v6::CLOCK_TIME,
    bold: false,
    mono_numerals: false,
    system_accent: false,
    accent: v6::BLUE,
    toggle: ToggleShape::Round,
    slider: SliderShape::WideBar,
    open_ms: 300,
    spring: true,
};

pub const MATERIAL: Tokens = Tokens {
    name: "Material",
    panel_dark: (0x1D1B20, 235),
    panel_light: (0xFEF7FF, 240),
    module_dark: (0x2B2930, 255),
    module_light: (0xECE6F0, 255),
    border: 0.0,
    border_alpha: 0,
    glow: 0.0,
    radius_panel: 32.0,
    radius_module: 24.0,
    radius_tile: 20.0,
    pad: 16.0,
    gap: 8.0,
    text_body: 14.0,
    text_small: 12.0,
    text_big: 32.0,
    bold: true,
    mono_numerals: false,
    system_accent: true,
    accent: 0xD0BCFF,
    toggle: ToggleShape::Pill,
    slider: SliderShape::WideBar,
    open_ms: 220,
    spring: false,
};

pub const RICE: Tokens = Tokens {
    name: "Rice",
    panel_dark: (0x0F1117, 235),
    panel_light: (0xEEF0F4, 240),
    module_dark: (0x171A22, 255),
    module_light: (0xFFFFFF, 255),
    border: 1.0,
    border_alpha: 70,
    glow: 8.0,
    radius_panel: 10.0,
    radius_module: 6.0,
    radius_tile: 6.0,
    pad: 8.0,
    gap: 6.0,
    text_body: 12.0,
    text_small: 10.0,
    text_big: 40.0,
    bold: false,
    mono_numerals: true,
    system_accent: false,
    accent: 0xFF5DA2,
    toggle: ToggleShape::Square,
    slider: SliderShape::Hairline,
    open_ms: 120,
    spring: false,
};

impl Tokens {
    pub const ALL: [&'static Tokens; 3] = [&IOS, &MATERIAL, &RICE];

    /// The theme of a setting value (an unknown value is the default, iOS).
    pub fn of(v: u8) -> &'static Tokens {
        Self::ALL.get(v as usize).copied().unwrap_or(&IOS)
    }
}

/// The picker on the Top bar page.
pub fn choices() -> Vec<(u8, String)> {
    Tokens::ALL.iter().enumerate().map(|(i, t)| (i as u8, crate::i18n::t(t.name).to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_value_is_ios_and_the_rest_are_in_order() {
        assert_eq!(Tokens::of(0).name, IOS.name);
        assert_eq!(Tokens::of(1).name, MATERIAL.name);
        assert_eq!(Tokens::of(2).name, RICE.name);
        assert_eq!(Tokens::of(200).name, IOS.name);
    }
}
