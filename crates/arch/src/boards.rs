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
    pub material: Option<String>,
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
        let mut ring = vec![from(depth.0), to(depth.0), to(depth.1), from(depth.1)];
        if self.out.dot(dir.perp()) < 0.0 {
            ring.reverse();
            ring.rotate_left(2);
        }
        Board { part, ring, z: (r.z0, r.z1), along: dir, material: material.clone(), ..Default::default() }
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

/// The openings of `w`, with the trim on `side`, as rectangles on the face from `a` along `dir`.
pub fn openings_on(model: &ArchModel, w: &Wall, side: Side, a: Vec2, dir: Vec2) -> Vec<Patch> {
    let way = (w.end - w.start).normalized();
    let Some((bottom, _)) = wall_z_span(model, w).filter(|_| way.is_finite()) else { return Vec::new() };
    let holes = model.openings.iter().filter(|o| o.host == w.id).filter_map(|o| {
        let (s0, s1) = crate::opening_trim::trim_interval(model, o, side)?;
        let at = |s: f64| (w.start + way * s - a).dot(dir);
        let foot = bottom + crate::floor::opening_offset(model, w, o) + o.sill;
        let (z0, z1) = (foot - crate::opening_trim::trim_drop(o, side), foot + crate::opening_trim::trim_height(o, side));
        Some(Patch::new(at(s0).min(at(s1)), at(s0).max(at(s1)), z0, z1))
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
}
