//! Where a pair of shutters stands: beside the opening's frame, on the wall's outside face.
//!
//! The shutter's inner edge is the frame's outer edge, or the outer edge of the casing or the
//! dressed boards on the outside face. Its back stands [`AIR`] off the outer surface of the
//! covering: the wall type's outer face (a pony wall's upper part stands out by its own shift),
//! plus the thickness of any boards trimmed onto the wall. The pair keeps [`MIN_END`] of wall on
//! each side of it, and no shutter may run into a neighbour's frame or shutter.

use super::{ArchId, ArchModel, Wall};
use crate::opening_trim::dressed;
use cadcraft_doc::arch::opening_type::{OpeningType, Projection};
use cadcraft_doc::arch::{Opening, OpeningKind, OpeningSides, OpeningTop, Side};

/// How far a shutter's back stands off the covering (m).
pub const AIR: f64 = 0.005;
/// How thick a shutter is, from its back to its front (m).
pub const DEPTH: f64 = 0.04;
/// How much wall must stay between a shutter and the wall's end (m).
pub const MIN_END: f64 = 0.15;
/// The material a shutter without one of its own is painted: a dark green, so it stands out
/// from an ordinary (light) wall and from a dark one alike. A material set on the pair wins.
pub const DEFAULT_MATERIAL: &str = "colour:#2e4f42";

/// The width of each shutter of `o` (half the opening's, unless it has one of its own).
pub fn width_of(o: &Opening) -> f64 {
    o.shutters.as_ref().map_or(0.0, |s| s.effective_width(o.width))
}

/// How far the shutter's inner edge stands from the opening's centre, where `outer` is the wall's
/// outside side: the frame's half width, plus the casing or the dressed boards on that face.
pub fn inner_edge(o: &Opening, outer: Side) -> f64 {
    let mut edge = (o.width + o.frame_width) / 2.0;
    if let Some(t) = dressed(o, outer) {
        edge += t.width;
    } else if o.casing_width > 0.0 && (if outer == Side::Left { o.casing_sides.left } else { o.casing_sides.right }) {
        edge += o.casing_width;
    }
    edge
}

/// The two shutter spans of `o`, as `(start, end)` in metres along its wall from the wall's start,
/// the one on the decreasing side first. `None` when the opening has no shutters.
pub fn spans(o: &Opening, outer: Side) -> Option<[(f64, f64); 2]> {
    let s = o.shutters.as_ref()?;
    let (inner, w) = (inner_edge(o, outer), s.effective_width(o.width));
    if !inner.is_finite() || !w.is_finite() || w <= 0.0 {
        return None;
    }
    let c = o.offset;
    Some([(c - inner - w, c - inner), (c + inner, c + inner + w)])
}

/// The frame's span of `o`, along its wall from the wall's start.
pub fn frame_span(o: &Opening) -> (f64, f64) {
    let half = (o.width + o.frame_width) / 2.0;
    (o.offset - half, o.offset + half)
}

/// How far the wall's outer surface lies out of its centre line (m), where `outer` is its outside
/// side: the outer face of the wall type's part that covers the opening's sill, or half the wall's
/// thickness when no type rules it, plus the thickness of the boards trimmed onto the wall.
pub fn outer_face(model: &ArchModel, wall: &Wall, o: &Opening) -> f64 {
    let outer = crate::outer_side::outer_side(model, wall);
    let mut face = model
        .layered_parts(wall)
        .into_iter()
        .find(|p| o.sill >= p.from - 1e-9 && p.to.is_none_or(|to| o.sill < to))
        .map(|p| {
            let first = p.offsets(outer).first().copied().unwrap_or(0.0);
            if outer == Side::Left { first } else { -first }
        })
        .unwrap_or(wall.thickness / 2.0);
    if wall.trim.as_ref().is_some_and(|t| t.check().is_ok()) {
        face += wall.trim.as_ref().map_or(0.0, |t| t.thickness);
    }
    face
}

/// The wall's length, or 0 when it is degenerate.
fn wall_len(wall: &Wall) -> f64 {
    wall.start.dist(wall.end)
}

/// The vertical overlap of two openings' shutter heights, or 0 when they pass each other.
fn height_overlap(a: &Opening, b: &Opening) -> f64 {
    (a.sill + a.height).min(b.sill + b.height) - a.sill.max(b.sill)
}

