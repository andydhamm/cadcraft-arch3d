//! Plan schedule-number labels.
//!
//! Draws the schedule number (`ScheduleNumber`) on each opening and cabinet in plan, on the
//! kind's tag layer, only when the active plan view's `labels.numbers` is on.
//!
//! Owner: p21-plan-numbers.

use cadcraft_doc::arch::opening_type::{self, OpeningType};
use cadcraft_doc::{
    ArchId,
    arch::{ArchKind, ArchModel, Cabinet, Opening, OpeningKind, RoomLabelShow, Wall, cabinet_handle, opening_handle},
};
use cadcraft_geom::Vec2;

use super::{PlanAnnotation, PlanLabel, PlanLabelKind};

/// The largest coordinate a generated plan tag may sit at. Anything larger is treated as
/// hostile geometry and is not drawn.
const MAX_PLAN_TAG_DISTANCE: f64 = 1e9;

fn finite_tag_point(p: Vec2) -> bool {
    p.is_finite() && p.x.abs() <= MAX_PLAN_TAG_DISTANCE && p.y.abs() <= MAX_PLAN_TAG_DISTANCE
}

/// The shared type mark of an opening, if it has one.
fn opening_mark(model: &ArchModel, opening: &Opening) -> Option<String> {
    let exterior = model.wall(opening.host).map_or(true, |w| w.exterior);
    match opening.opening_type() {
        OpeningType::Door(t) => Some(opening_type::door_mark(&t, exterior)),
        OpeningType::Window(t) => Some(opening_type::window_mark(&t)),
        OpeningType::None => None,
    }
}

/// Tag layer for door schedule numbers.
pub const LAYER_DOOR_TAG: &str = "A-DOOR-IDEN";
/// Tag layer for window schedule numbers.
pub const LAYER_WINDOW_TAG: &str = "A-GLAZ-IDEN";
/// Tag layer for cabinet schedule numbers.
pub const LAYER_CASE_TAG: &str = "A-FLOR-CASE-IDEN";

