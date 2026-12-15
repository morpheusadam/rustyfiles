//! The notification model of the top bar: what the banners show and what the Center lists. No drawing and no Windows calls here, so
//! all of it can be tested.
//!
//! Two sources feed it. The Windows listener (a snapshot of the notification list now and then) and `rustyfiles.exe --notify
//! "title|body|app"`, which reaches the bar through its pipe. Texts belong to the user: nothing here prints them, and the debug
//! output of an [`Item`] only counts characters.

use std::collections::HashSet;
use std::fmt;

use rf_win::toasts::{Access, MAX_BODY, MAX_TITLE, Snapshot};

/// The most notifications the Center keeps; the oldest go first.
pub const MAX_ITEMS: usize = 50;
/// How many banner rows are drawn at once; the rest collapse into a "+N" pill.
pub const MAX_BANNER_ROWS: usize = 3;
/// How many banners wait at all. More than this and the oldest are dropped from the banners (the Center still has them).
const MAX_BANNERS: usize = 12;
/// How long a banner stays, milliseconds.
pub const BANNER_MS: i64 = 5_000;
/// The name shown for a notification sent with `--notify` and no app.
pub const OWN_APP: &str = "rustyfiles";

/// One notification.
#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    /// Ours, never reused: what the views and the banners point at.
    pub key: u64,
    /// The AppUserModelID of the source program; empty for `--notify` (and when Windows would not say).
    pub app_id: String,
    /// The program's name for people.
    pub app: String,
    pub title: String,
    pub body: String,
    /// When it arrived, unix seconds.
    pub at: i64,
    /// Windows' number of it, when it came from the Windows list.
    pub win_id: Option<u32>,
    pub read: bool,
}

impl fmt::Debug for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Item #{} (title {} chars, body {} chars)", self.key, self.title.chars().count(), self.body.chars().count())
    }
}

/// A banner on screen: the item it shows and how long it still has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Banner {
    pub key: u64,
    pub ms_left: i64,
}

/// The items of one program, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// What tells the groups apart: the app id, or the lower-cased name when there is no id.
    pub id: String,
    pub app_id: String,
    pub app: String,
    pub items: Vec<Item>,
    pub unread: usize,
}

#[derive(Default)]
pub struct Model {
    /// Newest first.
    pub items: Vec<Item>,
    /// Newest first.
    pub banners: Vec<Banner>,
    pub dnd: bool,
    /// The master switch: with it off nothing is bannered.
    pub banners_on: bool,
    pub center_open: bool,
    /// What the last Windows reading said about access; `None` before the first one.
    pub access: Option<Access>,
    /// Windows' list can be removed from (the last reading did not refuse it).
    pub remove_ok: bool,
    next_key: u64,
    /// Windows ids the user dismissed here: Windows may keep them in its own list (removing is best effort), so they stay hidden
    /// until they have left the list.
    hidden: HashSet<u32>,
    /// Windows ids already turned into items.
    seen: HashSet<u32>,
    /// The first reading is the notifications that were already there: they are listed (as read) and never bannered.
    baseline_done: bool,
}

impl Model {
    fn push(&mut self, mut item: Item, banner: bool) -> u64 {
        self.next_key += 1;
        item.key = self.next_key;
        item.read = self.center_open || item.read;
        let key = item.key;
        self.items.insert(0, item);
        self.items.truncate(MAX_ITEMS);
        if banner && self.banners_on && !self.dnd {
            self.banners.insert(0, Banner { key, ms_left: BANNER_MS });
            self.banners.truncate(MAX_BANNERS);
        }
        let keys: HashSet<u64> = self.items.iter().map(|i| i.key).collect();
        self.banners.retain(|b| keys.contains(&b.key));
        key
    }

    /// A notification from `--notify`.
    pub fn add_own(&mut self, title: &str, body: &str, app: &str, now: i64) -> u64 {
        let app = if app.trim().is_empty() { OWN_APP.to_string() } else { app.trim().to_string() };
        self.push(Item { key: 0, app_id: String::new(), app, title: title.to_string(), body: body.to_string(), at: now, win_id: None, read: false }, true)
    }

