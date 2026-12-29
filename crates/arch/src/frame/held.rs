//! What holds a board: whether it lies on something near each end, or ends at the side of another one. What nothing holds is
//! left out of a frame and not drawn in the air.

use cadcraft_geom::Vec2;

use super::member::{Member, MemberRole};
use super::roof::cut::{common, inside, sides};
use super::roof::{Rest, Stop};
use crate::boards::{Board, Seat, Trim};
use crate::panelling::extent;
use crate::poly::ring_area;

/// How far past the end of a board there may be a gap to what it ends at (m).
pub(super) const GAP: f64 = 6e-3;
/// How far a foot may be from the top it lies on (m).
const ON_TOP: f64 = 5e-3;
/// The part of the depth of a board that has to meet what it ends at.
const LEAST_FACE: f64 = 0.4;
/// How far from its end a board lies on something that holds that end (m).
const AT_THE_END: f64 = 0.15;
/// How far the foot of a rafter may be from the top of the roof it ends on (m).
const ON_A_ROOF: f64 = 0.06;
/// The least height two boards nailed side by side share (m).
const LEAST_NAILED: f64 = 0.04;
/// How far the cut ends of boards that meet in a point are apart (m).
const MEETING: f64 = 0.03;
/// The longest free end of a rafter past the wall under it (m).
const LONGEST_TAIL: f64 = 1.8;
/// The furthest a rafter goes up past the last thing under it, and the longest one with nothing under it at a corner (m).
const LONGEST_HEAD: f64 = 0.9;
/// The furthest it goes up past the wall under it where the roof ends there (m).
const LONGEST_OVERHANG: f64 = 1.2;

/// A thing that holds others, as they see it.
#[derive(Clone, Copy)]
pub(super) struct Body<'a> {
    ring: &'a [Vec2],
    along: Vec2,
    foot: [f64; 3],
    top: [f64; 3],
    seats: &'a [Seat],
    trims: &'a [Trim],
    box_: [(f64, f64); 2],
    /// Whether it is the top of a roof that another one ends on.
    cover: bool,
    /// Whether it lies where two slopes meet.
    line: bool,
}

/// What holds a board besides ends and plates.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    /// It can hang out past the wall under it.
    Rafter,
    /// It can be nailed to the side of a rafter.
    Joist,
}

fn at(plane: [f64; 3], p: Vec2) -> f64 {
    plane[0] * p.x + plane[1] * p.y + plane[2]
}

