//! What is done with a selected room or cabinet.

use cadcraft_doc::arch::{Cabinet, CabinetKind, CornerPref, Fronts, LabelArea, Room, RoomType, WainscotStyle, cabinet_label, room_label};
use serde_json::json;

use super::{Action, Does, Subject, Unit, edit};
use crate::icons::Icon;

const ROOM: &[&str] = &["room"];
const CABINET: &[&str] = &["cabinet"];

pub(super) const ROWS: &[Action] = &[
    Action {
        id: "room.moldings",
        label: "Moldings",
        tip: "Moldings round the room: base, chair rail and crown",
        icon: Icon::ArchMolding,
        kinds: ROOM,
        several: false,
        command: "room.moldings",
        does: |_| Does::Start("room.moldings"),
    },
    Action {
        id: "room.wainscot",
        label: "Wainscot",
        tip: "Panelling on the lower part of the room's walls",
        icon: Icon::Hatch,
        kinds: ROOM,
        several: true,
        command: "room.wainscot",
        does: wainscot,
    },
    Action {
        id: "room.tray",
        label: "Tray Ceiling",
        tip: "Raise the middle of the ceiling by this much",
        icon: Icon::ArchCeiling,
        kinds: ROOM,
        several: false,
        command: "tray",
        does: tray,
    },
    Action {
        id: "room.lights",
        label: "Light Set",
        tip: "Save which lights are on and how bright they are",
        icon: Icon::ArchLightSet,
        kinds: ROOM,
        several: false,
        command: "lightset",
        does: |_| Does::Start("lightset"),
    },
    Action {
        id: "room.label",
        label: "Room Area",
        tip: "Which area the label of the room shows",
        icon: Icon::ArchLabel,
        kinds: ROOM,
        several: true,
        command: "room.label",
        does: label,
    },
    Action {
        id: "cabinet.fill",
        label: "Fill the Gap",
        tip: "Close the gaps between the run of cabinets and the walls beside it",
        icon: Icon::ArchFill,
        kinds: CABINET,
        several: false,
        command: "cabinet.fill",
        does: fill,
    },
    Action {
        id: "cabinet.corner",
        label: "Corner",
        tip: "How the cabinet is built where two runs meet",
        icon: Icon::ArchCabinet,
        kinds: CABINET,
        several: true,
        command: "cabinet.edit",
        does: corner,
    },
    Action {
        id: "cabinet.counter",
        label: "Counter",
        tip: "Whether a counter lies on the cabinet",
        icon: Icon::ArchCountertop,
        kinds: CABINET,
        several: true,
        command: "cabinet.edit",
        does: counter,
    },
    Action {
        id: "cabinet.face",
        label: "Face",
        tip: "What the front of the cabinet has",
        icon: Icon::ArchCabinet,
        kinds: CABINET,
        several: true,
        command: "cabinet.edit",
        does: face,
    },
];

/// The selected rooms.
fn rooms<'a>(s: &Subject<'a>) -> Vec<&'a Room> {
    s.model().map_or_else(Vec::new, |m| m.rooms.iter().filter(|r| s.ids.contains(&room_label(r.id))).collect())
}

/// The selected cabinets.
fn cabinets<'a>(s: &Subject<'a>) -> Vec<&'a Cabinet> {
    s.model().map_or_else(Vec::new, |m| m.cabinets.iter().filter(|c| s.ids.contains(&cabinet_label(c.id))).collect())
}

/// Ticked when it holds for every one of `of`.
fn tick<T>(of: &[T], holds: impl Fn(&T) -> bool) -> Option<bool> {
    Some(!of.is_empty() && of.iter().all(holds))
}

fn wainscot(s: &Subject) -> Does {
    let rooms = rooms(s);
    if rooms.iter().any(|r| !r.room_type.has_floor() || r.room_type == RoomType::Deck) {
        return Does::No("It has no walls to panel");
    }
    let styles = [
        ("Flat", Some(WainscotStyle::Flat)),
        ("Raised", Some(WainscotStyle::Raised)),
        ("Board and batten", Some(WainscotStyle::BoardAndBatten)),
        ("Shiplap", Some(WainscotStyle::Shiplap)),
        ("None", None),
    ];
    let choice = |(name, style): (&str, Option<WainscotStyle>)| {
        let params = json!({ "ids": s.ids, "style": style.map_or("none", WainscotStyle::key) });
        let now = tick(&rooms, |r| r.wainscot.as_ref().map(|w| w.style) == style);
        (name.to_string(), now, Does::Run { command: "room.wainscot", params, checked: None })
    };
    Does::Choose { command: "room.wainscot", choices: styles.map(choice).to_vec() }
}

