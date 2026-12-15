//! Mixer: a volume slider for each program playing on the default sound device. Read once when the panel opens (on a short-lived
//! thread, because the audio APIs can take a moment); a click on a slider's segment sets that program's volume. Click steps of 10 %
//! stand in for dragging, which a render-only widget cannot follow.

use std::sync::{Arc, Mutex};

use gpui_kit::*;

use super::style::{refresh_theme, Look};
use super::{CcWidget, Ctx, Size};

/// Rows shown at most.
const MAX_ROWS: usize = 4;
const STEPS: usize = 10;

#[derive(Clone)]
struct Row {
    name: String,
    system: bool,
    volume: f32,
}

#[derive(Default)]
struct State {
    device: String,
    rows: Vec<Row>,
    busy: bool,
}

pub struct Mixer {
    state: Arc<Mutex<State>>,
}

pub fn make() -> Box<dyn CcWidget> {
    Box::new(Mixer { state: Arc::new(Mutex::new(State::default())) })
}

/// How many of the `STEPS` segments are lit for a volume 0..=1.
pub fn lit(volume: f32) -> usize {
    ((volume.clamp(0.0, 1.0) * STEPS as f32).round() as usize).min(STEPS)
}

/// The volume a click on segment `i` (0-based) sets.
pub fn volume_at(i: usize) -> f32 {
    (i.min(STEPS - 1) + 1) as f32 / STEPS as f32
}

impl CcWidget for Mixer {
    fn id(&self) -> &'static str {
        "mixer"
    }

    fn title(&self) -> &'static str {
        crate::t!("Ses karıştırıcı")
    }

    fn size(&self) -> Size {
        Size::Medium
    }

    fn render(&self, ctx: &Ctx) -> AnyElement {
        let look = Look::new(ctx);
        let (rows, busy) = match self.state.lock() {
            Ok(s) => (s.rows.clone(), s.busy),
            Err(_) => (Vec::new(), false),
        };
        let mut col = look.module().gap(px(look.tk.gap)).child(look.small(crate::t!("Ses karıştırıcı")));
        if rows.is_empty() {
            let msg = if busy { crate::t!("Yükleniyor…") } else { crate::t!("Ses çalan uygulama yok") };
            return col.child(look.small(msg)).into_any_element();
        }
        let (h, r) = look.slider_dims();
        for (ri, row) in rows.into_iter().enumerate() {
            let label = if row.system { crate::t!("Sistem sesleri").to_string() } else { row.name.clone() };
            let on = lit(row.volume);
            let mut segs = div().flex().gap(px(2.0)).w_full();
            for i in 0..STEPS {
                let st = Arc::clone(&self.state);
                let (name, system) = (row.name.clone(), row.system);
                let fill = if i < on { look.accent() } else { look.track() };
                let seg = div()
                    .id(("mixer-seg", ri * STEPS + i))
                    .flex_1()
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, _, _| set(&st, ri, &name, system, volume_at(i)))
                    .child(div().w_full().h(px(h)).rounded(px(r)).bg(fill));
                segs = segs.child(seg);
            }
            col = col.child(div().flex().flex_col().child(look.small(label)).child(segs));
        }
        col.into_any_element()
    }

    fn on_open(&mut self) {
        refresh_theme();
        {
            let Ok(mut s) = self.state.lock() else { return };
            if s.busy {
                return;
            }
            s.busy = true;
        }
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let devices = rf_win::appvolume::mixer();
            let device = devices.into_iter().find(|d| d.default);
            if let Ok(mut s) = state.lock() {
                s.busy = false;
                if let Some(d) = device {
                    s.rows = d.apps.iter().take(MAX_ROWS).map(|a| Row { name: a.name.clone(), system: a.system, volume: a.level.volume }).collect();
                    s.device = d.id;
                } else {
                    s.rows.clear();
                }
            }
        });
    }

    fn on_close(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.rows = Vec::new();
            s.device = String::new();
        }
    }
}

/// Shows the new volume at once and tells Windows on a thread of its own.
fn set(state: &Arc<Mutex<State>>, row: usize, name: &str, _system: bool, volume: f32) {
    let device = {
        let Ok(mut s) = state.lock() else { return };
        if let Some(r) = s.rows.get_mut(row) {
            r.volume = volume;
        }
        s.device.clone()
    };
    let name = name.to_string();
    std::thread::spawn(move || rf_win::appvolume::set_mixer_level(&device, &name, volume));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_follow_the_volume() {
        assert_eq!(lit(0.0), 0);
        assert_eq!(lit(0.5), 5);
        assert_eq!(lit(1.0), 10);
        assert_eq!(lit(3.0), 10);
    }

    #[test]
    fn a_click_sets_its_segments_share() {
        assert!((volume_at(0) - 0.1).abs() < 1e-6);
        assert!((volume_at(9) - 1.0).abs() < 1e-6);
        assert!((volume_at(40) - 1.0).abs() < 1e-6);
    }
}
