//! `framing`: shows the studs, joists and rafters of the whole house, or of the part inside an
//! area, in place of the finish, and sets how they are laid out.

use super::paint::with_materials;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchModel, FrameArea, FrameSettings, MAX_FRAME_AREA_POINTS};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::framing::{material_key, number, outline_preview};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const CMD: &str = "framing";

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

/// The corners under `area`, when it is given.
fn area(p: &Value) -> Result<Option<Vec<Vec2>>> {
    let Some(v) = p.get("area").filter(|v| !v.is_null()) else { return Ok(None) };
    let wrong = || bad(CMD, format!("`area` must be 3 to {MAX_FRAME_AREA_POINTS} points [x, y]"));
    let list = v.as_array().filter(|a| (3..=MAX_FRAME_AREA_POINTS).contains(&a.len())).ok_or_else(wrong)?;
    let point = |v: &Value| {
        let a = v.as_array().filter(|a| a.len() == 2)?;
        Some(Vec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?)).filter(|p| p.is_finite())
    };
    let ring = list.iter().map(point).collect::<Option<Vec<Vec2>>>().ok_or_else(wrong)?;
    if !cadcraft_arch::poly::is_simple(&ring) {
        return Err(bad(CMD, "the border of `area` must not cross itself"));
    }
    Ok(Some(ring))
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let mut f = model.frame.clone().unwrap_or_default();
    match p.get("show").filter(|v| !v.is_null()).map(|v| v.as_str().unwrap_or_default().trim().to_ascii_lowercase()) {
        None => {}
        Some(w) if w == "house" => f.whole = true,
        // The areas stay as they are when the whole house goes back to its finish.
        Some(w) if w == "areas" => f.whole = false,
        Some(w) if w == "none" => {
            f.whole = false;
            f.areas.clear();
        }
        Some(_) => return Err(bad(CMD, "`show` must be house, areas or none")),
    }
    if let Some(at) = point(p, "remove")? {
        // The last one put there is on top.
        let under = f.areas.iter().rposition(|a| cadcraft_geom::point_in_polygon(&a.ring, at));
        f.areas.remove(under.ok_or_else(|| bad(CMD, "no area lies under `remove`"))?);
    }
    if let Some(ring) = area(p)? {
        let level = match number(CMD, p, "level")? {
            None => None,
            Some(n) => Some(model.levels.iter().map(|l| l.index).find(|i| f64::from(*i) == n).ok_or_else(|| bad(CMD, format!("unknown level {n}")))?),
        };
        f.areas.push(FrameArea { level, ring });
    } else if p.as_object().is_none_or(Map::is_empty) {
        f.whole = true;
    }
    flag(p, "walls", &mut f.walls)?;
    flag(p, "floors", &mut f.floors)?;
    flag(p, "roofs", &mut f.roofs)?;
    let sizes = [
        ("studSpacing", &mut f.stud_spacing),
        ("joistSpacing", &mut f.joist_spacing),
        ("rafterSpacing", &mut f.rafter_spacing),
        ("stock", &mut f.stock),
        ("joistDepth", &mut f.joist_depth),
        ("rafterDepth", &mut f.rafter_depth),
    ];
    for (key, slot) in sizes {
        *slot = number(CMD, p, key)?.unwrap_or(*slot);
    }
    if let Some(m) = material_key(CMD, p, "material")? {
        f.material = m;
    }
    f.check().map_err(|e| bad(CMD, e))?;
    // Back at the start: nothing is stored.
    let stored = (f != FrameSettings::default()).then_some(f);
    let doc = s.doc_mut()?;
    doc.arch.frame = stored;
    doc.touch_arch();
    Ok(row(&doc.arch))
}

/// The settings and how many members of each kind show.
fn row(model: &ArchModel) -> Value {
    let f = model.frame.clone().unwrap_or_default();
    let mut count: Map<String, Value> = Map::new();
    let floors = model.rooms.iter().flat_map(|r| cadcraft_arch::frame::floor_frame(model, r));
    let roofs = model.roofs.iter().flat_map(|r| cadcraft_arch::frame::roof_frame(model, r));
    for b in floors.chain(roofs) {
        let n = count.get(b.part).and_then(Value::as_u64).unwrap_or(0);
        count.insert(b.part.to_string(), json!(n + 1));
    }
    let walls = model.walls.iter().filter(|w| cadcraft_arch::frame::of_wall(model, w).is_some()).count();
    let bare =
        |w: &cadcraft_doc::Wall| Some(json!({ "id": cadcraft_doc::arch::wall_label(w.id), "reason": cadcraft_arch::frame::unframed(model, w)? }));
    let not_framed: Vec<Value> = model.walls.iter().filter_map(bare).collect();
    json!({
        "show": if f.whole { "house" } else if f.areas.is_empty() { "none" } else { "areas" }, "areas": f.areas,
        "walls": f.walls, "floors": f.floors, "roofs": f.roofs, "studSpacing": f.stud_spacing, "joistSpacing": f.joist_spacing,
        "rafterSpacing": f.rafter_spacing, "stock": f.stock, "joistDepth": f.joist_depth, "rafterDepth": f.rafter_depth,
        "material": f.material, "framedWalls": walls, "notFramed": not_framed, "members": count,
    })
}

