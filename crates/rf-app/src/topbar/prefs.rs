//! What the settings say about the bar: which reading sits on which side and in which place, the clock's style, the size, and the
//! launcher buttons. `build` turns the settings (and `topbar.json`, which is only the old way to set the buttons) into one value the
//! view draws; the bar builds it again whenever the settings change.

use super::config::{self, Button, Config};
use super::template::Template;
use crate::settings::Settings;
use crate::t;

/// Everything the bar can show. The settings keep one number for each: `0` off, else side * 10 + place
/// (side 1 left, 2 middle, 3 right; place 1..=9 on that side; readings with the same place keep the order of `ALL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    Launchers,
    Clock,
    Cpu,
    Ram,
    Net,
    Lang,
    Battery,
    Notify,
    Quick,
    Lock,
    Power,
    TaskView,
    Desktops,
    Media,
    Volume,
    Wifi,
    Bluetooth,
    /// The program in front.
    FocusApp,
    /// The user button with its small power menu.
    User,
}

impl Widget {
    pub const ALL: [Widget; 19] = [
        Widget::Launchers,
        Widget::Clock,
        Widget::Cpu,
        Widget::Ram,
        Widget::Net,
        Widget::Lang,
        Widget::Battery,
        Widget::Notify,
        Widget::Quick,
        Widget::Lock,
        Widget::Power,
        Widget::TaskView,
        Widget::Desktops,
        Widget::Media,
        Widget::Volume,
        Widget::Wifi,
        Widget::Bluetooth,
        Widget::FocusApp,
        Widget::User,
    ];

    /// Writes this reading's place into the settings (the edit mode of the bar saves with it).
    pub fn set_slot(self, s: &mut Settings, v: u8) {
        match self {
            Widget::Launchers => s.topbar_w_launchers = v,
            Widget::Clock => s.topbar_w_clock = v,
            Widget::Cpu => s.topbar_w_cpu = v,
            Widget::Ram => s.topbar_w_ram = v,
            Widget::Net => s.topbar_w_net = v,
            Widget::Lang => s.topbar_w_lang = v,
            Widget::Battery => s.topbar_w_battery = v,
            Widget::Notify => s.topbar_w_notify = v,
            Widget::Quick => s.topbar_w_quick = v,
            Widget::Lock => s.topbar_w_lock = v,
            Widget::Power => s.topbar_w_power = v,
            Widget::TaskView => s.topbar_w_taskview = v,
            Widget::Desktops => s.topbar_w_desktops = v,
            Widget::Media => s.topbar_w_media = v,
            Widget::Volume => s.topbar_w_volume = v,
            Widget::Wifi => s.topbar_w_wifi = v,
            Widget::Bluetooth => s.topbar_w_bluetooth = v,
            Widget::FocusApp => s.topbar_w_app = v,
            Widget::User => s.topbar_w_user = v,
        }
    }

    fn slot(self, s: &Settings) -> u8 {
        match self {
            Widget::Launchers => s.topbar_w_launchers,
            Widget::Clock => s.topbar_w_clock,
            Widget::Cpu => s.topbar_w_cpu,
            Widget::Ram => s.topbar_w_ram,
            Widget::Net => s.topbar_w_net,
            Widget::Lang => s.topbar_w_lang,
            Widget::Battery => s.topbar_w_battery,
            Widget::Notify => s.topbar_w_notify,
            Widget::Quick => s.topbar_w_quick,
            Widget::Lock => s.topbar_w_lock,
            Widget::Power => s.topbar_w_power,
            Widget::TaskView => s.topbar_w_taskview,
            Widget::Desktops => s.topbar_w_desktops,
            Widget::Media => s.topbar_w_media,
            Widget::Volume => s.topbar_w_volume,
            Widget::Wifi => s.topbar_w_wifi,
            Widget::Bluetooth => s.topbar_w_bluetooth,
            Widget::FocusApp => s.topbar_w_app,
            Widget::User => s.topbar_w_user,
        }
    }
}

/// The readings of each side, in the order they are drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub left: Vec<Widget>,
    pub middle: Vec<Widget>,
    pub right: Vec<Widget>,
}

impl Plan {
    /// Whether a reading is on the bar at all.
    pub fn has(&self, w: Widget) -> bool {
        self.left.contains(&w) || self.middle.contains(&w) || self.right.contains(&w)
    }
}

pub fn plan(s: &Settings) -> Plan {
    let mut shown: Vec<(u8, usize, Widget)> = Widget::ALL
        .iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let slot = w.slot(s);
            (1..=3).contains(&(slot / 10)).then_some((slot, i, *w))
        })
        .collect();
    shown.sort_by_key(|(slot, i, _)| (*slot, *i));
    let side = |n: u8| shown.iter().filter(|(slot, _, _)| slot / 10 == n).map(|(_, _, w)| *w).collect();
    Plan { left: side(1), middle: side(2), right: side(3) }
}

