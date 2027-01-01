//! Changes by hand laid on the frame: the last step of [`super::HouseFrame::make`].
//!
//! The layout is never touched by a change, and no other part of the frame sees one: a joist is still laid where the
//! layout puts it, so nothing follows a moved stud, and a rafter is not cut by one. What a change does is read the
//! members the layout made and rewrite them, one piece at a time.
//!
//! A change that finds no piece to land on changes nothing at all and is reported as asleep, with the id the piece had.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, EditPlace, LumberSize, MemberEdit, PieceRef};
use cadcraft_geom::Vec2;

use super::member::{Edited, Framed, Host, Member, MemberKey, MemberRole, Members, Place, length_of, part_of, part_word, place_of};
use crate::boards::Board;
use crate::panelling::extent;

/// How far a change may be from the piece it lands on when the layout has no spacing for its kind (m).
const REACH: f64 = 0.3;
/// Two places nearer than this are one: ids are written to the millimetre.
const SAME: f64 = 0.0015;

/// A change by hand that found no piece to land on: it did nothing, and nothing else changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Sleeping {
    /// The object the change is on.
    pub on: Host,
    /// The id the piece had.
    pub name: String,
    /// What the change was to do: "changed", "removed" or "added".
    pub change: &'static str,
    /// The change as the object stores it.
    pub edit: MemberEdit,
}

/// What one host's pieces are laid out with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rules {
    /// A wall's start, the way it runs and the way to its inside; `None` for a floor, a ceiling or a roof.
    line: Option<(Vec2, Vec2, Vec2)>,
    /// The distance between the centres of its studs, joists or rafters (m).
    spacing: f64,
}

impl Rules {
    /// Those of a wall from `a` to `b` whose inside is towards `inside`.
    pub(super) fn along(a: Vec2, b: Vec2, inside: Vec2, spacing: f64) -> Rules {
        let dir = (b - a).normalized();
        Rules { line: (dir != Vec2::ZERO).then_some((a, dir, inside)), spacing }
    }

    /// Those of a floor, a ceiling or a roof.
    pub(super) fn across(spacing: f64) -> Rules {
        Rules { line: None, spacing }
    }

    /// How near a piece in the role `role` must be to take a change: half the spacing where such pieces have one.
    fn reach(&self, role: MemberRole) -> f64 {
        let spaced = matches!(role, MemberRole::Stud | MemberRole::Joist | MemberRole::Rafter);
        if spaced && self.spacing.is_finite() && self.spacing > 0.0 { self.spacing / 2.0 + 1e-6 } else { REACH }
    }
}

/// One host's laid-out members, the changes asked for and what came of them.
#[derive(Clone, Debug)]
pub(super) struct Overlay {
    base: Members,
    edits: Vec<MemberEdit>,
    rules: Rules,
    outcome: Outcome,
}

/// What came of the changes of one host.
#[derive(Clone, Debug)]
pub(super) struct Outcome {
    pub members: Members,
    /// For each of them the laid-out piece it came from: the one it copies, for a piece that was added.
    pub source: Vec<usize>,
    /// For each of them the change that made it what it is.
    pub by: Vec<Option<usize>>,
    pub sleeping: Vec<Sleeping>,
}

impl Overlay {
    fn new(host: Host, base: Members, edits: Vec<MemberEdit>, rules: Rules) -> Overlay {
        let outcome = apply(host, &base, &edits, &rules);
        Overlay { base, edits, rules, outcome }
    }

    pub(super) fn members(&self) -> &Members {
        &self.outcome.members
    }

    pub(super) fn source(&self) -> &[usize] {
        &self.outcome.source
    }

    pub(super) fn sleeping(&self) -> &[Sleeping] {
        &self.outcome.sleeping
    }

    /// The members as they were laid out.
    pub(super) fn base(&self) -> &Members {
        &self.base
    }

    /// The change that made the piece `key` what it is.
    pub(super) fn change_on(&self, key: &MemberKey) -> Option<&MemberEdit> {
        let k = self.outcome.members.iter().position(|m| m.key == *key)?;
        self.edits.get((*self.outcome.by.get(k)?)?)
    }
}

