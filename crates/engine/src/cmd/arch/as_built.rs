//! Keep the house as built (phase 39, item A3): after a command, take the snapshot when the
//! first remodel mark appears, throw it away when the last one goes, and follow existing and
//! demolished walls when they change. Runs in [`Session::after_command`](crate::Session::after_command),
//! after [`super::status::settle`], inside the command's own undo step — so undoing the first
//! mark takes the snapshot with it, and a refused command never touches it.
//!
//! The kept rooms follow on carrier models whose walls are the `AsBuilt` stage and whose rooms
//! are the kept ones (marks cleared, so [`rooms_follow`](cadcraft_arch::room_follow::rooms_follow)
//! reads the carrier as it stands and preserves each room's id, name, finish and hand edits).
//! The kept roofs are made again on a carrier drawing the same way. New objects never enter the
//! carriers, and the live rooms and roofs are never read from the kept part.

use std::sync::Arc;

use cadcraft_arch::stage::{Stage, as_built_model, at_stage};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::ArchModel;

use crate::Session;

/// After a command: snapshot, drop or follow the house as built.
pub(crate) fn settle(s: &mut Session, before: Option<&Arc<Drawing>>) {
    let (Some(before), Ok(st)) = (before, s.state_mut()) else { return };
    if Arc::ptr_eq(before, &st.doc) || before.arch_revision == st.doc.arch_revision {
        return;
    }
    // Snapshot from the drawing as it now stands when marks appeared without a kept part;
    // a second mark never resets it, and a drawing that has lost its last mark loses it.
    let changed = {
        let d = std::sync::Arc::make_mut(&mut st.doc);
        d.arch.snapshot_as_built() || d.arch.drop_as_built_if_unmarked()
    };
    if changed {
        // A snapshot or a drop is the whole story for this command: nothing about the walls
        // changed in the mark itself, and a later command follows them if they move.
        let d = std::sync::Arc::make_mut(&mut st.doc);
        d.touch_arch();
        return;
    }
    let Some(kept) = st.doc.arch.as_built.clone() else { return };
    if kept.rooms.is_empty() && kept.roofs.is_empty() && kept.covered_roofs.is_empty() {
        // A kept part with nothing in it (marked before any room or roof was made) follows
        // only when a wall appears that the AsBuilt stage would show; the carriers below
        // handle that too, but with nothing kept there is nothing to follow.
        return;
    }
    // Follow only when the walls of the AsBuilt stage changed: a new wall, an opening or a
    // room edit leaves the house as built exactly as it was.
    let before_walls: Vec<cadcraft_doc::Wall> = at_stage(&before.arch, Stage::AsBuilt).unwrap_or_else(|| before.arch.clone()).walls;
    let now_walls: Vec<cadcraft_doc::Wall> = at_stage(&st.doc.arch, Stage::AsBuilt).unwrap_or_else(|| st.doc.arch.clone()).walls;
    if before_walls == now_walls && before.arch.levels == st.doc.arch.levels {
        return;
    }
    let mut now_kept = kept;
    now_kept.rooms = follow_rooms(&before.arch, &st.doc.arch, &now_kept.rooms);
    let (roofs, covered) = follow_roofs(&st.doc.arch, &now_kept.roofs, &now_kept.covered_roofs);
    now_kept.roofs = roofs;
    now_kept.covered_roofs = covered;
    let d = std::sync::Arc::make_mut(&mut st.doc);
    if d.arch.as_built.as_ref() != Some(&now_kept) {
        d.arch.as_built = Some(now_kept);
        d.touch_arch();
    }
}

/// The kept rooms after the walls of the AsBuilt stage changed: detected on the AsBuilt carrier
/// of `now`, matched to the kept rooms of `before` by [`rooms_follow`], so each room keeps its
/// id, name, finish and hand edits and takes only the outline its walls became.
fn follow_rooms(before: &ArchModel, now: &ArchModel, kept_rooms: &[cadcraft_doc::arch::Room]) -> Vec<cadcraft_doc::arch::Room> {
    let mut before_carrier = as_built_model(before);
    before_carrier.rooms = kept_rooms.to_vec();
    let mut now_carrier = as_built_model(now);
    now_carrier.rooms = kept_rooms.to_vec();
    cadcraft_arch::room_follow::rooms_follow(&mut now_carrier, &before_carrier, None);
    now_carrier.rooms
}

/// The kept roofs after the walls of the AsBuilt stage changed: automatic roofs made again on a
/// carrier drawing whose walls are the AsBuilt stage and whose roofs are the kept ones, so a
/// demolished wall's roof follows and a new wall's roof never enters.
fn follow_roofs(
    now: &ArchModel,
    kept_roofs: &[cadcraft_doc::arch::Roof],
    kept_covered: &[cadcraft_doc::arch::Roof],
) -> (Vec<cadcraft_doc::arch::Roof>, Vec<cadcraft_doc::arch::Roof>) {
    let mut carrier = as_built_model(now);
    carrier.roofs = kept_roofs.to_vec();
    carrier.covered_roofs = kept_covered.to_vec();
    let mut drawing = Drawing::new_metric();
    drawing.arch = carrier;
    super::roofauto::refresh_auto_roofs_on(&mut drawing, |_| true);
    (drawing.arch.roofs, drawing.arch.covered_roofs)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::json;

    use super::*;
    use crate::Session;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2})).unwrap();
        s.execute("wall", &json!({"points": [[6, 0], [6, 8]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn areas(s: &mut Session, stage: Option<&str>) -> Vec<f64> {
        let mut p = json!({"rooms": true});
        if let Some(stage) = stage {
            p["stage"] = json!(stage);
        }
        let v = s.execute("arch.inspect", &p).unwrap();
        let mut areas: Vec<f64> =
            v["rooms"].as_array().unwrap().iter().map(|r| (r["interiorArea"].as_f64().unwrap() * 10000.0).round() / 10000.0).collect();
        areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
        areas
    }

    #[test]
    fn first_mark_snapshots_and_last_mark_drops() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        assert!(s.doc().unwrap().arch.as_built.is_some());
        assert_eq!(areas(&mut s, Some("asBuilt")), vec![29.64, 45.24]);
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "none"})).unwrap();
        assert!(s.doc().unwrap().arch.as_built.is_none());
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().arch.as_built.is_some(), "undo restores the snapshot with the mark");
    }

    #[test]
    fn a_new_wall_does_not_enter_the_kept_rooms() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("wall", &json!({"points": [[3, 0], [3, 8]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        assert_eq!(areas(&mut s, Some("asBuilt")), vec![29.64, 45.24]);
        assert_eq!(areas(&mut s, None), vec![21.84, 53.04]);
    }

    #[test]
    fn a_moved_existing_wall_moves_both_states() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("wall", &json!({"points": [[3, 0], [3, 8]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("arch.wall.move", &json!({"id": "w0", "distance": 1})).unwrap();
        assert_eq!(areas(&mut s, Some("asBuilt")), vec![25.84, 39.44]);
        assert_eq!(areas(&mut s, None), vec![19.04, 46.24]);
    }

    #[test]
    fn a_second_mark_does_not_reset_the_kept_rooms() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("wall", &json!({"points": [[3, 0], [3, 8]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        assert_eq!(areas(&mut s, Some("asBuilt")), vec![29.64, 45.24]);
    }
}
