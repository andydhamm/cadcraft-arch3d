//! `wall.framing` and `opening.framing`: where the lumber of single walls and round single openings differs from the
//! house's, and how the replies say it.

use cadcraft_arch::frame::{HouseFrame, unframed};
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{
    ArchId, ArchModel, CornerLayout, HeaderKind, HeaderSide, JunctionLayout, Opening, OpeningFraming, Wall, WallFraming, opening_label, wall_label,
};
use cadcraft_geom::Vec2;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::frame::{size, spacing};
use super::framing::number;
use super::trim::{Pick, targets};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const WALL: &str = "wall.framing";
const OPENING: &str = "opening.framing";
/// Most walls named in one note.
const MOST_NAMED: usize = 8;

/// The value under `key`, one of `words` or true and false; null goes back to the house's.
pub(super) fn choice<T: DeserializeOwned>(cmd: &str, p: &Value, key: &str, words: &str, slot: &mut Option<T>) -> Result<()> {
    if let Some(v) = p.get(key) {
        *slot = serde_json::from_value(v.clone()).map_err(|_| bad(cmd, format!("`{key}` must be {words} or null")))?;
    }
    Ok(())
}

/// The whole number under `key`; null goes back to the house's.
fn whole(cmd: &str, p: &Value, key: &str, slot: &mut Option<u32>) -> Result<()> {
    if p.get(key).is_none() {
        return Ok(());
    }
    *slot = match number(cmd, p, key)? {
        None => None,
        Some(n) if n.fract() == 0.0 && (0.0..=1000.0).contains(&n) => Some(n as u32),
        Some(_) => return Err(bad(cmd, format!("`{key}` must be a whole number"))),
    };
    Ok(())
}

/// The objects under `ids`, or `id`; there is no default, or a script that forgets them would change the whole house.
pub(super) fn ids(cmd: &str, p: &Value, prefix: char, all: impl Fn() -> Vec<ArchId>, known: impl Fn(ArchId) -> bool) -> Result<(Vec<ArchId>, bool)> {
    if ["ids", "id"].iter().all(|k| p.get(*k).is_none_or(Value::is_null)) {
        return Err(bad(cmd, format!("`ids` is missing: a list such as [\"{prefix}0\"], or \"all\"")));
    }
    let (ids, named) = targets(cmd, p, "ids", prefix, all, known)?;
    if ids.is_empty() { Err(bad(cmd, "the drawing has nothing for it")) } else { Ok((ids, named)) }
}

/// Why `w` never has studs, whatever their size.
fn never(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    unframed(model, w).filter(|why| *why != "thin")
}

fn run_wall(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let all = || model.walls.iter().filter(|w| never(model, w).is_none()).map(|w| w.id).collect();
    let (ids, _) = ids(WALL, p, 'w', all, |id| model.wall(id).is_some())?;
    let mut made = Vec::with_capacity(ids.len());
    for w in ids.iter().filter_map(|id| model.wall(*id)) {
        if let Some(why) = never(model, w) {
            return Err(bad(WALL, format!("{} has no studs: {why}", wall_label(w.id))));
        }
        let mut f = w.framing.as_deref().cloned().unwrap_or_default();
        size(WALL, p, "studSize", &mut f.stud)?;
        spacing(WALL, p, "studSpacing", &mut f.stud_spacing)?;
        whole(WALL, p, "topPlates", &mut f.top_plates)?;
        choice(WALL, p, "bearing", "true, false", &mut f.bearing)?;
        choice(WALL, p, "balloon", "true, false", &mut f.balloon)?;
        choice(WALL, p, "cornerLayout", "three, twoAndClips", &mut f.corner)?;
        choice(WALL, p, "junctionLayout", "pair, ladder", &mut f.junction)?;
        choice(WALL, p, "blocking", "true, false", &mut f.blocking)?;
        f.check().map_err(|e| bad(WALL, e))?;
        made.push((w.id, (f != WallFraming::default()).then(|| Box::new(f))));
    }
    let doc = s.doc_mut()?;
    for (id, framing) in made {
        if let Some(w) = doc.arch.walls.iter_mut().find(|w| w.id == id) {
            w.framing = framing;
        }
    }
    doc.touch_arch();
    let model = &doc.arch;
    let frame = HouseFrame::make(model, None);
    let rows: Vec<Value> = ids.iter().filter_map(|id| model.wall(*id)).map(|w| wall_row(model, &frame, w)).collect();
    Ok(json!({ "walls": rows, "notes": notes(&frame, |n| ids.contains(&n.wall)) }))
}

