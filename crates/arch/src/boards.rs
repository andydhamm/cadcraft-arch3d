//! Boards on a wall's face: the pieces the trim of walls and the panelling of rooms are made of,
//! laid along a face, mitred at its corners and cut round the openings in it.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Side, Wall};
use cadcraft_geom::Vec2;

use crate::molding_runs::wall_z_span;

/// One board: an upright prism over `ring` between two heights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// What it is, as its mesh names it: `corner`, `frieze`, `panel` ...
    pub part: &'static str,
    /// Its footprint in plan, counter-clockwise, the back's two corners first on a face's board.
    pub ring: Vec<Vec2>,
    /// Its foot and its top (absolute).
    pub z: (f64, f64),
    /// Which way its grain runs in plan; zero for an upright board.
    pub along: Vec2,
    /// How far its face draws in on all four sides from its back; 0 for a square board.
    pub bevel: f64,
    /// The planes its foot and its top lie in, z = a x + b y + c, when they are not level at `z`.
    pub tilt: Option<[[f64; 3]; 2]>,
    /// Where its foot is cut out for what it rests on.
    pub seats: Vec<Seat>,
    /// Where its top is cut to a slope.
    pub trims: Vec<Trim>,
    pub material: Option<String>,
}

impl Board {
    /// The middle of its footprint: of its length and of its width.
    pub fn middle(&self) -> Vec2 {
        let d = if self.along == Vec2::ZERO { Vec2::X } else { self.along.normalized() };
        let middle = |d: Vec2| {
            let (lo, hi) = crate::panelling::extent(&self.ring, d);
            if lo <= hi { d * ((lo + hi) / 2.0) } else { Vec2::ZERO }
        };
        middle(d) + middle(d.perp())
    }
}

/// A notch in the foot of a board: over this stretch of its grain, measured from the drawing's zero, it ends level at `z`
/// where its foot would be lower.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seat {
    pub from: f64,
    pub to: f64,
    pub z: f64,
}

impl Seat {
    pub fn new((from, to): (f64, f64), z: f64) -> Seat {
        Seat { from, to, z }
    }
}

/// A cut along the top of a board: over this stretch of its grain it ends at the plane z = a x + b y + c, which is no
/// higher than its top there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trim {
    pub from: f64,
    pub to: f64,
    pub plane: [f64; 3],
}

impl Trim {
    pub fn new((from, to): (f64, f64), plane: [f64; 3]) -> Trim {
        Trim { from, to, plane }
    }
}

/// A rectangle on a face: from, to along it, foot and top (absolute).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Patch {
    pub u0: f64,
    pub u1: f64,
    pub z0: f64,
    pub z1: f64,
}

impl Patch {
    pub fn new(u0: f64, u1: f64, z0: f64, z1: f64) -> Patch {
        Patch { u0, u1, z0, z1 }
    }

    fn is_empty(&self) -> bool {
        !(self.u1 - self.u0 > 1e-4 && self.z1 - self.z0 > 1e-4)
    }

    /// What `holes` leave of the rectangle, as rectangles that do not overlap: to the sides of a
    /// hole at full height, and over and under it.
    pub fn minus(self, holes: &[Patch]) -> Vec<Patch> {
        let mut parts = vec![self];
        for h in holes {
            parts = parts
                .into_iter()
                .flat_map(|r| {
                    if h.u0 >= r.u1 - 1e-9 || h.u1 <= r.u0 + 1e-9 || h.z0 >= r.z1 - 1e-9 || h.z1 <= r.z0 + 1e-9 {
                        return vec![r];
                    }
                    let (a, b) = (h.u0.max(r.u0), h.u1.min(r.u1));
                    vec![Patch { u1: a, ..r }, Patch { u0: b, ..r }, Patch { u0: a, u1: b, z1: h.z0, ..r }, Patch { u0: a, u1: b, z0: h.z1, ..r }]
                })
                .filter(|r| !r.is_empty())
                .collect();
        }
        parts.retain(|r| !r.is_empty());
        parts
    }
}

/// The height at `u` of the piece of `line` (left to right) that runs over `mid`; level past its ends.
pub fn height_on(line: &[Vec2], mid: f64, u: f64) -> Option<f64> {
    let run = line.windows(2).find(|w| w[0].x <= mid && mid <= w[1].x && w[1].x - w[0].x > 1e-12);
    match run {
        Some(w) => Some(w[0].y + (w[1].y - w[0].y) * (u - w[0].x) / (w[1].x - w[0].x)),
        None => line.first().filter(|p| mid < p.x).or(line.last()).map(|p| p.y),
    }
}

