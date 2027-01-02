//! The frame of a roof: rafters between the boards in its ridges, hips and valleys, double ones and headers round what
//! stands in a slope, and lookouts over the gable walls.
//!
//! `slope` finds what is along every side of a slope, `lines` lays the boards where slopes meet and `rafters` those of
//! one slope. The underside of a rafter is that of the drawn roof: no piece is outside its thickness.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, LumberSize, LumberStandard, PlanePart, Roof, RoofFraming, RoofPlane, Wall};
use cadcraft_geom::Vec2;

use super::held;
use super::member::{Framed, Host, Laid, Member, MemberKey, MemberRole, Place, RoofNote};
use super::truss_plan::TrussPlan;
use super::{Timber, Truss};
use crate::boards::{Board, Seat};
use lines::Beam;
use slope::{Fold, Meeting, Side, Slope, What};

pub(super) mod cut;
pub(super) mod dormer;
pub(super) mod ends;
mod lines;
mod rafters;
pub(super) mod seat;
pub(super) mod slope;
mod ties;
mod trusses;

/// What is left over the rafters in the thickness of a roof for the boards on them (m).
const SHEATHING: f64 = 0.011;
/// A ridge that hangs less than this under the rafters, or goes out less past a wall, stays whole there (m).
const CLEAR_TAIL: f64 = 0.005;
/// The deepest notch over a plate, by the depth of the rafter.
const DEEPEST_NOTCH: f64 = 0.7;
/// Heights this near are one (m).
const LEVEL: f64 = 1e-4;
/// Rafters that go on past the wall by this much get a board across their ends (m).
const OVERHANG: f64 = 0.12;

/// How far apart the studs under the board round a flat roof stand, and the least height of one (m).
const POSTS: f64 = 0.4064;
const LEAST_POST: f64 = 0.02;
/// A small gable narrower than this between two hips gets no board at its foot (m).
const LEAST_GABLE: f64 = 0.3;
/// A roof over the top of a wall is narrower than this (m).
const NARROW: f64 = 0.45;
/// How much further from the ends of two walls the corner they make is than half their thickness.
const SQUARE_CORNER: f64 = 1.5;
/// A rafter that ends this near to the edge of another roof ends at it (m).
const AT_THE_EDGE: f64 = 0.1;
/// How far a hip hangs under a slope without a word about it (m).
const HANGS: f64 = 6e-3;
/// The deepest of these studs (m).
const DEEPEST_POST: f64 = 0.14;

/// Something a roof can rest on, or that stands in its way: seen from above, with its foot and the plane its top lies in,
/// z = a x + b y + c.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Rest {
    pub ring: Vec<Vec2>,
    pub plane: [f64; 3],
    pub foot: f64,
}

impl Rest {
    pub(super) fn new(ring: Vec<Vec2>, plane: [f64; 3], foot: f64) -> Rest {
        Rest { ring, plane, foot }
    }

    pub(super) fn top(&self, p: Vec2) -> f64 {
        self.plane[0] * p.x + self.plane[1] * p.y + self.plane[2]
    }

    pub(super) fn is_level(&self) -> bool {
        self.plane[0].abs() + self.plane[1].abs() < 1e-9
    }
}

/// The outlines of some ceiling joists and the height of their tops.
type Ceiling = (Vec<Vec<Vec2>>, f64);

/// The upright face of a wall and the heights it goes over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Stop {
    pub a: Vec2,
    pub b: Vec2,
    pub z: (f64, f64),
}

impl Stop {
    pub(super) fn new(a: Vec2, b: Vec2, z: (f64, f64)) -> Stop {
        Stop { a, b, z }
    }
}

/// Everything the frame of one roof is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RoofIn {
    pub roof: Roof,
    /// What the dormers and skylights cut out of it, each with the plane it is in.
    pub holes: Vec<(usize, Vec<Vec2>)>,
    pub rests: Vec<Rest>,
    pub stops: Vec<Stop>,
    /// The other roofs of its level that go on from it: hand-drawn slopes are each a roof.
    pub beside: Vec<Roof>,
    /// The roofs it ends on where it runs into them.
    pub under: Vec<Roof>,
    /// The rooms under it whose ceiling is its underside.
    pub vaults: Vec<Vec<Vec2>>,
    /// Whether a dormer with walls of its own stands in it.
    pub dormers: bool,
    /// Its upright ends.
    pub ends: Vec<ends::End>,
    /// The outlines of the ceiling joists under it and the height of their tops.
    pub ceilings: Vec<Ceiling>,
    /// The roofs of other levels that lie over its upright ends.
    pub over: Vec<Roof>,
    /// Why it gets no frame, if it gets none.
    pub bare: Option<&'static str>,
    /// What its trusses are laid out from, when it has some.
    pub truss: Option<TrussPlan>,
    /// Why it keeps its rafters though trusses were asked for.
    pub keeps: Option<String>,
}

impl RoofIn {
    /// Takes in the boards of the floors beside it as far as they reach into it.
    pub(super) fn floors<'a>(&mut self, boards: impl Iterator<Item = &'a Member>) {
        let rings: Vec<&Vec<Vec2>> = self.roof.planes.iter().filter(|p| is_framed(p)).map(|p| &p.ring).collect();
        let heights = self.roof.planes.iter().flat_map(|p| p.ring.iter().filter_map(|q| crate::ceiling::underside_z_of(p, *q)));
        let low = heights.fold(f64::INFINITY, f64::min);
        for b in boards.map(|m| &m.board).filter(|b| b.z.1 > low && b.tilt.is_none() && b.ring.len() == 4) {
            let into = |r: &&Vec<Vec2>| boxes_meet(r, &b.ring) && crate::poly::ring_area(&cut::common(r, &b.ring)) > 1e-4;
            if rings.iter().any(into) {
                self.rests.push(Rest::new(b.ring.clone(), [0.0, 0.0, b.z.1], b.z.0));
            }
        }
    }
}

