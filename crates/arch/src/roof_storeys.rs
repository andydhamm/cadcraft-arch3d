//! The part of a level that a roof goes over: what no higher storey stands on.
//!
//! Every building keeps the roof over its walls alone, unless that goes into a storey ([`beside_storeys`]). Then the roof
//! ends at the walls of the higher storey. Over such an edge it has neither an eave nor an overhang, and no
//! plane rises from it, so the planes of the other edges run up against the wall. Rooms under the roof, whose walls end
//! below it, and storeys far above it leave it whole.

use crate::roof::{Footprint, FootprintEdge, RoofError, Roofed, building_roof, footprints_of, plane_apex_z};
use crate::roof_cut::{self, Border, IN_LINE, Rings, combine};
use crate::roof_shape::{GableFace, Shaped, common, plane_edges};
use crate::wall_top::{covering_underside, face_crossings, wall_span};
use cadcraft_doc::{ArchModel, Level, Roof, RoofPlane, Wall};
use cadcraft_geom::bool2d::BoolOp;
use cadcraft_geom::{Vec2, point_in_polygon};

/// A strip beside a higher storey that is narrower than twice this gets no roof: its wall stands a little inside the
/// one under it (metres).
const STRIP: f64 = 0.15;
/// Points this close are one (metres).
const SAME: f64 = 1e-5;
/// How far apart the ends of two walls that meet can be (metres).
const GAP: f64 = 1e-3;

/// The least floor of a storey whose outside walls stand round no outline (m²).
const MIN_STOREY: f64 = 4.0;
/// How far a wall has to rise over the roof to come out of it (metres).
const RISES: f64 = 0.01;
/// A roof that reaches no further than this into a storey only touches it (metres).
const INTO: f64 = 0.05;
/// How far past the inner face of a storey's wall a roof has to reach to be in its rooms (metres).
const NEXT: f64 = 0.1;
/// A roof that shares no more ground than this with a room only touches it (m²).
const SLIVER: f64 = 1e-3;
/// A storey this far over the eaves, and over the top of the roof, stands on something else (metres).
const HEADROOM: f64 = 1.0;

/// The outlines among `rings`, each with its holes. A ring that touches itself in a point goes round several.
pub(crate) fn regions(rings: Rings) -> Vec<(Vec<Vec2>, Rings)> {
    let rings: Rings = rings.into_iter().flat_map(untangled).collect();
    let inside = |i: usize| -> usize {
        let Some(p) = rings.get(i).and_then(|r| Some((*r.first()? + *r.get(1)?) / 2.0)) else { return 0 };
        rings.iter().enumerate().filter(|(j, r)| *j != i && point_in_polygon(r, p)).count()
    };
    let depth: Vec<usize> = (0..rings.len()).map(inside).collect();
    let holds = |outer: &[Vec2], hole: &[Vec2]| hole.first().zip(hole.get(1)).is_some_and(|(a, b)| point_in_polygon(outer, (*a + *b) / 2.0));
    let outlines = rings.iter().zip(&depth).filter(|(_, d)| *d % 2 == 0);
    outlines
        .map(|(outer, _)| {
            let holes = rings.iter().zip(&depth).filter(|(h, d)| *d % 2 == 1 && holds(outer, h)).map(|(h, _)| h.clone());
            (outer.clone(), holes.collect())
        })
        .collect()
}

/// `rings` moved outwards by `by`.
fn grown(rings: Rings, by: f64) -> Result<Vec<Rings>, RoofError> {
    regions(rings)
        .into_iter()
        .map(|(outer, holes)| {
            let wide = cadcraft_geom::outset(&outer, &holes, by).map_err(|_| RoofError::Skeleton)?;
            Ok(std::iter::once(wide.outer).chain(wide.holes).collect())
        })
        .collect()
}

/// The outside walls of a higher level round one of its buildings.
#[derive(Clone)]
pub(crate) struct Storey {
    /// Round the walls; without edges when they do not stand round a clear outline.
    outline: Footprint,
    /// The lines of the walls, each with the height of its top.
    walls: Vec<(Vec2, Vec2, f64)>,
    /// The thickness of the thickest.
    thick: f64,
    /// The underside of its floor.
    bottom: f64,
}

/// How a storey and a building of a lower level meet.
#[derive(Clone, Copy, PartialEq)]
enum Meets {
    /// It stands on the building.
    On,
    /// It stands beside it, the two having no more than a wall in common.
    Beside,
}

impl Storey {
    fn is_closed(&self) -> bool {
        !self.outline.edges.is_empty()
    }

    fn meets(&self, fp: &Footprint, thick: f64) -> Result<Option<Meets>, RoofError> {
        let shared = combine(&[fp.outer.clone()], &[self.outline.outer.clone()], BoolOp::Intersect)?;
        let round = |r: &[Vec2]| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| a.dist(*b)).sum::<f64>();
        let area = |r: &[Vec2]| crate::poly::ring_area(r).abs();
        if shared.iter().map(|r| area(r)).sum::<f64>() <= 1e-3 {
            return Ok(None);
        }
        // A strip has its width times half its border for an area.
        let wide = shared.iter().any(|r| 2.0 * area(r) > (self.thick.max(thick) + STRIP) * round(r));
        Ok(Some(if wide { Meets::On } else { Meets::Beside }))
    }

    /// Whether the storey is in the way of a roof of `planes`, which ends at the storeys `over` already: its walls come
    /// out of it, stand past the end of it or all round it, or, when it stands beside the building, rise over all of it.
    fn ends(&self, planes: &[RoofPlane], meets: Meets, over: &[&Footprint]) -> bool {
        let covering = || planes.iter().filter(|p| p.is_covering());
        let top = covering().map(|p| plane_apex_z(p) + upright(p)).fold(f64::NEG_INFINITY, f64::max);
        let eaves = covering().map(|p| p.eave_z).fold(f64::NEG_INFINITY, f64::max);
        if self.bottom > top && self.bottom > eaves + HEADROOM {
            return false;
        }
        let mut heights = self.walls.iter().flat_map(|(a, b, z)| roof_along(planes, *a, *b).into_iter().map(move |roof| (*z, roof))).peekable();
        match meets {
            // None of its walls stands over the roof: that lies wholly within the storey, inside its rooms.
            Meets::On if heights.peek().is_none() => self.is_closed(),
            Meets::On => heights.any(|(wall, roof)| wall > roof + RISES) || self.stands_past(planes, over),
            Meets::Beside => heights.peek().is_some() && heights.all(|(wall, _)| wall > top - RISES),
        }
    }

    /// Whether any of `planes` goes into it: lies between its walls, over the underside of its floor and under their tops.
    /// One without an outline has no rooms yet: there a wall has to go through the roof.
    fn is_entered(&self, planes: &[RoofPlane]) -> bool {
        if !self.is_closed() {
            let through = |p: &RoofPlane, (a, b, top): &(Vec2, Vec2, f64)| {
                let heights = roof_along(std::slice::from_ref(p), *a, *b);
                heights.into_iter().any(|z| z > self.bottom + INTO && z - upright(p) < top - INTO)
            };
            return planes.iter().filter(|p| p.is_covering()).any(|p| self.walls.iter().any(|w| through(p, w)));
        }
        let top = self.walls.iter().map(|w| w.2).fold(f64::NEG_INFINITY, f64::max);
        let near: Vec<&RoofPlane> =
            planes.iter().filter(|p| plane_apex_z(p) + upright(p) > self.bottom + INTO && boxes_meet(&p.ring, &self.outline.outer)).collect();
        if near.is_empty() {
            return false;
        }
        let within = cadcraft_geom::inset(&crate::poly::ensure_ccw(&self.outline.outer), &[], self.thick + NEXT).unwrap_or_default();
        let rooms: Rings = if within.is_empty() { vec![self.outline.outer.clone()] } else { within.into_iter().map(|r| r.outer).collect() };
        near.into_iter().any(|p| {
            let shared = combine(std::slice::from_ref(&p.ring), &rooms, BoolOp::Intersect);
            shared.is_err()
                || shared.into_iter().flatten().filter(|r| area(r) > SLIVER).any(|r| {
                    let heights = || r.iter().filter_map(|at| crate::ceiling::underside_z_of(p, *at));
                    let (low, high) = (heights().fold(f64::INFINITY, f64::min), heights().fold(f64::NEG_INFINITY, f64::max));
                    high + upright(p) > self.bottom + INTO && low < top - INTO
                })
        })
    }

    /// Whether some of its walls stand where neither `planes` nor the storeys `over` are: a room under the roof has all
    /// of them under it.
    fn stands_past(&self, planes: &[RoofPlane], over: &[&Footprint]) -> bool {
        let covering = || planes.iter().filter(|p| p.is_covering());
        self.outline.edges.iter().any(|e| {
            let (dir, len) = ((e.b - e.a).normalized(), e.a.dist(e.b));
            // In the middle of the walls, so that one flush with the end of the roof is under it.
            let from = e.a + dir.perp() * (self.thick / 2.0);
            let steps = (len / STRIP).ceil().max(1.0);
            let bare = |k: &f64| {
                let p = from + dir * (len * (k + 0.5) / steps);
                !covering().any(|q| point_in_polygon(&q.ring, p)) && !over.iter().any(|fp| point_in_polygon(&fp.outer, p))
            };
            let places = (0..steps as u32).map(f64::from).filter(bare).count();
            places as f64 * len / steps > self.thick + 2.0 * STRIP
        })
    }
}

