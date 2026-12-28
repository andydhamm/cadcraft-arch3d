//! How high a wall stands: the span of its level, and the line of its top under a roof.

use cadcraft_doc::arch::{ArchModel, PlanePart, RoofPlane, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::ceiling::underside_z_of;
use crate::roof::{Footprint, FootprintEdge};

/// A wall ends this far under the top of a roof it reaches into (metres).
const UNDER_THE_TOP: f64 = 5e-3;

/// How far beside a place the heights on both sides of a step are taken, and the least step (metres).
const STEP_PROBE: f64 = 1e-4;
const STEP: f64 = 0.01;

/// The vertical span `(base, top)` for a wall, derived from its level.
///
/// `base` is the level's `elevation`, also for a wall that reaches down to a sunken floor beside it
/// ([`crate::floor::wall_drops`]); `top` is `base + (ceiling_height if
/// `to_ceiling` else `height)`. Returns `None` when the span is degenerate
/// (non-finite, or `top <= base`): such walls are skipped.
pub fn wall_span(model: &ArchModel, w: &Wall) -> Option<(f64, f64)> {
    // A retaining wall on a terrain follows the ground on each side (phase 9).
    if w.retaining
        && let Some(span) = crate::terrain::retaining::retaining_span(model, w)
    {
        if !span.0.is_finite() || !span.1.is_finite() || span.1 <= span.0 {
            return None;
        }
        return Some(span);
    }
    let level = model.levels.iter().rev().find(|l| l.index == w.base_level).or(model.levels.last());
    let base = level.map(|l| l.elevation).unwrap_or(0.0);
    let h = if w.to_ceiling { level.map(|l| l.ceiling_height).unwrap_or(w.height) } else { w.height };
    // A spanning wall is one solid from its base level's floor to its top level's ceiling.
    let mut top = match w.top_level.and_then(|t| model.levels.iter().rev().find(|l| l.index == t)) {
        Some(t) => {
            if t.index != w.base_level && t.elevation <= base {
                return None;
            }
            t.elevation + t.ceiling_height
        }
        None => base + h,
    };
    if let Some(c) = crate::ceiling::overhead::wall_top_clip(model, w) {
        top = top.min(c);
    }
    if !base.is_finite() || !top.is_finite() || top <= base {
        return None;
    }
    Some((base, top))
}

/// Whether `w` counts as standing on `level` for the roof: it starts there, or spans up to that
/// level's ceiling.
pub fn wall_reaches_level(w: &Wall, level: u32) -> bool {
    w.base_level == level || w.top_level == Some(level)
}

/// `points` (sorted by `u`) as the top of a wall `len` long: from end to end, without the points that
/// lie on the line between their neighbours. A short end no roof covers keeps the height nearest to it.
fn whole_top(points: &[Vec2], len: f64) -> Vec<Vec2> {
    let start = points.first().filter(|p| p.x > 1e-9).map(|p| Vec2::new(0.0, p.y));
    let end = points.last().filter(|p| p.x < len - 1e-9).map(|p| Vec2::new(len, p.y));
    let mut result: Vec<Vec2> = Vec::new();
    for p in start.iter().chain(points).chain(end.iter()) {
        while let [.., a, b] = result.as_slice() {
            // The middle point goes, never the new one: that one may be the wall's far end.
            let along = *p - *a;
            let off = along.cross(*b - *a).abs() / along.len().max(1e-12);
            if off >= 1e-7 {
                break;
            }
            result.pop();
        }
        result.push(*p);
    }
    result
}

/// The wall's top polyline in wall-local coords `(u, v)`, `u` from `wall.start`
/// along `wall.end - wall.start`, `v = z - base`. `None` when no roof plane covers it.
pub fn roof_top_polyline(model: &ArchModel, wall: &Wall, base: f64, top: f64) -> Option<Vec<Vec2>> {
    if model.roofs.is_empty() {
        return None;
    }
    let straight = crate::roof_parts::straight(model);
    roof_top_polyline_in(&straight, crate::roof::level_footprint(model, wall.base_level).as_ref(), wall, base, top)
}

/// [`roof_top_polyline`] with the outer footprint of the wall's level already made (`fp`), so a
/// scene build makes it once per level instead of once per wall. The roofs of `model` are in straight
/// planes ([`crate::roof_parts::straight`]).
pub fn roof_top_polyline_in(model: &ArchModel, fp: Option<&Footprint>, wall: &Wall, base: f64, top: f64) -> Option<Vec<Vec2>> {
    if model.roofs.is_empty() {
        return None;
    }
    let fp = fp?;
    let edges: Vec<_> = fp.edges.iter().filter(|e| e.wall == wall.id).collect();
    if edges.is_empty() {
        return None;
    }

    let dx = wall.end.x - wall.start.x;
    let dy = wall.end.y - wall.start.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 || !len.is_finite() {
        return None;
    }
    let dir = Vec2::new(dx / len, dy / len);

    let out = outward_direction(model, wall, &edges)?;
    // One slope over the whole building rises towards the outside of its high wall: there the outer
    // face says how high the wall goes, and the wall's inner edge ends inside the roof's thickness,
    // or just under its top where the roof is too thin for that.
    let single = |plane: &RoofPlane| matches!(plane.part, PlanePart::Shed | PlanePart::Deck);

    // Sample both wall faces and keep the lowest covering roof underside. At an
    // eave, the outer face remains at eave height, preventing the higher roof
    // over the inner face from stretching the wall into the roof.
    let height = |u: f64| -> Option<f64> {
        let mut z_best = f64::INFINITY;
        let mut covered = false;
        for side in [-1.0, 1.0] {
            let p = wall.start + dir * u + out * (wall.thickness / 2.0) * side;
            let planes = |made: bool| {
                let roofs = model.roofs.iter().filter(move |r| wall_reaches_level(wall, r.level) && !(made && r.manual));
                roofs.flat_map(|r| &r.planes)
            };
            let mut over: Vec<(&RoofPlane, f64)> = planes(false).filter_map(|q| Some((q, covering_underside(q, p)?))).collect();
            if over.is_empty() {
                // The edge of an automatic roof beside a higher storey can lie as far off the wall's face as corners in
                // line do.
                over = planes(true).filter(|q| q.is_covering() && at_border(&q.ring, p)).filter_map(|q| Some((q, underside_z_of(q, p)?))).collect();
            }
            for (plane, z) in over {
                let inside = if side < 0.0 && single(plane) { plane.thickness * plane.slope.hypot(1.0) - UNDER_THE_TOP } else { 0.0 };
                z_best = z_best.min(z + inside.max(0.0));
                covered = covered || side > 0.0 || !single(plane);
            }
        }
        (covered && z_best.is_finite()).then_some(z_best - base)
    };
    // The height just beside `u`, carried on to it.
    let beside = |u: f64, step: f64| {
        let (near, far) = (u + step, u + 2.0 * step);
        if !(0.0..=len).contains(&far) {
            return None;
        }
        let (near, far) = (height(near)?, height(far)?);
        // Another step between the two is not a slope to carry on.
        Some(if (near - far).abs() > STEP { near } else { 2.0 * near - far })
    };
    let stations = top_stations(model, wall, (dir, out), len);
    // Where no roof lies over a stretch longer than the wall is thick, as under a higher storey or past the end of a
    // roof, the wall keeps its own height. Over a gap between two slopes it runs straight on.
    let mut open = Vec::new();
    for (a, b) in stations.iter().zip(stations.iter().skip(1)) {
        open.push(b - a > wall.thickness && height((a + b) / 2.0).is_none());
    }
    let first = open.iter().position(|o| !o).unwrap_or(0);
    let last = open.iter().rposition(|o| !o).unwrap_or(0);
    let storeys = std::cell::OnceCell::new();
    for (i, o) in open.iter_mut().enumerate().filter(|(i, o)| **o && (first..last).contains(i)) {
        let mid = stations.get(i).zip(stations.get(i + 1)).map(|(a, b)| wall.start + dir * ((a + b) / 2.0));
        let over: &Vec<Footprint> = storeys.get_or_init(|| crate::roof_storeys::outlines_over(model, wall.base_level));
        *o = mid.is_some_and(|p| over.iter().any(|fp| point_in_polygon(&fp.outer, p)));
    }
    let bare = |i: Option<usize>| i.and_then(|i| open.get(i)).copied().unwrap_or(false);
    let own = top - base;
    let mut points: Vec<Vec2> = Vec::new();
    for (i, u) in stations.iter().copied().enumerate() {
        let (before, after) = (bare(i.checked_sub(1)), bare(Some(i)));
        let Some(v) = height(u) else {
            if before || after {
                points.push(Vec2::new(u, own));
            }
            continue;
        };
        if before {
            points.push(Vec2::new(u, own));
        }
        // Where a high plane ends over a low one the wall's top has a step.
        match (beside(u, -STEP_PROBE), beside(u, STEP_PROBE)) {
            (Some(left), Some(right)) if (left - right).abs() > STEP => points.extend([Vec2::new(u, left), Vec2::new(u, right)]),
            _ => points.push(Vec2::new(u, v)),
        }
        if after {
            points.push(Vec2::new(u, own));
        }
    }
    if points.is_empty() {
        return None;
    }

    let result = whole_top(&points, len);

    // Return `None` if the top is unchanged (eave wall).
    let top_v = top - base;
    if result.iter().any(|p| (p.y - top_v).abs() > 1e-9) { Some(result) } else { None }
}

/// The unit normal of the wall towards its outer side: towards the middle of its footprint
/// `edges`, or towards the roof's middle when the edges lie on the wall's own centre line.
pub fn outward_direction(model: &ArchModel, wall: &Wall, edges: &[&FootprintEdge]) -> Option<Vec2> {
    // Midpoint of the footprint edges: average of all `a`/`b` points.
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    for e in edges {
        sum_x += e.a.x + e.b.x;
        sum_y += e.a.y + e.b.y;
    }
    let edge_mid = Vec2::new(sum_x / (edges.len() as f64 * 2.0), sum_y / (edges.len() as f64 * 2.0));
    let wall_mid = Vec2::new((wall.start.x + wall.end.x) / 2.0, (wall.start.y + wall.end.y) / 2.0);
    let mut out_vec = edge_mid - wall_mid;
    let mut out_len = (out_vec.x * out_vec.x + out_vec.y * out_vec.y).sqrt();
    if out_len < 1e-9 {
        let mut roof_center = Vec2::ZERO;
        let mut count = 0usize;
        for roof in &model.roofs {
            if !wall_reaches_level(wall, roof.level) {
                continue;
            }
            for plane in &roof.planes {
                for q in &plane.ring {
                    roof_center += *q;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return None;
        }
        let roof_center = roof_center / count as f64;
        out_vec = roof_center - wall_mid;
        out_len = (out_vec.x * out_vec.x + out_vec.y * out_vec.y).sqrt();
        if out_len < 1e-9 {
            return None;
        }
    }
    // The footprint's edge can be off the middle of its wall along it, at a corner that turns inwards: only the
    // side it lies on counts.
    let normal = (wall.end - wall.start).normalized().perp();
    let side = normal.dot(out_vec);
    if side.abs() < 1e-9 * out_len {
        return Some(out_vec / out_len);
    }
    Some(if side > 0.0 { normal } else { -normal })
}

/// The distances along the wall where its top can change: both ends and every roof plane corner
/// projected onto the wall, sorted and distinct.
fn top_stations(model: &ArchModel, wall: &Wall, (dir, out): (Vec2, Vec2), len: f64) -> Vec<f64> {
    // Candidate `u` values: 0, len, and each roof plane ring vertex projected.
    let mut us: Vec<f64> = vec![0.0, len];
    for roof in &model.roofs {
        if !wall_reaches_level(wall, roof.level) {
            continue;
        }
        for plane in &roof.planes {
            for q in &plane.ring {
                let u = (*q - wall.start).dot(dir);
                let u = u.clamp(0.0, len);
                if u.is_finite() {
                    us.push(u);
                }
            }
        }
        // The border of a plane can cross the wall's faces away from every corner: the small slope of a half
        // hip, a hip over a corner that turns inwards, a ridge that runs askew.
        for side in [-0.5, 0.5] {
            let face = wall.start + out * (wall.thickness * side);
            let rings = roof.planes.iter().filter(|p| p.is_covering());
            us.extend(rings.flat_map(|p| face_crossings(&p.ring, face, dir)).filter(|u| (0.0..=len).contains(u)));
        }
    }
    us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut unique_us: Vec<f64> = Vec::new();
    for &u in &us {
        if unique_us.last().map_or(true, |&last| (u - last).abs() >= 1e-9) {
            unique_us.push(u);
        }
    }
    unique_us
}

/// How far along the line from `at` in direction `dir` the edges of `ring` cross it.
pub(crate) fn face_crossings(ring: &[Vec2], at: Vec2, dir: Vec2) -> Vec<f64> {
    let off = |p: Vec2| dir.cross(p - at);
    let edges = ring.iter().zip(ring.iter().cycle().skip(1));
    edges
        .filter_map(|(p, q)| {
            let (a, b) = (off(*p), off(*q));
            ((a > 0.0) != (b > 0.0)).then(|| (*p + (*q - *p) * (a / (a - b)) - at).dot(dir))
        })
        .collect()
}

/// The height of the roof plane's underside over `p`, or `None` when the plane does not cover `p`.
pub(crate) fn covering_underside(plane: &RoofPlane, p: Vec2) -> Option<f64> {
    let a = Vec2::new(plane.base_edge[0], plane.base_edge[1]);
    let b = Vec2::new(plane.base_edge[2], plane.base_edge[3]);
    let edge_len = ((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt();
    if edge_len < 1e-12 || plane.ring.len() < 3 || !ring_covers(&plane.ring, p) {
        return None;
    }
    if plane.part != PlanePart::Slope || plane.profile.is_some() {
        return underside_z_of(plane, p);
    }
    // A plane drawn by hand can have its base edge either way round. The slope goes on past the ends of its
    // eave, beside a corner that turns inwards: the distance is from the line.
    let off = (b - a).cross(p - a).abs() / edge_len;
    let z_plane = underside_z_of(plane, a)? + plane.slope * off;
    z_plane.is_finite().then_some(z_plane)
}

/// Whether `p` is inside `ring` (three points or more), just outside it (it is inside after a nudge
/// towards the middle) or on its border.
fn ring_covers(ring: &[Vec2], p: Vec2) -> bool {
    if point_in_polygon(ring, p) {
        return true;
    }
    let mut cx = 0.0;
    let mut cy = 0.0;
    for q in ring {
        cx += q.x;
        cy += q.y;
    }
    let c = Vec2::new(cx / ring.len() as f64, cy / ring.len() as f64);
    let to_c = c - p;
    let to_c_len = (to_c.x * to_c.x + to_c.y * to_c.y).sqrt();
    if to_c_len >= 1e-12 {
        let nudged = p + to_c / to_c_len * 1e-6;
        if point_in_polygon(ring, nudged) {
            return true;
        }
    }
    ring.windows(2).any(|w| on_segment(p, w[0], w[1])) || on_segment(p, ring[0], ring[ring.len() - 1])
}

/// Whether `p` is no further from the border of `ring` than the corners of two walls in line can be.
fn at_border(ring: &[Vec2], p: Vec2) -> bool {
    let edges = ring.iter().zip(ring.iter().cycle().skip(1));
    edges.into_iter().any(|(a, b)| crate::poly::point_segment_dist(p, *a, *b) <= crate::roof_cut::IN_LINE)
}

/// Whether `p` lies on the segment `a`-`b` (never on one without a length).
fn on_segment(p: Vec2, a: Vec2, b: Vec2) -> bool {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-12 {
        return false;
    }
    let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq;
    let t = t.clamp(0.0, 1.0);
    let closest = Vec2::new(a.x + t * dx, a.y + t * dy);
    let d2 = (p.x - closest.x) * (p.x - closest.x) + (p.y - closest.y) * (p.y - closest.y);
    d2 <= 1e-12
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Several roof corners along a straight top: the top still reaches the wall's far end.
    #[test]
    fn a_straight_top_keeps_the_far_end() {
        let at = |x: f64, y: f64| Vec2::new(x, y);
        let level = [at(0.0, 3.6), at(0.05, 3.6), at(4.0, 3.6), at(9.0, 3.6), at(16.4, 3.6)];
        assert_eq!(whole_top(&level, 16.4), vec![at(0.0, 3.6), at(16.4, 3.6)]);
        let hip = [at(0.0, 2.4), at(2.0, 3.4), at(4.0, 4.4), at(6.0, 3.4), at(8.0, 2.4)];
        assert_eq!(whole_top(&hip, 8.0), vec![at(0.0, 2.4), at(4.0, 4.4), at(8.0, 2.4)]);
        // Ends no roof covers.
        assert_eq!(whole_top(&[at(1.0, 3.0), at(5.0, 3.0)], 8.0), vec![at(0.0, 3.0), at(8.0, 3.0)]);
    }
}
