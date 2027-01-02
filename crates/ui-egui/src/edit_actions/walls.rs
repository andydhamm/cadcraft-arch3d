//! What is done with a selected wall or stair.

use cadcraft_doc::arch::{RoofDirective, Stair, StairShape, Wall, stair_label, wall_label};
use serde_json::json;

use super::{Action, Does, Subject, Unit, edit};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[
    Action {
        id: "wall.gable",
        label: "Gable End",
        tip: "Whether this wall ends in a gable",
        icon: Icon::ArchRoof,
        kinds: &["wall"],
        several: true,
        command: "wall.gable",
        does: gable,
    },
    Action {
        id: "wall.split",
        label: "Split",
        tip: "Cut the wall in two at a place you pick",
        icon: Icon::ArchSplit,
        kinds: &["wall"],
        several: false,
        command: "wall.split",
        does: split,
    },
    Action {
        id: "wall.type",
        label: "Wall Type",
        tip: "What the wall is built of, from the wall types of the drawing",
        icon: Icon::ArchWall,
        kinds: &["wall"],
        several: true,
        command: "wall.edit",
        does: wall_type,
    },
    Action {
        id: "wall.follow",
        label: "Follow the Ceiling",
        tip: "Make the wall top follow the ceiling or roof over it",
        icon: Icon::ArchCeiling,
        kinds: &["wall"],
        several: true,
        command: "wall.edit",
        does: follow,
    },
    Action {
        id: "wall.length.end",
        label: "Length",
        tip: "Set the length of the wall; its end moves",
        icon: Icon::Lengthen,
        kinds: &["wall"],
        several: false,
        command: "wall.length",
        does: length_end,
    },
    Action {
        id: "wall.length.start",
        label: "Length, Move Start",
        tip: "Set the length of the wall; its start moves",
        icon: Icon::Lengthen,
        kinds: &["wall"],
        several: false,
        command: "wall.length",
        does: length_start,
    },
    Action {
        id: "stair.turn",
        label: "Turn",
        tip: "Turn the stair a quarter, or its landing to the other side",
        icon: Icon::Rotate,
        kinds: &["stair"],
        several: false,
        command: "stair.edit",
        does: stair_turn,
    },
    Action {
        id: "stair.railing",
        label: "Railing",
        tip: "Which sides of the stair have a railing",
        icon: Icon::ArchRailing,
        kinds: &["stair"],
        several: true,
        command: "stair.edit",
        does: stair_railing,
    },
    Action {
        id: "stair.fit",
        label: "Best Fit",
        tip: "Fit the stair to the floors it connects",
        icon: Icon::ArchStair,
        kinds: &["stair"],
        several: true,
        command: "stair.edit",
        does: stair_fit,
    },
];

/// The selected walls.
fn walls<'a>(subject: &Subject<'a>) -> Vec<&'a Wall> {
    subject.model().into_iter().flat_map(|model| &model.walls).filter(|w| subject.ids.contains(&wall_label(w.id))).collect()
}

/// The selected stairs.
fn stairs<'a>(subject: &Subject<'a>) -> Vec<&'a Stair> {
    subject.model().into_iter().flat_map(|model| &model.stairs).filter(|s| subject.ids.contains(&stair_label(s.id))).collect()
}

/// A switch over every selected object: ticked while all of them have it, and a press gives the other value.
fn switch(subject: &Subject, command: &'static str, key: &str, on: bool) -> Does {
    match edit(subject, command, json!({ key: !on })) {
        Does::Run { command, params, .. } => Does::Run { command, params, checked: Some(on) },
        other => other,
    }
}

/// Turn the gable ends of the selected walls on or off; the row is ticked while they are on.
fn gable(subject: &Subject) -> Does {
    switch(subject, "wall.gable", "gable", walls(subject).iter().all(|w| matches!(w.roof_directive, RoofDirective::Gable)))
}

/// Start the wall split tool.
fn split(_subject: &Subject) -> Does {
    Does::Start("wall.split")
}

/// The wall types as Properties lists them. The one all selected walls have is ticked, and another stands first.
fn wall_type(subject: &Subject) -> Does {
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let selected = walls(subject);
    let mut types = crate::palettes::wall_types(model);
    let now = types.iter().position(|name| selected.iter().all(|w| w.wall_type.eq_ignore_ascii_case(name)));
    let present = now.map(|n| types[n].clone());
    if now == Some(0) && types.len() > 1 {
        types.swap(0, 1);
    }
    let choice = |name: String| {
        let does = edit(subject, "wall.edit", json!({ "type": name }));
        let tick = present.as_ref() == Some(&name);
        (name, Some(tick), does)
    };
    Does::Choose { command: "wall.edit", choices: types.into_iter().map(choice).collect() }
}

/// Whether the tops of the selected walls follow the ceiling or the roof over them.
fn follow(subject: &Subject) -> Does {
    switch(subject, "wall.edit", "toCeiling", walls(subject).iter().all(|w| w.to_ceiling))
}

/// Ask for the wall's straight length from its end.
fn length_end(subject: &Subject) -> Does {
    ask_length(subject, "end")
}