/// A piece of a face between two uprights, its foot and its top each a straight line: the heights at both ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    pub u: (f64, f64),
    pub foot: (f64, f64),
    pub top: (f64, f64),
}

/// The part of `r` over the line `foot` and under the line `top`, each from left to right; an empty line leaves
/// that edge of `r` as it is.
pub fn between_lines(r: Patch, foot: &[Vec2], top: &[Vec2]) -> Vec<Span> {
    let mut at: Vec<f64> = foot.iter().chain(top).map(|p| p.x).filter(|x| *x > r.u0 && *x < r.u1).collect();
    at.extend([r.u0, r.u1]);
    at.sort_by(f64::total_cmp);
    let mut out = Vec::new();
    for w in at.windows(2).filter(|w| w[1] - w[0] > 1e-9) {
        let mid = (w[0] + w[1]) / 2.0;
        let ends = |line: &[Vec2], or: f64| [w[0], w[1]].map(|u| height_on(line, mid, u).unwrap_or(or));
        let (f, t) = (ends(foot, r.z0), ends(top, r.z1));
        // Where one line crosses the other or an edge of `r` the piece is cut.
        let mut cuts = vec![0.0, 1.0];
        for (a, b) in [(f, [r.z0; 2]), (f, [r.z1; 2]), (t, [r.z0; 2]), (t, [r.z1; 2]), (t, f)] {
            let (d0, d1) = (a[0] - b[0], a[1] - b[1]);
            if d0 * d1 < 0.0 {
                cuts.push(d0 / (d0 - d1));
            }
        }
        cuts.sort_by(f64::total_cmp);
        for c in cuts.windows(2) {
            let on = |v: [f64; 2], k: f64| v[0] + (v[1] - v[0]) * k;
            let low = |k: f64| on(f, k).clamp(r.z0, r.z1);
            let high = |k: f64| on(t, k).clamp(r.z0, r.z1).max(low(k));
            let (a, b) = (on([w[0], w[1]], c[0]), on([w[0], w[1]], c[1]));
            if b - a > 1e-6 && high(c[0]) - low(c[0]) + high(c[1]) - low(c[1]) > 2e-4 {
                out.push(Span { u: (a, b), foot: (low(c[0]), low(c[1])), top: (high(c[0]), high(c[1])) });
            }
        }
    }
    out
}

/// The outlines of `spans` (from left to right), those that go on in one another as one, counter-clockwise.
pub fn outlines(spans: &[Span]) -> Vec<Vec<Vec2>> {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let mut runs: Vec<Vec<Span>> = Vec::new();
    for s in spans {
        match runs.last_mut() {
            Some(run) if run.last().is_some_and(|l| near(l.u.1, s.u.0) && l.foot.1 < s.top.0 - 1e-6 && s.foot.0 < l.top.1 - 1e-6) => run.push(*s),
            _ => runs.push(vec![*s]),
        }
    }
    let line = |ring: Vec<Vec2>| {
        let mut out: Vec<Vec2> = Vec::new();
        for p in ring {
            while let [.., a, b] = out.as_slice()
                && (*b - *a).cross(p - *b).abs() < 1e-10 * (1.0 + (p - *a).len())
                && (*b - *a).dot(p - *b) >= 0.0
            {
                out.pop();
            }
            if out.last().is_none_or(|q| q.dist(p) > 1e-7) {
                out.push(p);
            }
        }
        while out.len() > 1 && out.first().zip(out.last()).is_some_and(|(a, b)| a.dist(*b) <= 1e-7) {
            out.pop();
        }
        out
    };
    let ring = |run: Vec<Span>| {
        let feet = run.iter().flat_map(|s| [Vec2::new(s.u.0, s.foot.0), Vec2::new(s.u.1, s.foot.1)]);
        let tops = run.iter().rev().flat_map(|s| [Vec2::new(s.u.1, s.top.1), Vec2::new(s.u.0, s.top.0)]);
        line(feet.chain(tops).collect())
    };
    runs.into_iter().map(ring).filter(|r| r.len() >= 3).collect()
}

/// An opening with its trim on a face: the rectangle round it and, under a curved top, the line of its head from
/// one side to the other.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hole {
    pub patch: Patch,
    pub head: Vec<Vec2>,
}

