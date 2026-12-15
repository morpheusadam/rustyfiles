//! Calendar: this month as a grid with today highlighted. A click on the month's name switches between the Gregorian and the Jalali
//! month; the choice lives only while the panel is open.

use std::sync::{Arc, Mutex};

use chrono::{Datelike, Duration, NaiveDate};
use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};
use crate::topbar::jalali;

pub struct Calendar {
    jalali: Arc<Mutex<bool>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Calendar { jalali: Arc::new(Mutex::new(false)) })
}

/// One month laid out as a grid of seven columns.
#[derive(Debug, PartialEq, Eq)]
pub struct Grid {
    pub title: String,
    /// Empty cells before day 1.
    pub offset: usize,
    pub days: u32,
    pub today: u32,
    pub heads: [&'static str; 7],
}

/// The month of `today`: Gregorian weeks start on Monday, Jalali weeks on Saturday.
pub fn grid(jalali_month: bool, today: NaiveDate) -> Grid {
    if !jalali_month {
        let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        let mut days = 28;
        while first.checked_add_signed(Duration::days(days)).is_some_and(|d| d.month() == first.month()) {
            days += 1;
        }
        return Grid {
            title: today.format("%B %Y").to_string(),
            offset: first.weekday().num_days_from_monday() as usize,
            days: days as u32,
            today: today.day(),
            heads: ["M", "T", "W", "T", "F", "S", "S"],
        };
    }
    let (_, jm, jd) = jalali::from_gregorian(today.year(), today.month(), today.day());
    let first = today - Duration::days(i64::from(jd) - 1);
    let mut days = 28;
    while first.checked_add_signed(Duration::days(days)).is_some_and(|d| {
        let (_, m, _) = jalali::from_gregorian(d.year(), d.month(), d.day());
        m == jm
    }) {
        days += 1;
    }
    // "1 Azar 1405" -> "Azar 1405"
    let named = jalali::date_text(first, false);
    let title = named.split_once(' ').map(|(_, rest)| rest.to_string()).unwrap_or(named);
    Grid {
        title,
        offset: first.weekday().num_days_from_saturday() as usize,
        days: days as u32,
        today: jd,
        heads: ["Sh", "Y", "D", "S", "Ch", "P", "J"],
    }
}

impl CcWidget for Calendar {
    fn id(&self) -> &'static str {
        "calendar"
    }

    fn title(&self) -> &'static str {
        crate::t!("Takvim")
    }

    fn size(&self) -> Size {
        Size::Medium
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let on = self.jalali.lock().map(|g| *g).unwrap_or(false);
        let g = grid(on, chrono::Local::now().date_naive());
        let inner = (ctx.width - 2.0 * look.tk.pad - 2.0).max(70.0);
        let cell = (inner / 7.0).floor();
        let row_h = cell.min(((ctx.height - 2.0 * look.tk.pad - 44.0) / 7.0).max(12.0));
        let flag = Arc::clone(&self.jalali);

        let switch = look.button("cal-switch", g.title.clone(), false, 22.0).on_click(move |_, _, _| {
            if let Ok(mut v) = flag.lock() {
                *v = !*v;
            }
        });

        let mut col = look.module().gap(px(2.0)).child(div().flex().justify_between().items_center().child(switch));
        let mut heads = div().flex();
        for h in g.heads {
            heads = heads.child(div().w(px(cell)).flex().justify_center().child(look.small(h)));
        }
        col = col.child(heads);

        let mut day = 1u32;
        let mut offset = g.offset;
        while day <= g.days {
            let mut row = div().flex();
            for _ in 0..7 {
                let slot = if offset > 0 {
                    offset -= 1;
                    None
                } else if day <= g.days {
                    day += 1;
                    Some(day - 1)
                } else {
                    None
                };
                let mut c = div().w(px(cell)).h(px(row_h)).flex().items_center().justify_center().rounded(px(look.tk.radius_tile.min(row_h / 2.0)));
                if let Some(n) = slot {
                    c = c.text_size(px(look.tk.text_small)).child(n.to_string());
                    if n == g.today {
                        c = c.bg(look.accent_soft()).border_1().border_color(look.accent());
                        c = if look.tk.bold { c.font_weight(FontWeight::BOLD) } else { c };
                    }
                }
                row = row.child(c);
            }
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
    }

    fn on_close(&mut self) {
        if let Ok(mut v) = self.jalali.lock() {
            *v = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn december_2026_starts_on_tuesday() {
        let g = grid(false, NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert_eq!((g.title.as_str(), g.offset, g.days, g.today), ("December 2026", 1, 31, 15));
    }

    #[test]
    fn february_of_a_leap_year_has_29_days() {
        assert_eq!(grid(false, NaiveDate::from_ymd_opt(2028, 2, 10).unwrap()).days, 29);
        assert_eq!(grid(false, NaiveDate::from_ymd_opt(2027, 2, 10).unwrap()).days, 28);
    }

    #[test]
    fn azar_1405_is_the_jalali_month_of_15_december_2026() {
        let g = grid(true, NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert_eq!(g.title, "Azar 1405");
        assert_eq!((g.days, g.today), (30, 24));
        // 1 Azar 1405 = 22 Nov 2026, a Sunday: Saturday-first weeks put it one cell in
        assert_eq!(g.offset, 1);
    }
}
