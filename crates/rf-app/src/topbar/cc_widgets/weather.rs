//! Weather: the temperature and sky now, from Open-Meteo (no key). Fetched when the panel opens and kept 15 minutes; one short-lived
//! thread does the fetch, nothing runs while the panel is closed.

use std::sync::{Arc, Mutex};

use gpui_kit::component::Icon;
use gpui_kit::*;
use rf_win::weather::{self, Condition, Observation};

use super::cfg::Cfg;
use super::net::{self, Cached};
use super::style::Look;
use super::{CcWidget, Ctx, Size};

#[derive(Default)]
struct State {
    obs: Option<Cached<Observation>>,
    /// Today's high and low, whole degrees.
    hl: Option<(i32, i32)>,
    busy: bool,
    failed: bool,
}

pub struct Weather {
    state: Arc<Mutex<State>>,
    city: String,
}

/// The panel builds its widgets again at every opening, so the answer and its 15-minute age live here, not in the widget: a
/// re-open inside the window shows the cached value and asks the network for nothing.
fn shared() -> &'static Arc<Mutex<State>> {
    static S: std::sync::OnceLock<Arc<Mutex<State>>> = std::sync::OnceLock::new();
    S.get_or_init(|| Arc::new(Mutex::new(State::default())))
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Weather { state: Arc::clone(shared()), city: String::new() })
}

/// The temperature out of an Open-Meteo answer, e.g. "12°".
pub fn parse(json: &str) -> Option<Observation> {
    weather::parse_current(json).ok()
}

/// Today's high and low out of the `daily` part of an Open-Meteo answer.
pub fn parse_hl(json: &str) -> Option<(i32, i32)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let d = v.get("daily")?;
    let hi = d.get("temperature_2m_max")?.as_array()?.first()?.as_f64()?;
    let lo = d.get("temperature_2m_min")?.as_array()?.first()?.as_f64()?;
    Some((hi.round() as i32, lo.round() as i32))
}

fn picture(c: Condition, is_day: bool) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName as L;
    match c {
        Condition::Clear | Condition::MainlyClear => if is_day { L::Sun } else { L::Moon },
        Condition::PartlyCloudy => if is_day { L::CloudSun } else { L::CloudMoon },
        Condition::Overcast | Condition::Unknown => L::Cloud,
        Condition::Fog => L::CloudFog,
        Condition::Drizzle => L::CloudDrizzle,
        Condition::Rain | Condition::FreezingRain | Condition::RainShowers => L::CloudRain,
        Condition::Snow | Condition::SnowGrains | Condition::SnowShowers => L::CloudSnow,
        Condition::Thunderstorm | Condition::ThunderstormHail => L::CloudLightning,
    }
}

fn sky(c: Condition) -> &'static str {
    match c {
        Condition::Clear | Condition::MainlyClear => crate::t!("Güneşli"),
        Condition::PartlyCloudy | Condition::Overcast => crate::t!("Bulutlu"),
        Condition::Fog => crate::t!("Sisli"),
        Condition::Drizzle | Condition::Rain | Condition::FreezingRain | Condition::RainShowers => crate::t!("Yağmurlu"),
        Condition::Snow | Condition::SnowGrains | Condition::SnowShowers => crate::t!("Karlı"),
        Condition::Thunderstorm | Condition::ThunderstormHail => crate::t!("Fırtınalı"),
        Condition::Unknown => "",
    }
}

