//! Clock: the time in big numerals, the Gregorian date and the Jalali date. Reads the time when drawn; owns nothing.

use chrono::{Datelike, NaiveDateTime, Timelike};
use gpui_kit::*;

use super::style::Look;
use super::{CcWidget, Ctx, Size};
use crate::topbar::jalali;

#[derive(Default)]
pub struct Clock;

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Clock)
}

/// "14:05", "Tue 15 Dec 2026" and "24 Azar 1405" for a moment.
pub fn lines(now: NaiveDateTime) -> (String, String, String) {
    let date = now.date();
    (now.format("%H:%M").to_string(), now.format("%a %d %b %Y").to_string(), jalali::date_text(date, false))
}

impl CcWidget for Clock {
    fn id(&self) -> &'static str {
        "clock"
    }

    fn title(&self) -> &'static str {
        crate::t!("Saat")
    }

    fn size(&self) -> Size {
        Size::Small
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let now = chrono::Local::now().naive_local();
        let (time, _, _) = lines(now);
        let date = now.format("%a %d %b").to_string();
        let (hour, minute) = (now.hour() % 12, now.minute());
        let face = look.track();
        let hand = look.text();
        let orange: Hsla = rgba(0xFF9F_0AFF).into();
        let dial = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let r = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / 2.0 - 1.0;
                let c = (f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0, f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.0);
                let mut ring = Vec::new();
                for k in 0..=48 {
                    let a = std::f32::consts::TAU * k as f32 / 48.0;
                    ring.push(point(px(c.0 + a.cos() * r), px(c.1 + a.sin() * r)));
                }
                let mut b = PathBuilder::stroke(px(1.5));
                b.add_polygon(&ring, true);
                if let Ok(path) = b.build() {
                    window.paint_path(path, face);
                }
                // angle 0 is twelve o'clock, clockwise
                let mut line = |turn: f32, len: f32, width: f32, colour: Hsla| {
                    let a = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let pts = [point(px(c.0), px(c.1)), point(px(c.0 + a.cos() * len), px(c.1 + a.sin() * len))];
                    let mut b = PathBuilder::stroke(px(width));
                    b.add_polygon(&pts, false);
                    if let Ok(path) = b.build() {
                        window.paint_path(path, colour);
                    }
                };
                line((hour as f32 + minute as f32 / 60.0) / 12.0, r * 0.5, 2.2, hand);
                line(minute as f32 / 60.0, r * 0.78, 1.8, orange);
            },
        )
        .size_full();
        use crate::topbar::cc_theme::v6 as v;
        let side = v::CLOCK_FACE.min(ctx.height - 2.0 * v::CARD_PAD);
        let dot: Hsla = rgba((v::ORANGE << 8) | 0xFF).into();
        let dot_d = 6.0;
        look.module()
            .p(px(v::CARD_PAD))
            .flex_row()
            .items_center()
            .gap(px(12.))
            .child(div().relative().w(px(side)).h(px(side)).flex_none().child(dial).child(div().absolute().top(px((side - dot_d) / 2.0)).left(px((side - dot_d) / 2.0)).size(px(dot_d)).rounded_full().bg(dot)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(div().h(px(v::CLOCK_TIME + 4.0)).flex().items_center().text_size(px(v::CLOCK_TIME)).font_weight(FontWeight::BOLD).child(time))
                    .child(div().h(px(16.)).flex().items_center().child(look.small(date).text_size(px(v::CLOCK_DATE)))),
            )
            .into_any_element()
    }

    fn on_open(&mut self) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn formats_the_time_and_both_dates() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap().and_hms_opt(14, 5, 9).unwrap();
        let (t, g, j) = lines(now);
        assert_eq!(t, "14:05");
        assert_eq!(g, "Tue 15 Dec 2026");
        assert_eq!(j, "24 Azar 1405");
        assert_eq!(now.date().year(), 2026);
    }

    #[test]
    fn midnight_is_zero_padded() {
        let now = NaiveDate::from_ymd_opt(2027, 3, 21).unwrap().and_hms_opt(0, 0, 0).unwrap();
        assert_eq!(lines(now).0, "00:00");
    }
}
