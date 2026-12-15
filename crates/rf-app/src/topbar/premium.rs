//! Premium glass for the top bar: the engine's frosted glass (`rf_win::glass`) behind the bar's own plate. It is attached only while the
//! setting is on, the engine is available, the bar is shown and the template is a single bar; otherwise it is detached, and nothing
//! runs (the old lean path is untouched).

use super::prefs::Prefs;
use rf_win::glass::{self, GlassEffects, GlassOptions, Shadow};
use std::cell::RefCell;
use std::collections::HashMap;

/// How much of the engine's frosted blur the bar gets (the mockup's blur 36 px with saturation 1.6 is the deep end).
const ACRYLIC: f32 = 0.6;

/// What the engine was last given for one bar's window.
#[derive(Clone, Copy, PartialEq)]
struct Given {
    shape: [f32; 4],
    radius: f32,
    dark: bool,
}

thread_local! {
    static ATTACHED: RefCell<HashMap<isize, Given>> = RefCell::new(HashMap::new());
}

/// The glass rectangle (x, y, w, h in device px) of the bar's plate inside its window, and its corner radius.
fn shape_of(width_px: i32, scale: f32, cfg: &Prefs) -> ([f32; 4], f32) {
    let t = cfg.template;
    let m = t.margin * scale;
    ([m, m, (width_px as f32 - 2.0 * m).max(1.0), (cfg.height * scale).max(1.0)], (t.radius * scale).max(0.0))
}

/// Brings one bar's glass in line with the setting. `shown` is false while the bar is put away (a full-screen app in front): the glass
/// is detached then. Returns whether the glass is running behind the bar.
pub(super) fn sync(hwnd: isize, width_px: i32, scale: f32, cfg: &Prefs, shown: bool) -> bool {
    let want = cfg.premium && shown && !cfg.template.islands && crate::settings::glass_available();
    let have = ATTACHED.with(|a| a.borrow().get(&hwnd).copied());
    if !want {
        if have.is_some() {
            glass::detach(hwnd);
            ATTACHED.with(|a| a.borrow_mut().remove(&hwnd));
        }
        return false;
    }
    let dark = rf_win::accent::system_is_dark();
    let (shape, radius) = shape_of(width_px, scale, cfg);
    let now = Given { shape, radius, dark };
    let opts = GlassOptions { dark, radius_px: Some(radius), cut_corners: true, shape: Some(shape), shadow: (cfg.template.margin > 0.0).then_some(Shadow::SOFT) };
    match have {
        None => {
            if !glass::attach_with(hwnd, opts) {
                return false;
            }
            glass::set_effects(hwnd, GlassEffects { acrylic: ACRYLIC, ..GlassEffects::default() });
            ATTACHED.with(|a| a.borrow_mut().insert(hwnd, now));
        }
        Some(g) if g != now => {
            glass::set_options(hwnd, opts);
            ATTACHED.with(|a| a.borrow_mut().insert(hwnd, now));
        }
        Some(_) => {}
    }
    true
}

/// Lets go of a bar's glass (the bar is closing).
pub(super) fn release(hwnd: isize) {
    if ATTACHED.with(|a| a.borrow_mut().remove(&hwnd)).is_some() {
        glass::detach(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_shape_leaves_the_margin_round_it() {
        let mut cfg = Prefs::default();
        cfg.template = super::super::template::Template::of(2);
        let (s, r) = shape_of(1920, 1.0, &cfg);
        assert_eq!(s[0], cfg.template.margin);
        assert_eq!(s[2], 1920.0 - 2.0 * cfg.template.margin);
        assert_eq!(s[3], cfg.height);
        assert_eq!(r, cfg.template.radius);
    }
}
