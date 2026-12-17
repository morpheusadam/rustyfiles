//! The top bar's one view: the readings of each side in the order the settings give, drawn in the look of the chosen template
//! (`template.rs`). It draws only when the once-a-second tick in `mod.rs` hands it something new.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::config;
use super::prefs::{Plan, Prefs, Widget};
use super::template::{self, Template};
use crate::dock::look::{self, Tint};
use crate::settings::Settings;
use crate::t;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct TopBar {
    pub cfg: Prefs,
    pub sample: rf_win::topbar::Sample,
    pub layout: String,
    pub battery: Option<(u8, bool)>,
    /// Virtual desktops: how many, and which one (from 0) is in front.
    pub desktops: Option<(usize, usize)>,
    pub time: String,
    pub date: String,
    /// The layout being edited by drag and drop (`None`: the bar is in its normal state).
    pub edit: Option<Edit>,
    /// The small menu a right click on the bar opens (edit the layout, open the settings).
    pub menu: bool,
    /// The now-playing and volume widgets' latest readings (the tick compares them; they draw from the readers' own picture).
    pub media: Option<rf_win::topbar_media::Now>,
    pub volume: Option<rf_win::topbar_audio::Volume>,
    pub sys: rf_win::topbar_sys::Snapshot,
}

/// Set when edit mode wrote the settings; the bar's timer then reads them again.
static SAVED: AtomicBool = AtomicBool::new(false);
/// Premium glass is on, and the engine's glass really runs behind the bar (set by the bar's timer, read while drawing).
static PREMIUM: AtomicBool = AtomicBool::new(false);
static GLASS_LIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn set_premium(on: bool, glass: bool) {
    PREMIUM.store(on, Ordering::Relaxed);
    GLASS_LIVE.store(on && glass, Ordering::Relaxed);
}

/// The island plates as the last frame laid them out (x, y, w, h in the bar window's logical px); the premium glass follows them.
static PLATES: Mutex<Vec<[f32; 4]>> = Mutex::new(Vec::new());

pub(super) fn plates() -> Vec<[f32; 4]> {
    PLATES.lock().map(|p| p.clone()).unwrap_or_default()
}

fn premium() -> bool {
    PREMIUM.load(Ordering::Relaxed)
}

/// What a hovered button gets: the accent's glow in premium glass, else the usual wash.
fn hover_bg(dark: bool) -> Hsla {
    if premium() { Tint::new(template::ACCENT, template::PREMIUM_HOVER_GLOW).hsla() } else { look::hover_fill(dark).hsla() }
}

/// Another module of the bar wrote the settings (the Control Center's layout); the bar reads them again.
pub(super) fn mark_saved() {
    SAVED.store(true, Ordering::Relaxed);
}

pub fn take_saved() -> bool {
    SAVED.swap(false, Ordering::Relaxed)
}

/// The zones of edit mode: left, middle, right and the tray of hidden readings.
const HIDDEN: usize = 3;

/// The layout while it is edited: the readings of each zone in order (the last zone holds the ones that are off).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    pub zones: [Vec<Widget>; 4],
}

impl Edit {
    pub fn from_plan(p: &Plan) -> Edit {
        let mut zones = [p.left.clone(), p.middle.clone(), p.right.clone(), Vec::new()];
        zones[HIDDEN] = Widget::ALL.iter().copied().filter(|w| !zones[..HIDDEN].iter().any(|z| z.contains(w))).collect();
        Edit { zones }
    }

    /// Takes `w` out of its zone and puts it into `zone`, before `before` (at the end when that is `None` or not there).
    pub fn place(&mut self, w: Widget, zone: usize, before: Option<Widget>) {
        for z in &mut self.zones {
            z.retain(|x| *x != w);
        }
        let list = &mut self.zones[zone];
        let at = before.and_then(|b| list.iter().position(|x| *x == b)).unwrap_or(list.len());
        list.insert(at, w);
    }

    /// A drop on the chip `target` of `zone`. The chip lands where the one under the pointer was: before it when it comes from the right
    /// or from another zone, after it when it comes from the left of the same zone (it takes the place of its neighbour, which is what the
    /// hand expects; "before" would make a step to the right do nothing). A drop on itself changes nothing (a plain `place` sent it to the end).
    pub fn drop_on(&mut self, w: Widget, zone: usize, target: Widget) {
        if w == target {
            return;
        }
        let list = &self.zones[zone];
        let (from, to) = (list.iter().position(|x| *x == w), list.iter().position(|x| *x == target));
        let rightwards = matches!((from, to), (Some(f), Some(t)) if f < t);
        for z in &mut self.zones {
            z.retain(|x| *x != w);
        }
        let list = &mut self.zones[zone];
        let at = list.iter().position(|x| *x == target).map_or(list.len(), |p| if rightwards { p + 1 } else { p });
        list.insert(at, w);
    }

    pub fn plan(&self) -> Plan {
        Plan { left: self.zones[0].clone(), middle: self.zones[1].clone(), right: self.zones[2].clone() }
    }

    /// The settings number of each reading: side * 10 + place, `0` in the tray.
    pub fn slots(&self) -> Vec<(Widget, u8)> {
        let mut out = Vec::new();
        for (side, z) in self.zones.iter().enumerate() {
            for (i, w) in z.iter().enumerate() {
                out.push((*w, if side == HIDDEN { 0 } else { (side as u8 + 1) * 10 + (i as u8 + 1).min(9) }));
            }
        }
        out
    }
}

/// A reading while it is dragged.
#[derive(Clone)]
struct WDrag(Widget);

impl Render for WDrag {
    /// The ghost under the pointer: the reading lifted off the bar (tilted, with a deep shadow and an accent ring).
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let dark = rf_win::accent::system_is_dark();
        let body = div()
            .h(px(26.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(look::text(dark).hsla())
            .child(div().font_family(crate::icons::windows_theme_font_family()).text_size(px(15.)).child(widget_glyph(self.0).to_string()));
        lifted_chip(body.into_any_element(), px(0.), px(0.)).into_any_element()
    }
}

/// RUFY_DEMO_EDIT=1: the bar starts in the mockup's t6 edit state (for the pixel compare).
pub(super) fn demo_edit() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RUFY_DEMO_EDIT").is_some())
}

/// The layout of the mockup's t6 (lifted reading: the network chip, which is in no zone).
pub(super) fn demo_edit_state() -> Edit {
    use Widget::*;
    Edit { zones: [vec![Desktops, User, Launchers, FocusApp, Media], vec![Clock], vec![Cpu, Ram, Wifi, Battery, Quick], vec![Lang, Notify]] }
}

