//! The sliders: one for each display that answers (the laptop's panel and the monitors on a cable) and the master volume.
//! Drawn after the theme's `SliderShape`: a tall pill that fills from the bottom, a thick bar with a round handle, or a hairline.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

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
use crate::topbar::cc_theme::{SliderShape, Tokens, v6};

/// How many rows the last open showed (the panel sizes its window from it before the displays have answered again).
static LAST_ROWS: AtomicUsize = AtomicUsize::new(2);

/// The chevron beside the master volume was pressed: the control centre opens the mixer detail.
pub struct OpenMixer;

impl EventEmitter<OpenMixer> for SlidersSection {}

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
    /// The exact value a wheel is moving (rows keep whole percents, the wheel keeps the fractions).
    wheel_val: Option<(usize, f32)>,
    /// Value bubble: row, whether it is fading out.
    hud: Option<(usize, bool)>,
    /// Counts wheel events; the settle task of an older event does nothing.
    serial: u64,
    /// Fill animation: row, from, to, serial.
    anim: Option<(usize, f32, f32, u64)>,
    last_vol_write: Option<Instant>,
    vol_pending: bool,
}

impl SlidersSection {
    /// The number of rows the section showed last (2 before the first answer).
    pub fn rows_now() -> usize {
        LAST_ROWS.load(Ordering::Relaxed)
    }

    pub fn new(tokens: &'static Tokens, _cx: &mut Context<Self>) -> Self {
        SlidersSection { tokens, dark: true, monitors: Vec::new(), volume: 0.0, muted: false, audio_ok: false, drag: None, bounds: Vec::new(), live: None, wheel_val: None, hud: None, serial: 0, anim: None, last_vol_write: None, vol_pending: false }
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
        self.wheel_val = None;
        self.hud = None;
        self.anim = None;
        self.serial += 1;
        if self.vol_pending {
            self.vol_pending = false;
            audio::set_volume(self.volume);
        }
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
        LAST_ROWS.store(self.monitors.len() + usize::from(self.audio_ok), Ordering::Relaxed);
        cx.notify();
    }

