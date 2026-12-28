//! Roof styles: shed, flat with a parapet, gambrel, mansard, Dutch gable, half hip, arched and
//! curved roofs over a building's outline.
//!
//! Every style but the shed and the flat roof starts from the skeleton of the plain roof: a Dutch
//! gable and a half hip cut and join its planes, the others give each plane a [`RoofProfile`]. The
//! planes are a partition of the outline, so walls, ceilings and drawings read them as any roof's.

use crate::ceiling::underside_z_of;
use crate::roof::{Footprint, FootprintEdge, RoofError, RoofGeom, slopes_over};
use crate::roof_eaves::{eave_at, has_own, outline, overhang_at};
use cadcraft_doc::arch::{FLAT_ROOF_FALL, Parapet, PlanePart, RoofProfile, RoofShape, RoofStyle};
use cadcraft_doc::{ArchId, ArchModel, Roof, RoofDirective, RoofEdge, RoofEdgeKind, RoofPlane};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2};

/// Two points or heights this close are one.
const NEAR: f64 = 1e-6;
/// A parapet's capping stands out this far on both sides (metres).
const CAP_OVERHANG: f64 = 0.03;
/// Parapet thickness where the roof reaches out past the walls (metres).
const PARAPET_WIDTH: f64 = 0.2;
/// Most strips one side of an arch is made of.
const MAX_STRIPS: usize = 64;
/// How far a strip of an arch may lie off the round (metres).
const SAGITTA: f64 = 0.004;

/// What the roof does over one edge of the outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Eave,
    Gable,
    DutchGable,
    HalfHip,
}

/// The planes and edges of a roof over one building.
pub(crate) type Shaped = (Vec<RoofPlane>, Vec<RoofEdge>);

/// Whether the roof over the building `fp` needs this module: its style, or a wall's directive.
pub(crate) fn is_shaped(model: &ArchModel, roof: &Roof, fp: &Footprint) -> bool {
    !roof.shape.is_plain() || fp.edges.iter().any(|e| !e.against && directive(model, e.wall).is_shaped()) || has_own(model, roof, fp)
}

fn directive(model: &ArchModel, wall: ArchId) -> RoofDirective {
    model.wall(wall).map_or(RoofDirective::Auto, |w| w.roof_directive)
}

/// The roof over the building `fp` in `roof`'s style.
pub(crate) fn build(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint) -> Result<Shaped, RoofError> {
    if roof.shape.check().is_err() {
        return Err(RoofError::Degenerate);
    }
    let shed_wall = fp.edges.iter().filter(|e| !e.against).map(|e| e.wall).find(|w| directive(model, *w) == RoofDirective::Shed);
    let low = shed_wall.or(roof.shape.low_wall);
    let single = matches!(roof.shape.style, RoofStyle::Flat | RoofStyle::Shed) || shed_wall.is_some();
    if single && !fp.holes.is_empty() {
        return Err(RoofError::Shape("a roof of one plane cannot go round a higher storey"));
    }
    match (roof.shape.style, shed_wall) {
        (RoofStyle::Flat, _) => flat(model, level, roof, fp, low),
        (RoofStyle::Shed, _) | (_, Some(_)) => shed(model, level, roof, fp, low),
        _ => over_skeleton(model, level, roof, fp),
    }
}

pub(crate) fn elevation(model: &ArchModel, level: u32) -> f64 {
    model.levels.iter().find(|l| l.index == level).map_or(0.0, |l| l.elevation)
}

/// The edge of `outline` a roof falls to: the longest one on `low`, else the longest of all. Of equal ones
/// the southernmost, then the westernmost, so the order the walls were drawn in does not matter. It falls to no higher
/// storey.
fn low_edge(outline: &Footprint, low: Option<ArchId>) -> Option<usize> {
    let longest = |on: &dyn Fn(ArchId) -> bool| {
        let edges = outline.edges.iter().enumerate().filter(|(_, e)| !e.against && on(e.wall));
        edges.fold(None, |best: Option<(usize, f64, Vec2)>, (i, e)| {
            let (len, mid) = (e.a.dist(e.b), (e.a + e.b) / 2.0);
            let better = |(_, l, m): (usize, f64, Vec2)| {
                len > l + NEAR || (len > l - NEAR && (mid.y < m.y - NEAR || (mid.y < m.y + NEAR && mid.x < m.x - NEAR)))
            };
            if best.is_none_or(better) { Some((i, len, mid)) } else { best }
        })
    };
    low.and_then(|w| longest(&|x| x == w)).or_else(|| longest(&|_| true)).map(|(i, ..)| i)
}

/// One plane over `ring`, rising from the lowest line parallel to the edge `a`-`b`.
fn single_plane(ring: &[Vec2], a: Vec2, b: Vec2, slope: f64) -> Option<RoofPlane> {
    let dir = (b - a).normalized();
    let up = dir.perp();
    let lowest = ring.iter().map(|p| (*p - a).dot(up)).fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() {
        return None;
    }
    let base = a + up * lowest.min(0.0);
    let along = ring.iter().map(|p| (*p - base).dot(dir));
    let (from, to) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), u| (lo.min(u), hi.max(u)));
    let line = [base + dir * from, base + dir * to];
    // The eave runs from the first to the last of the outline that lies on that line; a corner alone has none.
    let on = shared(&line, ring).flat_map(|(p, q)| [(p - base).dot(dir), (q - base).dot(dir)]);
    let (first, last) = on.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), u| (lo.min(u), hi.max(u)));
    let [p, q] = if first < last { [base + dir * first, base + dir * last] } else { line };
    Some(RoofPlane {
        ring: ring.to_vec(),
        slope,
        projected_area: crate::poly::ring_area(ring).abs(),
        base_edge: [p.x, p.y, q.x, q.y],
        ..RoofPlane::default()
    })
}

