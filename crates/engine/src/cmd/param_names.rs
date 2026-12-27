//! Which parameter names a command knows, so that a misspelled one is said and not passed over in
//! silence.
//!
//! The names come from the command's `params` text. Every word of it counts as known, its prose too:
//! a wrong warning on a good parameter is worse than none. A command says nothing of names it does
//! not know when its text is no `{...}` list, or when it takes names that are not its own ([`ANY`]).

use serde_json::{Value, json};

use super::{CommandSpec, find_command};

/// Commands that take variables, style fields or another command's parameters by name.
const ANY: &[&str] = &[
    "array",
    "attach",
    "chprop",
    "dimoverride",
    "dimstyle",
    "dimstyle.override",
    "dimstyle.overrides",
    "dimstyle.saveas",
    "measuregeom",
    "options",
    "properties.set",
    "quickcalc.pick",
    "xref",
];

/// Names a command reads that its `params` text does not list: older spellings, and those of the
/// command it shares its code with.
const MORE: &[(&str, &[&str])] = &[
    ("aiobjectscaleadd", &["add", "delete"]),
    ("aiobjectscaleremove", &["add", "delete"]),
    ("arc.csa", &["direction", "length"]),
    ("arc.cse", &["angle", "direction", "length"]),
    ("arc.csl", &["angle", "direction"]),
    ("arc.sca", &["direction", "length"]),
    ("arc.sce", &["angle", "direction", "length"]),
    ("arc.scl", &["angle", "direction"]),
    ("arc.sea", &["direction", "length"]),
    ("arc.sed", &["angle", "length"]),
    ("arc.ser", &["angle", "direction", "length"]),
    ("arch.wall.move", &["id"]),
    ("arch.wall.stretch", &["id"]),
    ("casedopening", &["hardware", "hinge", "swing"]),
    ("countlist", &["highlight", "object"]),
    ("ddptype", &["PDMODE", "PDSIZE"]),
    ("dim", &["object", "rotation", "text"]),
    ("document.bytes", &["background"]),
    ("drawingrecovery", &["copy", "data", "name", "title"]),
    ("elevations", &["insert", "level", "look", "name", "room", "scope", "side", "wall"]),
    ("ellipse.arc", &["p3"]),
    ("export", &["background", "portableFonts"]),
    (
        "exportpdf",
        &[
            "background",
            "compress",
            "copies",
            "hyperlinks",
            "layers",
            "layouts",
            "links",
            "modelView",
            "offLayers",
            "pages",
            "plotStyleTable",
            "portraitMedia",
            "printer",
            "printerPaper",
            "resolution",
            "text",
            "title",
        ],
    ),
    ("extend", &["mode"]),
    ("garagedoor", &["hardware", "hinge", "swing"]),
    ("gradient", &["hatch", "originMode", "scale", "style"]),
    ("grip.move", &["base", "offset", "opening"]),
    ("grip.stretch", &["offset", "opening"]),
    ("hatch", &["gradient", "name"]),
    (
        "illuminance",
        &[
            "aperture",
            "clip",
            "compression",
            "cutaway",
            "denoise",
            "exposure",
            "film",
            "focus",
            "lightSet",
            "nearClip",
            "projection",
            "rt",
            "shift",
            "technique",
            "toneMap",
        ],
    ),
    ("imageframe", &["IMAGEFRAME"]),
    ("import", &["page"]),
    ("laydel", &["name"]),
    ("layout", &["adapt", "from", "viewport", "window"]),
    ("ltscale", &["LTSCALE"]),
    ("massprop", &["area", "perimeter"]),
    ("minsert", &["explode"]),
    ("mview", &["applyTo", "dominant", "join", "names"]),
    ("mview.polygonal", &["applyTo", "dominant", "join", "names"]),
    ("pastetable", &["textHeight"]),
    ("pedit", &["on"]),
    ("pick3d", &["aperture", "exposure", "eye", "film", "focus", "fov", "kind", "lightSet", "sky", "sun", "technique", "toneMap"]),
    ("pline", &["points"]),
    ("plot", &["modelView", "pages", "plotStyleTable", "portraitMedia", "printerPaper"]),
    ("qsave", &["background", "binary", "format", "portableFonts", "version"]),
    ("render", &["aperture", "compression", "projection", "shift"]),
    ("saveas", &["background"]),
    ("select", &["aperture", "fence"]),
    ("skylight", &["overhang", "pitch", "rise", "wallHeight", "wallThickness", "windowHeight", "windowWidth"]),
    ("stylesmanager", &["builtin", "confirmReplace", "inDrawing", "styles"]),
    ("tablestyle", &["align", "borders", "color", "delete", "fill", "format", "lineweight", "merge", "precision", "style", "textColor", "textStyle"]),
    ("view.delete", &["id"]),
    ("vplayer", &["center", "locked", "scale", "viewHeight"]),
    ("vports", &["applyTo", "bulges", "dominant", "join", "locked", "name", "names", "object", "option", "points"]),
    ("window", &["hardware", "hinge", "swing"]),
    ("xattach", &["type"]),
];

