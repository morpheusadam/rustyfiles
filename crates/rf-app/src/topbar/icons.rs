//! Lucide-style line icons of the mockup (24 viewBox, round caps and joins, no fill), served as `tb/<name>.svg` (stroke 1.7) and
//! `tbm/<name>.svg` (Minimal, stroke 1.5) by `TopbarAssets`; everything else falls through to the gpui-kit assets.

use std::borrow::Cow;

use gpui_kit::gpui::{AssetSource, Result, SharedString};

const ICONS: &[(&str, &str)] = &[
    ("user", r#"<circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 4-6 8-6s8 2 8 6"/>"#),
    ("monitor", r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#),
    ("sun", r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"#),
    ("laptop", r#"<rect x="4" y="5" width="16" height="11" rx="1.5"/><path d="M2 20h20"/>"#),
    ("fan", r#"<circle cx="12" cy="12" r="1.5"/><path d="M12 10.5C12 5 15 3 17 4.5s0 5.5-5 6zM13.5 12c5.500 0 7.500 3 6 5s-5.500 0-6-5zM12 13.500c0 5.500-3 7.500-5 6s0-5.500 5-6zM10.500 12C5 12 3 9 4.500 7s5.500 0 6 5z"/>"#),
    ("shot", r#"<path d="M4 8V5a1 1 0 011-1h3M16 4h3a1 1 0 011 1v3M20 16v3a1 1 0 01-1 1h-3M8 20H5a1 1 0 01-1-1v-3"/><circle cx="12" cy="12" r="3"/>"#),
    ("img", r#"<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="1.5"/><path d="M21 16l-5-5-8 9"/>"#),
    ("clock", r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#),
    ("phone", r#"<rect x="7" y="2" width="10" height="20" rx="2"/><path d="M11 18h2"/>"#),
    ("prev", r#"<path d="M19 5L9 12l10 7zM5 5v14"/>"#),
    ("play", r#"<path d="M7 4l13 8-13 8z"/>"#),
    ("pause", r#"<path d="M8 5v14M16 5v14"/>"#),
    ("next", r#"<path d="M5 5l10 7-10 7zM19 5v14"/>"#),
    ("cpu", r#"<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.500" y="9.500" width="5" height="5"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>"#),
    ("ram", r#"<rect x="2" y="7" width="20" height="9" rx="1.500"/><path d="M6 16v3M10 16v3M14 16v3M18 16v3M6 11h2M11 11h2M16 11h2"/>"#),
    ("down", r#"<path d="M12 4v14M6 12l6 6 6-6"/>"#),
    ("up", r#"<path d="M12 20V6M6 12l6-6 6 6"/>"#),
    ("wifi", r#"<path d="M2 9a15 15 0 0120 0M5 12.500a10 10 0 0114 0M8.500 16a5 5 0 017 0"/><circle cx="12" cy="19" r=".8"/>"#),
    ("bt", r#"<path d="M6.500 7.500l11 9-5.500 4.500V3l5.500 4.500-11 9"/>"#),
    ("vol", r#"<path d="M11 5L6 9H3v6h3l5 4z"/><path d="M15.500 8.500a5 5 0 010 7M18.500 5.500a9 9 0 010 13"/>"#),
    ("kb", r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>"#),
    ("bat", r#"<rect x="2" y="7" width="16" height="10" rx="2"/><path d="M22 11v2"/><path d="M10.500 9l-2 3h3l-2 3" />"#),
    ("bell", r#"<path d="M6 8a6 6 0 0112 0c0 7 3 9 3 9H3s3-2 3-9M10 21a2 2 0 004 0"/>"#),
    ("qs", r#"<path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>"#),
    ("eye", r#"<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#),
    ("check", r#"<path d="M5 12l5 5 9-10"/>"#),
    ("moon", r#"<path d="M20 14.5A8 8 0 019.500 4 8 8 0 1020 14.500z"/>"#),
    ("lock", r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 018 0v4"/>"#),
    ("logout", r#"<path d="M9 4H5a1 1 0 00-1 1v14a1 1 0 001 1h4M16 8l4 4-4 4M20 12H9"/>"#),
    ("restart", r#"<path d="M20 12a8 8 0 11-2.500-5.800M20 4v5h-5"/>"#),
    ("mute", r#"<path d="M11 5L6 9H3v6h3l5 4zM22 9l-6 6M16 9l6 6"/>"#),
    ("airplane", r#"<path d="M10.500 13.500L3 11l1.500-1.500 8 .5L17 5.500a2 2 0 013 3L16 13l.5 8L15 22.500l-2.500-7.500z"/>"#),
    ("focus", r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4.500"/><circle cx="12" cy="12" r=".8"/>"#),
    ("hotspot", r#"<circle cx="12" cy="12" r="2"/><path d="M7.800 7.800a6 6 0 000 8.400M16.200 7.800a6 6 0 010 8.400M4.900 4.900a10 10 0 000 14.200M19.100 4.900a10 10 0 010 14.200"/>"#),
    ("chat", r#"<path d="M21 12a8 8 0 01-11.700 7L4 20l1.200-4.500A8 8 0 1121 12z"/>"#),
    ("mail", r#"<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M3 8l9 6 9-6"/>"#),
    ("cal", r#"<rect x="3" y="5" width="18" height="16" rx="3"/><path d="M3 10h18M8 3v4M16 3v4"/>"#),
    ("x", r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
    ("back", r#"<path d="M15 5l-7 7 7 7"/>"#),
    ("rss", r#"<path d="M4 11a9 9 0 019 9M4 4a16 16 0 0116 16"/><circle cx="5" cy="19" r="1"/>"#),
    ("cloud", r#"<path d="M7 18a4 4 0 010-8 5 5 0 019.600-1A4.500 4.500 0 0117 18z"/>"#),
    ("notes", r#"<path d="M6 3h9l4 4v14H6z"/><path d="M9 12h7M9 16h5"/>"#),
    ("clip", r#"<rect x="7" y="4" width="10" height="17" rx="2"/><path d="M10 4V3h4v1"/>"#),
    ("timer", r#"<circle cx="12" cy="13" r="8"/><path d="M12 9v4l3 2M10 2h4"/>"#),
    ("mixer", r#"<path d="M5 4v16M12 4v16M19 4v16"/><circle cx="5" cy="14" r="2"/><circle cx="12" cy="8" r="2"/><circle cx="19" cy="16" r="2"/>"#),
    ("plus2", r#"<path d="M12 5v14M5 12h14"/>"#),
    ("touch", r#"<circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="9"/>"#),
    ("info", r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.500v.5"/>"#),
    ("power", r#"<path d="M12 3v9M6.300 6.300a8 8 0 1011.400 0"/>"#),
];

pub(crate) struct TopbarAssets;

impl AssetSource for TopbarAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let (stroke, rest) = if let Some(r) = path.strip_prefix("tb/") {
            ("1.7", Some(r))
        } else if let Some(r) = path.strip_prefix("tbm/") {
            ("1.5", Some(r))
        } else {
            ("", None)
        };
        if let Some(name) = rest.and_then(|r| r.strip_suffix(".svg")) {
            if let Some((_, inner)) = ICONS.iter().find(|(n, _)| *n == name) {
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{inner}</svg>"#
                );
                return Ok(Some(Cow::Owned(svg.into_bytes())));
            }
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}
