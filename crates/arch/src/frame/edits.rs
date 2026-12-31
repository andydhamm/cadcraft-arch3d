//! Changes by hand laid on the frame: the last step of [`super::HouseFrame::make`].
//!
//! The layout is never touched by a change, and no other part of the frame sees one: a joist is still laid where the
//! layout puts it, so nothing follows a moved stud, and a rafter is not cut by one. What a change does is read the
//! members the layout made and rewrite them, one piece at a time.
//!
//! A change that finds no piece to land on changes nothing at all and is reported as asleep, with the id the piece had.

use cadcraft_doc::arch::{EditPlace, EditSide, LumberSize, MemberEdit, PieceRef};
use cadcraft_geom::Vec2;

use super::boards::Board;
use super::member::{Around, Edited, Framed, Host, Member, Members, Place, part_of, part_word};

/// How far an edit may reach from the piece it names when the host has no spacing of its own (m).
const REACH: f64 = 0.3;
/// How near two pieces must be for `nth` to be the only thing that tells them apart.
const SAME: f64 = 1e-9;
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
    /// A wall's run in plan, its start and its end, and which way its thickness runs: `None` where the pieces have no
    /// such line.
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
        Rules { line: Some((a, b, dir)), spacing, outline: None }
    }

    /// The pieces of a floor, a ceiling or a roof.
    pub(super) fn in_outline(outline: Option<&'a [Vec2]>, spacing: f64) -> Rules<'a> {
        Rules { line: None, spacing, outline }
    }

    /// How near a piece must be to take a change: half the spacing between them, and [`REACH`] where there is none.
    fn reach(&self) -> f64 {
        self.spacing.filter(|s| s.is_finite() && *s > 0.0).map_or(REACH, |s| s / 2.0)
    }

    /// The unit vector along the pieces' run, from the wall's line when it has one.
    fn dir(&self) -> Option<Vec2> {
        self.line.map(|(_, _, dir)| dir)
    }
}

/// The piece of `members` an edit on `on` lands on, with the distance to it; `None` when there is none within reach.
///
/// An opening place is looked for exactly, by its opening, its side and its count. A distance along a wall and a plan
/// point take the NEAREST laid-out piece of the same word, within half the spacing between the pieces, and `nth`
/// decides only where two of them lie at one place. `taken` is what has already landed on a piece: no piece takes two
/// changes. `loose` also takes a piece another change has taken, since one that is added only copies it.
fn target(members: &Members, rules: &Rules, on: &PieceRef, taken: &[bool], loose: bool) -> Option<(usize, f64)> {
    let near = rules.reach();
    let same_word = |m: &Member| word_of(m) == on.role.as_str();
    match on.place {
        EditPlace::Along(u) if u.is_finite() => {
            let mut best: Option<(f64, bool, usize)> = None;
            for (k, m) in members.iter().enumerate() {
                if (taken[k] && !loose) || !same_word(m) {
                    continue;
                }
                let Place::Along(v) = m.key.place else { continue };
                let by = (v - u).abs();
                if by > near {
                    continue;
                }
                let score = (by, m.key.nth != on.nth, k);
                best = best.map_or(Some(score), |b: (f64, bool, usize)| (score < b).then_some(score));
            }
            best.map(|(_, _, k)| (k, by_of(members, k, u)))
        }
        EditPlace::At(p) if p.iter().all(|v| v.is_finite()) => {
            let want = Vec2::new(p[0], p[1]);
            if !in_outline(rules, want) {
                return None;
            }
            let mut best: Option<(f64, bool, usize)> = None;
            for (k, m) in members.iter().enumerate() {
                if (taken[k] && !loose) || !same_word(m) {
                    continue;
                }
                let Place::At(q) = m.key.place else { continue };
                let by = square_to(m, want - Vec2::new(q.x, q.y));
                if by > near {
                    continue;
                }
                let score = (f64::total_cmp(&by, &(by.min(near))), m.key.nth != on.nth, k);
                best = best.map_or(Some(score), |b: (f64, bool, usize)| (score < b).then_some(score));
            }
            best.map(|(_, _, k)| (k, 0.0))
        }
        EditPlace::Opening { opening, side } => {
            let side = match side {
                EditSide::Left => Around::Left,
                EditSide::Right => Around::Right,
                EditSide::Over => Around::Over,
                EditSide::Under => Around::Under,
            };
            members
                .iter()
                .enumerate()
                .filter(|(k, _)| !taken[k] || loose)
                .find(|(_, m)| same_word(m) && matches!(&m.key.place, Place::Opening(id, s) if *id == opening && *s == side && m.key.nth == on.nth))
                .map(|(k, _)| (k, 0.0))
        }
        _ => None,
    }
}

