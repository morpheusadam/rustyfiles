//! Timer: a countdown with presets. The only widget that may keep a thread: one, while a countdown runs, that sleeps until the
//! deadline and plays the system notification sound. Stopping or finishing ends it; closing the panel does not cancel a countdown.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

/// Preset lengths in minutes.
const PRESETS: [u64; 4] = [1, 5, 10, 25];

#[derive(Default)]
struct State {
    deadline: Option<Instant>,
    /// Bumped by every start and stop, so an older thread knows it was replaced.
    run: u64,
    finished: bool,
}

pub struct Timer {
    state: Arc<Mutex<State>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Timer { state: Arc::new(Mutex::new(State::default())) })
}

/// "04:09" for 249 seconds, "1:00:00" from an hour up.
pub fn mmss(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

fn start(state: &Arc<Mutex<State>>, minutes: u64) {
    let run = {
        let Ok(mut s) = state.lock() else { return };
        s.run += 1;
        s.finished = false;
        s.deadline = Some(Instant::now() + Duration::from_secs(minutes * 60));
        s.run
    };
    let state = Arc::clone(state);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(250));
        let Ok(mut s) = state.lock() else { return };
        if s.run != run {
            return;
        }
        match s.deadline {
            Some(d) if Instant::now() >= d => {
                s.deadline = None;
                s.finished = true;
                drop(s);
                rf_win::sound::notify();
                return;
            }
            Some(_) => {}
            None => return,
        }
    });
}

fn stop(state: &Arc<Mutex<State>>) {
    if let Ok(mut s) = state.lock() {
        s.run += 1;
        s.deadline = None;
        s.finished = false;
    }
}

impl CcWidget for Timer {
    fn id(&self) -> &'static str {
        "timer"
    }

    fn title(&self) -> &'static str {
        crate::t!("Zamanlayıcı")
    }

    fn size(&self) -> Size {
        Size::Small
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (left, finished) = match self.state.lock() {
            Ok(s) => (s.deadline.map(|d| d.saturating_duration_since(Instant::now()).as_secs() + 1), s.finished),
            Err(_) => (None, false),
        };
        let m = look.module().items_center().justify_center().gap(px(look.tk.gap));
        if let Some(secs) = left {
            let st = Arc::clone(&self.state);
            let stop_btn = look.button("timer-stop", crate::t!("Durdur"), true, 24.0).on_click(move |_, _, _| stop(&st));
            return m.child(look.big(mmss(secs))).child(stop_btn).into_any_element();
        }
        let head = if finished { look.big(crate::t!("Bitti")) } else { look.small(crate::t!("Zamanlayıcı")) };
        let mut row = div().flex().flex_wrap().justify_center().gap(px(4.0));
        for (i, min) in PRESETS.iter().enumerate() {
            let st = Arc::clone(&self.state);
            let min = *min;
            row = row.child(look.button(("timer-preset", i), format!("{min} {}", crate::t!("dk")), false, 24.0).on_click(move |_, _, _| start(&st, min)));
        }
        m.child(head).child(row).into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
    }

    fn on_close(&mut self) {
        // a running countdown stays; only the "finished" mark is cleared so the next opening starts clean
        if let Ok(mut s) = self.state.lock() {
            s.finished = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_minutes_and_hours() {
        assert_eq!(mmss(0), "00:00");
        assert_eq!(mmss(249), "04:09");
        assert_eq!(mmss(25 * 60), "25:00");
        assert_eq!(mmss(3600), "1:00:00");
        assert_eq!(mmss(3725), "1:02:05");
    }
}
