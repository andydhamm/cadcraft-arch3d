//! The Properties rows of the framing of a wall, round an opening and under a room, in a house that has a frame, and of
//! the views that can show it.
//!
//! A row without a value of its own shows the house's, or stays empty where that depends on the size of the opening.

use std::cell::RefCell;

use cadcraft_arch::frame::{HouseFrame, MemberRole};
use cadcraft_doc::arch::{ArchModel, ArchView, CornerLayout, HeaderSide, JunctionLayout, Opening, Roof, Room, ViewKind, Wall};
use serde_json::json;

use super::arch_fields::{
    ArchField,
    Input::{Bool, Choice, Length, Number, Text},
};
use super::timber_fields::rows;

/// The frame of the drawing the rows were last shown for: they are drawn again with every frame of the window.
#[derive(Default)]
struct Last {
    model: ArchModel,
    frame: HouseFrame,
    /// How often one was worked out.
    #[cfg(test)]
    made: usize,
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::default();
}

/// What `read` finds in the frame of `model`, which is worked out again only when `model` has changed.
fn in_frame<T>(model: &ArchModel, read: impl FnOnce(&HouseFrame) -> T) -> T {
    LAST.with_borrow_mut(|last| {
        if last.model != *model {
            last.frame = HouseFrame::make(model, Some(std::mem::take(&mut last.frame)));
            last.model = model.clone();
            #[cfg(test)]
            {
                last.made += 1;
            }
        }
        read(&last.frame)
    })
}

pub(super) fn wall_rows(model: &ArchModel, w: &Wall) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model).filter(|_| cadcraft_arch::frame::unframed(model, w).is_none_or(|why| why == "thin")) else {
        return Vec::new();
    };
    let layout = f.layout();
    let own = w.framing.as_deref().cloned().unwrap_or_default();
    // Whether joists rest on an inside wall is worked out with the floor over it.
    let bears = own.bearing.unwrap_or_else(|| w.exterior || in_frame(model, |f| f.bears(w.id)));
    let stud = own.stud.unwrap_or(if w.exterior { layout.exterior_stud } else { layout.interior_stud });
    rows(
        "wall.framing",
        vec![
            ("framing:studSize", "Stud size", json!(stud.to_string()), Text),
            ("framing:studSpacing", "Stud spacing", json!(own.stud_spacing.unwrap_or(layout.stud_spacing)), Length),
            ("framing:topPlates", "Top plates", json!(own.top_plates.unwrap_or(2)), Number),
            ("framing:bearing", "Bearing wall", json!(bears), Bool),
            ("framing:balloon", "Studs through the floor", json!(own.balloon.unwrap_or(false)), Bool),
            ("framing:cornerLayout", "Corner studs", json!(own.corner.unwrap_or(CornerLayout::Three)), Choice(&["three", "twoAndClips"])),
            ("framing:junctionLayout", "Wall junction", json!(own.junction.unwrap_or(JunctionLayout::Pair)), Choice(&["pair", "ladder"])),
            ("framing:blocking", "Blocking", json!(own.blocking.unwrap_or(false)), Bool),
        ],
    )
}

pub(super) fn opening_rows(model: &ArchModel, o: &Opening) -> Vec<ArchField> {
    if model.wall(o.host).is_none_or(|w| wall_rows(model, w).is_empty()) {
        return Vec::new();
    }
    let own = o.framing.as_deref().cloned().unwrap_or_default();
    rows(
        "opening.framing",
        vec![
            ("framing:headerSize", "Header size", json!(own.header.map(|s| s.to_string())), Text),
            ("framing:headerPlies", "Header plies", json!(own.header_plies), Number),
            ("framing:headerKind", "Header kind", json!(own.header_kind), Choice(&["onEdge", "flat"])),
            ("framing:headerSide", "Header side", json!(own.header_side.unwrap_or(HeaderSide::Outside)), Choice(&["outside", "inside", "middle"])),
            ("framing:kingStuds", "King studs", json!(own.king_studs.unwrap_or(1)), Number),
            ("framing:trimmers", "Trimmers", json!(own.trimmers), Number),
        ],
    )
}

