//! The `arch.wall.stretch` command: stretch one end of a wall and transitively
//! move every neighbour end that shared that point (one undo step).

use cadcraft_arch::drag_wall::{WallEndMove, WallMove, WallMoveRefusal};
use cadcraft_arch::join;
use cadcraft_arch::opening::{project_to_wall, validate_placement};
use cadcraft_doc::ArchId;
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::arch::MIN_WALL_LENGTH;
use crate::cmd::arch::wall_edit::change_walls;
use crate::cmd::{CommandSpec, bad, f64_req, point_req, str_param};
use crate::{EngineError, Result, Session};

/// Command specs for the arch wall stretch module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("arch.wall.stretch", "Stretch Wall", run_stretch).menu(&["Architecture", "Walls", "Stretch Wall"]),
        CommandSpec::new("arch.wall.move", "Move Wall", run_move).menu(&["Architecture", "Walls", "Move Wall"]),
    ]
}

/// The refusal sentence for a wall move the rule refused.
pub(crate) fn move_refusal_sentence(r: WallMoveRefusal) -> &'static str {
    match r {
        WallMoveRefusal::NoSuchWall => "That wall no longer exists.",
        WallMoveRefusal::Collapses => "The wall next to it would become too short.",
        WallMoveRefusal::NotStraight => "The wall has no length to move.",
    }
}

/// The neighbour end moves of `mv` with the end that really touches the moved wall.
///
/// `move_wall_parallel` names a neighbour's start for every update; a neighbour whose *end* meets
/// the moved wall (a loop of walls drawn head to tail) must move that end instead. The end that
/// lies on the wall's old centre line (a joined end or a tee) is the one that follows.
pub(crate) fn neighbour_moves(arch: &cadcraft_doc::ArchModel, wall: ArchId, mv: &WallMove) -> Vec<WallEndMove> {
    let Some(base) = arch.wall(wall) else { return Vec::new() };
    let on_base = |p: Vec2| {
        let d = base.end - base.start;
        let len = d.len();
        if len <= 1e-12 {
            return p.near(base.start, 1e-6);
        }
        let dir = d.normalized();
        let along = (p - base.start).dot(dir);
        along >= -1e-6 && along <= len + 1e-6 && (p - base.start).dot(dir.perp()).abs() <= 1e-6
    };
    let mut out: Vec<WallEndMove> = Vec::new();
    for m in &mv.neighbours {
        let Some(o) = arch.wall(m.wall) else { continue };
        let end_is_start = match (on_base(o.start), on_base(o.end)) {
            (true, false) => true,
            (false, true) => false,
            _ => m.end_is_start,
        };
        if !out.iter().any(|n| n.wall == m.wall && n.end_is_start == end_is_start) {
            let mut fixed = m.clone();
            fixed.end_is_start = end_is_start;
            out.push(fixed);
        }
    }
    out
}

/// Whether `distance` is a whole number of rule steps (the rule rounds to its step; the
/// command applies exactly what it is given, so it refuses anything the rule would round).
pub(crate) fn on_move_step(distance: f64) -> bool {
    let q = distance / move_step();
    q.is_finite() && (q - q.round()).abs() < 1e-9
}

fn move_step() -> f64 {
    cadcraft_arch::drag_wall::STEP
}

/// Re-project every opening hosted by a wall whose start changed so its world start stays put,
/// then check each adjusted opening still fits its wall. A failure refuses the whole edit.
/// `old_walls` holds every wall's `(id, start, end)` from before the edit.
fn keep_openings(arch: &mut cadcraft_doc::ArchModel, old_walls: &[(ArchId, Vec2, Vec2)], cmd: &str, verb: &str) -> Result<()> {
    // The loop holds an immutable borrow of `arch.openings`, so the new offsets are
    // collected first and applied once that borrow has ended.
    let mut reoffsets: Vec<(usize, f64)> = Vec::new();
    for (oi, o) in arch.openings.iter().enumerate() {
        if o.corner.is_some() {
            // A corner window follows its wall's end, not its world place: it is
            // settled back to the corner below, once the walls have moved.
            continue;
        }
        let Some((_, old_start, old_end)) = old_walls.iter().find(|(wid, _, _)| *wid == o.host) else {
            continue;
        };
        let new_start = match arch.wall(o.host) {
            Some(w) => w.start,
            None => *old_start,
        };
        if new_start == *old_start {
            continue;
        }
        let old_dir = (*old_end - *old_start).normalized();
        let old_world = *old_start + old_dir * o.offset;
        let new_offset = project_to_wall(arch, o.host, old_world)
            .ok_or_else(|| bad(cmd, format!("cannot project opening o{} onto wall w{}", o.id.0, o.host.0)))?;
        reoffsets.push((oi, new_offset));
    }
    for (oi, new_offset) in &reoffsets {
        if let Some(o) = arch.openings.get_mut(*oi) {
            o.offset = *new_offset;
        }
    }
    for (oi, _) in &reoffsets {
        let Some(o) = arch.openings.get(*oi) else { continue };
        let check_h = cadcraft_arch::opening::check_height(arch, o);
        if validate_placement(arch, o.host, o.offset, o.width, o.sill, check_h, o.kind, &o.opening_type(), Some(o.id)).is_err() {
            return Err(bad(cmd, format!("the {verb} would push o{} off w{}", o.id.0, o.host.0)));
        }
    }
    // Shortening a wall past a shutter's room is refused the same way, naming
    // the shutter and the missing metres, not only when the frame leaves.
    for o in arch.openings.iter().filter(|o| o.shutters.is_some()) {
        cadcraft_arch::shutters::check(arch, o).map_err(|e| bad(cmd, e))?;
    }
    for o in arch.openings.iter().filter(|o| o.window_box.is_some()) {
        cadcraft_arch::window_box::check(arch, o).map_err(|e| bad(cmd, e))?;
    }
    let _ = cadcraft_arch::corner::settle_corners(arch);
    // A corner pair that no longer fits its shortened walls refuses the whole move.
    let mut checked = std::collections::HashSet::new();
    for o in arch.openings.iter().filter(|o| o.corner.is_some()).cloned().collect::<Vec<_>>() {
        if !checked.insert(o.id) {
            continue;
        }
        if let Some(partner) = arch.opening(o.corner.as_ref().map(|c| c.other).unwrap_or(o.id)) {
            let post = o.corner.as_ref().map_or(0.0, |c| c.post);
            cadcraft_arch::corner::validate_corner(arch, &o, partner, post).map_err(|e| bad(cmd, e.0))?;
            if let Some(c) = &o.corner {
                checked.insert(c.other);
            }
        }
    }
    // Shift framing edits for walls whose start moved, so pieces stay where they are in the world.
    for (wid, old_start, _) in old_walls {
        let Some(w) = arch.walls.iter_mut().find(|w| w.id == *wid) else { continue };
        if w.start == *old_start || w.framing.as_ref().map_or(true, |f| f.edits.is_empty()) {
            continue;
        }
        let new_dir = (w.end - w.start).normalized();
        let shift_amt = (*old_start - w.start).dot(new_dir);
        if shift_amt.abs() > 1e-9 {
            if let Some(f) = w.framing.as_mut() {
                cadcraft_doc::arch::frame_edits::shift(&mut f.edits, shift_amt);
            }
        }
    }
    Ok(())
}

