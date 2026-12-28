//! Walls with an overhang or an eave height of their own.
//!
//! Every slope is fixed by its wall: the height of the eave over the wall's outer face and the pitch. The skeleton
//! wants all edges at one height, so each edge is first carried out along its own slope to the lowest eave line of
//! the roof. The planes over that wider outline are the roof's, and are then trimmed to the overhangs asked for.

use crate::roof::{Footprint, FootprintEdge, RoofError, geometry_with, outset_footprint, planes_over};
use crate::roof_cut::{self, Piece, Spread};
use crate::roof_shape::{Shaped, clean, elevation, plane_edges, shared};
use cadcraft_doc::arch::PlanePart;
use cadcraft_doc::{ArchId, ArchModel, Roof, RoofPlane};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2};

/// Lengths this close are one (metres).
const SAME: f64 = 1e-9;
/// How far an edge may be carried out to the lowest eave line (metres).
const FARTHEST: f64 = 200.0;

fn usable(v: Option<f64>) -> Option<f64> {
    v.filter(|v| v.is_finite() && *v >= 0.0)
}

/// How far the roof reaches past the wall of `edge`: not at all where a higher storey stands on it.
pub(crate) fn past(model: &ArchModel, roof: &Roof, edge: &FootprintEdge) -> f64 {
    if edge.against { 0.0 } else { overhang_at(model, roof, edge.wall) }
}

/// How far the roof reaches past `wall`.
pub(crate) fn overhang_at(model: &ArchModel, roof: &Roof, wall: ArchId) -> f64 {
    model.wall(wall).and_then(|w| usable(w.roof_overhang)).unwrap_or(roof.overhang).max(0.0)
}

/// Height of the eave on `wall`.
pub(crate) fn eave_at(model: &ArchModel, level: u32, wall: ArchId) -> f64 {
    elevation(model, level) + model.wall(wall).map_or(2.7, |w| usable(w.eave_height).unwrap_or(w.height))
}

/// Whether a wall round `fp` has an overhang or an eave height that is not the one it would have anyway.
pub(crate) fn has_own(model: &ArchModel, roof: &Roof, fp: &Footprint) -> bool {
    fp.edges.iter().filter(|e| !e.against).filter_map(|e| model.wall(e.wall)).any(|w| {
        let differs = |own: Option<f64>, usual: f64| usable(own).is_some_and(|v| (v - usual).abs() > SAME);
        differs(w.roof_overhang, roof.overhang) || differs(w.eave_height, w.height)
    })
}

/// `model` with the walls' own overhangs and eave heights left out.
pub(crate) fn without_own(model: &ArchModel) -> ArchModel {
    let mut plain = model.clone();
    for w in &mut plain.walls {
        (w.roof_overhang, w.eave_height) = (None, None);
    }
    plain
}

const NO_FIT: RoofError = RoofError::Shape("the walls' own overhangs and eave heights do not fit one roof");

/// `fp` moved out by each wall's overhang.
pub(crate) fn outline(model: &ArchModel, roof: &Roof, fp: &Footprint) -> Result<Footprint, RoofError> {
    let over: Vec<f64> = fp.edges.iter().map(|e| past(model, roof, e)).collect();
    if fp.meets_storey() {
        return roof_cut::moved(fp, &over).map(|l| l.fp).ok_or(NO_FIT);
    }
    match over.first() {
        Some(first) if over.iter().all(|o| (o - first).abs() <= SAME) => outset_footprint(fp, *first),
        _ => moved_out(fp, &over).map(|l| l.fp),
    }
}

/// `fp`, which no storey stands beside, with edge `i` moved out by `by[i]`.
fn moved_out(fp: &Footprint, by: &[f64]) -> Result<Spread, RoofError> {
    let outer = crate::poly::offset_polygon(&fp.outer, by, true).ok_or(NO_FIT)?;
    Ok(Spread::plain(Footprint::of(outer, fp.edges.iter().map(|e| e.wall))))
}

