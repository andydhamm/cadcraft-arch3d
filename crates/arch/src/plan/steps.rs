//! Step lines: where the floor changes height between two rooms, on the plan.

use cadcraft_doc::arch::{ArchModel, room_handle};

use super::{PlanAnnotation, PlanLine, PlanLineKind};
use crate::floor;

/// The step lines on `level` (every level when `None`): one along each stretch where two rooms with
/// different floors meet with no wall between them, and one across each doorway between them. Each
/// belongs to the room below the step.
pub fn step_lines(model: &ArchModel, level: Option<u32>, out: &mut PlanAnnotation) {
    for l in model.levels.iter().map(|l| l.index).filter(|l| level.is_none_or(|only| only == *l)) {
        let open = floor::floor_steps(model, l).into_iter().map(|s| (s.a, s.b, s.low));
        for (a, b, low) in open.chain(floor::doorway_steps(model, l)) {
            out.push_line(PlanLine::new("A-ROOM", PlanLineKind::FloorStep, a, b, room_handle(low)));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::floor::fixtures::{divided, two_rooms};
    use crate::plan::{PlanLabelKind, annotate};
    use cadcraft_doc::arch::{PlanKind, PlanView, RoomLabelShow};
    use cadcraft_geom::Vec2;

    fn steps(m: &ArchModel) -> Vec<(Vec2, Vec2)> {
        annotate(m, None, Some(0)).lines.iter().filter(|l| l.kind == PlanLineKind::FloorStep).map(|l| (l.a, l.b)).collect()
    }

    #[test]
    fn a_step_line_crosses_the_doorway_on_the_lower_side() {
        let mut m = two_rooms(None);
        assert!(steps(&m).is_empty(), "level floors draw none");
        m.rooms[0].floor_height = Some(-0.4);
        let s = steps(&m);
        assert_eq!(s.len(), 1);
        // The partition stands on x = 5, 0.1 thick, with a 0.9 m door in the middle of its 4 m.
        let (lo, hi) = (s[0].0.y.min(s[0].1.y), s[0].0.y.max(s[0].1.y));
        assert!((s[0].0.x - 4.95).abs() < 1e-9 && (lo - 1.55).abs() < 1e-9 && (hi - 2.45).abs() < 1e-9, "{s:?}");
        // Raising the other room instead puts the same step in the same place.
        m.rooms[0].floor_height = None;
        m.rooms[1].floor_height = Some(0.3);
        assert_eq!(steps(&m).len(), 1);
        // Both rooms down together: no step.
        m.rooms[0].floor_height = Some(0.3);
        assert!(steps(&m).is_empty());
    }

    #[test]
    fn a_step_line_runs_along_a_room_divider() {
        let mut m = divided(None);
        assert!(steps(&m).is_empty());
        m.rooms[1].floor_height = Some(-0.4);
        let s = steps(&m);
        assert_eq!(s.len(), 1);
        assert!((s[0].0.x - 5.0).abs() < 1e-9 && (s[0].0.dist(s[0].1) - 3.8).abs() < 1e-9, "{s:?}");
    }

    #[test]
    fn a_reflected_ceiling_plan_draws_no_steps() {
        let m = two_rooms(Some(-0.4));
        let view = PlanView { kind: PlanKind::ReflectedCeiling, ..Default::default() };
        assert!(annotate(&m, Some(&view), Some(0)).lines.iter().all(|l| l.kind != PlanLineKind::FloorStep));
    }

    #[test]
    fn the_label_shows_a_floor_height_with_the_ceiling() {
        let m = two_rooms(Some(-0.4));
        let texts = |ceiling: bool| {
            let mut out = PlanAnnotation::default();
            let show = RoomLabelShow { name: false, area: false, dimensions: false, ceiling, ..Default::default() };
            crate::plan::labels::room_labels(&m, None, show, &mut out);
            out.labels.into_iter().filter(|l| l.kind == PlanLabelKind::RoomFloor).map(|l| l.text).collect::<Vec<_>>()
        };
        assert_eq!(texts(true), vec!["Floor -0.40"], "only the sunken room");
        assert!(texts(false).is_empty());
    }
}
