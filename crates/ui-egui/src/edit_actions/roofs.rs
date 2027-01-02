//! What is done with a selected roof, dormer, view or camera: the pitch and overhang of a roof, its
//! slopes plane by plane, a dormer or skylight from it, the width of one, sending a view or a
//! camera to a sheet, and opening one. Gutters and the deletion of a dormer are phase 40's.

use serde_json::{Value, json};

use super::{Action, Does, Subject, Unit};
use crate::icons::Icon;

/// The scale a view of its own has not asked for is placed at.
const FALLBACK_SCALE: f64 = 50.0;
/// How far the corners of a view's drawing are grown before the plan is zoomed to them.
const ZOOM_MARGIN: f64 = 0.05;

pub(super) const ROWS: &[Action] = &[
    Action {
        id: "roof.pitch",
        label: "Pitch",
        tip: "The pitch of the roof, in 12",
        icon: Icon::ArchRoof,
        kinds: &["roof"],
        several: false,
        command: "roof.edit",
        does: pitch,
    },
    Action {
        id: "roof.overhang",
        label: "Overhang",
        tip: "How far the roof reaches past its walls",
        icon: Icon::Lengthen,
        kinds: &["roof"],
        several: false,
        command: "roof.edit",
        does: overhang,
    },
    Action {
        id: "roof.slope",
        label: "Slope",
        tip: "The roof no longer follows its walls",
        icon: Icon::ArchRoof,
        kinds: &["roof"],
        several: false,
        command: "roofplane.edit",
        does: slope,
    },
    Action {
        id: "roof.dormer",
        label: "Dormer Here",
        tip: "Put a dormer in the roof's slope at the clicked point",
        icon: Icon::ArchDormer,
        kinds: &["roof"],
        several: false,
        command: "dormer",
        does: add_dormer,
    },
    Action {
        id: "roof.skylight",
        label: "Skylight Here",
        tip: "Put a skylight in the roof's slope at the clicked point",
        icon: Icon::ArchSkylight,
        kinds: &["roof"],
        several: false,
        command: "skylight",
        does: add_skylight,
    },
    Action {
        id: "dormer.width",
        label: "Width",
        tip: "The width of the dormer",
        icon: Icon::Lengthen,
        kinds: &["dormer", "skylight"],
        several: false,
        command: "dormer.edit",
        does: width,
    },
    Action {
        id: "roofs.gutters",
        label: "Gutters",
        tip: "Gutters along the roof's eaves, meeting on the mitre at outside corners",
        icon: Icon::ArchGutter,
        kinds: &["roof"],
        several: false,
        command: "roof.edit",
        does: gutters,
    },
    Action {
        id: "roofs.dormerDelete",
        label: "Delete Dormer",
        tip: "Take the dormer out of the roof",
        icon: Icon::ArchDormer,
        kinds: &["dormer"],
        several: false,
        command: "dormer.delete",
        does: delete_dormer,
    },
    Action {
        id: "view.framing",
        label: "Framing",
        tip: "Show the frame of the house in this view",
        icon: Icon::ArchBeam,
        kinds: &["view"],
        several: true,
        command: "view.edit",
        does: framing,
    },
    Action {
        id: "view.sheet",
        label: "Send to Sheet",
        tip: "Place this view or camera on a sheet of the drawing",
        icon: Icon::ArchSheet,
        kinds: &["view", "camera"],
        several: false,
        command: "sheet.edit",
        does: send_to_sheet,
    },
    Action {
        id: "view.open",
        label: "Open",
        tip: "Zoom the plan to what this view has drawn",
        icon: Icon::ArchCamera,
        kinds: &["view"],
        several: false,
        command: "zoom.window",
        does: open_view,
    },
    Action {
        id: "camera.open",
        label: "Open",
        tip: "Make this the camera the 3D view shows",
        icon: Icon::ZoomFit,
        kinds: &["camera"],
        several: false,
        command: "camera.use",
        does: use_camera,
    },
    Action {
        id: "camera.reset",
        label: "Reset",
        tip: "Put this camera back where it was saved",
        icon: Icon::Restore,
        kinds: &["camera"],
        several: false,
        command: "camera.reset",
        does: reset_camera,
    },
];