/// Add schedule-number and/or type-mark plan labels for the given plan level and label show settings.
pub fn schedule_labels(model: &ArchModel, level: Option<u32>, show: RoomLabelShow, out: &mut PlanAnnotation) {
    if !show.numbers && !show.marks {
        return;
    }

    let numbers = crate::schedule::numbers(model);

    // Openings in deterministic order
    for opening in &model.openings {
        // The id names the wall; its place in the list is only a fallback for a model without ids.
        let Some(wall) = model.wall(opening.host).or_else(|| model.walls.get(opening.host.0 as usize)) else { continue };
        let wall = &*wall.straight_at(opening.offset);
        if let Some(lvl) = level {
            if wall.base_level != lvl {
                continue;
            }
        }
        let start = wall.start;
        let end = wall.end;
        if !start.is_finite() || !end.is_finite() {
            continue;
        }
        let len = (end - start).len();
        if len < 1e-9 {
            continue;
        }
        if !(len <= MAX_PLAN_TAG_DISTANCE) {
            continue;
        }
        if !wall.thickness.is_finite() {
            continue;
        }
        if !opening.offset.is_finite() {
            continue;
        }
        let dir = (end - start).normalized();
        let right = -dir.perp();
        let layer = match opening.kind {
            OpeningKind::Door | OpeningKind::GarageDoor | OpeningKind::CasedOpening => LAYER_DOOR_TAG,
            OpeningKind::Window => LAYER_WINDOW_TAG,
            OpeningKind::Niche => continue,
        };
        let handle = opening_handle(opening.id);

        // Schedule number
        if show.numbers {
            if let Some(number) = numbers.get(&(ArchKind::Opening, opening.id)) {
                let at = start + dir * opening.offset + right * (wall.thickness / 2.0 + 0.35);
                if finite_tag_point(at) {
                    out.push_label(PlanLabel::new(layer, PlanLabelKind::ScheduleNumber, number.clone(), at, 0.2, handle));
                }
            }
        }

        // Type mark
        if show.marks {
            let Some(mark) = opening_mark(model, opening) else {
                continue;
            };
            let offset = if show.numbers { 0.35 + 0.25 } else { 0.35 };
            let at = start + dir * opening.offset + right * (wall.thickness / 2.0 + offset);
            if finite_tag_point(at) {
                out.push_label(PlanLabel::new(layer, PlanLabelKind::TypeMark, mark, at, 0.2, handle));
            }
        }
    }

    // Cabinets in deterministic order
    for cabinet in &model.cabinets {
        if level.is_some_and(|lvl| cabinet.level != lvl) {
            continue;
        }
        if !cabinet.position.is_finite() || !cabinet.depth.is_finite() || !cabinet.rotation.is_finite() {
            continue;
        }
        let handle = cabinet_handle(cabinet.id);
        let number_at = cabinet.position + Vec2::new(0.0, cabinet.depth / 2.0).rotate(cabinet.rotation.to_radians());

        // Schedule number
        if show.numbers {
            if let Some(number) = numbers.get(&(ArchKind::Cabinet, cabinet.id)) {
                if finite_tag_point(number_at) {
                    out.push_label(PlanLabel::new(LAYER_CASE_TAG, PlanLabelKind::ScheduleNumber, number.clone(), number_at, 0.2, handle));
                }
            }
        }

        // Type mark
        if show.marks {
            let mark = crate::casework_mark::cabinet_mark(model, cabinet);
            let at = if show.numbers { number_at + Vec2::new(0.0, -0.25) } else { number_at };
            if finite_tag_point(at) {
                out.push_label(PlanLabel::new(LAYER_CASE_TAG, PlanLabelKind::TypeMark, mark, at, 0.2, handle));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn test_model() -> ArchModel {
        let mut model = ArchModel::default();
        model.levels = vec![
            cadcraft_doc::arch::Level { index: 0, name: "L0".into(), ..Default::default() },
            cadcraft_doc::arch::Level { index: 1, name: "L1".into(), elevation: 3.0, ..Default::default() },
        ];
        // Wall on level 0 from (0,0) to (10,0)
        model.walls.push(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, base_level: 0, ..Default::default() });
        // Wall on level 1
        model.walls.push(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, base_level: 1, ..Default::default() });
        // Door opening on wall 0 at offset 5 with a standard 0.9 x 2.1 door.
        model.openings.push(Opening {
            id: ArchId(0),
            host: ArchId(0),
            offset: 5.0,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::Door,
            ..Default::default()
        });
        // Window opening on wall 0 at offset 2 with a 0.9 x 1.2 window.
        model.openings.push(Opening {
            id: ArchId(1),
            host: ArchId(0),
            offset: 2.0,
            width: 0.9,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            ..Default::default()
        });
        // Door opening on wall 1 (level 1)
        model.openings.push(Opening {
            id: ArchId(2),
            host: ArchId(1),
            offset: 3.0,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::Door,
            ..Default::default()
        });
        // Cabinet at (1,1) with width 0.6, depth 0.6, height 0.8, no rotation.
        model.cabinets.push(Cabinet {
            id: ArchId(0),
            position: Vec2::new(1.0, 1.0),
            width: 0.6,
            depth: 0.6,
            height: 0.8,
            rotation: 0.0,
            ..Default::default()
        });
        model
    }

    #[test]
    fn openings_label_beyond_the_right_face() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        // Wall 0: (0,0) to (10,0), dir=(1,0), right normal = -(0,1) = (0,-1)
        // Door at offset 5: at = (5,0) + (0,-1)*(0.1+0.35) = (5, -0.45)
        let door_label = out.labels.iter().find(|l| l.text == "D01").expect("D01 label");
        assert!((door_label.at.x - 5.0).abs() < 1e-9, "door x: {}", door_label.at.x);
        assert!((door_label.at.y - (-0.45)).abs() < 1e-9, "door y: {}", door_label.at.y);

        // Window at offset 2: at = (2,0) + (0,-1)*(0.45) = (2, -0.45)
        let window_label = out.labels.iter().find(|l| l.text == "W01").expect("W01 label");
        assert!((window_label.at.x - 2.0).abs() < 1e-9, "window x: {}", window_label.at.x);
        assert!((window_label.at.y - (-0.45)).abs() < 1e-9, "window y: {}", window_label.at.y);
    }

    #[test]
    fn cabinets_label_at_their_plan_centre() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        // Cabinet at (1,1), depth 0.6, rotation 0: centre = (1,1) + (0,0.3).rotate(0) = (1, 1.3)
        let cab_label = out.labels.iter().find(|l| l.text == "C01").expect("C01 label");
        assert!((cab_label.at.x - 1.0).abs() < 1e-9, "cabinet x: {}", cab_label.at.x);
        assert!((cab_label.at.y - 1.3).abs() < 1e-9, "cabinet y: {}", cab_label.at.y);
    }

    #[test]
    fn labels_carry_the_object_handle_and_layer() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        let door_label = out.labels.iter().find(|l| l.text == "D01").expect("D01 label");
        assert_eq!(door_label.layer, LAYER_DOOR_TAG);
        assert_eq!(door_label.handle, opening_handle(ArchId(0)));

        let window_label = out.labels.iter().find(|l| l.text == "W01").expect("W01 label");
        assert_eq!(window_label.layer, LAYER_WINDOW_TAG);
        assert_eq!(window_label.handle, opening_handle(ArchId(1)));

        let cab_label = out.labels.iter().find(|l| l.text == "C01").expect("C01 label");
        assert_eq!(cab_label.layer, LAYER_CASE_TAG);
        assert_eq!(cab_label.handle, cabinet_handle(ArchId(0)));
    }

    #[test]
    fn level_filter() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        // Only level 0
        schedule_labels(&model, Some(0), show, &mut out);

        // Should have labels for openings 0,1 (on wall 0, level 0) and cabinet 0
        // But not opening 2 (on wall 1, level 1)
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"D01"), "D01 missing: {:?}", texts);
        assert!(texts.contains(&"W01"), "W01 missing: {:?}", texts);
        assert!(!texts.contains(&"D02"), "D02 should not be on level 0: {:?}", texts);
    }

    #[test]
    fn a_cabinet_is_numbered_on_its_own_level_only() {
        let model = test_model();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        let cabinet_labels = |level: Option<u32>| {
            let mut out = PlanAnnotation::default();
            schedule_labels(&model, level, show, &mut out);
            out.labels.iter().filter(|l| l.layer == LAYER_CASE_TAG).count()
        };
        assert_eq!(cabinet_labels(Some(0)), 1, "the cabinet stands on level 0");
        assert_eq!(cabinet_labels(Some(1)), 0, "a level-0 cabinet is numbered on level 1's plan");
        assert_eq!(cabinet_labels(None), 1, "every level at once shows it");
    }

    #[test]
    fn numbers_off_draws_nothing() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: false, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        assert!(out.labels.is_empty(), "no labels when numbers off");
    }

    #[test]
    fn non_finite_wall_geometry_is_skipped() {
        let mut model = test_model();
        model.walls[0].start = Vec2::new(f64::NAN, 0.0);
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(!texts.contains(&"D02"), "D02 should be skipped: {:?}", texts);
        assert!(!texts.contains(&"W01"), "W01 should be skipped: {:?}", texts);
        assert!(texts.contains(&"D01"), "D01 should be present: {:?}", texts);
    }

    #[test]
    fn degenerate_wall_is_skipped() {
        let mut model = test_model();
        model.walls[0].end = model.walls[0].start;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(!texts.contains(&"D02"), "D02 should be skipped: {:?}", texts);
        assert!(!texts.contains(&"W01"), "W01 should be skipped: {:?}", texts);
        assert!(texts.contains(&"D01"), "D01 should be present: {:?}", texts);
    }

    #[test]
    fn non_finite_cabinet_position_is_skipped() {
        let mut model = test_model();
        model.cabinets[0].position = Vec2::new(f64::NAN, 1.0);
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(!texts.contains(&"C01"), "C01 should be skipped: {:?}", texts);
    }

    #[test]
    fn cabinet_rotation_affects_label_position() {
        let mut model = test_model();
        model.cabinets[0].rotation = 90.0; // degrees, like every Cabinet rotation
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let cab_label = out.labels.iter().find(|l| l.text == "C01").expect("C01 label");
        assert!((cab_label.at.x - 0.7).abs() < 1e-9, "cabinet x: {}", cab_label.at.x);
        assert!((cab_label.at.y - 1.0).abs() < 1e-9, "cabinet y: {}", cab_label.at.y);
    }

    #[test]
    fn opening_with_non_finite_offset_is_skipped() {
        let mut model = test_model();
        model.openings[0].offset = f64::NAN;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(!texts.contains(&"D02"), "D02 should be skipped: {:?}", texts);
        assert!(texts.contains(&"W01"), "W01 should be present: {:?}", texts);
    }

    #[test]
    fn opening_at_wall_start() {
        let mut model = test_model();
        model.openings[0].offset = 0.0;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let door_label = out.labels.iter().find(|l| l.text == "D01").expect("D01 label");
        // Wall 0: (0,0) to (10,0), dir=(1,0), right normal = (0,-1)
        // Door at offset 0: at = (0,0) + (0,-1)*(0.1+0.35) = (0, -0.45)
        assert!((door_label.at.x - 0.0).abs() < 1e-9, "door x: {}", door_label.at.x);
        assert!((door_label.at.y - (-0.45)).abs() < 1e-9, "door y: {}", door_label.at.y);
    }

    #[test]
    fn opening_at_wall_end() {
        let mut model = test_model();
        model.openings[0].offset = 10.0;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let door_label = out.labels.iter().find(|l| l.text == "D01").expect("D01 label");
        // Door at offset 10: at = (10,0) + (0,-1)*(0.45) = (10, -0.45)
        assert!((door_label.at.x - 10.0).abs() < 1e-9, "door x: {}", door_label.at.x);
        assert!((door_label.at.y - (-0.45)).abs() < 1e-9, "door y: {}", door_label.at.y);
    }

    #[test]
    fn wall_with_zero_thickness() {
        let mut model = test_model();
        model.walls[0].thickness = 0.0;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);
        let door_label = out.labels.iter().find(|l| l.text == "D01").expect("D01 label");
        // With zero thickness, at = (5,0) + (0,-1)*(0.35) = (5, -0.35)
        assert!((door_label.at.x - 5.0).abs() < 1e-9, "door x: {}", door_label.at.x);
        assert!((door_label.at.y - (-0.35)).abs() < 1e-9, "door y: {}", door_label.at.y);
    }

    #[test]
    fn mark_tags_show_the_mark() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: false, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        // Should have 3 door/window marks and 1 cabinet mark
        let mark_labels: Vec<_> = out.labels.iter().filter(|l| matches!(l.kind, PlanLabelKind::TypeMark)).collect();
        assert_eq!(mark_labels.len(), 4, "expected 4 mark labels, got {:?}", out.labels.iter().map(|l| &l.text).collect::<Vec<_>>());

        // Door mark should be at the same position as the number would be (numbers off)
        let door_mark = mark_labels.iter().find(|l| l.layer == LAYER_DOOR_TAG).expect("door mark");
        assert!((door_mark.at.x - 5.0).abs() < 1e-9, "door mark x: {}", door_mark.at.x);
        assert!((door_mark.at.y - (-0.45)).abs() < 1e-9, "door mark y: {}", door_mark.at.y);
        assert!(!door_mark.text.is_empty(), "door mark text should not be empty");
    }

    #[test]
    fn numbers_and_marks_both_show() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        // Should have 4 number labels and 4 mark labels
        let number_labels: Vec<_> = out.labels.iter().filter(|l| matches!(l.kind, PlanLabelKind::ScheduleNumber)).collect();
        let mark_labels: Vec<_> = out.labels.iter().filter(|l| matches!(l.kind, PlanLabelKind::TypeMark)).collect();
        assert_eq!(number_labels.len(), 4, "expected 4 number labels");
        assert_eq!(mark_labels.len(), 4, "expected 4 mark labels");

        // Mark should be 0.25 m further from the wall than the number
        let door_number = number_labels.iter().find(|l| l.layer == LAYER_DOOR_TAG).expect("door number");
        let door_mark = mark_labels.iter().find(|l| l.layer == LAYER_DOOR_TAG).expect("door mark");
        assert!((door_mark.at.y - door_number.at.y + 0.25).abs() < 1e-9, "mark should be 0.25 m further from wall");
    }

    #[test]
    fn cabinet_tags_show_trade_codes() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: false, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        let cab_mark = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && matches!(l.kind, PlanLabelKind::TypeMark)).expect("cabinet mark");
        // Cabinet at (1,1), depth 0.6, rotation 0: mark at (1, 1.3)
        assert!((cab_mark.at.x - 1.0).abs() < 1e-9, "cabinet mark x: {}", cab_mark.at.x);
        assert!((cab_mark.at.y - 1.3).abs() < 1e-9, "cabinet mark y: {}", cab_mark.at.y);
        assert!(!cab_mark.text.is_empty(), "cabinet mark text should not be empty");
    }

    #[test]
    fn marks_on_skips_niche_openings() {
        let mut model = test_model();
        model.openings.push(Opening {
            id: ArchId(3),
            host: ArchId(0),
            offset: 6.0,
            width: 0.6,
            height: 0.9,
            sill: 1.0,
            kind: OpeningKind::Niche,
            ..Default::default()
        });
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        assert_eq!(out.labels.iter().filter(|l| matches!(l.kind, PlanLabelKind::TypeMark)).count(), 4);
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(3))), "a niche gets no plan tag");
    }

    #[test]
    fn cabinet_mark_sits_below_the_number_when_both_are_on() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        let number =
            out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && matches!(l.kind, PlanLabelKind::ScheduleNumber)).expect("cabinet number");
        let mark = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && matches!(l.kind, PlanLabelKind::TypeMark)).expect("cabinet mark");
        assert!((mark.at.x - number.at.x).abs() < 1e-9, "cabinet mark stays in the same column: {}", mark.at.x);
        assert!((mark.at.y - (number.at.y - 0.25)).abs() < 1e-9, "cabinet mark is 0.25 m below the number: {}", mark.at.y);
    }

    /// With numbers off the mark takes the number's spot; with both on it sits further out, 0.25 m
    /// from the wall for an opening and 0.25 m below the number for a cabinet.
    #[test]
    fn marks_take_the_numbers_spot_when_numbers_are_off() {
        let model = test_model();
        let mut marks = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut marks);
        let mut both = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut both);
        let of = |out: &PlanAnnotation, layer: &str, kind: PlanLabelKind| -> PlanLabel {
            out.labels.iter().find(|l| l.layer == layer && l.kind == kind).cloned().expect("label")
        };

        let door_mark = of(&marks, LAYER_DOOR_TAG, PlanLabelKind::TypeMark);
        let door_number = of(&both, LAYER_DOOR_TAG, PlanLabelKind::ScheduleNumber);
        assert!((door_mark.at.y - door_number.at.y).abs() < 1e-9, "an opening's mark takes the number's spot when numbers are off");

        let cab_mark = of(&marks, LAYER_CASE_TAG, PlanLabelKind::TypeMark);
        let cab_number = of(&both, LAYER_CASE_TAG, PlanLabelKind::ScheduleNumber);
        assert!((cab_mark.at.y - cab_number.at.y).abs() < 1e-9, "a cabinet's mark takes the number's spot when numbers are off");
        assert!((of(&both, LAYER_DOOR_TAG, PlanLabelKind::TypeMark).at.y - door_number.at.y + 0.25).abs() < 1e-9);
        let cab_mark_both = of(&both, LAYER_CASE_TAG, PlanLabelKind::TypeMark);
        assert!((cab_mark_both.at.y - (cab_number.at.y - 0.25)).abs() < 1e-9, "a cabinet's mark is 0.25 m below the number when both are on");
    }

    /// Marks follow the level filter exactly as numbers do: only the shown level's objects are
    /// tagged, and an object of another level is left out.
    #[test]
    fn marks_respect_the_level_filter() {
        let model = test_model();
        let marks_of = |level: Option<u32>| {
            let mut out = PlanAnnotation::default();
            schedule_labels(&model, level, RoomLabelShow { marks: true, ..Default::default() }, &mut out);
            out.labels.iter().filter(|l| l.kind == PlanLabelKind::TypeMark).cloned().collect::<Vec<_>>()
        };
        let upper = marks_of(Some(1));
        assert_eq!(upper.len(), 1, "{:?}", upper.iter().map(|l| &l.text).collect::<Vec<_>>());
        assert_eq!(upper[0].handle, opening_handle(ArchId(2)), "the door of wall 1 is the one tagged on level 1");
        assert!(!marks_of(Some(0)).iter().any(|l| l.handle == opening_handle(ArchId(2))), "a level-1 door is not tagged on level 0");
        assert_eq!(marks_of(None).len(), 4, "every level at once tags the three openings and the cabinet");
    }

    /// An opening whose offset overflows puts its mark off to infinity: nothing is drawn for it,
    /// never a label at an infinite point.
    #[test]
    fn an_overflowing_opening_offset_draws_no_mark() {
        let mut model = test_model();
        model.openings[0].offset = f64::MAX;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))), "an overflowing offset draws no label");
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    #[test]
    fn cabinet_labels_with_overflowed_positions_are_skipped() {
        let mut model = test_model();
        model.cabinets[0].position = Vec2::new(f64::MAX, f64::MAX);
        model.cabinets[0].depth = f64::MAX;
        let mut out = PlanAnnotation::default();
        let show = RoomLabelShow { numbers: true, marks: true, ..Default::default() };
        schedule_labels(&model, None, show, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == cabinet_handle(ArchId(0))), "an overflowing cabinet label is skipped, not drawn at infinity");
    }

    /// A garage door and a cased opening are doors as far as the plan tag is concerned: each one
    /// carries a mark on the door tag layer, with its own handle, and the window keeps the glazing
    /// layer.
    #[test]
    fn garage_and_cased_openings_take_the_door_tag_mark() {
        let mut model = test_model();
        model.openings.push(Opening {
            id: ArchId(4),
            host: ArchId(0),
            offset: 7.0,
            width: 1.8,
            height: 2.1,
            kind: OpeningKind::GarageDoor,
            ..Default::default()
        });
        model.openings.push(Opening {
            id: ArchId(5),
            host: ArchId(0),
            offset: 8.5,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::CasedOpening,
            ..Default::default()
        });
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        for id in [ArchId(4), ArchId(5)] {
            let handle = opening_handle(id);
            let mark = out.labels.iter().find(|l| l.handle == handle && l.kind == PlanLabelKind::TypeMark).expect("door tag mark");
            assert_eq!(mark.layer, LAYER_DOOR_TAG, "handle {handle:?}");
            assert!(!mark.text.is_empty(), "handle {handle:?}");
        }
        // The garage door sits beyond the cased opening, both 0.45 m out from the wall face.
        let first = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(4))).expect("first");
        let second = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(5))).expect("second");
        assert!((first.at.x - 7.0).abs() < 1e-9, "garage x: {}", first.at.x);
        assert!((second.at.x - 8.5).abs() < 1e-9, "cased x: {}", second.at.x);
        assert!((first.at.y - (-0.45)).abs() < 1e-9, "garage y: {}", first.at.y);
    }

    /// A window's mark is tagged on the glazing layer and carries the window's own handle, at the
    /// same spot its schedule number would take.
    #[test]
    fn window_mark_uses_the_glazing_tag_layer_and_handle() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let mark = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(1))).expect("window mark");
        assert_eq!(mark.layer, LAYER_WINDOW_TAG);
        assert_eq!(mark.kind, PlanLabelKind::TypeMark);
        assert!(!mark.text.is_empty(), "a window mark is never empty");
        assert!((mark.at.x - 2.0).abs() < 1e-9, "window mark x: {}", mark.at.x);
        assert!((mark.at.y - (-0.45)).abs() < 1e-9, "window mark y: {}", mark.at.y);
    }

    /// A wall whose thickness cannot be read tags nothing: the mark follows the same guard as the
    /// schedule number, so no label is ever drawn from an unusable wall.
    #[test]
    fn a_wall_of_non_finite_thickness_draws_no_mark() {
        let mut model = test_model();
        model.walls[0].thickness = f64::NAN;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))), "no door mark from a wall of unknown thickness");
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(1))), "no window mark from a wall of unknown thickness");
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    #[test]
    fn huge_wall_coordinates_do_not_draw_distant_tags() {
        let mut model = test_model();
        model.walls[0].end = Vec2::new(MAX_PLAN_TAG_DISTANCE * 4.0, 0.0);
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))), "a tag beyond the drawing distance is not drawn");
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(1))), "a tag beyond the drawing distance is not drawn");
        assert!(out.labels.iter().all(|l| l.at.x.abs() <= MAX_PLAN_TAG_DISTANCE && l.at.y.abs() <= MAX_PLAN_TAG_DISTANCE));
    }

    #[test]
    fn zero_length_wall_draws_no_number_or_mark_tags() {
        let mut model = test_model();
        model.walls[0].end = model.walls[0].start;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0)) || l.handle == opening_handle(ArchId(1))));
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
        let mark_count = out.labels.iter().filter(|l| l.kind == PlanLabelKind::TypeMark).count();
        assert_eq!(mark_count, 2, "only the level-1 door and the cabinet remain tagged");
    }

    #[test]
    fn cabinet_mark_stays_drawing_down_when_both_tags_are_on() {
        let mut model = test_model();
        model.cabinets[0].rotation = 90.0; // degrees, like every Cabinet rotation
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);

        let number =
            out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && matches!(l.kind, PlanLabelKind::ScheduleNumber)).expect("cabinet number");
        let mark = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && matches!(l.kind, PlanLabelKind::TypeMark)).expect("cabinet mark");
        assert!((mark.at.x - number.at.x).abs() < 1e-9, "cabinet mark stays in the same column: {}", mark.at.x);
        assert!((mark.at.y - (number.at.y - 0.25)).abs() < 1e-9, "cabinet mark is 0.25 m below the number: {}", mark.at.y);
    }

    /// A wall longer than the drawing distance is hostile: its openings are not tagged, while
    /// objects on ordinary walls are.
    #[test]
    fn huge_wall_length_does_not_tag_openings_on_that_wall() {
        let mut model = test_model();
        model.walls[0].end = Vec2::new(MAX_PLAN_TAG_DISTANCE * 4.0, 0.0);
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))));
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(1))));
        assert!(out.labels.iter().any(|l| l.handle == opening_handle(ArchId(2))));
        assert!(out.labels.iter().all(|l| l.at.is_finite()));
    }

    /// Marks obey the same wall-length guard as numbers: an oversized wall contributes no marks.
    #[test]
    fn huge_wall_length_tags_nothing_when_marks_only() {
        let mut model = test_model();
        model.walls[0].end = Vec2::new(MAX_PLAN_TAG_DISTANCE * 4.0, 0.0);
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0)) || l.handle == opening_handle(ArchId(1))));
        assert!(out.labels.iter().any(|l| l.handle == opening_handle(ArchId(2))));
        assert!(out.labels.iter().all(|l| l.at.is_finite()));
    }

    /// A wall exactly at the drawing-distance cap is ordinary geometry, so its openings still get
    /// marks near the wall start.
    #[test]
    fn wall_length_at_the_cap_still_tags_an_opening_near_its_start() {
        let mut model = test_model();
        model.walls[0].end = Vec2::new(MAX_PLAN_TAG_DISTANCE, 0.0);
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let door = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("door mark");
        let window = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(1))).expect("window mark");
        assert!((door.at.x - 5.0).abs() < 1e-9);
        assert!((window.at.x - 2.0).abs() < 1e-9);
        assert!(door.at.is_finite() && window.at.is_finite());
    }

    #[test]
    fn tag_mark_is_the_doc_mark_of_the_door() {
        let mut model = test_model();
        model.walls[0].exterior = false;
        model.openings.push(Opening {
            id: ArchId(6),
            host: ArchId(0),
            offset: 6.5,
            width: 1.4,
            height: 2.1,
            kind: OpeningKind::Door,
            ..Opening::default()
        });
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);
        let mark = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(6))).expect("door mark");
        assert_eq!(mark.text, "D112101");
    }

    /// A model whose walls carry ids matching their positions, so the plan geometry lookup and
    /// `ArchModel::wall` agree, and one cabinet on level 0.
    fn marked_model() -> ArchModel {
        let mut model = ArchModel::default();
        model.levels = vec![
            cadcraft_doc::arch::Level { index: 0, name: "L0".into(), ..Default::default() },
            cadcraft_doc::arch::Level { index: 1, name: "L1".into(), ..Default::default() },
        ];
        for id in [0, 1] {
            model.walls.push(Wall {
                id: ArchId(id),
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                base_level: id,
                exterior: false,
                ..Wall::default()
            });
        }
        model.cabinets.push(Cabinet { id: ArchId(4), position: Vec2::new(1.0, 1.0), width: 0.6, depth: 0.6, height: 0.8, ..Cabinet::default() });
        model
    }

    /// Every mark tag reads the shared mark of its own object: a door, a window, a garage door and
    /// a cased opening through `Opening::opening_type`, the cabinet through
    /// `casework_mark::cabinet_mark`, and a niche — which has no mark — is never tagged.
    #[test]
    fn every_mark_label_is_the_shared_mark_of_its_object() {
        let mut model = marked_model();
        let openings = [
            (ArchId(0), OpeningKind::Door, 1.4, 2.1, 0.0),
            (ArchId(1), OpeningKind::Window, 0.9, 1.2, 0.9),
            (ArchId(2), OpeningKind::GarageDoor, 2.4, 2.1, 0.0),
            (ArchId(3), OpeningKind::CasedOpening, 0.9, 2.1, 0.0),
        ];
        for (id, kind, width, height, sill) in openings {
            model.openings.push(Opening { id, host: ArchId(0), offset: 2.0 + id.0 as f64, width, height, sill, kind, ..Opening::default() });
        }
        model.openings.push(Opening {
            id: ArchId(5),
            host: ArchId(0),
            offset: 9.0,
            width: 0.6,
            height: 0.9,
            sill: 1.0,
            kind: OpeningKind::Niche,
            ..Opening::default()
        });

        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(5))), "a niche carries no mark");

        for (id, layer) in [(ArchId(0), LAYER_DOOR_TAG), (ArchId(1), LAYER_WINDOW_TAG), (ArchId(2), LAYER_DOOR_TAG), (ArchId(3), LAYER_DOOR_TAG)] {
            let label = out.labels.iter().find(|l| l.handle == opening_handle(id) && l.kind == PlanLabelKind::TypeMark).expect("mark");
            assert_eq!(label.layer, layer, "the opening on handle {:?} is tagged on the wrong layer", id);
            let expected = match model.openings.iter().find(|o| o.id == id).map(|o| o.opening_type()) {
                Some(OpeningType::Door(t)) => opening_type::door_mark(&t, false),
                Some(OpeningType::Window(t)) => opening_type::window_mark(&t),
                _ => String::new(),
            };
            assert!(!expected.is_empty(), "the opening on handle {:?} has no shared mark", id);
            assert_eq!(label.text, expected, "the tag does not read the shared mark of its object");
        }

        let cab = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::TypeMark).expect("cabinet mark");
        let expected = crate::casework_mark::cabinet_mark(&model, &model.cabinets[0]);
        assert!(!expected.is_empty(), "a cabinet always has a trade code");
        assert_eq!(cab.text, expected);
        assert!(out.labels.iter().all(|l| l.at.is_finite()));
    }

    /// A wall thickness past the drawing distance puts every tag off to infinity: nothing is drawn
    /// for its openings, and no label ever sits at a non-finite point.
    #[test]
    fn a_huge_wall_thickness_draws_no_tag() {
        let mut model = test_model();
        model.walls[0].thickness = f64::MAX;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))), "a door of infinite wall thickness is not tagged");
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(1))), "a window of infinite wall thickness is not tagged");
        assert!(out.labels.iter().any(|l| l.handle == opening_handle(ArchId(2))), "the other wall still tags its door");
        assert!(out.labels.iter().all(|l| l.at.is_finite()));
    }

    /// A cabinet deeper than the drawing distance puts its mark off to infinity: it is not drawn.
    #[test]
    fn a_huge_cabinet_depth_draws_no_mark() {
        let mut model = test_model();
        model.cabinets[0].depth = f64::MAX;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        assert!(!out.labels.iter().any(|l| l.layer == LAYER_CASE_TAG), "a cabinet beyond the drawing distance is not tagged");
        assert!(out.labels.iter().all(|l| l.at.is_finite()));
    }

    /// Two doors of one type on two walls carry the same shared mark on the door tag layer, each at
    /// its own object's handle and its own wall's face.
    /// The exterior flag of the host wall is part of a door's shared mark, so every door tag reads
    /// `opening_type::door_mark` with its own wall's flag.
    #[test]
    fn a_door_tag_reads_the_shared_mark_of_its_own_host_wall() {
        let mut model = marked_model();
        model.walls[0].exterior = true;
        model.walls[1].exterior = false;
        for (i, host) in [0, 1].into_iter().enumerate() {
            model.openings.push(Opening {
                id: ArchId(i as u32),
                host: ArchId(host),
                offset: 2.0,
                width: 1.4,
                height: 2.1,
                kind: OpeningKind::Door,
                ..Opening::default()
            });
        }
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let mark_of = |opening: &Opening| match opening.opening_type() {
            OpeningType::Door(t) => opening_type::door_mark(&t, model.wall(opening.host).map_or(true, |w| w.exterior)),
            _ => String::new(),
        };
        let exterior = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("exterior door mark");
        let interior = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(1))).expect("interior door mark");
        assert!(!exterior.text.is_empty(), "a door mark is never empty");
        assert_eq!(exterior.text, mark_of(&model.openings[0]));
        assert_eq!(interior.text, mark_of(&model.openings[1]));
        assert_eq!(exterior.layer, LAYER_DOOR_TAG);
        assert_eq!(interior.layer, LAYER_DOOR_TAG);
    }

    /// A window's mark is read from its type alone, never from its size: windows of one type at
    /// different widths carry the same mark on the glazing tag layer.
    #[test]
    fn a_window_tag_mark_does_not_depend_on_the_opening_size() {
        let mut model = marked_model();
        for (i, width) in [0.9, 1.2, 1.8].into_iter().enumerate() {
            model.openings.push(Opening {
                id: ArchId(i as u32),
                host: ArchId(0),
                offset: 2.0 + i as f64,
                width,
                height: 1.2,
                sill: 0.9,
                kind: OpeningKind::Window,
                ..Opening::default()
            });
        }
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let mark = |id: ArchId| -> String {
            out.labels
                .iter()
                .find(|l| l.handle == opening_handle(id) && l.kind == PlanLabelKind::TypeMark)
                .map(|l| l.text.clone())
                .unwrap_or_default()
        };
        let expected = match model.openings[0].opening_type() {
            OpeningType::Window(t) => opening_type::window_mark(&t),
            _ => String::new(),
        };
        assert!(!expected.is_empty(), "a window mark is never empty");
        for id in [ArchId(0), ArchId(1), ArchId(2)] {
            assert_eq!(mark(id), expected, "the mark never reads the opening's width");
        }
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    /// A cabinet's plan tag reads its trade code from `casework_mark`, never its `C01` schedule
    /// number, however the numbering path numbers it.
    #[test]
    fn a_cabinet_tag_reads_the_trade_code_not_the_schedule_number() {
        let mut model = marked_model();
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let cab = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::TypeMark).expect("cabinet mark");
        let code = crate::casework_mark::cabinet_mark(&model, &model.cabinets[0]);
        let number = crate::schedule::numbers(&model).get(&(ArchKind::Cabinet, ArchId(4))).cloned().unwrap_or_default();
        assert!(!code.is_empty(), "a cabinet always has a trade code");
        assert_eq!(cab.text, code);
        assert_eq!(number, "C01");
        assert_ne!(cab.text, number, "the tag reads the trade code, not the schedule number");
    }

    #[test]
    fn two_identical_doors_on_two_walls_tag_one_mark_each() {
        let mut model = marked_model();
        for (i, host) in [ArchId(0), ArchId(1)].into_iter().enumerate() {
            model.openings.push(Opening {
                id: ArchId(i as u32),
                host,
                offset: 2.0,
                width: 1.4,
                height: 2.1,
                kind: OpeningKind::Door,
                ..Opening::default()
            });
        }
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let first = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("first door mark");
        let second = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(1))).expect("second door mark");
        assert_eq!(first.kind, PlanLabelKind::TypeMark);
        assert_eq!(second.kind, PlanLabelKind::TypeMark);
        assert_eq!(first.layer, LAYER_DOOR_TAG);
        assert_eq!(second.layer, LAYER_DOOR_TAG);
        assert!(!first.text.is_empty(), "a door mark is never empty");
        assert_eq!(first.text, second.text, "one type is one mark on either wall");
        assert!((first.at.x - 2.0).abs() < 1e-9, "door on wall 0 x: {}", first.at.x);
        assert!((second.at.x - 2.0).abs() < 2e-9, "door on wall 1 x: {}", second.at.x);
    }

    /// An opening placed before the wall start is ordinary geometry: its mark is drawn beside that
    /// point, finite and never at an infinite coordinate.
    #[test]
    fn a_negative_opening_offset_tags_the_mark_at_a_finite_point() {
        let mut model = test_model();
        model.walls[0].exterior = false;
        model.openings[0].offset = -1.0;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let mark = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("door mark");
        assert!((mark.at.x - (-1.0)).abs() < 1e-9, "door mark x: {}", mark.at.x);
        // Marks off: 0.35 m past a face that already sits 0.1 m out on a 0.2 m wall.
        assert!((mark.at.y - (-0.45)).abs() < 1e-9, "door mark y: {}", mark.at.y);
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    /// The plan tag follows the cabinet's rotation: half a turn puts the mark on the other side of
    /// the cabinet's footprint, still 0.25 m below the number when both tags are on.
    #[test]
    fn a_cabinet_rotated_half_a_turn_tags_its_mark_on_the_far_side() {
        let mut model = test_model();
        model.cabinets[0].rotation = 180.0; // degrees, like every Cabinet rotation
        let mut marks = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut marks);
        let mark = marks.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::TypeMark).expect("cabinet mark");
        assert!((mark.at.x - 1.0).abs() < 1e-9, "cabinet mark x: {}", mark.at.x);
        assert!((mark.at.y - 0.7).abs() < 1e-9, "cabinet mark y: {}", mark.at.y);

        let mut both = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut both);
        let number = both.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::ScheduleNumber).expect("cabinet number");
        let mark_both = both.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::TypeMark).expect("cabinet mark");
        assert!((mark_both.at.x - number.at.x).abs() < 1e-9, "the mark stays in the same column: {}", mark_both.at.x);
        assert!((mark_both.at.y - (number.at.y - 0.25)).abs() < 1e-9, "the mark stays 0.25 m below the number: {}", mark_both.at.y);
    }

    /// A door whose size is hostile still carries its mark in plan: the tag reads the shared type
    /// mark, never a width, so a `NaN` size draws no less a mark than a normal one.
    #[test]
    fn a_door_of_non_finite_size_still_tags_its_shared_mark() {
        let mut model = test_model();
        model.walls[0].exterior = false;
        model.openings[0].width = f64::NAN;
        model.openings[0].height = f64::NAN;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);

        let mark = out.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("door mark");
        assert!(!mark.text.is_empty(), "a door mark is never empty, whatever its size");
        assert!((mark.at.x - 5.0).abs() < 1e-9, "door mark x: {}", mark.at.x);
        // Marks off: 0.35 m past the wall face, which sits 0.1 m out on a 0.2 m wall.
        assert!((mark.at.y - (-0.45)).abs() < 1e-9, "door mark y: {}", mark.at.y);
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    /// A wall's thickness decides how far its marks sit from its face: at half the drawing distance
    /// they are still inside the cap, and at twice it they are past the cap and not drawn at all.
    #[test]
    fn a_wall_thickness_beyond_the_cap_draws_no_marks() {
        let thick = |thickness: f64| {
            let mut model = test_model();
            model.walls[0].thickness = thickness;
            let mut out = PlanAnnotation::default();
            schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut out);
            out
        };

        let at_half = thick(MAX_PLAN_TAG_DISTANCE * 0.5);
        let door = at_half.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("door mark at half the cap");
        assert!(door.at.is_finite(), "a mark inside the cap is finite");
        assert!(door.at.y.abs() <= MAX_PLAN_TAG_DISTANCE, "the mark stays within the drawing distance");

        let past = thick(MAX_PLAN_TAG_DISTANCE * 2.0);
        assert!(!past.labels.iter().any(|l| l.handle == opening_handle(ArchId(0))), "a mark past the cap is not drawn");
        assert!(!past.labels.iter().any(|l| l.handle == opening_handle(ArchId(1))), "a window mark past the cap is not drawn");
        assert!(past.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    /// A label show left at its default turns both switches off, so a model of doors, windows and a
    /// cabinet draws no tag at all.
    #[test]
    fn a_default_label_show_draws_no_tags() {
        let model = test_model();
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow::default(), &mut out);
        let texts: Vec<&str> = out.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(out.labels.is_empty(), "a default show draws no tag: {:?}", texts);
    }

    /// A thicker wall pushes every tag further out — the mark sits 0.35 m past the face, and with
    /// both tags on the mark is 0.25 m past the number however thick the wall is.
    #[test]
    fn the_mark_follows_the_wall_face_and_stays_quarter_metre_past_the_number() {
        let mut model = test_model();
        model.walls[0].thickness = 0.4;

        let mut marks = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { marks: true, ..Default::default() }, &mut marks);
        let door = marks.labels.iter().find(|l| l.handle == opening_handle(ArchId(0))).expect("door mark");
        assert!((door.at.y - (-0.55)).abs() < 1e-9, "door mark y: {}", door.at.y);

        let mut both = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut both);
        let number =
            both.labels.iter().find(|l| l.handle == opening_handle(ArchId(0)) && l.kind == PlanLabelKind::ScheduleNumber).expect("door number");
        let mark = both.labels.iter().find(|l| l.handle == opening_handle(ArchId(0)) && l.kind == PlanLabelKind::TypeMark).expect("door mark");
        assert!((number.at.y - (-0.55)).abs() < 1e-9, "door number y: {}", number.at.y);
        assert!((mark.at.y - (number.at.y - 0.25)).abs() < 1e-9, "the mark is 0.25 m past the number: {}", mark.at.y);
        assert!(door.at.is_finite() && number.at.is_finite() && mark.at.is_finite(), "every tag is at a finite point");
    }

    /// An opening whose host wall the model cannot read is never tagged: with no wall there is no
    /// face to sit beside, and nothing is drawn for it.
    #[test]
    fn an_opening_on_a_wall_the_model_cannot_read_draws_no_tag() {
        let mut model = test_model();
        model.openings.push(Opening {
            id: ArchId(9),
            host: ArchId(7),
            offset: 1.0,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::Door,
            ..Opening::default()
        });
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        assert!(!out.labels.iter().any(|l| l.handle == opening_handle(ArchId(9))), "an opening without a readable host wall draws no tag");
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
    }

    /// A cabinet of no depth still tags at its own position, with the mark in the same column and
    /// 0.25 m below the number when both tags are on.
    #[test]
    fn a_zero_depth_cabinet_tags_at_its_own_position() {
        let mut model = test_model();
        model.cabinets[0].depth = 0.0;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        let number = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::ScheduleNumber).expect("cabinet number");
        let mark = out.labels.iter().find(|l| l.layer == LAYER_CASE_TAG && l.kind == PlanLabelKind::TypeMark).expect("cabinet mark");
        assert!((number.at.x - 1.0).abs() < 1e-9, "cabinet number x: {}", number.at.x);
        assert!((number.at.y - 1.0).abs() < 1e-9, "cabinet number y: {}", number.at.y);
        assert!((mark.at.x - number.at.x).abs() < 1e-9, "the mark stays in the same column: {}", mark.at.x);
        assert!((mark.at.y - 0.75).abs() < 1e-9, "cabinet mark y: {}", mark.at.y);
    }

    /// A rotation past a full turn is ordinary finite geometry: the cabinet is still tagged, one half
    /// depth from its centre, at a finite point inside the drawing distance.
    #[test]
    fn a_cabinet_rotated_past_a_full_turn_still_tags_a_finite_point() {
        let mut model = test_model();
        model.cabinets[0].rotation = std::f64::consts::TAU * 8.0 + 0.5;
        let mut out = PlanAnnotation::default();
        schedule_labels(&model, None, RoomLabelShow { numbers: true, marks: true, ..Default::default() }, &mut out);
        assert!(out.labels.iter().any(|l| l.layer == LAYER_CASE_TAG), "a rotated cabinet is still tagged");
        assert!(out.labels.iter().all(|l| l.at.is_finite()), "every drawn label lies at a finite point");
        assert!(out.labels.iter().all(|l| l.at.x.abs() <= MAX_PLAN_TAG_DISTANCE && l.at.y.abs() <= MAX_PLAN_TAG_DISTANCE));
    }
}
