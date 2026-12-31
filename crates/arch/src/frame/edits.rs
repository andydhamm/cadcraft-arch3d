//! Changes by hand laid on the frame: the last step of [`super::HouseFrame::make`].
//!
//! The layout is never touched by a change, and no other part of the frame sees one: a joist is still laid where the
//! layout puts it, so nothing follows a moved stud, and a rafter is not cut by one. What a change does is read the
//! members the layout made and rewrite them, one piece at a time.
//!
//! A change that finds no piece to land on changes nothing at all and is reported as asleep, with the id the piece had.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, EditPlace, EditSide, LumberSize, MemberEdit, PieceRef};
use cadcraft_geom::Vec2;

use super::member::{Around, Edited, Framed, Host, Member, MemberKey, MemberRole, Members, Place, part_of, part_word, place_of};
use crate::boards::Board;

/// How far an edit may reach from the piece it names when the host has no spacing of its own (m).
const REACH: f64 = 0.3;
/// A ring is a ring when it has three points or more.
const MIN_RING: usize = 3;

/// A change by hand that found no piece to land on: it did nothing, and nothing else changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sleeping {
    /// The object the change was on.
    pub on: Host,
    /// The id the piece had.
    pub name: String,
    /// What the change was to do: "changed", "removed" or "added".
    pub change: &'static str,
}

impl Sleeping {
    fn new(on: Host, name: String, change: &'static str) -> Sleeping {
        Sleeping { on, name, change }
    }
}

/// What one host's pieces are laid out with.
#[derive(Clone, Debug)]
pub(super) struct Rules<'a> {
    /// A wall's start, its end and the way out of its face: `None` where the pieces have no such line.
    pub line: Option<(Vec2, Vec2, Vec2)>,
    /// The distance between the centres of the pieces (m).
    pub spacing: f64,
    /// The outline the pieces lie in; an `At` place outside it takes no change.
    pub outline: Option<&'a [Vec2]>,
}

impl<'a> Rules<'a> {
    /// A wall's pieces: `line` is its start, its end and the way out of its face, `spacing` the distance between its
    /// studs.
    pub(super) fn along(a: Vec2, b: Vec2, out: Vec2, spacing: f64) -> Rules<'a> {
        let dir = (b - a).normalized();
        Rules { line: if dir == Vec2::ZERO { None } else { Some((a, b, out)) }, spacing, outline: None }
    }

    /// The pieces of a floor, a ceiling or a roof.
    pub(super) fn in_outline(outline: Option<&'a [Vec2]>, spacing: f64) -> Rules<'a> {
        Rules { line: None, spacing, outline }
    }

    /// How near a piece must be to take a change: half the spacing between them, and [`REACH`] where there is none.
    fn reach(&self) -> f64 {
        if self.spacing.is_finite() && self.spacing > 0.0 { self.spacing / 2.0 } else { REACH }
    }

    /// The unit vector along the wall, when it has one.
    fn dir(&self) -> Option<Vec2> {
        self.line.map(|(a, b, _)| (b - a).normalized()).filter(|d| *d != Vec2::ZERO)
    }
}

/// One host's laid-out members, the changes asked for and what came of them.
#[derive(Clone, Debug)]
pub(super) struct Overlay {
    base: Members,
    edits: Vec<MemberEdit>,
    made: Members,
    source: Vec<usize>,
    sleeping: Vec<Sleeping>,
}

impl Overlay {
    fn new(host: Host, base: &Members, edits: &[MemberEdit], rules: &Rules) -> Overlay {
        let (made, source, sleeping) = apply(host, base, edits, rules);
        Overlay { base: base.clone(), edits: edits.to_vec(), made, source, sleeping }
    }

    pub(super) fn members(&self) -> &Members {
        &self.made
    }

    pub(super) fn source(&self) -> &[usize] {
        &self.source
    }

    pub(super) fn sleeping(&self) -> &[Sleeping] {
        &self.sleeping
    }

