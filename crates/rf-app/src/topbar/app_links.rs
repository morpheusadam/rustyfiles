//! Shortcut tiles to other people's apps (Telegram, WhatsApp, v2rayN, ChatGPT, DeepSeek...). Rufy never reimplements them: it starts
//! the app when it is there, else (web services) the web page, else it says what to install.

use crate::t;

/// What a press did.
pub enum Outcome {
    /// The app (or its web page) was started.
    Started,
    /// The app is missing: this is the line to show ("Install X and Rufy will connect"); its install page was opened.
    Hint(String),
}

/// The visible name of a provider tile's app.
fn app_name(id: &str) -> &'static str {
    match id {
        "telegram" => "Telegram",
        "whatsapp" => "WhatsApp",
        "v2rayn" => "v2rayN",
        "chatgpt" => "ChatGPT",
        "deepseek" => "DeepSeek",
        _ => "",
    }
}

/// "Install X and Rufy will connect" (Turkish; English in i18n_en).
pub fn hint_text(name: &str) -> String {
    format!("{name} {}", t!("kurun, Rufy bağlanır"))
}

/// Starts the app of tile `id`; a missing app gets a hint (and its install page) instead. Web services (ChatGPT, DeepSeek) always
/// start: the desktop app when found, else the web page.
pub fn launch_or_hint(id: &str) -> Outcome {
    use rf_win::tiles::providers as pv;
    if pv::is_installed(id) {
        if let Err(e) = pv::launch(id) {
            log::warn!("control centre: {id}: {e:#}");
        }
        return Outcome::Started;
    }
    let web = matches!(id, "chatgpt" | "deepseek");
    if let Err(e) = if web { pv::launch(id) } else { pv::install(id) } {
        log::warn!("control centre: {id}: {e:#}");
    }
    if web { Outcome::Started } else { Outcome::Hint(hint_text(app_name(id))) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hint_names_the_app() {
        assert!(super::hint_text("Telegram").starts_with("Telegram "));
        assert_eq!(super::app_name("v2rayn"), "v2rayN");
    }
}
