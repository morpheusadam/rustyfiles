//! The top bar: a thin bar across the top of the primary monitor with launcher buttons (left), the clock (middle) and the machine's
//! readings (right: CPU, memory, network speed, keyboard layout, battery).
//!
//! It is its own process, as the dock is (`rustyfiles.exe --topbar`, its own single-instance group). Settings -> Dock ("Top bar")
//! starts and stops it (`sync`); the main rustyfiles starts it at sign-in when the switch is on (`start_if_wanted`). It reserves its
//! band like a taskbar (`rf_win::topbar::reserve_top`), so maximised windows stay below it. Everything it shows comes from one
//! timer that fires once a second. What it shows and where (`prefs`) comes from the settings (Settings -> Dock -> Top bar), which it
//! reads again on `reload`; the launcher buttons may also come from `topbar.json` (see `config`), read again when it changes.
//!
//! The pipe takes one word per line: `ping`, `reload` (read the file again now), `stop`.

mod cc_edit;
#[allow(dead_code)]
mod app_links;
mod cc_layout;
mod cc_panel;
mod cc_panels;
#[allow(dead_code)]
mod cc_tiles;
#[allow(dead_code)]
mod cc_theme;
#[allow(dead_code)]
mod cc_widgets;
pub(crate) mod config;
mod extra;
pub(crate) use icons::TopbarAssets;
mod icons;
mod jalali;
mod motion;
mod power_panel;
mod premium;
pub(crate) mod notif;
mod notif_ui;
mod prefs;
mod template;
mod tokens;
mod sys;
mod view;

pub(crate) use prefs::{Widget, font_choices, height_choices, plan, slot_choices, template_choices};
pub(crate) use template::Template;
/// The Control Center looks for the picker (Settings).
pub(crate) fn cc_theme_choices() -> Vec<(u8, String)> {
    cc_theme::choices()
}
/// The control centre's tiles for the Top bar page's editor: id, Turkish title, glyph.
pub(crate) fn cc_tile_list() -> Vec<(&'static str, &'static str, &'static str)> {
    cc_tiles::ALL.iter().map(|t| (t.id, t.title, t.glyph)).collect()
}
/// The control centre's widgets for that editor: id, Turkish title.
pub(crate) fn cc_widget_list() -> Vec<(&'static str, &'static str)> {
    cc_widgets::REGISTRY.iter().map(|w| (w.0, w.1)).collect()
}
pub(crate) fn cc_split(saved: &[String]) -> (Vec<String>, Vec<String>) {
    cc_layout::split(saved)
}
pub(crate) fn cc_join(tiles: &[String], widgets: &[String]) -> Vec<String> {
    cc_layout::join(tiles, widgets)
}
/// Notification banners: where they appear (Settings).
pub(crate) fn notif_position_choices() -> Vec<(u8, String)> {
    notif::position_choices()
}
/// Notification banners: the sound (Settings).
pub(crate) fn notif_sound_choices() -> Vec<(u8, String)> {
    notif::sound_choices()
}

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::*;

use crate::settings::Settings;

pub const ARG: &str = "--topbar";

/// The single-instance group of the top bar.
const APP: &str = "rustyfiles-topbar";

/// Whether this process is the top bar (set from `--topbar`).
pub fn is_process() -> bool {
    std::env::args().nth(1).as_deref() == Some(ARG)
}

/// The top bar is a single instance: a second `--topbar` greets the first and ends.
pub fn acquire() -> Option<(rf_win::single_instance::InstanceGuard, UnboundedReceiver<String>)> {
    match rf_win::single_instance::acquire_app(APP, "hello") {
        rf_win::single_instance::Role::Forwarded => None,
        rf_win::single_instance::Role::Primary(guard) => {
            let (tx, rx) = futures::channel::mpsc::unbounded::<String>();
            rf_win::single_instance::serve_app(APP, move |m| {
                let _ = tx.unbounded_send(m);
            });
            Some((guard, rx))
        }
    }
}

static BUSY: Mutex<Option<Instant>> = Mutex::new(None);

/// Brings the process in line with the switch: starts it, tells it to read its file again, or stops it. Runs off the UI thread.
pub fn sync(s: &Settings) {
    if crate::background::side_process() || std::env::var_os("RUSTYFILES_NO_DOCK").is_some() {
        return;
    }
    let mut started = BUSY.lock().unwrap_or_else(|p| p.into_inner());
    let running = rf_win::single_instance::send_to(APP, "ping");
    match (s.topbar, running) {
        (true, false) => {
            // (a process started a moment ago has no pipe yet)
            if started.is_some_and(|t| t.elapsed() < Duration::from_secs(8)) {
                return;
            }
            match start_process() {
                Ok(()) => {
                    log::info!("topbar: started");
                    *started = Some(Instant::now());
                }
                Err(e) => log::warn!("topbar: cannot start: {e}"),
            }
        }
        (true, true) => {
            rf_win::single_instance::send_to(APP, "reload");
        }
        (false, true) => {
            rf_win::single_instance::send_to(APP, "stop");
        }
        (false, false) => {}
    }
}