    fn same(&self, base: &Members, edits: &[MemberEdit]) -> bool {
        self.base == *base && self.edits.as_slice() == edits
    }
}

/// The overlay of every host with edits, reusing one whose members and edits are the same.
pub(super) fn overlays(
    frame: &super::HouseFrame,
    model: &ArchModel,
    prev: BTreeMap<(Framed, ArchId), Overlay>,
) -> BTreeMap<(Framed, ArchId), Overlay> {
    let mut out: BTreeMap<(Framed, ArchId), Overlay> = BTreeMap::new();
    let mut wanted: BTreeMap<(Framed, ArchId), (Members, Vec<MemberEdit>)> = BTreeMap::new();
    let put = |wanted: &mut BTreeMap<(Framed, ArchId), (Members, Vec<MemberEdit>)>,
               host: (Framed, ArchId),
               base: Option<&Members>,
               edits: &[MemberEdit]| {
        if edits.is_empty() {
            return;
        }
        wanted.entry(host).or_insert((base.cloned().unwrap_or_default(), edits.to_vec()));
    };

    for w in &model.walls {
        let edits = w.framing.as_deref().map(|f| f.edits.as_slice()).unwrap_or(&[]);
        put(&mut wanted, (Framed::Wall, w.id), frame.wall(w.id), edits);
    }
    for r in &model.roofs {
        let edits = r.framing.as_deref().map(|f| f.edits.as_slice()).unwrap_or(&[]);
        put(&mut wanted, (Framed::Roof, r.id), frame.roof(r.id), edits);
    }
    for room in &model.rooms {
        let edits = room.framing.as_deref().map(|f| f.edits.as_slice()).unwrap_or(&[]);
        let mut floor: Vec<MemberEdit> = Vec::new();
        let mut ceiling: Vec<MemberEdit> = Vec::new();
        for edit in edits {
            if edit_is_ceiling(edit) {
                ceiling.push(edit.clone());
            } else {
                floor.push(edit.clone());
            }
        }
        put(&mut wanted, (Framed::Floor, room.id), frame.floor(room.id), &floor);
        put(&mut wanted, (Framed::Ceiling, room.id), frame.ceiling(room.id), &ceiling);
    }

    for (host, (base, edits)) in wanted {
        let rules = rules_for(frame, model, host, &base);
        let overlay = prev
            .get(&host)
            .filter(|old| old.same(&base, &edits))
            .cloned()
            .unwrap_or_else(|| Overlay::new(Host::new(host.0, host.1), &base, &edits, &rules));
        out.insert(host, overlay);
    }
    out
}

fn rules_for(frame: &super::HouseFrame, model: &ArchModel, host: (Framed, ArchId), base: &Members) -> Rules<'static> {
    match host.0 {
        Framed::Wall => {
            let (a, b, out) = model
                .wall(host.1)
                .map(|w| {
                    let d = (w.end - w.start).normalized();
                    (w.start, w.end, d.perp())
                })
                .unwrap_or_else(|| (Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)));
            Rules::along(a, b, out, frame.stud_spacing(host.1).unwrap_or(REACH))
        }
        Framed::Level | Framed::Floor | Framed::Ceiling | Framed::Roof | Framed::Dormer => {
            let _ = base;
            Rules::in_outline(None, REACH)
        }
    }
}

fn edit_is_ceiling(edit: &MemberEdit) -> bool {
    part_of(word_of_edit(edit)).is_some_and(|(framed, _)| framed == Framed::Ceiling)
}

fn word_of_edit(edit: &MemberEdit) -> &str {
    match edit {
        MemberEdit::Remove { on } | MemberEdit::Change { on, .. } => on.role.as_str(),
        MemberEdit::Add { role, .. } => role.as_str(),
    }
}

