//! `arch.status`: the remodel status of objects (phase 39). `ids` is a list of object ids
//! (`w4`, `o0`, `s0`, `cb0`, `fx0`, `pt0`, `r0` for a deck or a roof, or `kind/id`) or `"all"`;
//! `status` is `existing`, `demolish`, `new` or `none`, which takes the mark away. Every id is
//! checked before anything is written, so a refused call changes nothing; a successful one is
//! one undo step. The mark is kept in [`ArchModel::statuses`](cadcraft_doc::arch::ArchModel);
//! what is drawn afterwards in a marked drawing is marked new by [`settle`], after the command.

use std::collections::BTreeSet;

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ArchModel, ObjectStatus, is_status_kind};
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

/// The kinds that carry a status, as `ArchObject::kind` spells them.
const STATUS_KINDS: [&str; 8] = ["wall", "opening", "roof", "stair", "cabinet", "fixture", "post", "room"];

/// Command specs for the remodel status.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("arch.status", "Object Status", run), CommandSpec::new("arch.demolition", "Demolition List", run_demolition)]
}

/// The list of what is to be demolished: walls with their length and face area, and how many
/// of each other kind reads as demolished. Read-only; [`cadcraft_arch::status_list::by_status`]
/// is the pure function behind it.
fn run_demolition(s: &mut Session, _p: &Value) -> Result<Value> {
    let summary = cadcraft_arch::status_list::by_status(&s.doc()?.arch, ObjectStatus::Demolish);
    Ok(json!({
        "status": "demolish",
        "walls": summary.walls.iter().map(|w| json!({
            "id": cadcraft_doc::arch::wall_label(w.id),
            "length": w.length,
            // `area` is the face area with the openings still in it; `netArea` takes
            // the openings that go with the wall out of it.
            "area": w.area,
            "netArea": w.net_area,
        })).collect::<Vec<_>>(),
        "openings": summary.openings,
        "stairs": summary.stairs,
        "cabinets": summary.cabinets,
        "fixtures": summary.fixtures,
        "roofs": summary.roofs,
        "posts": summary.posts,
        "decks": summary.decks,
    }))
}

/// The status a word names, or a refusal naming the word.
fn parse_status(word: &str) -> Result<ObjectStatus> {
    ObjectStatus::parse(word).ok_or_else(|| bad("arch.status", format!("unknown status `{word}` (existing, demolish, new, none)")))
}

/// One id as written, as `(kind, id)` of an object that carries a status. A bare `r{n}` is the
/// deck room `r{n}` when there is one, else the roof `r{n}`; a kind without a status, or an
/// object that is not there, is refused with the id as written.
fn resolve(model: &ArchModel, raw: &str) -> Result<(&'static str, ArchId)> {
    let raw = raw.trim();
    let (kind, label, qualified) = match raw.split_once('/') {
        Some((kind, label)) if is_status_kind(kind) => (STATUS_KINDS.iter().find(|k| **k == kind).copied().unwrap_or(""), label.trim(), true),
        Some((kind, _)) if !kind.is_empty() => {
            return Err(bad(
                "arch.status",
                format!("`{raw}` is a {kind}, which has no status (wall, opening, roof, stair, cabinet, fixture, post or a deck)"),
            ));
        }
        _ => (prefix_kind(raw), raw, false),
    };
    let Some(id) = parse_label(kind, label) else {
        return Err(bad("arch.status", format!("unknown object `{raw}`")));
    };
    if kind == "room" {
        // A bare r{n} is the deck room when there is one, else the roof; a room that is no
        // deck carries no status.
        if model.room(id).is_some_and(|room| room.room_type == cadcraft_doc::arch::RoomType::Deck) {
            return Ok(("room", id));
        }
        if model.room(id).is_some() || qualified {
            if model.room(id).is_some() && model.roofs.iter().any(|r| r.id == id) {
                return Err(bad("arch.status", format!("`{raw}` is a room and a roof: write `roof/r{}` for the roof; a room has no status", id.0)));
            }
            return Err(bad("arch.status", format!("`{raw}` is a room, which has no status")));
        }
        if model.roofs.iter().any(|r| r.id == id) {
            return Ok(("roof", id));
        }
        return Err(bad("arch.status", format!("unknown object `{raw}`")));
    }
    if !model.has_status_object(kind, id) {
        return Err(bad("arch.status", format!("unknown object `{raw}`")));
    }
    Ok((kind, id))
}

