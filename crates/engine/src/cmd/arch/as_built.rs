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
    // Ask first, from the shared borrow: in an unmarked drawing, or one already holding
    // its kept part, there is nothing to take or throw away, and no `make_mut` is owed.
    let needs_snapshot = !st.doc.arch.statuses.is_empty() && st.doc.arch.as_built.is_none();
    let needs_drop = st.doc.arch.statuses.is_empty() && st.doc.arch.as_built.is_some();
    if needs_snapshot || needs_drop {
        let d = std::sync::Arc::make_mut(&mut st.doc);
        if d.arch.snapshot_as_built() || d.arch.drop_as_built_if_unmarked() {
            // A snapshot or a drop is the whole story for this command: nothing about the
            // walls changed in the mark itself, and a later command follows them if they move.
            d.touch_arch();
            return;
        }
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
    // The kept part the command started from, not the one `kept` was cloned from above: the
    // two are the same at this point, but the carriers below are read against `before`.
    let before_kept = before.arch.as_built.clone().unwrap_or(kept.clone());
    let rigid = fit_rigid(&before_walls, &now_walls);
    let mut now_kept = kept;
    now_kept.rooms = follow_rooms(&before.arch, &st.doc.arch, &before_kept.rooms, &before_walls, &now_walls, rigid);
    let (roofs, covered) = follow_roofs(&st.doc.arch, &before_kept.roofs, &before_kept.covered_roofs, rigid);
    now_kept.roofs = roofs;
    now_kept.covered_roofs = covered;
    let d = std::sync::Arc::make_mut(&mut st.doc);
    if d.arch.as_built.as_ref() != Some(&now_kept) {
        d.arch.as_built = Some(now_kept);
        d.touch_arch();
    }
}

/// The kept rooms after the walls of the AsBuilt stage changed. When every AsBuilt wall went
/// by one rigid transform, the rooms go by it too — a move of a hundred metres leaves no
/// overlap to guess from, and a free room fills no face to re-detect. Otherwise they are
/// detected on the AsBuilt carrier of `now` and matched to the kept rooms of `before` by
/// [`rooms_follow`], so each room keeps its id, name, finish and hand edits and takes only
/// the outline its walls became.
fn follow_rooms(
    before: &ArchModel,
    now: &ArchModel,
    kept_rooms: &[cadcraft_doc::arch::Room],
    before_walls: &[cadcraft_doc::Wall],
    now_walls: &[cadcraft_doc::Wall],
    rigid: Option<cadcraft_geom::Mat3>,
) -> Vec<cadcraft_doc::arch::Room> {
    let mut before_carrier = as_built_model(before);
    before_carrier.rooms = kept_rooms.to_vec();
    let mut now_carrier = as_built_model(now);
    now_carrier.rooms = kept_rooms.to_vec();
    // Re-detecting the faces of `now` first, rather than transforming the old polygons,
    // gives the rooms the same coordinates the live rooms get: a polygon carried by the
    // transform keeps the rounding of the old one, and the digest can tell the difference.
    let moved_hint = moved_hint(before_walls, now_walls, rigid);
    let moved = moved_hint.as_ref().map(|(ids, m)| (ids.as_slice(), m));
    let changed = cadcraft_arch::room_follow::rooms_follow(&mut now_carrier, &before_carrier, moved);
    if let Some(m) = rigid
        && let Some(by) = cadcraft_doc::arch::transform::Placing::new(&m)
    {
        // A room that fills no face in `before` goes whole, as it does in the live model.
        for room in &mut now_carrier.rooms {
            if changed.contains(&room.id)
                || kept_rooms.iter().find(|k| k.id == room.id).is_some_and(|k| cadcraft_arch::room_follow::fills_a_face(&before_carrier, k))
            {
                continue;
            }
            by.transform_room(room);
        }
        cadcraft_arch::area::refresh_areas(&mut now_carrier);
    }
    now_carrier.rooms
}

/// The kept roofs after the walls of the AsBuilt stage changed: automatic roofs made again on a
/// carrier drawing whose walls are the AsBuilt stage and whose roofs are the kept ones, so a
/// demolished wall's roof follows and a new wall's roof never enters. A manual or hand-edited
/// roof goes by the rigid transform the walls went by, as it does in the live model; a
/// refresh alone would leave it standing where the walls were.
fn follow_roofs(
    now: &ArchModel,
    kept_roofs: &[cadcraft_doc::arch::Roof],
    kept_covered: &[cadcraft_doc::arch::Roof],
    rigid: Option<cadcraft_geom::Mat3>,
) -> (Vec<cadcraft_doc::arch::Roof>, Vec<cadcraft_doc::arch::Roof>) {
    let mut carrier = as_built_model(now);
    carrier.roofs = kept_roofs.to_vec();
    carrier.covered_roofs = kept_covered.to_vec();
    let mut drawing = Drawing::new_metric();
    drawing.arch = carrier;
    super::roofauto::refresh_auto_roofs_on(&mut drawing, |_| true);
    if let Some(m) = rigid
        && let Some(by) = cadcraft_doc::arch::transform::Placing::new(&m)
    {
        drawing.arch.roofs.iter_mut().chain(&mut drawing.arch.covered_roofs).filter(|r| r.manual || r.hand_edited).for_each(|r| by.transform_roof(r));
    }
    (drawing.arch.roofs, drawing.arch.covered_roofs)
}

