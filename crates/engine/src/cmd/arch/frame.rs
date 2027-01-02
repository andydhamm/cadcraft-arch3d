//! `framing`: gives the house a frame of studs, joists and rafters, sets how they are laid out, and shows them in
//! place of the finish of the whole house or of the part inside an area.

use super::level_ref::given_level;
use super::paint::with_materials;
use cadcraft_arch::frame::HouseFrame;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchModel, FrameArea, FrameSettings, LumberSize, LumberStandard, MAX_FRAME_AREA_POINTS, wall_label};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::framing::{material_key, number, outline_preview};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const CMD: &str = "framing";
/// Most members listed one by one.
const MAX_LISTED: usize = 5000;

fn flag(p: &Value, key: &str, slot: &mut bool) -> Result<()> {
    if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
        *slot = v.as_bool().ok_or_else(|| bad(CMD, format!("`{key}` must be true or false")))?;
    }
    Ok(())
}

/// The point `[x, y]` under `key`, when it is given.
fn point(p: &Value, key: &str) -> Result<Option<Vec2>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let xy = v.as_array().filter(|a| a.len() == 2).and_then(|a| Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    xy.filter(|p| p.is_finite()).map(Some).ok_or_else(|| bad(CMD, format!("`{key}` must be a point [x, y]")))
}

/// The size under `key`: null, or a field left empty, goes back to the usual one.
pub(super) fn size(cmd: &str, p: &Value, key: &str, slot: &mut Option<LumberSize>) -> Result<()> {
    match p.get(key) {
        None => {}
        Some(v) if v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty()) => *slot = None,
        Some(v) => {
            let text = v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be a size such as \"2x6\" or \"38x140\"")))?;
            *slot = Some(LumberSize::parse(text).map_err(|e| bad(cmd, format!("`{key}`: {e}")))?);
        }
    }
    Ok(())
}

/// The distance under `key`: null goes back to the standard's.
pub(super) fn spacing(cmd: &str, p: &Value, key: &str, slot: &mut Option<f64>) -> Result<()> {
    if p.get(key).is_some() {
        *slot = number(cmd, p, key)?;
    }
    Ok(())
}

/// The corners under `polygon`, when it is given.
fn polygon(p: &Value) -> Result<Option<Vec<Vec2>>> {
    let Some(v) = p.get("polygon").filter(|v| !v.is_null()) else { return Ok(None) };
    let wrong = || bad(CMD, format!("`polygon` must be 3 to {MAX_FRAME_AREA_POINTS} points [x, y]"));
    let list = v.as_array().filter(|a| (3..=MAX_FRAME_AREA_POINTS).contains(&a.len())).ok_or_else(wrong)?;
    let point = |v: &Value| {
        let a = v.as_array().filter(|a| a.len() == 2)?;
        Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)).filter(|p| p.is_finite())
    };
    let ring = list.iter().map(point).collect::<Option<Vec<Vec2>>>().ok_or_else(wrong)?;
    if !cadcraft_arch::poly::is_simple(&ring) {
        return Err(bad(CMD, "`polygon` must not cross itself"));
    }
    Ok(Some(ring))
}

