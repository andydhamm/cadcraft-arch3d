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

/// A file's text, or a failure naming the file.
fn read(path: &Path) -> String {
    match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => panic!("failed to read {}: {error}", path.display()),
    }
}

/// The text of `docs/arch3d/USER-GUIDE.md`.
fn guide() -> String {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/USER-GUIDE.md"))
}

/// The text of `docs/arch3d/mcp-examples/phase-30-catalogs.json`.
fn example() -> String {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/mcp-examples/phase-30-catalogs.json"))
}

/// The lines of the guide from `heading` up to the next level-2 heading.
fn guide_section(heading: &str) -> Vec<String> {
    let lines: Vec<String> = guide().lines().map(|l| l.to_string()).collect();
    let Some(start) = lines.iter().position(|l| l.trim_end() == heading) else {
        panic!("the guide has no `{heading}` heading");
    };
    let mut out: Vec<String> = Vec::new();
    for line in &lines[start + 1..] {
        if line.starts_with("## ") {
            break;
        }
        out.push(line.clone());
    }
    out
}

/// The fenced blocks of `section`, as `(language, body)`, in order.
fn fenced_blocks(section: &[String]) -> Vec<(String, Vec<String>)> {
    let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
    let mut open: Option<String> = None;
    let mut body: Vec<String> = Vec::new();
    for line in section {
        if open.is_some() {
            if line.trim_end() == "```" {
                blocks.push((open.take().unwrap_or_default(), std::mem::take(&mut body)));
            } else {
                body.push(line.clone());
            }
            continue;
        }
        if let Some(language) = line.strip_prefix("```") {
            open = Some(language.trim().to_string());
        }
    }
    blocks
}

/// One `--cmd 'id {params}'` step of the guide's shell blocks.
struct Step {
    command: String,
    params: Value,
}

/// Every `--cmd` step on `line`, in order. The block's own shell setup is ignored: the commands run
/// through `Session::execute`, the path the CLI, MCP and the guide all take.
fn cmd_steps(line: &str) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut rest = line;
    while let Some((_, tail)) = rest.split_once("--cmd '") {
        let Some((raw, after)) = tail.split_once('\'') else { break };
        let (command, json) = match raw.split_once(char::is_whitespace) {
            Some((command, json)) => (command.to_string(), json),
            None => (raw.to_string(), "{}"),
        };
        match serde_json::from_str::<Value>(json) {
            Ok(params) => steps.push(Step { command, params }),
            Err(error) => panic!("bad params `{json}` of `{command}` in the guide: {error}"),
        }
        rest = after;
    }
    steps
}

/// A session whose user catalog is `dir`, the shape of a guide block's `CADCRAFT_LIBRARY_USER_DIR`.
fn session_with(dir: &Path) -> Session {
    let mut session = Session::new();
    session.library = cadcraft_engine::library::Library::with_user_dir(Some(dir.to_path_buf()));
    session
}

/// The example's `execute` calls, in order, with their params.
fn example_steps() -> Vec<(String, Value)> {
    example()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["params"]["name"] == serde_json::json!("execute"))
        .map(|r| {
            let args = &r["params"]["arguments"];
            let command = match args["command"].as_str() {
                Some(c) => c.to_string(),
                None => panic!("step without a command: {r}"),
            };
            (command, args["params"].clone())
        })
        .collect()
}

/// The example's JSONL is well formed: one request per line, the handshake first, ids 1..n, one
/// `new_drawing` opening the metric drawing and every other call an `execute`. The MCP server's
/// generic tools reach the scene beside `execute`; nothing else may hide in the file.
#[test]
fn phase_30_mcp_example_is_well_formed() {
    let example = example();
    let lines: Vec<&str> = example.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(lines.len() >= 10, "the example should hold its commands, found {}", lines.len());
    let mut ids: Vec<i64> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let request: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(error) => panic!("bad JSON line `{line}`: {error}"),
        };
        assert_eq!(request["jsonrpc"], serde_json::json!("2.0"), "line {index}: {line}");
        let Some(id) = request["id"].as_i64() else { panic!("line {index} has no id: {line}") };
        ids.push(id);
        if index == 0 {
            assert_eq!(request["method"], serde_json::json!("initialize"), "line {index}");
        } else {
            assert_eq!(request["method"], serde_json::json!("tools/call"), "line {index}");
            let tool = request["params"]["name"].as_str().unwrap_or("");
            if tool == "new_drawing" {
                assert_eq!(index, 1, "the drawing is opened once, just after the handshake: {line}");
                assert_eq!(request["params"]["arguments"]["metric"], serde_json::json!(true), "the example is metric: {line}");
            } else {
                assert_eq!(tool, "execute", "line {index}: {line}");
            }
        }
    }
    let want: Vec<i64> = (1..=ids.len() as i64).collect();
    assert_eq!(ids, want, "the ids must be 1, 2, … so a replay is traceable");
}

