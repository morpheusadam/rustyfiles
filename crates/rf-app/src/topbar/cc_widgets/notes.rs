//! Notes: one text note kept in `%APPDATA%\rustyfiles\cc_note.txt`. The panel shows it; a click opens the file in the default text
//! editor (the panel has no text field of its own). Read when the panel opens, dropped when it closes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

/// Above this the note is not loaded into memory (the shell would show a wall of text anyway).
const MAX_BYTES: u64 = 1024 * 1024;

pub struct Notes {
    text: Arc<Mutex<String>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Notes { text: Arc::new(Mutex::new(String::new())) })
}

fn path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("cc_note.txt"))
}

/// What the panel shows of a note: at most `lines` lines, each cut to `chars` characters, trailing blanks dropped.
pub fn preview(note: &str, lines: usize, chars: usize) -> String {
    let mut out: Vec<String> = note.lines().take(lines).map(|l| l.chars().take(chars).collect()).collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn edit() {
    std::thread::spawn(|| {
        let Some(p) = path() else { return };
        if !p.exists() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&p, "");
        }
        let _ = rf_win::shell::open(&p);
    });
}

impl CcWidget for Notes {
    fn id(&self) -> &'static str {
        "notes"
    }

    fn title(&self) -> &'static str {
        crate::t!("Not")
    }

    fn size(&self) -> Size {
        Size::Small
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let note = self.text.lock().map(|t| t.clone()).unwrap_or_default();
        let shown = preview(&note, 8, 40);
        let body = if shown.is_empty() { look.small(crate::t!("Yazmak için dokun")) } else { look.body(shown).text_size(px(look.tk.text_small)) };
        let hover = look.accent_soft();
        look.module().id("notes-open").cursor_pointer().hover(move |s| s.bg(hover)).on_click(|_, _, _| edit()).child(look.small(crate::t!("Not"))).child(body).into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
        let loaded = path()
            .filter(|p| std::fs::metadata(p).map(|m| m.len() <= MAX_BYTES).unwrap_or(false))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        if let Ok(mut t) = self.text.lock() {
            *t = loaded;
        }
    }

    fn on_close(&mut self) {
        if let Ok(mut t) = self.text.lock() {
            *t = String::new();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cuts_lines_and_width_and_trailing_blanks() {
        assert_eq!(preview("a\nb\nc", 2, 10), "a\nb");
        assert_eq!(preview("abcdef", 5, 3), "abc");
        assert_eq!(preview("x\n\n  \n", 5, 10), "x");
        assert_eq!(preview("", 5, 10), "");
    }
}