/// How the clock and the dates are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub h24: bool,
    pub gregorian: bool,
    pub jalali: bool,
    pub weekday: bool,
}

impl Clock {
    /// The time and the dates (joined by a bar; empty when both dates are off) for now.
    pub fn lines(&self) -> (String, String) {
        let now = chrono::Local::now();
        let time = now.format(if self.h24 { "%H:%M" } else { "%I:%M %p" }).to_string();
        let day = now.date_naive();
        let mut dates = Vec::new();
        if self.gregorian {
            dates.push(now.format(if self.weekday { "%a %d %b %Y" } else { "%d %b %Y" }).to_string());
        }
        if self.jalali {
            dates.push(super::jalali::date_text(day, self.weekday));
        }
        (time, dates.join(" | "))
    }
}

/// What the view draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub plan: Plan,
    pub template: Template,
    /// The bar's height and its text size, in logical pixels.
    pub height: f32,
    pub font: f32,
    pub clock: Clock,
    pub buttons: Vec<Button>,
    /// Premium glass is on (`Settings::topbar_premium_glass`): the template is already its premium form.
    pub premium: bool,
}

impl Prefs {
    /// The height of the window the bar sits in (the bar and its margins).
    pub fn band(&self) -> f32 {
        self.template.band(self.height)
    }
}

impl Default for Prefs {
    fn default() -> Self {
        build(&Settings::default(), &Config::default())
    }
}

/// The settings win; `topbar.json` fills in the buttons while the settings have none, and its `persian_date` still turns the Jalali date on.
pub fn build(s: &Settings, file: &Config) -> Prefs {
    let own = config::parse_launchers(&s.topbar_launchers);
    let template = Template::of(s.topbar_template);
    let template = if s.topbar_premium_glass { template.premium() } else { template };
    Prefs {
        premium: s.topbar_premium_glass,
        plan: plan(s),
        template,
        // 0: the template's own
        height: if s.topbar_height == 0 { template.height } else { f32::from(s.topbar_height.clamp(24, 48)) },
        font: if s.topbar_font == 0 { template.font } else { f32::from(s.topbar_font.clamp(10, 18)) },
        clock: Clock { h24: s.topbar_clock24, gregorian: s.topbar_date_gregorian, jalali: s.topbar_date_jalali || file.persian_date, weekday: s.topbar_date_weekday },
        buttons: if own.is_empty() { file.left.clone() } else { own },
    }
}

/// The places a reading can have (the dropdown of each row).
pub fn slot_choices() -> Vec<(u8, String)> {
    let mut v = vec![(0, t!("Kapalı").to_string())];
    for (side, name) in [(1u8, t!("Çubuğun solu")), (2, t!("Çubuğun ortası")), (3, t!("Çubuğun sağı"))] {
        for place in 1..=6u8 {
            v.push((side * 10 + place, format!("{name} {place}")));
        }
    }
    v
}

pub fn height_choices() -> Vec<(u8, String)> {
    let mut v = vec![(0, t!("Şablonun").to_string())];
    v.extend([28u8, 30, 32, 36, 38, 40, 44, 48].iter().map(|h| (*h, format!("{h}"))));
    v
}

pub fn font_choices() -> Vec<(u8, String)> {
    let mut v = vec![(0, t!("Şablonun").to_string())];
    v.extend((11u8..=16).map(|f| (f, format!("{f}"))));
    v
}

/// The ready-made looks (the dropdown at the top of the Top bar page).
pub fn template_choices() -> Vec<(u8, String)> {
    Template::ALL.iter().enumerate().map(|(i, tpl)| (i as u8, crate::i18n::t(tpl.name).to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_first_bar() {
        let p = plan(&Settings::default());
        assert_eq!(p.left, [Widget::Desktops, Widget::Launchers]);
        assert_eq!(p.middle, [Widget::Clock]);
        assert_eq!(p.right, [Widget::Cpu, Widget::Ram, Widget::Net, Widget::Wifi, Widget::Lang, Widget::Battery, Widget::Notify, Widget::Quick]);
    }

    #[test]
    fn a_place_orders_a_side_and_zero_hides() {
        let s = Settings { topbar_w_cpu: 0, topbar_w_ram: 31, topbar_w_net: 13, ..Settings::default() };
        let p = plan(&s);
        assert_eq!(p.left, [Widget::Desktops, Widget::Launchers, Widget::Net]);
        assert!(!p.right.contains(&Widget::Cpu));
        assert_eq!(p.right[0], Widget::Ram);
    }

    #[test]
    fn the_file_fills_in_only_what_the_settings_leave_empty() {
        let file = config::parse(r#"{"persian_date":true,"left":[{"label":"A","cmd":"a.exe"}]}"#);
        let p = build(&Settings::default(), &file);
        assert_eq!(p.buttons.len(), 1);
        assert!(p.clock.jalali);
        let s = Settings { topbar_launchers: "B||b.exe".into(), ..Settings::default() };
        assert_eq!(build(&s, &file).buttons[0].label, "B");
    }
}
