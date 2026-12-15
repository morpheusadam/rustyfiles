//! The one small HTTP helper the weather and feed widgets share: ureq (the app's own stack), the proxy from the environment first
//! (HTTPS_PROXY and the others) and then Windows' system proxy as the add-on list does, the system's certificates, a body limit.
//! Nothing here runs until a widget's `on_open` asks, and nothing stays loaded afterwards.

use std::io::Read;
use std::time::{Duration, Instant};

/// How long a fetched answer is reused.
pub const CACHE_FOR: Duration = Duration::from_secs(15 * 60);
/// The biggest body read; a cache above this is dropped instead of kept (the 1 MB rule is for what stays in memory, this is stricter).
const MAX_BODY: u64 = 512 * 1024;

/// An answer and when it was fetched.
pub struct Cached<T> {
    pub at: Instant,
    pub value: T,
}

/// `true` when `cache` still holds an answer younger than [`CACHE_FOR`].
pub fn fresh<T>(cache: &Option<Cached<T>>) -> bool {
    cache.as_ref().is_some_and(|c| c.at.elapsed() < CACHE_FOR)
}

fn proxy() -> Option<ureq::Proxy> {
    if let Some(p) = ureq::Proxy::try_from_env() {
        return Some(p);
    }
    let key = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").ok()?;
    if key.get_u32("ProxyEnable").ok()? == 0 {
        return None;
    }
    let server = key.get_string("ProxyServer").ok()?;
    let first = server.split(';').next()?.trim();
    let address = first.split_once('=').map_or(first, |(_, a)| a).trim();
    if address.is_empty() {
        return None;
    }
    ureq::Proxy::new(&format!("http://{address}")).ok()
}

/// The text a URL answers with, or an error text. Blocks: call it from a thread of your own, never from `render`.
pub fn get(url: &str) -> Result<String, String> {
    let mut config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
    if let Some(p) = proxy() {
        config = config.proxy(Some(p));
    }
    let agent: ureq::Agent = config.build().into();
    let resp = agent.get(url).header("User-Agent", "rustyfiles-control-center").call().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let mut body = String::new();
    resp.into_body().into_reader().take(MAX_BODY).read_to_string(&mut body).map_err(|e| e.to_string())?;
    Ok(body)
}
