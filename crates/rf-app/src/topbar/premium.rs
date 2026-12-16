//! Premium glass for the top bar: the engine's frosted glass (`rf_win::glass`) behind the bar's own plate. It is attached only while the
//! setting is on, the engine is available, the bar is shown and the template is a single bar; otherwise it is detached, and nothing
//! runs (the old lean path is untouched).

use super::prefs::Prefs;
use rf_win::glass::{self, GlassEffects, GlassOptions};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

/// The mockup's glass: `backdrop-filter: blur(40px) saturate(1.25)` (the minimal bar: 24 px). The tint and the sheen are the plate's own.
const BLUR_PX: f32 = 40.0;
const BLUR_MINIMAL_PX: f32 = 24.0;
const SATURATE: f32 = 1.25;

/// What the engine was last given for one bar's window.
#[derive(Clone, Copy, PartialEq)]
struct Given {
    shape: [f32; 4],
    radius: f32,
    dark: bool,
    islands: [[f32; 4]; 4],
    blur: f32,
}

thread_local! {
    static ATTACHED: RefCell<HashMap<isize, Given>> = RefCell::new(HashMap::new());
    /// Bars whose backdrop is the system's acrylic (the engine could not run).
    static FALLBACK: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
}

/// The glass of the bar inside its window (x, y, w, h in device px), its corner radius, and the island rectangles (one glass region
/// each, the gaps between them clear; none for a single bar).
fn shape_of(width_px: i32, scale: f32, cfg: &Prefs, plates: &[[f32; 4]]) -> ([f32; 4], f32, [[f32; 4]; 4]) {
    let t = cfg.template;
    let radius = (t.radius * scale).max(0.0);
    let mut isl = [[0.0f32; 4]; 4];
    if t.islands && !plates.is_empty() {
        let mut v: Vec<[f32; 4]> = plates.iter().map(|p| [p[0] * scale, p[1] * scale, p[2] * scale, p[3] * scale]).filter(|p| p[2] >= 1.0 && p[3] >= 1.0).collect();
        v.sort_by(|a, b| a[0].total_cmp(&b[0]));
        v.truncate(4);
        if !v.is_empty() {
            let (l, tp) = v.iter().fold((f32::MAX, f32::MAX), |(l, t), p| (l.min(p[0]), t.min(p[1])));
            let (r, bt) = v.iter().fold((0.0f32, 0.0f32), |(r, b), p| (r.max(p[0] + p[2]), b.max(p[1] + p[3])));
            for (i, p) in v.iter().enumerate() {
                isl[i] = *p;
            }
            return ([l, tp, r - l, bt - tp], radius, isl);
        }
    }
    let m = t.margin * scale;
    ([m, m, (width_px as f32 - 2.0 * m).max(1.0), (cfg.height * scale).max(1.0)], radius, isl)
}

/// The system's own acrylic behind the window (what the bar falls back to when the engine cannot run): the mockup's tint rgba(20,24,40,.35).
fn system_acrylic(hwnd: isize, on: bool) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{s, w};
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        anim: u32,
    }
    #[repr(C)]
    struct CompAttr {
        attr: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetAttr = unsafe extern "system" fn(HWND, *mut CompAttr) -> i32;
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(lib, s!("SetWindowCompositionAttribute")) else { return false };
        let f: SetAttr = std::mem::transmute(f);
        // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4, ACCENT_DISABLED = 0; colour is AABBGGRR
        let mut a = Accent { state: if on { 4 } else { 0 }, flags: 2, color: 0x5928_1814, anim: 0 };
        let mut d = CompAttr { attr: 19, data: (&mut a as *mut Accent).cast(), size: std::mem::size_of::<Accent>() };
        f(HWND(hwnd as *mut _), &mut d) != 0
    }
}

/// Brings one bar's glass in line with the setting. `shown` is false while the bar is put away (a full-screen app in front): the glass
/// is detached then. Returns whether the glass is running behind the bar.
pub(super) fn sync(hwnd: isize, width_px: i32, scale: f32, cfg: &Prefs, shown: bool) -> bool {
    let want = cfg.premium && shown;
    let have = ATTACHED.with(|a| a.borrow().get(&hwnd).copied());
    let engine = want && crate::settings::glass_available();
    if !engine {
        if have.is_some() {
            glass::detach(hwnd);
            ATTACHED.with(|a| a.borrow_mut().remove(&hwnd));
        }
        // no engine: the system's acrylic stands in (or nothing when the bar is put away or the setting is off)
        let fb = ATTACHED.with(|_| FALLBACK.with(|f| f.borrow().contains(&hwnd)));
        if want != fb && system_acrylic(hwnd, want) {
            FALLBACK.with(|f| {
                if want {
                    f.borrow_mut().insert(hwnd);
                } else {
                    f.borrow_mut().remove(&hwnd);
                }
            });
        }
        return false;
    }
    let dark = rf_win::accent::system_is_dark();
    let (shape, radius, islands) = shape_of(width_px, scale, cfg, &super::view::plates());
    let blur = if cfg.template.icons { BLUR_PX } else { BLUR_MINIMAL_PX };
    let now = Given { shape, radius, dark, islands, blur };
    let opts = GlassOptions { dark, radius_px: Some(radius), cut_corners: islands[0][2] <= 0.0, shape: Some(shape), shadow: None };
    // the engine does the blur and the saturation only; the tint, the sheen and the rim are the plate's own (mockup recipe)
    let fx = GlassEffects { rim_edges: [0.0; 4], grade: [blur, SATURATE, 1.0, 0.0], islands, ..GlassEffects::default() };
    match have {
        None => {
            if !glass::attach_with(hwnd, opts) {
                if !FALLBACK.with(|f| f.borrow().contains(&hwnd)) && system_acrylic(hwnd, true) {
                    FALLBACK.with(|f| f.borrow_mut().insert(hwnd));
                }
                return false;
            }
            if FALLBACK.with(|f| f.borrow_mut().remove(&hwnd)) {
                system_acrylic(hwnd, false);
            }
            glass::set_effects(hwnd, fx);
            ATTACHED.with(|a| a.borrow_mut().insert(hwnd, now));
        }
        Some(g) if g != now => {
            glass::set_options(hwnd, opts);
            glass::set_effects(hwnd, fx);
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
    FALLBACK.with(|f| f.borrow_mut().remove(&hwnd));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_shape_leaves_the_margin_round_it() {
        let mut cfg = Prefs::default();
        cfg.template = super::super::template::Template::of(2);
        let (s, r, i) = shape_of(1920, 1.0, &cfg, &[]);
        assert_eq!(i[0][2], 0.0);
        assert_eq!(s[0], cfg.template.margin);
        assert_eq!(s[2], 1920.0 - 2.0 * cfg.template.margin);
        assert_eq!(s[3], cfg.height);
        assert_eq!(r, cfg.template.radius);
    }
}