/// How thick `plane` is straight up.
fn upright(plane: &RoofPlane) -> f64 {
    plane.thickness.max(0.0) * plane.slope.hypot(1.0)
}

/// The heights of the top of a roof of `planes` along the line from `a` to `b`, where it covers it: at both ends and in
/// the middle of every stretch between two borders of planes.
fn roof_along(planes: &[RoofPlane], a: Vec2, b: Vec2) -> Vec<f64> {
    let (dir, len) = ((b - a).normalized(), a.dist(b));
    let mut stops = vec![0.0, len];
    let covering = || planes.iter().filter(|p| p.is_covering());
    stops.extend(covering().flat_map(|p| face_crossings(&p.ring, a, dir)).filter(|u| *u > 0.0 && *u < len));
    stops.sort_by(f64::total_cmp);
    let height = |u: f64| {
        let over = covering().filter_map(|p| Some(covering_underside(p, a + dir * u)? + upright(p)));
        over.max_by(f64::total_cmp)
    };
    let stretches = stops.iter().zip(stops.iter().skip(1)).filter(|(u, v)| *v - *u > SAME);
    stretches
        .flat_map(|(u, v)| {
            let step = (v - u).min(4e-4) / 4.0;
            [u + step, (u + v) / 2.0, v - step]
        })
        .filter_map(height)
        .collect()
}

/// The storeys on the level `l`: its closed outlines, and what its other outside walls enclose together.
fn storeys_on(model: &ArchModel, l: &Level) -> Vec<Storey> {
    let bottom = l.elevation - if l.structure.is_finite() { l.structure.max(0.0) } else { 0.0 };
    let top = |w: &Wall| wall_span(model, w).map_or(l.elevation, |(_, top)| top);
    let closed = footprints_of(model, l.index, false);
    let mut out: Vec<Storey> = Vec::new();
    for outline in closed {
        let walls = || outline.edges.iter().filter_map(|e| Some((e, model.wall(e.wall)?)));
        let lines = walls().map(|(e, w)| (e.a, e.b, top(w))).collect();
        let thick = walls().map(|(_, w)| w.thickness).fold(0.0, f64::max);
        out.push(Storey { walls: lines, thick, bottom, outline });
    }
    let known = |w: &Wall| {
        let mid = (w.start + w.end) / 2.0;
        out.iter().any(|s| s.outline.edges.iter().any(|e| e.wall == w.id) || point_in_polygon(&s.outline.outer, mid))
    };
    let stands = |w: &Wall| w.exterior && !w.divider && crate::room::wall_on_level(model, w, l.index) && w.start.is_finite() && w.end.is_finite();
    let loose: Vec<&Wall> = model.walls.iter().filter(|w| stands(w) && !known(w)).collect();
    let open = joined(&loose).into_iter().filter_map(|walls| {
        let outer = hull(walls.iter().flat_map(|w| [w.start, w.end]).collect());
        let thick = walls.iter().map(|w| w.thickness).fold(0.0, f64::max);
        let lines = walls.iter().map(|w| (w.start, w.end, top(w))).collect();
        (crate::poly::ring_area(&outer).abs() >= MIN_STOREY).then(|| Storey {
            outline: Footprint { outer, ..Default::default() },
            walls: lines,
            thick,
            bottom,
        })
    });
    let open: Vec<Storey> = open.collect();
    out.extend(open);
    out
}

/// `walls` in groups of those that end at one another.
fn joined<'a>(walls: &[&'a Wall]) -> Vec<Vec<&'a Wall>> {
    let touch = |a: &Wall, b: &Wall| {
        let reach = (a.thickness + b.thickness) / 2.0 + GAP;
        let ends_at = |p: &Wall, q: &Wall| [p.start, p.end].iter().any(|e| crate::poly::point_segment_dist(*e, q.start, q.end) <= reach);
        ends_at(a, b) || ends_at(b, a)
    };
    let mut groups: Vec<Vec<&Wall>> = Vec::new();
    for w in walls {
        let (with, mut rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| g.iter().any(|o| touch(o, w)));
        rest.push(with.into_iter().flatten().chain([*w]).collect());
        groups = rest;
    }
    groups
}

/// The convex outline round `points`, counter-clockwise.
fn hull(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|p, q| p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y)));
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = Vec::new();
        for p in points {
            while let [.., a, b] = out.as_slice()
                && (*b - *a).cross(*p - *a) <= 1e-9
            {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut points.iter());
    out.extend(half(&mut points.iter().rev()));
    out
}

/// One building of a level that higher storeys are in the way of a roof on.
#[derive(Clone, Debug, Default)]
pub(crate) struct Building {
    whole: Footprint,
    /// `whole` with the corners that are in line with one another and with those of the storeys put in one line.
    straight: Footprint,
    /// What of it lies beside those storeys, the largest part first; nothing when they stand on all of it.
    open: Vec<Footprint>,
    /// The outlines of the storeys.
    over: Vec<Footprint>,
}

/// What of `buildings`, the outlines of `level`, `roof` goes over, the largest part first: all but what lies under a
/// higher storey that is in its way.
///
/// # Errors
/// [`RoofError::Covered`] when nothing is left, and [`RoofError::OpenStorey`] when a storey in the way has no outline.
pub(crate) fn open_parts(model: &ArchModel, level: u32, roof: &Roof, buildings: Vec<Footprint>) -> Result<Vec<Footprint>, RoofError> {
    let storeys = storeys_over(model, level);
    if storeys.is_empty() || buildings.is_empty() {
        return Ok(buildings);
    }
    let mut out = Vec::new();
    for fp in buildings {
        let over = building_roof(model, level, roof, fp.clone()).ok();
        match open_part(model, level, roof, (&fp, over.as_ref()), &storeys) {
            Ok(Some(b)) => out.extend(b.open),
            Err(RoofError::OpenStorey) => return Err(RoofError::OpenStorey),
            Ok(None) | Err(_) => out.push(fp),
        }
    }
    if out.is_empty() {
        return Err(RoofError::Covered);
    }
    out.sort_by(|a, b| area(&b.outer).total_cmp(&area(&a.outer)));
    Ok(out)
}

