//! Walls that carry another storey: they end level under the joists of its floor, however high they are drawn and
//! whatever roof leans on them from the side.

use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, ArchModel, Level, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

use super::Cut;
use super::floor::Under;
use super::meet::{Bounds, bounds, near};
use crate::boards::{Patch, between_lines};
use crate::roof::Footprint;

/// The foot of a wall this far over that of another one is another storey's (m).
pub(super) const OVER: f64 = 0.3;
/// How far a wall can reach into the storey over it and still be one that ends at its floor (m).
pub(super) const INTO: f64 = 0.6;
/// The least stretch two walls run over one another, and that a wall has a height of its own for (m).
const STRETCH: f64 = 0.3;
/// A wall whose foot is this far over that of another one is not of a level beside it (m).
const STOREY: f64 = 1.5;
/// How far under its ceiling a wall can end and still reach up to it, and how far under a floor at most (m).
const UP_TO: f64 = 0.05;
const NEAR: f64 = 1.0;

/// A stretch of a wall another storey stands on: from and to along it, and the height it ends at there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cap {
    u: (f64, f64),
    z: f64,
    /// The level of that storey.
    level: u32,
}

impl Cap {
    pub(super) fn new(u: (f64, f64), z: f64, level: u32) -> Cap {
        Cap { u, z, level }
    }

    pub(super) fn stretch(&self) -> (f64, f64) {
        self.u
    }

    pub(super) fn height(&self) -> f64 {
        self.z
    }

    /// Its height when it is over the stretch `u`.
    pub(super) fn over(&self, u: (f64, f64)) -> Option<f64> {
        (self.u.0 < u.1 - 0.02 && self.u.1 > u.0 + 0.02).then_some(self.z)
    }

    /// The stretch it is over when it is at the height `z`.
    pub(super) fn at(&self, z: f64, near: f64) -> Option<(f64, f64)> {
        ((self.z - z).abs() < near).then_some(self.u)
    }

    /// Leaves of `own` at every place the lowest.
    pub(super) fn part(own: &mut Vec<Cap>) {
        own.sort_by(|a, b| a.z.total_cmp(&b.z).then(a.u.0.total_cmp(&b.u.0)));
        let mut left: Vec<Cap> = Vec::with_capacity(own.len());
        for c in own.iter() {
            let taken: Vec<(f64, f64)> = left.iter().filter(|o| o.z < c.z).map(|o| o.u).collect();
            left.extend(without(vec![c.u], &taken).into_iter().map(|u| Cap { u, ..*c }));
        }
        *own = left;
    }

