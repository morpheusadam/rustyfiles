//! The Top bar page's own cards: the bar's look (template thumbnails, the control centre's three looks), the screens it shows on, and
//! the LAYOUT EDITOR: a live miniature of the bar with three drop zones (left, middle, right) and a tray for what is hidden.
//! A reading is a chip (its picture and a short name); it is dragged onto a zone (or onto another chip to take its place) and onto the
//! tray to hide it. A click on a chip picks it: the clock's own options (24 hour, the two calendars, the weekday) open under the bar.
//!
//! WHY CARDS OF THEIR OWN and not entries of the Dock page: an entry is one control on one field, and these are a list and pictures.
//! The editor writes the same numbers the 19 old rows did (`topbar_w_*`: 0 off, else side * 10 + place; side 1 left, 2 middle, 3 right),
//! through `Widget::set_slot`; the bar reads them as before (`topbar::prefs::plan`).

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{self, Settings};
use crate::settings_view::{card_body, shell, switch};
use crate::t;
use crate::theme::Palette;
use crate::topbar::{Template, Widget};

/// The chip that was clicked last (an index of `Widget::ALL`); the clock at first, so its options are in sight.
static PICKED: AtomicUsize = AtomicUsize::new(1);

fn name(w: Widget) -> &'static str {
    match w {
        Widget::Launchers => t!("Başlatıcılar"),
        Widget::Clock => t!("Saat ve tarih"),
        Widget::Cpu => t!("İşlemci"),
        Widget::Ram => t!("Bellek"),
        Widget::Net => t!("Ağ"),
        Widget::Lang => t!("Klavye dili"),
        Widget::Battery => t!("Pil"),
        Widget::Notify => t!("Bildirimler"),
        Widget::Quick => t!("Denetim merkezi"),
        Widget::Lock => t!("Kilit"),
        Widget::Power => t!("Güç"),
        Widget::TaskView => t!("Görev görünümü"),
        Widget::Desktops => t!("Masaüstleri"),
        Widget::Media => t!("Medya"),
        Widget::Volume => t!("Ses"),
        Widget::Wifi => t!("Wi-Fi"),
        Widget::Bluetooth => t!("Bluetooth"),
        Widget::FocusApp => t!("Açık uygulama"),
        Widget::User => t!("Kullanıcı"),
    }
}

fn icon(w: Widget) -> L {
    match w {
        Widget::Launchers => L::LayoutGrid,
        Widget::Clock => L::Clock,
        Widget::Cpu => L::Cpu,
        Widget::Ram => L::Gauge,
        Widget::Net => L::Network,
        Widget::Lang => L::Languages,
        Widget::Battery => L::BatteryFull,
        Widget::Notify => L::Bell,
        Widget::Quick => L::SlidersHorizontal,
        Widget::Lock => L::Lock,
        Widget::Power => L::Power,
        Widget::TaskView => L::LayoutPanelLeft,
        Widget::Desktops => L::Layers,
        Widget::Media => L::Music,
        Widget::Volume => L::Volume2,
        Widget::Wifi => L::Wifi,
        Widget::Bluetooth => L::Bluetooth,
        Widget::FocusApp => L::AppWindow,
        Widget::User => L::User,
    }
}

fn hex(c: u32) -> Hsla {
    gpui_kit::rgb(c).into()
}

fn index(w: Widget) -> usize {
    Widget::ALL.iter().position(|x| *x == w).unwrap_or(0)
}

/// A chip while it is dragged: which reading and its name (the picture that follows the pointer).
#[derive(Clone)]
struct ChipDrag {
    w: Widget,
    title: SharedString,
}

impl Render for ChipDrag {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        div().px_3().py_1p5().rounded(crate::theme::RADIUS).bg(p.card_bg).border_1().border_color(p.accent).text_sm().text_color(p.text).shadow_md().child(self.title.clone())
    }
}

