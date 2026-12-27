//! Walls that carry another storey: they end level under it, however high they are drawn and whatever roof leans on
//! them from the side.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::boards::{Patch, between_lines};

/// The foot of a wall this far over that of another one is another storey's (m).
const OVER: f64 = 0.3;
/// How far a wall can reach into the storey over it and still be one that ends at its floor (m).
const INTO: f64 = 0.6;
/// The least stretch two walls run over one another (m).
const STRETCH: f64 = 0.3;

/// A stretch of a wall another storey stands on: from and to along it, and the height it ends at there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cap {
    u: (f64, f64),
    z: f64,
}

/// The top of a wall that ends at `top`, at its lowest from `a` to `b`.
pub(super) fn lowest(caps: &[Cap], top: f64, (a, b): (f64, f64)) -> f64 {
    caps.iter().filter(|c| c.u.0 < b && c.u.1 > a).map(|c| c.z).fold(top, f64::min)
}

/// The stretches of the straight line from `a` to `b` inside `ring`, by the distance from `a`.
fn inside(ring: &[Vec2], a: Vec2, b: Vec2) -> Vec<(f64, f64)> {
    let len = a.dist(b);
    let dir = (b - a) / len;
    let mut at = vec![0.0, len];
    for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (d, e) = (dir.cross(*p - a), dir.cross(*q - a));
        if (d > 0.0) != (e > 0.0) {
            at.push((p.lerp(*q, d / (d - e)) - a).dot(dir).clamp(0.0, len));
        }
    }
    at.sort_by(f64::total_cmp);
    let within = |w: &[f64]| w[1] - w[0] > 1e-6 && point_in_polygon(ring, a + dir * ((w[0] + w[1]) / 2.0));
    at.windows(2).filter(|w| within(w)).map(|w| (w[0], w[1])).collect()
}

/// Where walls carry another storey; `spans` are the heights of the walls of `model`, in their order.
pub(super) fn caps(model: &ArchModel, spans: &[Option<(f64, f64)>]) -> BTreeMap<ArchId, Vec<Cap>> {
    let mut out: BTreeMap<ArchId, Vec<Cap>> = BTreeMap::new();
    if model.walls.windows(2).all(|w| w[0].base_level == w[1].base_level) {
        return out;
    }
    let straight = |w: &Wall| !w.divider && !w.is_curved() && w.start.is_finite() && w.end.is_finite() && w.start.dist(w.end) > 1e-6;
    let all: Vec<(&Wall, (f64, f64))> = model.walls.iter().zip(spans).filter_map(|(w, s)| Some((w, (*s)?))).filter(|(w, _)| straight(w)).collect();
    let mut floors: Vec<(u32, f64)> = model.levels.iter().map(|l| (l.index, l.elevation)).collect();
    floors.retain(|(index, z)| z.is_finite() && all.iter().any(|(w, _)| w.base_level == *index));
    let mut rings: BTreeMap<u32, Vec<Vec<Vec2>>> = BTreeMap::new();
    for (w, (base, top)) in &all {
        let mut own: Vec<Cap> = all.iter().filter_map(|(o, (foot, _))| on_it(w, (*base, *top), o, *foot)).collect();
        for (index, z) in floors.iter().filter(|(_, z)| *z > base + OVER && *z < top - 1e-6 && *z > top - INTO) {
            let round = |level: u32| crate::roof::outer_footprints(model, level).into_iter().map(|f| f.outer).collect();
            let rings = rings.entry(*index).or_insert_with(|| round(*index));
            own.extend(rings.iter().flat_map(|r| inside(r, w.start, w.end)).map(|u| Cap { u, z: *z }));
        }
        if !own.is_empty() {
            out.entry(w.id).or_insert(own);
        }
    }
    out
}