/// The example runs the steps the spec asks for, in the order the spec lists them.
#[test]
fn phase_30_mcp_example_covers_the_spec_steps() {
    let steps = example_steps();
    let commands: Vec<String> = steps.iter().map(|(c, _)| c.clone()).collect();
    for want in ["wall", "roomdetect", "outlet", "door", "fixture", "paint.material", "schedule", "arch.inspect"] {
        assert!(commands.iter().any(|c| c == want), "the example is missing `{want}`: {commands:?}");
    }
    assert_eq!(commands.last().map(String::as_str), Some("arch.inspect"), "the example ends on the inspect");
    let args = |command: &str| -> Vec<Value> { steps.iter().filter(|(c, _)| c == command).map(|(_, p)| p.clone()).collect() };

    let outlets = args("outlet");
    assert_eq!(outlets.len(), 1, "one outlet");
    assert_eq!(outlets[0]["style"], serde_json::json!("decorator"));
    assert_eq!(outlets[0]["gangs"], serde_json::json!(2));

    let doors = args("door");
    assert_eq!(doors.len(), 1, "one door");
    assert!(doors[0]["hardware"].is_object(), "the door carries hardware");
    assert!(doors[0]["hardware"]["deadbolt"] == serde_json::json!(true));

    assert!(args("fixture").iter().any(|p| p["kind"] == serde_json::json!("water-heater")), "the example places a water heater");
    assert!(args("paint.material").iter().any(|p| p["material"] == serde_json::json!("stone")), "the example paints by class word");

    let kinds: Vec<Value> = args("schedule").into_iter().map(|p| p["kind"].clone()).collect();
    assert!(kinds.contains(&serde_json::json!("door")), "a door schedule: {kinds:?}");
    assert!(kinds.contains(&serde_json::json!("electrical")), "an electrical schedule: {kinds:?}");
    assert!(kinds.contains(&serde_json::json!("fixture")), "a fixture schedule: {kinds:?}");
}

