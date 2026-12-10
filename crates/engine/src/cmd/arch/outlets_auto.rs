//! Auto-place outlets for a room.
//!
//! The room's usable wall runs are enumerated in `cadcraft_arch::outlets`, then a
//! single pass of `auto_outlets` decides where outlets belong. The command either
//! appends those devices to the document in one undo step or returns the would-be
//! labels when `dryRun` is set.

use cadcraft_arch::outlets::{auto_outlets, outlet_gaps};
use cadcraft_arch::room::{room_at, wall_on_level};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{ArchId, Room, RoomType, electrical_label, room_label};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

fn parse_room_id(doc: &Drawing, raw: &Value, cmd: &str) -> Result<ArchId> {
    let text = raw.as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| bad(cmd, "`room` must be a room label such as `r0`"))?;
    let digits = text.strip_prefix('r').or_else(|| text.strip_prefix('R')).unwrap_or(text);
    let id = digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown room `{text}`")))?;
    let room = doc.arch.room(id).ok_or_else(|| bad(cmd, format!("room `{text}` does not exist")))?;
    if !doc.arch.walls.iter().any(|wall| wall_on_level(&doc.arch, wall, room.level)) {
        return Err(bad(cmd, format!("room `{text}` has no walls on its level")));
    }
    Ok(id)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("outlets.auto", "Auto Outlets", run_outlets_auto)
            .menu(&["Architecture", "Electrical and Lighting", "Electrical", "Auto Outlets"])
            .params("{room: \"r<n>\", dryRun?: bool}")
            .interactive(|_| Ok(Box::new(OutletsAutoM::default()))),
    ]
}

/// The keywords the tool offers: every room at once, or what the spacing rule is.
const KEYWORDS: [&str; 2] = ["All", "Spacing"];

/// The spacing rule `auto_outlets` follows. It is fixed: the command takes no spacing.
const SPACING_RULE: &str = "Outlet spacing: no point along a wall run is more than 1.8 m from an outlet; kitchen counters also get their own.";

const NO_ROOM: &str = "No room there: click inside a room, or choose All.";
const NO_ROOMS: &str = "There are no rooms to fill.";

/// The room containing `pt` on the level the plan shows; with all levels shown, the lowest
/// level that has a room there. A non-finite point (NaN, ±∞) is never inside a room, so
/// it is rejected before it reaches the point-in-polygon check.
fn clicked_room(doc: &Drawing, pt: Vec2) -> Option<ArchId> {
    if !pt.is_finite() {
        return None;
    }
    let model = &doc.arch;
    if let Some(level) = model.plan_level {
        return room_at(model, level, pt);
    }
    let mut levels: Vec<u32> = model.rooms.iter().map(|r| r.level).collect();
    levels.sort_unstable();
    levels.dedup();
    levels.into_iter().find_map(|level| room_at(model, level, pt))
}

