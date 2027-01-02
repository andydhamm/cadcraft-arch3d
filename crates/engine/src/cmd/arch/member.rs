//! `member`, `member.edit`, `member.delete` and `framing.reset`: changes by hand to single pieces of the frame.
//!
//! A change is stored on the wall, the room or the roof its piece is in, and [`HouseFrame::make`] lays it on last.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_arch::frame::{Framed, Host, HouseFrame, Member, MemberKey, Place, edit_place, part_word, settings};
use cadcraft_doc::arch::{
    ArchId, ArchModel, EditPlace, LumberSize, MemberEdit, RoofFraming, RoomFraming, WallFraming, edits_checked, room_label, wall_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::frame::size;
use super::framing::number;
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

pub(super) const ADD: &str = "member";
pub(super) const EDIT: &str = "member.edit";
pub(super) const DELETE: &str = "member.delete";
pub(super) const RESET: &str = "framing.reset";

/// The frame of the house, when it has one.
fn framed(cmd: &str, model: &ArchModel) -> Result<HouseFrame> {
    match settings(model) {
        Some(_) => Ok(HouseFrame::make(model, None)),
        None => Err(bad(cmd, "the house has no frame yet: Framing turns it on")),
    }
}

/// The piece `m` in the member list and in the replies. `at` is where its middle is now: along its wall, or in plan.
pub(super) fn row(model: &ArchModel, m: &Member) -> Value {
    let p = m.board.middle();
    let along = (m.key.host.framed == Framed::Wall).then(|| model.wall(m.key.host.id)).flatten();
    let at = along.map_or_else(|| json!([p.x, p.y]), |w| json!((p - w.start).dot((w.end - w.start).normalized())));
    let edited = m.edited.map(|e| match e {
        cadcraft_arch::frame::Edited::Changed => "changed",
        cadcraft_arch::frame::Edited::Added => "added",
    });
    let mut row =
        json!({ "id": m.key.to_string(), "role": m.key.role.word(), "size": m.size.to_string(), "length": m.length, "at": at, "edited": edited });
    if let Some(truss) = &m.truss {
        row["truss"] = json!(truss.to_string());
    }
    row
}

fn no_place(n: usize) -> String {
    if n == 1 { "1 change has no place any more".to_string() } else { format!("{n} changes have no place any more") }
}

/// How many changes of each object sleep.
pub(super) fn notes(frame: &HouseFrame) -> Vec<Value> {
    // A room and a roof are both `r0`.
    let mut of: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for x in frame.sleeping() {
        let part = match x.on.framed {
            Framed::Wall => "wall",
            Framed::Roof => "roof",
            _ => "room",
        };
        *of.entry((part, x.on.label())).or_default() += 1;
    }
    of.into_iter().map(|((part, id), n)| json!({ "id": id, "of": part, "note": no_place(n) })).collect()
}

/// What every one of these commands answers: what it was about, and the pieces `keys` as they are now.
fn reply(s: &Session, id: Value, keys: &[MemberKey]) -> Result<Value> {
    let model = &s.doc()?.arch;
    let frame = HouseFrame::make(model, None);
    let rows: Vec<Value> = frame.members().filter(|m| keys.contains(&m.key)).map(|m| row(model, m)).collect();
    let n = frame.sleeping().count();
    let mut out = json!({ "id": id, "members": rows, "sleeping": n });
    if n > 0 {
        out["note"] = json!(no_place(n));
    }
    Ok(out)
}

/// Works on the changes stored on the object of `host`; `None` when it stores none. Settings that are empty after it
/// are not stored.
fn with_edits<T>(model: &mut ArchModel, host: Host, f: impl FnOnce(&mut Vec<MemberEdit>) -> T) -> Option<T> {
    macro_rules! on {
        ($list:ident, $framing:ty) => {{
            let of = model.$list.iter_mut().find(|x| x.id == host.id)?;
            let mut own = of.framing.take().unwrap_or_default();
            let out = f(&mut own.edits);
            of.framing = (*own != <$framing>::default()).then_some(own);
            Some(out)
        }};
    }
    match host.framed {
        Framed::Wall => on!(walls, WallFraming),
        Framed::Floor | Framed::Ceiling => on!(rooms, RoomFraming),
        Framed::Roof => on!(roofs, RoofFraming),
        Framed::Level | Framed::Dormer => None,
    }
}

/// The changes stored on the object of `host`.
fn edits_on(model: &ArchModel, host: Host) -> &[MemberEdit] {
    let edits = match host.framed {
        Framed::Wall => model.wall(host.id).and_then(|w| w.framing.as_deref()).map(|f| &f.edits),
        Framed::Roof => model.roof(host.id).and_then(|r| r.framing.as_deref()).map(|f| &f.edits),
        Framed::Floor | Framed::Ceiling => model.room(host.id).and_then(|r| r.framing.as_deref()).map(|f| &f.edits),
        Framed::Level | Framed::Dormer => None,
    };
    edits.map_or(&[], Vec::as_slice)
}

/// How many changes by hand are stored on the object of `host`: a room's are those of its floor and its ceiling.
pub fn changes(model: &ArchModel, host: Host) -> usize {
    edits_on(model, host).len()
}

/// Stores what `f` makes of the changes on `host`, as one step.
fn store(cmd: &str, s: &mut Session, host: Host, f: impl FnOnce(&mut Vec<MemberEdit>)) -> Result<()> {
    // Tried first, so that nothing is left of what cannot be.
    let mut arch = s.doc()?.arch.clone();
    let checked = with_edits(&mut arch, host, |edits| {
        f(edits);
        edits_checked(edits)
    });
    match checked {
        None => return Err(bad(cmd, format!("the pieces of {} cannot be changed one by one: `id`", host.label()))),
        Some(checked) => checked.map_err(|e| bad(cmd, e))?,
    }
    let doc = s.doc_mut()?;
    doc.arch = arch;
    doc.touch_arch();
    Ok(())
}

/// The piece whose name is under `id`.
fn piece<'a>(cmd: &str, p: &Value, model: &ArchModel, frame: &'a HouseFrame) -> Result<&'a Member> {
    let text = p.get("id").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let text = text.ok_or_else(|| bad(cmd, "`id` must be the name of a piece in the member list, such as \"w0/stud@1.573\""))?;
    let key: MemberKey = text.parse().map_err(|e| bad(cmd, format!("`id`: {e}")))?;
    if key.host.framed == Framed::Wall && model.wall(key.host.id).is_none() {
        return Err(bad(cmd, format!("`id`: there is no wall {}", key.host.label())));
    }
    let name = key.to_string();
    frame.members().find(|m| m.key.to_string() == name).ok_or_else(|| bad(cmd, format!("`id`: there is no piece {name}")))
}

