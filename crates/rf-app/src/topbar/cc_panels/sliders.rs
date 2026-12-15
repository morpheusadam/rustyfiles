//! The sliders: one for each display that answers (the laptop's panel and the monitors on a cable) and the master volume.
//! Drawn after the theme's `SliderShape`: a tall pill that fills from the bottom, a thick bar with a round handle, or a hairline.

use std::cell::Cell;
use std::rc::Rc;

use futures::StreamExt;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::ccsys::brightness::{self, Brightness, Kind, Monitor};
use rf_win::sysstatus::Subscription;
use rf_win::sysstatus::audio;

use super::common::{Pal, fraction_at, pal};
use crate::t;
use crate::topbar::cc_theme::{SliderShape, Tokens};

/// Which slider a drag belongs to (its row number).
#[derive(Clone)]
struct Drag(usize);

struct Ghost;
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

enum Ev {
    Monitors(Vec<Monitor>),
    Volume { volume: f32, muted: bool, available: bool },
}

/// What runs while the section is open. Dropping it ends the threads and the task.
struct Live {
    brightness: Brightness,
    _audio: Subscription,
    _task: Task<()>,
}

pub struct SlidersSection {
    tokens: &'static Tokens,
    dark: bool,
    monitors: Vec<Monitor>,
    volume: f32,
    muted: bool,
    audio_ok: bool,
    /// The row being dragged. Rows are the monitors in order, then the volume.
    drag: Option<usize>,
    /// Where each row's track was last painted (the mouse events do not carry the element's box).
    bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    live: Option<Live>,
}

impl SlidersSection {
    pub fn new(tokens: &'static Tokens, _cx: &mut Context<Self>) -> Self {
        SlidersSection { tokens, dark: true, monitors: Vec::new(), volume: 0.0, muted: false, audio_ok: false, drag: None, bounds: Vec::new(), live: None }
    }

    /// The theme picker changed the theme.
    pub fn set_tokens(&mut self, tokens: &'static Tokens, cx: &mut Context<Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        cx.notify();
    }

    /// Starts following the displays and the sound.
    pub fn on_open(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Ev>();
        let t_screens = tx.clone();
        let brightness = brightness::open(move |list| {
            let _ = t_screens.unbounded_send(Ev::Monitors(list));
        });
        let t_audio = tx;
        let sound = audio::subscribe(move |s| {
            let _ = t_audio.unbounded_send(Ev::Volume { volume: s.volume, muted: s.muted, available: s.available });
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(ev) = rx.next().await {
                if this.update(cx, |me, cx| me.apply(ev, cx)).is_err() {
                    break;
                }
            }
        });
        self.live = Some(Live { brightness, _audio: sound, _task: task });
    }

    /// Stops everything it started.
    pub fn on_close(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live.take() {
            live.brightness.commit();
        }
        self.drag = None;
        cx.notify();
    }

    fn apply(&mut self, ev: Ev, cx: &mut Context<Self>) {
        let volume_row = self.monitors.len();
        match ev {
            // what the system says while a slider is being dragged would make the handle jump back
            Ev::Monitors(list) => {
                if self.drag.is_some_and(|d| d < volume_row) {
                    return;
                }
                self.monitors = list;
            }
            Ev::Volume { volume, muted, available } => {
                if self.drag != Some(volume_row) {
                    self.volume = volume;
                }
                self.muted = muted;
                self.audio_ok = available;
            }
        }
        self.bounds.resize_with(self.monitors.len() + 1, Default::default);
        cx.notify();
    }

    fn drag_to(&mut self, row: usize, f: f32, cx: &mut Context<Self>) {
        if row < self.monitors.len() {
            let pct = (f * 100.0).round() as u8;
            self.monitors[row].value = pct;
            if let Some(live) = &self.live {
                live.brightness.set(self.monitors[row].id, pct);
            }
        } else {
            self.volume = f;
            audio::set_volume(f);
        }
        cx.notify();
    }