/// The outline of a rounded rectangle turned by `deg` degrees and scaled by `grow` around its centre.
fn tilted(b: Bounds<Pixels>, r: f32, deg: f32, grow: f32, dy: f32) -> Vec<Point<Pixels>> {
    let (w, h) = (f32::from(b.size.width) * grow, f32::from(b.size.height) * grow);
    let (cx, cy) = (f32::from(b.origin.x) + f32::from(b.size.width) / 2.0, f32::from(b.origin.y) + f32::from(b.size.height) / 2.0 + dy);
    let r = (r * grow).min(h / 2.0);
    let (hw, hh) = (w / 2.0 - r, h / 2.0 - r);
    let (sn, cs) = deg.to_radians().sin_cos();
    let mut pts = Vec::new();
    for (kx, ky, a0) in [(1.0f32, 1.0f32, 0.0f32), (-1.0, 1.0, 90.0), (-1.0, -1.0, 180.0), (1.0, -1.0, 270.0)] {
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            let (lx, ly) = (kx * hw + a.cos() * r, ky * hh + a.sin() * r);
            pts.push(point(px(cx + lx * cs - ly * sn), px(cy + lx * sn + ly * cs)));
        }
    }
    pts
}

/// The mockup's lifted chip: rgba(70,82,120,.97), a 1 px white .4 border, an accent ring, a deep shadow, rotate(-3deg) scale(1.05).
fn lifted_chip(content: AnyElement, left: Pixels, top: Pixels) -> AnyElement {
    let paint = canvas(
        |_, _, _| {},
        |b, _, window, _| {
            fn fill(window: &mut Window, pts: &[Point<Pixels>], c: Hsla) {
                let mut p = PathBuilder::fill();
                p.add_polygon(pts, true);
                if let Ok(path) = p.build() {
                    window.paint_path(path, c);
                }
            }
            // the shadow (0 18px 30px rgba(0,0,0,.65)), layered since GPUI has no blur here
            for (i, a) in [0.05f32, 0.07, 0.10, 0.14].into_iter().enumerate() {
                fill(window, &tilted(b, 18.0, -3.0, 1.05 + 0.10 * (3 - i) as f32 / 3.0, 12.0 + 3.0 * i as f32), Tint::new(0x000000, a).hsla());
            }
            let ring = |pts: Vec<Point<Pixels>>, c: Hsla, wd: f32, window: &mut Window| {
                let mut p = PathBuilder::stroke(px(wd));
                p.add_polygon(&pts, true);
                if let Ok(path) = p.build() {
                    window.paint_path(path, c);
                }
            };
            ring(tilted(b, 18.0, -3.0, 1.05 + 2.0 / f32::from(b.size.height), 0.0), Tint::new(template::ACCENT, 1.0).hsla(), 1.0, window);
            fill(window, &tilted(b, 18.0, -3.0, 1.05, 0.0), Tint::new(0x465278, 0.97).hsla());
            ring(tilted(b, 18.0, -3.0, 1.05, 0.0), Tint::new(0xFFFFFF, 0.4).hsla(), 1.0, window);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div().absolute().left(left).top(top).child(paint).child(div().relative().child(content)).into_any_element()
}

/// The button last pressed (its id, how many presses so far, when): the bounce of a bar button follows it.
static RIGHT_SIDE: AtomicBool = AtomicBool::new(false);

pub(super) fn right_side() -> bool {
    RIGHT_SIDE.load(Ordering::Relaxed)
}

/// The folder of the line icons for an icon size: Minimal's (below 16 px) are thinner.
fn svg_dir(size: f32) -> &'static str {
    if size < 16.0 { "tbm" } else { "tb" }
}

/// An icon of the bar: `@name` is one of the mockup's line icons (see `icons.rs`), anything else a Segoe Fluent glyph.
pub(super) fn glyph_div(glyph: &str, size: f32, colour: Hsla) -> Div {
    match glyph.strip_prefix('@') {
        Some(name) => {
            let d = div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .w(px(size))
                .h(px(size))
                .text_color(colour)
                .child(svg().path(format!("{}/{name}.svg", svg_dir(size))).size_full().text_color(colour));
            if size < 16.0 { d.opacity(0.85) } else { d }
        }
        None => div().font_family(crate::icons::windows_theme_font_family()).text_size(px(size)).text_color(colour).child(glyph.to_string()),
    }
}

static BOUNCE: Mutex<Option<(&'static str, u32, Instant)>> = Mutex::new(None);
const BOUNCE_MS: u64 = 220;

/// The size of a reading's chip in edit mode.
const CHIP: f32 = 30.;

/// One icon per reading, none shared with another (Segoe Fluent Icons code points): edit mode and the drag ghost draw a reading by it, and
/// the bar's own icons use the same ones.
pub fn widget_glyph(w: Widget) -> char {
    match w {
        Widget::Launchers => '\u{E71D}',
        Widget::Clock => '\u{E823}',
        Widget::Cpu => '\u{E950}',
        Widget::Ram => '\u{EEA0}',
        Widget::Net => '\u{E896}',
        Widget::Lang => '\u{E765}',
        Widget::Notify => '\u{E91C}',
        Widget::Quick => '\u{E9E9}',
        Widget::Lock => '\u{E72E}',
        Widget::Desktops => '\u{E7F4}',
        Widget::TaskView => '\u{E7C4}',
        Widget::Power => '\u{E7E8}',
        Widget::Media => '\u{E8D6}',
        Widget::Volume => '\u{E767}',
        Widget::Wifi => '\u{E701}',
        Widget::Bluetooth => '\u{E702}',
        Widget::FocusApp => '\u{E737}',
        Widget::User => '\u{E77B}',
        Widget::Battery => '\u{E83F}',
    }
}

/// "950B", "80K", "1.2M": a speed in bytes a second.
pub fn speed(b: u64) -> String {
    if b < 1000 {
        format!("{b}B")
    } else if b < 1_000_000 {
        format!("{}K", b / 1000)
    } else {
        format!("{:.1}M", b as f64 / 1_000_000.0)
    }
}

impl TopBar {
    pub(super) fn tpl_chip(&self) -> Option<template::Chip> {
        self.cfg.template.chip
    }

    pub(super) fn tpl_icon(&self) -> f32 {
        self.cfg.template.icon
    }

    fn tpl(&self) -> Template {
        self.cfg.template
    }

    /// The size of a button or a reading's slot: 28 px, or less on a bar too low for it.
    pub(super) fn hit(&self) -> f32 {
        (self.cfg.height - 2.0).min(28.0)
    }

    /// Puts a reading on its chip, when the template draws chips (`buttons`: the reading is a button for a Windows surface).
    pub(super) fn chip(&self, el: AnyElement, button: bool) -> AnyElement {
        self.chip_lit(el, button, false)
    }

    /// The same chip; `lit` is the mockup's `.act` state (the panel it opens is showing): fill .30 and an accent border at .45.
    fn chip_lit(&self, el: AnyElement, button: bool, lit: bool) -> AnyElement {
        self.chip_pad(el, button, lit, None)
    }

    /// The same chip with its own side padding (the launcher chip: 4 px).
    pub(super) fn chip_pad(&self, el: AnyElement, button: bool, lit: bool, pad: Option<f32>) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        match self.tpl().chip {
            Some(c) if !button || c.buttons => div()
                .h(px(c.height))
                .px(px(if button { 0.0 } else { pad.unwrap_or(c.pad) }))
                .flex()
                .items_center()
                .rounded(px(c.radius))
                .bg(Template::wash(dark, if lit && premium() { 0.30 } else { c.fill }).hsla())
                .when(lit && premium(), |d| d.border_1().border_color(Tint::new(rf_win::accent::color(), 0.45).hsla()))
                .when(!(lit && premium()) && c.border > 0.0, |d| d.border_1().border_color(Template::wash(dark, c.border).hsla()))
                .relative()
                .when(premium(), |d| d.child(div().absolute().top(px(0.)).left(px(c.radius.min(c.height / 2.0))).right(px(c.radius.min(c.height / 2.0))).h(px(1.)).bg(Tint::new(0xFFFFFF, 0.35).hsla())))
                .child(el)
                .into_any_element(),
            _ => el,
        }
    }

    /// The icon of a reading: a line icon (`@name`) or a Segoe Fluent glyph.
    fn icon(&self, glyph: &str, rgb: Option<u32>) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let colour = rgb.map(|c| Tint::new(c, 1.0)).unwrap_or(look::text(dark));
        glyph_div(glyph, self.tpl().icon, colour.hsla())
    }

    /// A reading's short word when the template draws no icons.
    fn word(&self, text: &'static str) -> Div {
        let dark = rf_win::accent::system_is_dark();
        div().text_color(look::text_secondary(dark).hsla()).child(text)
    }

    /// The value of a reading in a slot of fixed width (at the 12 px text size; it grows with the text), so the bar does not
    /// shift when the digits change.
    fn value(&self, width: f32, text: String, rgb: Option<u32>) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let colour = rgb.map(|c| Tint::new(c, 1.0)).unwrap_or(look::text(dark));
        div().min_w(px(width * self.cfg.font / 12.0)).text_color(colour.hsla()).child(text)
    }

    /// The small usage bar: 30 by 4 px, the accent colour, warm above 80 %.
    fn usage_bar(&self, pct: u8) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let fill = template::usage_rgb(pct).unwrap_or(template::ACCENT);
        div()
            .w(px(30.))
            .h(px(4.))
            .rounded(px(2.))
            .bg(Template::wash(dark, if dark { 0.18 } else { 0.14 }).hsla())
            .child(div().h_full().w(relative(f32::from(pct.min(100)) / 100.0)).rounded(px(2.)).bg(Tint::new(fill, 1.0).hsla()))
    }

    /// One reading: an icon (or a short word) and its value, with a tooltip of details; a click opens `open`, if given.
    fn reading(&self, id: &'static str, parts: Vec<AnyElement>, tip: String, open: Option<&'static str>) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let d = div()
            .id(id)
            .h(px(self.hit()))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(if self.tpl().chip.is_some() { 0. } else { 6. }))
            .whitespace_nowrap()
            .rounded(px(6.))
            .children(parts)
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx));
        let d = match open {
            Some(exe) => d
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg(dark)))
                .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                .on_click(move |_, _, _| config::launch(exe, &[])),
            None => d,
        };
        self.chip(d.into_any_element(), false)
    }

    /// CPU or memory: icon, percent, usage bar.
    fn usage(&self, id: &'static str, glyph: &'static str, word: &'static str, pct: u8, tip: String) -> AnyElement {
        let tpl = self.tpl();
        let rgb = template::usage_rgb(pct);
        let mut parts: Vec<AnyElement> = Vec::new();
        parts.push(if tpl.icons { self.icon(glyph, rgb).into_any_element() } else { self.word(word).into_any_element() });
        parts.push(self.value(24., format!("{pct}%"), rgb).into_any_element());
        if tpl.bars {
            parts.push(self.usage_bar(pct).into_any_element());
        }
        self.reading(id, parts, tip, Some("taskmgr.exe"))
    }

    /// The icon buttons of the launcher list: the mockup's eight line icons in one chip (16 px each, 2 px apart).
    fn launchers(&self) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let shown = self.tpl().launchers.unwrap_or(usize::MAX);
        let chip_h = self.tpl().chip.map(|c| c.height - if c.border > 0.0 { 2.0 } else { 0.0 });
        let h = chip_h.unwrap_or_else(|| self.hit());
        const NAMES: [&str; 8] = ["monitor", "sun", "laptop", "fan", "shot", "img", "clock", "phone"];
        let colour = look::text(dark).hsla();
        let buttons: Vec<Stateful<Div>> = self
            .cfg
            .buttons
            .iter()
            .take(shown)
            .enumerate()
            .map(|(i, b)| {
                let (cmd, args, label) = (b.cmd.clone(), b.args.clone(), b.label.clone());
                let key = format!("{} {}", b.label, b.cmd).to_lowercase();
                let name = [("shot", "shot"), ("snip", "shot"), ("monitor", "monitor"), ("display", "monitor"), ("bright", "sun"), ("sun", "sun"), ("laptop", "laptop"), ("fan", "fan"), ("image", "img"), ("photo", "img"), ("clock", "clock"), ("time", "clock"), ("phone", "phone")]
                    .iter()
                    .find(|(k, _)| key.contains(k))
                    .map(|(_, n)| *n)
                    .unwrap_or(NAMES[i % NAMES.len()]);
                div()
                    .id(("topbar-button", i))
                    .w(px(self.tpl().icon))
                    .h(px(h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg(dark)))
                    .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                    .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx))
                    .on_click(move |_, _, _| config::launch(&cmd, &args))
                    .child(glyph_div(&format!("@{name}"), self.tpl().icon, colour))
            })
            .collect();
        let row = div().flex().items_center().gap(px(2.)).children(buttons).into_any_element();
        self.chip_pad(row, false, false, Some(4.))
    }

    /// The glyph of a button; for a moment after the button was pressed it dips to 82 % and springs back.
    fn bounce(&self, id: &'static str, glyph: &'static str, colour: Hsla) -> AnyElement {
        let size = self.tpl().icon;
        let press = BOUNCE.lock().ok().and_then(|b| *b).filter(|(i, _, at)| *i == id && at.elapsed() < Duration::from_millis(BOUNCE_MS));
        match press {
            Some((_, n, _)) => div()
                .child(glyph_div(glyph, size, colour))
                .with_animation((id, n as usize), Animation::new(Duration::from_millis(BOUNCE_MS)).with_easing(ease_out_quint()), move |el, t| {
                    el.opacity(1.0 - 0.25 * (t * std::f32::consts::PI).sin())
                })
                .into_any_element(),
            None => glyph_div(glyph, size, colour).into_any_element(),
        }
    }

    /// A bare icon button inside a chip (the media transport): no chip of its own.
    pub(super) fn plain_button(&self, id: &'static str, glyph: &'static str, tip: String, on_click: fn()) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let h = self.tpl().chip.map_or(self.hit(), |c| c.height - if c.border > 0.0 { 2.0 } else { 0.0 });
        div()
            .id(id)
            .w(px(self.tpl().icon))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg(dark)))
            .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .on_click(move |_, _, _| on_click())
            .child(glyph_div(glyph, self.tpl().icon, look::text(dark).hsla()))
            .into_any_element()
    }

    /// An icon-only button for one of Windows' own surfaces; `tip` is its tooltip, `glyph` a Segoe Fluent icon.
    pub(super) fn system_button(&self, id: &'static str, glyph: &'static str, tip: String, rgb: Option<u32>, on_click: fn()) -> AnyElement {
        self.system_button_with(id, glyph, tip, rgb, move |_, _| on_click())
    }

    /// Same button, for a click that needs the app (opening one of our own windows).
    pub(super) fn system_button_with(&self, id: &'static str, glyph: &'static str, tip: String, rgb: Option<u32>, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        let colour = rgb.map(|c| Tint::new(c, 1.0)).unwrap_or(look::text(dark));
        // inside a chip the button is the mockup's square chip: 28 wide (30 on the right), the chip's own height, less its 1 px border
        let (bw, bh) = match self.tpl().chip {
            Some(c) if c.buttons => {
                let b = if c.border > 0.0 { 2.0 } else { 0.0 };
                (if RIGHT_SIDE.load(Ordering::Relaxed) { 30.0 } else { 28.0 } - b, c.height - b)
            }
            _ => (hit, hit),
        };
        let button = div()
            .id(id)
            .w(px(bw))
            .h(px(bh))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(colour.hsla())
            .hover(move |s| s.bg(hover_bg(dark)))
            .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .on_click(move |_, window, cx| {
                // the press bounce runs only for the button that was pressed, and only for a moment (no timer: the next paint decides)
                if let Ok(mut b) = BOUNCE.lock() {
                    let n = b.as_ref().map_or(0, |x| x.1) + 1;
                    *b = Some((id, n, Instant::now()));
                }
                window.refresh();
                on_click(window, cx)
            })
            .child(self.bounce(id, glyph, colour.hsla()));
        self.chip_lit(button.into_any_element(), true, id == "topbar-quick" && super::cc_panel::is_shown())
    }

    /// One dot for each virtual desktop, the one in front drawn wider in the accent colour. A click goes to that desktop, the plus
    /// adds one and a right click opens Task View.
    fn desktops_row(&self) -> Option<AnyElement> {
        let (count, at) = self.desktops?;
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        let dots = (0..count).map(|i| {
            let here = i == at;
            let tint = if here { Tint::new(template::ACCENT, 1.0) } else { look::text_secondary(dark) };
            div()
                .id(("topbar-desktop", i))
                .h(px(hit))
                .flex()
                .items_center()
                .cursor_pointer()
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(format!("{} {}", t!("Masaüstü"), i + 1)).build(w, cx))
                .on_click(move |_, _, _| {
                    rf_win::topbar::switch_desktop(at, i);
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                    rf_win::dock::triggers::send(&rf_win::dock::triggers::win_chord(Some(0x09)));
                })
                .child(div().w(px(if here { 18. } else { 7. })).h(px(7.)).rounded(px(4.)).bg(tint.hsla()))
        });
        let plus = div()
            .id("topbar-desktop-add")
            .h(px(hit))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(look::text_secondary(dark).hsla())
            .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Yeni masaüstü").to_string()).build(w, cx))
            .on_click(|_, _, _| {
                rf_win::topbar::new_desktop();
            })
            .child("+");
        let row = div().flex().items_center().gap(px(7.)).children(dots).child(plus);
        Some(self.chip(row.into_any_element(), false))
    }

    /// One reading, or nothing when this machine has none (no battery, no keyboard layout yet).
    fn widget(&self, w: Widget) -> Option<AnyElement> {
        let dark = rf_win::accent::system_is_dark();
        let tpl = self.tpl();
        let s = self.sample;
        Some(match w {
            Widget::Launchers => (!self.cfg.buttons.is_empty()).then(|| self.launchers())?,
            Widget::Clock => {
                // the mockup: the time in a chip of its own and the dates in another, the Persian one in Vazirmatn 12 px (right to left)
                let dim = look::text_secondary(dark).hsla();
                let time = div().font_weight(FontWeight::BOLD).text_size(px(tpl.time_font)).pr(px(1.5)).child(self.time.clone());
                let time = self.chip(time.into_any_element(), false);
                let dates = div().flex().items_center().gap(px(6.)).whitespace_nowrap().text_color(dim).children(self.date.split(" | ").filter(|p| !p.is_empty()).map(|p| {
                    if p.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
                        div().font_family("Vazirmatn").text_size(px(12.)).child(p.to_string())
                    } else {
                        div().child(p.to_string())
                    }
                }));
                let dates = (!self.date.is_empty()).then(|| self.chip(dates.into_any_element(), false));
                div().flex().items_center().gap(px(tpl.gap)).child(time).children(dates).into_any_element()
            }
            Widget::Cpu => {
                let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
                self.usage("topbar-cpu", "@cpu", "CPU", s.cpu, format!("CPU {}% - {} {}", s.cpu, cores, t!("çekirdek")))
            }
            Widget::Ram => {
                let total = s.ram_total as f64 / 1_073_741_824.0;
                let tip = format!("RAM {:.1} / {:.1} GB ({}%)", total * f64::from(s.ram) / 100.0, total, s.ram);
                self.usage("topbar-ram", "@ram", "RAM", s.ram, tip)
            }
            Widget::Net => {
                let mut parts: Vec<AnyElement> = Vec::new();
                if tpl.icons {
                    parts.push(self.icon("@down", None).into_any_element());
                } else {
                    parts.push(self.word("\u{2193}").into_any_element());
                }
                parts.push(self.value(28., speed(s.down), None).into_any_element());
                if tpl.icons {
                    parts.push(self.icon("@up", None).into_any_element());
                } else {
                    parts.push(self.word("\u{2191}").into_any_element());
                }
                parts.push(self.value(28., speed(s.up), None).into_any_element());
                self.reading("topbar-net", parts, format!("\u{2193} {}/s  \u{2191} {}/s", speed(s.down), speed(s.up)), None)
            }
            Widget::Lang => {
                if self.layout.is_empty() {
                    return None;
                }
                let mut parts: Vec<AnyElement> = Vec::new();
                if tpl.icons && tpl.chip.is_none() {
                    parts.push(self.icon("\u{E765}", None).into_any_element());
                }
                parts.push(self.value(16., self.layout.clone(), None).into_any_element());
                self.reading("topbar-lang", parts, self.layout.clone(), None)
            }
            Widget::Notify => {
                let bell = self.system_button_with("topbar-notify", "@bell", t!("Bildirimler").to_string(), None, |window, cx| {
                    if super::notif_ui::active() {
                        let monitor = rf_win::dock::monitors::monitor_of_window(crate::look::window::hwnd_of(window));
                        super::notif_ui::toggle(cx, monitor);
                    } else {
                        rf_win::dock::triggers::notification_center();
                    }
                });
                let unread = super::notif_ui::unread();
                div().relative().child(bell).when(unread > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .min_w(px(12.))
                            .h(px(12.))
                            .px(px(3.))
                            .rounded_full()
                            .bg(rgb(0xFF6B6B))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(8.5))
                            .text_color(rgb(0xFFFFFF))
                            .child(if unread > 9 { "9+".to_string() } else { unread.to_string() }),
                    )
                })
                .into_any_element()
            }
            Widget::Quick => self.system_button_with("topbar-quick", "@qs", t!("Hızlı ayarlar").to_string(), None, |window, cx| {
                let monitor = rf_win::dock::monitors::monitor_of_window(crate::look::window::hwnd_of(window));
                super::cc_panel::toggle(cx, monitor)
            }),
            Widget::Lock => self.system_button("topbar-lock", "@lock", t!("Kilitle").to_string(), None, || {
                let _ = rf_win::dock::power::perform(rf_win::dock::power::Action::Lock);
            }),
            Widget::Desktops => self.desktops_row()?,
            Widget::TaskView => self.system_button("topbar-taskview", "\u{E7C4}", t!("Görev görünümü").to_string(), None, || {
                rf_win::dock::triggers::send(&rf_win::dock::triggers::win_chord(Some(0x09)));
            }),
            // its own small glass panel (lock, sign out, sleep, restart, shut down) instead of the Windows power menu
            Widget::Power => self.system_button_with("topbar-power", "@power", t!("Güç menüsü").to_string(), Some(template::POWER), |window, cx| {
                let monitor = rf_win::dock::monitors::monitor_of_window(crate::look::window::hwnd_of(window));
                super::power_panel::toggle(cx, monitor)
            }),
            Widget::Media => self.media_widget()?,
            Widget::Volume => self.volume_widget()?,
            Widget::Wifi | Widget::Bluetooth | Widget::FocusApp | Widget::User => self.sys_widget(w)?,
            Widget::Battery => {
                let (pct, charging) = self.battery?;
                // the mockup's chip is green (.ok), red when nearly empty
                let rgb = if pct <= 15 && !charging {
                    Some(template::CRITICAL)
                } else if charging || tpl.chip.is_some() {
                    Some(template::OK)
                } else {
                    None
                };
                // (the mockup's .bat is one span with a 4px gap between the icon and the number)
                let parts = vec![div().flex().items_center().gap(px(4.)).child(self.icon("@bat", rgb)).child(self.value(24., format!("{pct}%"), rgb)).into_any_element()];
                let tip = if charging { format!("{pct}% - {}", t!("Şarj oluyor")) } else { format!("{pct}%") };
                self.reading("topbar-battery", parts, tip, None)
            }
        })
    }

    /// One side: its readings, with a thin separator between neighbours when the template has no chips.
    fn side(&self, widgets: &[Widget], grow: bool, end: bool) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let tpl = self.tpl();
        let mut side = div().flex().items_center().gap(px(tpl.gap));
        if grow {
            // (equal columns that clip: the middle stays at the centre of the screen whatever the sides hold)
            side = side.flex_1().min_w_0().overflow_hidden();
        }
        if end {
            side = side.justify_end();
        }
        RIGHT_SIDE.store(end, Ordering::Relaxed);
        let mut first = true;
        for w in widgets {
            let Some(el) = self.widget(*w) else { continue };
            if !first && tpl.chip.is_none() {
                side = side.child(div().w(px(1.)).h(px(14.)).bg(Template::wash(dark, 0.14).hsla()));
            }
            first = false;
            side = side.child(el);
        }
        side
    }

    /// The bar itself: the fill, the outline, the corners and the shadow of the template.
    fn plate(&self) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let tpl = self.tpl();
        let line = Template::wash(dark, tpl.outline).hsla();
        // over the engine's glass the plate only tints it; without the glass it keeps the template's own opacity
        let live = GLASS_LIVE.load(Ordering::Relaxed);
        // mockup recipe: rgba(20,24,40,.35) under a white .14 -> .05 gradient
        let fill = if live && premium() { Tint::new(0x141828, 0.35) } else { tpl.fill_tint(dark) };
        let fill = fill.hsla();
        div()
            .h(px(self.cfg.height))
            .flex()
            .items_center()
            .px(px(tpl.pad_x))
            .gap(px(tpl.gap))
            .rounded(px(tpl.radius))
            .bg(fill)
            .when(tpl.outline > 0.0 && tpl.margin > 0.0, |d| d.border_1().border_color(line))
            .when(tpl.outline > 0.0 && tpl.margin == 0.0, |d| d.border_b_1().border_color(line))
            .when(tpl.shadow && !live, |d| d.shadow_lg())
            .when(tpl.islands, |d| {
                // (each plate tells where it is, for the glass behind it)
                d.relative().child(
                    canvas(
                        |b, _, _| {
                            if let Ok(mut p) = PLATES.lock() {
                                p.push([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            })
            .when(premium() && (tpl.chip.is_some() || tpl.margin > 0.0), |d| {
                // the soft top highlight inside the rim (mockup: inset 0 1px rgba(255,255,255,.08))
                let r = tpl.radius.max(2.0);
                let white = |a: f32| Tint::new(0xFFFFFF, a).hsla();
                d.relative()
                    .child(div().absolute().top_0().left_0().size_full().rounded(px(tpl.radius)).bg(linear_gradient(180., linear_color_stop(white(0.14), 0.), linear_color_stop(white(0.05), 1.))))
                    .child(div().absolute().top(px(0.)).left(px(r)).right(px(r)).h(px(1.5)).bg(white(0.55)))
                    .child(div().absolute().bottom(px(0.)).left(px(r)).right(px(r)).h(px(1.)).bg(white(0.12)))
                    .child(div().absolute().left(px(0.)).top(px(r)).bottom(px(r)).w(px(1.)).bg(white(0.14)))
            })
    }
}

impl TopBar {
    fn small_button(&self, id: (&'static str, usize), glyph: char, on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> Stateful<Div> {
        let dark = rf_win::accent::system_is_dark();
        div()
            .id(id)
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .font_family(crate::icons::windows_theme_font_family())
            .text_size(px(10.))
            .hover(move |s| s.bg(hover_bg(dark)))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(glyph.to_string())
    }

    /// One reading in edit mode: dashed outline, an eye and a cross, and the whole of it a handle to drag.
    fn edit_chip(&self, w: Widget, zone: usize, cx: &mut Context<Self>) -> AnyElement {
        let glow = Tint::new(template::ACCENT, 0.28).hsla();
        let dark = rf_win::accent::system_is_dark();
        let n = w as usize;
        // The grip is the whole glyph box. A chip in edit mode is only an icon (not the live reading, which made every chip as wide as the
        // reading and pushed the other zones, the tray and Done out of the bar), so that all of them fit and every one is a drop target.
        let grip = div()
            .id(("topbar-edit-drag", n))
            .size(px(CHIP))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_grab()
            .font_family(crate::icons::windows_theme_font_family())
            .text_size(px(15.))
            .text_color(look::text(dark).hsla())
            .on_drag(WDrag(w), |d: &WDrag, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<WDrag>(move |s, _, _, _| s.bg(glow))
            .on_drop(cx.listener(move |this, d: &WDrag, _, cx| {
                if let Some(e) = this.edit.as_mut() {
                    e.drop_on(d.0, zone, w);
                }
                cx.notify();
            }))
            .child(widget_glyph(w).to_string());
        let off = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(e) = this.edit.as_mut() {
                e.place(w, HIDDEN, None);
            }
            cx.notify();
        };
        let on = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(e) = this.edit.as_mut() {
                // (back where a reading goes by default: the right side)
                e.place(w, 2, None);
            }
            cx.notify();
        };
        let hidden = zone == HIDDEN;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .px(px(3.))
            .rounded(px(8.))
            .border(px(1.5))
            .border_dashed()
            .border_color(Tint::new(0xFFFFFF, 0.55).hsla())
            .when(hidden, |d| d.opacity(0.6))
            .child(grip)
            // one button: hide a shown reading (eye with a slash), show a hidden one (eye)
            .child(self.small_button(("topbar-edit-eye", n), if hidden { '\u{E7B3}' } else { '\u{ED1A}' }, move |t, cx| if hidden { on(t, cx) } else { off(t, cx) }, cx))
            .into_any_element()
    }

    /// The free end of a zone: a drop there puts the reading last.
    fn edit_end(&self, zone: usize, cx: &mut Context<Self>) -> Div {
        let glow = Tint::new(template::ACCENT, 0.28).hsla();
        div()
            .when(zone == 1 || zone == HIDDEN, |d| d.w(px(28.)))
            .when(zone != 1 && zone != HIDDEN, |d| d.flex_1().min_w(px(28.)))
            .h(px(self.hit()))
            .rounded(px(6.))
            .drag_over::<WDrag>(move |s, _, _, _| s.bg(glow))
            .on_drop(cx.listener(move |this, d: &WDrag, _, cx| {
                if let Some(e) = this.edit.as_mut() {
                    e.place(d.0, zone, None);
                }
                cx.notify();
            }))
    }

    fn edit_zone(&self, zone: usize, cx: &mut Context<Self>) -> Div {
        let list = self.edit.as_ref().map(|e| e.zones[zone].clone()).unwrap_or_default();
        let chips: Vec<AnyElement> = list.into_iter().map(|w| self.edit_chip(w, zone, cx)).collect();
        let mut d = div().flex().items_center().gap(px(self.tpl().gap)).children(chips).child(self.edit_end(zone, cx));
        if zone != 1 {
            d = d.flex_1().min_w_0();
        }
        d
    }

    /// A labelled pill button (Done, Cancel, the menu's two items).
    fn pill(&self, id: &'static str, glyph: char, label: &'static str, accent: bool, on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> Stateful<Div> {
        let dark = rf_win::accent::system_is_dark();
        div()
            .id(id)
            .h(px(self.hit()))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(accent, |d| d.h(px(26.)).px(px(12.)).gap(px(5.)).bg(rgb(template::ACCENT)).text_color(rgb(0x06222E)).font_weight(FontWeight::SEMIBOLD))
            .when(!accent, |d| d.hover(move |s| s.bg(hover_bg(dark))))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(div().font_family(crate::icons::windows_theme_font_family()).text_size(px(self.tpl().icon)).child(glyph.to_string()))
            .child(crate::i18n::t(label))
    }

    /// A reading in edit mode: the real reading with a dashed outline around it, an eye and a cross on its corners, and a cover that is the
    /// handle to drag it by (and the drop target when another reading is dropped on it).
    fn edit_wrap(&self, w: Widget, zone: usize, el: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let glow = Tint::new(template::ACCENT, 0.28).hsla();
        let n = w as usize;
        let hidden = zone == HIDDEN;
        let r = self.tpl().chip.map_or(8.0, |c| c.radius) + 2.5;
        let badge = |id: &'static str, glyph: &'static str, bg: u32, line: Hsla, text: f32| {
            div()
                .id((id, n))
                .absolute()
                .top(px(-7.))
                .size(px(13.))
                .rounded_full()
                .bg(rgb(bg))
                .border_1()
                .border_color(line)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(text))
                .text_color(rgb(0xFFFFFF))
                .child(glyph)
        };
        let eye = badge("topbar-edit-eye", "\u{E7B3}", 0x2A2F3D, Tint::new(0xFFFFFF, 0.35).hsla(), 7.).left(px(-4.)).font_family(crate::icons::windows_theme_font_family()).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(e) = this.edit.as_mut() {
                e.place(w, if hidden { 2 } else { HIDDEN }, None);
            }
            cx.notify();
        }));
        let cross = badge("topbar-edit-x", "\u{00D7}", 0xC94B4B, rgb(0xFF9A9A).into(), 11.).right(px(-4.)).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(e) = this.edit.as_mut() {
                e.place(w, HIDDEN, None);
            }
            cx.notify();
        }));
        div()
            .relative()
            .flex_none()
            .child(el)
            .child(
                div()
                    .id(("topbar-edit-drag", n))
                    .absolute()
                    .top(px(-2.5))
                    .left(px(-2.5))
                    .right(px(-2.5))
                    .bottom(px(-2.5))
                    .rounded(px(r))
                    .border(px(1.5))
                    .border_dashed()
                    .border_color(Tint::new(0xFFFFFF, 0.55).hsla())
                    .cursor_grab()
                    .occlude()
                    .on_drag(WDrag(w), |d: &WDrag, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<WDrag>(move |s, _, _, _| s.bg(glow))
                    .on_drop(cx.listener(move |this, d: &WDrag, _, cx| {
                        if let Some(e) = this.edit.as_mut() {
                            e.drop_on(d.0, zone, w);
                        }
                        cx.notify();
                    })),
            )
            .child(eye)
            .child(cross)
            .into_any_element()
    }

    /// One zone of the bar in edit mode (the right one also holds the tray of hidden readings and Done).
    fn edit_side(&self, zone: usize, cx: &mut Context<Self>) -> Div {
        let tpl = self.tpl();
        let dark = rf_win::accent::system_is_dark();
        let list = self.edit.as_ref().map(|e| e.zones[zone].clone()).unwrap_or_default();
        let spacer = |this: &Self, cx: &mut Context<Self>| this.edit_end(zone, cx).flex_1().min_w(px(0.));
        let mut side = div().flex().items_center().gap(px(tpl.gap));
        if zone != 1 {
            side = side.flex_1().min_w_0();
        }
        if zone == 2 {
            side = side.child(spacer(self, cx));
        }
        RIGHT_SIDE.store(zone == 2, Ordering::Relaxed);
        for w in list {
            let el = match self.widget(w) {
                Some(el) => self.edit_wrap(w, zone, el, cx),
                None => self.edit_chip(w, zone, cx),
            };
            side = side.child(el);
            if demo_edit() && zone == 2 && w == Widget::Cpu {
                // the mockup's drop line: 3 px wide, the bar's height, accent with a glow
                side = side.child(div().flex_none().w(px(3.)).h(px(36.)).mx(px(-1.)).mt(px(-6.)).rounded(px(2.)).bg(rgb(template::ACCENT)).shadow(vec![BoxShadow { color: Tint::new(template::ACCENT, 0.9).hsla(), offset: point(px(0.), px(0.)), blur_radius: px(10.), spread_radius: px(0.), inset: false }]));
            }
        }
        if zone == 0 {
            side = side.child(spacer(self, cx));
        } else if zone == 1 && self.edit.as_ref().is_some_and(|e| e.zones[1].is_empty()) {
            side = side.child(self.edit_end(1, cx));
        }
        if zone == 2 {
            let glow = Tint::new(template::ACCENT, 0.28).hsla();
            let hidden: Vec<Widget> = self.edit.as_ref().map(|e| e.zones[HIDDEN].clone()).unwrap_or_default();
            let chips: Vec<AnyElement> = hidden
                .into_iter()
                .map(|w| match self.widget(w) {
                    Some(el) => self.edit_wrap(w, HIDDEN, el, cx),
                    None => self.edit_chip(w, HIDDEN, cx),
                })
                .collect();
            let tray = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(8.))
                .ml(px(6.))
                .rounded(px(8.))
                .border(px(1.5))
                .border_dashed()
                .border_color(Tint::new(0xFFFFFF, 0.4).hsla())
                .bg(Tint::new(0x000000, 0.25).hsla())
                .drag_over::<WDrag>(move |s, _, _, _| s.bg(glow))
                .on_drop(cx.listener(|this, d: &WDrag, _, cx| {
                    if let Some(e) = this.edit.as_mut() {
                        e.place(d.0, HIDDEN, None);
                    }
                    cx.notify();
                }))
                .child(div().text_size(px(10.5)).text_color(look::text_secondary(dark).hsla()).child(crate::i18n::t("Gizli").to_uppercase()))
                .children(chips);
            let done = self.pill("topbar-edit-done", '\u{E73E}', "Bitti", true, |t, cx| t.finish_edit(true, cx), cx).ml(px(4.));
            side = side.child(tray).child(done);
            if !demo_edit() {
                side = side.child(self.pill("topbar-edit-cancel", '\u{E711}', "İptal", false, |t, cx| t.finish_edit(false, cx), cx));
            }
        }
        side
    }

    /// A reading lifted off the bar while it is dragged (the mockup's drag state): a lighter chip tilted 3 degrees, 5 % larger, with a deep
    /// shadow and an accent ring. GPUI has no transform, so the body is painted as a rotated path behind the (upright) content.
    fn lifted(&self, content: Option<AnyElement>, left: Pixels, top: Pixels) -> AnyElement {
        lifted_chip(content.unwrap_or_else(|| div().into_any_element()), left, top)
    }

    fn finish_edit(&mut self, keep: bool, cx: &mut Context<Self>) {
        if let Some(e) = self.edit.take()
            && keep
        {
            self.cfg.plan = e.plan();
            let slots = e.slots();
            std::thread::spawn(move || {
                if let Some((mut s, table)) = Settings::load_followed() {
                    Settings::follow_file(table);
                    for (w, v) in slots {
                        w.set_slot(&mut s, v);
                    }
                    s.save();
                    SAVED.store(true, Ordering::Relaxed);
                }
            });
        }
        cx.notify();
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let el = self.render_bar(window, cx);
        if premium() {
            // the bar fades in once when it starts (or when premium glass is switched on)
            // the mockup's pop: opacity 0, up 14 px, then the bar settles on a spring (stiffness 300, damping 22) over 0.9 s
            // scale .9 -> 1: GPUI has no transform, so the bar is drawn in a box that grows around its centre by the same spring
            div()
                .size_full()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .child(div().relative().child(el).with_animation("topbar-pop", Animation::new(Duration::from_millis(template::BAR_POP_MS)), |d, t| {
                    let s = template::bar_spring(t);
                    let sc = 0.9 + 0.1 * s;
                    d.w(relative(sc)).h(relative(sc)).top(px(-template::BAR_POP_PX * (1.0 - s))).opacity((t * 4.0).min(1.0))
                }))
                .into_any_element()
        } else {
            el
        }
    }
}

