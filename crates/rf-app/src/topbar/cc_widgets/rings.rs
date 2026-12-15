//! Rings: processor, memory and battery as three labelled meters. Sampled only while the panel is open, from the drawing itself and at
//! most once a second: no thread, no timer. Closing the panel drops the sampler.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

const EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Default)]
struct Reading {
    cpu: u8,
    ram: u8,
    battery: Option<(u8, bool)>,
}

struct Live {
    sampler: rf_win::topbar::Sampler,
    at: Instant,
    last: Reading,
}

pub struct Rings {
    live: Mutex<Option<Live>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Rings { live: Mutex::new(None) })
}

/// A meter's share of its track, clamped to 0..=100.
pub fn clamp_percent(v: u8) -> f32 {
    f32::from(v.min(100))
}

fn read(live: &mut Live) -> Reading {
    if live.at.elapsed() >= EVERY {
        let s = live.sampler.sample();
        live.last = Reading { cpu: s.cpu, ram: s.ram, battery: rf_win::topbar::battery() };
        live.at = Instant::now();
    }
    live.last
}

impl CcWidget for Rings {
    fn id(&self) -> &'static str {
        "rings"
    }

    fn title(&self) -> &'static str {
        crate::t!("Sistem")
    }

    fn size(&self) -> Size {
        Size::Small
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let r = match self.live.lock() {
            Ok(mut g) => g.as_mut().map(read).unwrap_or_default(),
            Err(_) => Reading::default(),
        };
        let w = (ctx.width - 2.0 * look.tk.pad - 2.0).max(40.0);
        let meter = |label: &'static str, value: String, pct: f32| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().flex().justify_between().child(look.small(label)).child(look.small(value)))
                .child(look.bar(pct, w))
        };
        let mut m = look.module().justify_center().gap(px(look.tk.gap));
        m = m.child(meter(crate::t!("İşlemci"), format!("{}%", r.cpu), clamp_percent(r.cpu)));
        m = m.child(meter(crate::t!("Bellek"), format!("{}%", r.ram), clamp_percent(r.ram)));
        if let Some((pct, charging)) = r.battery {
            let value = if charging { format!("{pct}% +") } else { format!("{pct}%") };
            m = m.child(meter(crate::t!("Pil"), value, clamp_percent(pct)));
        }
        m.into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
        let mut sampler = rf_win::topbar::Sampler::new();
        // the first reading is only a baseline for the processor's delta
        let first = sampler.sample();
        let last = Reading { cpu: first.cpu, ram: first.ram, battery: rf_win::topbar::battery() };
        if let Ok(mut g) = self.live.lock() {
            *g = Some(Live { sampler, at: Instant::now(), last });
        }
    }

    fn on_close(&mut self) {
        if let Ok(mut g) = self.live.lock() {
            *g = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meter_never_passes_its_track() {
        assert_eq!(clamp_percent(0), 0.0);
        assert_eq!(clamp_percent(73), 73.0);
        assert_eq!(clamp_percent(250), 100.0);
    }
}
