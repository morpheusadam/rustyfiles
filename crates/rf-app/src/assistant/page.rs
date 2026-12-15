//! Settings -> Asistan: the switch, the service, the key (kept in Windows Credential Manager, never in a settings file), the model
//! and the address. Every change is written at once to `assistant.toml` (the key to the Credential Manager).

use gpui_kit::assets::IconName as L;
use gpui_kit::*;

use super::config::{Config, Provider};
use crate::prompt::{Button, Kind, show, show_secret};
use crate::settings_view::{button, card, section, switch};
use crate::t;
use crate::theme::Palette;

/// Changes the saved config and redraws the page.
fn change(cx: &mut App, f: impl FnOnce(&mut Config)) {
    let mut c = Config::load();
    f(&mut c);
    c.save();
    cx.refresh_windows();
}

fn provider_name(p: Provider) -> &'static str {
    match p {
        Provider::Gemini => "Gemini",
        Provider::OpenAi => "OpenAI",
    }
}

pub fn page(p: &Palette, _cx: &mut App) -> Vec<AnyElement> {
    // (read from the file each draw: a small file, and the page is only drawn while it is open)
    let c = Config::load();
    let mut out: Vec<AnyElement> = Vec::new();
    let on = c.enabled;
    out.push(card(
        p,
        L::Sparkles,
        t!("Windows Asistanı"),
        Some(t!("Açıkken Rufy'yi, `rustyfiles --assistant` ile ayrı bir pencerede açılan sohbet asistanı kullanabilir. Yalnızca sabit bir işlem listesini (tema, ses, parlaklık, duvar kâğıdı, Rufy ayarları…) çalıştırır ve her değişiklikten önce onay ister. Kapalıyken hiçbir şey çalışmaz.")),
        switch("assistant-on", p, on, move |_, cx| change(cx, |c| c.enabled = !on)),
    ));
    out.push(section(p, t!("Hizmet")));
    let prov = c.provider;
    out.push(card(
        p,
        L::Globe,
        t!("Sağlayıcı"),
        Some(t!("Gemini (Google AI Studio anahtarı) ya da OpenAI uyumlu bir adres.")),
        button("assistant-provider", p, provider_name(prov), move |_, cx| {
            change(cx, |c| {
                c.provider = if prov == Provider::Gemini { Provider::OpenAi } else { Provider::Gemini };
            })
        }),
    ));
    let target = prov.target();
    let has_key = c.has_key();
    out.push(card(
        p,
        L::KeyRound,
        t!("API anahtarı"),
        Some(t!("Windows Kimlik Bilgisi Yöneticisi'nde saklanır; hiçbir ayar dosyasına yazılmaz.")),
        button("assistant-key", p, if has_key { t!("Değiştir") } else { t!("Ekle") }, move |window, cx| {
            show_secret(
                t!("API anahtarı"),
                Some(t!("Anahtar bu bilgisayarda şifreli saklanır.").to_string()),
                t!("Anahtarı yapıştır").to_string(),
                vec![
                    Button::new(t!("Kaydet"), Kind::Primary, move |value, _, cx| {
                        let key = value.unwrap_or_default();
                        let key = key.trim();
                        if key.is_empty() {
                            return Err(t!("Anahtar boş olamaz.").to_string());
                        }
                        if !rf_win::assistant_os::cred_write(target, "rustyfiles", key) {
                            return Err(t!("Anahtar saklanamadı.").to_string());
                        }
                        cx.refresh_windows();
                        Ok(())
                    }),
                    Button::cancel(),
                ],
                window,
                cx,
            )
        }),
    ));
    if has_key {
        out.push(card(
            p,
            L::Trash,
            t!("Anahtarı sil"),
            None,
            button("assistant-key-del", p, t!("Sil"), move |_, cx| {
                rf_win::assistant_os::cred_delete(target);
                cx.refresh_windows();
            }),
        ));
    }
    if has_key {
        out.push(card(
            p,
            L::MessageSquare,
            t!("Anahtarı dene"),
            Some(t!("Kısa bir istek gönderir; sonucu gösterir (birkaç saniye sürebilir).")),
            button("assistant-key-test", p, t!("Dene"), move |window, cx| {
                // (one short request, only now: no connection is kept)
                let c = Config::load();
                let msg = match c.key() {
                    None => t!("API anahtarı yok.").to_string(),
                    Some(key) => match super::provider::ask(&c, &key, &[super::provider::Turn::User("Reply with: ok".into())], &[]) {
                        Ok(_) => t!("Çalışıyor: anahtar kabul edildi.").to_string(),
                        Err(e) => format!("{} {e}", t!("Hata:")),
                    },
                };
                show(t!("Anahtarı dene"), Some(msg), None, vec![Button::cancel()], window, cx)
            }),
        ));
    }
    let model = c.model().to_string();
    let model_c = model.clone();
    out.push(card(
        p,
        L::Cpu,
        t!("Model"),
        Some(&model),
        button("assistant-model", p, t!("Düzenle"), move |window, cx| {
            let shown = model_c.clone();
            show(
                t!("Model"),
                None,
                Some((shown, String::new())),
                vec![
                    Button::new(t!("Kaydet"), Kind::Primary, |value, _, cx| {
                        let m = value.unwrap_or_default().trim().to_string();
                        if m.is_empty() {
                            return Err(t!("Model adı boş olamaz.").to_string());
                        }
                        change(cx, |c| c.set_model(m));
                        Ok(())
                    }),
                    Button::cancel(),
                ],
                window,
                cx,
            )
        }),
    ));
    if prov == Provider::OpenAi {
        let base = c.openai_base_url.clone();
        let base_c = base.clone();
        out.push(card(
            p,
            L::Link,
            t!("Adres"),
            Some(&base),
            button("assistant-base", p, t!("Düzenle"), move |window, cx| {
                let shown = base_c.clone();
                show(
                    t!("Adres"),
                    Some(t!("https ile başlamalı (yerel adresler hariç).").to_string()),
                    Some((shown, String::new())),
                    vec![
                        Button::new(t!("Kaydet"), Kind::Primary, |value, _, cx| {
                            let b = value.unwrap_or_default().trim().to_string();
                            if !super::config::base_is_safe(&b) {
                                return Err(t!("Adres https ile başlamalı.").to_string());
                            }
                            change(cx, |c| c.openai_base_url = b);
                            Ok(())
                        }),
                        Button::cancel(),
                    ],
                    window,
                    cx,
                )
            }),
        ));
    }
    out.push(card(
        p,
        L::MessageSquare,
        t!("Asistanı aç"),
        None,
        button("assistant-open", p, t!("Aç"), |_, _| {
            // (a process of its own: its memory goes back when the window closes)
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg(super::ARG).spawn();
            }
        }),
    ));
    out
}
