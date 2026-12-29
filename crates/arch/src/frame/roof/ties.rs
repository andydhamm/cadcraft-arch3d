//! Boards from plate to plate that hold the feet of the rafters together where the ceiling joists do not lie on the
//! plates: beside every second pair of rafters that meet over a ridge.

use cadcraft_doc::arch::LumberSize;
use cadcraft_geom::Vec2;

use super::cut::{common, left_of};
use super::{Ceiling, Lay, RoofIn};
use crate::boards::{Board, Trim};
use crate::frame::member::{Member, MemberRole, Place};
use crate::panelling::extent;
use crate::poly::ring_area;

/// The depth of a tie, that of the ceiling joists the timber is chosen for otherwise.
const TIE: f64 = 0.14;
/// Rafters this near to one line are a pair (m).
const PAIR: f64 = 0.02;
/// The longest board one buys, 24 feet (m); a longer tie is of two.
const LONGEST: f64 = 7.32;
/// How far those two lie beside each other (m).
const LAP: f64 = 1.2;
/// The least height at the end of a tie under the top of the rafter beside it (m).
const LEAST_END: f64 = 0.05;

/// A rafter that lies on a level plate.
struct Foot {
    d: Vec2,
    /// Left of the origin along `d`, from its right side to its left one.
    v: (f64, f64),
    /// Its stretch along `d`, and the plate's.
    u: (f64, f64),
    seat: (f64, f64),
    z: f64,
    /// The height of its top along `d`: at the drawing's zero, and how it rises.
    top: (f64, f64),
}

impl Foot {
    fn of(m: &Member) -> Option<Foot> {
        let ([foot, top], [seat]) = (m.board.tilt?, m.board.seats.as_slice()) else { return None };
        let rise = Vec2::new(foot[0], foot[1]);
        let d = rise.normalized();
        // Its grain runs up or down the slope.
        let (from, to) = if m.board.along.dot(d) > 0.0 { (seat.from, seat.to) } else { (-seat.to, -seat.from) };
        if m.key.role != MemberRole::Rafter || rise.len() < 0.06 || m.board.along.normalized().cross(d).abs() > 0.02 {
            return None;
        }
        let n = d.perp();
        let v = extent(&m.board.ring, n);
        let across = Vec2::new(top[0], top[1]).dot(n) * (v.0 + v.1) / 2.0;
        Some(Foot { d, v, u: extent(&m.board.ring, d), seat: (from, to), z: seat.z, top: (top[2] + across, rise.len()) })
    }
}

/// Lays the ties of the roof `i`; what there is to say about those left out.
pub(super) fn lay(lay: &mut Lay, i: &RoofIn, spacing: f64) -> Option<String> {
    let feet: Vec<Foot> = lay.out.all().iter().filter_map(Foot::of).collect();
    let mut pairs: Vec<(&Foot, &Foot)> = Vec::new();
    for (k, a) in feet.iter().enumerate() {
        let opposite = |b: &&Foot| {
            let (mine, theirs) = ((a.v.0 + a.v.1) / 2.0, -(b.v.0 + b.v.1) / 2.0);
            // Its top end at the other one's: a ridge between them.
            a.d.dot(b.d) < -0.999 && (mine - theirs).abs() < PAIR && (a.u.1 + b.u.1).abs() < 0.12 && (a.z - b.z).abs() < 2e-3
        };
        pairs.extend(feet[k + 1..].iter().find(opposite).map(|b| (a, b)));
    }
    // Along each ridge, every second one.
    pairs.sort_by(|p, q| {
        let key = |p: &(&Foot, &Foot)| ((p.0.d.x * 100.0).round(), (p.0.u.1 * 100.0).round(), p.0.v.0);
        let (p, q) = (key(p), key(q));
        p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)).then(p.2.total_cmp(&q.2))
    });
    let mut long = false;
    let mut last: Option<(f64, f64)> = None;
    for (a, b) in pairs {
        let ridge = a.u.1;
        if last.is_some_and(|(r, v)| (r - ridge).abs() < 0.12 && a.v.0 > v && a.v.0 - v < 1.5 * spacing) {
            last = None;
            continue;
        }
        let Some((ring, trims, size)) = tie(a, b, lay) else { continue };
        if !is_free(&ring, (a.z, a.z + size.depth), i, lay, [true, true]) {
            continue;
        }
        last = Some((ridge, a.v.0));
        let reach = extent(&ring, a.d);
        let len = reach.1 - reach.0;
        if len > 2.0 * LONGEST - LAP {
            long = true;
            continue;
        }
        let z = (a.z, a.z + size.depth);
        let put = |lay: &mut Lay, ring: Vec<Vec2>, trims: Vec<Trim>| {
            let place = Place::At(crate::poly::centre(&ring));
            let board = Board { z, along: a.d, trims, material: lay.timber.material.clone(), ring, ..Default::default() };
            lay.out.add(MemberRole::Tie, place, size.clone(), board);
        };
        if len <= LONGEST {
            put(lay, ring, trims);
            continue;
        }
        // Two boards that lap in the middle.
        let (n, mid) = (a.d.perp(), (reach.0 + reach.1) / 2.0);
        let part = |from: f64, to: f64| left_of(&left_of(&ring, a.d * from, -n), a.d * to, n);
        let of = |from: f64, to: f64| trims.iter().filter(|t| t.from < to && t.to > from).copied().collect::<Vec<Trim>>();
        let second: Vec<Vec2> = part(mid - LAP / 2.0, reach.1).iter().map(|p| *p + n * size.width).collect();
        if second.len() >= 3 && is_free(&second, z, i, lay, [false, true]) {
            put(lay, part(reach.0, mid + LAP / 2.0), of(reach.0, mid));
            put(lay, second, of(mid, reach.1));
        }
    }
    long.then(|| "it has no ties between its plates: they would be longer than two boards".to_string())
}

