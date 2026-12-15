//! The Control Center's widgets: small self-contained panels (clock, calendar, weather, feed, rings, notes, clipboard, timer, mixer)
//! the panel lays out in a grid and the user adds or removes in its edit mode.
//!
//! A widget costs nothing while the panel is closed: it owns no thread, timer or socket. Whatever it needs from the network or the
//! system is fetched in [`CcWidget::on_open`], which runs once each time the panel opens, and cached by the widget itself (weather and
//! feeds for 15 minutes). The widgets the user has not added are never constructed.
//!
//! To add one: put it in its own file here, implement [`CcWidget`], and list it in [`REGISTRY`].

use gpui_kit::*;

mod calendar;
mod cfg;
mod clipboard;
mod clock;
mod feed;
mod mixer;
mod net;
mod notes;
mod rings;
mod style;
mod timer;
mod weather;

/// How much of the panel's grid a widget takes. The panel is two columns wide; a row is one cell high.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// One cell (a square).
    Small,
    /// Two cells side by side or one over the other (a half-height wide tile is not used).
    Medium,
    /// The panel's full width, one row.
    Wide,
}

impl Size {
    /// Columns and rows of the grid it covers.
    pub const fn cells(self) -> (u8, u8) {
        match self {
            Size::Small => (1, 1),
            Size::Medium => (1, 2),
            Size::Wide => (2, 1),
        }
    }
}

/// What a widget needs to draw itself in the panel's glass look.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// The system theme is dark.
    pub dark: bool,
    /// Primary and secondary text, and the accent, as 0xRRGGBB (the panel's glass keeps them above 4.5:1).
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    /// Pixels the widget's cell is wide and high (its own size, not the grid's).
    pub width: f32,
    pub height: f32,
    /// The look the user picked (iOS, Material, rice): radii, blur, borders, motion.
    pub tokens: &'static super::cc_theme::Tokens,
}

pub trait CcWidget {
    /// Stable id stored in `topbar.json` (lower case, no spaces).
    fn id(&self) -> &'static str;
    /// Name shown in the Add-widget sheet (Turkish source text; the panel translates it with `crate::i18n::t`).
    fn title(&self) -> &'static str;
    /// Its size in the panel.
    fn size(&self) -> Size;
    /// Draws the widget from what it holds now. Must not block or fetch.
    fn render(&self, ctx: &Ctx) -> AnyElement;
    /// The panel has just opened: start a fetch or refresh here (on a thread of its own, result kept for the next `render`).
    /// Default: nothing to fetch.
    fn on_open(&mut self) {}
    /// The panel has closed: drop whatever is not worth keeping (images, big buffers). Default: nothing.
    fn on_close(&mut self) {}
}

/// Every widget the Add-widget sheet offers: id, title, size and a constructor. The widgets agent appends here.
pub type Make = fn() -> Box<dyn CcWidget>;
pub const REGISTRY: &[(&str, &str, Size, Make)] = &[
    ("clock", "Saat", Size::Wide, clock::make),
    ("calendar", "Takvim", Size::Medium, calendar::make),
    ("weather", "Hava durumu", Size::Small, weather::make),
    ("feed", "Haberler", Size::Medium, feed::make),
    ("rings", "Sistem", Size::Small, rings::make),
    ("notes", "Not", Size::Small, notes::make),
    ("clipboard", "Pano", Size::Medium, clipboard::make),
    ("timer", "Zamanlayıcı", Size::Small, timer::make),
    ("mixer", "Ses karıştırıcı", Size::Medium, mixer::make),
];