impl<'a> Body<'a> {
    pub fn of(m: &'a Member) -> Body<'a> {
        let b = &m.board;
        let line = matches!(m.key.role, MemberRole::Ridge | MemberRole::Hip | MemberRole::Valley);
        let [foot, top] = b.tilt.unwrap_or([[0.0, 0.0, b.z.0], [0.0, 0.0, b.z.1]]);
        let box_ = [extent(&b.ring, Vec2::X), extent(&b.ring, Vec2::Y)];
        Body { ring: &b.ring, along: b.along.normalized(), foot, top, seats: &b.seats, trims: &b.trims, box_, cover: false, line }
    }

    pub fn rest(r: &'a Rest) -> Body<'a> {
        let box_ = [extent(&r.ring, Vec2::X), extent(&r.ring, Vec2::Y)];
        Body { ring: &r.ring, along: Vec2::ZERO, foot: [0.0, 0.0, r.foot], top: r.plane, seats: &[], trims: &[], box_, cover: false, line: false }
    }

    /// The part `ring` of a roof whose top is the plane `top`.
    pub fn cover(ring: &'a [Vec2], top: [f64; 3]) -> Body<'a> {
        let box_ = [extent(ring, Vec2::X), extent(ring, Vec2::Y)];
        Body { ring, along: Vec2::ZERO, foot: top, top, seats: &[], trims: &[], box_, cover: true, line: false }
    }

    /// Whether a board that goes from `lo` to `hi` can end at it at `p`.
    pub fn faces(&self, p: Vec2, (lo, hi): (f64, f64)) -> bool {
        cadcraft_geom::point_in_polygon(self.ring, p) && hi.min(self.hi(p)) - lo.max(self.lo(p)) > LEAST_FACE * (hi - lo)
    }

    fn lo(&self, p: Vec2) -> f64 {
        let u = p.dot(self.along);
        let seats = self.seats.iter().filter(|s| u >= s.from && u <= s.to).map(|s| s.z);
        seats.fold(at(self.foot, p), f64::max)
    }

    fn hi(&self, p: Vec2) -> f64 {
        let u = p.dot(self.along);
        let trims = self.trims.iter().filter(|t| u >= t.from && u <= t.to).map(|t| at(t.plane, p));
        trims.fold(at(self.top, p), f64::min)
    }

    fn near(&self, o: &Body) -> bool {
        self.box_.iter().zip(&o.box_).all(|(a, b)| a.0 < b.1 + 2.0 * GAP && a.1 > b.0 - 2.0 * GAP)
    }

    /// Points a little past its end on both sides and in the middle, the lower end along its grain first.
    fn ends(&self) -> [Vec<Vec2>; 2] {
        let (d, n) = (self.along, self.along.perp());
        let (a, b) = extent(self.ring, n);
        let edges: Vec<(Vec2, Vec2)> = sides(self.ring).collect();
        let mut out = [Vec::new(), Vec::new()];
        for v in [0.2, 0.5, 0.8].map(|t| a + (b - a) * t) {
            let on = inside(&edges, d, v);
            if let (Some(first), Some(last)) = (on.first(), on.last()) {
                out[0].push(d * (first.0 - GAP) + n * v);
                out[1].push(d * (last.1 + GAP) + n * v);
            }
        }
        out
    }
}

impl Body<'_> {
    /// Whether its end `e` is at the face of a wall that goes on up.
    fn is_at_a_wall(&self, e: usize, stops: &[Stop]) -> bool {
        let at = |w: &Stop, p: Vec2| {
            w.z.0 < self.lo(p) + MEETING && w.z.1 > self.hi(p) - MEETING && crate::poly::point_segment_dist(p, w.a, w.b) < MEETING
        };
        self.ends()[e].iter().any(|p| stops.iter().any(|w| at(w, *p)))
    }

    /// Whether its end `e` is cut to a point that another one of `others` is cut to as well: a hip, a valley and a ridge
    /// meet so.
    fn meets_in_a_point<'a>(&self, e: usize, others: impl Iterator<Item = &'a Body<'a>>) -> bool {
        let points = self.ends();
        let meets = |o: &Body, p: Vec2| {
            let (lo, hi) = (self.lo(p), self.hi(p));
            hi.min(o.hi(p)) - lo.max(o.lo(p)) > LEAST_FACE * (hi - lo)
                && sides(o.ring).any(|(a, b)| crate::poly::point_segment_dist(p, a, b) < MEETING)
        };
        others.filter(|o| o.line && self.near(o)).any(|o| points[e].iter().any(|p| meets(o, *p)))
    }
}

/// How a board is held.
#[derive(Clone, Debug, Default)]
pub(super) struct Hold {
    /// Whether each end meets the side of something.
    pub ends: [bool; 2],
    /// Where it lies on something, along it.
    pub on: Vec<f64>,
    /// Its own stretch.
    pub u: (f64, f64),
}

impl Hold {
    pub fn of<'a>(me: &Body, others: impl Iterator<Item = &'a Body<'a>>, kind: Kind) -> Hold {
        let ends = me.ends();
        let mut out = Hold { u: extent(me.ring, me.along), ..Default::default() };
        for o in others.filter(|o| me.near(o)) {
            for (held, points) in out.ends.iter_mut().zip(&ends) {
                let meets = |p: &Vec2| {
                    if o.cover {
                        return cadcraft_geom::point_in_polygon(o.ring, *p) && (me.lo(*p) - o.hi(*p)).abs() < ON_A_ROOF;
                    }
                    o.faces(*p, (me.lo(*p), me.hi(*p)))
                };
                *held = *held || points.iter().any(meets);
            }
            if o.cover {
                continue;
            }
            if kind == Kind::Joist {
                out.nailed(me, o);
            }
            let on = common(me.ring, o.ring);
            if ring_area(&on) > 1e-5 {
                let c = crate::poly::centre(&on);
                let points = on.iter().map(|p| *p + (c - *p).normalized() * 2e-3).chain([c]).filter(|p| (me.lo(*p) - o.hi(*p)).abs() < ON_TOP);
                out.on.extend(points.map(|p| p.dot(me.along)));
            }
        }
        out.on.sort_by(f64::total_cmp);
        out
    }