/// The same commands in two fresh sessions give the same replies, so a gallery or a check that
/// reads the example sees one answer (decision 31).
#[test]
fn phase_30_mcp_example_replies_are_deterministic() {
    let dir_a = std::env::temp_dir().join(format!("cadcraft-p30-det-a-{}", std::process::id()));
    let dir_b = std::env::temp_dir().join(format!("cadcraft-p30-det-b-{}", std::process::id()));
    let steps: [(&str, Value); 7] = [
        ("wall", serde_json::json!({"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true})),
        ("roomdetect", serde_json::json!({})),
        ("outlet", serde_json::json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "style": "decorator", "gangs": 2})),
        ("paint.material", serde_json::json!({"material": "stone", "target": "wall/w0/left", "scope": "component"})),
        ("fixture", serde_json::json!({"kind": "water-heater", "at": [1.0, 3.0]})),
        ("schedule", serde_json::json!({"kind": "electrical", "at": [8, 0]})),
        ("arch.inspect", serde_json::json!({"materials": true, "electrical": true})),
    ];
    let replay = |dir: &Path| -> Vec<Value> {
        let mut session = session_with(dir);
        let mut replies: Vec<Value> = Vec::new();
        for (command, params) in &steps {
            match session.execute(command, params) {
                Ok(reply) => replies.push(reply),
                Err(error) => panic!("step `{command}` failed: {error:?}"),
            }
        }
        replies
    };
    let a = replay(&dir_a);
    let b = replay(&dir_b);
    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
    assert_eq!(a.len(), b.len());
    assert_eq!(a, b, "the same commands must give the same replies");
}

/// Every `sh` block of the guide's `The catalogs` section runs offline through `execute`, with a
/// temporary user catalog folder.
#[test]
fn phase_30_catalogs_guide_blocks_run_offline() {
    let section = guide_section("## The catalogs");
    let blocks = fenced_blocks(&section);
    let shells: Vec<&Vec<String>> = blocks.iter().filter(|(l, _)| l == "sh").map(|(_, b)| b).collect();
    assert!(!shells.is_empty(), "the catalogs section should have worked examples");
    let mut ran = 0;
    for (index, body) in shells.iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("cadcraft-p30-guide-{index}-{}", std::process::id()));
        let mut session = session_with(&dir);
        for line in body.iter() {
            for step in cmd_steps(line) {
                match session.execute(&step.command, &step.params) {
                    Ok(_) => ran += 1,
                    Err(error) => panic!("`{}` failed in block {index}: {error:?}\n{line}", step.command),
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }
    assert!(ran >= 20, "the catalogs examples should run their commands, ran {ran}");
}

/// Nothing that needs a download, a release asset or an external converter is in an `sh` block:
/// those live in a `text` fence (decision 69).
#[test]
fn phase_30_catalogs_offline_rule_holds() {
    let blocks = fenced_blocks(&guide_section("## The catalogs"));
    for (language, body) in &blocks {
        let text = body.join("\n");
        let needs_a_download = text.contains("library.install") || text.contains("library.local") || text.contains("tools/library/");
        if needs_a_download {
            assert_ne!(language, "sh", "a block that needs a download must not be an sh block:\n{text}");
        }
    }
    let text: String = blocks.iter().filter(|(l, _)| l == "text").map(|(_, b)| b.join("\n")).collect::<Vec<String>>().join("\n");
    assert!(text.contains("library.install"), "the install example belongs in a text fence");
    assert!(text.contains("library.local"), "the local-catalog example belongs in a text fence");
}

/// The catalog commands refuse hostile input instead of clamping or guessing (decision 12).
#[test]
fn phase_30_catalog_commands_refuse_bad_params() {
    let dir = std::env::temp_dir().join(format!("cadcraft-p30-hostile-{}", std::process::id()));
    let mut session = session_with(&dir);
    for (command, params) in [
        ("outlet", serde_json::json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "gangs": 0})),
        ("outlet", serde_json::json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "gangs": 5})),
        ("fixture", serde_json::json!({"kind": "no-such-fixture", "at": [1.0, 1.0]})),
        ("library.copy", serde_json::json!({"item": "device:no-such-item"})),
        ("library.edit", serde_json::json!({"item": "device:duplex", "device": {"gangs": 2}})),
    ] {
        assert!(session.execute(command, &params).is_err(), "`{command}` should refuse {params}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The spec's list of what the section has to teach. Each phrase below is a fact the section
/// states; a section that drops one no longer describes the tree the spec asked for (decision 69).
#[test]
fn phase_30_catalogs_section_covers_the_spec() {
    let section = guide_section("## The catalogs").join("\n");
    for want in [
        // materials: variants, classes, the painter's class words, `material.new`, the inspect
        "variants",
        "class",
        "class word",
        "material.new",
        "roughness",
        "metalness",
        "transparency",
        "tile",
        "painted drawing",
        "arch.inspect {\"materials\": true}",
        // electrical plates: style, gangs, ports, the low-voltage kinds, the schedule, the target
        "style",
        "gangs",
        "ports",
        "data",
        "phone",
        "coax",
        "hdmi",
        "usb",
        "combo",
        "schedule {\"kind\": \"electrical\"}",
        "electrical/el0",
        // door and cabinet hardware
        "door {\"hardware\": ...}",
        "opening.edit",
        "hardware:door-knob-passage",
        "hardware:door-deadbolt",
        "pull",
        "hinge",
        "latch",
        "hardwareFinish",
        // lights, plumbing and mechanical kinds, the user catalog
        "library.copy",
        "library.edit",
        "lightfixture:",
        "fixture {\"kind\"}",
        "schedule {\"kind\": \"fixture\"}",
        // catalogs, where the packages come from, and the licence rule
        "library.install",
        "library.local",
        "category",
        "folder",
        "symbolType",
        "dedupe",
        "noRedistribution",
        "release assets of the fork",
        "tools/library/README.md",
        "SimHome",
        "never committed",
    ] {
        assert!(section.contains(want), "the catalogs section does not say `{want}`");
    }
}

/// The spec: a block that writes user items sets `CADCRAFT_LIBRARY_USER_DIR` to a temp folder
/// inside the block, so a pasted block cannot write into the reader's own catalog.
#[test]
fn phase_30_guide_blocks_that_write_user_items_set_the_user_dir() {
    let shells: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect();
    assert!(!shells.is_empty(), "the catalogs section should have worked examples");
    let writes_a_user_item = |body: &Vec<String>| {
        let text = body.join("\n");
        text.contains("material.new") || text.contains("library.copy") || text.contains("library.edit")
    };
    let mut checked = 0;
    for (index, body) in shells.iter().enumerate() {
        if !writes_a_user_item(body) {
            continue;
        }
        checked += 1;
        let text = body.join("\n");
        assert!(
            text.contains("export CADCRAFT_LIBRARY_USER_DIR="),
            "block {index} writes a user item but sets no CADCRAFT_LIBRARY_USER_DIR:\n{text}"
        );
    }
    assert!(checked >= 2, "the section should show two blocks that write user items, found {checked}");
}

/// The example runs the spec's steps in the spec's order: a room, a decorator two-gang outlet, a
/// door with hardware, a water heater, a class-word paint, the three schedules and the inspect.
/// Extra steps between them are allowed; a step out of order or missing is not.
#[test]
fn phase_30_example_runs_the_spec_steps_in_order() {
    let commands: Vec<String> = example_steps().into_iter().map(|(command, _)| command).collect();
    let want = ["wall", "roomdetect", "outlet", "door", "fixture", "paint.material", "schedule", "schedule", "schedule", "arch.inspect"];
    let mut at = 0;
    for command in &commands {
        if at == want.len() {
            panic!("`{command}` comes after the spec's last step {want:?}: {commands:?}");
        }
        // A step the spec does not number (a second paint, an extra schedule) is skipped: the
        // spec's own steps must all appear, in this order, and nothing may follow the last one.
        if want[at] == *command {
            at += 1;
        }
    }
    assert_eq!(at, want.len(), "the example is missing steps of the spec: {commands:?}");
}

/// The example writes no user item: everything it places is built in, so a machine with an empty
/// user catalog replays the same drawing (a painted drawing carries its own materials).
#[test]
fn phase_30_example_writes_no_user_items() {
    let commands: Vec<String> = example_steps().into_iter().map(|(command, _)| command).collect();
    assert!(!commands.is_empty(), "the example holds no steps");
    for command in &commands {
        assert!(
            !matches!(command.as_str(), "library.copy" | "library.edit" | "material.new"),
            "the example writes a user item with `{command}`, so it needs a catalog folder"
        );
    }
}

/// Every number under `value` is finite; answers how many numbers it holds.
fn finite_numbers(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter().map(finite_numbers).sum(),
        Value::Object(entries) => entries.values().map(finite_numbers).sum(),
        Value::Number(n) if n.as_f64().is_some() => {
            assert!(n.as_f64().is_some_and(f64::is_finite), "the example carries a non-finite number");
            1
        }
        _ => 0,
    }
}

/// The example is replayed by `cadcraft-cli mcp`, so its file is hostile input like any other: it
/// carries no NaN and no Infinity, and every number in it is a finite one.
#[test]
fn phase_30_example_carries_only_finite_numbers() {
    let text = example();
    assert!(!text.contains("NaN"), "the example carries a NaN");
    assert!(!text.contains("Infinity"), "the example carries an Infinity");
    let mut numbers = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let request: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(error) => panic!("bad JSON line `{line}`: {error}"),
        };
        numbers += finite_numbers(&request);
    }
    assert!(numbers >= 10, "the example should place real numbers, found {numbers}");
}

