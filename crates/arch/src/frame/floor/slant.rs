//! Holes that are not square to the joists round them: a box that is goes round such a hole, and the floor between the
//! two is framed in pieces of its own.

use cadcraft_geom::bool2d::BoolOp;
use cadcraft_geom::region::interior_point;
use cadcraft_geom::{Vec2, point_in_polygon};

use super::area::{Rings, STRAIGHT, combined, sides, spread};
use crate::join::polygon_area;
use crate::poly::{is_simple, point_segment_dist};

/// The shortest edge at a slant that gets boards of its own (m).
const LEAST_EDGE: f64 = 0.6;
/// How far from every board a floor can end, by the distance between its joists: a piece that reaches no further needs
/// no boards, and beside boards across a rounded edge the floor ends a little further.
const NEEDS_NONE: f64 = 0.5;
const ROUNDED: f64 = 0.6;
/// How far the straight edges for a rounded one lie from it: at a corner that points away from the hole, where boards
/// are on two sides, and in the middle of a line across a hollow (m).
const AT_A_CORNER: f64 = 0.3;
const IN_A_HOLLOW: f64 = 0.2;
/// A rounded hole goes out to the box round it where it is this near (m).
const NEAR_THE_BOX: f64 = 0.15;
/// The sharpest corner two straight edges for a rounded one make, as the sine of half the turn.
const SHARPEST: f64 = 0.8;

/// A hole as it is framed.
#[derive(Clone, Debug, Default)]
pub(super) struct Boxed {
    /// The box round it, counter-clockwise.
    pub square: Vec<Vec2>,
    /// The hole itself, its rounded edges as straight ones that lie round it.
    pub hole: Vec<Vec2>,
    /// The floor between the two that needs boards, and the way the joists in it run.
    pub between: Vec<Rings>,
    pub way: Vec2,
}

/// Whether `e` runs neither along `d` nor square to it.
fn is_slanted(e: Vec2, d: Vec2) -> bool {
    e.dot(d).abs() > STRAIGHT && e.cross(d).abs() > STRAIGHT
}

/// `ring` (counter-clockwise) with every edge that is nearly square to `d` brought out to where it is, when that takes it
/// no further than `most`: in a house drawn at an angle the last digits of its corners turn them a little. `None` when
/// nothing is to be done.
pub(super) fn squared(ring: &[Vec2], d: Vec2, most: f64) -> Option<Vec<Vec2>> {
    let edges: Vec<(Vec2, Vec2)> = sides(ring).filter(|(a, b)| a.dist(*b) > 1e-6).collect();
    // The line of each: a point of it, and its way.
    let line = |(a, b): &(Vec2, Vec2)| {
        let way = (*b - *a).normalized();
        let square = [d, -d, d.perp(), -d.perp()].into_iter().find(|s| s.dot(way) > 0.0 && s.cross(way).abs() <= STRAIGHT);
        // The hole is on its left.
        square.filter(|s| s.cross(*b - *a).abs() <= most).map_or((*a, way), |s| (if s.cross(way) > 0.0 { *a } else { *b }, s))
    };
    let lines: Vec<(Vec2, Vec2)> = edges.iter().map(line).collect();
    let mut out: Vec<Vec2> = Vec::with_capacity(edges.len() + 2);
    for (k, (corner, _)) in edges.iter().enumerate() {
        let ((p, before), (q, after)) = (lines[(k + lines.len() - 1) % lines.len()], lines[k]);
        let turn = before.cross(after);
        if turn.abs() > STRAIGHT {
            out.push(p + before * ((q - p).cross(after) / turn));
        } else {
            // Two that go on in one another.
            out.extend([(p, before), (q, after)].map(|(on, way)| on + way * (*corner - on).dot(way)));
        }
    }
    out.dedup_by(|a, b| a.dist(*b) < 1e-6);
    let moved = |p: &Vec2| ring.iter().all(|q| p.dist(*q) > 1e-6);
    (out.iter().any(moved) && is_simple(&out)).then_some(out)
}