    /// Holds the ends that are beside the rafter `o`.
    fn nailed(&mut self, me: &Body, o: &Body) {
        if o.foot[0].abs() + o.foot[1].abs() < 1e-9 || o.along.cross(me.along).abs() > 0.02 {
            return;
        }
        let n = me.along.perp();
        let (v, u) = (extent(me.ring, n), extent(o.ring, me.along));
        for (held, x) in self.ends.iter_mut().zip([self.u.0 + 0.03, self.u.1 - 0.03]) {
            let beside = |v: f64| {
                let p = me.along * x + n * v;
                cadcraft_geom::point_in_polygon(o.ring, p) && me.hi(p).min(o.hi(p)) - me.lo(p).max(o.lo(p)) > LEAST_NAILED
            };
            *held = *held || (x > u.0 && x < u.1 && (beside(v.0 - GAP) || beside(v.1 + GAP)));
        }
    }

    /// Whether the end `e` is held, by what it meets or what it lies on beside it.
    pub fn has(&self, e: usize) -> bool {
        let near = |u: &f64| if e == 0 { *u < self.u.0 + AT_THE_END } else { *u > self.u.1 - AT_THE_END };
        self.ends[e] || self.on.iter().any(near)
    }

    /// Whether the end `e` hangs out past a support no further than the rest of the board holds it.
    fn hangs(&self, e: usize) -> bool {
        let far = if e == 0 { self.on.first().map(|u| u - self.u.0) } else { self.on.last().map(|u| self.u.1 - u) };
        let apart = self.on.last().zip(self.on.first()).map_or(0.0, |(b, a)| b - a);
        far.is_some_and(|far| far < LONGEST_TAIL && self.u.1 - self.u.0 - far > 0.25 && (self.has(1 - e) || apart > 0.3))
    }
}

/// How many of the sloping `members` that `counts` names hang in the air at an end, with more of them free than a rafter
/// hangs out past a wall. `stops` are the faces of the walls that go on up.
pub(super) fn hanging(members: &[Member], (beside, stops): (&[Body], &[Stop]), counts: impl Fn(&Member) -> bool) -> usize {
    let bodies: Vec<Body> = members.iter().map(|m| Body::of(m)).collect();
    let hangs = |k: usize| {
        let me = &bodies[k];
        let others = || bodies.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, b)| b);
        let hold = Hold::of(me, others().chain(beside), Kind::Rafter);
        let loose = |e: usize| {
            let far = if e == 0 { hold.on.first().map(|u| u - hold.u.0) } else { hold.on.last().map(|u| hold.u.1 - u) };
            !hold.ends[e] && far.unwrap_or(hold.u.1 - hold.u.0) > LONGEST_TAIL && !me.meets_in_a_point(e, others()) && !me.is_at_a_wall(e, stops)
        };
        loose(0) || loose(1)
    };
    (0..members.len()).filter(|k| counts(&members[*k]) && hangs(*k)).count()
}

/// The ends of the rafters of `members` that have nothing under them, first the lower and then the upper ones: by more than a
/// rafter hangs out past a wall. The board across their ends hangs on them and carries none. `is_open` tells whether nothing
/// of the roof goes on past a point.
pub(super) fn without_a_wall(members: &[Member], beside: &[Body], is_open: impl Fn(Vec2) -> bool) -> [Vec<Vec2>; 2] {
    let bodies: Vec<(MemberRole, Body)> = members.iter().map(|m| (m.key.role, Body::of(m))).collect();
    let mut out = [Vec::new(), Vec::new()];
    for (k, (_, me)) in bodies.iter().enumerate().filter(|(_, b)| b.0 == MemberRole::Rafter) {
        let others = bodies.iter().enumerate().filter(|(i, (role, _))| *i != k && *role != MemberRole::SubFascia).map(|(_, (_, b))| b);
        let hold = Hold::of(me, others.chain(beside), Kind::Rafter);
        let rises = Vec2::new(me.foot[0], me.foot[1]).dot(me.along) >= 0.0;
        for (e, far) in [(0, hold.on.first().map(|u| u - hold.u.0)), (1, hold.on.last().map(|u| hold.u.1 - u))] {
            let upper = (e == 1) == rises;
            let across = crate::poly::centre(&members[k].board.ring).dot(me.along.perp());
            let tip = |past: f64| me.along * if e == 0 { hold.u.0 - past } else { hold.u.1 + past } + me.along.perp() * across;
            let most = match upper {
                // Held by most of its length.
                true if is_open(tip(0.05)) => LONGEST_OVERHANG.min(0.4 * (hold.u.1 - hold.u.0)).max(LONGEST_HEAD),
                true => LONGEST_HEAD,
                false => LONGEST_TAIL,
            };
            if !hold.ends[e] && far.map_or(hold.u.1 - hold.u.0 > LONGEST_HEAD, |far| far > most) {
                out[usize::from(upper)].push(tip(0.0));
            }
        }
    }
    out
}