/// The most work the roofs of a house may make: for each the slopes it is laid out with, squared. A house with three roofs of
/// twelve slopes each makes some four thousand.
const MOST_WORK: usize = 1_000_000;

/// Marks those of `roofs` that would take longer than a house may, and lets go of what lies beside them.
pub(super) fn not_too_many<'a>(roofs: impl Iterator<Item = &'a mut RoofIn>) {
    let of = |r: &Roof| -> usize {
        let strips = |p: &RoofPlane| p.profile.as_ref().filter(|q| !q.smooth).map_or(1, |q| q.points.len().max(2) - 1);
        r.planes.iter().filter(|p| is_framed(p)).map(strips).sum()
    };
    let mut left = MOST_WORK;
    for i in roofs {
        let slopes = i.beside.iter().chain(&i.under).chain(&i.over).map(of).fold(of(&i.roof), usize::saturating_add);
        match left.checked_sub(slopes.saturating_mul(slopes)) {
            Some(rest) => left = rest,
            None => *i = RoofIn { roof: i.roof.clone(), bare: Some("too many slopes lie beside each other there"), ..Default::default() },
        }
    }
}

/// The frame of one roof.
#[derive(Clone, Debug, Default)]
pub(super) struct RoofMade {
    pub members: Vec<Member>,
    /// Beside each member the planes it is in or along.
    pub planes: Vec<Vec<usize>>,
    pub notes: Vec<RoofNote>,
    pub trusses: Vec<Truss>,
}

/// Whether `p` is a slope one frames.
pub(super) fn is_framed(p: &RoofPlane) -> bool {
    !matches!(p.part, PlanePart::Parapet | PlanePart::Cap) && p.ring.len() >= 3
}

/// Whether `roof` only covers the tops of `walls`: every slope of it is narrow and lies over one.
pub(super) fn is_a_cover(roof: &Roof, walls: &[Wall]) -> bool {
    let over_a_wall = |p: &Vec2| {
        let on = |w: &Wall| !w.divider && !w.is_curved() && crate::poly::point_segment_dist(*p, w.start, w.end) < w.thickness / 2.0 * SQUARE_CORNER;
        walls.iter().any(on)
    };
    let narrow = |p: &RoofPlane| {
        let [x0, y0, x1, y1] = p.base_edge;
        let d = (Vec2::new(x1, y1) - Vec2::new(x0, y0)).normalized();
        let wide = |d: Vec2| crate::panelling::extent(&p.ring, d);
        [d, d.perp()].into_iter().map(wide).any(|(lo, hi)| hi - lo < NARROW)
    };
    let mut slopes = roof.planes.iter().filter(|p| is_framed(p)).peekable();
    slopes.peek().is_some() && slopes.all(|p| narrow(p) && p.ring.iter().chain([&crate::poly::centre(&p.ring)]).all(over_a_wall))
}

/// Whether `p` is bent and not broken: nothing straight fits in it.
fn is_curved(p: &RoofPlane) -> bool {
    p.profile.as_ref().is_some_and(|q| q.smooth)
}

/// What the rafters of the plane `k` of `roof` are to be: their size, and the distance between their centres.
pub(super) fn asked(roof: &Roof, k: usize, timber: &Timber) -> (LumberSize, f64) {
    let own: Option<&RoofFraming> = roof.framing.as_deref().filter(|f| f.check().is_ok());
    let ring = roof.planes.get(k).map_or(&[][..], |p| p.ring.as_slice());
    let plane = own.and_then(|f| f.planes.iter().rev().find(|p| cadcraft_geom::point_in_polygon(ring, p.at)));
    let size = plane.and_then(|p| p.rafter.as_ref()).or(own.and_then(|f| f.rafter.as_ref())).unwrap_or(&timber.layout.rafter);
    let spacing = plane.and_then(|p| p.rafter_spacing).or(own.and_then(|f| f.rafter_spacing)).unwrap_or(timber.layout.rafter_spacing);
    (LumberSize { plies: 1, ..size.clone() }, spacing)
}

/// The slopes of `roof` with the rafters they get, and what there is to say about those that get none.
pub(super) fn slopes(roof: &Roof, timber: &Timber) -> (Vec<Slope>, Vec<String>) {
    let (mut out, mut notes) = (Vec::new(), Vec::new());
    let mut say = |text: String| {
        if !notes.contains(&text) {
            notes.push(text);
        }
    };
    for (k, p) in roof.planes.iter().enumerate().filter(|(_, p)| is_framed(p)) {
        if is_curved(p) {
            say("it is curved and is not framed".to_string());
            continue;
        }
        let (size, spacing) = asked(roof, k, timber);
        let Some(fits) = size.fitting(timber.standard, p.thickness - SHEATHING) else {
            say(format!("it is too thin for rafters: {:.3} m thick", p.thickness));
            continue;
        };
        if fits != size {
            say(format!("its rafters are {fits}: {size} does not fit in it"));
        }
        let of = |p: &RoofPlane| Some(Slope { roof: roof.id, ..Slope::new(k, p, fits.clone(), spacing)? });
        out.extend(crate::roof_parts::strips(p).iter().filter_map(of));
    }
    let parapets: Vec<Vec<Vec2>> = roof.planes.iter().filter(|p| p.part == PlanePart::Parapet && p.ring.len() >= 3).map(|p| p.ring.clone()).collect();
    if !parapets.is_empty() {
        out.iter_mut().for_each(|s| s.out_under(&parapets));
    }
    let mut out = slope::joined(out);
    out.retain(|s| !s.is_sliver());
    (out, notes)
}

