//! How the frames of walls meet: where each one ends beside the others, and where a wall needs studs for another one
//! to be fixed to.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, CornerLayout, JunctionLayout, LumberSize, LumberStandard, Side, Wall};
use cadcraft_geom::Vec2;

use super::storeys::{Cap, lowest, stands_over};

/// Two walls that run alongside have no crossing: the sine of the angle between them.
const ALONGSIDE: f64 = 0.3;

/// What covers the studs on the inner side of an outside wall, and what it has over at least on the outer one (m).
pub(super) const INNER_COVER: f64 = 0.013;
const OUTER_COVER: f64 = 0.01;
/// What an inside wall has over for its two faces (m).
const INSIDE_COVERS: f64 = 0.01;
/// Two ends this near each other are one corner (m).
const TOGETHER: f64 = 0.02;
/// The bend up to which two walls go on in one another, as the cosine of 50 degrees.
const GOES_ON: f64 = 0.643;
/// A wall this much lower than another one it crosses leaves that one's frame whole (m).
const LOWER: f64 = 0.3;
/// Two feet of walls this near are at one height (m).
const LEVEL: f64 = 0.01;
/// Two walls are square to one another when the cosine of the angle between them is under this.
const SQUARE: f64 = 0.02;

/// The thickness the studs of `w` have to fit in: that of its thinner part where it has two.
fn thickness(w: &Wall) -> f64 {
    let upper = w.split.as_ref().filter(|_| !w.upper_is_glass()).map(|s| s.upper_thickness).filter(|t| *t > 0.0);
    upper.map_or(w.thickness, |t| t.min(w.thickness))
}

/// The stud of `w`: `asked` when it fits, else the deepest board that does.
pub(super) fn stud_size(w: &Wall, asked: &LumberSize, standard: LumberStandard) -> Option<LumberSize> {
    let covers = if w.exterior { INNER_COVER + OUTER_COVER } else { INSIDE_COVERS };
    asked.fitting(standard, thickness(w) - covers).map(|s| LumberSize { plies: 1, ..s })
}

/// The timber of a wall seen from above: a strip along its line, from `lo` to `hi` left of it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strip {
    id: ArchId,
    start: Vec2,
    dir: Vec2,
    len: f64,
    pub lo: f64,
    pub hi: f64,
    /// Half the thickness of the wall.
    half: f64,
    z: (f64, f64),
    /// The underside of what it stands on.
    under: f64,
    /// Which walls run on where several meet: the lowest first.
    order: (bool, bool, i64, u32),
    /// Whether the wall asks for corners of two studs, and for ladders where walls run into each other.
    clips: bool,
    ladder: bool,
}

/// The side of an inside wall that counts as its outer one: the same whichever way it was drawn.
pub(super) fn fixed_side(w: &Wall) -> Side {
    let left = (w.end - w.start).perp();
    if left.x > 1e-9 || (left.x.abs() <= 1e-9 && left.y > 0.0) { Side::Left } else { Side::Right }
}

impl Strip {
    /// The strip of the straight wall `w`, whose solid stands over `z`; with no `stud` its whole body.
    /// `main` is where the main layer of a wall with layers lies: its studs stand in that, on its inner side.
    pub(super) fn new(w: &Wall, z: (f64, f64), (outer, main): (Side, Option<(f64, f64)>), stud: Option<&LumberSize>) -> Option<Strip> {
        let len = w.start.dist(w.end);
        if !(len > 1e-6 && len.is_finite() && w.thickness > 0.0 && w.thickness.is_finite()) {
            return None;
        }
        let (lo, hi) = match stud {
            Some(s) if let Some((lo, hi)) = main => match (w.exterior, outer) {
                (false, _) => ((lo + hi - s.depth) / 2.0, (lo + hi + s.depth) / 2.0),
                (true, Side::Right) => (hi - s.depth, hi),
                (true, Side::Left) => (lo, lo + s.depth),
            },
            None => (-w.thickness / 2.0, w.thickness / 2.0),
            Some(s) if !w.exterior => (-s.depth / 2.0, s.depth / 2.0),
            Some(s) => {
                let inner = thickness(w) / 2.0 - INNER_COVER;
                if outer == Side::Right { (inner - s.depth, inner) } else { (-inner, s.depth - inner) }
            }
        };
        // What is not framed stands first, then the outside walls and the higher ones.
        let order = (stud.is_some(), !w.exterior, -(z.1 * 1000.0).round() as i64, w.id.0);
        let own = super::own(w);
        let clips = own.and_then(|f| f.corner) == Some(CornerLayout::TwoAndClips);
        let ladder = own.and_then(|f| f.junction) == Some(JunctionLayout::Ladder);
        Some(Strip {
            id: w.id,
            start: w.start,
            dir: (w.end - w.start) / len,
            len,
            lo,
            hi,
            half: w.thickness / 2.0,
            z,
            under: z.0,
            order,
            clips,
            ladder,
        })
    }

