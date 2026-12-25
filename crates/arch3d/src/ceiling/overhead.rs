//! Ceiling clipping by rooms above (phase 16): the floor above caps a piece, and an Open Below
//! room above opens the room's ceiling and lets the upper room's own ceiling show through.

use cadcraft_arch::ceiling::overhead::{Overhead, overhead_in};
use cadcraft_arch::poly::point_segment_dist;
use cadcraft_geom::Vec2;

use super::CeilingIn;
use crate::planar::{Piece, PlaneZ, area, centroid, split_by_level, split_by_rings};

/// The least distance between two outlines for one to be a hole of the other, in metres.
const HOLE_GAP: f64 = 1e-4;

/// Whether every corner of either ring is [`HOLE_GAP`] away from the other ring.
fn apart(a: &[Vec2], b: &[Vec2]) -> bool {
    let clear = |ps: &[Vec2], ring: &[Vec2]| {
        ps.iter().all(|p| ring.iter().zip(ring.iter().cycle().skip(1)).all(|(q, r)| point_segment_dist(*p, *q, *r) > HOLE_GAP))
    };
    clear(a, b) && clear(b, a)
}

/// `piece` with the Open Below rooms cut out as holes, when all that happened to it is that those
/// rooms, whole and apart, opened it (`removed` is the area the cells lost). One solid with holes
/// has no joints between cells for the edge drawing to show. `None` leaves the cells.
fn with_holes(i: &CeilingIn, piece: &Piece, removed: f64) -> Option<Piece> {
    let open: Vec<&Vec<Vec2>> = i.above.iter().filter(|r| r.open && r.holes.is_empty()).map(|r| &r.polygon).collect();
    let inside: Vec<Vec<Vec2>> = open.into_iter().filter(|r| r.iter().any(|p| cadcraft_geom::point_in_polygon(&piece.outer, *p))).cloned().collect();
    let sum: f64 = inside.iter().map(|r| area(r).abs()).sum();
    if inside.is_empty() || !sum.is_finite() || (sum - removed).abs() > 1e-6 * sum.max(1.0) {
        return None;
    }
    let mut rings: Vec<&Vec<Vec2>> = std::iter::once(&piece.outer).chain(&piece.holes).collect();
    for r in &inside {
        if !rings.iter().all(|other| apart(r, other)) {
            return None;
        }
        rings.push(r);
    }
    let holes = piece.holes.iter().cloned().chain(inside.iter().cloned()).collect();
    Some(Piece::new(piece.outer.clone(), holes, piece.plane))
}

/// Clip a room's rough ceiling against the rooms above it.
pub(crate) fn apply(i: &CeilingIn, pieces: Vec<Piece>) -> Vec<Piece> {
    if i.above.is_empty() {
        return pieces;
    }
    let rings: Vec<Vec<Vec2>> = i.above.iter().flat_map(|room| std::iter::once(room.polygon.clone()).chain(room.holes.iter().cloned())).collect();
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let cells = split_by_rings(&piece.outer, &piece.holes, &rings);
        if cells.is_empty() {
            out.push(piece);
            continue;
        }
        let mut kept = Vec::new();
        let mut changed = false;
        // Whether a cell got another height, and the area of the cells an Open Below room opened.
        let (mut lowered, mut removed) = (false, 0.0);
        for (cell, _) in cells {
            let Some(c) = centroid(&cell) else {
                kept.push(Piece::new(cell, Vec::new(), piece.plane));
                continue;
            };
            match overhead_in(&i.above, c) {
                Overhead::Clear => kept.push(Piece::new(cell, Vec::new(), piece.plane)),
                Overhead::Floor { underside, .. } => {
                    if piece.plane.is_flat() {
                        let z = piece.plane.c.min(underside);
                        if (z - piece.plane.c).abs() > 1e-12 {
                            kept.push(Piece::new(cell, Vec::new(), PlaneZ::flat(z)));
                            changed = true;
                            lowered = true;
                        } else {
                            kept.push(Piece::new(cell, Vec::new(), piece.plane));
                        }
                    } else {
                        let (below, above) = split_by_level(&cell, piece.plane, underside);
                        if above.is_empty() {
                            kept.push(Piece::new(cell, Vec::new(), piece.plane));
                        } else {
                            if !below.is_empty() {
                                kept.push(Piece::new(below, Vec::new(), piece.plane));
                            }
                            kept.push(Piece::new(above, Vec::new(), PlaneZ::flat(underside)));
                            changed = true;
                            lowered = true;
                        }
                    }
                }
                Overhead::Open { .. } => {
                    removed += area(&cell).abs();
                    changed = true;
                }
            }
        }
        if let Some(whole) = (changed && !lowered).then(|| with_holes(i, &piece, removed)).flatten() {
            out.push(whole);
        } else if changed {
            out.extend(kept);
        } else {
            out.push(piece);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::ceiling::overhead::AboveRoom;
    use cadcraft_doc::ArchId;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
        vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
    }

    fn under(rooms: &[(Vec<Vec2>, bool)]) -> Vec<Piece> {
        let above = rooms.iter().enumerate().map(|(n, (polygon, open))| AboveRoom {
            room: ArchId(n as u32),
            level: 1,
            elevation: 3.0,
            underside: 2.7,
            polygon: polygon.clone(),
            open: *open,
            ..Default::default()
        });
        let i = CeilingIn { above: above.collect(), ..CeilingIn::default() };
        apply(&i, vec![Piece::new(rect(0.0, 0.0, 10.0, 8.0), Vec::new(), PlaneZ::flat(2.4))])
    }

    fn covered(pieces: &[Piece]) -> f64 {
        pieces.iter().map(|p| area(&p.outer).abs() - p.holes.iter().map(|h| area(h).abs()).sum::<f64>()).sum()
    }

    #[test]
    fn a_stairwell_is_a_hole_in_one_ceiling_not_a_cut_across_it() {
        // Two wells, one of them a ring segment as a curved flight leaves it.
        let arc = |r: f64, i: u32| Vec2::new(5.0, 5.0) + Vec2::from_angle(f64::from(i) * 0.1) * r;
        let curved: Vec<Vec2> = (0..=15).map(|i| arc(2.5, i)).chain((0..=15).rev().map(|i| arc(1.5, i))).collect();
        let pieces = under(&[(rect(1.0, 1.0, 4.0, 2.0), true), (curved.clone(), true)]);
        assert_eq!((pieces.len(), pieces[0].holes.len()), (1, 2));
        assert!((covered(&pieces) - (80.0 - 3.0 - area(&curved).abs())).abs() < 1e-9);
    }

    #[test]
    fn wells_that_touch_an_edge_or_each_other_still_open_their_area() {
        // Touching the ceiling's own edge, it is a notch and not a hole.
        let notch = under(&[(rect(0.0, 1.0, 4.0, 2.0), true)]);
        assert!(notch.len() > 1 && notch.iter().all(|p| p.holes.is_empty()));
        assert!((covered(&notch) - 76.0).abs() < 1e-6);
        // Reaching past the edge, only the part inside is open.
        assert!((covered(&under(&[(rect(-2.0, 1.0, 4.0, 2.0), true)])) - 76.0).abs() < 1e-6);
        // Two wells sharing a side.
        assert!((covered(&under(&[(rect(1.0, 1.0, 4.0, 2.0), true), (rect(4.0, 1.0, 6.0, 2.0), true)])) - 75.0).abs() < 1e-6);
    }
}
