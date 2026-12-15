//! What every widget draws with: the Control Center's design tokens (`cc_theme.rs`) turned into GPUI values. A widget holds no colour,
//! radius, size or font of its own; it asks [`Look`].
//!
//! The tokens are read through [`tokens`], the one place that knows where they come from. Today that is the `cc_theme` setting, read
//! when the panel opens ([`refresh_theme`]); when the panel's `Ctx` carries the tokens, only [`tokens`] changes.

use std::sync::atomic::{AtomicU8, Ordering};

use gpui_kit::*;

use super::Ctx;
use crate::dock::look::Tint;
use crate::topbar::cc_theme::{SliderShape, Tokens};

static THEME: AtomicU8 = AtomicU8::new(0);

/// Sets the theme by its setting value (0 iOS, 1 Material, 2 Rice).
pub fn set_theme(v: u8) {
    THEME.store(v, Ordering::Relaxed);
}

/// Reads the `cc_theme` setting again. Called by each widget's `on_open`, so a change in Settings shows at the next opening.
pub fn refresh_theme() {
    set_theme(crate::settings::Settings::load().cc_theme);
}

pub fn tokens(_ctx: &Ctx) -> &'static Tokens {
    Tokens::of(THEME.load(Ordering::Relaxed))
}

fn tint((rgb, alpha): (u32, u8)) -> Hsla {
    Tint::new(rgb, f32::from(alpha) / 255.0).hsla()
}

/// The tokens and the panel's colours of one widget, ready to style with.
#[derive(Clone, Copy)]
pub struct Look {
    pub tk: &'static Tokens,
    pub ctx: Ctx,
}

impl Look {
    pub fn new(ctx: &Ctx) -> Look {
        Look { tk: tokens(ctx), ctx: *ctx }
    }

    pub fn text(&self) -> Hsla {
        Tint::new(self.ctx.text, 1.0).hsla()
    }

    pub fn muted(&self) -> Hsla {
        Tint::new(self.ctx.muted, 1.0).hsla()
    }

    pub fn accent(&self) -> Hsla {
        Tint::new(if self.tk.system_accent { self.ctx.accent } else { self.tk.accent }, 1.0).hsla()
    }

    /// A faint wash of the text colour: tracks of rings and sliders, the cells of a grid.
    pub fn track(&self) -> Hsla {
        Tint::new(self.ctx.text, 0.14).hsla()
    }

    /// The accent, faded: a highlighted cell.
    pub fn accent_soft(&self) -> Hsla {
        Tint::new(if self.tk.system_accent { self.ctx.accent } else { self.tk.accent }, 0.28).hsla()
    }

    /// A tile of the panel: the module fill, the theme's radius, padding and border; a column that fills the widget's cell.
    pub fn module(&self) -> Div {
        let fill = if self.ctx.dark { self.tk.module_dark } else { self.tk.module_light };
        let d = div().w(px(self.ctx.width)).h(px(self.ctx.height)).p(px(self.tk.pad)).flex().flex_col().overflow_hidden();
        let d = d.rounded(px(self.tk.radius_module)).bg(tint(fill)).text_size(px(self.tk.text_body)).text_color(self.text());
        if self.tk.border > 0.0 {
            // the glow of a theme that has one is drawn as an accent-coloured edge
            let edge = if self.tk.glow > 0.0 { self.accent() } else { Tint::new(self.ctx.text, f32::from(self.tk.border_alpha) / 255.0).hsla() };
            d.border_1().border_color(edge)
        } else {
            d
        }
    }

    /// A small label line (a title, a date, a caption).
    pub fn small(&self, s: impl Into<SharedString>) -> Div {
        self.numerals(div()).text_size(px(self.tk.text_small)).text_color(self.muted()).child(s.into())
    }

    /// Body text.
    pub fn body(&self, s: impl Into<SharedString>) -> Div {
        div().text_size(px(self.tk.text_body)).when_bold(self.tk.bold).child(s.into())
    }

    /// Big numerals (the clock, a temperature): bold in Material, monospace and accent-coloured in Rice.
    pub fn big(&self, s: impl Into<SharedString>) -> Div {
        let d = self.numerals(div()).text_size(px(self.tk.text_big)).child(s.into());
        let d = d.when_bold(self.tk.bold);
        if self.tk.glow > 0.0 { d.text_color(self.accent()) } else { d.text_color(self.text()) }
    }

    /// Monospace for the themes that want numerals in it.
    pub fn numerals(&self, d: Div) -> Div {
        if self.tk.mono_numerals { d.font_family("Consolas") } else { d }
    }

    /// A rounded button (a preset, a toggle): its radius follows the theme's tile radius, but never rounder than half its height.
    pub fn button(&self, id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, h: f32) -> Stateful<Div> {
        let r = self.tk.radius_tile.min(h / 2.0);
        let fill = if on { self.accent() } else { self.track() };
        // text on the accent is the module's own fill, opaque: dark on a light accent and the other way round
        let on_accent = tint((if self.ctx.dark { self.tk.module_dark.0 } else { self.tk.module_light.0 }, 255));
        let colour = if on { on_accent } else { self.text() };
        let hover = self.accent_soft();
        div()
            .id(id.into())
            .h(px(h))
            .px(px(self.tk.pad * 0.75))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(r))
            .bg(fill)
            .text_color(colour)
            .text_size(px(self.tk.text_small))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(label.into())
    }

    /// Thickness and corner radius of the theme's slider.
    pub fn slider_dims(&self) -> (f32, f32) {
        match self.tk.slider {
            SliderShape::TallPill => (10.0, 5.0),
            SliderShape::WideBar => (12.0, 6.0),
            SliderShape::Hairline => (3.0, 0.0),
        }
    }

    /// A bar of `percent` 0..=100 across `w` pixels in the theme's slider shape: thick and round, or a hairline. Not interactive.
    pub fn bar(&self, percent: f32, w: f32) -> Div {
        let (h, r) = self.slider_dims();
        let fill = (w * percent.clamp(0.0, 100.0) / 100.0).max(0.0);
        div().w(px(w)).h(px(h)).rounded(px(r)).bg(self.track()).overflow_hidden().child(div().w(px(fill)).h(px(h)).bg(self.accent()))
    }
}

/// `bold` as a builder step.
trait WhenBold {
    fn when_bold(self, on: bool) -> Self;
}

impl WhenBold for Div {
    fn when_bold(self, on: bool) -> Self {
        if on { self.font_weight(FontWeight::BOLD) } else { self }
    }
}
