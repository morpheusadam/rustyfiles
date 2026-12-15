//! What the Control Center shows and where, as plain data: the saved list (`Settings::cc_layout`, `t:<tile>` and `w:<widget>` in order),
//! the edit operations on it and the arithmetic of the panel's size. No window, no GPUI: the panel asks this module and it is tested here.
//!
//! The panel's size is worked out from the layout (not measured from what was drawn) because the window is made the size of its
//! content before it is shown, and a window that had to be resized after it appeared would jump.

use super::cc_widgets::Size;

/// The tiles a new user sees, in order. Everything else is added from the sheet.
pub const DEFAULT_TILES: [&str; 4] = ["wifi", "bluetooth", "location", "dnd"];
/// The widgets a new user sees below the tiles: a wide clock, then weather and the system rings side by side.
pub const DEFAULT_WIDGETS: [&str; 3] = ["clock", "weather", "feed"];
/// Marks a saved list written by the current layout; a list without it comes from the old grid and is ignored (the user sees the default once).
pub const LAYOUT_MARK: &str = "v:2";

/// Tiles in a row.
pub const TILE_COLS: usize = 4;
/// Width of the content (inside the padding), logical px: the same in every theme, so the widgets' cells keep their size.
pub const INNER_W: f32 = 344.0;
/// Height of a Small widget; a Medium one is two of them and a gap, a Wide one (the feed) a little taller.
pub const SMALL_H: f32 = 92.0;
pub const WIDE_H: f32 = 110.0;
/// Height of the power row and of the header of the edit mode (Reset, Add widget, Done).
pub const POWER_H: f32 = 52.0;
pub const FOOTER_H: f32 = 36.0;

/// The saved list split into tiles and widgets (each in saved order, no repeats). Nothing saved: the default tiles and widgets.
pub fn split(saved: &[String]) -> (Vec<String>, Vec<String>) {
    let mut tiles: Vec<String> = Vec::new();
    let mut widgets: Vec<String> = Vec::new();
    let saved: &[String] = if saved.iter().any(|s| s == LAYOUT_MARK) { saved } else { &[] };
    for s in saved {
        if let Some(id) = s.strip_prefix("t:") {
            if !id.is_empty() && !tiles.iter().any(|t| t == id) {
                tiles.push(id.to_string());
            }
        } else if let Some(id) = s.strip_prefix("w:") {
            if !id.is_empty() && !widgets.iter().any(|w| w == id) {
                widgets.push(id.to_string());
            }
        }
    }
    if saved.is_empty() {
        tiles = DEFAULT_TILES.iter().map(|s| s.to_string()).collect();
        widgets = DEFAULT_WIDGETS.iter().map(|s| s.to_string()).collect();
    }
    (tiles, widgets)
}

/// The list to save.
pub fn join(tiles: &[String], widgets: &[String]) -> Vec<String> {
    tiles.iter().map(|t| format!("t:{t}")).chain(widgets.iter().map(|w| format!("w:{w}"))).chain(std::iter::once(LAYOUT_MARK.to_string())).collect()
}

/// Moves `from` to where `onto` is (the dragged one takes the dropped-on one's place). No change when either is not in the list.
pub fn reorder(list: &mut Vec<String>, from: &str, onto: &str) {
    let (Some(a), Some(b)) = (list.iter().position(|x| x == from), list.iter().position(|x| x == onto)) else { return };
    if a == b {
        return;
    }
    let item = list.remove(a);
    list.insert(b, item);
}

pub fn remove(list: &mut Vec<String>, id: &str) {
    list.retain(|x| x != id);
}

/// Adds `id` last (no repeat).
pub fn add(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|x| x == id) {
        list.push(id.to_string());
    }
}

/// The ids of `all` that are not in `shown`, in the order of `all`: what the Add sheet offers.
pub fn remaining<'a>(all: impl Iterator<Item = &'a str>, shown: &[String]) -> Vec<&'a str> {
    all.filter(|id| !shown.iter().any(|s| s == id)).collect()
}

/// Which widgets go in which row of the two-column grid: each in turn on the row until the columns are used up.
pub fn pack(sizes: &[Size]) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0u8;
    for (i, s) in sizes.iter().enumerate() {
        let cols = s.cells().0;
        if rows.is_empty() || used + cols > 2 {
            rows.push(Vec::new());
            used = 0;
        }
        if let Some(r) = rows.last_mut() {
            r.push(i);
        }
        used += cols;
    }
    rows
}

/// The grid cell (a widget's Small size) for a gap.
pub fn cell(gap: f32) -> f32 {
    (INNER_W - gap) / 2.0
}

/// The size of a tile for a gap.
pub fn tile(gap: f32) -> f32 {
    (INNER_W - gap * (TILE_COLS as f32 - 1.0)) / TILE_COLS as f32
}

/// Height of one widget card: short cards (about 1.8 : 1), not squares.
pub fn widget_h(size: Size, gap: f32) -> f32 {
    match size {
        Size::Small => SMALL_H,
        Size::Medium => 2.0 * SMALL_H + gap,
        Size::Wide => WIDE_H,
    }
}

/// Height of one row of the widgets' grid: as tall as its tallest widget.
pub fn row_height(sizes: &[Size], row: &[usize], gap: f32) -> f32 {
    row.iter().map(|&i| widget_h(sizes[i], gap)).fold(0.0, f32::max).max(SMALL_H)
}

/// Everything the height of the panel is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub pad: f32,
    pub gap: f32,
    pub tiles: usize,
    /// Height of the sliders' slot (0: nothing there).
    pub sliders: f32,
    pub editing: bool,
}