impl Boxed {
    /// The frame of `well` (counter-clockwise) in a floor whose joists run along `d`, `spacing` apart; `None` for one
    /// that is square to them.
    pub fn new(well: &[Vec2], d: Vec2, spacing: f64) -> Option<Boxed> {
        let dirs: Vec<(Vec2, f64)> = sides(well).map(|(a, b)| ((b - a).normalized(), a.dist(b))).filter(|e| e.1 > 1e-6).collect();
        if !dirs.iter().any(|e| is_slanted(e.0, d)) {
            return None;
        }
        let ((u, v), (s, t)) = (crate::panelling::extent(well, d), crate::panelling::extent(well, d.perp()));
        let at = |u: f64, s: f64| d * u + d.perp() * s;
        let square = vec![at(u, s), at(v, s), at(v, t), at(u, t)];
        let longest = dirs.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
        // One with square corners of its own, as that of a stair with a landing: what is beside it is framed square to
        // it, so that the double joists along it run on to the box.
        let own_way = !dirs.iter().any(|e| is_slanted(e.0, longest));
        let plain = own_way || dirs.iter().all(|e| e.1 > LEAST_EDGE);
        let way = if own_way && dirs.len() > 4 { longest } else { d };
        let hole = if plain { well.to_vec() } else { out_to(&square, straightened(well)) };
        let cut = |hole: &[Vec2]| combined(std::slice::from_ref(&square), &[hole.to_vec()], BoolOp::Subtract).unwrap_or_default();
        let needs_boards = |piece: &Rings| deepest(piece, &square) >= NEEDS_NONE * spacing;
        let mut between: Vec<Rings> = cut(&hole).into_iter().filter(needs_boards).collect();
        if !plain {
            // A hole that touches the box at one point only parts the corners all the same.
            let wide = spread(well, &vec![1e-3; well.len()]).unwrap_or_else(|| well.to_vec());
            // The pieces with a corner that takes more than one line.
            let mut whole: Vec<usize> = Vec::new();
            let mut lines: Vec<(Option<usize>, Rings)> = Vec::new();
            for corner in cut(&wide).into_iter().filter(needs_boards) {
                let mid = corner.first().and_then(|r| interior_point(r));
                let at = between.iter().position(|piece| mid.is_some_and(|p| point_in_polygon(&piece[0], p)));
                match cut_off(&square, well, &corner, ROUNDED * spacing) {
                    Some(line) => lines.push((at, vec![line])),
                    None => whole.extend(at),
                }
            }
            let lines = lines.into_iter().filter(|(at, _)| at.is_none_or(|k| !whole.contains(&k))).map(|(_, line)| line);
            between = between.into_iter().enumerate().filter(|(k, _)| whole.contains(k)).map(|(_, piece)| piece).chain(lines).collect();
        }
        Some(Boxed { square, hole, between, way })
    }
}

/// Points along the edges of `rings`.
fn along(rings: &[Vec<Vec2>]) -> impl Iterator<Item = Vec2> + '_ {
    rings.iter().flat_map(|r| sides(r)).flat_map(|(a, b)| (0..8).map(move |k| a.lerp(b, f64::from(k) / 8.0)))
}

/// How far the piece of floor `rings` goes in from the edges of the box round it.
fn deepest(rings: &[Vec<Vec2>], square: &[Vec2]) -> f64 {
    let off = |p: Vec2| sides(square).map(|(a, b)| point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min);
    along(rings).map(off).fold(0.0, f64::max)
}

