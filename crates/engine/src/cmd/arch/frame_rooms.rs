//! `room.framing`: where the joists under the floors of single rooms differ from the house's, and how the replies say
//! how floors are framed.

use cadcraft_arch::frame::{FloorNote, Framed, HouseFrame, Joists};
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchId, ArchModel, Room, RoomFraming, room_label, wall_label};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::frame::{size, spacing};
use super::frame_parts::{choice, ids};
use super::framing::number;
use super::trim::Pick;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const CMD: &str = "room.framing";
const KEYS: [&str; 7] =
    ["joistDirection", "joistSize", "joistSpacing", "blocking", "ceilingJoistDirection", "ceilingJoistSize", "ceilingJoistSpacing"];
/// Those of them for the joists over the ceiling.
const OF_A_CEILING: &str = "ceilingJoist";
/// The shortest line that gives a direction (m).
const SHORTEST: f64 = 0.01;

/// Why the floor of `r` never has joists.
fn never(model: &ArchModel, r: &Room) -> Option<&'static str> {
    use cadcraft_doc::arch::{LevelKind, RoomType};
    let landing = model.level(r.level).is_some_and(|l| l.kind == LevelKind::Landing);
    match r.room_type {
        RoomType::Deck => Some("a deck has a frame of its own"),
        RoomType::OpenBelow => Some("it has no floor"),
        RoomType::Garage => Some("it is a garage, and a garage floor is cement, concrete or gravel, never wood"),
        _ if cadcraft_arch::garage::is_garage(model, r) => Some(
            "a garage door opens into it, so it counts as a garage, and a garage floor is cement, concrete or gravel, never wood; \
             if it is no garage, give it another type",
        ),
        _ if landing => Some("the floor of a landing hangs between its walls"),
        _ if !cadcraft_arch::frame::level_has_joists(model, r.level) => Some("its floor lies on the ground"),
        _ => None,
    }
}

/// Why no joists lie over the ceiling of `r`.
fn no_ceiling(model: &ArchModel, r: &Room) -> Option<&'static str> {
    use cadcraft_doc::arch::RoomType;
    match r.room_type {
        RoomType::Deck => Some("a deck has no ceiling"),
        _ if !r.flat_ceiling => Some("its ceiling is the underside of the roof"),
        _ if !model.roofs.iter().any(|f| f.level == r.level) => {
            Some("no roof lies over its level: the joists of the floor over it carry its ceiling")
        }
        _ => None,
    }
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let given = |ceiling: bool| KEYS.iter().filter(|k| k.starts_with(OF_A_CEILING) == ceiling && p.get(**k).is_some()).count();
    let (over, under) = (given(true) > 0, given(false) > 0);
    // Going back to the house is never refused.
    let clears = (over || under) && KEYS.iter().filter_map(|k| p.get(*k)).all(Value::is_null);
    let why_not = |r: &Room| {
        let id = room_label(r.id);
        let floor = || never(model, r).map(|why| format!("{id} has no joists: {why}"));
        let ceiling = || no_ceiling(model, r).map(|why| format!("{id} has no ceiling joists: {why}"));
        match (under, over) {
            _ if clears => None,
            (true, _) => floor().or_else(|| over.then(ceiling).flatten()),
            (false, true) => ceiling(),
            // Without a value for either it reads what there is.
            (false, false) => floor().filter(|_| ceiling().is_some()),
        }
    };
    let all = || model.rooms.iter().filter(|r| why_not(r).is_none()).map(|r| r.id).collect();
    let (ids, _) = ids(CMD, p, 'r', all, |id| model.room(id).is_some())?;
    let mut made = Vec::with_capacity(ids.len());
    for r in ids.iter().filter_map(|id| model.room(*id)) {
        if let Some(why) = why_not(r) {
            return Err(bad(CMD, why));
        }
        let mut f = r.framing.as_deref().cloned().unwrap_or_default();
        if p.get("joistDirection").is_some() {
            f.joist_direction = number(CMD, p, "joistDirection")?.map(|d| d.rem_euclid(180.0));
        }
        size(CMD, p, "joistSize", &mut f.joist)?;
        spacing(CMD, p, "joistSpacing", &mut f.joist_spacing)?;
        choice(CMD, p, "blocking", "true, false", &mut f.blocking)?;
        if p.get("ceilingJoistDirection").is_some() {
            f.ceiling_joist_direction = number(CMD, p, "ceilingJoistDirection")?.map(|d| d.rem_euclid(180.0));
        }
        size(CMD, p, "ceilingJoistSize", &mut f.ceiling_joist)?;
        spacing(CMD, p, "ceilingJoistSpacing", &mut f.ceiling_joist_spacing)?;
        f.check().map_err(|e| bad(CMD, e))?;
        made.push((r.id, (f != RoomFraming::default()).then(|| Box::new(f))));
    }
    let doc = s.doc_mut()?;
    for (id, framing) in made {
        if let Some(r) = doc.arch.rooms.iter_mut().find(|r| r.id == id) {
            r.framing = framing;
        }
    }
    doc.touch_arch();
    let model = &doc.arch;
    let frame = HouseFrame::make(model, None);
    let rows: Vec<Value> = ids.iter().filter_map(|id| model.room(*id)).map(|r| room_row(model, &frame, r)).collect();
    let about = |n: &FloorNote| n.room.is_some_and(|r| ids.contains(&r));
    let mut said = notes(model, &frame, about);
    said.extend(super::frame_roofs::notes(&frame, |n| n.of.framed == Framed::Ceiling && ids.contains(&n.of.id)));
    Ok(json!({ "rooms": rows, "notes": said }))
}