/// The rooms `All` fills: those on the level the plan shows (every level when it shows all)
/// that have walls to put outlets on.
fn all_rooms(doc: &Drawing) -> Vec<ArchId> {
    let model = &doc.arch;
    model
        .rooms
        .iter()
        .filter(|r| model.plan_level.is_none_or(|level| level == r.level))
        .filter(|r| model.walls.iter().any(|w| wall_on_level(model, w, r.level)))
        .map(|r| r.id)
        .collect()
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// What the tool will fill on Enter.
#[derive(Clone, Copy)]
enum Target {
    Room(ArchId),
    All,
}

/// The interactive `outlets.auto` tool: a click in a room (or `All`), then Enter.
#[derive(Default)]
struct OutletsAutoM {
    target: Option<Target>,
}

impl OutletsAutoM {
    fn finish(&self, s: &mut Session) -> Result<Step> {
        let rooms = match self.target {
            None => return Err(EngineError::Other("Click inside a room first, or choose All.".into())),
            Some(Target::Room(id)) => vec![id],
            Some(Target::All) => all_rooms(s.doc()?),
        };
        if rooms.is_empty() {
            return Err(EngineError::Other(NO_ROOMS.into()));
        }
        for room in rooms {
            s.execute("outlets.auto", &json!({ "room": room_label(room) })).map_err(retry)?;
        }
        Ok(Step::Done)
    }

    fn word(&mut self, s: &mut Session, text: &str) -> Result<Step> {
        if text.trim().is_empty() {
            return self.finish(s);
        }
        match Prompt::new("", Accept::TEXT).kw(&KEYWORDS).match_keyword(text).as_deref() {
            Some("All") => {
                if all_rooms(s.doc()?).is_empty() {
                    return Err(EngineError::Other(NO_ROOMS.into()));
                }
                self.target = Some(Target::All);
            }
            Some("Spacing") => s.echo(SPACING_RULE),
            _ => return Err(EngineError::Other(NO_ROOM.into())),
        }
        Ok(Step::Continue)
    }
}

impl Interactive for OutletsAutoM {
    fn name(&self) -> &'static str {
        "outlets.auto"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = match self.target {
            None => "Specify a point inside a room",
            Some(Target::Room(_)) => "Press Enter to place the outlets, or click another room",
            Some(Target::All) => "Press Enter to place outlets in every room",
        };
        Prompt::new(message, Accept::POINT).kw(&KEYWORDS)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(pt) => {
                let room = clicked_room(s.doc()?, pt).ok_or_else(|| EngineError::Other(NO_ROOM.into()))?;
                self.target = Some(Target::Room(room));
                Ok(Step::Continue)
            }
            Input::Enter => self.finish(s),
            Input::Keyword(t) | Input::Text(t) => self.word(s, &t),
            _ => Ok(Step::Continue),
        }
    }

    /// The outline of the room (or rooms) that would be filled.
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let Ok(doc) = s.doc() else { return Vec::new() };
        let rooms = match self.target {
            Some(Target::Room(id)) => vec![id],
            Some(Target::All) => all_rooms(doc),
            None => clicked_room(doc, cursor).into_iter().collect(),
        };
        rooms.into_iter().filter_map(|id| doc.arch.room(id)).map(|r| lwpoly(r.polygon.iter().copied().map(PolyVertex::new).collect(), true)).collect()
    }
}

