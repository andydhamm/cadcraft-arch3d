//! The frame of a wall: studs on their layout between a foot plate and the top plates, the studs where walls meet, and
//! blocking. What goes round an opening is in `opening`.

use cadcraft_doc::arch::{ArchId, LumberSize, Opening, Wall};
use cadcraft_geom::Vec2;

use super::meet::{Joint, Runs};
use super::member::{Framed, Laid, Member, MemberRole, Note, Place};
use super::{MOST, Timber, opening};
use crate::boards::{Board, Patch};

/// How far a stud that another wall is fixed to reaches behind that wall (m).
const LAP: f64 = 0.012;
/// The distance between the short pieces of a ladder (m).
const RUNGS: f64 = 0.6;
/// The least space between two studs that gets blocking (m).
const LEAST_BAY: f64 = 0.05;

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
    pub runs: Runs,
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
    // Past its ends the wall's top goes on down with the roof, never up.
    if from < first.u.0 - 1e-6 {
        out.push(Top { u: (from, first.u.0), z: (first.z.0.min(first.at(from)), first.z.0) });
    }
    out.extend(line);
    if to > last.u.1 + 1e-6 {
        out.push(Top { u: (last.u.1, to), z: (last.z.1, last.z.1.min(last.at(to))) });
    }
    let clipped = out.into_iter().filter_map(|t| {
        let u = (t.u.0.max(from), t.u.1.min(to));
        (u.1 - u.0 > 1e-6).then(|| Top { u, z: (t.at(u.0), t.at(u.1)) })
    });
    clipped.collect()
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
}

impl Studs<'_> {
    /// The underside of the top plates at `u`; the lower one where two slopes meet.
    pub fn under(&self, u: f64) -> f64 {
        let plates = |t: &Top| f64::from(self.plates) * self.w * t.slope().hypot(1.0);
        let on = self.tops.iter().filter(|t| u >= t.u.0 - 1e-6 && u <= t.u.1 + 1e-6);
        on.map(|t| t.at(u) - plates(t)).fold(f64::INFINITY, f64::min)
    }

    /// The least height under the top plates from `a` to `b`.
    pub fn lowest(&self, a: f64, b: f64) -> f64 {
        let bends = self.tops.iter().flat_map(|t| [t.u.0, t.u.1]).filter(|u| *u > a && *u < b);
        bends.chain([a, b]).map(|u| self.under(u)).fold(f64::INFINITY, f64::min)
    }

    /// How high an upright from `a` to `b` goes under the plates, at both its sides: cut to one slope, or level
    /// where the plates bend over it.
    pub fn cut(&self, (a, b): (f64, f64)) -> (f64, f64) {
        if self.tops.iter().any(|t| a >= t.u.0 - 1e-6 && b <= t.u.1 + 1e-6) {
            return (self.under(a), self.under(b));
        }
        let least = self.lowest(a, b);
        (least, least)
    }

    /// The middles of the studs of the wall's own layout: measured from the start of its frame.
    pub fn layout(&self) -> impl Iterator<Item = f64> + use<> {
        let step = super::own(&self.i.wall).and_then(|f| f.stud_spacing).unwrap_or(self.timber.layout.stud_spacing);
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
        let ring = vec![at(p.u.0, v0), at(p.u.1, v0), at(p.u.1, v1), at(p.u.0, v1)];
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
        self.piece(part, Piece { u, across: self.i.across, foot: (foot, foot), head, size: self.i.stud.clone(), upright: true });
    }

    /// A level piece of stud lumber lying flat on `foot`.
    pub fn flat(&mut self, part: (MemberRole, Place), u: (f64, f64), foot: f64) {
        let head = foot + self.w;
        let size = self.i.stud.clone();
        self.piece(part, Piece { u, across: self.i.across, foot: (foot, foot), head: (head, head), size, upright: false });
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

    /// The plates over and under `run`; the one at the foot is open at `doors`.
    fn plates(&mut self, run: (f64, f64), doors: &[Patch]) {
        for t in self.tops.clone() {
            let u = (t.u.0.max(run.0), t.u.1.min(run.1));
            let thick = self.w * t.slope().hypot(1.0);
            for k in (0..self.plates).rev() {
                let z = |u: f64, k: u32| t.at(u) - f64::from(k) * thick;
                let (foot, head) = ((z(u.0, k + 1), z(u.1, k + 1)), (z(u.0, k), z(u.1, k)));
                let size = self.i.stud.clone();
                self.piece((MemberRole::Plate, along(u)), Piece { u, across: self.i.across, foot, head, size, upright: false });
            }
        }
        for p in Patch::new(run.0, run.1, self.base, self.base + self.w).minus(doors) {
            self.flat((MemberRole::Plate, along((p.u0, p.u1))), (p.u0, p.u1), self.base);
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
pub(super) struct Piece {
    pub u: (f64, f64),
    /// Its two sides, left of the wall's line.
    pub across: (f64, f64),
    pub foot: (f64, f64),
    pub head: (f64, f64),
    pub size: LumberSize,
    pub upright: bool,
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

/// The frame of the wall of `i`, and what there is to say about it.
pub(super) fn lay(i: &WallIn, timber: &Timber) -> (Vec<Member>, Vec<Note>) {
    let (base, top) = i.span;
    let w = i.stud.width;
    let (from, to) = (i.runs.from, i.runs.to);
    if !(to - from > 4.0 * w && top - base > 0.3 && i.wall.start.dist(i.wall.end).is_finite()) {
        return Default::default();
    }
    let own = super::own(&i.wall);
    let mut s = Studs {
        i,
        timber,
        w,
        base,
        tops: tops(i, from, to),
        plates: own.and_then(|f| f.top_plates).unwrap_or(2),
        out: Laid::new(Framed::Wall, i.wall.id),
        full: Vec::new(),
        passed: Vec::new(),
        notes: Vec::new(),
    };
    let asked = own.and_then(|f| f.stud.as_ref());
    if let Some(size) = asked.filter(|a| a.depth > i.stud.depth + 1e-9) {
        s.note(None, format!("its studs are {}: {size} does not fit in it", i.stud));
    }
    let openings = opening::rough(i);
    for run in pieces(from, to, &i.runs.cuts).into_iter().filter(|r| r.1 - r.0 > 4.0 * w) {
        let here: Vec<_> = openings.iter().filter_map(|o| o.within(run)).collect();
        // Under a sill too low for a plate the foot is open.
        let open = here.iter().filter(|o| o.sill < base + w - 1e-6);
        let doors: Vec<Patch> = open.map(|o| Patch::new(o.u.0, o.u.1, base - 1.0, base + 1.0)).collect();
        s.plates(run, &doors);
        opening::frame(&mut s, &here, run);
        for (u, corner) in [(run.0, i.runs.corners[0] && run.0 <= from), (run.1 - w, i.runs.corners[1] && run.1 >= to)] {
            s.stud(if corner { MemberRole::Corner } else { MemberRole::Stud }, u, run);
        }
        i.runs.joints.iter().for_each(|j| s.joint(j, run));
        for mid in s.layout() {
            s.stud(MemberRole::Stud, mid - w / 2.0, run);
        }
        if own.and_then(|f| f.blocking) == Some(true) {
            s.blocking(run);
        }
    }
    (s.out.done(), s.notes)
}
