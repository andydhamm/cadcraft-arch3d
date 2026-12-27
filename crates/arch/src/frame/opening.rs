//! What goes round the openings of a wall: studs of full height and trimmers beside them, a header, a sill, and short
//! studs over and under.

use std::cmp::Ordering;

use cadcraft_doc::arch::{ArchId, HeaderKind, HeaderSide, LumberSize, Opening, OpeningFraming, OpeningKind, OpeningTop};
use cadcraft_geom::Vec2;

use super::member::{Around, MemberRole, Place};
use super::wall::{Piece, Studs, WallIn};

/// The least height of a short stud, and the least width of a filler (m).
const LEAST: f64 = 0.02;
const LEAST_FILLER: f64 = 0.005;

/// The hole an opening makes in its wall, along the wall and by its height.
#[derive(Clone, Debug)]
pub(super) struct Rough<'a> {
    o: &'a Opening,
    pub u: (f64, f64),
    pub sill: f64,
    /// Its highest place.
    head: f64,
    /// Its top from left to right where that follows the roof.
    raked: Option<Vec<Vec2>>,
}

impl Rough<'_> {
    /// The part of it in `run`, when more than a sliver is.
    pub fn within(&self, run: (f64, f64)) -> Option<Self> {
        let u = (self.u.0.max(run.0), self.u.1.min(run.1));
        (u.1 - u.0 > LEAST).then(|| Rough { u, ..self.clone() })
    }

    fn own(&self) -> Option<&OpeningFraming> {
        self.o.framing.as_deref().filter(|f| f.check().is_ok())
    }

    fn covers(&self, other: &Self) -> bool {
        self.u.0 < other.u.1 - 1e-6 && other.u.0 < self.u.1 - 1e-6
    }
}

/// The holes in the wall of `i` from left to right.
pub(super) fn rough(i: &WallIn) -> Vec<Rough<'_>> {
    let one = |o: &'_ Opening| {
        let line = crate::opening_top::rough_outline(o, o.sill, i.roof_top.as_deref());
        let line = line.or_else(|| crate::opening_top::rough_outline(&Opening { top: OpeningTop::Square, ..o.clone() }, o.sill, None))?;
        let ends = |at: fn(&Vec2) -> f64| line.iter().map(at).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        let (u, v) = (ends(|p| p.x), ends(|p| p.y));
        let raked = (o.top == OpeningTop::Roof).then(|| {
            let mut top: Vec<Vec2> = line.iter().skip(2).map(|p| Vec2::new(p.x, i.span.0 + p.y)).collect();
            top.reverse();
            top
        });
        Some((u, i.span.0 + v.0, i.span.0 + v.1, raked.filter(|t| t.len() >= 2)))
    };
    let mut out: Vec<Rough> = Vec::with_capacity(i.openings.len());
    for o in &i.openings {
        if let Some((u, sill, head, raked)) = one(o).filter(|(u, sill, head, _)| u.1 > u.0 && head > sill && *head > i.span.0 && *sill < i.span.1) {
            out.push(Rough { o, u, sill, head, raked });
        }
    }
    out.sort_by(|a, b| a.u.0.total_cmp(&b.u.0).then(a.o.id.cmp(&b.o.id)));
    out
}

/// Openings one header goes over: a single one, or several with no room between them for the studs of both.
struct Group<'a> {
    list: Vec<Rough<'a>>,
    u: (f64, f64),
}

impl Group<'_> {
    /// The one that says how it is framed: the highest, then the widest.
    fn lead(&self) -> &Rough<'_> {
        let better = |a: &&Rough, b: &&Rough| {
            let by = |a: f64, b: f64| if (a - b).abs() < 1e-6 { Ordering::Equal } else { a.total_cmp(&b) };
            by(a.head, b.head).then(by(a.o.width, b.o.width)).then(b.o.id.cmp(&a.o.id))
        };
        self.list.iter().max_by(better).unwrap_or(&self.list[0])
    }

    /// Trimmers and studs of full height wanted on each side of it.
    fn wants(&self) -> (usize, usize) {
        let own = self.lead().own();
        let count = |n: Option<u32>| n.unwrap_or(1) as usize;
        (count(own.and_then(|f| f.trimmers)), count(own.and_then(|f| f.king_studs)))
    }
}