/// The words of `text`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

/// The names `text`, a `{name, other?: ..., nested?: {...}} | {...}` list, gives at its outer level.
fn listed(text: &str) -> Vec<&str> {
    let (mut depth, mut before, mut out) = (0usize, ' ', Vec::new());
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c.is_alphabetic() || c == '_' {
            let mut end = at + c.len_utf8();
            while let Some((i, c)) = chars.next_if(|(_, c)| c.is_alphanumeric() || *c == '_') {
                end = i + c.len_utf8();
            }
            let after = text.get(end..).and_then(|rest| rest.trim_start().chars().next()).unwrap_or(' ');
            let first = matches!(before, '{' | ',') && matches!(after, '?' | ':' | ',' | '}' | '|');
            if depth == 1 && (first || (before == '|' && matches!(after, '?' | ':'))) {
                out.extend(text.get(at..end));
            }
            before = 'a';
        } else {
            match c {
                '{' | '[' | '(' => depth += 1,
                '}' | ']' | ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if !c.is_whitespace() {
                before = c;
            }
        }
    }
    out
}

/// The commands whose `params` text also counts for `id`: its own and those it is a variant of
/// (`zoom` for `zoom.window`, `hatch` for `-hatch`).
fn family(id: &str) -> impl Iterator<Item = &'static CommandSpec> {
    let parent = |id: &String| id.rsplit_once('.').map(|(p, _)| p).or_else(|| id.strip_prefix('-')).map(str::to_string);
    std::iter::successors(Some(id.to_string()), parent).filter_map(|id| find_command(&id))
}

fn knows(spec: &CommandSpec, name: &str) -> bool {
    // Every command that works on a selection takes these two.
    matches!(name, "handle" | "handles")
        // A leading underscore marks a note of the caller's own.
        || name.starts_with('_')
        || family(spec.id).any(|c| words(c.params).any(|w| w == name) || MORE.iter().any(|(id, names)| *id == c.id && names.contains(&name)))
}

/// How many letters to change, add or leave out to make `b` of `a`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = i;
        let mut left = i + 1;
        let mut next = vec![left];
        for (y, up) in b.iter().zip(row.iter().skip(1)) {
            left = (last + usize::from(x != *y)).min(up + 1).min(left + 1);
            last = *up;
            next.push(left);
        }
        row = next;
    }
    row.last().copied().unwrap_or_default()
}

/// The name of `spec`'s list that `name` was probably meant to be.
fn closest(spec: &CommandSpec, name: &str) -> Option<&'static str> {
    let bare = |s: &str| s.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect::<String>();
    let given = bare(name);
    let near = |known: &&'static str| {
        let known = bare(known);
        let far = distance(&given, &known);
        // `ceilingHeight` for `ceiling`, `height` for `wallHeight`.
        let part = known.len().min(given.len()) >= 4 && (given.contains(&known) || known.contains(&given));
        (part || far <= given.chars().count() / 3 + 1).then_some((!part, far))
    };
    let list = family(spec.id).flat_map(|c| listed(c.params)).filter_map(|k| near(&k).map(|score| (score, k)));
    list.min().map(|(_, k)| k)
}

/// A sentence for every name in `params` that the command `id` does not know and so ignores.
pub fn unknown_params(id: &str, params: &Value) -> Vec<String> {
    let (Some(spec), Some(given)) = (find_command(id), params.as_object()) else { return Vec::new() };
    if ANY.contains(&spec.id) || !spec.params.starts_with('{') || spec.params.starts_with("{}") {
        return Vec::new();
    }
    let unknown = given.keys().filter(|k| !knows(spec, k));
    unknown
        .take(20)
        .map(|k| {
            let shown: String = k.chars().take(64).collect();
            let meant = closest(spec, k).map_or_else(String::new, |c| format!("; did you mean `{c}`?"));
            format!("`{shown}` is not a parameter of {} and was ignored{meant}", spec.id)
        })
        .collect()
}