/// Puts a reading on a side: in front of `before` (a reading of that side), else at the end. The side's places are numbered again from 1
/// (the bar orders a side by them); the other side keeps its numbers.
fn place(cx: &mut App, w: Widget, side: u8, before: Option<Widget>) {
    settings::update(cx, move |s| {
        let plan = crate::topbar::plan(s);
        let mut list: Vec<Widget> = match side {
            1 => plan.left,
            2 => plan.middle,
            _ => plan.right,
        }
        .into_iter()
        .filter(|x| *x != w)
        .collect();
        let at = before.and_then(|b| list.iter().position(|x| *x == b)).unwrap_or(list.len());
        list.insert(at, w);
        // (a side holds nine places: the tenth would be the next side's number)
        if list.len() > 9 {
            return;
        }
        for (i, x) in list.iter().enumerate() {
            x.set_slot(s, side * 10 + i as u8 + 1);
        }
    });
}

fn chip(p: &Palette, w: Widget, side: Option<u8>) -> AnyElement {
    let picked = PICKED.load(Ordering::Relaxed) == index(w);
    let accent = p.accent;
    let title: SharedString = name(w).into();
    h_flex()
        .id(SharedString::from(format!("tb-chip-{}", index(w))))
        .h(px(28.))
        .px_2()
        .gap_1p5()
        .items_center()
        .flex_shrink_0()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .border_color(if picked { p.accent } else { p.border })
        .bg(if picked { p.accent.opacity(0.18) } else { p.pressed })
        .cursor_pointer()
        .child(Icon::new(icon(w)).size(px(14.)).flex_shrink_0().text_color(p.text))
        .child(div().text_xs().text_color(p.text).child(title.clone()))
        .on_click(|_, window, _| window.refresh())
        .on_mouse_down(MouseButton::Left, move |_, window, _| {
            PICKED.store(index(w), Ordering::Relaxed);
            window.refresh();
        })
        .on_drag(ChipDrag { w, title }, |d: &ChipDrag, _, _, cx| cx.new(|_| d.clone()))
        // a chip dropped on a chip of a side takes its place there (the mark is on its left edge)
        .when_some(side, |c, side| {
            c.drag_over::<ChipDrag>(move |s, _, _, _| s.border_l_2().border_color(accent)).on_drop(move |d: &ChipDrag, _, cx| {
                cx.stop_propagation();
                place(cx, d.w, side, Some(w));
            })
        })
        .into_any_element()
}

fn zone(p: &Palette, s: &Settings, side: u8, label: &'static str, list: &[Widget]) -> AnyElement {
    let _ = s;
    let accent = p.accent;
    let area = h_flex()
        .id(SharedString::from(format!("tb-zone-{side}")))
        .w_full()
        .min_h(px(40.))
        .p_1()
        .gap_1()
        .flex_wrap()
        .items_center()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .when(side == 2, |d| d.justify_center())
        .when(side == 3, |d| d.justify_end())
        .drag_over::<ChipDrag>(move |s, _, _, _| s.bg(accent.opacity(0.18)).border_color(accent))
        .on_drop(move |d: &ChipDrag, _, cx| place(cx, d.w, side, None))
        .children(list.iter().map(|w| chip(p, *w, Some(side))));
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().text_xs().text_color(p.text_secondary).child(label))
        .child(area)
        .into_any_element()
}