/// The board beside the rafters `a` and `b`, from the outer edge of one plate to that of the other, with its ends cut along
/// the tops of both.
fn tie(a: &Foot, b: &Foot, lay: &Lay) -> Option<(Vec<Vec2>, Vec<Trim>, LumberSize)> {
    let w = a.v.1 - a.v.0;
    let size = super::lines::named(lay.timber.standard, w, TIE);
    let (d, n) = (a.d, a.d.perp());
    let v = (a.v.1.max(-b.v.0), a.v.1.max(-b.v.0) + w);
    let (from, to) = (a.seat.0, -b.seat.0);
    let mut trims = Vec::new();
    for (at, sign, f) in [(from, 1.0, a), (to, -1.0, b)] {
        let height = f.top.0 + f.top.1 * at * sign - a.z;
        if height < LEAST_END {
            return None;
        }
        if height < size.depth {
            let end = at + sign * (size.depth - height) / f.top.1;
            let g = d * (f.top.1 * sign);
            trims.push(Trim::new((at.min(end), at.max(end)), [g.x, g.y, f.top.0]));
        }
    }
    let ring = [(from, v.0), (to, v.0), (to, v.1), (from, v.1)].map(|(u, v)| d * u + n * v).to_vec();
    (to - from > 0.6).then_some((ring, trims, size))
}

/// Whether nothing stands in the place of a tie, and a plate lies under those of its ends that are `on_plates`: joists on
/// the plates hold the rafters themselves, a vaulted room has none.
fn is_free(ring: &[Vec2], z: (f64, f64), i: &RoofIn, lay: &mut Lay, on_plates: [bool; 2]) -> bool {
    let over = |r: &[Vec2]| ring_area(&common(&crate::poly::ensure_ccw(r), ring)).abs() > 1e-3;
    let joists = |(rings, top): &Ceiling| *top > z.0 + 1e-3 && rings.iter().any(|r| over(r));
    if i.vaults.iter().any(|r| over(r)) || i.ceilings.iter().any(joists) {
        return false;
    }
    // Under the roof with both its sides: past it stands the wall of a higher storey.
    let planes = || i.roof.planes.iter().chain(i.beside.iter().flat_map(|r| &r.planes)).map(|p| &p.ring);
    let holds = |p: Vec2| {
        planes().any(|r| cadcraft_geom::point_in_polygon(r, p) || super::cut::sides(r).any(|(a, b)| crate::poly::point_segment_dist(p, a, b) < 2e-3))
    };
    if !(holds(ring[0].mid(ring[1])) && holds(ring[2].mid(ring[3]))) {
        return false;
    }
    // On a plate at its ends.
    let d = (ring[1] - ring[0]).normalized();
    let (from, to) = extent(ring, d);
    let lies = |end: (f64, f64)| {
        let here = |r: &super::Rest| {
            r.ring.iter().all(|p| (r.top(*p) - z.0).abs() < 2e-3) && {
                let on = common(&r.ring, ring);
                ring_area(&on) > 1e-3 && extent(&on, d).0 < end.1 && extent(&on, d).1 > end.0
            }
        };
        i.rests.iter().any(here)
    };
    if (on_plates[0] && !lies((from, from + 0.1))) || (on_plates[1] && !lies((to - 0.1, to))) {
        return false;
    }
    let walls = i.rests.iter().filter(|r| r.foot < z.1 && r.ring.iter().any(|p| r.top(*p) > z.0 + 1e-3));
    if walls.into_iter().any(|r| ring_area(&common(&r.ring, ring)) > 1e-5) {
        return false;
    }
    let boards = lay.out.all().iter().filter(|m| m.board.along != Vec2::ZERO);
    !boards.into_iter().any(|m| {
        let on = common(&m.board.ring, ring);
        let foot = m.board.tilt.map_or([0.0, 0.0, m.board.z.0], |t| t[0]);
        ring_area(&on) > 1e-5 && on.iter().any(|p| foot[0] * p.x + foot[1] * p.y + foot[2] < z.1 - 1e-3)
    })
}
