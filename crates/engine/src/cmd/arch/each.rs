//! Change many objects with one command, in one undo step.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::Result;
use crate::Session;
use crate::cmd::{CommandSpec, bad, find_command};

/// Commands that `arch.each` can run on a list of ids.
const COMMANDS: &[&str] = &[
    "beam.edit",
    "cabinet.edit",
    "countertop.edit",
    "deck.edit",
    "dormer.edit",
    "electrical.edit",
    "fixture.edit",
    "furnishing.edit",
    "lightfixture.edit",
    "opening.edit",
    "plant.edit",
    "post.edit",
    "roof.edit",
    "roofplane.edit",
    "room.edit",
    "room.label",
    "soffit.edit",
    "stair.edit",
    "tray.edit",
    "view.edit",
    "wall.edit",
    "wall.gable",
    "wall.roof",
];

/// The `arch.each` command.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("arch.each", "Change Each", run).params("{command, ids, params}")]
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = p.get("command").and_then(Value::as_str).ok_or_else(|| bad("arch.each", "`command` is required"))?;
    if !COMMANDS.contains(&cmd) {
        return Err(bad("arch.each", format!("`command`: {cmd} does not change one object by its id")));
    }

    let ids_val = p.get("ids").ok_or_else(|| bad("arch.each", "`ids` is required"))?;
    let ids_arr = ids_val.as_array().ok_or_else(|| bad("arch.each", "`ids` must be a list"))?;
    if ids_arr.is_empty() {
        return Err(bad("arch.each", "`ids` must not be empty"));
    }
    if ids_arr.len() > 10000 {
        return Err(bad("arch.each", "`ids` must have at most 10000 items"));
    }

    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for id in ids_arr {
        if let Some(s) = id.as_str() {
            if seen.insert(s) {
                ids.push(s.to_string());
            }
        } else {
            return Err(bad("arch.each", "`ids` must contain strings"));
        }
    }

    let params_val = p.get("params").cloned().unwrap_or(json!({}));
    let params_obj = params_val.as_object().ok_or_else(|| bad("arch.each", "`params` must be an object"))?;
    if params_obj.contains_key("id") || params_obj.contains_key("ids") {
        return Err(bad("arch.each", "`params` must not contain `id` or `ids`"));
    }

    let before = s.state()?.doc.clone();
    let mut changed = Vec::new();
    let mut replies = Vec::new();
    let spec = find_command(cmd).ok_or_else(|| bad("arch.each", format!("unknown command {cmd}")))?;

    for id in &ids {
        let mut obj = params_obj.clone();
        obj.insert("id".to_string(), json!(id));
        let arg = Value::Object(obj);

        if let Err(e) = super::params::check(cmd, &arg) {
            s.state_mut()?.restore_drawing(before);
            return Err(bad("arch.each", format!("{id}: {e}")));
        }

        match (spec.run)(s, &arg) {
            Ok(reply) => {
                changed.push(id.clone());
                if replies.len() < 50 {
                    replies.push(reply);
                }
            }
            Err(e) => {
                s.state_mut()?.restore_drawing(before);
                return Err(bad("arch.each", format!("{id}: {e}")));
            }
        }
    }

    let out_replies = if ids.len() > 50 { Value::Null } else { Value::Array(replies) };
    Ok(json!({
        "command": cmd,
        "changed": changed,
        "replies": out_replies
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    #[test]
    fn twenty_two_doors_change_in_one_undo_step() {
        let mut s = Session::new();
        // Create 22 walls and doors
        for i in 0..22 {
            let x = i as f64 * 5.0;
            s.execute("wall", &json!({"points": [[x, 0.0], [x + 4.0, 0.0]], "type": "exterior"})).unwrap();
            s.execute("door", &json!({"wall": format!("w{i}"), "offset": 2.0})).unwrap();
        }

        let ids: Vec<String> = (0..22).map(|i| format!("o{i}")).collect();
        let res = s.execute(
            "arch.each",
            &json!({
                "command": "opening.edit",
                "ids": ids,
                "params": {"width": 1.5}
            }),
        );
        assert!(res.is_ok(), "{res:?}");

        // Check one door
        let inspect = s.execute("arch.inspect", &json!({"openings": true})).unwrap();
        let doors = inspect["openings"].as_array().unwrap();
        assert_eq!(doors.len(), 22);
        for d in doors {
            assert!((d["width"].as_f64().unwrap() - 1.5).abs() < 1e-9);
        }

        // Undo once
        s.execute("undo", &json!({})).unwrap();
        let inspect = s.execute("arch.inspect", &json!({"openings": true})).unwrap();
        let doors = inspect["openings"].as_array().unwrap();
        assert_eq!(doors.len(), 22);
        // Default width is likely not 1.5
        assert!((doors[0]["width"].as_f64().unwrap() - 1.5).abs() > 1e-9);
    }

    #[test]
    fn a_refusal_leaves_every_object_as_it_was() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "type": "exterior"})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 8.0})).unwrap();

        let before = s.doc().unwrap().arch.clone();

        // A setting the command refuses: the first object it changes is named in front of its
        // refusal, and neither of the doors is changed.
        let res = s.execute(
            "arch.each",
            &json!({
                "command": "opening.edit",
                "ids": ["o0", "o1"],
                "params": {"width": -1.0}
            }),
        );
        assert!(res.is_err());
        let err = res.unwrap_err().to_string();
        assert!(err.contains("o0"), "{err}");

        let after = s.doc().unwrap().arch.clone();
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
    }

    #[test]
    fn a_misspelled_setting_is_refused_as_the_command_refuses_it() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "type": "exterior"})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0})).unwrap();

        let res = s.execute(
            "arch.each",
            &json!({
                "command": "opening.edit",
                "ids": ["o0"],
                "params": {"widht": 1.5}
            }),
        );
        assert!(res.is_err());
        let err = res.unwrap_err().to_string();
        assert!(err.contains("o0"), "{err}");
        assert!(err.contains("widht"), "{err}");
    }

    #[test]
    fn every_listed_command_takes_an_id() {
        for cmd in COMMANDS {
            let spec = crate::cmd::find_command(cmd).unwrap();
            let paths = crate::cmd::param_paths(cmd).unwrap();
            let has_id = paths.iter().any(|(p, _)| p == "id");
            assert!(has_id, "{cmd} does not have an id parameter in its table");
        }
    }
}
