//! Where a window box stands: under the window's sill, on the wall's outside face,
//! its top at the sill's underside, its back on the outer surface of the covering.
//!
//! The box is as wide as the frame unless it has a width of its own, 0.2 deep and
//! 0.2 high. With shutters on the same window it ends where they begin: no wider
//! than the frame. It keeps [`MIN_END`] of wall on each side of it, stands at
//! least [`MIN_FLOOR`] clear of the floor under the window, and runs into no
//! neighbour's frame.

use super::{ArchId, ArchModel, Wall};
use crate::opening_trim::dressed;
use cadcraft_doc::arch::opening_type::{OpeningType, Projection};
use cadcraft_doc::arch::{Opening, OpeningKind, Side};

/// How much wall must stay between a box and the wall's end (m).
pub const MIN_END: f64 = 0.15;
/// How clear of the floor under the window a box's bottom stands (m).
pub const MIN_FLOOR: f64 = 0.05;
/// The material a box without one of its own is made of: the built-in wood finish, so it
/// reads as timber against the wall. A material set on the box wins.
pub const DEFAULT_MATERIAL: &str = "finish:wood";

/// The box's span along its wall from the wall's start, or `None` without a box.
pub fn span(o: &Opening) -> Option<(f64, f64)> {
    let b = o.window_box.as_ref()?;
    let w = b.effective_width(o.width, o.frame_width);
    if !w.is_finite() || w <= 0.0 {
        return None;
    }
    Some((o.offset - w / 2.0, o.offset + w / 2.0))
}

/// The box's top (m above the wall's foot): the sill's underside, 0.02 under the
/// sill for the plain sill board, or the dressed sill board's bottom when the
/// outside face is dressed with boards.
pub fn top(o: &Opening, outer: Side) -> f64 {
    match dressed(o, outer) {
        Some(t) => o.sill - t.sill,
        None => o.sill - 0.02,
    }
}

/// How far two spans overlap, or 0 when they only touch.
fn span_overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// Whether `o` may carry a window box in `model`.
pub fn check(model: &ArchModel, o: &Opening) -> Result<(), String> {
    let Some(b) = &o.window_box else { return Ok(()) };
    b.check().map_err(|e| format!("`windowBox`: {e}"))?;
    if o.kind != OpeningKind::Window {
        return Err("`windowBox` belongs to a window".to_string());
    }
    let Some(wall) = model.wall(o.host) else {
        return Err(format!("`windowBox`: unknown host wall {}", opening_label(o.host)));
    };
    if !wall.exterior {
        return Err("`windowBox` hangs outside, and this wall is not an outside wall".to_string());
    }
    if wall.is_curved() {
        return Err("`windowBox` needs a straight wall".to_string());
    }
    if matches!(o.opening_type(), OpeningType::Window(w) if w.projection != Projection::Flat) {
        return Err("`windowBox` needs a flat window: a bay, box or bow window has no flat outside face for it".to_string());
    }
    if o.shutters.is_some() && b.width.is_some_and(|w| w > o.width + o.frame_width + 1e-9) {
        return Err("`windowBox.width` is wider than the frame: with shutters the box ends where they begin".to_string());
    }
    let outer = crate::outer_side::outer_side(model, wall);
    let Some((a, c)) = span(o) else {
        return Err("`windowBox` does not fit this window".to_string());
    };
    let len = wall.start.dist(wall.end);
    if a < MIN_END {
        return Err(format!("the window box runs {:.3} m past the start of the wall: it needs {MIN_END} m of wall before it", MIN_END - a));
    }
    if c > len - MIN_END {
        return Err(format!("the window box runs {:.3} m past the end of the wall: it needs {MIN_END} m of wall after it", c - (len - MIN_END)));
    }
    let bottom = top(o, outer) - b.effective_height();
    if bottom < MIN_FLOOR {
        return Err(format!(
            "the window box would stand {:.3} m below the floor under its window: its sill is {:.3} m above the floor",
            MIN_FLOOR - bottom,
            o.sill
        ));
    }
    for other in &model.openings {
        if other.id == o.id || other.host != o.host {
            continue;
        }
        let half = (other.width + other.frame_width) / 2.0;
        let over = span_overlap((a, c), (other.offset - half, other.offset + half));
        if over > 1e-9 {
            return Err(format!("the window box on {} would overlap the frame of {} by {:.3} m", opening_label(o.id), opening_label(other.id), over));
        }
    }
    Ok(())
}

/// Every boxed window hosted by `wall` still fits its wall as it now stands
/// (a split or a stretch may have shortened it past a box's room).
pub fn check_boxes_on_wall(model: &ArchModel, wall: ArchId) -> Result<(), String> {
    for o in model.openings.iter().filter(|o| o.host == wall && o.window_box.is_some()) {
        check(model, o)?;
    }
    Ok(())
}

fn opening_label(id: ArchId) -> String {
    format!("o{}", id.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchModel, Opening, Wall, WindowBox};
    use cadcraft_geom::Vec2;

    fn house() -> (ArchModel, ArchId) {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall { height: 2.7, ..Wall::new(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2) });
        (m, w)
    }

    fn window(host: ArchId, offset: f64) -> Opening {
        Opening {
            host,
            offset,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            casing_sides: cadcraft_doc::arch::OpeningSides::NONE,
            ..Opening::default()
        }
    }

    #[test]
    fn the_default_box_is_the_frame_wide_under_the_sill_underside() {
        let (m, w) = house();
        let mut o = window(w, 5.0);
        o.window_box = Some(WindowBox::default());
        let got = span(&o).expect("box span");
        assert!((got.0 - 4.37).abs() < 1e-9 && (got.1 - 5.63).abs() < 1e-9, "{got:?}");
        let outer = crate::outer_side::outer_side(&m, &m.walls[0]);
        assert!((top(&o, outer) - 0.88).abs() < 1e-9);
        assert!(check(&m, &o).is_ok());
    }

    #[test]
    fn a_low_sill_a_door_and_a_wide_box_are_refused() {
        let (_m, w) = house();
        let mut low = window(w, 5.0);
        low.sill = 0.1;
        low.window_box = Some(WindowBox::default());
        assert!(check(&_m, &low).is_err(), "the box would stand below the floor");
        let mut door = Opening { host: w, kind: OpeningKind::Door, window_box: Some(WindowBox::default()), ..Opening::default() };
        door.sill = 0.0;
        assert!(check(&_m, &door).is_err(), "a door takes no box");
        let mut wide = window(w, 1.0);
        wide.window_box = Some(WindowBox { width: Some(2.4), ..Default::default() });
        let err = check(&_m, &wide).expect_err("past the wall's start");
        assert!(err.contains("past the start of the wall"), "{err}");
    }
}
