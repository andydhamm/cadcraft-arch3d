use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ArchModel, WallSplit, is_glass_type};
use serde_json::{Value, json};

use cadcraft_geom::Vec2;

use crate::cmd::{CommandSpec, bad, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall.split", "Split Wall", run_wall_split)
            .menu(&["Architecture", "Walls", "Split Wall"])
            .interactive(|_| Ok(Box::new(SplitWallM::default()))),
    ]
}

pub(super) fn wall_type_default(model: &ArchModel, name: &str) -> Option<(String, bool, f64)> {
    let key = name.trim();
    if key.is_empty() {
        return None;
    }
    if let Some(t) = model.wall_type(key) {
        let thickness = t.layers.iter().map(|l| l.thickness).sum::<f64>();
        return Some((t.name.clone(), t.name.eq_ignore_ascii_case("Exterior"), thickness.max(0.0)));
    }
    match key.to_ascii_lowercase().as_str() {
        "exterior" => Some(("Exterior".to_string(), true, 0.2)),
        "interior" => Some(("Interior".to_string(), false, 0.1)),
        "knee" => Some(("Knee".to_string(), false, 0.1)),
        "railing" => Some(("Railing".to_string(), false, 0.1)),
        "retaining" => Some(("Retaining".to_string(), false, 0.2)),
        "glass" => Some(("Glass".to_string(), false, cadcraft_doc::arch::GLASS_THICKNESS)),
        _ => None,
    }
}

fn read_id(raw: &Value) -> Result<ArchId> {
    let id = raw.as_str().ok_or_else(|| bad("wall.split", "`id` (\"w0\") is required"))?;
    id.trim().parse::<ArchId>().map_err(|_| bad("wall.split", format!("unknown wall id `{id}`")))
}

pub(crate) fn inspect_wall_types(model: &ArchModel, out: &mut serde_json::Map<String, Value>) {
    if let Some(Value::Array(rows)) = out.get_mut("walls") {
        for (idx, row) in rows.iter_mut().enumerate() {
            let Some(wall) = model.walls.get(idx) else { continue };
            let split = wall.split.as_ref().map(|s| {
                json!({
                    "height": s.height,
                    "upper": s.upper,
                    "upperThickness": s.upper_thickness,
                })
            });
            let Some(obj) = row.as_object_mut() else { continue };
            obj.insert("glass".to_string(), json!(is_glass_type(&wall.wall_type) && wall.split.is_none()));
            obj.insert("split".to_string(), split.unwrap_or(Value::Null));
        }
    }
}

