//! Feed: up to five headlines from the first feed in `cc_widgets.json` that answers (RSS or Atom). Fetched when the panel opens and
//! kept 15 minutes; a click on a headline opens it in the browser. The parser below is small on purpose: it reads `title` and `link`
//! out of each `item` / `entry` and nothing else.

use std::sync::{Arc, Mutex};

use gpui_kit::*;

use super::cfg::Cfg;
use super::net::{self, Cached};
use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

const MAX_HEADLINES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    pub title: String,
    pub link: String,
}

#[derive(Default)]
struct State {
    items: Option<Cached<Vec<Headline>>>,
    busy: bool,
    failed: bool,
}

pub struct Feed {
    state: Arc<Mutex<State>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Feed { state: Arc::new(Mutex::new(State::default())) })
}

fn unescape(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#8217;", "\u{2019}")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

/// The text between `<tag ...>` and `</tag>` in `block`.
fn element<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = block[from..].find(&open) {
        let at = from + i + open.len();
        let next = block[at..].chars().next()?;
        if next == '>' || next.is_whitespace() || next == '/' {
            let gt = block[at..].find('>')? + at;
            if block[..gt].ends_with('/') {
                return None;
            }
            let end = block[gt + 1..].find(&format!("</{tag}>"))? + gt + 1;
            return Some(&block[gt + 1..end]);
        }
        from = at;
    }
    None
}

/// The `href` of the first `<link ... href="...">` (Atom).
fn atom_link(block: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = block[from..].find("<link") {
        let at = from + i;
        let end = block[at..].find('>')? + at;
        let tag = &block[at..end];
        if let Some(h) = tag.find("href=\"") {
            let rest = &tag[h + 6..];
            if let Some(q) = rest.find('"') {
                return Some(unescape(&rest[..q]));
            }
        }
        from = end;
    }
    None
}

/// The first `MAX_HEADLINES` headlines of an RSS or Atom document; entries with no title or no http(s) link are skipped.
pub fn parse(xml: &str) -> Vec<Headline> {
    let mut out = Vec::new();
    for tag in ["item", "entry"] {
        let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
        let mut rest = xml;
        while let Some(i) = rest.find(&open) {
            let after = &rest[i + open.len()..];
            if !after.starts_with('>') && !after.starts_with(char::is_whitespace) {
                rest = after;
                continue;
            }
            let Some(end) = after.find(&close) else { break };
            let block = &after[..end];
            rest = &after[end + close.len()..];
            let title = element(block, "title").map(unescape).unwrap_or_default();
            let link = element(block, "link").map(unescape).filter(|l| !l.is_empty()).or_else(|| atom_link(block)).unwrap_or_default();
            if !title.is_empty() && (link.starts_with("https://") || link.starts_with("http://")) {
                out.push(Headline { title, link });
                if out.len() == MAX_HEADLINES {
                    return out;
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

fn open_in_browser(url: String) {
    std::thread::spawn(move || {
        let _ = rf_win::shell::open(std::path::Path::new(&url));
    });
}

impl CcWidget for Feed {
    fn id(&self) -> &'static str {
        "feed"
    }

    fn title(&self) -> &'static str {
        crate::t!("Haberler")
    }

    fn size(&self) -> Size {
        Size::Medium
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (items, busy, failed) = match self.state.lock() {
            Ok(s) => (s.items.as_ref().map(|c| c.value.clone()).unwrap_or_default(), s.busy, s.failed),
            Err(_) => (Vec::new(), false, true),
        };
        let mut col = look.module().gap(px(look.tk.gap)).child(look.small(crate::t!("Haberler")));
        if items.is_empty() {
            let msg = if busy {
                crate::t!("Yükleniyor…")
            } else if failed {
                crate::t!("Alınamadı")
            } else {
                ""
            };
            return col.child(look.small(msg)).into_any_element();
        }
        for (i, h) in items.into_iter().enumerate() {
            let url = h.link.clone();
            let hover = look.accent_soft();
            let row = div()
                .id(("feed-row", i))
                .w_full()
                .rounded(px(look.tk.radius_tile.min(8.0)))
                .px(px(4.0))
                .py(px(2.0))
                .text_size(px(look.tk.text_small))
                .text_color(look.text())
                .overflow_hidden()
                .max_h(px(look.tk.text_small * 3.2))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, _, _| open_in_browser(url.clone()))
                .child(h.title);
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
        {
            let Ok(mut s) = self.state.lock() else { return };
            if s.busy || net::fresh(&s.items) {
                return;
            }
            s.busy = true;
            s.failed = false;
        }
        let feeds = Cfg::load().feeds;
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let mut got = Vec::new();
            for url in feeds {
                if let Ok(xml) = net::get(&url) {
                    got = parse(&xml);
                    if !got.is_empty() {
                        break;
                    }
                }
            }
            if let Ok(mut s) = state.lock() {
                s.busy = false;
                if got.is_empty() {
                    s.failed = true;
                } else {
                    s.items = Some(Cached { at: std::time::Instant::now(), value: got });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Site</title><link>https://site.example/</link>
<item><title><![CDATA[First &amp; best]]></title><link>https://site.example/1</link><guid>1</guid></item>
<item><title>Second &amp; more</title><link>https://site.example/2?a=1&amp;b=2</link></item>
<item><title>No link</title></item>
<item><title>Bad scheme</title><link>javascript:alert(1)</link></item>
<item><title>Third</title><link>http://site.example/3</link></item>
<item><title>4</title><link>https://site.example/4</link></item>
<item><title>5</title><link>https://site.example/5</link></item>
<item><title>6</title><link>https://site.example/6</link></item>
</channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Blog</title>
<entry><title>Hello</title><link rel="alternate" href="https://blog.example/hello"/><id>x</id></entry>
<entry><title>World</title><link href="https://blog.example/world" rel="alternate"></link></entry></feed>"#;

    #[test]
    fn rss_gives_five_clean_headlines() {
        let h = parse(RSS);
        assert_eq!(h.len(), 5);
        assert_eq!(h[0], Headline { title: "First & best".into(), link: "https://site.example/1".into() });
        assert_eq!(h[1].link, "https://site.example/2?a=1&b=2");
        assert_eq!(h[2].link, "http://site.example/3");
        assert_eq!(h[4].title, "5");
    }

    #[test]
    fn atom_links_come_from_href() {
        let h = parse(ATOM);
        assert_eq!(h.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["Hello", "World"]);
        assert_eq!(h[1].link, "https://blog.example/world");
    }

    #[test]
    fn garbage_gives_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("<html><body>no feed</body></html>").is_empty());
    }
}
