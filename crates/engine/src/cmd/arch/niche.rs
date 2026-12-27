//! The `niche` command: a rectangular recess in a wall (a shower shelf, a display niche).
//!
//! A niche is an [`Opening`] of kind [`OpeningKind::Niche`] that is cut `depth` into the wall from
//! one face and backed by the rest of the wall. Interactively it is one click on a wall (the niche
//! is centred there, on the side of the wall the click is nearer to) and one Enter; the click
//! finishes through the JSON form.

use super::paint::with_materials;
use serde_json::{Value, json};

use crate::EngineError;
use crate::Session;
use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad, point_param, size_param, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use cadcraft_arch::opening::{place_opening, project_to_wall};
use cadcraft_arch::room::room_at;
use cadcraft_doc::arch::paint::{MaterialRef, Side};
use cadcraft_doc::arch::{ArchModel, MAX_OPENINGS, Opening, OpeningKind, handle_json, opening_handle, opening_label, wall_label};
use cadcraft_doc::{ArchId, Wall};
use cadcraft_geom::Vec2;

/// The smallest sill: a hole touching the wall's bottom would not be cut.
const MIN_SILL: f64 = 0.01;
/// How far off a wall face the room probe stands, in metres.
const ROOM_PROBE: f64 = 0.05;

/// The wall side that faces a room, else [`Side::Left`].
pub(crate) fn room_side(model: &ArchModel, wall: &Wall) -> Side {
    let d = wall.end - wall.start;
    let len = d.len();
    if !(len.is_finite() && len > 1e-12) {
        return Side::Left;
    }
    let dir = d * (1.0 / len);
    let left = Vec2::new(-dir.y, dir.x);
    let mid = wall.start.mid(wall.end);
    let faces = |n: Vec2| {
        let p = mid + n * (wall.thickness / 2.0 + ROOM_PROBE);
        room_at(model, wall.base_level, p).is_some()
    };
    if faces(left) || !faces(left * -1.0) { Side::Left } else { Side::Right }
}

fn run_niche(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "niche";
    let d = s.doc_mut()?;

    let wall_s = str_param(p, "wall").ok_or_else(|| bad(CMD, "`wall` (string id) is required"))?;
    let host: ArchId = super::opening::parse_arch_id(wall_s, "wall").map_err(|e| bad(CMD, e))?;
    if d.arch.wall(host).is_none() {
        return Err(bad(CMD, format!("no wall {host}")));
    }
    let offset: f64 = if let Some(v) = p.get("offset").filter(|v| !v.is_null()) {
        v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(CMD, "`offset` must be a finite number"))?
    } else if let Some(pt) = point_param(p, "point") {
        project_to_wall(&d.arch, host, pt).ok_or_else(|| bad(CMD, "point does not project onto the wall"))?
    } else {
        return Err(bad(CMD, "`offset` (number) or `point` ([x,y]) is required"));
    };

    let width = size_param(CMD, p, "width", false)?.unwrap_or(0.6);
    let height = size_param(CMD, p, "height", false)?.unwrap_or(0.9);
    let mut sill = size_param(CMD, p, "sill", true)?.unwrap_or(1.0);
    let depth = size_param(CMD, p, "depth", false)?.unwrap_or(0.1);

    let wall = d.arch.wall(host).ok_or_else(|| bad(CMD, format!("no wall {host}")))?;
    let face = match p.get("face").filter(|v| !v.is_null()) {
        None => room_side(&d.arch, wall),
        Some(v) => match v.as_str().map(|f| f.trim().to_ascii_lowercase()).as_deref() {
            Some("left") => Side::Left,
            Some("right") => Side::Right,
            _ => return Err(bad(CMD, "`face` must be \"left\" or \"right\"")),
        },
    };
    let material = match p.get("material").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| bad(CMD, "`material` must be a material key"))?;
            let m = MaterialRef::parse(raw).ok_or_else(|| bad(CMD, "`material` is not a material"))?;
            Some(m.key())
        }
    };

    if let Some(v) = p.get("level").filter(|v| !v.is_null()) {
        let index = super::views::level_of(CMD, &d.arch, v)?;
        let level = d.arch.level(index).ok_or_else(|| bad(CMD, format!("no level {v}")))?;
        let lv = &level.name;
        if !wall.spans_level(level, &d.arch.levels) {
            return Err(bad(CMD, format!("wall {host} does not span level `{lv}`")));
        }
        let total = level.elevation - wall.bottom_z(&d.arch.levels) + sill;
        if !total.is_finite() || total < 0.0 {
            return Err(bad(CMD, format!("sill on level `{lv}` would be below the wall bottom")));
        }
        if wall.bottom_z(&d.arch.levels) + total + height > wall.top_z(&d.arch.levels) + 1e-9 {
            return Err(bad(CMD, format!("niche on level `{lv}` would rise above the top of wall {host}")));
        }
        sill = total;
    }
    if sill < MIN_SILL {
        return Err(bad(CMD, "the sill must be at least 0.01 m above the wall's bottom"));
    }
    if d.arch.openings.len() >= MAX_OPENINGS {
        return Err(bad(CMD, "max number of openings reached"));
    }

    let mut o = Opening::new(host, offset, width, height, OpeningKind::Niche);
    o.style = "niche".to_string();
    o.sill = sill;
    o.frame_width = 0.0;
    o.frame_depth = 0.0;
    o.casing_width = 0.0;
    o.depth = depth;
    o.face = Some(face);
    o.material = material;
    o.layer = "A-WALL".to_string();
    let mut placed = place_opening(&d.arch, o, false).map_err(|e| bad(CMD, e.to_string()))?;
    // The cut is exactly the size: place_opening wrote size + ROUGH_ALLOWANCE.
    (placed.rough_width, placed.rough_height) = (placed.width, placed.height);

    let placed_width = placed.width;
    let resized = (placed_width - width).abs() > 1e-9;
    d.ensure_layer("A-WALL");
    let id = d.arch.push_opening(placed);
    d.touch_arch();

    Ok(json!({
        "openings": [{
            "id": opening_label(id),
            "handle": handle_json(opening_handle(id)),
            "host": wall_label(host),
            "offset": offset,
            "width": placed_width,
            "resized": resized,
        }],
        "revision": d.arch_revision,
    }))
}

