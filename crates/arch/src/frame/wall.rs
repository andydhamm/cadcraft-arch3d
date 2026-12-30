//! The frame of a wall: studs on their layout between a foot plate and the top plates, the studs where walls meet, and
//! blocking. What goes round an opening is in `opening`.

use cadcraft_doc::arch::{ArchId, LumberSize, Opening, Wall, wall_label};
use cadcraft_geom::Vec2;

use super::meet::{Joint, Runs};
use super::member::{Fitted, Framed, Laid, Member, MemberRole, Note, Place};
use super::{MOST, Timber, opening};
use crate::boards::{Board, Patch};

/// How far a stud that another wall is fixed to reaches behind that wall (m).
const LAP: f64 = 0.012;
/// The distance between the short pieces of a ladder (m).
const RUNGS: f64 = 0.6;
/// The least space between two studs that gets blocking (m).
const LEAST_BAY: f64 = 0.05;
/// A stud of the layout nearer than this to another one is left out (m).
const SQUEEZED: f64 = 0.012;
/// The least height of an upright (m).
pub(super) const LEAST_UPRIGHT: f64 = 0.05;
/// The least step in a wall's top that gets a stud on both sides (m).
const LEAST_STEP: f64 = 0.005;
/// Below this a wall is a stub, above it one that another wall stands in the place of (m).
const STUB: f64 = 0.5;

/// Everything the frame of one wall is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WallIn {
    pub wall: Wall,
    /// The foot and the top of its solid.
    pub span: (f64, f64),
    /// Its top under a sloped roof, along the wall and up from its foot.
    pub roof_top: Option<Vec<Vec2>>,
    /// Their sills measured from its foot.
    pub openings: Vec<Opening>,
    pub stud: LumberSize,
    /// The two edges of its studs, left of its line.
    pub across: (f64, f64),
    /// Whether the outside is on its right.
    pub outside_right: bool,
    /// Whether a floor or a roof rests on it.
    pub bears: bool,
    pub runs: Runs,
    /// The wall under it whose studs run on through this one: it has none of its own.
    pub carried: Option<ArchId>,
    /// Whether its studs were to run on through a wall over it and there is none for that.
    pub alone: bool,
}

/// A stretch of the wall's top without a bend: along the wall, and its height at both ends.
#[derive(Clone, Copy, Debug)]
struct Top {
    u: (f64, f64),
    z: (f64, f64),
}

impl Top {
    fn slope(&self) -> f64 {
        (self.z.1 - self.z.0) / (self.u.1 - self.u.0)
    }

    fn at(&self, u: f64) -> f64 {
        self.z.0 + self.slope() * (u - self.u.0)
    }
}

/// Whether the last stretch `end` of a top lies within the corner with the next wall, a wedge over the line of the one
/// `beside` it: the plates run on straight under it.
fn over_the_corner(end: &Top, beside: &Top, wall: &Wall) -> bool {
    let within = end.u.1.min(wall.start.dist(wall.end)) - end.u.0.max(0.0);
    within < wall.thickness && beside.at(end.u.0) <= end.z.0 + 1e-6 && beside.at(end.u.1) <= end.z.1 + 1e-6
}

