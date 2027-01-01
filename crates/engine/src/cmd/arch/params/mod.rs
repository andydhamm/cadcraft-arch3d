//! The parameters of the house commands: one [`ParamTable`] per command.
//!
//! The table makes both the help text ([`CommandSpec::params`](crate::cmd::CommandSpec)) and the
//! [`check`] that refuses a name the command does not take, so the two can't disagree. A new
//! parameter goes in its command's table, or every call with it is refused.

mod kitchen;
mod library;
mod lights;
mod openings;
mod pictures;
pub(crate) mod renamed;
mod roofs;
mod rooms;
mod site;
mod views;
mod walls;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::{Map, Value};

use crate::cmd::{bad, param_names};

/// What an object given as a parameter holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    /// No names of its own. A point may still be written `{x, y}`.
    None,
    /// An object whose names another command checks.
    Any,
    /// The names below, in one object.
    One(&'static [&'static [Param]]),
    /// The names below, in each object of a list.
    Each(&'static [&'static [Param]]),
    /// The names below, in an object under each label.
    ByLabel(&'static [&'static [Param]]),
}

/// One parameter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Param {
    name: &'static str,
    /// Always required. A parameter required only without another one is not.
    needed: bool,
    /// Its values: a unit, words, a shape. Empty when it takes only the object below.
    is: &'static str,
    /// What the name and the values don't tell.
    says: &'static str,
    keys: Keys,
}

const fn must(name: &'static str, is: &'static str, says: &'static str) -> Param {
    Param { name, needed: true, is, says, keys: Keys::None }
}

const fn may(name: &'static str, is: &'static str, says: &'static str) -> Param {
    Param { name, needed: false, is, says, keys: Keys::None }
}

impl Param {
    const fn of(self, keys: &'static [&'static [Param]]) -> Param {
        Param { keys: Keys::One(keys), ..self }
    }
    const fn each(self, keys: &'static [&'static [Param]]) -> Param {
        Param { keys: Keys::Each(keys), ..self }
    }
    const fn free(self) -> Param {
        Param { keys: Keys::Any, ..self }
    }
    const fn by_label(self, keys: &'static [&'static [Param]]) -> Param {
        Param { keys: Keys::ByLabel(keys), ..self }
    }

    /// `name?: values (meaning)`.
    fn help(&self) -> String {
        let keys = match self.keys {
            Keys::None => String::new(),
            Keys::Any => String::new(),
            Keys::One(keys) => help_of(keys),
            Keys::Each(keys) => format!("[{}, ...]", help_of(keys)),
            Keys::ByLabel(keys) => format!("{{label: {}, ...}}", help_of(keys)),
        };
        let values: Vec<&str> = [self.is, &keys].into_iter().filter(|s| !s.is_empty()).collect();
        let mut out = format!("{}{}", self.name, if self.needed { "" } else { "?" });
        if !values.is_empty() {
            out.push_str(": ");
            out.push_str(&values.join(" | "));
        }
        if !self.says.is_empty() {
            out.push_str(" (");
            out.push_str(self.says);
            out.push(')');
        }
        out
    }
}

/// The parameters of one command. Groups that several commands share are listed whole.
pub(crate) struct ParamTable {
    id: &'static str,
    takes: &'static [&'static [Param]],
    note: &'static str,
}

const fn table(id: &'static str, takes: &'static [&'static [Param]], note: &'static str) -> ParamTable {
    ParamTable { id, takes, note }
}

impl ParamTable {
    /// The help text of the command.
    fn help(&self) -> String {
        let list = help_of(self.takes);
        if self.note.is_empty() { list } else { format!("{list} ({})", self.note) }
    }
}

fn help_of(groups: &[&[Param]]) -> String {
    let each: Vec<String> = groups.iter().flat_map(|g| g.iter()).map(Param::help).collect();
    format!("{{{}}}", each.join(", "))
}

const ALL: [&[ParamTable]; 10] = [
    walls::TABLES,
    openings::TABLES,
    rooms::TABLES,
    roofs::TABLES,
    kitchen::TABLES,
    lights::TABLES,
    library::TABLES,
    views::TABLES,
    pictures::TABLES,
    site::TABLES,
];

/// The table of the house command `id`; `None` for the parent's commands.
fn table_of(id: &str) -> Option<&'static ParamTable> {
    static BY_ID: LazyLock<HashMap<&'static str, &'static ParamTable>> =
        LazyLock::new(|| ALL.iter().flat_map(|list| list.iter()).map(|t| (t.id, t)).collect());
    BY_ID.get(id).copied()
}

/// The help text of the house command `id`. The registry asks once per command and keeps it.
pub(crate) fn help(id: &str) -> Option<&'static str> {
    table_of(id).map(|t| &*Box::leak(t.help().into_boxed_str()))
}