/// Add `depth`, `face` and `material` to the `openings` rows already in `out`. Read-only.
pub(crate) fn inspect_niche_rows(model: &ArchModel, out: &mut serde_json::Map<String, Value>) {
    let Some(Value::Array(rows)) = out.get_mut("openings") else {
        return;
    };
    for row in rows {
        let Some(o) = row
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| s.strip_prefix('o'))
            .and_then(|n| n.parse::<u32>().ok())
            .and_then(|n| model.opening(ArchId(n)))
        else {
            continue;
        };
        let face = o.face.map(|f| if f == Side::Left { "left" } else { "right" });
        if let Value::Object(m) = row {
            m.insert("depth".to_string(), json!(o.depth));
            m.insert("face".to_string(), json!(face));
            m.insert("material".to_string(), json!(o.material));
        }
    }
}

/// How far past a wall face a click still counts as on the wall, in metres.
const REACH: f64 = 0.15;

/// The size keywords the tool offers.
const KEYWORDS: [&str; 4] = ["Width", "Height", "Sill", "Depth"];

/// A wall under a click: the wall, the offset of the click along it and the side it is on.
struct Hit {
    wall: ArchId,
    offset: f64,
    side: Option<Side>,
    dir: Vec2,
    thickness: f64,
}

/// The wall nearest to `pt` within reach of its faces, with where along it the click projects.
fn wall_hit(model: &ArchModel, pt: Vec2) -> Option<Hit> {
    if !pt.is_finite() {
        return None;
    }
    let mut best: Option<(f64, Hit)> = None;
    for w in &model.walls {
        let d = w.end - w.start;
        let len = d.len();
        if !(len.is_finite() && len > 1e-9) {
            continue;
        }
        let dir = d * (1.0 / len);
        let left = Vec2::new(-dir.y, dir.x);
        let across = (pt - w.start).dot(left);
        // The distance to the wall itself, not to its line.
        let Some(dist) = w.path().map(|path| path.project(pt).1.abs()) else { continue };
        if !dist.is_finite() || dist > w.thickness / 2.0 + REACH {
            continue;
        }
        let Some(offset) = project_to_wall(model, w.id, pt) else { continue };
        if best.as_ref().is_none_or(|(b, _)| dist < *b) {
            let side = if across > 1e-6 {
                Some(Side::Left)
            } else if across < -1e-6 {
                Some(Side::Right)
            } else {
                None
            };
            best = Some((dist, Hit { wall: w.id, offset, side, dir, thickness: w.thickness }));
        }
    }
    best.map(|(_, h)| h)
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// Which size a typed number sets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Width,
    Height,
    Sill,
    Depth,
}