/// The planes and edges over `fp` with the slope over each edge in `slopes` (infinite for a gable).
pub(crate) fn build(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint, slopes: &[f64]) -> Result<Shaped, RoofError> {
    let over: Vec<f64> = fp.edges.iter().map(|e| past(model, roof, e)).collect();
    let eaves: Vec<f64> = fp.edges.iter().map(|e| eave_at(model, level, e.wall)).collect();
    // Where each slope's own eave line lies, and the lowest of them.
    let lines: Vec<f64> = eaves.iter().zip(slopes).zip(&over).map(|((z, s), o)| if s.is_finite() { z - s * o } else { f64::INFINITY }).collect();
    let lowest = lines.iter().copied().fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() {
        return Err(RoofError::Degenerate);
    }
    let mut by = Vec::with_capacity(over.len());
    for ((line, slope), over) in lines.iter().zip(slopes).zip(&over) {
        let drop = if line.is_finite() { line - lowest } else { 0.0 };
        let more = if drop <= SAME { 0.0 } else { drop / slope };
        if !(more <= FARTHEST) {
            return Err(RoofError::Shape("a flat roof end cannot meet a lower eave: give that wall a pitch"));
        }
        by.push(over + more);
    }
    let (wide, real) = if fp.meets_storey() {
        roof_cut::widened(fp, &by).zip(roof_cut::moved(fp, &over)).ok_or(NO_FIT)?
    } else {
        (moved_out(fp, &by)?, moved_out(fp, &over)?)
    };

    let flush = Roof { overhang: 0.0, ..roof.clone() };
    let slope_of = |k: usize| if wide.fp.edges.get(k).is_some_and(|e| e.against) { None } else { slopes.get(*wide.from.get(k)?).copied() };
    let at = |outline: &Footprint| -> Vec<f64> {
        if outline.edges.len() == wide.fp.edges.len() {
            return (0..wide.fp.edges.len()).map(|k| slope_of(k).unwrap_or(f64::INFINITY)).collect();
        }
        let of = |wall: ArchId| fp.edges.iter().zip(slopes).find(|(e, _)| e.wall == wall && !e.against).map_or(roof.slope(), |(_, s)| *s);
        outline.edges.iter().map(|e| if e.against { f64::INFINITY } else { of(e.wall) }).collect()
    };
    let geom = geometry_with(model, level, &flush, wide.fp.clone(), &at)?;
    if !fp.meets_storey() {
        return cut_to(&real.fp, &wide.fp, planes_over(&geom, &flush)?, (&over, &eaves));
    }
    let mut pieces = Vec::new();
    for (_, plane) in planes_over(&geom, &flush)? {
        let start = Vec2::new(plane.base_edge[0], plane.base_edge[1]);
        let nearest = (0..wide.fp.outer.len()).min_by(|a, b| gap(&wide.fp, *a, start).total_cmp(&gap(&wide.fp, *b, start)));
        let i = nearest.ok_or(RoofError::Degenerate)?;
        let of = *wide.from.get(i).ok_or(RoofError::Degenerate)?;
        let (over, eave_z) = over.get(of).copied().zip(eaves.get(of).copied()).ok_or(RoofError::Degenerate)?;
        let plane = RoofPlane { overhang: over, eave_z, part: PlanePart::Skirt, ..plane };
        let Some(edge) = wide.fp.edges.get(i).filter(|_| wide.turn.get(i) == Some(&true)) else {
            pieces.push(Piece { plane, of, turn: None });
            continue;
        };
        // The eave that turns a corner lies as far out as its slope was carried; the roof's own overhang is less.
        let up = (edge.b - edge.a).normalized().perp();
        let at = edge.a + up * by.get(of).copied().unwrap_or(over);
        let (p, q) = (at - up * over, at - up * over + (edge.b - edge.a));
        pieces.push(Piece { plane: RoofPlane { base_edge: [p.x, p.y, q.x, q.y], ..plane }, of, turn: Some((at, up)) });
    }
    let mut planes = Vec::new();
    for t in roof_cut::trimmed(pieces, &real.fp)? {
        // A slope that turns a corner has no eave of its own.
        let edge = real.along(t.of).filter(|_| t.turn.is_none());
        let base_edge = edge.map_or(t.plane.base_edge, |e| eave_line(e, &t.plane.ring));
        planes.push(RoofPlane { base_edge, ..t.plane });
    }
    if planes.is_empty() {
        return Err(RoofError::Degenerate);
    }
    let edges = plane_edges(&real.fp, &planes);
    Ok((planes, edges))
}