/// `slopes` of `roof` with those of its planes that get no rafters: ceilings hang under them all the same.
pub(super) fn covers(roof: &Roof, slopes: &[Slope], timber: &Timber) -> Vec<Slope> {
    let bare = |k: usize| !slopes.iter().any(|s| s.planes.contains(&k));
    let rest = roof.planes.iter().enumerate().filter(|(k, p)| is_framed(p) && bare(*k));
    let of = |(k, p): (usize, &RoofPlane)| {
        let size = LumberSize::new(timber.layout.rafter.width, p.thickness.max(LEVEL));
        let one = move |s: &RoofPlane| Some(Slope { roof: roof.id, ..Slope::new(k, s, size.clone(), timber.layout.rafter_spacing)? });
        crate::roof_parts::strips(p).iter().filter_map(one).collect::<Vec<_>>()
    };
    slopes.iter().cloned().chain(rest.flat_map(of)).collect()
}

/// Whether the boxes round two rings meet.
pub(super) fn boxes_meet(a: &[Vec2], b: &[Vec2]) -> bool {
    [Vec2::X, Vec2::Y].into_iter().all(|d| {
        let ((s, t), (u, v)) = (crate::panelling::extent(a, d), crate::panelling::extent(b, d));
        s < v && t > u
    })
}

/// For each of `roofs` the others of its level that go on from it, or from one that does.
pub(super) fn beside(roofs: &[Roof]) -> impl Fn(&Roof) -> Vec<Roof> + '_ {
    let rings = |r: &Roof| r.planes.iter().filter(|p| is_framed(p)).map(|p| p.ring.clone()).collect::<Vec<_>>();
    let all: Vec<(u32, Vec<Vec<Vec2>>)> = roofs.iter().map(|r| (r.level, if roofs.len() > 1 { rings(r) } else { Vec::new() })).collect();
    let mut part: Vec<usize> = (0..roofs.len()).collect();
    for i in 0..roofs.len() {
        for j in 0..i {
            if part[i] != part[j] && all[i].0 == all[j].0 && slope::touch(&all[i].1, &all[j].1) {
                let (from, to) = (part[i].max(part[j]), part[i].min(part[j]));
                part.iter_mut().filter(|p| **p == from).for_each(|p| *p = to);
            }
        }
    }
    move |r| {
        let Some(k) = roofs.iter().position(|o| std::ptr::eq(o, r)) else { return Vec::new() };
        roofs.iter().enumerate().filter(|(n, _)| *n != k && part[*n] == part[k]).map(|(_, o)| o.clone()).collect()
    }
}

/// Which of two roofs that run into each other goes on: the one of the lower level, the automatic one, the larger one.
fn order(r: &Roof) -> (u32, bool, i64, u32) {
    let area: f64 = r.planes.iter().filter(|p| p.is_covering()).map(|p| crate::poly::ring_area(&p.ring)).sum();
    (r.level, r.manual, -(area * 100.0).round() as i64, r.id.0)
}

/// Those of `roofs` that go on where `r` runs into them.
pub(super) fn in_the_way(roofs: &[Roof], r: &Roof) -> Vec<Roof> {
    let ring = |r: &Roof| r.planes.iter().flat_map(|p| p.ring.iter().copied()).collect::<Vec<Vec2>>();
    let mine = ring(r);
    roofs.iter().filter(|o| o.id != r.id && order(o) < order(r) && boxes_meet(&ring(o), &mine)).cloned().collect()
}

/// A roof while it is laid out.
struct Lay<'a> {
    out: Laid,
    rests: Vec<Rest>,
    ceilings: &'a [Ceiling],
    timber: &'a Timber,
    /// Where lookouts carry the roof.
    rakes: Vec<Vec<Vec2>>,
    /// Whether its rafters meet at a ridge without a board.
    peaks: bool,
}