    fn drag_ended(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            if let Some(live) = &self.live {
                // the last value must reach the screen even when it came inside the write gap
                live.brightness.commit();
            }
            cx.notify();
        }
    }

    fn slider(&mut self, row: usize, icon: L, label: String, frac: f32, p: Pal, cx: &mut Context<Self>) -> AnyElement {
        let t = *self.tokens;
        let vertical = t.slider == SliderShape::TallPill;
        let bounds = self.bounds.get(row).cloned().unwrap_or_default();
        let probe = bounds.clone();
        let (b_down, b_drag) = (bounds.clone(), bounds);
        let at = move |e: &gpui::Point<Pixels>, b: Bounds<Pixels>| {
            if vertical {
                fraction_at(f32::from(e.y), f32::from(b.top()), f32::from(b.size.height), true)
            } else {
                fraction_at(f32::from(e.x), f32::from(b.left()), f32::from(b.size.width), false)
            }
        };
        let pct = (frac * 100.0).round() as i32;
        let bar_w = f32::from(probe.get().size.width);
        let fill = if self.dark { rgba(0xFFFF_FFFF).into() } else { p.accent };
        let icon_color: Hsla = p.dim;

        let track = match t.slider {
            SliderShape::TallPill => div()
                .id(("ccp-slider", row))
                .relative()
                .w(px(64.))
                .h(px(150.))
                .flex_shrink_0()
                .overflow_hidden()
                .rounded(px(t.radius_module + 8.0))
                .bg(p.module)
                .child(div().absolute().bottom_0().left_0().w_full().h(relative(frac)).bg(fill))
                .child(div().absolute().bottom(px(12.)).left_0().w_full().flex().justify_center().child(Icon::new(icon).size(px(22.)).text_color(if frac > 0.12 { rgba(0x1114_18FF).into() } else { icon_color }))),
            SliderShape::WideBar => {
                // The fill is its own rounded pill (a clip would cut a rectangle), never narrower than the bar is high so its ends stay round.
                let on_fill: Hsla = if self.dark { rgba(0x1114_18FF).into() } else { rgba(0xFFFF_FFFF).into() };
                // The label and the percentage are drawn twice: once in the normal colour over the whole bar, once in the on-fill colour
                // inside a clip as wide as the fill. Where the fill passes under the text the clipped copy shows, so it stays readable.
                let bw = if bar_w > 1.0 { bar_w } else { super::super::cc_layout::INNER_W };
                let label_w = label.clone();
                let text_row = move |c: Hsla| {
                    div()
                        .absolute()
                        .top_0()
                        .left(px(11.))
                        .h_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(t.text_small + 1.0))
                        .text_color(c)
                        .child(Icon::new(icon).size(px(15.)).text_color(c))
                        .child(div().whitespace_nowrap().child(label_w.clone()))
                };
                let pct_el = move |c: Hsla| div().absolute().top_0().right(px(12.)).h_full().flex().items_center().text_size(px(t.text_small)).font_weight(FontWeight::BOLD).text_color(c).child(format!("{pct}%"));
                div()
                    .id(("ccp-slider", row))
                    .relative()
                    .w_full()
                    .h(px(BAR_H))
                    .flex_none()
                    .rounded_full()
                    .bg(p.module)
                    .child(div().absolute().top_0().left_0().h_full().w(relative(frac)).min_w(px(BAR_H)).rounded_full().bg(fill))
                    .child(text_row(p.text))
                    .child(pct_el(p.text))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(frac))
                            .min_w(px(BAR_H))
                            .overflow_hidden()
                            .child(div().absolute().top_0().left_0().h_full().w(px(bw)).child(text_row(on_fill)).child(pct_el(on_fill))),
                    )
            }
            SliderShape::Hairline => div()
                .id(("ccp-slider", row))
                .relative()
                .w_full()
                .h(px(28.))
                .child(div().absolute().top(px(13.)).left_0().w_full().h(px(2.)).bg(p.line))
                .child(div().absolute().top(px(13.)).left_0().h(px(2.)).w(relative(frac)).bg(p.accent))
                .child(div().absolute().top(px(9.)).left(relative(frac)).ml(px(-5.)).size(px(10.)).bg(p.text)),
        };
        let track = track
            .cursor_pointer()
            .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.drag = Some(row);
                    let f = at(&e.position, b_down.get());
                    this.drag_to(row, f, cx);
                    cx.stop_propagation();
                }),
            )
            .on_drag(Drag(row), |_, _, _, cx| cx.new(|_| Ghost))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Drag>, _, cx| {
                if e.drag(cx).0 == row {
                    this.drag = Some(row);
                    let f = at(&e.event.position, b_drag.get());
                    this.drag_to(row, f, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drag_ended(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drag_ended(cx)))
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let dy = match e.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
                };
                if dy != 0.0 {
                    let now = if row < this.monitors.len() { f32::from(this.monitors[row].value) / 100.0 } else { this.volume };
                    this.drag_to(row, (now + dy.signum() * 0.02).clamp(0.0, 1.0), cx);
                    this.drag_ended(cx);
                    cx.stop_propagation();
                }
            }));

        if t.slider == SliderShape::WideBar {
            return track.into_any_element();
        }
        v_flex()
            .gap(px(self.tokens.gap / 2.0 + 2.0))
            .when(!vertical, |d| d.w_full())
            .child(
                h_flex()
                    .justify_between()
                    .text_size(px(t.text_small))
                    .text_color(p.dim)
                    .child(div().child(label))
                    .when(!vertical, |d| d.child(div().child(format!("{pct} %")))),
            )
            .child(track)
            .into_any_element()
    }
}

/// Height of one wide slider bar.
pub const BAR_H: f32 = 33.0;

impl Render for SlidersSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(self.tokens, self.dark);
        let t = *self.tokens;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, m) in self.monitors.clone().into_iter().enumerate() {
            let (icon, name) = match m.kind {
                Kind::Internal => (L::SunMoon, t!("Dizüstü").to_string()),
                Kind::External => (L::Monitor, m.name.clone()),
            };
            rows.push(self.slider(i, icon, name, f32::from(m.value) / 100.0, p, cx));
        }
        if self.audio_ok {
            let icon = if self.muted || self.volume <= 0.0 { L::VolumeOff } else if self.volume < 0.5 { L::Volume1 } else { L::Volume2 };
            let f = self.volume;
            rows.push(self.slider(self.monitors.len(), icon, t!("Ana ses").to_string(), f, p, cx));
        }
        if t.slider == SliderShape::TallPill {
            h_flex().gap(px(t.gap)).justify_center().children(rows)
        } else {
            v_flex().w_full().gap(px(t.gap)).children(rows)
        }
    }
}
