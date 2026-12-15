//! What the assistant is set to: on or off, which service, which model, and the address of an OpenAI-style service. It lives in
//! `assistant.toml` beside `settings.toml` (a file of its own, like DirectLook's), so the big settings struct is not touched.
//!
//! THE API KEY IS NOT HERE. It is kept in Windows' Credential Manager (`rf_win::assistant_os`), one entry for each service, and is
//! never written to any file of the app or to the log.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com";
pub const GEMINI_MODEL: &str = "gemini-2.5-flash";
pub const OPENAI_BASE: &str = "https://api.openai.com/v1";
pub const OPENAI_MODEL: &str = "gpt-4o-mini";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Gemini,
    /// Any service that speaks OpenAI's chat completions (DeepSeek, OpenRouter, a local server ...).
    OpenAi,
}

impl Provider {
    /// The Credential Manager entry of this service's key.
    pub fn target(self) -> &'static str {
        match self {
            Provider::Gemini => "rustyfiles-assistant/gemini",
            Provider::OpenAi => "rustyfiles-assistant/openai",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Off by default (the assistant does nothing, and sends nothing anywhere, until the user turns it on in Settings).
    pub enabled: bool,
    pub provider: Provider,
    pub gemini_model: String,
    pub openai_model: String,
    pub openai_base_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Gemini,
            gemini_model: GEMINI_MODEL.into(),
            openai_model: OPENAI_MODEL.into(),
            openai_base_url: OPENAI_BASE.into(),
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        crate::settings::app_dir().map(|d| d.join("assistant.toml"))
    }

    pub fn load() -> Self {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        let Ok(text) = toml::to_string(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // (a temporary file and a rename: a crash in the middle leaves the old file, not half of a new one)
        let tmp = path.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub fn model(&self) -> &str {
        match self.provider {
            Provider::Gemini => &self.gemini_model,
            Provider::OpenAi => &self.openai_model,
        }
    }

    pub fn set_model(&mut self, m: String) {
        match self.provider {
            Provider::Gemini => self.gemini_model = m,
            Provider::OpenAi => self.openai_model = m,
        }
    }

    /// The base address requests go to.
    pub fn base(&self) -> &str {
        match self.provider {
            Provider::Gemini => GEMINI_BASE,
            Provider::OpenAi => &self.openai_base_url,
        }
    }

    pub fn key(&self) -> Option<String> {
        rf_win::assistant_os::cred_read(self.provider.target()).filter(|k| !k.trim().is_empty())
    }

    pub fn has_key(&self) -> bool {
        self.key().is_some()
    }
}

/// Whether the key may be sent to `base`: https anywhere, plain http only to this PC (a key must not cross the network unencrypted).
pub fn base_is_safe(base: &str) -> bool {
    let b = base.trim().to_ascii_lowercase();
    if b.starts_with("https://") && b.len() > 8 {
        return true;
    }
    ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|p| b.strip_prefix(p).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/'])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_round_trips() {
        let c = Config::default();
        assert!(!c.enabled);
        let text = toml::to_string(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), c);
        // an older or partial file keeps the defaults for what it lacks
        let part: Config = toml::from_str("enabled = true\nprovider = \"openai\"").unwrap();
        assert!(part.enabled);
        assert_eq!(part.provider, Provider::OpenAi);
        assert_eq!(part.model(), OPENAI_MODEL);
    }

    #[test]
    fn keys_only_travel_encrypted_or_local() {
        assert!(base_is_safe("https://api.deepseek.com"));
        assert!(base_is_safe("http://localhost:11434/v1"));
        assert!(base_is_safe("http://127.0.0.1:8080"));
        assert!(!base_is_safe("http://example.com/v1"));
        assert!(!base_is_safe("http://localhost.evil.com"));
        assert!(!base_is_safe("ftp://x"));
        assert!(!base_is_safe(""));
    }
}