impl Lay<'_> {
    /// A piece in the slope `s`, its foot on the underside of the roof.
    fn piece(&mut self, role: MemberRole, s: &Slope, run: &cut::Run) {
        for run in self.past_the_walls(s, run) {
            self.board(role, (run.ring(), run.d), ([s.grad.x, s.grad.y, s.z0], s.deep()), &s.size);
        }
    }

    /// One of its own `size` in the slope `s`, its top where those of the rafters are.
    fn flush(&mut self, role: MemberRole, s: &Slope, run: &cut::Run, size: &LumberSize) {
        let more = s.grad.len().hypot(1.0);
        for run in self.past_the_walls(s, run) {
            let foot = [s.grad.x, s.grad.y, s.z0 + (s.size.depth - size.depth) * more];
            self.board(role, (run.ring(), run.d), (foot, size.depth * more), size);
        }
    }

    /// The board of a line between `slopes`, without what would go through a wall.
    fn beam(&mut self, b: &Beam, slopes: &[Slope]) {
        let (d, foot, deep) = (b.dir(), [b.grad.x, b.grad.y, b.foot], b.top - b.foot);
        let under = |p: &Vec2| b.foot + b.grad.dot(*p);
        let mut parts = vec![b.ring.clone()];
        for r in &self.rests {
            let on = if boxes_meet(&b.ring, &r.ring) { cut::common(&b.ring, &r.ring) } else { Vec::new() };
            let through = |p: &Vec2| r.top(*p) - under(p) > DEEPEST_NOTCH * deep && r.foot < under(p) + deep;
            if crate::poly::ring_area(&on) > 1e-5 && on.iter().any(through) {
                let (u, v) = crate::panelling::extent(&on, d);
                let n = d.perp();
                let beside = |ring: &Vec<Vec2>| [cut::left_of(ring, d * u, n), cut::left_of(ring, d * v, -n)];
                parts = parts.iter().flat_map(beside).filter(|r| r.len() >= 3).collect();
                parts.retain(|r| {
                    let e = crate::panelling::extent(r, d);
                    e.1 - e.0 > rafters::SHORTEST
                });
            }
        }
        for ring in parts {
            let tails = self.tails(b, &ring, slopes);
            self.notched(b.role(), (ring, d), (foot, deep), &b.size, tails);
        }
    }

    /// Where the board `ring` of a ridge goes over the gable walls and out past them it is no deeper than the rafters beside it: under the
    /// overhang nothing hides it.
    fn tails(&self, b: &Beam, ring: &[Vec2], slopes: &[Slope]) -> Vec<Seat> {
        let d = b.dir();
        if b.role() != MemberRole::Ridge || b.grad.len() > 1e-6 {
            return Vec::new();
        }
        let mid = crate::poly::centre(ring);
        let under = b.slopes.iter().filter_map(|k| slopes.get(*k)).map(|s| s.under(mid) - s.grad.len() * b.size.width / 2.0);
        let z = under.fold(f64::NEG_INFINITY, f64::max);
        let on = self.rests.iter().filter(|r| r.foot < b.foot && boxes_meet(ring, &r.ring)).map(|r| cut::common(ring, &r.ring));
        let walls: Vec<(f64, f64)> = on.filter(|r| crate::poly::ring_area(r) > 1e-5).map(|r| crate::panelling::extent(&r, d)).collect();
        let (from, to) = crate::panelling::extent(ring, d);
        let end = |least: bool| walls.iter().copied().min_by(|a, b| if least { a.0.total_cmp(&b.0) } else { b.1.total_cmp(&a.1) });
        let (first, last) = (end(true).map_or(from, |w| w.1), end(false).map_or(to, |w| w.0));
        if walls.is_empty() || z <= b.foot + CLEAR_TAIL || z > b.top - LEVEL {
            return Vec::new();
        }
        let ends = [(from - LEVEL, first), (last, to + LEVEL)];
        ends.into_iter().filter(|u| u.1 - u.0 > LEVEL + CLEAR_TAIL && u.1 - u.0 < (to - from) / 2.0).map(|u| Seat::new(u, z)).collect()
    }

    /// Studs from the plates up to the board `b` round a flat roof that rises over them.
    fn posts(&mut self, b: &Beam, s: &Slope) {
        let (d, w) = (b.dir(), b.size.width);
        let plane = [s.grad.x, s.grad.y, s.z0];
        let foot = |p: &Vec2| plane[0] * p.x + plane[1] * p.y + plane[2];
        let span = crate::panelling::extent(&b.ring, d);
        let count = ((span.1 - span.0 - w) / POSTS).ceil().max(1.0);
        for r in self.rests.clone().iter().filter(|r| r.is_level() && crate::poly::ring_area(&cut::common(&b.ring, &r.ring)) > 0.01) {
            let (along, whole) = (crate::panelling::extent(&r.ring, d), crate::panelling::extent(&r.ring, d.perp()));
            // Right under the board where the wall is thicker than a stud.
            let mid = crate::poly::centre(&b.ring).dot(d.perp());
            let deep = (whole.1 - whole.0).min(DEEPEST_POST);
            let from = (mid - deep / 2.0).min(whole.1 - deep).max(whole.0);
            let across = (from, from + deep);
            let size = lines::named(self.timber.standard, w, across.1 - across.0);
            for k in 0..=count as usize {
                let u = span.0 + (span.1 - span.0 - w) * k as f64 / count;
                let ring: Vec<Vec2> =
                    [(u, across.0), (u + w, across.0), (u + w, across.1), (u, across.1)].map(|(u, v)| d * u + d.perp() * v).to_vec();
                let (low, high) = ring.iter().map(foot).fold((f64::INFINITY, f64::NEG_INFINITY), |z, p| (z.0.min(p), z.1.max(p)));
                let base = r.plane[2];
                if u < along.0 - w || u > along.1 || low < base + LEAST_POST {
                    continue;
                }
                let tilt = (high - low > 1e-9).then_some([[0.0, 0.0, base], plane]);
                let material = self.timber.material.clone();
                let board = Board { z: (base, high), tilt, material, ..Board { ring: ring.clone(), ..Default::default() } };
                self.out.add(MemberRole::Stud, Place::At(crate::poly::centre(&ring)), size.clone(), board);
            }
        }
    }

    /// What is left of `run` beside the walls it would go through: those too high over its foot for a notch.
    fn past_the_walls(&self, s: &Slope, run: &cut::Run) -> Vec<cut::Run> {
        let ring = run.ring();
        let mut parts = vec![run.clone()];
        for r in &self.rests {
            let on = if boxes_meet(&ring, &r.ring) { cut::common(&ring, &r.ring) } else { Vec::new() };
            let through = |p: &Vec2| r.top(*p) - s.under(*p) > DEEPEST_NOTCH * s.deep() && r.foot < s.under(*p) + s.deep();
            if crate::poly::ring_area(&on) > 1e-5 && on.iter().any(through) {
                let (a, b) = crate::panelling::extent(&on, run.d);
                let beside =
                    |run: &cut::Run| [run.between((f64::NEG_INFINITY, a)), run.between((b, f64::INFINITY))].into_iter().flatten().collect::<Vec<_>>();
                parts = parts.iter().flat_map(beside).filter(|r| r.along().1 - r.along().0 > rafters::SHORTEST).collect();
            }
        }
        parts
    }

    /// Whether the piece `run` of the slope `s` lies over every level plate it crosses, its foot `over` the underside.
    fn is_clear(&self, s: &Slope, run: &cut::Run, over: f64) -> bool {
        let ring = run.ring();
        let foot = ring.iter().map(|p| s.under(*p)).fold(f64::INFINITY, f64::min) + over * s.grad.len().hypot(1.0);
        let into = |(rings, top): &Ceiling| *top > foot + 1e-3 && ring.iter().any(|p| rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, *p)));
        if self.ceilings.iter().any(into) {
            return false;
        }
        self.rests.iter().filter(|r| r.is_level() && r.plane[2] > foot + 1e-3).all(|r| crate::poly::ring_area(&cut::common(&ring, &r.ring)) < 1e-5)
    }

    /// A board over `ring` along `d`, `deep` upright over the plane `foot`.
    fn board(&mut self, role: MemberRole, on: (Vec<Vec2>, Vec2), of: ([f64; 3], f64), size: &LumberSize) {
        self.notched(role, on, of, size, Vec::new());
    }

    /// A board with `more` notches than those over the plates.
    fn notched(&mut self, role: MemberRole, (ring, d): (Vec<Vec2>, Vec2), (foot, deep): ([f64; 3], f64), size: &LumberSize, more: Vec<Seat>) {
        if ring.len() < 3 || self.out.len() >= super::MOST || !ring.iter().all(|p| p.is_finite()) {
            return;
        }
        let at = |p: &Vec2| foot[0] * p.x + foot[1] * p.y + foot[2];
        let low = ring.iter().map(at).fold(f64::INFINITY, f64::min);
        let mut seats = self.seats(&ring, d, foot, deep);
        seats.extend(more);
        let place = Place::At(crate::poly::centre(&ring));
        let tilt = (foot[0].abs() + foot[1].abs() > 1e-9).then(|| [foot, [foot[0], foot[1], foot[2] + deep]]);
        let material = self.timber.material.clone();
        let board = Board { ring, z: (low, low + deep), along: d, tilt, seats, material, ..Default::default() };
        self.out.add(role, place, size.clone(), board);
    }

    /// Where a piece is cut out over the plates it crosses.
    fn seats(&self, ring: &[Vec2], d: Vec2, foot: [f64; 3], deep: f64) -> Vec<Seat> {
        let mut out: Vec<Seat> = Vec::new();
        let rise = Vec2::new(foot[0], foot[1]);
        let (k, tilted) = (rise.dot(d), rise.dot(d.perp()).abs() > 1e-6);
        let reach = crate::panelling::extent(ring, d);
        // A ridge lies on plates that rise to it from both sides, the others on level ones.
        let across = |r: &Rest| k.abs() < 0.01 && (r.plane[0] * d.x + r.plane[1] * d.y).abs() < 1e-6 * (1.0 + rise.len()) + 0.01;
        for r in self.rests.iter().filter(|r| !tilted && (r.is_level() || across(r))) {
            let span = crate::panelling::extent(&r.ring, d);
            if span.0 >= reach.1 || span.1 <= reach.0 {
                continue;
            }
            let on = cut::common(ring, &r.ring);
            if crate::poly::ring_area(&on) < 1e-5 {
                continue;
            }
            let (a, b) = crate::panelling::extent(&on, d);
            let z = on.iter().map(|p| r.top(*p)).fold(f64::NEG_INFINITY, f64::max);
            let under = |u: f64| rise.dot(d) * u + foot[2] + rise.dot(d.perp()) * ring[0].dot(d.perp());
            // As far as the foot lies under the top of the plate.
            let (a, b) = match k {
                k if k > 1e-6 => (a, b.min(a + (z - under(a)) / k)),
                k if k < -1e-6 => (a.max(b + (z - under(b)) / k), b),
                _ => (a, b),
            };
            let deepest = z - under(a).min(under(b));
            if b - a > 1e-3 && deepest > LEVEL && deepest < DEEPEST_NOTCH * deep {
                out.push(Seat::new((a, b), z));
            }
        }
        out.sort_by(|p, q| p.from.total_cmp(&q.from));
        out
    }
}

