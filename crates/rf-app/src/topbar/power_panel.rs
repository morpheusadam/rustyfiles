//! The bar's power button: a small glass panel of five round buttons (lock, sign out, sleep, restart, shut down) under the bar's
//! right corner. Made when the button is pressed and destroyed when it closes, so while it is not shown nothing of it exists: no
//! window, no timer. It slides in with a spring (about 300 ms) and goes at once; Esc or a click outside closes it.
//!
//! Restart and shut down ask for a second press of the same button within three seconds (the button turns red and says so); the
//! other three act at once. The actions are `rf_win::dock::power::perform`, the same the Control Center's power row calls.

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::Icon;
use gpui_kit::*;
use rf_win::dock::layout::Rect;
use rf_win::dock::power::{Action, perform};

use super::motion;
use super::template;
use crate::dock::look::{self, Tint};
use crate::t;

const COL_W: f32 = 62.;
const CIRCLE: f32 = 48.;
const PAD: f32 = 14.;
const GAP: f32 = 2.;
const W: f32 = PAD * 2. + COL_W * 5. + GAP * 4.;
const H: f32 = PAD * 2. + CIRCLE + 6. + 14.;
/// The distance from the screen's edge and from the bar, like the Control Center's.
const MARGIN: f32 = 8.;
/// How long the first press of restart / shut down waits for its second.
const CONFIRM: Duration = Duration::from_secs(3);
/// A press on the button right after the panel went away (a click outside is that very press) must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(350);
/// The slide in.
const IN_MS: u64 = 300;
/// A panel that has just been shown ignores losing the foreground for this long (Windows hands it over a moment late).
const FRONT_GRACE: Duration = Duration::from_millis(400);

#[derive(Default)]
struct Host {
    win: Option<WindowHandle<PowerPanel>>,
    closed_at: Option<Instant>,
    session: usize,
}

impl Global for Host {}

fn host(cx: &mut App) -> &mut Host {
    if !cx.has_global::<Host>() {
        cx.set_global(Host::default());
    }
    cx.global_mut::<Host>()
}

/// The power button of the bar. `monitor` is the monitor (an `HMONITOR`) of the bar that was clicked.
pub fn toggle(cx: &mut App, monitor: Option<isize>) {
    let (is_open, recent) = {
        let h = host(cx);
        (h.win.is_some(), h.closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD))
    };
    if is_open {
        close(cx);
    } else if !recent {
        open(cx, monitor);
    }
}

/// Where the panel goes: the right corner under the bar of `monitor`, in pixels.
fn rect_on(mon: &rf_win::dock::system::MonitorInfo) -> Rect {
    let scale = mon.scale();
    let right = mon.work.right - (MARGIN * scale).round() as i32;
    let top = mon.work.top + (MARGIN * scale).round() as i32;
    Rect::new(right - (W * scale).round() as i32, top, right, top + (H * scale).round() as i32)
}

fn open(cx: &mut App, monitor: Option<isize>) {
    let clicked = monitor.and_then(|m| rf_win::dock::monitors::displays().into_iter().map(|d| d.info).find(|i| i.handle == m));
    let Some(mon) = clicked.or_else(rf_win::dock::primary_monitor) else { return };
    // the place is worked out before the window exists, and the window is only ever shown there
    let rect = rect_on(&mon);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(W), px(H))))),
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
    };
    let session = {
        let h = host(cx);
        h.session += 1;
        h.session
    };
    let win = match cx.open_window(opts, |window, cx| cx.new(|cx| PowerPanel::new(session, window, cx))) {
        Ok(w) => w,
        Err(e) => {
            log::error!("power panel: cannot make the window: {e:#}");
            return;
        }
    };
    let Some(hwnd) = win.update(cx, |_, window, _| crate::look::window::hwnd_of(window)).ok().filter(|h| *h != 0) else {
        let _ = win.update(cx, |_, window, _| window.remove_window());
        return;
    };
    host(cx).win = Some(win);
    let dark = rf_win::accent::system_is_dark();
    let slide = motion::slide_on();
    let _ = win.update(cx, |p, _, _| {
        p.dark = dark;
        p.slide = slide;
    });
    cx.spawn(async move |cx| {
        rf_win::window::set_dark_mode(hwnd, dark);
        rf_win::dock::panel::show_at(hwnd, rect);
        rf_win::window::bring_to_front_quietly(hwnd);
        let _ = cx.update(|cx| {
            let _ = win.update(cx, |p, window, cx| {
                p.opened = Instant::now();
                window.activate_window();
                window.focus(&p.focus, cx);
            });
        });
        // the toolkit settles a new window at its creation rectangle (top left) a moment after it is shown: placed again until it stays
        for ms in [40u64, 90, 160, 300] {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            if !cx.update(|cx| host(cx).session == session && host(cx).win.is_some()) {
                break;
            }
            rf_win::dock::panel::show_at(hwnd, rect);
        }
    })
    .detach();
}