fn shed(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint, low: Option<ArchId>) -> Result<Shaped, RoofError> {
    let outline = outline(model, roof, fp)?;
    let i = low_edge(&outline, low).ok_or(RoofError::Degenerate)?;
    let edge = outline.edges.get(i).ok_or(RoofError::Degenerate)?;
    let own = model.wall(edge.wall).and_then(|w| w.roof_pitch).filter(|p| p.is_finite() && *p >= 0.0);
    let slope = own.map_or(roof.slope(), |p| p / roof.pitch_run);
    let plane = single_plane(&outline.outer, edge.a, edge.b, slope).ok_or(RoofError::Degenerate)?;
    let plane = RoofPlane {
        eave_wall: Some(edge.wall),
        eave_z: eave_at(model, level, edge.wall),
        overhang: overhang_at(model, roof, edge.wall),
        thickness: roof.thickness,
        part: PlanePart::Shed,
        ..plane
    };
    let edges = outline_edges(&outline, &[plane.clone()]);
    Ok((vec![plane], edges))
}

fn flat(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint, low: Option<ArchId>) -> Result<Shaped, RoofError> {
    let outline = outline(model, roof, fp)?;
    let i = low_edge(&outline, low).ok_or(RoofError::Degenerate)?;
    let low_wall = outline.edges.get(i).ok_or(RoofError::Degenerate)?.wall;
    let eave_z = eave_at(model, level, low_wall);
    let parapet = roof.shape.parapet;
    let widths: Vec<f64> = outline
        .edges
        .iter()
        .map(|e| {
            if e.against {
                0.0
            } else if overhang_at(model, roof, e.wall) > 0.0 {
                PARAPET_WIDTH
            } else {
                model.wall(e.wall).map_or(PARAPET_WIDTH, |w| w.thickness)
            }
        })
        .collect();
    let inner = match parapet {
        Some(_) => crate::poly::offset_polygon(&outline.outer, &widths, false)
            .filter(|r| crate::poly::ring_area(r) > 0.0)
            .ok_or(RoofError::Shape("the building is too narrow for a parapet"))?,
        None => outline.outer.clone(),
    };
    let n = inner.len();
    let (a, b) = inner.get(i).copied().zip(inner.get((i + 1) % n).copied()).ok_or(RoofError::Degenerate)?;
    let fall = roof.shape.fall.unwrap_or(FLAT_ROOF_FALL);
    let deck = single_plane(&inner, a, b, fall).ok_or(RoofError::Degenerate)?;
    let deck = RoofPlane {
        eave_wall: Some(low_wall),
        eave_z,
        overhang: if parapet.is_some() { 0.0 } else { overhang_at(model, roof, low_wall) },
        thickness: roof.thickness,
        part: PlanePart::Deck,
        ..deck
    };
    let mut planes = vec![deck.clone()];
    if let Some(p) = parapet {
        let reach = inner.iter().filter_map(|q| deck.distance(*q)).fold(0.0, f64::max);
        let top = eave_z + fall * reach + roof.thickness * fall.hypot(1.0) + p.height;
        planes.extend(parapet_planes(&outline, &inner, eave_z, top, p)?);
    }
    let edges = outline_edges(&outline, &planes);
    Ok((planes, edges))
}

/// The parapet between `outline` and `inner` from `eave_z` to `top`, a plane per edge, then its capping.
fn parapet_planes(outline: &Footprint, inner: &[Vec2], eave_z: f64, top: f64, p: Parapet) -> Result<Vec<RoofPlane>, RoofError> {
    let n = outline.outer.len();
    let stands: Vec<bool> = outline.edges.iter().map(|e| !e.against).collect();
    let band = |outer: &[Vec2], inner: &[Vec2], z: f64, thickness: f64, part: PlanePart| -> Option<Vec<RoofPlane>> {
        (0..n)
            .filter(|i| stands.get(*i) == Some(&true))
            .map(|i| {
                let j = (i + 1) % n;
                let (a, b, c, d) = (*outer.get(i)?, *outer.get(j)?, *inner.get(j)?, *inner.get(i)?);
                let ring = vec![a, b, c, d];
                Some(RoofPlane {
                    projected_area: crate::poly::ring_area(&ring).abs(),
                    ring,
                    base_edge: [a.x, a.y, b.x, b.y],
                    eave_wall: outline.edges.get(i).map(|e| e.wall),
                    eave_z: z,
                    thickness,
                    part,
                    ..RoofPlane::default()
                })
            })
            .collect()
    };
    let mut planes = band(&outline.outer, inner, eave_z, top - eave_z, PlanePart::Parapet).ok_or(RoofError::Degenerate)?;
    if p.cap > 0.0 {
        let by: Vec<f64> = stands.iter().map(|s| if *s { CAP_OVERHANG } else { 0.0 }).collect();
        let wide = crate::poly::offset_polygon(&outline.outer, &by, true).zip(crate::poly::offset_polygon(inner, &by, false));
        let (outer, inner) = wide.ok_or(RoofError::Shape("the building is too narrow for a parapet"))?;
        planes.extend(band(&outer, &inner, top, p.cap, PlanePart::Cap).ok_or(RoofError::Degenerate)?);
    }
    Ok(planes)
}