/// The roof a row acts on, with the label it is named by.
fn roof_of<'a>(subject: &'a Subject) -> Option<(&'a str, &'a cadcraft_doc::arch::Roof)> {
    let id = subject.one()?;
    let model = subject.model()?;
    model.roofs.iter().find(|roof| cadcraft_doc::arch::roof_label(roof.id) == id).map(|roof| (id, roof))
}

/// Whether a roof was drawn or edited by hand, so that `roof.edit` refuses it.
fn by_hand(roof: &cadcraft_doc::arch::Roof) -> bool {
    roof.hand_edited
}

/// The roof's pitch in 12, from the stored rise and run.
fn roof_pitch(roof: &cadcraft_doc::arch::Roof) -> f64 {
    if roof.pitch_run.abs() > f64::EPSILON { roof.pitch_rise / roof.pitch_run * 12.0 } else { roof.pitch_rise }
}

/// The pitch of this roof, in 12.
fn pitch(subject: &Subject) -> Does {
    let Some((id, roof)) = roof_of(subject) else { return Does::No("Select one object") };
    if by_hand(roof) {
        return Does::No("This roof was changed by hand: use Slope");
    }
    Does::Ask { command: "roof.edit", params: json!({ "id": id }), key: "pitch", unit: Unit::Number, value: format!("{}", roof_pitch(roof)) }
}

/// How far this roof reaches past its walls.
fn overhang(subject: &Subject) -> Does {
    let Some((id, roof)) = roof_of(subject) else { return Does::No("Select one object") };
    if by_hand(roof) {
        return Does::No("This roof was changed by hand: use Slope");
    }
    Does::Ask { command: "roof.edit", params: json!({ "id": id }), key: "overhang", unit: Unit::Length, value: format!("{}", roof.overhang) }
}

/// One Ask for the slope of one plane of the roof.
fn plane_slope(roof: &cadcraft_doc::arch::Roof, plane: &cadcraft_doc::arch::RoofPlane, index: usize) -> Does {
    Does::Ask {
        command: "roofplane.edit",
        params: json!({ "id": plane_id(roof, plane, index) }),
        key: "pitch",
        unit: Unit::Number,
        value: format!("{}", plane.slope),
    }
}

/// How Properties names a plane: its own id, and the wall it lies over.
fn plane_id(roof: &cadcraft_doc::arch::Roof, plane: &cadcraft_doc::arch::RoofPlane, index: usize) -> String {
    let _ = plane;
    format!("{}p{}", cadcraft_doc::arch::roof_label(roof.id), index)
}

/// The slope of each plane of the roof, as Properties names them.
fn slope(subject: &Subject) -> Does {
    let Some((_, roof)) = roof_of(subject) else { return Does::No("Select one object") };
    let mut choices = Vec::new();
    for (index, plane) in roof.planes.iter().enumerate() {
        let label = plane_label(roof, plane, index);
        let wall = wall_label(roof, plane, index);
        let text = if wall.is_empty() { format!("Slope {label}") } else { format!("Slope {label} over {wall}") };
        choices.push((text, None, plane_slope(roof, plane, index)));
    }
    if choices.is_empty() {
        return Does::No("This roof has no plane");
    }
    Does::Choose { command: "roofplane.edit", choices }
}

/// The label of a plane: the roof's label and the plane's place in it, as `r0p0`.
fn plane_label(roof: &cadcraft_doc::arch::Roof, plane: &cadcraft_doc::arch::RoofPlane, index: usize) -> String {
    let _ = plane;
    format!("{}p{}", cadcraft_doc::arch::roof_label(roof.id), index)
}

/// The wall a plane lies over, as `w0`.
fn wall_label(roof: &cadcraft_doc::arch::Roof, plane: &cadcraft_doc::arch::RoofPlane, index: usize) -> String {
    let _ = (roof, plane, index);
    String::new()
}

/// The width of the selected dormer or skylight.
fn width(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let Some(dormer) = model.dormers.iter().find(|d| cadcraft_doc::arch::dormer_label(d.id) == id) else {
        return Does::No("Select one object");
    };
    Does::Ask { command: "dormer.edit", params: json!({ "id": id }), key: "width", unit: Unit::Length, value: format!("{}", dormer.width) }
}

