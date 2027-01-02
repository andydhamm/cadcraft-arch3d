//! The rafters of one slope: on their layout between the boards of its lines, with double ones and headers round what
//! stands in it, and lookouts over a gable wall that carry the fly rafter outside it.

use cadcraft_doc::arch::{LumberSize, LumberStandard};
use cadcraft_geom::Vec2;

use super::cut::{Run, runs};
use super::lines::Beam;
use super::slope::{Side, Slope, What, inner, wall_beside};
use super::{Ceiling, Lay, Rest};
use crate::boards::Patch;
use crate::frame::MOST;
use crate::frame::member::MemberRole;

/// The least part of a roof out past a wall that gets lookouts (m).
const LEAST_OVERHANG: f64 = 0.1;
/// Rafters nearer to one another than this to be nailed to both are one (m).
const SQUEEZED: f64 = 0.012;
/// How far the first rafter inside a gable moves to stand on the layout (m).
const NEARLY: f64 = 0.12;
/// How much further apart than asked for lookouts may stand (m).
const EVEN: f64 = 0.02;
/// The shortest rafter there is (m).
pub(super) const SHORTEST: f64 = 0.15;
/// Boards on each side of a hole, and in each header.
const DOUBLE: usize = 2;
/// The least length of a slanted edge of a hole with a board along it (m).
const LEAST_CORNER: f64 = 0.3;

/// What stands in a slope, along its rafters and left of the origin, and whether a header goes under and over it.
#[derive(Clone, Copy, Debug)]
struct Well {
    v: (f64, f64),
    u: (f64, f64),
    heads: [bool; 2],
}

/// A rafter that does not stand on the layout.
#[derive(Clone)]
struct Fixed {
    role: MemberRole,
    run: Run,
    v: (f64, f64),
    /// The stretch it is there for.
    keep: (f64, f64),
}

/// The edge a slope ends at beyond the wall under it, as the lookouts there see it.
struct Rake {
    /// From the inner face of the fly rafter to the face of the first one inside.
    v: (f64, f64),
    /// The stretch both of them run along.
    u: (f64, f64),
    /// Whether the roof is on the left of the edge.
    left: bool,
}

impl Rake {
    /// Whether the fly rafter outside and a rafter inside carry its lookouts.
    fn is_carried(&self, stand: &[Fixed]) -> bool {
        let beside = |f: &Fixed, v: f64| (f.v.0 - v).abs().min((f.v.1 - v).abs()) < 1e-6 && overlaps(f.run.along(), self.u);
        let (outside, inside) = if self.left { (self.v.0, self.v.1) } else { (self.v.1, self.v.0) };
        stand.iter().any(|f| f.role == MemberRole::FlyRafter && beside(f, outside)) && stand.iter().any(|f| beside(f, inside))
    }

    /// The place its lookouts take, along `d`.
    fn ring(&self, d: Vec2) -> Vec<Vec2> {
        let (n, (v, u)) = (d.perp(), (self.v, self.u));
        [(u.0, v.0), (u.1, v.0), (u.1, v.1), (u.0, v.1)].map(|(u, v)| d * u + n * v).to_vec()
    }
}

/// What is left of `run` at `v` beside the lookouts of `rakes`: these carry the roof there.
fn beside_rakes<'a>(run: &Run, v: (f64, f64), rakes: impl Iterator<Item = &'a Rake>) -> Vec<Run> {
    let mut parts = vec![run.clone()];
    for r in rakes.filter(|r| overlaps(r.v, v)) {
        let cut = |run: &Run| {
            let ends = [run.between((f64::NEG_INFINITY, r.u.0)), run.between((r.u.1, f64::INFINITY))];
            if overlaps(r.u, run.along()) { ends.into_iter().flatten().collect() } else { vec![run.clone()] }
        };
        parts = parts.iter().flat_map(cut).collect();
    }
    parts.retain(|r| r.along().1 - r.along().0 > SHORTEST);
    parts
}

fn overlaps(a: (f64, f64), b: (f64, f64)) -> bool {
    a.0 < b.1 - 1e-6 && a.1 > b.0 + 1e-6
}

/// The holes of `s` with those as one that would share a board.
fn wells(s: &Slope, holes: &[&[Vec2]], w: f64) -> Vec<Patch> {
    let (d, n) = (s.along, s.along.perp());
    let near = 2.0 * DOUBLE as f64 * w + 0.05;
    let mut out: Vec<Patch> = Vec::new();
    for hole in holes {
        let ((v0, v1), (u0, u1)) = (crate::panelling::extent(hole, n), crate::panelling::extent(hole, d));
        let mut well = Patch::new(v0, v1, u0, u1);
        loop {
            let with = out.iter().position(|o| o.u1 + near > well.u0 && o.u0 < well.u1 + near && o.z1 + near > well.z0 && o.z0 < well.z1 + near);
            let Some(o) = with.map(|k| out.remove(k)) else { break };
            well = Patch::new(well.u0.min(o.u0), well.u1.max(o.u1), well.z0.min(o.z0), well.z1.max(o.z1));
        }
        out.push(well);
    }
    out
}