    /// Takes a Windows reading in. True when anything the views show changed.
    pub fn apply_snapshot(&mut self, snap: &Snapshot, now: i64) -> bool {
        let mut changed = self.access != Some(snap.access) || self.remove_ok == snap.remove_refused;
        self.access = Some(snap.access);
        self.remove_ok = !snap.remove_refused;
        if !snap.access.may_read() {
            // Without access the list is unknown: keep only what is ours.
            let before = self.items.len();
            self.items.retain(|i| i.win_id.is_none());
            self.forget_dead_banners();
            self.hidden.clear();
            self.seen.clear();
            return changed || before != self.items.len();
        }
        let present: HashSet<u32> = snap.toasts.iter().map(|t| t.id).collect();
        self.hidden.retain(|id| present.contains(id));
        self.seen.retain(|id| present.contains(id));
        let before = self.items.len();
        self.items.retain(|i| i.win_id.is_none_or(|id| present.contains(&id)));
        if self.items.len() != before {
            changed = true;
            self.forget_dead_banners();
        }
        let mut fresh: Vec<&rf_win::toasts::Toast> = snap.toasts.iter().filter(|t| !self.seen.contains(&t.id)).collect();
        // Oldest first, so that pushing to the front leaves the newest on top.
        fresh.sort_by_key(|t| t.created);
        let announce = self.baseline_done;
        for t in fresh {
            self.seen.insert(t.id);
            if self.hidden.contains(&t.id) {
                continue;
            }
            let item = Item {
                key: 0,
                app_id: t.app_id.clone(),
                app: if t.app.trim().is_empty() { String::new() } else { t.app.clone() },
                title: cap(&t.title, MAX_TITLE),
                body: cap(&t.body, MAX_BODY),
                at: if t.created > 0 { t.created } else { now },
                win_id: Some(t.id),
                read: !announce,
            };
            self.push(item, announce);
            changed = true;
        }
        self.baseline_done = true;
        changed
    }

    fn forget_dead_banners(&mut self) {
        let keys: HashSet<u64> = self.items.iter().map(|i| i.key).collect();
        self.banners.retain(|b| keys.contains(&b.key));
    }

    /// Removes one notification everywhere. Returns the Windows id to ask Windows to remove, if it has one.
    pub fn dismiss_item(&mut self, key: u64) -> Option<u32> {
        let pos = self.items.iter().position(|i| i.key == key)?;
        let item = self.items.remove(pos);
        self.banners.retain(|b| b.key != key);
        item.win_id.inspect(|id| {
            self.hidden.insert(*id);
        })
    }

    /// Removes every notification of one group. Returns the Windows ids to remove.
    pub fn clear_group(&mut self, group_id: &str) -> Vec<u32> {
        let keys: Vec<u64> = self.items.iter().filter(|i| group_id_of(i) == group_id).map(|i| i.key).collect();
        keys.into_iter().filter_map(|k| self.dismiss_item(k)).collect()
    }

    pub fn clear_all(&mut self) -> Vec<u32> {
        let keys: Vec<u64> = self.items.iter().map(|i| i.key).collect();
        keys.into_iter().filter_map(|k| self.dismiss_item(k)).collect()
    }

    /// Takes the banners off the screen (the notifications stay in the Center).
    pub fn dismiss_banners(&mut self) {
        self.banners.clear();
    }

    /// Lets time pass for the banners that are on screen (the first rows; the "+N" ones wait). `hovered` stops the clock.
    /// True when a banner left.
    pub fn tick(&mut self, ms: i64, hovered: bool) -> bool {
        if hovered || ms <= 0 {
            return false;
        }
        let before = self.banners.len();
        for b in self.banners.iter_mut().take(MAX_BANNER_ROWS) {
            b.ms_left -= ms;
        }
        self.banners.retain(|b| b.ms_left > 0);
        self.banners.len() != before
    }

    pub fn unread(&self) -> usize {
        self.items.iter().filter(|i| !i.read).count()
    }

