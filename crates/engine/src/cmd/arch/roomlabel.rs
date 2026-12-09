//! The `room.label` command: choose which area a room's plan label shows.
//!
//! JSON parameters: `room` (`"r3"`, a leading `r` optional) and `area` (`"interior"` or
//! `"standard"`), both required. Returns `{"room", "area"}`. A refused request changes nothing
//! and pushes no undo step. The 2D plan is rebuilt on every build, so no arch revision is needed.
//!
//! Started from a tool, [`RoomLabelTool`] asks for a point inside a room on the shown level, then
//! for the label's text (default the room's name). The `Interior` and `Standard` keywords choose
//! the area. Enter finishes through `room.label`; a changed text first renames the room through
//! `room`, since the label prints the room's name.

use cadcraft_arch::room::room_at;
use cadcraft_doc::arch::{ArchId, LabelArea, Room};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, find_command};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

/// Command specs for the room label module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("room.label", "Room Label", run_room_label)
            .menu(&["Architecture", "Rooms and Levels", "Room Label"])
            .params("{room: \"r1\", area: \"interior\"|\"standard\"}")
            .interactive(|_| Ok(Box::new(RoomLabelTool::default()))),
    ]
}

fn run_room_label(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "room.label";
    let raw = match p.get("room") {
        Some(Value::String(t)) => t.trim().to_string(),
        Some(_) => return Err(bad(CMD, "`room` must be a string like \"r1\"")),
        None => return Err(bad(CMD, "`room` (\"r1\") is required")),
    };
    let area = match p.get("area") {
        Some(Value::String(t)) => LabelArea::from_key(t.trim()).ok_or_else(|| bad(CMD, format!("unknown `area` `{t}` (interior or standard)")))?,
        Some(_) => return Err(bad(CMD, "`area` must be \"interior\" or \"standard\"")),
        None => return Err(bad(CMD, "`area` (\"interior\" or \"standard\") is required")),
    };
    let digits = raw.get(..1).filter(|pre| pre.eq_ignore_ascii_case("r")).and_then(|_| raw.get(1..)).unwrap_or(&raw);
    let id = digits.parse::<u32>().map(ArchId).map_err(|_| bad(CMD, format!("unknown room `{raw}`")))?;
    let index = s.doc()?.arch.rooms.iter().position(|r| r.id == id).ok_or_else(|| bad(CMD, format!("unknown room `{raw}`")))?;
    let d = s.doc_mut()?;
    let room = d.arch.rooms.get_mut(index).ok_or_else(|| bad(CMD, format!("unknown room `{raw}`")))?;
    room.label_area = area;
    Ok(json!({"room": format!("r{}", id.0), "area": area.key()}))
}

/// The prompt machine behind the Room Label tool.
#[derive(Default)]
pub struct RoomLabelTool {
    /// The clicked room and the area its label will show; `None` until a room is clicked.
    picked: Option<(ArchId, LabelArea)>,
}

/// The room with `id` in the current drawing.
fn find_room(s: &Session, id: ArchId) -> Option<&Room> {
    s.try_doc()?.arch.rooms.iter().find(|r| r.id == id)
}

/// A command refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

impl RoomLabelTool {
    /// Take the room on the shown level that contains `p`.
    fn pick(&mut self, s: &Session, p: Vec2) -> Result<Step> {
        let arch = &s.doc()?.arch;
        let room = room_at(arch, arch.plan_level.unwrap_or(0), p).and_then(|id| arch.rooms.iter().find(|r| r.id == id));
        let Some(room) = room else {
            return Err(EngineError::Other("There is no room there. Click inside a room.".into()));
        };
        self.picked = Some((room.id, room.label_area));
        Ok(Step::Continue)
    }

    /// Label the picked room, renaming it first when `text` is a new name.
    fn finish(&mut self, s: &mut Session, text: &str) -> Result<Step> {
        let Some((id, area)) = self.picked else { return Ok(Step::Cancel) };
        let Some(name) = find_room(s, id).map(|r| r.name.clone()) else {
            self.picked = None;
            return Err(EngineError::Other("That room is gone. Click inside a room.".into()));
        };
        let room = format!("r{}", id.0);
        let text = text.trim();
        // The id is what an unnamed room's label shows, so accepting it is not a rename.
        let rename = !text.is_empty() && text != name && !(name.is_empty() && text == room);
        // The commands' own run functions, not `execute`: finishing the tool records the one undo
        // step, and `execute` would record another for each call.
        if rename {
            let command = find_command("room").ok_or_else(|| EngineError::UnknownCommand("room".into()))?;
            (command.run)(s, &json!({"id": room, "name": text})).map_err(retry)?;
        }
        run_room_label(s, &json!({"room": room, "area": area.key()})).map_err(retry)?;
        Ok(Step::Done)
    }
}

