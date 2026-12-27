//! Walls that carry another storey: they end level under it, however high they are drawn and whatever roof leans on
//! them from the side.

use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

use super::Outline;
use super::meet::{Bounds, bounds, near};
use crate::boards::{Patch, between_lines};

/// The foot of a wall this far over that of another one is another storey's (m).
const OVER: f64 = 0.3;
/// How far a wall can reach into the storey over it and still be one that ends at its floor (m).
const INTO: f64 = 0.6;
/// The least stretch two walls run over one another, and that a wall has a height of its own for (m).
const STRETCH: f64 = 0.3;
/// A wall whose foot is this far over that of another one is not of a level beside it (m).
const STOREY: f64 = 1.5;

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

/// Whether a wall with its foot at `foot` belongs to the storey over a wall that stands over `base`..`top` and ends at
/// that storey's floor.
pub(super) fn stands_over((base, top): (f64, f64), foot: f64) -> bool {
    foot > base + STOREY && foot > top - INTO
}

/// The stretches of `own` on a wall `len` long as its top follows them: a gap or a rest too short for a height of its
/// own goes with what is beside it.
fn joined(mut own: Vec<Cap>, len: f64) -> Vec<Cap> {
    own.sort_by(|a, b| a.u.0.total_cmp(&b.u.0));
    let mut out: Vec<Cap> = Vec::with_capacity(own.len());
    for c in own {
        match out.last_mut().filter(|l| (l.z - c.z).abs() < 1e-6 && c.u.0 < l.u.1 + STRETCH) {
            Some(last) => last.u.1 = last.u.1.max(c.u.1),
            None => out.push(c),
        }
    }
    let least = STRETCH.min(len) - 1e-6;
    out.retain(|c| c.u.1.min(len) - c.u.0.max(0.0) >= least);
    for c in &mut out {
        if c.u.0 < STRETCH {
            c.u.0 = f64::NEG_INFINITY;
        }
        if c.u.1 > len - STRETCH {
            c.u.1 = f64::INFINITY;
        }
    }
    out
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

/// A straight wall, seen from above and by its height.
struct Line<'a> {
    wall: &'a Wall,
    start: Vec2,
    end: Vec2,
    /// Half its thickness.
    half: f64,
    dir: Vec2,
    len: f64,
    bounds: Bounds,
    /// Its foot and its top.
    z: (f64, f64),
}

impl<'a> Line<'a> {
    fn new(wall: &'a Wall, z: Option<(f64, f64)>) -> Option<Line<'a>> {
        let along = wall.end - wall.start;
        let len = along.len();
        let straight = !wall.divider && !wall.is_curved() && wall.start.is_finite() && wall.end.is_finite() && len > 1e-6;
        let (start, end, half) = (wall.start, wall.end, wall.thickness / 2.0);
        straight.then_some(Line { wall, start, end, half, dir: along / len, len, bounds: bounds(start, end, half), z: z? })
    }

    /// The stretch of it that the wall `o` of another level stands on.
    fn under(&self, o: &Line) -> Option<Cap> {
        let ((base, top), foot) = (self.z, o.z.0);
        if !(near(&self.bounds, &o.bounds) && foot > base + OVER && foot < top + INTO) {
            return None;
        }
        let (a, b) = (o.start - self.start, o.end - self.start);
        if [a, b].iter().any(|p| self.dir.cross(*p).abs() >= self.half + o.half) {
            return None;
        }
        let u = (a.dot(self.dir).min(b.dot(self.dir)), a.dot(self.dir).max(b.dot(self.dir)));
        let long = u.1.min(self.len) - u.0.max(0.0);
        (long > STRETCH).then(|| Cap { u: (u.0 - o.half, u.1 + o.half), z: foot.min(top) })
    }
}

/// Where walls carry another storey; `spans` are the heights of the walls of `model`, in their order, and `outline`
/// gives the footprint of a level.
pub(super) fn caps(model: &ArchModel, spans: &[Option<(f64, f64)>], outline: &mut impl FnMut(u32) -> Arc<Outline>) -> BTreeMap<ArchId, Vec<Cap>> {
    let mut out: BTreeMap<ArchId, Vec<Cap>> = BTreeMap::new();
    if model.walls.windows(2).all(|w| w[0].base_level == w[1].base_level) {
        return out;
    }
    let all: Vec<Line> = model.walls.iter().zip(spans).filter_map(|(w, s)| Line::new(w, *s)).collect();
    let mut by_level: BTreeMap<u32, Vec<Line>> = BTreeMap::new();
    all.into_iter().for_each(|l| by_level.entry(l.wall.base_level).or_default().push(l));
    let mut floors: Vec<(u32, f64)> = model.levels.iter().map(|l| (l.index, l.elevation)).collect();
    floors.retain(|(index, z)| z.is_finite() && by_level.contains_key(index));
    for l in by_level.values().flatten() {
        let (w, (base, top)) = (l.wall, l.z);
        let others = by_level.iter().filter(|(index, _)| **index != w.base_level).flat_map(|(_, on)| on);
        let mut own: Vec<Cap> = others.filter_map(|o| l.under(o)).collect();
        for (index, z) in floors.iter().filter(|(_, z)| *z > base + OVER && *z < top - 1e-6 && *z > top - INTO) {
            // On both its faces: a wall at a slant ends where neither of them is under it.
            let side = l.dir.perp() * (w.thickness / 2.0 - 0.01).max(0.0);
            for ring in &outline(*index).rings {
                let both = [side, -side].into_iter().flat_map(|s| inside(ring, w.start + s, w.end + s));
                own.extend(both.map(|u| Cap { u, z: *z }));
            }
        }
        let own = joined(own, l.len);
        if !own.is_empty() {
            out.entry(w.id).or_insert(own);
        }
    }
    out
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
    fn a_stretch_too_short_for_a_height_of_its_own_goes_with_what_is_beside_it() {
        let cap = |a: f64, b: f64| Cap { u: (a, b), z: 2.7 };
        let of = |list: &[Cap]| joined(list.to_vec(), 5.0).iter().map(|c| c.u).collect::<Vec<_>>();
        let (far, near) = (f64::INFINITY, f64::NEG_INFINITY);
        // The end of a wall beside the house, and one under it but for its end.
        assert_eq!(of(&[cap(0.0, 0.1)]), vec![]);
        assert_eq!(of(&[cap(0.2, 4.8)]), vec![(near, far)]);
        // Two pieces of one stretch, in any order, and two stretches.
        assert_eq!(of(&[cap(2.0, 4.0), cap(1.0, 1.8)]), vec![(1.0, 4.0)]);
        assert_eq!(of(&[cap(1.0, 2.0), cap(3.0, 4.0)]), vec![(1.0, 2.0), (3.0, 4.0)]);
        // All of a very short wall.
        assert_eq!(joined(vec![cap(-0.1, 0.3)], 0.2).len(), 1);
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
