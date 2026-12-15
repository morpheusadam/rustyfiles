//! The top bar's system widgets: Wi-Fi / network, Bluetooth, the program in front and the user menu. What they show comes from
//! `rf_win::topbar_sys` (read on worker threads; the bar only copies it each second, see `mod.rs`); the Windows calls are there.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::topbar_sys::{self, Net};

use super::config;
use super::prefs::Widget;
use super::view::TopBar;
use crate::dock::look;
use crate::t;

impl TopBar {
    /// An icon button with a tooltip; `dim` draws it in the secondary colour (a radio that is off, no network).
    fn dim_button(&self, id: &'static str, glyph: &'static str, tip: String, dim: bool, on_click: fn()) -> AnyElement {
        let dark = rf_win::accent::system_is_dark();
        let hit = self.hit();
        let colour = look::text_secondary(dark).hsla();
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
            .when(dim, move |d| d.text_color(colour))
            .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
            .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .on_click(move |_, _, _| on_click())
            .child(glyph)
            .into_any_element()
    }

    /// One of the four system widgets; `None` when it has nothing to show (no Bluetooth radio, no program in front).
    pub(super) fn sys_widget(&self, w: Widget) -> Option<AnyElement> {
        let s = &self.sys;
        Some(match w {
            Widget::Wifi => {
                // Segoe Fluent's Wi-Fi bars E871..E874 by signal, E839 the cable
                let (glyph, tip, dim) = match s.net {
                    Net::Ethernet => ("\u{E839}", "Ethernet".to_string(), false),
                    Net::Wifi => {
                        let glyph = match s.signal {
                            0..=24 => "\u{E871}",
                            25..=49 => "\u{E872}",
                            50..=74 => "\u{E873}",
                            _ => "\u{E874}",
                        };
                        (glyph, format!("{}\n{}: {}%", s.ssid, t!("Sinyal"), s.signal), false)
                    }
                    Net::None => ("\u{E871}", t!("Ağ yok").to_string(), true),
                };
                self.dim_button("topbar-wifi", glyph, tip, dim, || {
                    config::launch("explorer.exe", &["ms-availablenetworks:".to_string()]);
                })
            }
            Widget::Bluetooth => {
                let on = s.bt?;
                let tip = if !on {
                    t!("Bluetooth kapalı").to_string()
                } else if s.bt_devices.is_empty() {
                    t!("Bluetooth açık").to_string()
                } else {
                    format!("Bluetooth\n{}", s.bt_devices.join("\n"))
                };
                self.dim_button("topbar-bluetooth", "\u{E702}", tip, !on, || {
                    config::launch("explorer.exe", &["ms-settings:bluetooth".to_string()]);
                })
            }
            Widget::FocusApp => {
                if s.app.is_empty() {
                    return None;
                }
                div().id("topbar-app").h(px(self.hit())).flex().items_center().px(px(6.)).child(s.app.clone()).into_any_element()
            }
            Widget::User => self.dim_button("topbar-user", "\u{E77B}", t!("Kullanıcı menüsü").to_string(), false, || {
                topbar_sys::show_user_menu(topbar_sys::MenuLabels {
                    lock: t!("Kilitle").to_string(),
                    sign_out: t!("Oturumu kapat").to_string(),
                    sleep: t!("Uyku").to_string(),
                    restart: t!("Yeniden başlat").to_string(),
                    shutdown: t!("Bilgisayarı kapat").to_string(),
                    confirm: t!("onaylamak için tekrar tıklayın").to_string(),
                });
            }),
            _ => return None,
        })
    }
}
