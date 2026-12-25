//! Dragging a door or window along its host wall.

use cadcraft_arch::drag_opening::{SlideRefusal, SlideSnap, slide_opening};
use cadcraft_doc::arch::{Opening, Wall, opening_label};
use cadcraft_doc::{ArchId, Drawing};
use cadcraft_geom::Vec2;
use serde_json::json;

use super::{DragKind, DragPart, DragPreview, DragTarget, HandleSet, refused_preview};

/// The sentence for a drag on a locked layer (the one the other editing commands use).
const LOCKED: &str = "The object is on a locked layer.";

/// `o<n>` back to the opening's id.
fn parse_id(id: &str) -> Option<ArchId> {
    id.strip_prefix('o')?.parse::<u32>().ok().map(ArchId)
}

/// The wall's unit direction and length, or `None` for a degenerate wall.
fn wall_axis(w: &Wall) -> Option<(Vec2, f64)> {
    let len = w.start.dist(w.end);
    if w.is_curved() {
        return Some(((w.end - w.start).normalized(), w.length()));
    }
    (len.is_finite() && len > 1e-12).then(|| ((w.end - w.start) / len, len))
}

/// The opening's plan rectangle at `offset` along its wall: width along the wall, the wall's
/// thickness across.
fn rectangle(w: &Wall, o: &Opening, offset: f64) -> Option<Vec<Vec2>> {
    let w = &*w.straight_at(offset);
    let (dir, _) = wall_axis(w)?;
    let normal = Vec2::new(-dir.y, dir.x);
    let c = w.start + dir * offset;
    let (hw, ht) = (o.width / 2.0, w.thickness / 2.0);
    Some(vec![c - dir * hw - normal * ht, c + dir * hw - normal * ht, c + dir * hw + normal * ht, c - dir * hw + normal * ht])
}

/// The opening on the shown level whose plan rectangle contains `p`, grown by `aperture`.
pub(super) fn hit(d: &Drawing, level: usize, p: Vec2, aperture: f64) -> Option<DragTarget> {
    d.arch.openings.iter().find_map(|o| {
        let w = d.arch.wall(o.host)?;
        if w.base_level as usize != level {
            return None;
        }
        let w = &*w.straight_at(o.offset);
        let (dir, _) = wall_axis(w)?;
        let rel = p - w.start;
        let u = rel.dot(dir) - o.offset;
        let v = rel.cross(dir);
        let inside = u.abs() <= o.width / 2.0 + aperture && v.abs() <= w.thickness / 2.0 + aperture;
        inside.then(|| DragTarget { id: opening_label(o.id), kind: DragKind::Opening, part: DragPart::Body })
    })
}

/// An opening has no handles beyond its body.
pub(super) fn handles(_d: &Drawing, _id: &str, _unit_per_px: f64, _out: &mut HandleSet) {}

/// A distance as the drawing's current dimension style writes it.
fn text(d: &Drawing, v: f64) -> String {
    let style = d.dim_style(&d.header.str("DIMSTYLE", "Standard")).cloned().unwrap_or_default();
    cadcraft_render::format_linear_value(v, &style)
}