fn groups<'a>(here: &[Rough<'a>], w: f64) -> Vec<Group<'a>> {
    let mut out: Vec<Group> = Vec::new();
    for r in here {
        match out.last_mut().filter(|g| r.u.0 - g.u.1 < 2.0 * w - 1e-6) {
            Some(g) => {
                g.u.1 = g.u.1.max(r.u.1);
                g.list.push(r.clone());
            }
            None => out.push(Group { list: vec![r.clone()], u: r.u }),
        }
    }
    out
}

/// What stands on one side of a group, by the distance from it to the near edge of each piece.
#[derive(Clone, Debug, Default)]
struct Beside {
    trimmers: Vec<f64>,
    kings: Vec<f64>,
    /// How far the header goes on over the trimmers.
    header: f64,
    /// Whether no stud of full height stands at the end of the header.
    lonely: bool,
}

/// `n` pieces side by side, the first `from` away.
fn row(n: usize, from: f64, w: f64) -> Vec<f64> {
    (0..n).map(|k| from + k as f64 * w).collect()
}

fn that_fit(room: f64, w: f64) -> usize {
    ((room + 1e-6) / w).floor().max(0.0) as usize
}

/// The studs in the space `room` between a group and the end of the wall's frame.
fn beside_an_end(room: f64, (trimmers, kings): (usize, usize), w: f64) -> Beside {
    let fits = that_fit(room, w);
    let t = trimmers.min(fits);
    let k = kings.min(fits - t);
    let left = (room - (t + k) as f64 * w).max(0.0);
    let edge = t as f64 * w;
    // Where nothing more fits, what is outermost goes on to the very end.
    let push = if left < w { left } else { 0.0 };
    Beside { trimmers: row(t, 0.0, w), kings: row(k, edge + push, w), header: edge + push, lonely: k == 0 }
}

/// The studs in the space `room` between two groups. Where not all of them fit, the studs of full height that do
/// stand in the middle, for both.
fn beside_each_other(room: f64, left: (usize, usize), right: (usize, usize), w: f64) -> [Beside; 2] {
    let fits = that_fit(room, w);
    let edge = |t: usize| t as f64 * w;
    let of = |(t, k): (usize, usize)| Beside { trimmers: row(t, 0.0, w), kings: row(k, edge(t), w), header: edge(t), lonely: k == 0 };
    if left.0 + left.1 + right.0 + right.1 <= fits {
        return [of(left), of(right)];
    }
    let few = left.0 + right.0 > fits;
    let trimmers = [left.0, right.0].map(|t| if few { t.min(fits / 2) } else { t });
    let kings = (fits - trimmers[0] - trimmers[1]).min(left.1 + right.1);
    let spare = (room - edge(trimmers[0] + trimmers[1] + kings)) / 2.0;
    let [mut a, b] = trimmers.map(|t| Beside { header: edge(t) + spare, lonely: kings == 0, ..of((t, 0)) });
    a.kings = row(kings, a.header, w);
    [a, b]
}

/// Everything round the openings `here` of the stretch `run` of a wall.
pub(super) fn frame(s: &mut Studs, here: &[Rough], run: (f64, f64)) {
    let w = s.w;
    let groups = groups(here, w);
    let mut left = groups.first().map(|g| beside_an_end(g.u.0 - run.0, g.wants(), w)).unwrap_or_default();
    for (k, g) in groups.iter().enumerate() {
        let (right, next) = match groups.get(k + 1) {
            Some(n) => {
                let [a, b] = beside_each_other(n.u.0 - g.u.1, g.wants(), n.wants(), w);
                (a, b)
            }
            None => (beside_an_end(run.1 - g.u.1, g.wants(), w), Beside::default()),
        };
        group(s, g, &left, &right);
        left = next;
    }
}