/// How the floor of `r` is framed, under the names it is set with: as its frame has it, else its own values.
fn room_row(model: &ArchModel, frame: &HouseFrame, r: &Room) -> Value {
    let own = r.framing.as_deref().cloned().unwrap_or_default();
    let there = frame.joists_under(r.id);
    let over = frame.joists_over(r.id);
    let layout = model.frame.clone().unwrap_or_default().layout();
    let usual = layout.joist_spacing;
    let mut row = json!({
        "id": room_label(r.id),
        "joistDirection": there.map(|j| round(j.direction)).or(own.joist_direction),
        "joistSize": there.map(|j| j.size.to_string()).or(own.joist.map(|s| s.to_string())),
        "joistSpacing": there.map(|j| j.spacing).or(own.joist_spacing).unwrap_or(usual),
        "blocking": own.blocking.unwrap_or(false),
    });
    if no_ceiling(model, r).is_none() {
        row["ceilingJoistDirection"] = json!(over.map(|j| round(j.direction)).or(own.ceiling_joist_direction));
        row["ceilingJoistSize"] = json!(over.map(|j| j.size.to_string()).or(own.ceiling_joist.map(|s| s.to_string())));
        row["ceilingJoistSpacing"] = json!(over.map(|j| j.spacing).or(own.ceiling_joist_spacing).unwrap_or(layout.ceiling_joist_spacing));
    }
    row
}

/// To a ten-millionth, so that what a turn leaves over does not show.
fn round(v: f64) -> f64 {
    (v * 1e7).round() / 1e7
}

/// The rooms whose floors differ from the house's.
pub(super) fn own_rows(model: &ArchModel, frame: &HouseFrame) -> Vec<Value> {
    model.rooms.iter().filter(|r| r.framing.is_some()).map(|r| room_row(model, frame, r)).collect()
}

/// How the floor of each level is framed: its joists, and the heights of their underside and their top.
pub(super) fn level_rows(model: &ArchModel, frame: &HouseFrame) -> Vec<Value> {
    let one = |level: u32, j: &Joists| {
        json!({
            "level": level, "joistSize": j.size.to_string(), "joistSpacing": j.spacing, "joistDirection": round(j.direction),
            "bottom": round(j.z.0), "top": round(j.z.1),
        })
    };
    model.levels.iter().filter_map(|l| Some(one(l.index, frame.joists(l.index)?))).collect()
}

/// What there is to say about the floors, by the room, the wall or the level it is about.
pub(super) fn notes(model: &ArchModel, frame: &HouseFrame, about: impl Fn(&FloorNote) -> bool) -> Vec<Value> {
    let whose = |n: &FloorNote| {
        let level = || model.level(n.level).map(|l| l.name.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("level {}", n.level));
        n.room.map(room_label).or(n.wall.map(wall_label)).unwrap_or_else(level)
    };
    frame.floor_notes().filter(|n| about(n)).map(|n| json!({ "id": whose(n), "note": n.text })).collect()
}

