//! `ui.scroll`, `ui.input` and `ui.wait`: wheel and raw input through the control channel, and a
//! reply that waits for the frames that handle it.

use cadcraft_engine::Session;
use cadcraft_ui_egui::control::{ControlRequest, Outcome, PendingReply, handle};
use cadcraft_ui_egui::{CadApp, Services, a11y_tree};
use egui_kittest::Harness;
use serde_json::{Value, json};

type App = Harness<'static, CadApp>;

fn harness() -> App {
    let mut app = CadApp::new(Session::empty(), Services::default());
    app.start_first_run();
    let mut h = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(egui::vec2(1600.0, 900.0))
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
    a11y_tree::want(&h.ctx, true);
    let _ = h.state_mut().run("home.new", json!({}));
    frames(&mut h, 4);
    h
}

/// One frame as the desktop app runs it: the app's synthetic batch goes into the frame's input.
fn frame(h: &mut App) {
    let batch = h.state_mut().take_synthetic_batch();
    h.input_mut().events.extend(batch);
    h.run_steps(1);
}

fn frames(h: &mut App, n: usize) {
    for _ in 0..n {
        frame(h);
    }
}

fn send(h: &mut App, method: &str, params: Value) -> (Option<Value>, PendingReply) {
    let ctx = h.ctx.clone();
    let (req, pending) = ControlRequest::new(method, params);
    let done = match handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(v) => Some(v),
        Outcome::Screenshot { .. } | Outcome::Deferred => None,
    };
    (done, pending)
}

fn call(h: &mut App, method: &str, params: Value) -> Value {
    send(h, method, params).0.unwrap_or(Value::Null)
}

/// The top of the first widget labelled `label` in the Tool Sets panel's column (scrolled out of
/// view or not).
fn top_in_tool_sets(h: &mut App, label: &str) -> Option<f32> {
    let [x, _] = tool_sets_centre(h);
    let r = call(h, "ui.elements", json!({"label": label}));
    let rects: Vec<[f64; 4]> = r["result"]
        .as_array()?
        .iter()
        .filter_map(|e| Some([e["rect"][0].as_f64()?, e["rect"][1].as_f64()?, e["rect"][2].as_f64()?, e["rect"][3].as_f64()?]))
        .collect();
    rects.iter().find(|r| (r[0]..r[0] + r[2]).contains(&x) || (r[0] - 100.0..r[0] + 100.0).contains(&x)).map(|r| r[1] as f32)
}

fn tool_sets_centre(h: &mut App) -> [f64; 2] {
    let seen = call(h, "ui.inspect", json!({}));
    let panels = seen["result"]["workspaceView"]["panels"].as_array().cloned().unwrap_or_default();
    let rect = panels.iter().find(|p| p["id"] == "toolSets" && p["open"] == true).map(|p| p["rect"].clone()).expect("Tool Sets is open");
    let n = |i: usize| rect[i].as_f64().unwrap_or_default();
    [n(0) + n(2) / 2.0, n(1) + n(3) / 2.0]
}

#[test]
fn a_wait_answers_only_after_its_input_and_frames() {
    let mut h = harness();
    call(&mut h, "ui.input", json!({"events": [{"move": [400, 300]}, {"move": [420, 300]}, {"move": [440, 300]}]}));
    let (done, pending) = send(&mut h, "ui.wait", json!({"frames": 2}));
    assert!(done.is_none(), "a wait is answered later");
    // Three pointer events take a frame each; the wait is not answered while any is queued.
    let mut reply = None;
    for _ in 0..12 {
        let queued = !h.state().synthetic.is_empty();
        frame(&mut h);
        if let Some(r) = pending.try_reply() {
            assert!(!queued || h.state().synthetic.is_empty(), "answered with input still queued");
            reply = Some(r);
            break;
        }
    }
    let reply = reply.expect("answered after its frames");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(reply["result"]["waited"].as_u64().is_some_and(|n| n >= 2), "two frames passed after the input: {reply}");
    let at = h.ctx.input(|i| i.pointer.latest_pos());
    assert_eq!(at, Some(egui::pos2(440.0, 300.0)), "every move went in");
}

#[test]
fn a_wheel_over_the_tool_sets_scrolls_their_list() {
    let mut h = harness();
    // A tool far down the list: the guide scrolls to it.
    let label = "Material Painter";
    let before = top_in_tool_sets(&mut h, label).expect("the tool is in the tree");
    let [x, y] = tool_sets_centre(&mut h);
    let r = call(&mut h, "ui.scroll", json!({"x": x, "y": y, "lines": -6}));
    assert_eq!(r["ok"], true, "{r}");
    frames(&mut h, 4);
    let after = top_in_tool_sets(&mut h, label).expect("still in the tree");
    assert!(after < before, "the list moved up: {before} -> {after}");
}

#[test]
fn malformed_input_is_refused_and_queues_nothing() {
    let mut h = harness();
    for bad in [
        json!({"events": [{"move": [1, 2]}, {"teleport": [1, 2]}]}),
        json!({"events": [{"key": "Enter"}]}),
        json!({"events": [{"press": [1.0, "x"]}]}),
        json!({"events": "move"}),
    ] {
        let r = call(&mut h, "ui.input", bad.clone());
        assert_eq!(r["ok"], false, "{bad} -> {r}");
    }
    assert!(h.state().synthetic.is_empty(), "nothing was queued");
    for bad in [json!({"x": 1, "y": 2}), json!({"x": 1, "y": 2, "lines": 1, "dy": 3}), json!({"lines": 1})] {
        assert_eq!(call(&mut h, "ui.scroll", bad.clone())["ok"], false, "{bad}");
    }
    assert_eq!(call(&mut h, "ui.wait", json!({"frames": 601}))["ok"], false);
}