/// Where the frame shows: `show`, then `removeAt`, then `polygon` with its `level`.
fn change_shown(model: &ArchModel, p: &Value, f: &mut FrameSettings) -> Result<()> {
    match p.get("show").filter(|v| !v.is_null()).map(|v| v.as_str().unwrap_or_default().trim().to_ascii_lowercase()) {
        None => {}
        Some(w) if w == "house" => (f.enabled, f.whole) = (true, true),
        // The areas stay as they are when the whole house goes back to its finish.
        Some(w) if w == "areas" => f.whole = false,
        Some(w) if w == "none" => {
            f.whole = false;
            f.areas.clear();
        }
        Some(_) => return Err(bad(CMD, "`show` must be house, areas or none")),
    }
    if let Some(at) = point(p, "removeAt")? {
        // The last one put there is on top.
        let under = f.areas.iter().rposition(|a| cadcraft_geom::point_in_polygon(&a.ring, at));
        f.areas.remove(under.ok_or_else(|| bad(CMD, "no area lies under `removeAt`"))?);
    }
    if let Some(ring) = polygon(p)? {
        let level = given_level(CMD, "level", model, p)?;
        f.areas.push(FrameArea { level, ring });
        f.enabled = true;
    } else if p.as_object().is_none_or(Map::is_empty) {
        (f.enabled, f.whole) = (true, true);
    }
    Ok(())
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let mut f = model.frame.clone().unwrap_or_default();
    change_shown(model, p, &mut f)?;
    // Said outright, it counts for more than what is shown.
    flag(p, "enabled", &mut f.enabled)?;
    flag(p, "walls", &mut f.walls)?;
    flag(p, "floors", &mut f.floors)?;
    flag(p, "roofs", &mut f.roofs)?;
    if let Some(v) = p.get("standard").filter(|v| !v.is_null()) {
        let standard = serde_json::from_value::<LumberStandard>(v.clone());
        f.standard = standard.map_err(|_| bad(CMD, "`standard` must be northAmerican or metric"))?;
    }
    size(CMD, p, "exteriorStudSize", &mut f.exterior_stud)?;
    size(CMD, p, "interiorStudSize", &mut f.interior_stud)?;
    size(CMD, p, "joistSize", &mut f.joist)?;
    size(CMD, p, "rafterSize", &mut f.rafter)?;
    size(CMD, p, "ridgeSize", &mut f.ridge)?;
    size(CMD, p, "ceilingJoistSize", &mut f.ceiling_joist)?;
    spacing(CMD, p, "studSpacing", &mut f.stud_spacing)?;
    spacing(CMD, p, "joistSpacing", &mut f.joist_spacing)?;
    spacing(CMD, p, "rafterSpacing", &mut f.rafter_spacing)?;
    spacing(CMD, p, "ceilingJoistSpacing", &mut f.ceiling_joist_spacing)?;
    spacing(CMD, p, "deckThickness", &mut f.deck_thickness)?;
    if let Some(m) = material_key(CMD, p, "material")? {
        f.material = m;
    }
    f.check().map_err(|e| bad(CMD, e))?;
    // Back at the start: nothing is stored.
    let stored = (f != FrameSettings::default()).then_some(f);
    let doc = s.doc_mut()?;
    doc.arch.frame = stored;
    // The layers its plans draw on are there from now on, and off where no framing plan is open.
    if doc.arch.frame.is_some() {
        for layer in cadcraft_doc::arch::FRAME_LAYERS {
            super::planview::ensure_plan_layer(doc, layer);
        }
    }
    doc.touch_arch();
    Ok(Value::Object(row(&doc.arch, &HouseFrame::make(&doc.arch, None))))
}

/// The settings under the names they are set with, how many members of each kind the house has, and the walls
/// without a frame.
fn row(model: &ArchModel, frame: &HouseFrame) -> Map<String, Value> {
    let f = model.frame.clone().unwrap_or_default();
    let layout = f.layout();
    let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
    frame.members().for_each(|m| *count.entry(m.key.role.word()).or_default() += 1);
    let bare = |w: &cadcraft_doc::Wall| Some(json!({ "id": wall_label(w.id), "reason": frame.unframed(model, w)? }));
    let not_framed: Vec<Value> = if f.enabled { model.walls.iter().filter_map(bare).collect() } else { Vec::new() };
    let areas: Vec<Value> =
        f.areas.iter().map(|a| json!({ "level": a.level, "polygon": a.ring.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>() })).collect();
    let mut notes = super::frame_parts::stud_notes(model, frame);
    notes.extend(super::frame_parts::notes(frame, |_| true));
    notes.extend(super::frame_rooms::notes(model, frame, |_| true));
    notes.extend(super::frame_roofs::notes(frame, |_| true));
    notes.extend(super::member::notes(frame));
    let row = json!({
        "enabled": f.enabled, "show": if f.whole { "house" } else if f.areas.is_empty() { "none" } else { "areas" }, "areas": areas,
        "walls": f.walls, "floors": f.floors, "roofs": f.roofs, "standard": f.standard,
        "exteriorStudSize": layout.exterior_stud.to_string(), "interiorStudSize": layout.interior_stud.to_string(),
        "studSpacing": layout.stud_spacing, "joistSize": f.joist.as_ref().map(ToString::to_string), "joistSpacing": layout.joist_spacing,
        "deckThickness": layout.deck_thickness, "floorFraming": super::frame_rooms::level_rows(model, frame),
        "rafterSize": layout.rafter.to_string(), "rafterSpacing": layout.rafter_spacing,
        "ridgeSize": f.ridge.as_ref().map(ToString::to_string), "ceilingJoistSize": layout.ceiling_joist.to_string(),
        "ceilingJoistSpacing": layout.ceiling_joist_spacing, "material": f.material,
        "framedWalls": model.walls.iter().filter(|w| frame.wall(w.id).is_some()).count(),
        "shownWalls": model.walls.iter().filter(|w| frame.shows(model, w)).count(),
        "notFramed": not_framed, "notes": notes, "members": count,
    });
    match row {
        Value::Object(row) => row,
        _ => Map::new(),
    }
}

