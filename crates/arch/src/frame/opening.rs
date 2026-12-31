//! What goes round the openings of a wall: studs of full height and trimmers beside them, a header, a sill, and short
//! studs over and under.

use std::cmp::Ordering;

use cadcraft_doc::arch::{ArchId, HeaderKind, HeaderSide, LumberSize, Opening, OpeningFraming, OpeningKind, OpeningTop, WallEnd};
use cadcraft_geom::Vec2;

use super::member::{Around, Fitted, MemberRole, Place};
use super::wall::{LEAST_UPRIGHT, Piece, Studs, WallIn};

/// The least width of a hole, and of a filler beside a header (m).
const LEAST: f64 = 0.02;
const LEAST_FILLER: f64 = 0.005;
/// The thinnest strip under a sill (m).
const LEAST_STRIP: f64 = 0.015;
/// What stays free round the frame of a door or a window (m).
const AROUND: f64 = 0.01;
/// The least height for short studs between a header and level plates: in less lie boards (m).
const SHORT_STUDS: f64 = 0.1;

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

/// How much larger than `o` the hole for it is: on each side, where half of each jamb stands past its width, and at
/// its top. Never more than the finished wall leaves open.
fn around(o: &Opening) -> (f64, f64) {
    let most = crate::opening::cut_allowance(o);
    let jamb = if o.frame_width.is_finite() { o.frame_width.max(0.0) / 2.0 } else { 0.0 };
    ((jamb + AROUND).min(most / 2.0), AROUND.min(most))
}

/// The holes in the wall of `i` from left to right.
pub(super) fn rough(i: &WallIn) -> Vec<Rough<'_>> {
    let one = |o: &'_ Opening| {
        let line = crate::opening_top::finished_outline(o, o.sill, i.roof_top.as_deref());
        let line = line.or_else(|| crate::opening_top::finished_outline(&Opening { top: OpeningTop::Square, ..o.clone() }, o.sill, None))?;
        let (side, over) = around(o);
        let ends = |at: fn(&Vec2) -> f64| line.iter().map(at).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        let (u, v) = (ends(|p| p.x), ends(|p| p.y));
        let raked = (o.top == OpeningTop::Roof).then(|| {
            let mut top: Vec<Vec2> = line.iter().skip(2).map(|p| Vec2::new(p.x, i.span.0 + p.y + over)).collect();
            top.reverse();
            // On along the roof to the sides of the hole.
            if top.len() >= 2 {
                let on = |p: Vec2, q: Vec2, u: f64| Vec2::new(u, p.y + (q.y - p.y) / (q.x - p.x) * (u - p.x));
                let last = top.len() - 1;
                let (from, to) = (top[0].x - side, top[last].x + side);
                (top[0], top[last]) = (on(top[0], top[1], from), on(top[last - 1], top[last], to));
            }
            top
        });
        let raked = raked.filter(|t| t.len() >= 2 && t.iter().all(|p| p.is_finite()));
        Some(((u.0 - side, u.1 + side), i.span.0 + v.0, i.span.0 + v.1 + over, raked))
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

    /// The widest stretch without a stud under its header, by the size of its door or window, not of the hole for it.
    fn widest(&self, w: f64) -> f64 {
        let mut open: Vec<(f64, f64)> = Vec::new();
        for r in &self.list {
            match open.last_mut().filter(|o| r.u.0 - o.1 < w - 1e-6) {
                Some(o) => o.1 = o.1.max(r.u.1),
                None => open.push(r.u),
            }
        }
        let lead = self.lead();
        let widest = open.iter().map(|o| o.1 - o.0).fold(0.0, f64::max);
        widest - (lead.u.1 - lead.u.0 - lead.o.width).max(0.0)
    }

    /// How the boards of its header lie.
    fn kind(&self, s: &Studs) -> HeaderKind {
        let lead = self.lead();
        let carries = s.i.bears && lead.o.kind != OpeningKind::Niche;
        lead.own().and_then(|f| f.header_kind).unwrap_or(if carries { HeaderKind::OnEdge } else { HeaderKind::Flat })
    }

    /// Trimmers and studs of full height wanted on each side of it.
    fn wants(&self, s: &Studs) -> (usize, usize) {
        let own = self.lead().own();
        let usual = if self.kind(s) == HeaderKind::OnEdge { s.timber.standard.trimmers(self.widest(s.w)) } else { 1 };
        let count = |n: Option<u32>, usual: u32| n.unwrap_or(usual) as usize;
        (count(own.and_then(|f| f.trimmers), usual), count(own.and_then(|f| f.king_studs), 1))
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
    /// Studs of full height there, also those counted with the next opening.
    full: usize,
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
    Beside { trimmers: row(t, 0.0, w), kings: row(k, edge + push, w), header: edge + push, full: k, lonely: k == 0 }
}

