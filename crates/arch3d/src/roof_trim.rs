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
    if trim.gutters {
        push_gutters(&mut gutters, &eaves, roof.id);
    }
    for e in &eaves {
        if trim.tails > 0.0 {
            push_tails(&mut tails, e, trim);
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

/// The gutter's cross-section of `e`, relative to its inner face and its bottom, and that bottom
/// (m): seen from the roof's edge outwards, the outer side leans. The same profile on every eave
/// of one gutter, so a run can turn a corner on the mitre of the next.
fn gutter_geometry(e: &Eave<'_>) -> Option<(Vec<[f64; 2]>, f64)> {
    let (w, h, t) = GUTTER;
    let slope = eave_slope(e);
    let out = -e.face;
    let thick = (e.plane.thickness - COVER).max(e.plane.thickness / 2.0);
    let under = underside_z_of(e.plane, e.a).unwrap_or(e.plane.eave_z);
    let top = (under + thick * slope.hypot(1.0) - slope.max(0.0) * (out + LIP) - DROP).max(under);
    let ring = [(0.0, top), (0.0, top - h), (w * 0.7, top - h), (w, top), (w - t, top), (w * 0.7 - t, top - h + t), (t, top - h + t), (t, top)];
    let bottom = top - h;
    Some((ring.iter().map(|&(x, z)| [x, z - bottom]).collect(), bottom))
}

/// An open channel along one eave, against its board and right under the end of the covering,
/// with square ends: what a run that meets nothing, and what a chain that will not sweep, gets.
fn push_gutter(mesh: &mut Mesh, e: &Eave<'_>) {
    let Some((profile, bottom)) = gutter_geometry(e) else { return };
    let out = -e.face;
    let ring: Vec<Vec2> = profile.iter().map(|&[x, z]| Vec2::new(x + out, z + bottom)).collect();
    if let Some(frame) = Frame::new(e.a, -e.up, 0.0) {
        let len = (e.b - e.a).dot(frame.left());
        push_profile(mesh, &ring, len.min(0.0), len.max(0.0), &frame);
    }
}

/// The crossing of the line through `p` along `d` and the line through `q` along `e`;
/// `None` when they run parallel.
fn intersect(p: Vec2, d: Vec2, q: Vec2, e: Vec2) -> Option<Vec2> {
    let den = d.cross(e);
    if !den.is_finite() || den.abs() < 1e-12 {
        return None;
    }
    Some(p + d * ((q - p).cross(e) / den))
}

/// Whether `e` and `f` meet at a corner their gutters can join on: a shared end of the roof's
/// edge, and gutters that stand at the same height. Two eaves of different heights, or of
/// different pitches (their gutters hang at different heights), do not join: both ends stay closed.
fn joins(e: &Eave<'_>, f: &Eave<'_>) -> bool {
    let (Some((_, eb)), Some((_, fb))) = (gutter_geometry(e), gutter_geometry(f)) else { return false };
    (eb - fb).abs() <= 1e-6 && [e.a, e.b].iter().any(|p| [f.a, f.b].iter().any(|q| p.near(*q, 1e-6)))
}

/// The gutters of all `eaves`, one run per eave that meets nothing, and one mitred sweep for a
/// chain of eaves that meet at corners. A corner that will not mitre breaks the chain there
/// only: the runs on either side keep their other mitres, and the run that cannot be mitred
/// goes back to square ends.
fn push_gutters(mesh: &mut Mesh, eaves: &[Eave<'_>], object: cadcraft_doc::ArchId) {
    let mut used = vec![false; eaves.len()];
    for start in 0..eaves.len() {
        if used[start] {
            continue;
        }
        // Grow the chain forward from `start`, then backward from it, over eaves that join the
        // last one added; each step is (index, direction) with direction +1 for a -> b.
        let mut chain: Vec<(usize, i32)> = vec![(start, 1)];
        used[start] = true;
        let mut closed = false;
        loop {
            let Some(&(last, dir)) = chain.last() else { break };
            let end = if dir > 0 { eaves[last].b } else { eaves[last].a };
            let Some(next) =
                (0..eaves.len()).find(|&i| !used[i] && joins(&eaves[last], &eaves[i]) && (eaves[i].a.near(end, 1e-6) || eaves[i].b.near(end, 1e-6)))
            else {
                break;
            };
            used[next] = true;
            chain.push((next, if eaves[next].a.near(end, 1e-6) { 1 } else { -1 }));
        }
        loop {
            let (first, dir) = chain[0];
            let begin = if dir > 0 { eaves[first].a } else { eaves[first].b };
            let Some(prev) = (0..eaves.len())
                .find(|&i| !used[i] && joins(&eaves[first], &eaves[i]) && (eaves[i].a.near(begin, 1e-6) || eaves[i].b.near(begin, 1e-6)))
            else {
                break;
            };
            used[prev] = true;
            chain.insert(0, (prev, if eaves[prev].a.near(begin, 1e-6) { -1 } else { 1 }));
        }
        // A chain whose last end runs back into its first start is a closed loop of eaves.
        let first_start = if chain[0].1 > 0 { eaves[chain[0].0].a } else { eaves[chain[0].0].b };
        let last_end = match chain.last() {
            Some(&(i, dir)) => {
                if dir > 0 {
                    eaves[i].b
                } else {
                    eaves[i].a
                }
            }
            None => first_start,
        };
        closed = chain.len() >= 3 && last_end.near(first_start, 1e-6);
        push_chain(mesh, &eaves, chain, closed, object);
    }
}

/// The ends of `step`, in the direction the chain travels it.
fn step_ends(eaves: &[Eave<'_>], step: (usize, i32)) -> (Vec2, Vec2, Vec2) {
    let (from, to) = if step.1 > 0 { (eaves[step.0].a, eaves[step.0].b) } else { (eaves[step.0].b, eaves[step.0].a) };
    (from, to, if step.1 > 0 { eaves[step.0].along } else { -eaves[step.0].along })
}

fn inner_of(e: &Eave<'_>, p: Vec2) -> Vec2 {
    p + e.up * e.face
}

/// The sweep path of `chain`, following the gutter's inner face, `face` inside the roof's
/// edge (the board over the eave), not the edge itself: a vertex between two runs is where
/// their inner lines cross, so the mitre is cut on the inner lines and the outer corner
/// lands on the outer lines. A closed chain has one vertex per run.
fn chain_path(eaves: &[Eave<'_>], chain: &[(usize, i32)], closed: bool) -> (Vec<Vec2>, Vec<f64>) {
    let mut path: Vec<Vec2> = Vec::with_capacity(chain.len() + 1);
    let mut zs: Vec<f64> = Vec::with_capacity(chain.len() + 1);
    for (k, &step) in chain.iter().enumerate() {
        let (from, to, _) = step_ends(eaves, step);
        let bottom = gutter_geometry(&eaves[step.0]).map_or(eaves[step.0].plane.eave_z, |(_, bottom)| bottom);
        if k == 0 {
            path.push(inner_of(&eaves[step.0], from));
            zs.push(bottom);
        } else {
            let prev = chain[k - 1];
            let (_, prev_to, prev_dir) = step_ends(eaves, prev);
            let (_, _, dir) = step_ends(eaves, step);
            path.push(
                intersect(inner_of(&eaves[prev.0], prev_to), prev_dir, inner_of(&eaves[step.0], from), dir)
                    .unwrap_or_else(|| inner_of(&eaves[step.0], from)),
            );
            zs.push(bottom);
        }
        if k + 1 == chain.len() {
            path.push(inner_of(&eaves[step.0], to));
            zs.push(bottom);
        }
    }
    if closed {
        path.pop();
        zs.pop();
        // The first vertex is where the last run's inner line crosses the first's,
        // like every other vertex of the loop.
        if let (Some(&last), Some(&first)) = (chain.last(), chain.first()) {
            let (_, last_to, last_dir) = step_ends(eaves, last);
            let (first_from, _, first_dir) = step_ends(eaves, first);
            if let Some(v) = intersect(inner_of(&eaves[last.0], last_to), last_dir, inner_of(&eaves[first.0], first_from), first_dir) {
                path[0] = v;
            }
        }
    }
    (path, zs)
}

/// Whether the corner between `prev` and `curr` cannot be mitred: their inner lines do not
/// cross ahead of both runs, or the turn is too sharp for the sweep's mitre. A corner that
/// fails here is the only one a chain is broken at for that reason.
fn joint_bad(eaves: &[Eave<'_>], prev: (usize, i32), curr: (usize, i32)) -> bool {
    let (prev_from, prev_to, prev_dir) = step_ends(eaves, prev);
    let (curr_from, curr_to, curr_dir) = step_ends(eaves, curr);
    let Some(v) = intersect(inner_of(&eaves[prev.0], prev_to), prev_dir, inner_of(&eaves[curr.0], curr_from), curr_dir) else {
        return true;
    };
    if (v - inner_of(&eaves[prev.0], prev_from)).dot(prev_dir) <= 1e-9 || (inner_of(&eaves[curr.0], curr_to) - v).dot(curr_dir) <= 1e-9 {
        return true;
    }
    let left = |d: Vec2| Vec2::new(-d.y, d.x);
    let sum = left(prev_dir) + left(curr_dir);
    let len = sum.len();
    if !len.is_finite() || len <= 1e-12 {
        return true;
    }
    (sum / len).dot(left(prev_dir)).abs() < 0.05
}

/// The first joint of `chain` that cannot be mitred, as the index of the run before it
/// (`chain[j]` meets `chain[j + 1]`, wrapping for a closed chain); `None` when every joint
/// can be. When a sweep still fails with every joint sound, the run whose path goes
/// backwards gives the joint to break instead.
fn first_bad_joint(eaves: &[Eave<'_>], chain: &[(usize, i32)], closed: bool) -> Option<usize> {
    let joints = if closed { chain.len() } else { chain.len().saturating_sub(1) };
    for j in 0..joints {
        if joint_bad(eaves, chain[j], chain[(j + 1) % chain.len()]) {
            return Some(j);
        }
    }
    let (path, _) = chain_path(eaves, chain, closed);
    for (k, &step) in chain.iter().enumerate() {
        let (from, _, dir) = step_ends(eaves, step);
        let (entry, exit) = if closed { (path[k], path[(k + 1) % path.len()]) } else { (path[k], path[k + 1]) };
        if (exit - inner_of(&eaves[step.0], from)).dot(dir) - (entry - inner_of(&eaves[step.0], from)).dot(dir) <= 1e-9 {
            // Break at this run's exit joint, or at its entry joint when it is the last run.
            return Some(if closed || k + 1 < chain.len() { k } else { k - 1 });
        }
    }
    // A run whose inner line advances can still fold: the mitres at its ends reach past
    // each other along the run when the run is shorter than the two mitre extents of the
    // gutter's outer edge. The outer edge, not the inner line, is what folds, so check it
    // too, at the profile's greatest width out from the path.
    for (k, &step) in chain.iter().enumerate() {
        let (_, _, dir) = step_ends(eaves, step);
        let entry = path[k];
        let exit = path[(k + 1) % path.len()];
        let width = gutter_geometry(&eaves[step.0]).map_or(0.12, |(profile, _)| profile.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max));
        let frame = |prev: (usize, i32), curr: (usize, i32)| {
            let (_, _, d_prev) = step_ends(eaves, prev);
            let (_, _, d_curr) = step_ends(eaves, curr);
            mitre_frame(d_prev, d_curr)
        };
        let entry_frame = if closed {
            frame(chain[(k + chain.len() - 1) % chain.len()], step)
        } else if k == 0 {
            Some((Vec2::new(-dir.y, dir.x), 1.0))
        } else {
            frame(chain[k - 1], step)
        };
        let exit_frame = if closed {
            frame(step, chain[(k + 1) % chain.len()])
        } else if k + 1 == chain.len() {
            Some((Vec2::new(-dir.y, dir.x), 1.0))
        } else {
            frame(step, chain[k + 1])
        };
        if entry_frame.is_none() {
            return Some(if closed || k > 0 { (k + chain.len() - 1) % chain.len() } else { k });
        }
        if exit_frame.is_none() {
            return Some(if closed || k + 1 < chain.len() { k } else { k - 1 });
        }
        let (m_entry, s_entry) = entry_frame.unwrap();
        let (m_exit, s_exit) = exit_frame.unwrap();
        // The sweep puts the profile's x to the right of travel, so its outer edge sits
        // at -width along each mitre direction.
        let outer = |v: Vec2, (m, s): (Vec2, f64)| v - m * (width * s);
        if (outer(exit, (m_exit, s_exit)) - outer(entry, (m_entry, s_entry))).dot(dir) <= 1e-9 {
            // Break at this run's entry joint, or at its exit joint when it is the first run.
            return Some(if closed || k > 0 { (k + chain.len() - 1) % chain.len() } else { k });
        }
    }
    None
}

/// The mitre direction and scale of the sweep at a joint between two directions, or `None`
/// when the turn is too sharp to mitre.
fn mitre_frame(d_in: Vec2, d_out: Vec2) -> Option<(Vec2, f64)> {
    let left = |d: Vec2| Vec2::new(-d.y, d.x);
    let sum = left(d_in) + left(d_out);
    let len = sum.len();
    if !len.is_finite() || len <= 1e-12 {
        return None;
    }
    let m = sum / len;
    let dot = m.dot(left(d_in));
    if dot.abs() < 0.05 {
        return None;
    }
    Some((m, 1.0 / dot))
}

/// One mitred sweep for `chain`, or, when one corner will not sweep, the chain broken at
/// that corner only: the two sides are swept as their own chains, so every other corner
/// keeps its mitre. A single run is a square-ended run.
fn push_chain(mesh: &mut Mesh, eaves: &[Eave<'_>], chain: Vec<(usize, i32)>, closed: bool, object: cadcraft_doc::ArchId) {
    if chain.len() == 1 {
        push_gutter(mesh, &eaves[chain[0].0]);
        return;
    }
    let (path, zs) = chain_path(eaves, &chain, closed);
    let swept = gutter_geometry(&eaves[chain[0].0]).and_then(|(p, _)| crate::sweep::sweep(&p, &path, &zs, closed, -1.0, "fascia-gutter", object));
    if let Some(swept) = swept.filter(|m| !m.indices.is_empty() && m.positions.iter().flatten().all(|v| v.is_finite()) && m.is_manifold()) {
        crate::boards::append(mesh, swept);
        return;
    }
    // Break at the first corner that cannot be mitred; if none is named, at a middle
    // corner that splits the chain in two, so the chain still makes progress towards
    // square-ended runs.
    let joint = first_bad_joint(eaves, &chain, closed).unwrap_or_else(|| chain.len().saturating_sub(1) / 2);
    if closed {
        // The loop opened at this joint is one chain, in the order it was travelled.
        let mut open: Vec<(usize, i32)> = chain[joint + 1..].to_vec();
        open.extend_from_slice(&chain[..=joint]);
        push_chain(mesh, eaves, open, false, object);
    } else {
        let (left, right) = chain.split_at(joint + 1);
        push_chain(mesh, eaves, left.to_vec(), false, object);
        push_chain(mesh, eaves, right.to_vec(), false, object);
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