    pub fn mark_all_read(&mut self) {
        for i in &mut self.items {
            i.read = true;
        }
    }

    pub fn item(&self, key: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.key == key)
    }

    /// The banner rows to draw and how many more are waiting.
    pub fn banner_rows(&self) -> (Vec<Item>, usize) {
        let rows: Vec<Item> = self.banners.iter().take(MAX_BANNER_ROWS).filter_map(|b| self.item(b.key).cloned()).collect();
        (rows, self.banners.len().saturating_sub(MAX_BANNER_ROWS))
    }

    /// The Center's groups, the one with the newest notification first.
    pub fn groups(&self) -> Vec<Group> {
        let mut out: Vec<Group> = Vec::new();
        for item in &self.items {
            let id = group_id_of(item);
            let g = match out.iter().position(|g| g.id == id) {
                Some(p) => &mut out[p],
                None => {
                    out.push(Group { id, app_id: item.app_id.clone(), app: item.app.clone(), items: Vec::new(), unread: 0 });
                    out.last_mut().expect("just pushed")
                }
            };
            if g.app.is_empty() {
                g.app = item.app.clone();
            }
            if !item.read {
                g.unread += 1;
            }
            g.items.push(item.clone());
        }
        out
    }
}

/// What groups an item: its app id, else its name.
pub fn group_id_of(item: &Item) -> String {
    if item.app_id.trim().is_empty() { item.app.trim().to_lowercase() } else { item.app_id.trim().to_lowercase() }
}

fn cap(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ------------------------------------------------------------------ age

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    Now,
    Minutes(u32),
    Hours(u32),
    Yesterday,
    /// Older than that: nothing is written.
    Old,
}

pub fn age(at: i64, now: i64) -> Age {
    let secs = now - at;
    if secs < 60 {
        Age::Now
    } else if secs < 3_600 {
        Age::Minutes((secs / 60) as u32)
    } else if secs < 86_400 {
        Age::Hours((secs / 3_600) as u32)
    } else if secs < 2 * 86_400 {
        Age::Yesterday
    } else {
        Age::Old
    }
}

// ------------------------------------------------------------------ `--notify`

/// The word that starts a notification line on the bar's pipe.
pub const LINE_TAG: &str = "notify";

/// Tabs and line breaks carry the fields on the pipe, so they cannot be in them.
fn clean(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    cap(flat.trim(), max)
}

/// `notify<TAB>title<TAB>body<TAB>app`.
pub fn encode(title: &str, body: &str, app: &str) -> String {
    format!("{LINE_TAG}\t{}\t{}\t{}", clean(title, MAX_TITLE), clean(body, MAX_BODY), clean(app, 80))
}

/// The three fields of a line made by [`encode`]; `None` for any other line or an empty title and body.
pub fn parse(line: &str) -> Option<(String, String, String)> {
    let mut parts = line.splitn(4, '\t');
    if parts.next()? != LINE_TAG {
        return None;
    }
    let title = clean(parts.next()?, MAX_TITLE);
    let body = clean(parts.next().unwrap_or(""), MAX_BODY);
    let app = clean(parts.next().unwrap_or(""), 80);
    if title.is_empty() && body.is_empty() { None } else { Some((title, body, app)) }
}

/// `rustyfiles.exe --notify "title|body|app"`: hands the notification to the running bar and returns the exit code. The bar being
/// off (or its switch being off) is not an error the caller can fix, but it is told.
pub fn cli_main(arg: Option<&str>) -> i32 {
    let Some(arg) = arg else {
        eprintln!("usage: rustyfiles --notify \"title|body|app\"");
        return 2;
    };
    let mut parts = arg.splitn(3, '|');
    let title = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    let app = parts.next().unwrap_or("");
    let line = encode(title, body, app);
    if parse(&line).is_none() {
        eprintln!("nothing to show: the title and the text are both empty");
        return 2;
    }
    if rf_win::single_instance::send_to("rustyfiles-topbar", &line) {
        0
    } else {
        eprintln!("the top bar is not running");
        1
    }
}