/// How far `p` is outside what the pieces of `host` lie in: 0 inside it.
fn outside(model: &ArchModel, host: Host, p: Vec2) -> f64 {
    let rings: Vec<&[Vec2]> = match host.framed {
        Framed::Roof => model.roof(host.id).iter().flat_map(|r| r.planes.iter().map(|p| p.ring.as_slice())).collect(),
        _ => model.rooms.iter().filter(|r| r.id == host.id).map(|r| r.polygon.as_slice()).collect(),
    };
    if rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, p)) {
        return 0.0;
    }
    let edge = |(a, b): (&Vec2, &Vec2)| {
        let (d, off) = (*b - *a, p - *a);
        let t = if d == Vec2::ZERO { 0.0 } else { (off.dot(d) / d.dot(d)).clamp(0.0, 1.0) };
        p.dist(*a + d * t)
    };
    rings.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1))).map(edge).fold(f64::INFINITY, f64::min)
}

/// The way a positive offset goes: along the wall towards its end, or to the left of the piece's run as one looks along
/// it to the east, or to the north when it runs straight north. `None` for an upright piece of a roof.
pub(super) fn offset_way(model: &ArchModel, m: &Member) -> Option<Vec2> {
    if m.key.host.framed == Framed::Wall {
        return model.wall(m.key.host.id).map(|w| (w.end - w.start).normalized());
    }
    let run = m.board.along.normalized();
    let back = run.x < -1e-9 || (run.x.abs() <= 1e-9 && run.y < 0.0);
    (run != Vec2::ZERO).then(|| if back { run.perp() * -1.0 } else { run.perp() })
}