fn run_wall_split(s: &mut Session, p: &Value) -> Result<Value> {
    let id = read_id(p.get("id").ok_or_else(|| bad("wall.split", "`id` (\"w0\") is required"))?)?;
    let doc = s.doc_mut()?;
    let wall_index = doc.arch.walls.iter().position(|w| w.id == id).ok_or_else(|| bad("wall.split", format!("unknown wall id `{id}`")))?;
    if let Some(at) = p.get("at") {
        let reply = split_at(&mut doc.arch, id, wall_index, at, p.get("height"))?;
        doc.touch_arch();
        return Ok(reply);
    }
    let mut wall = doc.arch.walls[wall_index].clone();
    let under = |name: &str| doc.arch.ruling_type(name).filter(|t| t.below.is_some());
    if let Some(t) = under(&wall.wall_type) {
        let says = format!("{id} is a wall of the type `{}`, which has a type below it: change that with `walltype.edit`", t.name);
        return Err(bad("wall.split", says));
    }

    if wall.divider || wall.retaining {
        return Err(bad("wall.split", "split walls must not be divider or retaining walls"));
    }

    match p.get("height") {
        Some(Value::Null) => {
            let thickness = wall.thickness;
            wall.split = None;
            doc.arch.walls[wall_index] = wall;
            doc.touch_arch();
            return Ok(json!({ "wall": id.to_string(), "split": null, "thickness": thickness }));
        }
        Some(v) if v.as_f64().is_some_and(|x| x.is_finite()) => {
            let height = v.as_f64().unwrap_or_default(); // the guard checked it is finite
            let max_span = wall.height;
            if !(height >= 0.1 && height <= max_span - 0.1) {
                return Err(bad("wall.split", format!("`height` must be in [0.1, {}] metres", (max_span - 0.1).max(0.0))));
            }
            cadcraft_arch::shutters::check_split_height(&doc.arch, id, height).map_err(|e| bad("wall.split", e))?;
            wall.split =
                Some(WallSplit { height, upper: "Glass".to_string(), upper_thickness: cadcraft_doc::arch::GLASS_THICKNESS, ..Default::default() });
            if let Some(lower) = p.get("lower").and_then(Value::as_str) {
                if lower.trim().is_empty() {
                    return Err(bad("wall.split", "`lower` cannot be empty"));
                }
            }
            if let Some(upper) = p.get("upper").and_then(Value::as_str) {
                if upper.trim().is_empty() {
                    return Err(bad("wall.split", "`upper` cannot be empty"));
                }
            }
            let lower_name = str_param(p, "lower").unwrap_or(&wall.wall_type).trim().to_string();
            let upper_name = str_param(p, "upper").unwrap_or("Glass").trim().to_string();
            let lower = wall_type_default(&doc.arch, &lower_name).ok_or_else(|| bad("wall.split", format!("unknown wall type `{lower_name}`")))?;
            let upper = wall_type_default(&doc.arch, &upper_name).ok_or_else(|| bad("wall.split", format!("unknown wall type `{upper_name}`")))?;
            let lower_thickness = p.get("lowerThickness").and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(lower.2);
            let upper_thickness = p.get("upperThickness").and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(upper.2);
            if let Some(t) = under(&lower.0) {
                return Err(bad("wall.split", format!("`{}` has a type below it itself and can't be the lower part", t.name)));
            }
            if doc.arch.ruling_type(&lower.0).is_some_and(|t| t.name.eq_ignore_ascii_case(&upper.0)) {
                return Err(bad("wall.split", format!("{id} would be `{}` from bottom to top: give another type for one of its parts", upper.0)));
            }
            let given = |key: &str| p.get(key).and_then(Value::as_f64);
            super::wall_edit::ruled_thickness("wall.split", &doc.arch, &lower.0, given("lowerThickness"), "the lower part")?;
            if let Some(t) = doc.arch.ruling_type(&upper.0)
                && given("upperThickness").is_some_and(|g| (g - t.total()).abs() > 1e-6)
            {
                return Err(bad("wall.split", format!("the upper part is as thick as its type `{}`, {:.3} m", t.name, t.total())));
            }
            if upper_thickness > lower_thickness + 1e-9 {
                return Err(bad("wall.split", "`upperThickness` must be <= lower thickness"));
            }
            let upper_name = upper.0.clone();
            let thickness = lower_thickness;
            // A type of the drawing's own says nothing about where the wall stands.
            wall.exterior = if doc.arch.ruling_type(&lower.0).is_some() { wall.exterior } else { lower.1 };
            wall.wall_type = lower.0;
            wall.thickness = thickness;
            wall.layers = super::wall_layers(wall.exterior);
            if !wall.layers.is_empty() {
                let total: f64 = wall.layers.iter().map(|(_, t)| *t).sum();
                if total > 0.0 && total.is_finite() {
                    let scale = wall.thickness / total;
                    wall.layers = wall.layers.iter().map(|(name, t)| (name.clone(), *t * scale)).collect();
                }
            }
            wall.split = Some(WallSplit { height, upper: upper_name.clone(), upper_thickness, ..Default::default() });
            doc.arch.follow_type(&mut wall);
            doc.arch.walls[wall_index] = wall;
            doc.touch_arch();
            return Ok(json!({
                "wall": id.to_string(),
                "split": { "height": height, "upper": upper_name, "upperThickness": upper_thickness },
                "thickness": thickness,
            }));
        }
        Some(_) => return Err(bad("wall.split", "`height` must be a finite number or null")),
        None => return Err(bad("wall.split", "`height` is required unless null")),
    }
}

/// Smallest length, in metres, either part of a wall may have after a split.
const MIN_PART: f64 = 0.1;

