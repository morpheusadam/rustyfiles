//! "Speak selection": copies what is selected in the foreground app (Ctrl+C), puts the clipboard back as it was, and reads the text aloud.
//!
//! Zero cost until called: no thread, no engine. The voice is a hidden PowerShell running `System.Speech` that gets the text on its
//! standard input and exits when done; `stop()` kills it, and so does the next `speak_selection()`. (The WinRT / SAPI bindings are not
//! among the workspace's `windows` features, and no dependency may be added.) Call `speak_selection` from a worker thread that is not
//! the interface thread (it waits up to ~0.5 s for the copy), and after the hotkey's modifier keys are released.

use std::io::Write;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_C, VK_CONTROL,
};

use super::util::{Owner, powershell_with_stdin};
use crate::clipboard::{self, Content};
use crate::fileops::Transfer;

static VOICE: Mutex<Option<Child>> = Mutex::new(None);

const SPEAK_SCRIPT: &str = "[Console]::InputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Speech; \
$t=[Console]::In.ReadToEnd(); if($t.Trim().Length -gt 0){ $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak($t); $s.Dispose() }";

/// What the clipboard held before the copy, so it can be put back.
enum Snapshot {
    Empty,
    Text(String),
    Files(Vec<PathBuf>, Transfer),
    Image { w: u32, h: u32, rgba: Vec<u8> },
}

fn snapshot(owner: &Owner) -> Snapshot {
    if let Ok(Some((files, kind))) = clipboard::get_files(owner.0) {
        return Snapshot::Files(files, kind);
    }
    match clipboard::get_content(owner.0) {
        Ok(Some(Content::Text(t))) => Snapshot::Text(t),
        Ok(Some(Content::Rgba { w, h, rgba })) => Snapshot::Image { w, h, rgba },
        Ok(Some(Content::Png(bytes))) => match image::load_from_memory(&bytes) {
            Ok(img) => {
                let img = img.to_rgba8();
                Snapshot::Image { w: img.width(), h: img.height(), rgba: img.into_raw() }
            }
            Err(_) => Snapshot::Empty,
        },
        _ => Snapshot::Empty,
    }
}

fn restore(owner: &Owner, s: Snapshot) {
    match s {
        Snapshot::Empty => {}
        Snapshot::Text(t) => {
            let _ = set_text(owner, &t);
        }
        Snapshot::Files(files, kind) => {
            let _ = clipboard::set_files(owner.0, &files, kind);
        }
        Snapshot::Image { w, h, rgba } => {
            if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                let mut png = Vec::new();
                if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() {
                    let _ = clipboard::set_image(owner.0, w, h, img.as_raw(), &png);
                }
            }
        }
    }
}

/// Puts plain text on the clipboard.
fn set_text(owner: &Owner, text: &str) -> anyhow::Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        OpenClipboard(Some(owner.0))?;
        let r = (|| -> anyhow::Result<()> {
            EmptyClipboard()?;
            let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)?;
            let p = GlobalLock(h) as *mut u16;
            anyhow::ensure!(!p.is_null(), "GlobalLock failed");
            std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
            let _ = GlobalUnlock(h);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(h.0)))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send_ctrl_c() -> bool {
    let inputs = [key(VK_CONTROL, false), key(VK_C, false), key(VK_C, true), key(VK_CONTROL, true)];
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

/// The selected text, or `None` when nothing was selected (the clipboard did not change). The clipboard is put back either way.
pub fn read_selection() -> anyhow::Result<Option<String>> {
    let owner = Owner::new()?;
    let before = snapshot(&owner);
    let seq = clipboard::sequence();
    anyhow::ensure!(send_ctrl_c(), "SendInput failed");
    let start = Instant::now();
    while clipboard::sequence() == seq && start.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if clipboard::sequence() == seq {
        return Ok(None);
    }
    let text = match clipboard::get_content(owner.0) {
        Ok(Some(Content::Text(t))) if !t.trim().is_empty() => Some(t),
        _ => None,
    };
    restore(&owner, before);
    Ok(text)
}

/// Reads the selected text aloud (stopping any earlier reading). Returns false when nothing was selected.
pub fn speak_selection() -> anyhow::Result<bool> {
    let Some(text) = read_selection()? else { return Ok(false) };
    speak(&text)?;
    Ok(true)
}

/// Reads a text aloud, stopping any earlier reading. Returns at once; the voice runs in its own process.
pub fn speak(text: &str) -> anyhow::Result<()> {
    stop();
    let mut child = powershell_with_stdin(SPEAK_SCRIPT)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    *VOICE.lock().map_err(|_| anyhow::anyhow!("voice lock"))? = Some(child);
    Ok(())
}

/// Stops the reading, if any. The engine is gone with its process.
pub fn stop() {
    if let Ok(mut g) = VOICE.lock() {
        if let Some(mut c) = g.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Whether a reading is still going.
pub fn is_speaking() -> bool {
    VOICE.lock().ok().and_then(|mut g| g.as_mut().map(|c| matches!(c.try_wait(), Ok(None)))).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_speaking_at_start_and_stop_is_harmless() {
        assert!(!is_speaking());
        stop();
        assert!(!is_speaking());
    }

    #[test]
    fn the_script_reads_stdin_in_utf8() {
        assert!(SPEAK_SCRIPT.contains("InputEncoding"));
        assert!(SPEAK_SCRIPT.contains("ReadToEnd"));
    }
}
