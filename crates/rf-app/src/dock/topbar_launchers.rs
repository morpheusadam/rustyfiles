//! The Top bar page's launcher list editor: the buttons on the left of the bar as a list (glyph, name, target) with add (a file picked
//! in a dialog, or a path typed), move up / down and remove. It writes the same one-line text as the old row
//! (`Settings::topbar_launchers`, `label|glyph|command|arguments;...`, see `topbar/config.rs`), so nothing else changes and the
//! text can still be edited by hand in the same format. The bar reads the settings again when they change.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{self, Settings};
use crate::settings_view::{button, card_body, shell};
use crate::t;
use crate::theme::Palette;
use crate::topbar::config::{self, Button};

/// The glyph of a button that has none (Windows icon font: "app").
const DEFAULT_GLYPH: &str = "\u{E71D}";
/// Icon font glyphs of the three row buttons: up, down, remove.
const UP: &str = "\u{E70E}";
const DOWN: &str = "\u{E70D}";
const REMOVE: &str = "\u{E74D}";

fn glyph_el(g: impl Into<SharedString>, size: f32, colour: Hsla) -> Div {
    div().font_family(crate::icons::windows_theme_font_family()).flex_shrink_0().text_size(px(size)).text_color(colour).child(g.into())
}

/// Changes the list and writes it back as the one-line text.
fn edit(cx: &mut App, f: impl FnOnce(&mut Vec<Button>)) {
    settings::update(cx, move |s| {
        let mut list = config::parse_launchers(&s.topbar_launchers);
        f(&mut list);
        s.topbar_launchers = config::format_launchers(&list);
    });
}

/// What a button starts, as one short line.
fn target(b: &Button) -> String {
    if b.args.is_empty() { b.cmd.clone() } else { format!("{} {}", b.cmd, b.args.join(" ")) }
}

fn row_button(p: &Palette, id: String, glyph: &'static str, tip: &'static str, enabled: bool, run: impl Fn(&mut App) + 'static) -> AnyElement {
    let (hover, colour) = (p.pressed, if enabled { p.text } else { p.text_secondary.opacity(0.4) });
    div()
        .id(SharedString::from(id))
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(w, cx))
        .when(enabled, move |d| d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |_, _, cx| run(cx)))
        .child(glyph_el(glyph, 13., colour))
        .into_any_element()
}

fn list_row(p: &Palette, i: usize, n: usize, b: &Button) -> AnyElement {
    let glyph = if b.glyph.trim().is_empty() { DEFAULT_GLYPH.to_string() } else { b.glyph.clone() };
    let name = if b.label.trim().is_empty() { b.cmd.clone() } else { b.label.clone() };
    h_flex()
        .id(SharedString::from(format!("tb-launch-row-{i}")))
        .w_full()
        .px_4()
        .py_2()
        .gap_3()
        .items_center()
        .border_t_1()
        .border_color(p.border)
        .child(div().size(px(32.)).flex().items_center().justify_center().rounded(px(8.)).bg(p.pressed).child(glyph_el(glyph, 16., p.text)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().text_color(p.text).truncate().child(name))
                .child(div().text_xs().text_color(p.text_secondary).truncate().child(target(b))),
        )
        .child(row_button(p, format!("tb-launch-up-{i}"), UP, t!("Yukarı taşı"), i > 0, move |cx| {
            edit(cx, move |l| {
                if i > 0 && i < l.len() {
                    l.swap(i, i - 1);
                }
            })
        }))
        .child(row_button(p, format!("tb-launch-down-{i}"), DOWN, t!("Aşağı taşı"), i + 1 < n, move |cx| {
            edit(cx, move |l| {
                if i + 1 < l.len() {
                    l.swap(i, i + 1);
                }
            })
        }))
        .child(row_button(p, format!("tb-launch-del-{i}"), REMOVE, t!("Kaldır"), true, move |cx| {
            edit(cx, move |l| {
                if i < l.len() {
                    l.remove(i);
                }
            })
        }))
        .into_any_element()
}

/// The file dialog: a program, a shortcut or a script; the picked file becomes a button at the end of the list.
fn pick_file(cx: &mut App) {
    let (tx, rx) = futures::channel::oneshot::channel::<Option<std::path::PathBuf>>();
    let title = t!("Başlatıcı düğmesi için dosya seç").to_string();
    let (programs, all) = (t!("Programlar, kısayollar ve betikler").to_string(), t!("Tüm dosyalar").to_string());
    rf_win::sta::run(move |owner| {
        use rf_win::dialogs::{Pick, pick};
        let filters = [(programs.as_str(), "*.exe;*.lnk;*.bat;*.cmd;*.vbs;*.ps1;*.js;*.url"), (all.as_str(), "*.*")];
        let _ = tx.send(pick(owner, &title, Pick::File { filters: &filters }));
    });
    cx.spawn(async move |cx| {
        let Ok(Some(path)) = rx.await else { return };
        let _ = cx.update(|cx| edit(cx, |l| l.push(config::button_for_path(&path))));
    })
    .detach();
}

/// A window with a text box: a path typed or pasted.
fn type_path(window: &mut Window, cx: &mut App) {
    let ok = crate::prompt::Button::new(t!("Ekle"), crate::prompt::Kind::Primary, |text, _, cx| {
        let text = text.unwrap_or_default().trim().trim_matches('"').to_string();
        if text.is_empty() {
            return Err(t!("Bir yol yazın").to_string());
        }
        edit(cx, |l| l.push(config::button_for_path(std::path::Path::new(&text))));
        Ok(())
    });
    crate::prompt::show(t!("Başlatıcı düğmesi ekle"), None, Some((String::new(), t!("C:\\Programlar\\uygulama.exe").to_string())), vec![ok, crate::prompt::Button::cancel()], window, cx);
}

/// The card: header with the add buttons, then one row per launcher.
pub(crate) fn launchers(p: &Palette, s: &Settings) -> Div {
    let list = config::parse_launchers(&s.topbar_launchers);
    let controls = h_flex()
        .gap_2()
        .child(button("tb-launch-add-file", p, t!("Dosya seç…"), |_, cx| pick_file(cx)))
        .child(button("tb-launch-add-path", p, t!("Yol yaz…"), |window, cx| type_path(window, cx)))
        .into_any_element();
    let n = list.len();
    let rows: Vec<AnyElement> = if list.is_empty() {
        vec![div().w_full().px_4().py_3().border_t_1().border_color(p.border).text_xs().text_color(p.text_secondary).child(t!("Henüz düğme yok.")).into_any_element()]
    } else {
        list.iter().enumerate().map(|(i, b)| list_row(p, i, n, b)).collect()
    };
    shell(p)
        .child(card_body(p, L::Layers, t!("Başlatıcı düğmeleri").into(), Some(t!("Üst çubuğun solundaki düğmeler: ekleyin, sıralayın, kaldırın.").into()), Some(controls)))
        .children(rows)
}
