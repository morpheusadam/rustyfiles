//! The Jalali (Persian) date, worked out here, with the weekday and month names in Latin letters.

const MONTHS: [&str; 12] = ["Farvardin", "Ordibehesht", "Khordad", "Tir", "Mordad", "Shahrivar", "Mehr", "Aban", "Azar", "Dey", "Bahman", "Esfand"];

/// Gregorian date to Jalali (year, month 1..=12, day).
pub fn from_gregorian(gy: i32, gm: u32, gd: u32) -> (i32, u32, u32) {
    const CUM: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let gm = gm.clamp(1, 12);
    let gy2 = if gm > 2 { gy + 1 } else { gy };
    let mut days = 355_666 + 365 * gy + (gy2 + 3) / 4 - (gy2 + 99) / 100 + (gy2 + 399) / 400 + gd as i32 + CUM[(gm - 1) as usize];
    let mut jy = -1595 + 33 * (days / 12_053);
    days %= 12_053;
    jy += 4 * (days / 1461);
    days %= 1461;
    if days > 365 {
        jy += (days - 1) / 365;
        days = (days - 1) % 365;
    }
    if days < 186 { (jy, 1 + (days / 31) as u32, 1 + (days % 31) as u32) } else { (jy, 7 + ((days - 186) / 30) as u32, 1 + ((days - 186) % 30) as u32) }
}

/// "Doshanbe 24 Azar 1405".
#[cfg(test)]
pub fn text(date: chrono::NaiveDate) -> String {
    date_text(date, true)
}

/// "Doshanbe 24 Azar 1405", or "24 Azar 1405" without the weekday.
pub fn date_text(date: chrono::NaiveDate, weekday: bool) -> String {
    use chrono::{Datelike, Weekday};
    let day = match date.weekday() {
        Weekday::Sat => "Shanbe",
        Weekday::Sun => "Yekshanbe",
        Weekday::Mon => "Doshanbe",
        Weekday::Tue => "Seshanbe",
        Weekday::Wed => "Chaharshanbe",
        Weekday::Thu => "Panjshanbe",
        Weekday::Fri => "Jomeh",
    };
    let (y, m, d) = from_gregorian(date.year(), date.month(), date.day());
    let date = format!("{d} {} {y}", MONTHS[(m - 1) as usize]);
    if weekday { format!("{day} {date}") } else { date }
}

const MONTHS_FA: [&str; 12] = ["فروردین", "اردیبهشت", "خرداد", "تیر", "مرداد", "شهریور", "مهر", "آبان", "آذر", "دی", "بهمن", "اسفند"];

/// "سه‌شنبه ۲۴ آذر ۱۴۰۵": the same date in Persian letters and Persian digits (the bar draws it in Vazirmatn, right to left).
pub fn date_fa(date: chrono::NaiveDate, weekday: bool) -> String {
    use chrono::{Datelike, Weekday};
    let day = match date.weekday() {
        Weekday::Sat => "شنبه",
        Weekday::Sun => "یکشنبه",
        Weekday::Mon => "دوشنبه",
        Weekday::Tue => "سه\u{200C}شنبه",
        Weekday::Wed => "چهارشنبه",
        Weekday::Thu => "پنج\u{200C}شنبه",
        Weekday::Fri => "جمعه",
    };
    let (y, m, d) = from_gregorian(date.year(), date.month(), date.day());
    let digits = |n: i32| n.to_string().chars().map(|c| char::from_u32('۰' as u32 + c.to_digit(10).unwrap_or(0)).unwrap_or(c)).collect::<String>();
    let text = format!("{} {} {}", digits(d as i32), MONTHS_FA[(m - 1) as usize], digits(y));
    if weekday { format!("{day} {text}") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(from_gregorian(2026, 12, 15), (1405, 9, 24));
        assert_eq!(from_gregorian(2026, 3, 21), (1405, 1, 1));
        assert_eq!(from_gregorian(2027, 3, 21), (1406, 1, 1));
        assert_eq!(text(chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()), "Seshanbe 24 Azar 1405");
        assert_eq!(date_fa(chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(), true), "سه\u{200C}شنبه ۲۴ آذر ۱۴۰۵");
    }
}