/// Every name the house command `id` takes and its values, those inside its objects as `arc.through`, `walls[].pitch`
/// or `lights.*.on`. `None` for the parent's commands. The tests hold the tables against the code with it.
pub fn paths(id: &str) -> Option<Vec<(String, &'static str)>> {
    fn walk(groups: &[&[Param]], within: &str, out: &mut Vec<(String, &'static str)>) {
        for p in groups.iter().flat_map(|g| g.iter()) {
            let path = format!("{within}{}", p.name);
            out.push((path.clone(), p.is));
            match p.keys {
                Keys::None | Keys::Any => {}
                Keys::One(keys) => walk(keys, &format!("{path}."), out),
                Keys::Each(keys) => walk(keys, &format!("{path}[]."), out),
                Keys::ByLabel(keys) => walk(keys, &format!("{path}.*."), out),
            }
        }
    }
    let mut out = Vec::new();
    walk(table_of(id)?.takes, "", &mut out);
    Some(out)
}

/// Whether `id` is a house command, whose names [`check`] knows.
pub(crate) fn has_table(id: &str) -> bool {
    table_of(id).is_some()
}

/// A name the command does not take: where it is, and what may stand there.
struct Unknown {
    path: String,
    /// The object it is in; empty for the parameters themselves.
    within: String,
    name: String,
    takes: Vec<&'static str>,
    /// What the value should be instead of an object, where no object belongs.
    is: Option<&'static str>,
}

/// So many unknown names are said; more of them help nobody.
const MAX_SAID: usize = 20;

/// The names of `given` that `groups` does not hold, and those inside its objects.
fn unknown_in(given: &Map<String, Value>, groups: &'static [&'static [Param]], within: &str, out: &mut Vec<Unknown>) {
    for (name, value) in given {
        // A leading underscore marks a note of the caller's own.
        if out.len() >= MAX_SAID || name.starts_with('_') {
            continue;
        }
        let shown: String = name.chars().take(64).collect();
        let path = if within.is_empty() { shown } else { format!("{within}.{shown}") };
        match groups.iter().flat_map(|g| g.iter()).find(|p| p.name == name) {
            None => {
                let takes = groups.iter().flat_map(|g| g.iter()).map(|p| p.name).collect();
                out.push(Unknown { path, within: within.to_string(), name: name.clone(), takes, is: None });
            }
            Some(p) => match (p.keys, value) {
                (Keys::Any, _) => {}
                (Keys::ByLabel(keys), Value::Object(labels)) => {
                    for (label, v) in labels {
                        let shown: String = label.chars().take(64).collect();
                        unknown_below(v, keys, &format!("{path}.{shown}"), out);
                    }
                }
                (Keys::One(keys) | Keys::Each(keys) | Keys::ByLabel(keys), v) => unknown_below(v, keys, &path, out),
                (Keys::None, v) => {
                    let first = out.len();
                    unknown_below(v, POINT, &path, out);
                    // A point may be an object; a number or a name may not.
                    for u in out.iter_mut().skip(first).filter(|_| !p.is.contains('[')) {
                        (u.is, u.takes) = (Some(p.is), Vec::new());
                    }
                }
            },
        }
    }
}

/// The names an object has where only a point is meant.
const POINT: &[&[Param]] = &[&[may("x", "", ""), may("y", "", ""), may("z", "", "")]];

/// [`unknown_in`] for `value` when it is an object, and for each object when it is a list.
fn unknown_below(value: &Value, keys: &'static [&'static [Param]], path: &str, out: &mut Vec<Unknown>) {
    match value {
        Value::Object(o) => unknown_in(o, keys, path, out),
        Value::Array(list) => {
            for (i, v) in list.iter().enumerate().filter(|(_, v)| v.is_object() || v.is_array()) {
                if out.len() >= MAX_SAID {
                    return;
                }
                unknown_below(v, keys, &format!("{path}[{i}]"), out);
            }
        }
        _ => {}
    }
}

/// A sentence for each name in `params` that the house command `id` does not take, and at the end
/// what it takes there. Empty when every name is known, or when `id` is not a house command.
pub(crate) fn unknown(id: &str, params: &Value) -> Vec<String> {
    let (Some(t), Some(given)) = (table_of(id), params.as_object()) else { return Vec::new() };
    let mut found = Vec::new();
    unknown_in(given, t.takes, "", &mut found);
    let mut said: Vec<String> = Vec::new();
    let mut takes: Vec<String> = Vec::new();
    for u in &found {
        if let Some(now) = renamed::now(id, &u.path) {
            said.push(format!("`{}` {now}.", u.path));
        } else {
            let near = param_names::nearest(u.takes.iter().copied(), &u.name).map_or_else(|| ".".to_string(), |k| format!("; did you mean `{k}`?"));
            said.push(format!("`{}` is not a parameter{near}", u.path));
        }
        let whose = if u.within.is_empty() { id.to_string() } else { format!("`{}`", u.within) };
        let list = if u.takes.is_empty() { "no parameters".to_string() } else { u.takes.join(", ") };
        let line = match u.is {
            Some(is) if !is.is_empty() => format!("{whose} is {is}."),
            _ => format!("{whose} takes {list}."),
        };
        if !takes.contains(&line) {
            takes.push(line);
        }
    }
    said.extend(takes);
    said
}