/// The top of the wall of `i` over `from`..`to`: under the roof where there is one, else level.
fn tops(i: &WallIn, from: f64, to: f64) -> Vec<Top> {
    let level = vec![Top { u: (from, to), z: (i.span.1, i.span.1) }];
    let line: Vec<Top> = i
        .roof_top
        .iter()
        .flat_map(|line| line.windows(2))
        .filter(|w| w[1].x - w[0].x > 1e-6)
        .map(|w| Top { u: (w[0].x, w[1].x), z: (i.span.0 + w[0].y, i.span.0 + w[1].y) })
        .collect();
    let (Some(first), Some(last)) = (line.first().copied(), line.last().copied()) else { return level };
    let mut out = Vec::with_capacity(line.len() + 2);
    // Past its ends the wall's top goes on along the roof.
    if from < first.u.0 - 1e-6 {
        out.push(Top { u: (from, first.u.0), z: (first.at(from), first.z.0) });
    }
    out.extend(line);
    if to > last.u.1 + 1e-6 {
        out.push(Top { u: (last.u.1, to), z: (last.z.1, last.at(to)) });
    }
    // What goes on without a bend is one stretch.
    out.dedup_by(|b, a| {
        let on = (a.z.1 - b.z.0).abs() < 1e-6 && (a.slope() - b.slope()).abs() < 1e-6 && (a.u.1 - b.u.0).abs() < 1e-6;
        if on {
            (a.u.1, a.z.1) = (b.u.1, b.z.1);
        }
        on
    });
    if out.len() > 1 && over_the_corner(&out[0], &out[1], &i.wall) {
        let u = out.remove(0).u.0;
        out[0] = Top { u: (u, out[0].u.1), z: (out[0].at(u), out[0].z.1) };
    }
    if let [.., before, last] = out.as_slice()
        && over_the_corner(last, before, &i.wall)
    {
        let u = last.u.1;
        out.pop();
        if let Some(t) = out.last_mut() {
            *t = Top { u: (t.u.0, u), z: (t.z.0, t.at(u)) };
        }
    }
    let clipped = out.into_iter().filter_map(|t| {
        let u = (t.u.0.max(from), t.u.1.min(to));
        (u.1 - u.0 > 1e-6).then(|| Top { u, z: (t.at(u.0), t.at(u.1)) })
    });
    clipped.collect()
}

/// The height of the top of the wall of `i` from `a` to `b`, when it is level there.
pub(super) fn level_top(i: &WallIn, (a, b): (f64, f64)) -> Option<f64> {
    let (from, to) = (i.runs.from, i.runs.to);
    let (a, b) = (a.max(from), b.min(to));
    let mut all = tops(i, from, to).into_iter().filter(|t| t.u.0 < b - 1e-6 && t.u.1 > a + 1e-6);
    let z = all.next()?.z;
    (z.0 == z.1 && all.all(|t| t.z == z)).then_some(z.0)
}

/// The tops of the plates of the wall of `i` seen from above, each with the plane it lies in, z = a x + b y + c.
pub(super) fn crowns(i: &WallIn) -> Vec<(Vec<Vec2>, [f64; 3])> {
    let wall = &i.wall;
    let dir = (wall.end - wall.start).normalized();
    let (v0, v1) = i.across;
    let mut out = Vec::new();
    for run in pieces(i.runs.from, i.runs.to, &i.runs.cuts) {
        for t in tops(i, i.runs.from, i.runs.to) {
            let u = (t.u.0.max(run.0), t.u.1.min(run.1));
            if u.1 - u.0 > 1e-3 {
                let at = |u: f64, v: f64| wall.start + dir * u + dir.perp() * v;
                let slant = |here: bool, by: (f64, f64)| if here { by } else { (0.0, 0.0) };
                let start = slant((u.0 - i.runs.from).abs() < 1e-6, i.runs.slants[0]);
                let end = slant((u.1 - i.runs.to).abs() < 1e-6, i.runs.slants[1]);
                let rise = if (t.z.1 - t.z.0).abs() < 1e-9 { 0.0 } else { t.slope() };
                let plane = [dir.x * rise, dir.y * rise, t.at(t.u.0) - rise * (wall.start.dot(dir) + t.u.0)];
                out.push((vec![at(u.0 - start.0, v0), at(u.1 + end.0, v0), at(u.1 + end.1, v1), at(u.0 - start.1, v1)], plane));
            }
        }
    }
    out
}

/// Plates on top of the studs of `wall`.
pub(super) fn top_plates(wall: &Wall) -> u32 {
    super::own(wall).and_then(|f| f.top_plates).unwrap_or(2)
}