/// Puts the panel away and destroys its window. With sliding panels the window first slides up and fades (a quick exit), then goes.
pub fn close(cx: &mut App) {
    let win = {
        let h = host(cx);
        h.closed_at = Some(Instant::now());
        h.win.take()
    };
    let Some(win) = win else { return };
    // the host no longer holds it, so a press of the button during the exit is the ignored re-press (REOPEN_GUARD), never a second toggle
    let sliding = win.update(cx, |p, _, cx| p.begin_exit(cx)).unwrap_or(false);
    if sliding {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(motion::OUT_MS + 30)).await;
            cx.update(|cx| remove(cx, win));
        })
        .detach();
    } else {
        // gone at once; the window itself is removed once the current event is over
        let _ = win.update(cx, |_, window, _| rf_win::dock::panel::hide(crate::look::window::hwnd_of(window)));
        cx.defer(move |cx| remove(cx, win));
    }
}

fn remove(cx: &mut App, win: WindowHandle<PowerPanel>) {
    let _ = win.update(cx, |_, window, _| {
        rf_win::dock::panel::hide(crate::look::window::hwnd_of(window));
        window.remove_window();
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pw {
    Lock,
    SignOut,
    Sleep,
    Restart,
    Shutdown,
}

impl Pw {
    const ALL: [Pw; 5] = [Pw::Lock, Pw::SignOut, Pw::Sleep, Pw::Restart, Pw::Shutdown];

    fn action(self) -> Action {
        match self {
            Pw::Lock => Action::Lock,
            Pw::SignOut => Action::SignOut,
            Pw::Sleep => Action::Sleep,
            Pw::Restart => Action::Restart,
            Pw::Shutdown => Action::Shutdown,
        }
    }

    fn needs_confirm(self) -> bool {
        matches!(self, Pw::Restart | Pw::Shutdown)
    }

    fn glyph(self) -> &'static str {
        match self {
            Pw::Lock => "\u{E72E}",
            Pw::SignOut => "",
            Pw::Sleep => "\u{E708}",
            Pw::Restart => "\u{E777}",
            Pw::Shutdown => "\u{E7E8}",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Pw::Lock => t!("Kilitle"),
            Pw::SignOut => t!("Oturumu kapat"),
            Pw::Sleep => t!("Uyku"),
            Pw::Restart => t!("Yeniden başlat"),
            Pw::Shutdown => t!("Bilgisayarı kapat"),
        }
    }
}

/// A spring: overshoots a little and settles.
fn spring(t: f32) -> f32 {
    let (c1, c3) = (1.70158f32, 2.70158f32);
    let x = t - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

struct PowerPanel {
    focus: FocusHandle,
    session: usize,
    dark: bool,
    opened: Instant,
    /// Sliding panels (read when it opens), and whether the slide out is running.
    slide: bool,
    exiting: bool,
    /// The button that was pressed once and waits for its second press, and which wait that is (a late timer must not clear a newer one).
    armed: Option<Pw>,
    arm: usize,
    _watch: Subscription,
}

impl PowerPanel {
    fn new(session: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // a click outside takes the foreground from the panel: it goes (not at once after it was shown, Windows is still handing it over)
        let watch = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.opened.elapsed() > FRONT_GRACE {
                cx.defer(close);
            }
        });
        PowerPanel { focus: cx.focus_handle(), session, dark: true, opened: Instant::now(), slide: false, exiting: false, armed: None, arm: 0, _watch: watch }
    }

    /// Starts the slide out; false when the panel does not slide.
    fn begin_exit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.slide || self.exiting {
            return false;
        }
        self.exiting = true;
        cx.notify();
        true
    }

    fn press(&mut self, p: Pw, cx: &mut Context<Self>) {
        if p.needs_confirm() && self.armed != Some(p) {
            self.armed = Some(p);
            self.arm += 1;
            let mine = self.arm;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CONFIRM).await;
                let _ = this.update(cx, |t, cx| {
                    if t.arm == mine && t.armed.is_some() {
                        t.armed = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            cx.notify();
            return;
        }
        cx.defer(close);
        let action = p.action();
        std::thread::spawn(move || {
            let _ = perform(action);
        });
    }

    fn button(&self, p: Pw, cx: &mut Context<Self>) -> AnyElement {
        let dark = self.dark;
        let text = look::text(dark);
        let dim = look::text_secondary(dark);
        let armed = self.armed == Some(p);
        let red = Tint::new(0xFF453A, if armed { 0.9 } else { 0.45 });
        let tint = if armed || p == Pw::Shutdown { red } else { Tint::new(if dark { 0xFFFFFF } else { 0x000000 }, if dark { 0.10 } else { 0.07 }) };
        let id = match p {
            Pw::Lock => "pw-lock",
            Pw::SignOut => "pw-out",
            Pw::Sleep => "pw-sleep",
            Pw::Restart => "pw-restart",
            Pw::Shutdown => "pw-off",
        };
        let glyph = p.glyph();
        div()
            .w(px(COL_W))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .id(id)
                    .size(px(CIRCLE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(CIRCLE / 2.))
                    .bg(tint.hsla())
                    .text_color(if armed { Tint::new(0xFFFFFF, 1.0).hsla() } else if p == Pw::Shutdown { Tint::new(template::POWER, 1.0).hsla() } else { text.hsla() })
                    .text_size(px(18.))
                    .font_family(crate::icons::windows_theme_font_family())
                    .cursor_pointer()
                    .hover(move |s| s.bg(look::hover_fill(dark).hsla()))
                    .active(move |s| s.bg(look::pressed_fill(dark).hsla()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.press(p, cx)))
                    .child(if glyph.is_empty() { Icon::new(L::LogOut).size(px(18.)).into_any_element() } else { glyph.into_any_element() }),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(10.5))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(if armed { Tint::new(0xFF6B6B, 1.0).hsla() } else { dim.hsla() })
                    .child(if armed { t!("Emin misiniz?") } else { p.label() }),
            )
            .into_any_element()
    }
}

impl Render for PowerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.dark;
        let (fill, line) = if dark { (Tint::new(0x1C1E2A, 0.86), Tint::new(0xFFFFFF, 0.14)) } else { (Tint::new(0xF6F6F8, 0.92), Tint::new(0x000000, 0.10)) };
        let buttons: Vec<AnyElement> = Pw::ALL.iter().map(|p| self.button(*p, cx)).collect();
        let card = div()
            .w_full()
            .h_full()
            .p(px(PAD))
            .flex()
            .items_start()
            .gap(px(GAP))
            .rounded(px(20.))
            .bg(fill.hsla())
            .border_1()
            .border_color(line.hsla())
            .children(buttons);
        let card = if self.exiting {
            card.relative()
                .with_animation(("power-out", self.session), Animation::new(Duration::from_millis(motion::OUT_MS)), |el, t| {
                    let (o, y) = motion::exit_frame(t);
                    el.opacity(o).top(px(y))
                })
                .into_any_element()
        } else if self.slide {
            card.relative()
                .with_animation(("power-in", self.session), Animation::new(Duration::from_millis(motion::IN_MS)), |el, t| {
                    let (o, y) = motion::enter_frame(t);
                    el.opacity(o).top(px(y))
                })
                .into_any_element()
        } else {
            card.with_animation(("power-in", self.session), Animation::new(Duration::from_millis(IN_MS)).with_easing(spring), |el, t| {
                el.opacity(t.clamp(0.0, 1.0)).ml(px(40. * (1.0 - t)))
            })
            .into_any_element()
        };
        div()
            .id("power-root")
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key.as_str() != "escape" {
                    return;
                }
                cx.stop_propagation();
                if this.armed.take().is_some() {
                    cx.notify();
                } else {
                    cx.defer(close);
                }
            }))
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_restart_and_shutdown_ask_twice() {
        let asks: Vec<bool> = Pw::ALL.iter().map(|p| p.needs_confirm()).collect();
        assert_eq!(asks, [false, false, false, true, true]);
    }

    #[test]
    fn the_spring_starts_at_zero_overshoots_and_ends_at_one() {
        assert!(spring(0.0).abs() < 1e-4);
        assert!((spring(1.0) - 1.0).abs() < 1e-4);
        assert!(spring(0.7) > 1.0);
    }
}