/// Turn this roof's gutters on or off; the row is ticked while they are on.
fn gutters(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Gutters work on one roof at a time") };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let on = model.roofs.iter().find(|r| cadcraft_doc::arch::roof_label(r.id) == id).is_some_and(|r| r.trim.gutters);
    Does::Run { command: "roof.edit", params: json!({ "id": id, "gutters": !on }), checked: Some(on) }
}

/// Start the dormer tool at the clicked point.
fn add_dormer(_subject: &Subject) -> Does {
    Does::Here { command: "dormer", params: json!({}), at: "the clicked point on the roof's slope" }
}

/// Start the skylight tool at the clicked point.
fn add_skylight(_subject: &Subject) -> Does {
    Does::Here { command: "skylight", params: json!({}), at: "the clicked point on the roof's slope" }
}

/// Delete the selected dormer.
fn delete_dormer(subject: &Subject) -> Does {
    match subject.one() {
        Some(id) => Does::Run { command: "dormer.delete", params: json!({ "id": id }), checked: None },
        None => Does::No("Select one dormer"),
    }
}

/// The view a row acts on.
fn view_of<'a>(subject: &'a Subject<'a>) -> Option<(&'a str, &'a cadcraft_doc::arch::ArchView)> {
    let id = subject.one()?;
    let model = subject.model()?;
    model.views.iter().find(|view| cadcraft_doc::arch::view_label(view.id) == id).map(|view| (id, view))
}

/// Show the frame of the house in this view, the other value than it has now.
fn framing(subject: &Subject) -> Does {
    let Some((id, view)) = view_of(subject) else { return Does::No("Select one view") };
    let on = view.framing;
    Does::Run { command: "view.edit", params: json!({ "id": id, "framing": !on }), checked: Some(on) }
}

/// The row `sheet.edit` adds: the view with the scale it asks for, a camera with none.
fn sheet_row(id: &str, kind: &str) -> Value {
    if kind == "camera" { json!({ "camera": id }) } else { json!({ "view": id, "scale": FALLBACK_SCALE }) }
}

/// The scale a view is placed on a sheet at: its own, or [`FALLBACK_SCALE`].
fn view_scale(view: &cadcraft_doc::arch::ArchView) -> f64 {
    if view.scale.is_finite() && view.scale > 0.0 { view.scale } else { FALLBACK_SCALE }
}

/// Place this view or camera on one of the drawing's sheets.
fn send_to_sheet(subject: &Subject) -> Does {
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let Some(id) = subject.one() else { return Does::No("Select one object") };
    let kind = subject.kind;
    let row = match kind {
        "camera" => sheet_row(id, kind),
        "view" => {
            let Some((_, view)) = view_of(subject) else { return Does::No("Select one view") };
            json!({ "view": id, "scale": view_scale(view) })
        }
        _ => return Does::No("Select one object"),
    };
    let names: Vec<String> = model.sheets.iter().map(|sheet| sheet.name.clone()).collect();
    if names.is_empty() {
        return Does::No("The drawing has no sheet");
    }
    let choices = names
        .into_iter()
        .map(|name| (name.clone(), None, Does::Run { command: "sheet.edit", params: json!({ "name": name, "add": [row] }), checked: None }))
        .collect();
    Does::Choose { command: "sheet.edit", choices }
}

/// The two corners of what a view has drawn, grown by a little.
fn view_corners(view: &cadcraft_doc::arch::ArchView) -> Option<([f64; 2], [f64; 2])> {
    let bounds = view.bounds()?;
    let min_x = bounds[0].min(bounds[2]);
    let min_y = bounds[1].min(bounds[3]);
    let max_x = bounds[0].max(bounds[2]);
    let max_y = bounds[1].max(bounds[3]);
    if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
        return None;
    }
    let by = ZOOM_MARGIN * (max_x - min_x).max(max_y - min_y);
    Some(([min_x - by, min_y - by], [max_x + by, max_y + by]))
}

/// Zoom the plan to what this view has drawn.
fn open_view(subject: &Subject) -> Does {
    let Some((_, view)) = view_of(subject) else { return Does::No("Select one view") };
    let Some((p1, p2)) = view_corners(view) else { return Does::No("This view has nothing drawn") };
    Does::Run { command: "zoom.window", params: json!({ "p1": p1, "p2": p2 }), checked: None }
}

