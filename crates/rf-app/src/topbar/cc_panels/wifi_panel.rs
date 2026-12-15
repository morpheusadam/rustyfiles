//! The Wi-Fi detail: the connected network on top, the others under "Diğer ağlar" (name, lock, signal, one row 44 px). A click
//! joins a saved or open network, leaves the connected one, or opens a password field under the row for a network that needs one.
//! A saved row can be swiped sideways (or right-clicked) to show a red "Unut" that forgets it.

use futures::StreamExt;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::ccsys::wifi::{self, AccessPoint, Plan, Session, WifiState};

use super::common::{Pal, pal, wifi_icon};
use crate::t;
use crate::topbar::cc_theme::Tokens;

const ROW_H: f32 = 44.0;
const FORGET_W: f32 = 84.0;

pub struct WifiPanel {
    tokens: &'static Tokens,
    dark: bool,
    state: WifiState,
    /// The first list has arrived (before it the panel says it is searching).
    loaded: bool,
    /// The network whose password is being asked.
    asking: Option<String>,
    /// The saved network whose red "Unut" is showing.
    swiped: Option<String>,
    reveal: bool,
    bad: bool,
    masked: Entity<InputState>,
    plain: Entity<InputState>,
    live: Option<(Session, Task<()>)>,
    _subs: Vec<Subscription>,
}

