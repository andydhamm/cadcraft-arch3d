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
//! Changes by hand laid on the frame: the last step of [`super::HouseFrame::make`].
//!
//! The layout is never touched by a change, and no other part of the frame sees one: a joist is still laid where the
//! layout puts it, so nothing follows a moved stud, and a rafter is not cut by one. What a change does is read the
//! members the layout made and rewrite them, one piece at a time.
//!
//! A change that finds no piece to land on changes nothing at all and is reported as asleep, with the id the piece had.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, EditPlace, EditSide, LumberSize, MemberEdit, PieceRef, Roof};
use cadcraft_geom::Vec2;

use super::boards::Board;
use super::member::{
    Around, Edited, Framed, Host, Member, MemberKey, MemberRole, Members, Place, edit_place, part_of, part_word, place_of,
};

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
        self.spacing.filter(|s| s.is_finite() && *s > 0.0).map_or(REACH, |s| s / 2.0)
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
    fn new(base: &Members, edits: &[MemberEdit], rules: &Rules) -> Overlay {
        let (made, source, sleeping) = apply(base.host_or_default(), base, edits, rules);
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
        self.base == base && self.edits == edits
    }
}

trait HostOr {
    fn host_or_default(&self) -> Host;
}

impl HostOr for Members {
    fn host_or_default(&self) -> Host {
        Host::new(Framed::Wall, ArchId(0))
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
            .unwrap_or_else(|| Overlay::new(&base, &edits, &rules));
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
        Framed::Level | Framed::Floor | Framed::Ceiling | Framed::Roof => {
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
    let within = |by: f64, nth: bool, k: usize, best: Option<(f64, bool, usize)>| -> Option<(f64, bool, usize)> {
        (!by.is_finite() || by > near).then_some(()).map(|()| (by, nth, k))
    };
    match on.place {
        EditPlace::Along(u) if u.is_finite() => {
            let mut best: Option<(f64, bool, usize)> = None;
            for (k, m) in members.iter().enumerate() {
                if (!loose && taken[k]) || !same_word(m) {
                    continue;
                }
                let Place::Along(v) = m.key.place else { continue };
                let score = within((v - u).abs(), m.key.nth != on.nth, k, best)?;
                best = best.map_or(Some(score), |b| (score < b).then_some(score));
            }
            best.map(|(_, _, k)| k)
        }
        EditPlace::At(p) if p.iter().all(|v| v.is_finite()) => {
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
                let score = within(square_to(m, want - Vec2::new(q.x, q.y)), m.key.nth != on.nth, k, best)?;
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

/// The id the piece an edit is on had, as a person reads it.
fn name_of(host: Host, on: &PieceRef) -> String {
    match part_of(&on.role) {
        Some((framed, role)) => {
            let place = match edit_place(on.place) {
                Some(place) => place_of(&place),
                None => Place::Added(0),
            };
            MemberKey::new(Host::new(framed, host.id), role, place, on.nth).to_string()
        }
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
            MemberEdit::Add { role, at, .. } => (
                &PieceRef { role: role.clone(), place: *at, nth: 0 },
                "added",
            ),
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
        if let Some(m) = copy_add(&edits[i], members.get(k), rules) {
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
fn copy_add(edit: &MemberEdit, m: Option<&Member>, rules: &Rules) -> Option<Member> {
    let (MemberEdit::Add { id, at, size, .. }, _) = (edit, ()) else { return None };
    let m = m?;
    let mut copy = moved_to(m, *at, &[], rules);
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
            let dir = rules.dir().unwrap_or_else(|| {
                m.board.along.normalized().filter(|d| *d != Vec2::ZERO).unwrap_or(Vec2::X)
            });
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
    if moved.key.role == MemberRole::Stud {
        cut_again(&moved, m, members, rules)
    } else {
        moved
    }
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
    let (z0, z1) = (
        left.board.z.0 + (right.board.z.0 - left.board.z.0) * t,
        left.board.z.1 + (right.board.z.1 - left.board.z.1) * t,
    );
    let board = Board { z: (z0, z1), ..moved.board.clone() };
    Member { board, length: super::member::length_of(&board), ..moved.clone() }
}

fn along_of(p: &Place) -> Option<f64> {
    match p {
        Place::Along(u) if u.is_finite() => Some(*u),
        _ => None,
    }
}

fn at_of(p: &Place) -> Option<Vec2> {
    match p {
        Place::At(v) if v.is_finite() => Some(*v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{FrameSettings, Opening, OpeningKind, Room, RoomType, Wall};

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

    fn rules_of(m: &ArchModel, frame: &super::HouseFrame, wall: usize) -> Rules<'static> {
        let w = &m.walls[wall];
        let d = (w.end - w.start).normalized();
        Rules::along(w.start, w.end, d.perp(), frame.stud_spacing(w.id).unwrap_or(REACH))
    }

    fn change(role: &str, place: EditPlace, to: EditPlace) -> MemberEdit {
        MemberEdit::Change {
            on: PieceRef { role: role.to_string(), place, nth: 0 },
            size: None,
            to: Some(to),
        }
    }

    #[test]
    fn a_moved_stud_stands_where_it_was_put_and_no_other_moves() {
        let mut m = house();
        let frame = super::HouseFrame::make(&m, None);
        let id = m.walls[0].id;
        let before = frame.wall(id).expect("framed");
        let stud = before.iter().find(|x| x.key.role == MemberRole::Stud).expect("a stud");
        let Place::Along(u) = stud.key.place else { panic!("a stud is laid along the wall") };
        let rules = rules_of(&m, &frame, 0);
        let edits = [change("stud", EditPlace::Along(u), EditPlace::Along(u + 0.4))];
        let (after, source, sleeping) = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert!(sleeping.is_empty());
        assert_eq!(after.len(), before.len());
        let changed = after.iter().find(|x| x.edited == Some(Edited::Changed)).expect("a changed stud");
        assert_eq!(changed.key, stud.key);
        assert_eq!(source[after.iter().position(|x| std::ptr::eq(x, changed)).copied().unwrap_or_default()], 0);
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
        let frame = super::HouseFrame::make(&m, None);
        let id = m.walls[0].id;
        let before = frame.wall(id).expect("framed");
        let rules = rules_of(&m, &frame, 0);
        let edits = [change("joist", EditPlace::Along(1.0), EditPlace::Along(1.4))];
        let (after, source, sleeping) = apply(Host::new(Framed::Wall, id), before, &edits, &rules);
        assert_eq!(sleeping.len(), 1);
        assert_eq!(sleeping[0].change, "changed");
        assert_eq!(after, before);
        assert_eq!(source, (0..before.len()).collect::<Vec<_>>());
    }

    #[test]
    fn two_changes_never_land_on_one_piece() {
        let mut m = house();
        let w = m.walls[0].id;
        m.push_opening(Opening { host: w, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        let frame = super::HouseFrame::make(&m, None);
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
        let frame = super::HouseFrame::make(&m, None);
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
        assert!(moved.board.z.is_finite() && moved.length.is_finite());
        assert!(moved.board.z != stud.board.z || moved.board.ring != stud.board.ring);
    }

    #[test]
    fn a_cached_frame_with_changes_equals_a_fresh_one() {
        let mut m = house();
        let id = m.walls[0].id;
        m.walls[0].framing = Some(cadcraft_doc::arch::WallFraming {
            edits: vec![change("stud", EditPlace::Along(1.0), EditPlace::Along(1.4))],
            ..Default::default()
        });
        let fresh = super::HouseFrame::make(&m, None);
        let once = super::HouseFrame::make(&m, Some(fresh.clone()));
        let twice = super::HouseFrame::make(&m, Some(once));
        assert!(fresh.members().eq(twice.members()));
        assert_eq!(fresh.sleeping().count(), twice.sleeping().count());
    }
}