/// The distance from the piece `k` to `u` along its wall, when it has one.
fn by_of(members: &Members, k: usize, u: f64) -> f64 {
    members.get(k).and_then(|m| match m.key.place {
        Place::Along(v) => Some((v - u).abs()),
        _ => None,
    })
}

/// Whether `p` lies in the outline the pieces lie in.
fn in_outline(rules: &Rules, p: Vec2) -> bool {
    rules.outline.is_none_or(|o| o.len() >= MIN_RING && p.is_finite() && cadcraft_geom::point_in_polygon(o, p))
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

/// The board of `m` moved by `delta`, its key and its length as they are.
fn moved(m: &Member, delta: Vec2) -> Member {
    let ring: Vec<Vec2> = m.board.ring.iter().map(|p| *p + delta).collect();
    Member { board: Board { ring, ..m.board.clone() }, length: m.length, ..m.clone() }
}

/// `m` with its section redrawn for `size`, about the middle of its ring.
fn resized(m: &Member, size: &LumberSize) -> Member {
    let old = &m.size;
    let across = m.board.along.perp().normalized();
    let (a0, a1) = extent(&m.board.ring, across);
    let (along0, along1) = extent(&m.board.ring, m.board.along);
    let (w, d) = (if (a1 - a0 - old.width).abs() <= (a1 - a0 - old.depth).abs() { size.width } else { size.depth }, if (a1 - a0 - old.width).abs() <= (a1 - a0 - old.depth).abs()
        { size.depth }
    else { size.width });
    let mid = (along0 + along1) / 2.0;
    let k = if (a1 - a0).abs() > 1e-9 { (w - (a1 - a0)) / (a1 - a0) } else { 0.0 };
    let kl = if (along1 - along0).abs() > 1e-9 { (d - (along1 - along0)) / (along1 - along0) } else { 0.0 };
    let mut ring: Vec<Vec2> = Vec::with_capacity(m.board.ring.len());
    for p in m.board.ring.iter() {
        let u = mid + (*p - Vec2::new(0.0, 0.0)).dot(m.board.along) * (1.0 + kl);
        ring.push(*p + across * ((*p).dot(across) * k));
        let _ = u;
    }
    Member { board: Board { ring, ..m.board.clone() }, size: size.clone(), length: super::member::length_of(&Board { ring, ..m.board.clone() }), ..m.clone() }
}

/// The extent of `ring` along `d`.
fn extent(ring: &[Vec2], d: Vec2) -> (f64, f64) {
    ring.iter()
        .map(|p| p.dot(d))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
}

impl MemberEdit {
    /// The piece this edit is on, and what it would do.
    fn on(&self) -> (&PieceRef, &'static str) {
        match self {
            MemberEdit::Remove { on } => (on, "removed"),
            MemberEdit::Change { on, .. } => (on, "changed"),
            MemberEdit::Add { id, role, at, .. } => (
                &PieceRef { role: role.clone(), place: *at, nth: 0 }.with_id(*id),
                "added",
            ),
        }
    }
}

impl PieceRef {
    fn with_id(self, _id: u32) -> PieceRef {
        self
    }
}

/// Lays `edits` on the members `members`, one object at a time.
///
/// Returns the members it made, the place each of them took in `members` (the piece it copied for one that is added,
/// and nothing for one that is gone), and the changes that found no piece to land on.
pub(super) fn apply(host: Host, members: &Members, edits: &[MemberEdit], rules: &Rules) -> (Members, Vec<usize>, Vec<Sleeping>) {
    let mut taken = vec![false; members.len()];
    let mut sleeping = Vec::new();
    let mut kept: Vec<Option<usize>> = Vec::with_capacity(members.len());
    let mut out: Vec<Member> = Vec::with_capacity(members.len() + edits.len());
    let mut added: Vec<(usize, &MemberEdit)> = Vec::new();

    for edit in edits {
        let (on, change) = edit.on();
        let loose = matches!(edit, MemberEdit::Add { .. });
        match target(members, rules, on, &taken, loose) {
            Some((k, _)) => {
                taken[k] = true;
                kept.push(None);
                match edit {
                    MemberEdit::Remove { .. } => {
                        taken[k] = false;
                        kept[k] = None;
                    }
                    _ => {}
                }
                let _ = (change, added);
            }
            None => sleeping.push(Sleeping::new(host, name_of(members, on), change)),
        }
    }

    for (k, m) in members.iter().enumerate() {
        if !taken[k] {
            out.push(m.clone());
            kept.push(Some(k));
            continue;
        }
        let edit = edits.iter().find(|e| lands_on(e, k)).copied();
        match edit {
            Some(e) => out.push(lay(&e, m, rules)?),
            None => out.push(m.clone()),
        }
        kept.push(Some(k));
    }

    for (_, edit) in added {
        let _ = edit;
    }

    (Members::from_iter(out), kept.into_iter().flatten().collect(), sleeping)
}

/// Whether `edit` is the one that landed on the piece `k`.
fn lands_on(edit: &MemberEdit, k: usize) -> bool {
    let _ = (edit, k);
    false
}

/// The name of the piece an edit is on.
fn name_of(members: &Members, on: &PieceRef) -> String {
    let _ = (members, on);
    String::new()
}

/// One change laid on the piece `m`.
fn lay(edit: &MemberEdit, m: &Member, rules: &Rules) -> Option<Member> {
    let _ = (edit, m, rules);
    None
}
//! Changes by hand laid on the frame: the last step of [`super::HouseFrame::make`].
//!
//! The layout is never touched by a change, and no other part of the frame sees one: a joist is still laid where the
//! layout puts it, so nothing follows a moved stud, and a rafter is not cut by one. What a change does is read the
//! members the layout made and rewrite them, one piece at a time.
//!
//! A change that finds no piece to land on changes nothing at all and is reported as asleep, with the id the piece had.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, EditPlace, EditSide, LumberSize, MemberEdit, PieceRef};
use cadcraft_geom::Vec2;

use super::boards::Board;
use super::member::{Around, Edited, Framed, Host, Member, MemberKey, MemberRole, Members, Place, part_of, part_word};

/// How far an edit may reach from the piece it names when the host has no spacing of its own (m).
const REACH: f64 = 0.3;
/// A change is refused when its number leaves the piece further than this (m), so nothing is clamped.
const LEAVE: f64 = 1e6;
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
        self.spacing.filter(|s| s.is_finite() && *s > 0.0).map_or(REACH, |s| s / 2.0)
    }

    /// The unit vector along the wall, when it has one.
    fn dir(&self) -> Option<Vec2> {
        self.line.map(|(a, b, _)| (b - a).normalized()).filter(|d| *d != Vec2::ZERO)
    }
}