    fn end(&self, at_end: bool) -> Vec2 {
        self.start + self.dir * if at_end { self.len } else { 0.0 }
    }

    fn bounds(&self) -> Bounds {
        bounds(self.start, self.end(true), self.half + TOGETHER)
    }

    /// The direction out of an end.
    fn out(&self, at_end: bool) -> Vec2 {
        if at_end { self.dir } else { -self.dir }
    }

    /// The two ends of the wall's line.
    pub(super) fn ends(&self) -> (Vec2, Vec2) {
        (self.start, self.end(true))
    }

    /// The line in the middle of the timber, and half its width.
    pub(super) fn timber(&self) -> (Vec2, Vec2, f64) {
        let off = self.dir.perp() * ((self.lo + self.hi) / 2.0);
        (self.start + off, self.end(true) + off, (self.hi - self.lo) / 2.0)
    }

    /// The same strip on a floor whose joists have their underside at `under`.
    pub(super) fn on(&self, under: Option<f64>) -> Strip {
        Strip { under: under.unwrap_or(self.under), ..*self }
    }

    /// The same strip, standing before every other one that is built like it.
    pub(super) fn first(self) -> Strip {
        Strip { order: (self.order.0, self.order.1, i64::MIN, self.order.3), ..self }
    }

    /// Whether it is built of studs.
    pub(super) fn has_studs(&self) -> bool {
        self.order.0
    }

    /// Its foot and its top.
    pub(super) fn heights(&self) -> (f64, f64) {
        self.z
    }

    fn holds(&self, p: Vec2) -> bool {
        crate::poly::point_segment_dist(p, self.start, self.end(true)) <= self.half + TOGETHER
    }

    fn is_exterior(&self) -> bool {
        !self.order.1
    }

    /// Where along `self` the other wall is, when the two meet at all.
    fn beside(&self, other: &Strip) -> (f64, f64) {
        let on = |p: Vec2| (p - self.start).dot(self.dir).clamp(0.0, self.len);
        let (a, b) = (on(other.start), on(other.end(true)));
        let turn = self.dir.cross(other.dir);
        if turn.abs() < ALONGSIDE {
            return (a.min(b), a.max(b));
        }
        let at = ((other.start - self.start).cross(other.dir) / turn).clamp(a.min(b), a.max(b));
        let half = self.half + other.half;
        (at - half, at + half)
    }

    /// How far along `self` the edge `edge` left of it crosses the line `v` left of `other`.
    fn edge_crossing(&self, other: &Strip, v: f64, edge: f64) -> Option<f64> {
        let n = other.dir.perp();
        let run = self.dir.dot(n);
        (run.abs() >= ALONGSIDE).then(|| (v - (self.start + self.dir.perp() * edge - other.start).dot(n)) / run)
    }

    /// How far along `self` its two edges cross the line `v` left of `other`; `None` where they run alongside.
    fn crossing(&self, other: &Strip, v: f64) -> Option<(f64, f64)> {
        let (a, b) = (self.edge_crossing(other, v, self.lo)?, self.edge_crossing(other, v, self.hi)?);
        Some((a.min(b), a.max(b)))
    }

