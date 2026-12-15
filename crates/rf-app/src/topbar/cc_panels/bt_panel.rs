//! The Bluetooth detail: the paired devices (connected first, with the battery of those that report one). A click on a sound device
//! connects or lets go of its sound; any other device opens Windows' Bluetooth page.

use futures::StreamExt;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::ccsys::bluetooth::{self, BtDevice, BtState, Session};

use super::common::pal;
use crate::t;
use crate::topbar::cc_theme::Tokens;

const ROW_H: f32 = 44.0;

pub struct BtPanel {
    tokens: &'static Tokens,
    dark: bool,
    state: BtState,
    loaded: bool,
    live: Option<(Session, Task<()>)>,
}

impl BtPanel {
    pub fn new(tokens: &'static Tokens, _cx: &mut Context<Self>) -> Self {
        BtPanel { tokens, dark: true, state: BtState::default(), loaded: false, live: None }
    }

    pub fn set_tokens(&mut self, tokens: &'static Tokens, cx: &mut Context<Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        cx.notify();
    }

    /// Starts following the paired devices.
    pub fn on_open(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<BtState>();
        let session = bluetooth::open(move |s| {
            let _ = tx.unbounded_send(s);
        });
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

    /// Stops following (the thread ends).
    pub fn on_close(&mut self, cx: &mut Context<Self>) {
        self.live = None;
        self.loaded = false;
        cx.notify();
    }

    fn pick(&mut self, d: &BtDevice) {
        if d.can_toggle {
            bluetooth::set_connected(d, !d.connected);
        } else {
            bluetooth::open_settings();
        }
    }
}

impl Render for BtPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(self.tokens, self.dark);
        let t = *self.tokens;
        let header = h_flex().items_center().gap(px(8.)).text_size(px(t.text_big)).text_color(p.text).child(Icon::new(L::Bluetooth).size(px(20.))).child("Bluetooth");
        let note = |text: SharedString| div().py(px(16.)).flex().justify_center().text_size(px(t.text_body)).text_color(p.dim).child(text).into_any_element();
        let mut body = v_flex().gap(px(t.gap)).w_full().child(header);
        if !self.loaded {
            return body;
        }
        if !(self.state.available && self.state.on) {
            return body.child(note(t!("Bluetooth kapalı").into()));
        }
        if self.state.devices.is_empty() {
            return body.child(note(t!("Eşleşmiş cihaz yok").into()));
        }
        for (i, d) in self.state.devices.clone().into_iter().enumerate() {
            let icon = if d.connected { L::BluetoothConnected } else { L::Bluetooth };
            let picked = d.clone();
            let row = h_flex()
                .id(("ccp-bt-row", i))
                .h(px(ROW_H))
                .px(px(t.pad))
                .gap(px(8.))
                .items_center()
                .cursor_pointer()
                .rounded(px(t.radius_tile))
                .bg(p.module)
                .text_size(px(t.text_body))
                .text_color(p.text)
                .child(Icon::new(icon).size(px(18.)).text_color(if d.connected { p.accent } else { p.dim }))
                .child(div().flex_1().overflow_hidden().child(d.name.clone()))
                .when_some(d.battery, |r, b| r.child(div().text_size(px(t.text_small)).text_color(p.dim).child(format!("{b} %"))))
                .when(d.connected, |r| r.child(div().text_size(px(t.text_small)).text_color(p.accent).child(t!("Bağlı"))))
                .on_click(cx.listener(move |this, _, _, _| this.pick(&picked)));
            body = body.child(row);
        }
        body
    }
}