/// Run the `arch.wall.move` command: move a wall parallel to itself, its joined neighbours
/// following, in one undo step.
fn run_move(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arch.wall.move";
    let wall_str = str_param(p, "id").ok_or_else(|| bad(CMD, "`id` (e.g. \"w1\") is required"))?;
    let id: ArchId = wall_str.parse().map_err(|_| bad(CMD, format!("invalid wall id `{wall_str}`")))?;
    let distance = f64_req(CMD, p, "distance")?;
    if !on_move_step(distance) {
        return Err(bad(CMD, "Walls move in steps of 5 cm."));
    }

    // Work on a clone so a refused move never changes the document Arc.
    let (arch_after, moved) = {
        let doc = s.doc()?;
        if doc.layer("A-WALL").is_some_and(|l| l.locked) {
            return Err(bad(CMD, "The wall layer is locked."));
        }
        if doc.arch.wall(id).is_none() {
            return Err(bad(CMD, format!("no wall {id}")));
        }
        let result = cadcraft_arch::drag_wall::move_wall_parallel(&doc.arch, id, distance).map_err(|r| bad(CMD, move_refusal_sentence(r)))?;

        let mut arch = doc.arch.clone();
        let old_walls: Vec<(ArchId, Vec2, Vec2)> = arch.walls.iter().map(|w| (w.id, w.start, w.end)).collect();
        let mut moved = vec![id];
        if let Some(w) = arch.walls.iter_mut().find(|w| w.id == id) {
            w.start = result.start;
            w.end = result.end;
        }
        for n in &neighbour_moves(&doc.arch, id, &result) {
            if let Some(w) = arch.walls.iter_mut().find(|w| w.id == n.wall) {
                if n.end_is_start {
                    w.start = n.to;
                } else {
                    w.end = n.to;
                }
                if w.start.near(w.end, MIN_WALL_LENGTH) {
                    return Err(bad(CMD, move_refusal_sentence(WallMoveRefusal::Collapses)));
                }
            }
            if !moved.contains(&n.wall) {
                moved.push(n.wall);
            }
        }
        keep_openings(&mut arch, &old_walls, CMD, "move")?;
        (arch, moved)
    };

    change_walls(s, None, |m| {
        *m = arch_after;
        Ok(())
    })?;
    let d = s.doc()?;
    let (start, end) = d.arch.wall(id).map(|w| (w.start, w.end)).unwrap_or((Vec2::ZERO, Vec2::ZERO));
    Ok(json!({
        "wall": id.to_string(),
        "start": [start.x, start.y],
        "end": [end.x, end.y],
        "moved": moved.iter().map(|m| format!("w{}", m.0)).collect::<Vec<String>>(),
    }))
}