fn run_opening(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let bare = |o: &Opening| model.wall(o.host).and_then(|w| never(model, w));
    let all = || model.openings.iter().filter(|o| bare(o).is_none()).map(|o| o.id).collect();
    let find = |id: ArchId| model.openings.iter().find(|o| o.id == id);
    let (ids, _) = ids(OPENING, p, 'o', all, |id| find(id).is_some())?;
    let mut made = Vec::with_capacity(ids.len());
    for o in ids.iter().filter_map(|id| find(*id)) {
        if let Some(why) = bare(o) {
            return Err(bad(OPENING, format!("{} is in {}, which has no studs: {why}", opening_label(o.id), wall_label(o.host))));
        }
        let mut f = o.framing.as_deref().cloned().unwrap_or_default();
        size(OPENING, p, "headerSize", &mut f.header)?;
        whole(OPENING, p, "headerPlies", &mut f.header_plies)?;
        choice(OPENING, p, "headerKind", "onEdge, flat", &mut f.header_kind)?;
        choice(OPENING, p, "headerSide", "outside, inside, middle", &mut f.header_side)?;
        whole(OPENING, p, "kingStuds", &mut f.king_studs)?;
        whole(OPENING, p, "trimmers", &mut f.trimmers)?;
        f.check().map_err(|e| bad(OPENING, e))?;
        made.push((o.id, (f != OpeningFraming::default()).then(|| Box::new(f))));
    }
    let doc = s.doc_mut()?;
    for (id, framing) in made {
        if let Some(o) = doc.arch.openings.iter_mut().find(|o| o.id == id) {
            o.framing = framing;
        }
    }
    doc.touch_arch();
    let model = &doc.arch;
    let frame = HouseFrame::make(model, None);
    let rows: Vec<Value> = model.openings.iter().filter(|o| ids.contains(&o.id)).map(|o| opening_row(&frame, o)).collect();
    Ok(json!({ "openings": rows, "notes": notes(&frame, |n| n.opening.is_some_and(|o| ids.contains(&o))) }))
}

/// What there is to say about the frame, by the wall or the opening it is about.
pub(super) fn notes(frame: &HouseFrame, about: impl Fn(&cadcraft_arch::frame::Note) -> bool) -> Vec<Value> {
    let one = |n: &cadcraft_arch::frame::Note| json!({ "id": n.opening.map_or_else(|| wall_label(n.wall), opening_label), "note": n.text });
    frame.notes().filter(|n| about(n)).map(one).collect()
}

/// How `w` is framed, its own values and the house's for the rest, under the names they are set with.
fn wall_row(model: &ArchModel, frame: &HouseFrame, w: &Wall) -> Value {
    let layout = model.frame.clone().unwrap_or_default().layout();
    let own = w.framing.as_deref().cloned().unwrap_or_default();
    let usual = if w.exterior { layout.exterior_stud } else { layout.interior_stud };
    json!({
        "id": wall_label(w.id),
        "studSize": frame.stud(w.id).cloned().or(own.stud).unwrap_or(usual).to_string(),
        "studSpacing": own.stud_spacing.unwrap_or(layout.stud_spacing), "topPlates": own.top_plates.unwrap_or(2),
        "bearing": own.bearing.unwrap_or(w.exterior || frame.bears(w.id)), "balloon": own.balloon.unwrap_or(false),
        "cornerLayout": own.corner.unwrap_or(CornerLayout::Three),
        "junctionLayout": own.junction.unwrap_or(JunctionLayout::Pair), "blocking": own.blocking.unwrap_or(false),
    })
}

/// How the lumber round `o` is: what its frame has, else what it has of its own.
fn opening_row(frame: &HouseFrame, o: &Opening) -> Value {
    let own = o.framing.as_deref().cloned().unwrap_or_default();
    let round = frame.round(o);
    let (size, plies, kind) = match round {
        Some(r) => r.header.clone().map_or((None, None, None), |(size, kind)| (Some(size.clone()), Some(size.plies), Some(kind))),
        None => (own.header, own.header_plies, own.header_kind),
    };
    json!({
        "id": opening_label(o.id), "headerSize": size.map(|s| s.to_string()), "headerPlies": plies, "headerKind": kind,
        "headerSide": own.header_side.unwrap_or(HeaderSide::Outside),
        "kingStuds": round.map_or(own.king_studs.unwrap_or(1), |r| r.king_studs), "trimmers": round.map_or(own.trimmers.unwrap_or(1), |r| r.trimmers),
    })
}

