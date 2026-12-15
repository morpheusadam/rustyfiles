//! The widgets' own small settings, `cc_widgets.json` next to the app's settings (`%APPDATA%\rustyfiles`): the weather place and the
//! feed addresses. Read only in a widget's `on_open`; a missing or broken file gives the defaults. Every key is optional:
//!
//! ```json
//! { "weather_lat": 35.6892, "weather_lon": 51.3890, "weather_city": "Tehran", "feeds": ["https://..."] }
//! ```

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub lat: f64,
    pub lon: f64,
    pub city: String,
    pub feeds: Vec<String>,
}

impl Default for Cfg {
    fn default() -> Cfg {
        Cfg {
            lat: 35.6892,
            lon: 51.3890,
            city: "Tehran".into(),
            feeds: vec!["https://feeds.bbci.co.uk/news/world/rss.xml".into(), "https://www.theverge.com/rss/index.xml".into()],
        }
    }
}

impl Cfg {
    pub fn parse(json: &str) -> Cfg {
        let mut c = Cfg::default();
        let Ok(v) = serde_json::from_str::<Value>(json) else { return c };
        let lat = v.get("weather_lat").and_then(Value::as_f64).filter(|x| x.abs() <= 90.0);
        let lon = v.get("weather_lon").and_then(Value::as_f64).filter(|x| x.abs() <= 180.0);
        if let (Some(lat), Some(lon)) = (lat, lon) {
            c.lat = lat;
            c.lon = lon;
            c.city = String::new();
        }
        if let Some(city) = v.get("weather_city").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            c.city = city.trim().chars().take(40).collect();
        }
        if let Some(list) = v.get("feeds").and_then(Value::as_array) {
            let feeds: Vec<String> = list.iter().filter_map(Value::as_str).filter(|u| u.starts_with("https://")).take(4).map(str::to_string).collect();
            if !feeds.is_empty() {
                c.feeds = feeds;
            }
        }
        c
    }

    pub fn load() -> Cfg {
        let path = crate::settings::app_dir().map(|d| d.join("cc_widgets.json"));
        match path.and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(s) if s.len() < 64 * 1024 => Cfg::parse(&s),
            _ => Cfg::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_tehran_and_two_feeds() {
        let c = Cfg::parse("");
        assert_eq!(c.city, "Tehran");
        assert_eq!(c.feeds.len(), 2);
    }

    #[test]
    fn a_place_and_feeds_from_the_file() {
        let c = Cfg::parse(r#"{"weather_lat":51.5,"weather_lon":-0.12,"weather_city":"London","feeds":["https://a.example/rss","http://no.example/rss"]}"#);
        assert_eq!((c.lat, c.lon, c.city.as_str()), (51.5, -0.12, "London"));
        assert_eq!(c.feeds, vec!["https://a.example/rss".to_string()]);
    }

    #[test]
    fn an_out_of_range_place_is_ignored() {
        assert_eq!(Cfg::parse(r#"{"weather_lat":120,"weather_lon":0}"#).city, "Tehran");
    }
}