/// The overlay of every host with edits, reusing one whose members and edits are the same.
pub(super) fn overlays(
    frame: &super::HouseFrame,
    model: &ArchModel,
    mut prev: BTreeMap<(Framed, ArchId), Overlay>,
) -> BTreeMap<(Framed, ArchId), Overlay> {
    let mut out: BTreeMap<(Framed, ArchId), Overlay> = BTreeMap::new();
    let mut put = |host: (Framed, ArchId), base: Option<&Members>, edits: Vec<MemberEdit>| {
        // Of several objects with one id the first counts.
        if edits.is_empty() || out.contains_key(&host) {
            return;
        }
        let (base, rules) = (base.cloned().unwrap_or_default(), rules_for(frame, model, host));
        let same = |old: &Overlay| old.base == base && old.edits == edits && old.rules == rules;
        let kept = prev.remove(&host).filter(same);
        out.insert(host, kept.unwrap_or_else(|| Overlay::new(Host::new(host.0, host.1), base, edits, rules)));
    };
    for w in &model.walls {
        put((Framed::Wall, w.id), frame.wall(w.id), w.framing.as_deref().map(|f| f.edits.clone()).unwrap_or_default());
    }
    for room in &model.rooms {
        let edits = room.framing.as_deref().map(|f| f.edits.clone()).unwrap_or_default();
        let (ceiling, floor): (Vec<_>, Vec<_>) = edits.into_iter().partition(is_of_a_ceiling);
        put((Framed::Floor, room.id), frame.floor(room.id), floor);
        put((Framed::Ceiling, room.id), frame.ceiling(room.id), ceiling);
    }
    for r in &model.roofs {
        put((Framed::Roof, r.id), frame.roof(r.id), r.framing.as_deref().map(|f| f.edits.clone()).unwrap_or_default());
    }
    out
}

fn rules_for(frame: &super::HouseFrame, model: &ArchModel, (framed, id): (Framed, ArchId)) -> Rules {
    match framed {
        Framed::Wall => {
            let (Some(w), Some(part)) = (model.wall(id), frame.walls.get(&id)) else { return Rules::across(REACH * 2.0) };
            let left = (w.end - w.start).normalized().perp();
            let inside = if part.input.outside_right { left } else { left * -1.0 };
            Rules::along(w.start, w.end, inside, frame.stud_spacing(id).unwrap_or(REACH * 2.0))
        }
        Framed::Floor => Rules::across(frame.joists_under(id).map_or(REACH * 2.0, |j| j.spacing)),
        Framed::Ceiling => Rules::across(frame.joists_over(id).map_or(REACH * 2.0, |j| j.spacing)),
        Framed::Roof => {
            let own = model.roof(id).and_then(|r| r.framing.as_deref()).and_then(|f| f.rafter_spacing);
            Rules::across(own.unwrap_or(frame.timber.layout.rafter_spacing))
        }
        Framed::Level | Framed::Dormer => Rules::across(REACH * 2.0),
    }
}

fn is_of_a_ceiling(edit: &MemberEdit) -> bool {
    let word = match edit {
        MemberEdit::Remove { on } | MemberEdit::Change { on, .. } => &on.role,
        MemberEdit::Add { role, .. } => role,
    };
    part_of(word).is_some_and(|(framed, _)| framed == Framed::Ceiling)
}

fn is_called(m: &Member, word: &str) -> bool {
    part_word(m.key.host.framed, m.key.role) == word
}

/// The very piece `on` names: the same word, opening and count, and the same place to the millimetre.
fn exact(members: &Members, on: &PieceRef, taken: &[bool]) -> Option<usize> {
    let want = place_of(&on.place);
    let here = |p: &Place| match (p, &want) {
        (Place::Along(u), Place::Along(v)) => (u - v).abs() <= SAME,
        (Place::At(p), Place::At(q)) => p.dist(*q) <= SAME,
        (Place::Opening(..), Place::Opening(..)) => *p == want,
        _ => false,
    };
    let is = |(k, m): (usize, &Member)| !taken[k] && is_called(m, &on.role) && m.key.nth == on.nth && here(&m.key.place);
    members.iter().enumerate().position(is)
}

