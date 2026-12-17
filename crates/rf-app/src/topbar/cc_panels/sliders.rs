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
use crate::theme::Palette;
use crate::topbar::cc_theme::{SliderShape, Tokens, v6};
use crate::topbar::tokens as tk;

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
    Volume { volume: f32, muted: bool, available: bool, steps: u32 },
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
    /// What the system last said the volume is (the row keeps its own value while a local write is in flight).
    sys_volume: f32,
    /// How many positions the sound device has (0: not told); the volume snaps as the audio engine does.
    steps: u32,
    focus: Vec<FocusHandle>,
}

impl SlidersSection {
    /// The number of rows the section showed last (2 before the first answer).
    pub fn rows_now() -> usize {
        LAST_ROWS.load(Ordering::Relaxed)
    }

    pub fn new(tokens: &'static Tokens, _cx: &mut Context<Self>) -> Self {
        SlidersSection { tokens, dark: true, monitors: Vec::new(), volume: 0.0, muted: false, audio_ok: false, drag: None, bounds: Vec::new(), live: None, wheel_val: None, hud: None, serial: 0, anim: None, last_vol_write: None, vol_pending: false, sys_volume: 0.0, steps: 0, focus: Vec::new() }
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
            let _ = t_audio.unbounded_send(Ev::Volume { volume: s.volume, muted: s.muted, available: s.available, steps: s.steps });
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
            Ev::Volume { volume, muted, available, steps } => {
                self.sys_volume = volume;
                self.steps = steps;
                // the system echoes our own writes a moment later; only a value that nothing local is moving is taken
                if !self.volume_busy(volume_row) {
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

    /// Whether this side is moving the volume (a drag, the wheel, a key or a write that is still on its way).
    fn volume_busy(&self, volume_row: usize) -> bool {
        self.drag == Some(volume_row)
            || self.wheel_val.is_some_and(|w| w.0 == volume_row)
            || self.anim.is_some_and(|a| a.0 == volume_row)
            || self.vol_pending
            || self.last_vol_write.is_some_and(|t| t.elapsed() < Duration::from_millis(tk::ECHO_MS))
    }

    /// The value the system last reported takes over again once nothing local is moving the volume.
    fn reconcile(&mut self) {
        let vr = self.monitors.len();
        if !self.volume_busy(vr) {
            self.volume = self.sys_volume;
        }
    }

    fn snap(&self, f: f32) -> f32 {
        audio::slider_to_volume(f, self.steps)
    }

    fn frac_of(&self, row: usize) -> f32 {
        if row < self.monitors.len() { f32::from(self.monitors[row].value) / 100.0 } else { self.volume }
    }

    fn pct_of(&self, row: usize) -> u8 {
        if row < self.monitors.len() { self.monitors[row].value } else { audio::percent(self.volume) }
    }

    /// Sets a row to `f`. The volume writes at most every `VOL_GAP_MS` (a drag asks far more often) unless `last`; the final value of
    /// a gesture is always written.
    fn put(&mut self, row: usize, f: f32, last: bool, cx: &mut Context<Self>) {
        if row < self.monitors.len() {
            let pct = (f.clamp(0.0, 1.0) * 100.0).round() as u8;
            self.monitors[row].value = pct;
            if let Some(live) = &self.live {
                live.brightness.set(self.monitors[row].id, pct);
                if last {
                    live.brightness.commit();
                }
            }
        } else {
            let v = self.snap(f);
            self.volume = v;
            let due = last || self.last_vol_write.map_or(true, |t| t.elapsed() >= Duration::from_millis(tk::VOL_GAP_MS));
            if due {
                self.last_vol_write = Some(Instant::now());
                self.vol_pending = false;
                audio::set_volume(v);
            } else {
                self.vol_pending = true;
            }
        }
        cx.notify();
    }

    fn drag_to(&mut self, row: usize, f: f32, cx: &mut Context<Self>) {
        self.wheel_val = None;
        self.anim = None;
        self.serial += 1;
        self.hud = Some((row, false));
        self.put(row, f, false, cx);
    }

    /// Fades the value bubble out after the last change.
    fn fade_hud(&mut self, cx: &mut Context<Self>) {
        self.serial += 1;
        let serial = self.serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(v6::HUD_MS - v6::HUD_FADE_MS)).await;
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
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// After the echo window the system's own value is taken again (it may differ from ours by a step).
    fn spawn_reconcile(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(tk::ECHO_MS + 30)).await;
            let _ = this.update(cx, |me, cx| {
                me.reconcile();
                cx.notify();
            });
        })
        .detach();
    }

