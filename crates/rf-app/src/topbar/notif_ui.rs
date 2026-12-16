//! What the top bar's notifications look like: the banners that slide down under the bar and the Center the bell opens.
//!
//! Source: Windows' `UserNotificationListener` through `rf_win::toasts::listener::watch`, which waits on Windows' notification folder
//! (it does not poll). A phone's notifications come through the same list: KDE Connect (and Phone Link) turn them into ordinary
//! Windows toasts on this PC, so they need nothing of their own (`notif::is_phone` only tells them apart). A Windows toast carries no
//! action data, so the banners have no action buttons. The data (grouping, unread, the banner clock) lives in `notif::Model`.
//!
//! Nothing runs while nothing is shown: the banner window is made when the first banner arrives and destroyed when the last one
//! leaves, its one timer runs only while a banner is on screen, and the hidden Center has none. The listener thread exists only
//! while the setting is on. With Do not disturb (the Control Center tile, Windows' toast switch or the bar's own setting) there is no
//! banner and no sound; the notifications still reach the Center.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::IconSource;
use rf_win::dock::layout::Rect;
use rf_win::toasts::{self, Access, Snapshot, listener};

use super::notif::{self, Age, Item, Model};
use crate::dock::icons::{self, IconCache};
use crate::dock::look::Tint;
use crate::settings::Settings;

// ------------------------------------------------------------------ numbers

const BANNER_W: f32 = 380.0;
const CENTER_W: f32 = 372.0;
/// Transparent margin of the banner window, where the card's shadow is drawn.
const PAD_X: f32 = 16.0;
const PAD_TOP: f32 = 4.0;
const PAD_BOTTOM: f32 = 26.0;
const GAP: f32 = 8.0;
/// A banner's slide-out, milliseconds.
const OUT_MS: i64 = 220;
const TICK_MS: u64 = 100;
const ICON: f32 = 36.0;
const MARGIN: f32 = 8.0;
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// How many cards one expanded group lists in the Center before "+N more".
const EXPANDED_CAP: usize = 6;
const LIST_MAX: f32 = 520.0;
/// A hovered banner is given at least this long again.
const HOVER_KEEP_MS: i64 = 2_500;
/// How far up a drag must go to count as a swipe, logical px.
const SWIPE_PX: f32 = 22.0;

struct Metrics {
    w: f32,
    pad: f32,
    gap: f32,
    radius: f32,
}
const BANNER_M: Metrics = Metrics { w: BANNER_W, pad: 12.0, gap: 12.0, radius: 26.0 };
const CENTER_M: Metrics = Metrics { w: CENTER_W - 28.0, pad: 10.0, gap: 10.0, radius: 22.0 };

// colours (the Control Center's tokens)
const GLASS_TINT: u32 = 0x141828;
const TXT: u32 = 0xF3F3F3;
const CRIT: u32 = 0xFF6B6B;

fn dim() -> Hsla {
    Tint::new(0xFFFFFF, 0.62).hsla()
}
fn txt() -> Hsla {
    Tint::new(TXT, 1.0).hsla()
}

// ------------------------------------------------------------------ state

static UNREAD: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// How many notifications the Center has not shown yet (the bell's badge).
pub fn unread() -> usize {
    UNREAD.load(Ordering::Relaxed)
}

/// True while the setting is on: the bell then opens our Center instead of Windows'.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

#[derive(Default)]
struct Host {
    model: Model,
    watch: Option<listener::Watch>,
    icons: IconCache,
    scale: f32,
    position: u8,
    sound: u8,
    sound_file: String,
    dnd_setting: bool,
    // banners
    bwin: Option<(WindowHandle<BannerView>, isize)>,
    hovered: bool,
    b_expanded: HashSet<String>,
    leaving: HashSet<u64>,
    ticking: bool,
    // the Center
    cwin: Option<(WindowHandle<CenterView>, isize)>,
    copen: bool,
    cclosed_at: Option<Instant>,
    /// Sliding panels (read when the Center opens), whether its slide out is running, a counter that restarts either slide, and one
    /// bumped at every open and close (the task that puts the window away after the slide out sees a newer one and does nothing).
    c_slide: bool,
    c_exiting: bool,
    c_anim_n: usize,
    c_seq: u64,
    c_expanded: HashSet<String>,
    /// Where the Center sits: right edge, top, in device px, and the monitor's scale.
    c_anchor: Option<(i32, i32, f32)>,
}
impl Global for Host {}