/// A wall while its members are laid out: u along it from its start, heights absolute.
pub(super) struct Studs<'a> {
    pub i: &'a WallIn,
    pub timber: &'a Timber,
    /// The thickness of a stud, a plate and a sill.
    pub w: f64,
    pub base: f64,
    tops: Vec<Top>,
    /// Plates on top of the studs.
    plates: u32,
    out: Laid,
    /// The stretches full-height studs stand in.
    full: Vec<(f64, f64)>,
    /// The stretches without studs of the layout: openings with what stands beside them, and ladders.
    passed: Vec<(f64, f64)>,
    pub notes: Vec<Note>,
    pub round: Vec<Fitted>,
}

impl Studs<'_> {
    /// The height of the top plates along `t`, measured upright.
    fn plates_over(&self, t: &Top) -> f64 {
        f64::from(self.plates) * self.w * t.slope().hypot(1.0)
    }

    /// The underside of the top plates at `u`; the lower one where two slopes meet.
    pub fn under(&self, u: f64) -> f64 {
        let on = self.tops.iter().filter(|t| u >= t.u.0 - 1e-6 && u <= t.u.1 + 1e-6);
        on.map(|t| t.at(u) - self.plates_over(t)).fold(f64::INFINITY, f64::min)
    }

    /// The least height under the top plates from `a` to `b`.
    pub fn lowest(&self, a: f64, b: f64) -> f64 {
        let over = self.tops.iter().filter(|t| t.u.0 < b - 1e-6 && t.u.1 > a + 1e-6);
        let least = |t: &Top| t.at(a.max(t.u.0)).min(t.at(b.min(t.u.1))) - self.plates_over(t);
        over.map(least).fold(f64::INFINITY, f64::min)
    }

    /// Whether the plates over `a` to `b` are level.
    pub fn is_level(&self, a: f64, b: f64) -> bool {
        self.tops.iter().filter(|t| t.u.0 < b - 1e-6 && t.u.1 > a + 1e-6).all(|t| (t.z.1 - t.z.0).abs() < 1e-6)
    }

    /// Where two slopes meet at the top.
    pub fn peaks(&self) -> Vec<f64> {
        let bend = |p: &&[Top]| (p[0].z.1 - p[1].z.0).abs() < 1e-6 && (p[0].slope() - p[1].slope()).abs() > 1e-3;
        self.tops.windows(2).filter(bend).map(|p| p[1].u.0).collect()
    }

    /// Where the top goes up or down at once.
    pub fn steps(&self) -> Vec<f64> {
        let apart = |p: &&[Top]| (p[0].z.1 - p[1].z.0).abs() > LEAST_STEP;
        self.tops.windows(2).filter(apart).map(|p| p[1].u.0).collect()
    }

    /// How high an upright from `a` to `b` goes under the plates, at both its sides: cut to one slope, or level
    /// where the plates bend over it.
    pub fn cut(&self, (a, b): (f64, f64)) -> (f64, f64) {
        if let Some(t) = self.tops.iter().find(|t| a >= t.u.0 - 1e-6 && b <= t.u.1 + 1e-6) {
            let plates = self.plates_over(t);
            return (t.at(a) - plates, t.at(b) - plates);
        }
        let least = self.lowest(a, b);
        (least, least)
    }

    /// The middles of the studs of the wall's own layout: measured from the start of its frame.
    pub fn layout(&self) -> impl Iterator<Item = f64> + use<> {
        let step = super::spacing_of(&self.timber.layout, &self.i.wall);
        let (from, to) = (self.i.runs.from, self.i.runs.to);
        let count = (((to - from) / step.max(0.01)).floor().max(0.0) as usize).min(MOST);
        (1..=count).map(move |k| from + step * k as f64)
    }

    pub fn note(&mut self, opening: Option<ArchId>, text: String) {
        let note = Note::new(self.i.wall.id, opening, text);
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// A piece over `u` and `across` the wall between the heights `foot` and `head`, each at its two sides.
    pub fn piece(&mut self, (role, place): (MemberRole, Place), p: Piece) {
        let short = (p.head.0 - p.foot.0).min(p.head.1 - p.foot.1);
        if !(p.u.1 - p.u.0 > 1e-3 && short > 5e-3) {
            return;
        }
        if self.out.len() >= MOST {
            return self.note(None, format!("its frame stops at {MOST} pieces"));
        }
        let wall = &self.i.wall;
        let dir = (wall.end - wall.start).normalized();
        let at = |u: f64, v: f64| wall.start + dir * u + dir.perp() * v;
        let (v0, v1) = p.across;
        let [start, end] = p.slants;
        let ring = vec![at(p.u.0 - start.0, v0), at(p.u.1 + end.0, v0), at(p.u.1 + end.1, v1), at(p.u.0 - start.1, v1)];
        let mut board = Board { ring, z: (p.foot.0, p.head.0), material: self.timber.material.clone(), ..Default::default() };
        if !p.upright {
            board.along = dir;
        }
        let rise = |(a, b): (f64, f64)| if (b - a).abs() > 1e-9 { (b - a) / (p.u.1 - p.u.0) } else { 0.0 };
        let (foot, head) = (rise(p.foot), rise(p.head));
        if foot != 0.0 || head != 0.0 {
            let plane = |z: f64, rise: f64| [dir.x * rise, dir.y * rise, z - rise * (wall.start.dot(dir) + p.u.0)];
            board.tilt = Some([plane(p.foot.0, foot), plane(p.head.0, head)]);
        }
        self.out.add(role, place, p.size, board);
    }

    /// An upright of stud lumber.
    pub fn upright(&mut self, part: (MemberRole, Place), u0: f64, foot: f64, head: (f64, f64)) {
        let u = (u0, u0 + self.w);
        self.piece(
            part,
            Piece { u, across: self.i.across, foot: (foot, foot), head, size: self.i.stud.clone(), upright: true, ..Default::default() },
        );
    }

    /// A level piece of stud lumber lying flat on `foot`.
    pub fn flat(&mut self, part: (MemberRole, Place), u: (f64, f64), foot: f64) {
        let head = foot + self.w;
        let size = self.i.stud.clone();
        self.piece(part, Piece { u, across: self.i.across, foot: (foot, foot), head: (head, head), size, ..Default::default() });
    }

    fn free(&self, (a, b): (f64, f64)) -> bool {
        self.full.iter().chain(&self.passed).all(|(c, d)| b <= c + 1e-6 || a >= d - 1e-6)
    }

    /// A stud of full height from `u0` on, whatever stands there already.
    pub fn stand(&mut self, role: MemberRole, u0: f64) {
        let u = (u0, u0 + self.w);
        self.full.push(u);
        self.upright((role, along(u)), u0, self.base + self.w, self.cut(u));
    }

    /// The same where there is room for it within `run`.
    fn stud(&mut self, role: MemberRole, u0: f64, run: (f64, f64)) {
        let u = (u0, u0 + self.w);
        if u.0 >= run.0 - 1e-6 && u.1 <= run.1 + 1e-6 && self.free(u) {
            self.stand(role, u0);
        }
    }

    pub fn pass(&mut self, u: (f64, f64)) {
        self.passed.push(u);
    }

    /// How much further a plate over `u` goes at both ends: along a slanted wall beside the frame's own ends.
    fn slants(&self, u: (f64, f64)) -> [(f64, f64); 2] {
        let r = &self.i.runs;
        let at = |here: bool, slant: (f64, f64)| if here { slant } else { (0.0, 0.0) };
        [at((u.0 - r.from).abs() < 1e-6, r.slants[0]), at((u.1 - r.to).abs() < 1e-6, r.slants[1])]
    }

    /// The `k`th top plate from above, over `run`; past the ends of the frame it goes on level.
    fn top_plate(&mut self, k: u32, run: (f64, f64)) {
        let last = self.tops.len().saturating_sub(1);
        for (n, t) in self.tops.clone().into_iter().enumerate() {
            let from = if n == 0 { t.u.0.min(run.0) } else { t.u.0 };
            let to = if n == last { t.u.1.max(run.1) } else { t.u.1 };
            let u = (from.max(run.0), to.min(run.1));
            let thick = self.w * t.slope().hypot(1.0);
            let z = |u: f64, k: u32| t.at(u) - f64::from(k) * thick;
            let (foot, head) = ((z(u.0, k + 1), z(u.1, k + 1)), (z(u.0, k), z(u.1, k)));
            let (size, slants) = (self.i.stud.clone(), self.slants(u));
            let piece = Piece { u, across: self.i.across, foot, head, size, slants, ..Default::default() };
            self.piece((MemberRole::Plate, along(u)), piece);
        }
    }

    /// The plates over and under `run` but for the uppermost of several; the one at the foot is open at `doors`.
    fn plates(&mut self, run: (f64, f64), doors: &[Patch]) {
        let first = u32::from(self.plates > 1);
        for k in (first..self.plates).rev() {
            self.top_plate(k, run);
        }
        for p in Patch::new(run.0, run.1, self.base, self.base + self.w).minus(doors) {
            let (u, foot, head) = ((p.u0, p.u1), self.base, self.base + self.w);
            let (size, slants) = (self.i.stud.clone(), self.slants(u));
            let piece = Piece { u, across: self.i.across, foot: (foot, foot), head: (head, head), size, slants, ..Default::default() };
            self.piece((MemberRole::Plate, along(u)), piece);
        }
    }

    /// The uppermost of several top plates over the framed `runs`: it laps over the walls the frame ends at, goes
    /// across the ones that run through it, and is open where another wall's laps over this one.
    fn upper_plate(&mut self, runs: &[(f64, f64)]) {
        if self.plates < 2 {
            return;
        }
        let r = &self.i.runs;
        let mut parts: Vec<(f64, f64)> = Vec::new();
        for run in runs {
            let across = |last: &(f64, f64)| r.bridged.iter().any(|c| (c.0 - last.1).abs() < 1e-6 && (c.1 - run.0).abs() < 1e-6);
            match parts.last_mut().filter(|last| across(last)) {
                Some(last) => last.1 = run.1,
                None => parts.push(*run),
            }
        }
        for u in &mut parts {
            if (u.0 - r.from).abs() < 1e-6 {
                u.0 -= r.laps[0];
            }
            if (u.1 - r.to).abs() < 1e-6 {
                u.1 += r.laps[1];
            }
        }
        for u in parts.into_iter().flat_map(|u| pieces(u.0, u.1, &r.open)) {
            self.top_plate(0, u);
        }
    }

    /// What another wall is fixed to at `j`.
    fn joint(&mut self, j: &Joint, run: (f64, f64)) {
        let near = [j.from + LAP - self.w, j.to - LAP];
        if let Some(at_end) = j.corner {
            // The stud at the very end is one side of the corner, this one the other.
            return self.stud(MemberRole::Corner, near[usize::from(!at_end)], run);
        }
        if !(j.ladder && self.ladder((j.from + j.to) / 2.0, (j.to - j.from) / 2.0, run)) {
            for (u, out) in near.into_iter().zip([-1.0, 1.0]) {
                self.stud(MemberRole::Backing, self.beside(u, out), run);
            }
        }
    }

    /// `u`, or the place next to the stud that stands there already, `out` of the way.
    fn beside(&self, u: f64, out: f64) -> f64 {
        let there = self.full.iter().find(|s| u < s.1 - 1e-6 && u + self.w > s.0 + 1e-6);
        there.map_or(u, |s| if out < 0.0 { s.0 - self.w } else { s.1 })
    }

    /// Short pieces behind a wall `half` to both sides of `mid`, between two studs; false where there is no room.
    fn ladder(&mut self, mid: f64, half: f64, run: (f64, f64)) -> bool {
        let half = half.max(0.18);
        let whole = (mid - half - self.w, mid + half + self.w);
        if whole.0 < run.0 - 1e-6 || whole.1 > run.1 + 1e-6 || !self.free(whole) {
            return false;
        }
        self.stand(MemberRole::Backing, whole.0);
        self.stand(MemberRole::Backing, mid + half);
        let bay = (mid - half, mid + half);
        self.pass(bay);
        let top = self.lowest(bay.0, bay.1) - self.w;
        let mut z = self.base + RUNGS;
        while z < top && self.out.len() < MOST {
            self.flat((MemberRole::Blocking, along(bay)), bay, z);
            z += RUNGS;
        }
        true
    }

    /// A short piece half way up between every two studs with nothing but space between them.
    fn blocking(&mut self, run: (f64, f64)) {
        let mut studs: Vec<(f64, f64)> = self.full.iter().copied().filter(|u| u.0 >= run.0 - 1e-6 && u.1 <= run.1 + 1e-6).collect();
        studs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for bay in studs.windows(2).map(|w| (w[0].1, w[1].0)).filter(|b| b.1 - b.0 > LEAST_BAY) {
            if self.passed.iter().all(|p| p.1 <= bay.0 + 1e-6 || p.0 >= bay.1 - 1e-6) {
                let z = (self.base + self.lowest(bay.0, bay.1) - self.w) / 2.0;
                self.flat((MemberRole::Blocking, along(bay)), bay, z);
            }
        }
    }
}