/// The studs in the space `room` between two groups. Where not all of them fit, the studs of full height that do
/// stand in the middle, for both.
fn beside_each_other(room: f64, left: (usize, usize), right: (usize, usize), w: f64) -> [Beside; 2] {
    let fits = that_fit(room, w);
    let edge = |t: usize| t as f64 * w;
    let of = |(t, k): (usize, usize)| Beside { trimmers: row(t, 0.0, w), kings: row(k, edge(t), w), header: edge(t), full: k, lonely: k == 0 };
    if left.0 + left.1 + right.0 + right.1 <= fits {
        return [of(left), of(right)];
    }
    let few = left.0 + right.0 > fits;
    let trimmers = [left.0, right.0].map(|t| if few { t.min(fits / 2) } else { t });
    let kings = (fits - trimmers[0] - trimmers[1]).min(left.1 + right.1);
    let spare = (room - edge(trimmers[0] + trimmers[1] + kings)) / 2.0;
    let [mut a, b] = trimmers.map(|t| Beside { header: edge(t) + spare, full: kings, lonely: kings == 0, ..of((t, 0)) });
    a.kings = row(kings, a.header, w);
    [a, b]
}

/// Everything round the openings `here` of the stretch `run` of a wall.
pub(super) fn frame(s: &mut Studs, here: &[Rough], run: (f64, f64)) {
    let w = s.w;
    let groups = groups(here, w);
    let mut left = groups.first().map(|g| beside_an_end(g.u.0 - run.0, g.wants(s), w)).unwrap_or_default();
    for (k, g) in groups.iter().enumerate() {
        let (right, next) = match groups.get(k + 1) {
            Some(n) => {
                let [a, b] = beside_each_other(n.u.0 - g.u.1, g.wants(s), n.wants(s), w);
                (a, b)
            }
            None => (beside_an_end(run.1 - g.u.1, g.wants(s), w), Beside::default()),
        };
        group(s, g, &left, &right, run);
        left = next;
    }
}

fn group(s: &mut Studs, g: &Group, left: &Beside, right: &Beside, run: (f64, f64)) {
    let w = s.w;
    let lead = g.lead();
    let ends = (g.u.0 - left.header, g.u.1 + right.header);
    // A corner window runs to the corner: no stud, king or trimmer stands in its band there,
    // and its header goes on past the wall's end to the outer face, where the other wall's
    // header meets it. What is calculated for the corner itself is nothing.
    let at_corner = |end: WallEnd, at: f64, run_end: f64| {
        g.list.iter().any(|r| r.o.corner.as_ref().is_some_and(|c| c.end == end)) && (run_end - at).abs() <= w + 1e-6
    };
    let (corner_left, corner_right) = (at_corner(WallEnd::Start, g.u.0, run.0), at_corner(WallEnd::End, g.u.1, run.1));
    let head_ends =
        (if corner_left { ends.0 - s.i.wall.thickness / 2.0 } else { ends.0 }, if corner_right { ends.1 + s.i.wall.thickness / 2.0 } else { ends.1 });
    let (trimmers, kings) = (left.trimmers.len().min(right.trimmers.len()), left.full.min(right.full));
    let (wanted, full) = g.wants(s);
    if corner_left || corner_right {
        s.note(Some(lead.o.id), "the corner has no post: nothing here is calculated".into());
    } else if trimmers == 0 && wanted > 0 {
        s.note(Some(lead.o.id), "there is no room for a trimmer on each side of it".into());
    } else if trimmers < wanted || (kings < full && lead.own().is_some_and(|f| f.king_studs.is_some())) {
        let text = format!("there is only room for {trimmers} of {wanted} trimmers and {kings} of {full} studs of full height on one side of it");
        s.note(Some(lead.o.id), text);
    }
    let fitted = |r: &Rough, header| Fitted { opening: r.o.id, header, trimmers: trimmers as u32, king_studs: kings as u32, ..Default::default() };
    let out = |b: &Beside| b.kings.last().map_or(b.header, |d| d + w).max(b.trimmers.len() as f64 * w);
    left.kings.iter().for_each(|d| s.stand(MemberRole::King, g.u.0 - d - w));
    right.kings.iter().for_each(|d| s.stand(MemberRole::King, g.u.1 + d));
    s.pass((g.u.0 - out(left), g.u.1 + out(right)));
    let trimmers = left.trimmers.iter().map(|d| (g.u.0 - d - w, Around::Left)).chain(right.trimmers.iter().map(|d| (g.u.1 + d, Around::Right)));
    let trimmers: Vec<(f64, Around)> = trimmers.collect();
    let head = head(s, g, head_ends);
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
        for u in shorts_over(s, lonely.collect(), ends) {
            let top = s.cut((u, u + w));
            if top.0.max(top.1) - level >= LEAST_UPRIGHT {
                s.upright((MemberRole::Cripple, over), u, level, top);
            }
        }
    }
    for r in &g.list {
        let own = above(s, g, r, head.foot).then(|| (s.i.stud.clone(), HeaderKind::Flat));
        let header = own.or_else(|| head.header.clone());
        s.round.push(fitted(r, header));
        below(s, g, r);
    }
}