/// Run the `arch.wall.stretch` command from JSON parameters.
fn run_stretch(s: &mut Session, p: &Value) -> Result<Value> {
    // `id` names the wall to stretch.
    let wall_str = str_param(p, "id");
    let wall_str = match wall_str {
        Some(s) => s,
        None => return Err(bad("arch.wall.stretch", "`id` (e.g. \"w1\") is required")),
    };
    let id: ArchId = match wall_str.parse() {
        Ok(v) => v,
        Err(_) => return Err(bad("arch.wall.stretch", format!("invalid wall id `{wall_str}`"))),
    };

    // `end` selects which end of the wall to move.
    let end = match str_param(p, "end").map(|s| s.to_ascii_lowercase()) {
        Some(e) if e == "start" => join::End::Start,
        Some(e) if e == "end" => join::End::End,
        _ => return Err(bad("arch.wall.stretch", "`end` must be \"start\" or \"end\"")),
    };

    // `to` is the new world position of the moved end.
    let to = point_req("arch.wall.stretch", p, "to")?;

    // Validate on a clone so a refused drag never changes the document Arc
    // (Session::execute pushes an undo step whenever the Arc changes, even on Err).
    let (arch_after, moved) = {
        let doc = s.doc()?;
        let w = doc.arch.wall(id).ok_or_else(|| bad("arch.wall.stretch", format!("no wall {id}")))?;

        // Refuse to drag an end onto the wall's other end (would collapse it).
        let other = if end == join::End::Start { w.end } else { w.start };
        if to.near(other, MIN_WALL_LENGTH) {
            return Err(bad("arch.wall.stretch", "the dragged end would collapse the wall"));
        }

        let mut arch = doc.arch.clone();

        // Capture old starts and ends (owned values) before the stretch so the
        // openings' old world positions survive the in-place rewrite.
        let old_walls: Vec<(ArchId, Vec2, Vec2)> =
            arch.walls.iter().map(|w| (w.id, w.start, w.end)).map(|(wid, start, end)| (wid, start, end)).collect();

        let moved = join::stretch_wall(&mut arch, id, end, to).map_err(|e| EngineError::Other(e.to_string()))?;

        // Refuse if the drag would collapse any neighbour wall.
        for &mid in &moved {
            if let Some(w) = arch.wall(mid) {
                if w.start.near(w.end, MIN_WALL_LENGTH) {
                    return Err(bad("arch.wall.stretch", format!("the drag would collapse wall w{}", mid.0)));
                }
            }
        }

        keep_openings(&mut arch, &old_walls, "arch.wall.stretch", "stretch")?;

        (arch, moved)
    };

    // All checks passed — commit to the live document.
    change_walls(s, None, |m| {
        *m = arch_after;
        Ok(())
    })?;
    let d = s.doc()?;

    Ok(json!({
        "moved": moved.iter().map(|m| format!("w{}", m.0)).collect::<Vec<String>>(),
        "revision": d.arch_revision,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An L-shape with one extra wall: w0 = (0,0)-(10,0), w1 = (10,0)-(10,10),
    /// w2 = (10,10)-(20,10).
    fn make_l3() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command should succeed");
        s
    }

    #[test]
    fn arch_wall_stretch_moves_the_neighbour() {
        let mut s = make_l3();
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);
        let val = res.unwrap();
        let moved: Vec<String> = val["moved"]
            .as_array()
            .expect("moved should be an array")
            .iter()
            .map(|v| v.as_str().expect("moved entries must be strings"))
            .map(str::to_owned)
            .collect();
        assert!(moved.contains(&"w0".to_string()), "w0 should be in moved: {moved:?}");
        assert!(moved.contains(&"w1".to_string()), "w1 should be in moved: {moved:?}");

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        let w1 = d.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!((w0.end.x - 12.0).abs() < 1e-6, "w0.end.x = {}", w0.end.x);
        assert!((w1.start.x - 12.0).abs() < 1e-6, "w1.start.x = {}", w1.start.x);
    }

    #[test]
    fn arch_wall_stretch_bad_id_is_an_error() {
        let mut s = make_l3();

        // Unknown wall id.
        let r = s.execute("arch.wall.stretch", &json!({"id": "w99", "end": "end", "to": [1.0, 1.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "unknown id should be BadParams: {:?}", r);

        // Missing `id`.
        let r = s.execute("arch.wall.stretch", &json!({"end": "end", "to": [1.0, 1.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "missing wall should be BadParams: {:?}", r);

        // Invalid `end` value.
        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "middle", "to": [1.0, 1.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "bad end should be BadParams: {:?}", r);
    }

    #[test]
    fn arch_wall_stretch_refuses_to_collapse_a_neighbour() {
        let mut s = make_l3();
        let undo_before = s.state().expect("should have state").undo.len();

        // Drag w0's end to (10,10): w1.start is at (10,0) and also moves to (10,10),
        // collapsing w1 (start == end).
        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [10.0, 10.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "collapsing a neighbour should be BadParams: {:?}", r);

        // No undo step should have been pushed for the refused drag.
        assert_eq!(s.state().expect("should have state").undo.len(), undo_before, "failed stretch must not push an undo step");

        // w1.start must be unchanged.
        let d = s.doc_mut().expect("doc_mut should succeed");
        let w1 = d.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!((w1.start.x - 10.0).abs() < 1e-6 && w1.start.y.abs() < 1e-6, "w1.start should still be (10, 0): ({}, {})", w1.start.x, w1.start.y);
    }

    #[test]
    fn arch_wall_stretch_rejects_degenerate_drag() {
        let mut s = make_l3();
        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [0.0, 0.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "degenerate drag should be BadParams: {:?}", r);

        // Model unchanged: w0.end is still (10, 0).
        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        assert!((w0.end.x - 10.0).abs() < 1e-6, "w0.end.x should still be 10: {}", w0.end.x);
    }

    /// A session with a single 5000-unit wall and a window on it.
    fn make_long_wall_with_window() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [5000.0, 0.0]]})).expect("wall command");
        s.execute("window", &json!({"wall": "w0", "offset": 2000.0, "width": 900.0, "height": 2.0, "sill": 0.6})).expect("window command");
        s
    }

    #[test]
    fn stretching_a_walls_start_keeps_its_openings_in_place() {
        let mut s = make_long_wall_with_window();
        let rev_before = s.doc().expect("doc").arch_revision;

        // Stretch w0's start from (0, 0) to (-1000, 0): window's offset should
        // grow by 1000 while its world start stays at (2000, 0).
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [-1000.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start.x + 1000.0).abs() < 1e-6, "w0.start.x should be -1000: {}", w0.start.x);
        assert!((w0.end.x - 5000.0).abs() < 1e-6, "w0.end.x should be unchanged: {}", w0.end.x);

        let window = d.arch.opening(ArchId(0)).expect("window");
        assert!((window.offset - 3000.0).abs() < 1e-6, "window offset should be 3000 (2000 + 1000 shift): {}", window.offset);
        assert!((w0.start + Vec2::new(window.offset, 0.0) - Vec2::new(2000.0, 0.0)).len() < 1e-6, "window world start should still be (2000, 0)");
        assert!(d.arch_revision != rev_before, "a successful stretch must bump arch_revision");
    }

    #[test]
    fn a_stretch_that_leaves_an_opening_off_its_wall_is_refused() {
        let mut s = make_long_wall_with_window();
        let rev_before = s.doc().expect("doc").arch_revision;

        // Stretch start to (2500, 0): the window (world 2000) would land at
        // offset -500, before the wall start.
        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [2500.0, 0.0]}));
        let err = r.expect_err("stretch that leaves the window off the wall should fail");
        assert!(err.to_string().contains("o0") && err.to_string().contains("w0"), "error should name the opening and wall, got: {}", err);

        // Drawing untouched: start, offset and revision all unchanged.
        assert_eq!(s.doc().expect("doc").arch_revision, rev_before, "revision must be unchanged");
        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start.x - 0.0).abs() < 1e-6 && w0.start.y.abs() < 1e-6, "w0.start should still be (0, 0): ({}, {})", w0.start.x, w0.start.y);
        assert!((d.arch.opening(ArchId(0)).expect("window").offset - 2000.0).abs() < 1e-6, "offset should still be 2000");
    }

    #[test]
    fn a_neighbour_whose_start_moves_keeps_its_openings() {
        let mut s = Session::new();
        // w0 = (0,0)-(10,0), w1 = (10,0)-(10,10), w2 = (10,10)-(10,20): w2 is a
        // collinear continuation of w1, so sliding w2's start along the shared
        // axis does not rotate the wall.
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [10.0, 20.0]]})).expect("wall command");
        s.execute("door", &json!({"wall": "w2", "offset": 5.0, "width": 1.0, "height": 2.1})).expect("door on w2");

        // Door's world start is (10, 15). Stretch w1's end (10, 10) along w1 to
        // (10, 12); w2's start follows to (10, 12) and the door must keep its
        // world position.
        let res = s.execute("arch.wall.stretch", &json!({"id": "w1", "end": "end", "to": [10.0, 12.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let door = d.arch.opening(ArchId(0)).expect("door");
        assert!((d.arch.wall(ArchId(2)).expect("w2").start - Vec2::new(10.0, 12.0)).len() < 1e-6, "w2.start should have moved to (10, 12)");
        let door_world = d.arch.wall(ArchId(2)).expect("w2").start
            + (d.arch.wall(ArchId(2)).expect("w2").end - d.arch.wall(ArchId(2)).expect("w2").start).normalized() * door.offset;
        assert!((door_world - Vec2::new(10.0, 15.0)).len() < 1e-5, "door world start should still be (10, 15): ({}, {})", door_world.x, door_world.y);
    }

    #[test]
    fn stretching_the_end_keeps_offsets() {
        let mut s = make_long_wall_with_window();

        // Stretching the end grip must keep existing offsets (unshifted wall).
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [6000.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.end.x - 6000.0).abs() < 1e-6, "w0.end.x should be 6000: {}", w0.end.x);
        assert!((w0.start.x).abs() < 1e-6, "w0.start must stay at (0, 0)");
        assert!((d.arch.opening(ArchId(0)).expect("window").offset - 2000.0).abs() < 1e-6, "offset should still be 2000");
    }

    #[test]
    fn stretching_start_with_multiple_openings() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [100.0, 0.0]]})).expect("wall command");
        s.execute("window", &json!({"wall": "w0", "offset": 10.0, "width": 2.0, "height": 1.5, "sill": 0.9})).expect("window 1");
        s.execute("door", &json!({"wall": "w0", "offset": 50.0, "width": 1.0, "height": 2.1})).expect("door");
        s.execute("window", &json!({"wall": "w0", "offset": 80.0, "width": 2.0, "height": 1.5, "sill": 0.9})).expect("window 2");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [-5.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start.x + 5.0).abs() < 1e-6, "w0.start.x should be -5: {}", w0.start.x);

        let w1 = d.arch.opening(ArchId(0)).expect("window 1");
        assert!((w1.offset - 15.0).abs() < 1e-6, "window 1 offset should be 15: {}", w1.offset);
        let door = d.arch.opening(ArchId(1)).expect("door");
        assert!((door.offset - 55.0).abs() < 1e-6, "door offset should be 55: {}", door.offset);
        let w2 = d.arch.opening(ArchId(2)).expect("window 2");
        assert!((w2.offset - 85.0).abs() < 1e-6, "window 2 offset should be 85: {}", w2.offset);
    }

    #[test]
    fn stretching_start_with_nan_to_is_an_error() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");

        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [f64::NAN, 0.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "NaN in to should be BadParams: {:?}", r);
    }

    #[test]
    fn stretching_start_with_huge_coordinates() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [1e9, 0.0]]})).expect("wall command");
        s.execute("window", &json!({"wall": "w0", "offset": 5e8, "width": 900.0, "height": 2.0, "sill": 0.6})).expect("window");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [-1e8, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start.x + 1e8).abs() < 1e-3, "w0.start.x should be -1e8: {}", w0.start.x);

        let window = d.arch.opening(ArchId(0)).expect("window");
        assert!((window.offset - 6e8).abs() < 1e-3, "window offset should be 6e8: {}", window.offset);
    }

    #[test]
    fn stretching_start_of_vertical_wall_keeps_openings() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [0.0, 10.0]]})).expect("wall command");
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 2.0, "height": 1.5, "sill": 0.9})).expect("window");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [0.0, -2.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start.y + 2.0).abs() < 1e-6, "w0.start.y should be -2: {}", w0.start.y);

        let window = d.arch.opening(ArchId(0)).expect("window");
        assert!((window.offset - 5.0).abs() < 1e-6, "window offset should be 5: {}", window.offset);
    }

    #[test]
    fn stretching_start_past_an_opening_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        s.execute("window", &json!({"wall": "w0", "offset": 1.0, "width": 1.0, "height": 1.5, "sill": 0.9})).expect("window");

        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [1.5, 0.0]}));
        let err = r.expect_err("stretch that pushes window off the wall should fail");
        assert!(err.to_string().contains("o0") && err.to_string().contains("w0"), "error should name the opening and wall, got: {}", err);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!(w0.start.x.abs() < 1e-6 && w0.start.y.abs() < 1e-6, "w0.start should still be (0, 0)");
        assert!((d.arch.opening(ArchId(0)).expect("window").offset - 1.0).abs() < 1e-6, "offset should still be 1.0");
    }

    #[test]
    fn stretching_start_with_opening_at_start() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        // Door centred at the start-valid minimum; with a 1.0 m door, the rough span
        // is [0.44, 1.56], so the centre must sit at least 0.8 m from the wall start.
        s.execute("door", &json!({"wall": "w0", "offset": 0.8, "width": 1.0, "height": 2.1})).expect("door at start");

        // Stretch start to (-1, 0): the door stays centred and moves with the wall.
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [-1.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let door = d.arch.opening(ArchId(0)).expect("door");
        assert!((door.offset - 1.8).abs() < 1e-6, "door offset should be 1.8: {}", door.offset);
    }

    #[test]
    fn stretching_end_with_opening_at_end() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        // Door near the end
        s.execute("door", &json!({"wall": "w0", "offset": 8.8, "width": 1.0, "height": 2.1})).expect("door at end");

        // Stretch end to (12, 0): door offset should stay 8.8
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let door = d.arch.opening(ArchId(0)).expect("door");
        assert!((door.offset - 8.8).abs() < 1e-6, "door offset should be 8.8: {}", door.offset);
    }

    #[test]
    fn stretching_t_junction_stem_with_opening() {
        let mut s = Session::new();
        // w0 = (0,0)-(10,0), w1 = (5,0)-(5,10) (T-junction)
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall w0");
        s.execute("wall", &json!({"points": [[5.0, 0.0], [5.0, 10.0]]})).expect("wall w1");
        // Door on w1 at offset 5
        s.execute("door", &json!({"wall": "w1", "offset": 5.0, "width": 1.0, "height": 2.1})).expect("door on w1");

        // Stretch w0's end to (12, 0): w1 is not affected (it's not connected to w0's end)
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let door = d.arch.opening(ArchId(0)).expect("door");
        // w1 is unchanged, so the door offset should be unchanged
        assert!((door.offset - 5.0).abs() < 1e-6, "door offset should be 5.0: {}", door.offset);
    }

    #[test]
    fn arch_wall_stretch_isolated_wall() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [15.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.end.x - 15.0).abs() < 1e-6, "w0.end.x should be 15: {}", w0.end.x);
    }

    #[test]
    fn arch_wall_stretch_collinear_walls() {
        let mut s = Session::new();
        // w0 = (0,0)-(10,0), w1 = (10,0)-(20,0): collinear
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]]})).expect("wall command");

        // Stretch w0's end to (12, 0): w1's start should move to (12, 0)
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        assert!((w0.end.x - 12.0).abs() < 1e-6, "w0.end.x should be 12: {}", w0.end.x);
        assert!((w1.start.x - 12.0).abs() < 1e-6, "w1.start.x should be 12: {}", w1.start.x);
    }

    #[test]
    fn arch_wall_stretch_with_door_at_shared_point() {
        let mut s = Session::new();
        // w0 = (0,0)-(10,0), w1 = (10,0)-(10,10)
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");
        // The door is centred on the wall: a 1.0 m door with a rough span of 1.12 can sit
        // at offset 0.8 on the start segment, and the stretch keeps it on the new wall axis.
        s.execute("door", &json!({"wall": "w1", "offset": 0.8, "width": 1.0, "height": 2.1})).expect("door on w1");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        let door = d.arch.opening(ArchId(0)).expect("door");
        let door_world = w1.start + (w1.end - w1.start).normalized() * door.offset;
        assert!(
            (door_world - Vec2::new(11.76923076923077, 1.153846153846154)).len() < 1e-6,
            "door world position should stay on the stretched wall axis: ({}, {})",
            door_world.x,
            door_world.y
        );
        assert!((door.offset - 1.1766968108291043).abs() < 1e-6, "door offset should follow the stretched wall axis: {}", door.offset);
    }

    #[test]
    fn arch_wall_stretch_with_door_far_from_shared_point() {
        let mut s = Session::new();
        // w0 = (0,0)-(10,0), w1 = (10,0)-(10,10)
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");
        // Door at offset 5 on w1 (middle of the wall)
        s.execute("door", &json!({"wall": "w1", "offset": 5.0, "width": 1.0, "height": 2.1})).expect("door on w1");

        // Stretch w0's end to (10, 2): w1's start moves to (10, 2), w1 stays vertical,
        // door's world position should stay at (10, 5) with offset adjusted to 3.
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [10.0, 2.0]}));
        assert!(matches!(res, Ok(_)), "stretch should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        let door = d.arch.opening(ArchId(0)).expect("door");
        // Door's world position is preserved at (10, 5); offset adjusted from 5 to 3
        let door_world = w1.start + (w1.end - w1.start).normalized() * door.offset;
        assert!((door_world - Vec2::new(10.0, 5.0)).len() < 1e-6, "door world start should be (10, 5): ({}, {})", door_world.x, door_world.y);
        assert!((door.offset - 3.0).abs() < 1e-6, "door offset should be 3.0: {}", door.offset);
    }

    /// A U of three walls: w0 (0,10)-(0,0), w1 (0,0)-(10,0), w2 (10,0)-(10,10).
    fn make_u(rise: f64) -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, rise], [0.0, 0.0], [10.0, 0.0], [10.0, rise]]})).expect("wall command");
        s
    }

    fn pt(s: &Session, wall: u32, start: bool) -> Vec2 {
        let w = s.doc().expect("doc").arch.wall(ArchId(wall)).expect("wall").clone();
        if start { w.start } else { w.end }
    }

    #[test]
    fn wall_move_stretches_both_neighbours_in_one_undo_step() {
        let mut s = make_u(10.0);
        let undo_before = s.state().expect("state").undo.len();
        let r = s.execute("arch.wall.move", &json!({"id": "w1", "distance": 1.0})).expect("move");
        assert_eq!(s.state().expect("state").undo.len(), undo_before + 1, "one undo step");
        let moved: Vec<&str> = r["moved"].as_array().expect("moved").iter().filter_map(Value::as_str).collect();
        for id in ["w0", "w1", "w2"] {
            assert!(moved.contains(&id), "{id} in {moved:?}");
        }
        assert_eq!(r["wall"], "w1");
        assert!((pt(&s, 1, true) - Vec2::new(0.0, 1.0)).len() < 1e-9);
        assert!((pt(&s, 1, false) - Vec2::new(10.0, 1.0)).len() < 1e-9);
        assert!((pt(&s, 0, false) - Vec2::new(0.0, 1.0)).len() < 1e-9, "w0 end follows");
        assert!((pt(&s, 2, true) - Vec2::new(10.0, 1.0)).len() < 1e-9, "w2 start follows");

        s.execute("undo", &json!({})).expect("undo");
        assert!((pt(&s, 1, true) - Vec2::ZERO).len() < 1e-9, "one undo restores the lot");
        assert!((pt(&s, 0, false) - Vec2::ZERO).len() < 1e-9);
        assert!((pt(&s, 2, true) - Vec2::new(10.0, 0.0)).len() < 1e-9);
    }

    #[test]
    fn wall_move_keeps_openings_on_their_walls() {
        let mut s = make_u(10.0);
        s.execute("door", &json!({"wall": "w2", "offset": 5.0, "width": 1.0, "height": 2.1})).expect("door on w2");
        s.execute("window", &json!({"wall": "w1", "offset": 5.0, "width": 1.0, "height": 1.5, "sill": 0.9})).expect("window on w1");
        s.execute("arch.wall.move", &json!({"id": "w1", "distance": 1.0})).expect("move");

        let d = s.doc().expect("doc");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        let window = d.arch.opening(ArchId(1)).expect("window");
        assert_eq!(window.host, ArchId(1));
        assert!((window.offset - 5.0).abs() < 1e-9, "window slides with its wall");
        assert!((w1.start + (w1.end - w1.start).normalized() * window.offset - Vec2::new(5.0, 1.0)).len() < 1e-9);

        // The door's world point (10, 5) stays put; w2 now starts at (10, 1).
        let w2 = d.arch.wall(ArchId(2)).expect("w2");
        let door = d.arch.opening(ArchId(0)).expect("door");
        assert!((w2.start + (w2.end - w2.start).normalized() * door.offset - Vec2::new(10.0, 5.0)).len() < 1e-9);
        assert!((door.offset - 4.0).abs() < 1e-9, "offset shortened by the neighbour's new start: {}", door.offset);
    }

    #[test]
    fn wall_move_refuses_a_collapse_with_a_sentence() {
        let mut s = make_u(0.5);
        let undo_before = s.state().expect("state").undo.len();
        let rev = s.doc().expect("doc").arch_revision;
        let err = s.execute("arch.wall.move", &json!({"id": "w1", "distance": 0.5})).expect_err("collapse refused");
        assert!(err.to_string().contains("The wall next to it would become too short."), "{err}");
        assert_eq!(s.state().expect("state").undo.len(), undo_before, "no undo step");
        assert_eq!(s.doc().expect("doc").arch_revision, rev);
        assert!((pt(&s, 1, true) - Vec2::ZERO).len() < 1e-9, "wall untouched");
    }

    #[test]
    fn wall_move_rejects_hostile_params() {
        let mut s = make_u(10.0);
        let undo_before = s.state().expect("state").undo.len();
        let cases = [
            json!({}),
            json!({"id": "w1"}),
            json!({"distance": 1.0}),
            json!({"id": "w1", "distance": null}),
            json!({"id": "w1", "distance": "1"}),
            json!({"id": "w1", "distance": [1.0]}),
            json!({"id": "w1", "distance": 0.03}),
            json!({"id": "w99", "distance": 1.0}),
            json!({"id": "", "distance": 1.0}),
            json!({"id": 7, "distance": 1.0}),
            json!({"id": "w1", "distance": 1e300}),
            json!({"id": "w1", "distance": -1e308}),
        ];
        for c in cases {
            let r = s.execute("arch.wall.move", &c);
            assert!(matches!(r, Err(EngineError::BadParams { .. })), "{c} should be refused: {r:?}");
        }
        assert_eq!(s.state().expect("state").undo.len(), undo_before, "refusals push no undo step");
        assert!((pt(&s, 1, true) - Vec2::ZERO).len() < 1e-9);
    }

    /// The `id` parameter names the stretched wall.
    #[test]
    fn arch_wall_stretch_accepts_id_param() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");

        // `id` names the stretched wall.
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "id param should be accepted: {:?}", res);

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        let w1 = d.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!((w0.end.x - 12.0).abs() < 1e-6, "w0.end.x should be 12: {}", w0.end.x);
        assert!((w1.start.x - 12.0).abs() < 1e-6, "w1.start.x should be 12: {}", w1.start.x);

        // The reply's `moved` list must name both the stretched and the following wall.
        let reply = res.expect("res should be Ok");
        let moved: Vec<String> = reply["moved"]
            .as_array()
            .expect("moved should be an array")
            .iter()
            .map(|v| v.as_str().expect("moved entries must be strings").to_string())
            .collect();
        assert!(moved.contains(&"w0".to_string()), "w0 should be in moved: {moved:?}");
        assert!(moved.contains(&"w1".to_string()), "w1 should be in moved: {moved:?}");
    }

    /// The `end` keyword is case-insensitive (the command lowercases it before matching).
    #[test]
    fn arch_wall_stretch_accepts_uppercase_end() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");

        // "END", "End" and "end" all mean End::End.
        for e in ["END", "End", "end"] {
            let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": e, "to": [12.0, 0.0]}));
            assert!(matches!(r, Ok(_)), "end={e} should be accepted: {:?}", r);
        }

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        let w1 = d.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!((w0.end.x - 12.0).abs() < 1e-6, "w0.end.x should be 12: {}", w0.end.x);
        assert!((w1.start.x - 12.0).abs() < 1e-6, "w1.start.x should be 12: {}", w1.start.x);
    }

    /// Moving the end of a single (unconnected) wall off its own axis rotates it in
    /// place: the start is fixed, the end lands exactly on the requested point.
    #[test]
    fn arch_wall_stretch_isolated_perpendicular() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [5.0, 5.0]}));
        assert!(matches!(res, Ok(_)), "perpendicular stretch should succeed: {:?}", res);

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        assert!((w0.end - Vec2::new(5.0, 5.0)).len() < 1e-6, "w0.end should be (5, 5): ({}, {})", w0.end.x, w0.end.y);
        assert!((w0.start - Vec2::new(0.0, 0.0)).len() < 1e-6, "w0.start should be unchanged: ({}, {})", w0.start.x, w0.start.y);
    }

    /// Dragging an end onto its own *current* position is a valid no-op: the degenerate
    /// guard compares against the *other* end, so the wall is not collapsed.
    #[test]
    fn arch_wall_stretch_to_current_end_is_a_no_op() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");

        // w0.end is (10, 0); dragging it to (10, 0) must succeed and change nothing.
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [10.0, 0.0]}));
        assert!(matches!(res, Ok(_)), "stretch onto the current end should succeed: {:?}", res);

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0 should exist");
        assert!((w0.end - Vec2::new(10.0, 0.0)).len() < 1e-6, "w0.end should be unchanged: ({}, {})", w0.end.x, w0.end.y);
        assert!((w0.start - Vec2::new(0.0, 0.0)).len() < 1e-6, "w0.start should be unchanged: ({}, {})", w0.start.x, w0.start.y);
    }

    /// The reply must carry `moved` (an array) and `revision` (an integer), and the
    /// revision must advance past the pre-stretch value.
    #[test]
    fn arch_wall_stretch_reply_carries_revision_and_moved() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");
        let rev_before = s.doc().expect("doc").arch_revision;

        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        let reply = res.expect("stretch should succeed: {res:?}");

        assert!(reply["revision"].as_i64().is_some(), "reply must carry an integer `revision`: {:?}", reply);
        assert!(reply["moved"].is_array(), "reply must carry a `moved` array: {:?}", reply);
        assert_ne!(reply["revision"].as_i64(), Some(rev_before as i64), "revision must advance after a stretch: {reply:?}",);
    }

    /// A forward stretch followed by an inverse one restores the original join: this
    /// pins the "neighbours follow, and follow back" round-trip invariant.
    #[test]
    fn arch_wall_stretch_round_trip_restores_neighbour() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");

        // Forward: w0's end moves to (12, 0); w1's start follows.
        let r1 = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(r1, Ok(_)), "forward stretch should succeed: {:?}", r1);

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w1a = d.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!(
            (w1a.start - Vec2::new(12.0, 0.0)).len() < 1e-6,
            "after forward stretch w1.start should be (12, 0): ({}, {})",
            w1a.start.x,
            w1a.start.y
        );

        // Back: w0's end returns to (10, 0); w1's start follows back.
        let r2 = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [10.0, 0.0]}));
        assert!(matches!(r2, Ok(_)), "back stretch should succeed: {:?}", r2);

        let d2 = s.doc_mut().expect("doc_mut should succeed");
        let w0b = d2.arch.wall(ArchId(0)).expect("w0 should exist");
        let w1b = d2.arch.wall(ArchId(1)).expect("w1 should exist");
        assert!((w0b.end - Vec2::new(10.0, 0.0)).len() < 1e-6, "after back stretch w0.end should be (10, 0): ({}, {})", w0b.end.x, w0b.end.y);
        assert!((w1b.start - Vec2::new(10.0, 0.0)).len() < 1e-6, "after back stretch w1.start should be (10, 0): ({}, {})", w1b.start.x, w1b.start.y);
    }

    /// A non-finite `to` when moving the *end* grip is refused (mirrors the `start`-side
    /// NaN test) and leaves both the model and the undo history untouched.
    #[test]
    fn arch_wall_stretch_nan_end_to_is_an_error() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        let undo_before = s.state().expect("should have state").undo.len();

        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [f64::NAN, 0.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "NaN in to (end) should be BadParams: {:?}", r);

        // Model unchanged: w0.end still (10, 0); no new undo step.
        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.end.x - 10.0).abs() < 1e-6, "w0.end.x should still be 10: {}", w0.end.x);
        assert_eq!(s.state().expect("should have state").undo.len(), undo_before, "no new undo step for the refused stretch");
    }

    /// An infinite `to` is refused (hostile input) and leaves both the model and the
    /// undo history untouched.
    #[test]
    fn arch_wall_stretch_inf_to_is_an_error() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        let undo_before = s.state().expect("should have state").undo.len();

        let r = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [f64::INFINITY, 0.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "Inf in to should be BadParams: {:?}", r);

        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.end.x - 10.0).abs() < 1e-6, "w0.end.x should still be 10: {}", w0.end.x);
        assert_eq!(s.state().expect("should have state").undo.len(), undo_before, "no new undo step for the refused stretch");
    }

    /// A blank/empty `id` is refused (hostile input) and leaves both the model and
    /// the undo history untouched.
    #[test]
    fn arch_wall_stretch_blank_wall_id_is_an_error() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall command");
        let undo_before = s.state().expect("should have state").undo.len();

        // Empty id -> parse fails -> BadParams.
        let r = s.execute("arch.wall.stretch", &json!({"id": "", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(r, Err(EngineError::BadParams { .. })), "empty wall should be BadParams: {:?}", r);
        // Whitespace-only id -> trim to empty -> parse fails -> BadParams.
        let r2 = s.execute("arch.wall.stretch", &json!({"id": "   ", "end": "end", "to": [12.0, 0.0]}));
        assert!(matches!(r2, Err(EngineError::BadParams { .. })), "blank wall should be BadParams: {:?}", r2);

        // Model and undo history untouched by the refused stretches.
        assert_eq!(s.state().expect("should have state").undo.len(), undo_before, "no new undo step for the refused stretches");
        let d = s.doc_mut().expect("doc_mut should succeed");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.end.x - 10.0).abs() < 1e-6 && w0.end.y.abs() < 1e-6, "w0.end should still be (10, 0)");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        assert!((w1.start - Vec2::new(10.0, 0.0)).len() < 1e-6, "w1.start should still be (10, 0)");
    }

    /// Moving the `end` grip of an isolated wall off its axis rotates the wall about
    /// its fixed start: existing offsets are kept, so a hosted opening moves with the
    /// wall (its world point lands on the rotated axis) rather than staying put.
    #[test]
    fn arch_wall_stretch_isolated_end_rotation_keeps_offset() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall command");
        // Window at offset 5 -> world (5, 0).
        s.execute("window", &json!({"wall": "w0", "offset": 5.0, "width": 1.0, "height": 1.5, "sill": 0.9})).expect("window on w0");

        // Rotate the end to (0, 10): the wall becomes (0, 0)-(0, 10). The offset must
        // stay 5 and the opening's world point must land on the rotated axis at (0, 5).
        let res = s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [0.0, 10.0]}));
        assert!(matches!(res, Ok(_)), "end-rotation should succeed: {:?}", res);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        assert!((w0.start - Vec2::new(0.0, 0.0)).len() < 1e-6, "start must stay fixed: ({}, {})", w0.start.x, w0.start.y);
        assert!((w0.end - Vec2::new(0.0, 10.0)).len() < 1e-6, "end must be (0, 10): ({}, {})", w0.end.x, w0.end.y);
        let win = d.arch.opening(ArchId(0)).expect("window");
        assert!((win.offset - 5.0).abs() < 1e-6, "offset must stay 5: {}", win.offset);
        let world = w0.start + (w0.end - w0.start).normalized() * win.offset;
        assert!(
            (world - Vec2::new(0.0, 5.0)).len() < 1e-6,
            "opening world point should be on the rotated axis at (0, 5): ({}, {})",
            world.x,
            world.y
        );
    }

    /// A framing edit on a wall shifts with the wall when its start moves, so the
    /// piece stays where it is in the world.
    #[test]
    fn a_change_stays_in_the_world_when_the_start_of_its_wall_moves() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        {
            let d = s.doc_mut().expect("doc");
            let wall = d.arch.walls.get_mut(0).expect("w0");
            if wall.framing.is_none() {
                wall.framing = Some(Box::new(cadcraft_doc::arch::WallFraming::default()));
            }
            wall.framing.as_mut().expect("framing").edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Change {
                on: cadcraft_doc::arch::frame_edits::PieceRef {
                    role: "stud".into(),
                    place: cadcraft_doc::arch::frame_edits::EditPlace::Along(2.0),
                    nth: 0,
                },
                to: Some(cadcraft_doc::arch::frame_edits::EditPlace::Along(3.0)),
                size: None,
            });
        }
        s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "start", "to": [-1.0, 0.0]})).expect("stretch");
        let d = s.doc().expect("doc");
        let wall = d.arch.walls.get(0).expect("w0");
        assert_eq!(wall.framing.as_ref().expect("framing").edits.len(), 1);
        if let cadcraft_doc::arch::frame_edits::MemberEdit::Change { on, to, .. } = &wall.framing.as_ref().expect("framing").edits[0] {
            assert_eq!(on.place, cadcraft_doc::arch::frame_edits::EditPlace::Along(3.0));
            assert_eq!(*to, Some(cadcraft_doc::arch::frame_edits::EditPlace::Along(4.0)));
        } else {
            panic!("expected Change edit");
        }
    }

    /// Moving the end wall of a U moves only it and its single neighbour; the far
    /// end wall is not connected to it and stays put.
    #[test]
    fn wall_move_end_wall_moves_its_single_neighbour() {
        let mut s = make_u(10.0);
        // w0 = (0,10)-(0,0), w1 = (0,0)-(10,0), w2 = (10,0)-(10,10).
        let r = s.execute("arch.wall.move", &json!({"id": "w0", "distance": 1.0}));
        let res = r.expect("move w0 should succeed: {:?}");
        let moved: Vec<&str> = res["moved"].as_array().expect("moved should be an array").iter().filter_map(Value::as_str).collect();
        assert_eq!(moved, vec!["w0", "w1"], "only w0 and its neighbour w1 move");

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        let w1 = d.arch.wall(ArchId(1)).expect("w1");
        let w2 = d.arch.wall(ArchId(2)).expect("w2");
        assert!(!w0.start.near(Vec2::ZERO, 1e-9), "w0 must move: {:?}", w0.start);
        assert!((w0.end - w1.start).len() < 1e-9, "w0 end still joins w1");
        assert!(
            (w2.start - Vec2::new(10.0, 0.0)).len() < 1e-9 && (w2.end - Vec2::new(10.0, 10.0)).len() < 1e-9,
            "w2 must be untouched: ({:?}, {:?})",
            w2.start,
            w2.end
        );
    }

    /// Moving a single, unconnected wall moves only itself (the reply's `moved` carries
    /// just its own id) and preserves the wall length.
    #[test]
    fn wall_move_isolated_wall_names_only_itself() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        let res = s.execute("arch.wall.move", &json!({"id": "w0", "distance": 1.0}));
        assert!(matches!(res, Ok(_)), "moving an isolated wall should succeed: {:?}", res);
        let res = res.expect("move should be Ok");
        let moved: Vec<&str> = res["moved"].as_array().expect("moved should be an array").iter().filter_map(Value::as_str).collect();
        assert_eq!(moved, vec!["w0"], "an isolated move names only itself: {:?}", moved);

        let d = s.doc().expect("doc");
        let w0 = d.arch.wall(ArchId(0)).expect("w0");
        let len = (w0.end - w0.start).len();
        assert!((len - 10.0).abs() < 1e-6, "wall length preserved: {}", len);
        assert!(!w0.start.near(Vec2::ZERO, 1e-6), "the wall moved from its start: {:?}", w0.start);
    }
}