/// One piece while it is laid out.
#[derive(Default)]
pub(super) struct Piece {
    pub u: (f64, f64),
    /// Its two sides, left of the wall's line.
    pub across: (f64, f64),
    pub foot: (f64, f64),
    pub head: (f64, f64),
    pub size: LumberSize,
    pub upright: bool,
    /// How much further it goes at both ends, on its one side and on the other.
    pub slants: [(f64, f64); 2],
}

/// The place of a member of the wall itself over `u`.
fn along((a, b): (f64, f64)) -> Place {
    Place::Along((a + b) / 2.0)
}

/// What is left of `from`..`to` between the `cuts`.
fn pieces(from: f64, to: f64, cuts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut cuts = cuts.to_vec();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut at = from;
    for (a, b) in cuts {
        out.push((at, a.min(to)));
        at = at.max(b);
    }
    out.push((at, to));
    out
}

/// The frame of one wall.
#[derive(Clone, Debug, Default)]
pub(super) struct WallFrame {
    pub members: Vec<Member>,
    pub notes: Vec<Note>,
    /// What stands round its openings.
    pub round: Vec<Fitted>,
    /// Why there is nothing, in one word.
    pub bare: Option<&'static str>,
}

/// The frame of the wall of `i`, and what there is to say about it.
pub(super) fn lay(i: &WallIn, timber: &Timber) -> WallFrame {
    let none = |why: &'static str| WallFrame { bare: Some(why), ..Default::default() };
    let (base, top) = i.span;
    let w = i.stud.width;
    let (from, to) = (i.runs.from, i.runs.to);
    let plates = top_plates(&i.wall);
    let len = i.wall.start.dist(i.wall.end);
    if let Some(under) = i.carried {
        let text = format!("its studs are those of {}, which run up through the floor", wall_label(under));
        return WallFrame { notes: vec![Note::new(i.wall.id, None, text)], ..Default::default() };
    }
    if !(top - base > f64::from(1 + plates) * w + LEAST_UPRIGHT) {
        return none("low");
    }
    let runs: Vec<(f64, f64)> = pieces(from, to, &i.runs.cuts).into_iter().filter(|r| r.1 - r.0 >= w - 1e-6).collect();
    if runs.is_empty() || !len.is_finite() {
        return none(if len < STUB { "short" } else { "covered" });
    }
    let own = super::own(&i.wall);
    let mut s = Studs {
        i,
        timber,
        w,
        base,
        tops: tops(i, from, to),
        plates,
        out: Laid::new(Framed::Wall, i.wall.id),
        full: Vec::new(),
        passed: Vec::new(),
        notes: Vec::new(),
        round: Vec::new(),
    };
    let asked = own.and_then(|f| f.stud.as_ref());
    if let Some(size) = asked.filter(|a| a.depth > i.stud.depth + 1e-9) {
        s.note(None, format!("its studs are {}: {size} does not fit in it", i.stud));
    }
    if i.alone {
        s.note(None, "its studs do not run on: no wall of the same length and thickness stands on it".to_string());
    }
    for id in &i.runs.through {
        s.note(None, format!("{} runs through it: its frame is not cut for that", wall_label(*id)));
    }
    let openings = opening::rough(i);
    for run in &runs {
        s.run(*run, &openings);
    }
    s.upper_plate(&runs);
    WallFrame { members: s.out.done(), notes: s.notes, round: s.round, bare: None }
}

