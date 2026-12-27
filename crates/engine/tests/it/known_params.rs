//! Every parameter the user guide, its sections and the acceptance checks send is one its command
//! knows: a warning about any of them is wrong, or the document is.

use std::path::{Path, PathBuf};

use cadcraft_engine::cmd::{find_command, unknown_params};
use serde_json::{Map, Value};

/// What the checks send on purpose, or what only looks like a command.
const MEANT: &[(&str, &str)] = &[
    ("close", "nearClip"),
    ("door", "swingAngle"),
    ("look", "bogus"),
    ("soffit", "foundations"),
    ("soffit", "soffits"),
    ("soffit", "trays"),
    ("stair", "decks"),
    ("stair", "posts"),
    ("terrain", "terrain"),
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

/// The keys of the object literal that starts `text`, in JSON, Python or a shell's quotes.
fn keys(text: &str) -> Vec<&str> {
    let (mut depth, mut out, mut rest) = (0usize, Vec::new(), text);
    while let Some(c) = rest.chars().next() {
        let quote = ["\\\"", "\"", "'"].into_iter().find(|q| rest.starts_with(q));
        if let Some(quote) = quote {
            let inner = &rest[quote.len()..];
            let Some(end) = inner.find(quote) else { break };
            let after = &inner[end + quote.len()..];
            let name = &inner[..end];
            if depth == 1 && after.trim_start().starts_with(':') && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                out.push(name);
            }
            rest = after;
            continue;
        }
        match c {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        rest = &rest[c.len_utf8()..];
        if depth == 0 {
            break;
        }
    }
    out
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
    for dir in ["docs/arch3d", "tests/acceptance"] {
        files(&root.join(dir), &mut all);
    }
    all.sort();
    let (mut sent, mut wrong) = (0, Vec::new());
    for path in all {
        if OTHER.iter().any(|o| path.ends_with(o)) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for (at, _) in text.match_indices('{') {
            let Some(id) = command_before(&text, at) else { continue };
            let params: Map<String, Value> = keys(&text[at..]).into_iter().map(|k| (k.to_string(), Value::Null)).collect();
            sent += params.len();
            for key in params.keys().filter(|k| !MEANT.contains(&(id, k.as_str()))) {
                let one = Value::Object(Map::from_iter([(key.clone(), Value::Null)]));
                wrong.extend(unknown_params(id, &one).into_iter().map(|w| format!("{}: {w}", path.file_name().unwrap_or_default().display())));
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