/// The clock's own options, under the bar when the clock's chip is the picked one (the other readings have none).
fn clock_options(p: &Palette, s: &Settings) -> Option<AnyElement> {
    if PICKED.load(Ordering::Relaxed) != index(Widget::Clock) {
        return None;
    }
    let opt = |id: &'static str, label: &'static str, on: bool, set: fn(&mut Settings, bool)| {
        h_flex()
            .gap_2()
            .items_center()
            .child(switch(SharedString::from(id), p, on, move |_, cx| {
                settings::update(cx, move |s| set(s, !on));
            }))
            .child(div().text_xs().text_color(p.text).child(label))
    };
    Some(
        h_flex()
            .gap_5()
            .flex_wrap()
            .items_center()
            .pt_2()
            .child(div().text_xs().text_color(p.text_secondary).child(t!("Saat ve tarih")))
            .child(opt("tb-clock24", t!("24 saat"), s.topbar_clock24, |s, v| s.topbar_clock24 = v))
            .child(opt("tb-greg", t!("Miladi"), s.topbar_date_gregorian, |s, v| s.topbar_date_gregorian = v))
            .child(opt("tb-jalali", t!("Celali"), s.topbar_date_jalali, |s, v| s.topbar_date_jalali = v))
            .child(opt("tb-weekday", t!("Hafta günü"), s.topbar_date_weekday, |s, v| s.topbar_date_weekday = v))
            .into_any_element(),
    )
}

/// The layout editor.
pub(crate) fn layout(p: &Palette, s: &Settings) -> Div {
    let plan = crate::topbar::plan(s);
    let hidden: Vec<Widget> = Widget::ALL.iter().copied().filter(|w| !plan.has(*w)).collect();
    let accent = p.accent;
    let bar = h_flex()
        .w_full()
        .gap_2()
        .p_2()
        .rounded(px(14.))
        .bg(hex(0x1C1C1E))
        .border_1()
        .border_color(p.border)
        .child(zone(p, s, 1, t!("Sol"), &plan.left))
        .child(zone(p, s, 2, t!("Orta"), &plan.middle))
        .child(zone(p, s, 3, t!("Sağ"), &plan.right));
    let tray = v_flex().w_full().gap_1().child(div().text_xs().text_color(p.text_secondary).child(t!("Gizli"))).child(
        h_flex()
            .id("tb-tray")
            .w_full()
            .min_h(px(40.))
            .p_1()
            .gap_1()
            .flex_wrap()
            .items_center()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .drag_over::<ChipDrag>(move |s, _, _, _| s.bg(accent.opacity(0.18)).border_color(accent))
            .on_drop(|d: &ChipDrag, _, cx| {
                let w = d.w;
                settings::update(cx, move |s| w.set_slot(s, 0));
            })
            .when(hidden.is_empty(), |d| d.child(div().px_1().text_xs().text_color(p.text_tertiary).child(t!("Gizlemek için buraya sürükleyin"))))
            .children(hidden.iter().map(|w| chip(p, *w, None))),
    );
    let body = v_flex().pl(px(50.)).pr_4().pb_3().gap_2().child(bar).child(tray).children(clock_options(p, s));
    shell(p)
        .child(card_body(p, L::PanelTop, t!("Çubuk düzeni").into(), Some(t!("Parçaları sürükleyin: bir bölgeye bırakın, sırayı değiştirin ya da Gizli alanına atın.").into()), None))
        .child(body)
}

/// A pick of one value as a few buttons side by side.
fn segmented(p: &Palette, id: &'static str, on: usize, labels: &[&'static str], set: fn(&mut Settings, usize)) -> AnyElement {
    h_flex()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
        .children(labels.iter().enumerate().map(|(i, l)| {
            let pressed = p.pressed;
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .px_3()
                .h(px(28.))
                .flex()
                .items_center()
                .text_xs()
                .cursor_pointer()
                .text_color(if i == on { p.accent_text } else { p.text })
                .bg(if i == on { p.accent } else { p.pressed.opacity(0.0) })
                .when(i != on, move |d| d.hover(move |s| s.bg(pressed)))
                .on_click(move |_, _, cx| settings::update(cx, move |s| set(s, i)))
                .child(*l)
        }))
        .into_any_element()
}