/// The place `offset` from where the piece `m` lies, when that is in its wall, its room or its roof.
fn placed(cmd: &str, model: &ArchModel, m: &Member, offset: f64) -> Result<EditPlace> {
    let name = &m.key;
    let way = offset_way(model, m).ok_or_else(|| bad(cmd, format!("`offset`: {name} is upright and has no side to move to")))?;
    let (from, to) = (m.board.middle(), m.board.middle() + way * offset);
    if let Some(w) = model.wall(name.host.id).filter(|_| name.host.framed == Framed::Wall) {
        let u = (to - w.start).dot(way);
        let long = w.start.dist(w.end);
        return if (0.0..=long).contains(&u) {
            Ok(EditPlace::Along(u))
        } else {
            Err(bad(cmd, format!("`offset`: {name} would stand outside {}, which is {long:.3} m long", wall_label(w.id))))
        };
    }
    // A rim lies outside its room as it is laid out.
    if to.is_finite() && outside(model, name.host, to) <= outside(model, name.host, from) + 1e-6 {
        Ok(EditPlace::At([to.x, to.y]))
    } else {
        Err(bad(cmd, format!("`offset`: {name} would lie outside {}", name.host.label())))
    }
}

/// The size under `size`; the outer `None` when it is not given.
fn size_given(cmd: &str, p: &Value) -> Result<Option<Option<LumberSize>>> {
    let mut slot = None;
    size(cmd, p, "size", &mut slot)?;
    Ok(p.get("size").map(|_| slot))
}

fn is_added(edit: &MemberEdit, n: u32) -> bool {
    matches!(edit, MemberEdit::Add { id, .. } if *id == n)
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let frame = framed(EDIT, model)?;
    let m = piece(EDIT, p, model, &frame)?;
    let (offset, new) = (number(EDIT, p, "offset")?, size_given(EDIT, p)?);
    if offset.is_none() && new.is_none() {
        return Err(bad(EDIT, "nothing to change: give an `offset` or a `size`"));
    }
    let key = m.key;
    if let Place::Added(n) = key.place {
        let place = offset.map(|by| placed(EDIT, model, m, by)).transpose()?;
        store(EDIT, s, key.host, |edits| {
            for edit in edits.iter_mut().filter(|e| is_added(e, n)) {
                let MemberEdit::Add { at, size, .. } = edit else { continue };
                *at = place.unwrap_or(*at);
                *size = new.clone().unwrap_or(size.take());
            }
        })?;
        return reply(s, json!(key.to_string()), &[key]);
    }
    let was = frame.change_on(&key).cloned();
    let (mut to, mut own) = match &was {
        Some(MemberEdit::Change { to, size, .. }) => (*to, size.clone()),
        _ => (None, None),
    };
    if let Some(by) = offset {
        let laid = frame.laid_out(&key).unwrap_or(m);
        to = if by == 0.0 { None } else { Some(placed(EDIT, model, laid, by)?) };
    }
    if let Some(new) = new {
        own = new;
    }
    let on = key.piece().ok_or_else(|| bad(EDIT, format!("`id`: {key} has no place in the layout")))?;
    store(EDIT, s, key.host, |edits| {
        let now = (to.is_some() || own.is_some()).then_some(MemberEdit::Change { on, to, size: own });
        replace(edits, was.as_ref(), now);
    })?;
    reply(s, json!(key.to_string()), &[key])
}

/// Puts `now` in the place of `was`, or at the end.
fn replace(edits: &mut Vec<MemberEdit>, was: Option<&MemberEdit>, now: Option<MemberEdit>) {
    match (edits.iter().position(|e| Some(e) == was), now) {
        (Some(k), Some(now)) => edits[k] = now,
        (Some(k), None) => drop(edits.remove(k)),
        (None, now) => edits.extend(now),
    }
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let frame = framed(DELETE, model)?;
    let key = piece(DELETE, p, model, &frame)?.key;
    let was = frame.change_on(&key).cloned();
    store(DELETE, s, key.host, |edits| replace(edits, was.as_ref(), key.piece().map(|on| MemberEdit::Remove { on })))?;
    reply(s, json!(key.to_string()), &[])
}

/// The number of a label with the letter `letter`.
fn labelled(text: &str, letter: char) -> Option<ArchId> {
    text.trim().strip_prefix([letter, letter.to_ascii_uppercase()])?.parse().ok().map(ArchId)
}

