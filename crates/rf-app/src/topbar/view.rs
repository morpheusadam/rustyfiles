//! The top bar's one view: the readings of each side in the order the settings give. It draws only when the once-a-second tick in
//! `mod.rs` hands it something new.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::config;
use super::prefs::{Prefs, Widget};
use crate::dock::look;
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

impl TopBar {
    /// The size of a button or a reading's slot: 28 px, or less on a bar too low for it.
    fn hit(&self) -> f32 {
        (self.cfg.height - 2.0).min(28.0)
    }

    /// A reading in a slot of fixed width (at the 12 px text size; it grows with the text), so the bar does not shift when the digits
    /// change; a click opens `open`, if given.
    fn stat(&self, id: &'static str, width: f32, text: String, open: Option<&'static str>) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let d = div().id(id).w(px(width * self.cfg.font / 12.0)).h(px(self.hit())).flex().items_center().justify_center().rounded(px(6.)).child(text);
        match open {
            Some(exe) => d
                .cursor_pointer()
                .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                .on_click(move |_, _, _| config::launch(exe, &[]))
                .into_any_element(),
            None => d.into_any_element(),
        }
    }

    /// The icon buttons of the launcher list.
    fn launchers(&self) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let font = crate::icons::windows_theme_font_family();
        let hit = self.hit();
        let buttons: Vec<Stateful<Div>> = self
            .cfg
            .buttons
            .iter()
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(self.cfg.font + 3.0))
                    .when(has_glyph, |d| d.font_family(font))
                    .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                    .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                    .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx))
                    .on_click(move |_, _, _| config::launch(&cmd, &args))
                    .child(glyph)
            })
            .collect();
        div().flex().items_center().gap(px(8.)).children(buttons).into_any_element()
    }

    /// An icon-only button for one of Windows' own surfaces; `tip` is its tooltip, `glyph` a Segoe Fluent icon.
    fn system_button(&self, id: &'static str, glyph: &'static str, tip: String, on_click: fn()) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        div()
            .id(id)
            .w(px(hit))
            .h(px(hit))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(self.cfg.font + 3.0))
            .font_family(crate::icons::windows_theme_font_family())
            .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
            .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .on_click(move |_, _, _| on_click())
            .child(glyph)
            .into_any_element()
    }

    /// One dot for each virtual desktop, the one in front drawn wider. A click goes to that desktop, the plus adds one and a right
    /// click opens Task View.
    fn desktops_row(&self) -> Option<AnyElement> {
        let (count, at) = self.desktops?;
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        let dots = (0..count).map(|i| {
            let here = i == at;
            let tint = if here { look::text(dark) } else { look::text_secondary(dark) };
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
                .child(div().w(px(if here { 18. } else { 8. })).h(px(8.)).rounded(px(4.)).bg(tint.hsla()))
        });
        let add = self.system_button("topbar-desktop-add", "\u{E710}", t!("Yeni masaüstü").to_string(), || {
            rf_win::topbar::new_desktop();
        });
        Some(div().flex().items_center().gap(px(2.)).children(dots).child(add).into_any_element())
    }

    /// One reading, or nothing when this machine has none (no battery, no keyboard layout yet).
    fn widget(&self, w: Widget) -> Option<AnyElement> {
        let dark = rf_win::accent::system_is_dark();
        let s = self.sample;
        Some(match w {
            Widget::Launchers => (!self.cfg.buttons.is_empty()).then(|| self.launchers())?,
            Widget::Clock => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(self.time.clone())
                .children((!self.date.is_empty()).then(|| div().text_color(look::text_secondary(dark).hsla()).child(self.date.clone())))
                .into_any_element(),
            Widget::Cpu => self.stat("topbar-cpu", 64., format!("CPU {}%", s.cpu), Some("taskmgr.exe")),
            Widget::Ram => self.stat("topbar-ram", 64., format!("RAM {}%", s.ram), Some("taskmgr.exe")),
            Widget::Net => self.stat("topbar-net", 112., format!("\u{2193}{} \u{2191}{}", speed(s.down), speed(s.up)), None),
            Widget::Lang => (!self.layout.is_empty()).then(|| self.stat("topbar-lang", 32., self.layout.clone(), None))?,
            Widget::Notify => self.system_button("topbar-notify", "\u{E91C}", t!("Bildirimler").to_string(), || {
                rf_win::dock::triggers::notification_center();
            }),
            Widget::Quick => self.system_button("topbar-quick", "\u{E713}", t!("Hızlı ayarlar").to_string(), || {
                rf_win::dock::triggers::quick_settings();
            }),
            Widget::Lock => self.system_button("topbar-lock", "\u{E72E}", t!("Kilitle").to_string(), || {
                let _ = rf_win::dock::power::perform(rf_win::dock::power::Action::Lock);
            }),
            Widget::Desktops => self.desktops_row()?,
            Widget::TaskView => self.system_button("topbar-taskview", "\u{E7C4}", t!("Görev görünümü").to_string(), || {
                rf_win::dock::triggers::send(&rf_win::dock::triggers::win_chord(Some(0x09)));
            }),
            Widget::Power => self.system_button("topbar-power", "\u{E7E8}", t!("Güç menüsü").to_string(), || {
                rf_win::dock::triggers::power_user_menu();
            }),
            Widget::Battery => {
                let (pct, charging) = self.battery?;
                self.stat("topbar-battery", 56., format!("{}{pct}%", if charging { "+" } else { "" }), None)
            }
        })
    }

    /// One side: its readings with a thin separator between neighbours.
    fn side(&self, widgets: &[Widget], grow: bool, end: bool) -> Div {
        let dark = rf_win::accent::system_is_dark();
        let mut side = div().flex().items_center().gap(px(8.));
        if grow {
            side = side.flex_1();
        }
        if end {
            side = side.justify_end();
        }
        let mut first = true;
        for w in widgets {
            let Some(el) = self.widget(*w) else { continue };
            if !first {
                side = side.child(div().w(px(1.)).h(px(14.)).mx(px(4.)).bg(look::separator(dark).hsla()));
            }
            first = false;
            side = side.child(el);
        }
        side
    }
}

impl Render for TopBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let dark = rf_win::accent::system_is_dark();
        let plan = self.cfg.plan.clone();
        div()
            .size_full()
            .flex()
            .items_center()
            .px(px(12.))
            .bg(look::fallback_fill(dark).hsla())
            .text_color(look::text(dark).hsla())
            .text_size(px(self.cfg.font))
            .child(self.side(&plan.left, true, false))
            .child(self.side(&plan.middle, false, false))
            .child(self.side(&plan.right, true, true))
    }
}