/// The corner of the box `square` that one straight line beside `well` cuts off, as near to the hole as such a line can
/// be: its boards rest on those of the box at both ends. `None` when `piece`, the floor there, goes on further than
/// `most` past them.
fn cut_off(square: &[Vec2], well: &[Vec2], piece: &[Vec<Vec2>], most: f64) -> Option<Vec<Vec2>> {
    let mut within = (0..square.len()).filter(|k| piece.iter().flatten().any(|p| p.dist(square[*k]) < 1e-4));
    let k = within.next().filter(|_| within.next().is_none())?;
    let n = square.len();
    let (corner, next, last) = (square[k], square[(k + 1) % n], square[(k + n - 1) % n]);
    let (e, f) = ((next - corner).normalized(), (last - corner).normalized());
    let on = |p: Vec2| Vec2::new((p - corner).dot(e), (p - corner).dot(f));
    let (wide, high) = (corner.dist(next), corner.dist(last));
    let line = |degrees: u32| {
        let normal = Vec2::from_angle(f64::from(degrees).to_radians());
        (normal, well.iter().map(|p| on(*p).dot(normal)).fold(f64::INFINITY, f64::min))
    };
    // From the corner along both sides of the box to the line, and on along its other sides where it ends there.
    let cut = |(normal, off): (Vec2, f64)| {
        let (x, y) = (off / normal.x, off / normal.y);
        let mut out = vec![Vec2::ZERO, Vec2::new(x.min(wide), 0.0)];
        if x > wide {
            out.push(Vec2::new(wide, (off - wide * normal.x) / normal.y));
        }
        if y > high {
            out.push(Vec2::new((off - high * normal.y) / normal.x, high));
        }
        out.push(Vec2::new(0.0, y.min(high)));
        out
    };
    let points: Vec<Vec2> = along(piece).map(on).collect();
    let past = |(normal, off): (Vec2, f64)| points.iter().map(|p| (p.dot(normal) - off).min(p.x).min(p.y)).fold(0.0, f64::max);
    let lines = (1..90).map(line).filter(|l| l.1 > 1e-3).map(|l| (past(l), l));
    let (by, best) = lines.min_by(|a, b| a.0.total_cmp(&b.0))?;
    (by <= most).then(|| cut(best).iter().map(|p| corner + e * p.x + f * p.y).collect())
}

/// `ring` with every edge that lies near a side of the box `square` brought out to that side, so that no strip too narrow
/// for its boards is left between them.
fn out_to(square: &[Vec2], ring: Vec<Vec2>) -> Vec<Vec2> {
    let beside = |(p, q): (Vec2, Vec2)| {
        sides(square).find_map(|(a, b)| {
            let out = (b - a).normalized().perp();
            let on = |x: Vec2| x - out * (x - a).dot(out);
            let near = |x: Vec2| on(x).dist(x) < NEAR_THE_BOX;
            (near(p) && near(q)).then(|| [on(p), on(q)])
        })
    };
    let mut wide: Vec<Vec2> = Vec::with_capacity(ring.len() + 4);
    for (p, q) in sides(&ring) {
        wide.push(p);
        wide.extend(beside((p, q)).into_iter().flatten());
    }
    wide.dedup_by(|a, b| a.dist(*b) < 1e-6);
    while wide.len() > 3 && wide[0].dist(wide[wide.len() - 1]) < 1e-6 {
        wide.pop();
    }
    if is_simple(&wide) { wide } else { ring }
}