    /// `own` as far as none of `there` is over them, with those.
    pub(super) fn beside(own: Vec<Cap>, there: &[Cap], len: f64) -> Vec<Cap> {
        let taken: Vec<(f64, f64)> = there.iter().map(|c| c.u).collect();
        let free = own.into_iter().flat_map(|c| without(vec![c.u], &taken).into_iter().map(move |u| Cap { u, ..c })).collect();
        let mut out = joined(free, len);
        out.extend(there);
        out
    }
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
    // A narrow piece of floor between others: the wall is under the lower of them for as far as it can have a height.
    let long = |c: &Cap| c.u.1.min(len) - c.u.0.max(0.0) >= least;
    let beside: Vec<Cap> = out.iter().filter(|c| long(c)).copied().collect();
    for c in out.iter_mut().filter(|c| !long(c)) {
        let mid = (c.u.0 + c.u.1) / 2.0;
        let between = beside.iter().any(|b| b.u.0 < c.u.1 + 0.01 && b.u.1 > c.u.0 - 0.01);
        if between && mid > least && mid < len - least {
            c.u = (mid - least / 2.0 - 1e-6, mid + least / 2.0 + 1e-6);
        }
    }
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
pub(super) fn inside(ring: &[Vec2], a: Vec2, b: Vec2) -> Vec<(f64, f64)> {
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

    /// How far beside its line its middle and its two faces are.
    fn lines(&self) -> [Vec2; 3] {
        let side = self.dir.perp() * (self.half - 0.01).max(0.0);
        [Vec2::ZERO, side, -side]
    }

    /// The stretches of it inside `ring` with its middle or one of its faces: a wall at a slant ends where none of them is.
    fn inside(&self, ring: &[Vec2]) -> Vec<(f64, f64)> {
        let mut all: Vec<(f64, f64)> = Vec::new();
        for by in self.lines() {
            let line = without(inside(ring, self.start + by, self.end + by), &all);
            all.extend(line);
        }
        all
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
        (long > STRETCH).then(|| Cap { u: (u.0 - o.half, u.1 + o.half), z: foot.min(top), level: o.wall.base_level })
    }
}

/// Whether the wall `o` of another level, with its foot at `foot`, stands on `w`, which stands over `z`.
pub(super) fn on_it(w: &Wall, z: (f64, f64), o: &Wall, foot: f64) -> bool {
    let lines = Line::new(w, Some(z)).zip(Line::new(o, Some((foot, foot))));
    lines.is_some_and(|(w, o)| w.under(&o).is_some())
}

/// Whether the floor of `l` rests on the wall `w`, standing over `foot`..`top`, when it lies over it: it reaches up to
/// the ceiling of its own level or to the floor's underside, and no further into the storey over it.
pub(super) fn carries(model: &ArchModel, w: &Wall, (foot, top): (f64, f64), l: &Level) -> bool {
    let ceiling = model.level(w.base_level).map_or(f64::INFINITY, |o| o.elevation + o.ceiling_height);
    let reaches = ceiling.min(l.elevation - l.structure) - UP_TO;
    foot < l.elevation - OVER && top <= l.elevation + INTO && top >= reaches && l.elevation - top < NEAR
}

/// The wall over `w` that the studs of `w` run on through, when they are asked to: it stands on the same line from end
/// to end and is as thick.
pub(super) fn runs_on<'a>(model: &'a ArchModel, w: &Wall) -> Option<&'a Wall> {
    super::own(w).filter(|f| f.balloon == Some(true))?;
    let foot = |o: &Wall| o.bottom_z(&model.levels);
    let same = |o: &&Wall| {
        let near = |a: Vec2, b: Vec2| a.dist(b) < 0.05;
        let ends = (near(w.start, o.start) && near(w.end, o.end)) || (near(w.start, o.end) && near(w.end, o.start));
        ends && !o.divider && !o.is_curved() && !w.is_curved() && (o.thickness - w.thickness).abs() < 0.01 && foot(o) > foot(w) + OVER
    };
    model.walls.iter().filter(same).min_by(|a, b| foot(a).total_cmp(&foot(b)).then(a.id.cmp(&b.id)))
}

/// The floor of a level as the walls under it see it.
pub(super) struct FloorOver<'a> {
    pub level: &'a Level,
    /// The outlines of its frame and the underside of its joists; empty when it has no frame.
    pub under: &'a [Under],
    /// How thick the plate on concrete is.
    pub plate: f64,
}

impl<'a> FloorOver<'a> {
    pub(super) fn new(level: &'a Level, under: &'a [Under], plate: f64) -> FloorOver<'a> {
        FloorOver { level, under, plate }
    }
}

/// `a` without `b`, both stretches along a wall.
pub(super) fn without(a: Vec<(f64, f64)>, b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let cut =
        |a: Vec<(f64, f64)>, b: &(f64, f64)| a.iter().flat_map(|s| [(s.0, s.1.min(b.0)), (s.0.max(b.1), s.1)]).filter(|s| s.1 - s.0 > 1e-6).collect();
    b.iter().fold(a, cut)
}