fn group(s: &mut Studs, g: &Group, left: &Beside, right: &Beside) {
    let w = s.w;
    let lead = g.lead();
    let ends = (g.u.0 - left.header, g.u.1 + right.header);
    if left.trimmers.is_empty() || right.trimmers.is_empty() {
        let (asked, _) = g.wants();
        if asked > 0 {
            s.note(Some(lead.o.id), "there is no room for a trimmer on each side of it".into());
        }
    }
    let out = |b: &Beside| b.kings.last().map_or(b.header, |d| d + w).max(b.trimmers.len() as f64 * w);
    left.kings.iter().for_each(|d| s.stand(MemberRole::King, g.u.0 - d - w));
    right.kings.iter().for_each(|d| s.stand(MemberRole::King, g.u.1 + d));
    s.pass((g.u.0 - out(left), g.u.1 + out(right)));
    let trimmers = left.trimmers.iter().map(|d| (g.u.0 - d - w, Around::Left)).chain(right.trimmers.iter().map(|d| (g.u.1 + d, Around::Right)));
    let trimmers: Vec<(f64, Around)> = trimmers.collect();
    let head = head(s, g, ends);
    let foot = s.base + w;
    for (u, side) in trimmers {
        let top = head.under((u, u + w), s);
        s.upright((MemberRole::Trimmer, Place::Opening(lead.o.id, side)), u, foot, top);
    }
    // One stud carries the header between two openings with only that much room.
    for pair in g.list.windows(2) {
        let gap = (pair[0].u.1, pair[1].u.0);
        if gap.1 - gap.0 >= w - 1e-6 {
            let u = (gap.0 + gap.1 - w) / 2.0;
            let top = head.under((u, u + w), s);
            s.upright((MemberRole::Trimmer, Place::Opening(pair[1].o.id, Around::Left)), u, foot, top);
        }
    }
    let over = Place::Opening(lead.o.id, Around::Over);
    if let Some(level) = head.top {
        // Without a stud of full height beside it the header carries the end of the plates too.
        let lonely = [(left, ends.0), (right, ends.1 - w)].into_iter().filter(|(b, _)| b.lonely).map(|(_, u)| u);
        let on_layout = s.layout().map(|m| m - w / 2.0).filter(|u| *u >= ends.0 + w && u + w <= ends.1 - w);
        for u in lonely.chain(on_layout).collect::<Vec<_>>() {
            let top = s.cut((u, u + w));
            if top.0.min(top.1) - level > LEAST {
                s.upright((MemberRole::Cripple, over), u, level, top);
            }
        }
    }
    for r in &g.list {
        above(s, g, r, head.foot);
        below(s, g, r);
    }
}

/// The underside of a group's header, level or along the roof, and its top where that is level.
struct Head {
    foot: f64,
    raked: Option<Vec<Vec2>>,
    top: Option<f64>,
}

impl Head {
    /// How high a trimmer over `u` goes at its two sides.
    fn under(&self, u: (f64, f64), s: &Studs) -> (f64, f64) {
        let plates = s.cut(u);
        match self.raked.as_deref() {
            // Straight on past the opening, but never into the plates.
            Some([first, .., last]) => {
                let line = self.raked.as_deref().unwrap_or_default();
                let mid = ((u.0 + u.1) / 2.0).clamp(first.x + 1e-6, last.x - 1e-6);
                let part = line.windows(2).find(|p| mid <= p[1].x && p[1].x > p[0].x);
                let at = |v: f64| part.map_or(first.y, |p| p[0].y + (p[1].y - p[0].y) * (v - p[0].x) / (p[1].x - p[0].x));
                (at(u.0).min(plates.0), at(u.1).min(plates.1))
            }
            _ => (self.foot.min(plates.0), self.foot.min(plates.1)),
        }
    }
}

/// The header over `g`, from one to the other of `ends`.
fn head(s: &mut Studs, g: &Group, ends: (f64, f64)) -> Head {
    let lead = g.lead();
    if let Some(line) = lead.raked.clone().filter(|_| g.list.len() == 1) {
        raked_header(s, lead, &line, ends);
        return Head { foot: lead.head, raked: Some(line), top: None };
    }
    let foot = lead.head;
    let room = s.lowest(ends.0, ends.1) - foot;
    let id = lead.o.id;
    if room < -1e-6 {
        s.note(Some(id), "it reaches into the plates over it and has no header".into());
        return Head { foot, raked: None, top: None };
    }
    // The widest stretch without a stud under it.
    let mut open: Vec<(f64, f64)> = Vec::new();
    for r in &g.list {
        match open.last_mut().filter(|o| r.u.0 - o.1 < s.w - 1e-6) {
            Some(o) => o.1 = o.1.max(r.u.1),
            None => open.push(r.u),
        }
    }
    let widest = open.iter().map(|o| o.1 - o.0).fold(0.0, f64::max);
    let own = lead.own().cloned().unwrap_or_default();
    let wall = &s.i.wall;
    let carries = super::own(wall).and_then(|f| f.bearing).unwrap_or(wall.exterior) && lead.o.kind != OpeningKind::Niche;
    let kind = own.header_kind.unwrap_or(if carries { HeaderKind::OnEdge } else { HeaderKind::Flat });
    let part = (MemberRole::Header, Place::Opening(id, Around::Over));
    let top = match kind {
        HeaderKind::OnEdge => {
            // The bands go by the size of the door or window, not of the hole for it.
            let usual = s.timber.standard.header(widest - (lead.u.1 - lead.u.0 - lead.o.width).max(0.0));
            on_edge(s, part, (ends, foot, room), &own, usual)
        }
        HeaderKind::Flat => None,
    };
    let top = top.or_else(|| flat_header(s, part, (ends, foot, room), &own, kind));
    if top.is_none() {
        s.note(Some(id), "there is no room for a header over it".into());
    }
    // Without a header the plates are what is over it.
    Head { foot, raked: None, top }
}

