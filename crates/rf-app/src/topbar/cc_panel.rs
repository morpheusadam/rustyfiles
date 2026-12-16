//! The Control Center's pop-up: ONE window made the first time the bar's Quick button is pressed, kept hidden afterwards and shown
//! under the bar (right edge of the primary monitor). While it is hidden nothing of it runs: no timer, no read; the widgets are
//! dropped and its tile states forgotten. It closes on Esc and when it loses focus.
//!
//! What is in it comes from `cc_layout` (the saved list and the size arithmetic), `cc_tiles` (what each tile reads and does) and
//! `cc_widgets::REGISTRY` (the widgets); how it looks comes from `cc_theme::Tokens`.
//!
//! Edit mode: hold a tile or the widgets for `cc_hold_ms` (0.6 s) and everything wobbles and gets a minus badge; drag to reorder, the
//! Add sheet lists what is left. Wi-Fi and Bluetooth are the exception: a hold there (0.45 s) opens their detail view instead.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::Icon;
use gpui_kit::*;
use rf_win::dock::layout::Rect;
use rf_win::dock::power::{Action, perform};
use rf_win::sysstatus::media::{self, MediaSession, Transport};

use super::cc_edit::{self as ed, Over};
use super::cc_layout::{self as lay, Plan};
use super::cc_panels::{BAR_H, BtPanel, MixerPanel, OpenMixer, SlidersSection, WifiPanel};
use super::cc_theme::{SliderShape, ToggleShape, Tokens, v6};
use super::cc_tiles::{self, Tile};
use super::cc_widgets::{self, CcWidget, Ctx, Size};
use super::motion;
use crate::dock::look::{self, Tint};
use crate::settings::Settings;

/// Height of the auto-brightness row under the sliders.
const AUTO_H: f32 = 32.0;

/// Height of the sliders' slot: room for three sliders (laptop screen, an external monitor, the volume; a tall pill is one row of 150),
/// then the auto-brightness row.
fn sliders_h(tk: &Tokens) -> f32 {
    let rows = match tk.slider {
        SliderShape::TallPill => 150.0,
        // the real number of rows (laptop screen, each external monitor, volume): the window must fit them exactly
        SliderShape::WideBar => match SlidersSection::rows_now() {
            0 => 0.0,
            n => n as f32 * BAR_H + (n as f32 - 1.0) * tk.gap,
        },
        SliderShape::Hairline => 3.0 * 48.0 + 2.0 * tk.gap,
    };
    // only the tall-pill theme keeps the auto-brightness row under the sliders (the others have its tile)
    if tk.slider == SliderShape::TallPill { rows + tk.gap + AUTO_H } else { rows }
}
/// A colour between two (rgb, alpha) pairs.
fn lerp_tint(a: (u32, f32), b: (u32, f32), t: f32) -> Hsla {
    let ch = |sh: u32| {
        let (x, y) = (((a.0 >> sh) & 0xFF) as f32, ((b.0 >> sh) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) & 0xFF
    };
    Tint::new((ch(16) << 16) | (ch(8) << 8) | ch(0), a.1 + (b.1 - a.1) * t).hsla()
}

/// How long a hold on Wi-Fi or Bluetooth takes to open the detail view, milliseconds.
const DETAIL_MS: u64 = 450;
/// A press of the bar button this soon after the panel closed itself (the click that took its focus) does not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const MARGIN: f32 = 8.0;

#[derive(Default)]
struct Host {
    win: Option<WindowHandle<Panel>>,
    hwnd: isize,
    open: bool,
    closed_at: Option<Instant>,
    /// Bumped at every open and close: the task that puts the window away after the slide out sees a newer one and does nothing.
    close_seq: u64,
}
impl Global for Host {}

fn host_g(cx: &mut App) -> &mut Host {
    if !cx.has_global::<Host>() {
        cx.set_global(Host::default());
    }
    cx.global_mut::<Host>()
}

/// Mirror of the panel's open flag that needs no app handle (the bar's Quick chip is drawn lit while it is open).
static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_shown() -> bool {
    SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the panel is showing now (the bar's timer trims memory only while it is shut).
pub fn is_open(cx: &mut App) -> bool {
    host_g(cx).open
}

/// The bar's Quick button. `monitor` is the monitor (an `HMONITOR`) of the bar that was clicked: the panel opens there.
pub fn toggle(cx: &mut App, monitor: Option<isize>) {
    let (open, recent) = {
        let h = host_g(cx);
        (h.open, h.closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD))
    };
    if open {
        close(cx);
    } else if !recent {
        open_panel(cx, monitor);
    }
}

fn make_window(cx: &mut App, x: f32, y: f32) -> Option<(WindowHandle<Panel>, isize)> {
    // made where it will be shown (#279): the toolkit settles a new window back at its creation rectangle after the first show
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(330.), px(400.))))),
        display_id: cx.primary_display().map(|d| d.id()),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // a hidden panel must not draw at all, and its closing must not crawl at 30 fps (see dock/popup_win.rs)
        inactive_frame_interval: None,
        ..Default::default()
    };
    let handle = match cx.open_window(opts, |window, cx| cx.new(|cx| Panel::new(window, cx))) {
        Ok(h) => h,
        Err(e) => {
            log::error!("control centre: cannot make the window: {e:#}");
            return None;
        }
    };
    // Alt+F4: put it away, never destroy it (a destroyed window is not opened again)
    let _ = handle.update(cx, |_, window, cx| {
        window.on_window_should_close(cx, move |_, cx| {
            cx.defer(close);
            false
        });
    });
    let hwnd = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok().filter(|h| *h != 0)?;
    Some((handle, hwnd))
}

fn open_panel(cx: &mut App, monitor: Option<isize>) {
    let clicked = monitor.and_then(|m| rf_win::dock::monitors::displays().into_iter().map(|d| d.info).find(|i| i.handle == m));
    let Some(mon) = clicked.or_else(rf_win::dock::primary_monitor) else { return };
    let scale = mon.scale();
    let fresh = host_g(cx).win.is_none();
    // a slide out that is still running is called off: the panel is opened again where it is
    host_g(cx).close_seq += 1;
    let (win, hwnd) = match host_g(cx).win {
        Some(w) => (w, host_g(cx).hwnd),
        None => {
            let x = ((mon.work.right as f32) / scale - MARGIN - 330.).max(0.);
            let y = (mon.work.top as f32) / scale + MARGIN;
            let Some((w, hwnd)) = make_window(cx, x, y) else { return };
            let h = host_g(cx);
            h.win = Some(w);
            h.hwnd = hwnd;
            (w, hwnd)
        }
    };
    let right = mon.work.right - (MARGIN * scale).round() as i32;
    let top = mon.work.top + (MARGIN * scale).round() as i32;
    let Ok((w, h)) = win.update(cx, |p, window, cx| p.on_open(scale, right, top, hwnd, window, cx)) else { return };
    host_g(cx).open = true;
    SHOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    let rect = Rect::new(right - (w * scale).round() as i32, top, right, top + (h * scale).round() as i32);
    let dark = rf_win::accent::system_is_dark();
    cx.spawn(async move |cx| {
        rf_win::window::set_dark_mode(hwnd, dark);
        rf_win::dock::panel::show_at(hwnd, rect);
        rf_win::window::bring_to_front_quietly(hwnd);
        let _ = cx.update(|cx| {
            let _ = win.update(cx, |p, window, cx| {
                window.activate_window();
                window.focus(&p.focus, cx);
            });
        });
        if fresh {
            // The very first show: the toolkit settles the new window at its creation rectangle (top left) a moment after
            // it is shown, which used to leave the first opening there. Placed again until it stays where it belongs.
            for ms in [40u64, 90, 160, 300, 500, 800] {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                if !cx.update(|cx| host_g(cx).open) {
                    break;
                }
                rf_win::dock::panel::show_at(hwnd, rect);
            }
        }
    })
    .detach();
}