/// `arch.inspect {"framing": true}`: the same, and the walls and openings that differ from the house; with `"members": true` every member too.
pub(crate) fn inspect_frame(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    let asked = |key: &str| p.get(key).and_then(Value::as_bool) == Some(true);
    if !asked("framing") {
        return;
    }
    let frame = HouseFrame::make(model, None);
    let mut row = row(model, &frame);
    let (walls, openings) = super::frame_parts::own_rows(model, &frame);
    row.insert("wallFraming".to_string(), Value::Array(walls));
    row.insert("openingFraming".to_string(), Value::Array(openings));
    row.insert("roomFraming".to_string(), Value::Array(super::frame_rooms::own_rows(model, &frame)));
    row.insert("roofFraming".to_string(), Value::Array(super::frame_roofs::own_rows(model, &frame)));
    if asked("members") {
        row.insert("memberList".to_string(), frame.members().take(MAX_LISTED).map(|m| super::member::row(model, m)).collect());
        row.insert("truncated".to_string(), json!(frame.members().count() > MAX_LISTED));
        let asleep = |x: &cadcraft_arch::frame::Sleeping| json!({ "id": x.name, "on": x.on.label(), "change": x.change });
        row.insert("sleeping".to_string(), frame.sleeping().map(asleep).collect());
        let mut pieces: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
        for (truss, m) in frame.members().filter_map(|m| Some((m.truss?, m))) {
            pieces.entry(truss.to_string()).or_default().push(m.key.to_string());
        }
        let truss_rows: Vec<Value> = frame
            .trusses()
            .map(|t| {
                let id = t.key.to_string();
                let at = if let cadcraft_arch::frame::Place::At(p) = t.key.place { [p.x, p.y] } else { [0.0; 2] };
                json!({
                    "id": id, "roof": cadcraft_doc::arch::roof_label(t.key.host.id), "kind": t.kind.key(), "span": t.span, "pitch": t.pitch,
                    "heel": t.heel, "peak": t.peak, "foot": t.foot, "at": at, "pieces": pieces.remove(&id).unwrap_or_default(),
                })
            })
            .collect();
        row.insert("trusses".to_string(), Value::Array(truss_rows));
    }
    if asked("count") {
        let rows = cadcraft_arch::frame::count(model, &frame);
        let list: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut item = json!({
                    "key": r.key,
                    "role": r.role,
                    "size": r.size.to_string(),
                    "count": r.count,
                    "cutLength": r.cut_length,
                    "totalLength": r.total_length,
                    "stockLength": r.stock_length,
                    "tooLong": r.too_long,
                    "level": r.level,
                    "ids": r.ids,
                });
                if let Some(truss) = r.truss.as_ref() {
                    if let Value::Object(map) = &mut item {
                        map.insert("kind".to_string(), json!(r.size));
                        map.insert("span".to_string(), json!(truss.span));
                        map.insert("pitch".to_string(), json!(truss.pitch));
                        map.insert("heel".to_string(), json!(truss.heel));
                    }
                }
                item
            })
            .collect();
        row.insert("count".to_string(), Value::Array(list));
    }
    out.insert("framing".to_string(), Value::Object(row));
}

/// The interactive tool: corners of an area, or a keyword for the whole house.
#[derive(Default)]
struct FrameM {
    ring: Vec<Vec2>,
    /// Asking for the area to put back.
    remove: bool,
}

impl FrameM {
    fn show(s: &mut Session, params: Value) -> Result<Step> {
        s.execute(CMD, &params).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        Ok(Step::Done)
    }
}

