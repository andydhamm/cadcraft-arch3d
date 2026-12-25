//! The bottom of a wall beside a sunken floor: the wall reaches down to that floor, and the doors in
//! it stand on theirs.
//!
//! A wall's profile is made as if its floor were level; [`apply`] then moves its bottom edge. A door
//! whose floor is above the wall's new bottom becomes a hole, so the wall under it is the face of
//! the step; a door that stands on the sunken floor stays open to the bottom.

use cadcraft_arch::floor::{self, WallStretch};
use cadcraft_arch::opening::cut_allowance;
use cadcraft_doc::arch::Opening;
use cadcraft_doc::{ArchModel, Wall};
use cadcraft_geom::Vec2;

use crate::walls::WallProfile;

const EPS: f64 = 1e-6;
/// A hole stays this far from the wall's outline.
const INSET: f64 = 2e-3;

/// A door's cut in a wall, in the wall's profile: `sill` and `head` above the level's floor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DoorCut {
    u0: f64,
    u1: f64,
    sill: f64,
    head: f64,
}

/// How a wall meets floors that are off its level.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct WallFloor {
    /// Where the wall reaches below its level's floor.
    pub drops: Vec<WallStretch>,
    /// The doors standing below the level's floor.
    pub sunk: Vec<DoorCut>,
}

impl WallFloor {
    /// The depth of the wall when it reaches equally deep all along its `len`.
    pub(crate) fn whole(&self, len: f64) -> Option<f64> {
        match self.drops.as_slice() {
            [d] if d.u0 <= EPS && d.u1 >= len - EPS && self.sunk.is_empty() => Some(d.depth),
            _ => None,
        }
    }

    /// The greatest depth of the wall.
    pub(crate) fn deepest(&self) -> f64 {
        self.drops.iter().map(|d| d.depth).fold(0.0, f64::max)
    }
}

/// Whether door `o`, its sill measured from the level's floor, stands below that floor.
pub(crate) fn is_sunk(o: &Opening) -> bool {
    o.sill < -EPS
}

/// How `wall` meets the floors beside it. The sills of its `openings` are moved to the floors they
/// stand on, and are then measured from the level's floor.
pub(crate) fn wall_floor(model: &ArchModel, wall: &Wall, openings: &mut [Opening]) -> WallFloor {
    let mut sunk = Vec::new();
    for o in openings {
        o.sill += floor::opening_offset(model, wall, o);
        if is_sunk(o) {
            let half = (o.width + cut_allowance(o)) / 2.0;
            sunk.push(DoorCut { u0: o.offset - half, u1: o.offset + half, sill: o.sill, head: o.sill + o.height + cut_allowance(o) });
        }
    }
    sunk.retain(|d| [d.u0, d.u1, d.sill, d.head].iter().all(|v| v.is_finite()) && d.u1 > d.u0);
    WallFloor { drops: floor::wall_drops(model, wall), sunk }
}

/// Push `p` unless it repeats the last point.
fn push(out: &mut Vec<Vec2>, p: Vec2) {
    if out.last().is_none_or(|l| (l.x - p.x).abs() > 1e-9 || (l.y - p.y).abs() > 1e-9) {
        out.push(p);
    }
}

/// The doors open to the level's floor in the bottom edge of a profile.
fn notches(bottom: &[Vec2]) -> impl Iterator<Item = DoorCut> + '_ {
    bottom.windows(2).filter_map(|w| match *w {
        [a, b] if a.y > EPS && (a.y - b.y).abs() < 1e-9 && b.x > a.x => Some(DoorCut { u0: a.x, u1: b.x, sill: 0.0, head: a.y }),
        _ => None,
    })
}

/// The lowest point of the `top` edge over `[u0, u1]`.
fn top_over(top: &[Vec2], u0: f64, u1: f64) -> f64 {
    let mut low = f64::INFINITY;
    for w in top.windows(2) {
        let [p, q] = *w else { continue };
        let (lo, hi) = (p.x.min(q.x).max(u0), p.x.max(q.x).min(u1));
        if hi < lo {
            continue;
        }
        let at = |x: f64| if (q.x - p.x).abs() < 1e-9 { p.y.min(q.y) } else { p.y + (q.y - p.y) * (x - p.x) / (q.x - p.x) };
        low = low.min(at(lo)).min(at(hi));
    }
    low
}

/// Move the bottom edge of `profile` (its `v` measured from the level's floor) down to the floors in
/// `floor`, and open the doors that stand below the level's floor.
pub(crate) fn apply(profile: &mut WallProfile, floor: &WallFloor) {
    if floor.drops.is_empty() || profile.outer.len() < 4 || !profile.outer.iter().all(|p| p.is_finite()) {
        return;
    }
    let len = profile.outer.iter().map(|p| p.x).fold(0.0, f64::max);
    // The bottom edge ends at the first corner on the floor at the wall's far end.
    let Some(end) = profile.outer.iter().skip(1).position(|p| (p.x - len).abs() < 1e-9 && p.y.abs() < 1e-9).map(|i| i + 1) else { return };
    let (bottom, top) = profile.outer.split_at(end + 1);
    let mut doors: Vec<DoorCut> = notches(bottom).chain(floor.sunk.iter().copied()).collect();
    doors.sort_by(|a, b| a.u0.total_cmp(&b.u0));

    let depth_at = |u: f64| floor.drops.iter().find(|d| d.u0 <= u && u <= d.u1).map_or(0.0, |d| d.depth);
    let mut cuts: Vec<f64> = floor.drops.iter().flat_map(|d| [d.u0, d.u1]).chain([0.0, len]).map(|u| u.clamp(0.0, len)).collect();
    cuts.sort_by(f64::total_cmp);
    let mut ring: Vec<Vec2> = Vec::new();
    for w in cuts.windows(2) {
        let [u0, u1] = *w else { continue };
        if u1 - u0 < 1e-9 {
            continue;
        }
        let v = -depth_at((u0 + u1) / 2.0);
        push(&mut ring, Vec2::new(u0, v));
        for d in doors.iter().filter(|d| (u0..u1).contains(&((d.u0 + d.u1) / 2.0))) {
            let head = d.head.min(top_over(top, d.u0, d.u1) - INSET);
            if d.sill > v + EPS {
                let (a, b) = (d.u0.max(INSET), d.u1.min(len - INSET));
                // Clockwise, as the profile's other holes.
                profile.holes.push(vec![Vec2::new(a, head), Vec2::new(b, head), Vec2::new(b, d.sill), Vec2::new(a, d.sill)]);
                continue;
            }
            let (a, b) = (d.u0.max(u0), d.u1.min(u1));
            for p in [Vec2::new(a, v), Vec2::new(a, head), Vec2::new(b, head), Vec2::new(b, v)] {
                push(&mut ring, p);
            }
        }
        push(&mut ring, Vec2::new(u1, v));
    }
    ring.extend_from_slice(top);
    profile.outer = ring;
}
