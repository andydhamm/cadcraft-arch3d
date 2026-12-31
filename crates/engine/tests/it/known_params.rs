//! Every parameter the user guide, its sections and the acceptance checks send is one its command
//! knows: a warning about any of them is wrong, or the document is.

use std::path::{Path, PathBuf};

use cadcraft_engine::cmd::{find_command, unknown_params};
use serde_json::{Map, Value};

/// What the checks send on purpose, or what only looks like a command. `arch.inspect`'s framing
/// count is asked for by the phase-33 checks and is not a parameter of the command yet.
const MEANT: &[(&str, &str)] = &[
    ("arch.inspect", "count"),
    ("close", "nearClip"),
    ("door", "swingAngle"),
    ("door", "topShape"),
    ("look", "bogus"),
    ("look", "sun.date"),
    ("look", "sun.time"),
    ("material", "walls.w0"),
    ("soffit", "foundations"),
    ("soffit", "soffits"),
    ("soffit", "trays"),
    ("stair", "decks"),
    ("stair", "posts"),
    ("terrain", "terrain"),
    ("view.electrical", "dim"),
];

/// Files that hold other formats than commands and their parameters.
const OTHER: [&str; 2] = ["docs/arch3d/guide/README.md", "pre_phase_workspace.json"];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// The value that starts `text`, in JSON, Python or a shell's quotes, and what follows it. Only the names are read:
/// what is no object or list becomes a null.
fn value(text: &str) -> (Value, &str) {
    let mut rest = text.trim_start();
    let close = match rest.chars().next() {
        Some('{') => '}',
        Some('[') => ']',
        _ => return (Value::Null, expression(rest)),
    };
    let (mut fields, mut items) = (Map::new(), Vec::new());
    rest = &rest[1..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == '\\');
        let Some(c) = rest.chars().next() else { break };
        if c == close {
            rest = &rest[1..];
            break;
        }
        let before = rest.len();
        match name(rest) {
            Some((key, after)) if close == '}' => {
                let (v, after) = value(after);
                fields.insert(key.to_string(), v);
                rest = after;
            }
            _ => {
                let (v, after) = value(rest);
                items.push(v);
                rest = after;
            }
        }
        if rest.len() == before {
            // A bracket nothing opened: the text is no literal from here on.
            rest = "";
        }
    }
    (if close == '}' { Value::Object(fields) } else { Value::Array(items) }, rest)
}

/// The quoted name and colon that start `text`, and what follows them.
fn name(text: &str) -> Option<(&str, &str)> {
    let quote = ["\\\"", "\"", "'"].into_iter().find(|q| text.starts_with(q))?;
    let inner = &text[quote.len()..];
    let end = inner.find(quote)?;
    let after = inner[end + quote.len()..].trim_start().strip_prefix(':')?;
    Some((&inner[..end], after)).filter(|(name, _)| name.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

/// What follows the string, number or expression that starts `text`: it ends at a comma or a bracket it did not open.
fn expression(text: &str) -> &str {
    let (mut depth, mut rest) = (0usize, text);
    while let Some(c) = rest.chars().next() {
        if let Some(quote) = ["\\\"", "\"", "'"].into_iter().find(|q| rest.starts_with(q)) {
            let inner = &rest[quote.len()..];
            let Some(end) = inner.find(quote) else { return "" };
            rest = &inner[end + quote.len()..];
            continue;
        }
        match c {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' | ',' if depth == 0 => return rest,
            '}' | ']' | ')' => depth -= 1,
            _ => {}
        }
        rest = &rest[c.len_utf8()..];
    }
    rest
}

/// How many names `v` holds, those inside its objects included.
fn names_in(v: &Value) -> usize {
    match v {
        Value::Object(m) => m.len() + m.values().map(names_in).sum::<usize>(),
        Value::Array(a) => a.iter().map(names_in).sum(),
        _ => 0,
    }
}

/// The command named right before the object that starts at `at`.
fn command_before(text: &str, at: usize) -> Option<&'static str> {
    let trim = |s: &'_ str| s.trim_end_matches([' ', '\\', '"', '\'', ',', '\n']).len();
    let mut before = &text[..trim(&text[..at])];
    // `"run": "wall", "params": {...}`.
    if let Some(named) = before.strip_suffix(':').and_then(|b| b[..trim(b)].strip_suffix("params")) {
        before = &named[..trim(named)];
    }
    let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    find_command(&before[before.trim_end_matches(named).len()..]).map(|c| c.id)
}

#[test]
fn the_guide_and_the_acceptance_checks_send_only_parameters_their_commands_know() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = Vec::new();
    for dir in ["docs", "examples", "tests", "tools", "assets", "apps", "crates/mcp"] {
        files(&root.join(dir), &mut all);
    }
    all.sort();
    let (mut sent, mut wrong) = (0, Vec::new());
    for path in all {
        // Rust code runs its own calls.
        if OTHER.iter().any(|o| path.ends_with(o)) || path.extension().is_some_and(|e| e == "rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for (at, _) in text.match_indices('{') {
            let Some(id) = command_before(&text, at) else { continue };
            let (Value::Object(params), _) = value(&text[at..]) else { continue };
            sent += names_in(&Value::Object(params.clone()));
            for (key, v) in params {
                let one = Value::Object(Map::from_iter([(key, v)]));
                // One sentence per name, "`x` is not a parameter" or "`x` is now `y`", and what is taken at the end.
                let said = unknown_params(id, &one)
                    .into_iter()
                    .filter(|w| ["not a parameter", "now ", "gone"].iter().any(|k| w.contains(&format!("` is {k}"))));
                let said = said.filter(|w| !MEANT.iter().any(|(c, path)| *c == id && w.starts_with(&format!("`{path}` "))));
                let shown = path.strip_prefix(&root).unwrap_or(&path).display();
                wrong.extend(said.map(|w| format!("{shown}: {id}: {w}")));
            }
        }
    }
    assert!(sent > 2000, "only {sent} parameters were found");
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "{} of {sent}:\n{}", wrong.len(), wrong.join("\n"));
}

/// PLOT and EXPORTPDF hand their parameters on to the plotter, which reads more names than the
/// commands themselves do.
#[test]
fn what_the_plotter_reads_is_known() {
    let read = [
        "text",
        "layers",
        "offLayers",
        "links",
        "plotStyleTable",
        "compress",
        "title",
        "hyperlinks",
        "portraitMedia",
        "pages",
        "output",
        "resolution",
        "modelView",
        "background",
    ];
    for id in ["plot", "exportpdf"] {
        for name in read {
            let one = Value::Object(Map::from_iter([(name.to_string(), Value::Null)]));
            assert_eq!(unknown_params(id, &one), Vec::<String>::new(), "{id} {name}");
        }
        let one = Value::Object(Map::from_iter([("resolutoin".to_string(), Value::Null)]));
        assert_eq!(unknown_params(id, &one).len(), 1, "{id}");
    }
    // Refused by name when it holds a value, so a null is no news.
    assert!(unknown_params("saveas", &serde_json::json!({"background": null})).is_empty());
}