impl Interactive for FrameM {
    fn name(&self) -> &'static str {
        CMD
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.remove {
            return Prompt::new("Pick a point inside the area to put back", Accept::POINT);
        }
        let message = match self.ring.len() {
            0 => "Pick the first corner of the part to show without its finish",
            1 | 2 => "Specify the next corner",
            _ => "Specify the next corner, or press Enter to close the area",
        };
        Prompt::new(message, Accept::POINT).kw(&["House", "None", "Remove", "Off"]).base_opt(self.ring.last().copied())
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Keyword(k) if k.eq_ignore_ascii_case("House") => return Self::show(s, json!({ "show": "house" })),
            Input::Keyword(k) if k.eq_ignore_ascii_case("None") => return Self::show(s, json!({ "show": "none" })),
            Input::Keyword(k) if k.eq_ignore_ascii_case("Off") => return Self::show(s, json!({ "enabled": false })),
            Input::Keyword(k) if k.eq_ignore_ascii_case("Remove") => (self.remove, self.ring) = (true, Vec::new()),
            Input::Point(p) if p.is_finite() && self.remove => return Self::show(s, json!({ "removeAt": [p.x, p.y] })),
            Input::Point(p) if p.is_finite() => self.ring.push(p),
            Input::Enter if self.ring.is_empty() => return Ok(Step::Done),
            Input::Enter => {
                let polygon: Vec<Value> = self.ring.iter().map(|p| json!([p.x, p.y])).collect();
                return Self::show(s, json!({ "polygon": polygon }));
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let mut ring = self.ring.clone();
        if cursor.is_finite() {
            ring.push(cursor);
        }
        if ring.len() < 2 { Vec::new() } else { outline_preview(&ring) }
    }
}