    /// How far out of its end each edge of `self` goes to stop at the near face of `other`, or to reach its far one.
    fn reaches(&self, at_end: bool, other: &Strip, far: bool) -> Option<(f64, f64)> {
        let ahead = self.out(at_end).dot(other.dir.perp()) > 0.0;
        let v = if ahead == far { other.hi } else { other.lo };
        let to = |edge: f64| self.edge_crossing(other, v, edge).map(|u| if at_end { u - self.len } else { -u });
        Some((to(self.lo)?, to(self.hi)?))
    }

    /// The same for its whole width.
    fn reach(&self, at_end: bool, other: &Strip, far: bool) -> Option<f64> {
        self.reaches(at_end, other, far).map(|(a, b)| a.min(b))
    }

    /// The stretch of `self` that `other` covers where it meets it.
    fn covered(&self, other: &Strip) -> Option<(f64, f64)> {
        let ((a, b), (c, d)) = (self.crossing(other, other.lo)?, self.crossing(other, other.hi)?);
        Some((a.min(c), b.max(d)))
    }

    /// The same, of the timber only where the edge on the side of `other` is crossed.
    fn touched(&self, other: &Strip, from_left: bool) -> Option<(f64, f64)> {
        let edge = if from_left { self.hi } else { self.lo };
        let face = Strip { lo: edge, hi: edge, ..*self };
        face.covered(other)
    }
}

/// Where another wall is fixed to this one, from and to along it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Joint {
    pub from: f64,
    pub to: f64,
    /// Where it makes a corner with the end of this one: the start or the end.
    pub corner: Option<bool>,
    /// Whether one of the two walls asks for a ladder.
    pub ladder: bool,
}

/// Where the frame of one wall runs, along the wall from its start.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Runs {
    pub from: f64,
    pub to: f64,
    /// Whether it makes a corner with another wall at its start and at its end.
    pub corners: [bool; 2],
    pub joints: Vec<Joint>,
    /// Where another wall runs through it.
    pub cuts: Vec<(f64, f64)>,
    /// How much further than the frame its plates go at the start and at the end, on both their edges, to lie along
    /// a wall that is not square to this one.
    pub slants: [(f64, f64); 2],
    /// How far the upper top plate goes on over the walls it ends at.
    pub laps: [f64; 2],
    /// The cuts it goes across.
    pub bridged: Vec<(f64, f64)>,
    /// Where it is open for that of another wall.
    pub open: Vec<(f64, f64)>,
    /// Low walls without studs that stand in it.
    pub through: Vec<ArchId>,
}

impl Runs {
    /// The same seen from the other end of a wall `len` long.
    pub(super) fn turned(self, len: f64) -> Runs {
        let back = |(a, b): (f64, f64)| (len - b, len - a);
        let joint = |j: Joint| {
            let (from, to) = back((j.from, j.to));
            Joint { from, to, corner: j.corner.map(|at_end| !at_end), ..j }
        };
        Runs { joints: self.joints.into_iter().map(joint).collect(), open: self.open.into_iter().map(back).collect(), ..self }
    }
}

impl Lap {
    /// The same with the wall `up`, `len` long, taken for the wall `under` it; `turned` when they run opposite ways.
    pub(super) fn carried(self, (up, under): (ArchId, ArchId), len: f64, turned: bool) -> Lap {
        let back = |(a, b): (f64, f64)| if turned { (len - b, len - a) } else { (a, b) };
        let on = |(id, open): (ArchId, (f64, f64))| if id == up { (under, back(open)) } else { (id, open) };
        let (over, at) = match self.at {
            at if self.over != up => (self.over, at),
            LapAt::End(at_end, to) if turned => (under, LapAt::End(!at_end, len - to)),
            LapAt::Cut(a, b) => (under, LapAt::Cut(back((a, b)).0, back((a, b)).1)),
            at => (under, at),
        };
        Lap { over, at, under: self.under.into_iter().map(on).collect() }
    }
}

/// Where the upper top plate of a wall can lie on the lower one of the wall it ends at, or that runs through it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lap {
    pub over: ArchId,
    /// The end it goes past and where to, along the wall, or the cut it goes across.
    pub at: LapAt,
    /// The walls under it, and where their own upper plate is open.
    pub under: Vec<(ArchId, (f64, f64))>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LapAt {
    End(bool, f64),
    Cut(f64, f64),
}