/// The stretch of `w`, standing over `base`..`top`, that the wall `o` with its foot at `foot` stands on.
fn on_it(w: &Wall, (base, top): (f64, f64), o: &Wall, foot: f64) -> Option<Cap> {
    if !(o.base_level != w.base_level && foot > base + OVER && foot < top + INTO) {
        return None;
    }
    let dir = (w.end - w.start).normalized();
    let (a, b) = (o.start - w.start, o.end - w.start);
    let beside = [a, b].iter().all(|p| dir.cross(*p).abs() < (w.thickness + o.thickness) / 2.0);
    let u = (a.dot(dir).min(b.dot(dir)), a.dot(dir).max(b.dot(dir)));
    let long = u.1.min(w.start.dist(w.end)) - u.0.max(0.0);
    let half = o.thickness / 2.0;
    (beside && long > STRETCH).then(|| Cap { u: (u.0 - half, u.1 + half), z: foot.min(top) })
}

/// The top of a wall `len` long over `base`..`top`: its height, and the line it follows where that is not level all
/// along (up from `base`); `roof` is its line under a roof.
pub(super) fn top_line(caps: &[Cap], (base, top): (f64, f64), len: f64, roof: Option<Vec<Vec2>>) -> (f64, Option<Vec<Vec2>>) {
    if caps.is_empty() {
        return (top, roof);
    }
    let line = roof.unwrap_or_else(|| vec![Vec2::new(0.0, top - base), Vec2::new(len, top - base)]);
    let ends = line.iter().map(|p| p.x).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let mut at: Vec<f64> = caps.iter().flat_map(|c| [c.u.0, c.u.1]).map(|u| u.clamp(ends.0, ends.1)).chain([ends.0, ends.1]).collect();
    at.sort_by(f64::total_cmp);
    let highest = line.iter().map(|p| p.y).fold(top - base, f64::max) + 1.0;
    let mut out: Vec<Vec2> = Vec::new();
    for (a, b) in at.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| b - a > 1e-6) {
        let z = lowest(caps, f64::INFINITY, (a + 1e-9, b - 1e-9));
        if z.is_finite() {
            out.extend([Vec2::new(a, z - base), Vec2::new(b, z - base)]);
        } else {
            let parts = between_lines(Patch::new(a, b, 0.0, highest), &[], &line);
            out.extend(parts.iter().flat_map(|s| [Vec2::new(s.u.0, s.top.0), Vec2::new(s.u.1, s.top.1)]));
        }
    }
    match out.first().map(|p| p.y) {
        Some(z) if out.iter().all(|p| (p.y - z).abs() < 1e-9) => (base + z, None),
        _ => (top, Some(out)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_inside_a_ring_from_one_side_to_the_other() {
        let ring = [(1.0, -1.0), (4.0, -1.0), (4.0, 1.0), (1.0, 1.0)].map(|(x, y)| Vec2::new(x, y));
        assert_eq!(inside(&ring, Vec2::ZERO, Vec2::new(10.0, 0.0)), vec![(1.0, 4.0)]);
        assert_eq!(inside(&ring, Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0)), vec![(0.0, 1.0)]);
        assert!(inside(&ring, Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0)).is_empty());
    }

    #[test]
    fn a_top_is_level_under_a_storey_and_follows_the_roof_beside_it() {
        let cap = Cap { u: (-0.1, 4.0), z: 2.7 };
        let roof = vec![Vec2::new(0.0, 3.0), Vec2::new(10.0, 4.0)];
        let (_, line) = top_line(&[cap], (0.0, 3.0), 10.0, Some(roof));
        assert_eq!(line, Some(vec![Vec2::new(0.0, 2.7), Vec2::new(4.0, 2.7), Vec2::new(4.0, 3.4), Vec2::new(10.0, 4.0)]));
        // All of it under the storey: level, with no line of its own.
        assert_eq!(top_line(&[Cap { u: (-0.1, 10.1), z: 2.7 }], (0.0, 3.0), 10.0, None), (2.7, None));
        assert_eq!((lowest(&[cap], 3.0, (3.0, 5.0)), lowest(&[cap], 3.0, (4.5, 5.0))), (2.7, 3.0));
    }
}
