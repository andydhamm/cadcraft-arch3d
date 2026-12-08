#[path = "support/ui_runner.rs"]
mod ui_runner;

use cadcraft_ui_egui::CadApp;
use egui_kittest::Harness;
use serde_json::json;

fn app() -> Harness<'static, CadApp> {
    ui_runner::build(None, ui_runner::Launch::None, true, [1600.0, 900.0], None)
}

#[test]
fn new_home_plan_frames_a_house_sized_area() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }
    let height = h.state().session.state().unwrap().view().height;
    assert!(height >= 8.0 && height <= 40.0, "view height {height} not in house scale range");
}

#[test]
fn two_clicks_make_one_wall_and_the_3d_view_follows() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..2 {
        h.run_steps(1);
    }

    // Get canvas rect from workspace view
    let inspect = h.state_mut().run("ui.inspect", json!({})).expect("inspect");
    let panels = inspect["workspaceView"]["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let rect = canvas["rect"].as_object().expect("rect");
    let x = rect["x"].as_f64().unwrap_or(0.0);
    let y = rect["y"].as_f64().unwrap_or(0.0);
    let w = rect["w"].as_f64().unwrap_or(1.0);
    let hgt = rect["h"].as_f64().unwrap_or(1.0);

    // Record 3D revision before clicks
    let before_rev = h.state_mut().run("ui.inspect", json!({})).expect("inspect")["workspaceView"]["view3d"]["revision"].as_i64().unwrap_or(0);

    // Click at 30% and 70% of canvas width, mid height
    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");

    for _ in 0..3 {
        h.run_steps(1);
    }

    // Check exactly one wall exists
    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    assert_eq!(walls.len(), 1, "expected exactly one wall, got {}", walls.len());

    // Check 3D revision advanced and matches doc revision
    let inspect_after = h.state_mut().run("ui.inspect", json!({})).expect("inspect");
    let after_rev = inspect_after["workspaceView"]["view3d"]["revision"].as_i64().unwrap_or(0);
    assert_ne!(before_rev, after_rev, "3D revision did not advance");

    let doc_rev = inspect_after["docRevision"].as_i64().unwrap_or(0);
    assert_eq!(doc_rev, after_rev, "doc revision {doc_rev} != 3D revision {after_rev}");
}

#[test]
fn a_click_on_the_wall_in_3d_selects_it_in_the_plan() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..2 {
        h.run_steps(1);
    }

    // Get canvas rect and draw a wall (same as previous test)
    let inspect = h.state_mut().run("ui.inspect", json!({})).expect("inspect");
    let panels = inspect["workspaceView"]["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let rect = canvas["rect"].as_object().expect("rect");
    let x = rect["x"].as_f64().unwrap_or(0.0);
    let y = rect["y"].as_f64().unwrap_or(0.0);
    let w = rect["w"].as_f64().unwrap_or(1.0);
    let hgt = rect["h"].as_f64().unwrap_or(1.0);

    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Escape twice to finish wall command (wall stays)
    ui_runner::key(&mut h, "Escape");
    ui_runner::key(&mut h, "Escape");
    for _ in 0..2 {
        h.run_steps(1);
    }

    // Get wall id
    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    let wall_id = walls[0]["id"].as_u64().expect("wall id");

    // Find view3d panel rect
    let inspect = h.state_mut().run("ui.inspect", json!({})).expect("inspect");
    let panels = inspect["workspaceView"]["panels"].as_array().expect("panels");
    let view3d = panels.iter().find(|p| p["id"] == "view3d").expect("view3d panel");
    let vrect = view3d["rect"].as_object().expect("rect");
    let vx = vrect["x"].as_f64().unwrap_or(0.0);
    let vy = vrect["y"].as_f64().unwrap_or(0.0);
    let vw = vrect["w"].as_f64().unwrap_or(1.0);
    let vh = vrect["h"].as_f64().unwrap_or(1.0);

    // Scan grid to find a pixel that hits the wall
    let mut hit = None;
    let steps = 10;
    for i in 0..=steps {
        for j in 0..=steps {
            let px = vx + vw * i as f64 / steps as f64;
            let py = vy + vh * j as f64 / steps as f64;
            // Convert window point to pane-local pixel
            let local_x = (px - vx) as f32;
            let local_y = (py - vy) as f32;
            let handle = h.state().pane3d.pick_handle_at((vw as u32, vh as u32), [local_x, local_y]);
            if handle == Some(cadcraft_doc::Handle(wall_id)) {
                hit = Some((px, py));
                break;
            }
        }
        if hit.is_some() {
            break;
        }
    }
    let (px, py) = hit.expect("no pixel hit the wall");

    // Click on the wall in 3D
    ui_runner::click(&mut h, &json!({"click": [px, py]})).expect("click wall in 3d");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Check selection
    let inspect = h.state_mut().run("ui.inspect", json!({})).expect("inspect");
    let sel_plan = inspect["workspaceView"]["selection"]["plan"].as_array().expect("plan selection");
    let sel_3d = inspect["workspaceView"]["selection"]["view3d"].as_array().expect("3d selection");
    assert_eq!(sel_plan.len(), 1, "expected one selected in plan");
    assert_eq!(sel_plan[0].as_u64(), Some(wall_id), "plan selection is not the wall");
    assert_eq!(sel_3d.len(), 1, "expected one selected in 3d");
    assert_eq!(sel_3d[0].as_u64(), Some(wall_id), "3d selection is not the wall");
}