/// Takes those of `members` that `counts` names and that nothing holds at an end off them, and then what those held.
/// `beside` is what else is there and `kind` how they are held. `is_open` tells for the upper end of one whether nothing of the roof goes on past it.
/// How many of each role are left out.
pub(super) fn prune(
    members: &mut Vec<Member>,
    (beside, kind): (&[Body], Kind),
    counts: impl Fn(&Member) -> bool,
    is_open: impl Fn(Vec2) -> bool,
) -> Vec<(MemberRole, usize)> {
    let mut out: Vec<(MemberRole, usize)> = Vec::new();
    loop {
        let bodies: Vec<Body> = members.iter().map(|m| Body::of(m)).collect();
        let stands = |k: usize| {
            let me = &bodies[k];
            if !counts(&members[k]) || me.along == Vec2::ZERO {
                return true;
            }
            let others = || bodies.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, b)| b);
            let mut hold = Hold::of(me, others().chain(beside), kind);
            for e in [0, 1] {
                hold.ends[e] = hold.ends[e] || (kind == Kind::Rafter && me.meets_in_a_point(e, others()));
            }
            let rise = Vec2::new(me.foot[0], me.foot[1]).dot(me.along);
            [0, 1].into_iter().all(|e| {
                let upper = rise.abs() > 1e-6 && (e == 1) == (rise > 0.0);
                let past = me.ends()[e].iter().map(|p| *p + me.along * if e == 0 { -0.05 } else { 0.05 }).all(&is_open);
                hold.has(e) || (kind == Kind::Rafter && hold.hangs(e) && (!upper || past))
            })
        };
        let keep: Vec<bool> = (0..members.len()).map(stands).collect();
        if keep.iter().all(|k| *k) {
            return out;
        }
        for (m, _) in members.iter().zip(&keep).filter(|(_, k)| !**k) {
            match out.iter_mut().find(|(r, _)| *r == m.key.role) {
                Some(n) => n.1 += 1,
                None => out.push((m.key.role, 1)),
            }
        }
        let mut keep = keep.into_iter();
        members.retain(|_| keep.next().unwrap_or(true));
    }
}

/// Whether an end of one of the joists among `members` is held by nothing and lies at the side of no other joist.
pub(super) fn is_a_joist_loose(members: &[Member], beside: &[Body]) -> bool {
    let bodies: Vec<Body> = members.iter().map(|m| Body::of(m)).collect();
    let joists: Vec<usize> = (0..members.len()).filter(|k| members[*k].key.role == MemberRole::Joist).collect();
    joists.iter().any(|k| {
        let me = &bodies[*k];
        let hold = Hold::of(me, bodies.iter().enumerate().filter(|(i, _)| i != k).map(|(_, b)| b).chain(beside), Kind::Joist);
        let (n, (lo, hi)) = (me.along.perp(), extent(me.ring, me.along));
        let v = extent(me.ring, n);
        let laps = |e: usize| {
            let u = if e == 0 { lo + 5.0 * GAP } else { hi - 5.0 * GAP };
            let side = [v.0 - GAP, v.1 + GAP].map(|v| me.along * u + n * v);
            joists.iter().any(|j| j != k && bodies[*j].near(me) && side.iter().any(|p| cadcraft_geom::point_in_polygon(bodies[*j].ring, *p)))
        };
        [0, 1].into_iter().any(|e| !hold.has(e) && !laps(e))
    })
}

/// What there is to say about the pieces `out` that are left out.
pub(super) fn said(out: &[(MemberRole, usize)], what: &str) -> Option<String> {
    let one = |(role, n): &(MemberRole, usize)| format!("{n} {}{}", role.word(), if *n == 1 { "" } else { "s" });
    let all: Vec<String> = out.iter().map(one).collect();
    let them = if matches!(out, [(_, 1)]) { "it" } else { "them" };
    (!all.is_empty()).then(|| format!("{} left out: there is nothing for {them} to {what} on", all.join(", ")))
}