/// The walls while they are gone through.
struct Meetings<'a> {
    strips: &'a [Strip],
    /// Where each of them carries another storey.
    caps: Vec<&'a [Cap]>,
    met: Vec<[Meeting; 2]>,
    runs: Vec<Runs>,
    laps: Vec<Lap>,
}

/// What one end of a wall meets, while the walls are gone through.
#[derive(Clone, Default)]
struct Meeting {
    /// Walls it runs into the side of.
    into: Vec<usize>,
    /// Ends of other walls beside it.
    beside: Vec<(usize, bool)>,
    /// Walls of the storey above it reaches up beside, and those on a floor it reaches down beside.
    aside: Vec<usize>,
}

/// The timber and the runs of every wall of `strips`, and where their upper plates can lap; of several strips with one
/// id the first counts. `caps` says where a wall carries another storey.
pub(super) fn meetings(strips: &[Strip], caps: &BTreeMap<ArchId, Vec<Cap>>) -> (BTreeMap<ArchId, (Strip, Runs)>, Vec<Lap>) {
    let mut all = Meetings {
        strips,
        caps: strips.iter().map(|s| caps.get(&s.id).map_or(&[][..], Vec::as_slice)).collect(),
        met: vec![[Meeting::default(), Meeting::default()]; strips.len()],
        runs: strips.iter().map(|s| Runs { to: s.len, ..Default::default() }).collect(),
        laps: Vec::new(),
    };
    let boxes: Vec<_> = strips.iter().map(Strip::bounds).collect();
    for (i, j) in pairs_near(&boxes) {
        all.pair(i, j);
    }
    let met = std::mem::take(&mut all.met);
    for i in 0..strips.len() {
        all.end_of(i, false, &met);
        all.end_of(i, true, &met);
    }
    let mut out = BTreeMap::new();
    for (s, r) in strips.iter().zip(all.runs) {
        out.entry(s.id).or_insert((*s, r));
    }
    (out, all.laps)
}

/// The least and the greatest corner of the box round a wall.
pub(super) type Bounds = (Vec2, Vec2);

/// The box round the line from `p` to `q` with `room` on all its sides.
pub(super) fn bounds(p: Vec2, q: Vec2, room: f64) -> Bounds {
    let room = Vec2::new(room, room);
    (Vec2::new(p.x.min(q.x), p.y.min(q.y)) - room, Vec2::new(p.x.max(q.x), p.y.max(q.y)) + room)
}

/// Whether two walls can touch in plan, by their boxes: most walls of a house are nowhere near each other.
pub(super) fn near((a, b): &Bounds, (c, d): &Bounds) -> bool {
    a.x <= d.x && c.x <= b.x && a.y <= d.y && c.y <= b.y
}

/// Every two of `boxes` that are [`near`], the first of them before the second, in their order.
pub(super) fn pairs_near(boxes: &[Bounds]) -> Vec<(usize, usize)> {
    let mut by_x: Vec<usize> = (0..boxes.len()).collect();
    by_x.sort_by(|i, j| boxes[*i].0.x.total_cmp(&boxes[*j].0.x));
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (k, i) in by_x.iter().enumerate() {
        let reached = by_x[k + 1..].iter().take_while(|j| boxes[**j].0.x <= boxes[*i].1.x);
        out.extend(reached.filter(|j| near(&boxes[*i], &boxes[**j])).map(|j| (*i.min(j), *i.max(j))));
    }
    out.sort_unstable();
    out
}

