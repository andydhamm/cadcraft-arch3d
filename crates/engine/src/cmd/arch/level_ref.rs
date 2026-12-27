//! The one reader of a level a house command is given, under whatever name: `level`, `topLevel`,
//! `above`.

use cadcraft_doc::arch::ArchModel;
use serde_json::Value;

use crate::Result;
use crate::cmd::bad;

/// The index of the level `v` names: its name in any capitals, or its index as a number or as
/// digits. A name wins over digits. Anything else is refused: no level is built on by mistake.
/// In a drawing without levels 0 is the ground.
pub(crate) fn level_named(cmd: &str, key: &str, arch: &ArchModel, v: &Value) -> Result<u32> {
    let by_index = |i: u32| arch.level(i).map(|l| l.index).or((i == 0 && arch.levels.is_empty()).then_some(0));
    let found = match v {
        Value::Number(n) => {
            // 1.0 is 1: a caller's language may know no whole numbers.
            n.as_f64().filter(|f| f.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(f)).and_then(|f| by_index(f as u32))
        }
        Value::String(s) => {
            let name = s.trim();
            let lower = name.to_lowercase();
            let exact = arch.levels.iter().find(|l| l.name.trim() == name);
            let any_capitals = || arch.levels.iter().find(|l| l.name.trim().to_lowercase() == lower);
            let named = exact.or_else(any_capitals).filter(|_| !name.is_empty()).map(|l| l.index);
            named.or_else(|| name.parse::<u32>().ok().and_then(by_index))
        }
        _ => return Err(bad(cmd, format!("`{key}` must be a level's name or index, not {v}"))),
    };
    found.ok_or_else(|| bad(cmd, format!("`{key}`: unknown level {v}")))
}

/// The level `p` gives under `key`; `None` when it gives none, or null.
pub(crate) fn given_level(cmd: &str, key: &str, arch: &ArchModel, p: &Value) -> Result<Option<u32>> {
    p.get(key).filter(|v| !v.is_null()).map(|v| level_named(cmd, key, arch, v)).transpose()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use crate::Session;

    /// A house of two levels with a room on each, a roof and a cabinet, so that every command below
    /// has what it needs on either level.
    fn house() -> Session {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let ring = json!([[0, 0], [6, 0], [6, 5], [0, 5], [0, 0]]);
        s.execute("level", &json!({"above": 0, "name": "Upper Floor"})).unwrap();
        for level in 0..2 {
            s.execute("wall", &json!({"points": ring, "exterior": true, "level": level})).unwrap();
        }
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("roofauto", &json!({})).unwrap();
        s
    }

    /// One call of every command that takes a level, but for the level.
    fn calls() -> Vec<(&'static str, &'static str, Value)> {
        let ring = json!([[1, 1], [3, 1], [3, 3], [1, 3], [1, 1]]);
        vec![
            ("level.edit", "level", json!({})),
            ("level.show", "level", json!({})),
            ("level.delete", "level", json!({})),
            ("level", "above", json!({})),
            ("level", "below", json!({})),
            ("wall", "level", json!({"points": [[1, 1], [3, 1]]})),
            ("room", "level", json!({"points": ring})),
            ("roomdetect", "level", json!({})),
            ("deck", "level", json!({"points": ring})),
            ("railing", "level", json!({"path": [[1, 1], [3, 1]]})),
            ("stair", "toLevel", json!({"start": [1, 1], "direction": 0})),
            ("roofauto", "level", json!({})),
            ("roofplane", "level", json!({"points": [[0, 0], [6, 0], [6, 2.5], [0, 2.5]], "base": [0, 0, 6, 0]})),
            ("dormer", "level", json!({"at": [3, 1]})),
            ("skylight", "level", json!({"at": [3, 1]})),
            ("foundation", "level", json!({"type": "stem"})),
            ("framing", "level", json!({"area": [[1, 1], [3, 1], [3, 3], [1, 3]]})),
            ("post", "level", json!({"at": [2, 2]})),
            ("beam", "level", json!({"from": [1, 1], "to": [3, 1]})),
            ("tray", "level", json!({"polygon": ring, "depth": 0.1})),
            ("soffit", "level", json!({"rect": [[1, 1], [2, 2]], "depth": 0.3})),
            ("moldingline", "level", json!({"points": [[1, 1], [3, 1]], "elevation": 1})),
            ("countertop", "level", json!({"polygon": [[1, 1], [3, 1], [3, 2], [1, 2]], "elevation": 0.9, "thickness": 0.04})),
            ("cabinet", "level", json!({"kind": "base", "at": [2, 2]})),
            ("fixture", "level", json!({"kind": "sink", "at": [2, 2]})),
            ("lightfixture", "level", json!({"at": [2, 2]})),
            ("library.place", "level", json!({"item": "armchair", "at": [2, 2]})),
            ("window", "level", json!({"wall": "w0", "offset": 2, "sill": 1, "height": 1})),
            ("niche", "level", json!({"wall": "w0", "offset": 2})),
            ("outlet", "level", json!({"wall": "w0", "offset": 2, "kind": "duplex", "side": "left"})),
            ("switch", "level", json!({"wall": "w0", "offset": 2, "kind": "dimmer", "side": "left"})),
            ("backsplash", "level", json!({"wall": "w0"})),
            ("dimauto", "level", json!({})),
            ("build3d", "level", json!({"ceilingHeight": [[2, 2]]})),
            ("planview", "level", json!({"name": "P"})),
            ("schedule", "level", json!({"kind": "door"})),
            ("camera", "level", json!({"save": "O", "kind": "overview"})),
            ("elevation", "level", json!({"room": "r0", "side": "south"})),
        ]
    }

    /// The level is read, before anything else of it is judged: a call that is refused for another
    /// reason on one level is refused in the same words however the level is written.
    #[test]
    fn every_command_reads_a_level_the_same_way() {
        let mut wrong = Vec::new();
        for (cmd, key, base) in calls() {
            let run = |level: &Value| {
                let mut p = base.clone();
                p[key] = level.clone();
                let mut reply = house().execute(cmd, &p).map_err(|e| e.to_string());
                // How long it took is not about the level.
                if let Ok(Value::Object(o)) = &mut reply {
                    o.remove("rebuildMs");
                }
                reply
            };
            for (index, same) in [
                (0, vec![json!("Level 1"), json!("LEVEL 1"), json!("0"), json!(0.0)]),
                (1, vec![json!("Upper Floor"), json!(" upper floor "), json!("1")]),
            ] {
                let by_index = run(&json!(index));
                for level in same {
                    let by_name = run(&level);
                    if by_name != by_index {
                        wrong.push(format!("{cmd} {key} {level}: {by_name:?}, but {index}: {by_index:?}"));
                    }
                }
                if let Some(e) = by_index.err().filter(|e| e.contains("unknown level")) {
                    wrong.push(format!("{cmd} {index}: {e}"));
                }
            }
            for level in [json!("Attic"), json!(7), json!("7"), json!(-1), json!(0.5), json!(true), json!([0]), json!({"index": 0}), json!("")] {
                match run(&level) {
                    Ok(r) => wrong.push(format!("{cmd} took {key} {level}: {r}")),
                    Err(e) if e.contains(&format!("`{key}`")) || e.contains("is not a parameter") => {}
                    Err(e) => wrong.push(format!("{cmd} {level}: {e}")),
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