/// The board of a wall or an open edge that rafters end at, for every such side of the slopes.
fn along_the_edges(slopes: &mut [Slope], lines: &mut Vec<Meeting>, rests: &[Rest]) {
    use slope::wall_beside;
    // An edge between the upper ends of two hips: the foot of a small gable.
    let hips: Vec<Vec2> = lines.iter().filter(|l| l.fold == Fold::Hip).flat_map(|l| [l.a, l.b]).collect();
    let held = |s: &Side| [s.a, s.b].iter().all(|p| hips.iter().any(|h| h.dist(*p) < slope::ONE_CORNER));
    for (i, s) in slopes.iter_mut().enumerate() {
        let w = s.size.width;
        for n in 0..s.sides.len() {
            let mut own: Vec<Option<(usize, Vec2, Vec2)>> = vec![None; s.sides[n].len()];
            for m in 0..s.sides[n].len() {
                let side = s.sides[n][m];
                let across = side.dir().cross(s.along).abs() > slope::SAME_WAY;
                let beside = || wall_beside(s, &side, rests);
                let (fold, by) = match side.what {
                    What::Eave | What::Top | What::Rake | What::Slant if s.walled => (Fold::Rim, beside().map_or(0.0, |(from, _)| from)),
                    What::Wall(_) if across => (Fold::Ledger, 0.0),
                    What::Top if held(&side) && side.len() < LEAST_GABLE => {
                        s.sides[n][m].inset = w;
                        continue;
                    }
                    What::Top if held(&side) => (Fold::Ledger, 0.0),
                    What::Slant => (Fold::Edge, beside().map_or(0.0, |(from, _)| from)),
                    // Out past the wall a board goes across their ends.
                    What::Eave | What::Top if across && beside().is_none_or(|(from, _)| from >= OVERHANG) => (Fold::Fascia, 0.0),
                    _ => continue,
                };
                let inward = side.dir().perp();
                let off = inward * (by + w / 2.0);
                s.sides[n][m].inset = by + w;
                s.sides[n][m].what = What::Line(lines.len());
                own[m] = Some((lines.len(), side.a + off, side.dir()));
                lines.push(Meeting { fold, a: side.a + off, b: side.b + off, slopes: vec![i] });
            }
            // Two of them beside each other end at the corner their middles make.
            for m in 0..own.len() {
                let next = (m + 1) % own.len();
                let (Some((k, p, d)), Some((l, q, e))) = (own[m], own[next]) else { continue };
                let turn = d.cross(e);
                if turn.abs() > 0.05 && s.sides[n][m].b.dist(s.sides[n][next].a) < slope::ONE_CORNER {
                    let at = p + d * ((q - p).cross(e) / turn);
                    (lines[k].b, lines[l].a) = (at, at);
                }
            }
        }
    }
}