/// `reply` with the sentences of [`unknown_params`] among its `warnings`. A reply that is a list or
/// a plain value stays as it is.
pub(crate) fn with_warnings(mut reply: Value, id: &str, params: &Value) -> Value {
    let unknown = unknown_params(id, params);
    if unknown.is_empty() {
        return reply;
    }
    if reply.is_null() {
        reply = json!({});
    }
    if let Some(o) = reply.as_object_mut() {
        match o.get_mut("warnings").and_then(Value::as_array_mut) {
            Some(list) => list.extend(unknown.into_iter().map(Value::from)),
            None => {
                o.insert("warnings".into(), json!(unknown));
            }
        }
    }
    reply
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Session;

    #[test]
    fn a_misspelled_parameter_is_named_in_the_reply_with_the_closest_one() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [4, 0]]})).unwrap();
        let r = s.execute("level.edit", &json!({"level": 0, "ceilingHeight": 2.8})).unwrap();
        assert_eq!(r["warnings"], json!(["`ceilingHeight` is not a parameter of level.edit and was ignored; did you mean `ceiling`?"]), "{r}");
        assert_eq!(r["name"], "Level 1", "the command did the rest: {r}");
        let r = s.execute("level.edit", &json!({"level": 0, "ceiling": 2.6})).unwrap();
        assert!(r.get("warnings").is_none(), "{r}");
        for (id, given, meant) in [
            ("wall", "Thickness", Some("thickness")),
            ("wall", "thicknes", Some("thickness")),
            ("wall", "top_level", Some("topLevel")),
            ("dormer", "zzyzx", None),
            ("window", "widht", Some("width")),
            ("zoom.window", "p3", Some("p1")),
            ("roofplane", "guters", Some("gutters")),
            ("roofauto", "rafterTail", Some("rafterTails")),
            ("wall", "zebra", None),
        ] {
            let said = unknown_params(id, &json!({given: 1}));
            let hint = said.first().and_then(|w| w.split_once("did you mean `")).and_then(|(_, m)| m.split('`').next());
            assert_eq!((said.len(), hint), (1, meant), "{id} {given}: {said:?}");
        }
    }

    #[test]
    fn a_command_that_replies_nothing_says_only_what_it_ignored() {
        assert_eq!(with_warnings(Value::Null, "limits", &json!({"min": [0, 0], "max": [1, 1]})), Value::Null);
        let r = with_warnings(Value::Null, "limits", &json!({"min": [0, 0], "maximum": [1, 1]}));
        assert_eq!(r["warnings"].as_array().map(Vec::len), Some(1), "{r}");
        let r = with_warnings(json!({"warnings": ["first"]}), "limits", &json!({"minn": 1}));
        assert_eq!((r["warnings"][0].as_str(), r["warnings"].as_array().map(Vec::len)), (Some("first"), Some(2)));
        assert_eq!(with_warnings(json!([1]), "limits", &json!({"minn": 1})), json!([1]));
    }

    /// Names a command does not list are passed over where it takes any, and a caller's own notes everywhere.
    #[test]
    fn nothing_is_said_of_names_that_may_be_good() {
        for (id, p) in [
            ("options", json!({"SNAPMODE": 1})),
            ("dimstyle", json!({"DIMTXT": 1})),
            ("properties.set", json!({"widthFactor": 1})),
            ("wall", json!({"_why": "the porch", "handles": []})),
            ("sheet.list", json!({"any": 1})),
            ("nonsense", json!({"any": 1})),
            ("wall", json!([1, 2])),
            ("wall", Value::Null),
        ] {
            assert!(unknown_params(id, &p).is_empty(), "{id} {p}");
        }
        let long = "x".repeat(100_000);
        let many: serde_json::Map<String, Value> = (0..1000).map(|i| (format!("{i}{long}").chars().take(300).collect(), json!(1))).collect();
        let said = unknown_params("wall", &Value::Object(many));
        assert!(said.len() <= 20 && said.iter().all(|w| w.len() < 300), "{}", said.len());
    }

    /// Every extra name is of a command there is, and one its text does not list.
    #[test]
    fn the_extra_names_are_needed() {
        for id in ANY {
            assert!(find_command(id).is_some(), "{id}");
        }
        for (id, names) in MORE {
            assert!(find_command(id).is_some(), "{id}");
            for name in *names {
                let listed = family(id).any(|c| words(c.params).any(|w| w == *name));
                assert!(!listed, "{id} lists `{name}` itself");
            }
        }
    }
}