fn host(cx: &mut App) -> &mut Host {
    if !cx.has_global::<Host>() {
        cx.set_global(Host::default());
    }
    cx.global_mut::<Host>()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn dnd_now(h: &Host) -> bool {
    h.dnd_setting || rf_win::sysstatus::toggles::is_dnd()
}

// ------------------------------------------------------------------ the settings and the source

/// Takes the settings in: starts or stops the listener and shows or removes everything.
pub fn sync(cx: &mut App, s: &Settings) {
    let on = s.topbar_notif_banners;
    {
        let h = host(cx);
        h.position = s.topbar_notif_position;
        h.sound = s.topbar_notif_sound;
        h.sound_file = s.topbar_notif_sound_file.clone();
        h.dnd_setting = s.topbar_notif_dnd;
        h.model.banners_on = on;
        h.model.dnd = dnd_now(h);
    }
    ACTIVE.store(on, Ordering::Relaxed);
    if on {
        start_listener(cx);
    } else {
        stop_all(cx);
    }
}

fn stop_all(cx: &mut App) {
    close_center(cx);
    let (bwin, cwin) = {
        let h = host(cx);
        h.watch = None;
        h.model = Model::default();
        h.hovered = false;
        h.leaving.clear();
        h.b_expanded.clear();
        h.c_expanded.clear();
        (h.bwin.take(), h.cwin.take())
    };
    UNREAD.store(0, Ordering::Relaxed);
    if let Some((w, hwnd)) = bwin {
        rf_win::dock::panel::hide(hwnd);
        destroy(cx, w.into());
    }
    if let Some((w, hwnd)) = cwin {
        rf_win::dock::panel::hide(hwnd);
        destroy(cx, w.into());
    }
    cx.refresh_windows();
}

fn destroy(cx: &mut App, win: AnyWindowHandle) {
    cx.defer(move |cx| {
        let _ = win.update(cx, |_, window, _| window.remove_window());
    });
}

fn start_listener(cx: &mut App) {
    if host(cx).watch.is_some() {
        return;
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Snapshot>();
    let watch = listener::watch(toasts::POLL_EVERY, move |s| {
        let _ = tx.unbounded_send(s.clone());
    });
    host(cx).watch = Some(watch);
    cx.spawn(async move |cx| {
        while let Some(s) = rx.next().await {
            if !cx.update(|cx| on_snapshot(cx, &s)) {
                break;
            }
        }
    })
    .detach();
}

/// False once the setting went off (the reading is dropped and the loop ends).
fn on_snapshot(cx: &mut App, snap: &Snapshot) -> bool {
    let (sound, file, fresh) = {
        let h = host(cx);
        if h.watch.is_none() {
            return false;
        }
        h.model.dnd = dnd_now(h);
        let before = h.model.banners.first().map(|b| b.key);
        h.model.apply_snapshot(snap, unix_now());
        let after = h.model.banners.first().map(|b| b.key);
        (h.sound, h.sound_file.clone(), after.is_some() && after != before)
    };
    if fresh {
        play(sound, &file);
    }
    after_model_change(cx);
    true
}

/// `rustyfiles --notify` reached the bar.
pub fn push_own(cx: &mut App, title: &str, body: &str, app: &str) {
    if !active() {
        return;
    }
    let (sound, file, banner) = {
        let h = host(cx);
        h.model.dnd = dnd_now(h);
        let key = h.model.add_own(title, body, app, unix_now());
        (h.sound, h.sound_file.clone(), h.model.banners.iter().any(|b| b.key == key))
    };
    if banner {
        play(sound, &file);
    }
    after_model_change(cx);
}

fn play(mode: u8, file: &str) {
    match mode {
        0 => rf_win::topbar_notif::play_chime(),
        1 => rf_win::topbar_notif::play_windows_default(),
        2 => {
            if file.trim().is_empty() || !rf_win::topbar_notif::play_file(file) {
                rf_win::topbar_notif::play_chime();
            }
        }
        _ => {}
    }
}

/// The bar is hidden (a full-screen program): both windows go.
pub fn hide_all(cx: &mut App) {
    close_center(cx);
    let had = {
        let h = host(cx);
        h.model.dismiss_banners();
        h.leaving.clear();
        h.model.banners_on
    };
    if had {
        after_model_change(cx);
    }
}

// ------------------------------------------------------------------ after every change

fn after_model_change(cx: &mut App) {
    let center_open = {
        let h = host(cx);
        let keys: HashSet<u64> = h.model.banners.iter().map(|b| b.key).collect();
        h.leaving.retain(|k| keys.contains(k));
        h.b_expanded.retain(|id| h.model.items.iter().any(|i| notif::group_id_of(i) == *id));
        h.c_expanded.retain(|id| h.model.items.iter().any(|i| notif::group_id_of(i) == *id));
        UNREAD.store(h.model.unread(), Ordering::Relaxed);
        h.copen
    };
    sync_banner_window(cx);
    if center_open {
        place_center(cx, false);
    }
    cx.refresh_windows();
    ensure_ticker(cx);
}

fn ensure_ticker(cx: &mut App) {
    {
        let h = host(cx);
        if h.ticking || h.model.banners.is_empty() {
            return;
        }
        h.ticking = true;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(TICK_MS)).await;
            if !cx.update(tick) {
                break;
            }
        }
    })
    .detach();
}

/// One step of the banner clock. False when there is nothing left to time.
fn tick(cx: &mut App) -> bool {
    let (left, empty) = {
        let h = host(cx);
        if h.watch.is_none() {
            h.ticking = false;
            return false;
        }
        let hovered = h.hovered;
        let left = h.model.tick(TICK_MS as i64, hovered);
        (left, h.model.banners.is_empty())
    };
    if empty {
        host(cx).ticking = false;
        after_model_change(cx);
        return false;
    }
    if left {
        after_model_change(cx);
    } else {
        cx.refresh_windows();
    }
    true
}

fn set_hovered(cx: &mut App, on: bool) {
    let h = host(cx);
    if h.hovered == on {
        return;
    }
    h.hovered = on;
    if on {
        let leaving = h.leaving.clone();
        for b in &mut h.model.banners {
            if !leaving.contains(&b.key) && b.ms_left < HOVER_KEEP_MS {
                b.ms_left = HOVER_KEEP_MS;
            }
        }
    }
    cx.refresh_windows();
}

// ------------------------------------------------------------------ what the user does