/// The kind a bare id's prefix names.
fn prefix_kind(raw: &str) -> &'static str {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("cb") {
        "cabinet"
    } else if lower.starts_with("fx") {
        "fixture"
    } else if lower.starts_with("pt") {
        "post"
    } else if lower.starts_with('w') {
        "wall"
    } else if lower.starts_with('o') {
        "opening"
    } else if lower.starts_with('s') {
        "stair"
    } else if lower.starts_with('r') {
        // A bare r{n} is a deck room or a roof: which one is there decides.
        "room"
    } else {
        ""
    }
}

/// The id of `label` of `kind`, or `None` when the label does not spell it.
fn parse_label(kind: &str, label: &str) -> Option<ArchId> {
    let prefix = match kind {
        "wall" => "w",
        "opening" => "o",
        "roof" | "room" => "r",
        "stair" => "s",
        "cabinet" => "cb",
        "fixture" => "fx",
        "post" => "pt",
        _ => return None,
    };
    let digits = label.strip_prefix(prefix).or_else(|| label.strip_prefix(&prefix.to_ascii_uppercase()))?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().map(ArchId)
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arch.status";
    let Some(ids) = p.get("ids").filter(|v| !v.is_null()) else {
        return Err(bad(CMD, "`ids` is required"));
    };
    let Some(status_raw) = p.get("status").and_then(Value::as_str).filter(|w| !w.trim().is_empty()) else {
        return Err(bad(CMD, "`status` is required (existing, demolish, new, none)"));
    };
    let status = if status_raw.trim().eq_ignore_ascii_case("none") { None } else { Some(parse_status(status_raw)?) };
    // Resolve everything first: one bad id refuses the whole call.
    let resolved: Vec<(&'static str, ArchId)> = {
        let model = &s.doc()?.arch;
        if let Some(all) = ids.as_str() {
            if all.trim().eq_ignore_ascii_case("all") {
                model.status_objects()
            } else {
                return Err(bad(CMD, format!("`ids` is `{all}`: a list of object ids, or \"all\"")));
            }
        } else {
            let Some(list) = ids.as_array() else {
                return Err(bad(CMD, "`ids` must be a list of object ids, or \"all\""));
            };
            if list.is_empty() {
                return Err(bad(CMD, "`ids` is empty: give at least one object id, or \"all\""));
            }
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut out = Vec::new();
            for item in list {
                let Some(raw) = item.as_str() else {
                    return Err(bad(CMD, format!("`ids` holds {item}, not an object id such as \"w4\"")));
                };
                let (kind, id) = resolve(model, raw)?;
                let key = ArchModel::status_key(kind, id).unwrap_or_default();
                if seen.insert(key) {
                    out.push((kind, id));
                }
            }
            out
        }
    };
    let d = s.doc_mut()?;
    for (kind, id) in &resolved {
        d.arch.set_status(kind, *id, status.clone());
    }
    d.touch_arch();
    let labels: Vec<String> = resolved.iter().filter_map(|&(kind, id)| ArchModel::status_key(kind, id)).collect();
    Ok(json!({ "status": status_raw.trim().to_ascii_lowercase(), "ids": labels }))
}