/// The interactive `niche` tool: a click on a wall, optional size keywords, Enter.
#[derive(Default)]
struct NicheM {
    click: Option<Vec2>,
    width: Option<f64>,
    height: Option<f64>,
    sill: Option<f64>,
    depth: Option<f64>,
    asking: Option<Size>,
}

impl NicheM {
    fn params(&self, wall: ArchId, offset: f64, side: Option<Side>) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("wall".into(), json!(wall.to_string()));
        m.insert("offset".into(), json!(offset));
        for (k, v) in [("width", self.width), ("height", self.height), ("sill", self.sill), ("depth", self.depth)] {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        }
        if let Some(side) = side {
            m.insert("face".into(), json!(if side == Side::Left { "left" } else { "right" }));
        }
        Value::Object(m)
    }

    fn make(&self, s: &mut Session) -> Result<Step, EngineError> {
        let Some(pt) = self.click else { return Ok(Step::Continue) };
        let hit = wall_hit(&s.doc()?.arch, pt).ok_or_else(|| EngineError::Other("No wall there: click on a wall.".into()))?;
        let params = self.params(hit.wall, hit.offset, hit.side);
        s.execute("niche", &params).map(|_| Step::Done).map_err(retry)
    }

    fn set_size(&mut self, which: Size, text: &str) -> Result<Step, EngineError> {
        let v = text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
        let Some(v) = v else {
            return Err(EngineError::Other("Enter a number greater than zero.".into()));
        };
        match which {
            Size::Width => self.width = Some(v),
            Size::Height => self.height = Some(v),
            Size::Sill => self.sill = Some(v),
            Size::Depth => self.depth = Some(v),
        }
        self.asking = None;
        Ok(Step::Continue)
    }
}