/// The piece of `members` an edit on `on` lands on; `None` when there is none within reach.
///
/// An opening place is looked for exactly, by its opening, its side and its count. A distance along a wall and a plan
/// point take the NEAREST laid-out piece of the same word within half the spacing between the pieces, and `nth`
/// decides only where two of them lie at one place. `taken` is what has already landed on a piece: no piece takes two
/// changes. `loose` also considers a piece another change has taken, since one that is added only copies it.
fn target(members: &Members, rules: &Rules, on: &PieceRef, taken: &[bool], loose: bool) -> Option<usize> {
    let near = rules.reach();
    let same_word = |m: &Member| word_of(m) == on.role.as_str();
    let mut best: Option<(f64, bool, usize)> = None;
    // A nearer piece wins; where two lie at the same distance the one `nth` agrees with wins.
    let offer = |best: &mut Option<(f64, bool, usize)>, by: f64, nth: bool, k: usize| {
        if !by.is_finite() || by > near {
            return;
        }
        let cand = (by, nth, k);
        if best.is_none_or(|b| cand < b) {
            *best = Some(cand);
        }
    };
    match on.place {
        EditPlace::Along(u) if u.is_finite() => {
            for (k, m) in members.iter().enumerate() {
                if (!loose && taken[k]) || !same_word(m) {
                    continue;
                }
                let Place::Along(v) = m.key.place else { continue };
                offer(&mut best, (v - u).abs(), m.key.nth != on.nth, k);
            }
        }
        EditPlace::At(p) if p.iter().all(|v| v.is_finite()) => {
            let want = Vec2::new(p[0], p[1]);
            if !in_outline(rules, want) {
                return None;
            }
            for (k, m) in members.iter().enumerate() {
                if (!loose && taken[k]) || !same_word(m) {
                    continue;
                }
                let Place::At(q) = m.key.place else { continue };
                offer(&mut best, square_to(m, want - Vec2::new(q.x, q.y)), m.key.nth != on.nth, k);
            }
        }
        EditPlace::Opening { opening, side } => {
            return members
                .iter()
                .enumerate()
                .filter(|(k, _)| loose || !taken[*k])
                .find(|(_, m)| {
                    same_word(m) && matches!(&m.key.place, Place::Opening(id, s) if *id == opening && *s == side_of(side) && m.key.nth == on.nth)
                })
                .map(|(k, _)| k);
        }
        // One of those two is above, with its own guard; nothing else lands anywhere.
        EditPlace::Along(_) | EditPlace::At(_) => {}
    }
    best.map(|(_, _, k)| k)
}

/// The side of an opening `side` is in the frame.
fn side_of(side: EditSide) -> Around {
    match side {
        EditSide::Left => Around::Left,
        EditSide::Right => Around::Right,
        EditSide::Over => Around::Over,
        EditSide::Under => Around::Under,
    }
}

/// Whether `p` lies in the outline the pieces lie in.
fn in_outline(rules: &Rules, p: Vec2) -> bool {
    rules.outline.is_none_or(|o| o.len() >= MIN_RING && p.x.is_finite() && p.y.is_finite() && cadcraft_geom::point_in_polygon(o, p))
}

/// How far `delta` lies square to the run of `m`: its whole length when its grain runs no way in plan.
fn square_to(m: &Member, delta: Vec2) -> f64 {
    if m.board.along == Vec2::ZERO {
        return delta.len();
    }
    delta.dot(m.board.along.perp().normalized()).abs()
}

/// The word the piece `m` is called.
fn word_of(m: &Member) -> &'static str {
    part_word(m.key.host.framed, m.key.role)
}

/// The id the piece an edit is on had, as a person reads it.
fn name_of(host: Host, on: &PieceRef) -> String {
    match part_of(&on.role) {
        // A change is always on a place the layout knows, so its name is written from that.
        Some((framed, role)) => MemberKey::new(Host::new(framed, host.id), role, place_of(&on.place), on.nth).to_string(),
        None => on.role.clone(),
    }
}