/// Which edges are end walls: both corners turn outwards and both neighbours are longer. The four equal
/// sides of a square count the two that run most nearly south to north.
fn end_edges(fp: &Footprint) -> Vec<bool> {
    let n = fp.outer.len();
    let at = |i: usize| fp.outer.get(i % n).copied().unwrap_or_default();
    let len = |i: usize| at(i).dist(at(i + 1));
    let convex = |i: usize| (at(i) - at(i + n - 1)).cross(at(i + 1) - at(i)) > 0.0;
    let mut ends: Vec<bool> = (0..n).map(|i| convex(i) && convex(i + 1) && len(i) + NEAR < len(i + n - 1).min(len(i + 1))).collect();
    if n == 4 && !ends.iter().any(|e| *e) {
        let steep = |i: usize| (at(i + 1) - at(i)).normalized().y.abs();
        let odd = steep(1) > steep(0) - NEAR;
        ends = vec![!odd, odd, !odd, odd];
    }
    ends
}

/// What the roof does over each edge: the wall's own directive, else what the style says. The part of a building beside
/// a higher storey slopes from its own sides when it has nothing but end walls there.
fn ends_of(model: &ArchModel, roof: &Roof, fp: &Footprint) -> Vec<End> {
    let at_ends = match roof.shape.style {
        RoofStyle::Gable | RoofStyle::Gambrel | RoofStyle::Arched | RoofStyle::Curved => End::Gable,
        RoofStyle::DutchGable => End::DutchGable,
        RoofStyle::HalfHip => End::HalfHip,
        _ => End::Eave,
    };
    let ends = fp.edges.iter().zip(end_edges(fp));
    let ends: Vec<End> = ends
        .map(|(e, end)| match directive(model, e.wall) {
            _ if e.against => End::Gable,
            RoofDirective::Gable => End::Gable,
            RoofDirective::DutchGable => End::DutchGable,
            RoofDirective::HalfHip => End::HalfHip,
            RoofDirective::Auto if end => at_ends,
            _ => End::Eave,
        })
        .collect();
    if !fp.meets_storey() || ends.contains(&End::Eave) {
        return ends;
    }
    fp.edges.iter().map(|e| if e.against { End::Gable } else { End::Eave }).collect()
}

/// Whether the roof over `fp` is one plane, flat or a shed.
pub(crate) fn is_single(model: &ArchModel, roof: &Roof, fp: &Footprint) -> bool {
    matches!(roof.shape.style, RoofStyle::Flat | RoofStyle::Shed) || fp.edges.iter().any(|e| directive(model, e.wall) == RoofDirective::Shed)
}

/// `model` with what the roof over the whole building `fp` does over each of its walls written to them, so that a roof
/// over a part of the building does the same there.
pub(crate) fn with_ends(model: &ArchModel, roof: &Roof, fp: &Footprint) -> ArchModel {
    let mut told = model.clone();
    if roof.shape.is_plain() || is_single(model, roof, fp) {
        return told;
    }
    for (e, end) in fp.edges.iter().zip(ends_of(model, roof, fp)) {
        let wall = told.walls.iter_mut().find(|w| w.id == e.wall && w.roof_directive == RoofDirective::Auto && !w.is_curved());
        if let Some(wall) = wall {
            wall.roof_directive = match end {
                End::Gable => RoofDirective::Gable,
                End::DutchGable => RoofDirective::DutchGable,
                End::HalfHip => RoofDirective::HalfHip,
                End::Eave => RoofDirective::Hip,
            };
        }
    }
    told
}

/// Whether nothing would slope over the part `fp` of a building, all its own sides being told to be gable ends.
pub(crate) fn all_gables(model: &ArchModel, fp: &Footprint) -> bool {
    let level = |e: &FootprintEdge| e.against || directive(model, e.wall) == RoofDirective::Gable;
    fp.meets_storey() && fp.edges.iter().all(level)
}

fn over_skeleton(model: &ArchModel, level: u32, roof: &Roof, fp: &Footprint) -> Result<Shaped, RoofError> {
    let slopes = |fp: &Footprint| -> Vec<f64> {
        let plain = crate::roof::pitch_slopes(model, fp, roof);
        ends_of(model, roof, fp).iter().zip(plain).map(|(end, s)| if matches!(end, End::Gable | End::HalfHip) { f64::INFINITY } else { s }).collect()
    };
    if has_own(model, roof, fp) {
        if roof.shape.style.has_profile() || ends_of(model, roof, fp).iter().any(|e| matches!(e, End::DutchGable | End::HalfHip)) {
            return Err(RoofError::Shape("this roof style takes one overhang and one eave height: clear the walls' own"));
        }
        return crate::roof_eaves::build(model, level, roof, fp, &slopes(fp));
    }
    let (geom, mut planes) = slopes_over(model, level, roof, fp.clone(), &slopes)?;
    if planes.is_empty() {
        return Err(RoofError::Degenerate);
    }
    let ends = ends_of(model, roof, &geom.fp);
    if roof.shape.style.has_profile() {
        if ends.iter().any(|e| matches!(e, End::DutchGable | End::HalfHip)) {
            return Err(RoofError::Shape("a Dutch gable or a half hip needs a roof of one slope on each side"));
        }
        if geom.slopes.iter().filter(|s| s.is_finite()).any(|s| (s - roof.slope()).abs() > 1e-9) {
            return Err(RoofError::Shape("this roof style takes one pitch: clear the walls' own pitches"));
        }
        profile_planes(roof, &mut planes)?;
    }
    for (i, end) in ends.iter().enumerate() {
        match end {
            End::DutchGable => dutch_gable(&geom, roof, i, &mut planes)?,
            End::HalfHip => half_hip(model, &geom, roof, i, &mut planes)?,
            _ => {}
        }
    }
    let cut = ends.iter().any(|e| matches!(e, End::DutchGable | End::HalfHip));
    if cut && !side_by_side(&planes, &geom.fp.outer) {
        return Err(RoofError::Shape("the roof ends chosen for these walls do not fit together"));
    }
    let edges = plane_edges(&geom.fp, &planes);
    Ok((planes, edges))
}