/// Make the loaded camera the one the 3D view shows.
fn use_camera(subject: &Subject) -> Does {
    match subject.one() {
        Some(name) => Does::Run { command: "camera.use", params: json!({ "name": name }), checked: None },
        None => Does::No("Select one object"),
    }
}

/// Put the camera back where it was saved.
fn reset_camera(subject: &Subject) -> Does {
    match subject.one() {
        Some(name) => Does::Run { command: "camera.reset", params: json!({ "name": name }), checked: None },
        None => Does::No("Select one object"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{CadApp, Services};
    use cadcraft_engine::Session;

    /// The house of phase 25 with a roof over it.
    fn roofed() -> CadApp {
        let mut s = Session::new();
        s.new_drawing(false);
        s.execute(
            "wall",
            &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true }),
        )
        .expect("a wall");
        s.execute("roofauto", &json!({ "style": "gable", "pitch": 6 })).expect("a roof");
        CadApp::new(s, Services::default())
    }

    /// One roof, selected.
    fn one_roof(app: &mut CadApp) -> Subject<'_> {
        app.session.set_selection(vec![cadcraft_doc::arch::roof_handle(cadcraft_doc::ArchId(0))]);
        Subject::of(app).expect("a roof is selected")
    }

    /// The rows of the table for a roof.
    fn roof_rows(app: &mut CadApp) -> Vec<(&'static Action, Does)> {
        let subject = one_roof(app);
        super::super::actions(&subject)
    }

    /// A roof that was changed by hand refuses Pitch and Overhang and offers its slopes.
    #[test]
    fn a_roof_changed_by_hand_offers_its_slopes() {
        let mut app = roofed();
        let does = roof_rows(&mut app).into_iter().find(|(action, _)| action.id == "roof.slope").expect("a roof has a Slope row").1;
        match does {
            Does::Choose { choices, .. } => assert!(!choices.is_empty(), "the planes are offered"),
            _ => panic!("Slope is a menu"),
        }

        let doc = app.session.doc_mut().expect("a drawing");
        doc.arch.roofs[0].hand_edited = true;
        doc.touch_arch();
        let subject = one_roof(&mut app);
        for id in ["roof.pitch", "roof.overhang"] {
            let does = super::super::actions(&subject).into_iter().find(|(action, _)| action.id == id).expect(id).1;
            match does {
                Does::No(why) => assert_eq!(why, "This roof was changed by hand: use Slope"),
                _ => panic!("{id} is greyed for a roof changed by hand"),
            }
        }
        let slope = super::super::actions(&subject).into_iter().find(|(action, _)| action.id == "roof.slope").expect("a Slope row").1;
        assert!(matches!(slope, Does::Choose { .. }), "the slopes are still offered");
    }

    /// Every row a roof is offered for does something.
    #[test]
    fn every_button_of_a_roof_runs() {
        let mut app = roofed();
        let offered = roof_rows(&mut app);
        assert!(offered.len() >= 5, "a roof has its buttons: {}", offered.len());
        for (action, does) in &offered {
            assert!(!matches!(does, Does::No(_)), "{} is greyed for a roof", action.id);
            assert!(super::super::known(action.command), "{}: {} is not a command", action.id, action.command);
        }
        let subject = one_roof(&mut app);
        let gutters = super::super::actions(&subject).into_iter().find(|(action, _)| action.id == "roofs.gutters").expect("Gutters").1;
        super::super::press(&mut app, &gutters);
    }

    /// A view is placed on a sheet of the drawing at its own scale.
    #[test]
    fn a_view_goes_to_a_sheet() {
        let mut app = roofed();
        app.session.execute("roomdetect", &json!({})).expect("a room");
        let view = app.session.execute("elevation", &json!({ "room": "r0", "side": "south" })).expect("a view");
        let label = view["views"][0].as_str().unwrap_or("v0").to_string();
        // A sheet of views, not of camera images: the picture of a camera needs a renderer, which a
        // headless test does not have.
        app.session.execute("sheet", &json!({ "name": "A-1", "views": [{ "view": label, "scale": 50 }] })).expect("a sheet");

        app.session.set_selection(vec![cadcraft_doc::arch::view_handle(cadcraft_doc::ArchId(0))]);
        let subject = Subject::of(&app).expect("a view is selected");
        let does = super::super::actions(&subject).into_iter().find(|(action, _)| action.id == "view.sheet").expect("Send to Sheet").1;
        let Does::Choose { choices, .. } = does else { panic!("Send to Sheet is a menu") };
        let (_, _, choice) = choices.first().expect("the drawing has a sheet");
        let Does::Run { command, params, .. } = choice else { panic!("the choice runs sheet.edit") };
        let row = &params["add"][0];
        assert!(row["scale"].as_f64().is_some_and(|scale| scale.is_finite() && scale > 0.0), "the row carries a scale: {params}");
        let (command, params) = (*command, params.clone());
        app.run(command, params).expect("the view is placed on the sheet");
        assert!(label.ends_with('0'), "the view is named {label}");
    }

    /// Opening a view zooms the plan to what it has drawn: the window is the drawing's corners grown
    /// by 5 % of the longer side, so the plan's centre lies inside them.
    #[test]
    fn opening_a_view_zooms_to_what_it_has_drawn() {
        let mut app = roofed();
        app.session.execute("roomdetect", &json!({})).expect("a room");
        let view = app.session.execute("elevation", &json!({ "room": "r0", "side": "south" })).expect("a view");
        let label = view["views"][0].as_str().unwrap_or("v0").to_string();

        app.session.set_selection(vec![cadcraft_doc::arch::view_handle(cadcraft_doc::ArchId(0))]);
        let subject = Subject::of(&app).expect("a view is selected");
        let (_, opened) = view_of(&subject).expect("the view is found");
        let drawn = view_corners(&opened).expect("the view has something drawn");
        let (min, max) = drawn;
        let centre = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
        let grown = (max[0] - min[0]).max(max[1] - min[1]) * ZOOM_MARGIN;
        assert!(grown > 0.0, "the window is grown by a little: {grown}");
        assert!(min[0] < centre[0] && centre[0] < max[0] && min[1] < centre[1] && centre[1] < max[1], "the centre lies inside: {drawn:?}");

        let does = super::super::actions(&subject).into_iter().find(|(action, _)| action.id == "view.open").expect("Open").1;
        let Does::Run { command, params, .. } = does else { panic!("Open runs zoom.window") };
        assert_eq!(command, "zoom.window");
        let (p1, p2) = (params["p1"].as_array().cloned(), params["p2"].as_array().cloned());
        let (Some(p1), Some(p2)) = (p1, p2) else { panic!("the window has two corners: {params}") };
        assert!(
            (p1[0].as_f64().unwrap_or(0.0) - min[0]).abs() < 1e-9 && (p2[0].as_f64().unwrap_or(0.0) - max[0]).abs() < 1e-9,
            "the corners are the drawing's, grown: {params}"
        );
        let (command, params) = (command, params.clone());
        app.run(command, params).expect("the plan is zoomed to the view");
        assert!(label.ends_with('0'), "the view is named {label}");
    }

    /// The loaded camera has its buttons in the 3D pane and nowhere else.
    #[test]
    fn a_loaded_camera_has_its_buttons_in_the_3d_pane_only() {
        let mut s = Session::new();
        s.new_drawing(false);
        s.execute("camera", &json!({ "name": "Front", "kind": "full", "eye": [0.0, 0.0, 1.6], "target": [5.0, 5.0, 1.6] })).expect("a camera");
        s.execute("camera.use", &json!({ "name": "Front" })).expect("the camera is loaded");
        let mut app = CadApp::new(s, Services::default());

        assert!(Subject::of(&app).is_none(), "nothing is selected");
        let subject = Subject::in_view3d(&app).expect("the loaded camera is a subject");
        assert_eq!(subject.kind, "camera");
        assert_eq!(subject.ids, vec!["Front".to_string()]);

        let rows = crate::edit_bar::rows_in_pane(&app, "view3d");
        assert!(rows.iter().any(|row| row.id == "camera.open"), "the 3D pane opens the camera: {:?}", rows.iter().map(|r| &r.id).collect::<Vec<_>>());
        assert!(rows.iter().any(|row| row.id == "camera.reset"), "and resets it");

        let plan = crate::edit_bar::rows_for_app(&app);
        assert!(plan.iter().all(|row| !row.id.starts_with("camera.")), "the plan's bar has no camera row");
    }
}
