//! Room moldings command and helpers.

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, Session, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result};
use cadcraft_arch::molding_profile::BUILTIN;
use cadcraft_arch::room::room_at;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchId, ArchModel, MAX_ROOM_MOLDINGS, MoldingKind, MoldingProfile, Room, RoomMolding};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map as JsonMap, Value, json};

/// Command specs for room moldings.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("room.moldings", "Room Moldings", run_room_moldings)
            .menu(&["Architecture", "Rooms and Levels", "Room Moldings"])
            .params("{room: id|ids|all, moldings: [{kind, profile?, size?, offset?}, ...]}")
            .interactive(|_| Ok(Box::new(RoomMoldingsM::default()))),
    ]
}

/// The kinds the tool offers, with their keywords.
const KINDS: [(MoldingKind, &str); 3] = [(MoldingKind::Base, "Base"), (MoldingKind::Crown, "Crown"), (MoldingKind::Chair, "Chair")];

/// What the running tool is asking for.
#[derive(Clone, Copy, Default)]
enum Ask {
    /// The room, then Enter; keywords change the moldings.
    #[default]
    Room,
    /// Which molding gets another profile.
    ProfileKind,
    /// The profile of the molding at this index of [`KINDS`].
    Profile(usize),
}

/// The interactive Room Moldings tool: click inside a room, then Enter.
struct RoomMoldingsM {
    /// Which of [`KINDS`] are added.
    chosen: [bool; 3],
    /// The profile item of each of [`KINDS`]; `None` is the kind's default.
    profiles: [Option<String>; 3],
    room: Option<ArchId>,
    ask: Ask,
}

impl Default for RoomMoldingsM {
    fn default() -> Self {
        RoomMoldingsM { chosen: [true, true, false], profiles: Default::default(), room: None, ask: Ask::Room }
    }
}

/// The keyword of a built-in molding item id (`molding:chair-rail` is "Chair-rail").
fn profile_keyword(id: &str) -> String {
    let mut chars = id.strip_prefix("molding:").unwrap_or(id).chars();
    chars.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(chars).collect()
}

/// The room of the shown level that contains `p`.
fn room_under(s: &Session, p: Vec2) -> Option<ArchId> {
    let d = s.doc().ok()?;
    room_at(&d.arch, d.arch.plan_level.unwrap_or(0), p)
}

impl RoomMoldingsM {
    fn is_chosen(&self, i: usize) -> bool {
        self.chosen.get(i) == Some(&true)
    }

    fn chosen_names(&self) -> String {
        let names: Vec<&str> = KINDS.iter().zip(self.chosen).filter(|(_, on)| *on).map(|((k, _), _)| k.key()).collect();
        if names.is_empty() { "none".to_string() } else { names.join(", ") }
    }

    fn keyword(&mut self, s: &Session, k: &str) -> Result<()> {
        let k = k.trim();
        let kind = KINDS.iter().position(|(_, word)| word.eq_ignore_ascii_case(k));
        match self.ask {
            Ask::Room => {
                if let Some(on) = kind.and_then(|i| self.chosen.get_mut(i)) {
                    *on = !*on;
                } else if k.eq_ignore_ascii_case("profile") {
                    let mut on = (0..KINDS.len()).filter(|i| self.is_chosen(*i));
                    self.ask = match (on.next(), on.next()) {
                        (None, _) => return Err(EngineError::Other("Choose a molding first.".into())),
                        (Some(i), None) => Ask::Profile(i),
                        _ => Ask::ProfileKind,
                    };
                } else {
                    return Err(EngineError::Other("Pick a point inside a room, or an option.".into()));
                }
            }
            Ask::ProfileKind => match kind {
                Some(i) if self.is_chosen(i) => self.ask = Ask::Profile(i),
                _ => return Err(EngineError::Other("Choose one of the listed moldings.".into())),
            },
            Ask::Profile(i) => {
                let profile = if k.eq_ignore_ascii_case("default") {
                    None
                } else {
                    let id = BUILTIN.iter().map(|(id, _)| *id).find(|id| profile_keyword(id).eq_ignore_ascii_case(k)).unwrap_or(k);
                    crate::library::molding::profile_of(&s.library, id).map_err(EngineError::Other)?;
                    Some(id.to_string())
                };
                if let Some(slot) = self.profiles.get_mut(i) {
                    *slot = profile;
                }
                self.ask = Ask::Room;
            }
        }
        Ok(())
    }