/// Where the rafters of each slope start to be laid out: slopes whose rafters run one way have the same, so that they
/// meet over the ridge.
fn starts(slopes: &[Slope], beams: &[Beam], rests: &[Rest], lookouts: (bool, &[Ceiling], LumberStandard)) -> Vec<Vec2> {
    let turned = |d: Vec2| if d.x < -1e-6 || (d.x.abs() <= 1e-6 && d.y < 0.0) { -d } else { d };
    let same = |a: &Slope, b: &Slope| a.along.cross(b.along).abs() < slope::SAME_WAY;
    let lowest = |points: Vec<Vec2>, n: Vec2| points.into_iter().min_by(|p, q| p.dot(n).total_cmp(&q.dot(n)));
    slopes
        .iter()
        .map(|s| {
            let n = turned(s.along.perp());
            let alike: Vec<&Slope> = slopes.iter().filter(|o| same(o, s)).collect();
            let walls = alike.iter().filter_map(|o| rafters::origin(o, rests, lookouts)).collect();
            // A ridge ends where the first pair of rafters stands; the one of a hipped end meets it in the middle.
            let ridges = beams.iter().filter(|b| b.fold == Fold::Ridge).flat_map(|b| [b.a, b.b]).collect();
            let corners = alike.iter().flat_map(|o| o.rings.iter().flatten().copied()).collect();
            lowest(walls, n).or_else(|| lowest(ridges, n)).or_else(|| lowest(corners, n)).unwrap_or(Vec2::ZERO)
        })
        .collect()
}

