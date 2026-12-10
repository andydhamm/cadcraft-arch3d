//! The Detection Review panel: the candidates of an ARCHDETECT dry run (walls, openings, rooms)
//! with a checkbox each, to accept the checked ones. A thin view over the engine's `archdetect`
//! command: it acts through [`CadApp::run`] and keeps the reply in [`crate::UiState`].

use cadcraft_engine::archdetect_proposals;
use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp;

/// Candidates with at least this confidence start checked.
const CHECK_CONFIDENCE: f64 = 0.5;

/// What a click in the panel asks for, run once the panel is drawn.
enum Act {
    Detect,
    SelectAll,
    RejectAll,
    AcceptAll,
    Accept,
    Clear,
    Zoom(Value),
}

/// The panel's last drawn rect, for the screenshot test.
pub fn review_rect(app: &CadApp) -> Option<egui::Rect> {
    app.ui.archdetect_rect
}

fn list<'a>(reply: &'a Value, key: &str) -> &'a [Value] {
    reply.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn id_of(c: &Value) -> Option<&str> {
    c.get("id").and_then(Value::as_str)
}

fn num(c: &Value, key: &str) -> f64 {
    c.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn point(v: Option<&Value>) -> Option<[f64; 2]> {
    let a = v?.as_array()?;
    let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

/// Every candidate id of a reply, walls then openings then rooms.
fn all_ids(reply: &Value) -> impl Iterator<Item = String> + '_ {
    ["walls", "openings", "rooms"].into_iter().flat_map(|k| list(reply, k)).filter_map(|c| id_of(c).map(str::to_owned))
}

/// A length in metres as the drawing's units show it: millimetres for a millimetre drawing.
fn length_text(reply: &Value, metres: f64) -> String {
    if reply.get("units").and_then(Value::as_str) == Some("mm") { format!("{:.0} mm", metres * 1000.0) } else { format!("{metres:.2} m") }
}

/// The view that frames a candidate, in drawing units: its centre and a height with margin.
fn zoom_params(reply: &Value, c: &Value) -> Option<Value> {
    let scale = reply.get("scale").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0)?;
    let mut pts: Vec<[f64; 2]> = Vec::new();
    if let Some(poly) = c.get("polygon").and_then(Value::as_array) {
        pts.extend(poly.iter().filter_map(|p| point(Some(p))));
    }
    pts.extend(["start", "end", "center"].into_iter().filter_map(|k| point(c.get(k))));
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &pts {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if pts.is_empty() {
        return None;
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(num(c, "width")).max(num(c, "thickness")).max(1.0) * 1.6;
    Some(json!({"center": [(lo[0] + hi[0]) / 2.0 / scale, (lo[1] + hi[1]) / 2.0 / scale], "height": size / scale}))
}

/// Uncheck the openings whose wall is unchecked.
fn uncheck_orphans(app: &mut CadApp) {
    let Some(reply) = app.ui.archdetect.as_ref() else { return };
    let orphans: Vec<String> = list(reply, "openings")
        .iter()
        .filter(|o| o.get("host").and_then(Value::as_str).is_some_and(|h| !app.ui.archdetect_checked.contains(h)))
        .filter_map(|o| id_of(o).map(str::to_owned))
        .collect();
    for id in orphans {
        app.ui.archdetect_checked.remove(&id);
    }
}

/// Show a dry run's candidates, checking the confident ones.
fn show(app: &mut CadApp, reply: Value) {
    app.ui.archdetect_checked = ["walls", "openings", "rooms"]
        .into_iter()
        .flat_map(|k| list(&reply, k))
        .filter(|c| num(c, "confidence") >= CHECK_CONFIDENCE)
        .filter_map(|c| id_of(c).map(str::to_owned))
        .collect();
    app.ui.archdetect = Some(reply);
    app.ui.archdetect_note.clear();
    uncheck_orphans(app);
}

fn detect(app: &mut CadApp) {
    match archdetect_proposals(&mut app.session) {
        Ok(reply) => show(app, reply),
        Err(e) => app.ui.archdetect_note = e.to_string(),
    }
}

/// The Detect from Linework tool: the engine's command logs what it proposes, and the panel opens
/// on the proposals when there are any.
pub(crate) fn start_tool(app: &mut CadApp) -> Result<Value, String> {
    // Taken before the command runs, while the selection it works over is still there.
    let reply = archdetect_proposals(&mut app.session);
    app.session.start("archdetect").map_err(|e| e.to_string())?;
    if let Ok(reply) = reply
        && all_ids(&reply).next().is_some()
    {
        crate::docking::command(app, false, &json!({"operation": "open", "panel": "detection-review"}))?;
        show(app, reply);
    }
    Ok(Value::Null)
}

fn accept(app: &mut CadApp) {
    let ids: Vec<&String> = app.ui.archdetect_checked.iter().collect();
    match app.run("archdetect", json!({"accept": ids})) {
        Ok(r) => {
            let n = |k: &str| r.get(k).and_then(Value::as_u64).unwrap_or(0);
            app.ui.archdetect_note = format!("{} / {} / {}", n("walls"), n("openings"), n("rooms"));
            app.ui.archdetect = None;
            app.ui.archdetect_checked.clear();
        }
        Err(e) => app.ui.archdetect_note = e,
    }
}

/// One group of rows under a collapsing header.
fn group(app: &mut CadApp, ui: &mut egui::Ui, reply: &Value, key: &str, title: &str, act: &mut Option<Act>) {
    let t = crate::theme::Tokens::get();
    let rows = list(reply, key);
    egui::CollapsingHeader::new(title).default_open(true).show(ui, |ui| {
        for c in rows {
            let Some(id) = id_of(c) else { continue };
            ui.horizontal(|ui| {
                let mut on = app.ui.archdetect_checked.contains(id);
                if ui.checkbox(&mut on, "").changed() {
                    if on {
                        app.ui.archdetect_checked.insert(id.to_owned());
                    } else {
                        app.ui.archdetect_checked.remove(id);
                    }
                }
                let rules = c
                    .pointer("/evidence/rules")
                    .and_then(Value::as_array)
                    .map(|r| r.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                if ui.add(egui::Label::new(id).sense(egui::Sense::click())).on_hover_text(rules).clicked() {
                    *act = Some(Act::Zoom(c.clone()));
                }
                match key {
                    "walls" => {
                        ui.label(length_text(reply, num(c, "thickness")));
                    }
                    "openings" => {
                        ui.label(c.get("kind").and_then(Value::as_str).unwrap_or(""));
                        ui.label(length_text(reply, num(c, "width")));
                    }
                    _ => {
                        if let Some(name) = c.get("name").and_then(Value::as_str) {
                            ui.label(name);
                        }
                        ui.label(format!("{:.1} m²", num(c, "area")));
                    }
                }
                ui.label(RichText::new(format!("{:.0}%", num(c, "confidence") * 100.0)).color(t.text_dim)).on_hover_text(crate::tl!("Confidence"));
            });
        }
    });
}

/// The panel body.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get();
    app.ui.archdetect_rect = Some(ui.max_rect());
    let mut act = None;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if ui.button(crate::tl!("Detect")).clicked() {
            act = Some(Act::Detect);
        }
        let has = app.ui.archdetect.is_some();
        if ui.add_enabled(has, egui::Button::new(crate::tl!("Select All"))).clicked() {
            act = Some(Act::SelectAll);
        }
        if ui.add_enabled(has, egui::Button::new(crate::tl!("Clear"))).clicked() {
            act = Some(Act::Clear);
        }
        let any = has && !app.ui.archdetect_checked.is_empty();
        if ui.add_enabled(any, egui::Button::new(crate::tl!("Accept Selected"))).clicked() {
            act = Some(Act::Accept);
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let has = app.ui.archdetect.is_some();
        if ui.add_enabled(has, egui::Button::new(crate::tl!("Accept All"))).clicked() {
            act = Some(Act::AcceptAll);
        }
        if ui.add_enabled(has, egui::Button::new(crate::tl!("Reject All"))).clicked() {
            act = Some(Act::RejectAll);
        }
    });
    if !app.ui.archdetect_note.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(app.ui.archdetect_note.as_str()).color(t.text_dim));
        });
    }
    ui.add_space(6.0);
    if let Some(reply) = app.ui.archdetect.clone() {
        uncheck_orphans(app);
        group(app, ui, &reply, "walls", crate::tl!("Walls"), &mut act);
        // A wall unchecked just now unchecks its openings before they are drawn.
        uncheck_orphans(app);
        group(app, ui, &reply, "openings", crate::tl!("Openings"), &mut act);
        group(app, ui, &reply, "rooms", crate::tl!("Rooms"), &mut act);
        if let Some(Act::Zoom(c)) = &act {
            if let Some(p) = zoom_params(&reply, c) {
                if let Err(e) = app.run("view.set", p) {
                    app.ui.archdetect_note = e;
                }
            }
            act = None;
        }
    }
    match act {
        Some(Act::Detect) => detect(app),
        Some(Act::SelectAll) => {
            if let Some(reply) = app.ui.archdetect.as_ref() {
                app.ui.archdetect_checked = all_ids(reply).collect();
            }
        }
        Some(Act::Clear) => app.ui.archdetect_checked.clear(),
        Some(Act::Accept) => accept(app),
        Some(Act::AcceptAll) => {
            if let Some(reply) = app.ui.archdetect.as_ref() {
                app.ui.archdetect_checked = all_ids(reply).collect();
                accept(app);
            }
        }
        Some(Act::RejectAll) => {
            app.ui.archdetect = None;
            app.ui.archdetect_checked.clear();
            app.ui.archdetect_note.clear();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn detection_review_opens_from_the_tool_and_accept_all_makes_walls() {
        let mut app = CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        app.ui.in_window_menu = false;
        app.session.doc_mut().expect("doc").header.set_i64("INSUNITS", 6);
        for (a, b) in [(0.0, 6.0), (0.2, 5.8)] {
            let pts = json!([[a, a], [b, a], [b, b], [a, b]]);
            app.session.execute("pline", &json!({"vertices": pts, "closed": true})).expect("pline");
        }
        let mut h = Harness::builder().with_context_setup(crate::framework::install_headless).with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        assert!(review_rect(h.state()).is_none(), "closed until the tool is used");
        h.state_mut().start("archdetect");
        h.run_steps(4);
        assert!(review_rect(h.state()).is_some(), "the review panel is drawn");
        assert!(h.state().ui.archdetect.is_some(), "with the proposals");
        h.get_by_label("Reject All");
        h.get_by_label("Accept All").click();
        h.run_steps(4);
        let walls = h.state().session.try_doc().map_or(0, |d| d.arch.walls.len());
        assert!(walls >= 4, "{}", h.state().ui.archdetect_note);
    }

    #[test]
    fn length_text_mm_units() {
        let reply = json!({"units": "mm"});
        assert_eq!(length_text(&reply, 1.5), "1500 mm");
        assert_eq!(length_text(&reply, 0.001), "1 mm");
        assert_eq!(length_text(&reply, 0.0), "0 mm");
    }

    #[test]
    fn length_text_metre_units() {
        let reply = json!({"units": "m"});
        assert_eq!(length_text(&reply, 1.5), "1.50 m");
        assert_eq!(length_text(&reply, 0.0), "0.00 m");

        // Missing units field defaults to metres
        let reply2 = json!({});
        assert_eq!(length_text(&reply2, 2.0), "2.00 m");
    }

    #[test]
    fn point_handles_degenerate_values() {
        assert!(point(None).is_none());
        assert!(point(Some(&json!(null))).is_none());
        assert!(point(Some(&json!([]))).is_none());
        assert!(point(Some(&json!([1.0]))).is_none());
        assert!(point(Some(&json!([1.0, "y"]))).is_none());
        assert!(point(Some(&json!([1.0, 2.0, 3.0]))).is_some());
        assert_eq!(point(Some(&json!([1.0, 2.0]))), Some([1.0, 2.0]));
        // Non-finite values are rejected
        assert!(point(Some(&json!(["NaN", 2.0]))).is_none());
    }

    #[test]
    fn all_ids_returns_ids_in_order() {
        let reply = json!({
            "walls": [{"id": "c0"}, {"id": "c1"}],
            "openings": [{"id": "c2"}],
            "rooms": [{"id": "c3"}]
        });
        let ids: Vec<String> = all_ids(&reply).collect();
        assert_eq!(ids, vec!["c0", "c1", "c2", "c3"]);

        // Missing sections are skipped
        let reply2 = json!({
            "walls": [{"id": "c0"}]
        });
        let ids2: Vec<String> = all_ids(&reply2).collect();
        assert_eq!(ids2, vec!["c0"]);

        // Entries without ids are skipped
        let reply3 = json!({
            "walls": [{"id": "c0"}, {}],
            "openings": [],
            "rooms": []
        });
        let ids3: Vec<String> = all_ids(&reply3).collect();
        assert_eq!(ids3, vec!["c0"]);
    }

    #[test]
    fn num_returns_zero_for_missing_or_non_finite() {
        let c = json!({"value": 3.14});
        assert_eq!(num(&c, "value"), 3.14);
        assert_eq!(num(&c, "missing"), 0.0);
        assert_eq!(num(&json!({"value": null}), "value"), 0.0);
        assert_eq!(num(&json!({"value": "text"}), "value"), 0.0);
    }
}
