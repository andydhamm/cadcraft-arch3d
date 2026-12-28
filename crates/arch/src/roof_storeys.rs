//! The part of a level that a roof goes over: what no higher storey stands on.
//!
//! The roof ends at the walls of the higher storey. Over such an edge it has neither an eave nor an overhang, and no
//! plane rises from it, so the planes of the other edges run up against the wall. Rooms under the roof, whose walls end
//! below it, and storeys far above it leave it whole.

use crate::roof::{Footprint, FootprintEdge, RoofError, building_roof, outer_footprints, plane_apex_z};
use crate::roof_shape::{GableFace, clean};
use crate::wall_top::{covering_underside, face_crossings, wall_span};
use cadcraft_doc::{ArchModel, Level, Roof, RoofPlane, Wall};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

/// A strip beside a higher storey that is narrower than twice this gets no roof: its wall stands a little inside the
/// one under it (metres).
const STRIP: f64 = 0.15;
/// Points this close are one (metres).
const SAME: f64 = 1e-5;
/// The least overhang where an eave goes on in line with the wall of a higher storey, so that the two stay apart.
const STEP: f64 = 1e-3;

/// The least floor of a storey whose outside walls stand round no outline (m²).
const MIN_STOREY: f64 = 4.0;
/// How far a wall has to rise over the roof to come out of it (metres).
const RISES: f64 = 0.01;
/// A storey this far over the eaves, and over the top of the roof, stands on something else (metres).
const HEADROOM: f64 = 1.0;

type Rings = Vec<Vec<Vec2>>;

fn combine(a: &[Vec<Vec2>], b: &[Vec<Vec2>], op: BoolOp) -> Result<Rings, RoofError> {
    let lines = |rings: &[Vec<Vec2>]| -> Vec<Polyline> { rings.iter().map(|r| Polyline::from_points(r, true)).collect() };
    let out = boolean_regions(&lines(a), &lines(b), op).map_err(|_| RoofError::BadFootprint)?;
    Ok(out.iter().map(|l| clean(l.vertices.iter().map(|v| v.p).collect())).filter(|r: &Vec<Vec2>| !r.is_empty()).collect())
}