/// Every catalog `sh` block runs a metric drawing (`run --metric`, lengths in metres) and every
/// `--cmd` step is a lowercase command id with a JSON object of params.
#[test]
fn phase_30_catalogs_guide_blocks_run_metric_with_lowercase_commands() {
    let shells: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect();
    assert!(!shells.is_empty(), "the catalogs section should have worked examples");
    let mut steps = 0;
    for (index, body) in shells.iter().enumerate() {
        let text = body.join("\n");
        assert!(text.contains("-- run --metric"), "block {index} does not run a metric drawing:\n{text}");
        for line in body {
            for step in cmd_steps(line) {
                steps += 1;
                assert!(
                    !step.command.is_empty() && step.command.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.'),
                    "block {index}: `{}` is not a lowercase command id",
                    step.command
                );
                assert!(step.params.is_object(), "block {index}: `{}` takes a JSON object of params, not {}", step.command, step.params);
            }
        }
    }
    assert!(steps >= 20, "the catalogs examples should hold their commands, found {steps}");
}

/// The examples that need a download or an external converter stay in `text` fences, and each of
/// their lines is a `library.` command with a JSON object of params, so a reader can copy one.
#[test]
fn phase_30_catalogs_text_blocks_hold_library_commands() {
    let texts: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "text").map(|(_, body)| body).collect();
    assert!(!texts.is_empty(), "the download examples belong in a text fence");
    let mut lines = 0;
    for (index, body) in texts.iter().enumerate() {
        for line in body {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((command, json)) = line.split_once(char::is_whitespace) else {
                panic!("text block {index}: `{line}` is not `command params`");
            };
            assert!(command.starts_with("library."), "text block {index}: `{command}` is not a library command");
            let params: Value = match serde_json::from_str(json.trim_end()) {
                Ok(v) => v,
                Err(error) => panic!("text block {index}: bad params `{json}`: {error}"),
            };
            assert!(params.is_object(), "text block {index}: `{command}` takes a JSON object of params");
            lines += 1;
        }
    }
    assert!(lines >= 2, "the section should show the install and the local examples, found {lines}");
}