    /// Add the chosen moldings to the picked room through the command itself.
    fn finish(&self, s: &mut Session) -> Result<Step> {
        let Some(room) = self.room else {
            return Err(EngineError::Other("Pick a point inside a room first.".into()));
        };
        let moldings: Vec<Value> = KINDS
            .iter()
            .zip(self.chosen)
            .zip(&self.profiles)
            .filter(|((_, on), _)| *on)
            .map(|(((kind, _), _), profile)| match profile {
                Some(id) => json!({"kind": kind.key(), "profile": id}),
                None => json!({"kind": kind.key()}),
            })
            .collect();
        // An empty list would clear the room, which is not what this tool is for.
        if moldings.is_empty() {
            return Err(EngineError::Other("Choose at least one molding.".into()));
        }
        let params = json!({"room": cadcraft_doc::arch::room_label(room), "moldings": moldings});
        s.execute("room.moldings", &params).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        Ok(Step::Done)
    }
}

impl Interactive for RoomMoldingsM {
    fn name(&self) -> &'static str {
        "room.moldings"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.ask {
            Ask::Room => {
                let names = self.chosen_names();
                let message = if self.room.is_some() {
                    format!("Press Enter to add moldings: {names}")
                } else {
                    format!("Pick a point inside a room (moldings: {names})")
                };
                Prompt::new(message, Accept::POINT).kw(&["Base", "Crown", "Chair", "Profile"])
            }
            Ask::ProfileKind => {
                let words: Vec<&str> = KINDS.iter().zip(self.chosen).filter(|(_, on)| *on).map(|((_, word), _)| *word).collect();
                Prompt::new("Profile of which molding", Accept::TEXT).kw(&words)
            }
            Ask::Profile(i) => {
                let name = KINDS.get(i).map_or("", |(k, _)| k.key());
                let mut prompt = Prompt::new(format!("Profile of the {name} molding"), Accept::TEXT);
                prompt.keywords = std::iter::once("Default".to_string()).chain(BUILTIN.iter().map(|(id, _)| profile_keyword(id))).collect();
                prompt
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(p) => {
                if matches!(self.ask, Ask::Room) {
                    let room = room_under(s, p).ok_or_else(|| EngineError::Other("No room there. Pick a point inside a room.".into()))?;
                    self.room = Some(room);
                }
            }
            Input::Keyword(k) | Input::Text(k) => self.keyword(s, &k)?,
            Input::Enter => match self.ask {
                Ask::Room => return self.finish(s),
                _ => self.ask = Ask::Room,
            },
            Input::Cancel => return Ok(Step::Cancel),
            _ => {}
        }
        Ok(Step::Continue)
    }

    /// The outline of the picked room, or of the room under the cursor.
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Some(id) = self.room.or_else(|| room_under(s, cursor)) else { return Vec::new() };
        let Ok(d) = s.doc() else { return Vec::new() };
        d.arch.rooms.iter().find(|r| r.id == id).map(|r| lwpoly(r.polygon.iter().copied().map(PolyVertex::new).collect(), true)).into_iter().collect()
    }
}

/// Resolve a molding kind from a string.
fn parse_kind(s: &str) -> Option<MoldingKind> {
    match s {
        "base" => Some(MoldingKind::Base),
        "chair" => Some(MoldingKind::Chair),
        "crown" => Some(MoldingKind::Crown),
        _ => None,
    }
}

/// Default offset for a molding kind.
fn default_offset(kind: MoldingKind) -> f64 {
    match kind {
        MoldingKind::Base => 0.0,
        MoldingKind::Chair => 0.9,
        MoldingKind::Crown => 0.0,
    }
}

/// Resolve a room label to an ArchId.
fn room_id_from_label(model: &ArchModel, label: &str) -> Option<ArchId> {
    model.rooms.iter().find(|r| cadcraft_doc::arch::room_label(r.id) == label).map(|r| r.id)
}

