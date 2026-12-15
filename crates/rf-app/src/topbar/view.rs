//! The top bar's one view: the readings of each side in the order the settings give, drawn in the look of the chosen template
//! (`template.rs`). It draws only when the once-a-second tick in `mod.rs` hands it something new.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::config;
use super::prefs::{Prefs, Widget};
use super::template::{self, Template};
use crate::dock::look::{self, Tint};
use crate::t;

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

/// A battery glyph of Segoe Fluent Icons for a charge in percent: ten steps, and the charging set.
fn battery_glyph(pct: u8, charging: bool) -> char {
    let step = u32::from(pct.min(100)) / 10;
    let code = match (charging, step) {
        (false, 10) => 0xE83F,
        (false, n) => 0xE850 + n,
        (true, 10) => 0xE83E,
        (true, n) => 0xE85A + n,
    };
    char::from_u32(code).unwrap_or('\u{E83F}')
}

impl TopBar {
    fn tpl(&self) -> Template {
        self.cfg.template
    }

    /// The size of a button or a reading's slot: 28 px, or less on a bar too low for it.
    fn hit(&self) -> f32 {
        (self.cfg.height - 2.0).min(28.0)
    }

    /// Puts a reading on its chip, when the template draws chips (`buttons`: the reading is a button for a Windows surface).
    fn chip(&self, el: AnyElement, button: bool) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        match self.tpl().chip {
            Some(c) if !button || c.buttons => div()
                .h(px(c.height))
                .px(px(c.pad))
                .flex()
                .items_center()
                .rounded(px(c.radius))
                .bg(Template::wash(dark, c.fill).hsla())
                .when(c.border > 0.0, |d| d.border_1().border_color(Template::wash(dark, c.border).hsla()))
                .child(el)
                .into_any_element(),
            _ => el,
        }
    }

    /// The icon of a reading, in Segoe Fluent Icons.
    fn icon(&self, glyph: char, rgb: Option<u32>) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let colour = rgb.map(|c| Tint::new(c, 1.0)).unwrap_or(look::text(dark));
        div()
            .font_family(crate::icons::windows_theme_font_family())
            .text_size(px(self.tpl().icon))
            .text_color(colour.hsla())
            .child(glyph.to_string())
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
        div().w(px(width * self.cfg.font / 12.0)).text_color(colour.hsla()).child(text)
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
            .rounded(px(6.))
            .children(parts)
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx));
        let d = match open {
            Some(exe) => d
                .cursor_pointer()
                .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                .on_click(move |_, _, _| config::launch(exe, &[])),
            None => d,
        };
        self.chip(d.into_any_element(), false)
    }

    /// CPU or memory: icon, percent, usage bar.
    fn usage(&self, id: &'static str, glyph: char, word: &'static str, pct: u8, tip: String) -> AnyElement {
        let tpl = self.tpl();
        let rgb = template::usage_rgb(pct);
        let mut parts: Vec<AnyElement> = Vec::new();
        parts.push(if tpl.icons { self.icon(glyph, rgb).into_any_element() } else { self.word(word).into_any_element() });
        parts.push(self.value(34., format!("{pct}%"), rgb).into_any_element());
        if tpl.bars {
            parts.push(self.usage_bar(pct).into_any_element());
        }
        self.reading(id, parts, tip, Some("taskmgr.exe"))
    }

    /// The icon buttons of the launcher list.
    fn launchers(&self) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let font = crate::icons::windows_theme_font_family();
        let hit = self.hit();
        let shown = self.tpl().launchers.unwrap_or(usize::MAX);
        let buttons: Vec<Stateful<Div>> = self
            .cfg
            .buttons
            .iter()
            .take(shown)
            .enumerate()
            .map(|(i, b)| {
                let glyph = if b.glyph.is_empty() { b.label.chars().next().map(String::from).unwrap_or_default() } else { b.glyph.clone() };
                let (cmd, args, label) = (b.cmd.clone(), b.args.clone(), b.label.clone());
                let has_glyph = !b.glyph.is_empty();
                div()
                    .id(("topbar-button", i))
                    .w(px(hit))
                    .h(px(hit))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(self.tpl().icon))
                    .when(has_glyph, |d| d.font_family(font))
                    .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                    .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                    .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx))
                    .on_click(move |_, _, _| config::launch(&cmd, &args))
                    .child(glyph)
            })
            .collect();
        div().flex().items_center().gap(px(4.)).children(buttons).into_any_element()
    }

    /// An icon-only button for one of Windows' own surfaces; `tip` is its tooltip, `glyph` a Segoe Fluent icon.
    fn system_button(&self, id: &'static str, glyph: &'static str, tip: String, rgb: Option<u32>, on_click: fn()) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        let colour = rgb.map(|c| Tint::new(c, 1.0)).unwrap_or(look::text(dark));
        let button = div()
            .id(id)
            .w(px(hit))
            .h(px(hit))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(self.tpl().icon))
            .text_color(colour.hsla())
            .font_family(crate::icons::windows_theme_font_family())
            .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
            .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .on_click(move |_, _, _| on_click())
            .child(glyph);
        self.chip(button.into_any_element(), true)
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
                .px(px(4.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(format!("{} {}", t!("Masaüstü"), i + 1)).build(w, cx))
                .on_click(move |_, _, _| {
                    rf_win::topbar::switch_desktop(at, i);
                })
                .on_mouse_down(MouseButton::Right, |_, _, _| {
                    rf_win::dock::triggers::send(&rf_win::dock::triggers::win_chord(Some(0x09)));
                })
                .child(div().w(px(if here { 18. } else { 7. })).h(px(7.)).rounded(px(4.)).bg(tint.hsla()))
        });
        let row = div().flex().items_center().gap(px(2.)).children(dots).child(self.system_button("topbar-desktop-add", "\u{E710}", t!("Yeni masaüstü").to_string(), None, || {
            rf_win::topbar::new_desktop();
        }));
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
                let row = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::BOLD).text_size(px(tpl.time_font)).child(self.time.clone()))
                    .children((!self.date.is_empty()).then(|| div().text_color(look::text_secondary(dark).hsla()).child(self.date.clone())));
                self.chip(row.into_any_element(), false)
            }
            Widget::Cpu => {
                let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
                self.usage("topbar-cpu", '\u{E950}', "CPU", s.cpu, format!("CPU {}% - {} {}", s.cpu, cores, t!("çekirdek")))
            }
            Widget::Ram => {
                let total = s.ram_total as f64 / 1_073_741_824.0;
                let tip = format!("RAM {:.1} / {:.1} GB ({}%)", total * f64::from(s.ram) / 100.0, total, s.ram);
                self.usage("topbar-ram", '\u{EEA0}', "RAM", s.ram, tip)
            }
            Widget::Net => {
                let mut parts: Vec<AnyElement> = Vec::new();
                if tpl.icons {
                    parts.push(self.icon('\u{E896}', None).into_any_element());
                } else {
                    parts.push(self.word("\u{2193}").into_any_element());
                }
                parts.push(self.value(40., speed(s.down), None).into_any_element());
                if tpl.icons {
                    parts.push(self.icon('\u{E898}', None).into_any_element());
                } else {
                    parts.push(self.word("\u{2191}").into_any_element());
                }
                parts.push(self.value(40., speed(s.up), None).into_any_element());
                self.reading("topbar-net", parts, format!("\u{2193} {}/s  \u{2191} {}/s", speed(s.down), speed(s.up)), None)
            }
            Widget::Lang => {
                if self.layout.is_empty() {
                    return None;
                }
                let mut parts: Vec<AnyElement> = Vec::new();
                if tpl.icons {
                    parts.push(self.icon('\u{E765}', None).into_any_element());
                }
                parts.push(self.value(22., self.layout.clone(), None).into_any_element());
                self.reading("topbar-lang", parts, self.layout.clone(), None)
            }
            Widget::Notify => self.system_button("topbar-notify", "\u{E91C}", t!("Bildirimler").to_string(), None, || {
                rf_win::dock::triggers::notification_center();
            }),
            Widget::Quick => self.system_button("topbar-quick", "\u{E713}", t!("Hızlı ayarlar").to_string(), None, || {
                rf_win::dock::triggers::quick_settings();
            }),
            Widget::Lock => self.system_button("topbar-lock", "\u{E72E}", t!("Kilitle").to_string(), None, || {
                let _ = rf_win::dock::power::perform(rf_win::dock::power::Action::Lock);
            }),
            Widget::Desktops => self.desktops_row()?,
            Widget::TaskView => self.system_button("topbar-taskview", "\u{E7C4}", t!("Görev görünümü").to_string(), None, || {
                rf_win::dock::triggers::send(&rf_win::dock::triggers::win_chord(Some(0x09)));
            }),
            Widget::Power => self.system_button("topbar-power", "\u{E7E8}", t!("Güç menüsü").to_string(), Some(template::POWER), || {
                rf_win::dock::triggers::power_user_menu();
            }),
            Widget::Battery => {
                let (pct, charging) = self.battery?;
                let rgb = if charging {
                    Some(template::OK)
                } else if pct <= 15 {
                    Some(template::CRITICAL)
                } else {
                    None
                };
                let parts = vec![self.icon(battery_glyph(pct, charging), rgb).into_any_element(), self.value(34., format!("{pct}%"), rgb).into_any_element()];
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
            side = side.flex_1();
        }
        if end {
            side = side.justify_end();
        }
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
        div()
            .h(px(self.cfg.height))
            .flex()
            .items_center()
            .px(px(tpl.pad_x))
            .gap(px(tpl.gap))
            .rounded(px(tpl.radius))
            .bg(tpl.fill_tint(dark).hsla())
            .when(tpl.outline > 0.0 && tpl.margin > 0.0, |d| d.border_1().border_color(line))
            .when(tpl.outline > 0.0 && tpl.margin == 0.0, |d| d.border_b_1().border_color(line))
            .when(tpl.shadow, |d| d.shadow_lg())
    }
}