/// Refuse `params` when they hold a name the house command `id` does not take, at the top or inside
/// an object. Every way into a house command goes through here, before anything is changed: see
/// [`Session::execute`](crate::Session::execute) and [`run_within`](crate::cmd::run_within).
///
/// What comes back is what the command gets: `params` without the caller's own notes, the names that start with
/// an underscore.
pub(crate) fn check<'a>(id: &str, params: &'a Value) -> crate::Result<Cow<'a, Value>> {
    let said = unknown(id, params);
    if !said.is_empty() {
        return Err(bad(id, said.join(" ")));
    }
    Ok(if has_table(id) && has_notes(params) { Cow::Owned(without_notes(params)) } else { Cow::Borrowed(params) })
}

fn has_notes(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, v)| k.starts_with('_') || has_notes(v)),
        Value::Array(list) => list.iter().any(has_notes),
        _ => false,
    }
}

fn without_notes(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| !k.starts_with('_')).map(|(k, v)| (k.clone(), without_notes(v))).collect()),
        Value::Array(list) => Value::Array(list.iter().map(without_notes).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;
    use crate::Session;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true})).unwrap();
        s
    }

    fn refusal(s: &mut Session, id: &str, p: &Value) -> String {
        let before = s.doc().unwrap().arch.clone();
        let e = s.execute(id, p).unwrap_err().to_string();
        assert_eq!(s.doc().unwrap().arch, before, "{id} {p}: a refused command changes nothing");
        e
    }

    #[test]
    fn every_unknown_name_is_said_with_its_place_the_nearest_and_what_is_taken() {
        let mut s = house();
        let e = refusal(&mut s, "roofauto", &json!({"overhung": 0.5, "zebra": 1, "walls": [{"wall": "w0"}, {"wall": "w1", "overhung": 0.3}]}));
        assert!(e.contains("`overhung` is not a parameter; did you mean `overhang`?"), "{e}");
        assert!(e.contains("`zebra` is not a parameter."), "{e}");
        assert!(e.contains("`walls[1].overhung` is not a parameter; did you mean `overhang`?"), "{e}");
        assert!(e.contains("roofauto takes level, walls,") && e.contains("`walls[1]` takes wall,"), "{e}");
    }

    #[test]
    fn a_name_inside_a_plain_value_says_what_the_value_is() {
        let e = refusal(&mut house(), "roomdetect", &json!({"level": {"index": 0}}));
        assert!(e.contains("`level.index` is not a parameter. `level` is name|index."), "{e}");
        // A point may be written as an object.
        assert!(unknown("post", &json!({"at": {"x": 1, "y": 2}})).is_empty());
    }

    #[test]
    fn the_name_is_looked_at_before_the_material_it_holds() {
        let e = refusal(&mut house(), "beam", &json!({"from": [0, 1], "to": [4, 1], "capMaterial": "x"}));
        assert!(e.contains("`capMaterial` is not a parameter") && !e.contains("library"), "{e}");
    }

    #[test]
    fn a_note_and_a_null_pass_and_so_does_what_a_drawing_keeps() {
        let mut s = house();
        s.doc_mut().unwrap().arch.defaults.insert("door".into(), json!({"width": 0.8, "from_an_older_day": 1}));
        s.execute("door", &json!({"_why": "front door", "wall": "w0", "offset": 3, "swing": null})).unwrap();
        assert_eq!(s.doc().unwrap().arch.openings[0].width, 0.8);
    }

    #[test]
    fn a_note_inside_an_object_does_not_reach_the_command() {
        let mut s = house();
        s.execute("look", &json!({"sun": {"_why": "noon", "on": true}})).unwrap();
        s.execute("view.electrical", &json!({"_why": "to see the lights"})).unwrap();
    }

    #[test]
    fn no_table_lists_a_name_twice() {
        for spec in crate::cmd::command_specs() {
            let mut paths: Vec<String> = crate::cmd::param_paths(spec.id).unwrap_or_default().into_iter().map(|(path, _)| path).collect();
            let all = paths.len();
            paths.sort();
            paths.dedup();
            assert_eq!(paths.len(), all, "{}", spec.id);
        }
    }

    #[test]
    fn a_command_run_inside_another_is_looked_at_too() {
        let mut s = house();
        let e = crate::cmd::run_within(&mut s, "door", &json!({"wall": "w0", "offset": 3, "zebra": 1})).unwrap_err().to_string();
        assert!(e.contains("`zebra` is not a parameter"), "{e}");
        assert!(s.doc().unwrap().arch.openings.is_empty());
    }

    #[test]
    fn free_settings_are_left_to_the_command_that_takes_them() {
        let p = json!({"command": "wall.edit", "ids": ["w0"], "params": {"widht": 1, "x": {"y": 2}}});
        assert!(unknown("arch.each", &p).is_empty());
        assert!(check("arch.each", &p).is_ok());
    }
}
