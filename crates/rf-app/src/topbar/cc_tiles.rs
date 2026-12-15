//! The Control Center's tiles: what each one is called, how it looks, how it is read and what a press does.
//!
//! A SWITCH has a state read from Windows (Wi-Fi, Bluetooth, airplane mode, do not disturb, location, dark mode); a press asks for
//! the opposite. Every other tile only DOES something (opens a page of Settings, sends a Windows shortcut, starts an app). Reading
//! blocks (the radios answer in a moment), so the panel reads on a thread when it opens and never while drawing.
//!
//! Tiles that need an app (Telegram, WhatsApp, Camera, Phone Link) are found, started and installed by rf_win::tiles::providers; the check
//! is one registry read, made when the Add sheet opens or the tile is pressed, never on a timer. A missing app turns the press into
//! "install": its download page opens.

use rf_win::dock::triggers::{KeyStep, VK_LWIN, send};
use rf_win::sysstatus::{radio, toggles};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Radio(radio::Kind),
    Airplane,
    Dnd,
    Location,
    Dark,
    /// A page of Windows' Settings (`ms-settings:...`).
    Page(&'static str),
    /// Windows key plus these modifiers plus the key (virtual-key codes).
    Chord(&'static [u16], u16),
    /// Balanced, performance, efficiency, round again.
    PowerMode,
    /// Rufy's own settings, on the Top bar page.
    RufySettings,
    /// `rustyfiles.exe --assistant`.
    Assistant,
    /// An app or site by its id in `rf_win::tiles::providers` (it knows how to find, start and install it).
    Provider(&'static str),
    Flashlight,
    /// Windows' adaptive brightness (greyed on a machine without a light sensor).
    AutoBright,
    /// Turns the main screen a quarter turn on each press.
    Rotate,
    Screenshot,
    /// Reads the selected text aloud; pressed again it stops.
    Speak,
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub id: &'static str,
    /// Turkish source text (translated with `crate::i18n::t`).
    pub title: &'static str,
    /// A Segoe Fluent Icons code point.
    pub glyph: &'static str,
    pub act: Act,
}

const SHIFT: u16 = 0x10;
const ALT: u16 = 0x12;
const CTRL: u16 = 0x11;

/// Every tile the Add sheet can offer. The first five are what a new user sees.
pub const ALL: &[Tile] = &[
    Tile { id: "wifi", title: "Wi-Fi", glyph: "\u{E701}", act: Act::Radio(radio::Kind::WiFi) },
    Tile { id: "bluetooth", title: "Bluetooth", glyph: "\u{E702}", act: Act::Radio(radio::Kind::Bluetooth) },
    Tile { id: "airplane", title: "Uçak modu", glyph: "\u{E709}", act: Act::Airplane },
    Tile { id: "dnd", title: "Rahatsız etmeyin", glyph: "\u{E708}", act: Act::Dnd },
    Tile { id: "location", title: "Konum", glyph: "\u{E81D}", act: Act::Location },
    Tile { id: "dark", title: "Koyu mod", glyph: "\u{E793}", act: Act::Dark },
    Tile { id: "energy", title: "Pil tasarrufu", glyph: "\u{EBB5}", act: Act::Page("ms-settings:batterysaver") },
    Tile { id: "privacy", title: "Kamera ve mikrofon gizliliği", glyph: "\u{E72E}", act: Act::Page("ms-settings:privacy-webcam") },
    Tile { id: "cast", title: "Yansıt", glyph: "\u{EC15}", act: Act::Chord(&[], 0x4B) },
    Tile { id: "hotspot", title: "Mobil erişim noktası", glyph: "\u{E704}", act: Act::Page("ms-settings:network-mobilehotspot") },
    Tile { id: "record", title: "Ekran kaydı", glyph: "\u{E7C8}", act: Act::Chord(&[ALT], 0x52) },
    Tile { id: "screenshot", title: "Ekran görüntüsü", glyph: "\u{E7C5}", act: Act::Screenshot },
    Tile { id: "gamemode", title: "Oyun modu", glyph: "\u{E7FC}", act: Act::Page("ms-settings:gaming-gamemode") },
    Tile { id: "powermode", title: "Güç modu", glyph: "\u{EC4A}", act: Act::PowerMode },
    Tile { id: "speak", title: "Ekran okuyucu", glyph: "\u{E995}", act: Act::Speak },
    Tile { id: "settings", title: "Rufy ayarları", glyph: "\u{E713}", act: Act::RufySettings },
    Tile { id: "camera", title: "Kamera", glyph: "\u{E722}", act: Act::Provider("camera") },
    Tile { id: "telegram", title: "Telegram", glyph: "\u{E724}", act: Act::Provider("telegram") },
    Tile { id: "whatsapp", title: "WhatsApp", glyph: "\u{E8BD}", act: Act::Provider("whatsapp") },
    Tile { id: "phonelink", title: "Telefon Bağlantısı", glyph: "\u{E8EA}", act: Act::Provider("phonelink") },
    Tile { id: "chatgpt", title: "ChatGPT'ye sor", glyph: "\u{E897}", act: Act::Provider("chatgpt") },
    Tile { id: "deepseek", title: "DeepSeek'e sor", glyph: "\u{E721}", act: Act::Provider("deepseek") },
    Tile { id: "flashlight", title: "Fener", glyph: "\u{E82F}", act: Act::Flashlight },
    Tile { id: "autobright", title: "Otomatik parlaklık", glyph: "\u{E706}", act: Act::AutoBright },
    Tile { id: "rotate", title: "Ekranı döndür", glyph: "\u{E895}", act: Act::Rotate },
    Tile { id: "v2rayn", title: "v2rayN", glyph: "\u{E774}", act: Act::Provider("v2rayn") },
    Tile { id: "kdeconnect", title: "KDE Connect", glyph: "\u{E71B}", act: Act::Provider("kdeconnect") },
    Tile { id: "quickshare", title: "Yakındaki paylaşım", glyph: "\u{E72D}", act: Act::Provider("quickshare") },
    Tile { id: "wallet", title: "Cüzdan", glyph: "\u{E8C7}", act: Act::Provider("wallet") },
    Tile { id: "scan", title: "Tara", glyph: "\u{E8FE}", act: Act::Provider("scan") },
    Tile { id: "legion", title: "Fan modu", glyph: "\u{E9CA}", act: Act::Provider("legion") },
    Tile { id: "assistant", title: "Asistan", glyph: "\u{E99A}", act: Act::Assistant },
];

const LOCATION_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";

/// Whether Windows lets programs use the location: the machine-wide switch (HKLM) AND this user's (HKCU), each `Value` "Allow"/"Deny".
/// No value counts as allowed. Two key reads.
fn location_on() -> bool {
    let denied = |root: &windows_registry::Key| root.open(LOCATION_KEY).ok().and_then(|k| k.get_string("Value").ok()).is_some_and(|v| v.eq_ignore_ascii_case("Deny"));
    !(denied(windows_registry::LOCAL_MACHINE) || denied(windows_registry::CURRENT_USER))
}

/// Switches the location for real: the machine-wide value needs an administrator, so Windows' prompt (UAC) is asked for `reg.exe`
/// and, only when it ran, this user's value is written too. When the prompt is declined nothing is written, so the tile, which reads
/// the registry again a moment after the press, turns back by itself.
fn set_location(allow: bool) {
    let value = if allow { "Allow" } else { "Deny" };
    let reg = std::path::Path::new(r"C:\Windows\System32\reg.exe");
    let args = format!(r#"add "HKLM\{LOCATION_KEY}" /v Value /t REG_SZ /d {value} /f"#);
    match rf_elevate::win::run_elevated(reg, &args) {
        rf_elevate::win::PromptResult::Ran(0) => toggles::set_location_allowed(allow),
        other => log::warn!("control centre: location was not switched: {other:?}"),
    }
}

pub fn get(id: &str) -> Option<&'static Tile> {
    ALL.iter().find(|t| t.id == id)
}

impl Tile {
    /// Has an on or off state of its own.
    pub fn is_switch(&self) -> bool {
        matches!(self.act, Act::Radio(_) | Act::Airplane | Act::Dnd | Act::Location | Act::Dark | Act::Flashlight | Act::AutoBright)
    }

    /// The tile's state as Windows has it now (`None`: not a switch, or the machine has no such thing, which greys the tile).
    /// Blocks; never call it while drawing.
    pub fn read(&self) -> Option<bool> {
        match self.act {
            Act::Radio(kind) => match radio::read_once(kind)? {
                radio::Power::On => Some(true),
                radio::Power::Off => Some(false),
                // switched off by hardware or policy: shown off and the press does nothing
                radio::Power::Disabled => Some(false),
            },
            Act::Airplane => radio::airplane_read_once(),
            Act::Dnd => Some(toggles::is_dnd()),
            Act::Location => Some(location_on()),
            Act::Dark => Some(toggles::is_dark()),
            Act::Flashlight => Some(rf_win::tiles::flashlight::is_on()),
            Act::AutoBright => rf_win::tiles::adaptive_brightness::read(),
            _ => None,
        }
    }

    /// Whether the app behind the tile is there (always true for a tile that is no app, or a web page).
    pub fn installed(&self) -> bool {
        match self.act {
            Act::Provider(id) => rf_win::tiles::providers::is_installed(id),
            _ => true,
        }
    }

    /// The press. A switch goes to the opposite of `now`; the rest do what they do. Returns the state the tile should show at once
    /// (the real one is read again a moment later), `None` when it has no state.
    pub fn press(&self, now: Option<bool>) -> Option<bool> {
        let next = !now.unwrap_or(false);
        match self.act {
            Act::Radio(kind) => {
                radio::set(kind, next);
                Some(next)
            }
            Act::Airplane => {
                radio::airplane_set(next);
                Some(next)
            }
            Act::Dnd => {
                toggles::set_dnd(next);
                Some(next)
            }
            Act::Location => {
                // (blocks on Windows' prompt: the panel calls `press` on a thread)
                set_location(next);
                Some(next)
            }
            Act::Dark => {
                toggles::set_dark(next);
                Some(next)
            }
            Act::Page(uri) => {
                crate::dock::panel_parts::open_uri(uri);
                None
            }
            Act::Chord(mods, key) => {
                send(&chord(mods, key));
                None
            }
            Act::PowerMode => {
                // (a thread: the call into powrprof may take a moment)
                std::thread::spawn(|| {
                    use rf_win::tiles::power_mode::{get, set, Mode};
                    if let Ok(now) = get() {
                        let next = match now {
                            Mode::Efficiency => Mode::Balanced,
                            Mode::Balanced => Mode::Performance,
                            Mode::Performance => Mode::Efficiency,
                        };
                        if let Err(e) = set(next) {
                            log::warn!("control centre: power mode: {e:#}");
                        }
                    }
                });
                None
            }
            Act::Flashlight => {
                let r = if next { rf_win::tiles::flashlight::on() } else { rf_win::tiles::flashlight::off() };
                if let Err(e) = r {
                    log::warn!("control centre: flashlight: {e:#}");
                }
                Some(next)
            }
            Act::AutoBright => {
                if let Err(e) = rf_win::tiles::adaptive_brightness::set(next) {
                    log::warn!("control centre: auto brightness: {e:#}");
                }
                Some(next)
            }
            Act::Rotate => {
                let main = rf_win::tiles::rotate::list_displays().into_iter().find(|d| d.primary);
                if let Some(d) = main {
                    if let Err(e) = rf_win::tiles::rotate::cycle(d.index) {
                        log::warn!("control centre: rotate: {e:#}");
                    }
                }
                None
            }
            Act::Screenshot => {
                // (the panel is already out of the way; the shot is also on the clipboard)
                if let Err(e) = rf_win::tiles::screenshot::capture_all() {
                    log::warn!("control centre: screenshot: {e:#}");
                }
                None
            }
            Act::Speak => {
                use rf_win::tiles::speak_selection as sp;
                if sp::is_speaking() {
                    sp::stop();
                } else if let Err(e) = sp::speak_selection() {
                    log::warn!("control centre: speak: {e:#}");
                }
                None
            }
            Act::RufySettings => {
                spawn_self("--settings=topbar");
                None
            }
            Act::Assistant => {
                spawn_self("--assistant");
                None
            }
            Act::Provider(id) => {
                use rf_win::tiles::providers as pv;
                let r = if pv::is_installed(id) { pv::launch(id) } else { pv::install(id) };
                if let Err(e) = r {
                    log::warn!("control centre: {id}: {e:#}");
                }
                None
            }
        }
    }

    /// "Install Telegram" instead of the name, for an app tile whose app is missing.
    pub fn needs_install(&self) -> bool {
        matches!(self.act, Act::Provider(_)) && !self.installed()
    }
}

/// The steps of "hold the Windows key and these, tap `key`, let go", every key that goes down coming up again.
pub fn chord(mods: &[u16], key: u16) -> Vec<KeyStep> {
    let mut v = vec![KeyStep { vk: VK_LWIN, up: false }];
    v.extend(mods.iter().map(|&m| KeyStep { vk: m, up: false }));
    v.push(KeyStep { vk: key, up: false });
    v.push(KeyStep { vk: key, up: true });
    v.extend(mods.iter().rev().map(|&m| KeyStep { vk: m, up: true }));
    v.push(KeyStep { vk: VK_LWIN, up: true });
    v
}

/// Starts this program again with one argument (its own settings window, the assistant), apart from the bar.
fn spawn_self(arg: &str) {
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(arg).spawn()) {
        Ok(_) => {}
        Err(e) => log::warn!("control centre: cannot start {arg}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_ids_are_unique_and_the_default_ones_exist() {
        for (i, t) in ALL.iter().enumerate() {
            assert!(!ALL[..i].iter().any(|o| o.id == t.id), "repeated id {}", t.id);
        }
        for id in super::super::cc_layout::DEFAULT_TILES {
            assert!(get(id).is_some(), "the default tile {id} is not in the list");
        }
    }

    #[test]
    fn every_tile_has_its_own_icon() {
        for (i, t) in ALL.iter().enumerate() {
            assert!(!ALL[..i].iter().any(|o| o.glyph == t.glyph), "{} shares its icon with another tile", t.id);
        }
    }

    #[test]
    fn a_chord_lets_go_of_everything_it_holds() {
        for t in ALL {
            if let Act::Chord(mods, key) = t.act {
                assert!(rf_win::dock::triggers::is_balanced(&chord(mods, key)), "{}", t.id);
            }
        }
    }

    #[test]
    fn only_the_switches_have_a_state_to_read() {
        assert!(get("wifi").is_some_and(|t| t.is_switch()));
        assert!(get("dark").is_some_and(|t| t.is_switch()));
        assert!(get("telegram").is_some_and(|t| !t.is_switch()));
    }
}