/// At the start of the main rustyfiles: bring the bar up when the switch is on.
pub fn start_if_wanted(s: &Settings) {
    if !s.topbar || crate::background::side_process() {
        return;
    }
    let s = s.clone();
    std::thread::spawn(move || sync(&s));
}

fn start_process() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    std::process::Command::new(std::env::current_exe()?)
        .arg(ARG)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
}

/// A monitor a bar sits on: its device name, rectangle (device px) and scale.
#[derive(Clone, Debug, PartialEq)]
struct Mon {
    name: String,
    rect: (i32, i32, i32, i32),
    scale: f32,
}

impl Mon {
    /// The bar's height on this monitor in device px.
    fn band_px(&self, height: f32) -> i32 {
        ((height * self.scale).round() as i32).max(1)
    }
}

/// The monitors that get a bar: the primary one, or all of them (primary first) when the switch is on.
fn monitors(all: bool) -> Vec<Mon> {
    let mut v: Vec<Mon> = rf_win::dock::monitors::displays()
        .into_iter()
        .map(|d| Mon { name: d.name, rect: (d.info.rect.left, d.info.rect.top, d.info.rect.right, d.info.rect.bottom), scale: d.info.scale() })
        .collect();
    if v.is_empty()
        && let Some(m) = rf_win::dock::primary_monitor()
    {
        v.push(Mon { name: String::new(), rect: (m.rect.left, m.rect.top, m.rect.right, m.rect.bottom), scale: m.scale() });
    }
    if !all {
        v.truncate(1);
    }
    v
}

/// Styles the window, reserves the band and puts the window on it.
fn place_bar(hwnd: isize, styled: &Cell<bool>, mon: &Mon, height: f32) {
    use rf_win::dock::layout::Rect;
    if !styled.get() {
        if let Err(e) = rf_win::dock::island::make_island(hwnd) {
            log::warn!("topbar: cannot style the window: {e:#}");
        }
        styled.set(true);
    }
    let band = rf_win::topbar::reserve_top(hwnd, mon.rect, mon.band_px(height));
    rf_win::dock::island::place(hwnd, Rect::new(band.0, band.1, band.2, band.3));
}

/// One bar's window on one monitor (all bars live in this one process).
struct Bar {
    name: String,
    handle: WindowHandle<view::TopBar>,
    hwnd: isize,
    styled: Cell<bool>,
    /// Hidden now because a full-screen app is in front on its monitor.
    hidden: Cell<bool>,
}

/// Opens the window of a bar on `mon` (not yet placed on its band: `place_bar` does that a moment later).
fn open_bar(cx: &mut App, mon: &Mon, prefs: &prefs::Prefs) -> Option<Bar> {
    let h = mon.band_px(prefs.band());
    let (time, date) = prefs.clock.lines();
    let (x, y, w, hh) = (mon.rect.0 as f32 / mon.scale, mon.rect.1 as f32 / mon.scale, (mon.rect.2 - mon.rect.0) as f32 / mon.scale, h as f32 / mon.scale);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(w), px(hh))))),
        window_min_size: Some(size(px(1.0), px(1.0))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        inactive_frame_interval: None,
        ..Default::default()
    };
    let first = view::TopBar { cfg: prefs.clone(), time, date, ..Default::default() };
    let handle = match cx.open_window(opts, move |_, cx| cx.new(|_| first)) {
        Ok(h) => h,
        Err(e) => {
            log::error!("topbar: cannot open the window: {e:#}");
            return None;
        }
    };
    let hwnd = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok()?;
    Some(Bar { name: mon.name.clone(), handle, hwnd, styled: Cell::new(false), hidden: Cell::new(false) })
}

