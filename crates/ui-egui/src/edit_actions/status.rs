//! The remodel status of what is selected (phase 39): Existing, To be demolished or New,
//! one `arch.status` call for all of them, in one undo step. Offered for every kind that
//! carries a status; a room that is no deck, and any mixture holding one, is greyed and
//! says why.

use serde_json::json;

use super::{Action, Does, Subject};
use crate::icons::Icon;

pub(super) const ROWS: &[Action] = &[Action {
    id: "all.status",
    label: "Status",
    tip: "Whether the selection stands, is to be demolished or is new work",
    icon: Icon::Properties,
    kinds: &["wall", "door", "window", "opening", "stair", "cabinet", "fixture", "roof", "room", "post", "mixed"],
    several: true,
    command: "arch.status",
    does: status,
}];

/// Every selected object carries a status, as `(kind, id, label)`; an error with the reason
/// when one does not, naming a room that is no deck.
fn status_objects(subject: &Subject) -> Result<Vec<(&'static str, cadcraft_doc::ArchId, String)>, &'static str> {
    let Some(model) = subject.model() else { return Err("No drawing is open") };
    let mut out = Vec::with_capacity(subject.ids.len());
    for (handle, id) in subject.handles.iter().zip(&subject.ids) {
        let Some(object) = cadcraft_doc::arch::arch_object(*handle) else { return Err("This selection has no status") };
        let Some((kind, parsed)) = cadcraft_doc::arch::ArchModel::status_key_of(&format!("{}/{id}", object.kind)) else {
            return Err("This selection has no status");
        };
        if !model.has_status_object(kind, parsed) {
            return Err(if kind == "room" { "Only a deck has a status, not a room" } else { "This selection has no status" });
        }
        out.push((kind, parsed, object.label));
    }
    Ok(out)
}

/// The Status submenu: the three statuses, ticked on the one every selected object reads as.
fn status(subject: &Subject) -> Does {
    let Ok(targets) = status_objects(subject) else {
        // `status_objects` gives the reason; recompute it for the greyed row.
        return Does::No(reason(subject));
    };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let choices = [("Existing", "existing"), ("To be demolished", "demolish"), ("New", "new")]
        .iter()
        .map(|(label, word)| {
            // Before the first mark everything reads as existing.
            let ticked = targets
                .iter()
                .all(|(kind, id, _)| model.effective_status(kind, *id).unwrap_or(cadcraft_doc::arch::ObjectStatus::Existing).name() == *word);
            (
                (*label).to_string(),
                Some(ticked),
                // Qualified ids: a bare `r0` names the deck when one exists, else the roof.
                Does::Run {
                    command: "arch.status",
                    params: json!({ "ids": targets.iter().map(|(kind, _, label)| format!("{kind}/{label}")).collect::<Vec<_>>(), "status": word }),
                    checked: None,
                },
            )
        })
        .collect();
    Does::Choose { command: "arch.status", choices }
}

/// Why `status` is greyed for `subject`.
fn reason(subject: &Subject) -> &'static str {
    match status_objects(subject) {
        Err(why) => why,
        Ok(_) => "This selection has no status",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CadApp;
    use cadcraft_doc::ArchId;
    use cadcraft_engine::Session;
    use serde_json::json;

    fn app() -> CadApp {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true })).expect("a wall");
        s.execute("wall", &json!({ "points": [[6.0, 0.0], [6.0, 8.0]] })).expect("the inner wall");
        s.execute("roomdetect", &json!({})).expect("rooms");
        s.execute("cabinet", &json!({ "kind": "base", "at": [12.0, 2.0], "width": 0.6 })).expect("a cabinet");
        CadApp::new(s, crate::Services::default())
    }

    fn subject(app: &mut CadApp, handles: Vec<cadcraft_doc::Handle>) -> Subject<'_> {
        app.session.set_selection(handles);
        Subject::of(app).expect("a subject")
    }

    fn choose(app: &mut CadApp, handles: Vec<cadcraft_doc::Handle>) -> Vec<(String, Option<bool>, Does)> {
        let subj = subject(app, handles);
        let Does::Choose { choices, .. } = status(&subj) else { panic!("a Status submenu") };
        choices
    }

    #[test]
    fn one_wall_offers_the_three_statuses_once() {
        let mut app = app();
        let choices = choose(&mut app, vec![cadcraft_doc::arch::arch_handle(ArchId(4))]);
        assert_eq!(choices.iter().map(|(label, _, _)| label.as_str()).collect::<Vec<_>>(), ["Existing", "To be demolished", "New"]);
        let (_, _, Does::Run { command, params, .. }) = &choices[1] else { panic!("a run") };
        assert_eq!(*command, "arch.status");
        assert_eq!(params, &json!({ "ids": ["wall/w4"], "status": "demolish" }), "one call for the wall");
    }

    #[test]
    fn several_objects_of_several_kinds_get_one_call() {
        let mut app = app();
        app.run("arch.status", json!({ "ids": ["w4"], "status": "demolish" })).expect("mark the wall");
        let handles = vec![cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::cabinet_handle(ArchId(0))];
        let choices = choose(&mut app, handles);
        let (_, _, Does::Run { params, .. }) = &choices[2] else { panic!("a run") };
        assert_eq!(params, &json!({ "ids": ["wall/w0", "cabinet/cb0"], "status": "new" }), "all of them in the one call, qualified");
    }

    #[test]
    fn a_room_takes_the_row_away_and_says_why() {
        let mut app = app();
        let subj = subject(&mut app, vec![cadcraft_doc::arch::room_handle(ArchId(0))]);
        let Does::No(why) = status(&subj) else { panic!("greyed") };
        assert!(why.contains("deck") && why.contains("room"), "it says why: {why}");
        // A mixture holding a room is greyed the same way.
        let subj = subject(&mut app, vec![cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::room_handle(ArchId(0))]);
        assert!(matches!(status(&subj), Does::No(why) if why.contains("deck")));
    }

    /// Every kind that carries a status offers the row: wall, door and window, stair,
    /// cabinet, fixture, roof, deck and post.
    #[test]
    fn every_kind_that_carries_a_status_offers_the_row() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true })).expect("a wall");
        s.execute("door", &json!({ "wall": "w0", "offset": 2.0, "width": 0.9 })).expect("a door");
        s.execute("window", &json!({ "wall": "w0", "offset": 5.0, "width": 1.0 })).expect("a window");
        s.execute("stair", &json!({ "start": [12.0, 2.0], "direction": 0, "width": 1.0, "totalRise": 2.7 })).expect("a stair");
        s.execute("cabinet", &json!({ "kind": "base", "at": [12.0, 6.0], "width": 0.6 })).expect("a cabinet");
        s.execute("fixture", &json!({ "kind": "sink", "at": [2.0, 0.3] })).expect("a fixture");
        s.execute("roofauto", &json!({ "style": "gable" })).expect("a roof");
        s.execute("deck", &json!({ "polygon": [[12.0, 8.0], [16.0, 8.0], [16.0, 11.0], [12.0, 11.0], [12.0, 8.0]] })).expect("a deck");
        s.execute("post", &json!({ "at": [13.0, 9.0] })).expect("a post");
        let mut app = CadApp::new(s, crate::Services::default());
        let handles = [
            ("wall", cadcraft_doc::arch::arch_handle(ArchId(0))),
            ("door", cadcraft_doc::arch::opening_handle(ArchId(0))),
            ("window", cadcraft_doc::arch::opening_handle(ArchId(1))),
            ("stair", cadcraft_doc::arch::stair_handle(ArchId(0))),
            ("cabinet", cadcraft_doc::arch::cabinet_handle(ArchId(0))),
            ("fixture", cadcraft_doc::arch::fixture_handle(ArchId(0))),
            ("roof", cadcraft_doc::arch::roof_handle(ArchId(0))),
            ("deck", cadcraft_doc::arch::room_handle(ArchId(0))),
            ("post", cadcraft_doc::arch::post_handle(ArchId(0))),
        ];
        for (kind, handle) in handles {
            let subj = subject(&mut app, vec![handle]);
            assert!(super::super::actions(&subj).iter().any(|(action, _)| action.id == "all.status"), "{kind} is offered the Status row");
            assert!(matches!(status(&subj), Does::Choose { .. }), "{kind} offers the Status submenu");
        }
        // The roof and the deck are both `r0`: the roof's call must name it `roof/r0`.
        let subj = subject(&mut app, vec![cadcraft_doc::arch::roof_handle(ArchId(0))]);
        let Does::Choose { choices, .. } = status(&subj) else { panic!("a Status submenu") };
        let (_, _, Does::Run { params, .. }) = &choices[0] else { panic!("a run") };
        assert_eq!(params, &json!({ "ids": ["roof/r0"], "status": "existing" }), "the roof, not the deck");
    }

    #[test]
    fn the_tick_follows_what_every_object_reads_as() {
        let mut app = app();
        let choices = choose(&mut app, vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        assert_eq!(choices.iter().map(|(_, tick, _)| *tick).collect::<Vec<_>>(), [Some(true), Some(false), Some(false)], "unmarked reads existing");
        app.run("arch.status", json!({ "ids": ["w0"], "status": "new" })).expect("mark new");
        let choices = choose(&mut app, vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        assert_eq!(choices.iter().map(|(_, tick, _)| *tick).collect::<Vec<_>>(), [Some(false), Some(false), Some(true)]);
        // Unlike values tick nothing.
        app.run("arch.status", json!({ "ids": ["w4"], "status": "demolish" })).expect("mark demolish");
        let choices = choose(&mut app, vec![cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::arch_handle(ArchId(4))]);
        assert!(choices.iter().all(|(_, tick, _)| *tick == Some(false)), "unlike values tick nothing");
    }
}