/// The parts of the house the label `text` can mean: a wall, or a room and a roof.
fn hosts(model: &ArchModel, text: &str) -> Vec<Host> {
    if let Some(id) = labelled(text, 'w') {
        return model.wall(id).map(|_| Host::new(Framed::Wall, id)).into_iter().collect();
    }
    let Some(id) = labelled(text, 'r') else { return Vec::new() };
    let room = model.rooms.iter().any(|r| r.id == id).then_some([Framed::Floor, Framed::Ceiling]);
    let parts = room.into_iter().flatten().chain(model.roof(id).map(|_| Framed::Roof));
    parts.map(|part| Host::new(part, id)).collect()
}

fn run_add(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let frame = framed(ADD, model)?;
    let text = |key: &str, such: &str| {
        let given = p.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
        given.ok_or_else(|| bad(ADD, format!("`{key}` must be {such}")))
    };
    let on = text("on", "a wall, a room or a roof, such as \"w0\" or \"r0\"")?;
    let word = text("role", "a word of the member list, such as \"stud\", \"joist\" or \"rafter\"")?;
    let hosts = hosts(model, on);
    if hosts.is_empty() {
        return Err(bad(ADD, format!("`on`: there is no wall, room or roof {on}")));
    }
    // By its word in the list, or by the one in its id, which tells a ceiling's joists from a floor's.
    let is = |m: &&Member| m.key.role.word() == word || part_word(m.key.host.framed, m.key.role) == word;
    let of = |host: &Host| frame.members().filter(|m| m.key.host == *host).find(is).map(|m| (*host, m.key.role));
    let (host, role) = hosts.iter().find_map(of).ok_or_else(|| bad(ADD, format!("`role`: {on} has no {word}")))?;
    let at = place_given(p, model, host)?;
    let new = size_given(ADD, p)?.flatten();
    let mut added = BTreeSet::new();
    for edit in edits_on(model, host) {
        if let MemberEdit::Add { id, .. } = edit {
            added.insert(*id);
        }
    }
    let id = (0..=u32::MAX).find(|n| !added.contains(n)).unwrap_or_default();
    let role_word = part_word(host.framed, role).to_string();
    store(ADD, s, host, |edits| edits.push(MemberEdit::Add { id, role: role_word, at, size: new }))?;
    let key = MemberKey::new(host, role, Place::Added(id), 0);
    reply(s, json!(key.to_string()), &[key])
}

/// Where a piece is to be added: metres along a wall, a point in a room or under a roof.
fn place_given(p: &Value, model: &ArchModel, host: Host) -> Result<EditPlace> {
    let label = host.label();
    if let Some(w) = model.wall(host.id).filter(|_| host.framed == Framed::Wall) {
        let long = w.start.dist(w.end);
        let u = number(ADD, p, "at")?.filter(|u| (0.0..=long).contains(u));
        return u.map(EditPlace::Along).ok_or_else(|| bad(ADD, format!("`at` must be metres along {label}, from 0 to {long:.3}")));
    }
    let xy = p.get("at").and_then(Value::as_array).filter(|a| a.len() == 2);
    let point = xy.and_then(|a| Some(Vec2::new(a[0].as_f64()?, a[1].as_f64()?))).filter(|p| p.is_finite());
    let point = point.ok_or_else(|| bad(ADD, format!("`at` must be a point [x, y] in {label}")))?;
    if outside(model, host, point) > 1e-6 {
        return Err(bad(ADD, format!("`at` lies outside {label}")));
    }
    edit_place(Place::At(point)).ok_or_else(|| bad(ADD, "`at` is no place"))
}