/// `arch.inspect {"framing": true}`.
pub(crate) fn inspect_frame(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("framing").and_then(Value::as_bool) == Some(true) {
        out.insert("framing".to_string(), row(model));
    }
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
        Prompt::new(message, Accept::POINT).kw(&["House", "None", "Remove"]).base_opt(self.ring.last().copied())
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
            Input::Keyword(k) if k.eq_ignore_ascii_case("Remove") => (self.remove, self.ring) = (true, Vec::new()),
            Input::Point(p) if p.is_finite() && self.remove => return Self::show(s, json!({ "remove": [p.x, p.y] })),
            Input::Point(p) if p.is_finite() => self.ring.push(p),
            Input::Enter if self.ring.is_empty() => return Ok(Step::Done),
            Input::Enter => {
                let area: Vec<Value> = self.ring.iter().map(|p| json!([p.x, p.y])).collect();
                return Self::show(s, json!({ "area": area }));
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
    vec![
        CommandSpec::new(CMD, "Show Framing", |s, p| with_materials(CMD, s, p, run))
            .menu(&["Architecture", "Walls", "Show Framing"])
            .params(
                "{show?: house | areas | none, area?: [[x,y], ...] (adds a part of the plan), remove?: [x,y] (puts back the part there), level?: index, walls?: bool, floors?: bool, roofs?: bool, \
                 studSpacing?: m, joistSpacing?: m, rafterSpacing?: m, stock?: m, joistDepth?: m, rafterDepth?: m, material?: key | null}",
            )
            .interactive(|_| Ok(Box::new(FrameM::default()))),
    ]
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
        for part in ["joist", "rafter", "ridge", "hip"] {
            assert!(r["members"][part].as_u64() > Some(0), "{part}: {r}");
        }
        let half = s.execute("framing", &json!({ "rafterSpacing": 1.2 })).unwrap();
        assert!(half["members"]["rafter"].as_u64() < r["members"]["rafter"].as_u64());
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch, bare, "one step each");
        let r = s.execute("framing", &json!({ "area": [[-1, -1], [9, -1], [9, 1], [-1, 1]] })).unwrap();
        assert_eq!((&r["show"], &r["framedWalls"]), (&json!("areas"), &json!(1)));
        s.execute("framing", &json!({ "show": "none" })).unwrap();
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
    fn hostile_settings_are_refused() {
        let mut s = house();
        for p in [
            json!({ "show": "half" }),
            json!({ "studSpacing": 0 }),
            json!({ "stock": 1e300 }),
            json!({ "area": [[0, 0], [1, 1]] }),
            json!({ "area": [[0, 0], [4, 4], [4, 0], [0, 4]] }),
            json!({ "area": [[0, 0], [4, 0], [4, 4]], "level": 9 }),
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
            s.execute("framing", &json!({ "area": [[-1, y - 1.0], [9, y - 1.0], [9, y + 1.0], [-1, y + 1.0]] })).unwrap();
        }
        let two = s.execute("framing", &json!({ "show": "areas" })).unwrap();
        assert_eq!((two["framedWalls"].as_u64(), two["areas"].as_array().map(Vec::len)), (Some(2), Some(2)));
        // One wall moved by itself leaves the areas; the whole house takes them along.
        let kept = s.doc().unwrap().arch.frame.clone();
        s.execute("move", &json!({ "handles": [wall(1)], "from": [0, 0], "to": [1, 0] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.frame, kept);
        s.execute("undo", &json!({})).unwrap();
        s.execute("move", &json!({ "handles": [wall(0), wall(1), wall(2), wall(3)], "from": [0, 0], "to": [20, 5] })).unwrap();
        let ring = s.doc().unwrap().arch.frame.as_ref().unwrap().areas[0].ring.clone();
        assert!(ring[0].near(Vec2::new(19.0, 4.0), 1e-9), "{ring:?}");
        let moved = s.execute("framing", &json!({ "show": "areas" })).unwrap();
        assert_eq!(moved["framedWalls"], 2);
        // The one under the point goes back to its finish, the other stays.
        assert!(s.execute("framing", &json!({ "remove": [0, 0] })).is_err());
        let one = s.execute("framing", &json!({ "remove": [24, 5] })).unwrap();
        assert_eq!((one["framedWalls"].as_u64(), one["areas"].as_array().map(Vec::len)), (Some(1), Some(1)));
        s.start("framing").unwrap();
        s.input(Input::Keyword("Remove".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Pick a point inside the area to put back");
        s.input(Input::Point(Vec2::new(24.0, 11.0))).unwrap();
        assert!(s.doc().unwrap().arch.frame.is_none());
    }
}