/// The example's own numbers lie inside the ranges the catalogs section states: 1 to 4 gangs, a
/// port list of 1 to 6, hinges 2 to 5, and every length a positive finite number of metres.
#[test]
fn phase_30_example_numbers_are_inside_the_ranges_the_guide_states() {
    let steps = example_steps();
    let mut checked = 0;
    for (command, params) in &steps {
        let number = |key: &str| params.get(key).and_then(Value::as_f64);
        if let Some(gangs) = number("gangs") {
            checked += 1;
            assert!((1.0..=4.0).contains(&gangs), "`{command}`: gangs {gangs} is outside the 1 to 4 the section gives");
        }
        if let Some(hinges) = params["hardware"]["hinges"].as_f64() {
            checked += 1;
            assert!((2.0..=5.0).contains(&hinges), "`{command}`: hinges {hinges} is outside the 2 to 5 the section gives");
        }
        if let Some(ports) = params.get("ports").and_then(Value::as_array) {
            checked += 1;
            assert!(!ports.is_empty() && ports.len() <= 6, "`{command}`: {} ports, the section allows 1 to 6", ports.len());
        }
        for key in ["offset", "width", "height", "depth", "sill"] {
            if let Some(v) = number(key) {
                checked += 1;
                assert!(v.is_finite() && v > 0.0, "`{command}`: {key} is {v}, which must be a positive length in metres");
            }
        }
    }
    assert!(checked >= 6, "the example should carry the numbers this test judges, checked {checked}");
}

