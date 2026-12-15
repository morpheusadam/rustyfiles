//! Two readings with their own behaviour, kept out of `view.rs`: the now-playing media (title, artist and the three transport
//! buttons) and the volume (a click mutes, the wheel changes it, a right click opens Windows' sound settings). Their Windows side is
//! `rf_win::topbar_media` and `rf_win::topbar_audio`.

use gpui_kit::*;

use super::view::TopBar;
use crate::dock::look;
use crate::t;

/// The longest "Title – Artist" the bar writes, in characters.
const MEDIA_CHARS: usize = 28;

impl TopBar {
    /// A music note, the shortened "Title – Artist" (the whole line in its tooltip) and previous / play-pause / next. None: nothing is playing.
    pub(super) fn media_widget(&self) -> Option<AnyElement> {
        let m = self.media.clone()?;
        let full = m.full();
        let (glyph, tip) = if m.playing { ("\u{E769}", t!("Duraklat")) } else { ("\u{E768}", t!("Oynat")) };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(div().mr(px(4.)).font_family(crate::icons::windows_theme_font_family()).text_size(px(self.cfg.font + 3.0)).child("\u{E8D6}"))
                .child(
                    div()
                        .id("topbar-media-title")
                        .mr(px(4.))
                        .whitespace_nowrap()
                        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(w, cx))
                        .child(m.label(MEDIA_CHARS)),
                )
                .child(self.system_button("topbar-media-prev", "\u{E892}", t!("Önceki").to_string(), None, rf_win::topbar_media::previous))
                .child(self.system_button("topbar-media-toggle", glyph, tip.to_string(), None, rf_win::topbar_media::toggle))
                .child(self.system_button("topbar-media-next", "\u{E893}", t!("Sonraki").to_string(), None, rf_win::topbar_media::next))
                .into_any_element(),
        )
    }

    /// A speaker that follows the level and the mute, and the percent. The tooltip is the device's name. What it draws is the reader's
    /// latest picture, which the clicks change at once, so it answers before Windows does.
    pub(super) fn volume_widget(&self) -> Option<AnyElement> {
        let v = rf_win::topbar_audio::cached()?;
        let dark = rf_win::accent::system_is_dark();
        let tip = if v.device.is_empty() { t!("Ses").to_string() } else { v.device.clone() };
        Some(
            div()
                .id("topbar-volume")
                .w(px(64. * self.cfg.font / 12.0))
                .h(px(self.hit()))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                .on_click(|_, window, _| {
                    rf_win::topbar_audio::toggle_mute();
                    window.refresh();
                })
                .on_mouse_down(MouseButton::Right, |_, _, _| super::config::launch("explorer.exe", &["ms-settings:sound".to_string()]))
                .on_scroll(|ev: &ScrollEvent, window, cx| {
                    let lines = match ev.delta {
                        ScrollDelta::Lines(p) => if p.y != 0.0 { p.y } else { p.x },
                        ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
                    };
                    cx.stop_propagation();
                    let notches = rf_win::topbar_audio::notches(lines);
                    if notches != 0 {
                        rf_win::topbar_audio::step(notches);
                        window.refresh();
                    }
                })
                .child(div().font_family(crate::icons::windows_theme_font_family()).text_size(px(self.cfg.font + 3.0)).child(v.glyph()))
                .child(format!("{}%", v.percent))
                .into_any_element(),
        )
    }
}
