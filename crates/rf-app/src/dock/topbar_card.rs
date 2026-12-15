//! The Top bar page's own cards: the bar's look (template thumbnails, the control centre's three looks), the screens it shows on, and
//! two drag-and-drop editors: the LAYOUT EDITOR (a live miniature of the bar with three drop zones, left, middle and right, and a tray
//! for what is hidden) and the CONTROL CENTRE ITEMS editor (the tiles and the widgets, shown in order or in the tray).
//! A reading is a chip (the picture the bar draws for it and its name); it is dragged onto a zone (or onto another chip to take its
//! place) and onto the tray to hide it. A click on a chip opens a small popover with that reading's own options (where it sits; for
//! the clock the 24 hour, the two calendars and the weekday); a second click closes it.
//!
//! WHY CARDS OF THEIR OWN and not entries of the Dock page: an entry is one control on one field, and these are a list and pictures.
//! The editor writes the same numbers the 19 old rows did (`topbar_w_*`: 0 off, else side * 10 + place; side 1 left, 2 middle, 3 right),
//! through `Widget::set_slot`; the bar reads them as before (`topbar::prefs::plan`). The control centre's list is `Settings::cc_layout`
//! (`t:<tile>` and `w:<widget>`, see `topbar/cc_layout.rs`).

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{self, Settings};
use crate::settings_view::{button, card_body, shell, switch};
use crate::t;
use crate::theme::Palette;
use crate::topbar::{Template, Widget};

/// No chip has its popover open.
const NONE: usize = usize::MAX;
/// The chip whose popover is open (an index of `Widget::ALL`).
static PICKED: AtomicUsize = AtomicUsize::new(NONE);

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

/// The picture of a reading: the Segoe Fluent glyph the bar itself draws for it (so a chip looks like what it stands for).
fn glyph(w: Widget) -> &'static str {
    match w {
        Widget::Launchers => "\u{E71D}",
        Widget::Clock => "\u{E823}",
        Widget::Cpu => "\u{E950}",
        Widget::Ram => "\u{EEA0}",
        Widget::Net => "\u{E839}",
        Widget::Lang => "\u{E765}",
        Widget::Battery => "\u{E83F}",
        Widget::Notify => "\u{E91C}",
        Widget::Quick => "\u{E713}",
        Widget::Lock => "\u{E72E}",
        Widget::Power => "\u{E7E8}",
        Widget::TaskView => "\u{E7C4}",
        Widget::Desktops => "\u{E7F4}",
        Widget::Media => "\u{E8D6}",
        Widget::Volume => "\u{E767}",
        Widget::Wifi => "\u{E701}",
        Widget::Bluetooth => "\u{E702}",
        Widget::FocusApp => "\u{E737}",
        Widget::User => "\u{E77B}",
    }
}

/// The picture of a control centre widget (a tile brings its own glyph).
fn cc_widget_glyph(id: &str) -> &'static str {
    match id {
        "clock" => "\u{E823}",
        "calendar" => "\u{E787}",
        "weather" => "\u{E753}",
        "feed" => "\u{E900}",
        "rings" => "\u{E950}",
        "notes" => "\u{E70F}",
        "clipboard" => "\u{E77F}",
        "timer" => "\u{E916}",
        "mixer" => "\u{E767}",
        _ => "\u{E712}",
    }
}

fn hex(c: u32) -> Hsla {
    gpui_kit::rgb(c).into()
}

fn index(w: Widget) -> usize {
    Widget::ALL.iter().position(|x| *x == w).unwrap_or(0)
}

/// A glyph of the Windows icon font.
fn glyph_el(g: impl Into<SharedString>, size: f32, colour: Hsla) -> Div {
    div().font_family(crate::icons::windows_theme_font_family()).flex_shrink_0().text_size(px(size)).text_color(colour).child(g.into())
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
        div().px_3().py_1p5().rounded(px(10.)).bg(p.card_bg).border_1().border_color(p.accent).text_sm().text_color(p.text).shadow_md().child(self.title.clone())
    }
}

/// A control centre tile (`kind` 0) or widget (`kind` 1) while it is dragged.
#[derive(Clone)]
struct CcDrag {
    kind: u8,
    id: SharedString,
    title: SharedString,
}