fn tray(s: &Subject) -> Does {
    let Some(id) = s.one() else { return Does::No("Select one object") };
    Does::Ask { command: "tray", params: json!({ "room": id, "inset": 0.4 }), key: "depth", unit: Unit::Length, value: "0.2".to_string() }
}

fn label(s: &Subject) -> Does {
    let rooms = rooms(s);
    let choice = |(name, area): (&str, LabelArea)| {
        let now = tick(&rooms, |r| r.label_area == area);
        (name.to_string(), now, edit(s, "room.label", json!({ "labelArea": area.key() })))
    };
    let choices = [("Inner area", LabelArea::Interior), ("Outer area", LabelArea::Standard)].map(choice).to_vec();
    Does::Choose { command: "room.label", choices }
}

fn fill(s: &Subject) -> Does {
    let at_wall = s.model().is_some_and(|m| cabinets(s).iter().all(|c| cadcraft_arch::casework::host_wall(m, c).is_some()));
    match s.one() {
        Some(id) if at_wall => Does::Run { command: "cabinet.fill", params: json!({ "id": id }), checked: None },
        Some(_) => Does::No("Only a cabinet at a wall fills a gap"),
        None => Does::No("Select one object"),
    }
}

/// A submenu of `cabinet.edit`: each choice sets `key` to one of `of`, and is ticked when `holds` says every cabinet has it.
fn choose<T: Copy>(s: &Subject, key: &str, of: &[(&str, &str, T)], holds: impl Fn(&Cabinet, T) -> bool) -> Does {
    let cabinets = cabinets(s);
    let choice = |(name, word, v): &(&str, &str, T)| {
        let mut params = serde_json::Map::new();
        params.insert(key.to_string(), json!(word));
        (name.to_string(), tick(&cabinets, |c| holds(c, *v)), edit(s, "cabinet.edit", params.into()))
    };
    Does::Choose { command: "cabinet.edit", choices: of.iter().map(choice).collect() }
}

fn corner(s: &Subject) -> Does {
    // What `casework_corner::corner_info` looks at.
    if cabinets(s).iter().any(|c| c.kind == CabinetKind::Tall || c.filler) {
        return Does::No("Only a base or a wall cabinet can stand in a corner");
    }
    let of = [
        ("Automatic", CornerPref::Auto),
        ("None", CornerPref::None),
        ("Blind", CornerPref::Blind),
        ("Diagonal", CornerPref::Diagonal),
        ("Lazy susan", CornerPref::LazySusan),
    ];
    choose(s, "corner", &of.map(|(name, v)| (name, v.key(), v)), |c, v| c.corner == v)
}

fn counter(s: &Subject) -> Does {
    let cabinets = cabinets(s);
    if cabinets.iter().any(|c| c.kind != CabinetKind::Base) {
        return Does::No("Only a base cabinet has a counter");
    }
    let on = tick(&cabinets, |c| c.counter);
    match edit(s, "cabinet.edit", json!({ "counter": on != Some(true) })) {
        Does::Run { command, params, .. } => Does::Run { command, params, checked: on },
        other => other,
    }
}

