//! Clipboard: the last five text items copied while the panel is open. There is no background hook: the clipboard's change counter is
//! looked at when the widget is drawn, and only a changed counter makes one read. Everything is dropped when the panel closes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

const KEEP: usize = 5;
/// A copied text longer than this is cut when kept.
const MAX_CHARS: usize = 200;

#[derive(Default)]
struct State {
    items: VecDeque<String>,
    seen: Option<u32>,
    reading: bool,
}

pub struct Clip {
    state: Arc<Mutex<State>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Clip { state: Arc::new(Mutex::new(State::default())) })
}

/// Puts `text` first in the list: blank texts are ignored, a repeat moves up instead of doubling, the list keeps `KEEP` items.
pub fn push(items: &mut VecDeque<String>, text: &str) {
    let t: String = text.trim().chars().take(MAX_CHARS).collect();
    if t.is_empty() {
        return;
    }
    items.retain(|x| *x != t);
    items.push_front(t);
    items.truncate(KEEP);
}

/// One line of an item for the list.
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Clip {
    /// Reads the clipboard if its counter moved since the last look.
    fn look_for_change(&self) {
        let now = rf_win::clipboard::sequence();
        {
            let Ok(mut s) = self.state.lock() else { return };
            if s.reading || s.seen == Some(now) {
                return;
            }
            s.seen = Some(now);
            s.reading = true;
        }
        let state = Arc::clone(&self.state);
        rf_win::sta::run_clipboard(move |hwnd| {
            let got = rf_win::clipboard::get_content(hwnd);
            if let Ok(mut s) = state.lock() {
                s.reading = false;
                if let Ok(Some(rf_win::clipboard::Content::Text(t))) = got {
                    push(&mut s.items, &t);
                }
            }
        });
    }
}

impl CcWidget for Clip {
    fn id(&self) -> &'static str {
        "clipboard"
    }

    fn title(&self) -> &'static str {
        crate::t!("Pano")
    }

    fn size(&self) -> Size {
        Size::Medium
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        self.look_for_change();
        let look = Look::new(ctx);
        let items: Vec<String> = self.state.lock().map(|s| s.items.iter().cloned().collect()).unwrap_or_default();
        let mut col = look.module().gap(px(look.tk.gap)).child(look.small(crate::t!("Pano")));
        if items.is_empty() {
            return col.child(look.small(crate::t!("Henüz bir şey kopyalanmadı"))).into_any_element();
        }
        for t in items {
            let row = div()
                .w_full()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(look.tk.radius_tile.min(8.0)))
                .bg(look.track())
                .text_size(px(look.tk.text_small))
                .overflow_hidden()
                .max_h(px(look.tk.text_small * 2.6))
                .child(one_line(&t));
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
        // what is on the clipboard at opening is the first item: forget the counter so the first draw reads it
        if let Ok(mut s) = self.state.lock() {
            s.seen = None;
        }
    }

    fn on_close(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.items.clear();
            s.items.shrink_to_fit();
            s.seen = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_five_newest_first_without_repeats() {
        let mut v = VecDeque::new();
        for t in ["a", "b", "c", "d", "e", "f"] {
            push(&mut v, t);
        }
        assert_eq!(v.iter().map(String::as_str).collect::<Vec<_>>(), ["f", "e", "d", "c", "b"]);
        push(&mut v, "d");
        assert_eq!(v.front().map(String::as_str), Some("d"));
        assert_eq!(v.len(), 5);
        push(&mut v, "   ");
        assert_eq!(v.len(), 5);
    }

    #[test]
    fn long_text_is_cut_and_lines_are_joined() {
        let mut v = VecDeque::new();
        push(&mut v, &"x".repeat(500));
        assert_eq!(v[0].chars().count(), MAX_CHARS);
        assert_eq!(one_line("a\n  b\tc"), "a b c");
    }
}