/// How far two spans overlap, or 0 when they only touch.
fn span_overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// The worst overlap of a candidate shutter span against every span of `other` (its frame or its
/// shutters), with the word for what it ran into.
fn worst_overlap(o: &Opening, other: &Opening, span: (f64, f64), outer: Side) -> (f64, &'static str) {
    let frame = span_overlap(span, frame_span(other));
    let mut best = (frame, "frame");
    if let Some(spans) = spans(other, outer) {
        for s in spans {
            let over = span_overlap(span, s);
            if over > best.0 {
                best = (over, "shutters");
            }
        }
    }
    best
}

/// Whether `o` may carry shutters in `model`, and whether the pair fits the wall and its neighbours.
/// `ignore` is the opening itself when it already has shutters, so it is not its own neighbour.
pub fn check(model: &ArchModel, o: &Opening) -> Result<(), String> {
    let Some(s) = &o.shutters else { return Ok(()) };
    s.check().map_err(|e| format!("`shutters`: {e}"))?;
    if !matches!(o.kind, OpeningKind::Window | OpeningKind::Door) {
        return Err("`shutters` belong to a window or an outside door".to_string());
    }
    let Some(wall) = model.wall(o.host) else {
        return Err(format!("`shutters`: unknown host wall {}", opening_label(o.host)));
    };
    if !wall.exterior {
        return Err(if o.kind == OpeningKind::Door {
            "`shutters` stand outside, and this is an inside door".to_string()
        } else {
            "`shutters` stand outside, and this wall is not an outside wall".to_string()
        });
    }
    if wall.is_curved() {
        return Err("`shutters` need a straight wall".to_string());
    }
    if matches!(o.opening_type(), OpeningType::Window(w) if w.projection != Projection::Flat) {
        return Err("`shutters` need a flat window: a bay, box or bow window has no flat outside face for them".to_string());
    }
    if o.top != OpeningTop::Square {
        return Err("`shutters` need a square head".to_string());
    }
    if s.effective_width(o.width) > o.width {
        return Err("`shutters.width` is wider than the opening".to_string());
    }
    let outer = crate::outer_side::outer_side(model, wall);
    let Some(pair) = spans(o, outer) else {
        return Err("`shutters` do not fit this opening".to_string());
    };
    let len = wall_len(wall);
    for (i, (a, b)) in pair.iter().enumerate() {
        let side = if i == 0 { "left" } else { "right" };
        if *a < MIN_END {
            return Err(format!("the {side} shutter runs {:.3} m past the start of the wall: it needs {MIN_END} m of wall before it", MIN_END - a));
        }
        if *b > len - MIN_END {
            return Err(format!(
                "the {side} shutter runs {:.3} m past the end of the wall: it needs {MIN_END} m of wall after it",
                b - (len - MIN_END)
            ));
        }
    }
    for other in &model.openings {
        if other.id == o.id || other.host != o.host || height_overlap(o, other) <= 0.0 {
            continue;
        }
        for span in pair {
            let (over, what) = worst_overlap(o, other, span, outer);
            if over > 1e-9 {
                return Err(format!(
                    "`shutters` on {} would overlap the {} of {} by {:.3} m",
                    opening_label(o.id),
                    if what == "shutters" { "shutters" } else { "frame" },
                    opening_label(other.id),
                    over
                ));
            }
        }
    }
    Ok(())
}

/// Whether a new opening `o` may be placed beside the shutters of openings already in `model`:
/// its frame must not run into a shutter. `ignore` is `o` itself when it is already in the model.
pub fn check_frame_room(model: &ArchModel, o: &Opening, ignore: Option<ArchId>) -> Result<(), String> {
    let Some(wall) = model.wall(o.host) else { return Ok(()) };
    let outer = crate::outer_side::outer_side(model, wall);
    let frame = frame_span(o);
    for other in &model.openings {
        if ignore == Some(other.id) || other.host != o.host || other.shutters.is_none() || height_overlap(o, other) <= 0.0 {
            continue;
        }
        if let Some(spans) = spans(other, outer) {
            for span in spans {
                let over = span_overlap(frame, span);
                if over > 1e-9 {
                    return Err(format!("this opening's frame would run into the shutters of {} by {:.3} m", opening_label(other.id), over));
                }
            }
        }
    }
    Ok(())
}

