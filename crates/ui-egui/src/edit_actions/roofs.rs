//! What is done with a selected roof, dormer, view or camera: the pitch and overhang of a roof, its
//! slopes plane by plane, a dormer or skylight from it, the width of one, sending a view or a
//! camera to a sheet, and opening one. Gutters and the deletion of a dormer are phase 40's.

use cadcraft_doc::arch::{ArchView, Roof, RoofPlane, ViewKind, roof_label, view_label, wall_label};
use serde_json::json;

use super::{Action, Does, Subject, Unit, edit};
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
        tip: "The width of the dormer or skylight",
        icon: Icon::Lengthen,
        kinds: &["dormer"],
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

/// The reason the rows for a whole roof are greyed for one that was drawn or edited by hand.
const BY_HAND: &str = "This roof was changed by hand: use Slope";

/// The roof a row acts on, with the label it is named by.
fn roof_of<'a>(subject: &'a Subject) -> Option<(&'a str, &'a Roof)> {
    let id = subject.one()?;
    subject.model()?.roofs.iter().find(|roof| roof_label(roof.id) == id).map(|roof| (id, roof))
}

/// A number as a field shows it, without the noise of its last digits.
fn plain(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A question for one setting of the whole roof, which `roof.edit` refuses for a roof made by hand.
fn ask_roof(subject: &Subject, key: &'static str, unit: Unit, value: fn(&Roof) -> f64) -> Does {
    match roof_of(subject) {
        Some((_, roof)) if roof.manual || roof.hand_edited => Does::No(BY_HAND),
        Some((id, roof)) => Does::Ask { command: "roof.edit", params: json!({ "id": id }), key, unit, value: plain(value(roof)) },
        None => Does::No("Select one object"),
    }
}

/// The pitch of this roof, in 12.
fn pitch(subject: &Subject) -> Does {
    ask_roof(subject, "pitch", Unit::Number, |roof| {
        if roof.pitch_run.abs() > f64::EPSILON { roof.pitch_rise / roof.pitch_run * 12.0 } else { roof.pitch_rise }
    })
}

/// How far this roof reaches past its walls.
fn overhang(subject: &Subject) -> Does {
    ask_roof(subject, "overhang", Unit::Length, |roof| roof.overhang)
}

/// The slope of each plane that covers the building, as Properties names them: by the plane's own id and
/// the wall under its eave.
fn slope(subject: &Subject) -> Does {
    let Some((id, roof)) = roof_of(subject) else { return Does::No("Select one object") };
    let choice = |(index, plane): (usize, &RoofPlane)| {
        let plane_id = format!("{id}p{index}");
        let label = match plane.eave_wall {
            Some(wall) => crate::tf!("Slope {plane} over {wall}", plane = plane_id, wall = wall_label(wall)),
            None => crate::tf!("Slope {plane}", plane = plane_id),
        };
        let does = if plane.profile.is_some() {
            Does::No("This slope is curved: change it in Properties")
        } else {
            Does::Ask {
                command: "roofplane.edit",
                params: json!({ "id": plane_id }),
                key: "pitch",
                unit: Unit::Number,
                // The plane holds rise over run; the command takes the rise in 12.
                value: plain(plane.slope * 12.0),
            }
        };
        (label, None, does)
    };
    let choices: Vec<_> = roof.planes.iter().enumerate().filter(|(_, plane)| plane.is_covering()).map(choice).collect();
    if choices.is_empty() { Does::No("This roof has no plane") } else { Does::Choose { command: "roofplane.edit", choices } }
}

/// The width of the selected dormer or skylight.
fn width(subject: &Subject) -> Does {
    let dormer = subject
        .one()
        .and_then(|id| subject.model()?.dormers.iter().find(|d| cadcraft_doc::arch::dormer_label(d.id) == id).map(|dormer| (id, dormer)));
    match dormer {
        Some((id, dormer)) => {
            Does::Ask { command: "dormer.edit", params: json!({ "id": id }), key: "width", unit: Unit::Length, value: plain(dormer.width) }
        }
        None => Does::No("Select one object"),
    }
}

/// Turn this roof's gutters on or off; the row is ticked while they are on.
fn gutters(subject: &Subject) -> Does {
    let Some(id) = subject.one() else { return Does::No("Gutters work on one roof at a time") };
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let on = model.roofs.iter().find(|r| cadcraft_doc::arch::roof_label(r.id) == id).is_some_and(|r| r.trim.gutters);
    Does::Run { command: "roof.edit", params: json!({ "id": id, "gutters": !on }), checked: Some(on) }
}

/// A dormer at the place clicked last.
fn add_dormer(_subject: &Subject) -> Does {
    Does::Here { command: "dormer", params: json!({}), at: "the clicked point on the roof's slope" }
}

/// A skylight at the place clicked last.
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
fn view_of<'a>(subject: &'a Subject) -> Option<&'a ArchView> {
    let id = subject.one()?;
    subject.model()?.views.iter().find(|view| view_label(view.id) == id)
}