fn activate_app(cx: &mut App, item: &Item) {
    if item.app_id.trim().is_empty() {
        return;
    }
    let app = rf_win::apps::App { name: item.app.clone(), id: item.app_id.clone() };
    cx.background_executor()
        .spawn(async move {
            let groups = rf_win::dock::identity::running_groups();
            let window = groups
                .iter()
                .find(|(g, _)| g.eq_ignore_ascii_case(app.id.trim()))
                .and_then(|(_, tasks)| tasks.first())
                .map(|t| t.hwnd);
            if let Some(hwnd) = window {
                rf_win::dock::launch::activate(hwnd);
            } else if let Err(e) = rf_win::dock::startapps::launch(&app) {
                log::debug!("notifications: cannot start the program: {e:#}");
            }
        })
        .detach();
}

/// Slides one banner out; the notification stays in the Center.
fn dismiss_banner(cx: &mut App, key: u64) {
    host(cx).leaving.insert(key);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(OUT_MS as u64)).await;
        cx.update(|cx| {
            let h = host(cx);
            h.leaving.remove(&key);
            h.model.banners.retain(|b| b.key != key);
            after_model_change(cx);
        });
    })
    .detach();
}

fn dismiss_group_banners(cx: &mut App, group: &str) {
    let keys: Vec<u64> = {
        let h = host(cx);
        h.model.banners.iter().filter(|b| h.model.item(b.key).is_some_and(|i| notif::group_id_of(i) == group)).map(|b| b.key).collect()
    };
    for k in keys {
        dismiss_banner(cx, k);
    }
}

/// A click on a banner: the program comes forward and the banner leaves.
fn open_item(cx: &mut App, key: u64) {
    let item = {
        let h = host(cx);
        if let Some(i) = h.model.items.iter_mut().find(|i| i.key == key) {
            i.read = true;
        }
        h.model.item(key).cloned()
    };
    if let Some(item) = item {
        activate_app(cx, &item);
    }
    dismiss_banner(cx, key);
}

fn remove_in_windows(cx: &mut App, ids: Vec<u32>) {
    let h = host(cx);
    if !h.model.remove_ok {
        return;
    }
    if let Some(w) = &h.watch {
        for id in ids {
            w.remove(id);
        }
    }
}

fn dismiss_item(cx: &mut App, key: u64) {
    let id = host(cx).model.dismiss_item(key);
    remove_in_windows(cx, id.into_iter().collect());
    after_model_change(cx);
}

fn clear_group(cx: &mut App, group: &str) {
    let ids = host(cx).model.clear_group(group);
    remove_in_windows(cx, ids);
    after_model_change(cx);
}

fn clear_all(cx: &mut App) {
    let ids = host(cx).model.clear_all();
    remove_in_windows(cx, ids);
    after_model_change(cx);
}

fn toggle_b_expanded(cx: &mut App, group: &str) {
    let h = host(cx);
    if !h.b_expanded.remove(group) {
        h.b_expanded.insert(group.to_string());
    }
    // looking at it again: the clock restarts
    for b in &mut h.model.banners {
        b.ms_left = b.ms_left.max(HOVER_KEEP_MS);
    }
    after_model_change(cx);
}

fn toggle_c_expanded(cx: &mut App, group: &str) {
    let h = host(cx);
    if !h.c_expanded.remove(group) {
        h.c_expanded.insert(group.to_string());
    }
    after_model_change(cx);
}

// ------------------------------------------------------------------ small drawing helpers

fn app_name(item: &Item) -> String {
    let n = item.app.trim();
    if n.is_empty() { item.app_id.trim().to_string() } else { n.to_string() }
}

fn time_label(at: i64) -> String {
    match notif::age(at, unix_now()) {
        Age::Now => crate::t!("şimdi").to_string(),
        Age::Minutes(m) => format!("{m}m"),
        Age::Hours(h) => format!("{h}h"),
        Age::Yesterday => crate::t!("dün").to_string(),
        Age::Old => String::new(),
    }
}

/// The body as the card shows it: one line of text, cut where two lines would end.
fn body_text(item: &Item) -> String {
    let flat: String = item.body.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 80 {
        let mut s: String = flat.chars().take(79).collect();
        s.push('\u{2026}');
        s
    } else {
        flat
    }
}

fn body_lines(item: &Item, m: &Metrics) -> usize {
    let b = body_text(item);
    if b.is_empty() {
        return 0;
    }
    let per_line = ((m.w - 2.0 * m.pad - ICON - m.gap) / 6.8) as usize;
    if b.chars().count() <= per_line { 1 } else { 2 }
}

fn card_h(item: &Item, m: &Metrics) -> f32 {
    let text: f32 = 14.0 + 2.0 + 17.0
        + match body_lines(item, m) {
            0 => 0.0,
            1 => 2.0 + 16.0,
            _ => 2.0 + 32.0,
        };
    text.max(ICON) + 2.0 * m.pad
}

/// The glass of the mockup: a dark tint, a light gradient over it, a hairline border and a highlight on the top edge.
fn glass(radius: f32, tint_alpha: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(Tint::new(GLASS_TINT, tint_alpha).hsla())
        .border_1()
        .border_color(Tint::new(0xFFFFFF, 0.22).hsla())
        .child(div().absolute().top_0().left_0().size_full().bg(linear_gradient(
            180.,
            linear_color_stop(Tint::new(0xFFFFFF, 0.14).hsla(), 0.),
            linear_color_stop(Tint::new(0xFFFFFF, 0.04).hsla(), 1.),
        )))
        .child(div().absolute().top_0().left(px(radius * 0.6)).right(px(radius * 0.6)).h(px(1.)).bg(Tint::new(0xFFFFFF, 0.42).hsla()))
}

fn placeholder_colours(name: &str) -> (u32, u32) {
    const SETS: [(u32, u32); 5] = [(0x5BE36A, 0x1FB33A), (0x4AA8FF, 0x0A64E8), (0xFF7A70, 0xE5322A), (0xFFB340, 0xE08A00), (0xB07CFF, 0x6A3DE8)];
    SETS[name.bytes().map(|b| b as usize).sum::<usize>() % SETS.len()]
}