/// The board of `m` with its ring moved by `delta`.
fn moved(m: &Member, delta: Vec2) -> Member {
    let ring: Vec<Vec2> = m.board.ring.iter().map(|p| *p + delta).collect();
    Member { board: Board { ring, ..m.board.clone() }, edited: Some(Edited::Changed), ..m.clone() }
}

/// The extent of `ring` along `d`.
fn extent(ring: &[Vec2], d: Vec2) -> (f64, f64) {
    ring.iter().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
}

/// `m` with its section redrawn for `size` about the line it keeps: the face towards the inside of a wall, or the top
/// of everything else.
fn resized(m: &Member, size: &LumberSize) -> Member {
    let (a0, a1) = extent(&m.board.ring, m.board.along.perp().normalized());
    let (w0, w1) = if m.board.along == Vec2::ZERO { m.board.z } else { extent(&m.board.ring, m.board.along) };
    let old = &m.size;
    let swap = (a1 - a0 - old.width).abs() > (a1 - a0 - old.depth).abs();
    let (w, d) = if swap { (size.depth, size.width) } else { (size.width, size.depth) };
    let across = m.board.along.perp().normalized();
    let (ka, kd) = (
        if (a1 - a0).abs() > 1e-9 { (w - (a1 - a0)) / (a1 - a0) } else { 0.0 },
        if (w1 - w0).abs() > 1e-9 { (d - (w1 - w0)) / (w1 - w0) } else { 0.0 },
    );
    let centre = ((a0 + a1) / 2.0, (w0 + w1) / 2.0);
    let (foot, top) = if m.board.along == Vec2::ZERO { (w0, w1 + (w1 - w0) * kd) } else { (w0, w1) };
    let mut ring: Vec<Vec2> = Vec::with_capacity(m.board.ring.len());
    for p in m.board.ring.iter() {
        let u = centre.0 + p.dot(across) * (1.0 + ka) - centre.0;
        let v = centre.1 + p.dot(m.board.along) * (1.0 + kd) - centre.1;
        ring.push(*p + across * u + m.board.along * v);
    }
    let board = Board { ring, z: (foot, top), ..m.board.clone() };
    Member { board: board.clone(), size: size.clone(), length: super::member::length_of(&board), edited: Some(Edited::Changed), ..m.clone() }
}

/// Lays `edits` on the members `members`, one object at a time, and reports what it did.
///
/// Returns the members it made, the index in `members` each of them came from (the piece one that is added copies),
/// and the changes that found no piece to land on.
pub(super) fn apply(host: Host, members: &Members, edits: &[MemberEdit], rules: &Rules) -> (Members, Vec<usize>, Vec<Sleeping>) {
    let mut taken: Vec<bool> = vec![false; members.len()];
    let mut sleeping = Vec::new();
    let mut landed: BTreeMap<usize, usize> = BTreeMap::new();
    let mut copies: Vec<(usize, usize)> = Vec::new();

    for (i, edit) in edits.iter().enumerate() {
        let (word, change) = match edit {
            MemberEdit::Remove { on } => (on, "removed"),
            MemberEdit::Change { on, .. } => (on, "changed"),
            MemberEdit::Add { role, at, .. } => (&PieceRef { role: role.clone(), place: *at, nth: 0 }, "added"),
        };
        let loose = matches!(edit, MemberEdit::Add { .. });
        match target(members, rules, word, &taken, loose) {
            Some(k) => {
                if loose {
                    copies.push((k, i));
                } else {
                    taken[k] = true;
                    landed.insert(k, i);
                }
            }
            None => sleeping.push(Sleeping::new(host, name_of(host, word), change)),
        }
    }

    let mut out: Vec<Member> = Vec::with_capacity(members.len() + copies.len());
    let mut source: Vec<usize> = Vec::with_capacity(members.len() + copies.len());
    for (k, m) in members.iter().enumerate() {
        if let Some(&i) = landed.get(&k) {
            if let Some(m2) = lay(&edits[i], m, members, rules) {
                out.push(m2);
                source.push(k);
            }
        } else {
            out.push(m.clone());
            source.push(k);
        }
    }
    for (k, i) in copies {
        if let Some(m) = copy_add(&edits[i], members, k, rules) {
            out.push(m);
            source.push(k);
        }
    }

    (Members::from_iter(out), source, sleeping)
}