/// The roofs of the buildings of a level: those in `made`, over the walls alone, but where one goes into the rooms of a
/// higher storey, or there is none, one that ends at the storeys, and what that had to give up.
///
/// # Errors
/// Why `made` is none, when no storey is to blame; [`RoofError::Covered`] when nothing is left to roof, and
/// [`RoofError::OpenStorey`] when a storey without an outline is in the way of a new roof over all of the buildings.
pub(crate) fn beside_storeys(
    model: &ArchModel,
    level: u32,
    roof: &Roof,
    made: Result<Roofed, RoofError>,
) -> Result<(Vec<Shaped>, Option<Fit>), RoofError> {
    let storeys = storeys_over(model, level);
    if storeys.is_empty() {
        return made.map(|made| (made.into_iter().filter_map(|(_, made)| made).collect(), None));
    }
    let (made, why) = match made {
        Ok(made) => (made, None),
        Err(why) => (footprints_of(model, level, true).into_iter().map(|fp| (fp, None)).collect(), Some(why)),
    };
    let (mut out, mut fit, mut covered) = (Vec::new(), None, false);
    let mut blocked = 0;
    for (fp, over) in made {
        let b = match open_part(model, level, roof, (&fp, over.as_ref()), &storeys) {
            Ok(b) => b,
            Err(RoofError::OpenStorey) => {
                // As it was while that fits the walls, else over them all.
                let was = as_it_was(model, level, roof, &fp);
                blocked += usize::from(was.is_none());
                out.extend(was.or(over));
                fit = Some(Fit::Open);
                continue;
            }
            Err(_) => None,
        };
        let made = match b {
            None => over.map(|made| (made, None)).ok_or(RoofError::Skeleton),
            Some(b) if b.open.is_empty() => {
                covered = true;
                continue;
            }
            Some(b) => roofed(model, level, roof, &b, over.as_ref()),
        };
        match (made, why) {
            // Asked for over all the walls it is refused: then it is not made plain either.
            (Ok((_, Some(Fit::Plain))) | Err(_), Some(why)) => return Err(why),
            (Ok((made, less)), _) => {
                out.push(made);
                fit = fit.max(less);
            }
            (Err(_), None) => {}
        }
    }
    if blocked > 0 && blocked == out.len() && roof.planes.is_empty() {
        return Err(RoofError::OpenStorey);
    }
    match out.is_empty() {
        false => Ok((out, fit)),
        true if covered => Err(RoofError::Covered),
        true => Err(why.unwrap_or(RoofError::Skeleton)),
    }
}

/// The planes and edges that `roof` has over the building `fp` already, when all of their eaves are still where its walls
/// ask for them.
fn as_it_was(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint) -> Option<Shaped> {
    let own = |p: &&RoofPlane| p.eave_wall.is_some_and(|w| fp.edges.iter().any(|e| e.wall == w));
    let planes: Vec<RoofPlane> = roof.planes.iter().filter(own).cloned().collect();
    let least = |wall| planes.iter().filter(|p| p.eave_wall == Some(wall)).map(|p| p.eave_z).fold(f64::INFINITY, f64::min);
    let fits = |p: &RoofPlane| {
        let (a, b) = (Vec2::new(p.base_edge[0], p.base_edge[1]), Vec2::new(p.base_edge[2], p.base_edge[3]));
        fp.edges.iter().filter(|e| Some(e.wall) == p.eave_wall).any(|e| {
            let (dir, past) = ((e.b - e.a).normalized(), crate::roof_eaves::past(model, roof, e));
            let off = |q: Vec2| (dir.cross(q - e.a) + past).abs() < IN_LINE;
            let within = |q: Vec2| (-past - IN_LINE..=e.a.dist(e.b) + past + IN_LINE).contains(&(q - e.a).dot(dir));
            let raised = matches!(p.part, cadcraft_doc::arch::PlanePart::Deck);
            (raised || off(a) && off(b) && within(a) && within(b)) && (least(e.wall) - crate::roof_eaves::eave_at(model, level, e.wall)).abs() < SAME
        })
    };
    if planes.is_empty() || !planes.iter().filter(|p| p.is_covering() && p.eave_z <= p.eave_wall.map_or(f64::INFINITY, least) + SAME).all(fits) {
        return None;
    }
    let borders = |q: Vec2| planes.iter().any(|p| edges_of(&p.ring).any(|(a, b)| crate::poly::point_segment_dist(q, a, b) < 1e-4));
    let edges = roof.edges.iter().filter(|e| borders(e.a) && borders(e.b)).cloned().collect();
    Some((planes, edges))
}

fn area(ring: &[Vec2]) -> f64 {
    crate::poly::ring_area(ring).abs()
}

/// The storeys on the levels over `level`.
fn storeys_over(model: &ArchModel, level: u32) -> Vec<Storey> {
    let height = |i: u32| model.levels.iter().find(|l| l.index == i).map(|l| l.elevation).filter(|z| z.is_finite());
    let Some(here) = height(level) else { return Vec::new() };
    let higher: Vec<&Level> = model.levels.iter().filter(|l| l.elevation.is_finite() && l.elevation > here + 1e-6).collect();
    if higher.is_empty() {
        return Vec::new();
    }
    // A curved wall stands as its facets.
    let flat = crate::flat::has_curves(model).then(|| crate::flat::flatten(model));
    let model = flat.as_ref().map_or(model, |f| &f.model);
    higher.into_iter().flat_map(|l| storeys_on(model, l)).collect()
}

/// The closed outlines of the storeys on the levels over `level`.
pub(crate) fn outlines_over(model: &ArchModel, level: u32) -> Vec<Footprint> {
    storeys_over(model, level).into_iter().filter(Storey::is_closed).map(|s| s.outline).collect()
}

/// The building `fp` and `storeys` with corners that are in line, but for the rounding of their coordinates, put in one
/// line: along the sides of the building and square to them.
pub(crate) fn straightened(fp: &Footprint, storeys: &[&Storey]) -> (Footprint, Vec<Storey>) {
    // The way most of the walls run, a quarter turn being none.
    let turn = fp.edges.iter().fold(Vec2::ZERO, |sum, e| {
        let d = e.b - e.a;
        let four = 4.0 * d.y.atan2(d.x);
        sum + Vec2::new(four.cos(), four.sin()) * d.dot(d)
    });
    let angle = turn.y.atan2(turn.x) / 4.0;
    let (u, v) = (Vec2::new(angle.cos(), angle.sin()), Vec2::new(-angle.sin(), angle.cos()));
    let origin = fp.outer.first().copied().unwrap_or_default();
    let corners = || fp.outer.iter().map(|p| (*p, true)).chain(storeys.iter().flat_map(|s| s.outline.outer.iter().map(|p| (*p, false))));
    let lines = |axis: Vec2| -> Vec<(f64, f64, f64)> {
        let mut at: Vec<(f64, bool)> = corners().map(|(p, own)| ((p - origin).dot(axis), own)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64, f64)> = Vec::new();
        while let Some((first, _)) = at.first().copied() {
            let n = at.iter().take_while(|(x, _)| x - first <= IN_LINE).count();
            let of: Vec<(f64, bool)> = at.drain(..n).collect();
            let last = of.last().map_or(first, |l| l.0);
            // The line of the building's own wall where one lies there.
            let own: Vec<f64> = of.iter().filter(|(_, own)| *own).map(|(x, _)| *x).collect();
            let line = if own.is_empty() { (first + last) / 2.0 } else { own.iter().sum::<f64>() / own.len() as f64 };
            if last - first > ROUNDED {
                out.push((first, last, line));
            }
        }
        out
    };
    let (us, vs) = (lines(u), lines(v));
    let moved = |p: Vec2| {
        let by = |lines: &[(f64, f64, f64)], axis: Vec2| {
            let x = (p - origin).dot(axis);
            lines.iter().find(|(lo, hi, _)| x > lo - SAME && x < hi + SAME).map_or(Vec2::ZERO, |(_, _, to)| axis * (to - x))
        };
        p + by(&us, u) + by(&vs, v)
    };
    let laid = |fp: &Footprint| {
        let outer: Vec<Vec2> = fp.outer.iter().map(|p| moved(*p)).collect();
        let ends = outer.iter().zip(outer.iter().cycle().skip(1));
        let edges = fp.edges.iter().zip(ends).map(|(e, (a, b))| FootprintEdge { a: *a, b: *b, ..e.clone() }).collect();
        Footprint::round(edges, fp.holes.clone())
    };
    let storey = |s: &&Storey| {
        if !s.is_closed() {
            return (*s).clone();
        }
        let walls = s.walls.iter().map(|(a, b, z)| (moved(*a), moved(*b), *z)).collect();
        Storey { outline: laid(&s.outline), walls, ..(*s).clone() }
    };
    (laid(fp), storeys.iter().map(storey).collect())
}

/// What the sum of a few coordinates is off by (metres).
const ROUNDED: f64 = 1e-9;

