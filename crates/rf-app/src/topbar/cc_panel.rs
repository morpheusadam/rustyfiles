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

use super::cc_layout::{self as lay, Plan};
use super::cc_panels::{BAR_H, BtPanel, SlidersSection, WifiPanel};
use super::cc_theme::{SliderShape, ToggleShape, Tokens, v6};
use super::cc_tiles::{self, Tile};
use super::cc_widgets::{self, CcWidget, Ctx, Size};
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
}
impl Global for Host {}

fn host_g(cx: &mut App) -> &mut Host {
    if !cx.has_global::<Host>() {
        cx.set_global(Host::default());
    }
    cx.global_mut::<Host>()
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

fn make_window(cx: &mut App) -> Option<(WindowHandle<Panel>, isize)> {
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(330.), px(400.))))),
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
    let (win, hwnd) = match host_g(cx).win {
        Some(w) => (w, host_g(cx).hwnd),
        None => {
            let Some((w, hwnd)) = make_window(cx) else { return };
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
            for ms in [40u64, 90, 160, 300] {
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
    let (win, hwnd) = {
        let h = host_g(cx);
        if !h.open {
            return;
        }
        h.open = false;
        h.closed_at = Some(Instant::now());
        (h.win, h.hwnd)
    };
    rf_win::dock::panel::hide(hwnd);
    if let Some(w) = win {
        let _ = w.update(cx, |p, window, cx| p.on_close(window, cx));
    }
}

/// The long-press detail view that replaces the tile grid.
enum Detail {
    Wifi(Entity<WifiPanel>),
    Bt(Entity<BtPanel>),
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

/// What is dragged in edit mode: a tile or a widget by id.
#[derive(Clone)]
struct Drag {
    id: String,
    widget: bool,
    accent: u32,
}

impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(40.)).rounded(px(12.)).bg(Tint::new(self.accent, 0.7).hsla())
    }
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
    /// Wobble phase of edit mode.
    phase: bool,
    hold: u64,
    hold_ms: u64,
    /// The hold already did its work, so the click that ends it must not press the tile.
    fired: bool,
    dirty: bool,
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
            tiles: Vec::new(),
            widgets: Vec::new(),
            states: HashMap::new(),
            installed: HashMap::new(),
            editing: false,
            adding: false,
            hint: false,
            confirm: None,
            phase: false,
            hold: 0,
            hold_ms: 600,
            fired: false,
            dirty: false,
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
        self.dirty = false;
        self.hint = !s.cc_hint_seen;
        if self.hint {
            // shown once: the next opening has no pill
            std::thread::spawn(|| {
                if let Some((mut s, table)) = Settings::load_followed() {
                    Settings::follow_file(table);
                    s.cc_hint_seen = true;
                    s.save();
                    super::view::mark_saved();
                }
            });
        }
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
        self.sliders = Some(sl);
        let now = self.now.clone();
        self.media = Some(media::subscribe(move |snap| {
            if let Ok(mut g) = now.lock() {
                *g = snap.session.clone();
            }
        }));
        self.open = true;
        self.session += 1;
        self.refresh(cx);
        self.tick(cx);
        self.size()
    }

    fn on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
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
        if self.dirty {
            self.save_layout();
        }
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
        let (tk, dark) = (self.tk, self.dark);
        self.detail = Some(if id == "wifi" {
            let e = cx.new(|cx| WifiPanel::new(tk, window, cx));
            e.update(cx, |w, cx| {
                w.set_dark(dark, cx);
                w.on_open(cx);
            });
            Detail::Wifi(e)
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
        let plan = Plan { pad: self.tk.pad, gap: self.tk.gap, tiles: self.tiles.len(), sliders: sliders_h(self.tk), editing: self.editing, hint: self.hint };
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

    fn save_layout(&mut self) {
        self.dirty = false;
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

    fn start_hold(&mut self, target: Option<&'static str>, cx: &mut Context<Self>) {
        self.hold += 1;
        self.fired = false;
        if self.editing || self.adding || self.detail.is_some() {
            return;
        }
        let n = self.hold;
        let detail = target.filter(|t| matches!(*t, "wifi" | "bluetooth"));
        let ms = if detail.is_some() { DETAIL_MS } else { self.hold_ms };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |p, cx| {
                if p.hold != n || !p.open {
                    return;
                }
                p.fired = true;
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

    fn enter_edit(&mut self, cx: &mut Context<Self>) {
        self.editing = true;
        self.phase = false;
        self.hint = false;
        self.apply_size(cx);
        let session = self.session;
        // the wobble: a frame every 110 ms, only while editing
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(110)).await;
                let go = this
                    .update(cx, |p, cx| {
                        if !p.editing || !p.open || p.session != session {
                            return false;
                        }
                        p.phase = !p.phase;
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
        cx.notify();
    }

    fn leave_edit(&mut self, cx: &mut Context<Self>) {
        self.editing = false;
        self.adding = false;
        if self.dirty {
            self.save_layout();
        }
        self.apply_size(cx);
        cx.notify();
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

    /// The Add sheet: what is not shown yet. Apps are looked for now (one registry read each), never before.
    fn open_sheet(&mut self, cx: &mut Context<Self>) {
        self.adding = true;
        self.apply_size(cx);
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
        cx.notify();
    }

    fn add_tile(&mut self, id: &str, cx: &mut Context<Self>) {
        lay::add(&mut self.tiles, id);
        self.dirty = true;
        self.adding = false;
        self.refresh(cx);
        self.apply_size(cx);
        cx.notify();
    }

    fn add_widget(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if let Some((_, _, _, make)) = cc_widgets::REGISTRY.iter().find(|(wid, ..)| *wid == id) {
            if !self.widgets.iter().any(|(i, _)| i == id) {
                let mut w = make();
                w.on_open();
                self.widgets.push((id.to_string(), w));
                self.dirty = true;
            }
        }
        self.adding = false;
        self.apply_size(cx);
        cx.notify();
    }

    fn remove_tile(&mut self, id: &str, cx: &mut Context<Self>) {
        lay::remove(&mut self.tiles, id);
        self.dirty = true;
        self.apply_size(cx);
        cx.notify();
    }

    fn remove_widget(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.widgets.iter().position(|(w, _)| w == id) {
            let (_, mut w) = self.widgets.remove(i);
            w.on_close();
            self.dirty = true;
            self.apply_size(cx);
            cx.notify();
        }
    }

    fn move_widget(&mut self, from: &str, onto: &str) {
        let (Some(a), Some(b)) = (self.widgets.iter().position(|(i, _)| i == from), self.widgets.iter().position(|(i, _)| i == onto)) else { return };
        if a != b {
            let item = self.widgets.remove(a);
            self.widgets.insert(b, item);
            self.dirty = true;
        }
    }

    fn colours(&self) -> (u32, u32) {
        if self.dark { (0xFFFFFF, 0xB4B4BC) } else { (0x1C1C1E, 0x5A5A62) }
    }

    fn tile_view(&self, i: usize, t: Tile, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, muted) = self.colours();
        let on = self.states.get(t.id).copied().flatten() == Some(true);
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
        let editing = self.editing;
        let wob = if self.phase ^ (i % 2 == 0) { -1.0 } else { 1.0 };
        let id: &'static str = t.id;
        let icon = div()
            .w(px(44.))
            .h(px(44.))
            .rounded(px(radius))
            .flex()
            .items_center()
            .justify_center()
            .bg(if on { Tint::new(accent, 1.0).hsla() } else { Tint::new(module.0, f32::from(module.1) / 255.0).hsla() })
            .text_size(px(18.))
            .text_color(if on { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() })
            .font_family(crate::icons::windows_theme_font_family())
            .when(tk.glow > 0.0 && on, |d| d.shadow_md())
            .child(t.glyph);
        let badge = div()
            .id(("cct-minus", i))
            .absolute()
            .top(px(-4.))
            .left(px(2.))
            .w(px(18.))
            .h(px(18.))
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .bg(Tint::new(0xE5484D, 1.0).hsla())
            .text_color(Tint::new(0xFFFFFF, 1.0).hsla())
            .text_size(px(14.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.remove_tile(id, cx);
            }))
            .child("\u{2212}");
        div()
            .id(("cct", i))
            .relative()
            .flex_none()
            .when(editing, |d| d.top(px(wob * 0.8)))
            .w(px(lay::tile(tk.gap)))
            .h(px(lay::tile(tk.gap)))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .when(!known || missing, |d| d.opacity(0.5))
            .cursor_pointer()
            .child(div().relative().child(icon).when(editing, |d| d.child(badge)))
            .child(div().w_full().text_center().truncate().text_size(px(tk.text_small)).text_color(Tint::new(muted, 1.0).hsla()).child(name))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| { this.start_hold(Some(id), cx); cx.stop_propagation(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.hold += 1))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if std::mem::take(&mut this.fired) || this.editing {
                    return;
                }
                this.press(t, cx);
            }))
            .when(editing, |d| {
                d.cursor_grab()
                    .on_drag(Drag { id: id.to_string(), widget: false, accent }, |d: &Drag, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<Drag>(move |s, _, _, _| s.bg(Tint::new(accent, 0.25).hsla()))
                    .on_drop(cx.listener(move |this, d: &Drag, _, cx| {
                        if !d.widget {
                            lay::reorder(&mut this.tiles, &d.id, id);
                            this.dirty = true;
                            cx.notify();
                        }
                    }))
            })
            .into_any_element()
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
        let wob = if self.phase ^ (i % 2 == 0) { -1.0 } else { 1.0 };
        let rm_id = id.clone();
        let drop_id = id.clone();
        let drag_id = id.clone();
        let badge = div()
            .id(("ccw-minus", i))
            .absolute()
            .top(px(4.))
            .left(px(4.))
            .w(px(18.))
            .h(px(18.))
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .bg(Tint::new(0xE5484D, 1.0).hsla())
            .text_color(Tint::new(0xFFFFFF, 1.0).hsla())
            .text_size(px(14.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.remove_widget(&rm_id, cx);
            }))
            .child("\u{2212}");
        div()
            .id(("ccw", i))
            .relative()
            .flex_none()
            .when(editing, |d| d.top(px(wob * 0.8)))
            .w(px(width))
            .h(px(height))
            .rounded(px(tk.radius_module))
            .bg(Tint::new(module.0, f32::from(module.1) / 255.0).hsla())
            .overflow_hidden()
            .child(w.1.render(&ctx))
            .when(editing, move |d| {
                d.child(badge)
                    .cursor_grab()
                    .on_drag(Drag { id: drag_id, widget: true, accent }, |d: &Drag, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<Drag>(move |s, _, _, _| s.bg(Tint::new(accent, 0.25).hsla()))
                    .on_drop(cx.listener(move |this, d: &Drag, _, cx| {
                        if d.widget {
                            this.move_widget(&d.id, &drop_id);
                            cx.notify();
                        }
                    }))
            })
            .into_any_element()
    }

    fn button(&self, id: &'static str, label: String, strong: bool, cx: &mut Context<Self>, f: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> AnyElement {
        let (text, _) = self.colours();
        let tk = self.tk;
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let accent = self.accent;
        div()
            .id(id)
            .h(px(lay::FOOTER_H - 4.0))
            .px(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(tk.radius_module * 0.6))
            .text_size(px(tk.text_body))
            .cursor_pointer()
            .bg(if strong { Tint::new(accent, 1.0).hsla() } else { Tint::new(module.0, f32::from(module.1) / 255.0).hsla() })
            .text_color(if strong { Tint::new(0xFFFFFF, 1.0).hsla() } else { Tint::new(text, 1.0).hsla() })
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

    /// The Add sheet: one row for each tile and widget not shown yet.
    fn sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let tk = self.tk;
        let (text, muted) = self.colours();
        let module = if self.dark { tk.module_dark } else { tk.module_light };
        let dark = self.dark;
        let mut col = div().id("cc-sheet").flex_1().min_h(px(0.)).overflow_y_scroll().flex().flex_col().gap(px(6.));
        let shown_t = &self.tiles;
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
        for id in lay::remaining(cc_tiles::ALL.iter().map(|t| t.id), shown_t) {
            let Some(t) = cc_tiles::get(id) else { continue };
            any = true;
            let missing = self.installed.get(t.id) == Some(&false);
            let name = if missing { format!("{} {}", crate::t!("Yükle"), crate::i18n::t(t.title)) } else { crate::i18n::t(t.title).to_string() };
            col = col.child(row(format!("add-t-{id}"), t.glyph, name, "+").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.add_tile(id, cx))));
        }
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
        let inner = if crate::settings::animations() {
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
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.hold += 1))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if std::mem::take(&mut this.fired) || this.editing {
                    return;
                }
                this.press(t, cx);
            }))
            .child(inner)
            .into_any_element()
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
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.hold += 1))
            .track_focus(&self.focus)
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
            root = match d {
                Detail::Wifi(e) => root.child(e.clone()),
                Detail::Bt(e) => root.child(e.clone()),
            };
        } else if self.adding {
            root = root.child(self.sheet(cx));
        } else {
            let mut grid = div().flex().flex_none().flex_col().gap(px(tk.gap));
            if !self.editing {
                root = root.child(self.top_row(cx));
            }
            for (r, chunk) in self.tiles.iter().filter_map(|t| cc_tiles::get(t)).copied().collect::<Vec<_>>().chunks(lay::TILE_COLS).enumerate() {
                let mut line = div().flex().flex_none().flex_row().gap(px(tk.gap));
                for (c, t) in chunk.iter().enumerate() {
                    line = line.child(self.tile_view(r * lay::TILE_COLS + c, *t, cx));
                }
                grid = grid.child(line);
            }
            if self.editing {
                root = root.child(grid);
            }
            if let Some(s) = self.sliders_slot(&ctx, cx) {
                root = root.child(s);
            }
            if !self.widgets.is_empty() {
                let mut area = div()
                    .id("cc-widgets")
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(tk.gap))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| { this.start_hold(None, cx); cx.stop_propagation(); }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.hold += 1));
                for row in lay::pack(&sizes) {
                    let mut line = div().flex().flex_none().flex_row().gap(px(tk.gap));
                    for i in row {
                        line = line.child(self.widget_view(i, &self.widgets[i], cx));
                    }
                    area = area.child(line);
                }
                root = root.child(area);
            }
            root = root.child(self.power_row(cx));
        }
        if self.editing && self.detail.is_none() {
            let footer = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(tk.gap))
                .h(px(lay::FOOTER_H))
                .when(!self.adding, |d| d.child(self.button("cc-add", format!("+ {}", crate::t!("Widget ekle")), false, cx, |this, cx| this.open_sheet(cx))))
                .when(self.adding, |d| {
                    d.child(self.button("cc-cancel", crate::t!("İptal").to_string(), false, cx, |this, cx| {
                        this.adding = false;
                        this.apply_size(cx);
                        cx.notify();
                    }))
                })
                .child(self.button("cc-done", crate::t!("Bitti").to_string(), true, cx, |this, cx| this.leave_edit(cx)));
            root = root.child(footer);
        } else if self.hint && !self.adding && self.detail.is_none() {
            root = root.child(
                div()
                    .h(px(lay::HINT_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(tk.text_small))
                    .text_color(Tint::new(muted, 1.0).hsla())
                    .child(crate::t!("Düzenlemek için 1 sn basılı tut")),
            );
        }
        let root = root.relative();
        if crate::settings::animations() {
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