/// The joists under the floor of `r`, where it has some.
pub(super) fn room_rows(model: &ArchModel, r: &Room) -> Vec<ArchField> {
    if cadcraft_arch::frame::settings(model).is_none() {
        return Vec::new();
    }
    let (under, over) = in_frame(model, |f| (f.joists_under(r.id).cloned(), f.joists_over(r.id).cloned()));
    let mut list = Vec::new();
    let way = |d: f64| json!((d * 1e6).round() / 1e6);
    if let Some(there) = under {
        let blocking = r.framing.as_ref().and_then(|f| f.blocking).unwrap_or(false);
        list.extend([
            ("framing:joistDirection", "Joist direction", way(there.direction), Number),
            ("framing:joistSize", "Joist size", json!(there.size.to_string()), Text),
            ("framing:joistSpacing", "Joist spacing", json!(there.spacing), Length),
            ("framing:blocking", "Blocking", json!(blocking), Bool),
        ]);
    }
    if let Some(there) = over {
        list.extend([
            ("framing:ceilingJoistDirection", "Ceiling joist direction", way(there.direction), Number),
            ("framing:ceilingJoistSize", "Ceiling joist size", json!(there.size.to_string()), Text),
            ("framing:ceilingJoistSpacing", "Ceiling joist spacing", json!(there.spacing), Length),
        ]);
    }
    rows("room.framing", list)
}

/// The rafters of `r`.
pub(super) fn roof_rows(model: &ArchModel, r: &Roof) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model) else { return Vec::new() };
    let layout = f.layout();
    let own = r.framing.as_deref().cloned().unwrap_or_default();
    let ridge = in_frame(model, |f| f.roof(r.id)?.iter().find(|m| m.key.role == MemberRole::Ridge).map(|m| m.size.to_string()));
    rows(
        "roof.framing",
        vec![
            ("framing:rafterSize", "Rafter size", json!(own.rafter.unwrap_or(layout.rafter).to_string()), Text),
            ("framing:rafterSpacing", "Rafter spacing", json!(own.rafter_spacing.unwrap_or(layout.rafter_spacing)), Length),
            ("framing:ridgeSize", "Ridge size", json!(ridge.or(own.ridge.map(|s| s.to_string()))), Text),
            ("framing:lookouts", "Lookouts", json!(own.lookouts.unwrap_or(true)), Bool),
            ("framing:ties", "Rafter ties", json!(own.ties.unwrap_or(true)), Bool),
        ],
    )
}

/// An elevation, a section or the drawing of a wall's frame.
pub(super) fn view_rows(v: &ArchView) -> Vec<ArchField> {
    let mut list = vec![
        ("name", "View name", json!(v.name), Text),
        ("scale", "View scale", json!(v.scale), Number),
        ("dimensions", "View dimensions", json!(v.dimensions), Bool),
    ];
    // The view of a room shows its finish, the drawing of a wall's frame that frame.
    if v.kind != ViewKind::Interior && v.framed_wall().is_none() {
        list.push(("framing", "View framing", json!(v.framing), Bool));
    }
    rows("view.edit", list)
}

#[cfg(test)]
mod tests {
    use super::super::arch_fields::{describe, edit_call};
    use crate::{CadApp, Services};
    use cadcraft_doc::arch::{ArchId, HeaderKind, arch_handle, opening_handle, view_handle};
    use cadcraft_engine::Session;
    use serde_json::json;