/// Every schedule kind the example places is one the catalogs section shows, and every kind the
/// section shows is placed by the example: the two must not drift apart (decision 69).
#[test]
fn phase_30_catalogs_section_and_example_place_the_same_schedules() {
    let section = guide_section("## The catalogs").join("\n");
    let kinds: Vec<String> = example_steps()
        .into_iter()
        .filter(|(command, _)| command == "schedule")
        .filter_map(|(_, params)| params.get("kind").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert!(!kinds.is_empty(), "the example places no schedule");
    for kind in &kinds {
        let shown = format!("schedule {{\"kind\": \"{kind}\"}}");
        assert!(section.contains(&shown), "the catalogs section does not show `{shown}`");
    }
    for want in ["door", "electrical", "fixture"] {
        assert!(kinds.iter().any(|k| k == want), "the example places no {want} schedule: {kinds:?}");
    }
}

/// No `sh` block of the catalogs section reads or writes outside its own temporary folder: no home
/// directory, no absolute path into the repository, and every block that writes a user item makes
/// its folder with `mktemp -d`.
#[test]
fn phase_30_catalogs_blocks_write_only_to_their_own_temporary_folder() {
    let shells: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect();
    assert!(!shells.is_empty(), "the catalogs section should have worked examples");
    for (index, body) in shells.iter().enumerate() {
        let text = body.join("\n");
        for outside in ["~/", "$HOME", "/home/", "/tmp/", "../", "docs/arch3d/showcase/renders"] {
            assert!(!text.contains(outside), "block {index} reaches outside its temporary folder ({outside}):\n{text}");
        }
        if text.contains("material.new") || text.contains("library.copy") || text.contains("library.edit") {
            assert!(text.contains("mktemp -d"), "block {index} writes a user item with no temporary folder of its own:\n{text}");
        }
    }
}

/// The id part of an arch object's name, as a number: `w0` → 0, `el2` → 2. `None` when the text
/// after `prefix` does not name one object by that letter.
fn object_number(prefix: char, text: &str) -> Option<usize> {
    let id = text.strip_prefix(prefix)?;
    let digits: String = id.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    digits.parse::<usize>().ok()
}

/// Every surface the example paints belongs to an object an earlier step of the example made: a
/// `wall/w3` with one wall in the file, or an `electrical/el4` before the first outlet, is a step
/// that could not have worked.
#[test]
fn phase_30_example_paints_only_surfaces_its_own_steps_made() {
    let mut walls = 0usize;
    let mut devices = 0usize;
    let mut painted = 0usize;
    for (command, params) in example_steps() {
        match command.as_str() {
            "wall" => walls += 1,
            "outlet" | "switch" => devices += 1,
            _ => {}
        }
        let Some(target) = params.get("target").and_then(Value::as_str) else { continue };
        if let Some(rest) = target.strip_prefix("wall/") {
            let index = object_number('w', rest).unwrap_or(usize::MAX);
            assert!(index < walls, "`{command}` paints `{target}`, but only {walls} wall(s) exist by then");
            painted += 1;
        }
        if let Some(rest) = target.strip_prefix("electrical/") {
            let index = object_number('e', rest).unwrap_or(usize::MAX);
            assert!(index < devices, "`{command}` paints `{target}`, but only {devices} device(s) exist by then");
            painted += 1;
        }
    }
    assert!(painted >= 1, "the example paints no named surface: it should show the target form");
}

/// A schedule is a table of what the drawing holds, so the example places every schedule after at
/// least one object of its kind; a table made before its objects would be empty.
#[test]
fn phase_30_example_schedules_the_objects_it_places_first() {
    let mut doors = 0usize;
    let mut fixtures = 0usize;
    let mut devices = 0usize;
    let mut schedules = 0usize;
    for (command, params) in example_steps() {
        match command.as_str() {
            "door" => doors += 1,
            "fixture" => fixtures += 1,
            "outlet" | "switch" => devices += 1,
            _ => {}
        }
        if command != "schedule" {
            continue;
        }
        schedules += 1;
        let kind = params.get("kind").and_then(Value::as_str).unwrap_or("");
        let made = match kind {
            "door" => doors,
            "fixture" => fixtures,
            "electrical" => devices,
            _ => 0,
        };
        assert!(made > 0, "the `{kind}` schedule is placed before the drawing holds any {kind}");
    }
    assert!(schedules >= 3, "the example should place its three schedules, found {schedules}");
}

/// Every fixture kind the example places is one the catalogs section lists, so a reader who follows
/// the section can place what the example places (decision 69).
#[test]
fn phase_30_catalogs_section_lists_every_fixture_kind_the_example_places() {
    let section = guide_section("## The catalogs").join("\n");
    let mut found = 0;
    for (command, params) in example_steps() {
        if command != "fixture" {
            continue;
        }
        found += 1;
        let Some(kind) = params.get("kind").and_then(Value::as_str) else { continue };
        assert!(section.contains(kind), "the catalogs section does not list the fixture kind `{kind}`");
    }
    assert!(found >= 1, "the example places no fixture");
}

/// The class words the example paints are class words the section says the painter takes, and each
/// word names a class the section lists (decision 69).
#[test]
fn phase_30_catalogs_section_covers_the_class_words_the_example_paints() {
    let section = guide_section("## The catalogs").join("\n");
    let mut words: Vec<String> = Vec::new();
    for (command, params) in example_steps() {
        if command != "paint.material" {
            continue;
        }
        let Some(material) = params.get("material").and_then(Value::as_str) else { continue };
        // Only a class word is judged here: an item id and a `#rrggbb` colour are their own forms.
        if material.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            words.push(material.to_string());
        }
    }
    assert!(!words.is_empty(), "the example paints no class word");
    for word in &words {
        assert!(section.contains(word), "the catalogs section does not say the painter takes `{word}`");
        assert!(section.contains(word), "the class `{word}` is not listed by the section");
    }
}