impl WifiPanel {
    pub fn new(tokens: &'static Tokens, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let masked = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Şifre")).masked(true));
        let plain = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Şifre")));
        let mut subs = Vec::new();
        for input in [&masked, &plain] {
            subs.push(cx.subscribe_in(input, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.join(window, cx),
                InputEvent::Change => {
                    if this.bad {
                        this.bad = false;
                        cx.notify();
                    }
                }
                _ => {}
            }));
        }
        WifiPanel { tokens, dark: true, state: WifiState::default(), loaded: false, asking: None, swiped: None, reveal: false, bad: false, masked, plain, live: None, _subs: subs }
    }

    pub fn set_tokens(&mut self, tokens: &'static Tokens, cx: &mut Context<Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        cx.notify();
    }

    /// Starts following the networks and asks Windows to look again.
    pub fn on_open(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<WifiState>();
        let session = wifi::open(move |s| {
            let _ = tx.unbounded_send(s);
        });
        session.scan();
        let task = cx.spawn(async move |this, cx| {
            while let Some(s) = rx.next().await {
                let alive = this.update(cx, |me, cx| {
                    me.loaded = true;
                    me.state = s;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        self.live = Some((session, task));
    }

    /// Stops following and forgets what was typed.
    pub fn on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.live = None;
        self.loaded = false;
        self.asking = None;
        self.swiped = None;
        self.reveal = false;
        self.bad = false;
        for input in [&self.masked, &self.plain] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn input(&self) -> &Entity<InputState> {
        if self.reveal { &self.plain } else { &self.masked }
    }

    fn pick(&mut self, ap: &AccessPoint, window: &mut Window, cx: &mut Context<Self>) {
        self.swiped = None;
        match wifi::plan(ap) {
            Plan::Leave => wifi::disconnect(),
            Plan::Join => wifi::connect(&ap.ssid, None),
            Plan::Settings => wifi::open_settings(),
            Plan::AskPassword => {
                // a second click on the same row folds it
                self.asking = if self.asking.as_deref() == Some(ap.ssid.as_str()) { None } else { Some(ap.ssid.clone()) };
                self.bad = false;
                if self.asking.is_some() {
                    let input = self.input().clone();
                    input.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        s.focus(window, cx);
                    });
                }
            }
        }
        cx.notify();
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ssid) = self.asking.clone() else { return };
        let password = self.input().read(cx).value().to_string();
        if !wifi::valid_password(&password) {
            self.bad = true;
            return cx.notify();
        }
        wifi::connect(&ssid, Some(&password));
        self.cancel(window, cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = None;
        self.bad = false;
        for input in [&self.masked, &self.plain] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn toggle_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input().read(cx).value().to_string();
        self.reveal = !self.reveal;
        let now = self.input().clone();
        now.update(cx, |s, cx| {
            s.set_value(typed, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn button(&self, id: &'static str, text: SharedString, fill: Option<Hsla>, p: Pal) -> Stateful<Div> {
        let t = self.tokens;
        div()
            .id(id)
            .h(px(32.))
            .px(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded(px(t.radius_tile))
            .text_size(px(t.text_body))
            .when_some(fill, |d, c| d.bg(c).text_color(rgba(0xFFFF_FFFF)))
            .when(fill.is_none(), |d| d.bg(p.module).text_color(p.text))
            .child(text)
    }

    fn row(&mut self, i: usize, ap: &AccessPoint, p: Pal, cx: &mut Context<Self>) -> AnyElement {
        let t = *self.tokens;
        let swiped = self.swiped.as_deref() == Some(ap.ssid.as_str()) && ap.has_profile;
        let asking = self.asking.as_deref() == Some(ap.ssid.as_str());
        let (pick_ap, swipe_ssid, right_ssid, forget_ssid) = (ap.clone(), ap.ssid.clone(), ap.ssid.clone(), ap.ssid.clone());
        let saved = ap.has_profile;
        let main = h_flex()
            .id(("ccp-wifi-row", i))
            .flex_1()
            .h(px(ROW_H))
            .px(px(t.pad))
            .gap(px(8.))
            .items_center()
            .cursor_pointer()
            .rounded(px(t.radius_tile))
            .bg(p.module)
            .text_size(px(t.text_body))
            .text_color(p.text)
            .child(div().flex_1().overflow_hidden().child(ap.ssid.clone()))
            .when(ap.connected, |d| d.child(Icon::new(L::Check).size(px(16.)).text_color(p.accent)))
            .when(ap.secured, |d| d.child(Icon::new(L::Lock).size(px(14.)).text_color(p.dim)))
            .child(Icon::new(wifi_icon(ap.bars)).size(px(18.)).text_color(p.text))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&pick_ap, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if saved {
                        this.swiped = if this.swiped.as_deref() == Some(right_ssid.as_str()) { None } else { Some(right_ssid.clone()) };
                        cx.notify();
                    }
                }),
            )
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                // a sideways swipe: to the left shows "Unut", back to the right hides it
                let (x, y) = match e.delta {
                    ScrollDelta::Lines(p) => (p.x, p.y),
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                };
                if saved && x.abs() > y.abs() && x != 0.0 {
                    this.swiped = if x > 0.0 { Some(swipe_ssid.clone()) } else { None };
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        let line = h_flex().gap(px(6.)).child(main).when(swiped, |d| {
            d.child(
                div()
                    .id(("ccp-wifi-forget", i))
                    .w(px(FORGET_W))
                    .h(px(ROW_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .rounded(px(t.radius_tile))
                    .bg(p.danger)
                    .text_size(px(t.text_body))
                    .text_color(rgba(0xFFFF_FFFF))
                    .child(t!("Unut"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        wifi::forget(&forget_ssid);
                        this.swiped = None;
                        cx.notify();
                    })),
            )
        });
        v_flex().gap(px(6.)).child(line).when(asking, |d| d.child(self.password_box(p, cx))).into_any_element()
    }

    /// The field under a row: a blue ring, an eye, Cancel and Join (a red ring and a line when the password cannot be right).
    fn password_box(&self, p: Pal, cx: &mut Context<Self>) -> AnyElement {
        let t = *self.tokens;
        let ring = if self.bad { p.danger } else { p.accent };
        v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .h(px(40.))
                    .px(px(10.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(t.radius_tile))
                    .bg(p.module)
                    .border_color(ring)
                    .border_2()
                    .text_size(px(t.text_body))
                    .child(div().flex_1().child(crate::text_menu::input(self.input()).appearance(false)))
                    .child(
                        div()
                            .id("ccp-wifi-eye")
                            .cursor_pointer()
                            .child(Icon::new(if self.reveal { L::EyeOff } else { L::Eye }).size(px(16.)).text_color(p.dim))
                            .on_click(cx.listener(|this, _, window, cx| this.toggle_reveal(window, cx))),
                    ),
            )
            .when(self.bad, |d| d.child(div().text_size(px(t.text_small)).text_color(p.danger).child(t!("Şifre 8-63 karakter olmalı"))))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(self.button("ccp-wifi-cancel", t!("İptal").into(), None, p).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))))
                    .child(self.button("ccp-wifi-join", t!("Katıl").into(), Some(p.accent), p).on_click(cx.listener(|this, _, window, cx| this.join(window, cx)))),
            )
            .into_any_element()
    }
}

impl Render for WifiPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(self.tokens, self.dark);
        let t = *self.tokens;
        let header = h_flex()
            .items_center()
            .justify_between()
            .child(h_flex().gap(px(8.)).items_center().text_size(px(t.text_big)).text_color(p.text).child(Icon::new(L::Wifi).size(px(20.))).child("Wi-Fi"))
            .child(
                div()
                    .id("ccp-wifi-refresh")
                    .cursor_pointer()
                    .p(px(6.))
                    .child(Icon::new(L::RefreshCw).size(px(16.)).text_color(p.dim))
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some((s, _)) = &this.live {
                            s.scan();
                        }
                    })),
            );
        let note = |text: SharedString| div().py(px(16.)).flex().justify_center().text_size(px(t.text_body)).text_color(p.dim).child(text).into_any_element();
        let mut body = v_flex().gap(px(t.gap)).w_full().child(header);
        if self.loaded && !(self.state.available && self.state.on) {
            body = body.child(note(t!("Wi-Fi kapalı").into()));
            return body;
        }
        if !self.loaded {
            return body.child(note(t!("Ağlar aranıyor").into()));
        }
        let all = self.state.networks.clone();
        let mut idx = 0;
        if let Some(cur) = all.iter().find(|a| a.connected) {
            body = body
                .child(div().text_size(px(t.text_small)).text_color(p.dim).child(t!("Bağlı")))
                .child(self.row(idx, cur, p, cx));
            idx += 1;
        }
        let others: Vec<&AccessPoint> = all.iter().filter(|a| !a.connected).collect();
        body = body.child(div().text_size(px(t.text_small)).text_color(p.dim).child(t!("Diğer ağlar")));
        if others.is_empty() {
            body = body.child(note(t!("Ağ bulunamadı").into()));
        }
        for ap in others {
            body = body.child(self.row(idx, ap, p, cx));
            idx += 1;
        }
        body
    }
}