/// What a click of the tool sets.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Setting {
    /// Two clicks: a line the way the joists run.
    #[default]
    Line,
    Blocking,
    NoBlocking,
    House,
    /// Two clicks: a line the way the joists over the ceiling run.
    Ceiling,
}

const WORDS: [(&str, Setting); 5] = [
    ("Line", Setting::Line),
    ("BLocking", Setting::Blocking),
    ("NOblocking", Setting::NoBlocking),
    ("House", Setting::House),
    ("Ceiling", Setting::Ceiling),
];

/// The tool: draw a line in a room and its joists run that way, or choose something else and pick rooms.
#[derive(Default)]
struct JoistsM {
    chosen: Setting,
    /// The room a line was begun in, and where.
    from: Option<(ArchId, Vec2)>,
    picked: usize,
}

impl JoistsM {
    fn set(&self, s: &mut Session, id: ArchId, to: Option<Vec2>) -> Result<()> {
        let mut params = json!({ "ids": [room_label(id)] });
        match self.chosen {
            Setting::Line | Setting::Ceiling => {
                let way = to.zip(self.from).map(|(to, (_, from))| to - from).filter(|d| d.len() > SHORTEST);
                let way = way.ok_or_else(|| EngineError::Other("The line needs two points.".into()))?;
                let key = if self.chosen == Setting::Line { "joistDirection" } else { "ceilingJoistDirection" };
                params[key] = json!(round(way.y.atan2(way.x).to_degrees().rem_euclid(180.0)));
            }
            Setting::Blocking => params["blocking"] = json!(true),
            Setting::NoBlocking => params["blocking"] = json!(false),
            Setting::House => KEYS.iter().for_each(|k| params[*k] = Value::Null),
        }
        s.execute(CMD, &params).map(|_| ()).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })
    }

    fn click(&mut self, s: &mut Session, p: Vec2) -> Result<()> {
        if let Some((id, _)) = self.from {
            self.set(s, id, Some(p))?;
            self.from = None;
            self.picked += 1;
            return Ok(());
        }
        let id = Pick::Room.under(&s.doc()?.arch, p).ok_or_else(|| EngineError::Other("No room is there. Pick again.".into()))?;
        if matches!(self.chosen, Setting::Line | Setting::Ceiling) {
            self.from = Some((id, p));
            return Ok(());
        }
        self.set(s, id, None)?;
        self.picked += 1;
        Ok(())
    }
}