/// The laid-out piece nearest to the one `on` names, near enough to be the same after the house was laid out anew. For a
/// plan point that is measured square to the piece's run; of several in one line, such as the rafters of two slopes, the
/// one that reaches the point, then the one whose middle is nearest.
fn nearest(members: &Members, rules: &Rules, on: &PieceRef, taken: &[bool]) -> Option<usize> {
    let mm = |v: f64| (v * 1000.0).round() as i64;
    let free = members.iter().enumerate().filter(|(k, m)| !taken[*k] && is_called(m, &on.role));
    let how_far = |m: &Member| -> Option<(bool, f64, f64)> {
        match (place_of(&on.place), m.key.place) {
            (Place::Along(want), Place::Along(u)) => Some((false, (u - want).abs(), 0.0)),
            (Place::At(want), Place::At(at)) => {
                let (beside, past) = beside(&m.board, want);
                Some((past > SAME, beside, at.dist(want)))
            }
            _ => None,
        }
    };
    let near = free.filter_map(|(k, m)| {
        let (past, by, off) = how_far(m)?;
        (by <= rules.reach(m.key.role)).then(|| ((past, mm(by), mm(off), m.key.nth != on.nth), k))
    });
    near.min().map(|(_, k)| k)
}

/// The laid-out piece of the word `role` that one added at `at` is a copy of.
fn model_for(members: &Members, role: &str, at: EditPlace) -> Option<usize> {
    let far = |m: &Member| match (place_of(&at), m.key.place) {
        (Place::At(p), _) => {
            let (beside, past) = beside(&m.board, p);
            beside.hypot(past)
        }
        (Place::Along(u), Place::Along(v)) => (u - v).abs(),
        (Place::Opening(o, side), Place::Opening(p, other)) if (o, side) == (p, other) => 0.0,
        // One beside an opening has no distance along its wall in its name: the others come first.
        _ => 1e7,
    };
    members.iter().enumerate().filter(|(_, m)| is_called(m, role)).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(k, _)| k)
}

/// How far `p` is from the middle line of `b`: square to it, and past its ends.
fn beside(b: &Board, p: Vec2) -> (f64, f64) {
    let off = p - b.middle();
    if b.along == Vec2::ZERO {
        return (off.len(), 0.0);
    }
    let d = b.along.normalized();
    let (lo, hi) = extent(&b.ring, d);
    (off.dot(d.perp()).abs(), (off.dot(d).abs() - (hi - lo) / 2.0).max(0.0))
}

/// The id of the piece a change is on, as a person reads it.
fn name_of(host: Host, edit: &MemberEdit) -> String {
    let (role, place, nth) = match edit {
        MemberEdit::Remove { on } | MemberEdit::Change { on, .. } => (&on.role, place_of(&on.place), on.nth),
        MemberEdit::Add { id, role, .. } => (role, Place::Added(*id), 0),
    };
    match part_of(role) {
        Some((framed, role)) => MemberKey::new(Host::new(framed, host.id), role, place, nth).to_string(),
        None => format!("{}/{role}@{}", host.label(), place.word()),
    }
}

/// Lays `edits` on the members `members` of one object.
///
/// Every change first looks for the very piece it was made on; only those whose piece is gone then take the nearest one
/// that is free, so that a change never loses its piece to an older one.
pub(super) fn apply(host: Host, members: &Members, edits: &[MemberEdit], rules: &Rules) -> Outcome {
    let mut taken = vec![false; members.len()];
    // By the change: the piece it is on.
    let mut on: Vec<Option<usize>> = vec![None; edits.len()];
    for near in [false, true] {
        for (i, edit) in edits.iter().enumerate() {
            let (MemberEdit::Remove { on: piece } | MemberEdit::Change { on: piece, .. }) = edit else { continue };
            if on[i].is_none() {
                on[i] = if near { nearest(members, rules, piece, &taken) } else { exact(members, piece, &taken) };
                if let Some(k) = on[i] {
                    taken[k] = true;
                }
            }
        }
    }
    let by_piece: BTreeMap<usize, usize> = on.iter().enumerate().filter_map(|(i, k)| Some(((*k)?, i))).collect();
    let mut made: Vec<(Member, usize, Option<usize>)> = Vec::with_capacity(members.len());
    for (k, m) in members.iter().enumerate() {
        match by_piece.get(&k).map(|i| (*i, &edits[*i])) {
            None => made.push((m.clone(), k, None)),
            Some((i, MemberEdit::Change { to, size, .. })) => {
                let board = laid(m, (size.as_ref(), *to), members, rules);
                made.push((rebuilt(m, board, size.as_ref(), Edited::Changed), k, Some(i)));
            }
            Some(_) => {}
        }
    }
    for (i, edit) in edits.iter().enumerate() {
        let MemberEdit::Add { id, role, at, size } = edit else { continue };
        on[i] = model_for(members, role, *at);
        if let Some((k, m)) = on[i].and_then(|k| Some((k, members.get(k)?))) {
            let board = laid(m, (size.as_ref(), Some(*at)), members, rules);
            let key = MemberKey::new(m.key.host, m.key.role, Place::Added(*id), 0);
            made.push((Member { key, truss: None, ..rebuilt(m, board, size.as_ref(), Edited::Added) }, k, Some(i)));
        }
    }
    let asleep = edits.iter().zip(&on).filter(|(_, k)| k.is_none()).map(|(edit, _)| {
        let change = match edit {
            MemberEdit::Remove { .. } => "removed",
            MemberEdit::Change { .. } => "changed",
            MemberEdit::Add { .. } => "added",
        };
        Sleeping { on: host, name: name_of(host, edit), change, edit: edit.clone() }
    });
    Outcome {
        sleeping: asleep.collect(),
        source: made.iter().map(|(_, k, _)| *k).collect(),
        by: made.iter().map(|(.., i)| *i).collect(),
        members: made.into_iter().map(|(m, ..)| m).collect(),
    }
}