fn run_reset(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let frame = framed(RESET, model)?;
    let asleep = match p.get("asleep").filter(|v| !v.is_null()) {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| bad(RESET, "`asleep` must be true or false"))?,
    };
    // A room and a roof can both be r0.
    let of: Option<&[Framed]> = match p.get("of").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(match v.as_str() {
            Some("wall") => &[Framed::Wall],
            Some("room") => &[Framed::Floor, Framed::Ceiling],
            Some("roof") => &[Framed::Roof],
            _ => return Err(bad(RESET, "`of` must be wall, room or roof")),
        }),
    };
    let ids = p.get("ids").filter(|v| !v.is_null());
    if ids.is_none() && !asleep {
        return Err(bad(RESET, "`ids` is missing: a list of walls, rooms and roofs such as [\"w0\", \"r0\"], or \"all\""));
    }
    let all = || {
        let walls = model.walls.iter().map(|w| wall_label(w.id));
        walls.chain(model.rooms.iter().map(|r| room_label(r.id))).chain(model.roofs.iter().map(|r| format!("r{}", r.id.0))).collect::<Vec<_>>()
    };
    let everything = ids.is_none_or(|v| v.as_str().is_some_and(|t| t.trim().eq_ignore_ascii_case("all")));
    let named: Vec<String> = match ids {
        None => all(),
        Some(Value::String(t)) if t.trim().eq_ignore_ascii_case("all") => all(),
        Some(Value::String(t)) => vec![t.clone()],
        Some(Value::Array(list)) if !list.is_empty() => {
            let text = |v: &Value| v.as_str().map(str::to_string).ok_or_else(|| bad(RESET, format!("`ids`: {v} is no wall, room or roof")));
            list.iter().map(text).collect::<Result<_>>()?
        }
        Some(_) => return Err(bad(RESET, "`ids` must be \"all\" or a list such as [\"w0\", \"r0\"]")),
    };
    let mut on: BTreeSet<Host> = BTreeSet::new();
    for label in &named {
        let found = hosts(model, label);
        if found.is_empty() {
            return Err(bad(RESET, format!("`ids`: there is no wall, room or roof {label}")));
        }
        let wanted: Vec<Host> = found.into_iter().filter(|h| of.is_none_or(|of| of.contains(&h.framed))).collect();
        if wanted.is_empty() && !everything {
            return Err(bad(RESET, format!("`of`: {label} is no such part of the house")));
        }
        on.extend(wanted);
    }
    let sleeping: Vec<(Host, MemberEdit)> = frame.sleeping().filter(|x| on.contains(&x.on)).map(|x| (x.on, x.edit.clone())).collect();
    let mut arch = model.clone();
    if asleep {
        for (host, edit) in sleeping {
            with_edits(&mut arch, host, |edits| replace(edits, Some(&edit), None));
        }
    } else {
        for host in on {
            with_edits(&mut arch, host, Vec::clear);
        }
    }
    if arch != *model {
        let doc = s.doc_mut()?;
        doc.arch = arch;
        doc.touch_arch();
    }
    reply(s, ids.cloned().unwrap_or(json!("all")), &[])
}