/// Run the room.moldings command.
fn run_room_moldings(s: &mut Session, p: &Value) -> Result<Value> {
    let room_param = p.get("room").ok_or_else(|| bad("room.moldings", "missing `room`"))?;
    let moldings_param = p.get("moldings").ok_or_else(|| bad("room.moldings", "missing `moldings`"))?;

    let moldings_arr = moldings_param.as_array().ok_or_else(|| bad("room.moldings", "`moldings` must be an array"))?;
    if moldings_arr.len() > MAX_ROOM_MOLDINGS {
        return Err(bad("room.moldings", format!("too many moldings (max {MAX_ROOM_MOLDINGS})")));
    }

    let d = s.doc()?;
    let targets: Vec<ArchId> = match room_param {
        Value::String(s) => {
            if s == "all" {
                d.arch.rooms.iter().map(|r| r.id).collect()
            } else {
                let id = room_id_from_label(&d.arch, s).ok_or_else(|| bad("room.moldings", format!("unknown room `{s}`")))?;
                vec![id]
            }
        }
        Value::Array(arr) => {
            let mut ids = Vec::new();
            for v in arr {
                if let Some(s) = v.as_str() {
                    let id = room_id_from_label(&d.arch, s).ok_or_else(|| bad("room.moldings", format!("unknown room `{s}`")))?;
                    ids.push(id);
                } else {
                    return Err(bad("room.moldings", "`room` array items must be strings"));
                }
            }
            ids
        }
        _ => return Err(bad("room.moldings", "`room` must be a string or array")),
    };

    if targets.is_empty() {
        return Err(bad("room.moldings", "no rooms selected"));
    }

    // Parse new moldings list only after the target rooms are known and validated.
    let mut new_moldings = Vec::new();
    for m in moldings_arr {
        let kind_str = m.get("kind").and_then(Value::as_str).ok_or_else(|| bad("room.moldings", "missing `kind`"))?;
        let kind = parse_kind(kind_str).ok_or_else(|| bad("room.moldings", format!("unknown kind `{kind_str}`")))?;

        let offset = match m.get("offset") {
            None | Some(Value::Null) => default_offset(kind),
            Some(v) => v.as_f64().ok_or_else(|| bad("room.moldings", "`offset` must be a number or null"))?,
        };
        if !offset.is_finite() || offset < 0.0 || offset > 3.0 {
            return Err(bad("room.moldings", "`offset` out of range [0, 3]"));
        }

        let mut profile = match m.get("profile") {
            None | Some(Value::Null) => cadcraft_arch::molding_profile::default_profile(kind),
            Some(v) => {
                let raw = v.as_str().ok_or_else(|| bad("room.moldings", "`profile` must be a molding item id"))?;
                crate::library::molding::profile_of(&s.library, raw)
                    .map_err(|e| bad("room.moldings", format!("`profile` is not a valid molding profile: {e}")))?
            }
        };

        let size = match m.get("size") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let vals = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| bad("room.moldings", "`size` must be [w, h]"))?;
                let w = vals[0].as_f64().ok_or_else(|| bad("room.moldings", "`size` values must be numbers"))?;
                let h = vals[1].as_f64().ok_or_else(|| bad("room.moldings", "`size` values must be numbers"))?;
                if !w.is_finite() || !h.is_finite() || w < 0.002 || w > 0.5 || h < 0.002 || h > 0.5 {
                    return Err(bad("room.moldings", "`size` out of range [0.002, 0.5]"));
                }
                Some([w, h])
            }
        };

        if let Some([w, h]) = size {
            if m.get("profile").is_some_and(|v| !matches!(v, Value::Null)) {
                profile = cadcraft_arch::molding_profile::scaled(&profile, [w, h])
                    .map_err(|e| bad("room.moldings", format!("`size` is not a valid molding size: {e}")))?;
            } else {
                let mut prof = MoldingProfile::default();
                prof.points = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
                profile = prof;
            }
        }

        new_moldings.push(RoomMolding { kind, profile, offset, ..Default::default() });
    }

    let mut d = s.doc_mut()?;

    // Apply to each room.
    for id in &targets {
        if let Some(room) = d.arch.rooms.iter_mut().find(|r| r.id == *id) {
            room.moldings = new_moldings.clone();
        }
    }

    d.ensure_layer("A-FLOR-TRIM");
    d.touch_arch();

    let room_labels: Vec<String> = targets.iter().map(|id| cadcraft_doc::arch::room_label(*id)).collect();
    Ok(json!({
        "rooms": room_labels,
        "moldings": new_moldings.len()
    }))
}

/// Inherit moldings from an old room to a new room if the new room has none.
pub(crate) fn inherit(new: &mut Room, old: &[Room]) {
    if !new.moldings.is_empty() {
        return;
    }
    let Some(pt) = cadcraft_arch::label::label_point(&new.polygon, &new.holes) else {
        return;
    };
    for o in old {
        if o.level != new.level {
            continue;
        }
        if cadcraft_geom::point_in_polygon(&o.polygon, pt) && !o.holes.iter().any(|h| cadcraft_geom::point_in_polygon(h, pt)) {
            new.moldings = o.moldings.clone();
            break;
        }
    }
}