impl Interactive for NicheM {
    fn name(&self) -> &'static str {
        "niche"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if let Some(which) = self.asking {
            let (msg, def) = match which {
                Size::Width => ("Specify niche width", self.width.unwrap_or(0.6)),
                Size::Height => ("Specify niche height", self.height.unwrap_or(0.9)),
                Size::Sill => ("Specify niche sill height", self.sill.unwrap_or(1.0)),
                Size::Depth => ("Specify niche depth", self.depth.unwrap_or(0.1)),
            };
            return Prompt::new(msg, Accept::NUMBER).default(format!("{def}"));
        }
        if self.click.is_none() {
            return Prompt::new("Specify a point on a wall", Accept::POINT).kw(&KEYWORDS);
        }
        let mut p = Prompt::new("Press Enter to make the niche, or click another wall point", Accept::POINT).kw(&KEYWORDS);
        p.base = self.click;
        p
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        if let Some(which) = self.asking {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking = None;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.set_size(which, &t),
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(pt) => {
                if wall_hit(&s.doc()?.arch, pt).is_none() {
                    return Err(EngineError::Other("No wall there: click on a wall.".into()));
                }
                self.click = Some(pt);
                Ok(Step::Continue)
            }
            Input::Enter => {
                if self.click.is_none() {
                    return Err(EngineError::Other("Click a point on a wall first.".into()));
                }
                self.make(s)
            }
            Input::Keyword(t) | Input::Text(t) => {
                let word = Prompt::new("", Accept::TEXT).kw(&KEYWORDS).match_keyword(&t);
                match word.as_deref() {
                    Some("Width") => self.asking = Some(Size::Width),
                    Some("Height") => self.asking = Some(Size::Height),
                    Some("Sill") => self.asking = Some(Size::Sill),
                    Some("Depth") => self.asking = Some(Size::Depth),
                    _ if t.trim().is_empty() && self.click.is_some() => return self.make(s),
                    _ => return Err(EngineError::Other("Click a wall point or choose Width, Height, Sill or Depth.".into())),
                }
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(hit) = wall_hit(&d.arch, self.click.unwrap_or(cursor)) else { return Vec::new() };
        let Some(w) = d.arch.wall(hit.wall) else { return Vec::new() };
        let (width, depth) = (self.width.unwrap_or(0.6), self.depth.unwrap_or(0.1));
        let left = Vec2::new(-hit.dir.y, hit.dir.x);
        let sign = if hit.side == Some(Side::Right) { -1.0 } else { 1.0 };
        let centre = w.start + hit.dir * hit.offset;
        let face = centre + left * (sign * hit.thickness / 2.0);
        let inner = face - left * (sign * depth);
        let half = hit.dir * (width / 2.0);
        let vs: Vec<_> = [face - half, face + half, inner + half, inner - half].into_iter().map(cadcraft_geom::PolyVertex::new).collect();
        vec![lwpoly(vs, true)]
    }
}

/// Command specs for the niche module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("niche", "Niche", |s, p| with_materials("niche", s, p, run_niche))
            .menu(&["Architecture", "Walls", "Niche"])
            .params("{wall:\"w2\", offset?|point?, width?: 0.6, height?: 0.9, sill?: 1.0, depth?: 0.1, face?: left|right, material?, level?}")
            .interactive(|_| Ok(Box::new(NicheM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walled() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s
    }

    fn opening(s: &Session, id: u32) -> Opening {
        s.doc().expect("doc").arch.opening(ArchId(id)).cloned().expect("opening")
    }

    #[test]
    fn niche_command_defaults_and_reply() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0})).expect("niche");
        let one = &r["openings"][0];
        assert_eq!((one["id"].as_str(), one["host"].as_str()), (Some("o0"), Some("w0")));
        assert_eq!((one["offset"].as_f64(), one["width"].as_f64(), one["resized"].as_bool()), (Some(5.0), Some(0.6), Some(false)));
        assert!(one["handle"].is_string() && r["revision"].is_u64());
        let o = opening(&s, 0);
        assert_eq!((o.kind, o.style.as_str(), o.layer.as_str()), (OpeningKind::Niche, "niche", "A-WALL"));
        assert_eq!((o.width, o.height, o.sill, o.depth), (0.6, 0.9, 1.0, 0.1));
        assert_eq!((o.frame_width, o.casing_width, o.material), (0.0, 0.0, None));
        s.undo().expect("undo");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "one undo step");
    }

    #[test]
    fn niche_face_defaults_to_the_room_side() {
        let mut s = Session::new();
        // A clockwise loop: w0 runs up x = 0, so the room (x > 0) is on its right; w1 runs along
        // y = 5 towards +x, so the room (y < 5) is on its right as well.
        s.execute("wall", &json!({"points": [[0, 0], [0, 5], [6, 5], [6, 0], [0, 0]]})).expect("walls");
        s.execute("roomdetect", &json!({})).expect("rooms");
        assert!(!s.doc().expect("doc").arch.rooms.is_empty(), "a room is detected");
        for (w, want) in [("w0", Side::Right), ("w1", Side::Right)] {
            s.execute("niche", &json!({"wall": w, "offset": 3.0})).expect("niche");
            let n = s.doc().expect("doc").arch.openings.len();
            assert_eq!(opening(&s, (n - 1) as u32).face, Some(want), "{w}");
        }
        // An explicit face wins; a lone wall has no room, so left.
        let mut s = walled();
        s.execute("niche", &json!({"wall": "w0", "offset": 2.0})).expect("niche");
        s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "face": "right"})).expect("niche");
        assert_eq!((opening(&s, 0).face, opening(&s, 1).face), (Some(Side::Left), Some(Side::Right)));
    }

    #[test]
    fn niche_refusals_leave_nothing() {
        let mut s = walled();
        let before = s.doc().expect("doc").arch_revision;
        for p in [
            json!({"wall": "w0", "offset": 5.0, "depth": 0.2}),
            json!({"wall": "w0", "offset": 5.0, "depth": 0.0}),
            json!({"wall": "w0", "offset": 5.0, "face": "up"}),
            json!({"wall": "w0", "offset": 5.0, "material": ""}),
            json!({"wall": "w0", "offset": 5.0, "width": -1.0}),
            json!({"wall": "w9", "offset": 5.0}),
            json!({"wall": "w0"}),
            json!({"wall": "w0", "offset": 50.0}),
        ] {
            assert!(s.execute("niche", &p).is_err(), "{p} should be refused");
        }
        let d = s.doc().expect("doc");
        assert!(d.arch.openings.is_empty());
        assert_eq!(d.arch_revision, before);
    }

    #[test]
    fn niche_rough_is_its_size() {
        let mut s = walled();
        s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "width": 0.5, "height": 0.7, "material": "#c04020"})).expect("niche");
        let o = opening(&s, 0);
        assert_eq!((o.rough_width, o.rough_height), (0.5, 0.7));
        assert_eq!(o.material.as_deref(), Some("colour:#c04020"));
    }

    #[test]
    fn door_style_shower_defaults() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "type": "glass"})).expect("wall");
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "style": "Shower", "casing": 0.05})).expect("shower");
        let o = opening(&s, 0);
        assert_eq!((o.style.as_str(), o.width, o.height, o.sill), ("shower", 0.7, 1.9, 0.0));
        assert_eq!((o.frame_width, o.frame_depth, o.casing_width, o.rough_width, o.rough_height), (0.0, 0.0, 0.0, 0.7, 1.9));
        let mut s = walled();
        assert!(s.execute("door", &json!({"wall": "w0", "offset": 3.0, "style": "shower"})).is_err(), "not in a stud wall");
    }

    #[test]
    fn inspect_opening_rows_depth_face_material() {
        let mut s = walled();
        s.execute("niche", &json!({"wall": "w0", "offset": 2.0, "face": "right", "material": "colour:#c04020"})).expect("niche");
        s.execute("door", &json!({"wall": "w0", "offset": 6.0})).expect("door");
        let v = s.execute("arch.inspect", &json!({"openings": true})).expect("inspect");
        let rows = v["openings"].as_array().expect("rows");
        assert_eq!((rows[0]["kind"].as_str(), rows[0]["depth"].as_f64(), rows[0]["face"].as_str()), (Some("niche"), Some(0.1), Some("right")));
        assert_eq!(rows[0]["material"].as_str(), Some("colour:#c04020"));
        assert_eq!((rows[1]["depth"].as_f64(), rows[1]["face"].is_null(), rows[1]["material"].is_null()), (Some(0.0), true, true));
    }

    #[test]
    fn niche_sill_below_0_01_refused() {
        let mut s = walled();
        assert!(s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "sill": 0.0})).is_err());
        assert!(s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "sill": 0.005})).is_err());
        assert!(s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "sill": 0.01})).is_ok());
    }

    #[test]
    fn niche_rejects_non_finite_offset() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": "abc"}));
        assert!(r.is_err(), "non-numeric offset should be rejected");
    }

    #[test]
    fn niche_rejects_zero_depth() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "depth": 0.0}));
        assert!(r.is_err(), "zero depth should be rejected");
    }

    #[test]
    fn niche_rejects_negative_depth() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "depth": -0.05}));
        assert!(r.is_err(), "negative depth should be rejected");
    }

    #[test]
    fn niche_rejects_zero_width() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "width": 0.0}));
        assert!(r.is_err(), "zero width should be rejected");
    }

    #[test]
    fn niche_rejects_zero_height() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "height": 0.0}));
        assert!(r.is_err(), "zero height should be rejected");
    }

    #[test]
    fn niche_accepts_point_projection() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "point": [5.0, 0.0]}));
        assert!(r.is_ok(), "point projection should work: {:?}", r.err());
        let one = &r.unwrap()["openings"][0];
        assert!((one["offset"].as_f64().unwrap() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn niche_point_off_wall_rejected() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "point": [20.0, 5.0]}));
        assert!(r.is_err(), "point far off wall should be rejected");
    }

    #[test]
    fn niche_depth_exceeding_wall_thickness_refused() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "depth": 0.3}));
        assert!(r.is_err(), "depth 0.3 > wall thickness 0.2 should be refused");
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).expect("click");
    }

    #[test]
    fn niche_tool_makes_a_niche_at_the_clicked_wall_point() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 4.0, 0.05);
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "the click alone makes nothing");
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 1);
        let o = opening(&s, 0);
        assert_eq!((o.kind, o.face), (OpeningKind::Niche, Some(Side::Left)), "the click is on the left of w0");
        assert!((o.offset - 4.0).abs() < 1e-9);
        assert_eq!((o.width, o.height, o.sill, o.depth), (0.6, 0.9, 1.0, 0.1));
        s.undo().expect("undo");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "one undo step");
        s.start("niche").expect("start");
        click(&mut s, 6.0, -0.05);
        s.input(Input::Enter).expect("enter");
        assert_eq!(opening(&s, 0).face, Some(Side::Right));
    }

    #[test]
    fn niche_tool_keywords_set_its_size() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 5.0, 0.0);
        for (k, v) in [("Width", "0.4"), ("Height", "0.5"), ("Sill", "1.2"), ("Depth", "0.08")] {
            s.input(Input::Keyword(k.into())).expect("keyword");
            s.input(Input::Text(v.into())).expect("value");
        }
        s.input(Input::Enter).expect("enter");
        let o = opening(&s, 0);
        assert_eq!((o.width, o.height, o.sill, o.depth), (0.4, 0.5, 1.2, 0.08));
    }

    #[test]
    fn niche_tool_reprompts_away_from_walls() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 5.0, 3.0);
        assert!(s.current_prompt().is_some_and(|p| p.message.contains("wall")), "still asking for a wall point");
        s.input(Input::Enter).expect("enter");
        assert!(s.doc().expect("doc").arch.openings.is_empty());
        assert!(s.current_prompt().is_some(), "the tool is still running");
        click(&mut s, 5.0, 0.0);
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 1);
        // A refusal (a niche past the wall's end) keeps the tool at its prompt.
        s.start("niche").expect("start");
        click(&mut s, 0.05, 0.0);
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_some(), "refusal is a re-prompt");
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 1);
        assert!(s.execute("niche", &json!({})).is_err(), "no params is still refused");
    }

    #[test]
    fn niche_at_wall_start_and_end() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 0.6, "width": 0.6}));
        assert!(r.is_ok(), "niche near wall start should succeed: {:?}", r.err());
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 9.4, "width": 0.6}));
        assert!(r.is_ok(), "niche near wall end should succeed: {:?}", r.err());
    }

    #[test]
    fn niche_rejects_non_number_offset() {
        let mut s = walled();
        let r = s.execute("niche", &json!({"wall": "w0", "offset": true}));
        assert!(r.is_err(), "non-number offset should be rejected");
        let r = s.execute("niche", &json!({"wall": "w0", "offset": null}));
        assert!(r.is_err(), "null offset without point should be rejected");
    }

    #[test]
    fn niche_tool_escape_cancels_cleanly() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 5.0, 0.0);
        s.input(Input::Cancel).expect("escape");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "escape leaves nothing");
        assert!(s.current_prompt().is_none(), "tool is gone after escape");
    }

    #[test]
    fn niche_tool_invalid_number_reprompts() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 5.0, 0.0);
        s.input(Input::Keyword("Width".into())).expect("keyword");
        s.input(Input::Text("abc".into())).expect("text");
        assert!(s.current_prompt().is_some(), "still asking for width after bad input");
        s.input(Input::Text("0.5".into())).expect("text");
        s.input(Input::Enter).expect("enter");
        let o = opening(&s, 0);
        assert_eq!(o.width, 0.5);
    }

    #[test]
    fn niche_above_wall_top_refused() {
        let mut s = walled();
        // Default wall height is 3.0 m; sill 2.5 + height 0.9 = 3.4 > 3.0.
        let r = s.execute("niche", &json!({"wall": "w0", "offset": 5.0, "sill": 2.5, "height": 0.9}));
        assert!(r.is_err(), "niche above wall top should be refused");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "refusal leaves nothing");
    }

    #[test]
    fn niche_tool_rejects_zero_and_negative_numbers() {
        let mut s = walled();
        s.start("niche").expect("start");
        click(&mut s, 5.0, 0.0);
        s.input(Input::Keyword("Width".into())).expect("keyword");
        s.input(Input::Text("0".into())).expect("zero");
        assert!(s.current_prompt().is_some(), "zero width reprompts");
        s.input(Input::Text("-1".into())).expect("negative");
        assert!(s.current_prompt().is_some(), "negative width reprompts");
        s.input(Input::Text("0.5".into())).expect("valid");
        s.input(Input::Enter).expect("enter");
        assert_eq!(opening(&s, 0).width, 0.5);
    }
}