impl TopBar {
    fn render_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let tpl = self.tpl();
        let plan = self.cfg.plan.clone();
        if let Ok(mut p) = PLATES.lock() {
            p.clear();
        }
        let root = div()
            .size_full()
            .flex()
            .items_center()
            .px(px(tpl.margin))
            .text_color(look::text(dark).hsla())
            .text_size(px(self.cfg.font))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.edit.is_none() {
                        this.menu = !this.menu;
                        cx.notify();
                    }
                }),
            );
        if self.edit.is_some() {
            // the mockup's t6: the bar as it is, every reading in a dashed outline with an eye and a cross, the tray of hidden ones and Done
            let plate = self.plate().w_full().pl(px(12.)).child(self.edit_side(0, cx)).child(self.edit_side(1, cx)).child(self.edit_side(2, cx));
            let lift = demo_edit().then(|| self.lifted(self.widget(Widget::Net), px(1340.), px(14.)));
            return root.relative().child(plate).children(lift).into_any_element();
        }
        if self.menu {
            let edit = self.pill(
                "topbar-menu-edit",
                '\u{E70F}',
                "Düzeni düzenle",
                false,
                |t, cx| {
                    t.edit = Some(Edit::from_plan(&t.cfg.plan));
                    t.menu = false;
                    cx.notify();
                },
                cx,
            );
            let settings = self.pill(
                "topbar-menu-settings",
                '\u{E713}',
                "Ayarlar",
                false,
                |t, cx| {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--settings=topbar").spawn();
                    }
                    t.menu = false;
                    cx.notify();
                },
                cx,
            );
            let close = self.pill(
                "topbar-menu-close",
                '\u{E711}',
                "İptal",
                false,
                |t, cx| {
                    t.menu = false;
                    cx.notify();
                },
                cx,
            );
            return root.child(self.plate().w_full().justify_center().child(edit).child(settings).child(close)).into_any_element();
        }
        if tpl.islands {
            // three bars of their own: left, middle and right, with the empty ones left out
            let island = |widgets: &[Widget], grow: bool, end: bool| {
                // (as in the mockup the left and right islands fill their column with their readings spread across it; the middle
                // one is only as wide as the clock, so the clock stays in the exact centre)
                let side = self.side(widgets, false, false).when(grow, |d| d.w_full().justify_between());
                let mut slot = div().flex().items_center().min_w_0().when(grow, |d| d.flex_1());
                if end {
                    slot = slot.justify_end();
                }
                slot.child(self.plate().when(grow, |d| d.w_full()).when(end, |d| d.px(px(18.))).child(side))
            };
            let shown = |widgets: &[Widget]| widgets.iter().any(|w| self.widget(*w).is_some());
            root.gap(px(12.))
                .child(if shown(&plan.left) { island(&plan.left, true, false) } else { div().flex_1() })
                .child(if shown(&plan.middle) { island(&plan.middle, false, false) } else { div() })
                .child(if shown(&plan.right) { island(&plan.right, true, true) } else { div().flex_1() })
                .into_any_element()
        } else {
            root.child(
                self.plate()
                    .w_full()
                    .child(self.side(&plan.left, true, false))
                    .child(self.side(&plan.middle, false, false))
                    .child(self.side(&plan.right, true, true)),
            )
            .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_places_and_numbers_the_readings() {
        let plan = Plan { left: vec![Widget::Desktops], middle: vec![Widget::Clock], right: vec![Widget::Cpu, Widget::Ram] };
        let mut e = Edit::from_plan(&plan);
        assert!(e.zones[HIDDEN].contains(&Widget::Net) && !e.zones[HIDDEN].contains(&Widget::Cpu));
        e.place(Widget::Cpu, 0, Some(Widget::Desktops));
        e.place(Widget::Ram, HIDDEN, None);
        let slots = e.slots();
        let of = |w| slots.iter().find(|(x, _)| *x == w).map(|(_, v)| *v);
        assert_eq!(of(Widget::Cpu), Some(11));
        assert_eq!(of(Widget::Desktops), Some(12));
        assert_eq!(of(Widget::Clock), Some(21));
        assert_eq!(of(Widget::Ram), Some(0));
        assert_eq!(e.plan().left, vec![Widget::Cpu, Widget::Desktops]);
    }

    #[test]
    fn a_drop_takes_the_place_of_the_chip_under_it() {
        let plan = Plan { left: vec![Widget::Cpu, Widget::Ram, Widget::Net], middle: vec![Widget::Clock], right: vec![] };
        let mut e = Edit::from_plan(&plan);
        // onto itself: nothing moves (it used to go to the end)
        e.drop_on(Widget::Cpu, 0, Widget::Cpu);
        assert_eq!(e.zones[0], vec![Widget::Cpu, Widget::Ram, Widget::Net]);
        // one step to the right, onto the next chip: they swap (it used to do nothing)
        e.drop_on(Widget::Cpu, 0, Widget::Ram);
        assert_eq!(e.zones[0], vec![Widget::Ram, Widget::Cpu, Widget::Net]);
        // to the left: before the chip
        e.drop_on(Widget::Net, 0, Widget::Ram);
        assert_eq!(e.zones[0], vec![Widget::Net, Widget::Ram, Widget::Cpu]);
        // from another zone: before the chip, and gone from where it was
        e.drop_on(Widget::Clock, 0, Widget::Ram);
        assert_eq!(e.zones[0], vec![Widget::Net, Widget::Clock, Widget::Ram, Widget::Cpu]);
        assert!(e.zones[1].is_empty());
    }
}