    /// The speaker icon: mute and unmute.
    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let m = !self.muted;
        self.muted = m;
        audio::set_muted(m);
        cx.notify();
    }

    /// An arrow, Page, Home or End key on a focused slider. Returns whether the key was taken.
    fn key_step(&mut self, row: usize, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let pct = i32::from(self.pct_of(row));
        let step = if shift { 10 } else { 1 };
        let next = match key {
            "left" | "down" => pct - step,
            "right" | "up" => pct + step,
            "pagedown" => pct - 10,
            "pageup" => pct + 10,
            "home" => 0,
            "end" => 100,
            _ => return false,
        }
        .clamp(0, 100);
        self.wheel_val = None;
        self.anim = None;
        self.hud = Some((row, false));
        self.put(row, next as f32 / 100.0, true, cx);
        self.fade_hud(cx);
        self.spawn_reconcile(cx);
        true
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
            self.volume = self.snap(next);
            let due = self.last_vol_write.map_or(true, |t| t.elapsed() >= Duration::from_millis(v6::WRITE_GAP_MS));
            if due {
                self.last_vol_write = Some(Instant::now());
                self.vol_pending = false;
                audio::set_volume(self.volume);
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
                    me.reconcile();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn drag_ended(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.drag.take() {
            // the last value must reach the screen / the device even when it came inside the write gap
            let f = self.frac_of(row);
            self.put(row, f, true, cx);
            self.fade_hud(cx);
            self.spawn_reconcile(cx);
        }
    }

    fn slider(&mut self, row: usize, icon: L, label: String, frac: f32, p: Pal, pp: Palette, cx: &mut Context<Self>) -> AnyElement {
        let t = *self.tokens;
        if t.slider == SliderShape::WideBar {
            return self.cc_slider(row, icon, label, frac, pp, cx);
        }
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
        let fill: Hsla = if self.dark { rgba(0xFFFF_FFFF).into() } else { p.accent };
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
            SliderShape::WideBar => div().id(("ccp-slider", row)),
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

        v_flex()
            .gap(px(self.tokens.gap / 2.0 + 2.0))
            .when(!vertical, |d| d.w_full())
            .child(
                h_flex()
                    .justify_between()
                    .text_size(px(t.text_small))
                    .text_color(p.dim)
                    .child(div().child(label))
                    .when(!vertical, |d| d.child(div().child(format!("{pct}%")))),
            )
            .child(track)
            .into_any_element()
    }

    /// The slider of the Rufy Center: a caption line (icon, name, value) over a 40 px pill with a round thumb. The value is drawn
    /// once, in one colour; the fill is the accent; the pointer, the wheel and the arrow keys all end in `put`.
    fn cc_slider(&mut self, row: usize, icon: L, label: String, frac: f32, pp: Palette, cx: &mut Context<Self>) -> AnyElement {
        let th = tk::SLIDER_H;
        let is_vol = row == self.monitors.len();
        let muted = is_vol && self.muted;
        let pct = self.pct_of(row);
        let focus = self.focus.get(row).cloned();
        let bounds = self.bounds.get(row).cloned().unwrap_or_default();
        let pill_w = f32::from(bounds.get().size.width);
        let probe = bounds.clone();
        let (b_down, b_drag) = (bounds.clone(), bounds);
        let at = move |x: f32, b: Bounds<Pixels>| fraction_at(x, f32::from(b.left()) + th / 2.0, (f32::from(b.size.width) - th).max(1.0), false);
        let fill = pp.accent;

        // the fill runs to the thumb: its width is a share of the lane, which is the pill less one thumb
        let thumb = div()
            .absolute()
            .top(px(4.))
            .left(px(4.))
            .size(px(th - 8.))
            .rounded_full()
            .bg(tk::thumb())
            .border_1()
            .border_color(pp.border);
        let lane = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .pr(px(th))
            .when(muted, |d| d.opacity(0.45))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .h_full()
                    .child(div().h_full().w(relative(frac)).bg(fill))
                    .child(div().relative().flex_none().size(px(th)).rounded_full().bg(fill).child(thumb)),
            );
        let pill = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded_full()
            .bg(pp.pressed)
            .child(lane)
            .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full());
        let f_down = focus.clone();
        let root = div()
            .id(("ccp-slider", row))
            .relative()
            .w_full()
            .h(px(th))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .when_some(focus, |d, f| d.track_focus(&f))
            .focus(move |s| s.border_color(fill))
            .child(pill)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    if let Some(f) = &f_down {
                        window.focus(f, cx);
                    }
                    this.drag = Some(row);
                    let f = at(f32::from(e.position.x), b_down.get());
                    this.drag_to(row, f, cx);
                    cx.stop_propagation();
                }),
            )
            .on_drag(Drag(row), |_, _, _, cx| cx.new(|_| Ghost))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Drag>, _, cx| {
                if e.drag(cx).0 == row {
                    this.drag = Some(row);
                    let f = at(f32::from(e.event.position.x), b_drag.get());
                    this.drag_to(row, f, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.drag_ended(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.drag_ended(cx)))
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| {
                if this.key_step(row, e.keystroke.key.as_str(), e.keystroke.modifiers.shift, cx) {
                    cx.stop_propagation();
                }
            }))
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

        let name = h_flex()
            .h(px(tk::CAP_H))
            .gap(px(6.))
            .items_center()
            .child(Icon::new(icon).size(px(16.)).text_color(pp.text_secondary))
            .child(div().max_w(px(210.)).overflow_hidden().whitespace_nowrap().text_size(px(tk::TEXT_LABEL)).text_color(pp.text_secondary).child(label));
        let name = if is_vol {
            name.id("ccp-mute").cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))).into_any_element()
        } else {
            name.into_any_element()
        };
        let value = div()
            .min_w(px(48.))
            .h(px(tk::CAP_H))
            .flex()
            .items_center()
            .justify_end()
            .text_size(px(tk::TEXT_VALUE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(pp.text)
            .child(format!("{pct}%"));
        // the bubble stands above the thumb while it moves and fades after the last change
        let hud = self.hud.filter(|h| h.0 == row).map(|(_, fading)| {
            let w = if pill_w > 1.0 { pill_w } else { super::super::cc_layout::INNER_W };
            let x = th / 2.0 + frac * (w - th);
            let bubble = div()
                .px(px(12.))
                .h(px(tk::BUBBLE_H))
                .flex_none()
                .flex()
                .items_center()
                .rounded_full()
                .bg(pp.card_bg)
                .border_1()
                .border_color(pp.border)
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(pp.text)
                .whitespace_nowrap()
                .child(format!("{pct}%"));
            let wrap = div().absolute().top(px(-6.)).left(px(x)).w(px(0.)).h(px(tk::BUBBLE_H)).flex().justify_center().child(bubble);
            if fading && crate::settings::animations() {
                wrap.with_animation(("ccp-hud", row), Animation::new(Duration::from_millis(v6::HUD_FADE_MS)), |el, t| el.opacity(1.0 - t)).into_any_element()
            } else {
                wrap.into_any_element()
            }
        });
        v_flex()
            .relative()
            .w_full()
            .gap(px(tk::CAP_GAP))
            .child(h_flex().w_full().justify_between().items_center().child(name).child(value))
            .child(root)
            .children(hud)
            .into_any_element()
    }
}

/// Height of one wide slider bar.
pub const BAR_H: f32 = tk::ROW_H;

impl Render for SlidersSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(self.tokens, self.dark);
        let pp = Palette::for_window(window);
        while self.focus.len() < self.monitors.len() + 1 {
            self.focus.push(cx.focus_handle());
        }
        let t = *self.tokens;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, m) in self.monitors.clone().into_iter().enumerate() {
            let (icon, name) = match m.kind {
                Kind::Internal => (L::SunMoon, t!("Dizüstü").to_string()),
                Kind::External => (L::Monitor, m.name.clone()),
            };
            rows.push(self.slider(i, icon, name, f32::from(m.value) / 100.0, p, pp, cx));
        }
        if self.audio_ok {
            let icon = if self.muted || audio::percent(self.volume) == 0 { L::VolumeOff } else if self.volume < 0.5 { L::Volume1 } else { L::Volume2 };
            let f = self.volume;
            let vol = self.slider(self.monitors.len(), icon, t!("Ana ses").to_string(), f, p, pp, cx);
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