/// Where the first of the rafters inside a gable wall stands, for the layout of the slopes beside it to start at.
pub(super) fn origin(s: &Slope, rests: &[Rest], (lookouts, ceilings, standard): (bool, &[Ceiling], LumberStandard)) -> Option<Vec2> {
    let rake = s.sides.iter().flatten().find(|side| side.what == What::Rake && wall_beside(s, side, rests).is_some())?;
    let (_, from, over) = inside_the_wall(s, rake, rests, (lookouts, ceilings, &super::lines::shallower(standard, &s.size)))?;
    let by = if over { from + s.size.width / 2.0 } else { from };
    Some(rake.a + rake.dir().perp() * by)
}

/// Whether there are lookouts, the ceilings under them, and the sizes one can have.
type Carried<'a> = (bool, &'a [Ceiling], &'a [LumberSize]);

/// How far in from the edge `side` the wall's studs begin, where the first rafter inside begins, and whether lookouts
/// carry the roof out there.
fn inside_the_wall(s: &Slope, side: &Side, rests: &[Rest], (lookouts, ceilings, sizes): Carried) -> Option<(f64, f64, bool)> {
    let (from, to) = wall_beside(s, side, rests)?;
    let w = s.size.width;
    let n = side.dir().perp();
    let wide = s.rings.first().map_or(0.0, |r| crate::panelling::extent(r, n).1 - side.a.dot(n));
    // As far behind the wall as they reach out past it, unless ceiling joists leave no room for the lowest of them.
    let low = if s.under(side.a) < s.under(side.b) { side.a } else { side.b };
    let lift = (s.size.depth - sizes.last().map_or(s.size.depth, |size| size.depth)) * s.grad.len().hypot(1.0);
    let line = low + n * (to + 0.1);
    let in_the_way = |(rings, top): &Ceiling| {
        // Where the ceiling begins on the way up from there.
        let cross = |(a, b): (Vec2, Vec2)| {
            let (p, q) = ((a - line).dot(n), (b - line).dot(n));
            ((p > 0.0) != (q > 0.0)).then(|| (a + (b - a) * (p / (p - q)) - line).dot(s.along))
        };
        let from = rings.iter().flat_map(|r| super::cut::sides(r)).filter_map(cross).filter(|u| *u > 0.0).fold(f64::INFINITY, f64::min);
        let foot = line + s.along * (from + s.spacing);
        from < side.len() && *top > s.under(foot) + lift && rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, foot))
    };
    let first = if ceilings.iter().any(in_the_way) { to } else { to.max((2.0 * from).min(to + s.spacing - w)) };
    let over = lookouts && from >= LEAST_OVERHANG && wide > first + 2.0 * w;
    Some((from, if over { first } else { from }, over))
}