/// Cut wall `id` in two at the point `at` (projected onto its centre line): the wall keeps the
/// part before the point and a new wall, with the same properties, takes the part after it.
/// Openings move to the part that holds their centre; one the point would cut through is refused.
/// With `height` the new part becomes a pony wall of that height. Nothing changes on a refusal.
fn split_at(model: &mut ArchModel, id: ArchId, index: usize, at: &Value, height: Option<&Value>) -> Result<Value> {
    let pt = match at.as_array().map(Vec::as_slice) {
        Some([x, y]) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Vec2::new(x, y),
            _ => return Err(bad("wall.split", "`at` must be two finite numbers")),
        },
        _ => return Err(bad("wall.split", "`at` must be [x, y]")),
    };
    let wall = model.walls.get(index).cloned().ok_or_else(|| bad("wall.split", format!("unknown wall id `{id}`")))?;
    let d = wall.end - wall.start;
    let len = d.len();
    if !(len.is_finite() && len > 2.0 * MIN_PART) {
        return Err(bad("wall.split", "the wall is too short to split"));
    }
    let along = ((pt - wall.start).dot(d) / len).clamp(0.0, len);
    if along < MIN_PART || len - along < MIN_PART {
        return Err(bad("wall.split", format!("the split point must be at least {MIN_PART} m from both ends of the wall")));
    }
    let pony = match height {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_f64() {
            Some(h) if h.is_finite() && h >= 0.1 && h <= wall.height - 0.1 => Some(h),
            Some(h) if h.is_finite() => {
                return Err(bad("wall.split", format!("`height` must be in [0.1, {}] metres", (wall.height - 0.1).max(0.0))));
            }
            _ => return Err(bad("wall.split", "`height` must be a finite number")),
        },
    };
    if let Some(h) = pony {
        cadcraft_arch::shutters::check_split_height(model, id, h).map_err(|e| bad("wall.split", e))?;
    }
    // A split that leaves a shutter past its part's end is refused whole: keep
    // the drawing as it was, so the check below can run on the cut model.
    let backup = model.clone();
    for o in model.openings.iter().filter(|o| o.host == id) {
        let half = o.rough_width.max(o.width) / 2.0;
        if o.offset - half < along && o.offset + half > along {
            return Err(bad("wall.split", "the split point would cut through an opening; click clear of it"));
        }
    }
    let moved: Vec<usize> = model.openings.iter().enumerate().filter(|(_, o)| o.host == id && o.offset > along).map(|(i, _)| i).collect();
    let split_pt = wall.start.lerp(wall.end, along / len);
    let (first_edits, second_edits) = cadcraft_doc::arch::frame_edits::split(wall.framing.as_ref().map_or(Vec::new(), |f| f.edits.clone()), along);
    let mut second = wall.clone();
    second.start = split_pt;
    second.join_start = cadcraft_doc::arch::JoinKind::Butt;
    if let Some(f) = second.framing.as_mut() {
        f.edits = second_edits;
    }
    if let (Some(_), Some(t)) = (pony, model.ruling_type(&wall.wall_type).filter(|t| t.below.is_some())) {
        return Err(bad("wall.split", format!("the type `{}` has a type below it already: cut the wall without `height`", t.name)));
    }
    if let Some(h) = pony {
        let upper_thickness = cadcraft_doc::arch::GLASS_THICKNESS.min(wall.thickness);
        second.split = Some(WallSplit { height: h, upper: "Glass".to_string(), upper_thickness, ..Default::default() });
    }
    let second_id = model.push_wall(second);
    // The second half keeps the status the wall reads as, before the new-object rule looks at
    // it: a marked drawing gives an unmarked wall's half `existing`, not `new`, and an
    // unmarked drawing stays unmarked (effective_status is None there).
    if let Some(status) = model.effective_status("wall", id) {
        model.set_status("wall", second_id, Some(status));
    }
    if let Some(first) = model.walls.get_mut(index) {
        first.end = split_pt;
        first.join_end = cadcraft_doc::arch::JoinKind::Butt;
        if let Some(f) = first.framing.as_mut() {
            f.edits = first_edits;
        }
    }
    for i in moved {
        if let Some(o) = model.openings.get_mut(i) {
            o.host = second_id;
            o.offset -= along;
        }
    }
    for wall_id in [id, second_id] {
        if let Err(e) = cadcraft_arch::shutters::check_shutters_on_wall(model, wall_id)
            .and_then(|()| cadcraft_arch::window_box::check_boxes_on_wall(model, wall_id))
        {
            *model = backup;
            return Err(bad("wall.split", e));
        }
    }
    // Drop framing edits that reference openings no longer hosted by the wall.
    if let Some(f) = model.walls.get_mut(index).and_then(|w| w.framing.as_mut()) {
        f.edits.retain(|edit| {
            let mut keep = true;
            cadcraft_doc::arch::frame_edits::each_place(edit, |p| {
                if let cadcraft_doc::arch::frame_edits::EditPlace::Opening { opening, .. } = p {
                    if let Some(o) = model.openings.iter().find(|o| o.id == opening) {
                        if o.host != id {
                            keep = false;
                        }
                    }
                }
            });
            keep
        });
    }
    if let Some(f) = model.walls.iter_mut().find(|w| w.id == second_id).and_then(|w| w.framing.as_mut()) {
        f.edits.retain(|edit| {
            let mut keep = true;
            cadcraft_doc::arch::frame_edits::each_place(edit, |p| {
                if let cadcraft_doc::arch::frame_edits::EditPlace::Opening { opening, .. } = p {
                    if let Some(o) = model.openings.iter().find(|o| o.id == opening) {
                        if o.host != second_id {
                            keep = false;
                        }
                    }
                }
            });
            keep
        });
    }
    Ok(json!({
        "wall": id.to_string(),
        "newWall": second_id.to_string(),
        "split": pony.map(|h| json!({ "height": h, "upper": "Glass" })),
        "at": [split_pt.x, split_pt.y],
    }))
}

/// How far from a wall's centre line, beyond half its thickness, a click still counts as on it.
const REACH: f64 = 0.3;

/// Interactive Split Wall: a click on a wall (or anywhere, with one wall selected) picks the
/// split point; the `Height` keyword makes the part after it a pony wall; Enter splits.
#[derive(Default)]
pub struct SplitWallM {
    /// The wall and split point of the last click.
    target: Option<(ArchId, Vec2)>,
    /// Pony-wall height of the part after the split.
    height: Option<f64>,
    /// Waiting for the typed height.
    asking_height: bool,
}

