//! The dressing of a roof's edges in 3D ([`RoofTrim`]): one mesh per kind, each of closed solids that
//! touch the roof's underside from below.

use cadcraft_arch::ceiling::underside_z_of;
use cadcraft_arch::roof_shape::shared;
use cadcraft_doc::arch::{GableTrim, PlanePart, Roof, RoofPlane, RoofTrim, TailEnd};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::planar::{PlaneZ, push_between, split_by_level, underside_plane};
use crate::roof_edge::{BOARD, COVER, Edge, LIP, Side};
use crate::solid::{Frame, push_profile};

/// An overhang smaller than this has no room for trim under it (metres).
const LEAST: f64 = 0.04;
/// How far a tail's end stands back from the roof's edge, and gable timber from the gable's, without a board (metres).
const BACK: f64 = 0.02;
/// How far the beams in a gable come out through its rake board, and how far a truss stands in front of it, under the
/// lip of the covering (metres).
const THROUGH: f64 = 0.05;
const AHEAD: f64 = 0.01;
/// Width, height and wall of a gutter (metres).
const GUTTER: (f64, f64, f64) = (0.12, 0.1, 0.01);
/// How far the top of a gutter hangs below the covering, and how far a return stands out from the boards (metres).
const DROP: f64 = 0.005;
const PROUD: f64 = 0.004;
/// Most members along one edge.
const MOST: usize = 500;

/// An eave of a straight slope: its two ends (the roof on the left of `a` to `b`).
struct Eave<'a> {
    plane: &'a RoofPlane,
    a: Vec2,
    b: Vec2,
    along: Vec2,
    up: Vec2,
    /// How much the plane rises over a metre inwards.
    slope: f64,
    /// How far the roof goes past the wall under the eave.
    reach: f64,
    /// The gable at each end, where it is open.
    gables: [Option<Gable>; 2],
    /// How far inside the edge the face of the board over it stands: less than 0 where it stands outside.
    face: f64,
    /// Whether a board covers the ends of the tails.
    closed: bool,
}

/// The open sloping edge of a plane at one end of its eave.
#[derive(Clone, Copy)]
struct Gable {
    peak: Vec2,
    /// How far the roof goes past the wall of the gable.
    reach: f64,
    /// How far inside the edge the timber under it starts: less than 0 where it stands outside.
    front: f64,
}

impl Eave<'_> {
    /// The corner at each end that has a gable, with the way inwards along the eave.
    fn ends(&self) -> impl Iterator<Item = (Vec2, Vec2, Gable)> {
        let ends = [(self.a, self.along, self.gables[0]), (self.b, -self.along, self.gables[1])];
        ends.into_iter().filter_map(|(corner, inward, gable)| Some((corner, inward, gable?)))
    }
}

/// Whether `plane` is one that takes trim: a slope with an eave, and not a curve.
pub(crate) fn takes_trim(plane: &RoofPlane) -> bool {
    let slope = matches!(plane.part, PlanePart::Slope | PlanePart::Shed | PlanePart::Skirt);
    slope && plane.profile.as_ref().is_none_or(|f| !f.smooth) && plane.slope.is_finite()
}

/// How far the roof goes past the wall under its edges of kind `edge`. A plane drawn by hand has no overhang of its own:
/// the wall under it says how far it is.
fn reach(roof: &Roof, plane: &RoofPlane, sides: &[Side], edge: Edge) -> f64 {
    let own = plane.eave_offset();
    if own > 0.0 || !roof.manual {
        return own;
    }
    sides.iter().filter(|s| s.edge == edge).filter_map(|s| s.room).reduce(f64::min).map_or(0.0, |r| r.max(0.0))
}

/// Whether rafter tails show under the eave of `plane`.
pub(crate) fn shows_tails(roof: &Roof, plane: &RoofPlane, sides: &[Side]) -> bool {
    roof.trim.tails > 0.0 && roof.trim.check().is_ok() && takes_trim(plane) && reach(roof, plane, sides, Edge::Eave) >= LEAST
}

/// The low edges of a plane drawn by hand, whichever way its base edge runs and whatever part of the edge it is.
fn drawn_eaves(sides: &[Side]) -> Vec<[Vec2; 2]> {
    let mut out: Vec<[Vec2; 2]> = Vec::new();
    for (side, next) in sides.iter().zip(sides.iter().cycle().skip(1)).filter(|(s, _)| s.edge == Edge::Eave) {
        let straight = |[p, q]: &[Vec2; 2]| q.near(side.from, 1e-6) && (*q - *p).normalized().dot((next.from - side.from).normalized()) > 1.0 - 1e-9;
        match out.last_mut().filter(|e| straight(e)) {
            Some(last) => last[1] = next.from,
            None => out.push([side.from, next.from]),
        }
    }
    // The outline may start in the middle of an edge.
    let ends = out.first().copied().zip(out.last().copied()).filter(|_| out.len() > 1);
    if let Some(([a, b], [c, d])) = ends
        && d.near(a, 1e-6)
        && (b - a).normalized().dot((d - c).normalized()) > 1.0 - 1e-9
    {
        out.pop();
        out.iter_mut().take(1).for_each(|e| e[0] = c);
    }
    out
}