/// One change laid on the piece `m`.
fn lay(edit: &MemberEdit, m: &Member, members: &Members, rules: &Rules) -> Option<Member> {
    match edit {
        MemberEdit::Change { size, to, .. } => {
            let mut m = m.clone();
            if let Some(size) = size.as_ref() {
                m = resized(&m, size);
            }
            if let Some(to) = *to {
                m = moved_to(&m, to, members, rules);
            }
            m.edited = Some(Edited::Changed);
            m.length = super::member::length_of(&m.board);
            Some(m)
        }
        _ => None,
    }
}

/// A piece laid by hand is a copy of a laid-out piece, moved where it is asked to be.
fn copy_add(edit: &MemberEdit, members: &Members, k: usize, rules: &Rules) -> Option<Member> {
    let MemberEdit::Add { id, at, size, .. } = edit else { return None };
    let m = members.get(k)?;
    let mut copy = moved_to(m, *at, members, rules);
    if let Some(size) = size.as_ref() {
        copy = resized(&copy, size);
    }
    copy.key = MemberKey::new(m.key.host, m.key.role, Place::Added(*id), 0);
    copy.length = super::member::length_of(&copy.board);
    copy.edited = Some(Edited::Added);
    Some(copy)
}

/// Moves `m` by `to`, keeping its laid-out key.
fn moved_to(m: &Member, to: EditPlace, members: &Members, rules: &Rules) -> Member {
    let delta = match to {
        EditPlace::Along(u) if u.is_finite() => {
            let from = along_of(&m.key.place).unwrap_or(0.0);
            let along = m.board.along.normalized();
            let dir = rules.dir().or_else(|| (along != Vec2::ZERO).then_some(along)).unwrap_or(Vec2::X);
            dir * (u - from)
        }
        EditPlace::At(p) if p.iter().all(|v| v.is_finite()) => {
            let want = Vec2::new(p[0], p[1]);
            let delta = at_of(&m.key.place).map_or(want, |q| want - q);
            if m.board.along == Vec2::ZERO {
                delta
            } else {
                let across = m.board.along.perp().normalized();
                across * delta.dot(across)
            }
        }
        _ => Vec2::ZERO,
    };
    let moved = moved(m, delta);
    if moved.key.role == MemberRole::Stud { cut_again(&moved, m, members, rules) } else { moved }
}

/// Cuts an upright stud again by its neighbours: its top and foot are linear between the nearest laid-out studs on
/// each side.
fn cut_again(moved: &Member, old: &Member, members: &Members, rules: &Rules) -> Member {
    let Some((a, b, _)) = rules.line else { return moved.clone() };
    let Some(u) = along_of(&old.key.place) else { return moved.clone() };
    let dir = (b - a).normalized();
    if dir == Vec2::ZERO {
        return moved.clone();
    }
    let mut left: Option<&Member> = None;
    let mut right: Option<&Member> = None;
    for other in members.iter() {
        if other.key == old.key || word_of(other) != word_of(old) || other.key.role != MemberRole::Stud {
            continue;
        }
        let Some(v) = along_of(&other.key.place) else { continue };
        if v <= u {
            left = left.map_or(Some(other), |old: &Member| (along_of(&old.key.place).unwrap_or(f64::MAX) < v).then_some(old));
            if let Some(old) = left {
                if along_of(&old.key.place).is_none_or(|x| x > v) {
                    left = Some(other);
                }
            }
        }
        if v >= u {
            right = right.map_or(Some(other), |old: &Member| (along_of(&old.key.place).unwrap_or(f64::NEG_INFINITY) > v).then_some(old));
            if let Some(old) = right {
                if along_of(&old.key.place).is_none_or(|x| x < v) {
                    right = Some(other);
                }
            }
        }
    }
    let (Some(left), Some(right)) = (left, right) else { return moved.clone() };
    let u0 = along_of(&left.key.place).unwrap_or(u);
    let u1 = along_of(&right.key.place).unwrap_or(u);
    let t = if (u1 - u0).abs() > 1e-9 { (u - u0) / (u1 - u0) } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    let (z0, z1) = (left.board.z.0 + (right.board.z.0 - left.board.z.0) * t, left.board.z.1 + (right.board.z.1 - left.board.z.1) * t);
    let board = Board { z: (z0, z1), ..moved.board.clone() };
    let length = super::member::length_of(&board);
    Member { board, length, ..moved.clone() }
}