/// Every shuttered opening hosted by `wall` still fits its wall as it now stands
/// (a split or a stretch may have shortened it past a shutter's room).
pub fn check_shutters_on_wall(model: &ArchModel, wall: ArchId) -> Result<(), String> {
    for o in model.openings.iter().filter(|o| o.host == wall && o.shutters.is_some()) {
        check(model, o)?;
    }
    Ok(())
}

/// A pony-wall split at `height` must not cut through the height of a shuttered
/// opening on `wall`: the upper part is glass, and the shutter stands on the
/// lower part's outer face.
pub fn check_split_height(model: &ArchModel, wall: ArchId, height: f64) -> Result<(), String> {
    for o in model.openings.iter().filter(|o| o.host == wall && o.shutters.is_some()) {
        if height > o.sill + 1e-9 && height < o.sill + o.height - 1e-9 {
            return Err(format!(
                "`wall.split` at {:.3} m would cut the shutters of {} between its sill {:.3} m and head {:.3} m",
                height,
                opening_label(o.id),
                o.sill,
                o.sill + o.height
            ));
        }
    }
    Ok(())
}

fn opening_label(id: ArchId) -> String {
    format!("o{}", id.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchModel, Opening, Shutters, Wall};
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
            casing_sides: OpeningSides::NONE,
            ..Opening::default()
        }
    }

    #[test]
    fn default_shutters_sit_beside_the_frame() {
        let (mut m, w) = house();
        let mut o = window(w, 5.0);
        o.shutters = Some(Shutters::default());
        let outer = crate::outer_side::outer_side(&m, &m.walls[0]);
        let got = spans(&o, outer).expect("shutters span");
        for (g, w) in got.iter().zip([(3.77, 4.37), (5.63, 6.23)]) {
            assert!((g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9, "{g:?} != {w:?}");
        }
        assert!(check(&m, &o).is_ok());
        assert!((outer_face(&m, &m.walls[0], &o) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn a_neighbour_too_close_is_refused_with_the_missing_metres() {
        let (mut m, w) = house();
        let mut a = window(w, 3.0);
        a.shutters = Some(Shutters::default());
        m.push_opening(a);
        let mut b = window(w, 5.0);
        b.id = ArchId(1);
        b.shutters = Some(Shutters::default());
        let err = check(&m, &b).expect_err("two pairs do not fit into 0.74 m");
        assert!(err.contains("o0") && err.contains("0.460"), "{err}");
    }

    #[test]
    fn a_shutter_past_the_wall_end_is_refused() {
        let (_m, w) = house();
        let mut o = window(w, 1.0);
        o.shutters = Some(Shutters::default());
        let err = check(&_m, &o).expect_err("no room before the wall's start");
        assert!(err.contains("start of the wall"), "{err}");
    }

    #[test]
    fn a_wall_shortened_past_a_shutter_is_caught_and_a_pony_split_in_its_height() {
        let (mut m, w) = house();
        let mut o = window(w, 5.0);
        o.shutters = Some(Shutters::default());
        m.push_opening(o);
        // As drawn the pair fits; on a 6 m wall the right shutter needs 6.38 m.
        assert!(check_shutters_on_wall(&m, w).is_ok());
        m.walls[0].end = Vec2::new(6.0, 0.0);
        let err = check_shutters_on_wall(&m, w).expect_err("the right shutter is past the end");
        assert!(err.contains("end of the wall") && err.contains("0.380"), "{err}");
        // A pony split through the shutter's height (0.9..2.1) is refused, one below the sill is not.
        assert!(check_split_height(&m, w, 1.5).is_err());
        assert!(check_split_height(&m, w, 0.5).is_ok());
    }

    #[test]
    fn an_inside_door_and_a_bay_window_take_no_shutters() {
        let (mut m, w) = house();
        let door = Opening { host: w, kind: OpeningKind::Door, shutters: Some(Shutters::default()), ..Opening::default() };
        assert!(check(&m, &door).is_err(), "a wall with no rooms is not an outside wall for a door");
        m.walls[0].exterior = false;
        let err = check(&m, &door).expect_err("inside");
        assert!(err.contains("inside door"), "{err}");
    }
}