/// The edge of `plane` going up from its corner `p`, to its other end, when no other plane has it.
fn rake(roof: &Roof, plane: &RoofPlane, p: Vec2, up: Vec2) -> Option<Vec2> {
    let edges = plane.ring.iter().copied().zip(plane.ring.iter().copied().cycle().skip(1));
    let ends = edges.flat_map(|(a, b)| [(a, b), (b, a)]).filter(|(a, _)| a.near(p, 1e-6));
    let top = ends.map(|(_, b)| b).find(|b| (*b - p).normalized().dot(up) > 1.0 - 1e-6)?;
    let taken = roof.planes.iter().filter(|q| !std::ptr::eq(*q, plane)).any(|q| shared(&[p, top], &q.ring).next().is_some());
    (!taken).then_some(top)
}

fn eaves<'a>(roof: &'a Roof, sides: &[Vec<Side>]) -> Vec<Eave<'a>> {
    let slopes = roof.planes.iter().enumerate().filter(|(_, p)| takes_trim(p) && p.eave_z.is_finite());
    let of = |i: usize| sides.get(i).map_or(&[][..], Vec::as_slice);
    slopes
        .flat_map(|(i, plane)| {
            let ends = |[x0, y0, x1, y1]: [f64; 4]| [Vec2::new(x0, y0), Vec2::new(x1, y1)];
            let edges = if roof.manual {
                drawn_eaves(of(i))
            } else if plane.part == PlanePart::Slope {
                vec![ends(plane.base_edge)]
            } else {
                cadcraft_arch::roof_parts::eave_stretches(plane).into_iter().map(ends).collect()
            };
            edges.into_iter().map(move |edge| (plane, of(i), edge))
        })
        .filter_map(|(plane, sides, [a, b])| {
            let along = (b - a).normalized();
            let corner = |p: Vec2| plane.ring.iter().any(|q| q.near(p, 1e-6));
            if along == Vec2::ZERO || !corner(a) || !corner(b) {
                return None;
            }
            // The board over the eave, with what the roof has grown by to have it in front of the wall.
            let bare = shows_tails(roof, plane, sides) && !roof.trim.tail_fascia;
            let eave = sides.iter().find(|s| s.edge == Edge::Eave);
            let face = eave.filter(|_| roof.fascia || bare).map_or(0.0, |s| LIP - s.out(1.0));
            let up = along.perp();
            let gable = |p: Vec2| {
                let peak = rake(roof, plane, p, up)?;
                let near = |(s, next): &(&Side, &Side)| s.edge == Edge::Rake && (s.from.near(p, 1e-6) || next.from.near(p, 1e-6));
                let side = sides.iter().zip(sides.iter().cycle().skip(1)).find(near).map(|(s, _)| s);
                let front = side
                    .filter(|_| roof.fascia)
                    .map_or(BACK, |s| LIP - s.out(1.0) - if roof.trim.gable == GableTrim::Beams { THROUGH } else { AHEAD });
                let reach = if roof.manual { side.and_then(|s| s.room).map_or(0.0, |r| r.max(0.0)) } else { plane.eave_offset() };
                Some(Gable { peak, reach, front })
            };
            Some(Eave {
                plane,
                a,
                b,
                along,
                up,
                slope: if roof.manual { plane.slope.abs() } else { plane.slope },
                reach: reach(roof, plane, sides, Edge::Eave),
                gables: [gable(a), gable(b)],
                face,
                closed: roof.fascia && !bare,
            })
        })
        .collect()
}

pub(crate) fn trim_meshes(roof: &Roof, sides: &[Vec<Side>]) -> Vec<Mesh> {
    let trim = &roof.trim;
    if trim.is_plain() || trim.check().is_err() {
        return Vec::new();
    }
    let part = |name: &str| Mesh::new(name, roof.id);
    let (mut tails, mut returns, mut timber, mut gutters) =
        (part("fascia-tails"), part("fascia-returns"), part("fascia-timber"), part("fascia-gutter"));
    let eaves = eaves(roof, sides);
    for e in &eaves {
        if trim.tails > 0.0 {
            push_tails(&mut tails, e, trim);
        }
        if trim.gutters {
            push_gutter(&mut gutters, e);
        }
        if trim.returns > 0.0 {
            push_returns(&mut returns, e, trim, roof.fascia);
        }
        if trim.gable == GableTrim::Beams {
            push_beams(&mut timber, e, trim);
        }
    }
    if trim.gable == GableTrim::Truss {
        push_trusses(&mut timber, &eaves, trim);
    }
    let mut out = vec![tails, returns, timber, gutters];
    out.retain(|m| !m.indices.is_empty() && m.positions.iter().flatten().all(|v| v.is_finite()));
    for m in &mut out {
        m.level_elevation = roof.planes.first().map_or(0.0, |p| p.eave_z);
    }
    out
}