/// The building `whole`, whose roof over the walls alone is `made`, with what of it lies beside the storeys that are in
/// the way of that roof; `None` when none of them is.
fn open_part(
    model: &ArchModel,
    level: u32,
    roof: &Roof,
    (whole, made): (&Footprint, Option<&Shaped>),
    storeys: &[Storey],
) -> Result<Option<Building>, RoofError> {
    let near: Vec<&Storey> = storeys.iter().filter(|s| boxes_meet(&s.outline.outer, &whole.outer)).collect();
    if near.is_empty() || made.is_some_and(|(planes, _)| !near.iter().any(|s| s.is_entered(planes))) {
        return Ok(None);
    }
    let (fp, storeys) = straightened(whole, &near);
    let thick = fp.edges.iter().filter_map(|e| model.wall(e.wall)).map(|w| w.thickness).fold(0.0, f64::max);
    let mut left: Vec<(&Storey, Meets)> = Vec::new();
    for s in &storeys {
        match s.meets(&fp, thick)? {
            // How far one without an outline reaches is known by its walls alone.
            Some(Meets::Beside) if !s.is_closed() => {}
            Some(meets) => left.push((s, meets)),
            None => {}
        }
    }
    let mut over: Vec<&Footprint> = Vec::new();
    let mut open = vec![fp.clone()];
    let mut roofs = made.map(|(planes, _)| planes.clone()).or_else(|| planes_of(model, level, roof, whole));
    // The roof beside one storey is lower than one over the whole building, and another storey may come out of it.
    while !left.is_empty() && !open.is_empty() {
        // Where there is no such roof to compare them with, all storeys with an outline are in the way.
        let ends =
            |(s, meets): &(&Storey, Meets)| roofs.as_ref().map_or(s.is_closed(), |planes| s.is_entered(planes) && s.ends(planes, *meets, &over));
        let (more, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(ends);
        if more.is_empty() {
            break;
        }
        if more.iter().any(|(s, _)| !s.is_closed()) {
            return Err(RoofError::OpenStorey);
        }
        over.extend(more.iter().map(|(s, _)| &s.outline));
        left = rest;
        open = beside(&fp, &over)?;
        if !left.is_empty() {
            let made: Option<Vec<Vec<RoofPlane>>> = open.iter().map(|part| planes_of(model, level, roof, part)).collect();
            roofs = made.map(|made| made.concat());
        }
    }
    if over.is_empty() {
        return Ok(None);
    }
    open.sort_by(|a, b| area(&b.outer).total_cmp(&area(&a.outer)));
    let over = over.into_iter().cloned().collect();
    Ok(Some(Building { open, over, whole: whole.clone(), straight: fp }))
}

/// The planes of `roof` over `fp`, a building or a part of one, or those of the plain roof when it does not fit there.
fn planes_of(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint) -> Option<Vec<RoofPlane>> {
    let made = |model: &ArchModel, roof: &Roof| {
        if fp.meets_storey() {
            return part_roof(model, level, roof, fp, (0..LEAST, Border::Any)).map(|p| p.shaped.0);
        }
        building_roof(model, level, roof, fp.clone()).map(|(planes, _)| planes)
    };
    let plain = |_| made(&crate::roof_eaves::without_own(model), &Roof { shape: Default::default(), ..roof.clone() });
    made(model, roof).or_else(plain).ok()
}

fn boxes_meet(a: &[Vec2], b: &[Vec2]) -> bool {
    let ([a0, a1, a2, a3], [b0, b1, b2, b3]) = (roof_cut::bounds(a), roof_cut::bounds(b));
    a0 <= b2 && b0 <= a2 && a1 <= b3 && b1 <= a3
}

/// What a roof beside a higher storey had to give up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// Some of the overhang of the eaves next to the storey.
    LessOverhang,
    /// Some of the overhang of all its eaves.
    LessAllRound,
    /// Slopes made for the part: it has those of the roof over the whole building.
    CutOff,
    /// Its gable ends.
    Sloped,
    /// Its style.
    Plain,
    /// Its end at the storey.
    Through,
    /// The same, or it stays as it was: the storey's walls stand round no clear outline.
    Open,
}

impl std::fmt::Display for Fit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Fit::LessOverhang => "the overhang of the eaves next to the higher storey is less, as there is no room for all of it",
            Fit::LessAllRound => {
                "the overhang is less on all sides of the part beside the higher storey, as there is no room for all of it at the storey"
            }
            Fit::CutOff => "it is the roof of the whole building cut off at the higher storey",
            Fit::Sloped => "it slopes down to its gable ends beside the higher storey, as nothing else is left there to rise from",
            Fit::Plain => "it has plain slopes beside the higher storey, as its style does not fit there",
            Fit::Through => "no roof that ends at the higher storey fits here, so it goes on through it",
            Fit::Open => return RoofError::OpenStorey.fmt(f),
        })
    }
}

/// The planes and edges of `roof` over the building `b`, whose roof over the walls alone is `whole`, and what it had to
/// give up for the higher storeys on it.
///
/// It is taken only when it is one whole roof beside the storeys: that made for the parts there, with the ends that the
/// building has, or what the storeys leave of `whole`. A roof of one plane keeps that plane. After that it gets less
/// overhang, first of the eaves next to the storeys alone, and at last it is `whole` uncut.
fn roofed(model: &ArchModel, level: u32, roof: &Roof, b: &Building, whole: Option<&Shaped>) -> Result<(Shaped, Option<Fit>), RoofError> {
    let ended = crate::roof_shape::with_ends(model, roof, &b.whole);
    let bare = b.open.iter().any(|fp| crate::roof_shape::all_gables(&ended, fp));
    let parts = |tries: std::ops::Range<usize>, border: Border| -> Result<(Shaped, Option<Fit>), RoofError> {
        let made = b.open.iter().map(|fp| part_roof(&ended, level, roof, fp, (tries.clone(), border))).collect::<Result<Vec<_>, _>>()?;
        let less = made.iter().map(|p| p.tried).max().and_then(|n| match n {
            0 => None,
            n if n < ALL_ROUND => Some(Fit::LessOverhang),
            _ => Some(Fit::LessAllRound),
        });
        let shaped = roof_cut::together(made.into_iter().map(|p| (p.shaped, p.real)).collect(), border)?;
        if shaped.0.is_empty() { Err(RoofError::Skeleton) } else { Ok((shaped, less.max(bare.then_some(Fit::Sloped)))) }
    };
    let over = |fp: &Footprint| building_roof(model, level, roof, fp.clone()).ok();
    let straight = std::cell::OnceCell::new();
    let cut = |border: Border| {
        let made = whole.and_then(|(planes, _)| cut_off(model, roof, b, (planes, border)));
        let again = || cut_off(model, roof, b, (&straight.get_or_init(|| over(&b.straight)).as_ref()?.0, border));
        made.or_else(again).map(|made| (made, Some(Fit::CutOff)))
    };
    let mut why = RoofError::Skeleton;
    if bare || crate::roof_shape::is_single(model, roof, &b.whole) {
        if let Some(made) = cut(Border::Level) {
            return Ok(made);
        }
    }
    match parts(0..1, Border::Level) {
        Ok(made) => return Ok(made),
        Err(e) => why = if e.is_shape() { e } else { why },
    }
    if let Some(made) = cut(Border::Level) {
        return Ok(made);
    }
    // A roof that has steps without any storey keeps them.
    let outline = crate::roof_eaves::outline(model, roof, &b.whole);
    let stepped = whole.zip(outline.ok()).is_some_and(|((planes, _), o)| !roof_cut::is_whole(planes, &[o], Border::Level));
    if stepped && let Some(made) = cut(Border::Any).or_else(|| parts(0..1, Border::Any).ok()) {
        return Ok(made);
    }
    for from in 0..LEAST {
        if let Ok(made) = parts(from..LEAST, Border::Level) {
            return Ok(made);
        }
    }
    if !roof.shape.is_plain() {
        let simple = Roof { shape: Default::default(), ..roof.clone() };
        if let Ok((made, fit)) = roofed(model, level, &simple, b, over_plain(model, level, &simple, b).as_ref())
            && fit != Some(Fit::Through)
        {
            return Ok((made, Some(Fit::Plain)));
        }
    }
    whole.cloned().map(|made| (made, Some(Fit::Through))).ok_or(why)
}

fn over_plain(model: &ArchModel, level: u32, simple: &Roof, b: &Building) -> Option<Shaped> {
    building_roof(model, level, simple, b.whole.clone()).ok()
}

/// The parts of the overhang tried after all of it, the largest first.
const LESS: [f64; 5] = [0.75, 0.5, 0.25, 0.1, 0.0];
/// The tries of [`part_roof`] from this one on have less overhang on all sides.
const ALL_ROUND: usize = 1 + LESS.len();
/// How many there are.
const LEAST: usize = ALL_ROUND + LESS.len();