/// How far each plane reaches from its eave line.
fn reach(plane: &RoofPlane) -> f64 {
    plane.ring.iter().filter_map(|p| plane.distance(*p)).fold(0.0, f64::max) - plane.eave_offset()
}

/// Give every plane the profile of the roof's style.
fn profile_planes(roof: &Roof, planes: &mut [RoofPlane]) -> Result<(), RoofError> {
    let far = planes.iter().map(reach).fold(0.0, f64::max);
    let near = planes.iter().map(reach).fold(f64::INFINITY, f64::min);
    let overhang = roof.overhang.max(0.0);
    let round = matches!(roof.shape.style, RoofStyle::Arched | RoofStyle::Curved);
    if round && far - near > 1e-4 {
        return Err(RoofError::Shape("a curved roof needs a building of one width"));
    }
    let profile = match roof.shape.style {
        RoofStyle::Arched => arch_profile(far, roof.shape.rise.unwrap_or_else(|| usual_rise(far, overhang)), overhang)?,
        RoofStyle::Curved if roof.shape.through.is_empty() => wave_profile(far, roof.shape.rise.unwrap_or(far * 0.5), overhang),
        RoofStyle::Curved => curve_through(&raised(&roof.shape), far, overhang)?,
        _ => broken_profile(roof, far, overhang)?,
    };
    let first = profile.points.first().copied().zip(profile.points.get(1).copied());
    let slope = match first {
        Some((a, b)) if !round => (b[1] - a[1]) / (b[0] - a[0]),
        _ => profile.height(far).unwrap_or(0.0) / far,
    };
    for p in planes {
        p.slope = slope;
        p.profile = Some(profile.clone());
    }
    Ok(())
}

/// The points a curved roof goes through, their heights scaled to the rise it has been given.
fn raised(shape: &RoofShape) -> Vec<[f64; 2]> {
    let eave = shape.through.first().filter(|p| p[0] == 0.0).map_or(0.0, |p| p[1]);
    let crown = shape.through.iter().map(|p| p[1] - eave).fold(0.0, f64::max);
    let scale = shape.rise.filter(|_| crown > NEAR).map_or(1.0, |rise| rise / crown);
    shape.through.iter().map(|p| [p[0], (p[1] - eave) * scale]).collect()
}

/// The two slopes of a gambrel or mansard roof reaching `far` from the eave.
fn broken_profile(roof: &Roof, far: f64, overhang: f64) -> Result<RoofProfile, RoofError> {
    let shape = &roof.shape;
    let mansard = shape.style == RoofStyle::Mansard;
    let lower = roof.slope();
    let upper = shape.upper_rise.unwrap_or(if mansard { 3.0 } else { 7.0 } * roof.pitch_run / 12.0) / roof.pitch_run;
    if !(upper < lower) {
        return Err(RoofError::Shape("the upper slope must be flatter than the lower one"));
    }
    let height = shape.break_height.unwrap_or(if mansard { (lower * far * 0.5).min(2.1) } else { lower * far / 3.0 });
    let run = height / lower;
    if !(run + 1e-3 < far) {
        return Err(RoofError::Shape("the slope must change below the ridge: lower the height where it does"));
    }
    let points = vec![[-overhang.max(0.1), -overhang.max(0.1) * lower], [run, height], [far, height + upper * (far - run)]];
    Ok(RoofProfile { points, smooth: false })
}

/// The rise of an arch when none is given: 0.6 of half its span, or as much as lets the round go on over the
/// overhang.
fn usual_rise(far: f64, overhang: f64) -> f64 {
    let usual = far * 0.6;
    if far + overhang <= (far * far + usual * usual) / (2.0 * usual) {
        return usual;
    }
    // The circle's radius has to reach the end of the overhang, and a little more so that it does not end upright.
    let radius = (far + overhang) * 1.02;
    radius - (radius * radius - far * far).max(0.0).sqrt()
}

/// A round arch rising `rise` from the eave to its crown at `far`, going on over the overhang.
pub fn arch_profile(far: f64, rise: f64, overhang: f64) -> Result<RoofProfile, RoofError> {
    if !(far > NEAR && rise > NEAR && rise <= far + NEAR) {
        return Err(RoofError::Shape("the rise of an arch must be above 0 and at most half its span"));
    }
    let radius = (far * far + rise * rise) / (2.0 * rise);
    if far + overhang > radius + NEAR {
        return Err(RoofError::Shape("the arch is too steep at the eave for the overhang: lower its rise or the overhang"));
    }
    // Angles from the crown to the eave line and to the end of the overhang.
    let turn = |x: f64| (x / radius).clamp(-1.0, 1.0).asin();
    let (eave, end) = (turn(far), turn(far + overhang));
    let step = (2.0 * (1.0 - SAGITTA / radius).clamp(-1.0, 1.0).acos()).clamp(0.02, 0.09);
    let strips = |angle: f64| ((angle / step).ceil() as usize).clamp(1, MAX_STRIPS);
    let point = |angle: f64| [far - radius * angle.sin(), radius * angle.cos() - (radius - rise)];
    let mut points = Vec::new();
    if overhang > NEAR {
        let n = strips(end - eave);
        points.extend((0..n).map(|i| point(end - (end - eave) * i as f64 / n as f64)));
    }
    let n = strips(eave).max(4);
    points.push([0.0, 0.0]);
    points.extend((1..n).map(|i| point(eave * (1.0 - i as f64 / n as f64))));
    points.push([far, rise]);
    Ok(RoofProfile { points, smooth: true })
}