pub fn close(cx: &mut App) {
    let (win, hwnd, seq) = {
        let h = host_g(cx);
        if !h.open {
            return;
        }
        h.open = false;
        SHOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        h.closed_at = Some(Instant::now());
        h.close_seq += 1;
        (h.win, h.hwnd, h.close_seq)
    };
    // with sliding panels the window stays up for the quick slide out (the panel is still its old self, only fading), then goes
    let sliding = win.and_then(|w| w.update(cx, |p, _, cx| p.begin_exit(cx)).ok()).unwrap_or(false);
    if !sliding {
        finish_close(cx, win, hwnd);
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(motion::OUT_MS + 30)).await;
        cx.update(|cx| {
            let h = host_g(cx);
            if h.close_seq == seq && !h.open {
                finish_close(cx, win, hwnd);
            }
        });
    })
    .detach();
}

/// Puts the window away and lets the panel drop what it held.
fn finish_close(cx: &mut App, win: Option<WindowHandle<Panel>>, hwnd: isize) {
    rf_win::dock::panel::hide(hwnd);
    if let Some(w) = win {
        let _ = w.update(cx, |p, window, cx| p.on_close(window, cx));
    }
}

/// The long-press detail view that replaces the tile grid.
enum Detail {
    Wifi(Entity<WifiPanel>),
    Bt(Entity<BtPanel>),
    Mixer(Entity<MixerPanel>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pw {
    Lock,
    Sleep,
    SignOut,
    Restart,
    Shutdown,
}

impl Pw {
    fn action(self) -> Action {
        match self {
            Pw::Lock => Action::Lock,
            Pw::Sleep => Action::Sleep,
            Pw::SignOut => Action::SignOut,
            Pw::Restart => Action::Restart,
            Pw::Shutdown => Action::Shutdown,
        }
    }
    fn needs_confirm(self) -> bool {
        matches!(self, Pw::Restart | Pw::Shutdown)
    }
    fn ask(self) -> &'static str {
        match self {
            Pw::Restart => crate::t!("Yeniden başlatılsın mı?"),
            _ => crate::t!("Bilgisayar kapatılsın mı?"),
        }
    }
}

fn run_power(p: Pw) {
    std::thread::spawn(move || {
        if let Err(e) = perform(p.action()) {
            log::warn!("control centre: power action failed: {e:#}");
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    /// A tile of the resting panel (extra rows under the connectivity card).
    Rest,
    /// Active tile number i in edit mode.
    Active(usize),
    /// An available tile in edit mode.
    Avail,
}

struct Panel {
    focus: FocusHandle,
    _lost: Subscription,
    tk: &'static Tokens,
    dark: bool,
    accent: u32,
    scale: f32,
    right: i32,
    top: i32,
    hwnd: isize,
    open: bool,
    session: u64,
    /// Sliding panels (read when it opens), whether the slide out is running, and a counter that restarts it.
    slide: bool,
    exiting: bool,
    exit_n: usize,
    /// Counter of the detail views (restarts their slide in).
    detail_n: usize,
    tiles: Vec<String>,
    widgets: Vec<(String, Box<dyn CcWidget>)>,
    /// Switch states as Windows reports them, filled after the open by a thread.
    states: HashMap<&'static str, Option<bool>>,
    /// Whether an app tile's app is there; known only for tiles whose check has run (sheet opened, tile pressed).
    installed: HashMap<&'static str, bool>,
    editing: bool,
    adding: bool,
    hint: bool,
    confirm: Option<Pw>,
    /// Press on a tile or widget in edit mode (a tap until it moves), what is carried, and what it is over.
    held: Option<ed::Held>,
    carry: Option<ed::Carry>,
    over: Option<Over>,
    over_fresh: bool,
    drag_n: usize,
    /// The tile just dropped (it settles).
    settle: Option<String>,
    settle_n: usize,
    /// Hold ring and hover breath on a tile at rest.
    ring: Option<String>,
    ring_ms: u64,
    ring_n: usize,
    hover_n: u64,
    breathe: Option<String>,
    hold: u64,
    hold_ms: u64,
    /// The hold already did its work, so the click that ends it must not press the tile.
    fired: bool,
    /// Built when the panel opens, dropped when it closes.
    sliders: Option<Entity<SlidersSection>>,
    /// How many slider rows the window was last sized for.
    sl_rows: usize,
    /// The round button last pressed and a counter that restarts its press bounce.
    bounce: (&'static str, usize),
    detail: Option<Detail>,
    /// A detail view asked for by a long press; built at the next draw, which has the window it needs.
    want: Option<&'static str>,
    /// The media source, subscribed while the panel is open only.
    media: Option<media::Media>,
    now: Arc<Mutex<Option<MediaSession>>>,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _lost = crate::fluent_menu::observe_lost(window, cx, |_, _, cx| cx.defer(close));
        let dark = rf_win::accent::system_is_dark();
        Self {
            focus: cx.focus_handle(),
            _lost,
            tk: super::cc_theme::Tokens::of(0),
            dark,
            accent: 0x0A84FF,
            scale: 1.0,
            right: 0,
            top: 0,
            hwnd: 0,
            open: false,
            session: 0,
            slide: false,
            exiting: false,
            exit_n: 0,
            detail_n: 0,
            tiles: Vec::new(),
            widgets: Vec::new(),
            states: HashMap::new(),
            installed: HashMap::new(),
            editing: false,
            adding: false,
            hint: false,
            confirm: None,
            held: None,
            carry: None,
            over: None,
            over_fresh: false,
            drag_n: 0,
            settle: None,
            settle_n: 0,
            ring: None,
            ring_ms: 600,
            ring_n: 0,
            hover_n: 0,
            breathe: None,
            hold: 0,
            hold_ms: 600,
            fired: false,
            sliders: None,
            sl_rows: 0,
            bounce: ("", 0),
            detail: None,
            want: None,
            media: None,
            now: Arc::new(Mutex::new(None)),
        }
    }

    /// Reads the settings, builds the widgets, starts the reads. Returns the size to show (logical px).
    fn on_open(&mut self, scale: f32, right: i32, top: i32, hwnd: isize, _window: &mut Window, cx: &mut Context<Self>) -> (f32, f32) {
        let s = Settings::load_readonly().unwrap_or_default();
        self.tk = Tokens::of(s.cc_theme);
        self.dark = rf_win::accent::system_is_dark();
        self.accent = if self.tk.system_accent { rf_win::accent::color() & 0xFF_FFFF } else { self.tk.accent };
        self.scale = scale;
        self.right = right;
        self.top = top;
        self.hwnd = hwnd;
        self.hold_ms = if s.cc_hold_ms == 0 { 600 } else { u64::from(s.cc_hold_ms).clamp(300, 5000) };
        let (tiles, widgets) = lay::split(&s.cc_layout);
        self.tiles = tiles.into_iter().filter(|t| cc_tiles::get(t).is_some()).collect();
        self.widgets = widgets
            .into_iter()
            .filter_map(|id| cc_widgets::REGISTRY.iter().find(|(wid, ..)| *wid == id).map(|(_, _, _, make)| (id, make())))
            .collect();
        for (_, w) in self.widgets.iter_mut() {
            w.on_open();
        }
        self.editing = false;
        self.adding = false;
        self.confirm = None;
        self.held = None;
        self.carry = None;
        self.over = None;
        self.ring = None;
        self.breathe = None;
        self.hint = !s.cc_hint_seen;
        let (tk, dark) = (self.tk, self.dark);
        let sl = cx.new(|cx| SlidersSection::new(tk, cx));
        sl.update(cx, |s, cx| {
            s.set_dark(dark, cx);
            s.on_open(cx);
        });
        self.sl_rows = SlidersSection::rows_now();
        // monitors and the audio device show up after the open: the window follows the real row count
        cx.observe(&sl, |this, _, cx| {
            let n = SlidersSection::rows_now();
            if n != this.sl_rows {
                this.sl_rows = n;
                if this.open {
                    this.apply_size(cx);
                }
                cx.notify();
            }
        })
        .detach();
        // the chevron beside the volume asks for the mixer detail (built at the next draw, like a long press on Wi-Fi)
        cx.subscribe(&sl, |this, _, _: &OpenMixer, cx| {
            if this.open && !this.editing && !this.adding && this.detail.is_none() {
                this.want = Some("mixer");
                this.apply_size(cx);
                cx.notify();
            }
        })
        .detach();
        self.sliders = Some(sl);
        let now = self.now.clone();
        self.media = Some(media::subscribe(move |snap| {
            if let Ok(mut g) = now.lock() {
                *g = snap.session.clone();
            }
        }));
        self.open = true;
        self.exiting = false;
        self.slide = crate::settings::animations() && s.topbar_slide_panels;
        self.session += 1;
        self.refresh(cx);
        self.tick(cx);
        self.size()
    }

    /// Starts the slide out; false when the panel does not slide (it is put away at once).
    fn begin_exit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.slide || !self.open {
            return false;
        }
        self.exiting = true;
        self.exit_n += 1;
        self.hold += 1;
        cx.notify();
        true
    }

    fn on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.exiting = false;
        self.hold += 1;
        self.want = None;
        if let Some(sl) = self.sliders.take() {
            sl.update(cx, |s, cx| s.on_close(cx));
        }
        self.media = None;
        if let Ok(mut g) = self.now.lock() {
            *g = None;
        }
        self.drop_detail(window, cx);
        for (_, w) in self.widgets.iter_mut() {
            w.on_close();
        }
        self.widgets.clear();
        self.states.clear();
        self.installed.clear();
        self.editing = false;
        self.adding = false;
        self.confirm = None;
        cx.notify();
    }

    fn drop_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.detail.take() {
            Some(Detail::Wifi(e)) => e.update(cx, |w, cx| w.on_close(window, cx)),
            Some(Detail::Bt(e)) => e.update(cx, |b, cx| b.on_close(cx)),
            Some(Detail::Mixer(e)) => e.update(cx, |m, cx| m.on_close(cx)),
            None => {}
        }
    }

    /// Back from a detail view to the grid.
    fn close_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.want = None;
        self.drop_detail(window, cx);
        self.apply_size(cx);
        cx.notify();
    }