/// Show the frame of the house in the selected views, or leave it out when all of them show it.
fn framing(subject: &Subject) -> Does {
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let views: Vec<&ArchView> = model.views.iter().filter(|view| subject.ids.contains(&view_label(view.id))).collect();
    // `view.edit` refuses it for the picture of one wall: a wall of a room, or the frame of a wall.
    if views.iter().any(|view| view.kind == ViewKind::Interior || view.wall.is_some()) {
        return Does::No("Only an outside elevation or a section shows the frame");
    }
    let on = views.iter().all(|view| view.framing);
    match edit(subject, "view.edit", json!({ "framing": !on })) {
        Does::Run { command, params, .. } => Does::Run { command, params, checked: Some(on) },
        other => other,
    }
}

/// Place this view or camera on one of the drawing's sheets.
fn send_to_sheet(subject: &Subject) -> Does {
    let Some(model) = subject.model() else { return Does::No("No drawing is open") };
    let row = match (subject.one(), view_of(subject)) {
        (Some(name), _) if subject.kind == "camera" => json!({ "camera": name }),
        (Some(id), Some(view)) => {
            json!({ "view": id, "scale": if view.scale.is_finite() && view.scale > 0.0 { view.scale } else { FALLBACK_SCALE } })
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

/// Zoom the plan to what this view has drawn, with a little room round it.
fn open_view(subject: &Subject) -> Does {
    let Some(view) = view_of(subject) else { return Does::No("Select one view") };
    let Some([x0, y0, x1, y1]) = view.bounds().filter(|b| b.iter().all(|v| v.is_finite()) && (b[0] != b[2] || b[1] != b[3])) else {
        return Does::No("This view has nothing drawn");
    };
    let by = ZOOM_MARGIN * (x1 - x0).abs().max((y1 - y0).abs());
    Does::Run {
        command: "zoom.window",
        params: json!({ "p1": [x0.min(x1) - by, y0.min(y1) - by], "p2": [x0.max(x1) + by, y0.max(y1) + by] }),
        checked: None,
    }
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

    /// What the row `id` does for the selection.
    fn row(app: &CadApp, id: &str) -> Does {
        let subject = Subject::of(app).expect("something is selected");
        super::super::actions(&subject).into_iter().find(|(action, _)| action.id == id).unwrap_or_else(|| panic!("a row {id}")).1
    }

    /// An elevation of the house beside the plan, selected.
    fn with_view() -> CadApp {
        let mut app = roofed();
        app.session.execute("roomdetect", &json!({})).expect("a room");
        app.session.execute("elevation", &json!({ "room": "r0", "side": "south" })).expect("a view");
        app.session.set_selection(vec![cadcraft_doc::arch::view_handle(cadcraft_doc::ArchId(0))]);
        app
    }

    /// Opening a view puts the middle of the plan's window inside what the view has drawn, and all of that in
    /// the window.
    #[test]
    fn opening_a_view_zooms_to_what_it_has_drawn() {
        let mut app = with_view();
        let drawn: Vec<[f64; 2]> = {
            let view = &app.session.doc().expect("a drawing").arch.views[0];
            view.generated.as_ref().expect("its drawing").lines.iter().flat_map(|l| [view.placed(l.a), view.placed(l.b)]).collect()
        };
        assert!(drawn.len() > 4, "the view has lines: {}", drawn.len());
        let does = row(&app, "view.open");
        let Does::Run { params, .. } = &does else { panic!("Open runs zoom.window") };
        let corner = |key: &str| [params[key][0].as_f64().expect("x"), params[key][1].as_f64().expect("y")];
        let (min, max) = (corner("p1"), corner("p2"));
        assert!(drawn.iter().all(|p| (0..2).all(|k| min[k] < p[k] && p[k] < max[k])), "the whole drawing is in the window: {params}");

        super::super::press(&mut app, &does);
        let view = app.session.execute("view.get", &json!({})).expect("the plan's window");
        let centre = [view["center"][0].as_f64().expect("x"), view["center"][1].as_f64().expect("y")];
        assert!((0..2).all(|k| min[k] < centre[k] && centre[k] < max[k]), "the plan looks at the view: {centre:?} in {params}");
    }

    /// Framing is switched for every selected view, and ticked while it shows.
    #[test]
    fn framing_is_switched_in_the_view() {
        let mut app = with_view();
        assert!(matches!(row(&app, "view.framing"), Does::No(_)), "a wall of a room has no frame to show");
        app.session.execute("elevation", &json!({ "side": "south" })).expect("an outside elevation");
        app.session.set_selection(vec![cadcraft_doc::arch::view_handle(cadcraft_doc::ArchId(1))]);
        for on in [true, false] {
            let does = row(&app, "view.framing");
            assert!(matches!(does, Does::Run { checked: Some(now), .. } if now != on), "the tick says what is there");
            super::super::press(&mut app, &does);
            assert_eq!(app.session.doc().expect("a drawing").arch.views[1].framing, on);
        }
    }

    /// A slope is asked for in 12, named with the wall under it, and the answer of the chosen plane changes that
    /// plane alone; a roof drawn by hand refuses Pitch too.
    #[test]
    fn a_slope_is_asked_for_in_twelve_and_changes_its_plane() {
        let mut app = roofed();
        app.session.set_selection(vec![cadcraft_doc::arch::roof_handle(cadcraft_doc::ArchId(0))]);
        let Does::Choose { choices, .. } = row(&app, "roof.slope") else { panic!("Slope is a menu") };
        assert!(choices.len() >= 2, "a gable has two slopes");
        assert!(choices[0].0.contains("r0p0") && choices[0].0.contains(" w"), "the slope is named with its wall: {}", choices[0].0);
        assert!(matches!(&choices[1].2, Does::Ask { value, .. } if value == "6"), "6 in 12 is shown as 6");

        app.edit_bar.open_action_ask("canvas", "roof.slope:1", "6");
        app.edit_bar.set_ask_text("9");
        crate::edit_bar::submit(&[], &mut app, "canvas");
        let roof = app.session.doc().expect("a drawing").arch.roofs[0].clone();
        assert!((roof.planes[1].slope - 0.75).abs() < 1e-9 && (roof.planes[0].slope - 0.5).abs() < 1e-9, "only r0p1 is 9 in 12: {:?}", roof.planes);
        assert!(app.edit_bar.pane_of_ask().is_none(), "the field is closed");

        let doc = app.session.doc_mut().expect("a drawing");
        doc.arch.roofs[0].hand_edited = false;
        doc.arch.roofs[0].manual = true;
        assert!(matches!(row(&app, "roof.pitch"), Does::No(BY_HAND)), "a roof drawn by hand has no pitch of its own");
    }

    /// Dormer Here puts the dormer at the place clicked last, and starts its tool when nothing was clicked.
    #[test]
    fn a_dormer_goes_where_the_click_was() {
        let mut app = roofed();
        app.session.set_selection(vec![cadcraft_doc::arch::roof_handle(cadcraft_doc::ArchId(0))]);
        let does = row(&app, "roof.dormer");
        super::super::press(&mut app, &does);
        assert_eq!(app.session.summary()["running"], json!("dormer"), "without a place the tool asks for it");
        app.session.cancel();
        app.edit_bar.note_place([5.0, 2.0]);
        super::super::press(&mut app, &does);
        let dormers = &app.session.doc().expect("a drawing").arch.dormers;
        assert_eq!(dormers.len(), 1, "one dormer: {:?}", app.session.log.last());
        assert!((dormers[0].at.x - 5.0).abs() < 1e-6 && (dormers[0].at.y - 2.0).abs() < 1e-6, "at the click: {:?}", dormers[0].at);
    }

    /// The loaded camera has its buttons in the 3D pane and nowhere else.
    #[test]
    fn a_loaded_camera_has_its_buttons_in_the_3d_pane_only() {
        let mut s = Session::new();
        s.new_drawing(false);
        s.execute("camera", &json!({ "name": "Front", "kind": "full", "eye": [0.0, 0.0, 1.6], "target": [5.0, 5.0, 1.6] })).expect("a camera");
        s.execute("camera.use", &json!({ "name": "Front" })).expect("the camera is loaded");
        let app = CadApp::new(s, Services::default());

        assert!(Subject::of(&app).is_none(), "nothing is selected");
        let subject = Subject::in_view3d(&app).expect("the loaded camera is a subject");
        assert_eq!(subject.kind, "camera");
        assert_eq!(subject.ids, vec!["Front".to_string()]);

        let rows = crate::edit_bar::rows_in_pane(&app, "view3d");
        assert!(rows.iter().any(|row| row.id == "camera.open"), "the 3D pane opens the camera: {:?}", rows.iter().map(|r| &r.id).collect::<Vec<_>>());
        assert!(rows.iter().any(|row| row.id == "camera.reset"), "and resets it");
        assert!(rows.iter().any(|row| row.id == "view.sheet"), "and sends it to a sheet");

        let plan = crate::edit_bar::rows_for_app(&app);
        assert!(plan.iter().all(|row| !row.id.starts_with("camera.")), "the plan's bar has no camera row");
    }
}