impl Hole {
    /// The parts of `r` that lie in the corners over the curved heads of `holes`.
    pub fn corners(r: Patch, holes: &[Hole]) -> impl Iterator<Item = (Patch, &Hole)> {
        holes.iter().enumerate().filter(|(_, h)| !h.head.is_empty()).flat_map(move |(k, h)| {
            let q = h.patch;
            let part = Patch::new(r.u0.max(q.u0), r.u1.min(q.u1), r.z0.max(q.z0), r.z1.min(q.z1));
            let others: Vec<Patch> = holes.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, o)| o.patch).collect();
            part.minus(&others).into_iter().map(move |p| (p, h))
        })
    }

    /// The rectangles round `holes`.
    pub fn patches(holes: &[Hole]) -> Vec<Patch> {
        holes.iter().map(|h| h.patch).collect()
    }
}

/// A straight face boards stand on, and how it turns into its neighbours.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Face {
    pub a: Vec2,
    pub b: Vec2,
    /// Unit vector out of the face.
    pub out: Vec2,
    /// Per end: how much a board as thick as 1 m grows along the face there to meet its neighbour
    /// round the corner in a mitre (below zero in an inside corner); 0 for a square end.
    pub mitre: [f64; 2],
}

impl Face {
    /// The face from `a` to `b` with its boards on the right of the way (`right`) or the left.
    pub fn new(a: Vec2, b: Vec2, right: bool) -> Face {
        let left = (b - a).normalized().perp();
        Face { a, b, out: if right { -left } else { left }, mitre: [0.0; 2] }
    }

    pub fn dir(&self) -> Vec2 {
        (self.b - self.a).normalized()
    }

    pub fn len(&self) -> f64 {
        self.a.dist(self.b)
    }

    /// A board over `r`, standing from `depth.0` to `depth.1` out of the face, mitred where it
    /// reaches an end of the face.
    pub fn board(&self, part: &'static str, r: Patch, depth: (f64, f64), material: &Option<String>) -> Board {
        let (dir, len) = (self.dir(), self.len());
        let grow = |end: usize, there: bool, t: f64| if there { self.mitre[end] * t } else { 0.0 };
        let from = |t: f64| self.a + dir * (r.u0 - grow(0, r.u0 < 1e-6, t)) + self.out * t;
        let to = |t: f64| self.a + dir * (r.u1 + grow(1, r.u1 > len - 1e-6, t)) + self.out * t;
        // Between an inside corner and an opening close to it the two ends may meet before the board's face.
        let less = -grow(0, r.u0 < 1e-6, 1.0) - grow(1, r.u1 > len - 1e-6, 1.0);
        let meet = if less > 1e-9 { ((r.u1 - r.u0) / less).max(depth.0) } else { f64::INFINITY };
        let mut ring = if meet <= depth.1 + 1e-9 {
            vec![from(depth.0), to(depth.0), from(meet)]
        } else {
            vec![from(depth.0), to(depth.0), to(depth.1), from(depth.1)]
        };
        if self.out.dot(dir.perp()) < 0.0 {
            // The back's two corners stay first.
            ring.reverse();
            ring.rotate_right(2);
        }
        Board { part, ring, z: (r.z0, r.z1), along: dir, material: material.clone(), ..Default::default() }
    }

    /// The boards of `r` between and over `holes`, close along a curved head.
    pub fn boards(&self, part: &'static str, r: Patch, holes: &[Hole], depth: (f64, f64), material: &Option<String>) -> Vec<Board> {
        let mut out: Vec<Board> = r.minus(&Hole::patches(holes)).into_iter().map(|r| self.board(part, r, depth, material)).collect();
        for s in Hole::corners(r, holes).flat_map(|(p, h)| between_lines(p, &h.head, &[])) {
            out.push(self.span(part, s, depth, material));
        }
        out
    }

    /// [`Face::board`] over a piece whose foot and top need not be level.
    fn span(&self, part: &'static str, s: Span, depth: (f64, f64), material: &Option<String>) -> Board {
        let dir = self.dir();
        let around = Patch::new(s.u.0, s.u.1, s.foot.0.min(s.foot.1), s.top.0.max(s.top.1));
        let plane = |(z0, z1): (f64, f64)| {
            let rise = (z1 - z0) / (s.u.1 - s.u.0);
            [dir.x * rise, dir.y * rise, z0 - rise * (s.u.0 + self.a.dot(dir))]
        };
        Board { tilt: Some([plane(s.foot), plane(s.top)]), ..self.board(part, around, depth, material) }
    }

    /// [`Face::board`] with its grain running up.
    pub fn upright(&self, part: &'static str, r: Patch, depth: (f64, f64), material: &Option<String>) -> Board {
        Board { along: Vec2::ZERO, ..self.board(part, r, depth, material) }
    }
}

/// The mitre between a face running along `d0` and the next along `d1`, boards on the right of the
/// way (`right`) or the left. `None` for a turn too sharp for one.
pub fn mitre(d0: Vec2, d1: Vec2, right: bool) -> Option<f64> {
    let half = d0.cross(d1).atan2(d0.dot(d1)) / 2.0;
    let k = half.tan();
    (k.is_finite() && k.abs() < 4.0).then_some(if right { k } else { -k })
}

