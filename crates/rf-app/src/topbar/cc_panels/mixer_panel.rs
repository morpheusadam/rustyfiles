//! The mixer detail: one row for each program that plays on the default sound device, with its icon, a slider (drag, click or wheel)
//! and a mute button. Opened from the chevron beside the master volume. Nothing is read before it opens: the sessions are asked
//! for on a background task when it opens and again every second while it is shown; closing it drops the task and everything read.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::appvolume::{self, MixerDevice};
use rf_win::dock::IconSource;

use super::common::{fraction_at, pal};
use crate::dock::icons::{self, IconCache};
use crate::t;
use crate::topbar::cc_theme::{Tokens, v6};

const ROW_H: f32 = 56.0;
const ICON: f32 = 28.0;
const TRACK_H: f32 = 18.0;
/// How often the list is read again while the detail is shown.
const REFRESH: Duration = Duration::from_millis(1000);
/// After the user moved a slider, what Windows says about that row is not taken for this long (it would pull the handle back).
const HOLD: Duration = Duration::from_millis(1500);

#[derive(Clone)]
struct Drag(usize);

struct Ghost;
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Clone)]
struct Row {
    name: String,
    system: bool,
    exe: Option<std::path::PathBuf>,
    package: Option<String>,
    volume: f32,
    muted: bool,
}

pub struct MixerPanel {
    tokens: &'static Tokens,
    dark: bool,
    /// The default device's id (what a program's row is found by again).
    device: String,
    rows: Vec<Row>,
    loaded: bool,
    drag: Option<usize>,
    bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    /// The program last moved by the user and when.
    touched: Option<(String, Instant)>,
    icons: RefCell<IconCache>,
    live: Option<Task<()>>,
}

impl MixerPanel {
    pub fn new(tokens: &'static Tokens, _cx: &mut Context<Self>) -> Self {
        MixerPanel { tokens, dark: true, device: String::new(), rows: Vec::new(), loaded: false, drag: None, bounds: Vec::new(), touched: None, icons: RefCell::new(IconCache::default()), live: None }
    }

    #[allow(dead_code)]
    pub fn set_tokens(&mut self, tokens: &'static Tokens, cx: &mut Context<Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        cx.notify();
    }

    /// Reads the sessions now and then every second, until closed.
    pub fn on_open(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        self.live = Some(cx.spawn(async move |this, cx| {
            loop {
                let devices = cx.background_spawn(async { appvolume::mixer() }).await;
                if this.update(cx, |me, cx| me.apply(devices, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        }));
    }

    /// Stops reading and lets go of everything it read.
    pub fn on_close(&mut self, cx: &mut Context<Self>) {
        self.live = None;
        self.rows = Vec::new();
        self.device = String::new();
        self.bounds = Vec::new();
        self.drag = None;
        self.touched = None;
        self.loaded = false;
        self.icons.borrow_mut().clear();
        cx.notify();
    }

    fn apply(&mut self, devices: Vec<MixerDevice>, cx: &mut Context<Self>) {
        let Some(dev) = devices.into_iter().find(|d| d.default) else {
            self.rows.clear();
            self.loaded = true;
            cx.notify();
            return;
        };
        let held = self.touched.as_ref().filter(|(_, at)| at.elapsed() < HOLD).map(|(n, _)| n.clone());
        let old = std::mem::take(&mut self.rows);
        self.rows = dev
            .apps
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let mut r = Row { name: a.name, system: a.system, exe: a.exe, package: a.package, volume: a.level.volume, muted: a.level.muted };
                let busy = self.drag == Some(i) || held.as_deref() == Some(r.name.as_str());
                if busy {
                    if let Some(o) = old.iter().find(|o| o.name == r.name && o.system == r.system) {
                        r.volume = o.volume;
                        r.muted = o.muted;
                    }
                }
                r
            })
            .collect();
        self.device = dev.id;
        self.bounds.resize_with(self.rows.len(), Default::default);
        self.loaded = true;
        cx.notify();
    }

    fn set_level(&mut self, row: usize, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0.0, 1.0);
        let Some(r) = self.rows.get_mut(row) else { return };
        r.volume = volume;
        if volume > 0.0 {
            r.muted = false;
        }
        self.touched = Some((r.name.clone(), Instant::now()));
        appvolume::set_mixer_level(&self.device, &r.name, volume);
        cx.notify();
    }

    fn toggle_mute(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(r) = self.rows.get_mut(row) else { return };
        r.muted = !r.muted;
        self.touched = Some((r.name.clone(), Instant::now()));
        appvolume::set_mixer_mute(&self.device, &r.name, r.muted);
        cx.notify();
    }

    /// One wheel event: the same small steps as the master volume's slider, the percentage in the row follows at once.
    fn wheel(&mut self, row: usize, dy: f32, fine: bool, cx: &mut Context<Self>) {
        let Some(cur) = self.rows.get(row).map(|r| r.volume) else { return };
        let step = if fine { v6::WHEEL_STEP_FINE } else { v6::WHEEL_STEP };
        self.set_level(row, cur + dy.clamp(-4.0, 4.0) * step, cx);
    }