/// The roof over one part of a building.
struct PartRoof {
    shaped: Shaped,
    /// Its outline.
    real: Footprint,
    /// The number of the try it is from.
    tried: usize,
}

/// The roof over the part `fp` of a building with as much of the overhang as there is room for: with more, the eaves
/// would cross one another or run on past a corner of the storey beside them. The first of the `tries` has all of it,
/// the next ones less at the eaves next to the storey, the last ones less on all sides. The slopes do at their borders
/// what `border` says.
fn part_roof(
    model: &ArchModel,
    level: u32,
    roof: &Roof,
    fp: &Footprint,
    (tries, border): (std::ops::Range<usize>, Border),
) -> Result<PartRoof, RoofError> {
    let mut why = RoofError::BadFootprint;
    for tried in tries {
        let less = tried.checked_sub(1).map(|n| (LESS.get(n % LESS.len()).copied().unwrap_or(0.0), n >= LESS.len()));
        let (shy, wish);
        let (model, roof) = match less {
            None => (model, roof),
            Some((k, true)) => {
                let mut all = model.clone();
                all.walls.iter_mut().filter_map(|w| w.roof_overhang.as_mut()).for_each(|o| *o *= k);
                (shy, wish) = (all, Roof { overhang: roof.overhang * k, ..roof.clone() });
                (&shy, &wish)
            }
            Some((k, false)) => {
                shy = with_less_there(model, roof, fp, k);
                (&shy, roof)
            }
        };
        let by: Vec<f64> = fp.edges.iter().map(|e| crate::roof_eaves::past(model, roof, e)).collect();
        if tried > 0 && by.iter().all(|b| *b <= 0.0) && less.is_some_and(|(k, _)| k > 0.0) {
            continue;
        }
        let Some((real, _)) = roof_cut::moved(fp, &by).zip(roof_cut::widened(fp, &by)) else { continue };
        why = match building_roof(model, level, roof, fp.clone()) {
            Ok(shaped) if roof_cut::is_whole(&shaped.0, std::slice::from_ref(&real.fp), border) => {
                return Ok(PartRoof { shaped, real: real.fp, tried });
            }
            Ok(_) => RoofError::Skeleton,
            Err(why) => why,
        };
    }
    Err(why)
}

/// `model` with the overhang times `k` over the walls of `fp` whose eaves are next to a storey.
fn with_less_there(model: &ArchModel, roof: &Roof, fp: &Footprint, k: f64) -> ArchModel {
    let mut shy = model.clone();
    let n = fp.edges.len();
    let against = |i: usize| fp.edges.get(i % n).is_some_and(|e| e.against);
    let next = |id| fp.edges.iter().enumerate().any(|(i, e)| e.wall == id && !e.against && (against(i + 1) || against(i + n - 1)));
    for w in shy.walls.iter_mut().filter(|w| next(w.id)) {
        w.roof_overhang = Some(crate::roof_eaves::overhang_at(model, roof, w.id) * k);
    }
    shy
}

/// What is left of `planes`, the roof over all of `b`, beside the storeys, when that is one whole roof there.
fn cut_off(model: &ArchModel, roof: &Roof, b: &Building, (planes, border): (&[RoofPlane], Border)) -> Option<Shaped> {
    let mut bands = bands(model, roof, b);
    if !planes.iter().all(RoofPlane::is_covering) {
        return cut_deck(planes, left_open(model, roof, b, &bands).ok()?);
    }
    let through = eaves_through(planes, &bands).and_then(|planes| cut_at(model, roof, b, &bands, (&planes, border)));
    through.or_else(|| {
        // Where the corner is no simple one the eaves end before it.
        bands.retain(|b| !b.open);
        cut_at(model, roof, b, &bands, (planes, border))
    })
}

/// What is left of a flat roof with a parapet, and of the parapet, where the storeys take nothing.
fn cut_deck(planes: &[RoofPlane], (real, off): (Vec<Footprint>, Rings)) -> Option<Shaped> {
    let far = planes.iter().flat_map(|p| p.ring.iter().copied()).chain(off.iter().flatten().copied()).collect::<Vec<_>>();
    let [x0, y0, x1, y1] = roof_cut::bounds(&far);
    let box_round = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| {
        let (dx, dy) = (if x == x0 { -1.0 } else { 1.0 }, if y == y0 { -1.0 } else { 1.0 });
        Vec2::new(x + dx, y + dy)
    });
    let mut taken: Rings = Vec::new();
    for ring in off {
        taken = combine(&taken, &[ring], BoolOp::Union).ok()?;
    }
    let left = Footprint { outer: box_round.to_vec(), holes: taken, ..Footprint::default() };
    let mut planes = roof_cut::cut(planes, &left).ok()?;
    planes.retain(|p| area(&p.ring) > SLIVER);
    let sound = planes.iter().any(RoofPlane::is_covering) && planes.iter().all(|p| crate::poly::is_simple(&p.ring));
    let edges = real.iter().flat_map(|fp| crate::roof_shape::outline_edges(fp, &planes)).collect();
    sound.then_some((planes, edges))
}

fn cut_at(model: &ArchModel, roof: &Roof, b: &Building, bands: &[Band], (planes, border): (&[RoofPlane], Border)) -> Option<Shaped> {
    let (real, _) = left_open(model, roof, b, bands).ok()?;
    let slit = |(i, fp): (usize, &Footprint)| real.iter().skip(i + 1).any(|o| roof_cut::side_by_side(fp, o));
    if border == Border::Level && real.iter().enumerate().any(slit) {
        return None;
    }
    let made = real.iter().map(|fp| {
        let planes = roof_cut::cut(planes, fp).ok()?;
        let edges = plane_edges(fp, &planes);
        Some((planes, edges))
    });
    let (planes, edges): (Vec<_>, Vec<_>) = made.collect::<Option<Vec<_>>>()?.into_iter().unzip();
    Some((planes.concat(), edges.concat())).filter(|(planes, _)| roof_cut::is_whole(planes, &real, border))
}

/// The strip in front of a stretch of wall that the overhang covers.
struct Band {
    /// The wall's line, along the outline of the building.
    from: Vec2,
    dir: Vec2,
    /// How far the roof reaches past it.
    past: f64,
    ring: Vec<Vec2>,
    /// Whether the roof ends there with an eave, and not at a storey over the wall.
    open: bool,
}

/// The bands in front of the walls of `b`; those under a storey a little wider.
fn bands(model: &ArchModel, roof: &Roof, b: &Building) -> Vec<Band> {
    let mut out = Vec::new();
    for e in &b.straight.edges {
        let dir = (e.b - e.a).normalized();
        let past = crate::roof_eaves::past(model, roof, e);
        let mut band = |from: f64, to: f64, open: bool| {
            let out_by = -dir.perp() * if open { past } else { past + STRIP };
            let (p, q) = (e.a + dir * from, e.a + dir * to);
            out.push(Band { from: e.a, dir, past, ring: vec![p + out_by, q + out_by, q, p], open });
        };
        let own = b.open.iter().flat_map(|fp| &fp.edges).filter(|o| !o.against);
        let seen = own.filter_map(|o| common(e.a, e.b, o.a, o.b, SAME));
        let seen: Vec<(f64, f64)> = seen.map(|(p, q)| ((p - e.a).dot(dir), (q - e.a).dot(dir))).collect();
        if past > SAME {
            seen.iter().for_each(|(from, to)| band(*from, *to, true));
        }
        rest_of(e.a.dist(e.b), seen).into_iter().for_each(|(from, to)| band(from, to, false));
    }
    out
}