/// `count` places `spacing` apart in the middle of `from`..`to`.
fn places(from: f64, to: f64, spacing: f64) -> Vec<f64> {
    let room = to - from;
    if !(room >= 0.0 && spacing > 0.0) {
        return Vec::new();
    }
    let n = ((room / spacing + 1e-9).floor() as usize).min(MOST);
    let first = (from + to - spacing * n as f64) / 2.0;
    (0..=n).map(|i| first + spacing * i as f64).collect()
}

/// The ends of the rafters from the wall to the roof's edge.
fn push_tails(mesh: &mut Mesh, e: &Eave<'_>, trim: &RoofTrim) {
    let reach = e.reach;
    if reach < LEAST {
        return;
    }
    let deep = trim.depth * e.slope.hypot(1.0);
    let z = |v: f64| underside_z_of(e.plane, e.a + e.up * v).unwrap_or(e.plane.eave_z);
    let tip = if trim.tail_end == TailEnd::Taper { deep / 2.0 } else { deep };
    let (v0, v1) = (if e.closed { e.face + BOARD } else { BACK }, reach);
    let ring = [Vec2::new(v0, z(v0)), Vec2::new(v0, z(v0) - tip), Vec2::new(v1, z(v1) - deep), Vec2::new(v1, z(v1))];
    let [first, last] = e.gables.map(|g| g.map_or(reach, |g| g.reach) + trim.width / 2.0);
    for u in places(first, e.a.dist(e.b) - last, trim.tails) {
        if let Some(frame) = Frame::new(e.a + e.along * u, e.up, 0.0) {
            push_profile(mesh, &ring, -trim.width / 2.0, trim.width / 2.0, &frame);
        }
    }
}

/// An open channel along the eave, against its board and right under the end of the covering.
fn push_gutter(mesh: &mut Mesh, e: &Eave<'_>) {
    let (w, h, t) = GUTTER;
    let slope = eave_slope(e);
    let out = -e.face;
    let thick = (e.plane.thickness - COVER).max(e.plane.thickness / 2.0);
    let under = underside_z_of(e.plane, e.a).unwrap_or(e.plane.eave_z);
    let top = (under + thick * slope.hypot(1.0) - slope.max(0.0) * (out + LIP) - DROP).max(under);
    // Seen along the eave, from the roof's edge outwards; the outer side leans.
    let ring = [(0.0, top), (0.0, top - h), (w * 0.7, top - h), (w, top), (w - t, top), (w * 0.7 - t, top - h + t), (t, top - h + t), (t, top)];
    let ring = ring.map(|(x, z)| Vec2::new(x + out, z));
    if let Some(frame) = Frame::new(e.a, -e.up, 0.0) {
        let len = (e.b - e.a).dot(frame.left());
        push_profile(mesh, &ring, len.min(0.0), len.max(0.0), &frame);
    }
}

/// The eave turned round the corner onto the gable: a small hipped piece under the gable's edge.
fn push_returns(mesh: &mut Mesh, e: &Eave<'_>, trim: &RoofTrim, fascia: bool) {
    let deep = if !fascia {
        trim.depth
    } else if e.plane.fascia_depth > 0.0 {
        e.plane.fascia_depth
    } else {
        0.1
    };
    let Some(under) = underside_plane_near_eave(e.plane) else { return };
    let foot = underside_z_of(e.plane, e.a).unwrap_or(e.plane.eave_z);
    for (corner, inward, gable) in e.ends().filter(|(_, _, g)| g.reach >= LEAST && e.reach >= LEAST) {
        let reach = gable.reach;
        let long = (trim.returns + e.reach).min(corner.dist(gable.peak) - 0.05);
        if long <= 0.0 {
            continue;
        }
        // A little in front of the boards.
        let edge = if e.face == 0.0 { 0.0 } else { e.face - PROUD };
        let ring = [(edge, edge), (reach, edge), (reach, long), (edge, long)].map(|(u, v)| corner + inward * u + e.up * v);
        // It slopes up to the wall like the roof does, and ends under the roof itself.
        let own = PlaneZ::new(inward.x * e.slope, inward.y * e.slope, foot - e.slope * inward.dot(corner));
        let gap = PlaneZ::new(under.a - own.a, under.b - own.b, under.c - own.c);
        let (roof_lower, own_lower) = split_by_level(&ring, gap, 0.0);
        for (part, z) in [(roof_lower, under), (own_lower, own)] {
            if !part.is_empty() {
                push_between(mesh, &part, &[], PlaneZ::flat(foot - deep), z);
            }
        }
    }
}

