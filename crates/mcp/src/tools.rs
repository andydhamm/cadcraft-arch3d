//! MCP tool definitions and dispatch.

use serde_json::{Value, json};

use crate::backend::Backend;

/// The `tools/list` payload: one definition (name, description, input schema) per MCP tool,
/// including the UI-only tools when `has_ui` says a window is available.
pub fn tool_definitions(has_ui: bool) -> Value {
    let mut tools = vec![
        json!({"name": "command_line", "description": "Type one line at the CADCraft command line, exactly as a user would at an AutoCAD-style prompt. Starts commands by name or alias (LINE, L, CIRCLE, C, PLINE, RECTANG, MOVE, TRIM, OFFSET, ZOOM…) and answers the active prompt: points `x,y`, relative `@dx,dy`, polar `@dist<angle`, distances, keywords (e.g. `c` for Close), empty text = Enter. Spaces act as Enter, so `circle 0,0 5` works in one call. Returns the new prompt and command-line output, and `error` when the line was refused.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}),
        json!({"name": "script", "description": "Run a multi-line script (like an AutoCAD .scr file): one or more inputs per line, blank line = Enter.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}),
        json!({"name": "execute", "description": "Run any command with JSON parameters (no prompts or dialogs). Use list_commands to find ids and parameter docs. Examples: line {points:[[0,0],[10,0]]}, circle {center:[0,0], radius:5}, layer.new {name:\"Walls\", color:\"red\", current:true}, move {handles:[\"10A\"], delta:[5,0]}, zoom {mode:\"extents\"}.",
            "inputSchema": {"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}}),
        json!({"name": "list_commands", "description": "List commands with ids, labels, menu paths, aliases and parameter docs. Optional filter: a substring of the command id, label or an alias.",
            "inputSchema": {"type": "object", "properties": {"filter": {"type": "string"}}}}),
        json!({"name": "inspect_drawing", "description": "Summary of the active drawing, small by default on a large one: entity counts by type, extents, numbers of layers, linetypes, text styles, dimension styles, blocks and layouts, current layer, selection, view, recent undo labels and what reading the file left out. Opt-in: entities:true adds up to limit entities (default 200) with handles and geometry; layers:true, linetypes:true, textStyles:true, dimStyles:true, blocks:true, layouts:true each add that full list.",
            "inputSchema": {"type": "object", "properties": {"entities": {"type": "boolean"}, "layers": {"type": "boolean"}, "linetypes": {"type": "boolean"}, "textStyles": {"type": "boolean"}, "dimStyles": {"type": "boolean"}, "blocks": {"type": "boolean"}, "layouts": {"type": "boolean"}, "limit": {"type": "integer"}}}}),
        json!({"name": "query_entities", "description": "Entities filtered by type (Line, Circle, Polyline…), layer, current selection (selected:true; active space only) and/or a window [[x0,y0],[x1,y1]] (objects whose geometry is inside or crosses it; crossing:false = entirely inside). brief:true returns handle, type, layer and a minimal geometry — a block reference as block/insert/rotation/scale and {TAG: value} attributes (a map by tag: repeated tags keep the last value; a MINSERT adds cols/rows and the spacings), a line as its endpoints, TEXT/MTEXT as insertion point and plain string; other kinds (polylines included, so bulges and widths survive) keep full geometry — much smaller on sheets full of block references. xdata:true adds each entity's extended data {APP: [[code, value], …]}; an application name (or a list of names) keeps only the entities carrying that application's data and shows it. Returns count (all matches), returned (this page) and entities; page with offset and limit (default 500).",
            "inputSchema": {"type": "object", "properties": {"type": {"type": "string"}, "layer": {"type": "string"}, "selected": {"type": "boolean"}, "brief": {"type": "boolean"},
                "window": {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "minItems": 2, "maxItems": 2},
                "crossing": {"type": "boolean"}, "xdata": {"type": ["boolean", "string", "array"], "items": {"type": "string"}},
                "limit": {"type": "integer", "minimum": 0}, "offset": {"type": "integer", "minimum": 0}}}}),
        json!({"name": "render", "description": "Render the active drawing and return it as an image content block. With `view3d` (a 3D still from the current camera) or `final` (the Finalize Render: high-res 3D still, every light shadowed, soft edges, tone-mapped) the request is routed to the RENDER 3D command: `camera` (the name of a saved camera, or an object: {\"kind\":\"orbit\", \"target\", \"azimuth\", \"elevation\", \"distance\"} or {\"kind\":\"full\", \"eye\", \"target\"}) sets the viewpoint, `sun` is `false` (use the site) or {\"date\",\"time\"}, `samplePoints` is an optional list of points [x,y,z] in the house whose light the reply reports, and `path` the saved PNG path (returned as an image when the reply has `path`). Otherwise the 2D PNG (content[0].type is \"image\", not text): fitted to the extents by default, or just the area `window` [[x0,y0],[x1,y1]] (drawing units), e.g. one sheet or one room of a large drawing. With a window and no size the image is 1600 px wide with the window's shape. `background`: \"dark\" (the canvas; the default without a plot style), \"white\" (the default with one, as a plot prints on paper), \"paper\" or \"#rrggbb\"; colour 7 is drawn white on a dark background and black on a light one, as on a plot. `plot_style`: a plot style table, e.g. \"monochrome.ctb\" (every colour black, as most plots) or \"grayscale.ctb\", which make light colours readable on white; \"none\" (or \"\") draws every object with its own properties, also in a layout that shows its own plot styles (without `plot_style` such a layout draws with its table, as on screen). An unknown background or plot style is refused.",
            "inputSchema": {"type": "object", "properties": {"width": {"type": "integer", "minimum": 16}, "height": {"type": "integer", "minimum": 16}, "fit": {"type": "boolean"},
                "window": {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "minItems": 2, "maxItems": 2},
                "background": {"type": "string", "description": "\"dark\" (default without plot_style), \"white\" (default with one), \"paper\" or \"#rrggbb\""},
                "plot_style": {"type": "string", "description": "a plot style table: monochrome.ctb, grayscale.ctb, default.ctb, default.stb, monochrome.stb, or one the drawing holds; \"none\" or \"\" for the objects' own properties"},
                "sun": {"anyOf": [{"const": false}, {"type": "object", "properties": {"date": {"type": "string"}, "time": {"type": "string"}}, "required": ["date", "time"]}]},
                "path": {"type": "string"}}}}),
        json!({"name": "find_text", "description": "Read the drawing's texts: TEXT, MTEXT (formatting removed), block attributes and multileaders, each with its text, insertion point `at`, height, rotation, style, layer and handle. Filter by `contains` (any case; `query` is the same filter: give one, or both only with the same value), `layer`, `tag` and/or `block` (attributes only; wildcards * ? #; comma-separated lists), `layout` (texts whose insertion point is in the model area that layout's viewports show; layer visibility is not checked; model space) and/or `window` [[x0,y0],[x1,y1]] around the insertion points; page with offset and limit (default 200). Use it to find room names, sheet titles and notes without reading all the geometry.",
            "inputSchema": {"type": "object", "properties": {"contains": {"type": "string"}, "query": {"type": "string"}, "layer": {"type": "string"},
                "tag": {"type": "string"}, "block": {"type": "string"}, "layout": {"type": "string"},
                "window": {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "minItems": 2, "maxItems": 2},
                "limit": {"type": "integer", "minimum": 0}, "offset": {"type": "integer", "minimum": 0}}}}),
        json!({"name": "new_drawing", "description": "Create a new drawing (imperial by default, or metric).",
            "inputSchema": {"type": "object", "properties": {"metric": {"type": "boolean"}}}}),
        json!({"name": "open", "description": "Open a DXF or DWG file.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}),
        json!({"name": "save", "description": "Save the drawing (DXF or DWG by extension). A .svg, .png or .pdf path exports instead: the drawing keeps its name and unsaved changes.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}}}),
        json!({"name": "cancel", "description": "Press Escape: cancel the running command (or clear the selection).", "inputSchema": {"type": "object", "properties": {}}}),
        craft_control::agents::folders_tool(),
    ];
    if has_ui {
        tools.push(json!({"name": "screenshot", "description": "Screenshot the CADCraft window (PNG).", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}}}));
        tools.push(json!({"name": "ui_inspect", "description": "UI state: panels, canvas rect, view, cursor and snap, performance.", "inputSchema": {"type": "object", "properties": {}}}));
        tools.push(json!({"name": "ui_click", "description": "Click in the drawing area at world coordinates (or screen with space:\"screen\"). Right button = Enter.", "inputSchema": {"type": "object", "properties": {"x": {"type": "number"}, "y": {"type": "number"}, "space": {"type": "string"}, "button": {"type": "string"}}, "required": ["x", "y"]}}));
    }
    json!({ "tools": tools })
}

/// Encode bytes using standard Base64 with padding.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut encoded = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk.first().copied().unwrap_or(0);
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        let indexes =
            [usize::from(a >> 2), usize::from(((a & 0x03) << 4) | (b >> 4)), usize::from(((b & 0x0f) << 2) | (c >> 6)), usize::from(c & 0x3f)];
        for (i, index) in indexes.iter().enumerate() {
            let padding = (i == 2 && chunk.len() < 2) || (i == 3 && chunk.len() < 3);
            if padding {
                encoded.push('=');
            } else if let Some(byte) = ALPHABET.get(*index) {
                encoded.push(char::from(*byte));
            }
        }
    }
    encoded
}

/// Wrap a JSON value as a successful MCP result containing pretty-printed text.
fn text(v: &Value) -> Value {
    json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default()}]})
}

/// Wrap an error message as an MCP tool error result (`isError`), not a protocol error.
fn err_text(e: &str) -> Value {
    json!({"content": [{"type": "text", "text": e}], "isError": true})
}

/// Whether `v` fits the subset of JSON Schema the tool definitions use: `type`, `items`,
/// `minItems`, `maxItems`, `minimum`, `required`, `const` and `anyOf`.
fn fits(v: &Value, schema: &Value) -> bool {
    // anyOf: the value must fit at least one of the listed subschemas.
    if let Some(alternatives) = schema["anyOf"].as_array() {
        return alternatives.iter().any(|alt| fits(v, alt));
    }
    let typed = match schema["type"].as_str() {
        Some("string") => v.is_string(),
        // JSON Schema integers include numbers such as 2.0.
        Some("integer") => v.as_f64().is_some_and(|f| f.fract() == 0.0),
        Some("number") => v.is_number(),
        Some("boolean") => v.is_boolean(),
        Some("array") => v.is_array(),
        Some("object") => v.is_object(),
        _ => true,
    };
    let len = v.as_array().map(Vec::len);
    // required: for object schemas, every named key must be present.
    let required_ok =
        v.as_object().is_none_or(|o| schema["required"].as_array().into_iter().flatten().all(|r| r.as_str().is_some_and(|k| o.get(k).is_some())));
    let const_ok = schema["const"].is_null() || v == &schema["const"];
    typed
        && required_ok
        && const_ok
        && schema["minimum"].as_f64().is_none_or(|m| v.as_f64().is_none_or(|f| f >= m))
        && schema["minItems"].as_u64().is_none_or(|m| len.is_none_or(|n| n as u64 >= m))
        && schema["maxItems"].as_u64().is_none_or(|m| len.is_none_or(|n| n as u64 <= m))
        && (schema["items"].is_null() || v.as_array().is_none_or(|a| a.iter().all(|i| fits(i, &schema["items"]))))
}

/// Arguments checked against the tool's input schema: an object, required properties present and
/// each given property fitting its schema (`null` counts as not given). `Err` is the
/// invalid-params message.
fn check_args(name: &str, args: &Value) -> Result<Value, String> {
    let defs = tool_definitions(true);
    let schema = defs["tools"].as_array().and_then(|t| t.iter().find(|t| t["name"] == name)).map(|t| t["inputSchema"].clone());
    let Some(schema) = schema else { return Err(format!("unknown tool `{name}`")) };
    let a = match args {
        Value::Null => json!({}),
        Value::Object(_) => args.clone(),
        _ => return Err(format!("`arguments` of `{name}` must be an object")),
    };
    for key in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if a.get(key).is_none_or(Value::is_null) {
            return Err(format!("`{name}` needs `{key}`"));
        }
    }
    for (key, prop) in schema["properties"].as_object().into_iter().flatten() {
        if let Some(v) = a.get(key).filter(|v| !v.is_null())
            && !fits(v, prop)
        {
            return Err(format!("`{key}` of `{name}` must match {prop}"));
        }
    }
    Ok(a)
}

/// Whether a command-catalog entry's id, label or one of its aliases contains `f` (lower case).
fn command_matches(c: &Value, f: &str) -> bool {
    let has = |s: &str| s.to_ascii_lowercase().contains(f);
    ["id", "label"].iter().any(|k| c[*k].as_str().is_some_and(has))
        || c["aliases"].as_array().is_some_and(|a| a.iter().filter_map(Value::as_str).any(has))
}

/// Run a tool. `Err` is a protocol error (unknown tool, or arguments that don't fit its input
/// schema), answered with JSON-RPC invalid params; a failing tool is an `isError` result.
pub fn call_tool(b: &mut dyn Backend, name: &str, args: &Value) -> Result<Value, String> {
    let a = check_args(name, args)?;
    let r = match name {
        "command_line" => b.call("cmdline.input", a),
        "script" => b.call("cmdline.script", a),
        "execute" => b.call(
            "engine.execute",
            json!({"command": a.get("command").cloned().unwrap_or(Value::Null), "params": a.get("params").cloned().unwrap_or(json!({}))}),
        ),
        "list_commands" => b.call("engine.commands", json!({})).map(|v| {
            let f = a.get("filter").and_then(Value::as_str).map(str::to_ascii_lowercase);
            match (v, f) {
                (Value::Array(items), Some(f)) => Value::Array(items.into_iter().filter(|c| command_matches(c, &f)).collect()),
                (v, _) => v,
            }
        }),
        "inspect_drawing" => b.call("drawing.inspect", a),
        "query_entities" => b.call("engine.execute", json!({"command": "entities", "params": a})),
        "find_text" => b.call("engine.execute", json!({"command": "texts", "params": a})),
        "new_drawing" => b.call("engine.execute", json!({"command": "new", "params": a})),
        "open" => b.call("app.open", a),
        "save" => b.call("app.save", a),
        "cancel" => b.call("cmdline.key", json!({"key": "escape"})),
        craft_control::agents::FOLDERS_TOOL => b.agent_folders(),
        "screenshot" => b.call("ui.screenshot", a),
        "ui_inspect" => b.call("ui.inspect", json!({})),
        "ui_click" => b.call("ui.pointer", a),
        "render" => {
            let wants_3d = a.get("final").and_then(Value::as_bool).unwrap_or(false) || a.get("view3d").and_then(Value::as_bool).unwrap_or(false);
            if !wants_3d {
                // Plain 2D render, unchanged.
                return Ok(match b.call("ui.render", a) {
                    Ok(v) => match v.get("pngBase64").and_then(Value::as_str) {
                        Some(data) => json!({"content": [{"type": "image", "data": data, "mimeType": "image/png"}]}),
                        None => text(&v),
                    },
                    Err(e) => err_text(&e),
                });
            }
            // 3D: route to the engine `render` command, the same path `execute` uses;
            // `final` and `path` are the command's own params, the 2D render's are not.
            let params = params_3d(&a);
            return Ok(match b.call("engine.execute", json!({"command": "render", "params": params})) {
                Ok(v) => match v.get("path").and_then(Value::as_str) {
                    Some(path) => match std::fs::read(path) {
                        Ok(bytes) => json!({"content": [{"type": "image", "data": base64_encode(&bytes), "mimeType": "image/png"}]}),
                        Err(_) => text(&v),
                    },
                    None => text(&v),
                },
                Err(e) => err_text(&e),
            });
        }
        other => return Err(format!("unknown tool `{other}`")),
    };
    Ok(match r {
        Ok(v) => text(&v),
        Err(e) => err_text(&e),
    })
}

/// The 3D `render` command's parameters out of the tool's: it refuses what only this tool or the 2D render takes.
/// `width` and `height` are its `size`.
fn params_3d(a: &Value) -> Value {
    let mut map = a.as_object().cloned().unwrap_or_default();
    for name in ["view3d", "fit", "window", "background", "plot_style"] {
        map.remove(name);
    }
    // One of the two alone stays and is refused: there is no size to make of it.
    if map.contains_key("width") && map.contains_key("height") {
        let (w, h) = (map.remove("width"), map.remove("height"));
        map.entry("size").or_insert_with(|| json!([w, h]));
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Probe {
        calls: Vec<(String, Value)>,
    }

    impl Backend for Probe {
        fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
            self.calls.push((method.to_string(), params));
            Ok(json!({"ok": true}))
        }

        fn has_ui(&self) -> bool {
            true
        }

        fn describe(&self) -> String {
            "probe".into()
        }

        fn agent_folders(&mut self) -> Result<Value, String> {
            Ok(json!({}))
        }
    }

    #[test]
    fn mcp_render_final_goes_to_the_render_command() {
        let mut probe = Probe::default();
        let r = call_tool(&mut probe, "render", &json!({"final": true, "width": 64, "height": 32}));
        assert!(r.is_ok(), "3D final render should dispatch cleanly: {r:?}");
        assert_eq!(probe.calls.len(), 1, "render dispatches to one backend method");
        assert_eq!(probe.calls[0].0, "engine.execute");
        assert_eq!(probe.calls[0].1["command"], "render");
        assert_eq!(probe.calls[0].1["params"]["final"], true);
    }

    #[test]
    fn mcp_render_without_final_is_still_2d() {
        let mut probe = Probe::default();
        let r = call_tool(&mut probe, "render", &json!({"width": 64, "height": 32, "window": [[0.0, 0.0], [1.0, 1.0]]}));
        assert!(r.is_ok(), "2D render should keep the UI render path: {r:?}");
        assert_eq!(probe.calls.len(), 1, "2D render keeps one backend call");
        assert_eq!(probe.calls[0].0, "ui.render");
        assert_eq!(probe.calls[0].1["window"][0][0], 0.0);
        assert_eq!(probe.calls[0].1["window"][1][1], 1.0);
    }

    #[test]
    fn mcp_render_view3d_routes_to_engine_render_too() {
        let mut probe = Probe::default();
        let r = call_tool(&mut probe, "render", &json!({"view3d": true, "camera": {"kind": "orbit"}}));
        assert!(r.is_ok(), "3D view render should dispatch to the render command: {r:?}");
        assert_eq!(probe.calls.len(), 1, "view3d also routes through the engine");
        assert_eq!(probe.calls[0].0, "engine.execute");
        assert_eq!(probe.calls[0].1["command"], "render");
        assert_eq!(probe.calls[0].1["params"]["camera"]["kind"], "orbit");
        assert!(probe.calls[0].1["params"].get("view3d").is_none());
    }

    /// The 3D command refuses a name it does not know, so it gets none of the 2D render's.
    #[test]
    fn a_3d_render_hands_on_only_what_the_command_takes() {
        let mut probe = Probe::default();
        let every = json!({
            "view3d": true, "fit": true, "window": [[0, 0], [1, 1]], "background": "white", "plot_style": "none",
            "width": 64, "height": 32, "path": "a.png", "sun": false,
        });
        assert!(call_tool(&mut probe, "render", &every).is_ok());
        assert_eq!(probe.calls[0].1["params"], json!({"size": [64, 32], "path": "a.png", "sun": false}));
        let known = cadcraft_engine::cmd::unknown_params("render", &probe.calls[0].1["params"]);
        assert!(known.is_empty(), "{known:?}");
        // A width alone makes no size: it goes on, and the command refuses it.
        assert!(call_tool(&mut probe, "render", &json!({"view3d": true, "width": 64})).is_ok());
        assert_eq!(probe.calls[1].1["params"], json!({"width": 64}));
    }

    /// The text of the tool names what the command takes and gives.
    #[test]
    fn the_text_of_render_has_the_names_of_the_command() {
        let tools = tool_definitions(false);
        let text = tools["tools"].as_array().unwrap().iter().find(|t| t["name"] == "render").unwrap()["description"].as_str().unwrap();
        for name in ["samplePoints", "path", "kind"] {
            assert!(text.contains(name), "{name}");
        }
        assert!(!text.contains("`out`") && !text.contains("`samples`"));
    }

    #[test]
    fn mcp_render_sun_string_rejected() {
        let r = check_args("render", &json!({"sun": "hello"}));
        assert!(r.is_err(), "sun: \"hello\" should be rejected: {r:?}");
    }

    #[test]
    fn mcp_render_sun_true_rejected() {
        let r = check_args("render", &json!({"sun": true}));
        assert!(r.is_err(), "sun: true should be rejected: {r:?}");
    }

    #[test]
    fn mcp_render_sun_false_accepted() {
        let r = check_args("render", &json!({"sun": false}));
        assert!(r.is_ok(), "sun: false should be accepted: {r:?}");
    }

    #[test]
    fn mcp_render_sun_object_accepted() {
        let r = check_args("render", &json!({"sun": {"date": "2026-06-21", "time": "solar-noon"}}));
        assert!(r.is_ok(), "sun object should be accepted: {r:?}");
    }

    #[test]
    fn mcp_render_sun_object_missing_time_rejected() {
        let r = check_args("render", &json!({"sun": {"date": "2026-06-21"}}));
        assert!(r.is_err(), "sun object missing time should be rejected: {r:?}");
    }
}