/// The frame of the roof `i`.
pub(super) fn lay(id: ArchId, i: &RoofIn, timber: &Timber) -> RoofMade {
    if let Some(why) = i.bare {
        let text = format!("it is not framed: {why}");
        return RoofMade { notes: vec![RoofNote::new(Host::new(Framed::Roof, id), text)], ..Default::default() };
    }
    let (mut slopes, mut notes) = slopes(&i.roof, timber);
    notes.extend(i.keeps.iter().map(|why| format!("keeps rafters: {why}")));
    // With what goes on from it, always in the same order.
    slopes.extend(i.beside.iter().flat_map(|r| self::slopes(r, timber).0));
    slopes.sort_by_key(|s| (s.roof, s.planes.first().copied()));
    // Those that belong to it meet it in lines of their own.
    let apart = i.under.iter().filter(|u| !i.beside.iter().any(|b| b.id == u.id));
    let under: Vec<Slope> = apart.flat_map(|r| self::slopes(r, timber).0).collect();
    slope::end_on(&mut slopes, &under);
    let own = i.roof.framing.as_deref().filter(|f| f.check().is_ok());
    let lookouts = own.and_then(|f| f.lookouts).unwrap_or(true);
    let (mut lines, stepped) = slope::meet(&mut slopes, &i.stops);
    lines = lines::merged(&mut slopes, lines);
    let on = lines::carried_on(&mut slopes, &mut lines);
    along_the_edges(&mut slopes, &mut lines, &i.rests);
    let ridge = own.and_then(|f| f.ridge.as_ref()).or(timber.layout.ridge.as_ref());
    let with: (Option<&LumberSize>, LumberStandard) = (ridge, timber.standard);
    let beams: Vec<Beam> =
        lines.iter().enumerate().filter_map(|(k, l)| lines::beam(&slopes, (k, l), on.contains(&k), with, (&i.vaults, &i.ceilings))).collect();
    let beams = lines::cut(&slopes, beams);
    let mut beams = lines::cut_at_holes(&beams, &slopes, &i.holes);
    // Trusses carry themselves: no board lies between the two halves, they meet in the middle of the ridge.
    let meets = |k: usize| i.truss.is_some() && lines.get(k).is_some_and(|l| l.fold == Fold::Ridge);
    if i.truss.is_some() {
        beams.retain(|b| b.fold != Fold::Ridge);
    }
    for s in &mut slopes {
        let half = s.size.width / 2.0;
        let held = |what: What| matches!(what, What::Line(k) if !meets(k));
        for side in s.sides.iter_mut().flatten().filter(|side| held(side.what) && side.inset == 0.0) {
            side.inset = half;
        }
    }
    let mut lay = Lay {
        out: Laid::new(Framed::Roof, id),
        rests: i.rests.clone(),
        ceilings: &i.ceilings,
        timber,
        rakes: Vec::new(),
        peaks: i.truss.is_some() && slopes.len() > 1,
    };
    let first = |b: &Beam| b.slopes.iter().filter_map(|k| slopes.get(*k)).map(|s| s.roof).min();
    for b in beams.iter().filter(|b| first(b) == Some(id)) {
        lay.beam(b, &slopes);
        if b.fold == Fold::Rim {
            if let Some(s) = b.slopes.first().and_then(|k| slopes.get(*k)) {
                lay.posts(b, s);
            }
        }
    }
    // Those of the roofs that go on from it hold its rafters too.
    let mut others = Lay {
        out: Laid::new(Framed::Roof, id),
        rests: i.rests.clone(),
        ceilings: &i.ceilings,
        timber,
        rakes: Vec::new(),
        peaks: i.truss.is_some() && slopes.len() > 1,
    };
    beams.iter().filter(|b| first(b) != Some(id)).for_each(|b| others.beam(b, &slopes));
    let others = others.out.done();
    let on_lines: Vec<MemberKey> = if stepped { lay.out.all().iter().map(|m| m.key).collect() } else { Vec::new() };
    let starts = starts(&slopes, &beams, &i.rests, (lookouts, &i.ceilings, timber.standard));
    let hips: Vec<&Beam> = beams.iter().filter(|b| b.fold == Fold::Hip).collect();
    for (s, start) in slopes.iter().zip(starts).filter(|(s, _)| s.roof == id) {
        // Trusses go round a hole in their own way.
        let holes = i.holes.iter().filter(|(k, _)| i.truss.is_none() && s.planes.contains(k));
        let holes: Vec<&[Vec2]> = holes.map(|(_, h)| h.as_slice()).collect();
        rafters::lay(&mut lay, s, (&holes, &hips), start, lookouts);
    }
    let over: Vec<Slope> = i.over.iter().flat_map(|r| self::slopes(r, timber).0).collect();
    let whole: Vec<bool> = i.ends.iter().map(|e| ends::lay(&mut lay, e, timber.layout.stud_spacing, &over)).collect();
    if whole.contains(&false) {
        notes.push("parts of its upright ends are left out: other timber stands in their place".to_string());
    }
    let mut trusses = Vec::new();
    if let Some(plan) = &i.truss {
        let holes: Vec<&[Vec2]> = i.holes.iter().map(|(_, h)| h.as_slice()).collect();
        let done = trusses::lay(&mut lay, plan, (Host::new(Framed::Roof, id), &slopes), &holes);
        notes.extend(done.note);
        trusses = done.trusses;
    } else if own.and_then(|f| f.ties).unwrap_or(true) {
        let spacing = slopes.iter().map(|s| s.spacing).fold(0.0, f64::max);
        notes.extend(ties::lay(&mut lay, i, spacing));
    }
    let rakes = std::mem::take(&mut lay.rakes);
    let mut members = lay.out.done();
    if i.dormers {
        notes.push("the walls of its dormers are not framed".to_string());
    }
    let hangs = beams.iter().filter(|b| first(b) == Some(id)).map(|b| b.hangs(&slopes)).fold(0.0, f64::max);
    if hangs > HANGS {
        let mm = (hangs * 1000.0).round();
        notes.push(format!("a hip or a valley between slopes of unlike pitch hangs {mm:.0} mm under the flatter one"));
    }
    if stepped {
        notes.push("two of its slopes lie beside each other at different heights: each has a rafter of its own along that line".to_string());
    }
    notes.extend(left_out(&mut members, (&on_lines, &others), (i, &rakes), (&slopes, &under)));
    if !notes.iter().any(|n| n.contains("left out")) && has_gaps(&slopes, i, (&members, &others)) {
        notes.push("some of its rafters stand further apart than asked for: there is no room for one between them".to_string());
    }
    let mut planes: Vec<Vec<usize>> = members.iter().map(|m| planes_of(&i.roof, m)).collect();
    with_their_truss(&members, &mut planes);
    let of = Host::new(Framed::Roof, id);
    RoofMade { members, planes, trusses, notes: notes.into_iter().map(|text| RoofNote::new(of, text)).collect() }
}

/// A truss is one piece: what is under its top chords belongs to every plane one of these lies in.
fn with_their_truss(members: &[Member], planes: &mut [Vec<usize>]) {
    // The pieces of a truss follow each other.
    let mut from = 0;
    while from < members.len() {
        let truss = members[from].truss;
        let to = members[from..].iter().position(|m| m.truss != truss).map_or(members.len(), |k| from + k);
        if truss.is_some() {
            let chords = (from..to).filter(|k| members[*k].key.role == MemberRole::TopChord);
            let mut on: Vec<usize> = chords.flat_map(|k| planes[k].clone()).collect();
            on.sort_unstable();
            on.dedup();
            (from..to).filter(|k| members[*k].key.role != MemberRole::TopChord).for_each(|k| planes[k].clone_from(&on));
        }
        from = to;
    }
}