/// Boards on edge side by side over `ends` from `foot` up, with a filler where the wall's studs are deeper; the
/// height they reach, or `None` when none fits.
fn on_edge(s: &mut Studs, part: (MemberRole, Place), at: ((f64, f64), f64, f64), own: &OpeningFraming, usual: LumberSize) -> Option<f64> {
    let (u, foot, room) = at;
    let (lo, hi) = s.i.across;
    let deep = hi - lo;
    let plies = own.header_plies.unwrap_or(usual.plies);
    let asked = LumberSize { plies, ..own.header.clone().unwrap_or(usual) };
    let size = asked.fitting(s.timber.standard, room).filter(|z| z.width <= deep + 1e-6)?;
    let plies = plies.min(((deep + 1e-6) / size.width) as u32).max(1);
    if (size.depth - asked.depth).abs() > 1e-9 || plies != asked.plies {
        s.note(opening_of(part.1), format!("its header is {plies}-ply {size}: {}-ply {asked} does not fit over it", asked.plies));
    }
    let size = LumberSize { plies: 1, ..size };
    let rest = deep - f64::from(plies) * size.width;
    // From the outer face inwards.
    let side = own.header_side.unwrap_or(HeaderSide::Outside);
    let before = match side {
        HeaderSide::Outside => 0.0,
        HeaderSide::Inside => rest,
        HeaderSide::Middle => rest / 2.0,
    };
    let out = s.i.outside_right;
    let strip = |from: f64, to: f64| if out { (lo + from, lo + to) } else { (hi - to, hi - from) };
    let (foot, head) = ((foot, foot), (foot + size.depth, foot + size.depth));
    for k in 0..plies {
        let from = before + f64::from(k) * size.width;
        s.piece(part, Piece { u, across: strip(from, from + size.width), foot, head, size: size.clone(), upright: false });
    }
    let after = before + f64::from(plies) * size.width;
    for (from, to) in [(0.0, before), (after, deep)].into_iter().filter(|(a, b)| b - a > LEAST_FILLER) {
        let filler = LumberSize::new(to - from, size.depth);
        s.piece((MemberRole::Filler, part.1), Piece { u, across: strip(from, to), foot, head, size: filler, upright: false });
    }
    Some(head.0)
}

/// Boards lying flat on one another over `ends`; the height they reach.
fn flat_header(s: &mut Studs, part: (MemberRole, Place), at: ((f64, f64), f64, f64), own: &OpeningFraming, kind: HeaderKind) -> Option<f64> {
    let (u, foot, room) = at;
    let stud = s.i.stud.clone();
    let (lo, hi) = s.i.across;
    // A size asked for on edge says nothing about a flat board.
    let asked = own.header.clone().filter(|_| kind == HeaderKind::Flat);
    let size = asked.clone().filter(|z| z.depth <= hi - lo + 1e-6).unwrap_or(stud);
    if kind == HeaderKind::OnEdge && room >= size.width - 1e-6 {
        s.note(opening_of(part.1), format!("its header is a flat {size}: no board on edge fits over it"));
    }
    if let Some(asked) = asked.filter(|a| *a != size) {
        s.note(opening_of(part.1), format!("its header is {size}: {asked} does not fit flat in the wall"));
    }
    let plies = if kind == HeaderKind::Flat { own.header_plies.unwrap_or(1) } else { 1 };
    let fits = plies.min(((room + 1e-6) / size.width).max(0.0) as u32);
    let spare = hi - lo - size.depth;
    let from_outside = match own.header_side.unwrap_or(HeaderSide::Outside) {
        HeaderSide::Outside => 0.0,
        HeaderSide::Inside => spare,
        HeaderSide::Middle => spare / 2.0,
    };
    let lo = if s.i.outside_right { lo + from_outside } else { hi - from_outside - size.depth };
    for k in 0..fits {
        let z = foot + f64::from(k) * size.width;
        let (foot, head) = ((z, z), (z + size.width, z + size.width));
        s.piece(part, Piece { u, across: (lo, lo + size.depth), foot, head, size: size.clone(), upright: false });
    }
    (fits > 0).then_some(foot + f64::from(fits) * size.width)
}