/// The preview of dragging an opening from `press` to `pointer`.
pub(super) fn preview(d: &Drawing, target: &DragTarget, press: Vec2, pointer: Vec2, _unit_per_px: f64) -> DragPreview {
    let Some(id) = parse_id(&target.id) else { return refused_preview() };
    let sentence = |why: &str, values: serde_json::Value| DragPreview { values, refused: Some(why.to_string()), ..DragPreview::default() };
    let (Some(o), Some(w)) = (d.arch.opening(id), d.arch.opening(id).and_then(|o| d.arch.wall(o.host))) else {
        return sentence("That opening no longer exists.", serde_json::Value::Null);
    };
    let Some((dir, length)) = wall_axis(w) else { return sentence("That opening no longer exists.", serde_json::Value::Null) };
    let current = json!({
        "offset": o.offset,
        "toStart": o.offset - o.width / 2.0,
        "toEnd": length - o.offset - o.width / 2.0,
    });
    if d.layer(&o.layer).is_some_and(|l| l.locked) {
        return sentence(LOCKED, current);
    }
    let curve = w.path().filter(|c| c.is_curved());
    let along = curve.as_ref().map_or((pointer - press).dot(dir), |c| c.project(pointer).0 - c.project(press).0);
    let across = curve.as_ref().map_or((pointer - w.start).cross(dir).abs(), |c| c.project(pointer).1.abs());
    let slide = match slide_opening(&d.arch, id, o.offset, along, across) {
        Ok(s) => s,
        Err(SlideRefusal::OffTheWall) => return sentence("A door or window stays in its wall.", current),
        Err(SlideRefusal::NoRoom) => return sentence("There is no room for it on this wall.", current),
        Err(SlideRefusal::NoSuchOpening) => return sentence("That opening no longer exists.", current),
    };
    let snap = match slide.snap {
        SlideSnap::Centre => "centre",
        SlideSnap::Step => "step",
        SlideSnap::End => "end",
        SlideSnap::Opening => "opening",
    };
    let commit =
        ((slide.offset - o.offset).abs() > 1e-9).then(|| ("arch.opening.move".to_string(), json!({"opening": target.id, "offset": slide.offset})));
    let near = slide.offset - o.width / 2.0;
    let far = slide.offset + o.width / 2.0;
    DragPreview {
        values: json!({"offset": slide.offset, "toStart": slide.to_start, "toEnd": slide.to_end}),
        snap: Some(snap),
        refused: None,
        commit,
        outline: rectangle(w, o, slide.offset).into_iter().collect(),
        labels: vec![(w.start + dir * (near / 2.0), text(d, slide.to_start)), (w.start + dir * ((far + length) / 2.0), text(d, slide.to_end))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    /// A session with a 10 m wall `w0` and a 0.9 m door `o0` at offset 3.
    fn session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door");
        s
    }

    fn target() -> DragTarget {
        DragTarget { id: "o0".to_string(), kind: DragKind::Opening, part: DragPart::Body }
    }

    #[test]
    fn arch_drag_opening_preview_commits_arch_opening_move() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(5.0, 0.2), 0.01);
        assert!(p.refused.is_none());
        let (cmd, params) = p.commit.expect("commit");
        assert_eq!(cmd, "arch.opening.move");
        assert_eq!(params["opening"], "o0");
        assert!((params["offset"].as_f64().unwrap_or(0.0) - 5.0).abs() < 0.06);
        assert!(p.snap.is_some());
        assert_eq!(p.outline.len(), 1);
        // No movement, no commit.
        let still = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(3.0, 0.0), 0.01);
        assert!(still.commit.is_none() && still.refused.is_none());
    }

    #[test]
    fn arch_drag_opening_preview_reports_both_distances() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(4.0, 0.0), 0.01);
        let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
        assert!((p.values["toStart"].as_f64().unwrap_or(f64::NAN) - (offset - 0.45)).abs() < 1e-9);
        assert!((p.values["toEnd"].as_f64().unwrap_or(f64::NAN) - (10.0 - offset - 0.45)).abs() < 1e-9);
        assert_eq!(p.labels.len(), 2);
        assert!(p.labels[0].0.x < offset && p.labels[1].0.x > offset);
        assert!(p.labels.iter().all(|(_, t)| !t.is_empty()));
    }

    #[test]
    fn arch_drag_opening_off_the_wall_is_refused_with_a_sentence() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(4.0, 3.0), 0.01);
        assert_eq!(p.refused.as_deref(), Some("A door or window stays in its wall."));
        assert!(p.commit.is_none());
        assert!((p.values["offset"].as_f64().unwrap_or(f64::NAN) - 3.0).abs() < 1e-9);
        let gone = DragTarget { id: "o9".to_string(), ..target() };
        assert_eq!(preview(d, &gone, Vec2::ZERO, Vec2::ZERO, 0.01).refused.as_deref(), Some("That opening no longer exists."));
    }

    #[test]
    fn arch_drag_opening_commit_runs_and_moves_the_opening() {
        let mut s = session();
        let (cmd, params) = {
            let d = s.doc().expect("doc");
            preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0), 0.01).commit.expect("commit")
        };
        s.execute(&cmd, &params).expect("run");
        let offset = s.doc().expect("doc").arch.opening(ArchId(0)).expect("door").offset;
        assert!(offset > 5.5, "offset {offset}");
    }

    #[test]
    fn arch_drag_opening_hit_finds_the_opening_not_its_wall() {
        let s = session();
        let d = s.doc().expect("doc");
        let on = hit(d, 0, Vec2::new(3.2, 0.05), 0.0).expect("opening");
        assert_eq!((on.id.as_str(), on.kind, on.part), ("o0", DragKind::Opening, DragPart::Body));
        assert!(hit(d, 0, Vec2::new(7.0, 0.0), 0.0).is_none(), "wall away from the opening");
        assert!(hit(d, 1, Vec2::new(3.2, 0.0), 0.0).is_none(), "other level");
        let mut out = HandleSet::default();
        handles(d, "o0", 0.01, &mut out);
        assert!(out.handles.is_empty());
    }

    /// A NaN in the pointer must not panic; the preview is refused or carries only finite values.
    #[test]
    fn arch_drag_opening_preview_nan_pointer_is_safe() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(f64::NAN, f64::NAN), 0.01);
        if p.refused.is_none() {
            let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
            assert!(offset.is_finite(), "non-finite offset {offset}");
        }
    }

    /// Dragging the door toward the wall start must not let it intrude past the wall's
    /// beginning: `toStart` (opening edge to wall end) stays non-negative and the opening
    /// stays within the wall. The exact snap position is the arch snap policy's, so we
    /// pin the invariant rather than a specific offset.
    #[test]
    fn arch_drag_opening_preview_to_wall_start_reports_zero_to_start() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(0.45, 0.0), 0.01);
        assert!(p.refused.is_none());
        let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
        let to_start = p.values["toStart"].as_f64().unwrap_or(f64::NAN);
        let to_end = p.values["toEnd"].as_f64().unwrap_or(f64::NAN);
        assert!(offset.is_finite() && to_start.is_finite() && to_end.is_finite());
        assert!(to_start >= -1e-9, "opening intrudes past the wall start: toStart {to_start}");
        // The opening must remain inside the wall: toEnd (opening edge to the wall's far end)
        // must be non-negative.
        assert!(to_end >= -1e-9, "opening runs off the wall end: toEnd {to_end}");
    }

    /// A second opening on the same wall must not be overlapped by a drag,
    /// whether the preview clamps to the other opening or refuses. (Window height 1.5 so
    /// it fits the wall: default sill 0.9 + 1.5 = 2.4 < wall height 2.7.)
    #[test]
    fn arch_drag_opening_two_openings_does_not_overlap() {
        let mut s = session();
        s.execute("window", &json!({"wall": "w0", "offset": 6.0, "width": 1.0, "height": 1.5})).expect("window");
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(5.5, 0.0), 0.01);
        if let Some(_refused) = p.refused {
            return;
        }
        let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
        assert!(offset.is_finite());
        let door_end = offset + 0.45;
        let door_start = offset - 0.45;
        assert!(door_end <= 5.5 + 1e-3 || door_start >= 6.5 - 1e-3, "door [{door_start}..{door_end}] overlaps window 5.5..6.5");
    }

    /// `hit` with a NaN point must safely return `None`.
    #[test]
    fn arch_drag_opening_hit_nan_point_returns_none() {
        let s = session();
        let d = s.doc().expect("doc");
        assert!(hit(d, 0, Vec2::new(f64::NAN, f64::NAN), 0.1).is_none());
    }

    /// A NaN in the press point must not panic; the drag is refused or the
    /// preview carries only finite values, just as a NaN pointer does.
    #[test]
    fn arch_drag_opening_preview_nan_press_is_safe() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(f64::NAN, f64::NAN), Vec2::new(5.0, 0.0), 0.01);
        if p.refused.is_none() {
            let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
            assert!(offset.is_finite(), "non-finite offset {offset}");
        }
    }

    /// A wildly large pointer must not overflow or leave a NaN; the opening is
    /// clamped to the wall rather than allowed to fly off it.
    #[test]
    fn arch_drag_opening_preview_huge_pointer_is_safe_and_clamped() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(1e15, 0.0), 0.01);
        if p.refused.is_none() {
            let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
            assert!(offset.is_finite(), "non-finite offset {offset}");
            // The opening cannot leave the wall: it must stay at or inside the
            // wall's far end (the wall is 0..10 m), so the offset is bounded by
            // the wall length plus the opening's half width.
            assert!(offset <= 10.0 + 1e-6, "offset {offset} left the wall");
        }
    }

    /// Every valid (non-refused) drag keeps the opening entirely inside its wall:
    /// `toStart` and `toEnd` (opening edge to the nearest wall end) are never
    /// negative, for a sweep of target positions across and past the whole wall.
    #[test]
    fn arch_drag_opening_preview_never_runs_past_the_walls() {
        let s = session();
        let d = s.doc().expect("doc");
        for x in [0.0, 0.45, 1.0, 3.0, 5.0, 6.0, 7.5, 9.0, 9.55, 10.0, 12.0] {
            let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(x, 0.0), 0.01);
            if p.refused.is_some() {
                continue;
            }
            let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
            let to_start = p.values["toStart"].as_f64().unwrap_or(f64::NAN);
            let to_end = p.values["toEnd"].as_f64().unwrap_or(f64::NAN);
            assert!(offset.is_finite() && to_start.is_finite() && to_end.is_finite(), "x={x} non-finite value");
            assert!(to_start >= -1e-9, "x={x} opening runs past the wall start (toStart {to_start})");
            assert!(to_end >= -1e-9, "x={x} opening runs past the wall end (toEnd {to_end})");
        }
    }

    /// The same drag from two fresh, identical sessions produces the same commit,
    /// and the run is deterministic: the two resulting doors land at the same offset.
    #[test]
    fn arch_drag_opening_preview_is_deterministic_round_trip() {
        let mut s1 = session();
        let mut s2 = session();
        let a = preview(s1.doc().expect("doc"), &target(), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0), 0.01);
        let b = preview(s2.doc().expect("doc"), &target(), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0), 0.01);
        let (c1, p1) = a.commit.expect("commit");
        let (c2, p2) = b.commit.expect("commit");
        assert_eq!(c1, c2);
        assert_eq!(p1, p2);
        s1.execute(&c1, &p1).expect("run");
        s2.execute(&c2, &p2).expect("run");
        let o1 = s1.doc().expect("doc").arch.opening(ArchId(0)).expect("door");
        let o2 = s2.doc().expect("doc").arch.opening(ArchId(0)).expect("door");
        let off1 = o1.offset;
        let off2 = o2.offset;
        assert!((off1 - off2).abs() < 1e-9, "out {off1} vs {off2}");
    }

    /// A minuscule movement (within 1e-9 m) produces no commit even though the
    /// preview is not refused: the offset equals the current one, so the drag
    /// is treated as a no-op.
    #[test]
    fn arch_drag_opening_preview_minuscule_movement_no_commit() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(3.0000000005, 0.0), 0.01);
        assert!(p.refused.is_none());
        assert!(p.commit.is_none(), "moved within 1e-9 produced a commit");
    }

    /// A refused drag (pointer off the wall) must still report the opening's
    /// *current* position: values carry the offset and the two distances to
    /// the wall ends for the un-moved opening (3.0, 2.55, 6.55).
    #[test]
    fn arch_drag_opening_preview_refused_carries_current_values() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(3.0, 3.0), 0.01);
        assert_eq!(p.refused.as_deref(), Some("A door or window stays in its wall."));
        assert!(p.commit.is_none());
        assert!((p.values["offset"].as_f64().unwrap_or(f64::NAN) - 3.0).abs() < 1e-9);
        assert!((p.values["toStart"].as_f64().unwrap_or(f64::NAN) - 2.55).abs() < 1e-9);
        assert!((p.values["toEnd"].as_f64().unwrap_or(f64::NAN) - 6.55).abs() < 1e-9);
    }

    /// A target id that is not a valid opening id (a wall id, a bare number,
    /// a number that overflows, a sign) must be refused rather than panicking.
    #[test]
    fn arch_drag_opening_preview_malformed_target_is_refused() {
        let s = session();
        let d = s.doc().expect("doc");
        for id in ["w0", "5", "", "o9999999999", "o-1", "o"] {
            let t = DragTarget { id: id.to_string(), kind: DragKind::Opening, part: DragPart::Body };
            let p = preview(d, &t, Vec2::new(3.0, 0.0), Vec2::new(5.0, 0.0), 0.01);
            assert!(p.refused.is_some(), "id {id} not refused");
            assert!(p.commit.is_none(), "id {id} committed");
        }
    }

    /// `hit` grows the opening's rectangle by `aperture`: a point inside the
    /// rectangle hits at zero aperture, a point just outside misses at zero
    /// aperture, and hits once the aperture swallows it.
    #[test]
    fn arch_drag_opening_hit_aperture_boundary() {
        let s = session();
        let d = s.doc().expect("doc");
        // The door (0.9 wide at offset 3.0) spans x = 2.55..3.45.
        assert!(hit(d, 0, Vec2::new(2.56, 0.0), 0.0).is_some(), "inside the rectangle");
        assert!(hit(d, 0, Vec2::new(2.54, 0.0), 0.0).is_none(), "just outside, aperture 0.0");
        assert!(hit(d, 0, Vec2::new(2.54, 0.0), 0.02).is_some(), "just outside, aperture 0.02");
    }

    /// The two labels sit at the midpoints between each opening edge and the
    /// nearest wall end: near label at (offset - width/2) / 2 from the wall
    /// start, far label at (offset + width/2 + length) / 2 from the wall start.
    #[test]
    fn arch_drag_opening_preview_labels_at_midpoints() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0), 0.01);
        assert!(p.refused.is_none());
        let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
        let door_width = 0.9;
        let wall_length = 10.0;
        let expected_near = (offset - door_width / 2.0) / 2.0;
        let expected_far = (offset + door_width / 2.0 + wall_length) / 2.0;
        assert!((p.labels[0].0.x - expected_near).abs() < 0.01, "near {0} expected {1}", p.labels[0].0.x, expected_near);
        assert!((p.labels[1].0.x - expected_far).abs() < 0.01, "far {0} expected {1}", p.labels[1].0.x, expected_far);
    }

    /// The outline (the rubber-band rectangle) is drawn at the *new* offset:
    /// its corners' average x equals the previewed offset, not the old one.
    #[test]
    fn arch_drag_opening_preview_outline_at_new_offset() {
        let s = session();
        let d = s.doc().expect("doc");
        let p = preview(d, &target(), Vec2::new(3.0, 0.0), Vec2::new(6.0, 0.0), 0.01);
        assert!(p.refused.is_none());
        let offset = p.values["offset"].as_f64().unwrap_or(f64::NAN);
        assert_eq!(p.outline.len(), 1, "outline should carry one polygon");
        let corners = &p.outline[0];
        assert_eq!(corners.len(), 4, "polygon has {0} corners", corners.len());
        let cx = corners.iter().map(|c| c.x).sum::<f64>() / 4.0;
        assert!((cx - offset).abs() < 1e-9, "outline centre x {0} vs offset {1}", cx, offset);
    }
}
