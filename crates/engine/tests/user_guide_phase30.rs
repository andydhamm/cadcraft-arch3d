//! The phase-30 MCP example (`docs/arch3d/mcp-examples/phase-30-catalogs.json`) replays through
//! `Session::execute` without a failing step.

use std::fs;
use std::path::Path;

use cadcraft_engine::Session;
use serde_json::Value;

/// The user-catalog commands the guide's sections show run in order against a scratch user folder.
#[test]
fn phase_30_guide_user_catalog_commands_run() {
    let dir = std::env::temp_dir().join(format!("cadcraft-guide-p30-{}", std::process::id()));
    let mut s = Session::new();
    s.library = cadcraft_engine::library::Library::with_user_dir(Some(dir.clone()));
    let steps: [(&str, Value); 29] = [
        ("wall", serde_json::json!({"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true})),
        ("material.new", serde_json::json!({"name": "Slate Grey", "class": "stone", "colour": "#405060", "roughness": 0.4})),
        (
            "material.new",
            serde_json::json!({"name": "Hall Tile", "class": "tile", "pattern": {"shape": "square", "layout": "brick", "tile": [0.2, 0.1], "colours": ["#aa0000", "#00aa00"], "grout": {"width": 0.01, "colour": "#cccccc"}}}),
        ),
        ("paint.material", serde_json::json!({"material": "user:slate-grey", "target": "wall/w0/left", "scope": "component"})),
        ("library.copy", serde_json::json!({"item": "device:duplex"})),
        ("library.edit", serde_json::json!({"item": "user:device-duplex", "device": {"style": "decorator", "gangs": 2}})),
        ("library.copy", serde_json::json!({"item": "hardware:pull-bar-96"})),
        ("library.edit", serde_json::json!({"item": "user:hardware-pull-bar-96", "name": "Brass pull", "hardware": {"finish": "brass"}})),
        ("arch.inspect", serde_json::json!({"materials": true})),
        ("door", serde_json::json!({"wall": "w0", "offset": 3.0, "hardware": "hardware:door-lever-entry"})),
        ("door", serde_json::json!({"wall": "w2", "offset": 2.0})),
        ("opening.edit", serde_json::json!({"id": "o1", "hardware": {"handle": "knob", "function": "privacy", "finish": "black"}})),
        (
            "cabinet",
            serde_json::json!({"kind": "base", "wall": "w1", "offset": 1.0, "width": 0.6, "pull": "hardware:pull-bar-96", "hinge": "hardware:hinge-concealed", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass"}),
        ),
        ("fixture", serde_json::json!({"kind": "water-heater-tankless", "at": [2.0, 3.0]})),
        ("fixture", serde_json::json!({"kind": "heat-pump", "at": [4.0, 3.0]})),
        ("schedule", serde_json::json!({"kind": "fixture"})),
        ("outlet", serde_json::json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "style": "decorator", "gangs": 2})),
        ("outlet", serde_json::json!({"kind": "combo", "wall": "w0", "offset": 2.5, "side": "left", "ports": ["data", "hdmi"]})),
        ("switch", serde_json::json!({"kind": "dimmer", "wall": "w0", "offset": 3.5, "side": "left", "style": "decorator"})),
        ("paint.material", serde_json::json!({"material": "brick", "target": "electrical/el0", "scope": "component"})),
        ("paint.material", serde_json::json!({"material": "glass", "target": "wall/w1/left", "scope": "component"})),
        ("schedule", serde_json::json!({"kind": "electrical", "at": [8, 0]})),
        ("arch.inspect", serde_json::json!({"electrical": true})),
        ("fixture", serde_json::json!({"kind": "furnace", "at": [3.0, 1.0]})),
        (
            "cabinet",
            serde_json::json!({"kind": "base", "wall": "w2", "offset": 1.0, "width": 0.6, "pull": "hardware:pull-bar-96", "hinge": "hardware:hinge-concealed", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass"}),
        ),
        (
            "door",
            serde_json::json!({"wall": "w1", "offset": 2.0, "width": 0.9, "hardware": {"handle": "lever", "function": "entry", "deadbolt": true, "hinges": 3, "finish": "satin-nickel"}}),
        ),
        ("schedule", serde_json::json!({"kind": "door", "at": [8, 0]})),
        ("library.copy", serde_json::json!({"item": "lightfixture:Pendant"})),
        ("library.edit", serde_json::json!({"item": "user:lightfixture-pendant", "light": {"lumens": 900, "kelvin": 2700}})),
    ];
    for (command, params) in &steps {
        if let Err(error) = s.execute(command, params) {
            panic!("step `{command}` failed: {error:?}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Every `execute` call in the example runs, in order, and none is refused.
#[test]
fn phase_30_mcp_example_replays_without_error() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/mcp-examples/phase-30-catalogs.json");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => panic!("failed to read {}: {error}", path.display()),
    };
    let mut session = Session::new();
    let mut executed = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let request: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(error) => panic!("bad JSON line `{line}`: {error}"),
        };
        let args = &request["params"]["arguments"];
        if request["params"]["name"] != "execute" {
            continue;
        }
        let Some(command) = args["command"].as_str() else { panic!("step without a command: {line}") };
        if let Err(error) = session.execute(command, &args["params"]) {
            panic!("step `{command}` failed: {error:?}\n{line}");
        }
        executed += 1;
    }
    assert!(executed >= 10, "the example should run its commands, ran {executed}");
}