/// An S-curve rising `rise` to its crown at `far`, level at both ends.
pub fn wave_profile(far: f64, rise: f64, overhang: f64) -> RoofProfile {
    const STRIPS: usize = 32;
    let mut points = Vec::with_capacity(STRIPS + 2);
    if overhang > NEAR {
        points.push([-overhang, 0.0]);
    }
    points.extend((0..=STRIPS).map(|i| {
        let t = i as f64 / STRIPS as f64;
        [far * t, rise * (1.0 - (std::f64::consts::PI * t).cos()) / 2.0]
    }));
    RoofProfile { points, smooth: true }
}

/// A smooth curve from the eave through `through`, its run stretched to `far`.
pub fn curve_through(through: &[[f64; 2]], far: f64, overhang: f64) -> Result<RoofProfile, RoofError> {
    const STEPS: usize = 8;
    let unusable = RoofError::Shape("the roof's curve cannot go through these points");
    if cadcraft_doc::arch::check_through(through).is_err() || through.is_empty() || !(far > NEAR) {
        return Err(unusable);
    }
    let last = through.last().map_or(0.0, |p| p[0]);
    let start = through.first().filter(|p| p[0] == 0.0).copied().unwrap_or([0.0, 0.0]);
    let rest = through.iter().skip(usize::from(through.first().is_some_and(|p| p[0] == 0.0)));
    // Heights are above the eave: the first point is the eave itself.
    let knots: Vec<[f64; 2]> = std::iter::once(start).chain(rest.copied()).map(|p| [p[0] / last * far, p[1] - start[1]]).collect();
    let slope = |i: usize, j: usize| knots.get(i).zip(knots.get(j)).map_or(0.0, |(a, b)| (b[1] - a[1]) / (b[0] - a[0]));
    let n = knots.len();
    let tangent = |i: usize| match i {
        0 => slope(0, 1),
        i if i + 1 == n => slope(n - 2, n - 1),
        i => (slope(i - 1, i) + slope(i, i + 1)) / 2.0,
    };
    let mut points = Vec::with_capacity((n - 1) * STEPS + 2);
    if overhang > NEAR {
        points.push([-overhang, -overhang * tangent(0)]);
    }
    for (i, w) in knots.windows(2).enumerate() {
        let (a, b, run) = (w[0], w[1], w[1][0] - w[0][0]);
        for k in 0..STEPS {
            let t = k as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let z = (2.0 * t3 - 3.0 * t2 + 1.0) * a[1]
                + (t3 - 2.0 * t2 + t) * run * tangent(i)
                + (3.0 * t2 - 2.0 * t3) * b[1]
                + (t3 - t2) * run * tangent(i + 1);
            points.push([a[0] + run * t, z]);
        }
    }
    points.extend(knots.last().copied());
    let profile = RoofProfile { points, smooth: true };
    if profile.is_valid() { Ok(profile) } else { Err(unusable) }
}

/// A curve from one edge of a roof to the other.
#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    /// A round arch of this rise.
    Arc(f64),
    /// Level at both edges and at the crown, of this rise: an eyebrow.
    Eyebrow(f64),
    /// Through these points, `[run, height]` from the first edge, the run stretched to the other edge.
    Through(Vec<[f64; 2]>),
}

impl Span {
    /// The profile across `width` metres.
    pub fn profile(&self, width: f64) -> Result<RoofProfile, RoofError> {
        let half = match self {
            Span::Arc(rise) => arch_profile(width / 2.0, *rise, 0.0)?,
            Span::Eyebrow(rise) if *rise > NEAR && *rise <= width => wave_profile(width / 2.0, *rise, 0.0),
            Span::Eyebrow(_) => return Err(RoofError::Shape("the rise of an eyebrow must be above 0 and at most its width")),
            Span::Through(points) => return curve_through(points, width, 0.0),
        };
        let mut points = half.points;
        let back: Vec<[f64; 2]> = points.iter().rev().skip(1).map(|p| [width - p[0], p[1]]).collect();
        points.extend(back);
        Ok(RoofProfile { points, smooth: true })
    }
}

/// The part of `ring` where `side` (linear over the plan) is not negative.
pub(crate) fn clip(ring: &[Vec2], side: impl Fn(Vec2) -> f64) -> Vec<Vec2> {
    let snap = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
    let s: Vec<f64> = ring.iter().map(|p| snap(side(*p))).collect();
    let mut out = Vec::with_capacity(ring.len() + 2);
    let next = ring.iter().zip(&s).cycle().skip(1);
    for ((p, sp), (q, sq)) in ring.iter().zip(&s).zip(next) {
        if *sp >= 0.0 {
            out.push(*p);
        }
        if (*sp > 0.0 && *sq < 0.0) || (*sp < 0.0 && *sq > 0.0) {
            out.push(*p + (*q - *p) * (*sp / (*sp - *sq)));
        }
    }
    clean(out)
}

/// `ring` without repeated points; empty when nothing with an area is left.
pub fn clean(mut ring: Vec<Vec2>) -> Vec<Vec2> {
    ring.dedup_by(|a, b| a.near(*b, 1e-9));
    while ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.near(*b, 1e-9)) {
        ring.pop();
    }
    if ring.len() < 3 || crate::poly::ring_area(&ring).abs() < 1e-9 { Vec::new() } else { ring }
}

/// The one ring around `a` and `b`, which share a border.
pub(crate) fn join_rings(a: &[Vec2], b: &[Vec2]) -> Option<Vec<Vec2>> {
    let line = |r: &[Vec2]| [Polyline::from_points(r, true)];
    let joined = boolean_regions(&line(a), &line(b), BoolOp::Union).ok()?;
    let [ring] = joined.as_slice() else { return None };
    let ring: Vec<Vec2> = ring.vertices.iter().map(|v| v.p).collect();
    let n = ring.len();
    // Points in line with their neighbours say nothing.
    let kept: Vec<Vec2> = (0..n)
        .filter_map(|i| {
            let (p, q, r) = (*ring.get((i + n - 1) % n)?, *ring.get(i)?, *ring.get((i + 1) % n)?);
            let off = (r - p).cross(q - p).abs() / (r - p).len().max(1e-12);
            (off > 1e-9).then_some(q)
        })
        .collect();
    (kept.len() >= 3).then(|| crate::poly::ensure_ccw(&kept))
}