impl Render for CcDrag {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        div().px_3().py_1p5().rounded(px(10.)).bg(p.card_bg).border_1().border_color(p.accent).text_sm().text_color(p.text).shadow_md().child(self.title.clone())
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

/// The body of every chip: its picture and its name. The caller adds the drag.
fn chip_shell(p: &Palette, id: SharedString, g: SharedString, title: SharedString, picked: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(30.))
        .px_2()
        .gap_1p5()
        .items_center()
        .flex_shrink_0()
        .rounded(px(10.))
        .border_1()
        .border_color(if picked { p.accent } else { p.border })
        .bg(if picked { p.accent.opacity(0.18) } else { p.pressed })
        .cursor_pointer()
        .child(glyph_el(g, 14., if picked { p.accent } else { p.text }))
        .child(div().text_xs().text_color(p.text).child(title))
}

fn chip(p: &Palette, w: Widget, side: Option<u8>) -> AnyElement {
    let picked = PICKED.load(Ordering::Relaxed) == index(w);
    let accent = p.accent;
    let title: SharedString = name(w).into();
    chip_shell(p, SharedString::from(format!("tb-chip-{}", index(w))), glyph(w).into(), title.clone(), picked)
        // a click opens the options of the reading, a second click closes them (a drag is no click)
        .on_click(move |_, window, _| {
            let i = index(w);
            let open = PICKED.load(Ordering::Relaxed) == i;
            PICKED.store(if open { NONE } else { i }, Ordering::Relaxed);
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

fn zone(p: &Palette, side: u8, label: &'static str, list: &[Widget]) -> AnyElement {
    let accent = p.accent;
    let area = h_flex()
        .id(SharedString::from(format!("tb-zone-{side}")))
        .w_full()
        .min_h(px(44.))
        .p_1()
        .gap_1()
        .flex_wrap()
        .items_center()
        .rounded(px(10.))
        .border_1()
        .border_color(p.border)
        .when(side == 2, |d| d.justify_center())
        .when(side == 3, |d| d.justify_end())
        .drag_over::<ChipDrag>(move |s, _, _, _| s.bg(accent.opacity(0.18)).border_color(accent))
        .on_drop(move |d: &ChipDrag, _, cx| place(cx, d.w, side, None))
        .children(list.iter().map(|w| chip(p, *w, Some(side))));
    v_flex().flex_1().min_w_0().gap_1().child(div().text_xs().text_color(p.text_secondary).child(label)).child(area).into_any_element()
}

/// One switch of a popover: its label on the left, the switch on the right.
fn option(p: &Palette, id: &'static str, label: &'static str, on: bool, set: fn(&mut Settings, bool)) -> AnyElement {
    h_flex()
        .w_full()
        .gap_3()
        .items_center()
        .justify_between()
        .child(div().text_sm().text_color(p.text).child(label))
        .child(switch(SharedString::from(id), p, on, move |_, cx| settings::update(cx, move |s| set(s, !on))))
        .into_any_element()
}

/// The small popover of an opened chip: where the reading sits (left, middle, right, hidden) and that reading's own options.
fn popover(p: &Palette, s: &Settings, w: Widget) -> AnyElement {
    let plan = crate::topbar::plan(s);
    let side: u8 = if plan.left.contains(&w) {
        1
    } else if plan.middle.contains(&w) {
        2
    } else if plan.right.contains(&w) {
        3
    } else {
        0
    };
    let places = h_flex().w_full().rounded(px(10.)).border_1().border_color(p.border).overflow_hidden().children([(1u8, t!("Sol")), (2, t!("Orta")), (3, t!("Sağ")), (0, t!("Gizli"))].into_iter().map(|(sd, label)| {
        let on = sd == side;
        let pressed = p.pressed;
        div()
            .id(SharedString::from(format!("tb-pop-side-{sd}")))
            .flex_1()
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .cursor_pointer()
            .text_color(if on { p.accent_text } else { p.text })
            .bg(if on { p.accent } else { p.pressed.opacity(0.0) })
            .when(!on, move |d| d.hover(move |s| s.bg(pressed)))
            .on_click(move |_, _, cx| {
                if on {
                    return;
                }
                if sd == 0 {
                    settings::update(cx, move |s| w.set_slot(s, 0));
                } else {
                    place(cx, w, sd, None);
                }
            })
            .child(label)
    }));
    let own: Vec<AnyElement> = match w {
        Widget::Clock => vec![
            option(p, "tb-clock24", t!("24 saat"), s.topbar_clock24, |s, v| s.topbar_clock24 = v),
            option(p, "tb-greg", t!("Miladi"), s.topbar_date_gregorian, |s, v| s.topbar_date_gregorian = v),
            option(p, "tb-jalali", t!("İran (Celali) tarihi"), s.topbar_date_jalali, |s, v| s.topbar_date_jalali = v),
            option(p, "tb-weekday", t!("Hafta günü"), s.topbar_date_weekday, |s, v| s.topbar_date_weekday = v),
        ],
        Widget::Launchers => vec![div().text_xs().text_color(p.text_secondary).child(t!("Düğmeler Genel bölümündeki Başlatıcı düğmeleri satırında.")).into_any_element()],
        _ => vec![div().text_xs().text_color(p.text_secondary).child(t!("Bu parçanın ek seçeneği yok.")).into_any_element()],
    };
    let close = div()
        .id("tb-pop-close")
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(p.pressed))
        .on_click(|_, window, _| {
            PICKED.store(NONE, Ordering::Relaxed);
            window.refresh();
        })
        .child(glyph_el("\u{E711}", 12., p.text_secondary));
    v_flex()
        .id("tb-popover")
        .absolute()
        .top(relative(1.))
        .mt_1()
        .w(px(300.))
        .p_3()
        .gap_2()
        .rounded(px(14.))
        .bg(hex(0x242428))
        .border_1()
        .border_color(p.accent.opacity(0.5))
        .shadow_lg()
        .occlude()
        .when(side == 2, |d| d.left(relative(0.5)).ml(px(-150.)))
        .when(side == 3, |d| d.right_0())
        .when(side < 2, |d| d.left_0())
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(glyph_el(glyph(w), 16., p.accent))
                .child(div().flex_1().text_sm().text_color(p.text).child(name(w)))
                .child(close),
        )
        .child(places)
        .children(own)
        .into_any_element()
}

/// The layout editor.
pub(crate) fn layout(p: &Palette, s: &Settings) -> Div {
    let plan = crate::topbar::plan(s);
    let hidden: Vec<Widget> = Widget::ALL.iter().copied().filter(|w| !plan.has(*w)).collect();
    let accent = p.accent;
    let open = Widget::ALL.get(PICKED.load(Ordering::Relaxed)).copied();
    let bar = h_flex()
        .relative()
        .w_full()
        .gap_2()
        .p_2()
        .rounded(px(14.))
        .bg(hex(0x1C1C1E))
        .border_1()
        .border_color(p.border)
        .child(zone(p, 1, t!("Sol"), &plan.left))
        .child(zone(p, 2, t!("Orta"), &plan.middle))
        .child(zone(p, 3, t!("Sağ"), &plan.right))
        .when_some(open, |d, w| d.child(deferred(popover(p, s, w)).with_priority(3)));
    let tray = v_flex().w_full().gap_1().child(div().text_xs().text_color(p.text_secondary).child(t!("Gizli"))).child(
        h_flex()
            .id("tb-tray")
            .w_full()
            .min_h(px(44.))
            .p_1()
            .gap_1()
            .flex_wrap()
            .items_center()
            .rounded(px(10.))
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
    let body = v_flex().pl(px(50.)).pr_4().pb_3().gap_2().child(bar).child(tray);
    shell(p)
        .child(card_body(p, L::PanelTop, t!("Çubuk düzeni").into(), Some(t!("Parçaları sürükleyin: bir bölgeye bırakın, sırayı değiştirin ya da Gizli alanına atın. Seçenekleri için bir parçaya tıklayın.").into()), None))
        .child(body)
}

/// Moves a control centre tile or widget: in front of `before`, else last (`keep`), or out of the list (not `keep`). The list is the
/// saved one, written whole again.
fn cc_edit(cx: &mut App, kind: u8, id: String, before: Option<String>, keep: bool) {
    settings::update(cx, move |s| {
        let (mut tiles, mut widgets) = crate::topbar::cc_split(&s.cc_layout);
        let list = if kind == 0 { &mut tiles } else { &mut widgets };
        list.retain(|x| *x != id);
        if keep {
            let at = before.and_then(|b| list.iter().position(|x| *x == b)).unwrap_or(list.len());
            list.insert(at, id);
        }
        s.cc_layout = crate::topbar::cc_join(&tiles, &widgets);
    });
}

fn cc_chip(p: &Palette, kind: u8, id: &'static str, title: SharedString, g: SharedString, shown: bool) -> AnyElement {
    let accent = p.accent;
    let drag = CcDrag { kind, id: id.into(), title: title.clone() };
    chip_shell(p, SharedString::from(format!("tb-cc-{kind}-{id}")), g, title, false)
        .on_drag(drag, |d: &CcDrag, _, _, cx| cx.new(|_| d.clone()))
        .when(shown, move |c| {
            c.drag_over::<CcDrag>(move |s, _, _, _| s.border_l_2().border_color(accent)).on_drop(move |d: &CcDrag, _, cx| {
                cx.stop_propagation();
                if d.kind == kind {
                    cc_edit(cx, kind, d.id.to_string(), Some(id.to_string()), true);
                }
            })
        })
        .into_any_element()
}

/// A drop area of the control centre editor: `shown` is the ordered list, else the tray of what is off.
fn cc_zone(p: &Palette, id: &'static str, kind: u8, shown: bool, items: Vec<AnyElement>, hint: &'static str) -> AnyElement {
    let accent = p.accent;
    let dim = p.text_tertiary;
    let empty = items.is_empty();
    h_flex()
        .id(id)
        .w_full()
        .min_h(px(44.))
        .p_1()
        .gap_1()
        .flex_wrap()
        .items_center()
        .rounded(px(10.))
        .border_1()
        .border_color(p.border)
        .drag_over::<CcDrag>(move |s, _, _, _| s.bg(accent.opacity(0.18)).border_color(accent))
        .on_drop(move |d: &CcDrag, _, cx| {
            if d.kind == kind {
                cc_edit(cx, kind, d.id.to_string(), None, shown);
            }
        })
        .when(empty, move |d| d.child(div().px_1().text_xs().text_color(dim).child(hint)))
        .children(items)
        .into_any_element()
}

/// The control centre's items: its tiles and its widgets, each in the order they show, with a tray for what is off. Dropping a chip on
/// the tray turns it off, dropping it on the list (or on a chip) turns it on there.
pub(crate) fn control_centre(p: &Palette, s: &Settings) -> Div {
    let (tiles, widgets) = crate::topbar::cc_split(&s.cc_layout);
    let tile_all = crate::topbar::cc_tile_list();
    let widget_all = crate::topbar::cc_widget_list();
    let tile_chip = |t: &(&'static str, &'static str, &'static str), shown: bool| cc_chip(p, 0, t.0, crate::i18n::t(t.1).into(), t.2.into(), shown);
    let widget_chip = |w: &(&'static str, &'static str), shown: bool| cc_chip(p, 1, w.0, crate::i18n::t(w.1).into(), cc_widget_glyph(w.0).into(), shown);
    let tiles_on: Vec<AnyElement> = tiles.iter().filter_map(|id| tile_all.iter().find(|t| t.0 == id.as_str())).map(|t| tile_chip(t, true)).collect();
    let tiles_off: Vec<AnyElement> = tile_all.iter().filter(|t| !tiles.iter().any(|id| id == t.0)).map(|t| tile_chip(t, false)).collect();
    let widgets_on: Vec<AnyElement> = widgets.iter().filter_map(|id| widget_all.iter().find(|w| w.0 == id.as_str())).map(|w| widget_chip(w, true)).collect();
    let widgets_off: Vec<AnyElement> = widget_all.iter().filter(|w| !widgets.iter().any(|id| id == w.0)).map(|w| widget_chip(w, false)).collect();
    let label = |text: &'static str| div().text_xs().text_color(p.text_secondary).child(text);
    let body = v_flex()
        .pl(px(50.))
        .pr_4()
        .pb_3()
        .gap_2()
        .child(label(t!("Kutucuklar (sırayla gösterilir)")))
        .child(cc_zone(p, "tb-cc-tiles", 0, true, tiles_on, t!("Eklemek için kutucukları buraya sürükleyin")))
        .child(label(t!("Kapalı kutucuklar")))
        .child(cc_zone(p, "tb-cc-tiles-off", 0, false, tiles_off, t!("Hepsi açık")))
        .child(label(t!("Gereçler (sırayla gösterilir)")))
        .child(cc_zone(p, "tb-cc-widgets", 1, true, widgets_on, t!("Eklemek için gereçleri buraya sürükleyin")))
        .child(label(t!("Kapalı gereçler")))
        .child(cc_zone(p, "tb-cc-widgets-off", 1, false, widgets_off, t!("Hepsi açık")));
    let reset = button("tb-cc-reset", p, t!("Varsayılana dön"), |_, cx| settings::update(cx, |s| s.cc_layout = Vec::new()));
    shell(p)
        .child(card_body(p, L::SlidersHorizontal, t!("Denetim merkezi öğeleri").into(), Some(t!("Hızlı ayarlar panelinde hangi kutucuk ve gereçlerin, hangi sırayla görüneceğini seçin.").into()), Some(reset)))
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