/// A program's picture, a first-letter box in a gradient until it has arrived.
fn picture(cx: &mut App, app_id: &str, name: &str) -> AnyElement {
    let scale = host(cx).scale.max(1.0);
    let px_size = (ICON * scale).ceil() as u32;
    let key = format!("n:{app_id}@{px_size}");
    if !app_id.trim().is_empty() {
        if let Some(img) = host(cx).icons.get(&key) {
            return div().size(px(ICON)).flex_shrink_0().rounded(px(9.)).overflow_hidden().child(gpui_kit::img(img).size(px(ICON))).into_any_element();
        }
        if host(cx).icons.start_loading(&key, Instant::now()) {
            let (k, src) = (key.clone(), IconSource::Packaged(app_id.to_string()));
            cx.spawn(async move |cx| {
                let srcs = vec![src];
                let bgra = cx.background_executor().spawn(async move { icons::load_bgra(&srcs, px_size) }).await;
                let retry = cx.update(|cx| {
                    let retry = host(cx).icons.finish(&k, bgra.and_then(icons::to_image), Instant::now());
                    cx.refresh_windows();
                    retry
                });
                if retry {
                    cx.background_executor().timer(icons::RETRY_AFTER).await;
                    cx.update(|cx| cx.refresh_windows());
                }
            })
            .detach();
        }
    }
    let (from, to) = placeholder_colours(name);
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    div()
        .size(px(ICON))
        .flex_shrink_0()
        .rounded(px(9.))
        .bg(linear_gradient(135., linear_color_stop(rgb(from), 0.), linear_color_stop(rgb(to), 1.)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui_kit::white())
        .child(initial)
        .into_any_element()
}

fn small_button(id: impl Into<ElementId>, size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size / 2.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(Tint::new(0xFFFFFF, 0.2).hsla())
        .hover(|s| s.bg(Tint::new(0xFFFFFF, 0.32).hsla()))
        .child(Icon::new(L::X).size(px(size * 0.5)).text_color(txt()))
}

/// The inside of one card: picture, app name (and how many are stacked), time or the x, title, body.
fn card_visual(cx: &mut App, item: &Item, m: &Metrics, count: usize, x: Option<AnyElement>, x_replaces_time: bool, tint_alpha: f32) -> Div {
    let name = app_name(item);
    let lines = body_lines(item, m);
    let h = card_h(item, m);
    let pic = picture(cx, &item.app_id, &name);
    let time = time_label(item.at);
    let mut head = div().h(px(14.)).flex().items_center().gap(px(6.)).text_size(px(11.)).text_color(dim()).child(
        div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.to_uppercase()),
    );
    if count > 1 {
        head = head.child(div().flex_shrink_0().px(px(5.)).rounded(px(7.)).bg(Tint::new(0xFFFFFF, 0.18).hsla()).text_color(txt()).child(count.to_string()));
    }
    head = head.child(div().flex_1());
    match x {
        Some(x) if x_replaces_time => head = head.child(x),
        Some(x) => head = head.child(div().flex_shrink_0().child(time)).child(x),
        None => head = head.child(div().flex_shrink_0().child(time)),
    }
    let mut col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(head)
        .child(
            div()
                .h(px(17.))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(txt())
                .child(item.title.clone()),
        );
    if lines > 0 {
        col = col.child(
            div()
                .h(px(16. * lines as f32))
                .overflow_hidden()
                .text_size(px(12.5))
                .line_height(px(16.))
                .text_color(Tint::new(0xFFFFFF, 0.85).hsla())
                .child(body_text(item)),
        );
    }
    glass(m.radius, tint_alpha).w(px(m.w)).h(px(h)).child(
        div().relative().size_full().px(px(m.pad)).flex().items_center().gap(px(m.gap)).child(pic).child(col),
    )
}

/// The cards behind the front one of a collapsed stack: only their lower edge shows.
fn stack_back(m: &Metrics, front_h: f32, depth: usize) -> Div {
    let inset = 8.0 * depth as f32;
    let alpha = if depth == 1 { 0.7 } else { 0.45 };
    glass(m.radius, alpha).absolute().top(px(8.0 * depth as f32)).left(px(inset)).w(px(m.w - 2.0 * inset)).h(px(front_h))
}

fn strips(n: usize) -> usize {
    n.saturating_sub(1).min(2)
}

/// Height of a collapsed stack: the front card and the edges of the ones behind it.
fn stack_h(front: &Item, n: usize, m: &Metrics) -> f32 {
    card_h(front, m) + 8.0 * strips(n) as f32
}

fn more_text(n: usize) -> String {
    format!("+{n} {}", crate::t!("daha"))
}

/// Slides a card in from under the bar, or out again when it is leaving.
fn slid(el: Div, id: u64, leaving: bool) -> AnyElement {
    if leaving {
        el.with_animation(("notif-out", id), Animation::new(Duration::from_millis(OUT_MS as u64)).with_easing(ease_out_quint()), |el, t| {
            el.relative().top(px(-40.0 * t)).opacity(1.0 - t)
        })
        .into_any_element()
    } else {
        el.with_animation(("notif-in", id), Animation::new(Duration::from_millis(300)).with_easing(ease_out_quint()), |el, t| {
            let k = rf_win::dock::spring::curve_with(t, 0.2);
            el.relative().top(px(-48.0 * (1.0 - k))).opacity(t.min(1.0))
        })
        .into_any_element()
    }
}

