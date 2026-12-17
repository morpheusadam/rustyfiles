//! The top bar's ready-made looks. One table, one row per template: the numbers a template sets (size, margins, fills, chips, which
//! readings get an icon), so a look is tuned in one place. The user's own height and text size, when set, win over a row.

use crate::dock::look::Tint;

/// The colours every template shares (usage readings and accents).
pub const ACCENT: u32 = 0x60CDFF;
pub const WARN: u32 = 0xFFB340;
pub const CRITICAL: u32 = 0xFF6B6B;
pub const OK: u32 = 0x6CCB5F;
pub const POWER: u32 = 0xFF8A8A;

/// Premium glass tokens (mockup section 3, Glass): bar outline, top highlight, chip wash and border, the accent glow of a hovered
/// button, the share of the template's fill kept while the engine's glass is behind the bar, and the fade-in at start (ms).
pub const PREMIUM_OUTLINE: f32 = 0.22;
pub const PREMIUM_HIGHLIGHT: f32 = 0.08;
pub const PREMIUM_CHIP_FILL: f32 = 0.12;
pub const PREMIUM_CHIP_BORDER: f32 = 0.0;
pub const PREMIUM_HOVER_GLOW: f32 = 0.16;
pub const PREMIUM_FILL_SHARE: f32 = 0.45;
/// The bar's pop when it starts: 0.9 s, 14 px up, on a spring of stiffness 300 and damping 22 (the mockup's `--sp`).
pub const BAR_POP_MS: u64 = 900;
pub const BAR_POP_PX: f32 = 14.0;

/// A damped spring (mass 1, stiffness 300, damping 22) at progress `t` of the 0.9 s pop: 0 at the start, about 1 at the end.
pub fn bar_spring(t: f32) -> f32 {
    let secs = t.clamp(0.0, 1.0) * (BAR_POP_MS as f32 / 1000.0);
    let (k, c) = (300.0f32, 22.0f32);
    let wn = k.sqrt();
    let zeta = c / (2.0 * wn);
    let wd = wn * (1.0 - zeta * zeta).sqrt();
    let decay = (-zeta * wn * secs).exp();
    1.0 - decay * ((wd * secs).cos() + zeta * wn / wd * (wd * secs).sin())
}

/// A reading is drawn on a rounded chip when a template asks for one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chip {
    pub height: f32,
    pub pad: f32,
    pub radius: f32,
    /// Opacity of the white (dark theme) or black (light theme) wash, and of its border.
    pub fill: f32,
    pub border: f32,
    /// Whether the buttons for Windows' own surfaces sit on chips too (else only the readings do).
    pub buttons: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Template {
    /// Turkish source text; translated where it is drawn.
    pub name: &'static str,
    pub height: f32,
    pub font: f32,
    pub time_font: f32,
    pub icon: f32,
    /// Icons in front of the readings (else a short word).
    pub icons: bool,
    /// Small usage bars after CPU and memory.
    pub bars: bool,
    /// Distance from the screen's edges; the bar floats when it is not 0.
    pub margin: f32,
    pub radius: f32,
    /// The bar's fill (RGB of the dark look) and opacity.
    pub fill: (u32, f32),
    /// Opacity of the 1 px outline (all round when floating, else only below).
    pub outline: f32,
    pub shadow: bool,
    pub chip: Option<Chip>,
    /// Space between neighbours, and the bar's side padding.
    pub gap: f32,
    pub pad_x: f32,
    /// Three separate bars (left, middle, right) instead of one.
    pub islands: bool,
    /// How many launcher buttons show.
    pub launchers: Option<usize>,
    /// The longest a media title may be before it is cut (letters; 0 hides it).
    #[allow(dead_code)]
    pub media: usize,
}

const CLASSIC: Template = Template {
    name: "Klasik şablon",
    height: 32.0,
    font: 12.5,
    time_font: 14.0,
    icon: 16.0,
    icons: true,
    bars: true,
    margin: 0.0,
    radius: 0.0,
    fill: (0x14161C, 0.97),
    outline: 0.08,
    shadow: false,
    chip: None,
    gap: 10.0,
    pad_x: 10.0,
    islands: false,
    launchers: None,
    media: 28,
};

const PILLS: Template = Template {
    name: "Hap şablonu",
    height: 36.0,
    font: 12.5,
    time_font: 15.0,
    icon: 16.0,
    icons: true,
    bars: true,
    margin: 0.0,
    radius: 0.0,
    fill: (0x181A22, 0.55),
    outline: 0.07,
    shadow: false,
    chip: Some(Chip { height: 26.0, pad: 12.0, radius: 18.0, fill: 0.12, border: 0.06, buttons: true }),
    gap: 6.0,
    pad_x: 6.0,
    islands: false,
    launchers: None,
    media: 18,
};