fn face(s: &Subject) -> Does {
    let of = [
        ("Doors", "doors", Fronts::Doors),
        ("Drawers", "drawers", Fronts::Drawers),
        ("Drawer over door", "drawerOverDoor", Fronts::DrawerOverDoor),
        ("Open", "open", Fronts::Open),
    ];
    // One whose rows were cut by hand has none of these.
    choose(s, "fronts", &of, |c, v| c.face.is_none() && c.fronts == v)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::super::{actions, press};
    use super::*;
    use crate::CadApp;
    use cadcraft_doc::arch::{ArchModel, room_handle};
    use cadcraft_doc::{ArchId, Handle};

    /// Two rooms side by side under a roof, `cb0` and `cb1` at the first wall, `cb2` away from any, a wall and a tall cabinet.
    fn house() -> CadApp {
        let mut s = cadcraft_engine::Session::new();
        let mut run = |c: &str, p: serde_json::Value| s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
        run("wall", json!({ "points": [[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]], "closed": true, "thickness": 0.2, "exterior": true }));
        run("roofauto", json!({ "style": "gable", "pitch": 6 }));
        run("wall", json!({ "points": [[4.0, 0.0], [4.0, 4.0]], "thickness": 0.2 }));
        run("roomdetect", json!({}));
        run("cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "width": 0.6 }));
        run("cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.6, "width": 0.6 }));
        run("cabinet", json!({ "kind": "base", "at": [2.0, 2.0], "width": 0.6 }));
        run("cabinet", json!({ "kind": "wall", "wall": "w0", "offset": 1.0, "width": 0.6 }));
        run("cabinet", json!({ "kind": "tall", "wall": "w0", "offset": 3.0, "width": 0.6 }));
        CadApp::new(s, crate::Services::default())
    }

    fn cabs(ids: &[u32]) -> Vec<Handle> {
        ids.iter().map(|k| cadcraft_doc::arch::cabinet_handle(ArchId(*k))).collect()
    }

    fn both_rooms(app: &CadApp) -> Vec<Handle> {
        let all: Vec<Handle> = model(app).rooms.iter().map(|r| room_handle(r.id)).collect();
        assert_eq!(all.len(), 2);
        all
    }

    fn model(app: &CadApp) -> &ArchModel {
        &app.session.doc().unwrap().arch
    }

    fn row(app: &mut CadApp, of: &[Handle], id: &str) -> Does {
        app.session.set_selection(of.to_vec());
        let found = actions(&Subject::of(app).unwrap()).into_iter().find(|(a, _)| a.id == id);
        found.unwrap_or_else(|| panic!("no row {id}")).1
    }

    /// Presses the choice `name` of a submenu, then asks whether it is the only one ticked.
    fn choose_and_see(app: &mut CadApp, of: &[Handle], id: &str, name: &str) {
        let Does::Choose { choices, .. } = row(app, of, id) else { panic!("{id} is no submenu") };
        let (_, _, does) = choices.into_iter().find(|(n, ..)| n == name).unwrap();
        press(app, &does);
        let Does::Choose { choices, .. } = row(app, of, id) else { panic!("{id} is no submenu") };
        let ticked: Vec<String> = choices.into_iter().filter(|(_, on, _)| *on == Some(true)).map(|(n, ..)| n).collect();
        assert_eq!(ticked, [name], "{id} for {}", of.len());
    }

    #[test]
    fn a_room_offers_moldings_wainscot_tray_lights_and_label() {
        let mut app = house();
        let all = both_rooms(&app);
        let one = &all[..1];
        let offered = |app: &mut CadApp, of: &[Handle]| -> Vec<&'static str> {
            app.session.set_selection(of.to_vec());
            actions(&Subject::of(app).unwrap()).iter().map(|(a, _)| a.id).filter(|id| id.starts_with("room.")).collect()
        };
        assert_eq!(offered(&mut app, one), ["room.moldings", "room.wainscot", "room.tray", "room.lights", "room.label"]);
        assert_eq!(offered(&mut app, &all), ["room.wainscot", "room.label"]);

        for of in [one, &all[..]] {
            for name in ["Flat", "Raised", "Board and batten", "Shiplap", "None"] {
                choose_and_see(&mut app, of, "room.wainscot", name);
                let panelled = model(&app).rooms.iter().filter(|r| r.wainscot.is_some()).count();
                assert_eq!(panelled, if name == "None" { 0 } else { of.len() }, "{name}");
            }
            for name in ["Outer area", "Inner area"] {
                choose_and_see(&mut app, of, "room.label", name);
            }
        }
        // The number that is offered makes a tray.
        let Does::Ask { command, mut params, key, unit, value } = row(&mut app, one, "room.tray") else { panic!("it asks") };
        assert_eq!((unit, value.as_str()), (Unit::Length, "0.2"));
        params[key] = json!(value.parse::<f64>().unwrap());
        app.run(command, params).unwrap();
        assert!(model(&app).trays.len() == 1 && (model(&app).trays[0].depth - 0.2).abs() < 1e-9);
        for id in ["room.moldings", "room.lights"] {
            let does = row(&mut app, one, id);
            press(&mut app, &does);
            assert_eq!(app.session.summary()["running"], json!(does.command().unwrap()), "{id}");
            app.session.cancel();
        }
        // A deck has no walls to panel.
        app.run("room.edit", json!({ "id": room_label(model(&app).rooms[0].id), "type": "deck" })).unwrap();
        assert!(matches!(row(&mut app, one, "room.wainscot"), Does::No("It has no walls to panel")));
    }

    #[test]
    fn a_cabinet_away_from_a_wall_cannot_fill_a_gap() {
        let mut app = house();
        assert!(matches!(row(&mut app, &cabs(&[2]), "cabinet.fill"), Does::No("Only a cabinet at a wall fills a gap")));
        // A gap of 4 cm between the run and the wall beside it is closed.
        app.run("cabinet", json!({ "kind": "base", "wall": "w1", "offset": 0.45, "width": 0.6 })).unwrap();
        let does = row(&mut app, &cabs(&[5]), "cabinet.fill");
        assert!(matches!(&does, Does::Run { command: "cabinet.fill", .. }));
        let before = model(&app).cabinets.len();
        press(&mut app, &does);
        assert!(model(&app).cabinets.len() > before && model(&app).cabinets.iter().any(|c| c.filler), "a filler stands in the gap");
    }

    #[test]
    fn every_choice_of_a_cabinet_runs() {
        let mut app = house();
        for of in [cabs(&[0]), cabs(&[0, 1])] {
            for name in ["Blind", "Diagonal", "Lazy susan", "None", "Automatic"] {
                choose_and_see(&mut app, &of, "cabinet.corner", name);
            }
            for name in ["Drawers", "Drawer over door", "Open", "Doors"] {
                choose_and_see(&mut app, &of, "cabinet.face", name);
            }
            for _ in 0..2 {
                let does = row(&mut app, &of, "cabinet.counter");
                let Does::Run { checked: Some(before), .. } = does else { panic!("a switch") };
                press(&mut app, &does);
                assert!(matches!(row(&mut app, &of, "cabinet.counter"), Does::Run { checked: Some(on), .. } if on != before));
                assert!(model(&app).cabinets[..of.len()].iter().all(|c| c.counter != before));
            }
        }
        // One of two with a counter: both get one.
        app.run("cabinet.edit", json!({ "id": "cb0", "counter": false })).unwrap();
        app.run("cabinet.edit", json!({ "id": "cb1", "counter": true })).unwrap();
        let does = row(&mut app, &cabs(&[0, 1]), "cabinet.counter");
        press(&mut app, &does);
        assert!(model(&app).cabinets[..2].iter().all(|c| c.counter));
        for (k, corner) in [(3, true), (4, false)] {
            assert!(matches!(row(&mut app, &cabs(&[k]), "cabinet.counter"), Does::No("Only a base cabinet has a counter")));
            assert_eq!(matches!(row(&mut app, &cabs(&[k]), "cabinet.corner"), Does::Choose { .. }), corner, "cb{k}");
        }
    }

    /// Every label, choice, tip and reason of these rows has its text in both catalogs.
    #[test]
    fn the_texts_of_rooms_and_cabinets_are_translated() {
        let source = include_str!("rooms.rs").split("#[cfg(test)]").next().unwrap();
        let mut said: Vec<&str> = ROWS.iter().flat_map(|a| [a.label, a.tip]).collect();
        said.extend(source.split("Does::No(\"").skip(1).filter_map(|t| t.split('"').next()));
        said.extend([
            "Flat",
            "Raised",
            "Board and batten",
            "Shiplap",
            "None",
            "Inner area",
            "Outer area",
            "Automatic",
            "Blind",
            "Diagonal",
            "Lazy susan",
            "Doors",
            "Drawers",
            "Drawer over door",
            "Open",
        ]);
        for (name, text) in [("uk", include_str!("../i18n/uk.tsv")), ("zh", include_str!("../i18n/zh.tsv"))] {
            let has = |s: &str| text.lines().any(|l| l.split('\t').nth(1) == Some(s) && l.split('\t').nth(2).is_some_and(|t| !t.is_empty()));
            let missing: Vec<&&str> = said.iter().filter(|s| !has(s)).collect();
            assert!(missing.is_empty(), "{name}: {missing:?}");
        }
    }
}