// ------------------------------------------------------------------ placing the windows

fn monitor_for(monitor: Option<isize>) -> Option<rf_win::dock::MonitorInfo> {
    let clicked = monitor.and_then(|m| rf_win::dock::monitors::displays().into_iter().map(|d| d.info).find(|i| i.handle == m));
    clicked.or_else(rf_win::dock::primary_monitor)
}

/// Shows (or moves, or resizes) a window without taking the focus. A new window is placed again a few times: the toolkit settles
/// it at its creation rectangle a moment after it is shown.
fn show_window(cx: &mut App, hwnd: isize, rect: Rect, fresh: bool, still_wanted: fn(&mut App) -> bool) {
    let dark = rf_win::accent::system_is_dark();
    cx.spawn(async move |cx| {
        rf_win::window::set_dark_mode(hwnd, dark);
        rf_win::dock::panel::show_at(hwnd, rect);
        rf_win::window::bring_to_front_quietly(hwnd);
        if fresh {
            for ms in [40u64, 90, 160, 300] {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                if !cx.update(still_wanted) {
                    break;
                }
                rf_win::dock::panel::show_at(hwnd, rect);
            }
        }
    })
    .detach();
}

fn popup_options(w: f32, h: f32, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(w), px(h))))),
        display_id: cx.primary_display().map(|d| d.id()),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        inactive_frame_interval: None,
        ..Default::default()
    }
}

// ------------------------------------------------------------------ the banners

/// The banner rows grouped by program, in the order they arrived: (group id, items newest first).
fn banner_groups(h: &Host) -> (Vec<(String, Vec<Item>)>, usize) {
    let (rows, more) = h.model.banner_rows();
    let mut out: Vec<(String, Vec<Item>)> = Vec::new();
    for item in rows {
        let id = notif::group_id_of(&item);
        match out.iter_mut().find(|(g, _)| *g == id) {
            Some((_, v)) => v.push(item),
            None => out.push((id, vec![item])),
        }
    }
    (out, more)
}

/// Height of the banner window in logical px, from the same numbers the cards are drawn with.
fn banner_height(h: &Host) -> f32 {
    let (groups, more) = banner_groups(h);
    let mut total = PAD_TOP + PAD_BOTTOM;
    let mut parts = 0usize;
    for (id, items) in &groups {
        parts += 1;
        total += if items.len() == 1 || h.b_expanded.contains(id) {
            items.iter().map(|i| card_h(i, &BANNER_M)).sum::<f32>() + GAP * (items.len() as f32 - 1.0)
        } else {
            stack_h(&items[0], items.len(), &BANNER_M)
        };
    }
    if more > 0 {
        parts += 1;
        total += 16.0;
    }
    total + GAP * parts.saturating_sub(1) as f32
}

fn banner_wanted(cx: &mut App) -> bool {
    !host(cx).model.banners.is_empty()
}

fn sync_banner_window(cx: &mut App) {
    let want = !host(cx).model.banners.is_empty();
    if !want {
        let gone = {
            let h = host(cx);
            h.hovered = false;
            h.b_expanded.clear();
            h.bwin.take()
        };
        if let Some((w, hwnd)) = gone {
            rf_win::dock::panel::hide(hwnd);
            destroy(cx, w.into());
        }
        return;
    }
    let Some(mon) = monitor_for(None) else { return };
    let scale = mon.scale();
    host(cx).scale = scale;
    let fresh = host(cx).bwin.is_none();
    let hwnd = match host(cx).bwin {
        Some((_, hwnd)) => hwnd,
        None => {
            let opts = popup_options(BANNER_W + 2.0 * PAD_X, 120.0, cx);
            let handle = match cx.open_window(opts, |_, cx| cx.new(|_| BannerView { drag: None, swiped: false })) {
                Ok(h) => h,
                Err(e) => {
                    log::error!("notifications: cannot make the banner window: {e:#}");
                    return;
                }
            };
            let Some(hwnd) = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok().filter(|h| *h != 0) else {
                return;
            };
            host(cx).bwin = Some((handle, hwnd));
            hwnd
        }
    };
    let (height, position) = {
        let h = host(cx);
        (banner_height(h), h.position)
    };
    let w = ((BANNER_W + 2.0 * PAD_X) * scale).round() as i32;
    let left = if position == 1 {
        mon.work.right - w - (MARGIN * scale).round() as i32
    } else {
        (mon.work.left + mon.work.right) / 2 - w / 2
    };
    let top = mon.work.top;
    let rect = Rect::new(left, top, left + w, top + (height * scale).round() as i32);
    show_window(cx, hwnd, rect, fresh, banner_wanted);
}

struct BannerView {
    /// A press on a card: its key and where it began (logical y).
    drag: Option<(u64, f32)>,
    /// A swipe took the banner: the click that ends it is not a click on the card.
    swiped: bool,
}

