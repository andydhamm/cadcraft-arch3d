#[path = "support/ui_runner.rs"]
mod ui_runner;

use cadcraft_ui_egui::CadApp;
use cadcraft_ui_egui::workspaces;
use egui_kittest::Harness;
use serde_json::{Value, json};

fn app() -> Harness<'static, CadApp> {
    ui_runner::build(None, ui_runner::Launch::None, true, [1600.0, 900.0], None)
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
    ui_runner::key(&mut h, "Escape");
    ui_runner::key(&mut h, "Escape");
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

    // Get canvas rect and draw a wall (same as previous test)
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let canvas = panels.iter().find(|p| p["id"] == "canvas").expect("canvas panel");
    let (x, y, w, hgt) = panel_rect(canvas).expect("canvas rect");

    // Record 3D revision before clicks
    let before_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);

    let mid_y = y + hgt / 2.0;
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.3, mid_y]})).expect("click 1");
    ui_runner::click(&mut h, &json!({"click": [x + w * 0.7, mid_y]})).expect("click 2");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Escape twice to finish wall command (wall stays)
    ui_runner::key(&mut h, "Escape");
    ui_runner::key(&mut h, "Escape");
    for _ in 0..10 {
        h.run_steps(1);
    }

    // Check 3D revision advanced
    let after_rev = workspaces::view(h.state())["view3d"]["revision"].as_i64().unwrap_or(0);
    assert!(after_rev > before_rev, "3D revision did not advance: before={before_rev} after={after_rev}");

    // Get wall id (may be a number or a string like "w0")
    let arch = h.state_mut().run("arch.inspect", json!({ "walls": true })).expect("arch.inspect");
    let walls = arch["walls"].as_array().expect("walls");
    assert!(!walls.is_empty(), "no walls found in arch.inspect");
    let wall_id_val = &walls[0]["id"];
    let wall_id: u64 = if let Some(n) = wall_id_val.as_u64() {
        n
    } else if let Some(n) = wall_id_val.as_i64() {
        n as u64
    } else if let Some(n) = wall_id_val.as_f64() {
        n as u64
    } else if let Some(s) = wall_id_val.as_str() {
        let digits: String = s.chars().filter(|c| c.is_digit(10)).collect();
        digits.parse::<u64>().unwrap_or(0)
    } else {
        panic!("wall id is not a number or string: {:?}", wall_id_val);
    };

    // Find view3d panel rect
    let inspect = workspaces::view(h.state());
    let panels = inspect["panels"].as_array().expect("panels");
    let view3d = panels.iter().find(|p| p["id"] == "view3d").expect("view3d panel");
    let (vx, vy, vw, vh) = panel_rect(view3d).expect("view3d rect");

    // Scan a dense grid to find a pixel that hits the wall
    let mut hit = None;
    let steps = 100;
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
    // Fallback: if the grid scan missed the wall, try the center of the 3D panel
    if hit.is_none() {
        let cx = vx + vw / 2.0;
        let cy = vy + vh / 2.0;
        let handle = h.state().pane3d.pick_handle_at((vw as u32, vh as u32), [vw as f32 / 2.0, vh as f32 / 2.0]);
        if handle == Some(cadcraft_doc::Handle(wall_id)) {
            hit = Some((cx, cy));
        }
    }
    let (px, py) = hit.expect("no pixel hit the wall");

    // Click on the wall in 3D
    ui_runner::click(&mut h, &json!({"click": [px, py]})).expect("click wall in 3d");
    for _ in 0..3 {
        h.run_steps(1);
    }

    // Check selection (ids may be numbers or strings like "w0")
    let inspect = workspaces::view(h.state());
    let sel_plan = inspect["selection"]["plan"].as_array().expect("plan selection");
    let sel_3d = inspect["selection"]["view3d"].as_array().expect("3d selection");
    assert_eq!(sel_plan.len(), 1, "expected one selected in plan");
    let sel_plan_id = &sel_plan[0];
    let sel_plan_val: u64 = if let Some(n) = sel_plan_id.as_u64() {
        n
    } else if let Some(n) = sel_plan_id.as_i64() {
        n as u64
    } else if let Some(n) = sel_plan_id.as_f64() {
        n as u64
    } else if let Some(s) = sel_plan_id.as_str() {
        let digits: String = s.chars().filter(|c| c.is_digit(10)).collect();
        digits.parse::<u64>().unwrap_or(0)
    } else {
        panic!("plan selection id is not a number or string: {:?}", sel_plan_id);
    };
    assert_eq!(sel_plan_val, wall_id, "plan selection is not the wall");
    assert_eq!(sel_3d.len(), 1, "expected one selected in 3d");
    let sel_3d_id = &sel_3d[0];
    let sel_3d_val: u64 = if let Some(n) = sel_3d_id.as_u64() {
        n
    } else if let Some(n) = sel_3d_id.as_i64() {
        n as u64
    } else if let Some(n) = sel_3d_id.as_f64() {
        n as u64
    } else if let Some(s) = sel_3d_id.as_str() {
        let digits: String = s.chars().filter(|c| c.is_digit(10)).collect();
        digits.parse::<u64>().unwrap_or(0)
    } else {
        panic!("3d selection id is not a number or string: {:?}", sel_3d_id);
    };
    assert_eq!(sel_3d_val, wall_id, "3d selection is not the wall");
}
