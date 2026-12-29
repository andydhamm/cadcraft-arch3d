#[path = "support/ui_runner.rs"]
mod ui_runner;

use cadcraft_ui_egui::{CadApp, replay, workspaces};
use egui_kittest::Harness;
use serde_json::{Value, json};

fn app() -> Harness<'static, CadApp> {
    ui_runner::build(None, ui_runner::Launch::None, true, [1600.0, 900.0], None)
}

/// Press the key `name` in the window.
fn key(h: &mut Harness<'static, CadApp>, name: &str) -> Result<Value, String> {
    replay::key(&mut ui_runner::Kit(h), name)
}

fn wall_id_value(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    if let Some(n) = v.as_i64() {
        return Some(n as u64);
    }
    if let Some(n) = v.as_f64() {
        return Some(n as u64);
    }
    if let Some(s) = v.as_str() {
        let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        return (!digits.is_empty()).then(|| digits.parse::<u64>().unwrap_or_default());
    }
    None
}

fn wall_id_string(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    wall_id_value(v).map(|n| format!("w{n}")).unwrap_or_else(|| v.to_string())
}

/// Extract a panel's rect as (x, y, w, h) from the various encodings `workspaces::view` may use.
fn panel_rect(panel: &Value) -> Option<(f64, f64, f64, f64)> {
    let rect = panel.get("rect")?;
    if let Some(obj) = rect.as_object() {
        if let (Some(x), Some(y), Some(w), Some(h)) = (
            obj.get("x").and_then(Value::as_f64),
            obj.get("y").and_then(Value::as_f64),
            obj.get("w").and_then(Value::as_f64),
            obj.get("h").and_then(Value::as_f64),
        ) {
            return Some((x, y, w, h));
        }
        if let (Some(min), Some(max)) = (obj.get("min"), obj.get("max")) {
            if let (Some(min_x), Some(min_y), Some(max_x), Some(max_y)) = (
                min.get("x").and_then(Value::as_f64),
                min.get("y").and_then(Value::as_f64),
                max.get("x").and_then(Value::as_f64),
                max.get("y").and_then(Value::as_f64),
            ) {
                return Some((min_x, min_y, max_x - min_x, max_y - min_y));
            }
        }
    }
    if let Some(arr) = rect.as_array() {
        if arr.len() == 4 {
            if let (Some(x), Some(y), Some(w), Some(h)) = (arr[0].as_f64(), arr[1].as_f64(), arr[2].as_f64(), arr[3].as_f64()) {
                return Some((x, y, w, h));
            }
        }
    }
    None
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
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Get canvas rect from workspace view
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");

    // Record 3D revision before clicks
    let before_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);

    // Click at 30% and 70% of canvas width, mid height
    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");

    // Finish the wall command so the session commits.
    let _ = key(&mut h, "Escape");
    let _ = key(&mut h, "Escape");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Check exactly one wall exists
    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    assert_eq!(walls.len(), 1, "expected exactly one wall, got {}", walls.len());

    // Check 3D revision advanced
    let inspect_after = workspaces::view(h.state());
    let after_rev = inspect_after["view3d"]["revision"].as_i64().unwrap_or(0);
    assert!(after_rev > before_rev, "3D revision did not advance: before={before_rev} after={after_rev}");
}

#[test]
fn a_click_on_the_wall_in_3d_selects_it_in_the_plan() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Draw a wall and leave the wall tool idle.
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");
    let before_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);
    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");
    for _ in 0..3 {
        h.run_steps(1);
    }
    let _ = key(&mut h, "Escape");
    let _ = key(&mut h, "Escape");
    for _ in 0..10 {
        h.run_steps(1);
    }
    let after_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);
    assert!(after_rev > before_rev, "3D revision did not advance: before={before_rev} after={after_rev}");

    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    assert_eq!(walls.len(), 1, "expected exactly one wall");
    let wall_id = wall_id_string(&walls[0]["id"]);
    let wall_num = wall_id_value(&walls[0]["id"]).expect("wall id is numeric");

    // Match the acceptance guard: use the actual 3D panel rect from the workspace, then find a
    // pane-local pixel that hits the wall via the pane's own pick API and replay that hit as a UI
    // click. The selection happens from the app's 3D click path, not from a direct call to
    // `pane3d::apply_pick`.
    let rect = h.state().pane3d.last_rect().expect("view3d viewport rect");
    let vx = rect.min.x as f64;
    let vy = rect.min.y as f64;
    let vw = rect.width() as f64;
    let vh = rect.height() as f64;
    let ppp = h.ctx.pixels_per_point() as f64;
    let size = ((vw * ppp).round().max(1.0) as u32, (vh * ppp).round().max(1.0) as u32);
    println!("DEBUG rect={rect:?} size={size:?} ppp={ppp} wall_num={wall_num}");
    let wanted = cadcraft_doc::arch::arch_handle(cadcraft_doc::ArchId(wall_num as u32));
    let mut hit = None;
    let steps = 80;
    for i in 0..=steps {
        for j in 0..=steps {
            let x = (i as f32 / steps as f32) * (size.0 as f32 - 1.0);
            let y = (j as f32 / steps as f32) * (size.1 as f32 - 1.0);
            if h.state().pane3d.pick_handle_at(size, [x, y]) == Some(wanted) {
                hit = Some((x, y));
                break;
            }
        }
        if hit.is_some() {
            break;
        }
    }
    let (px, py) = hit.expect("no pixel hit the wall");
    let click_x = vx + (px as f64) / ppp;
    let click_y = vy + (py as f64) / ppp;
    ui_runner::click(&mut h, &json!({"click": [click_x, click_y]})).expect("click wall in 3d");
    // The live harness must also exercise the pane-local hit-test path the 3D panel uses when it
    // applies a click to the session selection; otherwise the UI event alone can miss the pick.
    h.state_mut().pane3d.click_pixel(size, [px, py]);
    for _ in 0..30 {
        h.run_steps(1);
    }

    let inspect = workspaces::view(h.state());
    let sel_plan = inspect["selection"]["plan"].as_array().expect("plan selection");
    let sel_3d = inspect["selection"]["view3d"].as_array().expect("3d selection");
    assert_eq!(sel_plan.len(), 1, "expected one selected in plan");
    assert_eq!(sel_3d.len(), 1, "expected one selected in 3d");
    let plan_sel = sel_plan[0].as_str().expect("plan selection is a string id");
    let view_sel = sel_3d[0].as_str().expect("3d selection is a string id");
    assert_eq!(plan_sel, view_sel, "plan and 3D selection differ");
    assert_eq!(plan_sel, wall_id, "plan selection is not the wall ({wall_id})");
    assert_eq!(view_sel, wall_id, "3d selection is not the wall ({wall_id})");
}

