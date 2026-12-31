//! Openings that reach an edge of their wall: full-height glass, a window up to the roof, a pane from corner to
//! corner.
//!
//! An opening inside its wall is a hole in the wall's profile and a door on the floor is a notch in its bottom.
//! Any other opening is taken out of the outline here, which can leave the wall in several pieces, or none.

use cadcraft_arch::join::polygon_area;
use cadcraft_doc::arch::{Opening, OpeningTop};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

use crate::walls::WallProfile;

/// Wall left beside, over or under an opening narrower than this is cut away with it (metres).
const SLIVER: f64 = 1.5e-3;
/// How far a cut is taken past the edge it reaches.
const PAST: f64 = 4e-3;
/// The least piece of wall worth building (square metres).
const LEAST: f64 = 1e-5;

/// Those of `openings` that are not yet open in `profile`, the profile `elevation_profile` makes for them.
pub(crate) fn reaching<'a>(profile: &WallProfile, openings: &[&'a Opening], roof_top: Option<&[Vec2]>) -> Vec<&'a Opening> {
    let finite = profile.outer.len() >= 3 && profile.outer.iter().all(|p| p.is_finite());
    openings.iter().copied().filter(|o| finite && cut(profile, o, roof_top).is_some()).collect()
}

/// The pieces `profile` (its `v` measured from the wall's bottom) is left in by the `openings` that reach its
/// edges. The profile itself without any, unless two of its holes meet.
pub(crate) fn pieces(profile: WallProfile, openings: &[&Opening], roof_top: Option<&[Vec2]>) -> Vec<WallProfile> {
    if profile.outer.len() < 3 || !profile.outer.iter().all(|p| p.is_finite()) {
        return vec![profile];
    }
    let cuts: Vec<Vec<Vec2>> = openings.iter().filter_map(|o| cut(&profile, o, roof_top)).collect();
    if cuts.is_empty() && !holes_meet(&profile.holes) {
        return vec![profile];
    }
    let line = |ring: &Vec<Vec2>| Polyline::from_points(&cadcraft_arch::poly::ensure_ccw(ring), true);
    // One after the other: loops of one set that overlap would cancel each other out.
    let mut left = vec![line(&profile.outer)];
    for ring in profile.holes.iter().chain(&cuts) {
        let Ok(rest) = boolean_regions(&left, &[line(ring)], BoolOp::Subtract) else { return vec![profile] };
        left = rest;
    }
    let rings: Vec<Vec<Vec2>> = left.iter().map(|r| r.vertices.iter().map(|v| v.p).collect()).collect();
    let (outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().filter(|r| polygon_area(r).abs() > LEAST).partition(|r| polygon_area(r) > 0.0);
    let mut out: Vec<WallProfile> = outer.into_iter().map(|outer| WallProfile::of(from_the_left(outer))).collect();
    for hole in holes {
        let on = hole.first().copied().unwrap_or_default();
        if let Some(piece) = out.iter_mut().find(|p| point_in_polygon(&p.outer, on)) {
            piece.holes.push(hole);
        }
    }
    out.sort_by(|a, b| start(&a.outer).x.total_cmp(&start(&b.outer).x));
    out
}

/// The lowest of the leftmost corners.
fn start(ring: &[Vec2]) -> Vec2 {
    ring.iter().copied().fold(Vec2::new(f64::INFINITY, f64::INFINITY), |a, b| if (b.x, b.y) < (a.x, a.y) { b } else { a })
}

fn from_the_left(mut ring: Vec<Vec2>) -> Vec<Vec2> {
    let from = start(&ring);
    let first = ring.iter().position(|p| *p == from).unwrap_or(0);
    ring.rotate_left(first);
    ring
}

/// Whether `p` lies in the wall as `profile` has it.
fn solid(profile: &WallProfile, p: Vec2) -> bool {
    point_in_polygon(&profile.outer, p) && !profile.holes.iter().any(|h| point_in_polygon(h, p))
}

/// The rough outline of `o` when some of it is still wall, taken past every edge it reaches.
fn cut(profile: &WallProfile, o: &Opening, roof_top: Option<&[Vec2]>) -> Option<Vec<Vec2>> {
    let mut ring = cadcraft_arch::opening_top::rough_outline(o, o.sill, roof_top)?;
    let bound = |f: fn(&Vec2) -> f64| ring.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let ((u0, u1), (v0, v1)) = (bound(|p| p.x), bound(|p| p.y));
    if !(u1 - u0 > 2.0 * SLIVER && v1 - v0 > 2.0 * SLIVER) {
        return None;
    }
    let steps = [0.02, 0.26, 0.5, 0.74, 0.98];
    let still_wall = |p: Vec2| point_in_polygon(&ring, p) && solid(profile, p);
    let any = steps.iter().any(|a| steps.iter().any(|b| still_wall(Vec2::new(u0 + (u1 - u0) * a, v0 + (v1 - v0) * b))));
    if !any {
        return None;
    }
    // Which edges of the wall it reaches: the point a sliver past the middle of that side is outside.
    let open = |u: f64, v: f64| !point_in_polygon(&profile.outer, Vec2::new(u, v));
    let heads = ring.iter().filter(|p| p.y > v0 + SLIVER);
    let low_head = heads.fold(f64::INFINITY, |a, p| a.min(p.y));
    let (mid_u, mid_v) = ((u0 + u1) / 2.0, (v0 + low_head) / 2.0);
    let (left, right, below) = (open(u0 - SLIVER, mid_v), open(u1 + SLIVER, mid_v), open(mid_u, v0 - SLIVER));
    let straight = matches!(o.top, OpeningTop::Square | OpeningTop::Roof);
    // A corner window runs to the mitre, past the wall's centre-line end and past where its
    // rough span alone would stop: take the corner-side edge to the profile's own outer
    // extent, so no sliver of wall is left standing in the corner.
    if let Some(corner) = &o.corner {
        let to_end = matches!(corner.end, cadcraft_doc::arch::WallEnd::End);
        let edge = if to_end { u1 } else { u0 };
        let reach = if to_end {
            profile.outer.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max) + PAST
        } else {
            profile.outer.iter().map(|p| p.x).fold(f64::INFINITY, f64::min) - PAST
        };
        for p in &mut ring {
            if (p.x - edge).abs() <= 1e-9 {
                p.x = reach;
            }
        }
    }
    for p in &mut ring {
        let (at_left, at_right, at_foot) = (p.x < u0 + 1e-9, p.x > u1 - 1e-9, p.y < v0 + 1e-9);
        // A corner of the head that lies on the wall's top, not one already past it.
        let u = p.x.clamp(u0 + SLIVER, u1 - SLIVER);
        let on_top = straight && !at_foot && open(u, p.y + SLIVER) && !open(u, p.y - SLIVER);
        if left && at_left {
            p.x -= PAST;
        } else if right && at_right {
            p.x += PAST;
        }
        if below && at_foot {
            p.y -= PAST;
        } else if on_top {
            p.y += PAST;
        }
    }
    Some(ring)
}

/// Whether two of the holes overlap: windows mulled together, whose rough openings share a post.
fn holes_meet(holes: &[Vec<Vec2>]) -> bool {
    let bounds = |h: &Vec<Vec2>| {
        let inf = f64::INFINITY;
        h.iter().fold((inf, inf, -inf, -inf), |b, p| (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y)))
    };
    let all: Vec<_> = holes.iter().map(bounds).collect();
    let meet = |a: &(f64, f64, f64, f64), b: &(f64, f64, f64, f64)| a.0.max(b.0) < a.2.min(b.2) + SLIVER && a.1.max(b.1) < a.3.min(b.3) + SLIVER;
    all.iter().enumerate().any(|(i, a)| all.iter().skip(i + 1).any(|b| meet(a, b)))
}