/// The screens: one monitor or all.
pub(crate) fn displays(p: &Palette, s: &Settings) -> Div {
    let ctl = segmented(p, "tb-screens", usize::from(s.topbar_all_monitors), &[t!("Ana ekran"), t!("Tüm ekranlar")], |s, i| s.topbar_all_monitors = i == 1);
    shell(p).child(card_body(p, L::Monitor, t!("Çubuğun gösterildiği ekranlar").into(), Some(t!("Hızlı ayarlar paneli tıkladığınız ekranda açılır.").into()), Some(ctl)))
}

/// A tiny picture of a template's bar: floating or flush, one bar or three islands.
fn thumb(p: &Palette, i: usize, on: bool) -> AnyElement {
    let tpl = Template::of(i as u8);
    let fill = hex(tpl.fill.0);
    let fill = fill.opacity(tpl.fill.1.max(0.55));
    let r = px(if tpl.radius > 6.0 { 6. } else { 1. });
    let bar = if tpl.islands {
        h_flex().w_full().gap_1().justify_between().children([14., 20., 14.].map(|w| div().w(px(w)).h(px(8.)).rounded_full().bg(fill)))
    } else {
        h_flex().w_full().h(px(8.)).rounded(r).bg(fill)
    };
    let sel = p.accent;
    let name = crate::i18n::t(tpl.name).to_string();
    v_flex()
        .id(SharedString::from(format!("tb-tpl-{i}")))
        .gap_1()
        .items_center()
        .cursor_pointer()
        .on_click(move |_, _, cx| settings::update(cx, move |s| s.topbar_template = i as u8))
        .child(
            div()
                .w(px(78.))
                .h(px(40.))
                .p(px(if tpl.margin > 0.0 { 4. } else { 0. }))
                .rounded(px(6.))
                .bg(hex(0x34527A))
                .border_2()
                .border_color(if on { sel } else { p.border })
                .child(bar),
        )
        .child(div().text_xs().text_color(if on { p.text } else { p.text_secondary }).child(name))
        .into_any_element()
}

/// A swatch of one of the control centre's looks.
fn swatch(p: &Palette, i: usize, on: bool, label: String) -> AnyElement {
    let colour = [0x2C2C2E, 0x6750A4, 0x1E1E2E].get(i).copied().unwrap_or(0x2C2C2E);
    let ring = if on { p.accent } else { p.border };
    v_flex()
        .id(SharedString::from(format!("tb-ccth-{i}")))
        .gap_1()
        .items_center()
        .cursor_pointer()
        .on_click(move |_, _, cx| settings::update(cx, move |s| s.cc_theme = i as u8))
        .child(div().size(px(34.)).rounded_full().bg(hex(colour)).border_2().border_color(ring))
        .child(div().text_xs().text_color(if on { p.text } else { p.text_secondary }).child(label))
        .into_any_element()
}

/// The look: the template as pictures, the control centre's look as three swatches.
pub(crate) fn appearance(p: &Palette, s: &Settings) -> Vec<AnyElement> {
    let on = usize::from(s.topbar_template).min(Template::ALL.len() - 1);
    let templates = h_flex().pl(px(50.)).pr_4().pb_3().gap_3().flex_wrap().children((0..Template::ALL.len()).map(|i| thumb(p, i, i == on)));
    let themes = crate::topbar::cc_theme_choices();
    let cur = usize::from(s.cc_theme);
    let swatches = h_flex().pl(px(50.)).pr_4().pb_3().gap_4().children(themes.into_iter().map(|(i, label)| swatch(p, usize::from(i), usize::from(i) == cur, label)));
    vec![
        shell(p)
            .child(card_body(p, L::Layers, t!("Şablon").into(), Some(t!("Çubuğun hazır görünümü.").into()), None))
            .child(templates)
            .into_any_element(),
        shell(p)
            .child(card_body(p, L::Palette, t!("Denetim merkezi görünümü").into(), Some(t!("Hızlı ayarlar panelinin ve gereçlerinin teması.").into()), None))
            .child(swatches)
            .into_any_element(),
    ]
}