fn set_ring(plane: &mut RoofPlane, ring: Vec<Vec2>) {
    plane.projected_area = crate::poly::ring_area(&ring).abs();
    plane.ring = ring;
}

fn on_edge(plane: &RoofPlane, a: Vec2, b: Vec2) -> bool {
    plane.base_edge == [a.x, a.y, b.x, b.y]
}

/// Where the slopes beside a Dutch gable stand above its end slope: the line between them (the end slope
/// on its left), the height of the end slope there, and the plane above. Also where a roof stands above the wall of a
/// higher storey it ends at ([`crate::roof_storeys::faces_over_storeys`]): the storey is on the left, `z` its wall's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GableFace {
    pub a: Vec2,
    pub b: Vec2,
    pub z: f64,
    /// The index of the plane that goes on above.
    pub plane: usize,
}

impl GableFace {
    /// Over the line from `a` to `b`, from the height `z` up to the plane number `plane`.
    pub fn new((a, b): (Vec2, Vec2), z: f64, plane: usize) -> GableFace {
        GableFace { a, b, z, plane }
    }
}

/// The upright gables of the Dutch gables among `planes`.
pub fn gable_faces(planes: &[RoofPlane]) -> Vec<GableFace> {
    let mut out = Vec::new();
    for skirt in planes.iter().filter(|p| p.part == PlanePart::Skirt) {
        for (plane, above) in planes.iter().enumerate() {
            for (a, b) in shared(&skirt.ring, &above.ring) {
                let mid = (a + b) * 0.5;
                let Some((z, top)) = underside_z_of(skirt, mid).zip(underside_z_of(above, mid)) else { continue };
                if top - z > 1e-4 {
                    out.push(GableFace { a, b, z, plane });
                }
            }
        }
    }
    out
}

/// Whether rings `a` and `b` share a stretch of border.
fn touch(a: &[Vec2], b: &[Vec2]) -> bool {
    shared(a, b).next().is_some()
}

/// The stretches of border rings `a` and `b` have in common, along `a`.
pub fn shared<'a>(a: &'a [Vec2], b: &'a [Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + 'a {
    let edges = |r: &'a [Vec2]| r.iter().copied().zip(r.iter().copied().cycle().skip(1));
    edges(a).flat_map(move |(p, q)| edges(b).filter_map(move |(r, s)| overlap(p, q, r, s)))
}

/// The common stretch of the segments `p`-`q` and `r`-`s` when they lie in one line.
fn overlap(p: Vec2, q: Vec2, r: Vec2, s: Vec2) -> Option<(Vec2, Vec2)> {
    common(p, q, r, s, NEAR)
}

/// The stretch of the segment `p`-`q` along which `r`-`s` is no further than `off` from its line.
pub(crate) fn common(p: Vec2, q: Vec2, r: Vec2, s: Vec2, off: f64) -> Option<(Vec2, Vec2)> {
    let len = p.dist(q);
    let dir = (q - p) / len;
    if len < NEAR || dir.cross(r - p).abs() > off || dir.cross(s - p).abs() > off {
        return None;
    }
    let (u, v) = (dir.dot(r - p), dir.dot(s - p));
    let (lo, hi) = (u.min(v).max(0.0), u.max(v).min(len));
    (hi - lo > 1e-5).then(|| (p + dir * lo, p + dir * hi))
}

/// Height of a slope at `p` over its own eave: the skeleton lets all eaves start at one height.
fn over_eave(plane: &RoofPlane, p: Vec2) -> Option<f64> {
    Some(underside_z_of(plane, p)? - plane.eave_z)
}

const NOT_CLOSED: RoofError = RoofError::Shape("the slopes beside this wall do not close over it: a Dutch gable needs the end of a hip");

/// Whether `slopes`, carried on over `above`, make a whole roof there: along its border each goes on from its own
/// plane, and the only open side is the one it starts from, where `far` is 0.
fn closes_over(above: &[Vec2], slopes: &[RoofPlane], far: impl Fn(Vec2) -> f64) -> bool {
    let border = above.iter().copied().zip(above.iter().copied().cycle().skip(1));
    let mut open = border.filter(|(a, b)| a.dist(*b) > NEAR && (far(*a).abs() > NEAR || far(*b).abs() > NEAR));
    open.all(|(a, b)| {
        let whole = [a, b];
        let mut covered = 0.0;
        for own in slopes {
            for (p, q) in shared(&whole, &own.ring).filter(|(p, q)| (*q - *p).dot(b - a) > 0.0) {
                let lowest_is_own = |t: f64| {
                    let at = p + (q - p) * t;
                    let z = |s: &RoofPlane| over_eave(s, at).unwrap_or(f64::INFINITY);
                    slopes.iter().all(|s| z(s) > z(own) - NEAR)
                };
                if ![0.02, 0.5, 0.98].into_iter().all(lowest_is_own) {
                    return false;
                }
                covered += p.dist(q);
            }
        }
        (covered - a.dist(b)).abs() < 1e-4
    })
}

