//! Dragging walls: the body slides the wall parallel to itself (neighbours follow), an end
//! handle stretches that end.

use cadcraft_arch::drag_wall::{WallMoveRefusal, move_wall_parallel};
use cadcraft_arch::join;
use cadcraft_doc::{ArchId, Drawing, Wall};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::{DragHandle, DragKind, DragPart, DragPreview, DragTarget, HandleSet, refused_preview};
use crate::cmd::arch::MIN_WALL_LENGTH;
use crate::cmd::arch::stretch::{move_refusal_sentence, neighbour_moves};

/// Pointer positions for an end drag are rounded to this many metres in each axis.
const END_STEP: f64 = 0.05;

/// Whether the plan draws `wall` for the shown `level`.
fn on_level(d: &Drawing, wall: &Wall, level: usize) -> bool {
    let Ok(index) = u32::try_from(level) else { return false };
    match d.arch.level(index) {
        Some(l) => wall.spans_level(l, &d.arch.levels),
        None => wall.base_level == index,
    }
}

/// A wall on the shown level whose body contains `p`; the one whose centre line is nearest wins.
pub(super) fn hit(d: &Drawing, level: usize, p: Vec2, _aperture: f64) -> Option<DragTarget> {
    let mut best: Option<(f64, ArchId)> = None;
    for w in d.arch.walls.iter().filter(|w| on_level(d, w, level)) {
        let delta = w.end - w.start;
        let len = delta.len();
        if !delta.is_finite() || len <= 1e-12 || !w.thickness.is_finite() {
            continue;
        }
        let dir = delta.normalized();
        let (along, across, len) = match w.path().filter(|c| c.is_curved()) {
            // On a curve the distance to its nearest point says it all.
            Some(path) => (0.0, path.project(p).1.abs(), 0.0),
            None => ((p - w.start).dot(dir), (p - w.start).dot(dir.perp()).abs(), len),
        };
        if along < 0.0 || along > len || across > w.thickness * 0.5 {
            continue;
        }
        if best.is_none_or(|(b, _)| across < b) {
            best = Some((across, w.id));
        }
    }
    best.map(|(_, id)| DragTarget { id: format!("w{}", id.0), kind: DragKind::Wall, part: DragPart::Body })
}

/// Start and End handles at the centre-line end points.
pub(super) fn handles(d: &Drawing, id: &str, _unit_per_px: f64, out: &mut HandleSet) {
    let Some(w) = id.parse::<ArchId>().ok().and_then(|i| d.arch.wall(i)) else { return };
    out.handles.push(DragHandle { id: id.to_string(), part: DragPart::Start, at: w.start });
    out.handles.push(DragHandle { id: id.to_string(), part: DragPart::End, at: w.end });
}

fn refused(sentence: &str) -> DragPreview {
    DragPreview { refused: Some(sentence.to_string()), ..DragPreview::default() }
}

fn xy(p: Vec2) -> Value {
    json!([p.x, p.y])
}

fn round_step(v: f64) -> f64 {
    (v / END_STEP).round() * END_STEP
}

pub(super) fn preview(d: &Drawing, target: &DragTarget, press: Vec2, pointer: Vec2, _unit_per_px: f64) -> DragPreview {
    let Some(id) = target.id.parse::<ArchId>().ok() else { return refused_preview() };
    let Some(w) = d.arch.wall(id) else { return refused_preview() };
    if d.layer("A-WALL").is_some_and(|l| l.locked) {
        return refused("The wall layer is locked.");
    }
    match target.part {
        DragPart::Body => body_preview(d, w, press, pointer),
        DragPart::Start => end_preview(d, w, join::End::Start, pointer),
        DragPart::End => end_preview(d, w, join::End::End, pointer),
        _ => refused_preview(),
    }
}