/// Where short studs stand over a header between `ends`: at `first`, under a peak, on both sides of a step and on the
/// wall's layout.
fn shorts_over(s: &Studs, first: Vec<f64>, ends: (f64, f64)) -> Vec<f64> {
    let w = s.w;
    let mut out = first;
    let steps = s.steps().into_iter().flat_map(|u| [u - w / 2.0, u + w / 2.0]);
    let mids = s.peaks().into_iter().chain(steps).chain(s.layout());
    for u in mids.map(|m| m - w / 2.0).filter(|u| *u >= ends.0 + w && u + w <= ends.1 - w) {
        if out.iter().all(|o| (o - u).abs() >= w - 1e-6) {
            out.push(u);
        }
    }
    out
}

/// The underside of a group's header, level or along the roof, and its top where that is level.
#[derive(Default)]
struct Head {
    foot: f64,
    raked: Option<Vec<Vec2>>,
    top: Option<f64>,
    /// Its boards, side by side or on one another, and how they lie.
    header: Option<(LumberSize, HeaderKind)>,
}

impl Head {
    /// How high a trimmer over `u` goes at its two sides.
    fn under(&self, u: (f64, f64), s: &Studs) -> (f64, f64) {
        let plates = s.cut(u);
        if self.header.is_none() {
            return plates;
        }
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

/// How much higher than the opening a header goes when `rest` is left over it, and the flat boards between it and the
/// plates: nothing stays open that is too low for short studs.
fn settle(rest: f64, w: f64, level: bool) -> (f64, u32) {
    if level && rest < SHORT_STUDS {
        let boards = ((rest + 1e-6) / w).max(0.0) as u32;
        return ((rest - f64::from(boards) * w).max(0.0), boards);
    }
    // Under a slope the wedge over the header stays open where it is low.
    (if rest < LEAST_UPRIGHT { rest.max(0.0) } else { 0.0 }, 0)
}

/// Where a header goes: from one to the other of its ends, over what height, and with how much room up to the plates.
#[derive(Clone, Copy)]
struct Over {
    u: (f64, f64),
    foot: f64,
    room: f64,
    level: bool,
}

/// The header over `g`, from one to the other of `ends`.
fn head(s: &mut Studs, g: &Group, ends: (f64, f64)) -> Head {
    let lead = g.lead();
    if let Some(line) = lead.raked.clone().filter(|_| g.list.len() == 1) {
        return raked_header(s, lead, line, ends);
    }
    let under = s.lowest(ends.0, ends.1);
    let at = Over { u: ends, foot: lead.head, room: under - lead.head, level: s.is_level(ends.0, ends.1) };
    let id = lead.o.id;
    if at.room < -1e-6 {
        s.note(Some(id), "it reaches into the plates over it and has no header".into());
        return Head { foot: under, ..Default::default() };
    }
    let own = lead.own().cloned().unwrap_or_default();
    let kind = g.kind(s);
    let part = (MemberRole::Header, Place::Opening(id, Around::Over));
    let made = match kind {
        HeaderKind::OnEdge => on_edge(s, part, at, &own, s.timber.standard.header(g.widest(s.w))),
        HeaderKind::Flat => None,
    };
    let Some(made) = made.or_else(|| flat_header(s, part, at, &own, kind)) else {
        // What stands beside it goes up to the plates.
        s.note(Some(id), "there is no room for a header over it".into());
        return Head { foot: under, ..Default::default() };
    };
    let mut top = made.top;
    for _ in 0..made.boards {
        s.flat((MemberRole::Filler, part.1), ends, top);
        top += s.w;
    }
    Head { foot: made.foot, raked: None, top: Some(top), header: Some(made.header) }
}

/// A header as it was made: its boards, its underside and its top, and the flat boards to go on it.
struct Made {
    header: (LumberSize, HeaderKind),
    foot: f64,
    top: f64,
    boards: u32,
}

fn opening_of(place: Place) -> Option<ArchId> {
    match place {
        Place::Opening(id, _) => Some(id),
        _ => None,
    }
}

/// Boards on edge side by side, with a filler where the wall's studs are deeper; `None` when none fits.
fn on_edge(s: &mut Studs, part: (MemberRole, Place), at: Over, own: &OpeningFraming, usual: LumberSize) -> Option<Made> {
    let (lo, hi) = s.i.across;
    let deep = hi - lo;
    let plies = own.header_plies.unwrap_or(usual.plies);
    let asked = LumberSize { plies, ..own.header.clone().unwrap_or(usual) };
    let size = asked.fitting(s.timber.standard, at.room).filter(|z| z.width <= deep + 1e-6)?;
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
    let (lift, boards) = settle(at.room - size.depth, s.w, at.level);
    let (low, high) = (at.foot + lift, at.foot + lift + size.depth);
    let (u, foot, head) = (at.u, (low, low), (high, high));
    for k in 0..plies {
        let from = before + f64::from(k) * size.width;
        s.piece(part, Piece { u, across: strip(from, from + size.width), foot, head, size: size.clone(), ..Default::default() });
    }
    let after = before + f64::from(plies) * size.width;
    for (from, to) in [(0.0, before), (after, deep)].into_iter().filter(|(a, b)| b - a > LEAST_FILLER) {
        let filler = LumberSize::new(to - from, size.depth);
        s.piece((MemberRole::Filler, part.1), Piece { u, across: strip(from, to), foot, head, size: filler, ..Default::default() });
    }
    Some(Made { header: (LumberSize { plies, ..size }, HeaderKind::OnEdge), foot: low, top: high, boards })
}

/// Boards lying flat on one another; `None` when none fits.
fn flat_header(s: &mut Studs, part: (MemberRole, Place), at: Over, own: &OpeningFraming, kind: HeaderKind) -> Option<Made> {
    let stud = s.i.stud.clone();
    let (lo, hi) = s.i.across;
    // A size asked for on edge says nothing about a flat board.
    let asked = own.header.clone().filter(|_| kind == HeaderKind::Flat);
    let size = asked.clone().filter(|z| z.depth <= hi - lo + 1e-6).unwrap_or(stud);
    if kind == HeaderKind::OnEdge && at.room >= size.width - 1e-6 {
        s.note(opening_of(part.1), format!("its header is a flat {size}: no board on edge fits over it"));
    }
    if let Some(asked) = asked.filter(|a| *a != size) {
        s.note(opening_of(part.1), format!("its header is {size}: {asked} does not fit flat in the wall"));
    }
    let plies = if kind == HeaderKind::Flat { own.header_plies.unwrap_or(1) } else { 1 };
    let fits = plies.min(((at.room + 1e-6) / size.width).max(0.0) as u32);
    if fits == 0 {
        return None;
    }
    let spare = hi - lo - size.depth;
    let from_outside = match own.header_side.unwrap_or(HeaderSide::Outside) {
        HeaderSide::Outside => 0.0,
        HeaderSide::Inside => spare,
        HeaderSide::Middle => spare / 2.0,
    };
    let lo = if s.i.outside_right { lo + from_outside } else { hi - from_outside - size.depth };
    let (lift, boards) = settle(at.room - f64::from(fits) * size.width, s.w, at.level);
    for k in 0..fits {
        let z = at.foot + lift + f64::from(k) * size.width;
        let (foot, head) = ((z, z), (z + size.width, z + size.width));
        s.piece(part, Piece { u: at.u, across: (lo, lo + size.depth), foot, head, size: size.clone(), ..Default::default() });
    }
    let (foot, top) = (at.foot + lift, at.foot + lift + f64::from(fits) * size.width);
    Some(Made { header: (LumberSize { plies: fits, ..size }, HeaderKind::Flat), foot, top, boards })
}

/// A flat board along the top of an opening that follows the roof, with short studs up to the plates where there is
/// room for them.
fn raked_header(s: &mut Studs, r: &Rough, mut line: Vec<Vec2>, ends: (f64, f64)) -> Head {
    let (w, last) = (s.w, line.len() - 1);
    let mut parts = Vec::new();
    for (k, p) in line.windows(2).enumerate().filter(|(_, p)| p[1].x - p[0].x > 1e-6) {
        let slope = (p[1].y - p[0].y) / (p[1].x - p[0].x);
        let u = (if k == 0 { ends.0 } else { p[0].x }, if k + 1 == last { ends.1 } else { p[1].x });
        let at = |u: f64| p[0].y + slope * (u - p[0].x);
        parts.push((u, (at(u.0), at(u.1)), w * slope.hypot(1.0)));
    }
    let left = parts.iter().flat_map(|(u, foot, thick)| [s.under(u.0) - foot.0 - thick, s.under(u.1) - foot.1 - thick]);
    let rest = left.fold(f64::INFINITY, f64::min);
    if !(rest >= -1e-6) {
        s.note(Some(r.o.id), "it follows the roof and has no header: the plates are right over it".into());
        return Head { foot: s.lowest(ends.0, ends.1), ..Default::default() };
    }
    let size = s.i.stud.clone();
    if r.own().is_some_and(|f| f.header.is_some() || f.header_plies.is_some() || f.header_kind == Some(HeaderKind::OnEdge)) {
        s.note(Some(r.o.id), format!("it follows the roof: its header is one flat {size}, whatever is set for it"));
    }
    let (lift, _) = settle(rest, w, false);
    line.iter_mut().for_each(|p| p.y += lift);
    let (over, across) = (Place::Opening(r.o.id, Around::Over), s.i.across);
    for (u, foot, thick) in &parts {
        let foot = (foot.0 + lift, foot.1 + lift);
        let head = (foot.0 + thick, foot.1 + thick);
        s.piece((MemberRole::Header, over), Piece { u: *u, across, foot, head, size: size.clone(), ..Default::default() });
    }
    for u0 in shorts_over(s, Vec::new(), ends) {
        let u = (u0, u0 + w);
        // Not across the bend of the header, where nothing is cut to both slopes.
        let Some((p, foot, thick)) = parts.iter().find(|(p, ..)| p.0 <= u.0 + 1e-6 && u.1 <= p.1 + 1e-6) else { continue };
        let top = |v: f64| foot.0 + lift + thick + (foot.1 - foot.0) / (p.1 - p.0) * (v - p.0);
        let part = Piece { u, across, foot: (top(u.0), top(u.1)), head: s.cut(u), size: size.clone(), upright: true, ..Default::default() };
        if (part.head.0 - part.foot.0).min(part.head.1 - part.foot.1) >= LEAST_UPRIGHT {
            s.piece((MemberRole::Cripple, over), part);
        }
    }
    Head { foot: r.head + lift, raked: Some(line), top: None, header: Some((size, HeaderKind::Flat)) }
}

/// Over an opening lower than its group's header at `head`: a board along its top, with short studs up to the header
/// or to the sill of what is above it. False where the group's header is right over it, as over the highest one, also
/// when that header goes up a little to the plates.
fn above(s: &mut Studs, g: &Group, r: &Rough, head: f64) -> bool {
    let w = s.w;
    let ceiling = g.list.iter().filter(|q| q.covers(r) && q.sill >= r.head - 1e-6).map(|q| q.sill).fold(f64::INFINITY, f64::min);
    // The sill of the upper opening takes the last board's thickness.
    let top = if ceiling.is_finite() { ceiling - w } else { head };
    let place = Place::Opening(r.o.id, Around::Over);
    if top - r.head < w - 1e-6 || r.head > g.lead().head - 1e-6 {
        return false;
    }
    s.flat((MemberRole::Header, place), r.u, r.head);
    shorts(s, place, r.u, (r.head + w, top));
    true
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
    let strip = r.sill - w - low;
    if lower.is_empty() && (LEAST_STRIP..LEAST_UPRIGHT).contains(&strip) {
        // Too low for short studs: a strip of its height.
        let (across, size) = (s.i.across, LumberSize::new(strip, s.i.stud.depth));
        let (foot, head) = ((low, low), (r.sill - w, r.sill - w));
        return s.piece((MemberRole::Filler, place), Piece { u: r.u, across, foot, head, size, ..Default::default() });
    }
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
    if u.1 - u.0 < w - 1e-6 || z.1 - z.0 < LEAST_UPRIGHT {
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