impl Render for BannerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (groups, more, hovered, expanded, leaving, ms_left) = {
            let h = host(cx);
            let (groups, more) = banner_groups(h);
            let ms: Vec<(u64, i64)> = h.model.banners.iter().map(|b| (b.key, b.ms_left)).collect();
            (groups, more, h.hovered, h.b_expanded.clone(), h.leaving.clone(), ms)
        };
        let is_leaving = |key: u64| leaving.contains(&key) || ms_left.iter().any(|(k, ms)| *k == key && *ms <= OUT_MS);

        let mut col = div().flex().flex_col().gap(px(GAP)).w(px(BANNER_W));
        for (gid, items) in groups {
            let n = items.len();
            if n == 1 || expanded.contains(&gid) {
                let mut cards = div().flex().flex_col().gap(px(GAP)).flex_shrink_0();
                for item in items {
                    cards = cards.child(self.banner_card(cx, &item, 1, is_leaving(item.key), hovered));
                }
                col = col.child(cards);
            } else {
                let all_leaving = items.iter().all(|i| is_leaving(i.key));
                col = col.child(self.banner_stack(cx, &gid, &items, all_leaving, hovered));
            }
        }
        if more > 0 {
            col = col.child(div().h(px(16.)).flex().justify_center().text_size(px(11.)).text_color(dim()).child(more_text(more)));
        }
        div()
            .id("notif-banners")
            .size_full()
            .pt(px(PAD_TOP))
            .px(px(PAD_X))
            .on_hover(cx.listener(|_, on: &bool, _, cx| set_hovered(cx, *on)))
            .child(col)
    }
}

impl BannerView {
    fn press_handlers(&self, el: Stateful<Div>, key: u64, group: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let g_move = group.clone();
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                this.drag = Some((key, f32::from(ev.position.y)));
                this.swiped = false;
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            let Some((k, y0)) = this.drag else { return };
            if ev.pressed_button != Some(MouseButton::Left) {
                this.drag = None;
                return;
            }
            if y0 - f32::from(ev.position.y) > SWIPE_PX {
                this.drag = None;
                this.swiped = true;
                match &g_move {
                    Some(g) => dismiss_group_banners(cx, g),
                    None => dismiss_banner(cx, k),
                }
            }
        }))
        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None))
    }

    /// One banner: a card that opens its program on a click, leaves on a swipe up and has an x while the pointer is on it.
    fn banner_card(&mut self, cx: &mut Context<Self>, item: &Item, count: usize, leaving: bool, hovered: bool) -> AnyElement {
        let key = item.key;
        let x = hovered.then(|| {
            small_button(("notif-x", key), 16.)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    dismiss_banner(cx, key);
                }))
                .into_any_element()
        });
        let visual = card_visual(cx, item, &BANNER_M, count, x, true, 0.82).shadow_lg();
        let card = visual.id(("notif-card", key)).cursor_pointer();
        let card = self.press_handlers(card, key, None, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if std::mem::take(&mut this.swiped) {
                return;
            }
            open_item(cx, key);
        }));
        slid(div().flex_shrink_0().child(card), key, leaving)
    }

    /// Several banners of one program, folded: the newest in front, a click unfolds them.
    fn banner_stack(&mut self, cx: &mut Context<Self>, gid: &str, items: &[Item], leaving: bool, hovered: bool) -> AnyElement {
        let front = &items[0];
        let key = front.key;
        let n = items.len();
        let front_h = card_h(front, &BANNER_M);
        let gid_s = gid.to_string();
        let x = hovered.then(|| {
            let g = gid_s.clone();
            small_button(("notif-x", key), 16.)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    dismiss_group_banners(cx, &g);
                }))
                .into_any_element()
        });
        let mut wrap = div().relative().w(px(BANNER_W)).h(px(stack_h(front, n, &BANNER_M))).flex_shrink_0();
        for depth in (1..=strips(n)).rev() {
            wrap = wrap.child(stack_back(&BANNER_M, front_h, depth));
        }
        let visual = card_visual(cx, front, &BANNER_M, n, x, true, 0.82).shadow_lg().absolute().top_0().left_0();
        let card = visual.id(("notif-stack", key)).cursor_pointer();
        let g_click = gid_s.clone();
        let card = self.press_handlers(card, key, Some(gid_s), cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if std::mem::take(&mut this.swiped) {
                return;
            }
            toggle_b_expanded(cx, &g_click);
        }));
        slid(wrap.child(card), key, leaving)
    }
}

// ------------------------------------------------------------------ the Center

fn card_stack_h(items: &[crate::topbar::notif::Item], expanded: bool) -> f32 {
    let m = &CENTER_M;
    if items.len() == 1 || expanded {
        let shown = items.len().min(EXPANDED_CAP);
        let mut h = items[..shown].iter().map(|i| card_h(i, m)).sum::<f32>() + GAP * (shown as f32 - 1.0);
        if items.len() > shown {
            h += 6.0 + 16.0;
        }
        h
    } else {
        stack_h(&items[0], items.len(), m) + 4.0 + 16.0
    }
}

const C_PAD: f32 = 14.0;
const C_HEADER: f32 = 28.0;
const C_GAP: f32 = 12.0;
const C_GROUP_HEAD: f32 = 18.0;
const C_GROUP_GAP: f32 = 12.0;
const C_FOOT: f32 = 34.0;
const C_EMPTY: f32 = 96.0;
const C_NOTE: f32 = 44.0;

/// (window height, list height, content height) of the Center, logical px.
fn center_height(h: &Host) -> (f32, f32, f32) {
    let groups = h.model.groups();
    let mut content = if groups.is_empty() { C_EMPTY } else { 0.0 };
    for (i, g) in groups.iter().enumerate() {
        if i > 0 {
            content += C_GROUP_GAP;
        }
        content += C_GROUP_HEAD + 6.0 + card_stack_h(&g.items, h.c_expanded.contains(&g.id));
    }
    if note_for(h.model.access).is_some() {
        content += C_NOTE + if groups.is_empty() { 0.0 } else { C_GAP };
    }
    let list = content.min(LIST_MAX);
    let foot = if groups.is_empty() { 0.0 } else { C_GAP + C_FOOT };
    (C_PAD * 2.0 + C_HEADER + C_GAP + list + foot, list, content)
}