/// Where walls carry another storey or its floor, and how high they end there; `spans` are the heights of the walls of
/// `model`, in their order, and `outline` gives the outlines of a level. A wall of concrete ends a plate lower.
pub(super) fn caps(
    model: &ArchModel,
    spans: &[Option<(f64, f64)>],
    floors: &[FloorOver],
    outline: &mut impl FnMut(u32) -> Arc<Vec<Footprint>>,
) -> BTreeMap<ArchId, Vec<Cap>> {
    let mut out: BTreeMap<ArchId, Vec<Cap>> = BTreeMap::new();
    if model.walls.windows(2).all(|w| w[0].base_level == w[1].base_level) && floors.iter().all(|f| f.under.is_empty()) {
        return out;
    }
    let all: Vec<Line> = model.walls.iter().zip(spans).filter_map(|(w, s)| Line::new(w, *s)).collect();
    let mut by_level: BTreeMap<u32, Vec<Line>> = BTreeMap::new();
    all.into_iter().for_each(|l| by_level.entry(l.wall.base_level).or_default().push(l));
    for l in by_level.values().flatten().filter(|l| runs_on(model, l.wall).is_none()) {
        let (w, (base, top)) = (l.wall, l.z);
        let mut own: Vec<Cap> = Vec::new();
        for f in floors.iter().filter(|f| f.level.index != w.base_level && f.level.elevation > base + OVER && f.level.elevation < top + NEAR + INTO) {
            let z = f.level.elevation;
            let storey = by_level.get(&f.level.index).map_or(&[][..], Vec::as_slice);
            let on: Vec<Cap> = storey.iter().filter_map(|o| l.under(o)).collect();
            if !f.under.is_empty() {
                if !on.is_empty() || carries(model, w, l.z, f.level) {
                    own.extend(under_floor(l, f, &on, less(model, w, floors)));
                }
                continue;
            }
            own.extend(on);
            if z < top - 1e-6 && z > top - INTO && !storey.is_empty() {
                let level = f.level.index;
                own.extend(outline(level).iter().flat_map(|p| l.inside(&p.outer)).map(|u| Cap { u, z, level }));
            }
        }
        let own = joined(own, l.len);
        if !own.is_empty() {
            out.entry(w.id).or_insert(own);
        }
    }
    for (w, z) in model.walls.iter().zip(spans).filter(|(w, _)| w.is_curved()).filter_map(|(w, z)| Some((w, (*z)?))) {
        let less = less(model, w, floors);
        let cap = floors.iter().filter(|f| f.level.index != w.base_level && carries(model, w, z, f.level)).find_map(|f| curved(w, f, less));
        if let Some(cap) = cap {
            out.entry(w.id).or_insert(vec![cap]);
        }
    }
    out
}

/// How far under the joists the wall `w` ends: a plate lies on concrete.
fn less(model: &ArchModel, w: &Wall, floors: &[FloorOver]) -> f64 {
    let plate = floors.first().map_or(0.0, |f| f.plate);
    if model.is_concrete_wall(w) || w.cast.is_some() { plate } else { 0.0 }
}

/// Where the curved wall `w` ends when all of it lies under the floor `f`.
fn curved(w: &Wall, f: &FloorOver, less: f64) -> Option<Cap> {
    let path = w.path()?;
    let line = path.points();
    let line = line.get(1..line.len().saturating_sub(1)).filter(|l| !l.is_empty())?;
    // The edge of the floor runs along the middle of a thick wall.
    let near = |ring: &[Vec2], p: Vec2| {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        sides.map(|(a, b)| crate::poly::point_segment_dist(p, *a, *b)).fold(f64::INFINITY, f64::min) < w.thickness / 2.0
    };
    let under = f.under.iter().find(|u| line.iter().all(|p| point_in_polygon(&u.ring, *p) || near(&u.ring, *p)))?;
    let less = if under.concrete { 0.0 } else { less };
    let inner = under.inner.iter().filter(|(ring, _)| line.iter().any(|p| point_in_polygon(ring, *p))).map(|(_, z)| *z);
    Some(Cap { u: (f64::NEG_INFINITY, f64::INFINITY), z: inner.fold(under.z, f64::min) - less, level: f.level.index })
}

