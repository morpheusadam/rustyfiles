//! Feed: up to five headlines from the first feed in `cc_widgets.json` that answers (RSS or Atom). Fetched when the panel opens and
//! kept 15 minutes; a click on a headline opens it in the browser. The parser below is small on purpose: it reads `title` and `link`
//! out of each `item` / `entry` and nothing else.

use std::sync::{Arc, Mutex};

use gpui_kit::*;

use super::cfg::Cfg;
use super::net::{self, Cached};
use super::style::Look;
use super::{CcWidget, Ctx, Size};

const MAX_HEADLINES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    pub title: String,
    pub link: String,
    /// When it was published, Unix seconds (none when the feed gives no readable date).
    pub at: Option<i64>,
}

#[derive(Default)]
struct State {
    items: Option<Cached<Vec<Headline>>>,
    source: String,
    busy: bool,
}

pub struct Feed {
    state: Arc<Mutex<State>>,
}

/// The panel builds its widgets again at every opening, so the answer and its 15-minute age live here, not in the widget: a
/// re-open inside the window shows the cached value and asks the network for nothing.
fn shared() -> &'static Arc<Mutex<State>> {
    static S: std::sync::OnceLock<Arc<Mutex<State>>> = std::sync::OnceLock::new();
    S.get_or_init(|| Arc::new(Mutex::new(State::default())))
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Feed { state: Arc::clone(shared()) })
}

/// "12 m", "1 h", "3 d": how long ago, from a Unix time.
pub fn age_text(at: i64, now: i64) -> String {
    let s = (now - at).max(0);
    match s {
        0..=3599 => format!("{} m", (s / 60).max(1)),
        3600..=86_399 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    }
}

fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    chrono::DateTime::parse_from_rfc2822(s).or_else(|_| chrono::DateTime::parse_from_rfc3339(s)).ok().map(|d| d.timestamp())
}

/// A short name for a feed address: the well-known ones by name, else the host without "www.".
pub fn source_name(url: &str) -> String {
    let host = url.trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("");
    if host.ends_with("bbci.co.uk") || host.ends_with("bbc.co.uk") || host.ends_with("bbc.com") {
        return "BBC News".into();
    }
    if host.ends_with("theverge.com") {
        return "The Verge".into();
    }
    host.trim_start_matches("www.").trim_start_matches("feeds.").to_string()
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
                let at = ["pubDate", "published", "updated", "dc:date"].iter().find_map(|t| element(block, t).and_then(parse_time));
                out.push(Headline { title, link, at });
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
        Size::Wide
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (items, source) = match self.state.lock() {
            Ok(s) => (s.items.as_ref().map(|c| c.value.clone()).unwrap_or_default(), s.source.clone()),
            Err(_) => (Vec::new(), String::new()),
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let orange: Hsla = rgba(0xFF9F_0AFF).into();
        let dot: Hsla = rgba(0x0A84_FFFF).into();
        let white: Hsla = rgba(0xFFFF_FFFF).into();
        use crate::topbar::cc_theme::v6 as v;
        // the RSS glyph is painted (a dot and two arcs from the bottom-left corner), so no icon name has to exist for it
        let glyph = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let o = (f32::from(bounds.origin.x) + w * 0.30, f32::from(bounds.origin.y) + h * 0.70);
                let mut stroke = |r: f32, width: f32| {
                    let mut pts = Vec::new();
                    for k in 0..=12 {
                        let a = std::f32::consts::FRAC_PI_2 * k as f32 / 12.0;
                        pts.push(point(px(o.0 + a.sin() * r), px(o.1 - a.cos() * r)));
                    }
                    let mut b = PathBuilder::stroke(px(width));
                    b.add_polygon(&pts, false);
                    if let Ok(path) = b.build() {
                        window.paint_path(path, white);
                    }
                };
                stroke(w * 0.26, 1.5);
                stroke(w * 0.48, 1.5);
                let dot = [point(px(o.0 - 0.1), px(o.1)), point(px(o.0 + 0.1), px(o.1))];
                let mut b = PathBuilder::stroke(px(2.4));
                b.add_polygon(&dot, false);
                if let Ok(path) = b.build() {
                    window.paint_path(path, white);
                }
            },
        )
        .size_full();
        let head = div()
            .h(px(v::FEED_HEAD + 3.0))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(7.))
            .child(div().w(px(v::FEED_ICON)).h(px(v::FEED_ICON)).flex_none().rounded(px(5.)).bg(orange).child(glyph))
            .child(div().text_size(px(v::FEED_HEAD)).font_weight(FontWeight::BOLD).child(crate::t!("Haberler")))
            .child(div().flex_1().flex().justify_end().child(look.small(source)));
        let mut col = look.module().px(px(v::FEED_PAD_X)).py(px(v::FEED_PAD_Y)).gap(px(v::FEED_GAP)).child(head);
        // nothing to show yet (still fetching, or no answer): the header alone, no placeholder text
        for (i, h) in items.into_iter().take(3).enumerate() {
            let url = h.link.clone();
            let hover = look.accent_soft();
            let age = h.at.map(|t| age_text(t, now)).unwrap_or_default();
            let row = div()
                .id(("feed-row", i))
                .w_full()
                .h(px(v::FEED_ROW + 2.0))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .rounded(px(4.))
                .text_size(px(v::FEED_ROW))
                .text_color(look.text())
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, _, _| open_in_browser(url.clone()))
                .child(div().w(px(v::FEED_DOT)).h(px(v::FEED_DOT)).flex_none().rounded_full().bg(dot))
                .child(div().flex_1().min_w(px(0.)).truncate().child(h.title))
                .child(div().flex_none().text_size(px(v::FEED_TIME)).text_color(look.muted()).child(age));
            col = col.child(row);
        }
        col.into_any_element()
    }

    fn on_open(&mut self) {
        {
            let Ok(mut s) = self.state.lock() else { return };
            if s.busy || net::fresh(&s.items) {
                return;
            }
            s.busy = true;
        }
        let feeds = Cfg::load().feeds;
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let mut got = Vec::new();
            let mut source = String::new();
            for url in feeds {
                if let Ok(xml) = net::get(&url) {
                    got = parse(&xml);
                    if !got.is_empty() {
                        source = source_name(&url);
                        break;
                    }
                }
            }
            if let Ok(mut s) = state.lock() {
                s.busy = false;
                if !got.is_empty() {
                    s.source = source;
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
        assert_eq!(h[0], Headline { title: "First & best".into(), link: "https://site.example/1".into(), at: None });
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
    fn dates_and_ages_read_as_short_text() {
        let xml = "<rss><channel><item><title>A</title><link>https://a.example/1</link><pubDate>Tue, 15 Dec 2026 16:30:00 GMT</pubDate></item></channel></rss>";
        let h = parse(xml);
        let at = h[0].at.unwrap();
        assert_eq!(age_text(at, at + 12 * 60), "12 m");
        assert_eq!(age_text(at, at + 3600), "1 h");
        assert_eq!(age_text(at, at + 2 * 86_400), "2 d");
        assert_eq!(age_text(at, at), "1 m");
        assert_eq!(source_name("https://feeds.bbci.co.uk/news/rss.xml"), "BBC News");
    }

    #[test]
    fn garbage_gives_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("<html><body>no feed</body></html>").is_empty());
    }
}