/// The top bar process's start (called once, after the application is running).
pub fn run(messages: Option<UnboundedReceiver<String>>, cx: &mut App) {
    // Vazirmatn draws the bar's Persian date (the mockup's `.fa`)
    if let Err(e) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/Vazirmatn-Regular.ttf").as_slice())]) {
        log::warn!("topbar: Vazirmatn not loaded: {e}");
    }
    let settings = Settings::load_readonly().unwrap_or_default();
    let file = config::load();
    let prefs = prefs::build(&settings, &file);
    let mut bars: Vec<Bar> = Vec::new();
    for mon in monitors(settings.topbar_all_monitors) {
        if let Some(b) = open_bar(cx, &mon, &prefs) {
            bars.push(b);
        }
    }
    if bars.is_empty() {
        log::error!("topbar: this session has no monitor");
        cx.quit();
        return;
    }

    notif_ui::sync(cx, &settings);
    let reload = Rc::new(Cell::new(false));
    let stop = Rc::new(Cell::new(false));

    // messages from the main rustyfiles
    if let Some(mut messages) = messages {
        let (reload, stop) = (reload.clone(), stop.clone());
        cx.spawn(async move |cx| {
            while let Some(line) = messages.next().await {
                if let Some((title, body, app)) = notif::parse(&line) {
                    let _ = cx.update(|cx| notif_ui::push_own(cx, &title, &body, &app));
                    continue;
                }
                match line.trim() {
                    "reload" => reload.set(true),
                    "stop" => {
                        stop.set(true);
                        break;
                    }
                    _ => {}
                }
            }
        })
        .detach();
    }

    // the one timer: the windows are made ready, then once a second the readings
    cx.spawn(async move |cx| {
        // (window messages follow a move: not from inside the update that opened the window)
        cx.background_executor().timer(Duration::from_millis(150)).await;
        let mut sampler = rf_win::topbar::Sampler::new();
        let mut stamp = config::stamp();
        let mut settings = settings;
        let mut cfg = prefs;
        let mut want = monitors(settings.topbar_all_monitors);
        for b in &bars {
            if let Some(m) = want.iter().find(|m| m.name == b.name) {
                place_bar(b.hwnd, &b.styled, m, cfg.band());
            }
        }
        let mut last_target: Vec<(Mon, i32)> = want.iter().map(|m| (m.clone(), m.band_px(cfg.band()))).collect();
        let mut n: u32 = 0;
        let demo = std::env::var_os("RUFY_DEMO").is_some();
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if stop.get() {
                for b in &bars {
                    premium::release(b.hwnd);
                    rf_win::topbar_shadow::release(b.hwnd);
                    rf_win::topbar::release(b.hwnd);
                }
                cx.update(|cx| cx.quit());
                break;
            }
            n = n.wrapping_add(1);
            let settings_changed = reload.replace(false) | view::take_saved();
            if settings_changed || config::stamp() != stamp {
                stamp = config::stamp();
                let file_cfg = config::load();
                if settings_changed && let Some(s) = Settings::load_readonly() {
                    settings = s;
                }
                cfg = prefs::build(&settings, &file_cfg);
                if settings_changed {
                    cx.update(|cx| notif_ui::sync(cx, &settings));
                }
            }
            // another monitor arrangement, scale or height, a monitor that came or went, or a window that took the band (the shell
            // tells a bar with ABN_POSCHANGED, which these windows have no callback for): work out the bars again
            if n % 5 == 0 || settings_changed {
                want = monitors(settings.topbar_all_monitors);
                // bars whose monitor is gone (or that the switch no longer wants) are put away
                bars.retain(|b| {
                    let keep = want.iter().any(|m| m.name == b.name);
                    if !keep {
                        premium::release(b.hwnd);
                        rf_win::topbar_shadow::release(b.hwnd);
                        rf_win::topbar::release(b.hwnd);
                        let handle = b.handle;
                        cx.update(|cx| {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        });
                    }
                    keep
                });
                let mut opened = false;
                for m in &want {
                    if !bars.iter().any(|b| b.name == m.name)
                        && let Some(b) = cx.update(|cx| open_bar(cx, m, &cfg))
                    {
                        bars.push(b);
                        opened = true;
                    }
                }
                if opened {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                }
                let now: Vec<(Mon, i32)> = want.iter().map(|m| (m.clone(), m.band_px(cfg.band()))).collect();
                if now != last_target || n % 5 == 0 || opened {
                    last_target = now;
                    for b in bars.iter().filter(|b| !b.hidden.get()) {
                        if let Some(m) = want.iter().find(|m| m.name == b.name) {
                            place_bar(b.hwnd, &b.styled, m, cfg.band());
                        }
                    }
                }
            }
            // a full-screen app or game in front on a bar's monitor: that bar is put away (and the panel closed), and comes back after it
            for b in &bars {
                let Some(m) = want.iter().find(|m| m.name == b.name) else { continue };
                let area = rf_win::dock::layout::Rect::new(m.rect.0, m.rect.1, m.rect.2, m.rect.3);
                let fs = settings.topbar_hide_fullscreen && rf_win::dock::fullscreen::on_monitor(area);
                if fs != b.hidden.get() {
                    b.hidden.set(fs);
                    if fs {
                        rf_win::topbar::set_visible(b.hwnd, false);
                        cx.update(|cx| {
                            cc_panel::close(cx);
                            notif_ui::hide_all(cx);
                        });
                    } else {
                        place_bar(b.hwnd, &b.styled, m, cfg.band());
                        rf_win::topbar::set_visible(b.hwnd, true);
                    }
                }
            }
            // premium glass: attached or put away per bar, then the view is told whether glass really runs behind it
            let mut glass_live = false;
            for b in &bars {
                if let Some(m) = want.iter().find(|m| m.name == b.name) {
                    rf_win::topbar_shadow::sync(b.hwnd, settings.topbar_shadow && !b.hidden.get());
                    glass_live |= premium::sync(b.hwnd, m.rect.2 - m.rect.0, m.scale, &cfg, !b.hidden.get());
                }
            }
            view::set_premium(cfg.premium, glass_live);
            // every 30 s while the Control Center is shut, the working set goes back to the system (the toolkit and the panel's
            // pages that were touched at the last opening stay resident otherwise)
            if n % 30 == 0 && !cx.update(|cx| cc_panel::is_open(cx)) {
                rf_win::memory::trim_working_set();
            }
            // every bar put away behind a full-screen app: nothing is read, only the full-screen check above keeps running
            if bars.iter().all(|b| b.hidden.get()) {
                continue;
            }
            let mut sample = sampler.sample();
            let mut layout = rf_win::topbar::layout_code();
            let mut battery = rf_win::topbar::battery();
            let mut desktops = rf_win::topbar::desktops().or(Some((1, 0)));
            let (mut time, mut date) = cfg.clock.lines();
            // (asked only while shown: the readers sleep otherwise)
            let mut media = cfg.plan.has(prefs::Widget::Media).then(rf_win::topbar_media::now).flatten();
            let volume = cfg.plan.has(prefs::Widget::Volume).then(rf_win::topbar_audio::now).flatten();
            // the system widgets read on their own threads, and only for the widgets that are on the bar
            let wanted = [&cfg.plan.left, &cfg.plan.middle, &cfg.plan.right].into_iter().flatten().fold(0u32, |m, w| {
                m | match w {
                    prefs::Widget::Wifi => rf_win::topbar_sys::WIFI,
                    prefs::Widget::Bluetooth => rf_win::topbar_sys::BLUETOOTH,
                    prefs::Widget::FocusApp => rf_win::topbar_sys::APP,
                    _ => 0,
                }
            });
            rf_win::topbar_sys::want(wanted);
            let mut sys = rf_win::topbar_sys::snapshot();
            // RUFY_DEMO=1: the mockup's demo readings, so the bar can be compared with mockup.html pixel by pixel
            if demo {
                sample = rf_win::topbar::Sample { cpu: 23, ram: 58, ram_total: sample.ram_total, down: 1_200_000, up: 180_000 };
                battery = Some((80, true));
                desktops = Some((4, 1));
                time = "16:42".into();
                date = format!("Tue 15 Dec 2026 | {}", jalali::date_fa(chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap_or_default(), true));
                media = Some(rf_win::topbar_media::Now { title: "Lo-fi Beats".into(), artist: "Chillhop".into(), playing: false });
                layout = "FA".into();
                sys.app = "Visual Studio Code".into();
            }
            let cfg_now = cfg.clone();
            // every bar gets the same readings; a window that is gone is dropped from the list
            let alive: Vec<bool> = cx.update(|cx| {
                bars.iter()
                    .map(|b| {
                        b.handle
                            .update(cx, |bar, _, cx| {
                                let same = bar.sample == sample
                                    && bar.layout == layout
                                    && bar.battery == battery
                                    && bar.desktops == desktops
                                    && bar.time == time
                                    && bar.date == date
                                    && bar.media == media
                                    && bar.volume == volume
                                    && bar.sys == sys
                                    && bar.cfg == cfg_now;
                                if view::demo_edit() && bar.edit.is_none() && !bar.menu {
                                    bar.edit = Some(view::demo_edit_state());
                                    cx.notify();
                                }
                                if !same {
                                    let (edit, menu) = (bar.edit.take(), bar.menu);
                                    *bar = view::TopBar {
                                        cfg: cfg_now.clone(),
                                        sample,
                                        layout: layout.clone(),
                                        battery,
                                        desktops,
                                        time: time.clone(),
                                        date: date.clone(),
                                        media: media.clone(),
                                        volume: volume.clone(),
                                        sys: sys.clone(),
                                        edit,
                                        menu,
                                    };
                                    cx.notify();
                                }
                            })
                            .is_ok()
                    })
                    .collect()
            });
            let mut i = 0;
            bars.retain(|b| {
                let ok = alive[i];
                i += 1;
                if !ok {
                    rf_win::topbar::release(b.hwnd);
                }
                ok
            });
            if bars.is_empty() {
                cx.update(|cx| cx.quit());
                break;
            }
        }
    })
    .detach();
}
