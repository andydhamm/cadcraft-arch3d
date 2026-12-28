//! The floor of a garage is never wood. Whatever a command did, the rooms that are garages after it and were none before
//! lose the wood of their floor in the same step, and the reply names them. What lay in a garage already stays.

use std::sync::Arc;

use cadcraft_arch::garage::{GarageDoors, is_wood};
use cadcraft_doc::arch::{ArchId, ArchModel, Finish, MaterialRef, Surface, room_label};
use cadcraft_doc::{Drawing, Room};
use serde_json::{Value, json};

use crate::{Session, Snapshot};

fn paint_of(arch: &ArchModel, id: ArchId) -> Option<&MaterialRef> {
    arch.paints.get(&Surface::RoomFloor(id).key())?.material.as_ref()
}

/// Whether wood lies on the floor of `room`, painted or as its finish.
fn has_wood(arch: &ArchModel, room: &Room) -> bool {
    room.floor_finish == Some(Finish::Wood) || paint_of(arch, room.id).is_some_and(|m| is_wood(arch, m))
}

fn take_off(arch: &mut ArchModel, id: ArchId) {
    if paint_of(arch, id).is_some_and(|m| is_wood(arch, m)) {
        arch.paints.remove(&Surface::RoomFloor(id).key());
    }
    for r in arch.rooms.iter_mut().filter(|r| r.id == id && r.floor_finish == Some(Finish::Wood)) {
        r.floor_finish = None;
    }
}

/// The rooms that lose their wood as garages of `now`: those with wood that were no garage with wood in `before`, and
/// those whose wood went as the command made them one.
fn new_ones(before: &ArchModel, now: &ArchModel) -> Vec<ArchId> {
    let old = |r: &Room| before.room(r.id).filter(|b| has_wood(before, b));
    let wooden: Vec<(&Room, Option<&Room>)> = now.rooms.iter().map(|r| (r, old(r))).filter(|(r, old)| old.is_some() || has_wood(now, r)).collect();
    if wooden.is_empty() {
        return Vec::new();
    }
    let (doors, were) = (GarageDoors::of(now), GarageDoors::of(before));
    wooden.into_iter().filter(|(r, old)| doors.is_garage(r) && !old.is_some_and(|b| were.is_garage(b))).map(|(r, _)| r.id).collect()
}

/// The pass after every command: takes the wood off the floors of the rooms that became garages, and gives those rooms.
/// `before` is the drawing `uid` as the command found it.
pub(crate) fn settle(s: &mut Session, before: Option<&Arc<Drawing>>, uid: Option<u64>) -> Vec<ArchId> {
    let (Some(before), Ok(st)) = (before, s.state_mut()) else { return Vec::new() };
    if uid != Some(st.uid) || Arc::ptr_eq(before, &st.doc) || before.arch_revision == st.doc.arch_revision {
        return Vec::new();
    }
    let ids = new_ones(&before.arch, &st.doc.arch);
    if ids.iter().any(|id| st.doc.arch.room(*id).is_some_and(|r| has_wood(&st.doc.arch, r))) {
        let d = Arc::make_mut(&mut st.doc);
        ids.iter().for_each(|id| take_off(&mut d.arch, *id));
        d.touch_arch();
    }
    ids
}

/// Takes the materials that `arch` has got since `was` off the floors of its garages when they turn out to be wood: until its
/// model or picture came, nobody could tell. What was known to be wood there stays, as in [`settle`].
pub(crate) fn arrived(was: &ArchModel, arch: &mut ArchModel) -> Vec<ArchId> {
    let found = |r: &&Room| paint_of(arch, r.id).is_some_and(|m| is_wood(arch, m) && !is_wood(was, m));
    let wooden: Vec<&Room> = arch.rooms.iter().filter(found).collect();
    if wooden.is_empty() {
        return Vec::new();
    }
    let doors = GarageDoors::of(arch);
    let ids: Vec<ArchId> = wooden.into_iter().filter(|r| doors.is_garage(r)).map(|r| r.id).collect();
    ids.iter().for_each(|id| take_off(arch, *id));
    ids
}

/// What says that the wood of the garages `ids` is gone.
pub(crate) fn says(ids: &[ArchId]) -> String {
    let (names, one) = (ids.iter().map(|id| room_label(*id)).collect::<Vec<_>>().join(", "), ids.len() == 1);
    let who = if one { "is a garage: its floor can be" } else { "are garages: their floors can be" };
    format!("{names} {who} tile, carpet, cement, concrete or gravel, never wood. The wood is taken off.")
}

/// `reply` with the garages `ids` that lost their wood.
pub(crate) fn told(mut reply: Value, ids: &[ArchId]) -> Value {
    if ids.is_empty() {
        return reply;
    }
    if reply.is_null() {
        reply = json!({});
    }
    if let Some(o) = reply.as_object_mut() {
        o.insert("woodRemoved".into(), json!(ids.iter().map(|id| room_label(*id)).collect::<Vec<_>>()));
        let note = o.get("note").and_then(Value::as_str).map_or_else(|| says(ids), |n| format!("{n} {}", says(ids)));
        o.insert("note".into(), json!(note));
    }
    reply
}

/// Takes the library item `item`, which became wood, off the floors of the garages of the open drawing, as one step.
pub(super) fn item_is_wood(s: &mut Session, item: &str, label: &str) -> Vec<ArchId> {
    let Ok(st) = s.state_mut() else { return Vec::new() };
    let arch = &st.doc.arch;
    let doors = GarageDoors::of(arch);
    let laid = |r: &&Room| matches!(paint_of(arch, r.id), Some(MaterialRef::Item(id)) if id == item);
    let ids: Vec<ArchId> = arch.rooms.iter().filter(|r| laid(r) && doors.is_garage(r)).map(|r| r.id).collect();
    if ids.is_empty() {
        return ids;
    }
    let before = Snapshot { label: label.to_string(), doc: Arc::clone(&st.doc), selection: st.selection.clone() };
    let d = Arc::make_mut(&mut st.doc);
    for id in &ids {
        d.arch.paints.remove(&Surface::RoomFloor(*id).key());
    }
    d.touch_arch();
    st.push_undo(before);
    st.revision += 1;
    ids
}