/// The walls of the house that have other studs than its settings say, because those do not fit: one note for each size.
pub(super) fn stud_notes(model: &ArchModel, frame: &HouseFrame) -> Vec<Value> {
    let layout = model.frame.clone().unwrap_or_default().layout();
    let mut by_size: std::collections::BTreeMap<(String, String), Vec<String>> = Default::default();
    for w in model.walls.iter().filter(|w| w.framing.as_ref().is_none_or(|f| f.stud.is_none())) {
        let asked = if w.exterior { &layout.exterior_stud } else { &layout.interior_stud };
        if let Some(stud) = frame.stud(w.id).filter(|s| s.depth < asked.depth - 1e-9) {
            by_size.entry((asked.to_string(), stud.to_string())).or_default().push(wall_label(w.id));
        }
    }
    let one = |((asked, stud), walls): ((String, String), Vec<String>)| {
        let more = walls.len().saturating_sub(MOST_NAMED);
        let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
        let named = walls.iter().take(MOST_NAMED).cloned().collect::<Vec<_>>().join(", ");
        json!({ "id": "house", "note": format!("the studs of {named}{rest} are {stud}: {asked} does not fit in them") })
    };
    by_size.into_iter().map(one).collect()
}

/// The walls and the openings that differ from the house, one row for each.
pub(super) fn own_rows(model: &ArchModel, frame: &HouseFrame) -> (Vec<Value>, Vec<Value>) {
    let walls = model.walls.iter().filter(|w| w.framing.is_some()).map(|w| wall_row(model, frame, w));
    let openings = model.openings.iter().filter(|o| o.framing.is_some()).map(|o| opening_row(frame, o));
    (walls.collect(), openings.collect())
}

/// One thing the tools can set: its keyword, and the parameter with its value.
type Setting = (&'static str, &'static str, fn() -> Value);

const WALL_SETTINGS: [Setting; 8] = [
    ("Bearing", "bearing", || json!(true)),
    ("NOtbearing", "bearing", || json!(false)),
    ("BLocking", "blocking", || json!(true)),
    ("BAlloon", "balloon", || json!(true)),
    ("TWostudcorners", "cornerLayout", || to(CornerLayout::TwoAndClips)),
    ("Ladder", "junctionLayout", || to(JunctionLayout::Ladder)),
    ("Oneplate", "topPlates", || json!(1)),
    ("House", "", || Value::Null),
];

const OPENING_SETTINGS: [Setting; 6] = [
    ("Threeplies", "headerPlies", || json!(3)),
    ("Flat", "headerKind", || to(HeaderKind::Flat)),
    ("ONedge", "headerKind", || to(HeaderKind::OnEdge)),
    ("Kings", "kingStuds", || json!(2)),
    ("TRimmers", "trimmers", || json!(2)),
    ("House", "", || Value::Null),
];

/// Every parameter of the two commands: the keyword House sets all of them back.
const WALL_KEYS: [&str; 8] = ["studSize", "studSpacing", "topPlates", "bearing", "balloon", "cornerLayout", "junctionLayout", "blocking"];
const OPENING_KEYS: [&str; 6] = ["headerSize", "headerPlies", "headerKind", "headerSide", "kingStuds", "trimmers"];

fn to(v: impl Serialize) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The tools: choose what to set, then pick walls or openings one by one, or press Enter first for all of them.
struct PartsM {
    command: &'static str,
    pick: Pick,
    settings: &'static [Setting],
    keys: &'static [&'static str],
    words: Vec<&'static str>,
    chosen: usize,
    picked: usize,
}

impl PartsM {
    fn new(command: &'static str, pick: Pick, settings: &'static [Setting], keys: &'static [&'static str]) -> Result<Box<dyn Interactive>> {
        let words = settings.iter().map(|(word, ..)| *word).collect();
        Ok(Box::new(PartsM { command, pick, settings, keys, words, chosen: 0, picked: 0 }))
    }

    fn set(&self, s: &mut Session, id: Option<ArchId>) -> Result<()> {
        let label = |id| if self.pick == Pick::Opening { opening_label(id) } else { wall_label(id) };
        let mut params = json!({ "ids": id.map_or_else(|| json!("all"), |id| json!([label(id)])) });
        match self.settings.get(self.chosen) {
            Some((_, key, value)) if !key.is_empty() => params[*key] = value(),
            _ => self.keys.iter().for_each(|k| params[*k] = Value::Null),
        }
        s.execute(self.command, &params).map(|_| ()).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })
    }
}