/// Ask for the wall's straight length by moving its start end.
fn length_start(subject: &Subject) -> Does {
    ask_length(subject, "start")
}

/// Build a wall length prompt for one end.
fn ask_length(subject: &Subject, end: &'static str) -> Does {
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let Some(wall) = walls(subject).first().copied() else { return Does::No("Select one object") };
    if wall.curve.is_some() {
        return Does::No("A curved wall has no straight length");
    }
    Does::Ask {
        command: "wall.length",
        params: json!({ "id": id, "end": end }),
        key: "length",
        unit: Unit::Length,
        value: format_length(wall.start.dist(wall.end)),
    }
}

/// Turn a straight stair or put its landing on either side.
fn stair_turn(subject: &Subject) -> Does {
    let Some(stair) = stairs(subject).first().copied() else { return Does::No("Select one object") };
    let mut choices = vec![
        ("Quarter turn left".to_string(), None, edit(subject, "stair.edit", json!({ "direction": quarter_turn(stair.direction, false) }))),
        ("Quarter turn right".to_string(), None, edit(subject, "stair.edit", json!({ "direction": quarter_turn(stair.direction, true) }))),
    ];
    if stair.shape != StairShape::Straight {
        choices.push(("Landing to the left".to_string(), None, edit(subject, "stair.edit", json!({ "turn": "left" }))));
        choices.push(("Landing to the right".to_string(), None, edit(subject, "stair.edit", json!({ "turn": "right" }))));
    }
    Does::Choose { command: "stair.edit", choices }
}

/// Set railings on both sides, one side, or none.
fn stair_railing(subject: &Subject) -> Does {
    let rail = |left: &str, right: &str| edit(subject, "stair.edit", json!({ "railLeft": left, "railRight": right }));
    Does::Choose {
        command: "stair.edit",
        choices: vec![
            ("Both sides".to_string(), None, rail("on", "on")),
            ("Left".to_string(), None, rail("on", "off")),
            ("Right".to_string(), None, rail("off", "on")),
            ("None".to_string(), None, rail("off", "off")),
        ],
    }
}

/// Work the risers of the selected stairs out of the rise between the two floors each of them joins.
fn stair_fit(subject: &Subject) -> Does {
    let joins = |stair: &&Stair| stair.to_level != stair.from_level && subject.model().is_some_and(|model| model.level(stair.to_level).is_some());
    if !stairs(subject).iter().all(joins) {
        return Does::No("This stair leads to no other floor");
    }
    edit(subject, "stair.edit", json!({ "fit": true }))
}

/// A quarter turn in degrees, kept in `0..360`.
fn quarter_turn(direction: f64, right: bool) -> f64 {
    let delta = if right { -90.0 } else { 90.0 };
    (direction + delta).rem_euclid(360.0)
}

