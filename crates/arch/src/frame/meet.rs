//! How the frames of walls meet: where each one ends beside the others, and where a wall needs studs for another one
//! to be fixed to.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, CornerLayout, JunctionLayout, LumberSize, LumberStandard, Side, Wall};
use cadcraft_geom::Vec2;

/// Two walls that run alongside have no crossing: the sine of the angle between them.
const ALONGSIDE: f64 = 0.3;

/// What covers the studs on the inner side of an outside wall, and what it has over at least on the outer one (m).
const INNER_COVER: f64 = 0.013;
const OUTER_COVER: f64 = 0.01;
/// What an inside wall has over for its two faces (m).
const INSIDE_COVERS: f64 = 0.01;
/// Two ends this near each other are one corner (m).
const TOGETHER: f64 = 0.02;
/// The bend up to which two walls go on in one another, as the cosine of 50 degrees.
const GOES_ON: f64 = 0.643;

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
    pub(super) fn new(w: &Wall, z: (f64, f64), outer: Side, stud: Option<&LumberSize>) -> Option<Strip> {
        let len = w.start.dist(w.end);
        if !(len > 1e-6 && len.is_finite() && w.thickness > 0.0 && w.thickness.is_finite()) {
            return None;
        }
        let (lo, hi) = match stud {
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
        Some(Strip { id: w.id, start: w.start, dir: (w.end - w.start) / len, len, lo, hi, half: w.thickness / 2.0, z, order, clips, ladder })
    }

    fn end(&self, at_end: bool) -> Vec2 {
        self.start + self.dir * if at_end { self.len } else { 0.0 }
    }

    /// The direction out of an end.
    fn out(&self, at_end: bool) -> Vec2 {
        if at_end { self.dir } else { -self.dir }
    }

    fn holds(&self, p: Vec2) -> bool {
        crate::poly::point_segment_dist(p, self.start, self.end(true)) <= self.half + TOGETHER
    }

    /// How far along `self` its two edges cross the line `v` left of `other`; `None` where they run alongside.
    fn crossing(&self, other: &Strip, v: f64) -> Option<(f64, f64)> {
        let n = other.dir.perp();
        let run = self.dir.dot(n);
        if run.abs() < ALONGSIDE {
            return None;
        }
        let at = |edge: f64| (v - (self.start + self.dir.perp() * edge - other.start).dot(n)) / run;
        let (a, b) = (at(self.lo), at(self.hi));
        Some((a.min(b), a.max(b)))
    }

    /// How far out of its end `self` goes to stop at the near face of `other`, or to reach its far one.
    fn reach(&self, at_end: bool, other: &Strip, far: bool) -> Option<f64> {
        let ahead = self.out(at_end).dot(other.dir.perp()) > 0.0;
        let (a, b) = self.crossing(other, if ahead == far { other.hi } else { other.lo })?;
        Some(if at_end { a - self.len } else { -b })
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
}

/// What one end of a wall meets, while the walls are gone through.
#[derive(Clone, Default)]
struct Meeting {
    /// Walls it runs into the side of.
    into: Vec<usize>,
    /// Ends of other walls beside it.
    beside: Vec<(usize, bool)>,
}

/// The timber and the runs of every wall of `strips`; of several strips with one id the first counts.
pub(super) fn meetings(strips: &[Strip]) -> BTreeMap<ArchId, (Strip, Runs)> {
    let mut met = vec![[Meeting::default(), Meeting::default()]; strips.len()];
    let mut runs: Vec<Runs> = strips.iter().map(|s| Runs { to: s.len, ..Default::default() }).collect();
    for (i, a) in strips.iter().enumerate() {
        for (j, b) in strips.iter().enumerate().skip(i + 1).filter(|(_, b)| near(a, b)) {
            pair(strips, (i, a), (j, b), &mut met, &mut runs);
        }
    }
    for (i, ends) in met.iter().enumerate() {
        for (at_end, met) in [false, true].into_iter().zip(ends) {
            end_of(strips, i, at_end, met, &mut runs);
        }
    }
    let mut out = BTreeMap::new();
    for (s, r) in strips.iter().zip(runs) {
        out.entry(s.id).or_insert((*s, r));
    }
    out
}

/// Whether `a` and `b` can touch: most walls of a house are nowhere near each other.
fn near(a: &Strip, b: &Strip) -> bool {
    let room = a.half + b.half + TOGETHER;
    let apart = |p: f64, q: f64, r: f64, s: f64| p.max(q) + room < r.min(s) || r.max(s) + room < p.min(q);
    let (p, q) = (a.end(true), b.end(true));
    let level = a.z.1.min(b.z.1) - a.z.0.max(b.z.0) > 0.05;
    level && !apart(a.start.x, p.x, b.start.x, q.x) && !apart(a.start.y, p.y, b.start.y, q.y)
}

/// What two walls near each other do: end together, one runs into the other, or they cross.
fn pair(strips: &[Strip], (i, a): (usize, &Strip), (j, b): (usize, &Strip), met: &mut [[Meeting; 2]], runs: &mut [Runs]) {
    let mut together = false;
    for (e, f) in [(false, false), (false, true), (true, false), (true, true)] {
        let (p, q) = (a.end(e), b.end(f));
        if p.dist(q) <= TOGETHER || (b.holds(p) && a.holds(q)) {
            met[i][usize::from(e)].beside.push((j, f));
            met[j][usize::from(f)].beside.push((i, e));
            together = true;
        }
    }
    if together {
        return;
    }
    let mut runs_into = false;
    for (w, k) in [(i, j), (j, i)] {
        for e in [false, true].into_iter().filter(|e| strips[k].holds(strips[w].end(*e))) {
            met[w][usize::from(e)].into.push(k);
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
    let (first, second) = if a.order <= b.order { (i, j) } else { (j, i) };
    if let Some(cut) = strips[second].covered(&strips[first]) {
        runs[second].cuts.push(cut);
    }
    if let Some((from, to)) = strips[first].covered(&strips[second]).filter(|_| strips[second].order.0) {
        runs[first].joints.push(Joint { from, to, corner: None, ladder: a.ladder || b.ladder });
    }
}

/// Where the frame of `i` ends, from what its end meets; the walls it is fixed to get a joint.
fn end_of(strips: &[Strip], i: usize, at_end: bool, met: &Meeting, runs: &mut [Runs]) {
    let me = &strips[i];
    if !me.order.0 {
        return;
    }
    let mut reach = f64::INFINITY;
    for &j in &met.into {
        let other = &strips[j];
        let Some(to) = me.reach(at_end, other, false) else { continue };
        reach = reach.min(to);
        if let Some((from, to)) = other.touched(me, other.dir.perp().dot(me.out(at_end)) < 0.0).filter(|_| other.order.0) {
            runs[j].joints.push(Joint { from, to, corner: None, ladder: me.ladder || other.ladder });
        }
    }
    // Two walls that go on in one another stand before the others that end there.
    let mut here: Vec<(usize, bool)> = met.beside.clone();
    here.push((i, at_end));
    here.retain(|(k, _)| strips[*k].order.0);
    here.sort_by_key(|(k, _)| strips[*k].order);
    let on = through(strips, &here);
    let partner = |k: usize| on.and_then(|(a, b)| if a.0 == k { Some(b) } else { (b.0 == k).then_some(a) });
    let rank = |k: usize| (strips[k].order.0, partner(k).is_none(), strips[k].order);
    let mine = partner(i);
    if let Some((k, f)) = mine {
        reach = reach.min(half_way(me, at_end, &strips[k], f));
        // A slight bend is one wall going on.
        if me.out(at_end).dot(-strips[k].out(f)) < 0.96 {
            runs[i].corners[usize::from(at_end)] = true;
        }
    }
    let mut furthest = f64::INFINITY;
    for &(k, f) in met.beside.iter().filter(|(k, _)| Some(*k) != mine.map(|m| m.0)) {
        let other = &strips[k];
        if rank(k) < rank(i) {
            reach = reach.min(me.reach(at_end, other, false).unwrap_or(0.0));
            // Where two walls go on in one another a third one is fixed to their side, not to a corner.
            if other.order.0 && partner(k).is_none() {
                runs[i].corners[usize::from(at_end)] = true;
            }
        } else if let Some((from, to)) = me.touched(other, me.dir.perp().dot(other.out(f)) < 0.0) {
            furthest = furthest.min(me.reach(at_end, other, true).unwrap_or(0.0));
            let corner = mine.is_none().then_some(at_end);
            if corner.is_some() {
                runs[i].corners[usize::from(at_end)] = true;
            }
            // With clips for the finish the corner needs no third stud.
            if corner.is_none() || !(me.clips || other.clips) {
                runs[i].joints.push(Joint { from, to, corner, ladder: me.ladder || other.ladder });
            }
        }
    }
    if mine.is_none() {
        reach = reach.min(furthest);
    }
    let reach = if reach.is_finite() { reach } else { 0.0 };
    if at_end {
        runs[i].to += reach;
    } else {
        runs[i].from = -reach;
    }
}

/// The two of the ends `here` that go on in one another with the least bend.
fn through(strips: &[Strip], here: &[(usize, bool)]) -> Option<((usize, bool), (usize, bool))> {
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

/// How far out of its end `me` goes to stay on its side of the line half way between it and `other`.
fn half_way(me: &Strip, at_end: bool, other: &Strip, other_end: bool) -> f64 {
    let (out, back) = (me.out(at_end), other.out(other_end));
    let across = (out - back).normalized();
    let from = me.end(at_end) - me.end(at_end).lerp(other.end(other_end), 0.5);
    let n = me.dir.perp();
    let to = |edge: f64| -(from + n * edge).dot(across) / out.dot(across);
    to(me.lo).min(to(me.hi))
}

/// The strips the wall `w` of `model` is to the others: with no `stud` its whole body, a curved one in straight pieces.
pub(super) fn strips_of(model: &ArchModel, w: &Wall, outer: Side, stud: Option<&LumberSize>) -> Vec<Strip> {
    let Some(z) = crate::wall_top::wall_span(model, w).filter(|_| !w.divider) else { return Vec::new() };
    if !w.is_curved() {
        return Strip::new(w, z, outer, stud).into_iter().collect();
    }
    let path = w.path();
    let line = path.as_ref().map_or(&[][..], |p| p.points());
    let piece = |a: Vec2, b: Vec2| Strip::new(&Wall { id: w.id, ..Wall::new(a, b, w.thickness) }, z, outer, None);
    line.windows(2).filter_map(|p| piece(p[0], p[1])).collect()
}