impl Meetings<'_> {
    /// How high the wall `i` stands where `j` is.
    fn top(&self, i: usize, j: usize) -> f64 {
        let me = &self.strips[i];
        if self.caps[i].is_empty() { me.z.1 } else { lowest(self.caps[i], me.z.1, me.beside(&self.strips[j])) }
    }

    /// Whether `j` is a wall of the storey over `i`, which ends at its floor or a little higher: then the two do not
    /// meet, but an end of `i` that goes higher stays clear of `j`.
    fn is_over(&mut self, i: usize, j: usize) -> bool {
        let (me, other) = (&self.strips[i], &self.strips[j]);
        if !stands_over(me.z, other.z.0) {
            return false;
        }
        if self.top(i, j) > other.under + 0.05 {
            for e in [false, true].into_iter().filter(|e| other.holds(me.end(*e))) {
                self.met[i][usize::from(e)].aside.push(j);
            }
        }
        true
    }

    /// What two walls near each other do: end together, one runs into the other, or they cross.
    fn pair(&mut self, i: usize, j: usize) {
        let strips = self.strips;
        let (a, b) = (&strips[i], &strips[j]);
        if self.is_over(i, j) || self.is_over(j, i) {
            return;
        }
        let (top_a, top_b) = (self.top(i, j), self.top(j, i));
        if top_a.min(top_b) - a.z.0.max(b.z.0) <= 0.05 {
            return;
        }
        // The house is not cut in two by a garden wall.
        let under = |first: usize, z: f64, second: usize, top: f64| !strips[first].order.0 && strips[second].order.0 && z < top - LOWER;
        let lower = if under(i, top_a, j, top_b) {
            Some((i, j))
        } else if under(j, top_b, i, top_a) {
            Some((j, i))
        } else {
            None
        };
        // One wall of studs whose foot is lower than the floor the other one stands on: that floor ends at it.
        let beside_floor = |w: &Strip, o: &Strip| w.order.0 && o.order.0 && o.under < o.z.0 - LEVEL && w.z.0 < o.z.0 - LEVEL;
        let mut together = false;
        for (e, f) in [(false, false), (false, true), (true, false), (true, true)] {
            let (p, q) = (a.end(e), b.end(f));
            if p.dist(q) <= TOGETHER || (b.holds(p) && a.holds(q)) {
                together = true;
                if beside_floor(a, b) {
                    self.met[i][usize::from(e)].aside.push(j);
                } else if beside_floor(b, a) {
                    self.met[j][usize::from(f)].aside.push(i);
                } else if lower.is_none() {
                    self.met[i][usize::from(e)].beside.push((j, f));
                    self.met[j][usize::from(f)].beside.push((i, e));
                }
            }
        }
        if together {
            return;
        }
        let mut runs_into = false;
        for (w, k) in [(i, j), (j, i)] {
            for e in [false, true].into_iter().filter(|e| strips[k].holds(strips[w].end(*e))) {
                self.met[w][usize::from(e)].into.push(k);
                runs_into = true;
            }
        }
        if runs_into || a.dir.cross(b.dir).abs() < ALONGSIDE {
            return;
        }
        // Neither ends here: the one that stands first runs on.
        let u = (b.start - a.start).cross(b.dir) / a.dir.cross(b.dir);
        let v = (b.start - a.start).cross(a.dir) / a.dir.cross(b.dir);
        if !((0.0..=a.len).contains(&u) && (0.0..=b.len).contains(&v)) {
            return;
        }
        if let Some((low, high)) = lower {
            return self.runs[high].through.push(strips[low].id);
        }
        // Of two framed walls a much higher one does, else what is over the lower one would be open.
        let framed = a.order.0 && b.order.0;
        let first = if framed && (top_a - top_b).abs() > LOWER { top_a > top_b } else { a.order <= b.order };
        self.cross(if first { (i, j) } else { (j, i) });
    }

    /// The wall `first` runs on through the wall `second`.
    fn cross(&mut self, (first, second): (usize, usize)) {
        let (a, b) = (&self.strips[first], &self.strips[second]);
        let Some(cut) = b.covered(a) else { return };
        self.runs[second].cuts.push(cut);
        let Some((from, to)) = a.covered(b).filter(|_| b.order.0) else { return };
        self.runs[first].joints.push(Joint { from, to, corner: None, ladder: a.ladder || b.ladder });
        if a.order.0 && a.dir.dot(b.dir).abs() < SQUARE {
            self.laps.push(Lap { over: b.id, at: LapAt::Cut(cut.0, cut.1), under: vec![(a.id, (from, to))] });
        }
    }

    /// Where the frame of `i` ends, from what its end meets; the walls it is fixed to get a joint.
    fn end_of(&mut self, i: usize, at_end: bool, all: &[[Meeting; 2]]) {
        let strips = self.strips;
        let me = &strips[i];
        if !me.order.0 {
            return;
        }
        let met = &all[i][usize::from(at_end)];
        // The walls it stops at.
        let mut stops: Vec<usize> = Vec::new();
        let mut reach = f64::INFINITY;
        for &j in &met.into {
            let other = &strips[j];
            let Some(to) = me.reach(at_end, other, false) else { continue };
            reach = reach.min(to);
            stops.push(j);
            if let Some((from, to)) = other.touched(me, other.dir.perp().dot(me.out(at_end)) < 0.0).filter(|_| other.order.0) {
                self.runs[j].joints.push(Joint { from, to, corner: None, ladder: me.ladder || other.ladder });
            }
        }
        for &j in &met.aside {
            reach = reach.min(me.reach(at_end, &strips[j], false).unwrap_or(f64::INFINITY));
        }
        // The walls under the storey above stand before one that reaches up beside it.
        let aside = |k: usize, e: bool| !all[k][usize::from(e)].aside.is_empty();
        // Two walls that go on in one another stand before the others that end there.
        let mut here: Vec<(usize, bool)> = met.beside.clone();
        here.push((i, at_end));
        here.retain(|(k, _)| strips[*k].order.0);
        if here.iter().any(|(k, e)| !aside(*k, *e)) {
            here.retain(|(k, e)| !aside(*k, *e));
        }
        here.sort_by_key(|(k, _)| strips[*k].order);
        let on = through(strips, &here);
        let partner = |k: usize| on.and_then(|(a, b)| if a.0 == k { Some(b) } else { (b.0 == k).then_some(a) });
        let rank = |k: usize, e: bool| (strips[k].order.0, aside(k, e), partner(k).is_none(), strips[k].order);
        let before: Vec<usize> = met.beside.iter().filter(|(k, f)| rank(*k, *f) < rank(i, at_end)).map(|(k, _)| *k).collect();
        let mine = partner(i);
        if let Some((k, f)) = mine {
            let half = half_way(me, at_end, &strips[k], f);
            reach = reach.min(half.0.min(half.1));
            if stops.is_empty() && met.beside.len() == 1 {
                self.slant(i, at_end, reach, half);
            }
            // A slight bend is one wall going on.
            if me.out(at_end).dot(-strips[k].out(f)) < 0.96 {
                self.runs[i].corners[usize::from(at_end)] = true;
            }
        }
        let mut furthest: Option<f64> = None;
        for &(k, f) in met.beside.iter().filter(|(k, _)| Some(*k) != mine.map(|m| m.0)) {
            let other = &strips[k];
            if before.contains(&k) {
                reach = reach.min(me.reach(at_end, other, false).unwrap_or(0.0));
                stops.push(k);
                // Where two walls go on in one another a third one is fixed to their side, not to a corner.
                if other.order.0 && partner(k).is_none() {
                    self.runs[i].corners[usize::from(at_end)] = true;
                }
                continue;
            }
            if let Some((from, to)) = me.touched(other, me.dir.perp().dot(other.out(f)) < 0.0) {
                // Up to the far side of the deepest one.
                let far = me.reach(at_end, other, true).unwrap_or(0.0);
                furthest = Some(furthest.map_or(far, |f| f.max(far)));
                let corner = mine.is_none().then_some(at_end);
                if corner.is_some() {
                    self.runs[i].corners[usize::from(at_end)] = true;
                }
                // With clips for the finish the corner needs no third stud.
                if corner.is_none() || !(me.clips || other.clips) {
                    self.runs[i].joints.push(Joint { from, to, corner, ladder: me.ladder || other.ladder });
                }
            }
        }
        if mine.is_none() {
            reach = reach.min(furthest.unwrap_or(f64::INFINITY));
            self.lap(i, at_end, &stops);
            // With one other wall there the plates are cut along it: at its near side, or at its far one.
            if let ([(k, _)], []) | ([], [k]) = (met.beside.as_slice(), met.into.as_slice())
                && let Some(edges) = me.reaches(at_end, &strips[*k], stops.is_empty())
            {
                self.slant(i, at_end, reach, edges);
            }
        }
        let reach = if reach.is_finite() { reach } else { 0.0 };
        if at_end {
            self.runs[i].to += reach;
        } else {
            self.runs[i].from = -reach;
        }
    }

    /// The plates of `i`, whose frame ends at `reach`, go on to `edges` on both their sides.
    fn slant(&mut self, i: usize, at_end: bool, reach: f64, edges: (f64, f64)) {
        let on = |edge: f64| edge - reach;
        let me = &self.strips[i];
        let most = 2.0 * (me.hi - me.lo);
        if [on(edges.0), on(edges.1)].iter().all(|v| (-1e-9..=most).contains(v)) {
            self.runs[i].slants[usize::from(at_end)] = (on(edges.0).max(0.0), on(edges.1).max(0.0));
        }
    }

    /// Where the upper plate of `i` can go on over the walls its end stops at: they are square to it, and in one line
    /// when there are two.
    fn lap(&mut self, i: usize, at_end: bool, stops: &[usize]) {
        let me = &self.strips[i];
        let mut under = Vec::with_capacity(stops.len());
        let mut to: Option<f64> = None;
        for other in stops.iter().map(|k| &self.strips[*k]) {
            let (Some(far), Some(open)) = (me.reach(at_end, other, true), other.covered(me)) else { return };
            if !other.order.0 || me.dir.dot(other.dir).abs() > SQUARE || to.is_some_and(|t| (t - far).abs() > 1e-3) {
                return;
            }
            to = Some(far);
            under.push((other.id, open));
        }
        if let Some(to) = to {
            self.laps.push(Lap { over: me.id, at: LapAt::End(at_end, if at_end { me.len + to } else { -to }), under });
        }
    }
}

