//! The edit mode of the Control Center as plain data (no window, no GPUI), tested here: where a dragged tile lands, what a tap does,
//! the Reset list and the little motions. The panel draws it and feeds it pointer positions; every change it reports is saved at once.

use super::cc_layout::{DEFAULT_TILES, DEFAULT_WIDGETS};

/// How far (px) the pointer has to move from where it went down before a press becomes a drag; less is a tap.
pub const THRESHOLD: f32 = 4.0;
/// Height of the "Hold and drag to add tiles" divider, and of the scroll area of the available tiles under it.
pub const DIV_H: f32 = 22.0;
pub const AVAIL_H: f32 = 140.0;
/// The row with the pencil under the resting tiles.
pub const PENCIL_H: f32 = 22.0;

/// What the pointer is over while something is carried.
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    /// An active tile: the carried one takes that place.
    Slot(usize),
    /// Free room in the active area: last.
    End,
    /// The available tiles: the carried one is taken off the active list.
    Avail,
    /// An active widget (only widgets are reordered, onto it).
    Widget(String),
}

/// A press on a tile or widget, not yet a drag.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: String,
    pub widget: bool,
    pub from_active: bool,
    pub x0: f32,
    pub y0: f32,
}

/// Something being carried: the press that became a drag, and where the pointer is.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    pub held: Held,
    pub x: f32,
    pub y: f32,
}

/// Whether the pointer moved far enough from the press to count as a drag.
pub fn moved_far(x0: f32, y0: f32, x: f32, y: f32) -> bool {
    (x - x0).hypot(y - y0) > THRESHOLD
}

/// Drops tile `id` where the pointer is. True when the active list changed.
pub fn drop_tile(tiles: &mut Vec<String>, id: &str, over: &Over) -> bool {
    let before = tiles.clone();
    match over {
        Over::Slot(i) => {
            tiles.retain(|t| t != id);
            let at = (*i).min(tiles.len());
            tiles.insert(at, id.to_string());
        }
        Over::End => {
            tiles.retain(|t| t != id);
            tiles.push(id.to_string());
        }
        Over::Avail => tiles.retain(|t| t != id),
        Over::Widget(_) => {}
    }
    dedupe(tiles);
    *tiles != before
}

/// A tap: an active tile is taken off, an available one is added last. True when the list changed (always).
pub fn tap_tile(tiles: &mut Vec<String>, id: &str) -> bool {
    if tiles.iter().any(|t| t == id) {
        tiles.retain(|t| t != id);
    } else {
        tiles.push(id.to_string());
    }
    true
}

/// Keeps the first of each id.
pub fn dedupe(list: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    list.retain(|x| {
        if seen.contains(x) {
            false
        } else {
            seen.push(x.clone());
            true
        }
    });
}

/// The tiles Reset goes back to.
pub fn default_tiles() -> Vec<String> {
    DEFAULT_TILES.iter().map(|s| s.to_string()).collect()
}

/// The widgets Reset goes back to.
pub fn default_widgets() -> Vec<String> {
    DEFAULT_WIDGETS.iter().map(|s| s.to_string()).collect()
}

/// Rows the tiles after the first four take in the resting panel (the first four live in the connectivity card).
pub fn extra_rows(tiles: usize, cols: usize) -> usize {
    tiles.saturating_sub(4).div_ceil(cols)
}

/// The shake of edit mode: a few tenths of a pixel either way, each item out of step with the next. `t` is 0..1 around one swing.
pub fn jiggle(i: usize, t: f32) -> (f32, f32) {
    let ph = std::f32::consts::TAU * (t + 0.17 * i as f32);
    (0.9 * ph.sin(), 0.6 * (ph + 1.3).sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_tile_dragged_up_from_the_available_ones_is_added_where_it_is_dropped() {
        let mut t = s(&["a", "b", "c"]);
        assert!(drop_tile(&mut t, "x", &Over::Slot(1)));
        assert_eq!(t, s(&["a", "x", "b", "c"]));
        assert!(drop_tile(&mut t, "y", &Over::End));
        assert_eq!(t, s(&["a", "x", "b", "c", "y"]));
        assert!(drop_tile(&mut t, "z", &Over::Slot(99)));
        assert_eq!(t.last().map(String::as_str), Some("z"));
    }

    #[test]
    fn a_tile_dragged_down_is_taken_off_and_one_dragged_within_is_moved() {
        let mut t = s(&["a", "b", "c", "d"]);
        assert!(drop_tile(&mut t, "b", &Over::Avail));
        assert_eq!(t, s(&["a", "c", "d"]));
        assert!(!drop_tile(&mut t, "nope", &Over::Avail), "nothing to take off");
        assert!(drop_tile(&mut t, "a", &Over::Slot(2)));
        assert_eq!(t, s(&["c", "d", "a"]));
        assert!(drop_tile(&mut t, "a", &Over::Slot(0)));
        assert_eq!(t, s(&["a", "c", "d"]));
        assert!(!drop_tile(&mut t, "a", &Over::Slot(0)), "dropped where it was");
        assert!(!drop_tile(&mut t, "a", &Over::Widget("w".into())));
    }

    #[test]
    fn a_drop_never_makes_a_repeat() {
        let mut t = s(&["a", "a", "b"]);
        drop_tile(&mut t, "b", &Over::Slot(0));
        assert_eq!(t, s(&["b", "a"]));
    }

    #[test]
    fn a_tap_adds_an_available_tile_and_removes_an_active_one() {
        let mut t = s(&["a"]);
        tap_tile(&mut t, "b");
        assert_eq!(t, s(&["a", "b"]));
        tap_tile(&mut t, "a");
        assert_eq!(t, s(&["b"]));
    }

    #[test]
    fn a_press_is_a_drag_only_after_it_has_moved() {
        assert!(!moved_far(10.0, 10.0, 12.0, 11.0));
        assert!(moved_far(10.0, 10.0, 20.0, 10.0));
    }

    #[test]
    fn reset_is_the_default_and_the_extra_rows_count_past_the_first_four() {
        assert_eq!(default_tiles(), s(&DEFAULT_TILES));
        assert_eq!(default_widgets(), s(&DEFAULT_WIDGETS));
        assert_eq!(extra_rows(4, 4), 0);
        assert_eq!(extra_rows(5, 4), 1);
        assert_eq!(extra_rows(9, 4), 2);
        assert_eq!(extra_rows(10, 4), 2 + 0);
        assert_eq!(extra_rows(13, 4), 3);
    }

    #[test]
    fn the_shake_stays_tiny() {
        for i in 0..6 {
            for k in 0..20 {
                let (dx, dy) = jiggle(i, k as f32 / 20.0);
                assert!(dx.abs() <= 0.9 && dy.abs() <= 0.6);
            }
        }
    }
}