/// The planes made over the outline `wide`, whose edges have the overhangs `over` and the eave heights `eaves`, trimmed
/// to `real`.
fn cut_to(real: &Footprint, wide: &Footprint, made: Vec<(usize, RoofPlane)>, (over, eaves): (&[f64], &[f64])) -> Result<Shaped, RoofError> {
    let mut planes = Vec::new();
    for (_, plane) in made {
        let start = Vec2::new(plane.base_edge[0], plane.base_edge[1]);
        let nearest = (0..wide.outer.len()).min_by(|a, b| gap(wide, *a, start).total_cmp(&gap(wide, *b, start)));
        let i = nearest.ok_or(RoofError::Degenerate)?;
        let (Some(edge), Some(over), Some(eave)) = (real.edges.get(i), over.get(i), eaves.get(i)) else { return Err(RoofError::Degenerate) };
        for ring in trimmed(&plane.ring, &real.outer)? {
            planes.push(RoofPlane {
                base_edge: eave_line(edge, &ring),
                projected_area: crate::poly::ring_area(&ring),
                overhang: *over,
                eave_z: *eave,
                part: PlanePart::Skirt,
                ring,
                ..plane.clone()
            });
        }
    }
    if planes.is_empty() {
        return Err(RoofError::Degenerate);
    }
    let edges = plane_edges(real, &planes);
    Ok((planes, edges))
}

/// The parts of `ring` over `outline`.
fn trimmed(ring: &[Vec2], outline: &[Vec2]) -> Result<Vec<Vec<Vec2>>, RoofError> {
    let line = |r: &[Vec2]| [Polyline::from_points(r, true)];
    let parts = boolean_regions(&line(ring), &line(outline), BoolOp::Intersect).map_err(|_| RoofError::Skeleton)?;
    let rings = parts.iter().map(|p| clean(p.vertices.iter().map(|v| v.p).collect()));
    Ok(rings.filter(|r| crate::poly::ring_area(r) > 1e-6).map(|r| crate::poly::ensure_ccw(&r)).collect())
}

fn gap(outline: &Footprint, i: usize, p: Vec2) -> f64 {
    outline.outer.get(i).map_or(f64::INFINITY, |q| q.dist(p))
}

/// The stretch of the eave on `edge` that `ring` reaches, or all of it when a neighbour's slope takes the eave.
fn eave_line(edge: &FootprintEdge, ring: &[Vec2]) -> [f64; 4] {
    let dir = (edge.b - edge.a).normalized();
    let whole = [edge.a, edge.b];
    let on = shared(&whole, ring).filter(|(p, q)| (*q - *p).dot(dir) > 0.0);
    let span = on.map(|(p, q)| ((p - edge.a).dot(dir), (q - edge.a).dot(dir)));
    let (lo, hi) = span.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
    let (a, b) = if lo < hi { (edge.a + dir * lo, edge.a + dir * hi) } else { (edge.a, edge.b) };
    // On the ring's own corners where it has them.
    let own = |p: Vec2| ring.iter().copied().find(|q| q.near(p, 1e-6)).unwrap_or(p);
    let (a, b) = (own(a), own(b));
    [a.x, a.y, b.x, b.y]
}