/// `m` with another board and, when one is given, another size.
fn rebuilt(m: &Member, board: Board, size: Option<&LumberSize>, edited: Edited) -> Member {
    // A piece of two boards side by side stays one.
    let size = size.map_or_else(|| m.size.clone(), |s| LumberSize { plies: m.size.plies, ..s.clone() });
    Member { size, length: length_of(&board), board, edited: Some(edited), ..m.clone() }
}

/// The board of `m` in another size and at another place.
fn laid(m: &Member, (size, to): (Option<&LumberSize>, Option<EditPlace>), members: &Members, rules: &Rules) -> Board {
    let board = size.map_or_else(|| m.board.clone(), |size| resized(m, size, rules));
    let Some(delta) = to.and_then(|to| way(&board, to, rules)) else { return board };
    let board = shifted(&board, delta);
    let full = |role| matches!(role, MemberRole::Stud | MemberRole::King | MemberRole::Corner | MemberRole::Backing);
    match rules.line {
        Some((start, dir, _)) if board.along == Vec2::ZERO && full(m.key.role) => {
            let beside = members.iter().filter(|o| o.key != m.key && o.board.along == Vec2::ZERO && full(o.key.role));
            cut_again(board, (start, dir), beside.map(|o| &o.board))
        }
        _ => board,
    }
}

/// The way `b` has to go to stand at `to`: along its wall, or square to its own run.
fn way(b: &Board, to: EditPlace, rules: &Rules) -> Option<Vec2> {
    match (to, rules.line) {
        (EditPlace::Along(u), Some((start, dir, _))) if u.is_finite() => Some(dir * (u - (b.middle() - start).dot(dir))),
        (EditPlace::At([x, y]), _) if x.is_finite() && y.is_finite() => {
            let delta = Vec2::new(x, y) - b.middle();
            let left = b.along.normalized().perp();
            Some(if b.along == Vec2::ZERO { delta } else { left * delta.dot(left) })
        }
        _ => None,
    }
}

/// `b` moved by `delta`, with its slopes, its notches and its cuts.
fn shifted(b: &Board, delta: Vec2) -> Board {
    let plane = |[x, y, c]: [f64; 3]| [x, y, c - x * delta.x - y * delta.y];
    let by = delta.dot(b.along);
    Board {
        ring: b.ring.iter().map(|p| *p + delta).collect(),
        tilt: b.tilt.map(|t| t.map(plane)),
        seats: b
            .seats
            .iter()
            .map(|s| {
                let mut seat = s.clone();
                seat.from += by;
                seat.to += by;
                seat
            })
            .collect(),
        trims: b
            .trims
            .iter()
            .map(|t| {
                let mut trim = t.clone();
                trim.from += by;
                trim.to += by;
                trim.plane = plane(t.plane);
                trim
            })
            .collect(),
        ..b.clone()
    }
}