impl Interactive for RoomLabelTool {
    fn name(&self) -> &'static str {
        "room.label"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let Some((id, area)) = self.picked else {
            return Prompt::new("Specify a point inside a room", Accept::POINT);
        };
        let name = find_room(s, id).map(|r| r.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("r{}", id.0));
        let message = match area {
            LabelArea::Interior => "Enter label text (interior area)",
            LabelArea::Standard => "Enter label text (standard area)",
        };
        Prompt::new(message, Accept::TEXT).kw(&["Interior", "Standard"]).default(name)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(p) => self.pick(s, p),
            Input::Enter if self.picked.is_none() => Ok(Step::Cancel),
            Input::Enter => self.finish(s, ""),
            Input::Keyword(k) => {
                if let (Some((_, area)), Some(chosen)) = (self.picked.as_mut(), LabelArea::from_key(&k.to_ascii_lowercase())) {
                    *area = chosen;
                }
                Ok(Step::Continue)
            }
            Input::Text(t) if self.picked.is_some() => self.finish(s, &t),
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Start the tool and click at `p`.
    fn click(s: &mut Session, p: Vec2) -> Result<()> {
        s.start("room.label").unwrap();
        s.input(Input::Point(p))
    }

    fn running(s: &Session) -> Option<&str> {
        s.running.as_ref().map(|r| r.id.as_str())
    }

    #[test]
    fn room_label_tool_labels_the_clicked_room() {
        let mut s = session();
        click(&mut s, Vec2::new(2.0, 1.5)).unwrap();
        s.cmdline("Standard").unwrap();
        s.cmdline("Living Room").unwrap();
        assert_eq!(running(&s), None);
        assert_eq!(undo_len(&s), 1);
        let room = &s.doc().unwrap().arch.rooms[0];
        assert_eq!(room.name, "Living Room");
        assert_eq!(room.label_area, LabelArea::Standard);
    }

    #[test]
    fn room_label_tool_defaults_to_the_room_name() {
        let mut s = session();
        s.doc_mut().unwrap().arch.rooms[0].name = "Den".into();
        let depth = undo_len(&s);
        click(&mut s, Vec2::new(2.0, 1.5)).unwrap();
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("Den"));
        s.input(Input::Enter).unwrap();
        assert_eq!(running(&s), None);
        assert_eq!(s.doc().unwrap().arch.rooms[0].name, "Den");
        assert_eq!(undo_len(&s), depth + 1);
    }

    #[test]
    fn room_label_tool_reprompts_outside_every_room() {
        let mut s = session();
        let depth = undo_len(&s);
        // A refusal is a re-prompt, not an error: the tool stays where it was.
        click(&mut s, Vec2::new(20.0, 20.0)).unwrap();
        assert_eq!(running(&s), Some("room.label"));
        assert_eq!(s.current_prompt().unwrap().message, "Specify a point inside a room");
        assert_eq!(undo_len(&s), depth);
        s.input(Input::Point(Vec2::new(2.0, 1.5))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(running(&s), None);
        assert_eq!(undo_len(&s), depth + 1);
    }

    fn session() -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)], ..Room::default() });
        s
    }

    fn undo_len(s: &Session) -> usize {
        s.state().map(|st| st.undo.len()).unwrap_or_default()
    }

    #[test]
    fn room_label_sets_area_kind_one_undo_step_no_arch_revision() {
        let mut s = session();
        let (depth, rev) = (undo_len(&s), s.doc().unwrap().arch_revision);
        let r = s.execute("room.label", &json!({"room": "r0", "area": "standard"})).unwrap();
        assert_eq!(r, json!({"room": "r0", "area": "standard"}));
        assert_eq!(s.doc().unwrap().arch.rooms[0].label_area, LabelArea::Standard);
        assert_eq!(undo_len(&s), depth + 1);
        assert_eq!(s.doc().unwrap().arch_revision, rev);
        s.execute("room.label", &json!({"room": "0", "area": "interior"})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].label_area, LabelArea::Interior);
    }

    #[test]
    fn refusals_change_nothing() {
        let mut s = session();
        let depth = undo_len(&s);
        let before = s.doc().unwrap().arch.rooms.clone();
        for p in [
            json!({}),
            json!({"room": "r0"}),
            json!({"area": "standard"}),
            json!({"room": "r9", "area": "standard"}),
            json!({"room": "r0", "area": "gross"}),
            json!({"room": 0, "area": "standard"}),
            json!({"room": "r0", "area": 1}),
            json!({"room": "rx", "area": "standard"}),
            json!({"room": null, "area": null}),
        ] {
            assert!(s.execute("room.label", &p).is_err(), "{p}");
        }
        assert_eq!(undo_len(&s), depth);
        assert_eq!(s.doc().unwrap().arch.rooms, before);
    }

    #[test]
    fn room_label_accepts_case_insensitive_prefix_and_whitespace() {
        let mut s = session();
        s.execute("room.label", &json!({"room": " R0 ", "area": "standard"})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].label_area, LabelArea::Standard);
        s.execute("room.label", &json!({"room": "r0", "area": "interior"})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms[0].label_area, LabelArea::Interior);
    }
}