fn run_outlets_auto(s: &mut Session, params: &Value) -> Result<Value> {
    let cmd = "outlets.auto";
    let room_raw = params.get("room").filter(|v| !v.is_null()).ok_or_else(|| bad(cmd, "`room` is required"))?;
    let room = parse_room_id(s.doc()?, room_raw, cmd)?;
    let dry_run = params.get("dryRun").and_then(Value::as_bool).unwrap_or(false);

    let room_def = s.doc()?.arch.room(room).cloned().ok_or_else(|| bad(cmd, format!("room `{}` does not exist", room_label(room))))?;
    let planned = auto_outlets(&s.doc()?.arch, room);

    let mut staged = s.doc()?.arch.clone();
    let placed = if dry_run {
        let mut ids = Vec::new();
        for device in &planned {
            let id = staged.push_electrical(device.clone());
            ids.push(electrical_label(id));
        }
        ids
    } else {
        let mut doc = s.doc_mut()?;
        let mut ids = Vec::new();
        for device in &planned {
            let id = doc.arch.push_electrical(device.clone());
            ids.push(electrical_label(id));
        }
        doc.touch_arch();
        ids
    };

    let model = if dry_run { &staged } else { &s.doc()?.arch };
    let gap = outlet_gaps(model, room);
    Ok(json!({
        "placed": placed,
        "maxGap": gap.max_gap,
        "kitchen": room_def.room_type == RoomType::Kitchen,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::room::detect_rooms;
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::{Cabinet, CabinetKind, RoomType, Wall};
    use cadcraft_geom::Vec2;
    use serde_json::json;

    fn room64() -> ArchModel {
        let mut m = ArchModel::default();
        for (a, b) in [((-0.1, -0.1), (6.1, -0.1)), ((6.1, -0.1), (6.1, 4.1)), ((6.1, 4.1), (-0.1, 4.1)), ((-0.1, 4.1), (-0.1, -0.1))] {
            m.push_wall(Wall { start: Vec2::new(a.0, a.1), end: Vec2::new(b.0, b.1), thickness: 0.2, ..Default::default() });
        }
        m.rooms = detect_rooms(&m);
        if let Some(r) = m.rooms.first_mut() {
            r.room_type = RoomType::Bedroom;
            r.name = "Room".into();
        }
        m
    }

    /// Two 4 x 4 m rooms side by side.
    fn two_rooms() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [8, 0], [8, 4], [0, 4]], "closed": true})).unwrap();
        s.execute("wall", &json!({"points": [[4, 0], [4, 4]]})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 2);
        s
    }

    /// Outlets whose x lies between `x0` and `x1`.
    fn devices_in(s: &Session, x0: f64, x1: f64) -> usize {
        let m = &s.doc().unwrap().arch;
        m.electrical
            .iter()
            .filter(|d| {
                let w = m.wall(d.wall).unwrap();
                let x = w.start.x + (w.end.x - w.start.x) * d.offset / (w.end - w.start).len();
                x > x0 && x < x1
            })
            .count()
    }

    #[test]
    fn auto_outlets_tool_fills_the_clicked_room() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        assert!(s.current_prompt().unwrap().keywords.iter().any(|k| k == "Spacing"));
        s.input(Input::Keyword("Spacing".into())).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "nothing before Enter");
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(s.doc().unwrap().arch.electrical.len() >= 4);
        assert_eq!(devices_in(&s, 4.2, 9.0), 0, "the other room is untouched");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn auto_outlets_tool_all_fills_every_room() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Keyword("All".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(devices_in(&s, -1.0, 3.8) > 0 && devices_in(&s, 4.2, 9.0) > 0);
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "one undo takes back every room");
    }

    #[test]
    fn auto_outlets_tool_reprompts_outside_every_room() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(20.0, 20.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "the tool stays at its prompt");
        assert!(!s.log.iter().any(|l| l.contains("invalid parameters")));
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn auto_outlets_meet_the_spacing_rule() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch = room64();
        let reply = s.execute("outlets.auto", &json!({ "room": "r0" })).unwrap();
        let placed = reply["placed"].as_array().unwrap();
        assert!(!placed.is_empty());
        let max_gap = reply["maxGap"].as_f64().unwrap();
        assert!(max_gap <= 1.8 + 1e-6, "gap {max_gap} exceeds 1.8 m");
        assert_eq!(reply["kitchen"], Value::Bool(false));
    }

    #[test]
    fn dry_run_places_nothing() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch = room64();
        let before = s.doc().unwrap().arch.electrical.len();
        let reply = s.execute("outlets.auto", &json!({ "room": "r0", "dryRun": true })).unwrap();
        assert_eq!(s.doc().unwrap().arch.electrical.len(), before);
        assert!(!reply["placed"].as_array().unwrap().is_empty());
    }

    #[test]
    fn missing_room_is_refused() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch = room64();
        let result = s.execute("outlets.auto", &json!({}));
        assert!(result.is_err());
    }

    #[test]
    fn non_string_room_is_refused() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch = room64();
        let result = s.execute("outlets.auto", &json!({ "room": 0 }));
        assert!(result.is_err());
    }

    #[test]
    fn nonexistent_room_is_refused() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch = room64();
        let result = s.execute("outlets.auto", &json!({ "room": "r99" }));
        assert!(result.is_err());
    }

    #[test]
    fn room_with_no_walls_on_level_is_refused() {
        let mut m = ArchModel::default();
        // Walls on level 0
        for (a, b) in [((-0.1, -0.1), (6.1, -0.1)), ((6.1, -0.1), (6.1, 4.1)), ((6.1, 4.1), (-0.1, 4.1)), ((-0.1, 4.1), (-0.1, -0.1))] {
            m.push_wall(Wall { start: Vec2::new(a.0, a.1), end: Vec2::new(b.0, b.1), thickness: 0.2, ..Default::default() });
        }
        // A room on level 1 (no walls on level 1)
        let room = Room {
            id: ArchId(0),
            level: 1,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), Vec2::new(3.0, 3.0), Vec2::new(0.0, 3.0)],
            ..Default::default()
        };
        m.rooms.push(room);

        let mut s = Session::new();
        s.doc_mut().unwrap().arch = m;
        let result = s.execute("outlets.auto", &json!({ "room": "r0" }));
        assert!(result.is_err());
    }

    #[test]
    fn tiny_room_places_few_or_no_outlets() {
        let mut m = ArchModel::default();
        // A 1x1 m room
        for (a, b) in [((-0.1, -0.1), (1.1, -0.1)), ((1.1, -0.1), (1.1, 1.1)), ((1.1, 1.1), (-0.1, 1.1)), ((-0.1, 1.1), (-0.1, -0.1))] {
            m.push_wall(Wall { start: Vec2::new(a.0, a.1), end: Vec2::new(b.0, b.1), thickness: 0.2, ..Default::default() });
        }
        m.rooms = detect_rooms(&m);
        if let Some(r) = m.rooms.first_mut() {
            r.room_type = RoomType::Bedroom;
        }

        let mut s = Session::new();
        s.doc_mut().unwrap().arch = m;
        let reply = s.execute("outlets.auto", &json!({ "room": "r0" })).unwrap();
        let placed = reply["placed"].as_array().unwrap();
        // A 1x1 room should need very few outlets (0, 1, or 2)
        assert!(placed.len() <= 2, "tiny room should not need many outlets: {}", placed.len());
    }

    #[test]
    fn electrical_lighting_and_site_commands_sit_in_their_menu_groups() {
        let expected: &[(&str, &[&str])] = &[
            ("outlet", &["Architecture", "Electrical and Lighting", "Electrical", "Outlet"]),
            ("switch", &["Architecture", "Electrical and Lighting", "Electrical", "Switch"]),
            ("electrical.edit", &["Architecture", "Electrical and Lighting", "Electrical", "Edit"]),
            ("electrical.delete", &["Architecture", "Electrical and Lighting", "Electrical", "Delete"]),
            ("connection", &["Architecture", "Electrical and Lighting", "Electrical", "Connection"]),
            ("connection.edit", &["Architecture", "Electrical and Lighting", "Electrical", "Edit Connection"]),
            ("connection.delete", &["Architecture", "Electrical and Lighting", "Electrical", "Delete Connection"]),
            ("circuit.brightness", &["Architecture", "Electrical and Lighting", "Electrical", "Circuit Brightness"]),
            ("outlets.auto", &["Architecture", "Electrical and Lighting", "Electrical", "Auto Outlets"]),
            ("lightfixture", &["Architecture", "Electrical and Lighting", "Light Fixture"]),
            ("lightfixture.edit", &["Architecture", "Electrical and Lighting", "Edit Light Fixture"]),
            ("lightfixture.delete", &["Architecture", "Electrical and Lighting", "Delete Light Fixture"]),
            ("lightfixture.types", &["Architecture", "Electrical and Lighting", "Light Fixture Types"]),
            ("lightset", &["Architecture", "Electrical and Lighting", "Light Set"]),
            ("illuminance", &["Architecture", "Electrical and Lighting", "Illuminance"]),
            ("view.electrical", &["Architecture", "Electrical and Lighting", "Electrical View"]),
            ("site", &["Architecture", "Site and Terrain", "Site Location"]),
            ("terrain", &["Architecture", "Site and Terrain", "Terrain"]),
            ("terrain.delete", &["Architecture", "Site and Terrain", "Delete Terrain"]),
            ("terrain.query", &["Architecture", "Site and Terrain", "Terrain Elevation"]),
            ("terrain.contours", &["Architecture", "Site and Terrain", "Contours"]),
            ("terrain.volumes", &["Architecture", "Site and Terrain", "Cut and Fill"]),
            ("terrain.modify", &["Architecture", "Site and Terrain", "Terrain Modifier"]),
            ("plant", &["Architecture", "Site and Terrain", "Plant"]),
        ];

        let specs = crate::cmd::command_specs();
        for (id, path) in expected {
            let spec = specs.iter().find(|c| c.id == *id).unwrap_or_else(|| panic!("command {id} not found"));
            assert_eq!(spec.menu, *path, "menu path mismatch for {id}");
        }
    }

    #[test]
    fn a_kitchen_gets_counter_gfci() {
        let mut m = room64();
        if let Some(r) = m.rooms.first_mut() {
            r.room_type = RoomType::Kitchen;
        }
        let counter_positions = [1.0, 1.75];
        for (x, w) in [(1.0, 0.6), (1.75, 0.9)] {
            let id = cadcraft_doc::ArchId(m.cabinets.len() as u32 + 0x50000);
            m.cabinets.push(Cabinet {
                id,
                kind: CabinetKind::Base,
                counter: true,
                position: Vec2::new(x as f64, 0.0),
                rotation: 0.0,
                width: w,
                depth: 0.6,
                height: 0.9,
                ..Default::default()
            });
        }

        let mut s = Session::new();
        s.doc_mut().unwrap().arch = m;
        let reply = s.execute("outlets.auto", &json!({ "room": "r0" })).unwrap();
        assert_eq!(reply["kitchen"], Value::Bool(true));
        let placed = reply["placed"].as_array().unwrap();
        assert!(!placed.is_empty());
        let mut found_gfci = false;
        for item in placed {
            let label = item.as_str().unwrap();
            for dev in s.doc().unwrap().arch.electrical.iter() {
                if electrical_label(dev.id) == label && dev.kind == cadcraft_doc::arch::ElectricalKind::Gfci {
                    found_gfci = true;
                    break;
                }
            }
        }
        assert!(found_gfci, "kitchen should place GFCI outlets: {reply}");
    }

    // --- Hardening tests: contract edge cases and hostile points. ---

    /// Escape leaves nothing behind: no outlets, no prompt, no error.
    #[test]
    fn auto_outlets_escape_leaves_nothing_behind() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none(), "escape ends the tool");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "escape leaves no outlets");
        assert!(!s.log.iter().any(|l| l.contains("invalid parameters")), "cancel logs nothing",);
    }

    /// A NaN point is rejected: the tool re-prompts instead of placing anything.
    #[test]
    fn auto_outlets_nan_point_reprompts() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        assert!(s.current_prompt().is_some(), "a non-finite point re-prompts instead of placing outlets",);
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "a non-finite point should not place outlets",);
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// A finite but far-off point (huge value) is rejected the same way.
    #[test]
    fn auto_outlets_huge_point_reprompts() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(1e30, 1e30))).unwrap();
        assert!(s.current_prompt().is_some(), "a far point re-prompts");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "a far point should not place outlets",);
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// Enter with no room selected re-prompts with a clear message (no dead end).
    #[test]
    fn auto_outlets_enter_before_click_reprompts() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "Enter with no room re-prompts");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "no outlets before a room click",);
        assert!(!s.log.iter().any(|l| l.contains("invalid parameters")), "no dead end",);
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// `All` on a drawing with no rooms re-prompts rather than finishing.
    #[test]
    fn auto_outlets_all_with_no_rooms_reprompts() {
        let mut s = Session::new();
        s.start("outlets.auto").unwrap();
        s.input(Input::Keyword("All".into())).unwrap();
        assert!(s.current_prompt().is_some(), "All with no rooms re-prompts");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "no outlets",);
        assert!(!s.log.iter().any(|l| l.contains("invalid parameters")), "no dead end",);
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// A `NEG_INFINITY` point is rejected exactly like `NaN`: re-prompt, nothing placed.
    #[test]
    fn auto_outlets_tool_neg_infinity_point_reprompts() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(f64::NEG_INFINITY, 0.0))).unwrap();
        assert!(s.current_prompt().is_some(), "a negative infinity re-prompts");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "no outlets placed for a non-finite point");
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// Clicking in a drawing with no rooms (and no walls) re-prompts; nothing is placed.
    #[test]
    fn auto_outlets_tool_empty_drawing_click_reprompts() {
        let mut s = Session::new();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
        assert!(s.current_prompt().is_some(), "a click in an empty drawing re-prompts");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "no outlets in an empty drawing");
        assert!(!s.log.iter().any(|l| l.contains("invalid parameters")), "no dead end");
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none());
    }

    /// Typing whitespace-only text when a room is already targeted finishes the tool
    /// (documents the empty-text → finish contract in `OutletsAutoM::word`).
    #[test]
    fn auto_outlets_tool_empty_text_after_click_finishes() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        s.input(Input::Text("   ".into())).unwrap();
        assert!(s.current_prompt().is_none(), "empty text finished the tool");
        assert!(s.doc().unwrap().arch.electrical.len() >= 4, "outlets were placed");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    /// Clicking after `All` overrides to the specific room under the cursor, so Enter
    /// fills only that room and not every room on the level.
    #[test]
    fn auto_outlets_tool_click_after_all_overrides_to_single_room() {
        let mut s = two_rooms();
        s.start("outlets.auto").unwrap();
        s.input(Input::Keyword("All".into())).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        assert!(s.current_prompt().is_some(), "prompt persists after re-targeting");
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert!(devices_in(&s, -1.0, 3.8) > 0, "left room was filled");
        assert!(devices_in(&s, 4.2, 9.0) == 0, "right room was NOT filled");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }
}