/// `planes` with every eave going on as far as its wall: at an inner corner the slope over the other wall takes its half
/// of the corner, and when a storey stands on that wall there is no other half.
fn eaves_through(planes: &[RoofPlane], bands: &[Band]) -> Option<Vec<RoofPlane>> {
    let mut planes = planes.to_vec();
    let rises_from = |p: &RoofPlane, band: &Band| {
        let (a, b) = (Vec2::new(p.base_edge[0], p.base_edge[1]), Vec2::new(p.base_edge[2], p.base_edge[3]));
        let off = band.dir.cross(a - band.from);
        (b - a).dot(band.dir) > 0.0 && (off + band.past).abs() < IN_LINE && (band.dir.cross(b - band.from) - off).abs() < IN_LINE
    };
    for shut in bands.iter().filter(|b| !b.open) {
        for open in bands.iter().filter(|b| b.open && b.dir.cross(shut.dir).abs() > 0.5) {
            let corner = combine(std::slice::from_ref(&shut.ring), std::slice::from_ref(&open.ring), BoolOp::Intersect).ok()?;
            let Some(corner) = corner.into_iter().max_by(|a, b| area(a).total_cmp(&area(b))).filter(|r| area(r) > SAME) else { continue };
            let Some(gives) = planes.iter().position(|p| rises_from(p, shut)) else { continue };
            let half = combine(std::slice::from_ref(&planes.get(gives)?.ring), std::slice::from_ref(&corner), BoolOp::Intersect).ok()?;
            let [half] = half.as_slice() else { continue };
            let takes = (0..planes.len()).filter(|i| planes.get(*i).is_some_and(|p| rises_from(p, open)));
            let joined = takes.filter_map(|i| Some((i, crate::roof_shape::join_rings(&planes.get(i)?.ring, half)?))).next();
            let left = combine(std::slice::from_ref(&planes.get(gives)?.ring), std::slice::from_ref(half), BoolOp::Subtract).ok()?;
            let (Some((i, joined)), [left]) = (joined, left.as_slice()) else { continue };
            let taker = planes.get_mut(i)?;
            taker.base_edge = eave_of(&joined, open);
            taker.ring = joined;
            planes.get_mut(gives)?.ring = crate::poly::ensure_ccw(left);
        }
    }
    Some(planes)
}

/// The eave of the slope over `ring` that rises from `band`, as far as it goes.
fn eave_of(ring: &[Vec2], band: &Band) -> [f64; 4] {
    let at = band.from - band.dir.perp() * band.past;
    let on = ring.iter().filter(|p| band.dir.cross(**p - at).abs() < IN_LINE).map(|p| (*p - at).dot(band.dir));
    let (lo, hi) = on.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), u| (lo.min(u), hi.max(u)));
    let (p, q) = (at + band.dir * lo, at + band.dir * hi);
    [p.x, p.y, q.x, q.y]
}

/// The outlines, with the overhang, of what `roof` covers of `b` beside the storeys, and what is taken off for them.
fn left_open(model: &ArchModel, roof: &Roof, b: &Building, bands: &[Band]) -> Result<(Vec<Footprint>, Rings), RoofError> {
    let parts = &b.open;
    let outline = crate::roof_eaves::outline(model, roof, &b.straight)?;
    // The strips beside a storey stay open, and nothing hangs over the walls under it.
    let storeys: Rings = b.over.iter().map(|s| s.outer.clone()).collect();
    let mut off = combine(&[b.straight.outer.clone()], &storeys, BoolOp::Subtract)?;
    for fp in parts {
        off = combine(&off, &[fp.outer.clone()], BoolOp::Subtract)?;
    }
    // What the rounding of the corners leaves is no strip.
    off.retain(|r| 2.0 * area(r) > 3.0 * IN_LINE * crate::poly::ring_perimeter(r));
    let open: Rings = bands.iter().filter(|b| b.open).map(|b| b.ring.clone()).collect();
    for shut in bands.iter().filter(|b| !b.open) {
        off.extend(combine(std::slice::from_ref(&shut.ring), &open, BoolOp::Subtract)?);
    }
    off.extend(storeys);
    let mut left = vec![outline.outer.clone()];
    for ring in &off {
        left = combine(&left, std::slice::from_ref(ring), BoolOp::Subtract)?;
    }
    let shares = |ring: &[Vec2], fp: &Footprint| {
        let shared = combine(&[ring.to_vec()], &[fp.outer.clone()], BoolOp::Intersect).unwrap_or_default();
        shared.iter().any(|r| area(r) > 0.5 * area(&fp.outer))
    };
    let mut left = regions(left);
    left.retain(|(outer, _)| parts.iter().any(|fp| shares(outer, fp)));
    // No part of the building may be missing from the roof.
    if !parts.iter().all(|fp| left.iter().any(|(outer, _)| shares(outer, fp))) {
        return Err(RoofError::Skeleton);
    }
    let over: Vec<&Footprint> = b.over.iter().collect();
    let one = |(outer, holes): (Vec<Vec2>, Rings)| Footprint::round(attributed(&crate::poly::ensure_ccw(&outer), &outline, &over), holes);
    Ok((left.into_iter().map(one).collect(), off))
}

/// The stretches between 0 and `len` that `taken` leaves.
fn rest_of(len: f64, mut taken: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut at = 0.0;
    let mut out = Vec::new();
    for (from, to) in taken.into_iter().map(|(a, b)| (a.min(b), a.max(b))).chain([(len, len)]) {
        if from - at > SAME {
            out.push((at, from));
        }
        at = f64::max(at, to);
    }
    out
}

/// Where `roof` ends at a higher storey and is higher than the walls it ends at: the stretch of each of its planes there,
/// from the top of the wall on. Not where it goes on past the line, nor over an outside wall of its own, which rises to
/// it itself.
pub fn faces_over_storeys(model: &ArchModel, roof: &Roof) -> Vec<GableFace> {
    if roof.manual {
        return Vec::new();
    }
    let storeys = storeys_over(model, roof.level);
    if storeys.is_empty() {
        return Vec::new();
    }
    let flat = crate::flat::has_curves(model).then(|| crate::flat::flatten(model));
    let model = flat.as_ref().map_or(model, |f| &f.model);
    let own: Vec<(Vec2, Vec2)> =
        model.walls.iter().filter(|w| w.exterior && crate::room::wall_on_level(model, w, roof.level)).flat_map(faces).collect();
    let covering = || roof.planes.iter().enumerate().filter(|(_, p)| p.is_covering());
    let mut out = Vec::new();
    for (plane, over) in covering() {
        for (a, b) in edges_of(&over.ring) {
            let len = a.dist(b);
            let dir = (b - a) / len.max(SAME);
            let along = |(p, q): (Vec2, Vec2)| ((p - a).dot(dir), (q - a).dot(dir));
            let on = |(p, q): (Vec2, Vec2)| common(a, b, p, q, IN_LINE).map(along);
            // The walls of the storeys on this line: from where to where, and from which height to which.
            let mut walls: Vec<(f64, f64, f64, f64)> = Vec::new();
            for s in &storeys {
                let here = s.walls.iter().filter(|(from, to, _)| (*to - *from).dot(dir) < 0.0);
                walls.extend(here.filter_map(|(from, to, top)| on((*from, *to)).map(|(lo, hi)| (lo, hi, s.bottom, *top))));
            }
            if walls.is_empty() {
                continue;
            }
            walls.sort_by(|v, w| v.2.total_cmp(&w.2));
            let beside = covering().filter(|(j, _)| *j != plane).flat_map(|(_, p)| edges_of(&p.ring));
            let mut stops: Vec<f64> = walls.iter().flat_map(|w| [w.0, w.1]).collect();
            for (lo, hi) in rest_of(len, beside.chain(own.iter().copied()).filter_map(on).collect()) {
                stops.extend([lo, hi]);
                let mut within: Vec<f64> = stops.iter().copied().filter(|u| (lo..=hi).contains(u)).collect();
                within.sort_by(f64::total_cmp);
                let mut found: Vec<(f64, f64, f64)> = Vec::new();
                for (u, v) in within.iter().zip(within.iter().skip(1)).filter(|(u, v)| *v - *u > SAME) {
                    let mid = (u + v) / 2.0;
                    let Some(top) = stacked_top(walls.iter().filter(|w| w.0 < mid && mid < w.1).map(|w| (w.2, w.3))) else { continue };
                    match found.last_mut().filter(|(_, to, z)| *to == *u && *z == top) {
                        Some(last) => last.1 = *v,
                        None => found.push((*u, *v, top)),
                    }
                }
                let rises = |(u, v, top): &(f64, f64, f64)| {
                    let heights = roof_along(std::slice::from_ref(over), a + dir * *u, a + dir * *v);
                    heights.into_iter().any(|z| z - upright(over) > top + RISES)
                };
                out.extend(found.into_iter().filter(rises).map(|(u, v, top)| GableFace::new((a + dir * v, a + dir * u), top, plane)));
            }
        }
    }
    out
}