pub fn specs() -> Vec<CommandSpec> {
    let mut v = vec![
        CommandSpec::new(CMD, "Framing", |s, p| with_materials(CMD, s, p, run))
            .menu(&["Architecture", "Walls", "Framing"])
            .interactive(|_| Ok(Box::new(FrameM::default()))),
    ];
    v.extend(super::frame_parts::specs());
    v.extend(super::frame_rooms::specs());
    v.extend(super::frame_roofs::specs());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("roofauto", &json!({})).unwrap();
        s
    }

    #[test]
    fn the_switch_shows_the_house_or_an_area_and_none_stores_nothing() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        let r = s.execute("framing", &json!({})).unwrap();
        assert_eq!((&r["show"], &r["framedWalls"]), (&json!("house"), &json!(4)));
        for part in ["stud", "corner", "plate", "joist", "rim", "rafter", "ridge", "hip"] {
            assert!(r["members"][part].as_u64() > Some(0), "{part}: {r}");
        }
        let half = s.execute("framing", &json!({ "rafterSpacing": 1.2 })).unwrap();
        assert!(half["members"]["rafter"].as_u64() < r["members"]["rafter"].as_u64());
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch, bare, "one step each");
        let part = s.execute("framing", &json!({ "polygon": [[-1, -1], [9, -1], [9, 1], [-1, 1]] })).unwrap();
        assert_eq!((&part["show"], &part["shownWalls"]), (&json!("areas"), &json!(1)));
        assert_eq!((&part["framedWalls"], &part["members"]), (&json!(4), &r["members"]), "the whole house has a frame");
        let r = s.execute("framing", &json!({ "show": "none" })).unwrap();
        assert_eq!((&r["enabled"], &r["shownWalls"], &r["members"]), (&json!(true), &json!(0), &part["members"]));
        let r = s.execute("framing", &json!({ "enabled": false })).unwrap();
        assert_eq!((&r["enabled"], &r["framedWalls"], &r["members"]), (&json!(false), &json!(0), &json!({})));
        assert_eq!(s.doc().unwrap().arch, bare);
    }

    #[test]
    fn concrete_and_cast_walls_are_listed_with_the_reason_they_have_no_frame() {
        let mut s = house();
        assert_eq!(s.execute("framing", &json!({})).unwrap()["notFramed"], json!([]));
        s.doc_mut().unwrap().arch.walls[1].wall_type = cadcraft_doc::arch::CONCRETE_WALL_TYPE.into();
        s.doc_mut().unwrap().arch.walls[2].cast = Some(Default::default());
        let r = s.execute("arch.inspect", &json!({ "framing": true })).unwrap();
        assert_eq!(r["framing"]["notFramed"], json!([{ "id": "w1", "reason": "concrete" }, { "id": "w2", "reason": "cast" }]));
        assert_eq!(r["framing"]["framedWalls"], 2);
    }

    #[test]
    fn sizes_are_read_back_as_they_were_set_and_null_goes_back_to_the_standard() {
        let mut s = house();
        let usual = s.execute("framing", &json!({ "enabled": true })).unwrap();
        assert_eq!([&usual["show"], &usual["exteriorStudSize"], &usual["interiorStudSize"]], ["none", "2x6", "2x4"]);
        let own = json!({ "standard": "metric", "exteriorStudSize": "45x195", "joistSize": "38x240", "rafterSize": "2X8", "studSpacing": 0.3, "joistSpacing": 0.3 });
        let r = s.execute("framing", &own).unwrap();
        assert_eq!(
            [&r["standard"], &r["exteriorStudSize"], &r["interiorStudSize"], &r["joistSize"], &r["rafterSize"]],
            ["metric", "45x195", "45x95", "38x240", "2x8"]
        );
        assert_eq!((&r["studSpacing"], &r["joistSpacing"]), (&json!(0.3), &json!(0.3)));
        let none = json!({ "standard": "northAmerican", "exteriorStudSize": null, "joistSize": null, "rafterSize": null, "studSpacing": null, "joistSpacing": null });
        assert_eq!(s.execute("framing", &none).unwrap(), usual);
        let e = s.execute("framing", &json!({ "joistSize": "2x7" })).unwrap_err().to_string();
        assert!(e.contains("joistSize") && e.contains("2x10"), "{e}");
        for (old, new) in
            [("area", "polygon"), ("remove", "removeAt"), ("stock", "exteriorStudSize"), ("joistDepth", "joistSize"), ("rafterDepth", "rafterSize")]
        {
            let e = s.execute("framing", &json!({ old: 0.2 })).unwrap_err().to_string();
            assert!(e.contains(new), "{e}");
        }
    }

    #[test]
    fn the_members_are_listed_with_their_size_and_length_when_asked_for() {
        let mut s = house();
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        let r = &s.execute("arch.inspect", &json!({ "framing": true, "members": true })).unwrap()["framing"];
        let list = r["memberList"].as_array().unwrap();
        let counted: u64 = r["members"].as_object().unwrap().values().filter_map(Value::as_u64).sum();
        assert_eq!((list.len() as u64, &r["truncated"]), (counted, &json!(false)));
        let stud = list.iter().find(|m| m["role"] == "stud").unwrap();
        assert!(stud["id"].as_str().unwrap().starts_with("w0/stud@") && stud["length"].as_f64() > Some(2.0), "{stud}");
        assert!(s.execute("arch.inspect", &json!({ "framing": true })).unwrap()["framing"].get("memberList").is_none());
    }

    /// What a wall and an opening have of their own goes where they go.
    #[test]
    fn the_framing_of_a_wall_and_an_opening_is_carried_by_every_change_of_them() {
        use cadcraft_doc::arch::{HeaderSide, OpeningFraming, WallFraming, arch_handle};
        let mut s = house();
        s.execute("window", &json!({ "wall": "w0", "offset": 6.0, "width": 1.2, "height": 1.1, "sill": 0.9 })).unwrap();
        let own = Some(Box::new(WallFraming { stud: LumberSize::named("2x8"), bearing: Some(true), ..Default::default() }));
        let round = Some(Box::new(OpeningFraming { header_plies: Some(3), header_side: Some(HeaderSide::Inside), ..Default::default() }));
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.walls[0].framing = own.clone();
            doc.arch.openings[0].framing = round.clone();
        }
        // The walls and openings that carry it.
        let carried = |s: &Session| {
            let m = &s.doc().unwrap().arch;
            (m.walls.iter().filter(|w| w.framing == own).count(), m.openings.iter().filter(|o| o.framing == round).count())
        };
        assert_eq!(carried(&s), (1, 1));
        let w0 = arch_handle(cadcraft_doc::ArchId(0)).hex();
        for (cmd, params, want) in [
            ("copy", json!({ "handles": [w0], "from": [0, 0], "to": [0, 20] }), (2, 2)),
            ("mirror", json!({ "handles": [w0], "p1": [0, -5], "p2": [8, -5] }), (2, 2)),
            ("arch.wall.stretch", json!({ "id": "w0", "end": "start", "to": [-1, 0] }), (1, 1)),
            ("wall.split", json!({ "id": "w0", "at": [3, 0] }), (2, 1)),
            ("opening.edit", json!({ "id": "o0", "width": 1.5 }), (1, 1)),
        ] {
            let before = s.doc().unwrap().arch.clone();
            s.execute(cmd, &params).unwrap();
            assert_ne!(s.doc().unwrap().arch, before, "{cmd}");
            assert_eq!(carried(&s), want, "{cmd}");
            s.execute("undo", &json!({})).unwrap();
            assert_eq!(s.doc().unwrap().arch, before, "{cmd}");
        }
    }

    #[test]
    fn hostile_settings_are_refused() {
        let mut s = house();
        for p in [
            json!({ "show": "half" }),
            json!({ "studSpacing": 0 }),
            json!({ "joistSize": "1e300x240" }),
            json!({ "exteriorStudSize": 0.14 }),
            json!({ "standard": "imperial" }),
            json!({ "enabled": "yes" }),
            json!({ "polygon": [[0, 0], [1, 1]] }),
            json!({ "polygon": [[0, 0], [4, 4], [4, 0], [0, 4]] }),
            json!({ "polygon": [[0, 0], [4, 0], [4, 4]], "level": 9 }),
            json!({ "walls": 1 }),
        ] {
            assert!(s.execute("framing", &p).is_err(), "{p}");
            assert!(s.doc().unwrap().arch.frame.is_none());
        }
    }

    #[test]
    fn the_tool_closes_an_area_on_enter() {
        let mut s = house();
        s.start("framing").unwrap();
        for (x, y) in [(-1.0, -1.0), (9.0, -1.0), (9.0, 1.0), (-1.0, 1.0)] {
            s.input(Input::Point(Vec2::new(x, y))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.frame.as_ref().unwrap().areas.len(), 1);
        s.start("framing").unwrap();
        s.input(Input::Text("House".into())).unwrap();
        assert!(s.doc().unwrap().arch.frame.as_ref().unwrap().whole);
    }

    #[test]
    fn an_area_goes_with_its_house_and_is_put_back_by_itself() {
        let mut s = house();
        let wall = |n: u32| cadcraft_doc::arch::object_handle("wall", cadcraft_doc::arch::ArchId(n)).unwrap().hex();
        for y in [0.0, 6.0] {
            s.execute("framing", &json!({ "polygon": [[-1, y - 1.0], [9, y - 1.0], [9, y + 1.0], [-1, y + 1.0]] })).unwrap();
        }
        let two = s.execute("framing", &json!({ "show": "areas" })).unwrap();
        assert_eq!((two["shownWalls"].as_u64(), two["areas"].as_array().map(Vec::len)), (Some(2), Some(2)));
        // One wall moved by itself leaves the areas; the whole house takes them along.
        let kept = s.doc().unwrap().arch.frame.clone();
        s.execute("move", &json!({ "handles": [wall(1)], "from": [0, 0], "to": [1, 0] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.frame, kept);
        s.execute("undo", &json!({})).unwrap();
        s.execute("move", &json!({ "handles": [wall(0), wall(1), wall(2), wall(3)], "from": [0, 0], "to": [20, 5] })).unwrap();
        let ring = s.doc().unwrap().arch.frame.as_ref().unwrap().areas[0].ring.clone();
        assert!(ring[0].near(Vec2::new(19.0, 4.0), 1e-9), "{ring:?}");
        let moved = s.execute("framing", &json!({ "show": "areas" })).unwrap();
        assert_eq!(moved["shownWalls"], 2);
        // The one under the point goes back to its finish, the other stays.
        assert!(s.execute("framing", &json!({ "removeAt": [0, 0] })).is_err());
        let one = s.execute("framing", &json!({ "removeAt": [24, 5] })).unwrap();
        assert_eq!((one["shownWalls"].as_u64(), one["areas"].as_array().map(Vec::len)), (Some(1), Some(1)));
        s.start("framing").unwrap();
        s.input(Input::Keyword("Remove".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Pick a point inside the area to put back");
        s.input(Input::Point(Vec2::new(24.0, 11.0))).unwrap();
        assert!(s.doc().unwrap().arch.frame.as_ref().is_some_and(|f| f.enabled && f.areas.is_empty()));
        s.start("framing").unwrap();
        s.input(Input::Text("Off".into())).unwrap();
        assert!(s.doc().unwrap().arch.frame.is_none());
    }

    #[test]
    fn the_count_is_in_the_reply_when_asked_for() {
        let mut s = house();
        // No frame yet: count is empty.
        let r = s.execute("arch.inspect", &json!({ "framing": true, "count": true })).unwrap();
        assert_eq!(r["framing"]["count"], json!([]));

        // Enable framing.
        s.execute("framing", &json!({ "enabled": true })).unwrap();

        // Ask for framing and count.
        let r = s.execute("arch.inspect", &json!({ "framing": true, "count": true })).unwrap();
        let count = r["framing"]["count"].as_array().expect("count array missing");
        assert!(!count.is_empty(), "count must have rows when framing is enabled");

        // Check structure of first row.
        let row = &count[0];
        assert!(row["key"].is_string(), "key must be a string");
        assert!(row["role"].is_string(), "role must be a string");
        assert!(row["size"].is_string(), "size must be a string");
        assert!(row["count"].is_number(), "count must be a number");
        assert!(row["cutLength"].is_number() || row["cutLength"].is_null(), "cutLength must be number or null");
        assert!(row["totalLength"].is_number() || row["totalLength"].is_null(), "totalLength must be number or null");
        assert!(row["stockLength"].is_number() || row["stockLength"].is_null(), "stockLength must be number or null");
        assert!(row["tooLong"].is_boolean(), "tooLong must be a boolean");
        assert!(row["level"].is_number() || row["level"].is_null(), "level must be number or null");
        assert!(row["ids"].is_array(), "ids must be an array");

        // Count alone (without framing) does nothing.
        let r = s.execute("arch.inspect", &json!({ "count": true })).unwrap();
        assert!(r.get("framing").is_none(), "count without framing must not produce framing object");
    }

    /// Every count row carries the fields of one `CountRow`, and the rows agree with the members the same
    /// reply lists: the row counts add up to what `members` counted, each row's own count equals the
    /// number of ids beside it, and reading it leaves the drawing alone.
    #[test]
    fn the_count_rows_agree_with_the_members_and_their_ids() {
        let mut s = house();
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        let with = s.execute("arch.inspect", &json!({ "framing": true, "count": true, "members": true })).unwrap()["framing"].clone();
        let listed = with["memberList"].as_array().expect("memberList must be an array");
        let counted: u64 = with["members"].as_object().expect("members must be an object").values().filter_map(Value::as_u64).sum();
        let rows = with["count"].as_array().expect("count must be an array");
        assert!(!rows.is_empty(), "a framed house counts something: {with}");
        assert_eq!(counted, listed.len() as u64, "the per-kind count is the member list's own length");
        let total: u64 = rows.iter().map(|r| r["count"].as_u64().expect("count must be a number")).sum();
        assert_eq!(total, counted, "the count rows add up to the members");
        let mut keys: Vec<String> = Vec::new();
        for row in rows {
            for key in ["key", "role", "size"] {
                assert!(row[key].is_string(), "{key} must be a string: {row}");
            }
            let count = row["count"].as_u64().expect("count must be a number");
            assert!(count > 0, "a row of nothing is not a row: {row}");
            let ids = row["ids"].as_array().unwrap_or_else(|| panic!("ids must be an array: {row}"));
            assert_eq!(ids.len() as u64, count, "a row's count is its own ids: {row}");
            assert!(row["tooLong"].is_boolean(), "tooLong must be a boolean: {row}");
            assert!(row["level"].is_number() || row["level"].is_null(), "level must be a number or null: {row}");
            for length in ["cutLength", "totalLength", "stockLength"] {
                assert!(row[length].is_number() || row[length].is_null(), "{length} must be a number or null: {row}");
            }
            keys.push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                row["key"],
                row["role"],
                row["size"],
                row["level"],
                row["cutLength"],
                row["totalLength"],
                row["stockLength"],
                row["tooLong"],
                row["kind"],
                row["span"],
                row["pitch"],
            ));
        }
        keys.sort_unstable();
        let before = keys.clone();
        keys.dedup();
        assert_eq!(keys.len(), before.len(), "one row per material group: {before:?}");
        // Read-only: two calls agree and the revision does not move.
        let revision = s.doc().expect("doc").arch_revision;
        let again = s.execute("arch.inspect", &json!({ "framing": true, "count": true })).unwrap();
        assert_eq!(again["framing"]["count"], with["count"], "the count must be deterministic");
        assert_eq!(s.doc().expect("doc").arch_revision, revision, "arch.inspect must not bump the revision");
    }

    /// A house whose frame is off counts nothing, but the count rows are still asked for on the frame's
    /// own terms: `count` without `framing` does nothing, as `members` does.
    #[test]
    fn the_count_of_a_house_without_a_frame_is_the_frame_without_one() {
        let mut s = house();
        let bare = s.execute("framing", &json!({ "enabled": false })).unwrap();
        assert_eq!((&bare["enabled"], &bare["members"]), (&json!(false), &json!({})));
        let r = s.execute("arch.inspect", &json!({ "framing": true, "count": true })).unwrap();
        assert_eq!(r["framing"]["count"], json!([]), "a house without a frame counts nothing");
        assert_eq!(r["framing"]["members"], json!({}), "and has no members of any kind");
        // `count` on its own never answers, whatever the frame.
        let alone = s.execute("arch.inspect", &json!({ "count": true })).unwrap();
        assert!(alone.get("framing").is_none(), "count without framing must not produce framing object");
        let with_members = s.execute("arch.inspect", &json!({ "members": true })).unwrap();
        assert!(with_members.get("framing").is_none(), "members without framing must not produce framing object");
    }

    /// Degenerate and hostile geometry: a wall whose centre line carries a NaN and a wall with
    /// coincident ends leave the count readable — every row keeps its shape, no coordinate leaks into
    /// the reply as a non-number where a number is promised, and the revision does not move.
    #[test]
    fn the_count_survives_degenerate_and_hostile_geometry() {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            d.arch.push_wall(cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(f64::NAN, 0.0),
                end: cadcraft_geom::Vec2::new(5.0, 0.0),
                thickness: 0.2,
                ..Default::default()
            });
            d.arch.push_wall(cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(0.0, 0.0),
                end: cadcraft_geom::Vec2::new(0.0, 0.0),
                thickness: 0.2,
                ..Default::default()
            });
            d.arch.push_wall(cadcraft_doc::Wall {
                start: cadcraft_geom::Vec2::new(1e9, 1e9),
                end: cadcraft_geom::Vec2::new(1e9 + 6.0, 1e9),
                thickness: 0.2,
                ..Default::default()
            });
            d.touch_arch();
        }
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        let r = s.execute("arch.inspect", &json!({ "framing": true, "count": true })).unwrap()["framing"].clone();
        let rows = r["count"].as_array().expect("count must be an array");
        for row in rows {
            for key in ["key", "role", "size"] {
                assert!(row[key].is_string(), "{key} must be a string: {row}");
            }
            assert!(row["count"].as_u64().expect("count must be a number") > 0, "a row of nothing is not a row: {row}");
            assert!(row["ids"].as_array().expect("ids must be an array").len() as u64 == row["count"].as_u64().expect("count"), "{row}");
            assert!(row["tooLong"].is_boolean(), "tooLong must be a boolean: {row}");
            for length in ["cutLength", "totalLength", "stockLength"] {
                assert!(row[length].is_null() || row[length].as_f64().is_some_and(f64::is_finite), "{length} must be finite or null: {row}");
            }
        }
        // A non-boolean flag is ignored, as every other flag of `arch.inspect` is.
        let before = s.doc().expect("doc").arch_revision;
        for count in [json!(null), json!("yes"), json!(1), json!([])] {
            let plain = s.execute("arch.inspect", &json!({ "framing": true, "count": count })).unwrap();
            assert!(plain["framing"].get("count").is_none(), "`count` is taken only as true: {count}");
            assert_eq!(s.doc().expect("doc").arch_revision, before, "arch.inspect must not bump the revision");
        }
    }
}