impl CcWidget for Weather {
    fn id(&self) -> &'static str {
        "weather"
    }

    fn title(&self) -> &'static str {
        crate::t!("Hava durumu")
    }

    fn size(&self) -> Size {
        Size::Small
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (obs, hl, busy, failed) = match self.state.lock() {
            Ok(s) => (s.obs.as_ref().map(|c| c.value), s.hl, s.busy, s.failed),
            Err(_) => (None, None, false, true),
        };
        let m = look.module().items_center().justify_center();
        match obs {
            Some(o) => {
                let cond = weather::condition(o.code);
                let mut line = sky(cond).to_string();
                if let Some((hi, lo)) = hl {
                    line = if line.is_empty() { format!("H {hi}\u{b0} L {lo}\u{b0}") } else { format!("{line} \u{b7} H {hi}\u{b0} L {lo}\u{b0}") };
                }
                use crate::topbar::cc_theme::v6 as v;
                let rgba_t = |c: (u32, u8)| -> Hsla { rgba((c.0 << 8) | u32::from(c.1)).into() };
                let white: Hsla = rgba(0xFFFF_FFFF).into();
                let soft: Hsla = rgba(0xFFFF_FFD9).into();
                let grad = linear_gradient(135., linear_color_stop(rgba_t(v::WX_FROM), 0.), linear_color_stop(rgba_t(v::WX_TO), 1.));
                look.module()
                    .relative()
                    .bg(rgba_t(v::WX_FILL))
                    .text_color(white)
                    .p(px(v::CARD_PAD))
                    .justify_center()
                    .items_start()
                    .child(div().absolute().top_0().left_0().size_full().bg(grad))
                    .child(div().h(px(v::WX_TEMP + 4.0)).flex().items_center().text_size(px(v::WX_TEMP)).font_weight(FontWeight::MEDIUM).child(o.text()))
                    .child(div().h(px(14.)).flex().items_center().whitespace_nowrap().text_size(px(v::WX_SMALL)).text_color(soft).child(line))
                    .child(div().h(px(14.)).flex().items_center().text_size(px(v::WX_SMALL)).font_weight(FontWeight::SEMIBOLD).child(self.city.clone()))
                    .child(div().absolute().top(px(v::CARD_PAD)).right(px(v::CARD_PAD)).child(Icon::new(picture(cond, o.is_day)).size(px(v::WX_ICON)).text_color(white)))
                    .into_any_element()
            }
            None => {
                let msg = if busy {
                    crate::t!("Yükleniyor…")
                } else if failed {
                    crate::t!("Alınamadı")
                } else {
                    ""
                };
                m.child(look.small(self.city.clone())).child(look.small(msg)).into_any_element()
            }
        }
    }

    fn on_open(&mut self) {
        let cfg = Cfg::load();
        self.city = cfg.city.clone();
        {
            let Ok(mut s) = self.state.lock() else { return };
            if s.busy || net::fresh(&s.obs) {
                return;
            }
            s.busy = true;
            s.failed = false;
        }
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let url = format!("{}&daily=temperature_2m_max,temperature_2m_min&forecast_days=1", weather::forecast_url(cfg.lat, cfg.lon));
            let body = net::get(&url).ok();
            let got = body.as_deref().and_then(parse);
            let hl = body.as_deref().and_then(parse_hl);
            if let Ok(mut s) = state.lock() {
                s.busy = false;
                match got {
                    Some(value) => {
                        s.obs = Some(Cached { at: std::time::Instant::now(), value });
                        s.hl = hl;
                    }
                    None => s.failed = true,
                }
            }
        });
    }

    fn on_close(&mut self) {
        // the 15-minute cache is a few bytes; keep it so a quick re-open shows the value at once
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{"latitude":35.69,"longitude":51.39,"current":{"time":"2026-12-15T14:00","interval":900,"temperature_2m":8.4,"weather_code":3,"is_day":1}}"#;

    #[test]
    fn reads_the_current_weather() {
        let o = parse(FIXTURE).unwrap();
        assert_eq!(o.code, 3);
        assert!(o.is_day);
        assert!((o.temp_c - 8.4).abs() < 0.01);
        assert_eq!(weather::condition(o.code), Condition::Overcast);
    }

    #[test]
    fn reads_the_days_high_and_low() {
        let j = r#"{"daily":{"time":["2026-12-15"],"temperature_2m_max":[8.6],"temperature_2m_min":[2.6]}}"#;
        assert_eq!(parse_hl(j), Some((9, 3)));
        assert_eq!(parse_hl("{}"), None);
    }

    #[test]
    fn a_broken_answer_gives_nothing() {
        assert!(parse("{}").is_none());
        assert!(parse("not json").is_none());
    }
}