    /// A program's icon (its package's logo or its file's icon, loaded as the dock loads its own); a speaker for the system sounds,
    /// a box with the first letter until the icon has come.
    fn picture(&self, row: &Row, color: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let src = match (&row.package, &row.exe) {
            _ if row.system => None,
            (Some(id), _) => Some(IconSource::Packaged(id.clone())),
            (None, Some(exe)) => Some(IconSource::File(exe.clone())),
            (None, None) => None,
        };
        let Some(src) = src else {
            return Icon::new(L::Volume2).size(px(ICON * 0.7)).text_color(color).into_any_element();
        };
        let px_size = (ICON * 2.0).ceil() as u32;
        let key = format!("{src:?}@{px_size}");
        if let Some(img) = self.icons.borrow().get(&key) {
            return gpui_kit::img(img).size(px(ICON)).into_any_element();
        }
        if self.icons.borrow_mut().start_loading(&key, Instant::now()) {
            cx.spawn(async move |this, cx| {
                let srcs = vec![src];
                let bgra = cx.background_executor().spawn(async move { icons::load_bgra(&srcs, px_size) }).await;
                let retry = this.update(cx, |me, cx| {
                    let retry = me.icons.borrow_mut().finish(&key, bgra.and_then(icons::to_image), Instant::now());
                    cx.notify();
                    retry
                });
                if matches!(retry, Ok(true)) {
                    cx.background_executor().timer(icons::RETRY_AFTER).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        }
        let letter = row.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string());
        div().size(px(ICON)).rounded(px(ICON * 0.24)).bg(color.opacity(0.18)).flex().items_center().justify_center().text_size(px(ICON * 0.5)).text_color(color).child(letter).into_any_element()
    }
}

impl Render for MixerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(self.tokens, self.dark);
        let t = *self.tokens;
        let header = h_flex().items_center().gap(px(8.)).text_size(px(t.text_big)).text_color(p.text).child(Icon::new(L::Volume2).size(px(20.))).child(t!("Uygulama sesleri"));
        let mut body = v_flex().gap(px(t.gap)).w_full().child(header);
        let note = |text: SharedString| div().py(px(16.)).flex().justify_center().text_size(px(t.text_body)).text_color(p.dim).child(text).into_any_element();
        if !self.loaded {
            return body.child(note(t!("Yükleniyor…").into()));
        }
        if self.rows.is_empty() {
            return body.child(note(t!("Ses çalan uygulama yok").into()));
        }
        let fill_on: Hsla = if self.dark { rgba(0xFFFF_FFFF).into() } else { p.accent };
        let mut list = v_flex().id("ccp-mixer-list").w_full().gap(px(t.gap / 2.0)).max_h(px(ROW_H * 5.5)).overflow_y_scroll();
        for (i, r) in self.rows.clone().into_iter().enumerate() {
            let bounds = self.bounds.get(i).cloned().unwrap_or_default();
            let probe = bounds.clone();
            let (b_down, b_drag) = (bounds.clone(), bounds);
            let pct = (r.volume * 100.0).round() as i32;
            let frac = if r.muted { 0.0 } else { r.volume };
            let label = if r.system { t!("Sistem sesleri").to_string() } else { r.name.clone() };
            let at = |e: &gpui::Point<Pixels>, b: Bounds<Pixels>| fraction_at(f32::from(e.x), f32::from(b.left()), f32::from(b.size.width), false);
            let fill = if r.muted { p.dim } else { fill_on };
            let track = div()
                .id(("ccp-mixer-track", i))
                .relative()
                .w_full()
                .h(px(TRACK_H))
                .flex_none()
                .rounded_full()
                .bg(p.module)
                .cursor_pointer()
                .child(div().absolute().top_0().left_0().h_full().min_w(px(TRACK_H)).w(relative(frac)).rounded_full().bg(fill))
                .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.drag = Some(i);
                        let f = at(&e.position, b_down.get());
                        this.set_level(i, f, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_drag(Drag(i), |_, _, _, cx| cx.new(|_| Ghost))
                .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Drag>, _, cx| {
                    if e.drag(cx).0 == i {
                        this.drag = Some(i);
                        let f = at(&e.event.position, b_drag.get());
                        this.set_level(i, f, cx);
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.drag = None;
                    cx.notify();
                }))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.drag = None;
                    cx.notify();
                }))
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    let dy = match e.delta {
                        ScrollDelta::Lines(p) => p.y,
                        ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
                    };
                    if dy != 0.0 {
                        this.wheel(i, dy, e.modifiers.shift, cx);
                        cx.stop_propagation();
                    }
                }));
            let mute_icon = if r.muted || r.volume <= 0.0 { L::VolumeOff } else if r.volume < 0.5 { L::Volume1 } else { L::Volume2 };
            let mute = div()
                .id(("ccp-mixer-mute", i))
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .child(Icon::new(mute_icon).size(px(18.)).text_color(if r.muted { p.danger } else { p.text }))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_mute(i, cx)));
            let row = h_flex()
                .h(px(ROW_H))
                .w_full()
                .px(px(t.pad / 2.0))
                .gap(px(10.))
                .items_center()
                .rounded(px(t.radius_tile))
                .child(div().w(px(ICON)).h(px(ICON)).flex_none().flex().items_center().justify_center().child(self.picture(&r, p.text, cx)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            h_flex()
                                .justify_between()
                                .text_size(px(t.text_small))
                                .text_color(p.text)
                                .child(div().flex_1().overflow_hidden().whitespace_nowrap().child(label))
                                .child(div().text_color(p.dim).child(format!("{pct} %"))),
                        )
                        .child(track),
                )
                .child(mute);
            list = list.child(row);
        }
        body = body.child(list);
        body
    }
}