/// The top of `walls` over one another, each from its floor's underside to its top and the lowest first, as far up as
/// there is no gap between them.
fn stacked_top(walls: impl Iterator<Item = (f64, f64)>) -> Option<f64> {
    walls.fold(None, |top, (from, to)| match top {
        Some(z) if from > z + RISES => Some(z),
        Some(z) => Some(f64::max(z, to)),
        None => Some(to),
    })
}

fn edges_of(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Both faces of `wall`.
fn faces(wall: &Wall) -> [(Vec2, Vec2); 2] {
    let dir = (wall.end - wall.start).normalized();
    let half = wall.thickness / 2.0;
    [half, -half].map(|by| (wall.start - dir * half + dir.perp() * by, wall.end + dir * half + dir.perp() * by))
}

/// `fp` without what lies under `storeys` and without the strips beside them.
fn beside(fp: &Footprint, storeys: &[&Footprint]) -> Result<Vec<Footprint>, RoofError> {
    let (mut open, mut wide) = (vec![fp.outer.clone()], vec![fp.outer.clone()]);
    for s in storeys {
        open = combine(&open, &[s.outer.clone()], BoolOp::Subtract)?;
        for more in grown(vec![s.outer.clone()], 2.0 * STRIP)? {
            wide = combine(&wide, &more, BoolOp::Subtract)?;
        }
    }
    // One by one: parts can touch at a corner of the storey.
    let open: Vec<Rings> = regions(open).into_iter().map(|(outer, holes)| std::iter::once(outer).chain(holes).collect()).collect();
    let mut out = Vec::new();
    for part in grown(wide, 2.0 * STRIP)? {
        for one in &open {
            for (outer, holes) in regions(combine(one, &part, BoolOp::Intersect)?) {
                let edges = attributed(&crate::poly::ensure_ccw(&outer), fp, storeys);
                if edges.len() >= 3 && edges.iter().any(|e| !e.against) {
                    out.push(Footprint::round(edges, holes));
                }
            }
        }
    }
    Ok(out)
}

/// The rings that `ring` is made of, where it touches itself in a point.
pub(crate) fn untangled(ring: Vec<Vec2>) -> Rings {
    let (mut left, mut simple) = (vec![ring], Vec::new());
    while let Some(ring) = left.pop() {
        let twice = ring.iter().enumerate().find_map(|(i, p)| {
            let j = ring.iter().enumerate().skip(i + 2).find(|(_, q)| p.dist(**q) < IN_LINE).map(|(j, _)| j)?;
            // The first and the last corner are neighbours.
            (i > 0 || j + 1 < ring.len()).then_some((i, j))
        });
        let Some((i, j)) = twice else {
            simple.push(ring);
            continue;
        };
        let (inner, rest): (Vec<_>, Vec<_>) = ring.into_iter().enumerate().partition(|(k, _)| (i..j).contains(k));
        left.extend([inner, rest].map(|r| r.into_iter().map(|(_, p)| p).collect::<Vec<_>>()).into_iter().filter(|r| area(r) > SAME));
    }
    simple
}

/// The sides of `ring`, each with the wall of `fp` it lies along or that of the storey it ends at.
fn attributed(ring: &[Vec2], fp: &Footprint, storeys: &[&Footprint]) -> Vec<FootprintEdge> {
    let near = |e: &FootprintEdge, p: Vec2| crate::poly::point_segment_dist(p, e.a, e.b);
    let corners: Vec<Vec2> = std::iter::once(fp).chain(storeys.iter().copied()).flat_map(|f| f.outer.iter().copied()).collect();
    let mut out: Vec<FootprintEdge> = Vec::new();
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        // A side can go on from the one wall to the other.
        let mut stops = vec![*a, *b];
        stops.extend(corners.iter().filter(|c| c.dist(*a) > SAME && c.dist(*b) > SAME && crate::poly::point_segment_dist(**c, *a, *b) < SAME));
        stops.sort_by(|p, q| p.dist(*a).total_cmp(&q.dist(*a)));
        for (p, q) in stops.iter().zip(stops.iter().skip(1)).filter(|(p, q)| p.dist(**q) > SAME) {
            let mid = (*p + *q) / 2.0;
            let own = fp.edges.iter().find(|e| near(e, mid) < SAME);
            let other = || {
                let edges = storeys.iter().flat_map(|s| &s.edges);
                edges.min_by(|e, f| near(e, mid).total_cmp(&near(f, mid)))
            };
            if let Some(e) = own.or_else(other) {
                out.push(FootprintEdge { against: own.is_none(), ..FootprintEdge::new(e.wall, *p, *q) });
            }
        }
    }
    crate::roof::merge_straight(&mut out, IN_LINE);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::roof::{build_roof, build_roof_or_plain};
    use cadcraft_doc::arch::{Level, Parapet, RoofShape, RoofStyle};
    use cadcraft_doc::{Roof, RoofDirective, Wall};

    /// Storeys of closed rings of outside walls 0.2 thick, each on its level.
    fn house(storeys: &[(u32, &[(f64, f64)])]) -> ArchModel {
        let mut m = ArchModel {
            levels: (0..3).map(|i| Level { index: i, name: format!("Level {}", i + 1), elevation: 3.0 * f64::from(i), ..Level::default() }).collect(),
            ..ArchModel::default()
        };
        for (level, ring) in storeys {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                m.push_wall(Wall { base_level: *level, exterior: true, height: 2.7, ..Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2) });
            }
        }
        m
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> [(f64, f64); 4] {
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    fn seed(style: RoofStyle, overhang: f64) -> Roof {
        let shape = RoofShape { style, ..RoofShape::default() };
        Roof { level: 0, pitch_rise: style.default_rise(), pitch_run: 12.0, overhang, thickness: 0.2, shape, ..Roof::default() }
    }

    fn area(rings: &[Vec<Vec2>]) -> f64 {
        rings.iter().map(|r| crate::poly::ring_area(r).abs()).sum()
    }

    /// The area the planes cover, and how much of it is inside the storey `ring`.
    fn cover(roof: &Roof, ring: &[(f64, f64)]) -> (f64, f64) {
        let ring: Vec<Vec2> = ring.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        let planes = roof.planes.iter().filter(|p| p.is_covering());
        planes.fold((0.0, 0.0), |(all, inside), p| {
            let shared = combine(&[p.ring.clone()], &[ring.clone()], BoolOp::Intersect).unwrap();
            (all + area(&[p.ring.clone()]), inside + area(&shared))
        })
    }

    #[test]
    fn a_wing_beside_a_higher_storey_is_roofed_up_to_its_wall() {
        let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(0.0, 0.0, 6.0, 8.0))]);
        for overhang in [0.0, 0.5] {
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, overhang)).unwrap();
            let (all, inside) = cover(&roof, &rect(-0.1, -0.1, 6.1, 8.1));
            assert!(inside < 1e-6, "{inside} m² in the higher storey");
            let want = (10.1 + overhang - 6.1) * (8.2 + 2.0 * overhang);
            assert!((all - want).abs() < 1e-6, "{all} of {want} m²");
            // The three outside walls of the wing have an eave, the wall of the storey has none.
            let eaves: std::collections::BTreeSet<u32> = roof.planes.iter().filter_map(|p| p.eave_wall).map(|w| w.0).collect();
            assert_eq!(eaves.into_iter().collect::<Vec<_>>(), [0, 1, 2]);
            assert!(roof.planes.iter().all(|p| (p.eave_z - 2.7).abs() < 1e-9));
        }
    }

    #[test]
    fn both_sides_and_the_surroundings_of_a_storey_are_roofed() {
        for (storey, parts) in [(rect(3.0, 0.0, 7.0, 8.0), 2), (rect(3.0, 2.0, 7.0, 6.0), 1), (rect(0.0, 2.0, 4.0, 8.0), 1)] {
            let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            let outlines = crate::roof::outer_footprints(&m, 0);
            assert_eq!(open_parts(&m, 0, &seed(RoofStyle::Hip, 0.0), outlines).unwrap().len(), parts, "{storey:?}");
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.0)).unwrap();
            let [(x0, y0), _, (x1, y1), _] = storey;
            let (all, inside) = cover(&roof, &rect(x0 - 0.1, y0 - 0.1, x1 + 0.1, y1 + 0.1));
            let want = 10.2 * 8.2 - (x1 - x0 + 0.2) * (y1 - y0 + 0.2);
            assert!(inside < 1e-6 && (all - want).abs() < 1e-6, "{storey:?}: {all} of {want} m², {inside} m² in the storey");
        }
    }

    #[test]
    fn a_storey_on_all_of_the_level_leaves_nothing_to_roof() {
        // The second time its walls stand a little further in: the strip round them is no roof.
        for by in [0.0, 0.05] {
            let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(by, by, 10.0 - by, 8.0 - by))]);
            assert_eq!(build_roof(&m, 0, &seed(RoofStyle::Hip, 0.3)), Err(RoofError::Covered));
            assert!(build_roof(&m, 1, &seed(RoofStyle::Hip, 0.3)).is_ok());
        }
        let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(0.05, 0.05, 6.0, 7.95))]);
        let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.0)).unwrap();
        assert!((cover(&roof, &rect(0.0, 0.0, 1.0, 1.0)).0 - 4.0 * 8.2).abs() < 1e-6);
    }

    /// The outside wall of the wing goes on in line with that of the storey.
    #[test]
    fn an_eave_in_line_with_the_wall_of_the_storey_ends_at_its_corner() {
        let ell = [(0.0, 0.0), (12.0, 0.0), (12.0, 9.0), (6.0, 9.0), (6.0, 5.0), (0.0, 5.0)];
        let m = house(&[(0, &ell), (1, &rect(0.0, 0.0, 6.0, 5.0))]);
        for overhang in [0.0, 0.4] {
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, overhang)).unwrap();
            let (all, inside) = cover(&roof, &rect(-0.1, -0.1, 5.9, 5.1));
            assert!(all > 6.0 * 9.0 && inside < 1e-6, "{all} m², {inside} m² in the storey");
        }
    }

    /// Rooms whose walls end under the roof are in it, in every style that has the height for them.
    #[test]
    fn a_room_under_the_roof_is_no_storey() {
        let own = rect(0.0, 0.0, 10.0, 8.0);
        let alone = house(&[(0, &own)]);
        for (style, height) in [(RoofStyle::Gable, 1.2), (RoofStyle::Hip, 1.2), (RoofStyle::Gambrel, 2.7), (RoofStyle::Curved, 1.0)] {
            let mut m = house(&[(0, &own), (1, &rect(3.0, 3.0, 7.0, 5.0))]);
            let wish = Roof { pitch_rise: if style == RoofStyle::Gambrel { style.default_rise() } else { 12.0 }, ..seed(style, 0.4) };
            m.walls.iter_mut().filter(|w| w.base_level == 1).for_each(|w| w.height = height);
            assert_eq!(build_roof(&m, 0, &wish), build_roof(&alone, 0, &wish), "{style:?}");
            m.walls.iter_mut().filter(|w| w.base_level == 1).for_each(|w| w.height = height + 3.0);
            let inside = cover(&build_roof(&m, 0, &wish).unwrap(), &rect(2.9, 2.9, 7.1, 5.1)).1;
            assert!(inside < 1e-6, "{style:?}: {inside} m² over walls that come out of it");
        }
    }

    /// Under the gable roof of the whole building the room has its place. A tower leaves a lower roof, that room comes out
    /// of it.
    #[test]
    fn a_storey_is_held_against_the_roof_that_the_others_leave() {
        let (own, room) = (rect(0.0, 0.0, 10.0, 8.0), rect(1.0, 3.2, 3.0, 4.8));
        let wish = Roof { pitch_rise: 12.0, ..seed(RoofStyle::Gable, 0.0) };
        for (tower, over_the_room) in [(false, 2.2 * 1.8), (true, 0.0)] {
            let mut storeys: Vec<(u32, &[(f64, f64)])> = vec![(0, &own), (2, &room)];
            let high = rect(4.0, 0.0, 10.0, 8.0);
            if tower {
                storeys.push((1, &high));
            }
            let mut m = house(&storeys);
            m.levels[2].elevation = 3.0;
            m.walls.iter_mut().filter(|w| w.base_level == 1).for_each(|w| w.height = 9.0);
            m.walls.iter_mut().filter(|w| w.base_level == 2).for_each(|w| w.height = 1.4);
            let inside = cover(&build_roof(&m, 0, &wish).unwrap(), &rect(0.9, 3.1, 3.1, 4.9)).1;
            assert!((inside - over_the_room).abs() < 1e-6, "tower {tower}: {inside} m² over the room");
        }
    }

    #[test]
    fn a_storey_beside_the_building_changes_nothing() {
        let own = rect(0.0, 0.0, 10.0, 8.0);
        let (alone, beside) = (house(&[(0, &own)]), house(&[(0, &own), (1, &rect(20.0, 0.0, 26.0, 8.0))]));
        assert_eq!(build_roof(&alone, 0, &seed(RoofStyle::Gable, 0.5)), build_roof(&beside, 0, &seed(RoofStyle::Gable, 0.5)));
    }

    #[test]
    fn no_style_goes_through_the_storey() {
        for storey in [rect(0.0, 0.0, 6.0, 8.0), rect(3.0, 2.0, 7.0, 6.0), rect(0.0, 0.0, 6.0, 5.0)] {
            let mut m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            // As high as any of the roofs: a lower one can stand under a gambrel roof.
            m.walls.iter_mut().filter(|w| w.base_level == 1).for_each(|w| w.height = 6.0);
            let [(x0, y0), _, (x1, y1), _] = storey;
            for own in [None, Some(0.8)] {
                m.walls[1].roof_overhang = own;
                for style in RoofStyle::ALL {
                    for parapet in [None, Some(Parapet { height: 0.4, ..Parapet::default() })] {
                        let mut wish = seed(style, 0.5);
                        wish.shape.parapet = parapet.filter(|_| style == RoofStyle::Flat);
                        let roof = match build_roof(&m, 0, &wish) {
                            Err(e) if e.is_shape() => {
                                build_roof_or_plain(&m, 0, &wish).unwrap_or_else(|e| panic!("{style:?} {storey:?} {own:?}: {e}"))
                            }
                            other => other.unwrap_or_else(|e| panic!("{style:?} {storey:?} {own:?}: {e}")),
                        };
                        let (all, inside) = cover(&roof, &rect(x0 - 0.1, y0 - 0.1, x1 + 0.1, y1 + 0.1));
                        let least = 10.0 * 8.0 - (x1 - x0 + 0.2) * (y1 - y0 + 0.2);
                        assert!(inside < 1e-3 && all > least, "{style:?} {storey:?} {own:?}: {all} m², {inside} m² in the storey");
                    }
                }
            }
        }
    }

    /// The south wall rises into the gable of the wing and is as high as any other under the storey.
    #[test]
    fn a_wall_under_the_storey_does_not_rise_with_the_roof_beside_it() {
        let storeys = [(rect(0.0, 0.0, 6.0, 8.0), vec![(0.0, 6.0)]), (rect(3.0, 0.0, 7.0, 8.0), vec![(3.1, 6.9)])];
        for (storey, bare) in storeys {
            let mut m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            let ends = [RoofDirective::Gable, RoofDirective::Hip].into_iter().cycle();
            m.walls.iter_mut().zip(ends).take(4).for_each(|(w, end)| w.roof_directive = end);
            let mut roof = build_roof(&m, 0, &seed(RoofStyle::Gable, 0.4)).unwrap();
            roof.id = cadcraft_doc::ArchId(0);
            m.roofs.push(roof);
            let wall = m.walls[0].clone();
            let top = crate::wall_top::roof_top_polyline(&m, &wall, 0.0, 2.7).unwrap();
            assert!(top.iter().any(|p| p.y > 3.0), "{top:?}");
            for (a, b) in bare {
                let within: Vec<&Vec2> = top.iter().filter(|p| p.x > a + 0.2 && p.x < b - 0.2).collect();
                assert!(within.iter().all(|p| (p.y - 2.7).abs() < 1e-9), "{top:?}");
                let at = |x: f64| {
                    let (p, q) = top.iter().zip(top.iter().skip(1)).find(|(p, q)| p.x <= x && x <= q.x && q.x - p.x > 1e-9).unwrap();
                    p.y + (q.y - p.y) * (x - p.x) / (q.x - p.x)
                };
                assert!((at((a + b) / 2.0) - 2.7).abs() < 1e-9 && (at(a + 0.3) - 2.7).abs() < 1e-9, "{top:?}");
            }
        }
    }
}