impl Interactive for PartsM {
    fn name(&self) -> &'static str {
        self.command
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = match (self.pick, self.picked) {
            (Pick::Opening, 0) => "Pick a door or a window, or press Enter for all of them",
            (Pick::Opening, _) => "Pick the next door or window",
            (_, 0) => "Pick a wall, or press Enter for all walls",
            _ => "Pick the next wall",
        };
        let chosen = self.words.get(self.chosen).copied().unwrap_or_default();
        Prompt::new(message, Accept::POINT).kw(&self.words).default(chosen.to_string())
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter if self.picked > 0 => return Ok(Step::Done),
            Input::Enter => {
                self.set(s, None)?;
                return Ok(Step::Done);
            }
            Input::Keyword(k) => {
                let at = self.words.iter().position(|w| w.eq_ignore_ascii_case(&k));
                self.chosen = at.ok_or_else(|| EngineError::Other("Choose one of the listed settings.".into()))?;
            }
            Input::Point(p) if p.is_finite() => {
                let id = self.pick.under(&s.doc()?.arch, p).ok_or_else(|| EngineError::Other("Nothing there takes it. Pick again.".into()))?;
                self.set(s, Some(id))?;
                self.picked += 1;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        self.pick.preview(s, cursor)
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(WALL, "Wall Framing", run_wall)
            .menu(&["Architecture", "Walls", "Wall Framing"])
            .params(
                "{ids: [ids] | all, studSize?: \"2x6\" | \"38x140\" (mm) | null, studSpacing?: m | null, topPlates?: 1 to 3 | null, \
                 bearing?: bool | null (whether joists rest on it), balloon?: bool | null (its studs run on through the floor \
                 over it), cornerLayout?: three | twoAndClips | null, junctionLayout?: pair | ladder | null, \
                 blocking?: bool | null (null: as in the house)}",
            )
            .interactive(|_| PartsM::new(WALL, Pick::Wall, &WALL_SETTINGS, &WALL_KEYS)),
        CommandSpec::new(OPENING, "Opening Framing", run_opening)
            .menu(&["Architecture", "Doors and Windows", "Opening Framing"])
            .params(
                "{ids: [ids] | all, headerSize?: \"2x10\" | \"38x235\" (mm) | null, headerPlies?: 1 to 6 | null, \
                 headerKind?: onEdge | flat | null, headerSide?: outside | inside | middle | null, kingStuds?: 0 to 6 | null, \
                 trimmers?: 0 to 6 | null (null: by the width of the opening and its wall)}",
            )
            .interactive(|_| PartsM::new(OPENING, Pick::Opening, &OPENING_SETTINGS, &OPENING_KEYS)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": [[0, 3], [8, 3]], "exterior": false })).unwrap();
        s.execute("garagedoor", &json!({ "wall": "w0", "offset": 4.0, "width": 4.9 })).unwrap();
        s.execute("door", &json!({ "wall": "w4", "offset": 2.0 })).unwrap();
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        s
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    #[test]
    fn a_wall_is_framed_as_asked_and_null_goes_back_to_the_house() {
        let mut s = house();
        let bare = arch(&s);
        let all = json!({
            "ids": ["w4"], "studSize": "38x64", "studSpacing": 0.6, "topPlates": 1, "bearing": true, "balloon": false,
            "cornerLayout": "twoAndClips", "junctionLayout": "ladder", "blocking": true,
        });
        let r = s.execute(WALL, &all).unwrap();
        for key in WALL_KEYS {
            assert_eq!(r["walls"][0][key], all[key], "{key}: {r}");
        }
        assert_eq!(r["walls"].as_array().map(Vec::len), Some(1));
        let listed = s.execute("arch.inspect", &json!({ "framing": true })).unwrap();
        assert_eq!(listed["framing"]["wallFraming"], r["walls"]);
        assert!(listed["framing"]["members"]["blocking"].as_u64() > Some(5));
        // One value at a time leaves the others; null takes one back.
        let r = s.execute(WALL, &json!({ "id": "w4", "studSize": null })).unwrap();
        assert_eq!((&r["walls"][0]["studSize"], &r["walls"][0]["topPlates"]), (&json!("2x4"), &json!(1)));
        let mut none = json!({ "ids": "all" });
        WALL_KEYS.iter().for_each(|k| none[*k] = Value::Null);
        s.execute(WALL, &none).unwrap();
        assert_eq!(arch(&s), bare, "nothing of its own is stored");
    }

    #[test]
    fn the_header_over_a_door_is_as_asked_and_read_back() {
        let mut s = house();
        let usual = s.execute(OPENING, &json!({ "ids": ["o0", "o1"] })).unwrap();
        // The garage door in an outside wall, and a door inside.
        assert_eq!((&usual["openings"][0]["headerKind"], &usual["openings"][1]["headerKind"]), (&json!("onEdge"), &json!("flat")));
        assert_eq!(usual["openings"][1]["headerSize"], "2x4");
        let all = json!({ "ids": ["o1"], "headerSize": "2x6", "headerPlies": 2, "headerKind": "onEdge", "headerSide": "inside", "kingStuds": 2, "trimmers": 2 });
        let r = s.execute(OPENING, &all).unwrap();
        for key in OPENING_KEYS {
            assert_eq!(r["openings"][0][key], all[key], "{key}: {r}");
        }
        let listed = s.execute("arch.inspect", &json!({ "framing": true })).unwrap();
        assert_eq!(listed["framing"]["openingFraming"], r["openings"]);
        // What has no room is said, once, by the name of the opening.
        let r = s.execute(OPENING, &json!({ "ids": "all", "headerKind": "onEdge", "headerSize": "38x600" })).unwrap();
        let said = r["notes"].as_array().unwrap();
        assert!(said.iter().any(|n| n["id"] == "o0" && n["note"].as_str().unwrap().contains("38x600 does not fit")), "{r}");
        // The house says the same, and what there is to say about its floor.
        let house = s.execute("framing", &json!({ "show": "none" })).unwrap();
        let of_openings: Vec<Value> =
            house["notes"].as_array().unwrap().iter().filter(|n| n["id"].as_str().unwrap().starts_with('o')).cloned().collect();
        assert_eq!(json!(of_openings), r["notes"]);
    }

    #[test]
    fn an_opening_without_a_header_is_not_said_to_have_one() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0]], "exterior": true, "height": 2.4 })).unwrap();
        s.execute("door", &json!({ "wall": "w0", "offset": 4.0, "height": 2.34 })).unwrap();
        let set = json!({ "ids": ["o0"], "headerSize": "2x12", "headerPlies": 3 });
        // Without a frame it reads back what it is set to, with one what stands there.
        assert_eq!(s.execute(OPENING, &set).unwrap()["openings"][0]["headerSize"], "2x12");
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        let r = s.execute(OPENING, &set).unwrap();
        for key in ["headerSize", "headerPlies", "headerKind"] {
            assert_eq!(r["openings"][0][key], Value::Null, "{r}");
        }
        assert!(r["notes"][0]["note"].as_str().unwrap().contains("has no header"), "{r}");
        assert_eq!(arch(&s).openings[0].framing.as_ref().and_then(|f| f.header_plies), Some(3), "it is kept");
    }

    #[test]
    fn what_cannot_be_is_refused_and_changes_nothing() {
        let mut s = house();
        s.doc_mut().unwrap().arch.walls[1].cast = Some(Default::default());
        let before = arch(&s);
        for (cmd, p, says) in [
            (WALL, json!({ "studSize": "2x6" }), "ids"),
            (WALL, json!({ "ids": ["w9"], "blocking": true }), "w9"),
            (WALL, json!({ "ids": ["w0", "w1"], "blocking": true }), "w1 has no studs"),
            (WALL, json!({ "ids": "all", "studSize": "2x7" }), "studSize"),
            (WALL, json!({ "ids": "all", "studSpacing": 0 }), "studSpacing"),
            (WALL, json!({ "ids": "all", "topPlates": 9 }), "topPlates"),
            (WALL, json!({ "ids": "all", "topPlates": 1.5 }), "whole number"),
            (WALL, json!({ "ids": "all", "bearing": "yes" }), "bearing"),
            (WALL, json!({ "ids": "all", "cornerLayout": "four" }), "twoAndClips"),
            (OPENING, json!({ "trimmers": 2 }), "ids"),
            (OPENING, json!({ "ids": ["o0"], "headerPlies": 1e300 }), "headerPlies"),
            (OPENING, json!({ "ids": ["o0"], "headerKind": "round" }), "onEdge"),
            (OPENING, json!({ "ids": ["o0"], "headerSize": 0.2 }), "headerSize"),
            (OPENING, json!({ "ids": ["o0"], "kingStuds": -1 }), "kingStuds"),
        ] {
            let e = s.execute(cmd, &p).unwrap_err().to_string();
            assert!(e.contains(says), "{p}: {e}");
            assert_eq!(arch(&s), before, "{p}");
        }
        // All of them are the ones that can have it.
        s.execute(WALL, &json!({ "ids": "all", "blocking": true })).unwrap();
        assert!(arch(&s).walls.iter().all(|w| w.framing.is_some() == w.cast.is_none()));
    }

    #[test]
    fn the_tools_set_what_is_chosen_on_what_is_picked() {
        let mut s = house();
        s.start(WALL).unwrap();
        s.input(Input::Text("Ladder".into())).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.02))).unwrap();
        s.input(Input::Keyword("BLocking".into())).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 6.0))).unwrap();
        // Nothing is there: the tool asks again.
        let _ = s.input(Input::Point(Vec2::new(4.0, 1.5)));
        s.input(Input::Enter).unwrap();
        let m = arch(&s);
        let own = |k: usize| m.walls[k].framing.as_deref().cloned().unwrap_or_default();
        assert_eq!((own(0).junction, own(0).blocking, own(2).blocking), (Some(JunctionLayout::Ladder), None, Some(true)));
        assert!([1, 3, 4].iter().all(|k| m.walls[*k].framing.is_none()));
        s.start(OPENING).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(arch(&s).openings.iter().all(|o| o.framing.as_ref().is_some_and(|f| f.header_plies == Some(3))));
        s.start(OPENING).unwrap();
        s.input(Input::Text("House".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(arch(&s).openings.iter().all(|o| o.framing.is_none()));
    }

    /// Every change shows in the frame at once, whatever command makes it.
    #[test]
    fn a_wider_door_and_a_moved_wall_have_their_frame_at_once() {
        let mut s = house();
        let ids = |s: &mut Session| {
            let r = s.execute("arch.inspect", &json!({ "framing": true, "members": true })).unwrap();
            r["framing"]["memberList"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| (m["id"].to_string(), m["size"].to_string(), m["length"].as_f64().unwrap()))
                .collect::<Vec<_>>()
        };
        let of = |list: &[(String, String, f64)], part: &str| list.iter().filter(|m| m.0.contains(part)).cloned().collect::<Vec<_>>();
        let first = ids(&mut s);
        s.execute("opening.edit", &json!({ "id": "o1", "width": 1.2 })).unwrap();
        let wider = ids(&mut s);
        assert!(of(&wider, "header@o1")[0].2 > of(&first, "header@o1")[0].2 + 0.2);
        assert_eq!(of(&wider, "w0/"), of(&first, "w0/"), "another wall stays as it is");
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(ids(&mut s), first);
    }

    /// What the reply says about an opening is what stands round it, whichever side has less room.
    #[test]
    fn studs_without_room_are_said_and_not_read_back_as_if_they_stood_there() {
        let mut s = house();
        for offset in [2.0, 3.1] {
            s.execute("window", &json!({ "wall": "w1", "offset": offset, "width": 0.9, "height": 1.2, "sill": 0.9 })).unwrap();
        }
        let ask = |s: &mut Session, id: &str| s.execute(OPENING, &json!({ "ids": [id], "trimmers": 2, "kingStuds": 2 })).unwrap();
        let mut seen = Vec::new();
        for id in ["o2", "o3"] {
            let r = ask(&mut s, id);
            let row = &r["openings"][0];
            seen.push((row["trimmers"].clone(), row["kingStuds"].clone()));
            assert!(row["trimmers"].as_u64() < Some(2) || row["kingStuds"].as_u64() < Some(2), "{r}");
            assert!(r["notes"].as_array().unwrap().iter().any(|n| n["id"] == id && n["note"].as_str().unwrap().contains("room")), "{r}");
            s.execute("undo", &json!({})).unwrap();
        }
        assert_eq!(seen[0], seen[1], "the same from both sides");
        // Alone on its wall it gets all of them, and nothing is said.
        s.execute("window", &json!({ "wall": "w2", "offset": 4.0, "width": 0.9, "height": 1.2, "sill": 0.9 })).unwrap();
        let r = ask(&mut s, "o4");
        assert_eq!((&r["openings"][0]["trimmers"], &r["openings"][0]["kingStuds"], &r["notes"]), (&json!(2), &json!(2), &json!([])));
    }

    #[test]
    fn a_window_that_follows_the_roof_says_what_its_header_is() {
        let mut s = house();
        let gables = json!([{ "wall": "w1", "directive": "gable" }, { "wall": "w3", "directive": "gable" }]);
        s.execute("roofauto", &json!({ "style": "gable", "pitchRise": 8, "walls": gables })).unwrap();
        // Under the ridge, and beside it.
        let id = "o2";
        for offset in [3.0, 1.4] {
            let window = json!({ "wall": "w1", "offset": offset, "width": 1.2, "sill": 0.9, "top": "roof", "roofOffset": 0.6 });
            s.execute("window", &window).unwrap();
            let usual = s.execute(OPENING, &json!({ "ids": [id] })).unwrap();
            let row =
                |r: &Value| (r["openings"][0]["headerSize"].clone(), r["openings"][0]["headerPlies"].clone(), r["openings"][0]["headerKind"].clone());
            let flat = (json!("2x6"), json!(1), json!("flat"));
            assert_eq!((row(&usual), &usual["notes"]), (flat.clone(), &json!([])));
            let own = json!({ "ids": [id], "headerSize": "2x10", "headerPlies": 3, "headerKind": "onEdge" });
            let r = s.execute(OPENING, &own).unwrap();
            assert_eq!(row(&r), flat);
            let said = r["notes"].as_array().unwrap();
            assert!(said.iter().any(|n| n["id"] == id && n["note"].as_str().unwrap().contains("follows the roof")), "{r}");
            s.execute("undo", &json!({})).unwrap();
            s.execute("undo", &json!({})).unwrap();
            s.execute("undo", &json!({})).unwrap();
        }
    }

    /// Every wall has a frame or is listed with the reason, and none disappears from the picture.
    #[test]
    fn a_wall_too_low_or_too_short_for_studs_is_named_and_keeps_its_finish() {
        let mut s = house();
        for points in [json!([[2, 1.5], [2, 2.2]]), json!([[8, 1.5], [7.88, 1.5]]), json!([[8, 4.5], [7.6, 4.5]])] {
            s.execute("wall", &json!({ "points": points, "exterior": false, "thickness": 0.1 })).unwrap();
        }
        s.execute("wall.edit", &json!({ "id": "w5", "height": 0.12 })).unwrap();
        let r = s.execute("framing", &json!({ "show": "house" })).unwrap();
        assert_eq!(r["notFramed"], json!([{ "id": "w5", "reason": "low" }, { "id": "w6", "reason": "short" }]));
        assert_eq!((&r["framedWalls"], &r["shownWalls"]), (&json!(6), &json!(6)));
        let m = arch(&s);
        let scene = cadcraft_arch3d::build(&m);
        for (k, w) in m.walls.iter().enumerate() {
            let drawn = |part: &str| scene.meshes.iter().any(|x| x.object == w.id && x.material.starts_with(part));
            assert_eq!((drawn("frame-"), drawn("wall")), (![5, 6].contains(&k), [5, 6].contains(&k)), "w{k}");
        }
    }

    #[test]
    fn a_stud_size_of_the_house_that_does_not_fit_is_said_once() {
        let mut s = house();
        let said = |r: &Value| {
            r["notes"].as_array().unwrap().iter().filter(|n| n["id"] == "house").map(|n| n["note"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert!(said(&s.execute("framing", &json!({ "enabled": true })).unwrap()).is_empty());
        let r = s.execute("framing", &json!({ "exteriorStudSize": "2x10" })).unwrap();
        let notes = said(&r);
        assert!(notes.len() == 1 && notes[0].contains("2x10") && notes[0].contains("2x6") && notes[0].contains("w0"), "{r}");
        // A wall with a size of its own has a note of its own.
        s.execute(WALL, &json!({ "ids": ["w0", "w1", "w2", "w3"], "studSize": "2x4" })).unwrap();
        assert!(said(&s.execute("framing", &json!({ "enabled": true })).unwrap()).is_empty());
    }
}