pub fn specs() -> Vec<CommandSpec> {
    use super::member_tool::start;
    vec![
        CommandSpec::new(ADD, "Add Framing Piece", run_add)
            .menu(&["Architecture", "Walls", "Framing Pieces", "Add Framing Piece"])
            .interactive(|s| start(s, ADD)),
        CommandSpec::new(EDIT, "Change Framing Piece", run_edit)
            .menu(&["Architecture", "Walls", "Framing Pieces", "Change Framing Piece"])
            .interactive(|s| start(s, EDIT)),
        CommandSpec::new(DELETE, "Delete Framing Piece", run_delete)
            .menu(&["Architecture", "Walls", "Framing Pieces", "Delete Framing Piece"])
            .interactive(|s| start(s, DELETE)),
        CommandSpec::new(RESET, "Reset Framing Changes", run_reset)
            .menu(&["Architecture", "Walls", "Framing Pieces", "Reset Framing Changes"])
            .interactive(|s| start(s, RESET)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 6 x 4 m with a window in w0, a gable roof and a frame.
    fn house() -> Session {
        let mut s = Session::new();
        let wall = json!({ "points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7 });
        for (id, p) in [
            ("wall", wall),
            ("window", json!({ "wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9 })),
            ("roomdetect", json!({})),
            ("roofauto", json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25 })),
            ("framing", json!({ "enabled": true })),
        ] {
            s.execute(id, &p).unwrap();
        }
        s
    }

    fn inspect(s: &mut Session) -> Value {
        s.execute("arch.inspect", &json!({ "framing": true, "members": true })).unwrap()["framing"].clone()
    }

    fn rows(s: &mut Session) -> Vec<Value> {
        inspect(s)["memberList"].as_array().unwrap().clone()
    }

    /// The first piece of `role` whose id starts with `start`, past the corner.
    fn first(s: &mut Session, start: &str, role: &str) -> Value {
        rows(s).into_iter().filter(|m| m["id"].as_str().unwrap().starts_with(start) && m["role"] == role).nth(2).unwrap()
    }

    fn at(m: &Value) -> f64 {
        m["at"].as_f64().unwrap()
    }

    #[test]
    fn a_stud_is_moved_sized_deleted_and_reset() {
        let mut s = house();
        let (bare, base) = (s.doc().unwrap().arch.clone(), rows(&mut s));
        let stud = first(&mut s, "w0/", "stud");
        let r = s.execute(EDIT, &json!({ "id": stud["id"], "offset": 0.1 })).unwrap();
        assert_eq!((&r["id"], &r["members"][0]["edited"], &r["sleeping"]), (&stud["id"], &json!("changed"), &json!(0)));
        assert!((at(&r["members"][0]) - at(&stud) - 0.1).abs() < 1e-9 && r["members"][0]["length"] == stud["length"], "{r}");
        let r = s.execute(EDIT, &json!({ "id": stud["id"], "size": "2x10" })).unwrap();
        assert_eq!((&r["members"][0]["size"], &r["members"][0]["length"]), (&json!("2x10"), &stud["length"]));
        assert!((at(&r["members"][0]) - at(&stud) - 0.1).abs() < 1e-9, "it stays where it was put: {r}");
        let others: Vec<Value> = rows(&mut s).into_iter().filter(|m| m["id"] != stud["id"]).collect();
        assert_eq!(others, base.iter().filter(|m| m["id"] != stud["id"]).cloned().collect::<Vec<_>>(), "no other moves");
        let r = s.execute(DELETE, &json!({ "id": stud["id"] })).unwrap();
        assert_eq!(r["members"], json!([]));
        assert_eq!(rows(&mut s), others);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(rows(&mut s).len(), base.len());
        s.execute(RESET, &json!({ "ids": ["w0"] })).unwrap();
        assert_eq!(rows(&mut s), base);
        assert_eq!(s.doc().unwrap().arch, bare, "nothing is stored any more");
    }

    #[test]
    fn a_second_offset_counts_from_the_laid_out_place() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        for (start, role) in [("w0/", "stud"), ("w0/", "header"), ("r0/joist", "joist"), ("r0/rafter", "rafter")] {
            let all = rows(&mut s);
            let m = all.iter().filter(|m| m["id"].as_str().unwrap().starts_with(start) && m["role"] == role).last().unwrap().clone();
            let off = |r: &Value| {
                let r = &r["members"][0];
                match m["at"].as_f64() {
                    Some(u) => at(r) - u,
                    None => {
                        let d = |k: usize| r["at"][k].as_f64().unwrap() - m["at"][k].as_f64().unwrap();
                        d(0).hypot(d(1))
                    }
                }
            };
            for by in [0.1, 0.05] {
                let r = s.execute(EDIT, &json!({ "id": m["id"], "offset": by })).unwrap();
                assert!((off(&r) - by).abs() < 1e-9, "{} {by}: {r}", m["id"]);
                assert!((r["members"][0]["length"].as_f64().unwrap() - m["length"].as_f64().unwrap()).abs() < 1e-9);
            }
            s.execute(EDIT, &json!({ "id": m["id"], "offset": 0 })).unwrap();
            assert_eq!(s.doc().unwrap().arch, bare, "{}: an offset of 0 takes the change back", m["id"]);
        }
    }

    #[test]
    fn what_cannot_be_is_refused_with_its_word() {
        let mut s = house();
        let id = first(&mut s, "w0/", "stud")["id"].clone();
        let bare = s.doc().unwrap().arch.clone();
        for (cmd, p, word) in [
            (EDIT, json!({ "id": "w0/stud@2.900", "offset": 0.1 }), "w0/stud@2.900"),
            (EDIT, json!({ "id": "w9/stud@1.000", "offset": 0.1 }), "w9"),
            (EDIT, json!({ "id": "nonsense", "offset": 0.1 }), "`id`"),
            (EDIT, json!({ "id": id }), "`offset`"),
            (EDIT, json!({ "id": id, "offset": 99 }), "`offset`"),
            (EDIT, json!({ "id": id, "offset": 1e308 }), "`offset`"),
            (EDIT, json!({ "id": id, "offset": "0.1x" }), "`offset`"),
            (EDIT, json!({ "id": id, "size": "0x0" }), "`size`"),
            (ADD, json!({ "on": "w0", "role": "rafter", "at": 1.0 }), "`role`"),
            (ADD, json!({ "on": "w0", "role": "stud", "at": -3 }), "`at`"),
            (ADD, json!({ "on": "w0", "role": "stud" }), "`at`"),
            (ADD, json!({ "on": "w7", "role": "stud", "at": 1.0 }), "w7"),
            (ADD, json!({ "on": "r0", "role": "joist", "at": [40, 2] }), "`at`"),
            (ADD, json!({ "on": "r0", "role": "joist", "at": 2 }), "`at`"),
            (DELETE, json!({ "id": ["w0"] }), "`id`"),
            (RESET, json!({}), "`ids`"),
            (RESET, json!({ "ids": [] }), "`ids`"),
            (RESET, json!({ "ids": ["w99"] }), "w99"),
            (RESET, json!({ "asleep": "yes" }), "`asleep`"),
            (RESET, json!({ "ids": "all", "of": "house" }), "`of`"),
            (RESET, json!({ "ids": ["w0"], "of": "roof" }), "`of`"),
        ] {
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            assert!(e.contains(word), "{cmd} {p}: {e}");
        }
        assert_eq!(s.doc().unwrap().arch, bare);
        s.execute("framing", &json!({ "enabled": false })).unwrap();
        for (cmd, p) in [(EDIT, json!({ "id": id, "offset": 0.1 })), (RESET, json!({ "ids": "all" }))] {
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            assert!(e.contains("the house has no frame yet: Framing turns it on"), "{e}");
        }
    }

    #[test]
    fn the_list_says_where_a_piece_is_and_who_changed_it() {
        let mut s = house();
        let base = rows(&mut s);
        assert!(base.iter().all(|m| m["edited"].is_null() && (m["at"].is_number() || m["at"].as_array().unwrap().len() == 2)));
        for m in base.iter().filter(|m| m["id"].as_str().unwrap().starts_with("w0/stud@")) {
            let laid: f64 = m["id"].as_str().unwrap()["w0/stud@".len()..].parse().unwrap();
            assert!((at(m) - laid).abs() < 1e-3, "{m}");
        }
        let header = base.iter().find(|m| m["id"].as_str().unwrap().starts_with("w0/header@o0")).unwrap();
        s.execute(EDIT, &json!({ "id": header["id"], "size": "2x12" })).unwrap();
        // In the middle of the window, far from every stud.
        let r = s.execute(ADD, &json!({ "on": "w0", "role": "stud", "at": 3.0, "size": "2x4" })).unwrap();
        let added = r["members"][0].clone();
        assert_eq!((&added["id"], &added["size"], &added["edited"]), (&json!("w0/stud@added0"), &json!("2x4"), &json!("added")));
        assert!((at(&added) - 3.0).abs() < 1e-9);
        let r = s.execute(EDIT, &json!({ "id": added["id"], "offset": -0.2, "size": null })).unwrap();
        assert!((at(&r["members"][0]) - 2.8).abs() < 1e-9 && r["members"][0]["size"] == "2x6", "{r}");
        let r = s.execute(ADD, &json!({ "on": "r0", "role": "ceiling-joist", "at": [3.1, 2.0] }));
        let ceiling = base.iter().any(|m| m["id"].as_str().unwrap().starts_with("r0/ceiling-joist"));
        assert_eq!(r.is_ok(), ceiling, "{r:?}");
        let r = s.execute(ADD, &json!({ "on": "r0", "role": "rafter", "at": [3.1, 1.0] })).unwrap();
        assert!(r["members"][0]["id"].as_str().unwrap().starts_with("r0/rafter@added"), "{r}");
        s.execute(DELETE, &json!({ "id": "w0/stud@added0" })).unwrap();
        assert!(rows(&mut s).iter().all(|m| m["id"] != "w0/stud@added0"));

        // Without the window the change of its header has no place, and is back with it.
        let gone = s.execute("opening.delete", &json!({ "id": "o0" })).unwrap();
        let f = inspect(&mut s);
        assert_eq!(f["sleeping"], json!([{ "id": header["id"], "on": "w0", "change": "changed" }]), "{gone}");
        assert!(f["notes"].as_array().unwrap().iter().any(|n| n["id"] == "w0" && n["note"] == "1 change has no place any more"), "{f}");
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(inspect(&mut s)["sleeping"], json!([]));
        s.execute("redo", &json!({})).unwrap();
        let r = s.execute(RESET, &json!({ "asleep": true })).unwrap();
        assert_eq!((&r["sleeping"], r.get("note")), (&json!(0), None));
        assert!(rows(&mut s).iter().any(|m| m["edited"] == "added"), "those that have a place stay");
    }
}
