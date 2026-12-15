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

#[allow(dead_code)]
mod cc_layout;
mod cc_panel;
mod cc_panels;
#[allow(dead_code)]
mod cc_tiles;
#[allow(dead_code)]
mod cc_theme;
#[allow(dead_code)]
mod cc_widgets;
mod config;
mod extra;
mod jalali;
mod prefs;
mod template;
mod sys;
mod view;

pub(crate) use prefs::{font_choices, height_choices, slot_choices, template_choices};
/// The Control Center looks for the picker (Settings).
pub(crate) fn cc_theme_choices() -> Vec<(u8, String)> {
    cc_theme::choices()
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

/// The band to ask for on the primary monitor: its rectangle (device px) and the bar's height in device px.
fn target(height: f32) -> Option<((i32, i32, i32, i32), i32, f32)> {
    let m = rf_win::dock::primary_monitor()?;
    let scale = m.scale();
    let h = ((height * scale).round() as i32).max(1);
    Some(((m.rect.left, m.rect.top, m.rect.right, m.rect.bottom), h, scale))
}

/// Styles the window, reserves the band and puts the window on it. False: no monitor.
fn place_bar(hwnd: isize, styled: &Cell<bool>, height: f32) -> bool {
    use rf_win::dock::layout::Rect;
    let Some((mon, h, _)) = target(height) else { return false };
    if !styled.get() {
        if let Err(e) = rf_win::dock::island::make_island(hwnd) {
            log::warn!("topbar: cannot style the window: {e:#}");
        }
        styled.set(true);
    }
    let band = rf_win::topbar::reserve_top(hwnd, mon, h);
    rf_win::dock::island::place(hwnd, Rect::new(band.0, band.1, band.2, band.3));
    true
}

/// The top bar process's start (called once, after the application is running).
pub fn run(messages: Option<UnboundedReceiver<String>>, cx: &mut App) {
    let settings = Settings::load_readonly().unwrap_or_default();
    let file = config::load();
    let prefs = prefs::build(&settings, &file);
    let Some((mon, h, scale)) = target(prefs.band()) else {
        log::error!("topbar: this session has no monitor");
        cx.quit();
        return;
    };
    let (time, date) = prefs.clock.lines();
    let (x, y, w, hh) = (mon.0 as f32 / scale, mon.1 as f32 / scale, (mon.2 - mon.0) as f32 / scale, h as f32 / scale);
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
            cx.quit();
            return;
        }
    };
    let Ok(hwnd) = handle.update(cx, |_, window, _| crate::look::window::hwnd_of(window)) else {
        cx.quit();
        return;
    };

    let reload = Rc::new(Cell::new(false));
    let stop = Rc::new(Cell::new(false));

    // messages from the main rustyfiles
    if let Some(mut messages) = messages {
        let (reload, stop) = (reload.clone(), stop.clone());
        cx.spawn(async move |_| {
            while let Some(line) = messages.next().await {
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

    // the one timer: the window is made ready, then once a second the readings
    cx.spawn(async move |cx| {
        let styled = Cell::new(false);
        // (window messages follow a move: not from inside the update that opened the window)
        cx.background_executor().timer(Duration::from_millis(150)).await;
        place_bar(hwnd, &styled, prefs.band());
        let mut sampler = rf_win::topbar::Sampler::new();
        let mut stamp = config::stamp();
        let mut settings = settings;
        let mut cfg = prefs;
        let mut last_target = target(cfg.band()).map(|t| (t.0, t.1));
        let mut n: u32 = 0;
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if stop.get() {
                rf_win::topbar::release(hwnd);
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
            }
            // another monitor arrangement, scale or height, or a window that took the band (the shell tells a bar with
            // ABN_POSCHANGED, which this window has no callback for): ask for the band again
            if n % 5 == 0 || settings_changed {
                let now = target(cfg.band()).map(|t| (t.0, t.1));
                if now != last_target || n % 5 == 0 {
                    last_target = now;
                    place_bar(hwnd, &styled, cfg.band());
                }
            }
            let sample = sampler.sample();
            let layout = rf_win::topbar::layout_code();
            let battery = rf_win::topbar::battery();
            let desktops = rf_win::topbar::desktops();
            let (time, date) = cfg.clock.lines();
            // (asked only while shown: the readers sleep otherwise)
            let media = cfg.plan.has(prefs::Widget::Media).then(rf_win::topbar_media::now).flatten();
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
            let sys = rf_win::topbar_sys::snapshot();
            let cfg_now = cfg.clone();
            let alive = cx.update(|cx| {
                handle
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
                        if !same {
                            let (edit, menu) = (bar.edit.take(), bar.menu);
                            *bar = view::TopBar { cfg: cfg_now, sample, layout, battery, desktops, time, date, media, volume, sys, edit, menu };
                            cx.notify();
                        }
                    })
                    .is_ok()
            });
            if !alive {
                rf_win::topbar::release(hwnd);
                cx.update(|cx| cx.quit());
                break;
            }
        }
    })
    .detach();
}