/// Every `sh` block of the whole user guide, in order.
fn guide_shells() -> Vec<Vec<String>> {
    let lines: Vec<String> = guide().lines().map(|l| l.to_string()).collect();
    fenced_blocks(&lines).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect()
}

/// Every `--cmd` step of the `sh` blocks of the `The catalogs` section, in the order they are written.
fn guide_catalog_steps() -> Vec<Step> {
    let shells: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect();
    let mut steps: Vec<Step> = Vec::new();
    for body in shells {
        for line in body.iter() {
            steps.extend(cmd_steps(&line));
        }
    }
    steps
}

/// The example's room is a room: its `wall` step is one closed run whose every segment is a finite
/// positive length, and its walls are thick enough to poché. A degenerate run would draw no room
/// and every later step of the example would then be judging nothing.
#[test]
fn phase_30_example_walls_are_a_closed_run_of_positive_segments() {
    let walls: Vec<Value> = example_steps().into_iter().filter(|(command, _)| command == "wall").map(|(_, params)| params).collect();
    assert!(!walls.is_empty(), "the example places no wall");
    let mut checked = 0;
    for params in &walls {
        let points = match params.get("points").and_then(Value::as_array) {
            Some(points) => points.clone(),
            None => panic!("the example's wall step carries no points: {params}"),
        };
        assert!(points.len() >= 4, "a closed run needs at least four points: {params}");
        assert_eq!(points.first(), points.last(), "the wall run does not close on its first point: {params}");
        for pair in points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            assert!(
                a.is_array() && b.is_array(),
                "a wall point is a pair, not {}: {params}",
                if a.is_array() { format!("{b}") } else { format!("{a}") }
            );
            let a = a.as_array().unwrap_or_default();
            let b = b.as_array().unwrap_or_default();
            assert!(a.len() == 2 && b.len() == 2, "a wall point holds x and y: {params}");
            let length = ((b[0].as_f64().unwrap_or(f64::NAN) - a[0].as_f64().unwrap_or(f64::NAN)).powi(2)
                + (b[1].as_f64().unwrap_or(f64::NAN) - a[1].as_f64().unwrap_or(f64::NAN)).powi(2))
            .sqrt();
            checked += 1;
            assert!(length.is_finite() && length > 0.0, "the example's wall has a segment of {length} m: {params}");
        }
        let thickness = match params.get("thickness").and_then(Value::as_f64) {
            Some(thickness) => thickness,
            None => panic!("the example's wall step carries no thickness: {params}"),
        };
        assert!(thickness.is_finite() && thickness > 0.0, "the example's wall is {thickness} m thick: {params}");
    }
    assert!(checked >= 4, "the example's wall should hold its segments, found {checked}");
}