fn body_preview(d: &Drawing, w: &Wall, press: Vec2, pointer: Vec2) -> DragPreview {
    let delta = w.end - w.start;
    if !delta.is_finite() || delta.len() <= 1e-12 {
        return refused("The wall has no length to move.");
    }
    let across = (pointer - press).dot(delta.normalized().perp());
    if !across.is_finite() {
        return refused_preview();
    }
    if round_step(across) == 0.0 {
        // Under half a step of travel: the wall stays, nothing to commit.
        return DragPreview {
            values: json!({"start": xy(w.start), "end": xy(w.end)}),
            snap: Some("step"),
            outline: vec![vec![w.start, w.end]],
            ..DragPreview::default()
        };
    }
    let mv = match move_wall_parallel(&d.arch, w.id, across) {
        Ok(m) => m,
        Err(r) => return refused(move_refusal_sentence(r)),
    };
    // Each changed wall's new centre line: the moved wall, then every stretched neighbour.
    let mut outline = vec![vec![mv.start, mv.end]];
    let moves = neighbour_moves(&d.arch, w.id, &mv);
    let mut seen: Vec<ArchId> = Vec::new();
    for n in &moves {
        if seen.contains(&n.wall) {
            continue;
        }
        seen.push(n.wall);
        let Some(o) = d.arch.wall(n.wall) else { continue };
        let (mut a, mut b) = (o.start, o.end);
        for m in moves.iter().filter(|m| m.wall == n.wall) {
            if m.end_is_start {
                a = m.to;
            } else {
                b = m.to;
            }
        }
        if a.near(b, MIN_WALL_LENGTH) {
            return refused(move_refusal_sentence(WallMoveRefusal::Collapses));
        }
        outline.push(vec![a, b]);
    }
    let commit = (mv.distance != 0.0).then(|| ("arch.wall.move".to_string(), json!({"wall": format!("w{}", w.id.0), "distance": mv.distance})));
    DragPreview { values: json!({"start": xy(mv.start), "end": xy(mv.end)}), snap: Some("step"), refused: None, commit, outline, labels: Vec::new() }
}

