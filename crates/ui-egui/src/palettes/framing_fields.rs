//! The Properties rows of the framing of a wall and round an opening, in a house that has a frame, and of the views
//! that can show it.
//!
//! A row without a value of its own shows the house's, or stays empty where that depends on the size of the opening.

use cadcraft_doc::arch::{ArchModel, ArchView, CornerLayout, HeaderSide, JunctionLayout, Opening, ViewKind, Wall};
use serde_json::json;

use super::arch_fields::{
    ArchField,
    Input::{Bool, Choice, Length, Number, Text},
};
use super::timber_fields::rows;

pub(super) fn wall_rows(model: &ArchModel, w: &Wall) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model).filter(|_| cadcraft_arch::frame::unframed(model, w).is_none_or(|why| why == "thin")) else {
        return Vec::new();
    };
    let layout = f.layout();
    let own = w.framing.as_deref().cloned().unwrap_or_default();
    let stud = own.stud.unwrap_or(if w.exterior { layout.exterior_stud } else { layout.interior_stud });
    rows(
        "wall.framing",
        vec![
            ("framing:studSize", "Stud size", json!(stud.to_string()), Text),
            ("framing:studSpacing", "Stud spacing", json!(own.stud_spacing.unwrap_or(layout.stud_spacing)), Length),
            ("framing:topPlates", "Top plates", json!(own.top_plates.unwrap_or(2)), Number),
            ("framing:bearing", "Bearing wall", json!(own.bearing.unwrap_or(w.exterior)), Bool),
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
        assert_eq!((rows(&app, wall), rows(&app, opening)), (7, 6));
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
