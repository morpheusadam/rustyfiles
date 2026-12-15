//! Clock: the time in big numerals, the Gregorian date and the Jalali date. Reads the time when drawn; owns nothing.

use chrono::{Datelike, NaiveDateTime};
use gpui_kit::*;

use super::style::{refresh_theme, Look};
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
        Size::Wide
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (time, greg, jal) = lines(chrono::Local::now().naive_local());
        look.module()
            .items_center()
            .justify_center()
            .child(look.big(time))
            .child(div().flex().gap(px(look.tk.gap)).child(look.small(greg)).child(look.small(jal)))
            .into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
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
