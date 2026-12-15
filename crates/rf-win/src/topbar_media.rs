//! The top bar's "now playing": the title and artist of the system's current media session (WinRT
//! `GlobalSystemMediaTransportControlsSessionManager`, the one the volume flyout and the media keys use) and the three transport
//! buttons. A small thread reads the session every 1.5 s, only while the bar keeps asking (`now`); `previous`, `toggle` and `next`
//! each run on a thread of their own, because WinRT calls wait.

use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager, GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

const IDLE_AFTER: Duration = Duration::from_secs(8);
const POLL: Duration = Duration::from_millis(1500);

/// What is playing (or paused) now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

impl Now {
    /// "Title – Artist" (just the title when there is no artist), shortened to `max` characters with an ellipsis.
    pub fn label(&self, max: usize) -> String {
        shorten(&self.full(), max)
    }

    /// The whole line, for a tooltip.
    pub fn full(&self) -> String {
        match (self.title.trim(), self.artist.trim()) {
            (t, "") => t.to_string(),
            ("", a) => a.to_string(),
            (t, a) => format!("{t} \u{2013} {a}"),
        }
    }
}

/// `text` cut to `max` characters, the last one an ellipsis when something was cut.
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.truncate(out.trim_end().len());
    out.push('\u{2026}');
    out
}

static STATE: Mutex<Option<Now>> = Mutex::new(None);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static START: Once = Once::new();

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn manager() -> Option<GlobalSystemMediaTransportControlsSessionManager> {
    GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.join().ok()
}

/// The current session as the bar shows it: none when nothing is open, or it is stopped, or it has no name.
fn read(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Option<Now> {
    let session = mgr.GetCurrentSession().ok()?;
    let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    if !playing && status != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
        return None;
    }
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    if title.trim().is_empty() && artist.trim().is_empty() {
        return None;
    }
    Some(Now { title, artist, playing })
}

fn poll_loop() {
    crate::sysstatus::init_mta();
    let mut mgr = None;
    loop {
        if lock(&ASKED).is_some_and(|t| t.elapsed() < IDLE_AFTER) {
            if mgr.is_none() {
                mgr = manager();
            }
            let now = mgr.as_ref().and_then(read);
            *lock(&STATE) = now;
        } else {
            *lock(&STATE) = None;
        }
        std::thread::sleep(POLL);
    }
}

/// The latest reading (None: nothing is playing). Asking keeps the reader awake; the bar calls this once a second while the widget
/// is shown. Never blocks.
pub fn now() -> Option<Now> {
    *lock(&ASKED) = Some(Instant::now());
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("topbar-media".into()).spawn(poll_loop);
    });
    cached()
}

/// What is known now, without waking the reader (what the bar draws).
pub fn cached() -> Option<Now> {
    lock(&STATE).clone()
}

fn transport(act: fn(&GlobalSystemMediaTransportControlsSession)) {
    let _ = std::thread::Builder::new().name("topbar-media-key".into()).spawn(move || {
        crate::sysstatus::init_mta();
        let Some(session) = manager().and_then(|m| m.GetCurrentSession().ok()) else { return };
        act(&session);
        // (the title or the state changes a moment later: show it quickly, not after the next sleep)
        std::thread::sleep(Duration::from_millis(400));
        if let Some(mgr) = manager() {
            *lock(&STATE) = read(&mgr);
        }
    });
}

pub fn previous() {
    transport(|s| {
        let _ = s.TrySkipPreviousAsync();
    });
}

pub fn toggle() {
    transport(|s| {
        let _ = s.TryTogglePlayPauseAsync();
    });
}

pub fn next() {
    transport(|s| {
        let _ = s.TrySkipNextAsync();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(title: &str, artist: &str) -> Now {
        Now { title: title.into(), artist: artist.into(), playing: true }
    }

    #[test]
    fn the_label_joins_title_and_artist_with_an_en_dash() {
        assert_eq!(now("Song", "Band").label(28), "Song \u{2013} Band");
        assert_eq!(now("Song", "").label(28), "Song");
        assert_eq!(now("", "Band").label(28), "Band");
    }

    #[test]
    fn a_long_label_is_cut_to_the_width_with_an_ellipsis() {
        let l = now("A very long title that goes on", "Some Artist").label(28);
        assert_eq!(l.chars().count(), 28);
        assert!(l.ends_with('\u{2026}'));
        assert_eq!(shorten("short", 28), "short");
    }
}