/// A board along the top of an opening that follows the roof, where there is room for one under the plates.
fn raked_header(s: &mut Studs, r: &Rough, line: &[Vec2], ends: (f64, f64)) {
    let (w, last) = (s.w, line.len() - 1);
    let mut parts = Vec::new();
    for (k, p) in line.windows(2).enumerate().filter(|(_, p)| p[1].x - p[0].x > 1e-6) {
        let slope = (p[1].y - p[0].y) / (p[1].x - p[0].x);
        let u = (if k == 0 { ends.0 } else { p[0].x }, if k + 1 == last { ends.1 } else { p[1].x });
        let at = |u: f64| p[0].y + slope * (u - p[0].x);
        parts.push((u, (at(u.0), at(u.1)), w * slope.hypot(1.0)));
    }
    let fits = parts.iter().all(|(u, foot, thick)| s.under(u.0) - foot.0 >= thick - 1e-6 && s.under(u.1) - foot.1 >= thick - 1e-6);
    if !fits {
        return s.note(Some(r.o.id), "it follows the roof and has no header: the plates are right over it".into());
    }
    for (u, foot, thick) in parts {
        let head = (foot.0 + thick, foot.1 + thick);
        let (size, across) = (s.i.stud.clone(), s.i.across);
        s.piece((MemberRole::Header, Place::Opening(r.o.id, Around::Over)), Piece { u, across, foot, head, size, upright: false });
    }
}

fn opening_of(place: Place) -> Option<ArchId> {
    match place {
        Place::Opening(id, _) => Some(id),
        _ => None,
    }
}

/// Over an opening lower than its group's header at `head`: a board along its top, with short studs up to the header
/// or to the sill of what is above it.
fn above(s: &mut Studs, g: &Group, r: &Rough, head: f64) {
    let w = s.w;
    let ceiling = g.list.iter().filter(|q| q.covers(r) && q.sill >= r.head - 1e-6).map(|q| q.sill).fold(f64::INFINITY, f64::min);
    // The sill of the upper opening takes the last board's thickness.
    let top = if ceiling.is_finite() { ceiling - w } else { head };
    let place = Place::Opening(r.o.id, Around::Over);
    if top - r.head < w - 1e-6 {
        return;
    }
    s.flat((MemberRole::Header, place), r.u, r.head);
    if top - r.head - w > LEAST {
        shorts(s, place, r.u, (r.head + w, top));
    }
}

/// Under an opening: its sill, with short studs down to the foot plate, beside what is below it.
fn below(s: &mut Studs, g: &Group, r: &Rough) {
    let w = s.w;
    let place = Place::Opening(r.o.id, Around::Under);
    let lower: Vec<&Rough> = g.list.iter().filter(|q| q.covers(r) && q.head <= r.sill + 1e-6).collect();
    let low = lower.iter().map(|q| q.head).fold(s.base + w, f64::max);
    if r.sill - low < w - 1e-6 {
        return;
    }
    s.flat((MemberRole::Sill, place), r.u, r.sill - w);
    let mut at = r.u.0;
    for q in &lower {
        shorts(s, place, (at, q.u.0), (s.base + w, r.sill - w));
        at = at.max(q.u.1);
    }
    shorts(s, place, (at, r.u.1), (s.base + w, r.sill - w));
}

/// Short studs from `z.0` to `z.1` at both ends of `u` and on the wall's layout between them.
fn shorts(s: &mut Studs, place: Place, u: (f64, f64), z: (f64, f64)) {
    let w = s.w;
    if u.1 - u.0 < w - 1e-6 || z.1 - z.0 <= LEAST {
        return;
    }
    let mut at = vec![u.0];
    at.extend(s.layout().map(|m| m - w / 2.0).filter(|m| *m >= u.0 + w && m + w <= u.1 - w));
    if u.1 - u.0 >= 2.0 * w {
        at.push(u.1 - w);
    }
    for u in at {
        s.upright((MemberRole::Cripple, place), u, z.0, (z.1, z.1));
    }
}