impl Interactive for JoistsM {
    fn name(&self) -> &'static str {
        CMD
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = match (self.chosen, self.from, self.picked) {
            (_, Some(_), _) => "Pick the other end of the line: the joists run along it",
            (Setting::Ceiling, None, 0) => "Draw a line the way the joists over the ceiling run: pick its start in the room",
            (Setting::Line, None, 0) => "Draw a line the way the joists run: pick its start in the room",
            (Setting::Line | Setting::Ceiling, None, _) => "Pick the start of a line in the next room, or press Enter to end",
            (_, None, 0) => "Pick a room",
            _ => "Pick the next room, or press Enter to end",
        };
        let words = WORDS.map(|(word, _)| word);
        let chosen = WORDS.iter().find(|(_, set)| *set == self.chosen).map_or("Line", |(word, _)| word);
        Prompt::new(message, Accept::POINT).kw(&words).default(chosen.to_string()).base_opt(self.from.map(|(_, p)| p))
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => return Ok(Step::Done),
            Input::Keyword(k) => {
                let chosen = WORDS.iter().find(|(word, _)| word.eq_ignore_ascii_case(&k)).map(|(_, set)| *set);
                self.chosen = chosen.ok_or_else(|| EngineError::Other("Choose one of the listed settings.".into()))?;
                self.from = None;
            }
            Input::Point(p) if p.is_finite() => {
                self.click(s, p)?;
                super::frame_roofs::say_without_a_frame(s);
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        match self.from.filter(|_| cursor.is_finite()) {
            Some((_, from)) => super::framing::outline_preview(&[from, cursor]),
            None => Pick::Room.preview(s, cursor),
        }
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Room Framing", run)
            .menu(&["Architecture", "Rooms and Levels", "Room Framing"])
            .interactive(|_| Ok(Box::new(JoistsM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two storeys, a room on each, a stem wall.
    fn house() -> Session {
        let mut s = Session::new();
        let ring = json!([[0, 0], [8, 0], [8, 6], [0, 6]]);
        s.execute("wall", &json!({ "points": ring, "closed": true, "exterior": true })).unwrap();
        s.execute("level", &json!({ "above": 0, "name": "Upper" })).unwrap();
        s.execute("wall", &json!({ "points": ring, "closed": true, "exterior": true, "level": "Upper" })).unwrap();
        s.execute("wall", &json!({ "points": [[5, 0], [5, 6]], "exterior": false, "level": "Upper" })).unwrap();
        for level in ["Upper", "Level 1"] {
            let _ = s.execute("roomdetect", &json!({ "level": level }));
        }
        let rooms = s.doc().unwrap().arch.rooms.len();
        assert!(rooms >= 2, "{rooms}");
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        s
    }

    fn upper(s: &Session) -> Vec<String> {
        s.doc().unwrap().arch.rooms.iter().filter(|r| r.level == 1).map(|r| room_label(r.id)).collect()
    }

    #[test]
    fn a_room_is_framed_as_asked_and_null_goes_back_to_the_house() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        let id = upper(&s)[0].clone();
        let usual = s.execute(CMD, &json!({ "ids": [id] })).unwrap()["rooms"][0].clone();
        assert_eq!((&usual["joistDirection"], &usual["joistSize"], &usual["blocking"]), (&json!(90.0), &json!("2x10"), &json!(false)));
        let own = json!({ "ids": [id], "joistDirection": 180, "joistSize": "2x8", "joistSpacing": 0.3, "blocking": true });
        let r = s.execute(CMD, &own).unwrap();
        for (key, want) in [("joistDirection", json!(0.0)), ("joistSize", json!("2x8")), ("joistSpacing", json!(0.3)), ("blocking", json!(true))] {
            assert_eq!(r["rooms"][0][key], want, "{key}: {r}");
        }
        let listed = s.execute("arch.inspect", &json!({ "framing": true })).unwrap();
        assert_eq!(listed["framing"]["roomFraming"], r["rooms"]);
        let level = &listed["framing"]["floorFraming"].as_array().unwrap().iter().find(|l| l["level"] == 1).unwrap().clone();
        assert_eq!((&level["joistSize"], &level["joistDirection"], &level["bottom"]), (&json!("2x10"), &json!(90.0), &json!(2.447)));
        let mut none = json!({ "ids": "all" });
        KEYS.iter().for_each(|k| none[*k] = Value::Null);
        s.execute(CMD, &none).unwrap();
        assert_eq!(s.doc().unwrap().arch, bare, "nothing of its own is stored");
    }

    #[test]
    fn what_cannot_be_is_refused_and_changes_nothing() {
        let mut s = house();
        let id = upper(&s)[0].clone();
        s.execute("foundation", &json!({ "level": 0, "kind": "slab" })).unwrap();
        let ground = room_label(s.doc().unwrap().arch.rooms.iter().find(|r| r.level == 0).unwrap().id);
        let before = s.doc().unwrap().arch.clone();
        for (p, says) in [
            (json!({ "blocking": true }), "ids"),
            (json!({ "ids": ["r99"], "blocking": true }), "r99"),
            (json!({ "ids": [ground], "blocking": true }), "lies on the ground"),
            (json!({ "ids": [id], "joistDirection": "east" }), "joistDirection"),
            (json!({ "ids": [id], "joistSize": "2x7" }), "joistSize"),
            (json!({ "ids": [id], "joistSize": 0.2 }), "joistSize"),
            (json!({ "ids": [id], "joistSpacing": 0 }), "joistSpacing"),
            (json!({ "ids": [id], "blocking": "yes" }), "blocking"),
        ] {
            let e = s.execute(CMD, &p).unwrap_err().to_string();
            assert!(e.contains(says), "{p}: {e}");
            assert_eq!(s.doc().unwrap().arch, before, "{p}");
        }
    }

    /// Wood never lies in the floor of a garage, whatever is asked.
    #[test]
    fn the_floor_of_a_garage_takes_no_joists() {
        let mut s = house();
        s.execute("foundation", &json!({ "kind": "stem" })).unwrap();
        let ground = room_label(s.doc().unwrap().arch.rooms.iter().find(|r| r.level == 0).unwrap().id);
        let ask = |s: &mut Session| s.execute(CMD, &json!({ "ids": [ground], "joistDirection": 0 }));
        ask(&mut s).unwrap();
        for (cmd, p, says) in [
            ("room.edit", json!({ "id": ground, "type": "garage" }), "it is a garage"),
            ("room.edit", json!({ "id": ground, "type": "other" }), ""),
            ("garagedoor", json!({ "wall": "w0", "offset": 4, "width": 2.6, "height": 2.1 }), "a garage door opens into it"),
        ] {
            s.execute(cmd, &p).unwrap();
            let before = s.doc().unwrap().arch.clone();
            match ask(&mut s) {
                Ok(_) => assert!(says.is_empty(), "{cmd}"),
                Err(e) => {
                    let e = e.to_string();
                    assert!(!says.is_empty() && e.contains(says) && e.contains("cement, concrete or gravel, never wood"), "{cmd}: {e}");
                    assert_eq!(s.doc().unwrap().arch, before);
                }
            }
        }
        // All rooms are those that can have joists, and the house says why this one has none.
        let r = s.execute(CMD, &json!({ "ids": "all", "blocking": true })).unwrap();
        assert!(r["rooms"].as_array().unwrap().iter().all(|r| r["id"] != json!(ground)), "{r}");
        let framed = s.execute("framing", &json!({ "enabled": true })).unwrap();
        assert!(
            framed["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == json!(ground) && n["note"].as_str().unwrap().contains("counts as a garage"))
        );
        assert!(framed["floorFraming"].as_array().unwrap().iter().all(|l| l["level"] != 0), "{framed}");
        // With a type of its own it is none.
        s.execute("room.edit", &json!({ "id": ground, "type": "utility" })).unwrap();
        ask(&mut s).unwrap();
    }

    #[test]
    fn a_landing_has_no_joists_and_says_why() {
        let mut s = house();
        s.execute("level", &json!({ "name": "Landing", "elevation": 1.2, "kind": "landing" })).unwrap();
        s.execute("wall", &json!({ "points": [[20, 0], [24, 0], [24, 3], [20, 3]], "closed": true, "exterior": true, "level": "Landing" })).unwrap();
        s.execute("roomdetect", &json!({ "level": "Landing" })).unwrap();
        let level = s.doc().unwrap().arch.levels.iter().find(|l| l.name == "Landing").unwrap().index;
        let id = room_label(s.doc().unwrap().arch.rooms.iter().find(|r| r.level == level).unwrap().id);
        let e = s.execute(CMD, &json!({ "ids": [id], "joistDirection": 0 })).unwrap_err().to_string();
        assert!(e.contains("hangs between its walls") && !e.contains("ground"), "{e}");
    }

    #[test]
    fn every_room_reads_back_what_all_of_them_were_given() {
        let mut s = house();
        let r = s.execute(CMD, &json!({ "ids": "all", "joistDirection": 0, "joistSpacing": 0.3 })).unwrap();
        let rows = r["rooms"].as_array().unwrap();
        assert!(rows.len() >= 3, "{r}");
        for row in rows {
            assert_eq!((&row["joistDirection"], &row["joistSpacing"], &row["joistSize"]), (&json!(0.0), &json!(0.3), &json!("2x10")), "{r}");
        }
    }

    #[test]
    fn a_line_in_a_room_turns_its_joists() {
        let mut s = house();
        s.doc_mut().unwrap().arch.plan_level = Some(1);
        let way = |s: &Session, k: usize| {
            let id = upper(s)[k].clone();
            let model = &s.doc().unwrap().arch;
            model.rooms.iter().find(|r| room_label(r.id) == id).unwrap().framing.as_ref().and_then(|f| f.joist_direction)
        };
        s.start(CMD).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 1.0))).unwrap();
        assert!((0..upper(&s).len()).any(|k| way(&s, k) == Some(0.0)));
        // A line without a length asks again.
        s.input(Input::Point(Vec2::new(6.0, 1.0))).unwrap();
        let before = s.doc().unwrap().arch.clone();
        let _ = s.input(Input::Point(Vec2::new(6.0, 1.0)));
        assert_eq!(s.doc().unwrap().arch, before);
        s.input(Input::Keyword("BLocking".into())).unwrap();
        s.input(Input::Point(Vec2::new(6.0, 1.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.rooms.iter().any(|r| r.framing.as_ref().is_some_and(|f| f.blocking == Some(true))));
        s.start(CMD).unwrap();
        s.input(Input::Text("House".into())).unwrap();
        for x in [1.0, 6.0] {
            s.input(Input::Point(Vec2::new(x, 1.0))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.rooms.iter().all(|r| r.framing.is_none()));
    }

    /// What a room has of its own goes where it goes.
    #[test]
    fn the_framing_of_a_room_is_kept_when_its_walls_move_and_turns_with_the_house() {
        let mut s = house();
        let id = upper(&s)[0].clone();
        s.execute(CMD, &json!({ "ids": [id], "joistDirection": 0, "blocking": true })).unwrap();
        let own = |s: &Session| s.doc().unwrap().arch.rooms.iter().filter_map(|r| r.framing.as_deref().cloned()).collect::<Vec<_>>();
        let before = own(&s);
        s.execute("arch.wall.move", &json!({ "id": "w8", "to": [5.5, 0] })).ok();
        s.execute("roomdetect", &json!({ "level": "Upper" })).unwrap();
        assert_eq!(own(&s), before);
        let walls: Vec<String> = s.doc().unwrap().arch.walls.iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex()).collect();
        s.execute("rotate", &json!({ "handles": walls, "base": [0, 0], "angle": 90 })).unwrap();
        let turned = own(&s);
        assert!(turned.len() == 1 && turned[0].joist_direction.is_some_and(|d| (d - 90.0).abs() < 1e-6), "{turned:?}");
    }

    #[test]
    fn the_joists_of_a_ceiling_turn_and_are_mirrored_with_the_house_and_with_a_copy_of_it() {
        let house = || {
            let mut s = house();
            s.execute("roofauto", &json!({ "style": "gable", "pitch": 6, "level": "Upper" })).unwrap();
            s
        };
        for copy in [false, true] {
            let mut s = house();
            let id = upper(&s)[0].clone();
            let ask = json!({ "ids": [id], "joistDirection": 30, "ceilingJoistDirection": 20, "ceilingJoistSize": "2x8" });
            s.execute(CMD, &ask).unwrap();
            let ways = |s: &Session| {
                let last = s.doc().unwrap().arch.rooms.iter().rev().find_map(|r| r.framing.as_deref().cloned()).unwrap();
                [last.joist_direction, last.ceiling_joist_direction].map(|d| d.map(|d| (d * 1e6).round() / 1e6))
            };
            let all = |s: &Session| {
                let m = &s.doc().unwrap().arch;
                let walls = m.walls.iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex());
                walls.chain(m.rooms.iter().map(|r| cadcraft_doc::arch::room_handle(r.id).hex())).collect::<Vec<String>>()
            };
            let walls = all(&s);
            s.execute("rotate", &json!({ "handles": walls, "base": [40, 0], "angle": 90, "copy": copy })).unwrap();
            assert_eq!(ways(&s), [Some(120.0), Some(110.0)], "turned, copy {copy}");
        }
        let mut s = house();
        let id = upper(&s)[0].clone();
        s.execute(CMD, &json!({ "ids": [id], "joistDirection": 30, "ceilingJoistDirection": 20, "ceilingJoistSize": "2x8" })).unwrap();
        let walls: Vec<String> = s.doc().unwrap().arch.walls.iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex()).collect();
        s.execute("mirror", &json!({ "handles": walls, "p1": [40, 0], "p2": [40, 10], "erase": true })).unwrap();
        let own: Vec<_> =
            s.doc().unwrap().arch.rooms.iter().filter_map(|r| r.framing.as_deref()).map(|f| (f.joist_direction, f.ceiling_joist_direction)).collect();
        assert!(matches!(own[..], [(Some(a), Some(b))] if (a - 150.0).abs() < 1e-6 && (b - 160.0).abs() < 1e-6), "{own:?}");
    }
}
