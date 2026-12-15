//! The few Windows calls the assistant (`rustyfiles --assistant`) needs that no other part of the app had: the Credential Manager
//! (the API key lives there and never in a settings file), Do Not Disturb, the accent colour, and opening a Settings page.
//!
//! Credential Manager is declared by hand (four functions of advapi32 and one struct) rather than through the `windows` crate: the
//! workspace does not enable that crate's `Win32_Security_Credentials` feature, and a feature added here would change every build.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
use windows::core::w;

// ------------------------------------------------------------------ credential manager

const CRED_TYPE_GENERIC: u32 = 1;
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

/// `CREDENTIALW` (wincred.h), field for field.
#[repr(C)]
struct Credential {
    flags: u32,
    kind: u32,
    target_name: *mut u16,
    comment: *mut u16,
    last_written: [u32; 2],
    blob_size: u32,
    blob: *mut u8,
    persist: u32,
    attribute_count: u32,
    attributes: *mut c_void,
    target_alias: *mut u16,
    user_name: *mut u16,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
    fn CredReadW(target: *const u16, kind: u32, flags: u32, out: *mut *mut Credential) -> i32;
    fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
    fn CredFree(buffer: *const c_void);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Stores `secret` under `target` in the user's Credential Manager (replacing what was there).
pub fn cred_write(target: &str, user: &str, secret: &str) -> bool {
    let mut t = wide(target);
    let mut u = wide(user);
    let bytes = secret.as_bytes();
    let c = Credential {
        flags: 0,
        kind: CRED_TYPE_GENERIC,
        target_name: t.as_mut_ptr(),
        comment: std::ptr::null_mut(),
        last_written: [0, 0],
        blob_size: bytes.len() as u32,
        blob: bytes.as_ptr() as *mut u8,
        persist: CRED_PERSIST_LOCAL_MACHINE,
        attribute_count: 0,
        attributes: std::ptr::null_mut(),
        target_alias: std::ptr::null_mut(),
        user_name: u.as_mut_ptr(),
    };
    unsafe { CredWriteW(&c, 0) != 0 }
}

/// What `cred_write` stored for `target`, or `None` when nothing is there (or it is not text).
pub fn cred_read(target: &str) -> Option<String> {
    let t = wide(target);
    let mut out: *mut Credential = std::ptr::null_mut();
    unsafe {
        if CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) == 0 || out.is_null() {
            return None;
        }
        let c = &*out;
        let secret = if c.blob.is_null() || c.blob_size == 0 {
            None
        } else {
            String::from_utf8(std::slice::from_raw_parts(c.blob, c.blob_size as usize).to_vec()).ok()
        };
        CredFree(out as *const c_void);
        secret
    }
}

/// Removes the entry (true also when there was none).
pub fn cred_delete(target: &str) -> bool {
    let t = wide(target);
    unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 || cred_read(target).is_none() }
}

// ------------------------------------------------------------------ do not disturb

const PUSH: &str = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications";

/// Do Not Disturb as far as the registry reaches: `ToastEnabled` 0 stops the pop-up banners (the notifications still go to the
/// centre). It is the value Settings > Notifications > "Do not disturb" flips; Windows 11's timed focus assist has no stable API.
pub fn set_dnd(on: bool) -> bool {
    let Ok(key) = windows_registry::CURRENT_USER.create(PUSH) else { return false };
    key.set_u32("ToastEnabled", u32::from(!on)).is_ok()
}

pub fn dnd() -> bool {
    windows_registry::CURRENT_USER.open(PUSH).ok().and_then(|k| k.get_u32("ToastEnabled").ok()) == Some(0)
}

// ------------------------------------------------------------------ accent colour

/// "#RRGGBB" or "RRGGBB" as (r, g, b).
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// The value Windows keeps its accent in under `Explorer\Accent` and `DWM\AccentColor`: 0xAABBGGRR, opaque.
pub fn abgr(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | (u32::from(b) << 16) | (u32::from(g) << 8) | u32::from(r)
}

/// Sets the accent colour the way the Settings page's custom colour does for the title bars and the menus, then tells the
/// running programs. (The 32-byte `AccentPalette` is left alone: Windows rebuilds it the next time Settings is used.)
pub fn set_accent(r: u8, g: u8, b: u8) -> bool {
    let value = abgr(r, g, b);
    let argb = 0xC400_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    let mut ok = true;
    match windows_registry::CURRENT_USER.create(r"Software\Microsoft\Windows\DWM") {
        Ok(k) => {
            ok &= k.set_u32("AccentColor", value).is_ok();
            ok &= k.set_u32("ColorizationColor", argb).is_ok();
            ok &= k.set_u32("ColorPrevalence", 1).is_ok();
        }
        Err(_) => ok = false,
    }
    match windows_registry::CURRENT_USER.create(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent") {
        Ok(k) => {
            ok &= k.set_u32("AccentColorMenu", value).is_ok();
            ok &= k.set_u32("StartColorMenu", value).is_ok();
        }
        Err(_) => ok = false,
    }
    unsafe {
        let what = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
    ok
}

// ------------------------------------------------------------------ settings pages

/// Whether `uri` is a `ms-settings:` page address and nothing that could carry a command along (letters, digits and `-:_./?=&`).
pub fn valid_settings_uri(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("ms-settings:") else { return false };
    !rest.is_empty() && rest.len() < 80 && rest.chars().all(|c| c.is_ascii_alphanumeric() || "-:_./?=&".contains(c))
}

/// Opens a Settings page. Explorer takes the address as its one argument, so nothing is interpreted by a shell.
pub fn open_settings_page(uri: &str) -> bool {
    if !valid_settings_uri(uri) {
        return false;
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("explorer.exe").arg(uri).creation_flags(CREATE_NO_WINDOW).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours() {
        assert_eq!(parse_hex("#FF8000"), Some((255, 128, 0)));
        assert_eq!(parse_hex("00ff7f"), Some((0, 255, 127)));
        assert_eq!(parse_hex("#FFF"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        assert_eq!(abgr(0x11, 0x22, 0x33), 0xFF33_2211);
    }

    #[test]
    fn settings_uris_are_only_pages() {
        assert!(valid_settings_uri("ms-settings:nightlight"));
        assert!(valid_settings_uri("ms-settings:network-wifi"));
        assert!(!valid_settings_uri("ms-settings:"));
        assert!(!valid_settings_uri("http://evil"));
        assert!(!valid_settings_uri("ms-settings:x & calc"));
        assert!(!valid_settings_uri("ms-settings:a;b"));
    }
}