/// `ring` (counter-clockwise) with fewer edges, that lie on it or round it: those of a rounded edge go together as long
/// as they stay near it.
fn straightened(ring: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = ring.to_vec();
    let off = |p: Vec2| sides(ring).map(|(a, b)| point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min);
    while out.len() > 3 {
        let n = out.len();
        let dir = |i: usize| (out[(i + 1) % n] - out[i % n]).normalized();
        let turn = |i: usize| dir(i + n - 1).cross(dir(i));
        let mut found: Option<(f64, Vec<Vec2>)> = None;
        let mut offer = |by: f64, most: f64, make: &dyn Fn() -> Vec<Vec2>| {
            if by <= most && found.as_ref().is_none_or(|f| by < f.0) {
                let made = make();
                if is_simple(&made) {
                    found = Some((by, made));
                }
            }
        };
        for i in 0..n {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            if turn(i) <= 0.0 {
                // A hollow: the line across it.
                let by = (1..8).map(|k| off(a.lerp(c, f64::from(k) / 8.0))).fold(0.0, f64::max);
                offer(by, IN_A_HOLLOW, &|| out.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, p)| *p).collect());
            } else if turn(i + 1) > 0.0 {
                // The edges beside this one go on to where they meet.
                let (d, e) = (dir(i + n - 1), dir(i + 1));
                let half = ((1.0 - d.dot(e)) / 2.0).max(0.0).sqrt();
                if d.cross(e) > 1e-6 && half < SHARPEST {
                    let to = b + d * ((c - b).cross(e) / d.cross(e));
                    let next = (i + 1) % n;
                    let one = |k: usize| if k == i { Some(to) } else { (k != next).then(|| out[k]) };
                    offer(off(to), AT_A_CORNER, &|| (0..n).filter_map(one).collect());
                }
            }
        }
        match found {
            Some((_, made)) => out = made,
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hole of a flight that turns by `degrees`, its middle line `radius` from the centre.
    fn curved(radius: f64, degrees: f64) -> Vec<Vec2> {
        let at = |r: f64, k: i32| Vec2::from_angle((degrees * f64::from(k) / 16.0).to_radians()) * r;
        (0..=16).map(|k| at(radius + 0.475, k)).chain((0..=16).rev().map(|k| at(radius - 0.475, k))).collect()
    }

    #[test]
    fn straight_edges_lie_round_a_rounded_hole_and_near_it() {
        for (radius, degrees) in [(1.3, 150.0), (2.4, 84.0), (3.5, 55.0), (1.0, 200.0)] {
            let well = curved(radius, degrees);
            let few = straightened(&well);
            assert!(few.len() < 12 && polygon_area(&few) > polygon_area(&well), "{radius}: {few:?}");
            let on = |p: Vec2| sides(&few).map(|(a, b)| point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min);
            assert!(well.iter().all(|p| on(*p) < 1e-6 || point_in_polygon(&few, *p)), "{radius}");
            assert!(along(std::slice::from_ref(&few)).all(|p| sides(&well).any(|(a, b)| point_segment_dist(p, a, b) < 0.31)), "{radius}");
        }
    }

    #[test]
    fn a_hole_nearly_square_to_the_joists_is_brought_out_to_square() {
        let l_shaped = [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (2.0, 1.0), (2.0, 3.0), (0.0, 3.0)].map(|(x, y)| Vec2::new(x, y));
        for turn in [1e-5, -1e-4, 3e-3, -0.019] {
            for d in [Vec2::X, Vec2::Y] {
                let well = l_shaped.map(|p| p.rotate(turn));
                let square = squared(&well, d, 1.0).expect("nearly square");
                assert_eq!(square.len(), 6);
                assert!(sides(&square).all(|(a, b)| (b - a).dot(d).abs().min((b - a).cross(d).abs()) < 1e-12), "{square:?}");
                // It lies round the hole, and no further out than that is turned.
                assert!(well.iter().zip(&square).all(|(p, q)| p.dist(*q) < 6.0 * turn.abs()));
                let on = |p: Vec2| sides(&square).any(|(a, b)| point_segment_dist(p, a, b) < 1e-9);
                assert!(along(std::slice::from_ref(&well.to_vec())).all(|p| on(p) || point_in_polygon(&square, p)), "{turn}");
            }
        }
        assert!(squared(&l_shaped, Vec2::X, 1.0).is_none(), "it is square");
        let turned = l_shaped.map(|p| p.rotate(0.01));
        assert!(squared(&turned, Vec2::X, 5e-3).is_none(), "too far");
        assert!(squared(&l_shaped.map(|p| p.rotate(0.1)), Vec2::X, 1.0).is_none(), "at a slant");
        // One edge at a slant stays in its line.
        let cut = [(0.0, 0.0), (4.0, 0.004), (4.0, 1.0), (2.0, 3.0), (0.0, 3.0)].map(|(x, y)| Vec2::new(x, y));
        let square = squared(&cut, Vec2::X, 1.0).expect("one edge is moved");
        assert!(square.len() == 5 && square[1].dist(Vec2::new(4.0, 0.0)) < 1e-9 && square[3].dist(cut[3]) < 1e-9, "{square:?}");
    }

    #[test]
    fn a_corner_beside_a_round_hole_is_cut_off_by_one_line() {
        let well: Vec<Vec2> = (0..24).map(|k| Vec2::from_angle(f64::from(k) * std::f64::consts::TAU / 24.0) * 1.2).collect();
        let boxed = Boxed::new(&well, Vec2::X, 0.4064).expect("round");
        assert_eq!((boxed.square.len(), boxed.between.len()), (4, 4));
        for ring in boxed.between.iter().flatten() {
            assert!(ring.len() == 3 && polygon_area(ring) > 0.2, "{ring:?}");
            assert!(ring.iter().all(|p| sides(&boxed.square).any(|(a, b)| point_segment_dist(*p, a, b) < 1e-6)));
        }
        // A small one needs none, and one that is square to the joists no box.
        let small: Vec<Vec2> = well.iter().map(|p| *p * 0.4).collect();
        assert!(Boxed::new(&small, Vec2::X, 0.4064).is_some_and(|b| b.between.is_empty()));
        assert!(Boxed::new(&boxed.square, Vec2::Y, 0.4064).is_none());
    }
}