/// The outlines among `rings`, each with its holes.
fn regions(rings: Rings) -> Vec<(Vec<Vec2>, Rings)> {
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
struct Storey {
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

    /// Whether the storey is in the way of a roof of `planes`: its walls come out of it or stand all round it, or, when
    /// it stands beside the building, rise over all of it.
    fn ends(&self, planes: &[RoofPlane], meets: Meets) -> bool {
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
            Meets::On => heights.any(|(wall, roof)| wall > roof + RISES),
            Meets::Beside => heights.peek().is_some() && heights.all(|(wall, _)| wall > top - RISES),
        }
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
    let closed = outer_footprints(model, l.index);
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
        let reach = (a.thickness + b.thickness) / 2.0 + STEP;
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

/// What of `buildings`, the outlines of `level`, `roof` goes over, the largest part first: all but what lies under a
/// higher storey that is in its way.
///
/// # Errors
/// [`RoofError::Covered`] when nothing is left, and [`RoofError::OpenStorey`] when a storey in the way has no outline.
pub(crate) fn open_parts(model: &ArchModel, level: u32, roof: &Roof, buildings: Vec<Footprint>) -> Result<Vec<Footprint>, RoofError> {
    // A curved wall stands as its facets.
    if crate::flat::has_curves(model) {
        let flat = crate::flat::flatten(model);
        let higher = storeys_over(&flat.model, level);
        return parts(model, level, roof, buildings, &higher);
    }
    parts(model, level, roof, buildings, &storeys_over(model, level))
}

/// The storeys on the levels over `level`.
fn storeys_over(model: &ArchModel, level: u32) -> Vec<Storey> {
    let height = |i: u32| model.levels.iter().find(|l| l.index == i).map(|l| l.elevation).filter(|z| z.is_finite());
    let Some(here) = height(level) else { return Vec::new() };
    let higher = model.levels.iter().filter(|l| l.elevation.is_finite() && l.elevation > here + 1e-6);
    higher.flat_map(|l| storeys_on(model, l)).collect()
}

/// The closed outlines of the storeys on the levels over `level`.
pub(crate) fn outlines_over(model: &ArchModel, level: u32) -> Vec<Footprint> {
    storeys_over(model, level).into_iter().filter(Storey::is_closed).map(|s| s.outline).collect()
}

fn parts(model: &ArchModel, level: u32, roof: &Roof, buildings: Vec<Footprint>, storeys: &[Storey]) -> Result<Vec<Footprint>, RoofError> {
    if storeys.is_empty() || buildings.is_empty() {
        return Ok(buildings);
    }
    let mut out = Vec::new();
    for fp in buildings {
        out.extend(open_part(model, level, roof, fp, storeys)?);
    }
    if out.is_empty() {
        return Err(RoofError::Covered);
    }
    let area = |fp: &Footprint| crate::poly::ring_area(&fp.outer).abs();
    out.sort_by(|a, b| area(b).total_cmp(&area(a)));
    Ok(out)
}

/// The parts of the building `fp` that `roof` goes over.
fn open_part(model: &ArchModel, level: u32, roof: &Roof, fp: Footprint, storeys: &[Storey]) -> Result<Vec<Footprint>, RoofError> {
    let thick = fp.edges.iter().filter_map(|e| model.wall(e.wall)).map(|w| w.thickness).fold(0.0, f64::max);
    let mut left: Vec<(&Storey, Meets)> = Vec::new();
    for s in storeys {
        match s.meets(&fp, thick)? {
            // How far one without an outline reaches is known by its walls alone.
            Some(Meets::Beside) if !s.is_closed() => {}
            Some(meets) => left.push((s, meets)),
            None => {}
        }
    }
    let mut over: Vec<&Footprint> = Vec::new();
    let mut open = vec![fp.clone()];
    // The roof beside one storey is lower than one over the whole building, and another storey may come out of it.
    while !left.is_empty() && !open.is_empty() {
        let made: Option<Vec<Vec<RoofPlane>>> = open.iter().map(|part| planes_of(model, level, roof, part)).collect();
        let planes = made.map(|made| made.concat());
        // Where there is no such roof to compare them with, all storeys with an outline are in the way.
        let ends = |(s, meets): &(&Storey, Meets)| planes.as_ref().map_or(s.is_closed(), |planes| s.ends(planes, *meets));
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
    }
    Ok(open)
}

/// The planes of `roof` over `fp`, or those of the plain roof when it does not fit there.
fn planes_of(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint) -> Option<Vec<RoofPlane>> {
    let plain = |_| {
        let simple = Roof { shape: Default::default(), ..roof.clone() };
        building_roof(&crate::roof_eaves::without_own(model), level, &simple, fp.clone())
    };
    building_roof(model, level, roof, fp.clone()).or_else(plain).ok().map(|(planes, _)| planes)
}

/// Where `roof` ends at a higher storey and is higher than the walls it ends at: the stretch of each of its planes there,
/// from the top of the wall on.
pub fn faces_over_storeys(model: &ArchModel, roof: &Roof) -> Vec<GableFace> {
    if roof.manual {
        return Vec::new();
    }
    let flat = crate::flat::has_curves(model).then(|| crate::flat::flatten(model));
    let storeys = storeys_over(flat.as_ref().map_or(model, |f| &f.model), roof.level);
    let walls = || storeys.iter().flat_map(|s| &s.walls);
    let mut out = Vec::new();
    for (plane, over) in roof.planes.iter().enumerate().filter(|(_, p)| p.is_covering()) {
        for (from, to, top) in walls() {
            let line = [*from, *to];
            let ends = crate::roof_shape::shared(&line, &over.ring).filter(|(a, b)| (*b - *a).dot(*to - *from) > 0.0);
            let rises = |p: Vec2| covering_underside(over, p).is_some_and(|z| z > top + RISES);
            out.extend(ends.filter(|(a, b)| rises(*a) || rises(*b)).map(|(a, b)| GableFace::new((a, b), *top, plane)));
        }
    }
    out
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
    let mut out = Vec::new();
    for part in grown(wide, 2.0 * STRIP)? {
        for (outer, holes) in regions(combine(&open, &part, BoolOp::Intersect)?) {
            let edges = attributed(&crate::poly::ensure_ccw(&outer), fp, storeys);
            if edges.len() >= 3 && edges.iter().any(|e| !e.against) {
                out.push(Footprint { outer: edges.iter().map(|e| e.a).collect(), edges, holes, ..Default::default() });
            }
        }
    }
    Ok(out)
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
    crate::roof::merge_straight(&mut out, Vec2::ZERO);
    out
}

/// `fp` with every eave moved out by its distance in `by`, the edges at a higher storey staying where they are. Where
/// an eave goes on in line with such an edge, a short side across joins the two.
///
/// # Errors
/// [`RoofError::BadFootprint`] when eaves so far out would cross one another or the storey.
pub(crate) fn moved_out(fp: &Footprint, by: &[f64]) -> Result<Footprint, RoofError> {
    moved_from(fp, by).map(|(out, _)| out)
}

/// [`moved_out`], and which edge of `fp` each edge stems from.
pub(crate) fn moved_from(fp: &Footprint, by: &[f64]) -> Result<(Footprint, Vec<usize>), RoofError> {
    moved(fp, by).filter(|(out, _)| crate::poly::is_simple(&out.outer)).ok_or(RoofError::BadFootprint)
}

/// The parts of an overhang tried where there is no room for all of it, the largest first.
const LESS: [f64; 4] = [0.75, 0.5, 0.25, 0.1];

/// How much of `by`, what the eaves of `fp` reach past its walls, there is room for: more, and they would cross one
/// another or run on past a corner of the higher storey beside them.
pub(crate) fn room_for(fp: &Footprint, by: &[f64]) -> f64 {
    let fits = |k: &f64| moved(fp, &by.iter().map(|b| b * k).collect::<Vec<_>>()).is_some_and(|(out, _)| crate::poly::is_simple(&out.outer));
    if !fp.meets_storey() || fits(&1.0) {
        return 1.0;
    }
    LESS.into_iter().find(fits).unwrap_or(0.0)
}

/// `fp` with its eaves moved out by `by`, whether or not they then cross, and which edge of `fp` each edge stems from.
fn moved(fp: &Footprint, by: &[f64]) -> Option<(Footprint, Vec<usize>)> {
    let n = fp.edges.len();
    let straight = |i: usize| {
        let (e, f) = (fp.edges.get(i)?, fp.edges.get((i + 1) % n)?);
        let (d, g) = ((e.b - e.a).normalized(), (f.b - f.a).normalized());
        Some(d.cross(g).abs() < 1e-9 && d.dot(g) > 0.0)
    };
    let in_line = |i: usize| straight(i) == Some(true) || straight((i + n - 1) % n) == Some(true);
    let line = |i: usize| -> Option<(Vec2, Vec2)> {
        let (e, by) = (fp.edges.get(i)?, by.get(i)?);
        let dir = (e.b - e.a).normalized();
        let out = if e.against {
            0.0
        } else if in_line(i) {
            by.max(STEP)
        } else {
            *by
        };
        Some((e.a - dir.perp() * out, dir))
    };
    let mut edges: Vec<FootprintEdge> = Vec::with_capacity(n);
    let mut corners: Vec<Vec2> = Vec::with_capacity(n);
    let mut from: Vec<usize> = Vec::with_capacity(n);
    for i in 0..n {
        let before = (i + n - 1) % n;
        let ((p, d), (q, g), edge, last) =
            line(before).zip(line(i)).zip(fp.edges.get(i)).zip(fp.edges.get(before)).map(|(((l, m), e), f)| (l, m, e, f))?;
        let turn = d.cross(g);
        if turn.abs() > 1e-9 {
            corners.push(p + d * ((q - p).cross(g) / turn));
            edges.push(edge.clone());
            from.push(i);
            continue;
        }
        let end = p + d * (edge.a - p).dot(d);
        if end.dist(q) > SAME {
            let wall = if edge.against { edge.wall } else { last.wall };
            corners.push(end);
            edges.push(FootprintEdge { wall, against: true, ..edge.clone() });
            from.push(i);
        }
        corners.push(q);
        edges.push(edge.clone());
        from.push(i);
    }
    let m = edges.len();
    for (i, e) in edges.iter_mut().enumerate() {
        (e.a, e.b) = corners.get(i).copied().zip(corners.get((i + 1) % m).copied())?;
    }
    corners.iter().all(|p| p.is_finite()).then(|| (Footprint { outer: corners, edges, ..fp.clone() }, from))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::roof::{build_roof, build_roof_or_plain};
    use cadcraft_doc::arch::{Level, Parapet, RoofShape, RoofStyle};
    use cadcraft_doc::{Roof, Wall};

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