fn along_of(p: &Place) -> Option<f64> {
    match p {
        Place::Along(u) if u.is_finite() => Some(*u),
        _ => None,
    }
}

fn at_of(p: &Place) -> Option<Vec2> {
    match p {
        Place::At(v) if v.x.is_finite() && v.y.is_finite() => Some(*v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::HouseFrame;
    use cadcraft_doc::arch::{FrameSettings, Opening, Room, RoomType, Wall};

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

    fn rules_of(m: &ArchModel, frame: &HouseFrame, wall: usize) -> Rules<'static> {
        let w = &m.walls[wall];
        let d = (w.end - w.start).normalized();
        Rules::along(w.start, w.end, d.perp(), frame.stud_spacing(w.id).unwrap_or(REACH))
    }

    fn change(role: &str, place: EditPlace, to: EditPlace) -> MemberEdit {
        MemberEdit::Change { on: PieceRef { role: role.to_string(), place, nth: 0 }, size: None, to: Some(to) }
    }

    #[test]
    fn a_moved_stud_stands_where_it_was_put_and_no_other_moves() {
        let mut m = house();
        let frame = HouseFrame::make(&m, None);
        let id = m.walls[0].id;
        let before = frame.wall(id).expect("framed");
        let stud = before.iter().find(|x| x.key.role == MemberRole::Stud).expect("a stud");
        let Place::Along(u) = stud.key.place else { panic!("a stud is laid along the wall") };
        let rules = rules_of(&m, &frame, 0);
        let edits = [change("stud", EditPlace::Along(u), EditPlace::Along(u + 0.4))];
        let (after, source, sleeping) = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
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
        let (after, source, sleeping) = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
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
        let (after, _, sleeping) = apply(Host::new(Framed::Wall, w), before, &edits, &rules);
        assert_eq!(after.iter().filter(|x| x.edited.is_some()).count(), 1);
        assert_eq!(sleeping.len(), 1);
        assert_eq!(sleeping[0].change, "changed");
    }

    #[test]
    fn a_moved_gable_stud_is_cut_to_the_slope_again() {
        let mut m = house();
        m.walls[1].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
        m.walls[3].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
        let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
        m.push_roof(roof);
        let frame = HouseFrame::make(&m, None);
        let id = m.walls[1].id;
        let before = frame.wall(id).expect("framed");
        let stud = before
            .iter()
            .filter(|x| x.key.role == MemberRole::Stud)
            .find(|x| matches!(x.key.place, Place::Along(u) if u > 1.0 && u < 5.0))
            .expect("a middle stud");
        let Place::Along(u) = stud.key.place else { panic!("a stud is laid along the wall") };
        let rules = rules_of(&m, &frame, 1);
        let edits = [change("stud", EditPlace::Along(u), EditPlace::Along(u + 0.2))];
        let (after, _, sleeping) = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert!(sleeping.is_empty());
        let moved = after.iter().find(|x| x.edited == Some(Edited::Changed)).expect("a moved stud");
        assert_eq!(moved.key, stud.key);
        assert!(moved.board.z.0.is_finite() && moved.board.z.1.is_finite() && moved.length.is_finite());
        assert!(moved.board.z != stud.board.z || moved.board.ring != stud.board.ring);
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
}