/// Where the wall `l` lies under the floor `f` and how high it ends there, `less` under the joists; walls of the storey
/// stand on it at `on`.
fn under_floor(l: &Line, f: &FloorOver, on: &[Cap], less: f64) -> Vec<Cap> {
    let level = f.level.index;
    let mut out: Vec<Cap> = Vec::new();
    let mut covered: Vec<(f64, f64)> = Vec::new();
    for u in f.under {
        // No plate lies between concrete and the concrete of a garage floor.
        let less = if u.concrete { 0.0 } else { less };
        let left = without(l.inside(&u.ring), &covered);
        covered.extend(left.iter().copied());
        if u.inner.is_empty() {
            out.extend(left.into_iter().map(|s| Cap { u: s, z: u.z - less, level }));
            continue;
        }
        // Between two pieces of the floor it is under both, and ends under the lower one.
        for by in l.lines() {
            let mut own = inside(&u.ring, l.start + by, l.end + by);
            for (ring, z) in &u.inner {
                let there = inside(ring, l.start + by, l.end + by);
                own = without(own, &there);
                out.extend(there.into_iter().map(|s| Cap { u: s, z: z - less, level }));
            }
            out.extend(own.into_iter().map(|s| Cap { u: s, z: u.z - less, level }));
        }
    }
    // A wall over it can stand at the very edge of the floor.
    let z = f.under.first().map_or(f.level.elevation, |u| u.z) - less;
    out.extend(on.iter().flat_map(|c| without(vec![c.u], &covered)).map(|u| Cap { u, z, level }));
    out
}

/// Where a wall without studs that stands over `base`..`top` ends under the floors over it, when that is lower than
/// it is drawn.
pub(super) fn cut(caps: &[Cap], (base, top): (f64, f64), len: f64) -> Option<Cut> {
    let lower: Vec<Cap> = caps.iter().filter(|c| c.z < top - 1e-6).copied().collect();
    let level = lower.iter().min_by(|a, b| a.z.total_cmp(&b.z))?.level;
    let (top, line) = top_line(&lower, (base, top), len, None);
    Some(Cut { level, top, line, ..Default::default() })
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
        let cap = |a: f64, b: f64| Cap { u: (a, b), z: 2.7, level: 1 };
        let of = |list: &[Cap]| joined(list.to_vec(), 5.0).iter().map(|c| c.u).collect::<Vec<_>>();
        let (far, near) = (f64::INFINITY, f64::NEG_INFINITY);
        // The end of a wall beside the house, and one under it but for its end.
        assert_eq!(of(&[cap(0.0, 0.1)]), vec![]);
        assert_eq!(of(&[cap(0.2, 4.8)]), vec![(near, far)]);
        // Two pieces of one stretch, in any order, and two stretches.
        assert_eq!(of(&[cap(2.0, 4.0), cap(1.0, 1.8)]), vec![(1.0, 4.0)]);
        assert_eq!(of(&[cap(1.0, 2.0), cap(3.0, 4.0)]), vec![(1.0, 2.0), (3.0, 4.0)]);
        // A narrow one between two others, lower than they are: as wide as a step can be. At the end of a wall beside
        // none it still goes.
        let at = |a: f64, b: f64, z: f64| Cap { z, ..cap(a, b) };
        let narrow = joined(vec![at(0.0, 2.0, 2.5), at(2.0, 2.08, 2.45), at(2.08, 5.0, 2.5)], 5.0);
        assert_eq!(narrow.len(), 3);
        assert!(lowest(&narrow, 2.7, (2.03, 2.05)) == 2.45 && lowest(&narrow, 2.7, (1.95, 1.99)) == 2.45 && lowest(&narrow, 2.7, (0.5, 1.5)) == 2.5);
        // All of a very short wall.
        assert_eq!(joined(vec![cap(-0.1, 0.3)], 0.2).len(), 1);
    }

    #[test]
    fn a_top_is_level_under_a_storey_and_follows_the_roof_beside_it() {
        let cap = Cap { u: (-0.1, 4.0), z: 2.7, level: 1 };
        let roof = vec![Vec2::new(0.0, 3.0), Vec2::new(10.0, 4.0)];
        let (_, line) = top_line(&[cap], (0.0, 3.0), 10.0, Some(roof));
        assert_eq!(line, Some(vec![Vec2::new(0.0, 2.7), Vec2::new(4.0, 2.7), Vec2::new(4.0, 3.4), Vec2::new(10.0, 4.0)]));
        // All of it under the storey: level, with no line of its own.
        assert_eq!(top_line(&[Cap { u: (-0.1, 10.1), z: 2.7, level: 1 }], (0.0, 3.0), 10.0, None), (2.7, None));
        assert_eq!((lowest(&[cap], 3.0, (3.0, 5.0)), lowest(&[cap], 3.0, (4.5, 5.0))), (2.7, 3.0));
    }
}