    /// The rows of a selected room are asked for with every repaint.
    #[test]
    fn the_frame_is_worked_out_once_for_each_change() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        let spacing = |app: &CadApp| {
            let fields = describe(&app.session.doc().unwrap().arch, room).unwrap().fields;
            fields.into_iter().find(|f| f.key == "framing:joistSpacing").unwrap().value
        };
        let made = || super::LAST.with_borrow(|l| l.made);
        let before = made();
        let usual = spacing(&app);
        (0..5).for_each(|_| assert_eq!(spacing(&app), usual));
        assert_eq!(made() - before, 1);
        app.run("room.framing", json!({ "ids": ["r0"], "joistSpacing": 0.3 })).unwrap();
        assert!(spacing(&app) == json!(0.3) && spacing(&app) != usual);
        assert_eq!(made() - before, 2);
    }

    /// A garage has no joists to set, and its floor takes no wood.
    #[test]
    fn a_garage_shows_no_joists() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        let of = |app: &CadApp| describe(&app.session.doc().unwrap().arch, room).unwrap();
        let joists = |app: &CadApp| of(app).fields.iter().filter(|f| f.key.starts_with("framing:")).count();
        assert_eq!(joists(&app), 4);
        app.run("room.edit", json!({ "id": "r0", "type": "garage" })).unwrap();
        assert_eq!(joists(&app), 0);
        let floors = |app: &CadApp| {
            let row = of(app).fields.into_iter().find(|f| f.key == "floorFinish").unwrap();
            let super::super::arch_fields::Input::ChoiceDynamic(list) = row.input else { panic!("a choice") };
            list
        };
        assert!(floors(&app).contains(&"concrete".to_string()) && !floors(&app).contains(&"wood".to_string()));
        for (floor, taken) in [("wood", false), ("concrete", true)] {
            let (cmd, params) = edit_call(&of(&app), "floorFinish", json!(floor)).unwrap();
            assert_eq!(app.run(cmd, params).is_ok(), taken, "{floor}");
        }
        app.run("room.edit", json!({ "id": "r0", "type": "utility" })).unwrap();
        assert!(floors(&app).contains(&"wood".to_string()));
    }

    #[test]
    fn a_wall_and_an_opening_show_their_framing_once_the_house_has_a_frame() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 4 })).unwrap();
        let (wall, opening) = (arch_handle(ArchId(0)), opening_handle(ArchId(0)));
        let rows = |app: &CadApp, h| {
            let fields = describe(&app.session.doc().unwrap().arch, h).unwrap().fields;
            fields.iter().filter(|f| f.key.starts_with("framing:")).count()
        };
        assert_eq!((rows(&app, wall), rows(&app, opening)), (0, 0));
        app.run("framing", json!({ "enabled": true })).unwrap();
        assert_eq!((rows(&app, wall), rows(&app, opening)), (8, 6));
        // How many trimmers a wide opening gets depends on its size: the row says nothing it does not know.
        let trimmers = |app: &CadApp| {
            let fields = describe(&app.session.doc().unwrap().arch, opening).unwrap().fields;
            fields.into_iter().find(|f| f.key == "framing:trimmers").unwrap().value
        };
        assert_eq!(trimmers(&app), json!(null));
        for (h, key, value) in [
            (opening, "framing:trimmers", json!(2.0)),
            (wall, "framing:studSize", json!("2x4")),
            (wall, "framing:topPlates", json!(1.0)),
            (wall, "framing:cornerLayout", json!("twoAndClips")),
            (wall, "framing:blocking", json!(true)),
            (opening, "framing:headerPlies", json!(3.0)),
            (opening, "framing:headerKind", json!("flat")),
            (opening, "framing:headerSize", json!("2x4")),
        ] {
            let object = describe(&app.session.doc().unwrap().arch, h).unwrap();
            let (cmd, params) = edit_call(&object, key, value).unwrap_or_else(|| panic!("{key}"));
            app.run(cmd, params).unwrap();
        }
        let own = |app: &CadApp| {
            let arch = app.session.doc().unwrap().arch.clone();
            (arch.walls[0].framing.as_deref().cloned().unwrap(), arch.openings[0].framing.as_deref().cloned().unwrap())
        };
        let (w, o) = own(&app);
        assert_eq!((w.stud.map(|s| s.to_string()).as_deref(), w.top_plates, w.blocking), (Some("2x4"), Some(1), Some(true)));
        assert_eq!((trimmers(&app), o.trimmers), (json!(2), Some(2)));
        assert_eq!((o.header_plies, o.header_kind), (Some(3), Some(HeaderKind::Flat)));
        // The joists under a room.
        app.run("roomdetect", json!({})).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        assert_eq!(rows(&app, room), 4);
        for (key, value) in [("framing:joistDirection", json!(0.0)), ("framing:joistSize", json!("2x8")), ("framing:blocking", json!(true))] {
            let object = describe(&app.session.doc().unwrap().arch, room).unwrap();
            let (cmd, params) = edit_call(&object, key, value).unwrap_or_else(|| panic!("{key}"));
            app.run(cmd, params).unwrap();
        }
        let under = app.session.doc().unwrap().arch.rooms[0].framing.as_deref().cloned().unwrap();
        assert_eq!((under.joist_direction, under.joist.map(|s| s.to_string()).as_deref(), under.blocking), (Some(0.0), Some("2x8"), Some(true)));
        // A size emptied goes back to the house's.
        let object = describe(&app.session.doc().unwrap().arch, wall).unwrap();
        let (cmd, params) = edit_call(&object, "framing:studSize", json!("")).unwrap();
        app.run(cmd, params).unwrap();
        assert!(own(&app).0.stud.is_none());
    }

    #[test]
    fn a_view_shows_its_frame_with_a_switch_that_the_drawing_of_a_wall_does_not_need() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        app.run("section", json!({ "from": [4, 8], "to": [4, -2] })).unwrap();
        app.run("elevation", json!({ "wall": "w0", "framing": true })).unwrap();
        let view = |app: &CadApp, n| describe(&app.session.doc().unwrap().arch, view_handle(ArchId(n))).unwrap();
        let (cmd, params) = edit_call(&view(&app, 0), "framing", json!(true)).unwrap();
        app.run(cmd, params).unwrap();
        assert!(app.session.doc().unwrap().arch.views[0].framing);
        let (cmd, params) = edit_call(&view(&app, 1), "scale", json!(100.0)).unwrap();
        app.run(cmd, params).unwrap();
        assert_eq!(app.session.doc().unwrap().arch.views[1].scale, 100.0);
        assert!(view(&app, 1).fields.iter().all(|f| f.key != "framing"));
    }
}
