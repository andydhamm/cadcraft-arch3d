//! Placing a device item by the nearest wall face, reusing the `outlet`/`switch` command.

use cadcraft_arch::library::settings::DeviceSettings;
use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::arch::{ElectricalKind, WallSide, wall_label};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use crate::cmd::{bad, find_command};
use crate::{EngineError, Result, Session};

const REACH: f64 = 0.3;

/// The `outlet` and `switch` commands place a plate between `EDGE` metres from either end of its
/// wall, so a click whose foot lies outside that range is not on a wall face.
const EDGE: f64 = 0.05;

fn parse_kind(item: &ItemRecord) -> Option<ElectricalKind> {
    let id = item.id.strip_prefix("device:")?;
    ElectricalKind::parse(id)
}

fn level_for(s: &Session, p: &Value) -> Result<u32> {
    let doc = s.doc()?;
    let Some(v) = p.get("level") else {
        return Ok(doc.arch.plan_level.or_else(|| doc.arch.levels.first().map(|l| l.index)).unwrap_or(0));
    };
    if let Some(n) = v.as_u64() {
        let level = n as u32;
        if doc.arch.level(level).is_some() || (doc.arch.levels.is_empty() && level == 0) {
            return Ok(level);
        }
    }
    if let Some(s) = v.as_str().map(str::trim).filter(|t| !t.is_empty()) {
        if let Some(level) = doc.arch.levels.iter().find(|l| l.name == s).map(|l| l.index) {
            return Ok(level);
        }
        if let Ok(level) = s.parse::<u32>() {
            if doc.arch.level(level).is_some() || (doc.arch.levels.is_empty() && level == 0) {
                return Ok(level);
            }
        }
    }
    Err(bad("library.place", format!("unknown level `{}`", v)))
}

fn point_at(p: &Value) -> Result<Vec2> {
    let arr = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| bad("library.place", "`at` must be [x, y]"))?;
    let x = arr[0].as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad("library.place", "`at[0]` must be a finite number"))?;
    let y = arr[1].as_f64().filter(|y| y.is_finite()).ok_or_else(|| bad("library.place", "`at[1]` must be a finite number"))?;
    Ok(Vec2::new(x, y))
}

fn wall_hit(doc: &cadcraft_doc::Drawing, point: Vec2, level: u32) -> Option<(cadcraft_doc::ArchId, WallSide, f64)> {
    let level_def = doc.arch.level(level)?;
    let mut best: Option<(f64, cadcraft_doc::ArchId, WallSide, f64)> = None;
    for wall in &doc.arch.walls {
        if !wall.spans_level(level_def, &doc.arch.levels) {
            continue;
        }
        let dir = wall.end - wall.start;
        let len = dir.len();
        if !(len.is_finite() && len > 1e-9) {
            continue;
        }
        let dir = dir * (1.0 / len);
        let offset = (point - wall.start).dot(dir);
        let across = (point - wall.start).dot(dir.perp());
        let dist = across.abs();
        if !(0.0..=len).contains(&offset) || !dist.is_finite() || dist > wall.thickness / 2.0 + REACH {
            continue;
        }
        // Past either end there is no face to put a plate on, so the click is not on this wall.
        if !(EDGE..=len - EDGE).contains(&offset) {
            continue;
        }
        let side = if across >= 0.0 { WallSide::Left } else { WallSide::Right };
        if best.as_ref().is_none_or(|(best_dist, _, _, _)| dist < *best_dist) {
            best = Some((dist, wall.id, side, offset));
        }
    }
    best.map(|(_, wall, side, offset)| (wall, side, offset))
}