/// Whether `planes` lie side by side over `outline`, none over another and nothing left out.
fn side_by_side(planes: &[RoofPlane], outline: &[Vec2]) -> bool {
    let line = |r: &[Vec2]| [Polyline::from_points(r, true)];
    let over = |p: &RoofPlane, q: &RoofPlane| {
        let both = boolean_regions(&line(&p.ring), &line(&q.ring), BoolOp::Intersect);
        both.is_ok_and(|b| b.iter().any(|r| crate::poly::ring_area(&r.vertices.iter().map(|v| v.p).collect::<Vec<_>>()) > 1e-4))
    };
    let whole: f64 = planes.iter().map(|p| crate::poly::ring_area(&p.ring)).sum();
    (whole - crate::poly::ring_area(outline)).abs() < 1e-3 && !planes.iter().enumerate().any(|(i, p)| planes.iter().skip(i + 1).any(|q| over(p, q)))
}

/// The end slope over edge `i` stops at a height; from there on the slopes beside it go up to the ridge,
/// with an upright gable between.
fn dutch_gable(geom: &RoofGeom, roof: &Roof, i: usize, planes: &mut [RoofPlane]) -> Result<(), RoofError> {
    let edge = geom.fp.edges.get(i).ok_or(RoofError::Degenerate)?;
    let Some(k) = planes.iter().position(|p| on_edge(p, edge.a, edge.b)) else { return Err(RoofError::Degenerate) };
    let hip = planes.get(k).ok_or(RoofError::Degenerate)?.clone();
    let top = reach(&hip) * hip.slope;
    let height = roof.shape.break_height.unwrap_or(top / 2.0);
    if !(height + 1e-3 < top) {
        return Err(RoofError::Shape("the Dutch gable must start below the ridge"));
    }
    let cut = height / hip.slope + hip.eave_offset();
    let far = |p: Vec2| hip.distance(p).unwrap_or(0.0) - cut;
    let above = clip(&hip.ring, far);
    let beside: Vec<usize> = (0..planes.len()).filter(|&j| j != k && planes.get(j).is_some_and(|p| touch(&p.ring, &above))).collect();
    let slopes: Vec<RoofPlane> = beside.iter().filter_map(|&j| planes.get(j).cloned()).collect();
    if !closes_over(&above, &slopes, far) {
        return Err(NOT_CLOSED);
    }
    for (n, &j) in beside.iter().enumerate() {
        let Some(own) = slopes.get(n) else { continue };
        let mut part = above.clone();
        for (_, other) in slopes.iter().enumerate().filter(|(m, _)| *m != n) {
            part = clip(&part, |p| over_eave(other, p).unwrap_or(0.0) - over_eave(own, p).unwrap_or(0.0));
        }
        if part.is_empty() {
            continue;
        }
        let joined = join_rings(&own.ring, &part).ok_or(NOT_CLOSED)?;
        if let Some(p) = planes.get_mut(j) {
            set_ring(p, joined);
        }
    }
    let below = clip(&hip.ring, |p| -far(p));
    if let Some(p) = planes.get_mut(k) {
        set_ring(p, below);
        p.part = PlanePart::Skirt;
    }
    Ok(())
}

const NO_HALF_HIP: RoofError = RoofError::Shape("a half hip needs a gable with a ridge: this wall has none");

/// A small hip over the gable of edge `i`, from a height up to the ridge.
fn half_hip(model: &ArchModel, geom: &RoofGeom, roof: &Roof, i: usize, planes: &mut Vec<RoofPlane>) -> Result<(), RoofError> {
    let edge = geom.fp.edges.get(i).ok_or(RoofError::Degenerate)?;
    let eave = geom.eave_z.get(i).copied().ok_or(RoofError::Degenerate)?;
    let here = |ring: &[Vec2]| touch(ring, &[edge.a, edge.b]);
    let gable: Vec<usize> = (0..planes.len()).filter(|&j| planes.get(j).is_some_and(|p| here(&p.ring))).collect();
    let on_line = |p: Vec2| (edge.b - edge.a).normalized().cross(p - edge.a).abs() < NEAR;
    let peak = gable
        .iter()
        .filter_map(|&j| planes.get(j))
        .flat_map(|p| p.ring.iter().filter(|q| on_line(**q)).filter_map(|q| underside_z_of(p, *q)))
        .fold(f64::NEG_INFINITY, f64::max);
    let height = roof.shape.break_height.unwrap_or((peak - eave) / 2.0);
    if !(height > 0.0 && eave + height + 1e-3 < peak) {
        return Err(RoofError::Shape("the half hip must start above the eave and below the ridge"));
    }
    let own = model.wall(edge.wall).and_then(|w| w.roof_pitch).filter(|p| p.is_finite() && *p > 0.0).map(|p| p / roof.pitch_run);
    let mut hip = RoofPlane {
        slope: own.unwrap_or(roof.slope()),
        eave_wall: Some(edge.wall),
        base_edge: [edge.a.x, edge.a.y, edge.b.x, edge.b.y],
        thickness: roof.thickness,
        overhang: roof.overhang.max(0.0),
        eave_z: eave + height,
        part: PlanePart::Skirt,
        ..RoofPlane::default()
    };
    let over = |p: &RoofPlane, q: Vec2| underside_z_of(p, q).unwrap_or(0.0) - underside_z_of(&hip, q).unwrap_or(0.0);
    let mut ring: Vec<Vec2> = Vec::new();
    let mut kept: Vec<(usize, Vec<Vec2>)> = Vec::new();
    for &j in &gable {
        let Some(p) = planes.get(j) else { continue };
        let cut = clip(&p.ring, |q| over(p, q));
        if cut.is_empty() {
            continue;
        }
        // Away from the end wall the small hip ends where it meets the slopes.
        if cut.iter().any(|q| !on_line(*q) && over(p, *q) > NEAR) {
            return Err(RoofError::Shape("the half hip runs past the end of the ridge: start it higher or make it steeper"));
        }
        kept.push((j, clip(&p.ring, |q| -over(p, q))));
        ring = if ring.is_empty() { cut } else { join_rings(&ring, &cut).ok_or(NO_HALF_HIP)? };
    }
    if ring.is_empty() || kept.iter().any(|(_, r)| r.is_empty()) {
        return Err(NO_HALF_HIP);
    }
    for (j, r) in kept {
        if let Some(p) = planes.get_mut(j) {
            set_ring(p, r);
        }
    }
    set_ring(&mut hip, ring);
    planes.push(hip);
    Ok(())
}