/// The rafters of the slope `s`, with what goes round the `holes` in it. `start` is a point a rafter's middle is on.
pub(super) fn lay(lay: &mut Lay, s: &Slope, (holes, hips): (&[&[Vec2]], &[&Beam]), start: Vec2, lookouts: bool) {
    let edges = inner(&s.sides);
    let (d, n, w) = (s.along, s.along.perp(), s.size.width);
    let mut fixed: Vec<Fixed> = Vec::new();
    let mut rakes: Vec<Rake> = Vec::new();
    let strip = |v: f64| runs(&edges, d, (v, v + w));
    // A rafter along the edge over the upper end of a hip goes past that, which ends at its face.
    let past = inner(&s.past_the_hips(hips));
    let beside_a_hip = |run: &Run| {
        let ring = run.ring();
        hips.iter().any(|h| crate::poly::ring_area(&super::cut::common(&ring, &h.ring)) > 1e-5)
    };
    let slanted = holes;
    let holes = wells(s, holes, w);
    let mut around: Vec<Well> = Vec::new();
    for h in &holes {
        let (v, u) = ((h.u0, h.u1), (h.z0, h.z1));
        for k in 0..DOUBLE {
            for v in [v.0 - (k + 1) as f64 * w, v.1 + k as f64 * w] {
                let beside = strip(v).into_iter().filter(|r| overlaps(r.along(), u));
                fixed.extend(beside.map(|run| Fixed { role: MemberRole::Trimmer, run, v: (v, v + w), keep: u }));
            }
        }
        let mut heads = [false; 2];
        for (end, head) in heads.iter_mut().enumerate() {
            for k in 0..DOUBLE {
                let from = if end == 0 { u.0 - (k + 1) as f64 * w } else { u.1 + k as f64 * w };
                // Seen along the header its left is down the slope.
                let row = runs(&edges, n, (-from - w, -from)).into_iter().find(|r| r.along().0 < v.0 + 1e-6 && r.along().1 > v.1 - 1e-6);
                if let Some(run) = row.and_then(|r| r.between(v)) {
                    lay.piece(MemberRole::Header, s, &run);
                    *head = true;
                }
            }
        }
        around.push(Well { v, u, heads });
    }
    // Where there is no room for a header over it, up to the board the slope ends at.
    let top = |h: &Well| {
        let at = |v: f64| strip(v).into_iter().find(|r| overlaps(r.along(), (h.u.1 - w, h.u.1))).map_or(h.u.1, |r| r.along().1);
        if h.heads[1] { h.u.1 } else { [h.v.0, (h.v.0 + h.v.1 - w) / 2.0, h.v.1 - w].map(at).into_iter().fold(f64::INFINITY, f64::min) }
    };
    let corners: Vec<Corner> = around.iter().flat_map(|h| h.corners(s, slanted, top(h))).collect();
    for c in &corners {
        // Its top goes with theirs, and it is as deep as its size on its own, gentler slope.
        let deep = s.size.depth * s.grad.dot(c.along).hypot(1.0);
        let foot = [s.grad.x, s.grad.y, s.z0 + s.deep() - deep];
        lay.board(MemberRole::Valley, (c.board.clone(), c.along), (foot, deep), &s.size);
    }
    for side in s.sides.iter().flatten() {
        let along = side.dir().cross(d).abs() < super::slope::SAME_WAY;
        if !(along && matches!(side.what, What::Rake | What::Wall(_))) {
            continue;
        }
        let left = side.dir().perp().dot(n) > 0.0;
        // An edge the last digits of its corners turn a little: the board lies inside all of it.
        let (p, q) = (side.a.dot(n), side.b.dot(n));
        let at = if left { p.max(q) + 1e-6 } else { p.min(q) - 1e-6 };
        let place = |by: f64| if left { (at + by, at + by + w) } else { (at - by - w, at - by) };
        let u = {
            let (a, b) = (side.a.dot(d), side.b.dot(d));
            (a.min(b), a.max(b))
        };
        let here = |by: f64| {
            let v = place(by);
            let whole = runs(&past, d, (v.0, v.0 + w)).into_iter().filter(|run| !beside_a_hip(run));
            let all = strip(v.0).into_iter().chain(whole).filter(|r| overlaps(r.along(), u));
            all.max_by(|a, b| (a.along().1 - a.along().0).total_cmp(&(b.along().1 - b.along().0)))
        };
        let wall = if side.what == What::Rake {
            inside_the_wall(s, side, &lay.rests, (lookouts, lay.ceilings, &super::lines::shallower(lay.timber.standard, &s.size)))
        } else {
            None
        };
        let by = wall.map_or(0.0, |(_, by, _)| by);
        // One of the layout that stands nearly there takes its place.
        let snapped = |by: f64| {
            let v = place(by);
            let (mid, step) = ((v.0 + v.1) / 2.0 - start.dot(n), s.spacing.max(2.0 * w));
            let moved = by + ((mid / step).round() * step - mid) * if left { 1.0 } else { -1.0 };
            let clear = wall_beside(s, side, &lay.rests).is_some_and(|(_, to)| moved >= to);
            if (moved - by).abs() < NEARLY && clear { moved } else { by }
        };
        let by = if matches!(wall, Some((.., true))) { snapped(by) } else { by };
        let first = here(by);
        if let (Some((.., true)), Some(first)) = (wall, &first)
            && let Some(fly) = here(0.0).and_then(|fly| fly.between(u))
        {
            let (a, b) = (fly.along(), first.along());
            let (lo, hi) = (place(0.0), place(by));
            let v = if left { (lo.1, hi.0) } else { (hi.1, lo.0) };
            rakes.push(Rake { v, u: (a.0.max(b.0), a.1.min(b.1)), left });
            fixed.push(Fixed { role: MemberRole::FlyRafter, run: fly, v: lo, keep: u });
        }
        fixed.extend(first.map(|run| Fixed { role: MemberRole::Rafter, run, v: place(by), keep: u }));
    }
    // Lookouts that nothing carries at one side are none: rafters go on there.
    let stand = loop {
        let stand = standing(&fixed, &rakes, &around);
        match rakes.iter().position(|r| !r.is_carried(&stand)) {
            Some(k) => drop(rakes.remove(k)),
            None => break stand,
        }
    };
    for r in &rakes {
        rake(lay, s, r, (&edges, &around, &stand));
    }
    lay.rakes.extend(rakes.iter().map(|r| r.ring(d)));
    let (lo, hi) = edges.iter().map(|e| e.0.dot(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let step = s.spacing.max(2.0 * w);
    if lo.is_finite() && hi.is_finite() {
        let first = ((lo - start.dot(n)) / step).floor().max(-1e6);
        let count = ((hi - lo) / step).ceil().min(MOST as f64) as usize + 2;
        for k in 0..count {
            let mid = start.dot(n) + step * (first + k as f64);
            let v = (mid - w / 2.0, mid + w / 2.0);
            for run in corners.iter().flat_map(|c| runs(&c.free, d, v)) {
                lay.piece(MemberRole::Rafter, s, &run);
            }
            // Out past a gable wall only the lookouts are.
            for run in strip(v.0).iter().flat_map(|run| beside_rakes(run, v, rakes.iter())) {
                let close = |f: &Fixed| v.0 < f.v.1 + SQUEEZED && v.1 > f.v.0 - SQUEEZED && overlaps(f.run.along(), run.along());
                if stand.iter().any(close) {
                    continue;
                }
                for part in beside_wells(&run, v, w, &around) {
                    lay.piece(MemberRole::Rafter, s, &part);
                }
            }
        }
    }
    for f in &stand {
        lay.piece(f.role, s, &f.run);
    }
}

/// Those of `fixed` that stand: one beside another keeps clear of it, and what goes round a hole comes first.
fn standing(fixed: &[Fixed], rakes: &[Rake], around: &[Well]) -> Vec<Fixed> {
    let mut stand: Vec<Fixed> = Vec::new();
    for f in fixed {
        let others = rakes.iter().filter(|r| f.role == MemberRole::Rafter && !overlaps(r.u, f.keep));
        for run in beside_rakes(&f.run, f.v, others) {
            let taken = |o: &Fixed| overlaps(o.v, f.v) && overlaps(o.run.along(), run.along());
            let through = f.role != MemberRole::Trimmer && around.iter().any(|h| overlaps(h.v, f.v) && overlaps(h.u, run.along()));
            if !stand.iter().any(taken) && !through {
                stand.push(Fixed { run, ..f.clone() });
            }
        }
    }
    stand
}

/// The part of a well beside a slanted edge of its hole: the board along that edge, and what is left up to the header.
struct Corner {
    board: Vec<Vec2>,
    along: Vec2,
    free: Vec<(Vec2, Vec2)>,
}

impl Well {
    /// The corners over the roof of a dormer, whose hole in the slope `s` narrows as it goes up, as far as `top`.
    fn corners(&self, s: &Slope, holes: &[&[Vec2]], top: f64) -> Vec<Corner> {
        let (d, n, w) = (s.along, s.along.perp(), s.size.width);
        let at = |u: f64, v: f64| d * u + n * v;
        let whole = crate::poly::ensure_ccw(&[at(self.u.0, self.v.0), at(top, self.v.0), at(top, self.v.1), at(self.u.0, self.v.1)]);
        let inside = |hole: &&&[Vec2]| overlaps(crate::panelling::extent(hole, n), self.v) && overlaps(crate::panelling::extent(hole, d), self.u);
        let mut out = Vec::new();
        for hole in holes.iter().filter(inside) {
            let ring = crate::poly::ensure_ccw(hole);
            for (a, b) in super::cut::sides(&ring) {
                let dir = (b - a).normalized();
                let outward = -dir.perp();
                let slanted = dir.cross(d).abs() > super::slope::SAME_WAY
                    && outward.dot(d) > super::slope::SAME_WAY
                    && dir.dot(d).abs() > super::slope::SAME_WAY;
                if !slanted || a.dist(b) < LEAST_CORNER {
                    continue;
                }
                let (low, high) = if a.dot(d) < b.dot(d) { (a, b) } else { (b, a) };
                // Up to the line up the slope through the upper end of the edge.
                let past = if low.dot(n) < high.dot(n) { -d } else { d };
                let there = super::cut::left_of(&super::cut::left_of(&whole, a, -dir), high, past);
                let board = super::cut::left_of(&there, a + outward * w, dir);
                let free = super::cut::left_of(&there, a + outward * w, -dir);
                if board.len() >= 3 {
                    out.push(Corner { board, along: (high - low).normalized(), free: super::cut::sides(&free).collect() });
                }
            }
        }
        out
    }
}

/// What is left of the rafter `run` at `v` beside the wells: it ends at their headers.
fn beside_wells(run: &Run, v: (f64, f64), w: f64, wells: &[Well]) -> Vec<Run> {
    let deep = DOUBLE as f64 * w;
    let mut parts = vec![run.clone()];
    for h in wells.iter().filter(|h| overlaps(h.v, v) && overlaps(h.u, run.along())) {
        let cut = |r: &Run| {
            let low = r.between((f64::NEG_INFINITY, h.u.0 - deep)).filter(|_| h.heads[0]);
            let high = r.between((h.u.1 + deep, f64::INFINITY)).filter(|_| h.heads[1]);
            // One that lies past the hole altogether stays.
            if overlaps(r.along(), (h.u.0 - deep, h.u.1 + deep)) { low.into_iter().chain(high).collect() } else { vec![r.clone()] }
        };
        parts = parts.iter().flat_map(cut).collect();
    }
    parts.retain(|r| r.along().1 - r.along().0 > SHORTEST);
    parts
}

/// The lookouts of a rake: level pieces from the first rafter inside to the fly rafter.
fn rake(lay: &mut Lay, s: &Slope, r: &Rake, (edges, wells, stand): (&[(Vec2, Vec2)], &[Well], &[Fixed])) {
    let (n, w) = (s.along.perp(), s.size.width);
    let step = s.spacing.max(2.0 * w);
    let count = ((r.u.1 - r.u.0) / step).ceil().min(MOST as f64) as usize;
    let row_at = |u: f64| {
        if wells.iter().any(|h| overlaps(h.v, r.v) && overlaps((h.u.0 - 3.0 * w, h.u.1 + 3.0 * w), (u, u + w))) {
            return None;
        }
        // As far as the first rafter there is on the way.
        let there = stand.iter().filter(|f| f.role != MemberRole::FlyRafter && overlaps(f.v, r.v) && overlaps(f.run.along(), (u, u + w)));
        let v = there.fold(r.v, |v, f| if r.left { (v.0, v.1.min(f.v.0)) } else { (v.0.max(f.v.1), v.1) });
        let row = runs(edges, n, (-u - w, -u)).into_iter().find(|run| run.along().0 < v.0 + 1e-4 && run.along().1 > v.1 - 1e-4);
        row.and_then(|run| run.between(v))
    };
    // Flush with the tops of the rafters, and no deeper than there is room for over the plates.
    let sizes = super::lines::shallower(lay.timber.standard, &s.size);
    let clear = |u: f64| {
        let run = row_at(u)?;
        let size = sizes.iter().find(|size| lay.is_clear(s, &run, s.size.depth - size.depth))?;
        Some((run, size.clone()))
    };
    // From the ridge down.
    let mut rows: Vec<(f64, (Run, LumberSize))> =
        (1..=count).map(|k| r.u.1 - step * k as f64).filter(|u| *u > r.u.0 + w).filter_map(|u| Some((u, clear(u)?))).collect();
    // At a jog, where the roof goes on, one at the end holds the rafters that stop there.
    let goes_on = |u: f64| s.holds(s.along * u + n * ((r.v.0 + r.v.1) / 2.0));
    // And at the peak, where trusses have no ridge that carries the roof out there.
    for (u, on) in [(r.u.0, goes_on(r.u.0 - 0.05)), (r.u.1 - w, lay.peaks || goes_on(r.u.1 + 0.05))] {
        if on && let Some(row) = clear(u) {
            rows.retain(|o| (o.0 - u).abs() > w);
            rows.push((u, row));
        }
    }
    // Where the plates or the ceiling are in the way of one, the nearest place that is free.
    for _ in 0..3 {
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The board across the ends of the rafters is one too.
        let at: Vec<f64> = [r.u.0 - w].into_iter().chain(rows.iter().map(|r| r.0)).chain([r.u.1]).collect();
        for gap in at.windows(2).filter(|g| g[1] - g[0] > step + EVEN) {
            let mid = (gap[0] + gap[1]) / 2.0;
            let places = (0..60).flat_map(|k| [mid + 0.02 * f64::from(k), mid - 0.02 * f64::from(k)]);
            let found = places.filter(|u| *u > gap[0] + 2.0 * w && *u < gap[1] - 2.0 * w).find_map(|u| Some((u, clear(u)?)));
            rows.extend(found);
        }
    }
    rows.iter().for_each(|(_, (run, size))| lay.flush(MemberRole::Lookout, s, run, size));
}
