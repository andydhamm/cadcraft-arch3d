//! The live back end of the step player ([`cadcraft_ui_egui::replay::live`]) replays a guide
//! section with the same pass and fail, step for step, as the test driver's back end.
//!
//! The "window" here is a kittest harness with a GPU render state that runs frames as the desktop app does: it answers the
//! player's control requests in `logic` and feeds the queued synthetic input into each frame, as
//! `raw_input_hook` does. The player runs on its own thread, exactly as in the app.
//!
//! By default a few sections that lean on labels, scrolls and drags run. `CADCRAFT_LIVE_ONLY=<nn-slug>`
//! runs one section, `CADCRAFT_LIVE_ONLY=all` every section.
#[path = "support/kept_gpu.rs"]
mod kept_gpu;
#[path = "support/ui_runner.rs"]
mod ui_runner;

use cadcraft_ui_egui::replay::{self, live};
use serde_json::{Value, json};
use std::path::Path;

const SECTIONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections");
const DEFAULT: [&str; 3] = ["02-walls", "29-material-library", "30-electrical-plates"];

fn read(name: &str) -> Value {
    let text = std::fs::read_to_string(Path::new(SECTIONS).join(name).join("section.json")).expect("the section");
    serde_json::from_str(&text).expect("JSON")
}

/// The steps both back ends replay: every step but the shots (no pictures without a GPU window).
fn steps_of(section: &Value) -> Vec<Value> {
    section["steps"].as_array().map(|a| a.iter().filter(|s| s.get("shot").is_none()).cloned().collect()).unwrap_or_default()
}

/// The pass or fail of each step on the test driver: refused steps, and each expect scored against
/// the step before it.
fn kittest_verdicts(section: &Value, steps: &[Value]) -> Vec<bool> {
    let runnable: Vec<Value> = steps.iter().filter(|s| s.get("expect").is_none()).cloned().collect();
    let mut script = json!({"size": [1600, 900], "render": false, "steps": runnable});
    for key in ["launch", "measurement"] {
        if let Some(v) = section.get(key) {
            script[key] = v.clone();
        }
    }
    let result = ui_runner::run_script(&script, None).expect("the script runs");
    if std::env::var_os("CADCRAFT_LIVE_DUMP").is_some() {
        for (i, r) in result["steps"].as_array().into_iter().flatten().enumerate() {
            eprintln!("test {i} {}", r.to_string().chars().take(300).collect::<String>());
        }
    }
    let mut results = result["steps"].as_array().cloned().unwrap_or_default().into_iter();
    let mut last: Option<Value> = None;
    steps
        .iter()
        .map(|step| match step.get("expect") {
            Some(expect) => last.as_ref().is_some_and(|r| replay::expect_break(expect, r).is_none()),
            None => {
                let r = results.next().unwrap_or(Value::Null);
                let ok = r["ok"] == true;
                last = Some(r);
                ok
            }
        })
        .collect()
}

/// The pass or fail of each step on the live back end, with the harness as the window.
fn live_verdicts(section: &Value, steps: &[Value]) -> Vec<(bool, String)> {
    let metric = section["measurement"].as_str() != Some("imperial");
    let launch = match section["launch"].as_str() {
        Some("drawing") => ui_runner::Launch::Drawing,
        Some("sample") => ui_runner::Launch::Sample,
        Some("desktop") => ui_runner::Launch::Desktop,
        _ => ui_runner::Launch::None,
    };
    // A GPU (the software one in CI) as a window has: the 3D view then takes clicks itself, where
    // the test driver hands a picture-less pane the pixel a click struck.
    let rs = kept_gpu::render_state(Default::default());
    // A user library of its own, new and empty, as the test driver gives each run (sections copy
    // items into it).
    static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let library =
        std::env::temp_dir().join(format!("cadcraft-live-replay-{}-{}", std::process::id(), RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&library);
    std::fs::create_dir_all(&library).expect("a user library folder");
    let mut h = ui_runner::build_in(None, launch, metric, [1600.0, 900.0], Some(&rs), Some(&library));
    // This window's clock is the harness's, 0.25 s a frame, so the two clicks of a double click,
    // a frame for each event, are further apart than egui's double-click delay; a real window's
    // frames are milliseconds apart. The test driver lengthens the delay the same way.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    let options = live::Options { pace: std::time::Duration::ZERO, frame: std::time::Duration::ZERO, ..live::Options::default() };
    let replay = live::Replay::start(&h.ctx, "test", "", steps.to_vec(), options, |_| {}).expect("the player starts");
    let status = replay.status.clone();
    h.state_mut().replay = Some(replay);
    let mut frames = 0;
    while status.lock().map(|s| s.running).unwrap_or(false) {
        // The batch goes into one frame's input, as `raw_input_hook` puts it into eframe's (the
        // harness's own `event` would give each event a frame of its own).
        let batch = h.state_mut().take_synthetic_batch();
        h.input_mut().events.extend(batch);
        h.run_steps(1);
        frames += 1;
        assert!(frames < 200_000, "the replay never finished");
        // The player thread answers between frames; give it the processor.
        std::thread::yield_now();
    }
    let s = status.lock().expect("status").clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&library);
    if std::env::var_os("CADCRAFT_LIVE_DUMP").is_some() {
        for r in &s.results {
            let res = &r["result"];
            eprintln!(
                "live {} ok={} running={} layout={} history={} err={}",
                r["step"],
                res["ok"],
                res["reply"]["session"]["running"],
                res["reply"]["layout"],
                res["reply"]["session"]["history"].to_string().chars().take(300).collect::<String>(),
                res["error"]
            );
        }
    }
    let mut verdicts = vec![(false, "never played".to_owned()); steps.len()];
    for r in &s.results {
        if let Some(i) = r["step"].as_u64().map(|i| i as usize).filter(|i| *i < steps.len()) {
            verdicts[i] = (r["result"]["ok"] == true, r["result"]["error"].as_str().unwrap_or_default().to_owned());
        }
    }
    verdicts
}

#[test]
fn the_live_player_passes_and_fails_where_the_test_driver_does() {
    let only = std::env::var("CADCRAFT_LIVE_ONLY").ok();
    let names: Vec<String> = match only.as_deref() {
        Some("all") => {
            let mut v: Vec<String> = std::fs::read_dir(SECTIONS)
                .expect("sections")
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                .collect();
            v.sort();
            v
        }
        Some(one) => vec![one.to_owned()],
        None => DEFAULT.iter().map(|s| (*s).to_owned()).collect(),
    };
    let mut differences = Vec::new();
    for name in &names {
        let section = read(name);
        let steps = steps_of(&section);
        let test = kittest_verdicts(&section, &steps);
        let window = live_verdicts(&section, &steps);
        let passed = test.iter().filter(|ok| **ok).count();
        eprintln!(
            "{name}: {passed}/{} steps pass on the test driver, {}/{} live",
            steps.len(),
            window.iter().filter(|(ok, _)| *ok).count(),
            steps.len()
        );
        for (i, (a, (b, why))) in test.iter().zip(&window).enumerate() {
            if a != b {
                differences.push(format!("{name} step {i} {}: test driver {a}, live {b} {why}", steps[i]));
            }
        }
    }
    assert!(differences.is_empty(), "{} step(s) differ:\n{}", differences.len(), differences.join("\n"));
}