/// The panel's width and height in logical px.
pub fn panel_size(p: Plan, sizes: &[Size]) -> (f32, f32) {
    let rows = p.tiles.div_ceil(TILE_COLS);
    let tile_h = tile(p.gap);
    let mut h = p.pad;
    if p.editing {
        // header, the active tiles (a row's room even when there are none), the divider with the available tiles under it
        let active = rows.max(1) as f32;
        h += FOOTER_H + p.gap;
        h += active * tile_h + (active - 1.0) * p.gap + p.gap;
        h += super::cc_edit::DIV_H + p.gap + super::cc_edit::AVAIL_H + p.gap;
    } else {
        // the top row: the connectivity card (the first four tiles) and the media card (mockup .m.hp)
        h += super::cc_theme::v6::TOP_H + p.gap;
        h += super::cc_edit::PENCIL_H + p.gap;
        // the tiles after the fourth: rows of their own under it
        let extra = super::cc_edit::extra_rows(p.tiles, TILE_COLS) as f32;
        if extra > 0.0 {
            h += extra * tile_h + (extra - 1.0) * p.gap + p.gap;
        }
        if p.sliders > 0.0 {
            h += p.sliders + p.gap;
        }
    }
    for row in pack(sizes) {
        h += row_height(sizes, &row, p.gap) + p.gap;
    }
    h += POWER_H;
    // +2: the 1px border of the root div is inside its box
    (INNER_W + p.pad * 2.0, h + p.pad + 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn nothing_saved_is_the_default_tiles_and_widgets() {
        let (t, w) = split(&[]);
        assert_eq!(t, s(&DEFAULT_TILES));
        assert_eq!(w, s(&DEFAULT_WIDGETS));
    }

    #[test]
    fn a_saved_list_round_trips_and_drops_repeats_and_junk() {
        let saved = s(&["t:dnd", "w:clock", "t:wifi", "t:dnd", "x:what", "w:", LAYOUT_MARK]);
        let (t, w) = split(&saved);
        assert_eq!(t, s(&["dnd", "wifi"]));
        assert_eq!(w, s(&["clock"]));
        assert_eq!(join(&t, &w), s(&["t:dnd", "t:wifi", "w:clock", LAYOUT_MARK]));
        // an old list (no mark) is the default again
        let (t, _) = split(&s(&["t:dnd"]));
        assert_eq!(t, s(&DEFAULT_TILES));
        // a user who removed every tile keeps none (the list is not empty, so it is not the default)
        let (t, w) = split(&s(&["w:clock", LAYOUT_MARK]));
        assert!(t.is_empty());
        assert_eq!(w, s(&["clock"]));
    }

    #[test]
    fn a_dragged_item_takes_the_place_of_the_one_it_is_dropped_on() {
        let mut l = s(&["a", "b", "c", "d"]);
        reorder(&mut l, "a", "c");
        assert_eq!(l, s(&["b", "c", "a", "d"]));
        reorder(&mut l, "d", "b");
        assert_eq!(l, s(&["d", "b", "c", "a"]));
        reorder(&mut l, "zzz", "b");
        reorder(&mut l, "b", "b");
        assert_eq!(l, s(&["d", "b", "c", "a"]));
    }

    #[test]
    fn add_and_remove_keep_the_list_free_of_repeats() {
        let mut l = s(&["a"]);
        add(&mut l, "b");
        add(&mut l, "b");
        assert_eq!(l, s(&["a", "b"]));
        remove(&mut l, "a");
        assert_eq!(l, s(&["b"]));
        assert_eq!(remaining(["a", "b", "c"].into_iter(), &l), vec!["a", "c"]);
    }

    #[test]
    fn widgets_fill_two_columns_a_row_at_a_time() {
        use Size::*;
        assert_eq!(pack(&[Small, Small, Wide, Small, Medium, Small]), vec![vec![0, 1], vec![2], vec![3, 4], vec![5]]);
        assert!(pack(&[]).is_empty());
    }

    #[test]
    fn a_row_is_as_tall_as_its_tallest_widget() {
        use Size::*;
        let sizes = [Small, Medium];
        let g = 10.0;
        assert_eq!(row_height(&sizes, &[0], g), SMALL_H);
        assert_eq!(row_height(&sizes, &[0, 1], g), 2.0 * SMALL_H + g);
    }

    #[test]
    fn the_panel_grows_with_what_is_in_it() {
        let base = Plan { pad: 12.0, gap: 10.0, tiles: 4, sliders: 0.0, editing: false };
        let (w, h0) = panel_size(base, &[]);
        assert_eq!(w, INNER_W + 24.0);
        let (_, h1) = panel_size(Plan { tiles: 9, editing: true, ..base }, &[]);
        let (_, h1e) = panel_size(Plan { tiles: 5, editing: true, ..base }, &[]);
        assert!(h1 > h1e, "a third row of tiles makes it taller");
        let (_, h2) = panel_size(base, &[Size::Wide]);
        assert!(h2 > h0);
        let (_, h3) = panel_size(Plan { editing: true, ..base }, &[]);
        assert!(h3 > h0);
        // tiles past the fourth show at rest too (the bug: they were saved but never drawn)
        let (_, h5) = panel_size(Plan { tiles: 5, ..base }, &[]);
        assert!(h5 > h0);
        let (_, h6) = panel_size(Plan { tiles: 8, ..base }, &[]);
        assert_eq!(h5, h6, "a second row holds up to eight");
    }
}