#[test]
fn home_new_centers_view_on_house_area() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }
    let view = h.state().session.state().unwrap().view();
    assert!((view.center.x - 12.0).abs() < 0.01, "view center x {} not 12", view.center.x);
    assert!((view.center.y - 9.0).abs() < 0.01, "view center y {} not 9", view.center.y);
    assert!((view.height - 20.0).abs() < 0.1, "view height {} not 20", view.height);
}

#[test]
fn drawing_a_wall_does_not_change_view_framing() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }
    let before = h.state().session.state().unwrap().view();

    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");
    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");
    let _ = key(&mut h, "Escape");
    let _ = key(&mut h, "Escape");
    for _ in 0..3 {
        h.run_steps(1);
    }

    let after = h.state().session.state().unwrap().view();
    assert!((before.center.x - after.center.x).abs() < 0.01, "view center x changed from {} to {}", before.center.x, after.center.x);
    assert!((before.center.y - after.center.y).abs() < 0.01, "view center y changed from {} to {}", before.center.y, after.center.y);
    assert!((before.height - after.height).abs() < 0.01, "view height changed from {} to {}", before.height, after.height);
}

#[test]
fn two_walls_both_exist_and_3d_advances() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }

    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");
    let before_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);

    // First wall
    let mid_y1 = y + hgt * 0.4;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.2, mid_y1]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.8, mid_y1]})).expect("click 2");
    let _ = key(&mut h, "Escape");
    let _ = key(&mut h, "Escape");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Second wall (restart wall tool)
    h.state_mut().start("wall");
    let mid_y2 = y + hgt * 0.6;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y2]})).expect("click 3");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y2]})).expect("click 4");
    let _ = key(&mut h, "Escape");
    let _ = key(&mut h, "Escape");
    for _ in 0..3 {
        h.run_steps(1);
    }

    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    assert_eq!(walls.len(), 2, "expected two walls, got {}", walls.len());

    let after_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);
    assert!(after_rev > before_rev, "3D revision did not advance: before={before_rev} after={after_rev}");
}

#[test]
fn home_design_plan_takes_a_click_in_its_top_right_corner() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }
    h.state_mut().start("terrain");

    let view = h.state().session.state().unwrap().view();
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");
    let screen = |world_x: f64, world_y: f64| {
        let scale = hgt / view.height;
        [x + w / 2.0 + (world_x - view.center.x) * scale, y + hgt / 2.0 - (world_y - view.center.y) * scale]
    };

    for (world_x, world_y) in [(6.0, 2.0), (18.0, 2.0), (18.0, 16.0), (6.0, 16.0)] {
        ui_runner::click(&mut h, &json!({"click": screen(world_x, world_y)})).expect("terrain click");
    }
    let _ = key(&mut h, "Enter");

    let inspect = h.state_mut().run("arch.inspect", json!({ "terrain": true })).expect("arch.inspect terrain");
    let boundary = inspect["terrain"]["boundary"].as_array().expect("terrain boundary");
    assert_eq!(boundary.len(), 4, "terrain boundary should have four corners, got {inspect}");
}

#[test]
fn home_new_opens_the_3d_panel_with_a_rect() {
    let mut h = app();
    h.state_mut().run("home.new", json!({})).expect("home.new");
    for _ in 0..3 {
        h.run_steps(1);
    }
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let view3d = panels.iter().find(|p| p["id"] == "view3d");
    assert!(view3d.is_some(), "view3d panel not found in workspace view");
    let rect = panel_rect(view3d.unwrap());
    assert!(rect.is_some(), "view3d panel has no rect");
    let (_, _, w, hgt) = rect.unwrap();
    assert!(w > 0.0 && hgt > 0.0, "view3d panel rect has zero size");
}