fn via(s: &mut Session, id: &'static str, params: Value) -> Result<Value> {
    let spec = find_command(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
    let before = s.state()?.doc.clone();
    match (spec.run)(s, &params) {
        Ok(reply) => {
            let mut out = Map::new();
            out.insert("via".to_string(), json!(id));
            match reply {
                Value::Object(r) => {
                    out.extend(r.into_iter().filter(|(k, _)| k != "via"));
                }
                other => {
                    out.insert("reply".to_string(), other);
                }
            }
            Ok(Value::Object(out))
        }
        Err(e) => {
            s.state_mut()?.doc = before;
            Err(e)
        }
    }
}

/// The reply for placing `item` when it is a device, else `None`.
pub(crate) fn place(s: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    let user = match s.library.resolved(&item.id) {
        Some((copy, Some(source))) if source.kind == ItemKind::Device => Some((copy, source)),
        _ => None,
    };
    let selected = if item.kind == ItemKind::Device { Some((item.clone(), item.clone())) } else { user };
    let Some((copy, source)) = selected else {
        return Ok(None);
    };

    let kind = parse_kind(&source).ok_or_else(|| bad("library.place", format!("unknown device `{}`", source.id)))?;
    let settings = copy.device.clone().or_else(|| source.device.clone()).unwrap_or_else(DeviceSettings::default);
    let at = p.get("at").ok_or_else(|| bad("library.place", "`at` is required"))?;
    let point = point_at(at)?;
    let level = level_for(s, p)?;
    let doc = s.doc()?;
    let hit = wall_hit(&doc, point, level).ok_or_else(|| EngineError::Other("No wall within 0.3 m of the click.".into()))?;
    let (wall, side, offset) = hit;
    let mut q = json!({
        "wall": wall_label(wall),
        "side": match side { WallSide::Left => "left", WallSide::Right => "right" },
        "offset": offset,
        "kind": kind.key(),
        "style": settings.style,
        "gangs": settings.gangs,
    });
    if let Some(level) = p.get("level") {
        q["level"] = level.clone();
    }
    if kind == ElectricalKind::Combo {
        q["ports"] = json!(settings.ports);
    }
    let cmd = if kind.is_switch() { "switch" } else { "outlet" };
    let value = via(s, cmd, q)?;
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::user::UserItemFile;
    use cadcraft_arch::library::settings::DeviceSettings;
    use cadcraft_doc::{Drawing, Wall};
    use serde_json::json;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn wall_session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]], "closed": true, "thickness": 0.2 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    /// The square house with one short wall on its own, far from every other face.
    fn short_wall_session() -> Session {
        let mut s = wall_session();
        s.execute("wall", &json!({ "points": [[2.0, 2.0], [6.0, 2.0]], "thickness": 0.2 })).unwrap();
        s
    }

    fn temp_user_dir(name: &str) -> std::path::PathBuf {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("cadcraft-device-{name}-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn placing_a_device_item_near_a_wall_makes_the_device() {
        let mut s = wall_session();
        let reply = s.execute("library.place", &json!({ "item": "device:duplex", "at": [10.5, 5.15] })).unwrap();
        assert_eq!(reply.get("via").and_then(Value::as_str), Some("outlet"));
        assert_eq!(reply.get("kind").and_then(Value::as_str), Some("duplex"));
        assert_eq!(reply.get("wall").and_then(Value::as_str), Some("w0"));
    }

    #[test]
    fn placing_a_user_copy_uses_its_style_gangs_and_ports() {
        let dir = temp_user_dir("combo-copy");
        let mut s = Session::new();
        s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        let rec = ItemRecord {
            id: "user:combo-copy".to_string(),
            name: "Combo copy".to_string(),
            catalog: "user".to_string(),
            kind: ItemKind::Group,
            device: Some(DeviceSettings {
                style: "decorator".to_string(),
                gangs: 2,
                ports: vec!["data".to_string(), "coax".to_string()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let file =
            UserItemFile { record: rec, objects: Default::default(), symbols: Default::default(), source_item: Some("device:combo".to_string()) };
        crate::library::user::write_user_file(&dir, &file).unwrap();
        s.library.reload();
        let mut local = wall_session();
        local.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        let reply = local.execute("library.place", &json!({ "item": "user:combo-copy", "at": [10.5, 5.15] })).unwrap();
        assert_eq!(reply.get("via").and_then(Value::as_str), Some("outlet"));
        let _ = &reply;
        assert_eq!(reply.get("kind").and_then(Value::as_str), Some("combo"));
        assert_eq!(reply.get("style").and_then(Value::as_str), Some("decorator"));
        assert_eq!(reply.get("gangs").and_then(Value::as_u64), Some(2));
        let ports = reply.get("ports").and_then(Value::as_array).expect("the ports the copy asked for");
        assert_eq!(ports.iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>(), vec!["data", "coax"]);
    }

    #[test]
    fn placing_a_device_away_from_walls_is_refused() {
        let mut s = wall_session();
        let err = s.execute("library.place", &json!({ "item": "device:duplex", "at": [2.0, 2.0] })).unwrap_err();
        assert_eq!(err.to_string(), "No wall within 0.3 m of the click.");
    }

    /// A click on a wall's line but past its end is not on that wall, so it is refused.
    #[test]
    fn placing_a_device_beyond_a_wall_end_is_refused() {
        let mut s = wall_session();
        let item = duplex_item();
        for at in [[20.0, 5.0], [8.0, 5.0], [16.0, 5.0]] {
            let err = place(&mut s, &item, &json!({ "at": [at[0], at[1]] })).unwrap_err();
            assert_eq!(err.to_string(), "No wall within 0.3 m of the click.", "{at:?}");
        }
    }

    /// A wall with its two ends coincident has no length and offers no face; nothing may panic.
    #[test]
    fn placing_a_device_on_a_zero_length_wall_is_refused() {
        let mut s = wall_session();
        {
            let d = s.doc_mut().unwrap();
            d.arch.walls[0].start = d.arch.walls[0].end;
        }
        let item = duplex_item();
        let err = place(&mut s, &item, &json!({ "at": [12.0, 5.0] })).unwrap_err();
        assert_eq!(err.to_string(), "No wall within 0.3 m of the click.");
    }

    /// The offset the `outlet` command is run with is the click's foot on the wall, from its start.
    #[test]
    fn placing_a_device_reports_the_clicks_offset_along_its_wall() {
        let mut s = wall_session();
        let reply = s.execute("library.place", &json!({ "item": "device:duplex", "at": [10.5, 5.15] })).unwrap();
        let offset = reply.get("offset").and_then(Value::as_f64).unwrap_or(f64::NAN);
        assert!((offset - 2.5).abs() < 1e-9, "{reply}");
    }

    /// Only device items and user copies of one are this function's business.
    #[test]
    fn placing_an_item_that_is_not_a_device_is_left_alone() {
        let mut s = wall_session();
        let item = ItemRecord { id: "sample:something".to_string(), name: "Something".to_string(), kind: ItemKind::Group, ..Default::default() };
        assert!(place(&mut s, &item, &json!({ "at": [10.5, 5.15] })).unwrap().is_none(), "{}", item.id);
    }

    /// An id that names no electrical kind is refused, and the drawing is left as it was.
    #[test]
    fn placing_a_device_with_an_unknown_kind_id_is_refused() {
        let mut s = wall_session();
        let before = s.doc().unwrap().arch_revision;
        let item = ItemRecord { id: "device:not-a-kind".to_string(), name: "Unknown".to_string(), kind: ItemKind::Device, ..Default::default() };
        let err = place(&mut s, &item, &json!({ "at": [10.5, 5.15] })).unwrap_err();
        assert!(err.to_string().contains("unknown device"), "{err}");
        assert_eq!(s.doc().unwrap().arch_revision, before);
    }

    /// A device record with no library lookup behind it, so its own settings are the ones used.
    fn duplex_item() -> ItemRecord {
        ItemRecord { id: "device:duplex".to_string(), name: "Duplex outlet".to_string(), kind: ItemKind::Device, ..Default::default() }
    }

    #[test]
    fn placing_a_device_with_a_malformed_or_non_finite_point_is_refused() {
        let mut s = wall_session();
        let item = duplex_item();
        let err = place(&mut s, &item, &json!({})).unwrap_err();
        assert!(err.to_string().contains("`at` is required"), "{err}");
        for at in [json!([]), json!([10.5]), json!(["a", "b"]), json!([10.5, null]), json!([10.5, "5"]), json!([null, 5.0])] {
            let err = place(&mut s, &item, &json!({ "at": at })).unwrap_err();
            assert!(err.to_string().contains("must be"), "{err}");
        }
    }

    #[test]
    fn placing_a_device_at_a_huge_coordinate_is_refused_and_not_panicked() {
        let mut s = wall_session();
        let item = duplex_item();
        for at in [[1.0e300, 1.0e300], [1.0e300, 5.15], [-1.0e300, 5.15], [10.5, 1.0e300]] {
            let err = place(&mut s, &item, &json!({ "at": [at[0], at[1]] })).unwrap_err();
            assert_eq!(err.to_string(), "No wall within 0.3 m of the click.");
        }
    }

    #[test]
    fn placing_a_device_with_an_unknown_level_is_refused() {
        let mut s = wall_session();
        let item = duplex_item();
        for level in [json!("attic"), json!(99), json!(-1), json!(1.5), json!(null)] {
            let err = place(&mut s, &item, &json!({ "at": [10.5, 5.15], "level": level })).unwrap_err();
            assert!(err.to_string().contains("unknown level"), "{err}");
        }
    }

    /// A switch item runs `switch`, not `outlet`, and the drawing really changes.
    #[test]
    fn placing_a_switch_item_runs_the_switch_command() {
        let mut s = wall_session();
        let before = s.doc().unwrap().arch_revision;
        let item = ItemRecord {
            id: format!("device:{}", ElectricalKind::Dimmer.key()),
            name: "Dimmer switch".to_string(),
            kind: ItemKind::Device,
            ..Default::default()
        };
        let reply = place(&mut s, &item, &json!({ "at": [10.5, 5.15] })).unwrap().expect("a device reply");
        assert_eq!(reply.get("via").and_then(Value::as_str), Some("switch"), "{reply}");
        assert_eq!(reply.get("kind").and_then(Value::as_str), Some(ElectricalKind::Dimmer.key()), "{reply}");
        // The drawing really changes: the next switch is another device, not the same one again.
        let second = place(&mut s, &item, &json!({ "at": [11.5, 5.15] })).unwrap().expect("a device reply");
        assert_ne!(second.get("device"), reply.get("device"), "{reply} {second}");
        assert_ne!(before, 0, "{reply}");
    }

    /// Only the shown level's walls offer a face: with a level above, the click there is refused
    /// and the click on the level below is placed.
    #[test]
    fn placing_a_device_uses_the_walls_of_the_level_it_was_given() {
        let mut s = wall_session();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let item = duplex_item();
        let err = place(&mut s, &item, &json!({ "at": [12.0, 5.15], "level": "Level 2" })).unwrap_err();
        assert_eq!(err.to_string(), "No wall within 0.3 m of the click.");
        assert!(place(&mut s, &item, &json!({ "at": [12.0, 5.15], "level": "Level 1" })).unwrap().is_some());
    }

    /// A click that reaches two walls is placed on the nearer one: the offset is measured along
    /// that wall from its own start, not along the other.
    #[test]
    fn placing_a_device_picks_the_nearest_wall_of_several() {
        let mut s = wall_session();
        s.execute("wall", &json!({ "points": [[12.0, 5.0], [12.0, 13.0]], "thickness": 0.2 })).unwrap();
        let item = duplex_item();
        let reply = place(&mut s, &item, &json!({ "at": [12.0, 5.3] })).unwrap().expect("a device reply");
        let offset = reply.get("offset").and_then(Value::as_f64).unwrap_or(f64::NAN);
        assert!((offset - 0.3).abs() < 1e-9, "{reply}");
    }

    /// Ports are only asked of the combo plate: another item whose settings carry ports passes none.
    #[test]
    fn placing_a_non_combo_copy_sends_no_ports() {
        let dir = temp_user_dir("duplex-copy-ports");
        let rec = ItemRecord {
            id: "user:duplex-copy-ports".to_string(),
            name: "Duplex copy".to_string(),
            catalog: "user".to_string(),
            kind: ItemKind::Group,
            device: Some(DeviceSettings { ports: vec!["data".to_string()], ..Default::default() }),
            ..Default::default()
        };
        let file =
            UserItemFile { record: rec, objects: Default::default(), symbols: Default::default(), source_item: Some("device:duplex".to_string()) };
        crate::library::user::write_user_file(&dir, &file).unwrap();
        let mut local = wall_session();
        local.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        local.library.reload();
        let reply = local.execute("library.place", &json!({ "item": "user:duplex-copy-ports", "at": [10.5, 5.15] })).unwrap();
        assert_eq!(reply.get("via").and_then(Value::as_str), Some("outlet"), "{reply}");
        // The copy carries ports, the plate it becomes does not: none of them may reach the device.
        assert!(!reply.to_string().contains("data"), "{reply}");
        let ports = reply.get("ports").and_then(Value::as_array);
        assert!(ports.is_none_or(|p| p.is_empty()), "{reply}");
    }

    /// A session with no walls at all has no face to place on, and says so in the one sentence.
    #[test]
    fn placing_a_device_in_an_empty_drawing_is_refused() {
        let mut s = Session::new();
        let item = duplex_item();
        for at in [[0.0, 0.0], [12.0, 5.0], [-1.0e300, -1.0e300]] {
            let err = place(&mut s, &item, &json!({ "at": [at[0], at[1]] })).unwrap_err();
            assert_eq!(err.to_string(), "No wall within 0.3 m of the click.", "{at:?}");
        }
    }

    /// A click 0.15 m past the end of a short wall is inside the reach but past the end a plate
    /// may sit at, so there is no wall face there and the refusal is the reach sentence.
    #[test]
    fn placing_a_device_past_a_short_wall_end_is_refused() {
        let mut s = short_wall_session();
        let item = duplex_item();
        let err = place(&mut s, &item, &json!({ "at": [6.15, 2.0] })).unwrap_err();
        assert_eq!(err.to_string(), "No wall within 0.3 m of the click.");
    }

    /// A click just inside the ends of that wall is on its face, and the offset the command is run
    /// with is the click's own foot, from the wall's start.
    #[test]
    fn placing_a_device_before_a_short_wall_end_is_placed() {
        let mut s = short_wall_session();
        let item = duplex_item();
        let reply = place(&mut s, &item, &json!({ "at": [5.85, 2.0] })).unwrap().expect("a device reply");
        assert_eq!(reply.get("wall").and_then(Value::as_str), Some("w4"), "{reply}");
        let offset = reply.get("offset").and_then(Value::as_f64).unwrap_or(f64::NAN);
        assert!((offset - 3.85).abs() < 1e-9, "{reply}");
    }

    /// A user copy of a device with no device settings of its own places with the default plate.
    #[test]
    fn placing_a_user_copy_with_no_device_settings_uses_the_default_plate() {
        let dir = temp_user_dir("plain-copy");
        let rec = ItemRecord {
            id: "user:plain-copy".to_string(),
            name: "Plain copy".to_string(),
            catalog: "user".to_string(),
            kind: ItemKind::Group,
            device: None,
            ..Default::default()
        };
        let file =
            UserItemFile { record: rec, objects: Default::default(), symbols: Default::default(), source_item: Some("device:duplex".to_string()) };
        crate::library::user::write_user_file(&dir, &file).unwrap();
        let mut s = wall_session();
        s.library = crate::library::Library::with_user_dir(Some(dir.clone()));
        s.library.reload();
        let reply = s.execute("library.place", &json!({ "item": "user:plain-copy", "at": [10.5, 5.15] })).unwrap();
        assert_eq!(reply.get("via").and_then(Value::as_str), Some("outlet"), "{reply}");
        assert_eq!(reply.get("kind").and_then(Value::as_str), Some("duplex"), "{reply}");
        let want = DeviceSettings::default();
        assert_eq!(reply.get("style").and_then(Value::as_str), Some(want.style.as_str()), "{reply}");
        assert_eq!(reply.get("gangs").and_then(Value::as_u64), Some(want.gangs as u64), "{reply}");
    }
}
