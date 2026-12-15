//! The top bar's one view: launcher buttons on the left, the clock in the middle, the readings on the right. It draws only when the
//! once-a-second tick in `mod.rs` hands it something new.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::config::{self, Config};

#[derive(Default)]
pub struct TopBar {
    pub cfg: Config,
    pub sample: rf_win::topbar::Sample,
    pub layout: String,
    pub battery: Option<(u8, bool)>,
    pub time: String,
    pub date: String,
}

/// "950B", "80K", "1.2M": a speed in bytes a second.
pub fn speed(b: u64) -> String {
    if b < 1000 {
        format!("{b}B")
    } else if b < 1_000_000 {
        format!("{}K", b / 1000)
    } else {
        format!("{:.1}M", b as f64 / 1_000_000.0)
    }
}

/// The clock lines for now.
pub fn clock_lines(persian: bool) -> (String, String) {
    let now = chrono::Local::now();
    let time = now.format("%H:%M").to_string();
    let date = if persian { super::jalali::text(now.date_naive()) } else { now.format("%a %d %b %Y").to_string() };
    (time, date)
}

impl TopBar {
    fn stat(&self, id: &'static str, text: String, open: Option<&'static str>) -> Stateful<Div> {
        let d = div().id(id).flex().items_center().px(px(4.)).rounded(px(4.)).child(text);
        match open {
            Some(exe) => d.cursor_pointer().hover(|s| s.bg(c(0xffffff22))).on_click(move |_, _, _| config::launch(exe, &[])),
            None => d,
        }
    }
}

impl Render for TopBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let text = c(0xf2f2f5ff);
        let font = crate::icons::windows_theme_font_family();
        let buttons: Vec<Stateful<Div>> = self
            .cfg
            .left
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let glyph = if b.glyph.is_empty() { b.label.chars().next().map(String::from).unwrap_or_default() } else { b.glyph.clone() };
                let (cmd, args, label) = (b.cmd.clone(), b.args.clone(), b.label.clone());
                let has_glyph = !b.glyph.is_empty();
                div()
                    .id(("topbar-button", i))
                    .w(px(26.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .when(has_glyph, |d| d.font_family(font))
                    .hover(|s| s.bg(c(0xffffff22)))
                    .active(|s| s.bg(c(0xffffff33)))
                    .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx))
                    .on_click(move |_, _, _| config::launch(&cmd, &args))
                    .child(glyph)
            })
            .collect();

        let s = self.sample;
        let net = format!("\u{2193}{} \u{2191}{}", speed(s.down), speed(s.up));
        let mut right = div().flex_1().flex().items_center().justify_end().gap(px(10.));
        right = right
            .child(self.stat("topbar-cpu", format!("CPU {}%", s.cpu), Some("taskmgr.exe")))
            .child(self.stat("topbar-ram", format!("RAM {}%", s.ram), Some("taskmgr.exe")))
            .child(self.stat("topbar-net", net, None));
        if !self.layout.is_empty() {
            right = right.child(self.stat("topbar-lang", self.layout.clone(), None));
        }
        if let Some((pct, charging)) = self.battery {
            right = right.child(self.stat("topbar-battery", format!("{}{pct}%", if charging { "\u{26A1}" } else { "" }), None));
        }

        div()
            .size_full()
            .flex()
            .items_center()
            .px(px(8.))
            .bg(c(0x14141bd9))
            .text_color(text)
            .text_size(px(12.))
            .child(div().flex_1().flex().items_center().gap(px(2.)).children(buttons))
            .child(div().flex().items_center().gap(px(8.)).child(self.time.clone()).child(self.date.clone()))
            .child(right)
    }
}

fn c(v: u32) -> Hsla {
    rgba(v).into()
}
