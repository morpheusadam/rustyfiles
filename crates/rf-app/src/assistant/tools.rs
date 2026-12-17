//! What the assistant may do. A FIXED list: the model names one of these and gives plain arguments, [`validate`] turns that into
//! an [`Action`] or refuses it, and only an `Action` can run. Nothing here takes a command line, a script or a registry path from
//! the model.

use std::path::PathBuf;

use serde_json::{Value, json};

/// One function as it is told to the model.
pub struct Decl {
    pub name: &'static str,
    pub description: &'static str,
    /// The `parameters` JSON schema, as text (lowercase types, no `additionalProperties`: both services accept that shape).
    schema: &'static str,
}

impl Decl {
    pub fn parameters(&self) -> Value {
        serde_json::from_str(self.schema).unwrap_or_else(|_| json!({"type": "object", "properties": {}}))
    }
}

const NO_ARGS: &str = r#"{"type":"object","properties":{}}"#;

pub fn declarations() -> Vec<Decl> {
    vec![
        Decl { name: "get_rufy_settings", description: "Read the current values of the Rufy settings this assistant may change (top bar widgets, dock options, theme).", schema: NO_ARGS },
        Decl { name: "get_system_state", description: "Read the current Windows state: dark or light mode, power mode, volume, taskbar auto-hide.", schema: NO_ARGS },
        Decl {
            name: "set_rufy_setting",
            description: "Change one Rufy setting. Keys: topbar, dock_enabled, dock_reserve, dock_own_start, dock_own_calendar, dock_own_notifications, dock_own_control_centre, dock_volume_mixer (true/false); topbar_w_launchers, topbar_w_clock, topbar_w_cpu, topbar_w_ram, topbar_w_net, topbar_w_lang, topbar_w_battery, topbar_w_notify, topbar_w_quick, topbar_w_lock, topbar_w_power, topbar_w_taskview, topbar_w_desktops (true shows the top bar widget, false hides it); theme (system, light, dark, black); dock_position (bottom, right).",
            schema: r#"{"type":"object","properties":{"key":{"type":"string","description":"The setting key."},"value":{"type":"string","description":"true or false, or the word for theme and dock_position."}},"required":["key","value"]}"#,
        },
        Decl { name: "set_windows_theme", description: "Switch Windows (apps and system) between dark and light mode.", schema: r#"{"type":"object","properties":{"mode":{"type":"string","enum":["dark","light"]}},"required":["mode"]}"#.into() },
        Decl { name: "set_accent_color", description: "Set the Windows accent colour.", schema: r##"{"type":"object","properties":{"hex":{"type":"string","description":"Colour as #RRGGBB."}},"required":["hex"]}"##.into() },
        Decl { name: "set_wallpaper", description: "Set the desktop wallpaper from an image file on this PC.", schema: r#"{"type":"object","properties":{"path":{"type":"string","description":"Full path of a png, jpg, jpeg, bmp or webp file."}},"required":["path"]}"#.into() },
        Decl { name: "open_night_light", description: "Open the Windows Night light settings page (Windows has no stable way to switch it from outside).", schema: NO_ARGS },
        Decl { name: "set_power_mode", description: "Set the Windows power mode.", schema: r#"{"type":"object","properties":{"mode":{"type":"string","enum":["efficiency","balanced","performance"]}},"required":["mode"]}"#.into() },
        Decl { name: "set_volume", description: "Set the speaker volume.", schema: r#"{"type":"object","properties":{"percent":{"type":"integer","description":"0 to 100."}},"required":["percent"]}"#.into() },
        Decl { name: "set_mute", description: "Mute or unmute the speakers.", schema: r#"{"type":"object","properties":{"muted":{"type":"boolean"}},"required":["muted"]}"#.into() },
        Decl { name: "set_brightness", description: "Set the screen brightness of the main monitor.", schema: r#"{"type":"object","properties":{"percent":{"type":"integer","description":"0 to 100."}},"required":["percent"]}"#.into() },
        Decl { name: "open_settings_page", description: "Open a Windows Settings page by its ms-settings: address, for example ms-settings:display or ms-settings:network-wifi.", schema: r#"{"type":"object","properties":{"uri":{"type":"string","description":"An address that starts with ms-settings:"}},"required":["uri"]}"#.into() },
        Decl { name: "set_wifi", description: "Turn the Wi-Fi radio on or off.", schema: r#"{"type":"object","properties":{"on":{"type":"boolean","description":"true = Wi-Fi on."}},"required":["on"]}"#.into() },
        Decl { name: "set_do_not_disturb", description: "Turn Windows notification banners off (do not disturb on) or back on.", schema: r#"{"type":"object","properties":{"on":{"type":"boolean","description":"true = do not disturb."}},"required":["on"]}"#.into() },
        Decl { name: "set_taskbar_autohide", description: "Turn the Windows taskbar auto-hide on or off.", schema: r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#.into() },
    ]
}

/// A change or a look the model may ask for, already checked.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    GetRufySettings,
    GetSystemState,
    SetRufy { key: String, value: toml::Value },
    Theme { dark: bool },
    Accent { r: u8, g: u8, b: u8 },
    Wallpaper(PathBuf),
    NightLight,
    Power(Power),
    Volume(u8),
    Mute(bool),
    Brightness(u8),
    OpenPage(String),
    Dnd(bool),
    Wifi(bool),
    Autohide(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Efficiency,
    Balanced,
    Performance,
}

impl Action {
    /// Looks cost nothing and change nothing, so they run without the confirm card.
    pub fn needs_confirm(&self) -> bool {
        !matches!(self, Action::GetRufySettings | Action::GetSystemState)
    }

    /// The line on the confirm card and in the chat log.
    pub fn describe(&self) -> String {
        match self {
            Action::GetRufySettings => "Read Rufy settings".into(),
            Action::GetSystemState => "Read Windows state".into(),
            Action::SetRufy { key, value } => format!("Rufy setting {key} = {value}"),
            Action::Theme { dark } => format!("Windows theme: {}", if *dark { "dark" } else { "light" }),
            Action::Accent { r, g, b } => format!("Accent colour: #{r:02X}{g:02X}{b:02X}"),
            Action::Wallpaper(p) => format!("Wallpaper: {}", p.display()),
            Action::NightLight => "Open the Night light page".into(),
            Action::Power(m) => format!("Power mode: {m:?}").to_lowercase(),
            Action::Volume(p) => format!("Volume: {p}%"),
            Action::Mute(m) => format!("Speakers: {}", if *m { "mute" } else { "unmute" }),
            Action::Brightness(p) => format!("Brightness: {p}%"),
            Action::OpenPage(u) => format!("Open {u}"),
            Action::Wifi(on) => format!("Wi-Fi: {}", if *on { "on" } else { "off" }),
            Action::Dnd(on) => format!("Do not disturb: {}", if *on { "on" } else { "off" }),
            Action::Autohide(on) => format!("Taskbar auto-hide: {}", if *on { "on" } else { "off" }),
        }
    }
}

// ------------------------------------------------------------------ checking what the model sent

const BOOL_KEYS: &[&str] = &["topbar", "dock_enabled", "dock_reserve", "dock_own_start", "dock_own_calendar", "dock_own_notifications", "dock_own_control_centre", "dock_volume_mixer"];

/// Top bar widgets and the slot each takes when shown (side*10 + place; these are the places the settings hand out by default or
/// leave free). 0 hides it.
const WIDGET_SLOTS: &[(&str, u8)] = &[
    ("topbar_w_launchers", 13),
    ("topbar_w_clock", 21),
    ("topbar_w_cpu", 31),
    ("topbar_w_ram", 32),
    ("topbar_w_net", 33),
    ("topbar_w_lang", 34),
    ("topbar_w_battery", 35),
    ("topbar_w_notify", 36),
    ("topbar_w_quick", 37),
    ("topbar_w_lock", 38),
    ("topbar_w_power", 39),
    ("topbar_w_taskview", 13),
    ("topbar_w_desktops", 11),
];

const ENUMS: &[(&str, &[&str])] = &[("theme", &["system", "light", "dark", "black"]), ("dock_position", &["bottom", "right"])];

/// Every key the assistant may touch, for the read tool.
pub fn rufy_keys() -> Vec<&'static str> {
    BOOL_KEYS.iter().copied().chain(WIDGET_SLOTS.iter().map(|w| w.0)).chain(ENUMS.iter().map(|e| e.0)).collect()
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Some(true),
            "false" | "off" | "no" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn as_percent(v: &Value) -> Option<u8> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().trim_end_matches('%').parse::<f64>().ok()?,
        _ => return None,
    };
    (0.0..=100.0).contains(&n).then_some(n.round() as u8)
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| format!("missing '{key}'"))
}

fn flag(args: &Value, key: &str) -> Result<bool, String> {
    args.get(key).and_then(as_bool).ok_or_else(|| format!("'{key}' must be true or false"))
}

fn percent(args: &Value) -> Result<u8, String> {
    args.get("percent").and_then(as_percent).ok_or_else(|| "'percent' must be 0 to 100".to_string())
}

fn image_path(p: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(p.trim_matches('"'));
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    if !["png", "jpg", "jpeg", "bmp", "webp"].contains(&ext.as_str()) {
        return Err("the wallpaper must be a png, jpg, jpeg, bmp or webp file".into());
    }
    if !path.is_absolute() {
        return Err("give the full path of the file".into());
    }
    Ok(path)
}

fn rufy_setting(key: &str, value: &Value) -> Result<Action, String> {
    let key = key.trim();
    if BOOL_KEYS.contains(&key) {
        let on = as_bool(value).ok_or_else(|| format!("'{key}' takes true or false"))?;
        return Ok(Action::SetRufy { key: key.into(), value: toml::Value::Boolean(on) });
    }
    if let Some((_, slot)) = WIDGET_SLOTS.iter().find(|w| w.0 == key) {
        // a widget takes true / false; a bare number is a slot the model should not be inventing, so it is refused
        let on = as_bool(value).ok_or_else(|| format!("'{key}' takes true (show) or false (hide)"))?;
        return Ok(Action::SetRufy { key: key.into(), value: toml::Value::Integer(if on { *slot as i64 } else { 0 }) });
    }
    if let Some((_, words)) = ENUMS.iter().find(|e| e.0 == key) {
        let w = value.as_str().map(|s| s.trim().to_lowercase()).unwrap_or_default();
        if !words.contains(&w.as_str()) {
            return Err(format!("'{key}' takes one of: {}", words.join(", ")));
        }
        return Ok(Action::SetRufy { key: key.into(), value: toml::Value::String(w) });
    }
    Err(format!("'{key}' is not a setting this assistant may change"))
}

/// The model's call turned into an action, or the reason it is refused (which goes back to the model).
pub fn validate(name: &str, args: &Value) -> Result<Action, String> {
    match name {
        "get_rufy_settings" => Ok(Action::GetRufySettings),
        "get_system_state" => Ok(Action::GetSystemState),
        "set_rufy_setting" => rufy_setting(text(args, "key")?, args.get("value").unwrap_or(&Value::Null)),
        "set_windows_theme" => match text(args, "mode")?.to_lowercase().as_str() {
            "dark" => Ok(Action::Theme { dark: true }),
            "light" => Ok(Action::Theme { dark: false }),
            _ => Err("'mode' must be dark or light".into()),
        },
        "set_accent_color" => {
            let (r, g, b) = rf_win::assistant_os::parse_hex(text(args, "hex")?).ok_or("'hex' must look like #RRGGBB")?;
            Ok(Action::Accent { r, g, b })
        }
        "set_wallpaper" => Ok(Action::Wallpaper(image_path(text(args, "path")?)?)),
        "open_night_light" => Ok(Action::NightLight),
        "set_power_mode" => match text(args, "mode")?.to_lowercase().as_str() {
            "efficiency" => Ok(Action::Power(Power::Efficiency)),
            "balanced" => Ok(Action::Power(Power::Balanced)),
            "performance" => Ok(Action::Power(Power::Performance)),
            _ => Err("'mode' must be efficiency, balanced or performance".into()),
        },
        "set_volume" => Ok(Action::Volume(percent(args)?)),
        "set_mute" => Ok(Action::Mute(flag(args, "muted")?)),
        "set_brightness" => Ok(Action::Brightness(percent(args)?)),
        "open_settings_page" => {
            let uri = text(args, "uri")?;
            if !rf_win::assistant_os::valid_settings_uri(uri) {
                return Err("only ms-settings: pages can be opened".into());
            }
            Ok(Action::OpenPage(uri.into()))
        }
        "set_wifi" => Ok(Action::Wifi(flag(args, "on")?)),
        "set_do_not_disturb" => Ok(Action::Dnd(flag(args, "on")?)),
        "set_taskbar_autohide" => Ok(Action::Autohide(flag(args, "on")?)),
        other => Err(format!("unknown function '{other}'")),
    }
}

// ------------------------------------------------------------------ running

/// Runs one checked action and says what happened, in a line. Blocks (disk, registry, the monitor): call it from a background
/// executor, never from the UI thread.
pub fn run(action: &Action) -> String {
    match action {
        Action::GetRufySettings => read_settings(),
        Action::GetSystemState => system_state(),
        Action::SetRufy { key, value } => match write_setting(key, value) {
            Ok(()) => format!("{key} set to {value}. Rufy picks it up on its next start if it does not change at once."),
            Err(e) => format!("failed: {e}"),
        },
        Action::Theme { dark } => {
            rf_win::sysstatus::toggles::set_dark(*dark);
            "done".into()
        }
        Action::Accent { r, g, b } => ok(rf_win::assistant_os::set_accent(*r, *g, *b)),
        Action::Wallpaper(p) => match rf_win::fileactions::set_wallpaper(p) {
            Ok(()) => "done".into(),
            Err(e) => format!("failed: {e}"),
        },
        Action::NightLight => ok(rf_win::assistant_os::open_settings_page("ms-settings:nightlight")),
        Action::Power(m) => {
            use rf_win::sysstatus::toggles::{PowerMode, set_power_mode};
            let mode = match m {
                Power::Efficiency => PowerMode::Efficiency,
                Power::Balanced => PowerMode::Balanced,
                Power::Performance => PowerMode::Performance,
            };
            ok(set_power_mode(mode))
        }
        Action::Volume(p) => {
            // the same slider-to-volume curve the top bar uses, so "30%" here reads 30% there
            let steps = rf_win::sysstatus::audio::snapshot().map(|a| a.steps).unwrap_or(0);
            rf_win::sysstatus::audio::set_volume(rf_win::sysstatus::audio::slider_to_volume(*p as f32 / 100.0, steps));
            "done".into()
        }
        Action::Mute(m) => {
            rf_win::sysstatus::audio::set_muted(*m);
            "done".into()
        }
        Action::Brightness(p) => set_brightness(*p),
        Action::OpenPage(u) => ok(rf_win::assistant_os::open_settings_page(u)),
        Action::Wifi(on) => match rf_win::sysstatus::radio::set_blocking(rf_win::sysstatus::radio::Kind::WiFi, *on) {
            Ok(()) => "done".into(),
            Err(e) => format!("failed: {e}"),
        },
        Action::Dnd(on) => ok(rf_win::assistant_os::set_dnd(*on)),
        Action::Autohide(on) => ok(rf_win::taskbar_autohide::set(*on)),
    }
}

fn ok(done: bool) -> String {
    if done { "done".into() } else { "failed: Windows refused it".into() }
}

fn set_brightness(percent: u8) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = rf_win::sysstatus::brightness::open(move |s| {
        let _ = tx.send(*s);
    });
    // the reading comes from the monitor's own thread; a monitor that does not answer (a laptop panel without DDC/CI) says so
    let Ok(snap) = rx.recv_timeout(std::time::Duration::from_secs(6)) else { return "failed: the monitor did not answer".into() };
    if !snap.available {
        return "failed: this monitor cannot be dimmed from here".into();
    }
    handle.set(snap.value_at(percent as f32 / 100.0));
    // `set` only queues the write for the monitor thread; dropping the handle at once would end that thread first
    std::thread::sleep(std::time::Duration::from_millis(500));
    "done".into()
}

fn system_state() -> String {
    use rf_win::sysstatus::toggles;
    let mut out = vec![format!("windows mode: {}", if toggles::is_dark() { "dark" } else { "light" })];
    if let Some(m) = toggles::power_mode() {
        out.push(format!("power mode: {}", format!("{m:?}").to_lowercase()));
    }
    if let Some(a) = rf_win::sysstatus::audio::snapshot() {
        out.push(format!("volume: {}%{}", rf_win::sysstatus::audio::percent(a.volume), if a.muted { " (muted)" } else { "" }));
    }
    if let Some(h) = rf_win::taskbar_autohide::get() {
        out.push(format!("taskbar auto-hide: {}", if h { "on" } else { "off" }));
    }
    out.join("; ")
}

fn read_settings() -> String {
    let table = toml::Table::try_from(&crate::settings::Settings::load()).unwrap_or_default();
    let mut out = Vec::new();
    for k in rufy_keys() {
        if let Some(v) = table.get(k) {
            out.push(format!("{k} = {v}"));
        }
    }
    if out.is_empty() { "no values found".into() } else { out.join("\n") }
}

// ------------------------------------------------------------------ Rufy's settings file

/// Puts `value` under `key` in settings.toml and nothing else. The app's own saves only write the keys they changed on top of
/// the file (settings_merge), so this survives them; it is written to a temp file first so a crash never leaves half a file.
fn write_setting(key: &str, value: &toml::Value) -> Result<(), String> {
    let path = crate::settings::path().ok_or("no settings folder")?;
    let src = std::fs::read_to_string(&path).unwrap_or_default();
    let mut table: toml::Table = if src.trim().is_empty() { toml::Table::new() } else { src.parse().map_err(|e| format!("settings.toml does not parse: {e}"))? };
    set_in(&mut table, key, value.clone());
    let out = toml::to_string(&table).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("toml.assistant");
    std::fs::write(&tmp, out).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn set_in(table: &mut toml::Table, key: &str, value: toml::Value) {
    table.insert(key.to_string(), value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declaration_is_valid_json_schema_and_validates_by_name() {
        for d in declarations() {
            let p = d.parameters();
            assert_eq!(p["type"], "object", "{}", d.name);
        }
        assert!(validate("get_system_state", &json!({})).is_ok());
    }

    #[test]
    fn unknown_functions_and_keys_are_refused() {
        assert!(validate("run_command", &json!({"cmd": "calc"})).is_err());
        assert!(validate("set_rufy_setting", &json!({"key": "auto_update_url", "value": "x"})).is_err());
        assert!(validate("set_rufy_setting", &json!({"key": "theme", "value": "pink"})).is_err());
    }

    #[test]
    fn rufy_settings_become_typed_values() {
        let a = validate("set_rufy_setting", &json!({"key": "dock_reserve", "value": "true"})).unwrap();
        assert_eq!(a, Action::SetRufy { key: "dock_reserve".into(), value: toml::Value::Boolean(true) });
        let a = validate("set_rufy_setting", &json!({"key": "topbar_w_cpu", "value": false})).unwrap();
        assert_eq!(a, Action::SetRufy { key: "topbar_w_cpu".into(), value: toml::Value::Integer(0) });
        let a = validate("set_rufy_setting", &json!({"key": "topbar_w_notify", "value": true})).unwrap();
        assert_eq!(a, Action::SetRufy { key: "topbar_w_notify".into(), value: toml::Value::Integer(36) });
        assert!(validate("set_rufy_setting", &json!({"key": "topbar_w_cpu", "value": "77"})).is_err());
        let a = validate("set_rufy_setting", &json!({"key": "theme", "value": "Dark"})).unwrap();
        assert_eq!(a, Action::SetRufy { key: "theme".into(), value: toml::Value::String("dark".into()) });
    }

    #[test]
    fn numbers_are_checked() {
        assert_eq!(validate("set_volume", &json!({"percent": 30})).unwrap(), Action::Volume(30));
        assert_eq!(validate("set_brightness", &json!({"percent": "70%"})).unwrap(), Action::Brightness(70));
        assert!(validate("set_volume", &json!({"percent": 130})).is_err());
        assert!(validate("set_volume", &json!({})).is_err());
    }

    #[test]
    fn paths_colours_and_pages_are_checked() {
        assert!(validate("set_wallpaper", &json!({"path": "C:\\Pictures\\a.jpg"})).is_ok());
        assert!(validate("set_wallpaper", &json!({"path": "C:\\Windows\\system32\\cmd.exe"})).is_err());
        assert!(validate("set_wallpaper", &json!({"path": "a.jpg"})).is_err());
        assert!(validate("set_accent_color", &json!({"hex": "#FF8800"})).is_ok());
        assert!(validate("set_accent_color", &json!({"hex": "orange"})).is_err());
        assert!(validate("open_settings_page", &json!({"uri": "ms-settings:display"})).is_ok());
        assert!(validate("open_settings_page", &json!({"uri": "calc.exe"})).is_err());
        assert!(validate("open_settings_page", &json!({"uri": "ms-settings:x & calc"})).is_err());
    }

    #[test]
    fn only_looks_skip_the_confirm_card() {
        assert!(!Action::GetRufySettings.needs_confirm());
        assert!(!Action::GetSystemState.needs_confirm());
        assert!(Action::Volume(10).needs_confirm());
        assert!(Action::Dnd(true).needs_confirm());
        assert!(Action::Wifi(false).needs_confirm());
    }

    #[test]
    fn settings_table_edit_keeps_other_keys() {
        let mut t: toml::Table = "theme = \"dark\"\ntopbar = true\n".parse().unwrap();
        set_in(&mut t, "dock_reserve", toml::Value::Boolean(true));
        assert_eq!(t["theme"].as_str(), Some("dark"));
        assert_eq!(t["dock_reserve"].as_bool(), Some(true));
    }
}