/// `ring` stretched `k` times along `d` about the line at `keep`.
fn stretched(ring: &mut [Vec2], d: Vec2, keep: f64, k: f64) {
    ring.iter_mut().for_each(|p| *p += d * ((p.dot(d) - keep) * (k - 1.0)));
}

/// The board of `m` cut from another size. An upright one and a plate keep their face to the inside of the wall, others
/// their middle line. A level or a sloped one keeps its top; where its top is cut to a slope it keeps its foot, which
/// lies on the walls.
fn resized(m: &Member, size: &LumberSize, rules: &Rules) -> Board {
    let (mut b, old) = (m.board.clone(), &m.size);
    if !(old.width > 0.0 && old.depth > 0.0) || b.ring.len() < 3 {
        return b;
    }
    let (wider, deeper) = (size.width / old.width, size.depth / old.depth);
    // The one of its sides that is the thickness of the lumber: how much each of the two grows.
    let grows = |side: f64| if (side - old.width).abs() <= (side - old.depth).abs() { (wider, deeper) } else { (deeper, wider) };
    let middle = |(lo, hi): (f64, f64)| (lo + hi) / 2.0;
    let d = match rules.line {
        _ if b.along != Vec2::ZERO => b.along.normalized(),
        Some((_, dir, _)) => dir,
        None => (b.ring[1] - b.ring[0]).normalized(),
    };
    let n = d.perp();
    let (run, face) = (extent(&b.ring, d), extent(&b.ring, n));
    let flush = b.along == Vec2::ZERO || matches!(m.key.role, MemberRole::Plate | MemberRole::Sill);
    let keep = match rules.line {
        Some((.., inside)) if flush => {
            if inside.dot(n) > 0.0 {
                face.1
            } else {
                face.0
            }
        }
        _ => middle(face),
    };
    if b.along == Vec2::ZERO {
        let (along, across) = grows(run.1 - run.0);
        stretched(&mut b.ring, d, middle(run), along);
        stretched(&mut b.ring, n, keep, across);
        return b;
    }
    let (across, up) = grows(face.1 - face.0);
    stretched(&mut b.ring, n, keep, across);
    let deep = b.tilt.map_or(b.z.1 - b.z.0, |[foot, top]| top[2] - foot[2]);
    let more = deep * (up - 1.0);
    let (foot, top) = if b.trims.is_empty() { (more, 0.0) } else { (0.0, more) };
    b.z = (b.z.0 - foot, b.z.1 + top);
    b.tilt = b.tilt.map(|[f, t]| [[f[0], f[1], f[2] - foot], [t[0], t[1], t[2] + top]]);
    b
}