const GLASS: Template = Template {
    name: "Cam şablonu",
    height: 38.0,
    font: 12.5,
    time_font: 15.0,
    icon: 16.0,
    icons: true,
    bars: true,
    margin: 8.0,
    radius: 14.0,
    fill: (0x1A1C26, 0.58),
    outline: 0.12,
    shadow: true,
    chip: Some(Chip { height: 28.0, pad: 8.0, radius: 8.0, fill: 0.06, border: 0.0, buttons: false }),
    gap: 6.0,
    pad_x: 12.0,
    islands: false,
    launchers: None,
    media: 18,
};

const MINIMAL: Template = Template {
    name: "Sade şablon",
    height: 28.0,
    font: 12.0,
    time_font: 13.0,
    icon: 15.0,
    icons: false,
    bars: false,
    margin: 0.0,
    radius: 0.0,
    fill: (0x0E1016, 0.82),
    outline: 0.0,
    shadow: false,
    chip: None,
    gap: 14.0,
    pad_x: 14.0,
    islands: false,
    launchers: Some(4),
    media: 0,
};

const ISLAND: Template = Template {
    name: "Ada şablonu",
    height: 38.0,
    font: 12.5,
    time_font: 15.0,
    icon: 16.0,
    icons: true,
    bars: true,
    margin: 8.0,
    radius: 12.0,
    fill: (0x1A1C26, 0.60),
    outline: 0.12,
    shadow: true,
    chip: None,
    gap: 8.0,
    pad_x: 12.0,
    islands: true,
    launchers: Some(8),
    media: 28,
};

impl Template {
    /// Classic, Pills, Glass, Minimal, Island: the number the setting keeps is the index.
    pub const ALL: [Template; 5] = [CLASSIC, PILLS, GLASS, MINIMAL, ISLAND];

    pub fn of(id: u8) -> Template {
        Self::ALL[usize::from(id).min(Self::ALL.len() - 1)]
    }

    /// The same look in premium glass: a lighter outline floor, a shadow when it floats, and glass chips (not on the text-first minimal one).
    pub fn premium(mut self) -> Template {
        self.outline = self.outline.max(PREMIUM_OUTLINE);
        self.shadow = self.shadow || self.margin > 0.0;
        self.chip = match self.chip {
            Some(c) => Some(Chip { fill: c.fill, border: c.border.max(PREMIUM_CHIP_BORDER), ..c }),
            None => None,
        };
        self
    }

    /// What the bar's window needs in height: the bar and its margin above and below (the shadow falls into the lower one).
    pub fn band(&self, height: f32) -> f32 {
        height + 2.0 * self.margin
    }

    /// The bar's fill: the template's dark colour, or a light one at the same opacity.
    pub fn fill_tint(&self, dark: bool) -> Tint {
        Tint::new(if dark { self.fill.0 } else { 0xF3F3F3 }, self.fill.1)
    }

    /// A wash of white on a dark bar, of black on a light one.
    pub fn wash(dark: bool, alpha: f32) -> Tint {
        Tint::new(if dark { 0xFFFFFF } else { 0x000000 }, alpha)
    }
}

/// The colour of a usage reading: the text's own below 80 %, warning above, critical above 95.
pub fn usage_rgb(pct: u8) -> Option<u32> {
    match pct {
        96..=u8::MAX => Some(CRITICAL),
        81..=95 => Some(WARN),
        _ => None,
    }
}

#[allow(dead_code)]
/// A title cut to `max` letters with an ellipsis (0: no limit).
pub fn cut(title: &str, max: usize) -> String {
    if max == 0 || title.chars().count() <= max {
        return title.to_string();
    }
    let mut out: String = title.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_number_is_the_last_template() {
        assert_eq!(Template::of(0).name, CLASSIC.name);
        assert_eq!(Template::of(200).name, ISLAND.name);
    }

    #[test]
    fn usage_turns_warm_above_eighty() {
        assert_eq!(usage_rgb(80), None);
        assert_eq!(usage_rgb(81), Some(WARN));
        assert_eq!(usage_rgb(96), Some(CRITICAL));
    }

    #[test]
    fn a_long_title_is_cut_to_the_limit() {
        assert_eq!(cut("abcdefghij", 5), "abcd\u{2026}");
        assert_eq!(cut("abc", 5), "abc");
        assert_eq!(cut("abcdefghij", 0), "abcdefghij");
    }
}