fn end_preview(d: &Drawing, w: &Wall, end: join::End, pointer: Vec2) -> DragPreview {
    let to = Vec2::new(round_step(pointer.x), round_step(pointer.y));
    if !to.is_finite() {
        return refused_preview();
    }
    let other = if end == join::End::Start { w.end } else { w.start };
    if to.near(other, MIN_WALL_LENGTH) {
        return refused("The dragged end would collapse the wall.");
    }
    let mut arch = d.arch.clone();
    let moved = match join::stretch_wall(&mut arch, w.id, end, to) {
        Ok(m) => m,
        Err(_) => return refused("That end cannot move there."),
    };
    let mut outline = Vec::new();
    for mid in &moved {
        let Some(m) = arch.wall(*mid) else { continue };
        if m.start.near(m.end, MIN_WALL_LENGTH) {
            return refused("The wall next to it would become too short.");
        }
        outline.push(vec![m.start, m.end]);
    }
    let Some(now) = arch.wall(w.id) else { return refused_preview() };
    let which = if end == join::End::Start { "start" } else { "end" };
    DragPreview {
        values: json!({"start": xy(now.start), "end": xy(now.end)}),
        snap: Some("step"),
        refused: None,
        commit: Some(("arch.wall.stretch".to_string(), json!({"wall": format!("w{}", w.id.0), "end": which, "to": xy(to)}))),
        outline,
        labels: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    /// A U of three walls: w0 (0,10)-(0,0), w1 (0,0)-(10,0), w2 (10,0)-(10,10).
    fn u_session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 10.0], [0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("walls");
        s
    }

    fn body(id: &str) -> DragTarget {
        DragTarget { id: id.to_string(), kind: DragKind::Wall, part: DragPart::Body }
    }

    #[test]
    fn arch_drag_wall_body_preview_moves_across_only() {
        let s = u_session();
        let d = s.doc().expect("doc");
        // 1.02 across and 4 along: the along part is ignored, across rounds to a 5 cm step.
        let p = preview(d, &body("w1"), Vec2::new(5.0, 0.0), Vec2::new(9.0, 1.02), 1.0);
        assert_eq!(p.refused, None);
        assert_eq!(p.snap, Some("step"));
        let start = p.values["start"].as_array().expect("start");
        assert!((start[0].as_f64().unwrap_or(f64::NAN)).abs() < 1e-9, "x unchanged: {start:?}");
        assert!((start[1].as_f64().unwrap_or(f64::NAN) - 1.0).abs() < 1e-9, "y moved: {start:?}");
        let (cmd, params) = p.commit.expect("commit");
        assert_eq!(cmd, "arch.wall.move");
        assert_eq!(params["wall"], "w1");
        assert!((params["distance"].as_f64().unwrap_or(f64::NAN) - 1.0).abs() < 1e-9);
        assert_eq!(p.outline.len(), 3, "the wall and both neighbours");
        assert!(p.outline[0].iter().all(|q| (q.y - 1.0).abs() < 1e-9));

        // No travel across: nothing to commit.
        let still = preview(d, &body("w1"), Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.01), 1.0);
        assert!(still.commit.is_none() && still.refused.is_none());
    }

    #[test]
    fn arch_drag_wall_commit_keeps_the_joins() {
        let mut s = u_session();
        let (cmd, params) = {
            let d = s.doc().expect("doc");
            preview(d, &body("w1"), Vec2::new(5.0, 0.0), Vec2::new(5.0, 0.5), 1.0).commit.expect("commit")
        };
        s.execute(&cmd, &params).expect("commit runs");
        let d = s.doc().expect("doc");
        let w = |n: u32| d.arch.wall(ArchId(n)).expect("wall");
        assert!(w(0).end.near(w(1).start, 1e-9), "w0 still joins w1");
        assert!(w(1).end.near(w(2).start, 1e-9), "w1 still joins w2");
        assert!(w(1).start.near(Vec2::new(0.0, 0.5), 1e-9));
    }

    #[test]
    fn arch_drag_wall_end_handle_commits_a_stretch() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        let d = s.doc().expect("doc");
        let mut hs = HandleSet::default();
        handles(d, "w0", 1.0, &mut hs);
        assert_eq!(hs.handles.iter().map(|h| h.part).collect::<Vec<_>>(), vec![DragPart::Start, DragPart::End]);
        assert!(hs.handles[1].at.near(Vec2::new(10.0, 0.0), 1e-9));

        let target = DragTarget { id: "w0".into(), kind: DragKind::Wall, part: DragPart::End };
        let p = preview(d, &target, Vec2::new(10.0, 0.0), Vec2::new(12.04, 0.98), 1.0);
        let (cmd, params) = p.commit.expect("commit");
        assert_eq!(cmd, "arch.wall.stretch");
        assert_eq!(params["end"], "end");
        let to = params["to"].as_array().expect("to");
        assert!((to[0].as_f64().unwrap_or(f64::NAN) - 12.05).abs() < 1e-9);
        assert!((to[1].as_f64().unwrap_or(f64::NAN) - 1.0).abs() < 1e-9);

        // Dragging the end onto the start collapses the wall: refused with a sentence.
        let r = preview(d, &target, Vec2::ZERO, Vec2::new(0.01, 0.0), 1.0);
        assert!(r.commit.is_none());
        assert!(r.refused.is_some_and(|m| m.ends_with('.')));
    }

    /// The Start handle drags the wall's start: the preview commits `arch.wall.stretch`
    /// with `end: "start"`, and executing that commit moves the start while keeping the
    /// end join with the next wall.
    #[test]
    fn arch_drag_wall_start_handle_commits_a_stretch() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]})).expect("wall");
        let d = s.doc().expect("doc");
        let mut hs = HandleSet::default();
        handles(d, "w0", 1.0, &mut hs);
        assert_eq!(hs.handles.len(), 2, "exactly Start and End handles");
        assert!((hs.handles[0].at - Vec2::ZERO).len() < 1e-9, "Start handle sits on w0.start: {:?}", hs.handles[0].at);

        let target = DragTarget { id: "w0".into(), kind: DragKind::Wall, part: DragPart::Start };
        // Drag start to (-2.04, 0): rounds to (-2.05, 0.0).
        let p = preview(d, &target, Vec2::new(0.0, 0.0), Vec2::new(-2.04, 0.0), 1.0);
        let (cmd, params) = p.commit.expect("commit");
        assert_eq!(cmd, "arch.wall.stretch");
        assert_eq!(params["end"], "start");
        assert_eq!(params["wall"], "w0");
        let to = params["to"].as_array().expect("to");
        assert!((to[0].as_f64().unwrap_or(f64::NAN) + 2.05).abs() < 1e-9, "to.x should round to -2.05: {}", to[0].as_f64().unwrap_or(f64::NAN));
        assert!((to[1].as_f64().unwrap_or(f64::NAN)).abs() < 1e-9, "to.y should be 0");

        s.execute(&cmd, &params).expect("commit runs");
        let d = s.doc().expect("doc");
        let w = |n: u32| d.arch.wall(ArchId(n)).expect("wall");
        assert!((w(0).start - Vec2::new(-2.05, 0.0)).len() < 1e-9, "w0.start moved to (-2.05, 0): {:?}", w(0).start);
        assert!((w(0).end - w(1).start).len() < 1e-9, "w0 end still joins w1");
    }
}