/// An upright of full height cut again where it stands now: its foot and its top on the line between those of the
/// uprights `beside` it.
fn cut_again<'a>(b: Board, (start, dir): (Vec2, Vec2), beside: impl Iterator<Item = &'a Board>) -> Board {
    let at = |b: &Board| (b.middle() - start).dot(dir);
    let u = at(&b);
    let (mut left, mut right): (Option<(f64, &Board)>, Option<(f64, &Board)>) = (None, None);
    for other in beside {
        let v = at(other);
        if v <= u + SAME && left.is_none_or(|(l, _)| v > l) {
            left = Some((v, other));
        }
        if v >= u - SAME && right.is_none_or(|(r, _)| v < r) {
            right = Some((v, other));
        }
    }
    let (Some(left), Some(right)) = (left.or(right), right.or(left)) else { return b };
    let heights = |b: &Board| {
        let p = b.middle();
        b.tilt.map_or([b.z.0, b.z.1], |t| t.map(|[x, y, c]| x * p.x + y * p.y + c))
    };
    let ([foot0, top0], [foot1, top1]) = (heights(left.1), heights(right.1));
    let run = right.0 - left.0;
    if run < SAME || (left.1.tilt.is_none() && right.1.tilt.is_none()) {
        // Where the top of the wall steps, the lower of the two.
        return Board { z: (foot0.max(foot1), top0.min(top1)), tilt: None, ..b };
    }
    let line = |a: f64, b: f64| {
        let rise = (b - a) / run;
        [dir.x * rise, dir.y * rise, a - rise * (left.0 + start.dot(dir))]
    };
    let tilt = [line(foot0, foot1), line(top0, top1)];
    // As the layout writes it: the heights at the side towards the wall's start.
    let low = start.dot(dir) + u - (extent(&b.ring, dir).1 - extent(&b.ring, dir).0) / 2.0;
    let z = tilt.map(|[x, y, c]| (x * dir.x + y * dir.y) * low + c);
    Board { z: (z[0], z[1]), tilt: Some(tilt), ..b }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::HouseFrame;
    use cadcraft_doc::arch::{EditSide, FrameSettings, Opening, Room, RoomType, Wall};

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
        m
    }

    fn rules_of(m: &ArchModel, frame: &HouseFrame, wall: usize) -> Rules {
        let w = &m.walls[wall];
        let d = (w.end - w.start).normalized();
        Rules::along(w.start, w.end, d.perp(), frame.stud_spacing(w.id).unwrap_or(REACH))
    }

    fn change(role: &str, place: EditPlace, to: EditPlace) -> MemberEdit {
        MemberEdit::Change { on: PieceRef { role: role.to_string(), place, nth: 0 }, size: None, to: Some(to) }
    }

    #[test]
    fn a_moved_stud_stands_where_it_was_put_and_no_other_moves() {
        let m = house();
        let frame = HouseFrame::make(&m, None);
        let id = m.walls[0].id;
        let before = frame.wall(id).expect("framed");
        let stud = before.iter().find(|x| x.key.role == MemberRole::Stud).expect("a stud");
        let Place::Along(u) = stud.key.place else { panic!("a stud is laid along the wall") };
        let rules = rules_of(&m, &frame, 0);
        let edits = [change("stud", EditPlace::Along(u), EditPlace::Along(u + 0.4))];
        let Outcome { members: after, source, sleeping, .. } = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert!(sleeping.is_empty());
        assert_eq!(after.len(), before.len());
        // The piece the change landed on is the stud that moved, and it came from its own place in `before`.
        let changed = after.iter().find(|x| x.edited == Some(Edited::Changed)).expect("a changed stud");
        assert_eq!(changed.key, stud.key);
        let was = before.iter().position(|x| x.key == stud.key).expect("the stud");
        let on = after.iter().position(|x| x.key == changed.key).expect("a moved stud");
        assert_eq!(source.get(on), Some(&was));
        for (a, b) in before.iter().zip(after.iter()) {
            let dx = b.board.ring.iter().map(|p| p.x).sum::<f64>() / b.board.ring.len() as f64
                - a.board.ring.iter().map(|p| p.x).sum::<f64>() / a.board.ring.len() as f64;
            if a.key == stud.key {
                assert!((dx - 0.4).abs() < 1e-9, "{dx}");
            } else {
                assert_eq!(a.board.ring, b.board.ring, "{}", a.key);
            }
        }
    }

    #[test]
    fn a_change_without_its_piece_sleeps_and_changes_nothing() {
        let m = house();
        let frame = HouseFrame::make(&m, None);
        let id = m.walls[0].id;
        let before = frame.wall(id).expect("framed");
        let rules = rules_of(&m, &frame, 0);
        let edits = [change("joist", EditPlace::Along(1.0), EditPlace::Along(1.4))];
        let Outcome { members: after, source, sleeping, .. } = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert_eq!(sleeping.len(), 1);
        assert_eq!(sleeping[0].change, "changed");
        assert_eq!(after, before.clone());
        assert_eq!(source, (0..before.len()).collect::<Vec<_>>());
    }

    #[test]
    fn two_changes_never_land_on_one_piece() {
        let mut m = house();
        let w = m.walls[0].id;
        m.push_opening(Opening { host: w, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        let frame = HouseFrame::make(&m, None);
        let before = frame.wall(w).expect("framed");
        let rules = rules_of(&m, &frame, 0);
        let place = EditPlace::Opening { opening: m.openings[0].id, side: EditSide::Over };
        let edits = [change("header", place, EditPlace::Along(2.2)), change("header", place, EditPlace::Along(2.4))];
        let Outcome { members: after, sleeping, .. } = apply(Host::new(Framed::Wall, w), before, &edits, &rules);
        assert_eq!(after.iter().filter(|x| x.edited.is_some()).count(), 1);
        assert_eq!(sleeping.len(), 1);
        assert_eq!(sleeping[0].change, "changed");
    }

    #[test]
    fn a_moved_gable_stud_is_cut_to_the_slope_again() {
        let m = crate::frame::wall_tests::gabled();
        let frame = HouseFrame::make(&m, None);
        let id = m.walls[1].id;
        let before = frame.wall(id).expect("framed");
        let stud = before
            .iter()
            .filter(|x| x.key.role == MemberRole::Stud)
            .find(|x| matches!(x.key.place, Place::Along(u) if u > 0.5 && u < 2.0))
            .expect("a middle stud");
        let Place::Along(u) = stud.key.place else { panic!("a stud is laid along the wall") };
        let rules = rules_of(&m, &frame, 1);
        let edits = [change("stud", EditPlace::Along(u), EditPlace::Along(u + 0.2))];
        let Outcome { members: after, sleeping, .. } = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert!(sleeping.is_empty());
        let moved = after.iter().find(|x| x.edited == Some(Edited::Changed)).expect("a moved stud");
        assert_eq!(moved.key, stud.key);
        // Under the slope where it stands now: the plane its top lies in is the one the layout cut it to.
        let (was, now) = (stud.board.tilt.expect("under a slope")[1], moved.board.tilt.expect("still under it")[1]);
        for (a, b) in was.iter().zip(now) {
            assert!((a - b).abs() < 1e-6, "{was:?} {now:?}");
        }
        let rise = was[0].hypot(was[1]) * 0.2;
        assert!(((moved.length - stud.length).abs() - rise).abs() < 1e-6, "{} {} {rise}", moved.length, stud.length);
    }

    #[test]
    fn a_cached_frame_with_changes_equals_a_fresh_one() {
        let mut m = house();
        let id = m.walls[0].id;
        m.walls[0].framing = Some(Box::new(cadcraft_doc::arch::WallFraming {
            edits: vec![change("stud", EditPlace::Along(1.0), EditPlace::Along(1.4))],
            ..Default::default()
        }));
        let fresh = HouseFrame::make(&m, None);
        let once = HouseFrame::make(&m, Some(fresh.clone()));
        let twice = HouseFrame::make(&m, Some(once));
        assert!(fresh.members().eq(twice.members()));
        assert_eq!(fresh.sleeping().count(), twice.sleeping().count());
    }

    /// The one piece that `edit` on the wall `k` of `m` made, and the piece it was laid out as.
    fn one(m: &ArchModel, k: usize, edit: MemberEdit) -> (Member, Member) {
        let frame = HouseFrame::make(m, None);
        let (host, before) = (Host::new(Framed::Wall, m.walls[k].id), frame.wall(m.walls[k].id).expect("framed"));
        let out = apply(host, before, &[edit], &rules_of(m, &frame, k));
        let at = out.by.iter().position(Option::is_some).unwrap_or_else(|| panic!("nothing was made: {:?}", out.sleeping));
        (out.members[at].clone(), before[out.source[at]].clone())
    }

    fn sized(role: &str, place: EditPlace, size: &str) -> MemberEdit {
        let size = LumberSize::parse(size).expect("a size");
        MemberEdit::Change { on: PieceRef { role: role.to_string(), place, nth: 0 }, size: Some(size), to: None }
    }

    #[test]
    fn a_stud_of_another_size_is_as_long_and_flush_with_the_inside() {
        let m = house();
        let frame = HouseFrame::make(&m, None);
        let stud = frame.wall(m.walls[0].id).expect("framed").iter().find(|x| x.key.role == MemberRole::Stud).expect("a stud").clone();
        let (now, was) = one(&m, 0, sized("stud", stud.key.piece().expect("laid out").place, "2x10"));
        assert_eq!((now.length, now.board.z), (was.length, was.board.z));
        let (size, old) = (LumberSize::parse("2x10").expect("a size"), extent(&was.board.ring, Vec2::Y));
        let face = extent(&now.board.ring, Vec2::Y);
        assert!((face.1 - face.0 - size.depth).abs() < 1e-9, "{face:?}");
        // The wall runs along +x and the house is on its left.
        assert!((face.1 - old.1).abs() < 1e-9, "{face:?} {old:?}");
        let run = extent(&now.board.ring, Vec2::X);
        assert!((run.1 - run.0 - size.width).abs() < 1e-9, "{run:?}");
    }

    #[test]
    fn a_piece_round_an_opening_moves_from_where_it_is() {
        let mut m = house();
        m.push_opening(Opening { host: m.walls[0].id, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        let place = EditPlace::Opening { opening: m.openings[0].id, side: EditSide::Over };
        let (now, was) = one(&m, 0, change("header", place, EditPlace::Along(2.2)));
        assert!((was.board.middle().x - 2.0).abs() < 1e-6, "{:?}", was.board.middle());
        assert!((now.board.middle().x - 2.2).abs() < 1e-9 && now.board.middle().y == was.board.middle().y, "{:?}", now.board.middle());
        assert_eq!((now.board.z, now.length), (was.board.z, was.length));
        // One of another size keeps its top.
        let (now, was) = one(&m, 0, sized("header", place, "2x12"));
        assert!(now.board.z.1 == was.board.z.1 && now.size.plies == was.size.plies);
        assert!(now.board.z.0 < was.board.z.0, "{:?} {:?}", now.board.z, was.board.z);
    }

    #[test]
    fn one_that_is_added_may_be_far_from_the_others() {
        let mut m = house();
        m.push_opening(Opening { host: m.walls[0].id, offset: 4.0, width: 3.0, height: 2.05, ..Default::default() });
        let edit = MemberEdit::Add { id: 7, role: "stud".into(), at: EditPlace::Along(4.0), size: None };
        let (now, was) = one(&m, 0, edit);
        assert_eq!((now.key.to_string().as_str(), now.edited), ("w0/stud@added7", Some(Edited::Added)));
        assert!((now.board.middle().x - 4.0).abs() < 1e-9 && (now.length - was.length).abs() < 1e-9);
    }

    #[test]
    fn a_change_keeps_its_own_piece_before_an_older_one_takes_it() {
        let m = house();
        let frame = HouseFrame::make(&m, None);
        let (id, rules) = (m.walls[0].id, rules_of(&m, &frame, 0));
        let before = frame.wall(id).expect("framed");
        let stud = before.iter().find(|x| x.key.role == MemberRole::Stud).expect("a stud");
        let at = along_of(stud);
        // The first is of a stud that is gone, and nearest to the second's.
        let edits = [change("stud", EditPlace::Along(at + 0.05), EditPlace::Along(at + 0.1)), sized("stud", EditPlace::Along(at), "2x10")];
        let out = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        let k = out.members.iter().position(|x| x.key == stud.key).expect("still there");
        assert_eq!((out.by[k], out.members[k].size.to_string()), (Some(1), "2x10".to_string()));
        assert_eq!((out.sleeping.len(), &out.sleeping[0].edit), (1, &edits[0]));
    }

    fn along_of(m: &Member) -> f64 {
        let Place::Along(u) = m.key.place else { panic!("{} is laid along the wall", m.key) };
        u
    }

    /// The rafters of two slopes lie in one line: a change is on the one it was made on.
    #[test]
    fn of_two_rafters_in_one_line_the_named_one_moves() {
        let mut m = house();
        let roof = crate::roof::build_roof(&m, 0, &cadcraft_doc::arch::Roof::default()).expect("a roof");
        m.push_roof(roof);
        let (frame, id) = (HouseFrame::make(&m, None), m.roofs[0].id);
        let before = frame.roof(id).expect("framed");
        for r in before.iter().filter(|x| x.key.role == MemberRole::Rafter) {
            let on = r.key.piece().expect("laid out");
            let left = r.board.along.normalized().perp();
            let to = r.board.middle() + left * 0.1;
            let edit = MemberEdit::Change { on, size: None, to: Some(EditPlace::At([to.x, to.y])) };
            let out = apply(Host::new(Framed::Roof, id), before, &[edit], &Rules::across(0.6));
            let k = out.by.iter().position(Option::is_some).expect("moved");
            assert_eq!(out.members[k].key, r.key);
            assert!(out.members[k].board.middle().dist(to) < 1e-9 && (out.members[k].length - r.length).abs() < 1e-9);
            let drop = |b: &Board| b.tilt.map(|[_, [x, y, c]]| x * b.middle().x + y * b.middle().y + c);
            let (a, b) = (drop(&r.board), drop(&out.members[k].board));
            assert!(a.zip(b).is_none_or(|(a, b)| (a - b).abs() < 1e-9), "it keeps its height");
        }
    }
}