/// The one rigid transform (`m`) that takes every wall of `before` to the wall of the same id
/// in `now`, or `None` when the walls did not all go by one (a wall added, removed, stretched
/// or thickened differently, or only some of them moved).
fn fit_rigid(before: &[cadcraft_doc::Wall], now: &[cadcraft_doc::Wall]) -> Option<cadcraft_geom::Mat3> {
    use cadcraft_geom::Vec2;
    if before.len() != now.len() {
        return None;
    }
    // A mirrored wall runs the other way: its stored start is the image of its old end.
    // Seed the fit from the first wall in either orientation, then let every wall match
    // in either orientation too.
    let (first_before, first_now) = (before.first()?, now.iter().find(|w| w.id == before[0].id)?);
    for (p0, q0, p1, q1) in [
        (first_before.start, first_now.start, first_before.end, first_now.end),
        (first_before.start, first_now.end, first_before.end, first_now.start),
    ] {
        if p1.dist(p0) <= 1e-9 {
            continue;
        }
        let (dp, dq) = (p1 - p0, q1 - q0);
        if (dp.len() - dq.len()).abs() > 1e-6 * dp.len().max(1.0) {
            continue;
        }
        let (u, up) = (dp.normalized(), dq.normalized());
        let v = u.perp();
        for vp in [up.perp(), -up.perp()] {
            let linear = |x: Vec2| up * x.dot(u) + vp * x.dot(v);
            let m = cadcraft_geom::Mat3 {
                a: linear(Vec2::new(1.0, 0.0)).x,
                b: linear(Vec2::new(1.0, 0.0)).y,
                c: linear(Vec2::new(0.0, 1.0)).x,
                d: linear(Vec2::new(0.0, 1.0)).y,
                e: q0.x - linear(p0).x,
                f: q0.y - linear(p0).y,
            };
            let takes = |b: &cadcraft_doc::Wall, n: &cadcraft_doc::Wall| {
                (m.apply(b.start).near(n.start, 1e-6) && m.apply(b.end).near(n.end, 1e-6))
                    || (m.apply(b.start).near(n.end, 1e-6) && m.apply(b.end).near(n.start, 1e-6))
            };
            if m.similarity_scale().is_some_and(|s| (s - 1.0).abs() < 1e-9)
                && before.iter().all(|b| now.iter().find(|n| n.id == b.id).is_some_and(|n| takes(b, n)))
            {
                return Some(m);
            }
        }
    }
    None
}

/// What [`rooms_follow`] takes when the walls did not all go by one rigid transform: the
/// common translation of the changed walls, when every changed wall went by the same one
/// (its start and its end alike), else the rigid fit (walls moved and thickened), else
/// nothing to guess from.
fn moved_hint(
    before: &[cadcraft_doc::Wall],
    now: &[cadcraft_doc::Wall],
    rigid: Option<cadcraft_geom::Mat3>,
) -> Option<(Vec<cadcraft_doc::ArchId>, cadcraft_geom::Mat3)> {
    let changed: Vec<(cadcraft_doc::ArchId, cadcraft_geom::Vec2, cadcraft_geom::Vec2)> = before
        .iter()
        .filter_map(|b| {
            let n = now.iter().find(|w| w.id == b.id)?;
            (b.start != n.start || b.end != n.end).then(|| (b.id, n.start - b.start, n.end - b.end))
        })
        .collect();
    if !changed.is_empty() && changed.iter().all(|(_, ds, de)| ds.near(changed[0].1, 1e-9) && de.near(changed[0].1, 1e-9)) {
        return Some((changed.iter().map(|(id, _, _)| *id).collect(), cadcraft_geom::Mat3::translate(changed[0].1)));
    }
    rigid.map(|m| (before.iter().map(|w| w.id).collect(), m))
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
    fn fit_rigid_finds_a_mirror_and_a_turn_but_not_a_stretch() {
        use cadcraft_doc::{ArchId, Wall};
        use cadcraft_geom::{Mat3, Vec2};
        let ring = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)];
        let before: Vec<_> = ring
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(ring[(i + 1) % 4].0, ring[(i + 1) % 4].1), 0.2);
                w.id = ArchId(i as u32);
                w
            })
            .collect();
        let mirrored: Vec<_> = before
            .iter()
            .map(|w| {
                let mut w = w.clone();
                (w.start, w.end) = (Vec2::new(-w.start.x, w.start.y), Vec2::new(-w.end.x, w.end.y));
                if w.start.x > w.end.x {
                    std::mem::swap(&mut w.start, &mut w.end);
                }
                w
            })
            .collect();
        assert_eq!(fit_rigid(&before, &mirrored), Some(Mat3::mirror(Vec2::ZERO, Vec2::new(0.0, 1.0))));
        let turned: Vec<_> = before
            .iter()
            .map(|w| {
                let mut w = w.clone();
                let m = Mat3::rotate_about(Vec2::new(5.0, 4.0), 30f64.to_radians());
                (w.start, w.end) = (m.apply(w.start), m.apply(w.end));
                w
            })
            .collect();
        assert!(fit_rigid(&before, &turned).is_some_and(|m| {
            m.apply(Vec2::new(1.0, 0.0)).near(Mat3::rotate_about(Vec2::new(5.0, 4.0), 30f64.to_radians()).apply(Vec2::new(1.0, 0.0)), 1e-9)
        }));
        let stretched: Vec<_> = before
            .iter()
            .map(|w| {
                let mut w = w.clone();
                w.end = Vec2::new(w.end.x + 1.0, w.end.y);
                w
            })
            .collect();
        assert_eq!(fit_rigid(&before, &stretched), None);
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