/// Format a drawing length for a prompt default.
fn format_length(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    format!("{value:.3}").trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::CadApp;
    use cadcraft_doc::ArchId;

    fn app_with_wall(curved: bool) -> CadApp {
        let mut s = cadcraft_engine::Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [4.0, 0.0]], "thickness": 0.2})).expect("a wall");
        if curved {
            s.execute("wall.curve", &json!({"id": "w0", "radius": 10.0})).expect("a curved wall");
        }
        CadApp::new(s, crate::Services::default())
    }

    fn app_with_stair(shape: StairShape) -> CadApp {
        let mut s = cadcraft_engine::Session::new();
        s.execute("level", &json!({"above": 0})).expect("a second level");
        let mut stair: Value = json!({
            "start": [1.0, 1.0],
            "direction": 0.0,
            "width": 0.9,
            "fromLevel": 0,
            "toLevel": 1,
            "totalRise": 2.7,
            "risers": 16,
            "treadDepth": 0.254
        });
        match shape {
            StairShape::Straight => stair["shape"] = json!("straight"),
            StairShape::L => {
                stair["shape"] = json!("l");
                stair["turn"] = json!("left");
            }
            StairShape::U => {
                stair["shape"] = json!("u");
                stair["turn"] = json!("right");
            }
        }
        s.execute("stair", &stair).expect("a stair");
        CadApp::new(s, crate::Services::default())
    }

    #[test]
    fn a_wall_offers_type_split_and_length() {
        let mut app = app_with_wall(false);
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let subject = Subject::of(&app).expect("a wall");
        let offered: Vec<&str> = super::super::actions(&subject).iter().map(|(a, _)| a.id).collect();
        for id in ["wall.gable", "wall.split", "wall.type", "wall.follow", "wall.length.end", "wall.length.start"] {
            assert!(offered.contains(&id), "a wall offers {id}: {offered:?}");
        }
    }

    #[test]
    fn a_quarter_turn_adds_ninety_degrees() {
        assert_eq!(quarter_turn(0.0, false), 90.0);
        assert_eq!(quarter_turn(90.0, true), 0.0);
        assert_eq!(quarter_turn(350.0, false), 80.0);
    }

    #[test]
    fn a_stair_with_a_landing_can_turn_it() {
        let mut app = app_with_stair(StairShape::L);
        app.session.set_selection(vec![cadcraft_doc::arch::stair_handle(ArchId(0))]);
        let subject = Subject::of(&app).expect("a stair");
        let Does::Choose { choices, .. } = stair_turn(&subject) else { panic!("stair turn chooses") };
        let labels: Vec<&str> = choices.iter().map(|(label, _, _)| label.as_str()).collect();
        assert!(labels.contains(&"Quarter turn left"));
        assert!(labels.contains(&"Quarter turn right"));
        assert!(labels.contains(&"Landing to the left"));
        assert!(labels.contains(&"Landing to the right"));
    }

    /// What the row `id` does for the selection.
    fn row(app: &CadApp, id: &str) -> Does {
        let subject = Subject::of(app).expect("something is selected");
        super::super::actions(&subject).into_iter().find(|(action, _)| action.id == id).unwrap_or_else(|| panic!("a row {id}")).1
    }

    /// Two walls, of which the first is a gable and of another type; both selected.
    fn two_walls() -> CadApp {
        let mut app = app_with_wall(false);
        app.run("wall", json!({ "points": [[0.0, 3.0], [4.0, 3.0]], "thickness": 0.2 })).expect("a second wall");
        app.run("wall.gable", json!({ "id": "w0", "gable": true })).expect("a gable");
        app.run("wall.edit", json!({ "id": "w0", "type": "Knee" })).expect("a knee wall");
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::arch_handle(ArchId(1))]);
        app
    }

    /// A switch over several walls gives all of them one value, and is ticked only when all have it.
    #[test]
    fn a_switch_works_on_several_walls() {
        let mut app = two_walls();
        for (on, want) in [(false, RoofDirective::Gable), (true, RoofDirective::Hip)] {
            let does = row(&app, "wall.gable");
            assert!(matches!(does, Does::Run { checked: Some(now), .. } if now == on), "ticked when both are gables");
            super::super::press(&mut app, &does);
            let walls = &app.session.doc().expect("a drawing").arch.walls;
            assert!(walls.iter().all(|w| std::mem::discriminant(&w.roof_directive) == std::mem::discriminant(&want)), "{walls:?}");
        }
        let does = row(&app, "wall.follow");
        assert!(matches!(does, Does::Run { checked: Some(false), .. }), "a switch that is off says so");
        super::super::press(&mut app, &does);
        assert!(app.session.doc().expect("a drawing").arch.walls.iter().all(|w| w.to_ceiling));
    }

    /// The types are those of Properties; only a type all selected walls have is ticked, and it is not first.
    #[test]
    fn the_wall_types_tick_what_all_walls_are() {
        let mut app = two_walls();
        let choices = |app: &CadApp| {
            let Does::Choose { choices, .. } = row(app, "wall.type") else { panic!("Wall Type is a menu") };
            choices
        };
        let all = choices(&app);
        assert!(all.len() >= 6, "the usual types are there in a new drawing: {}", all.len());
        assert!(all.iter().all(|(_, tick, _)| *tick == Some(false)), "the walls differ, so nothing is ticked");
        super::super::press(&mut app, &all[0].2);
        let after = choices(&app);
        let ticked = after.iter().position(|(_, tick, _)| *tick == Some(true)).expect("both have the type now");
        assert_eq!(after[ticked].0, all[0].0);
        assert_ne!(ticked, 0, "another type stands first");
    }

    /// Every choice and button of a stair is taken by its command, for two stairs as well.
    #[test]
    fn the_buttons_of_a_stair_run() {
        let mut app = app_with_stair(StairShape::L);
        app.session.set_selection(vec![cadcraft_doc::arch::stair_handle(ArchId(0))]);
        let Does::Choose { choices, .. } = row(&app, "stair.turn") else { panic!("Turn is a menu") };
        for (label, _, does) in &choices {
            let Does::Run { command, params, .. } = does else { panic!("{label} runs") };
            app.run(command, params.clone()).unwrap_or_else(|e| panic!("{label}: {e}"));
        }
        let Does::Choose { choices, .. } = row(&app, "stair.railing") else { panic!("Railing is a menu") };
        for (label, _, does) in &choices {
            let Does::Run { command, params, .. } = does else { panic!("{label} runs") };
            app.run(command, params.clone()).unwrap_or_else(|e| panic!("{label}: {e}"));
        }
        let Does::Run { command, params, .. } = row(&app, "stair.fit") else { panic!("Best Fit runs") };
        app.run(command, params).expect("the stair is fitted");

        app.run("stair", json!({ "start": [1.0, 6.0], "direction": 0.0, "width": 0.9, "fromLevel": 0, "toLevel": 1, "totalRise": 2.7 }))
            .expect("a second stair");
        app.session.set_selection(vec![cadcraft_doc::arch::stair_handle(ArchId(0)), cadcraft_doc::arch::stair_handle(ArchId(1))]);
        let Does::Run { command, params, .. } = row(&app, "stair.fit") else { panic!("Best Fit works on two") };
        assert_eq!(command, "arch.each");
        app.run(command, params).expect("both are fitted");
    }
}