impl SplitWallM {
    /// The wall a click at `pt` is on: the one selected wall, else the nearest within reach.
    fn wall_at(s: &Session, pt: Vec2) -> Option<ArchId> {
        let model = &s.doc().ok()?.arch;
        let sel = s.selection();
        let selected: Vec<ArchId> = model.walls.iter().filter(|w| sel.contains(&cadcraft_doc::arch::arch_handle(w.id))).map(|w| w.id).collect();
        if let [one] = selected.as_slice() {
            return Some(*one);
        }
        model
            .walls
            .iter()
            .filter_map(|w| {
                let d = w.end - w.start;
                let l2 = d.dot(d);
                let t = if l2 > 0.0 { ((pt - w.start).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let dist = pt.dist(w.start.lerp(w.end, t));
                (dist <= w.thickness / 2.0 + REACH).then_some((w.id, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

impl Interactive for SplitWallM {
    fn name(&self) -> &'static str {
        "wall.split"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.asking_height {
            return Prompt::new("Specify the height of the pony wall after the split (metres):", Accept::NUMBER);
        }
        if self.target.is_some() {
            Prompt::new("Press Enter to split the wall here, or click another point [Height]:", Accept::POINT).kw(&["Height"])
        } else {
            Prompt::new("Specify the split point on a wall [Height]:", Accept::POINT).kw(&["Height"])
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.asking_height {
            let text = match i {
                Input::Cancel => return Ok(Step::Cancel),
                Input::Text(t) => t,
                Input::Enter => {
                    self.asking_height = false;
                    return Ok(Step::Continue);
                }
                _ => return Ok(Step::Continue),
            };
            return match crate::cmd::machines::number(&text).filter(|h| h.is_finite() && *h > 0.0) {
                Some(h) => {
                    self.height = Some(h);
                    self.asking_height = false;
                    Ok(Step::Continue)
                }
                None => {
                    s.echo("The height must be a positive number of metres.");
                    return Ok(Step::Continue);
                }
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Keyword(k) | Input::Text(k) if matches!(k.trim().to_ascii_lowercase().as_str(), "h" | "height") => {
                self.asking_height = true;
                Ok(Step::Continue)
            }
            Input::Point(pt) => {
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                match Self::wall_at(s, pt) {
                    Some(id) => {
                        self.target = Some((id, pt));
                        return Ok(Step::Continue);
                    }
                    None => {
                        s.echo("There is no wall at that point; click on a wall.");
                        return Ok(Step::Continue);
                    }
                }
            }
            Input::Enter => {
                let Some((id, pt)) = self.target else {
                    s.echo("Click the point on a wall where it is to be split.");
                    return Ok(Step::Continue);
                };
                let mut params = json!({ "id": id.to_string(), "at": [pt.x, pt.y] });
                if let (Some(h), Some(o)) = (self.height, params.as_object_mut()) {
                    o.insert("height".into(), json!(h));
                }
                match s.execute("wall.split", &params) {
                    Ok(_) => Ok(Step::Done),
                    Err(EngineError::BadParams { msg, .. }) => {
                        s.echo(msg.to_string());
                        Ok(Step::Continue)
                    }
                    Err(e) => {
                        s.echo(format!("{:?}", e));
                        Ok(Step::Continue)
                    }
                }
            }
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::{Level, arch::Wall};
    use serde_json::json;

    fn new_session_with_level() -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { name: "ground".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        s
    }

    #[test]
    fn glass_type_defaults() {
        let mut s = new_session_with_level();
        let r = s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Glass");
        assert_eq!(wall.thickness, cadcraft_doc::arch::GLASS_THICKNESS);
        assert_eq!(wall.height, cadcraft_doc::arch::GLASS_WALL_HEIGHT);
        assert_eq!(r["walls"][0]["id"], "w0");
    }

    #[test]
    fn explicit_glass_thickness_and_height_kept() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass", "thickness": 0.015, "height": 3.0})).unwrap();
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Glass");
        assert_eq!(wall.thickness, 0.015);
        assert_eq!(wall.height, 3.0);
    }

    #[test]
    fn unknown_type_still_refused() {
        let mut s = new_session_with_level();
        let r = s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glasss"}));
        assert!(r.is_err());
    }

    #[test]
    fn split_glass_with_an_interior_base() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let res = s.execute("wall.split", &json!({"id": "w0", "height": 1.07, "lower": "Interior", "upper": "Glass"})).unwrap();
        assert_eq!(res["split"]["upper"], "Glass");
        assert_eq!(res["split"]["height"], 1.07);
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Interior");
        assert!(!wall.exterior);
        assert_eq!(wall.split.as_ref().unwrap().upper, "Glass");
    }

    #[test]
    fn remove_split() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upper": "Glass"})).unwrap();
        let res = s.execute("wall.split", &json!({"id": "w0", "height": null})).unwrap();
        assert_eq!(res["split"], Value::Null);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_refusals_leave_nothing() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        for bad in [
            json!({"id": "w0", "height": 100.0}),
            json!({"id": "w0", "height": 0.05}),
            json!({"id": "w0", "height": 1.0, "upperThickness": 2.0}),
            json!({"id": "oops", "height": 1.0}),
        ] {
            assert!(s.execute("wall.split", &bad).is_err(), "accepted {bad}");
        }
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_is_one_undo_step() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upper": "Glass"})).unwrap();
        let after = s.doc().unwrap().arch_revision;
        assert!(after > before, "split should mutate the drawing once");
    }

    #[test]
    fn inspect_walls_rows_glass_and_split() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": "Interior", "upper": "Glass"})).unwrap();
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        let walls = v["walls"].as_array().unwrap();
        let w0 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w0")).expect("w0 row");
        assert_eq!(w0.get("glass").and_then(Value::as_bool), Some(false));
        assert_eq!(w0["split"]["upper"], "Glass");
    }

    #[test]
    fn glass_pony_wall_before_2x4_does_not_break_inspect() {
        let mut s = new_session_with_level();
        // Glass pony wall first (the phase-18 showcase scenario)
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        // Then a 2x4 wall
        s.execute("wall", &json!({"points": [[0.0, 1.0], [2.0, 1.0]], "thickness": 0.2})).unwrap();
        // Split the 2x4 wall (w1)
        s.execute("wall.split", &json!({"id": "w1", "height": 1.0, "upper": "Glass"})).unwrap();
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        let walls = v["walls"].as_array().unwrap();
        // Glass pony wall: glass=true, no split
        let w0 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w0")).expect("w0 row");
        assert_eq!(w0.get("glass").and_then(Value::as_bool), Some(true));
        assert_eq!(w0.get("split"), Some(&Value::Null));
        // 2x4 wall: glass=false, has split
        let w1 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w1")).expect("w1 row");
        assert_eq!(w1.get("glass").and_then(Value::as_bool), Some(false));
        assert_eq!(w1["split"]["upper"], "Glass");
    }

    #[test]
    fn inspect_multiple_walls_mixed_states() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        s.execute("wall", &json!({"points": [[0.0, 1.0], [2.0, 1.0]], "type": "Interior"})).unwrap();
        s.execute("wall", &json!({"points": [[0.0, 2.0], [2.0, 2.0]], "type": "Exterior"})).unwrap();
        // Split only the interior wall
        s.execute("wall.split", &json!({"id": "w1", "height": 1.0, "upper": "Glass"})).unwrap();
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        let walls = v["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 3);
        let w0 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w0")).expect("w0");
        let w1 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w1")).expect("w1");
        let w2 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w2")).expect("w2");
        assert_eq!(w0.get("glass").and_then(Value::as_bool), Some(true));
        assert_eq!(w0.get("split"), Some(&Value::Null));
        assert_eq!(w1.get("glass").and_then(Value::as_bool), Some(false));
        assert_eq!(w1["split"]["upper"], "Glass");
        assert_eq!(w2.get("glass").and_then(Value::as_bool), Some(false));
        assert_eq!(w2.get("split"), Some(&Value::Null));
    }

    #[test]
    fn split_upper_thickness_appears_in_inspect() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upper": "Glass", "upperThickness": 0.015})).unwrap();
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        let walls = v["walls"].as_array().unwrap();
        let w0 = walls.iter().find(|w| w.get("id").and_then(Value::as_str) == Some("w0")).expect("w0 row");
        assert_eq!(w0["split"]["upperThickness"], 0.015);
        assert_eq!(w0["split"]["height"], 1.0);
    }

    #[test]
    fn inspect_empty_model_returns_empty_walls() {
        let mut s = new_session_with_level();
        let v = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        let walls = v["walls"].as_array().unwrap();
        assert!(walls.is_empty());
    }

    #[test]
    fn split_glass_wall_upper_defaults_to_glass() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        let res = s.execute("wall.split", &json!({"id": "w0", "height": 1.0})).unwrap();
        assert_eq!(res["split"]["upper"], "Glass");
        assert_eq!(res["split"]["height"], 1.0);
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Glass");
        assert_eq!(wall.split.as_ref().unwrap().upper, "Glass");
        assert_eq!(wall.split.as_ref().unwrap().upper_thickness, cadcraft_doc::arch::GLASS_THICKNESS);
    }

    #[test]
    fn split_height_nan_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        // JSON has no NaN; a non-numeric height is refused instead
        let r = s.execute("wall.split", &json!({"id": "w0", "height": "nan"}));
        assert!(r.is_err(), "non-numeric height should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_height_infinity_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        // JSON has no Infinity; a non-numeric height is refused instead
        let r = s.execute("wall.split", &json!({"id": "w0", "height": "inf"}));
        assert!(r.is_err(), "non-numeric height should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_unknown_lower_type_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": "Bogus"}));
        assert!(r.is_err(), "unknown lower type should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_unknown_upper_type_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upper": "Bogus"}));
        assert!(r.is_err(), "unknown upper type should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_empty_lower_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": ""}));
        assert!(r.is_err(), "empty lower should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_empty_upper_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let before = s.doc().unwrap().arch_revision;
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upper": ""}));
        assert!(r.is_err(), "empty upper should be refused");
        assert_eq!(s.doc().unwrap().arch_revision, before);
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_divider_wall_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "divider": true})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0}));
        assert!(r.is_err(), "split on divider wall should be refused");
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_retaining_wall_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "retaining": true})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0}));
        assert!(r.is_err(), "split on retaining wall should be refused");
        assert!(s.doc().unwrap().arch.walls[0].split.is_none());
    }

    #[test]
    fn split_height_at_min_boundary_accepted() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior", "height": 2.7})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 0.1}));
        assert!(r.is_ok(), "height at min boundary (0.1) should be accepted");
        let res = r.unwrap();
        assert_eq!(res["split"]["height"], 0.1);
    }

    #[test]
    fn split_height_at_max_boundary_accepted() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior", "height": 2.7})).unwrap();
        // max = height - 0.1 = 2.6
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 2.6}));
        assert!(r.is_ok(), "height at max boundary (2.6) should be accepted");
        let res = r.unwrap();
        assert_eq!(res["split"]["height"], 2.6);
    }

    #[test]
    fn split_height_just_below_min_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior", "height": 2.7})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 0.09}));
        assert!(r.is_err(), "height below min boundary should be refused");
    }

    #[test]
    fn split_height_just_above_max_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior", "height": 2.7})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 2.61}));
        assert!(r.is_err(), "height above max boundary should be refused");
    }

    #[test]
    fn split_with_top_level_uses_span_for_range() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        // Wall spanning both levels: height = 2.7 + 2.4 = 5.1
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]], "level": "Lower", "topLevel": "Upper", "type": "Interior"})).unwrap();
        // Split at 4.0 should be valid (within [0.1, 5.0])
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 4.0}));
        assert!(r.is_ok(), "split at 4.0 within span should be accepted");
        let res = r.unwrap();
        assert_eq!(res["split"]["height"], 4.0);
        // Split at 5.5 should be refused (above span - 0.1 = 5.0)
        let r2 = s.execute("wall.split", &json!({"id": "w0", "height": 5.5}));
        assert!(r2.is_err(), "split at 5.5 above span should be refused");
    }

    #[test]
    fn split_missing_id_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let r = s.execute("wall.split", &json!({"height": 1.0}));
        assert!(r.is_err(), "missing id should be refused");
    }

    #[test]
    fn split_null_id_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let r = s.execute("wall.split", &json!({"id": null, "height": 1.0}));
        assert!(r.is_err(), "null id should be refused");
    }

    #[test]
    fn split_non_numeric_height_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": "one"}));
        assert!(r.is_err(), "non-numeric height should be refused");
    }

    #[test]
    fn split_upper_thickness_nan_ignored() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        // NaN upperThickness is ignored (falls back to default)
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "upperThickness": f64::NAN}));
        assert!(r.is_ok(), "NaN upperThickness should be ignored");
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.split.as_ref().unwrap().upper_thickness, cadcraft_doc::arch::GLASS_THICKNESS);
    }

    #[test]
    fn split_lower_thickness_nan_ignored() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        // NaN lowerThickness is ignored (falls back to default)
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lowerThickness": f64::NAN}));
        assert!(r.is_ok(), "NaN lowerThickness should be ignored");
    }

    #[test]
    fn split_upper_thickness_equal_to_lower_accepted() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        // upperThickness == lowerThickness should be accepted (not >)
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lowerThickness": 0.1, "upperThickness": 0.1}));
        assert!(r.is_ok(), "upperThickness equal to lower should be accepted");
    }

    #[test]
    fn split_upper_thickness_slightly_greater_than_lower_refused() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        // upperThickness > lowerThickness + 1e-9 should be refused
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lowerThickness": 0.1, "upperThickness": 0.100000002}));
        assert!(r.is_err(), "upperThickness slightly greater than lower should be refused");
    }

    #[test]
    fn split_with_model_wall_type() {
        let mut s = new_session_with_level();
        // Add a custom wall type to the model
        {
            let d = s.doc_mut().unwrap();
            d.arch.types.push(cadcraft_doc::arch::WallType {
                name: "Custom".into(),
                layers: vec![cadcraft_doc::arch::WallLayer {
                    name: "custom".into(),
                    thickness: 0.15,
                    material: "custom".into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            d.touch_arch();
        }
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Custom"})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": "Custom"})).unwrap();
        assert_eq!(r["wall"], "w0");
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Custom");
    }

    #[test]
    fn split_glass_lower_type() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Glass"})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": "Glass", "upper": "Glass"})).unwrap();
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Glass");
        assert_eq!(wall.thickness, cadcraft_doc::arch::GLASS_THICKNESS);
        assert_eq!(wall.split.as_ref().unwrap().upper, "Glass");
        assert_eq!(wall.split.as_ref().unwrap().height, 1.0);
    }

    #[test]
    fn split_with_explicit_lower_and_upper_thickness() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lowerThickness": 0.15, "upperThickness": 0.012})).unwrap();
        assert_eq!(r["thickness"], 0.15);
        assert_eq!(r["split"]["upperThickness"], 0.012);
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.thickness, 0.15);
        assert_eq!(wall.split.as_ref().unwrap().upper_thickness, 0.012);
    }

    #[test]
    fn split_rebuilds_layers_for_lower_type() {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "type": "Interior"})).unwrap();
        // Split with exterior lower type - layers should change
        let r = s.execute("wall.split", &json!({"id": "w0", "height": 1.0, "lower": "Exterior"})).unwrap();
        let wall = &s.doc().unwrap().arch.walls[0];
        assert_eq!(wall.wall_type, "Exterior");
        assert!(wall.exterior);
        // Exterior has 4 layers (siding, sheathing, stud, drywall)
        assert_eq!(wall.layers.len(), 4);
    }

    fn interior(s: &mut Session, pts: [[f64; 2]; 2]) {
        s.execute("wall", &json!({"points": pts, "type": "Interior"})).unwrap();
    }

    #[test]
    fn split_wall_tool_splits_at_the_clicked_point() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        s.start("wall.split").unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.05))).unwrap();
        s.input(Input::Enter).unwrap();
        let walls = &s.doc().unwrap().arch.walls;
        assert_eq!(walls.len(), 2);
        assert!((walls[0].end.x - 4.0).abs() < 1e-9 && (walls[1].start.x - 4.0).abs() < 1e-9);
        assert!(walls[1].split.is_none());
    }

    #[test]
    fn split_wall_tool_height_makes_a_pony_wall() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        s.start("wall.split").unwrap();
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("1.0".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let walls = &s.doc().unwrap().arch.walls;
        assert_eq!(walls.len(), 2);
        assert!(walls[0].split.is_none());
        assert_eq!(walls[1].split.as_ref().map(|p| p.height), Some(1.0));
    }

    #[test]
    fn split_wall_tool_uses_the_selected_wall() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        interior(&mut s, [[0.0, 5.0], [10.0, 5.0]]);
        s.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(1))]);
        s.start("wall.split").unwrap();
        // far from any wall: the selected wall is taken anyway
        s.input(Input::Point(Vec2::new(3.0, 2.5))).unwrap();
        s.input(Input::Enter).unwrap();
        let walls = &s.doc().unwrap().arch.walls;
        assert_eq!(walls.len(), 3);
        assert!((walls[0].end.x - 10.0).abs() < 1e-9);
        assert!((walls[1].end.x - 3.0).abs() < 1e-9);
    }

    /// Clicking far from any wall (outside reach) re-prompts instead of dead-ending.
    /// The tool is still running, and a subsequent valid click + Enter completes the split.
    #[test]
    fn split_wall_tool_reprompts_on_no_wall_click() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        s.start("wall.split").unwrap();
        assert!(s.running.is_some(), "tool should be running after start");

        // Click far from the wall: no wall within reach
        s.input(Input::Point(Vec2::new(100.0, 50.0))).unwrap();
        assert!(s.running.is_some(), "tool should still be running after a failed click");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1, "no change from a failed click");

        // Now click a valid point and finish
        s.input(Input::Point(Vec2::new(5.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "tool should be done after a valid split");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2, "wall should be split");
    }

    /// A wall too short to split is refused; the tool re-prompts and Escape leaves nothing behind.
    #[test]
    fn split_wall_tool_reprompts_on_split_refusal() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        // A 0.2 m wall: 2 * MIN_PART = 0.2, and the check is len > 0.2, so it is too short.
        s.execute("wall", &json!({"points": [[0.0, 0.0], [0.2, 0.0]], "type": "Interior"})).unwrap();
        s.start("wall.split").unwrap();
        assert!(s.running.is_some(), "tool should be running after start");

        // Click at the midpoint and Enter: the split is refused (wall too short)
        s.input(Input::Point(Vec2::new(0.1, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_some(), "tool should still be running after a refusal; it re-prompts");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1, "no change from a refused split");

        // Escape leaves nothing behind
        s.input(Input::Cancel).unwrap();
        assert!(s.running.is_none(), "tool should be cancelled");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1, "wall unchanged after escape");
    }

    /// Invalid height input (negative, zero, non-numeric) re-prompts instead of dead-ending.
    /// A valid height after invalid attempts still completes the split.
    #[test]
    fn split_wall_tool_reprompts_on_invalid_height() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        s.start("wall.split").unwrap();

        // Click a valid point
        s.input(Input::Point(Vec2::new(5.0, 0.0))).unwrap();
        assert!(s.running.is_some());

        // Try Height with a negative number
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("-5.0".into())).unwrap();
        assert!(s.running.is_some(), "tool should still be running after an invalid height");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1, "no change from an invalid height");

        // Try Height again with zero
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("0".into())).unwrap();
        assert!(s.running.is_some(), "tool should still be running after a zero height");

        // Try Height with a non-numeric value
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("abc".into())).unwrap();
        assert!(s.running.is_some(), "tool should still be running after a non-numeric height");

        // Now try a valid height and finish
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("1.0".into())).unwrap();
        assert!(s.running.is_some());
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "tool should be done");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2, "wall split with valid height");
        assert_eq!(s.doc().unwrap().arch.walls[1].split.as_ref().map(|p| p.height), Some(1.0));
    }

    /// Splitting a wall divides its framing edits: each half gets the edits that belong to it,
    /// and the second half's edits are shifted by the split point. Edits referencing openings
    /// are kept only by the wall that hosts the opening.
    #[test]
    fn a_split_wall_gives_each_half_its_changes() {
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        // Add openings to test filtering
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.0, "sill": 0.5})).expect("window 1");
        s.execute("window", &json!({"wall": "w0", "offset": 8.0, "width": 1.0, "height": 1.0, "sill": 0.5})).expect("window 2");

        {
            let d = s.doc_mut().expect("doc");
            let wall = d.arch.walls.get_mut(0).expect("w0");
            if wall.framing.is_none() {
                wall.framing = Some(Box::new(cadcraft_doc::arch::WallFraming::default()));
            }
            // Edit on opening 0 (hosted by w0 initially, stays with first half if offset < 5)
            wall.framing.as_mut().expect("framing").edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Remove {
                on: cadcraft_doc::arch::frame_edits::PieceRef {
                    role: "stud".into(),
                    place: cadcraft_doc::arch::frame_edits::EditPlace::Opening {
                        opening: ArchId(0),
                        side: cadcraft_doc::arch::frame_edits::EditSide::Left,
                    },
                    nth: 0,
                },
            });
            // Edit on opening 1 (hosted by w0 initially, moves to second half if offset > 5)
            wall.framing.as_mut().expect("framing").edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Add {
                id: 1,
                role: "stud".into(),
                at: cadcraft_doc::arch::frame_edits::EditPlace::Opening {
                    opening: ArchId(1),
                    side: cadcraft_doc::arch::frame_edits::EditSide::Right,
                },
                size: None,
            });
            // Edit along wall (first half)
            wall.framing.as_mut().expect("framing").edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Remove {
                on: cadcraft_doc::arch::frame_edits::PieceRef {
                    role: "stud".into(),
                    place: cadcraft_doc::arch::frame_edits::EditPlace::Along(2.0),
                    nth: 0,
                },
            });
            // Edit along wall (second half)
            wall.framing.as_mut().expect("framing").edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Add {
                id: 2,
                role: "stud".into(),
                at: cadcraft_doc::arch::frame_edits::EditPlace::Along(7.0),
                size: None,
            });
        }
        s.execute("wall.split", &json!({"id": "w0", "at": [5.0, 0.0]})).expect("split");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.walls.len(), 2);
        let first = d.arch.walls.get(0).expect("w0");
        let second = d.arch.walls.get(1).expect("w1");

        let opening_ids = |w: &cadcraft_doc::arch::Wall| {
            let mut ids = Vec::new();
            if let Some(f) = w.framing.as_ref() {
                for edit in &f.edits {
                    cadcraft_doc::arch::frame_edits::each_place(edit, |p| {
                        if let cadcraft_doc::arch::frame_edits::EditPlace::Opening { opening, .. } = p {
                            ids.push(opening.0);
                        }
                    });
                }
            }
            ids
        };

        // First half should keep: Edit on Opening 0 (hosted by w0), Edit Along 2.0.
        // It should drop: Edit on Opening 1 (hosted by w1 now), Edit Along 7.0.
        assert_eq!(first.framing.as_ref().expect("framing").edits.len(), 2);
        assert_eq!(opening_ids(first), vec![0], "the first half keeps only its own opening");

        // Second half should keep: Edit on Opening 1 (hosted by w1), Edit Along 7.0 (shifted).
        // It should drop: Edit on Opening 0 (hosted by w0), Edit Along 2.0.
        assert_eq!(second.framing.as_ref().expect("framing").edits.len(), 2);
        assert_eq!(opening_ids(second), vec![1], "the second half keeps only its own opening");

        // Verify the second half's along edit is shifted
        let has_shifted_add = second.framing.as_ref().expect("framing").edits.iter().any(|e| {
            if let cadcraft_doc::arch::frame_edits::MemberEdit::Add { at, .. } = e {
                *at == cadcraft_doc::arch::frame_edits::EditPlace::Along(2.0) // 7.0 - 5.0
            } else {
                false
            }
        });
        assert!(has_shifted_add, "second wall should have shifted along edit");
    }

    /// Pressing Escape from the start of the tool (no clicks, no changes) leaves the drawing
    /// untouched and ends the tool.
    #[test]
    fn split_wall_tool_esc_cleans_up() {
        use crate::prompt::Input;
        let mut s = new_session_with_level();
        interior(&mut s, [[0.0, 0.0], [10.0, 0.0]]);
        let before = s.doc().unwrap().arch.walls.len();
        let before_rev = s.doc().unwrap().arch_revision;

        s.start("wall.split").unwrap();
        assert!(s.running.is_some(), "tool should be running after start");

        // Immediate Escape
        s.input(Input::Cancel).unwrap();
        assert!(s.running.is_none(), "tool should be cancelled by Escape");
        assert_eq!(s.doc().unwrap().arch.walls.len(), before, "wall count unchanged");
        assert_eq!(s.doc().unwrap().arch_revision, before_rev, "no revision bump");
    }
}