    fn drag_to(&mut self, row: usize, f: f32, cx: &mut Context<Self>) {
        self.wheel_val = None;
        self.anim = None;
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

    /// One wheel event over a row: moves the exact value, shows the bubble, writes at most every `WRITE_GAP_MS` and settles once the wheel rests.
    fn wheel(&mut self, row: usize, dy: f32, fine: bool, cx: &mut Context<Self>) {
        let now = if row < self.monitors.len() { f32::from(self.monitors[row].value) / 100.0 } else { self.volume };
        let cur = match self.wheel_val {
            Some((r, v)) if r == row => v,
            _ => now,
        };
        let step = if fine { v6::WHEEL_STEP_FINE } else { v6::WHEEL_STEP };
        let next = (cur + dy.clamp(-4.0, 4.0) * step).clamp(0.0, 1.0);
        self.wheel_val = Some((row, next));
        self.serial += 1;
        let serial = self.serial;
        self.anim = Some((row, now, next, serial));
        self.hud = Some((row, false));
        if row < self.monitors.len() {
            let pct = (next * 100.0).round() as u8;
            self.monitors[row].value = pct;
            if let Some(live) = &self.live {
                live.brightness.set(self.monitors[row].id, pct);
            }
        } else {
            self.volume = next;
            let due = self.last_vol_write.map_or(true, |t| t.elapsed() >= Duration::from_millis(v6::WRITE_GAP_MS));
            if due {
                self.last_vol_write = Some(Instant::now());
                self.vol_pending = false;
                audio::set_volume(next);
            } else {
                self.vol_pending = true;
            }
        }
        cx.notify();
        // one short task per event: the newest one writes the final value, then fades the bubble; no standing timer
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(v6::WRITE_GAP_MS)).await;
            let alive = this
                .update(cx, |me, cx| {
                    if me.serial != serial {
                        return false;
                    }
                    if let Some(live) = &me.live {
                        live.brightness.commit();
                    }
                    if me.vol_pending {
                        me.vol_pending = false;
                        me.last_vol_write = Some(Instant::now());
                        audio::set_volume(me.volume);
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !alive {
                return;
            }
            cx.background_executor().timer(Duration::from_millis(v6::HUD_MS - v6::HUD_FADE_MS - v6::WRITE_GAP_MS)).await;
            let alive = this
                .update(cx, |me, cx| {
                    if me.serial != serial {
                        return false;
                    }
                    if let Some(h) = &mut me.hud {
                        h.1 = true;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !alive {
                return;
            }
            cx.background_executor().timer(Duration::from_millis(v6::HUD_FADE_MS)).await;
            let _ = this.update(cx, |me, cx| {
                if me.serial == serial {
                    me.hud = None;
                    me.wheel_val = None;
                    me.anim = None;
                    cx.notify();
                }
            });
        })
        .detach();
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
                let argb = |c: (u32, u8)| -> Hsla { rgba((c.0 << 8) | u32::from(c.1)).into() };
                let (rest, fill_c, on_fill): (Hsla, Hsla, Hsla) = if self.dark { (argb(v6::SLIDER_REST), argb(v6::SLIDER_FILL), rgba((v6::SLIDER_ON_FILL << 8) | 0xFF).into()) } else { (p.module, p.accent, rgba(0xFFFF_FFFF).into()) };
                let text_c: Hsla = if self.dark { rgba(0xFFFF_FFFF).into() } else { p.text };
                // The label and the percentage are drawn twice: once in the normal colour over the whole bar, once in the on-fill colour
                // inside a clip as wide as the fill. Where the fill passes under the text the clipped copy shows, so it stays readable.
                let bw = if bar_w > 1.0 { bar_w } else { super::super::cc_layout::INNER_W };
                let label_w = label.clone();
                let text_row = move |c: Hsla| {
                    div()
                        .absolute()
                        .top_0()
                        .left(px(v6::SLIDER_PAD))
                        .h_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(v6::SLIDER_TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c)
                        .child(Icon::new(icon).size(px(16.)).text_color(c))
                        .child(div().whitespace_nowrap().child(label_w.clone()))
                };
                let pct_el = move |c: Hsla| div().absolute().top_0().right(px(v6::SLIDER_PAD)).h_full().flex().items_center().text_size(px(v6::SLIDER_TEXT)).font_weight(FontWeight::BOLD).text_color(c).child(format!("{pct}%"));
                let min_w = px(BAR_H);
                // the fill eases from the old fraction to the new one while a wheel is moving it
                let eased = self.anim.filter(|a| a.0 == row && crate::settings::animations());
                let fill_el = div().absolute().top_0().left_0().h_full().min_w(min_w).rounded_full().bg(fill_c);
                let clip_el = div().absolute().top_0().left_0().h_full().min_w(min_w).overflow_hidden().child(div().absolute().top_0().left_0().h_full().w(px(bw)).child(text_row(on_fill)).child(pct_el(on_fill)));
                let (fill_el, clip_el) = match eased {
                    Some((_, from, to, ser)) => {
                        let anim = || Animation::new(Duration::from_millis(v6::SLIDER_EASE_MS)).with_easing(ease_out_quint());
                        (
                            fill_el.w(relative(to)).with_animation(("ccp-fill", row * 4096 + (ser % 4096) as usize), anim(), move |el, t| el.w(relative(from + (to - from) * t))).into_any_element(),
                            clip_el.w(relative(to)).with_animation(("ccp-clip", row * 4096 + (ser % 4096) as usize), anim(), move |el, t| el.w(relative(from + (to - from) * t))).into_any_element(),
                        )
                    }
                    None => (fill_el.w(relative(frac)).into_any_element(), clip_el.w(relative(frac)).into_any_element()),
                };
                // iOS-style value bubble: the live number, glass, fading out after the last notch
                let hud = self.hud.filter(|h| h.0 == row).map(|(_, fading)| {
                    let bubble = div()
                        .px(px(14.))
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(rgba(0x1B1B_24E6))
                        .border_1()
                        .border_color(rgba(0xFFFF_FF38))
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xFFFF_FFFF))
                        .child(format!("{pct}%"));
                    let wrap = div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(bubble);
                    if fading && crate::settings::animations() {
                        wrap.with_animation(("ccp-hud", row), Animation::new(Duration::from_millis(v6::HUD_FADE_MS)), |el, t| el.opacity(1.0 - t)).into_any_element()
                    } else {
                        wrap.into_any_element()
                    }
                });
                div()
                    .id(("ccp-slider", row))
                    .relative()
                    .w_full()
                    .h(px(BAR_H))
                    .flex_none()
                    .rounded_full()
                    .bg(rest)
                    .child(fill_el)
                    .child(text_row(text_c))
                    .child(pct_el(text_c))
                    .child(clip_el)
                    .children(hud)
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
                    this.wheel(row, dy, e.modifiers.shift, cx);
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
pub const BAR_H: f32 = v6::SLIDER_H;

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
            let vol = self.slider(self.monitors.len(), icon, t!("Ana ses").to_string(), f, p, cx);
            // the mixer's door: a round chevron beside the slider (under the pill for the tall theme)
            let door = div()
                .id("ccp-mixer-open")
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.module)
                .cursor_pointer()
                .child(Icon::new(L::ChevronRight).size(px(16.)).text_color(p.text))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenMixer)));
            if t.slider == SliderShape::TallPill {
                rows.push(v_flex().gap(px(t.gap / 2.0)).items_center().child(vol).child(door).into_any_element());
            } else {
                rows.push(h_flex().w_full().gap(px(8.)).items_center().child(div().flex_1().min_w_0().child(vol)).child(door).into_any_element());
            }
        }
        if t.slider == SliderShape::TallPill {
            h_flex().gap(px(t.gap)).justify_center().children(rows)
        } else {
            v_flex().w_full().gap(px(t.gap)).children(rows)
        }
    }
}
