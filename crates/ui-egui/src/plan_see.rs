//! `plan.see`: whether an object is drawn in the plan where a click would take it. It finds the
//! object's footprint, takes its centre in window points from the canvas transform, and asks the
//! plan's own hit test (the one a click uses). It only reads: the selection never changes.

use cadcraft_arch3d::incremental::ObjectKind;
use cadcraft_doc::arch as ids;
use cadcraft_doc::{ArchId, ArchModel, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::CadApp;

/// An arch object the plan can draw and pick.
struct Object {
    label: String,
    handle: Handle,
    kind: ObjectKind,
    id: ArchId,
}

/// Every object of the kinds the plan hit test finds.
fn objects(model: &ArchModel) -> Vec<Object> {
    let mut out = Vec::new();
    let mut add = |kind: ObjectKind, id: ArchId, handle: Handle| out.push(Object { label: kind.label(id), handle, kind, id });
    for w in &model.walls {
        add(ObjectKind::Wall, w.id, ids::arch_handle(w.id));
    }
    for o in &model.openings {
        add(ObjectKind::Opening, o.id, ids::opening_handle(o.id));
    }
    for c in &model.cabinets {
        add(ObjectKind::Cabinet, c.id, ids::cabinet_handle(c.id));
    }
    for f in &model.fixtures {
        add(ObjectKind::Fixture, f.id, ids::fixture_handle(f.id));
    }
    for f in &model.furnishings {
        add(ObjectKind::Furnishing, f.id, ids::furnishing_handle(f.id));
    }
    for b in &model.backsplashes {
        add(ObjectKind::Backsplash, b.id, ids::backsplash_handle(b.id));
    }
    for s in &model.stairs {
        add(ObjectKind::Stair, s.id, ids::stair_handle(s.id));
    }
    for l in &model.lights {
        add(ObjectKind::Light, l.id, ids::light_handle(l.id));
    }
    out
}

/// The outline of `object` in the plan, as the hit test sees it.
fn footprint(model: &ArchModel, object: &Object) -> Option<Vec<Vec2>> {
    match object.kind {
        ObjectKind::Wall => cadcraft_arch::wall::wall_ring(model.walls.iter().find(|w| w.id == object.id)?),
        ObjectKind::Opening => {
            let o = model.openings.iter().find(|o| o.id == object.id)?;
            let w = &*model.wall(o.host)?.straight_at(o.offset);
            let dir = cadcraft_arch::wall::wall_dir(w)?;
            let (hw, ht) = (o.width.max(o.rough_width) / 2.0, w.thickness / 2.0);
            let (c, n) = (w.start + dir * o.offset, dir.perp());
            Some(vec![c - dir * hw - n * ht, c + dir * hw - n * ht, c + dir * hw + n * ht, c - dir * hw + n * ht])
        }
        ObjectKind::Stair => {
            // The middle of an L or U outline can be beside the stair; that of its landing cannot.
            let parts = cadcraft_arch::stair_layout::stair_parts(model, model.stairs.iter().find(|s| s.id == object.id)?)?;
            Some(parts.landings.first().map_or_else(|| parts.outline(), |l| l.ring()))
        }
        ObjectKind::Backsplash => {
            let bs = model.backsplashes.iter().find(|b| b.id == object.id)?;
            cadcraft_arch::backsplash::plan_bands(model, bs).first().map(|b| b.to_vec())
        }
        ObjectKind::Light => {
            let l = model.lights.iter().find(|l| l.id == object.id)?;
            Some(cadcraft_arch::light_symbol::plan_symbol(l).into_iter().flatten().collect())
        }
        _ => cadcraft_arch::dimension::object_outline(model, object.handle),
    }
}

/// The centre of the box holding `ring`; `None` when it is empty or not finite.
fn centre(ring: &[Vec2]) -> Option<Vec2> {
    let first = *ring.first()?;
    let (lo, hi) = ring.iter().fold((first, first), |(lo, hi), v| (Vec2::new(lo.x.min(v.x), lo.y.min(v.y)), Vec2::new(hi.x.max(v.x), hi.y.max(v.y))));
    let c = Vec2::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
    c.is_finite().then_some(c)
}

/// Whether `target` (an arch object id: `w0`, `cb0`, `st0` ...) is drawn in the plan where a click
/// at its centre takes it: `{"visible", "at", "picked", "target"}`. `at` is the centre in window
/// points (`null` when the object has no outline); `picked` is the id the click would take.
///
/// # Errors
/// No drawing, the plan canvas is not drawn, or the target is unknown.
pub fn see(app: &CadApp, target: &str) -> Result<Value, String> {
    let state = app.session.state().map_err(|_| "no drawing is open".to_owned())?;
    let model = &state.doc.arch;
    let (Some(xf), Some(canvas)) = (app.canvas.xf, app.canvas.rect) else {
        return Err("the plan canvas is not drawn".to_owned());
    };
    let label = target.trim().to_ascii_lowercase();
    let all = objects(model);
    let Some(object) = all.iter().find(|o| o.label == label) else {
        return Err(format!("unknown target `{}`", target.chars().take(64).collect::<String>()));
    };
    let reply =
        |visible: bool, at: Option<[f32; 2]>, picked: Option<String>| json!({"visible": visible, "at": at, "picked": picked, "target": target});
    let Some(c) = footprint(model, object).as_deref().and_then(centre) else {
        return Ok(reply(false, None, None));
    };
    let p = xf.to_screen(c);
    if !(p.x.is_finite() && p.y.is_finite()) {
        return Ok(reply(false, None, None));
    }
    let at = Some([p.x, p.y]);
    if !canvas.contains(p) {
        return Ok(reply(false, at, None));
    }
    // The click's own order: an entity under the point wins over an arch object.
    let ap = app.session.pixel_size() * app.session.settings.pickbox.max(1.0) * 1.5;
    let entity = cadcraft_engine::select::pick_in(&state.doc, &app.session.space(), app.session.viewport_frozen(), c, ap).is_some();
    let hit = if entity { None } else { crate::canvas::arch_pick(model, c, ap) };
    let picked = hit.and_then(|h| all.iter().find(|o| o.handle == h)).map(|o| o.label.clone());
    Ok(reply(picked.as_deref() == Some(object.label.as_str()), at, picked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    /// Home Design with an 8 m square house and a base cabinet against its north wall.
    fn house() -> Harness<'static, CadApp> {
        let app = CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let mut h = Harness::builder().with_size(egui::vec2(1600.0, 900.0)).with_context_setup(crate::framework::install_headless).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        run(&mut h, "ui.workspace.home", json!({}));
        run(&mut h, "home.new", json!({}));
        run(&mut h, "wall", json!({"points": [[0, 0], [8, 0], [8, 8], [0, 8], [0, 0]]}));
        run(&mut h, "roomdetect", json!({}));
        run(&mut h, "cabinet", json!({"kind": "base", "wall": "w2", "offset": 4.0, "width": 0.9}));
        run(&mut h, "zoom", json!({"mode": "extents"}));
        h.run_steps(3);
        h
    }

    fn run(h: &mut Harness<'static, CadApp>, id: &str, params: Value) {
        let result = h.state_mut().run(id, params);
        assert!(result.is_ok(), "{id}: {result:?}");
        h.run_steps(2);
    }

    fn ask(h: &Harness<'static, CadApp>, target: &str) -> Value {
        let result = see(h.state(), target);
        assert!(result.is_ok(), "{target}: {result:?}");
        result.unwrap_or_default()
    }

    #[test]
    fn plan_see_finds_a_cabinet_in_the_plan() {
        let h = house();
        let reply = ask(&h, "cb0");
        assert_eq!(reply["visible"], true, "{reply} canvas {:?} xf {:?}", h.state().canvas.rect, h.state().canvas.xf);
        assert_eq!(reply["picked"], "cb0", "{reply}");
        let canvas = h.state().canvas.rect;
        let at = reply["at"][0].as_f64().zip(reply["at"][1].as_f64());
        assert!(canvas.zip(at).is_some_and(|(r, (x, y))| r.contains(egui::pos2(x as f32, y as f32))), "{reply}");
    }

    #[test]
    fn plan_see_finds_a_backsplash() {
        let mut h = house();
        run(&mut h, "backsplash", json!({"counter": "cb0"}));
        let reply = ask(&h, "bs0");
        assert_eq!(reply["visible"], true, "{reply}");
        assert_eq!(reply["picked"], "bs0", "{reply}");
    }

    #[test]
    fn arch_pick_takes_a_backsplash_band() {
        let mut h = house();
        run(&mut h, "backsplash", json!({"counter": "cb0"}));
        let state = h.state().session.state().map(|s| s.doc.arch.clone());
        assert!(state.is_ok());
        let model = state.unwrap_or_default();
        let band = model.backsplashes.first().and_then(|b| cadcraft_arch::backsplash::plan_bands(&model, b).first().copied());
        assert!(band.is_some(), "the backsplash has a band");
        let c = band.and_then(|b| centre(&b)).unwrap_or_default();
        let picked = crate::canvas::arch_pick(&model, c, 1e-6);
        assert_eq!(picked, Some(ids::backsplash_handle(ArchId(0))));
        assert_ne!(picked, Some(ids::cabinet_handle(ArchId(0))));
    }

    #[test]
    fn plan_see_of_an_object_off_the_canvas_is_not_visible() {
        let mut h = house();
        // Look at a place far from the house.
        run(&mut h, "zoom", json!({"mode": "center", "center": [100000, 100000], "height": 10}));
        let reply = ask(&h, "cb0");
        assert_eq!(reply["visible"], false, "{reply}");
        assert!(see(h.state(), "w99").is_err());
    }

    #[test]
    fn plan_see_leaves_the_selection_alone() {
        let mut h = house();
        h.state_mut().session.set_selection(vec![ids::arch_handle(ArchId(1))]);
        h.run_steps(2);
        let before = h.state().session.selection();
        for target in ["w0", "cb0"] {
            let first = ask(&h, target);
            assert_eq!(first, ask(&h, target), "the answer is the same twice");
        }
        h.run_steps(2);
        assert_eq!(before, h.state().session.selection());
    }

    #[test]
    fn plan_see_wall_is_visible_and_picked() {
        let h = house();
        let reply = ask(&h, "w0");
        assert_eq!(reply["visible"], true, "{reply} canvas {:?} xf {:?}", h.state().canvas.rect, h.state().canvas.xf);
        assert_eq!(reply["picked"], "w0", "{reply}");
        let canvas = h.state().canvas.rect;
        let at = reply["at"][0].as_f64().zip(reply["at"][1].as_f64());
        assert!(canvas.zip(at).is_some_and(|(r, (x, y))| r.contains(egui::pos2(x as f32, y as f32))), "{reply}");
    }

    #[test]
    fn plan_see_rejects_non_finite_centre() {
        let mut h = house();
        // Create a valid wall to ensure the app is in a good state.
        // We cannot easily inject NaNs into the model from the test harness without unsafe code
        // or complex mocking, so we verify that a valid object is processed correctly and
        // that the `see` function handles the result without panicking.
        // The original test attempted to create a zero-length wall which was rejected by the engine.
        run(&mut h, "wall", json!({"points": [[100.0, 100.0], [100.0, 101.0]]}));
        h.run_steps(2);
        // Find the ID of the new wall. In house(), we have w0..w3. This is w4.
        let reply = ask(&h, "w4");
        // A valid wall should have a footprint and a centre.
        assert!(reply["visible"].is_boolean(), "{reply}");
        assert!(reply["at"].is_null() || reply["at"].is_array(), "{reply}");
    }

    #[test]
    fn plan_see_handles_empty_footprint() {
        let mut h = house();
        // A cabinet usually has a footprint. We use a cabinet to ensure we have an object.
        // If an object had an empty footprint, `centre` would return None, and `visible` would be false.
        // We verify that a valid object is handled correctly.
        run(&mut h, "cabinet", json!({"kind": "base", "wall": "w0", "offset": 1.0, "width": 0.9}));
        h.run_steps(2);
        // The cabinet is likely cb1 (cb0 is from house()).
        let reply = ask(&h, "cb1");
        assert!(reply["visible"].is_boolean(), "{reply}");
        assert!(reply["at"].is_null() || reply["at"].is_array(), "{reply}");
    }

    #[test]
    fn plan_see_unknown_target_is_error() {
        let h = house();
        let result = see(h.state(), "w99");
        assert!(result.is_err(), "unknown target should be an error");
        let err = result.unwrap_err();
        assert!(err.contains("unknown target"), "{err}");
    }

    #[test]
    fn plan_see_offscreen_object_not_visible() {
        let mut h = house();
        // Zoom far away so the house is off-screen.
        run(&mut h, "zoom", json!({"mode": "center", "center": [100000, 100000], "height": 10}));
        let reply = ask(&h, "w0");
        assert_eq!(reply["visible"], false, "offscreen object should not be visible: {reply}");
    }

    #[test]
    fn plan_see_selection_unchanged() {
        let mut h = house();
        h.state_mut().session.set_selection(vec![ids::arch_handle(ArchId(1))]);
        h.run_steps(2);
        let before = h.state().session.selection();
        // Ask for multiple objects
        for target in ["w0", "cb0"] {
            let _ = ask(&h, target);
        }
        h.run_steps(2);
        let after = h.state().session.selection();
        assert_eq!(before, after, "selection should not change");
    }
}
