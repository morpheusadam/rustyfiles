//! A single question the top bar's notification Center needs answered: is the left mouse button down right now?
//!
//! The Center is shown without taking focus (so the app the user was in keeps it), which means it never hears a "lost focus"
//! event. Instead the bar polls this together with the cursor position and closes the Center when the button goes down outside it.

use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};

/// True while the left mouse button is held (the physical button, not the swapped "primary" one: a click anywhere counts).
pub fn left_button_down() -> bool {
    // SAFETY: GetAsyncKeyState only reads the keyboard/mouse state and has no preconditions.
    let state = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) };
    (state as u16) & 0x8000 != 0
}

// ---- The banner sound ----
//
// Apple's notification sounds are not ours to ship, so the default chime is made here: three soft bell notes, built once as a small
// WAV in memory (about 24 KB) and handed to PlaySound, which plays it on its own thread. Nothing waits for the sound.

use std::sync::OnceLock;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT};
use windows::core::{PCWSTR, w};

const RATE: u32 = 22_050;
const CHIME_SECS: f32 = 0.65;

/// The chime as 16-bit mono samples: a soft rising tri-tone (E6, G6, C7, 105 ms apart), each note a sine with two quiet overtones
/// and a quick decay.
fn chime_samples() -> Vec<i16> {
    const NOTES: [(f32, f32); 3] = [(0.0, 1318.5), (0.105, 1568.0), (0.21, 2093.0)];
    let total = (CHIME_SECS * RATE as f32) as usize;
    let mut mix = vec![0f32; total];
    for (start, freq) in NOTES {
        let first = (start * RATE as f32) as usize;
        for (i, out) in mix.iter_mut().enumerate().skip(first) {
            let t = (i - first) as f32 / RATE as f32;
            // A 4 ms fade-in keeps the first sample from clicking; the decay gives the bell its ring.
            let env = (t / 0.004).min(1.0) * (-t * 7.0).exp();
            let w = std::f32::consts::TAU * freq * t;
            *out += (w.sin() + 0.35 * (2.0 * w).sin() + 0.12 * (3.0 * w).sin()) * env * 0.27;
        }
    }
    // The last 20 ms fade to zero so the sound ends without a click.
    let fade = (0.02 * RATE as f32) as usize;
    mix.iter()
        .enumerate()
        .map(|(i, v)| {
            let left = total - i;
            let gain = if left < fade { left as f32 / fade as f32 } else { 1.0 };
            ((v * gain).clamp(-0.9, 0.9) * i16::MAX as f32) as i16
        })
        .collect()
}

/// The chime as a complete WAV file (PCM, mono, 16-bit).
pub fn chime_wav() -> Vec<u8> {
    let samples = chime_samples();
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Plays the built-in chime without waiting for it to end.
pub fn play_chime() {
    // PlaySound reads the buffer while it plays, after this call has returned: it has to live for the whole run.
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let wav = WAV.get_or_init(chime_wav);
    // SAFETY: with SND_MEMORY the "name" is a pointer to a WAV image; `wav` is 'static and the flags ask for no ownership of it.
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Plays the sound Windows has set for its notifications.
pub fn play_windows_default() {
    // SAFETY: a plain alias name from a literal.
    unsafe {
        let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Plays a WAV file without waiting for it. False when the path is not a readable file (the caller then falls back to the chime).
pub fn play_file(path: &str) -> bool {
    if !std::path::Path::new(path).is_file() {
        return false;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated path; with SND_ASYNC | SND_FILENAME PlaySound copies the name before it returns.
    unsafe { PlaySoundW(PCWSTR(wide.as_ptr()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT).as_bool() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chime_is_a_small_valid_wav() {
        let wav = chime_wav();
        assert!(wav.len() < 30_000, "the embedded chime must stay small");
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(wav.len(), 44 + data_len);
        let riff = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff, wav.len() - 8);
        // It rings (not silence) and never clips.
        let peak = wav[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
        assert!(peak > 3000 && peak < 30_000);
    }
}
