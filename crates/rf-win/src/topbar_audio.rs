//! The top bar's volume reading: the default output device's level and mute (Core Audio `IAudioEndpointVolume`), kept fresh by a
//! small thread that only works while the bar keeps asking (`now`). The clicks (`toggle_mute`, `wheel`) change the cached picture at
//! once, so the bar answers without waiting for Windows, and then write the real value on a thread of their own.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

/// How much one wheel notch moves the level, in percent.
pub const WHEEL_STEP: i32 = 2;
/// The reader sleeps when nobody asked for this long.
const IDLE_AFTER: Duration = Duration::from_secs(6);
const POLL: Duration = Duration::from_millis(1000);

/// The default output device as the bar shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// 0..=100.
    pub percent: u8,
    pub muted: bool,
    /// The device's name (the tooltip).
    pub device: String,
}

impl Volume {
    /// A Segoe Fluent Icons glyph for the level: muted, silent, low, medium, loud.
    pub fn glyph(&self) -> &'static str {
        if self.muted {
            "\u{E74F}"
        } else if self.percent == 0 {
            "\u{E992}"
        } else if self.percent < 34 {
            "\u{E993}"
        } else if self.percent < 67 {
            "\u{E994}"
        } else {
            "\u{E995}"
        }
    }
}

static STATE: Mutex<Option<Volume>> = Mutex::new(None);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static START: Once = Once::new();
/// One write at a time, so quick wheel notches land in the order they came.
static WRITE: Mutex<()> = Mutex::new(());
static REST: Mutex<f32> = Mutex::new(0.0);
static SYNC_NOW: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The default output device's volume interface and its name; none when the PC has no output.
fn endpoint() -> Option<(IAudioEndpointVolume, String)> {
    crate::sysstatus::init_mta();
    // SAFETY: plain COM getters; the interfaces are used on this thread only.
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        let name = crate::sysstatus::audio::friendly_name(&dev).unwrap_or_default();
        Some((ep, name))
    }
}

fn read() -> Option<Volume> {
    let (ep, device) = endpoint()?;
    // SAFETY: plain getters.
    unsafe {
        let level = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        Some(Volume { percent: (level * 100.0).round().clamp(0.0, 100.0) as u8, muted, device })
    }
}

fn poll_loop() {
    loop {
        let asked = lock(&ASKED).is_some_and(|t| t.elapsed() < IDLE_AFTER);
        if asked && WRITE.try_lock().is_ok() {
            let v = read();
            *lock(&STATE) = v;
        }
        // (sleep in small steps so a click's refresh is not left waiting a whole second)
        let until = Instant::now() + POLL;
        while Instant::now() < until && !SYNC_NOW.swap(false, Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The latest reading (None: no output device, or not read yet). Asking keeps the reader awake; the bar calls this once a second
/// while the volume widget is shown. Never blocks.
pub fn now() -> Option<Volume> {
    *lock(&ASKED) = Some(Instant::now());
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("topbar-volume".into()).spawn(poll_loop);
    });
    cached()
}

/// What is known now, without waking the reader (what the bar draws).
pub fn cached() -> Option<Volume> {
    lock(&STATE).clone()
}

fn write(f: impl FnOnce(&IAudioEndpointVolume) + Send + 'static) {
    let _ = std::thread::Builder::new().name("topbar-volume-set".into()).spawn(move || {
        let _w = lock(&WRITE);
        if let Some((ep, _)) = endpoint() {
            f(&ep);
        }
        SYNC_NOW.store(true, Ordering::Relaxed);
    });
}

/// A click: mute, or unmute.
pub fn toggle_mute() {
    let mut s = lock(&STATE);
    let Some(v) = s.as_mut() else { return };
    v.muted = !v.muted;
    let muted = v.muted;
    drop(s);
    // SAFETY: a plain setter (a null context: no one needs to know who changed it).
    write(move |ep| unsafe {
        let _ = ep.SetMute(muted, std::ptr::null());
    });
}

/// The whole notches in a wheel turn (`lines`: what the toolkit reports), keeping the part of a notch a touchpad leaves over.
pub fn notches(lines: f32) -> i32 {
    crate::appvolume::take_notches(&mut lock(&REST), crate::appvolume::notches_of_lines(lines, crate::appvolume::wheel_lines()))
}

/// The wheel turned `notches` (up is positive): the level moves `WHEEL_STEP` percent a notch. Raising it also unmutes, as Windows'
/// own slider does.
pub fn step(notches: i32) {
    if notches == 0 {
        return;
    }
    let mut s = lock(&STATE);
    let Some(v) = s.as_mut() else { return };
    let target = (i32::from(v.percent) + notches * WHEEL_STEP).clamp(0, 100) as u8;
    v.percent = target;
    let unmute = notches > 0 && v.muted;
    if unmute {
        v.muted = false;
    }
    drop(s);
    // SAFETY: plain setters (null context).
    write(move |ep| unsafe {
        let _ = ep.SetMasterVolumeLevelScalar(f32::from(target) / 100.0, std::ptr::null());
        if unmute {
            let _ = ep.SetMute(false, std::ptr::null());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glyph_follows_the_level_and_the_mute() {
        let v = |percent, muted| Volume { percent, muted, device: String::new() }.glyph();
        assert_eq!(v(50, true), "\u{E74F}");
        assert_eq!(v(0, false), "\u{E992}");
        assert_eq!(v(10, false), "\u{E993}");
        assert_eq!(v(50, false), "\u{E994}");
        assert_eq!(v(90, false), "\u{E995}");
    }
}