impl Render for TopBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let dark = rf_win::accent::system_is_dark();
        let tpl = self.tpl();
        let plan = self.cfg.plan.clone();
        let root = div()
            .size_full()
            .flex()
            .items_center()
            .px(px(tpl.margin))
            .text_color(look::text(dark).hsla())
            .text_size(px(self.cfg.font));
        if tpl.islands {
            // three bars of their own: left, middle and right, with the empty ones left out
            let island = |widgets: &[Widget], grow: bool, end: bool| {
                let side = self.side(widgets, false, false);
                let mut slot = div().flex().items_center().when(grow, |d| d.flex_1());
                if end {
                    slot = slot.justify_end();
                }
                slot.child(self.plate().child(side))
            };
            let shown = |widgets: &[Widget]| widgets.iter().any(|w| self.widget(*w).is_some());
            root.child(if shown(&plan.left) { island(&plan.left, true, false) } else { div().flex_1() })
                .child(if shown(&plan.middle) { island(&plan.middle, false, false) } else { div() })
                .child(if shown(&plan.right) { island(&plan.right, true, true) } else { div().flex_1() })
        } else {
            root.child(
                self.plate()
                    .w_full()
                    .child(self.side(&plan.left, true, false))
                    .child(self.side(&plan.middle, false, false))
                    .child(self.side(&plan.right, true, true)),
            )
        }
    }
}