    fn build_detail(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.detail_n += 1;
        let (tk, dark) = (self.tk, self.dark);
        self.detail = Some(if id == "wifi" {
            let e = cx.new(|cx| WifiPanel::new(tk, window, cx));
            e.update(cx, |w, cx| {
                w.set_dark(dark, cx);
                w.on_open(cx);
            });
            Detail::Wifi(e)
        } else if id == "mixer" {
            let e = cx.new(|cx| MixerPanel::new(tk, cx));
            e.update(cx, |m, cx| {
                m.set_dark(dark, cx);
                m.on_open(cx);
            });
            Detail::Mixer(e)
        } else {
            let e = cx.new(|cx| BtPanel::new(tk, cx));
            e.update(cx, |b, cx| {
                b.set_dark(dark, cx);
                b.on_open(cx);
            });
            Detail::Bt(e)
        });
    }

    /// Reads the switches on a thread and shows them when the answers are in.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let mut list: Vec<Tile> = self.tiles.iter().filter_map(|i| cc_tiles::get(i)).filter(|t| t.is_switch()).copied().collect();
        // (the auto-brightness row under the sliders needs its state even when the tile is not in the grid)
        if let Some(t) = cc_tiles::get("autobright").filter(|t| !list.iter().any(|l| l.id == t.id)) {
            list.push(*t);
        }
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { list.iter().map(|t| (t.id, t.read())).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |p, cx| {
                if p.open {
                    p.states.extend(r);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// While the panel is open and has widgets, draw again every second so what they fetch shows. Stops by itself when closed.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let session = self.session;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let go = this
                    .update(cx, |p, cx| {
                        if !p.open || p.session != session {
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !go {
                    break;
                }
            }
        })
        .detach();
    }

    fn size(&self) -> (f32, f32) {
        let sizes: Vec<Size> = self.widgets.iter().map(|(_, w)| w.size()).collect();
        let plan = Plan { pad: self.tk.pad, gap: self.tk.gap, tiles: self.tiles.len(), sliders: sliders_h(self.tk), editing: self.editing };
        let (w, mut h) = lay::panel_size(plan, &sizes);
        if self.adding || self.want.is_some() || self.detail.is_some() {
            h = h.max(380.0);
        }
        (w, h)
    }

    /// The window follows the layout: same top right corner, new size.
    fn apply_size(&self, cx: &mut Context<Self>) {
        let (w, h) = self.size();
        let s = self.scale;
        let r = Rect::new(self.right - (w * s).round() as i32, self.top, self.right, self.top + (h * s).round() as i32);
        let hwnd = self.hwnd;
        cx.spawn(async move |_, _| {
            rf_win::dock::panel::show_at(hwnd, r);
        })
        .detach();
    }

    /// Every change is saved the moment it is made (on a thread), so what the user sees is what a restart brings back.
    fn save_layout(&mut self) {
        let list = lay::join(&self.tiles, &self.widgets.iter().map(|(i, _)| i.clone()).collect::<Vec<_>>());
        std::thread::spawn(move || {
            if let Some((mut s, table)) = Settings::load_followed() {
                Settings::follow_file(table);
                s.cc_layout = list;
                s.save();
                super::view::mark_saved();
            }
        });
    }

    /// The layout changed: save it, read the new tiles' states, fit the window to it, draw.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.save_layout();
        self.refresh(cx);
        self.apply_size(cx);
        cx.notify();
    }

    fn animate(&self) -> bool {
        crate::settings::animations()
    }

    fn start_hold(&mut self, target: Option<&'static str>, cx: &mut Context<Self>) {
        self.hold += 1;
        self.fired = false;
        self.ring = None;
        if self.editing || self.adding || self.detail.is_some() {
            return;
        }
        let n = self.hold;
        let detail = target.filter(|t| matches!(*t, "wifi" | "bluetooth"));
        let ms = if detail.is_some() { DETAIL_MS } else { self.hold_ms };
        if let Some(id) = target {
            // a ring grows round the tile while the button is held, full at the moment the hold fires
            self.ring = Some(id.to_string());
            self.ring_ms = ms;
            self.ring_n += 1;
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |p, cx| {
                if p.hold != n || !p.open {
                    return;
                }
                p.fired = true;
                p.ring = None;
                match detail {
                    Some(id) => {
                        p.want = Some(id);
                        p.apply_size(cx);
                        cx.notify();
                    }
                    None => p.enter_edit(cx),
                }
            });
        })
        .detach();
    }

    /// The button went up: the hold is over (a ring still growing goes).
    fn stop_hold(&mut self, cx: &mut Context<Self>) {
        self.hold += 1;
        if self.ring.take().is_some() {
            cx.notify();
        }
    }

    /// The pointer rests on a tile at rest: after a second it breathes (until the user has entered edit mode once).
    fn hover_tile(&mut self, id: &'static str, on: bool, cx: &mut Context<Self>) {
        self.hover_n += 1;
        if self.breathe.take().is_some() {
            cx.notify();
        }
        if !on || !self.hint || self.editing || !self.animate() {
            return;
        }
        let n = self.hover_n;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = this.update(cx, |p, cx| {
                if p.hover_n == n && p.open && !p.editing {
                    p.breathe = Some(id.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn enter_edit(&mut self, cx: &mut Context<Self>) {
        self.editing = true;
        self.ring = None;
        self.breathe = None;
        self.held = None;
        self.carry = None;
        self.over = None;
        self.settle = None;
        if std::mem::take(&mut self.hint) {
            // the user knows how to get here now: the tiles stop breathing, for good
            std::thread::spawn(|| {
                if let Some((mut s, table)) = Settings::load_followed() {
                    Settings::follow_file(table);
                    s.cc_hint_seen = true;
                    s.save();
                    super::view::mark_saved();
                }
            });
        }
        self.check_apps(cx);
        self.apply_size(cx);
        cx.notify();
    }

    fn leave_edit(&mut self, cx: &mut Context<Self>) {
        self.editing = false;
        self.adding = false;
        self.held = None;
        self.carry = None;
        self.over = None;
        self.settle = None;
        self.apply_size(cx);
        cx.notify();
    }

    /// Back to the default tiles and widgets.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.tiles = ed::default_tiles();
        for (_, mut w) in self.widgets.drain(..) {
            w.on_close();
        }
        for id in ed::default_widgets() {
            if let Some((_, _, _, make)) = cc_widgets::REGISTRY.iter().find(|(wid, ..)| *wid == id) {
                let mut w = make();
                w.on_open();
                self.widgets.push((id, w));
            }
        }
        self.changed(cx);
    }

    /// A press on a tile or widget in edit mode: a drag if it moves, a tap if it does not.
    fn pick(&mut self, id: String, widget: bool, from_active: bool, x: f32, y: f32) {
        self.held = Some(ed::Held { id, widget, from_active, x0: x, y0: y });
        self.carry = None;
        self.over = None;
        self.settle = None;
    }

    /// The pointer is over this drop place (the deepest element says so first and wins).
    fn zone(&mut self, o: Over, cx: &mut Context<Self>) {
        if self.over_fresh || self.carry.is_none() {
            return;
        }
        self.over_fresh = true;
        if self.over.as_ref() != Some(&o) {
            self.over = Some(o);
            cx.notify();
        }
    }

    /// The pointer moved. Past the threshold a press becomes a drag; the carried thing follows the pointer.
    fn motion(&mut self, x: f32, y: f32, down: bool, cx: &mut Context<Self>) {
        if !self.over_fresh && self.over.take().is_some() {
            cx.notify();
        }
        self.over_fresh = false;
        let Some(h) = self.held.clone() else { return };
        if !down {
            // the button went up where this window could not see it
            self.release(cx);
            return;
        }
        match self.carry.as_mut() {
            Some(c) => {
                c.x = x;
                c.y = y;
            }
            None => {
                if !ed::moved_far(h.x0, h.y0, x, y) {
                    return;
                }
                self.drag_n += 1;
                self.carry = Some(ed::Carry { held: h, x, y });
            }
        }
        cx.notify();
    }

    /// The button went up: drop what is carried where the pointer is, or take a tap on a tile.
    fn release(&mut self, cx: &mut Context<Self>) {
        let (held, carry, over) = (self.held.take(), self.carry.take(), self.over.take());
        let Some(h) = held else { return };
        let mut changed = false;
        if carry.is_some() {
            if h.widget {
                if let Some(Over::Widget(onto)) = over {
                    changed = self.move_widget(&h.id, &onto);
                }
            } else if let Some(o) = over {
                changed = ed::drop_tile(&mut self.tiles, &h.id, &o);
                if changed && self.tiles.iter().any(|t| *t == h.id) {
                    self.settle = Some(h.id.clone());
                    self.settle_n += 1;
                }
            }
        } else if !h.widget {
            changed = ed::tap_tile(&mut self.tiles, &h.id);
        }
        if changed {
            self.changed(cx);
        } else {
            cx.notify();
        }
    }

    fn press(&mut self, t: Tile, cx: &mut Context<Self>) {
        if t.is_switch() {
            // greyed: this machine has no such thing
            if matches!(self.states.get(t.id), Some(None)) {
                return;
            }
            let now = self.states.get(t.id).copied().flatten();
            self.states.insert(t.id, Some(!now.unwrap_or(false)));
            cx.notify();
            cx.spawn(async move |this, cx| {
                cx.background_spawn(async move {
                    t.press(now);
                })
                .await;
                // the radios take a moment: show what Windows says once it has had it
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let r = cx.background_spawn(async move { t.read() }).await;
                let _ = this.update(cx, |p, cx| {
                    if p.open {
                        p.states.insert(t.id, r);
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        let stays = matches!(t.act, cc_tiles::Act::PowerMode);
        if !stays {
            cx.defer(close);
        }
        // the panel is put away first (a screenshot must not have it in the picture)
        cx.spawn(async move |_, cx| {
            if !stays {
                cx.background_executor().timer(Duration::from_millis(220)).await;
            }
            cx.background_spawn(async move {
                t.press(None);
            })
            .await;
        })
        .detach();
    }

    /// The Add sheet: the widgets not shown yet (tiles are added from the edit screen itself).
    fn open_sheet(&mut self, cx: &mut Context<Self>) {
        self.adding = true;
        self.apply_size(cx);
        cx.notify();
    }

    /// Which app tiles have their app: one registry read each, made when edit mode opens, never before.
    fn check_apps(&mut self, cx: &mut Context<Self>) {
        let apps: Vec<Tile> = cc_tiles::ALL.iter().filter(|t| matches!(t.act, cc_tiles::Act::Provider(_))).copied().collect();
        cx.spawn(async move |this, cx| {
            let r = cx.background_spawn(async move { apps.iter().map(|t| (t.id, t.installed())).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |p, cx| {
                if p.open {
                    p.installed.extend(r);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn add_widget(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if let Some((_, _, _, make)) = cc_widgets::REGISTRY.iter().find(|(wid, ..)| *wid == id) {
            if !self.widgets.iter().any(|(i, _)| i == id) {
                let mut w = make();
                w.on_open();
                self.widgets.push((id.to_string(), w));
            }
        }
        self.adding = false;
        self.changed(cx);
    }

    fn remove_tile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tiles.retain(|t| t != id);
        self.changed(cx);
    }

    fn remove_widget(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.widgets.iter().position(|(w, _)| w == id) {
            let (_, mut w) = self.widgets.remove(i);
            w.on_close();
            self.changed(cx);
        }
    }

    /// The dragged widget takes the place of the one it is dropped on. True when the order changed.
    fn move_widget(&mut self, from: &str, onto: &str) -> bool {
        let (Some(a), Some(b)) = (self.widgets.iter().position(|(i, _)| i == from), self.widgets.iter().position(|(i, _)| i == onto)) else { return false };
        if a == b {
            return false;
        }
        let item = self.widgets.remove(a);
        self.widgets.insert(b, item);
        true
    }

    /// The colour a tile has when it is on.
    fn on_colour(&self, id: &str) -> u32 {
        match id {
            "dnd" => 0x5E5CE6,
            "location" => 0x0A84FF,
            _ => self.accent,
        }
    }

    /// The ring that grows round a tile while the button is held on it.
    fn ring_el(&self, id: &str, base: f32, radius: f32) -> Option<AnyElement> {
        if self.ring.as_deref() != Some(id) || !self.animate() {
            return None;
        }
        Some(
            div()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w(px(base))
                .h(px(base))
                .rounded(px(radius))
                .border_2()
                .border_color(Tint::new(self.accent, 1.0).hsla())
                .with_animation(("cc-ring", self.ring_n), Animation::new(Duration::from_millis(self.ring_ms)), move |el, p| {
                    let g = -6.0 * p;
                    let z = base + 12.0 * p;
                    el.left(px(g)).top(px(g)).w(px(z)).h(px(z)).opacity(0.25 + 0.75 * p)
                })
                .into_any_element(),
        )
    }

    fn colours(&self) -> (u32, u32) {
        if self.dark { (0xFFFFFF, 0xB4B4BC) } else { (0x1C1C1E, 0x5A5A62) }
    }

    /// One tile (icon above, name under): at rest, active in edit mode, or available in edit mode.
    fn tile_cell(&self, key: usize, t: Tile, zone: Zone, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, muted) = self.colours();
        let on = zone != Zone::Avail && self.states.get(t.id).copied().flatten() == Some(true);
        let known = !t.is_switch() || self.states.contains_key(t.id);
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let radius = match tk.toggle {
            ToggleShape::Round => 22.0,
            ToggleShape::Pill => 16.0,
            ToggleShape::Square => (tk.radius_module * 0.5).min(14.0),
        };
        let missing = t.is_switch() && matches!(self.states.get(t.id), Some(None));
        let name = if t.id == "autobright" && missing {
            crate::t!("Işık sensörü yok").to_string()
        } else if self.installed.get(t.id) == Some(&false) {
            format!("{} {}", crate::t!("Yükle"), crate::i18n::t(t.title))
        } else {
            crate::i18n::t(t.title).to_string()
        };
        let accent = self.accent;
        let on_c = self.on_colour(t.id);
        let animate = self.animate();
        let id: &'static str = t.id;
        let base = 44.0_f32;
        let carried = self.carry.as_ref().is_some_and(|c| !c.held.widget && c.held.id == id);
        let target = self.carry.as_ref().is_some_and(|c| !c.held.widget) && matches!((&self.over, zone), (Some(Over::Slot(j)), Zone::Active(i)) if *j == i);
        let settle = animate && self.settle.as_deref() == Some(id);
        let breathe = animate && !self.editing && self.breathe.as_deref() == Some(id);
        let icon = div()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w(px(base))
            .h(px(base))
            .rounded(px(radius))
            .flex()
            .items_center()
            .justify_center()
            .bg(if target {
                Tint::new(accent, 0.35).hsla()
            } else if on {
                Tint::new(on_c, 1.0).hsla()
            } else {
                Tint::new(module.0, f32::from(module.1) / 255.0).hsla()
            })
            .text_size(px(18.))
            .text_color(if on { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() })
            .font_family(crate::icons::windows_theme_font_family())
            .when(tk.glow > 0.0 && on, |d| d.shadow_md())
            .child(t.glyph);
        let icon = if settle {
            // dropped: it lands from a touch bigger
            icon.with_animation(("cc-settle", self.settle_n), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), move |el, p| {
                let d = 1.3 * (1.0 - p);
                el.left(px(-d)).top(px(-d)).w(px(base + 2.0 * d)).h(px(base + 2.0 * d))
            })
            .into_any_element()
        } else if breathe {
            // 1 -> .97 -> 1, again and again while the pointer rests on it
            icon.with_animation("cc-breathe", Animation::new(Duration::from_millis(1600)).repeat().with_easing(ease_in_out), move |el, p| {
                let o = 0.015 * base * (1.0 - (2.0 * p - 1.0).abs());
                el.left(px(o)).top(px(o)).w(px(base - 2.0 * o)).h(px(base - 2.0 * o))
            })
            .into_any_element()
        } else {
            icon.into_any_element()
        };
        let badge = div()
            .id(("cct-minus", key))
            .absolute()
            .top(px(-4.))
            .left(px(-2.))
            .w(px(20.))
            .h(px(20.))
            .rounded(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .bg(Tint::new(0x8E8E93, 1.0).hsla())
            .text_color(Tint::new(0xFFFFFF, 1.0).hsla())
            .text_size(px(15.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.remove_tile(id, cx);
            }))
            .child("\u{2212}");
        let holder = div()
            .relative()
            .flex_none()
            .w(px(base))
            .h(px(base))
            .child(icon)
            .children(self.ring_el(id, base, radius))
            .when(matches!(zone, Zone::Active(_)), |d| d.child(badge));
        let size = lay::tile(tk.gap);
        let mut el = div()
            .id((if zone == Zone::Avail { "cca" } else { "cct" }, key))
            .relative()
            .flex_none()
            .w(px(size))
            .h(px(size))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .when(!known || missing, |d| d.opacity(0.5))
            .when(carried, |d| d.opacity(0.3))
            .cursor_pointer()
            .child(holder)
            .child(div().w_full().text_center().truncate().text_size(px(tk.text_small)).text_color(Tint::new(muted, 1.0).hsla()).child(name));
        el = match zone {
            Zone::Rest => el
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.start_hold(Some(id), cx);
                    cx.stop_propagation();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.stop_hold(cx)))
                .on_hover(cx.listener(move |this, on: &bool, _, cx| this.hover_tile(id, *on, cx)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if std::mem::take(&mut this.fired) || this.editing {
                        return;
                    }
                    this.press(t, cx);
                })),
            Zone::Active(i) => el
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.pick(id.to_string(), false, true, f32::from(ev.position.x), f32::from(ev.position.y));
                    cx.stop_propagation();
                }))
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| this.zone(Over::Slot(i), cx))),
            Zone::Avail => el
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.pick(id.to_string(), false, false, f32::from(ev.position.x), f32::from(ev.position.y));
                    cx.stop_propagation();
                }))
                .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.zone(Over::Avail, cx))),
        };
        // in edit mode every tile shakes a little, each on its own beat
        if self.editing && animate && zone != Zone::Rest && !carried {
            el.with_animation(("cc-jig", key + if zone == Zone::Avail { 100 } else { 0 }), Animation::new(Duration::from_millis(260)).repeat(), move |e, p| {
                let (dx, dy) = ed::jiggle(key, p);
                e.left(px(dx)).top(px(dy))
            })
            .into_any_element()
        } else {
            el.into_any_element()
        }
    }

    fn widget_view(&self, i: usize, w: &(String, Box<dyn CcWidget>), cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, muted) = self.colours();
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let (cols, rows) = w.1.size().cells();
        let cell = lay::cell(tk.gap);
        let _ = rows;
        let width = f32::from(cols) * cell + f32::from(cols - 1) * tk.gap;
        let height = lay::widget_h(w.1.size(), tk.gap);
        let ctx = Ctx { dark: self.dark, text, muted, accent: self.accent, width, height, tokens: tk };
        let id = w.0.clone();
        let accent = self.accent;
        let editing = self.editing;
        let rm_id = id.clone();
        let pick_id = id.clone();
        let zone_id = id.clone();
        let carried = self.carry.as_ref().is_some_and(|c| c.held.widget && c.held.id == id);
        let target = self.carry.as_ref().is_some_and(|c| c.held.widget && !carried) && matches!(&self.over, Some(Over::Widget(o)) if *o == id);
        let badge = div()
            .id(("ccw-minus", i))
            .absolute()
            .top(px(8.))
            .left(px(8.))
            .w(px(20.))
            .h(px(20.))
            .rounded(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .bg(Tint::new(0xFF453A, 1.0).hsla())
            .text_color(Tint::new(0xFFFFFF, 1.0).hsla())
            .text_size(px(15.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.remove_widget(&rm_id, cx);
            }))
            .child("\u{2212}");
        let el = div()
            .id(("ccw", i))
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(tk.radius_module))
            .bg(if target { Tint::new(accent, 0.3).hsla() } else { Tint::new(module.0, f32::from(module.1) / 255.0).hsla() })
            .overflow_hidden()
            .when(carried, |d| d.opacity(0.3))
            .child(w.1.render(&ctx))
            .when(editing, move |d| {
                d.child(badge)
                    .cursor_grab()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.pick(pick_id.clone(), true, true, f32::from(ev.position.x), f32::from(ev.position.y));
                        cx.stop_propagation();
                    }))
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| this.zone(Over::Widget(zone_id.clone()), cx)))
            });
        if editing && self.animate() && !carried {
            el.with_animation(("ccw-jig", i), Animation::new(Duration::from_millis(260)).repeat(), move |e, p| {
                let (dx, dy) = ed::jiggle(i + 3, p);
                e.left(px(dx)).top(px(dy))
            })
            .into_any_element()
        } else {
            el.into_any_element()
        }
    }

    /// A header button of the editor: a 30 px pill (Done is the blue one).
    fn button(&self, id: &'static str, label: String, strong: bool, cx: &mut Context<Self>, f: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> AnyElement {
        let (text, _) = self.colours();
        let tk = self.tk;
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let accent = if strong { 0x0A84FF } else { self.accent };
        div()
            .id(id)
            .h(px(30.))
            .px(px(14.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(15.))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .bg(if strong { Tint::new(accent, 1.0).hsla() } else if self.dark { Tint::new(0xFFFFFF, 0.2).hsla() } else { Tint::new(module.0, f32::from(module.1) / 255.0).hsla() })
            .text_color(if strong { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() })
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| f(this, cx)))
            .child(label)
            .into_any_element()
    }

    fn power_button(&self, id: &'static str, glyph: &'static str, tip: &'static str, p: Pw, cx: &mut Context<Self>) -> AnyElement {
        let (text, _) = self.colours();
        let dark = self.dark;
        let red = p == Pw::Shutdown;
        let fill = if red { v6::POWER_OFF_FILL } else { v6::POWER_FILL };
        let bg = Tint::new(fill.0, f32::from(fill.1) / 255.0).hsla();
        let fg = if red { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() };
        let btn = v6::POWER_BTN;
        let pressed = self.bounce.0 == id;
        let circle = move |size: f32| {
            div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(size / 2.0))
                .bg(bg)
                .text_color(fg)
                .text_size(px(18.))
                .font_family(crate::icons::windows_theme_font_family())
                .child(if glyph.is_empty() { Icon::new(L::LogOut).size(px(18.)).into_any_element() } else { glyph.into_any_element() })
        };
        let inner = if pressed && crate::settings::animations() {
            circle(btn)
                .with_animation(("cc-pw", self.bounce.1), Animation::new(Duration::from_millis(v6::PRESS_MS)).with_easing(ease_out_quint()), move |_, t| {
                    circle(btn * (v6::PRESS_SCALE + (1.0 - v6::PRESS_SCALE) * t))
                })
                .into_any_element()
        } else {
            circle(btn).into_any_element()
        };
        div()
            .id(id)
            .w(px(btn))
            .h(px(btn))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(look::hover_fill(dark).hsla()).rounded(px(btn / 2.0)))
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(crate::i18n::t(tip).to_string()).build(w, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, _| this.bounce = (id, this.bounce.1.wrapping_add(1))))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.editing {
                    return;
                }
                if p.needs_confirm() {
                    this.confirm = Some(p);
                    cx.notify();
                } else {
                    cx.defer(close);
                    run_power(p);
                }
            }))
            .child(inner)
            .into_any_element()
    }

    fn power_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, _) = self.colours();
        let row = div().flex().flex_none().flex_row().gap(px(tk.gap)).h(px(lay::POWER_H));
        if let Some(p) = self.confirm {
            let module = if self.dark { tk.module_dark } else { tk.module_light };
            return row
                .items_center()
                .px(px(tk.pad))
                .rounded(px(tk.radius_module))
                .bg(Tint::new(module.0, f32::from(module.1) / 255.0).hsla())
                .child(div().flex_1().text_size(px(tk.text_body)).text_color(Tint::new(text, 1.0).hsla()).child(p.ask()))
                .child(self.button("cc-yes", crate::t!("Evet").to_string(), true, cx, move |this, cx| {
                    this.confirm = None;
                    cx.defer(close);
                    run_power(p);
                }))
                .child(self.button("cc-no", crate::t!("Hayır").to_string(), false, cx, |this, cx| {
                    this.confirm = None;
                    cx.notify();
                }))
                .into_any_element();
        }
        row.justify_between()
            .px(px(v6::POWER_PAD_X))
            .pt(px(v6::POWER_PAD_TOP))
            .child(self.power_button("cc-lock", "\u{E72E}", crate::t!("Kilitle"), Pw::Lock, cx))
            .child(self.power_button("cc-signout", "", crate::t!("Oturumu kapat"), Pw::SignOut, cx))
            .child(self.power_button("cc-sleep", "\u{E708}", crate::t!("Uyku"), Pw::Sleep, cx))
            .child(self.power_button("cc-restart", "\u{E777}", crate::t!("Yeniden başlat"), Pw::Restart, cx))
            .child(self.power_button("cc-off", "\u{E7E8}", crate::t!("Bilgisayarı kapat"), Pw::Shutdown, cx))
            .into_any_element()
    }

    /// The Add widget sheet: one row for each widget not shown yet (tiles are added from the edit screen).
    fn sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, muted) = self.colours();
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let dark = self.dark;
        let mut col = div().id("cc-sheet").flex_1().min_h(px(0.)).overflow_y_scroll().flex().flex_col().gap(px(6.));
        let mut any = false;
        let row = |id: String, glyph: &'static str, name: String, hint: &'static str| {
            div()
                .id(SharedString::from(id))
                .h(px(40.))
                .px(px(10.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .rounded(px(tk.radius_module * 0.6))
                .bg(Tint::new(module.0, f32::from(module.1) / 255.0).hsla())
                .cursor_pointer()
                .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                .child(div().w(px(24.)).text_size(px(16.)).text_color(Tint::new(text, 1.0).hsla()).font_family(crate::icons::windows_theme_font_family()).child(glyph))
                .child(div().flex_1().truncate().text_size(px(tk.text_body)).text_color(Tint::new(text, 1.0).hsla()).child(name))
                .child(div().text_size(px(tk.text_small)).text_color(Tint::new(muted, 1.0).hsla()).child(hint))
        };
        let shown_w: Vec<String> = self.widgets.iter().map(|(i, _)| i.clone()).collect();
        for id in lay::remaining(cc_widgets::REGISTRY.iter().map(|(i, ..)| *i), &shown_w) {
            let Some((_, title, _, _)) = cc_widgets::REGISTRY.iter().find(|(i, ..)| *i == id) else { continue };
            any = true;
            col = col.child(row(format!("add-w-{id}"), "\u{E8A1}", crate::i18n::t(title).to_string(), "+").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.add_widget(id, cx))));
        }
        if !any {
            col = col.child(div().p(px(12.)).text_size(px(tk.text_body)).text_color(Tint::new(muted, 1.0).hsla()).child(crate::t!("Eklenecek bir şey kalmadı")));
        }
        col.into_any_element()
    }

    /// The top row of the resting panel: the connectivity card (four round buttons) and the Now Playing card (mockup `.m.hp`).
    fn top_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let side = (lay::INNER_W - tk.gap) / 2.0;
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let mut col = div()
            .w(px(side))
            .h(px(v6::TOP_H))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(v6::MEDIA_PAD))
            .rounded(px(tk.radius_module))
            .bg(Tint::new(module.0, f32::from(module.1) / 255.0).hsla());
        let list: Vec<Tile> = self.tiles.iter().filter_map(|t| cc_tiles::get(t)).copied().take(4).collect();
        for (r, pair) in list.chunks(2).enumerate() {
            let mut line = div().flex().flex_row().justify_between();
            for (c, t) in pair.iter().enumerate() {
                line = line.child(self.round_tile(r * 2 + c, *t, cx));
            }
            col = col.child(line);
        }
        div().flex().flex_none().flex_row().gap(px(tk.gap)).child(col).child(self.now_playing(side, cx)).into_any_element()
    }

    fn round_tile(&self, i: usize, t: Tile, cx: &mut Context<Self>) -> AnyElement {
        let (text, _) = self.colours();
        let on = self.states.get(t.id).copied().flatten() == Some(true);
        let known = !t.is_switch() || self.states.contains_key(t.id);
        let missing = t.is_switch() && matches!(self.states.get(t.id), Some(None));
        let on_c = match t.id {
            "dnd" => v6::PURPLE,
            _ => self.accent,
        };
        let a = |c: (u32, u8)| (c.0, f32::from(c.1) / 255.0);
        // off: a glass circle, except Location (a plain grey one with the paper plane)
        let off_c = if t.id == "location" { (v6::GREY, 1.0) } else { a(v6::OFF_FILL) };
        let (from, to) = if on { (off_c, (on_c, 1.0)) } else { ((on_c, 1.0), off_c) };
        let id: &'static str = t.id;
        let tip = t.title;
        let pressed = self.bounce.0 == id;
        let key = if pressed { 1000 + self.bounce.1 * 2 + usize::from(on) } else { usize::from(on) };
        let fg = if on || t.id == "location" { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() };
        let btn = v6::ROUND_BTN;
        let circle = move |size: f32, bg: Hsla| {
            div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(size / 2.0))
                .bg(bg)
                .text_color(fg)
                .text_size(px(v6::ROUND_ICON))
                .font_family(crate::icons::windows_theme_font_family())
                .child(t.glyph)
        };
        let breathing = self.animate() && !pressed && self.breathe.as_deref() == Some(id);
        let inner = if breathing {
            circle(btn, Tint::new(to.0, to.1).hsla())
                .with_animation("cc-breathe-r", Animation::new(Duration::from_millis(1600)).repeat().with_easing(ease_in_out), move |_, p| {
                    let o = 0.03 * btn * (1.0 - (2.0 * p - 1.0).abs());
                    circle(btn - o, Tint::new(to.0, to.1).hsla())
                })
                .into_any_element()
        } else if crate::settings::animations() {
            circle(btn, Tint::new(to.0, to.1).hsla())
                .with_animation(("cc-rt", key), Animation::new(Duration::from_millis(if pressed { v6::PRESS_MS } else { v6::FADE_MS })).with_easing(ease_out_quint()), move |_, t| {
                    let size = if pressed { btn * (v6::PRESS_SCALE + (1.0 - v6::PRESS_SCALE) * t) } else { btn };
                    circle(size, lerp_tint(from, to, t))
                })
                .into_any_element()
        } else {
            circle(btn, Tint::new(to.0, to.1).hsla()).into_any_element()
        };
        div()
            .id(("cc-round", i))
            .w(px(btn))
            .h(px(btn))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(!known || missing, |d| d.opacity(0.5))
            .cursor_pointer()
            .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(crate::i18n::t(tip).to_string()).build(w, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.bounce = (id, this.bounce.1.wrapping_add(1));
                this.start_hold(Some(id), cx);
                cx.stop_propagation();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.stop_hold(cx)))
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.hover_tile(id, *on, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if std::mem::take(&mut this.fired) || this.editing {
                    return;
                }
                this.press(t, cx);
            }))
            .relative()
            .child(inner)
            .children(self.ring_el(id, btn, btn / 2.0))
            .into_any_element()
    }

    /// The pencil under the resting tiles: opens the editor (so does holding a tile).
    fn pencil(&self, cx: &mut Context<Self>) -> AnyElement {
        let (text, _) = self.colours();
        let dark = self.dark;
        div()
            .h(px(ed::PENCIL_H))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .child(
                div()
                    .id("cc-pencil")
                    .w(px(ed::PENCIL_H))
                    .h(px(ed::PENCIL_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(ed::PENCIL_H / 2.0))
                    .bg(Tint::new(0xFFFFFF, 0.14).hsla())
                    .text_color(Tint::new(text, 1.0).hsla())
                    .text_size(px(11.))
                    .font_family(crate::icons::windows_theme_font_family())
                    .cursor_pointer()
                    .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                    .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(crate::t!("Düzenle").to_string()).build(w, cx))
                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.enter_edit(cx)))
                    .child("\u{E70F}"),
            )
            .into_any_element()
    }

    /// What the pointer carries in edit mode, drawn under it: lifted (bigger, with a shadow).
    fn carried_el(&self) -> Option<AnyElement> {
        let c = self.carry.as_ref()?;
        let tk = self.tk;
        let (text, _) = self.colours();
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let (x, y, n) = (c.x, c.y, self.drag_n);
        let animate = self.animate();
        let lift = move |el: Div, p: f32, w: f32, h: f32| {
            let k = 1.0 + 0.06 * p;
            let (kw, kh) = (w * k, h * k);
            el.left(px(x - kw / 2.0)).top(px(y - kh / 2.0)).w(px(kw)).h(px(kh))
        };
        let (w, h, el) = if c.held.widget {
            let size = self.widgets.iter().find(|(i, _)| *i == c.held.id).map(|(_, w)| w.size()).unwrap_or(Size::Small);
            let (cols, _) = size.cells();
            let w = f32::from(cols) * lay::cell(tk.gap) + f32::from(cols - 1) * tk.gap;
            let h = lay::widget_h(size, tk.gap);
            (w, h, div().rounded(px(tk.radius_module)).bg(Tint::new(module.0, 0.95).hsla()))
        } else {
            let t = cc_tiles::get(&c.held.id)?;
            let on = self.states.get(t.id).copied().flatten() == Some(true) && c.held.from_active;
            (
                44.0,
                44.0,
                div()
                    .rounded(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if on { Tint::new(self.on_colour(t.id), 1.0).hsla() } else { Tint::new(module.0, 1.0).hsla() })
                    .text_color(if on { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() })
                    .text_size(px(18.))
                    .font_family(crate::icons::windows_theme_font_family())
                    .child(t.glyph),
            )
        };
        let el = el.absolute().shadow_lg();
        Some(if animate {
            el.with_animation(("cc-lift", n), Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()), move |e, p| lift(e, p, w, h)).into_any_element()
        } else {
            lift(el, 1.0, w, h).into_any_element()
        })
    }

    fn now_playing(&self, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let session = self.now.lock().ok().and_then(|g| g.clone());
        let active = session.is_some();
        let (title, artist, playing) = match &session {
            Some(s) => (s.title.clone(), s.artist.clone(), s.playing),
            None => (crate::t!("Çalan yok").to_string(), String::new(), false),
        };
        let white = Tint::new(0xFFFFFF, 1.0).hsla();
        let ctl = |id: &'static str, glyph: &'static str, t: Transport, big: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .w(px(if big { 34. } else { 28. }))
                .h(px(if big { 34. } else { 28. }))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(17.))
                .text_size(px(if big { 19. } else { 15. }))
                .text_color(white)
                .font_family(crate::icons::windows_theme_font_family())
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                    if let Some(m) = &this.media {
                        m.transport(t);
                    }
                }))
                .child(glyph)
        };
        div()
            .id("cc-now")
            .w(px(side))
            .h(px(v6::TOP_H))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .relative()
            .overflow_hidden()
            .p(px(v6::MEDIA_PAD))
            .rounded(px(tk.radius_module))
            .bg(Tint::new(v6::MEDIA_FILL.0, f32::from(v6::MEDIA_FILL.1) / 255.0).hsla())
            .text_color(white)
            .when(!active, |d| d.opacity(0.55))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| { this.start_hold(None, cx); cx.stop_propagation(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.hold += 1))
            .child(div().absolute().top_0().left_0().size_full().bg(linear_gradient(
                135.,
                linear_color_stop(Tint::new(v6::MEDIA_FROM.0, f32::from(v6::MEDIA_FROM.1) / 255.0).hsla(), 0.),
                linear_color_stop(Tint::new(v6::MEDIA_TO.0, f32::from(v6::MEDIA_TO.1) / 255.0).hsla(), 1.),
            )))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(v6::MEDIA_TITLE)).font_weight(FontWeight::BOLD).truncate().child(title))
                    .child(div().text_size(px(v6::MEDIA_ARTIST)).text_color(Tint::new(0xFFFFFF, 0.7).hsla()).truncate().child(artist)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .when(active, |d| {
                        d.child(ctl("cc-prev", "\u{E892}", Transport::Previous, false, cx))
                            .child(ctl("cc-play", if playing { "\u{E769}" } else { "\u{E768}" }, Transport::PlayPause, true, cx))
                            .child(ctl("cc-next", "\u{E893}", Transport::Next, false, cx))
                    }),
            )
            .into_any_element()
    }

    /// The widgets' grid (a drop place for a carried widget in edit mode).
    fn widgets_area(&self, root: Stateful<Div>, sizes: &[Size], cx: &mut Context<Self>) -> Stateful<Div> {
        if self.widgets.is_empty() {
            return root;
        }
        let mut area = div()
            .id("cc-widgets")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(self.tk.gap))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.start_hold(None, cx);
                cx.stop_propagation();
            }));
        for row in lay::pack(sizes) {
            let mut line = div().flex().flex_none().flex_row().gap(px(self.tk.gap));
            for i in row {
                line = line.child(self.widget_view(i, &self.widgets[i], cx));
            }
            area = area.child(line);
        }
        root.child(area)
    }

    /// The sliders (brightness, volume) with the auto-brightness switch under them.
    fn sliders_slot(&self, ctx: &Ctx, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sl = self.sliders.clone()?;
        let tk = self.tk;
        if sliders_h(tk) <= 0.0 {
            return None;
        }
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let missing = matches!(self.states.get("autobright"), Some(None));
        let on = self.states.get("autobright").copied().flatten() == Some(true);
        let accent = self.accent;
        let knob = div().absolute().top(px(2.)).left(px(if on { 18. } else { 2. })).w(px(16.)).h(px(16.)).rounded(px(8.)).bg(Tint::new(0xFFFFFF, 1.0).hsla());
        let row = div()
            .id("cc-autobright")
            .h(px(AUTO_H))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(4.))
            .text_size(px(tk.text_body))
            .text_color(Tint::new(ctx.text, 1.0).hsla())
            .when(missing, |d| d.opacity(0.5))
            .when(!missing, |d| d.cursor_pointer())
            .child(if missing { crate::t!("Işık sensörü yok") } else { crate::t!("Otomatik parlaklık") })
            .child(
                div()
                    .relative()
                    .w(px(36.))
                    .h(px(20.))
                    .rounded(px(10.))
                    .bg(if on { Tint::new(accent, 1.0).hsla() } else { Tint::new(module.0, f32::from(module.1) / 255.0).hsla() })
                    .child(knob),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(t) = cc_tiles::get("autobright") {
                    this.press(*t, cx);
                }
            }));
        Some(div().h(px(sliders_h(tk))).flex_none().flex().flex_col().gap(px(tk.gap)).child(sl).when(tk.slider == SliderShape::TallPill, |d| d.child(row)).into_any_element())
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(id) = self.want.take() {
            self.build_detail(id, window, cx);
        }
        let tk = self.tk;
        let (text, muted) = self.colours();
        let panel = if self.dark { tk.panel_dark } else { tk.panel_light };
        let sizes: Vec<Size> = self.widgets.iter().map(|(_, w)| w.size()).collect();
        let ctx = Ctx { dark: self.dark, text, muted, accent: self.accent, width: lay::INNER_W, height: sliders_h(tk), tokens: tk };

        let mut root = div()
            .id("cc-root")
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.start_hold(None, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.stop_hold(cx);
                if this.editing {
                    this.release(cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                if this.editing {
                    this.release(cx);
                }
            }))
            .when(self.editing, |d| {
                d.on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    this.motion(f32::from(ev.position.x), f32::from(ev.position.y), ev.pressed_button == Some(MouseButton::Left), cx);
                }))
            })
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .p(px(tk.pad))
            .flex()
            .flex_col()
            .gap(px(tk.gap))
            .rounded(px(tk.radius_panel))
            .overflow_hidden()
            .bg(Tint::new(panel.0, f32::from(panel.1) / 255.0).hsla())
            .when(tk.border > 0.0, |d| d.border_1().border_color(Tint::new(text, f32::from(tk.border_alpha) / 255.0).hsla()))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key.as_str() != "escape" {
                    return;
                }
                cx.stop_propagation();
                if this.confirm.take().is_some() {
                    cx.notify();
                } else if this.detail.is_some() {
                    this.close_detail(window, cx);
                } else if this.adding {
                    this.adding = false;
                    this.apply_size(cx);
                    cx.notify();
                } else if this.editing {
                    this.leave_edit(cx);
                } else {
                    cx.defer(close);
                }
            }));

        if let Some(d) = &self.detail {
            let back = div()
                .id("cc-back")
                .w(px(32.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(tk.text_big))
                .text_color(Tint::new(text, 1.0).hsla())
                .child("\u{2039}")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_detail(window, cx)));
            root = root.child(back);
            let inner = match d {
                Detail::Wifi(e) => e.clone().into_any_element(),
                Detail::Bt(e) => e.clone().into_any_element(),
                Detail::Mixer(e) => e.clone().into_any_element(),
            };
            root = if self.slide && !self.exiting {
                // the sub-panel slides in from the side while it fades in
                root.child(
                    div()
                        .id("cc-detail")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(inner)
                        .with_animation(("cc-det", self.detail_n), Animation::new(Duration::from_millis(motion::IN_MS)), |el, t| {
                            let (o, y) = motion::enter_frame(t);
                            el.opacity(o).left(px(-y * motion::DETAIL_PX / motion::SLIDE_PX))
                        }),
                )
            } else {
                root.child(inner)
            };
        } else if self.adding {
            root = root.child(self.sheet(cx));
            root = root.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(tk.gap))
                    .h(px(lay::FOOTER_H))
                    .child(self.button("cc-cancel", crate::t!("İptal").to_string(), false, cx, |this, cx| {
                        this.adding = false;
                        this.apply_size(cx);
                        cx.notify();
                    }))
                    .child(self.button("cc-done", crate::t!("Bitti").to_string(), true, cx, |this, cx| this.leave_edit(cx))),
            );
        } else if self.editing {
            let list: Vec<Tile> = self.tiles.iter().filter_map(|t| cc_tiles::get(t)).copied().collect();
            // header: Reset and + Widget on the left, Done on the right
            root = root.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .h(px(lay::FOOTER_H))
                    .child(self.button("cc-reset", crate::t!("Sıfırla").to_string(), false, cx, |this, cx| this.reset(cx)))
                    .child(self.button("cc-add", format!("+ {}", crate::t!("Widget ekle")), false, cx, |this, cx| this.open_sheet(cx)))
                    .child(div().flex_1())
                    .child(self.button("cc-done", crate::t!("Bitti").to_string(), true, cx, |this, cx| this.leave_edit(cx))),
            );
            // active tiles, in order; the empty room after the last one is "the end"
            let mut active = div()
                .id("cc-active")
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(tk.gap))
                .min_h(px(lay::tile(tk.gap)))
                .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.zone(Over::End, cx)));
            for (r, chunk) in list.chunks(lay::TILE_COLS).enumerate() {
                let mut line = div().flex().flex_none().flex_row().gap(px(tk.gap));
                for (c, t) in chunk.iter().enumerate() {
                    line = line.child(self.tile_cell(r * lay::TILE_COLS + c, *t, Zone::Active(r * lay::TILE_COLS + c), cx));
                }
                active = active.child(line);
            }
            root = root.child(active);
            // divider with its label, then the tiles that are not shown
            let line = |d: Div| d.flex_1().h(px(1.)).bg(Tint::new(text, 0.15).hsla());
            root = root.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .h(px(ed::DIV_H))
                    .child(line(div()))
                    .child(div().text_size(px(tk.text_small)).text_color(Tint::new(muted, 1.0).hsla()).child(crate::t!("Karo eklemek için basılı tutup sürükle")))
                    .child(line(div())),
            );
            let mut avail = div()
                .id("cc-avail")
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(tk.gap))
                .h(px(ed::AVAIL_H))
                .overflow_y_scroll()
                .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.zone(Over::Avail, cx)));
            let rest: Vec<Tile> = lay::remaining(cc_tiles::ALL.iter().map(|t| t.id), &self.tiles).into_iter().filter_map(|id| cc_tiles::get(id)).copied().collect();
            for (r, chunk) in rest.chunks(lay::TILE_COLS).enumerate() {
                let mut line = div().flex().flex_none().flex_row().gap(px(tk.gap));
                for (c, t) in chunk.iter().enumerate() {
                    line = line.child(self.tile_cell(r * lay::TILE_COLS + c, *t, Zone::Avail, cx));
                }
                avail = avail.child(line);
            }
            root = root.child(avail);
            root = self.widgets_area(root, &sizes, cx);
            root = root.child(self.power_row(cx));
        } else {
            root = root.child(self.top_row(cx));
            let list: Vec<Tile> = self.tiles.iter().filter_map(|t| cc_tiles::get(t)).copied().collect();
            if list.len() > 4 {
                // the tiles after the fourth: rows of their own (they were saved but never shown before)
                let mut grid = div().flex().flex_none().flex_col().gap(px(tk.gap));
                for (r, chunk) in list[4..].chunks(lay::TILE_COLS).enumerate() {
                    let mut line = div().flex().flex_none().flex_row().gap(px(tk.gap));
                    for (c, t) in chunk.iter().enumerate() {
                        line = line.child(self.tile_cell(4 + r * lay::TILE_COLS + c, *t, Zone::Rest, cx));
                    }
                    grid = grid.child(line);
                }
                root = root.child(grid);
            }
            root = root.child(self.pencil(cx));
            if let Some(s) = self.sliders_slot(&ctx, cx) {
                root = root.child(s);
            }
            root = self.widgets_area(root, &sizes, cx);
            root = root.child(self.power_row(cx));
        }
        if let Some(c) = self.carried_el() {
            root = root.child(c);
        }
        let root = root.relative();
        if self.exiting {
            // the slide out: quicker than the way in, then the window is put away (`close`)
            root.with_animation(("cc-out", self.exit_n), Animation::new(Duration::from_millis(motion::OUT_MS)), |el, t| {
                let (o, y) = motion::exit_frame(t);
                el.opacity(o).top(px(y))
            })
            .into_any_element()
        } else if self.slide {
            // sliding panels: down from the bar with the mockup's spring
            root.with_animation(("cc-in", self.session as usize), Animation::new(Duration::from_millis(motion::IN_MS)), |el, t| {
                let (o, y) = motion::enter_frame(t);
                el.opacity(o).top(px(y))
            })
            .into_any_element()
        } else if crate::settings::animations() {
            // entry: fade in and slide down from the top edge (a window has no scale; the slide carries the spring feel)
            root.with_animation(("cc-in", self.session as usize), Animation::new(Duration::from_millis(v6::OPEN_MS)).with_easing(ease_out_quint()), |el, t| {
                el.opacity(0.0 + t).top(px(-v6::OPEN_SLIDE * (1.0 - t)))
            })
            .into_any_element()
        } else {
            root.into_any_element()
        }
    }
}
