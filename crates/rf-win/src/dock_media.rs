//! What the program of a dock icon plays now, and the clicks that steer it (the media card of the dock's hover preview).
//!
//! READS: the system's media sessions (GSMTC), the one whose `SourceAppUserModelId` belongs to the icon. Only while somebody asks:
//! [`watch`] is called by the preview about every 100 ms while the pointer is on an icon, and the reading thread (one reading a second)
//! ends when the calls stop for [`IDLE`]; nothing runs while no icon is hovered, and no session manager is kept.
//! WRITES: [`control`] is a click on previous, play / pause or next, sent to that program's session only.
//!
//! Which program an id belongs to is told by [`matches`] (pure): the id of a session is a classic exe name (`Spotify.exe`), a package id
//! (`SpotifyAB.SpotifyMusic_...!Spotify`) or a browser's name; the icon is told by its key and the exe names of its windows.
//! A program whose session id is an opaque hash (Firefox) cannot be told from the icon, and gets no card.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use crate::sysstatus::init_mta;
use crate::sysstatus::media::{ART_PX, Artwork, decode_artwork, id_of, manager, stream_bytes};

/// How long the reading thread goes on after the last [`watch`].
const IDLE: Duration = Duration::from_secs(4);
/// The time between two readings.
const EVERY: Duration = Duration::from_millis(1000);
/// How often a track that has no picture yet is asked for it again (Windows fills the thumbnail in after the title).
const ART_TRIES: u32 = 4;

/// Which program an icon stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The icon's key: a lowercase AppUserModelID, a program path or a process name.
    pub key: String,
    /// The exe names (lowercase, without `.exe`) of the icon's windows.
    pub exes: Vec<String>,
}

impl Target {
    /// The target of the icon with `key` whose windows belong to the processes `pids`.
    pub fn new(key: &str, pids: &[u32]) -> Self {
        let mut exes: Vec<String> = Vec::new();
        for pid in pids {
            if let Some(e) = exe_stem(*pid).filter(|e| e != "applicationframehost" && !exes.contains(e)) {
                exes.push(e);
            }
        }
        Self { key: key.to_ascii_lowercase(), exes }
    }
}

/// What a program plays.
#[derive(Clone, Debug)]
pub struct Track {
    /// The session's own id: what [`control`] is addressed to.
    pub source: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_toggle: bool,
    pub art: Option<Arc<Artwork>>,
}

impl Track {
    /// Whether the card would look the same for `other`.
    pub fn same_as(&self, other: &Track) -> bool {
        let art = match (&self.art, &other.art) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        art && self.source == other.source
            && self.title == other.title
            && self.artist == other.artist
            && self.playing == other.playing
            && (self.can_previous, self.can_next, self.can_toggle) == (other.can_previous, other.can_next, other.can_toggle)
    }
}

/// A click on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Previous,
    Toggle,
    Next,
}

/// `Spotify.exe` -> `spotify`: lowercase, without `.exe`.
fn norm(s: &str) -> String {
    let s = s.trim().to_ascii_lowercase();
    s.strip_suffix(".exe").map(str::to_string).unwrap_or(s)
}

/// The file name of a path without its extension (`c:\a\b\spotify.exe` -> `spotify`); the text itself when it is no path.
fn file_stem(s: &str) -> String {
    let name = s.rsplit(['\\', '/']).next().unwrap_or(s);
    norm(name)
}

/// Whether the media session `source` (its AppUserModelID) is the program of `t`.
pub fn matches(source: &str, t: &Target) -> bool {
    let s = norm(source);
    if s.is_empty() {
        return false;
    }
    let key = t.key.to_ascii_lowercase();
    if s == norm(&key) || s == file_stem(&key) {
        return true;
    }
    // a package id says its program after the `!` (`...!spotify`)
    let tail = s.rsplit('!').next().unwrap_or(&s);
    if t.exes.iter().any(|e| *e == s || *e == tail) {
        return true;
    }
    // a name that holds the exe name (`spotifyab.spotifymusic_...!spotify` holds `spotify`); short names are too likely to hit by chance
    t.exes.iter().any(|e| e.len() >= 4 && s.contains(e.as_str()))
}

/// The exe name of process `pid`, lowercase and without `.exe`.
fn exe_stem(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| file_stem(&String::from_utf16_lossy(&buf[..n as usize])))
    }
}

struct Shared {
    target: Option<Target>,
    asked: Instant,
    track: Option<Track>,
    running: bool,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Shared { target: None, asked: Instant::now(), track: None, running: false }))
}

/// Asks the reading thread to read again now (after a click).
static WAKE: AtomicBool = AtomicBool::new(false);
static ART_ID: AtomicU64 = AtomicU64::new(1);

/// Says that `target`'s program is looked at now, and gives what was read of it last (`None` while nothing plays, or before the first reading).
/// Starts the reading thread when it is not running.
pub fn watch(target: &Target) -> Option<Track> {
    let mut s = shared().lock();
    s.asked = Instant::now();
    if s.target.as_ref() != Some(target) {
        s.target = Some(target.clone());
        s.track = None;
    }
    if !s.running {
        s.running = true;
        WAKE.store(false, Ordering::Relaxed);
        if std::thread::Builder::new().name("dock-media".into()).spawn(reader).is_err() {
            s.running = false;
        }
    }
    s.track.clone()
}

/// The last reading, without asking for a new one.
pub fn cached() -> Option<Track> {
    shared().lock().track.clone()
}

/// The pointer left: forgets what was read (the thread ends by itself).
pub fn stop() {
    let mut s = shared().lock();
    s.target = None;
    s.track = None;
}