/// After a command: marks of objects that are gone go with them, and what the command made in a
/// drawing that already had marks is new. Runs inside the command's own undo step. What is new
/// and the open plan view does not show (an as-built or demolition view) is said once, in the
/// history, so drawing in such a view never looks like nothing happened.
pub(crate) fn settle(s: &mut Session, before: Option<&std::sync::Arc<crate::doc::Drawing>>) {
    let (Some(before), Ok(st)) = (before, s.state_mut()) else { return };
    if std::sync::Arc::ptr_eq(before, &st.doc) || before.arch_revision == st.doc.arch_revision {
        return;
    }
    if before.arch.statuses.is_empty() && st.doc.arch.statuses.is_empty() {
        return;
    }
    let said = {
        let before_objects: std::collections::HashSet<(&str, cadcraft_doc::ArchId)> = before.arch.status_objects().into_iter().collect();
        let d = std::sync::Arc::make_mut(&mut st.doc);
        if d.arch.settle_statuses(&before.arch) {
            d.touch_arch();
        }
        let Some(view) = cadcraft_arch::plan::active_view(&d.arch).cloned() else { return };
        if !matches!(view.stage, Some(cadcraft_doc::arch::PlanViewStage::AsBuilt) | Some(cadcraft_doc::arch::PlanViewStage::Demolition)) {
            return;
        }
        let mut kinds: Vec<&'static str> = Vec::new();
        for (kind, id) in d.arch.status_objects() {
            if before_objects.contains(&(kind, id)) || d.arch.effective_status(kind, id) != Some(ObjectStatus::New) {
                continue;
            }
            let word = if kind == "room" { "deck" } else { kind };
            if !kinds.contains(&word) {
                kinds.push(word);
            }
        }
        if kinds.is_empty() {
            return;
        }
        if kinds.len() == 1 {
            format!("This {} is new work: the plan view {} does not show it.", kinds[0], view.name)
        } else {
            format!("These {} are new work: the plan view {} does not show them.", kinds.join(" and "), view.name)
        }
    };
    s.echo(said);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::json;

    use super::*;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2})).unwrap();
        s.execute("wall", &json!({"points": [[6, 0], [6, 8]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn wall_status(s: &mut Session, id: &str) -> Option<String> {
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        v["walls"].as_array().unwrap().iter().find(|w| w["id"] == id).and_then(|w| w["status"].as_str().map(str::to_string))
    }

    fn undo_depth(s: &Session) -> usize {
        s.state().unwrap().undo.len()
    }

    #[test]
    fn marking_and_reading_back_is_one_undo_step() {
        let mut s = house();
        assert_eq!(wall_status(&mut s, "w4"), None);
        let depth = undo_depth(&s);
        let r = s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        assert_eq!(r["ids"], json!(["wall/w4"]));
        assert_eq!((wall_status(&mut s, "w4").as_deref(), wall_status(&mut s, "w0").as_deref()), (Some("demolish"), Some("existing")));
        assert_eq!(undo_depth(&s), depth + 1);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(wall_status(&mut s, "w4"), None);
    }

    #[test]
    fn a_wall_drawn_after_a_mark_is_new_and_a_window_follows_its_wall() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("wall", &json!({"points": [[3, 0], [3, 8]], "thickness": 0.1})).unwrap();
        assert_eq!(wall_status(&mut s, "w5").as_deref(), Some("new"));
        s.execute("window", &json!({"wall": "w4", "offset": 2.0, "width": 1.0, "height": 1.2})).unwrap();
        let v = s.execute("arch.inspect", &json!({"openings": true})).unwrap();
        assert_eq!(v["openings"][0]["status"], "demolish");
    }

    #[test]
    fn a_refused_call_changes_nothing() {
        let mut s = house();
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        for p in [
            json!({"ids": ["w99"], "status": "demolish"}),
            json!({"ids": ["w0"], "status": "gone"}),
            json!({"ids": [], "status": "new"}),
            json!({"ids": ["w0", "w99"], "status": "demolish"}),
            json!({"ids": ["r0"], "status": "new"}),
            json!({"ids": ["d0"], "status": "new"}),
            json!({"ids": [3], "status": "new"}),
            json!({"ids": ["w0"]}),
            json!({"status": "new"}),
            json!({"ids": "w0", "status": "new"}),
        ] {
            assert!(s.execute("arch.status", &p).is_err(), "{p}");
        }
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
        let e = s.execute("arch.status", &json!({"ids": ["w99"], "status": "demolish"})).unwrap_err().to_string();
        assert!(e.contains("w99"), "{e}");
    }

    #[test]
    fn all_and_none_take_and_clear_every_mark() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": "all", "status": "new"})).unwrap();
        assert_eq!(wall_status(&mut s, "w0").as_deref(), Some("new"));
        s.execute("arch.status", &json!({"ids": "all", "status": "none"})).unwrap();
        assert_eq!(wall_status(&mut s, "w0"), None);
        assert!(s.doc().unwrap().arch.statuses.is_empty());
    }

    #[test]
    fn a_wall_drawn_while_a_stage_view_is_open_says_it_is_not_shown() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        s.execute("planview", &json!({"name": "Demolition", "stage": "demolition"})).unwrap();
        let mark = s.log_mark();
        s.execute("wall", &json!({"points": [[3, 0], [3, 8]], "thickness": 0.2})).unwrap();
        let said: Vec<&str> = s.log_since(mark).iter().map(String::as_str).collect();
        assert!(
            said.iter().any(|l| l.contains("new work") && l.contains("Demolition") && l.contains("does not show")),
            "the unseen wall is said once, in the history: {said:?}"
        );
        assert_eq!(said.iter().filter(|l| l.contains("does not show")).count(), 1);
        // The new view shows it, so nothing is said there.
        s.execute("planview", &json!({"name": "New Work", "stage": "new"})).unwrap();
        let mark = s.log_mark();
        s.execute("wall", &json!({"points": [[4, 0], [4, 8]], "thickness": 0.2})).unwrap();
        assert!(s.log_since(mark).iter().all(|l| !l.contains("does not show")), "a wall in the new view is shown: {:?}", s.log_since(mark));
        // And with no stage view open.
        s.execute("planview.close", &json!({"name": "New Work"})).unwrap();
        s.execute("planview.close", &json!({"name": "Demolition"})).unwrap();
        let mark = s.log_mark();
        s.execute("wall", &json!({"points": [[5, 0], [5, 8]], "thickness": 0.2})).unwrap();
        assert!(s.log_since(mark).iter().all(|l| !l.contains("does not show")), "no stage view, no warning: {:?}", s.log_since(mark));
    }

    #[test]
    fn the_demolition_list_gives_a_wall_less_its_two_half_thicknesses() {
        let mut s = house();
        s.execute("arch.status", &json!({"ids": ["w4"], "status": "demolish"})).unwrap();
        let r = s.execute("arch.demolition", &json!({})).unwrap();
        assert_eq!(r["status"], "demolish");
        assert_eq!(r["walls"].as_array().map(Vec::len), Some(1));
        assert_eq!(r["walls"][0]["id"], "w4");
        assert!((r["walls"][0]["length"].as_f64().unwrap() - 7.8).abs() < 1e-9);
        assert!((r["walls"][0]["area"].as_f64().unwrap() - 7.8 * 2.7).abs() < 1e-9, "area is gross, openings in it");
        assert!((r["walls"][0]["netArea"].as_f64().unwrap() - 7.8 * 2.7).abs() < 1e-9, "no opening in it: net is gross");
        assert_eq!(r["openings"], 0);
    }

    #[test]
    fn a_deck_room_takes_a_status_and_a_room_does_not() {
        let mut s = Session::new();
        s.execute("deck", &json!({"polygon": [[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]], "name": "Back Deck"})).unwrap();
        let deck = s.doc().unwrap().arch.rooms.iter().find(|r| r.room_type == cadcraft_doc::arch::RoomType::Deck).unwrap().id;
        let r = s.execute("arch.status", &json!({"ids": [format!("r{}", deck.0)], "status": "new"})).unwrap();
        assert_eq!(r["status"], "new");
        // The next roomdetect room is no deck.
        let mut s2 = house();
        assert!(s2.execute("arch.status", &json!({"ids": ["r0"], "status": "new"})).is_err());
    }
}