/// The openings of `w`, with the trim on `side`, on the face from `a` along `dir`.
pub fn openings_on(model: &ArchModel, w: &Wall, side: Side, a: Vec2, dir: Vec2) -> Vec<Hole> {
    let way = (w.end - w.start).normalized();
    let Some((bottom, _)) = wall_z_span(model, w).filter(|_| way.is_finite()) else { return Vec::new() };
    let holes = model.openings.iter().filter(|o| o.host == w.id).filter_map(|o| {
        let (s0, s1) = crate::opening_trim::trim_interval(model, o, side)?;
        let at = |s: f64| (w.start + way * s - a).dot(dir);
        let foot = bottom + crate::floor::opening_offset(model, w, o) + o.sill;
        let mut head: Vec<Vec2> = crate::opening_trim::trim_head(o, side, (s1 - s0) / 2.0).iter().map(|p| Vec2::new(at(p.x), foot + p.y)).collect();
        head.sort_by(|a, b| a.x.total_cmp(&b.x));
        let straight = foot + crate::opening_trim::trim_height(o, side);
        let top = head.iter().map(|p| p.y).reduce(f64::max).unwrap_or(straight);
        Some(Hole { patch: Patch::new(at(s0).min(at(s1)), at(s0).max(at(s1)), foot - crate::opening_trim::trim_drop(o, side), top), head })
    });
    holes.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_leaves_four_pieces_that_make_up_the_rest() {
        let r = Patch::new(0.0, 4.0, 0.0, 3.0);
        let area = |v: &[Patch]| v.iter().map(|r| (r.u1 - r.u0) * (r.z1 - r.z0)).sum::<f64>();
        let door = Patch::new(1.0, 2.0, -0.1, 2.0);
        let window = Patch::new(2.5, 3.0, 1.0, 2.0);
        assert_eq!(r.minus(&[window]).len(), 4);
        assert!((area(&r.minus(&[door, window])) - (12.0 - 2.0 - 0.5)).abs() < 1e-9);
        assert_eq!(r.minus(&[Patch::new(-1.0, 5.0, -1.0, 4.0)]), vec![]);
        assert_eq!(r.minus(&[Patch::new(5.0, 6.0, 0.0, 1.0)]), vec![r]);
    }

    #[test]
    fn boards_meet_in_a_mitre_outside_and_inside_a_corner() {
        let (east, north) = (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0));
        // Outside a counter-clockwise corner a board grows by its thickness, inside it loses it.
        assert!((mitre(east, north, true).unwrap_or(0.0) - 1.0).abs() < 1e-9);
        assert!((mitre(east, north, false).unwrap_or(0.0) + 1.0).abs() < 1e-9);
        assert!(mitre(east, -east, true).is_none());
        let mut f = Face::new(Vec2::ZERO, Vec2::new(4.0, 0.0), true);
        f.mitre = [0.0, 1.0];
        let b = f.board("frieze", Patch::new(0.0, 4.0, 2.0, 2.2), (0.0, 0.1), &None);
        assert!(b.ring.iter().any(|p| p.near(Vec2::new(4.1, -0.1), 1e-9)) && b.ring.iter().any(|p| p.near(Vec2::new(0.0, -0.1), 1e-9)));
        assert!(crate::join::polygon_area(&b.ring) > 0.0);
        // A board that stops short of the corner has a square end.
        let b = f.board("frieze", Patch::new(0.0, 3.0, 2.0, 2.2), (0.0, 0.1), &None);
        assert!(b.ring.iter().all(|p| p.x <= 3.0 + 1e-9));
    }

    #[test]
    fn a_piece_shorter_than_its_mitre_is_a_wedge() {
        // Between an inside corner and a door 30 mm from it, a cap 44 mm deep has no face left.
        let mut f = Face::new(Vec2::ZERO, Vec2::new(4.0, 0.0), false);
        f.mitre = [-1.0, 0.0];
        for u1 in [0.01, 0.03, 0.044, 0.05] {
            let b = f.board("cap", Patch::new(0.0, u1, 0.9, 0.93), (0.0, 0.044), &None);
            assert!(crate::poly::is_simple(&b.ring), "{u1}: {:?}", b.ring);
            let deep = 0.044f64.min(u1);
            let area = crate::join::polygon_area(&b.ring);
            assert!((area - (u1 * deep - deep * deep / 2.0)).abs() < 1e-9, "{u1}: {area}");
        }
    }
}