/// Inspect room moldings and opening trims.
pub(crate) fn inspect_moldings(model: &ArchModel, p: &Value, out: &mut JsonMap<String, Value>) {
    if p.get("moldings").and_then(Value::as_bool) == Some(true) {
        let mut rows = Vec::new();
        for room in &model.rooms {
            for (idx, m) in room.moldings.iter().enumerate() {
                let runs = cadcraft_arch::molding_runs::room_runs(model, room);
                let room_runs: Vec<_> = runs.iter().filter(|r| r.index == idx).collect();

                let length: f64 = room_runs.iter().map(|r| cadcraft_arch::molding_runs::run_length(r)).sum();
                let z = room_runs.first().map(|r| (r.z[0], r.z[0] + m.profile.size()[1]));

                let run_objs: Vec<Value> = room_runs
                    .iter()
                    .map(|r| {
                        json!({
                            "points": r.path.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>(),
                            "closed": r.closed
                        })
                    })
                    .collect();

                rows.push(json!({
                    "room": cadcraft_doc::arch::room_label(room.id),
                    "index": idx,
                    "kind": m.kind.key(),
                    "profile": "default", // TODO: resolve item name if stored
                    "size": m.profile.size(),
                    "offset": m.offset,
                    "z": z.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null),
                    "length": length,
                    "runs": run_objs,
                    "layer": "A-FLOR-TRIM"
                }));
            }
        }
        out.insert("moldings".to_string(), Value::Array(rows));
    }

    // Add trim info to openings if they are present
    if let Some(Value::Array(openings)) = out.get_mut("openings") {
        for o_row in openings.iter_mut() {
            if let Some(o_id) = o_row.get("id").and_then(Value::as_str) {
                if let Some(o) = model.openings.iter().find(|o| cadcraft_doc::arch::opening_label(o.id) == o_id) {
                    let left = cadcraft_arch::opening_trim::trim_interval(model, o, cadcraft_doc::arch::Side::Left);
                    let right = cadcraft_arch::opening_trim::trim_interval(model, o, cadcraft_doc::arch::Side::Right);

                    let left_json = left.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null);
                    let right_json = right.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null);
                    let left_w = left.map(|(a, b)| b - a).unwrap_or(0.0);
                    let right_w = right.map(|(a, b)| b - a).unwrap_or(0.0);

                    if let Some(obj) = o_row.as_object_mut() {
                        obj.insert("trim".to_string(), json!({"left": left_json, "right": right_json}));
                        obj.insert("trimWidth".to_string(), json!({"left": left_w, "right": right_w}));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn tool_session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0], [8.0, 5.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn kinds(s: &mut Session) -> Vec<String> {
        let v = s.execute("arch.inspect", &json!({"moldings": true})).unwrap();
        v["moldings"].as_array().unwrap().iter().map(|r| r["kind"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn room_moldings_tool_adds_base_and_crown_to_the_clicked_room() {
        let mut s = tool_session();
        assert!(s.execute("room.moldings", &json!({})).is_err());
        s.start("room.moldings").unwrap();
        s.input(Input::Point(Vec2::new(12.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(kinds(&mut s), ["base", "crown"]);
        assert!(s.current_prompt().is_none());
    }

    #[test]
    fn room_moldings_tool_keyword_picks_the_kinds() {
        let mut s = tool_session();
        s.start("room.moldings").unwrap();
        for k in ["Crown", "Chair", "Profile", "Base", "Shoe"] {
            s.input(Input::Keyword(k.to_string())).unwrap();
        }
        s.input(Input::Point(Vec2::new(12.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(kinds(&mut s), ["base", "chair"]);
        assert_eq!(s.doc().unwrap().arch.rooms[0].moldings[0].profile.item, "molding:shoe");
    }

    #[test]
    fn room_moldings_tool_reprompts_outside_every_room() {
        let mut s = tool_session();
        s.start("room.moldings").unwrap();
        // The session reports a refusal and keeps the tool at its prompt.
        s.input(Input::Point(Vec2::new(30.0, 30.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some_and(|p| p.message.starts_with("Pick a point inside a room")));
        assert!(kinds(&mut s).is_empty());
        s.input(Input::Point(Vec2::new(12.0, 9.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(kinds(&mut s).len(), 2);
    }

    #[test]
    fn create_replace_clear_are_single_undo_steps() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let room_id = s.doc().unwrap().arch.rooms[0].id;
        let label = cadcraft_doc::arch::room_label(room_id);

        let rev = s.doc().unwrap().arch_revision;

        // Create
        let res = s.execute(
            "room.moldings",
            &json!({
                "room": label,
                "moldings": [{"kind": "base", "size": [0.1, 0.1]}]
            }),
        );
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev + 1);

        // Replace
        let res = s.execute(
            "room.moldings",
            &json!({
                "room": label,
                "moldings": [{"kind": "crown", "size": [0.1, 0.1]}]
            }),
        );
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev + 2);

        // Clear
        let res = s.execute(
            "room.moldings",
            &json!({
                "room": label,
                "moldings": []
            }),
        );
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev + 3);

        // Undo
        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch_revision, rev + 2);
        assert_eq!(s.doc().unwrap().arch.rooms[0].moldings.len(), 1);
    }

    #[test]
    fn defaults_per_kind() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let room_id = s.doc().unwrap().arch.rooms[0].id;
        let label = cadcraft_doc::arch::room_label(room_id);

        s.execute(
            "room.moldings",
            &json!({
                "room": label,
                "moldings": [
                    {"kind": "base"},
                    {"kind": "chair"},
                    {"kind": "crown"}
                ]
            }),
        )
        .unwrap();

        let room = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(room.moldings[0].offset, 0.0);
        assert_eq!(room.moldings[1].offset, 0.9);
        assert_eq!(room.moldings[2].offset, 0.0);
    }

    #[test]
    fn all_rooms() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("wall", &json!({"points": [[0.0, 4.0], [10.0, 4.0]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.execute(
            "room.moldings",
            &json!({
                "room": "all",
                "moldings": [{"kind": "base"}]
            }),
        )
        .unwrap();

        for r in &s.doc().unwrap().arch.rooms {
            assert_eq!(r.moldings.len(), 1);
        }
    }

    /// Phase 18 room.moldings acceptance checks: refuse bad count/type/profile/room, accept valid limits, and apply the profile item.
    #[test]
    fn nine_moldings_are_refused_and_eight_accepted() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let before = s.execute("arch.inspect", &json!({"moldings": true})).unwrap();

        let nine = (0..9).map(|_| json!({ "kind": "base" })).collect::<Vec<_>>();
        let res = s.execute("room.moldings", &json!({ "room": "r0", "moldings": nine }));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.execute("arch.inspect", &json!({"moldings": true})).unwrap(), before);

        let eight = (0..8).map(|_| json!({ "kind": "base" })).collect::<Vec<_>>();
        let res = s.execute("room.moldings", &json!({ "room": "r0", "moldings": eight }));
        assert!(res.is_ok(), "{res:?}");
        let inspect = s.execute("arch.inspect", &json!({"moldings": true})).unwrap();
        let rows = inspect["moldings"].as_array().unwrap();
        assert_eq!(rows.len(), 8);
    }

    #[test]
    fn a_non_molding_profile_item_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        let res = s.execute(
            "room.moldings",
            &json!({
                "room": "r0",
                "moldings": [{"kind": "base", "profile": "own:pull-bar-128"}]
            }),
        );
        assert!(res.is_err(), "{res:?}");
    }

    #[test]
    fn a_molding_profile_item_is_used() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.execute(
            "room.moldings",
            &json!({
                "room": "r0",
                "moldings": [{"kind": "base", "profile": "molding:crown", "size": [0.05, 0.2]}]
            }),
        )
        .unwrap();

        let room = &s.doc().unwrap().arch.rooms[0];
        let size = room.moldings[0].profile.size();
        assert_eq!(room.moldings[0].profile.item, "molding:crown");
        assert!((size[0] - 0.05).abs() < 1e-9);
        assert!((size[1] - 0.2).abs() < 1e-9);
    }

    #[test]
    fn profile_and_size_types_are_checked() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "profile": 7}]}));
        assert!(res.is_err(), "{res:?}");

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": "x"}]}));
        assert!(res.is_err(), "{res:?}");

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": "x"}]}));
        assert!(res.is_err(), "{res:?}");
    }

    #[test]
    fn unknown_room_is_refused_without_touching_the_drawing() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let before = s.execute("arch.inspect", &json!({"moldings": true})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r9", "moldings": []}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
        assert_eq!(s.execute("arch.inspect", &json!({"moldings": true})).unwrap(), before);
    }

    #[test]
    fn refusals_leave_nothing() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        // Bad room
        let res = s.execute("room.moldings", &json!({"room": "r99", "moldings": []}));
        assert!(res.is_err());
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        // Bad kind
        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "bad"}]}));
        assert!(res.is_err());
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    #[test]
    fn roomdetect_inherits_moldings() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.execute(
            "room.moldings",
            &json!({
                "room": "r0",
                "moldings": [{"kind": "base", "size": [0.1, 0.1]}]
            }),
        )
        .unwrap();

        assert_eq!(s.doc().unwrap().arch.rooms[0].moldings.len(), 1);

        s.execute("roomdetect", &json!({})).unwrap();

        assert_eq!(s.doc().unwrap().arch.rooms[0].moldings.len(), 1);
    }

    #[test]
    fn inspect_moldings_rows_and_opening_trim() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute(
            "room.moldings",
            &json!({
                "room": "r0",
                "moldings": [{"kind": "base", "size": [0.1, 0.1]}]
            }),
        )
        .unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1})).unwrap();

        let v = s.execute("arch.inspect", &json!({"moldings": true, "openings": true})).unwrap();
        assert!(v["moldings"].is_array());
        assert_eq!(v["moldings"].as_array().unwrap().len(), 1);

        let o = &v["openings"][0];
        assert!(o["trim"].is_object());
        assert!(o["trimWidth"].is_object());
    }

    /// NaN in size values must be refused (NaN < x and NaN > x are both false in Rust).
    #[test]
    fn nan_size_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [f64::NAN, 0.1]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.1, f64::NAN]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// Empty room array must be refused with "no rooms selected".
    #[test]
    fn empty_room_array_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": [], "moldings": [{"kind": "base"}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// `moldings` as an object (not array) must be refused.
    #[test]
    fn moldings_as_object_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": {"kind": "base"}}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// `size` with wrong element count must be refused.
    #[test]
    fn size_wrong_length_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.1]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.1, 0.1, 0.1]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// `offset` at exact bounds 0.0 and 3.0 must be accepted.
    #[test]
    fn offset_at_bounds_accepted() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": 0.0}]}));
        assert!(res.is_ok(), "{res:?}");

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": 3.0}]}));
        assert!(res.is_ok(), "{res:?}");
    }

    /// NaN in offset must be refused.
    #[test]
    fn nan_offset_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        // json! turns f64::NAN into null (JSON has no NaN), so pass a non-number to exercise the type check.
        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": "nan"}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// Size outside [0.002, 0.5] must be refused.
    #[test]
    fn size_out_of_range_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.001, 0.1]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.6, 0.1]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.1, 0.001]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "size": [0.1, 0.6]}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// Offset outside [0, 3] must be refused.
    #[test]
    fn offset_out_of_range_is_refused() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rev = s.doc().unwrap().arch_revision;

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": -0.1}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);

        let res = s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base", "offset": 3.1}]}));
        assert!(res.is_err(), "{res:?}");
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    /// Pressing Enter without picking a room must re-prompt.
    #[test]
    fn interactive_enter_without_room_is_refused() {
        let mut s = tool_session();
        s.start("room.moldings").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(kinds(&mut s).is_empty());
    }

    /// Escape cancels the tool and adds no moldings.
    #[test]
    fn interactive_escape_cancels() {
        let mut s = tool_session();
        s.start("room.moldings").unwrap();
        s.input(Input::Point(Vec2::new(12.0, 9.0))).unwrap();
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(kinds(&mut s).is_empty());
    }

    /// Clicking a second room updates the pick before Enter.
    #[test]
    fn interactive_second_click_updates_room() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("wall", &json!({"points": [[0.0, 4.0], [10.0, 4.0]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.start("room.moldings").unwrap();
        s.input(Input::Point(Vec2::new(5.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 6.0))).unwrap();
        s.input(Input::Enter).unwrap();

        let v = s.execute("arch.inspect", &json!({"moldings": true})).unwrap();
        let rows = v["moldings"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let first_room = rows[0]["room"].as_str().unwrap();
        assert!(rows.iter().all(|r| r["room"].as_str().unwrap() == first_room));
    }

    /// Multiple moldings of the same kind are allowed.
    #[test]
    fn multiple_moldings_same_kind_allowed() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "base"}, {"kind": "base"}]})).unwrap();

        let room = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(room.moldings.len(), 2);
    }

    /// Null profile and offset use the kind's defaults.
    #[test]
    fn null_profile_and_offset_use_defaults() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        s.execute("room.moldings", &json!({"room": "r0", "moldings": [{"kind": "chair", "profile": null, "offset": null}]})).unwrap();

        let room = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(room.moldings[0].offset, 0.9);
    }
}