/// The slope of the plane's first stretch.
fn eave_slope(e: &Eave<'_>) -> f64 {
    let first = e.plane.profile.as_ref().and_then(|f| Some((f.points.first()?, f.points.get(1)?)));
    first.map_or(e.slope, |(p, q)| (q[1] - p[1]) / (q[0] - p[0]))
}

/// The underside of the plane's first stretch.
fn underside_plane_near_eave(plane: &RoofPlane) -> Option<PlaneZ> {
    if plane.profile.is_none() {
        return underside_plane(plane);
    }
    underside_plane(cadcraft_arch::roof_parts::strips(plane).first()?)
}

/// Beam ends out of the gable wall, up the slope at even steps.
fn push_beams(mesh: &mut Mesh, e: &Eave<'_>, trim: &RoofTrim) {
    for (corner, inward, gable) in e.ends().filter(|(_, _, g)| g.reach >= LEAST) {
        let long = corner.dist(gable.peak);
        let half = trim.width / 2.0;
        let ring = |v: f64| {
            let z = [v - half, v + half].map(|v| underside_z_of(e.plane, corner + e.up * v).unwrap_or(e.plane.eave_z));
            let low = z[0].min(z[1]) - trim.depth;
            [Vec2::new(v - half, low), Vec2::new(v + half, low), Vec2::new(v + half, z[1]), Vec2::new(v - half, z[0])]
        };
        let Some(frame) = Frame::new(corner, e.up, 0.0) else { continue };
        // From in front of the board to the wall.
        let side = inward.dot(frame.left()).signum();
        let (t0, t1) = (gable.front * side, gable.reach * side);
        for v in places(e.reach + half, long - half - 1e-3, trim.beam_spacing) {
            push_profile(mesh, &ring(v), t0.min(t1), t0.max(t1), &frame);
        }
    }
}

/// A small truss under the peak of every gable two like slopes make.
fn push_trusses(mesh: &mut Mesh, eaves: &[Eave<'_>], trim: &RoofTrim) {
    for (i, left) in eaves.iter().enumerate() {
        for right in eaves.iter().skip(i + 1) {
            let like = (left.slope - right.slope).abs() < 1e-9 && left.plane.profile.is_none();
            for (foot, inward, gable) in left.ends().filter(|(_, _, g)| like && g.reach >= LEAST) {
                if right.ends().any(|(_, _, other)| gable.peak.near(other.peak, 1e-6)) {
                    push_truss(mesh, left, (foot, inward, gable), trim);
                }
            }
        }
    }
}

fn push_truss(mesh: &mut Mesh, e: &Eave<'_>, (foot, inward, gable): (Vec2, Vec2, Gable), trim: &RoofTrim) {
    let peak = gable.peak;
    let Some(top) = underside_z_of(e.plane, peak) else { return };
    let across = (peak - foot).normalized();
    let Some(frame) = Frame::new(peak, across, 0.0) else { return };
    let (s, d, half) = (e.slope, trim.depth, trim.width / 2.0);
    // The rafters reach halfway down the slope, under it by their depth.
    let deep = d * s.hypot(1.0);
    let run = (foot.dist(peak) - e.reach) / 2.0;
    let tie = top - s * run + deep;
    let at = |u: f64| top - s * u.abs();
    // Half the width between the rafters' undersides at a height.
    let clear = |z: f64| (top - deep - z) / s;
    if !(s > 0.1 && run > 2.0 * d && clear(tie) > half + 0.05) {
        return;
    }
    let v = Vec2::new;
    let rafter = |sign: f64| [v(0.0, top), v(sign * run, at(run)), v(sign * run, at(run) - deep), v(0.0, top - deep)];
    let post = [v(-half, tie), v(half, tie), v(half, at(half) - deep), v(0.0, top - deep), v(-half, at(half) - deep)];
    let bar = [v(-clear(tie - d), tie - d), v(clear(tie - d), tie - d), v(clear(tie), tie), v(-clear(tie), tie)];
    let side = inward.dot(frame.left()).signum();
    let (t0, t1) = (gable.front * side, (gable.front + trim.width) * side);
    let mut push = |ring: &[Vec2]| push_profile(mesh, ring, t0.min(t1), t0.max(t1), &frame);
    push(&rafter(-1.0));
    push(&rafter(1.0));
    push(&bar);
    push(&post);
}