/// The line shown when Windows does not let the Center read the list.
fn note_for(access: Option<Access>) -> Option<&'static str> {
    match access {
        Some(a) if !a.may_read() => Some(crate::t!("Windows bildirimlere erişim vermiyor. Gizlilik ayarlarında izin ver.")),
        _ => None,
    }
}

/// The bell: opens the Center under the bar, or closes it.
pub fn toggle(cx: &mut App, monitor: Option<isize>) {
    let (open, recent) = {
        let h = host(cx);
        (h.copen, h.cclosed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD))
    };
    if open {
        close_center(cx);
    } else if !recent {
        open_center(cx, monitor);
    }
}

fn center_wanted(cx: &mut App) -> bool {
    host(cx).copen
}

fn open_center(cx: &mut App, monitor: Option<isize>) {
    let Some(mon) = monitor_for(monitor) else { return };
    let scale = mon.scale();
    let fresh = host(cx).cwin.is_none();
    let slide = super::motion::slide_on();
    host(cx).c_slide = slide;
    let (win, hwnd) = match host(cx).cwin {
        Some(c) => c,
        None => {
            let opts = popup_options(CENTER_W, 300.0, cx);
            let handle = match cx.open_window(opts, |window, cx| cx.new(|cx| CenterView::new(window, cx))) {
                Ok(h) => h,
                Err(e) => {
                    log::error!("notifications: cannot make the Center window: {e:#}");
                    return;
                }
            };
            let _ = handle.update(cx, |_, window, cx| {
                window.on_window_should_close(cx, move |_, cx| {
                    cx.defer(close_center);
                    false
                });
            });
            let Some(hwnd) = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok().filter(|h| *h != 0) else {
                return;
            };
            host(cx).cwin = Some((handle, hwnd));
            (handle, hwnd)
        }
    };
    {
        let h = host(cx);
        h.scale = scale;
        h.copen = true;
        h.c_exiting = false;
        h.c_anim_n += 1;
        h.c_seq += 1;
        h.model.center_open = true;
        h.model.mark_all_read();
        h.c_anchor = Some((mon.work.right - (MARGIN * scale).round() as i32, mon.work.top + (MARGIN * scale).round() as i32, scale));
        UNREAD.store(0, Ordering::Relaxed);
    }
    place_center(cx, fresh);
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            let _ = win.update(cx, |v, window, cx| {
                window.activate_window();
                window.focus(&v.focus, cx);
            });
        });
    })
    .detach();
    cx.refresh_windows();
}

/// Puts the Center where it belongs with the height its content needs.
fn place_center(cx: &mut App, fresh: bool) {
    let (hwnd, height, anchor) = {
        let h = host(cx);
        let Some((_, hwnd)) = h.cwin else { return };
        let Some(anchor) = h.c_anchor else { return };
        (hwnd, center_height(h).0, anchor)
    };
    let (right, top, scale) = anchor;
    let rect = Rect::new(right - (CENTER_W * scale).round() as i32, top, right, top + (height * scale).round() as i32);
    show_window(cx, hwnd, rect, fresh, center_wanted);
}

pub fn close_center(cx: &mut App) {
    let (hwnd, seq, slide) = {
        let h = host(cx);
        if !h.copen {
            return;
        }
        h.copen = false;
        h.model.center_open = false;
        h.cclosed_at = Some(Instant::now());
        h.c_expanded.clear();
        h.c_seq += 1;
        let slide = h.c_slide && h.cwin.is_some();
        if slide {
            h.c_exiting = true;
            h.c_anim_n += 1;
        }
        (h.cwin.map(|c| c.1), h.c_seq, slide)
    };
    let Some(hwnd) = hwnd else { return };
    if !slide {
        rf_win::dock::panel::hide(hwnd);
        return;
    }
    // the quick slide out, then the window is put away (unless the Center was opened again meanwhile)
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(super::motion::OUT_MS + 30)).await;
        cx.update(|cx| {
            let h = host(cx);
            if h.c_seq == seq && !h.copen {
                h.c_exiting = false;
                rf_win::dock::panel::hide(hwnd);
            }
        });
    })
    .detach();
}

struct CenterView {
    focus: FocusHandle,
    _lost: Subscription,
}

impl CenterView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _lost = crate::fluent_menu::observe_lost(window, cx, |_, _, cx| cx.defer(close_center));
        Self { focus: cx.focus_handle(), _lost }
    }

    fn group_head(&self, cx: &mut Context<Self>, gid: &str, name: &str, count: usize, expanded: bool) -> AnyElement {
        let g_clear = gid.to_string();
        let g_fold = gid.to_string();
        let mut head = div().id(("c-head", gid.len() as u64 + count as u64)).h(px(C_GROUP_HEAD)).flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(dim());
        head = head.child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.to_string()));
        if count > 1 {
            head = head.child(div().flex_shrink_0().child(format!("\u{00B7} {count}")));
        }
        head = head.child(div().flex_1());
        if count > 1 {
            let fold = div()
                .id(SharedString::from(format!("c-fold-{gid}")))
                .cursor_pointer()
                .text_color(dim())
                .hover(|s| s.text_color(txt()))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| toggle_c_expanded(cx, &g_fold)))
                .child(Icon::new(if expanded { L::ChevronDown } else { L::ChevronRight }).size(px(12.)).text_color(dim()));
            head = head.child(fold);
        }
        head.child(small_button(SharedString::from(format!("c-clear-{gid}")), 18.).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| clear_group(cx, &g_clear)))).into_any_element()
    }

    fn center_card(&self, cx: &mut Context<Self>, item: &Item, count: usize, group: Option<String>) -> Stateful<Div> {
        let key = item.key;
        let x = small_button(("c-x", key), 16.)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                dismiss_item(cx, key);
            }))
            .into_any_element();
        let visual = card_visual(cx, item, &CENTER_M, count, Some(x), false, 0.55);
        let item_c = item.clone();
        visual.id(("c-card", key)).cursor_pointer().on_click(cx.listener(move |_, _: &ClickEvent, _, cx| match &group {
            Some(g) => toggle_c_expanded(cx, g),
            None => {
                activate_app(cx, &item_c);
                close_center(cx);
            }
        }))
    }
}