impl Studs<'_> {
    /// The frame between two walls that run through this one, or its ends.
    fn run(&mut self, run: (f64, f64), openings: &[opening::Rough]) {
        let (i, w, base) = (self.i, self.w, self.base);
        let here: Vec<_> = openings.iter().filter_map(|o| o.within(run)).collect();
        // Under a sill too low for a plate the foot is open.
        let open = here.iter().filter(|o| o.sill < base + w - 1e-6);
        let doors: Vec<Patch> = open.map(|o| Patch::new(o.u.0, o.u.1, base - 1.0, base + 1.0)).collect();
        self.plates(run, &doors);
        opening::frame(self, &here, run);
        let corners = [i.runs.corners[0] && run.0 <= i.runs.from, i.runs.corners[1] && run.1 >= i.runs.to];
        for (u, corner) in [(run.0, corners[0]), (run.1 - w, corners[1])] {
            self.stud(if corner { MemberRole::Corner } else { MemberRole::Stud }, u, run);
        }
        i.runs.joints.iter().for_each(|j| self.joint(j, run));
        self.close_corners(run, corners);
        for u in self.peaks() {
            self.stud(MemberRole::Stud, u - w / 2.0, run);
        }
        for u in self.steps() {
            // Both ends of the plates have one under them; what stands across the step goes under the lower ones.
            for (at, out) in [(u - w, -1.0), (u, 1.0)] {
                let across = self.full.iter().any(|s| s.0 < u - 1e-6 && s.1 > u + 1e-6);
                self.stud(MemberRole::Stud, if across { self.beside(at, out) } else { at }, run);
            }
        }
        for mid in self.layout() {
            let u = (mid - w / 2.0 - SQUEEZED, mid + w / 2.0 + SQUEEZED);
            if self.full.iter().all(|(c, d)| u.1 <= c + 1e-6 || u.0 >= d - 1e-6) {
                self.stud(MemberRole::Stud, mid - w / 2.0, run);
            }
        }
        if super::own(&i.wall).and_then(|f| f.blocking) == Some(true) {
            self.blocking(run);
        }
    }

    /// Between the two studs of a corner stands none of the layout.
    fn close_corners(&mut self, run: (f64, f64), corners: [bool; 2]) {
        let i = self.i;
        for (at_end, _) in [false, true].into_iter().zip(corners).filter(|(_, is)| *is) {
            let joints = i.runs.joints.iter().filter(|j| j.corner == Some(at_end));
            for j in joints {
                let u = if at_end { (j.from.max(run.0), run.1) } else { (run.0, j.to.min(run.1)) };
                self.pass(u);
            }
        }
    }
}