/// The two of the ends `here` that go on in one another with the least bend. Where outside walls meet they stand
/// first: an inside wall ends against their corner, also one that is in line with one of them.
fn through(strips: &[Strip], here: &[(usize, bool)]) -> Option<((usize, bool), (usize, bool))> {
    let outside = here.iter().filter(|(k, _)| strips[*k].is_exterior()).count() >= 2;
    let here: Vec<(usize, bool)> = here.iter().filter(|(k, _)| !outside || strips[*k].is_exterior()).copied().collect();
    let mut best: Option<(i64, _)> = None;
    for (n, a) in here.iter().enumerate() {
        for b in here.iter().skip(n + 1) {
            let on = strips[a.0].out(a.1).dot(-strips[b.0].out(b.1));
            // To a thousandth, so that rounding does not choose between two alike.
            let bend = ((1.0 - on) * 1000.0).round() as i64;
            if on >= GOES_ON && best.is_none_or(|(least, _)| bend < least) {
                best = Some((bend, (*a, *b)));
            }
        }
    }
    best.map(|(_, pair)| pair)
}

/// How far out of its end each edge of `me` goes to stay on its side of the line half way between it and `other`.
fn half_way(me: &Strip, at_end: bool, other: &Strip, other_end: bool) -> (f64, f64) {
    let (out, back) = (me.out(at_end), other.out(other_end));
    let across = (out - back).normalized();
    let from = me.end(at_end) - me.end(at_end).lerp(other.end(other_end), 0.5);
    let n = me.dir.perp();
    let to = |edge: f64| -(from + n * edge).dot(across) / out.dot(across);
    (to(me.lo), to(me.hi))
}

/// The strips the wall `w` over `span` is to the others: with no `stud` its whole body, a curved one in straight pieces.
pub(super) fn strips_of(w: &Wall, span: Option<(f64, f64)>, side: (Side, Option<(f64, f64)>), stud: Option<&LumberSize>) -> Vec<Strip> {
    let Some(z) = span.filter(|_| !w.divider) else { return Vec::new() };
    if !w.is_curved() {
        return Strip::new(w, z, side, stud).into_iter().collect();
    }
    let path = w.path();
    let line = path.as_ref().map_or(&[][..], |p| p.points());
    let piece = |a: Vec2, b: Vec2| Strip::new(&Wall { id: w.id, ..Wall::new(a, b, w.thickness) }, z, (side.0, None), None);
    line.windows(2).filter_map(|p| piece(p[0], p[1])).collect()
}