/// Whether the rafters of the roof `i` stand further apart than asked for somewhere in its `slopes`. `others` are boards of
/// roofs beside it.
fn has_gaps(slopes: &[Slope], i: &RoofIn, (members, others): (&[Member], &[Member])) -> bool {
    slopes.iter().filter(|s| s.roof == i.roof.id).any(|s| {
        use MemberRole::{BottomChord, Heel, Plate, Stud, Tie, Web};
        let lies = |m: &&Member| !matches!(m.key.role, Stud | Plate | Tie | BottomChord | Web | Heel);
        let boards = members.iter().chain(others).filter(lies).map(|m| &m.board);
        // Not in a hole, and not in a wall that goes on up.
        let counts = |p: Vec2| {
            let hole = i.holes.iter().any(|(k, h)| s.planes.contains(k) && cadcraft_geom::point_in_polygon(h, p));
            let wall = i.rests.iter().any(|r| r.top(p) > s.under(p) + DEEPEST_NOTCH * s.deep() && cadcraft_geom::point_in_polygon(&r.ring, p));
            // Under parapets the rafters end on the wall.
            let past = s.walled && s.sides.iter().flatten().any(|t| crate::poly::point_segment_dist(p, t.a, t.b) < t.inset);
            !hole && !wall && !past
        };
        super::gaps::is_open(&s.rings, boards, s.spacing, counts)
    })
}

/// Leaves the rafters out that nothing holds, not those `on_lines`; what there is to say about them and about hips and valleys. `others` are boards
/// of other roofs beside it.
fn left_out(
    members: &mut Vec<Member>,
    (on_lines, others): (&[MemberKey], &[Member]),
    (i, rakes): (&RoofIn, &[Vec<Vec2>]),
    (slopes, under): (&[Slope], &[Slope]),
) -> Vec<String> {
    let top = |s: &Slope| [s.grad.x, s.grad.y, s.z0 + s.whole_depth()];
    let covers = under.iter().chain(slopes).filter_map(|s| Some(held::Body::cover(s.rings.first()?, top(s))));
    let beside: Vec<held::Body> = i.rests.iter().map(held::Body::rest).chain(covers).chain(others.iter().map(|m| held::Body::of(m))).collect();
    let counts = |m: &Member| {
        matches!(m.key.role, MemberRole::Rafter | MemberRole::Lookout | MemberRole::Trimmer | MemberRole::Header) && !on_lines.contains(&m.key)
    };
    // Lookouts carry the roof past the end of a rafter as past the edge.
    let is_open = |p: Vec2| !slopes.iter().any(|s| s.holds(p)) || rakes.iter().any(|r| cadcraft_geom::point_in_polygon(r, p));
    let out = held::prune(members, (&beside, held::Kind::Rafter), counts, &is_open);
    // The rafters end at a hip or a valley: it stays.
    let carries = |m: &Member| matches!(m.key.role, MemberRole::Hip | MemberRole::Valley) || on_lines.contains(&m.key);
    let said = match held::hanging(members, (&beside, &i.stops), carries) {
        0 => None,
        1 => Some("one of the boards where its slopes meet or end has an end that nothing holds".to_string()),
        n => Some(format!("{n} of the boards where its slopes meet or end have an end that nothing holds")),
    };
    let [low, high] = held::without_a_wall(members, &beside, is_open);
    // One that ends at the edge of another roof hangs on that.
    let edge = |p: &Vec2| {
        let near = |r: &&Roof| r.planes.iter().any(|q| cut::sides(&q.ring).any(|(a, b)| crate::poly::point_segment_dist(*p, a, b) < AT_THE_EDGE));
        i.under.iter().find(near).map(|r| r.id)
    };
    let mut hung: BTreeMap<ArchId, usize> = BTreeMap::new();
    let high = high.iter().filter(|p| edge(p).map(|id| *hung.entry(id).or_default() += 1).is_none()).count();
    let ends = [(low.len(), "lower"), (high, "upper")].into_iter().filter_map(|(n, end)| match n {
        0 => None,
        1 => Some(format!("one of its rafters rests on nothing at its {end} end: a wall or a beam is missing under it")),
        n => Some(format!("{n} of its rafters rest on nothing at their {end} ends: a wall or a beam is missing under them")),
    });
    let at_an_edge = hung.iter().map(|(id, n)| {
        let roof = cadcraft_doc::arch::roof_label(*id);
        let which = if *n == 1 { "one of its rafters hangs".to_string() } else { format!("{n} of its rafters hang") };
        format!("{which} on the edge of {roof} at the upper end, not on a wall")
    });
    let ends = ends.chain(at_an_edge);
    held::said(&out, "rest").into_iter().chain(said).chain(ends).collect()
}

/// The planes of `roof` the member `m` is in, or runs along.
fn planes_of(roof: &Roof, m: &Member) -> Vec<usize> {
    let mid = crate::poly::centre(&m.board.ring);
    let near = |p: &RoofPlane| {
        let edges = cut::sides(&p.ring);
        cadcraft_geom::point_in_polygon(&p.ring, mid) || edges.into_iter().any(|(a, b)| crate::poly::point_segment_dist(mid, a, b) < m.size.width)
    };
    let within = |p: &RoofPlane| cadcraft_geom::point_in_polygon(&p.ring, mid);
    let shared = matches!(m.key.role, MemberRole::Ridge | MemberRole::Hip | MemberRole::Valley | MemberRole::Purlin);
    let all = || roof.planes.iter().enumerate().filter(|(_, p)| is_framed(p));
    let mut out: Vec<usize> = all().filter(|(_, p)| if shared { near(p) } else { within(p) }).map(|(k, _)| k).collect();
    if out.is_empty() {
        out = all().filter(|(_, p)| near(p)).map(|(k, _)| k).take(1).collect();
    }
    out
}