/// The outline as eaves, as the plain roof stores them.
pub(crate) fn outline_edges(outline: &Footprint, planes: &[RoofPlane]) -> Vec<RoofEdge> {
    let z = |p: Vec2| {
        let over = planes.iter().filter(|q| q.is_covering() && crate::ceiling::ring_holds(&q.ring, p));
        over.filter_map(|q| underside_z_of(q, p)).fold(f64::INFINITY, f64::min)
    };
    let base = planes.first().map_or(0.0, |p| p.eave_z);
    let at = |p: Vec2| Some(z(p)).filter(|z| z.is_finite()).unwrap_or(base);
    outline.edges.iter().map(|e| RoofEdge { kind: RoofEdgeKind::Eave, a: e.a, b: e.b, za: at(e.a), zb: at(e.b), ..Default::default() }).collect()
}

/// The ridges, hips, valleys, knees and gable faces between `planes`, then the outline.
pub(crate) fn plane_edges(outline: &Footprint, planes: &[RoofPlane]) -> Vec<RoofEdge> {
    let mut edges: Vec<RoofEdge> = Vec::new();
    for (i, p) in planes.iter().enumerate() {
        for q in planes.iter().skip(i + 1) {
            for (a, b) in shared(&p.ring, &q.ring) {
                edges.extend(edge_between(p, q, a, b));
            }
        }
        edges.extend(knees(p));
    }
    let mut edges = join_in_line(edges);
    edges.extend(outline_edges(outline, planes));
    edges
}

/// The kind and heights of the border `a`-`b` between `p` and `q`; `None` inside one flat surface.
pub(crate) fn edge_between(p: &RoofPlane, q: &RoofPlane, a: Vec2, b: Vec2) -> Option<RoofEdge> {
    let mid = (a + b) * 0.5;
    let (zp, zq) = (underside_z_of(p, mid)?, underside_z_of(q, mid)?);
    let lower = |v: Vec2| Some(underside_z_of(p, v)?.min(underside_z_of(q, v)?));
    let (za, zb) = (lower(a)?, lower(b)?);
    let edge = |kind| Some(RoofEdge { kind, a, b, za, zb, ..Default::default() });
    if (zp - zq).abs() > 1e-4 {
        return edge(RoofEdgeKind::GableEnd);
    }
    // How each side goes on from the border.
    let out = (b - a).normalized().perp() * 0.01;
    let (dp, dq) = (underside_z_of(p, mid + out)? - zp, underside_z_of(q, mid - out)? - zq);
    let bend = dp + dq;
    if bend.abs() < 1e-7 {
        return None;
    }
    let level = (za - zb).abs() <= 1e-6;
    edge(if bend > 0.0 {
        RoofEdgeKind::Valley
    } else if level {
        RoofEdgeKind::Ridge
    } else {
        RoofEdgeKind::Hip
    })
}

/// The lines where the slope of a gambrel or mansard plane changes.
fn knees(p: &RoofPlane) -> Vec<RoofEdge> {
    let Some(profile) = p.profile.as_ref().filter(|f| !f.smooth) else { return Vec::new() };
    let inner = profile.points.len().saturating_sub(2);
    let mut out = Vec::new();
    for [d, z] in profile.points.iter().skip(1).take(inner) {
        let below = clip(&p.ring, |v| d + p.eave_offset() - p.distance(v).unwrap_or(0.0));
        let on: Vec<Vec2> = below.iter().copied().filter(|v| p.distance(*v).is_some_and(|x| (x - d - p.eave_offset()).abs() < NEAR)).collect();
        if let [a, b] = on.as_slice() {
            out.push(RoofEdge { kind: RoofEdgeKind::Knee, a: *a, b: *b, za: p.eave_z + z, zb: p.eave_z + z, ..Default::default() });
        }
    }
    out
}

/// `edges` with those of one kind that run on in one line joined.
fn join_in_line(edges: Vec<RoofEdge>) -> Vec<RoofEdge> {
    let mut out: Vec<RoofEdge> = Vec::with_capacity(edges.len());
    for e in edges {
        let runs_on = |o: &RoofEdge| {
            let (d, f) = ((o.b - o.a).normalized(), (e.b - e.a).normalized());
            o.kind == e.kind && d.cross(f).abs() < 1e-6 && [o.a, o.b].iter().any(|p| [e.a, e.b].iter().any(|q| p.near(*q, NEAR)))
        };
        let Some(o) = out.iter_mut().find(|o| runs_on(o)) else {
            out.push(e);
            continue;
        };
        let ends = [(o.a, o.za), (o.b, o.zb), (e.a, e.za), (e.b, e.zb)];
        let dir = (o.b - o.a).normalized();
        let along = |p: &(Vec2, f64)| (p.0 - ends[0].0).dot(dir);
        let first = ends.iter().min_by(|p, q| along(p).total_cmp(&along(q)));
        let last = ends.iter().max_by(|p, q| along(p).total_cmp(&along(q)));
        if let Some((s, t)) = first.zip(last) {
            (o.a, o.za, o.b, o.zb) = (s.0, s.1, t.0, t.1);
        }
    }
    out
}