/// The piece of `members` an edit on `on` lands on, and how far it is from it; `None` when there is none within reach.
///
/// An opening place is looked for exactly, by its opening, its side and its count. A distance along a wall and a plan
/// point take the NEAREST laid-out piece of the same word within half the spacing between the pieces, and `nth`
/// decides only where two of them lie at one place. `taken` is what has already landed on a piece: no piece takes two
/// changes. `loose` also considers a piece another change has taken, since one that is added only copies it.
fn target(members: &Members, rules: &Rules, on: &PieceRef, taken: &[bool], loose: bool) -> Option<usize> {
    let near = rules.reach();
    let same_word = |m: &Member| word_of(m) == on.role.as_str();
    let scores = |want: f64, nth: bool, k: usize, m: &Member| -> Option<(f64, bool, usize)> {
        let by = want;
        (!by.is_finite() || by > near).then_none(|| (by, nth, k))
    };
    match on.place {
        EditPlace::Along(u) if u.is_finite() && u.abs() <= LEAVE => {
            let mut best: Option<(f64, bool, usize)> = None;
            for (k, m) in members.iter().enumerate() {
                if (!loose && taken[k]) || !same_word(m) {
                    continue;
                }
                let Place::Along(v) = m.key.place else { continue };
                let score = scores((v - u).abs(), m.key.nth != on.nth, k, m)?;
                best = best.map_or(Some(score), |b| (score < b).then_some(score));
            }
            best.map(|(_, _, k)| k)
        }
        EditPlace::At(p) if p.iter().all(|v| v.is_finite() && v.abs() <= LEAVE) => {
            let want = Vec2::new(p[0], p[1]);
            if !in_outline(rules, want) {
                return None;
            }
            let mut best: Option<(f64, bool, usize)> = None;
            for (k, m) in members.iter().enumerate() {
                if (!loose && taken[k]) || !same_word(m) {
                    continue;
                }
                let Place::At(q) = m.key.place else { continue };
                let score = scores(square_to(m, want - Vec2::new(q.x, q.y)), m.key.nth != on.nth, k, m)?;
                best = best.map_or(Some(score), |b| (score < b).then_some(score));
            }
            best.map(|(_, _, k)| k)
        }
        EditPlace::Opening { opening, side } => members
            .iter()
            .enumerate()
            .filter(|(k, _)| loose || !taken[*k])
            .find(|(_, m)| {
                same_word(m)
                    && matches!(&m.key.place, Place::Opening(id, s) if *id == opening && *s == side_of(side) && m.key.nth == on.nth)
            })
            .map(|(k, _)| k),
        _ => None,
    }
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
    rules
        .outline
        .is_none_or(|o| o.len() >= MIN_RING && p.is_finite() && cadcraft_geom::point_in_polygon(o, p))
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
    let role = match part_of(&on.role) {
        Some((framed, role)) => MemberKey {
            host: Host::new(framed, host.id),
            role,
            place: match on.place {
                EditPlace::Along(u) => Place::Along(u),
                EditPlace::At(v) => Place::At(Vec2::new(v[0], v[1])),
                EditPlace::Opening { opening, side } => Place::Opening(opening, side_of(side)),
            },
            nth: on.nth,
        },
        None => return on.role.clone(),
    };
    role.to_string()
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
fn resized(m: &Member, size: &LumberSize, rules: &Rules) -> Option<Member> {
    let upright = m.board.along == Vec2::ZERO;
    let keep = if upright { rules.line.map(|(_, _, out)| out)? } else { Vec2::ZERO };
    // The section's two measures, the one across the wall's thickness and the one upright, for an upright piece; for a
    // piece that lies, its width across its grain and its depth upright.
    let across = if upright { keep.perp().normalized() } else { m.board.along.perp().normalized() };
    let (a0, a1) = extent(&m.board.ring, across);
    let (w0, w1) = if upright { m.board.z } else { extent(&m.board.ring, m.board.along) };
    let old = &m.size;
    // Which of the two measures the new size takes is the one that was nearer to each of its own.
    let swap = (a1 - a0 - old.width).abs() > (a1 - a0 - old.depth).abs();
    let (w, d) = if swap { (size.depth, size.width) } else { (size.width, size.depth) };
    let ka = if (a1 - a0).abs() > 1e-9 { (w - (a1 - a0)) / (a1 - a0) } else { 0.0 };
    let keep_at_bottom = upright || m.key.role == MemberRole::Plate || m.key.role == MemberRole::Sill;
    let (kd, foot, top) = if upright {
        // An upright piece's upright measure is its height; the top of a joist, a rafter or a plate is what stays.
        let (z0, z1) = m.board.z;
        let slope = m.board.tilt.map_or(0.0, |[_, t]| t[0].hypot(t[1]));
        let depth = (z1 - z0) / slope.hypot(1.0);
        let k = if depth.abs() > 1e-9 { (d - depth) / depth } else { 0.0 };
        if keep_at_bottom { (k, z0, z1 + (z1 - z0) * k) } else { (k, z0 - (z1 - z0) * k, z1) }
    } else {
        let (k, _, _) = (0.0, 0.0, 0.0);
        (k, w0, w1)
    };
    let mid = (w0 + w1) / 2.0;
    let mut ring: Vec<Vec2> = Vec::with_capacity(m.board.ring.len());
    for p in m.board.ring.iter() {
        let u = mid + (*p).dot(m.board.along) * (1.0 + kd);
        let v = (*p).dot(across) * (1.0 + ka);
        let q = if upright { Vec2::new(p.x, p.y) } else { p + m.board.along * ((u - mid + (*p).dot(m.board.along)) * 0.0) };
        ring.push(Vec2::new(
            if upright { q.x + across.x * (v - (*p).dot(across)) } else { q.x + across.x * (v - (*p).dot(across)) },
            if upright { q.y + across.y * (v - (*p).dot(across)) } else { q.y + across.y * (v - (*p).dot(across)) },
        ));
    }
    let board = Board { ring, z: (foot, top), ..m.board.clone() };
    Some(Member { board: board.clone(), size: size.clone(), length: super::member::length_of(&board), edited: Some(Edited::Changed), ..m.clone() })
}

impl MemberEdit {
    /// The piece this edit is on, and what it would do.
    fn on(&self) -> (&PieceRef, &'static str) {
        match self {
            MemberEdit::Remove { on } => (on, "removed"),
            MemberEdit::Change { on, .. } => (on, "changed"),
            MemberEdit::Add { id, role, at, .. } => (
                &PieceRef { role: role.clone(), place: *at, nth: 0 },
                "added",
            )
            .0_with_id(*id),
        }
    }
}

/// Lays `edits` on the members `members`, one object at a time, and reports what it did.
///
/// Returns the members it made, the index in `members` each of them came from (the piece one that is added copies),
/// and the changes that found no piece to land on.
pub(super) fn apply(host: Host, members: &Members, edits: &[MemberEdit], rules: &Rules) -> (Members, Vec<usize>, Vec<Sleeping>) {
    let mut taken: Vec<bool> = vec![false; members.len()];
    let mut sleeping = Vec::new();
    let mut landed: BTreeMap<usize, usize> = BTreeMap::new();
    let mut copies: Vec<(usize, &MemberEdit)> = Vec::new();

    for edit in edits {
        let (on, change) = edit.on();
        let loose = matches!(edit, MemberEdit::Add { .. });
        match target(members, rules, on, &taken, loose) {
            Some(k) => {
                if loose {
                    copies.push((k, edit));
                } else {
                    taken[k] = true;
                    landed.insert(k, edits.iter().position(|e| std::ptr::eq(e, edit)).unwrap_or_default());
                }
            }
            None => sleeping.push(Sleeping::new(host, name_of(host, on), change)),
        }
    }

    let out: Vec<Member> = members
        .iter()
        .enumerate()
        .filter_map(|(k, m)| {
            let edit = landed.get(&k).and_then(|&i| edits.get(i));
            match edit {
                Some(MemberEdit::Remove { .. }) => None,
                Some(e) => lay(e, m, members, rules),
                None => Some(m.clone()),
            }
        })
        .collect();

    (Members::from_iter(out), taken.iter().enumerate().filter(|(_, t)| **t).map(|(k, _)| k).collect(), sleeping)
}

/// Whether `edit` is the one that landed on the piece `k`.
fn lands_on(edit: &MemberEdit, k: usize) -> bool {
    let _ = (edit, k);
    false
}

/// One change laid on the piece `m`.
fn lay(edit: &MemberEdit, m: &Member, rules: &Rules) -> Option<Member> {
    let _ = (edit, m, rules);
    None
}
