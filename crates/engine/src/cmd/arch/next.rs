//! `arch.next` — the next object under a plan point.

use cadcraft_doc::Handle;
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const CMD: &str = "arch.next";

fn point(v: &Value) -> Option<Vec2> {
    let a = v.as_array()?;
    if a.len() < 2 {
        return None;
    }
    let (x, y) = (a[0].as_f64()?, a[1].as_f64()?);
    (x.is_finite() && y.is_finite()).then_some(Vec2::new(x, y))
}

fn reach_param(v: Option<&Value>) -> Result<Option<f64>> {
    match v {
        None => Ok(None),
        Some(v) => {
            let r = v.as_f64().filter(|r| r.is_finite() && *r >= 0.0).ok_or_else(|| bad(CMD, "`reach` must be a number 0 or greater".to_string()))?;
            Ok(Some(r.min(10.0)))
        }
    }
}

fn default_reach(s: &Session) -> f64 {
    (s.pixel_size() * s.settings.pickbox as f64 * 1.5).min(10.0)
}

fn key(h: Handle) -> String {
    format!("{h:?}")
}

fn kind(model: &cadcraft_doc::arch::ArchModel, h: Handle) -> &'static str {
    for w in &model.walls {
        if cadcraft_doc::arch::arch_handle(w.id) == h {
            return "wall";
        }
    }
    for o in &model.openings {
        if cadcraft_doc::arch::opening_handle(o.id) == h {
            return "opening";
        }
    }
    for r in &model.rooms {
        if cadcraft_doc::room_handle(r.id) == h {
            return "room";
        }
    }
    for r in &model.roofs {
        if cadcraft_doc::arch::arch_handle(r.id) == h {
            return "roof";
        }
    }
    for c in &model.cabinets {
        if cadcraft_doc::arch::cabinet_handle(c.id) == h {
            return "cabinet";
        }
    }
    for f in &model.fixtures {
        if cadcraft_doc::arch::fixture_handle(f.id) == h {
            return "fixture";
        }
    }
    for f in &model.furnishings {
        if cadcraft_doc::arch::furnishing_handle(f.id) == h {
            return "furnishing";
        }
    }
    "entity"
}

fn label(model: &cadcraft_doc::arch::ArchModel, h: Handle) -> String {
    for w in &model.walls {
        if cadcraft_doc::arch::arch_handle(w.id) == h {
            return format!("w{}", w.id.0);
        }
    }
    for o in &model.openings {
        if cadcraft_doc::arch::opening_handle(o.id) == h {
            return format!("o{}", o.id.0);
        }
    }
    for r in &model.rooms {
        if cadcraft_doc::room_handle(r.id) == h {
            return format!("r{}", r.id.0);
        }
    }
    for r in &model.roofs {
        if cadcraft_doc::arch::arch_handle(r.id) == h {
            return format!("r{}", r.id.0);
        }
    }
    for c in &model.cabinets {
        if cadcraft_doc::arch::cabinet_handle(c.id) == h {
            return format!("cb{}", c.id.0);
        }
    }
    for f in &model.fixtures {
        if cadcraft_doc::arch::fixture_handle(f.id) == h {
            return format!("fx{}", f.id.0);
        }
    }
    for f in &model.furnishings {
        if cadcraft_doc::arch::furnishing_handle(f.id) == h {
            return format!("f{}", f.id.0);
        }
    }
    key(h)
}

fn run_next(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(at) = point(p.get("at").ok_or_else(|| bad(CMD, "`at` is required".to_string()))?) else {
        return Err(bad(CMD, "`at` must be [x,y]".to_string()));
    };
    let reach = reach_param(p.get("reach"))?.unwrap_or_else(|| default_reach(s));
    let Some(doc) = s.doc().ok() else {
        return Err(bad(CMD, "no drawing is open".to_string()));
    };

    let mut candidates: Vec<Handle> = Vec::new();
    for h in s.pick_candidates(at) {
        if !candidates.iter().any(|old| key(*old) == key(h)) {
            candidates.push(h);
        }
    }
    for h in cadcraft_arch::plan_hit::all_at(&doc.arch, at, reach) {
        if !candidates.iter().any(|old| key(*old) == key(h)) {
            candidates.push(h);
        }
    }
    if candidates.is_empty() {
        return Err(bad(CMD, "`at`: nothing lies there".to_string()));
    }

    let selected: Vec<String> = s.state().ok().map(|state| state.selection.iter().map(|h| key(*h)).collect()).unwrap_or_default();
    let chosen = if selected.len() == 1 {
        let at = selected[0].as_str();
        candidates.iter().position(|h| key(*h) == at).map(|i| candidates[(i + 1) % candidates.len()]).unwrap_or(candidates[0])
    } else {
        candidates[0]
    };

    let (id, kind_name) = {
        let model = &doc.arch;
        (label(model, chosen), kind(model, chosen))
    };
    let of = [id.clone()];
    s.set_selection(vec![chosen]);
    Ok(json!({
        "id": if kind_name == "entity" { key(chosen) } else { id },
        "kind": kind_name,
        "of": of,
        "handle": key(chosen),
    }))
}

/// Command specs for this module.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "Next Object Here", run_next).noundo().params("{at: [x,y], reach?: m}")]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use serde_json::json;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6], [0, 0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 4})).unwrap();
        s
    }

    #[test]
    fn door_then_wall_then_room_and_round_again() {
        let mut s = house();
        let mut seen = Vec::new();
        for _ in 0..4 {
            let reply = s.execute("arch.next", &json!({"at": [4, 0], "reach": 0.2})).unwrap();
            seen.push(reply["kind"].as_str().unwrap().to_string());
        }
        assert_eq!(seen, ["opening", "wall", "room", "opening"]);
    }

    #[test]
    fn the_next_object_takes_no_undo_step() {
        let mut s = house();
        let before = s.doc().unwrap().clone();
        s.execute("arch.next", &json!({"at": [4, 0], "reach": 0.2})).unwrap();
        let after = s.doc().unwrap();
        assert_eq!(before.arch, after.arch);
    }
}