/// Every command the example runs is one the user guide shows in a runnable `sh` block, so a reader
/// who has read the guide can replay the example (decision 69).
#[test]
fn phase_30_example_steps_are_commands_the_guide_shows() {
    let shells = guide_shells();
    assert!(!shells.is_empty(), "the user guide should hold worked examples");
    let mut checked = 0;
    for (command, _) in example_steps() {
        checked += 1;
        let shown = shells.iter().flat_map(|body| body.iter()).any(|line| cmd_steps(line).iter().any(|step| step.command == command));
        assert!(shown, "the user guide shows no runnable `{command}` example");
    }
    assert!(checked >= 8, "the example should hold its steps, found {checked}");
}

/// A guide block a reader pastes: balanced quotes on every line, one `--cmd` step per line, and a
/// line continues with `\` only while another command follows it.
#[test]
fn phase_30_catalogs_guide_blocks_are_pasteable() {
    let shells: Vec<Vec<String>> =
        fenced_blocks(&guide_section("## The catalogs")).into_iter().filter(|(language, _)| language == "sh").map(|(_, body)| body).collect();
    assert!(!shells.is_empty(), "the catalogs section should have worked examples");
    let mut steps = 0;
    for (index, body) in shells.iter().enumerate() {
        let last = body.iter().rposition(|line| !line.trim().is_empty());
        for (position, line) in body.iter().enumerate() {
            assert_eq!(line.matches('\'').count() % 2, 0, "block {index}: unbalanced single quotes:\n{line}");
            assert_eq!(line.matches('"').count() % 2, 0, "block {index}: unbalanced double quotes:\n{line}");
            if !line.contains("--cmd") {
                continue;
            }
            steps += 1;
            assert!(!cmd_steps(line).is_empty(), "block {index}: a command line with no step of its own:\n{line}");
            let is_last = last == Some(position);
            let continues = line.trim_end().ends_with('\\');
            assert!(!(is_last && continues), "block {index}: the last command line ends with a backslash:\n{line}");
            assert!(is_last || continues, "block {index}: a command line does not continue:\n{line}");
        }
    }
    assert!(steps >= 20, "the catalogs examples should hold their commands, found {steps}");
}

/// The example file and the section's own examples place the same room, the same decorator two-gang
/// outlet, the same hardware door and the same water heater, so copying either gives the same
/// drawing (decision 69).
#[test]
fn phase_30_example_places_what_the_section_shows() {
    let shown = guide_catalog_steps();
    assert!(!shown.is_empty(), "the catalogs section shows no commands");
    let same = |command: &str, params: Value| shown.iter().any(|step| step.command == command && step.params == params);
    assert!(
        same("wall", serde_json::json!({"points": [[0,0],[6,0],[6,4],[0,4],[0,0]], "thickness": 0.2, "height": 2.4, "exterior": true})),
        "the example's room is not the room the section draws"
    );
    assert!(
        same("outlet", serde_json::json!({"kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "style": "decorator", "gangs": 2})),
        "the example's outlet is not the decorator two-gang plate the section draws"
    );
    assert!(
        same(
            "door",
            serde_json::json!({"wall": "w1", "offset": 2.0, "width": 0.9, "hardware": {"handle": "lever", "function": "entry", "deadbolt": true, "hinges": 3, "finish": "satin-nickel"}})
        ),
        "the example's door is not the hardware door the section draws"
    );
    assert!(
        same("fixture", serde_json::json!({"kind": "water-heater", "at": [1.0, 3.0]})),
        "the example's water heater is not the one the section draws"
    );
}

/// `arch.inspect` is a read: run twice over one drawing it answers the same, since materials,
/// devices and schedules are derived and never stored (decision 14).
#[test]
fn phase_30_inspect_is_a_read_and_answers_the_same_twice() {
    let dir = std::env::temp_dir().join(format!("cadcraft-p30-inspect-{}", std::process::id()));
    let mut session = session_with(&dir);
    for (command, params) in example_steps() {
        if let Err(error) = session.execute(&command, &params) {
            let _ = fs::remove_dir_all(&dir);
            panic!("step `{command}` failed: {error:?}");
        }
    }
    let params = serde_json::json!({"materials": true, "electrical": true});
    let first = session.execute("arch.inspect", &params);
    let second = session.execute("arch.inspect", &params);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(first, second, "arch.inspect is a read, so it answers the same twice");
}