impl Render for CenterView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (groups, expanded, access, (_, list_h, content_h)) = {
            let h = host(cx);
            (h.model.groups(), h.c_expanded.clone(), h.model.access, center_height(h))
        };
        let (slide, exiting, anim_n) = {
            let h = host(cx);
            (h.c_slide, h.c_exiting, h.c_anim_n)
        };
        let m = &CENTER_M;
        let mut list = div().flex().flex_col().gap(px(C_GROUP_GAP)).w(px(m.w));
        if let Some(note) = note_for(access) {
            list = list.child(
                div()
                    .id("c-note")
                    .h(px(C_NOTE))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .px(px(12.))
                    .rounded(px(16.))
                    .bg(Tint::new(0xFFB340, 0.18).hsla())
                    .text_size(px(12.))
                    .text_color(txt())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::dock::panel_parts::open_uri(toasts::PRIVACY_PAGE);
                        close_center(cx);
                    }))
                    .child(note),
            );
        }
        if groups.is_empty() {
            list = list.child(
                div().h(px(C_EMPTY)).flex_shrink_0().flex().flex_col().items_center().justify_center().gap(px(8.)).text_size(px(13.)).text_color(dim())
                    .child(Icon::new(L::Bell).size(px(22.)).text_color(dim()))
                    .child(crate::t!("Bildirim yok")),
            );
        }
        for g in groups {
            let name = if g.app.trim().is_empty() { g.app_id.trim().to_string() } else { g.app.trim().to_string() };
            let open = g.items.len() == 1 || expanded.contains(&g.id);
            let mut block = div().flex().flex_col().gap(px(6.)).flex_shrink_0().child(self.group_head(cx, &g.id, &name, g.items.len(), open));
            if open {
                let shown = g.items.len().min(EXPANDED_CAP);
                let mut cards = div().flex().flex_col().gap(px(GAP));
                for item in &g.items[..shown] {
                    cards = cards.child(self.center_card(cx, item, 1, None));
                }
                block = block.child(cards);
                if g.items.len() > shown {
                    block = block.child(div().h(px(16.)).text_size(px(11.)).text_color(dim()).child(more_text(g.items.len() - shown)));
                }
            } else {
                let front = &g.items[0];
                let front_h = card_h(front, m);
                let mut wrap = div().relative().w(px(m.w)).h(px(stack_h(front, g.items.len(), m)));
                for depth in (1..=strips(g.items.len())).rev() {
                    wrap = wrap.child(stack_back(m, front_h, depth));
                }
                let card = self.center_card(cx, front, g.items.len(), Some(g.id.clone())).absolute().top_0().left_0();
                block = block.child(wrap.child(card)).child(div().h(px(16.)).text_size(px(11.)).text_color(dim()).child(more_text(g.items.len() - 1)));
            }
            list = list.child(block);
        }

        let header = div()
            .h(px(C_HEADER))
            .flex()
            .items_center()
            .child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(txt()).child(crate::t!("Bildirim Merkezi")))
            .child(small_button("c-close", 26.).on_click(cx.listener(|_, _: &ClickEvent, _, cx| close_center(cx))));

        let scroller = div().id("c-list").h(px(list_h)).w(px(m.w)).when(content_h > list_h, |d| d.overflow_y_scroll()).overflow_hidden().child(list);
        let has_items = content_h > 0.0 && !host(cx).model.items.is_empty();
        let footer = has_items.then(|| {
            div().h(px(C_FOOT)).flex().items_center().justify_center().child(
                div()
                    .id("c-clear-all")
                    .h(px(28.))
                    .px(px(16.))
                    .rounded(px(14.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(Tint::new(0xFFFFFF, 0.16).hsla())
                    .hover(|s| s.bg(Tint::new(0xFFFFFF, 0.26).hsla()))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(txt())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| clear_all(cx)))
                    .child(crate::t!("Tümünü temizle")),
            )
        });
        let _ = CRIT;
        let root = glass(32.0, 0.80)
            .id("c-root")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key.as_str() != "escape" {
                    return;
                }
                cx.stop_propagation();
                cx.defer(close_center);
            }))
            .child(
                div()
                    .relative()
                    .size_full()
                    .p(px(C_PAD))
                    .flex()
                    .flex_col()
                    .gap(px(C_GAP))
                    .child(header)
                    .child(scroller)
                    .children(footer),
            );
        if exiting {
            root.relative()
                .with_animation(("c-out", anim_n), Animation::new(Duration::from_millis(super::motion::OUT_MS)), |el, t| {
                    let (o, y) = super::motion::exit_frame(t);
                    el.opacity(o).top(px(y))
                })
                .into_any_element()
        } else if slide {
            root.relative()
                .with_animation(("c-in", anim_n), Animation::new(Duration::from_millis(super::motion::IN_MS)), |el, t| {
                    let (o, y) = super::motion::enter_frame(t);
                    el.opacity(o).top(px(y))
                })
                .into_any_element()
        } else {
            root.into_any_element()
        }
    }
}