/// Sends a click to the session `source`. Does not block.
pub fn control(source: &str, cmd: Cmd) {
    let source = source.to_string();
    let _ = std::thread::Builder::new().name("dock-media-cmd".into()).spawn(move || {
        init_mta();
        let Some(mgr) = manager() else { return };
        let Some(session) = mgr.GetSessions().ok().and_then(|v| v.into_iter().find(|s| id_of(s) == source)) else { return };
        // (the answer is a bool: a program may refuse; the next reading says what happened)
        let _ = match cmd {
            Cmd::Previous => session.TrySkipPreviousAsync(),
            Cmd::Toggle => session.TryTogglePlayPauseAsync(),
            Cmd::Next => session.TrySkipNextAsync(),
        };
        std::thread::sleep(Duration::from_millis(350));
        WAKE.store(true, Ordering::Relaxed);
    });
}

/// The picture of the last track, so that the thumbnail is not decoded again at every reading.
#[derive(Default)]
struct ArtCache {
    key: (String, String, String),
    art: Option<Arc<Artwork>>,
    tries: u32,
}

fn reader() {
    init_mta();
    let mgr = manager();
    let mut cache = ArtCache::default();
    loop {
        let target = {
            let mut s = shared().lock();
            match s.target.clone() {
                Some(t) if s.asked.elapsed() < IDLE => Some(t),
                _ => {
                    s.running = false;
                    s.target = None;
                    s.track = None;
                    None
                }
            }
        };
        let Some(target) = target else { return };
        let track = mgr.as_ref().and_then(|m| read(m, &target, &mut cache));
        {
            let mut s = shared().lock();
            // the pointer may have moved to another icon while this was read
            if s.target.as_ref() == Some(&target) {
                s.track = track;
            }
        }
        let until = Instant::now() + EVERY;
        while Instant::now() < until {
            if WAKE.swap(false, Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// What the program of `t` plays: its session that plays, else one that is paused; `None` for a program with neither.
fn read(mgr: &Manager, t: &Target, cache: &mut ArtCache) -> Option<Track> {
    let mut best: Option<(Session, bool)> = None;
    for s in mgr.GetSessions().ok()? {
        if !matches(&id_of(&s), t) {
            continue;
        }
        let status = s.GetPlaybackInfo().ok().and_then(|i| i.PlaybackStatus().ok());
        let playing = status == Some(Status::Playing);
        if !playing && status != Some(Status::Paused) {
            continue;
        }
        if best.as_ref().is_none_or(|(_, was)| playing && !*was) {
            best = Some((s, playing));
        }
    }
    let (session, playing) = best?;
    let source = id_of(&session);
    let props = session.TryGetMediaPropertiesAsync().ok().and_then(|op| op.join().ok())?;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    if title.is_empty() && artist.is_empty() {
        return None;
    }
    let key = (source.clone(), title.clone(), artist.clone());
    if cache.key != key {
        *cache = ArtCache { key, art: None, tries: 0 };
    }
    if cache.art.is_none() && cache.tries < ART_TRIES {
        cache.tries += 1;
        cache.art = props
            .Thumbnail()
            .ok()
            .and_then(|t| stream_bytes(&t))
            .and_then(|b| decode_artwork(&b, ART_PX, ART_ID.fetch_add(1, Ordering::Relaxed)))
            .map(Arc::new);
    }
    let controls = session.GetPlaybackInfo().ok().and_then(|i| i.Controls().ok());
    let flag = |f: fn(&windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls) -> windows::core::Result<bool>| {
        controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
    };
    Some(Track {
        source,
        title,
        artist,
        playing,
        can_previous: flag(|c| c.IsPreviousEnabled()),
        can_next: flag(|c| c.IsNextEnabled()),
        can_toggle: flag(|c| c.IsPlayPauseToggleEnabled()) || flag(|c| c.IsPlayEnabled()) || flag(|c| c.IsPauseEnabled()),
        art: cache.art.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(key: &str, exes: &[&str]) -> Target {
        Target { key: key.into(), exes: exes.iter().map(|e| e.to_string()).collect() }
    }

    #[test]
    fn a_session_is_told_from_its_icon_by_name_package_or_exe() {
        let spotify = target(r"c:\users\a\appdata\roaming\spotify\spotify.exe", &["spotify"]);
        assert!(matches("Spotify.exe", &spotify));
        assert!(matches("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", &spotify));
        assert!(!matches("chrome.exe", &spotify));
        // a packaged icon whose key is the package id
        let store = target("spotifyab.spotifymusic_zpdnekdrzrea0!spotify", &[]);
        assert!(matches("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", &store));
        // a browser: the session says `Chrome` or `chrome.exe`, the windows are chrome.exe
        let chrome = target("chrome", &["chrome"]);
        assert!(matches("Chrome", &chrome));
        assert!(matches("chrome.exe", &chrome));
        assert!(!matches("msedge.exe", &chrome));
    }

    #[test]
    fn short_exe_names_do_not_match_by_chance_and_nothing_matches_an_empty_id() {
        let t = target("vlc", &["vlc"]);
        assert!(matches("vlc.exe", &t), "the whole name still matches");
        assert!(!matches("evlc_player", &t), "three letters are too few to be found inside another name");
        assert!(!matches("", &t));
        assert!(!matches("   ", &target("", &[])));
    }

    #[test]
    fn a_track_is_the_same_while_nothing_on_the_card_changes() {
        let a = Track { source: "x".into(), title: "t".into(), artist: "a".into(), playing: true, can_previous: true, can_next: true, can_toggle: true, art: None };
        let mut b = a.clone();
        assert!(a.same_as(&b));
        b.playing = false;
        assert!(!a.same_as(&b));
    }
}