/// The choices of the banner position setting: 0 = under the middle of the bar, 1 = under its right end.
pub fn position_choices() -> Vec<(u8, String)> {
    vec![(0, crate::t!("Çubuğun ortası").to_string()), (1, crate::t!("Çubuğun sağ ucu").to_string())]
}

/// The choices of the banner sound setting: 0 = the built-in chime, 1 = the Windows notification sound, 2 = the user's .wav file, 3 = none.
pub fn sound_choices() -> Vec<(u8, String)> {
    vec![
        (0, crate::t!("Varsayılan çınlama").to_string()),
        (1, crate::t!("Windows varsayılanı").to_string()),
        (2, crate::t!("Özel dosya").to_string()),
        (3, crate::t!("Kapalı").to_string()),
    ]
}

/// True for notifications that come from a phone: KDE Connect and Microsoft's Phone Link (Your Phone) show the phone's
/// notifications as ordinary Windows toasts under their own name, so the name is all there is to go by.
pub fn is_phone(app_id: &str, app: &str) -> bool {
    let id = app_id.to_lowercase();
    let name = app.to_lowercase();
    ["kdeconnect", "kde connect", "kde.connect", "yourphone", "phonelink", "phone link", "your phone"].iter().any(|k| id.contains(k) || name.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_win::toasts::Toast;

    fn toast(id: u32, app: &str, created: i64) -> Toast {
        Toast { id, app_id: format!("{app}!App"), app: app.to_string(), title: format!("t{id}"), body: "b".into(), created }
    }

    fn snap(toasts: Vec<Toast>) -> Snapshot {
        Snapshot { access: Access::Granted, toasts, remove_refused: false }
    }

    fn model() -> Model {
        Model { banners_on: true, ..Model::default() }
    }

    #[test]
    fn phone_sources_are_told_apart() {
        assert!(is_phone("org.kde.kdeconnect", "KDE Connect"));
        assert!(is_phone("Microsoft.YourPhone_8wekyb3d8bbwe!App", ""));
        assert!(is_phone("", "Phone Link"));
        assert!(!is_phone("Microsoft.Windows.Explorer", "Explorer"));
    }

    #[test]
    fn the_first_reading_is_listed_but_not_bannered() {
        let mut m = model();
        assert!(m.apply_snapshot(&snap(vec![toast(1, "Mail", 100), toast(2, "Chat", 200)]), 1000));
        assert_eq!(m.items.len(), 2);
        assert!(m.banners.is_empty());
        assert_eq!(m.unread(), 0);
        // newest on top
        assert_eq!(m.items[0].win_id, Some(2));
    }

    #[test]
    fn a_later_notification_gets_a_banner_and_is_unread() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 100)]), 1000);
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 100), toast(2, "Chat", 900)]), 1000);
        assert_eq!(m.banners.len(), 1);
        assert_eq!(m.unread(), 1);
        assert_eq!(m.item(m.banners[0].key).and_then(|i| i.win_id), Some(2));
    }

    #[test]
    fn do_not_disturb_keeps_the_banner_back_but_lists_it() {
        let mut m = model();
        m.dnd = true;
        m.apply_snapshot(&snap(vec![]), 0);
        m.apply_snapshot(&snap(vec![toast(5, "Chat", 10)]), 20);
        assert!(m.banners.is_empty());
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.unread(), 1);
    }

    #[test]
    fn switched_off_nothing_is_bannered() {
        let mut m = model();
        m.banners_on = false;
        m.apply_snapshot(&snap(vec![]), 0);
        m.add_own("a", "b", "", 5);
        assert!(m.banners.is_empty());
    }

    #[test]
    fn items_that_left_windows_list_leave_ours() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1), toast(2, "Mail", 2)]), 10);
        m.add_own("own", "", "x", 11);
        m.apply_snapshot(&snap(vec![toast(2, "Mail", 2)]), 12);
        assert_eq!(m.items.len(), 2);
        assert!(m.items.iter().all(|i| i.win_id != Some(1)));
    }

    #[test]
    fn a_dismissed_windows_item_does_not_come_back() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1)]), 10);
        let key = m.items[0].key;
        assert_eq!(m.dismiss_item(key), Some(1));
        // Windows still lists it (removing is best effort): it stays hidden
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1)]), 11);
        assert!(m.items.is_empty());
        // once it has left, the id may be used again
        m.apply_snapshot(&snap(vec![]), 12);
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 13)]), 14);
        assert_eq!(m.items.len(), 1);
    }

    #[test]
    fn no_access_keeps_only_own_items() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1)]), 10);
        m.add_own("own", "", "x", 11);
        let denied = Snapshot { access: Access::Denied, toasts: vec![], remove_refused: false };
        assert!(m.apply_snapshot(&denied, 12));
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.access, Some(Access::Denied));
    }

    #[test]
    fn banners_time_out_and_hover_stops_the_clock() {
        let mut m = model();
        m.add_own("a", "", "", 0);
        assert!(!m.tick(4_000, true));
        assert!(!m.tick(4_900, false));
        assert!(m.tick(200, false));
        assert!(m.banners.is_empty());
        assert_eq!(m.items.len(), 1);
    }

    #[test]
    fn only_three_rows_show_and_only_they_run_down() {
        let mut m = model();
        for i in 0..5 {
            m.add_own(&format!("n{i}"), "", "", i);
        }
        let (rows, more) = m.banner_rows();
        assert_eq!((rows.len(), more), (3, 2));
        assert_eq!(rows[0].title, "n4");
        m.tick(BANNER_MS, false);
        // the three on screen left, the two that waited now start
        assert_eq!(m.banners.len(), 2);
        assert!(m.banners.iter().all(|b| b.ms_left == BANNER_MS));
    }

    #[test]
    fn groups_follow_the_newest_item_and_count_unread() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![]), 0);
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1)]), 2);
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1), toast(2, "Chat", 3)]), 4);
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1), toast(2, "Chat", 3), toast(3, "Mail", 5)]), 6);
        let g = m.groups();
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].app, "Mail");
        assert_eq!(g[0].items.len(), 2);
        assert_eq!(g[0].unread, 2);
        m.mark_all_read();
        assert_eq!(m.unread(), 0);
    }

    #[test]
    fn clearing_a_group_and_all() {
        let mut m = model();
        m.apply_snapshot(&snap(vec![toast(1, "Mail", 1), toast(2, "Chat", 2), toast(3, "Mail", 3)]), 10);
        let mail = m.groups().into_iter().find(|g| g.app == "Mail").map(|g| g.id).unwrap_or_default();
        let mut ids = m.clear_group(&mail);
        ids.sort();
        assert_eq!(ids, vec![1, 3]);
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.clear_all(), vec![2]);
        assert!(m.items.is_empty());
    }

    #[test]
    fn the_list_is_capped() {
        let mut m = model();
        for i in 0..(MAX_ITEMS + 20) {
            m.add_own(&format!("n{i}"), "", "", 0);
        }
        assert_eq!(m.items.len(), MAX_ITEMS);
        assert!(m.banners.len() <= MAX_BANNERS);
    }

    #[test]
    fn ages() {
        assert_eq!(age(100, 130), Age::Now);
        assert_eq!(age(0, 300), Age::Minutes(5));
        assert_eq!(age(0, 7_300), Age::Hours(2));
        assert_eq!(age(0, 100_000), Age::Yesterday);
        assert_eq!(age(0, 400_000), Age::Old);
    }

    #[test]
    fn the_wire_format_round_trips_and_stays_one_line() {
        let line = encode("Hello\tthere", "two\nlines", "App");
        assert!(!line.contains('\n'));
        assert_eq!(line.matches('\t').count(), 3);
        assert_eq!(parse(&line), Some(("Hello there".into(), "two lines".into(), "App".into())));
        assert_eq!(parse("reload"), None);
        assert_eq!(parse(&encode("", "", "x")), None);
    }

    #[test]
    fn the_debug_output_has_no_text() {
        let mut m = model();
        m.add_own("secret title", "secret body", "", 0);
        assert!(!format!("{:?}", m.items[0]).contains("secret"));
    }
}
