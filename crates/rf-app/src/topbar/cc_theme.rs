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

pub const IOS: Tokens = Tokens {
    name: "iOS cam",
    panel_dark: (0x1C1C1E, 150),
    panel_light: (0xF2F2F7, 170),
    module_dark: (0x3A3A3C, 130),
    module_light: (0xFFFFFF, 150),
    border: 0.5,
    border_alpha: 40,
    glow: 0.0,
    radius_panel: 28.0,
    radius_module: 20.0,
    radius_tile: 999.0,
    pad: 12.0,
    gap: 10.0,
    text_body: 13.0,
    text_small: 11.0,
    text_big: 28.0,
    bold: false,
    mono_numerals: false,
    system_accent: true,
    accent: 0x0A84FF,
    toggle: ToggleShape::Round,
    slider: SliderShape::TallPill,
    open_ms: 180,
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
