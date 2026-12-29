//! Drawings of the frame of the house: `framing.plan` opens the framing plan of a level or of the roofs,
//! `framing.walls` draws the frame of single walls, and `view.edit` changes what a view shows.

use cadcraft_arch::frame::{HouseFrame, settings, unframed};
use cadcraft_arch::plan::framing::FrameParts;
use cadcraft_arch3d::views::framing::no_frame;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{
    ArchId, ArchModel, ArchView, FRAMING_PLAN, MAX_PLAN_VIEWS, MAX_VIEWS, PlanKind, PlanView, ROOF_FRAMING_PLAN, Side, ViewKind, Wall,
    ceiling_framing_plan, template_plan_views, view_label, wall_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::level_ref::given_level;
use super::trim::{Pick, targets};
use super::views::{common, create, present, run_elevation};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const PLAN: &str = "framing.plan";
const CEILINGS: &str = "framing.ceilings";
const ROOFS: &str = "framing.roofs";
const WALLS: &str = "framing.walls";
const EDIT: &str = "view.edit";
/// The space round the drawings of walls, and how far a row of them goes on (m).
const GAP: f64 = 3.0;
const ROW: f64 = 40.0;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(PLAN, "Framing Plan", run_plan).menu(&["Architecture", "Views and Sheets", "Plan Views", "Framing Plan"]),
        CommandSpec::new(CEILINGS, "Ceiling Framing Plan", |s, p| open_plan(s, CEILINGS, p, Of::Ceiling)).menu(&[
            "Architecture",
            "Views and Sheets",
            "Plan Views",
            "Ceiling Framing Plan",
        ]),
        CommandSpec::new(ROOFS, "Roof Framing Plan", |s, p| open_plan(s, ROOFS, p, Of::Roof)).menu(&[
            "Architecture",
            "Views and Sheets",
            "Plan Views",
            "Roof Framing Plan",
        ]),
        CommandSpec::new(WALLS, "Wall Framing Drawings", run_walls)
            .menu(&["Architecture", "Walls", "Wall Framing Drawings"])
            .interactive(|_| Ok(Box::new(WallsM))),
        CommandSpec::new(EDIT, "Edit View", run_edit).menu(&["Architecture", "Views and Sheets", "Edit View"]),
    ]
}

fn flag(cmd: &str, p: &Value, key: &str) -> Result<bool> {
    present(p, key).map_or(Ok(false), |v| v.as_bool().ok_or_else(|| bad(cmd, format!("`{key}` must be true or false"))))
}

/// What a framing plan is of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    /// The walls and the floor of a level.
    Floor,
    /// The joists over its ceilings.
    Ceiling,
    /// The roofs of it, or of every level.
    Roof,
}

/// The framing plan of `level`: one the drawing has, else a new one from the template.
fn framing_view(model: &ArchModel, level: Option<u32>, of: Of) -> Option<(PlanView, bool)> {
    let shows = |v: &&PlanView| {
        let parts = FrameParts::of_view(v);
        let is = match of {
            Of::Floor => parts.floors || parts.walls,
            Of::Ceiling => parts.ceilings,
            Of::Roof => parts.roofs,
        };
        v.kind == PlanKind::Framing && v.level == level && is
    };
    if let Some(v) = model.plan_views.iter().find(shows) {
        return Some((v.clone(), false));
    }
    let named = |name: &str| template_plan_views().into_iter().find(|v| v.name == name);
    let mut view = match of {
        Of::Floor => named(FRAMING_PLAN)?,
        Of::Ceiling => ceiling_framing_plan(),
        Of::Roof => named(ROOF_FRAMING_PLAN)?,
    };
    let template = view.name.clone();
    let base = level.and_then(|l| model.level(l)).map_or_else(|| template.to_string(), |l| format!("{} {template}", l.name.trim()));
    view.name = (1..=MAX_PLAN_VIEWS + 1)
        .map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") })
        .find(|name| !model.plan_views.iter().any(|v| v.name.trim().eq_ignore_ascii_case(name.trim())))?;
    view.layers.name.clone_from(&view.name);
    view.level = level;
    Some((view, true))
}

fn run_plan(s: &mut Session, p: &Value) -> Result<Value> {
    let of = match (flag(PLAN, p, "roof")?, flag(PLAN, p, "ceiling")?) {
        (true, true) => return Err(bad(PLAN, "give `roof` or `ceiling`, not both: each is a plan of its own")),
        (true, _) => Of::Roof,
        (_, true) => Of::Ceiling,
        _ => Of::Floor,
    };
    open_plan(s, PLAN, p, of)
}

/// Opens the framing plan `of` a level, for the command `cmd`.
fn open_plan(s: &mut Session, cmd: &str, p: &Value, of: Of) -> Result<Value> {
    let model = &s.doc()?.arch;
    let roof = of == Of::Roof;
    let level = match given_level(cmd, "level", model, p)? {
        Some(l) => Some(l),
        None if roof => None,
        None => Some(model.plan_level.unwrap_or(0)).filter(|l| model.level(*l).is_some()),
    };
    if let Some(l) = level.and_then(|l| model.level(l)).filter(|l| roof && !model.roofs.iter().any(|r| r.level == l.index)) {
        return Err(bad(cmd, format!("no roof belongs to {}: leave out `level` for the roofs of the whole house", l.name.trim())));
    }
    if let Some(l) = level.and_then(|l| model.level(l)).filter(|l| of == Of::Ceiling && !model.roofs.iter().any(|r| r.level == l.index)) {
        return Err(bad(cmd, format!("no roof belongs to {}: the joists of the floor over it carry its ceilings", l.name.trim())));
    }
    let (view, new) = framing_view(model, level, of).ok_or_else(|| bad(cmd, "no name is left for the plan"))?;
    if new {
        if model.plan_views.len() >= MAX_PLAN_VIEWS {
            return Err(bad(cmd, format!("a drawing holds at most {MAX_PLAN_VIEWS} plan views")));
        }
        cadcraft_doc::arch::validate_plan_view(&view, model.levels.len()).map_err(|e| bad(cmd, e))?;
        s.doc_mut()?.arch.plan_views.push(view.clone());
    }
    let mut out = super::planview::open_plan_view(s, &view.name)?;
    if settings(&s.doc()?.arch).is_none() {
        out["note"] = json!("The house has no frame yet: Framing gives it one.");
    }
    Ok(out)
}

/// The way one looks at the frame of `w`: from outside at an outside wall, else with its start on the left.
fn look_at(model: &ArchModel, w: &Wall) -> [f64; 2] {
    let left = (w.end - w.start).normalized().perp();
    let from_left = w.exterior && cadcraft_arch::outer_side::outer_side(model, w) == Side::Left;
    let look = if from_left { -left } else { left };
    // No 1e-16 left over from the direction of the wall.
    [look.x, look.y].map(|c| if c.abs() < 1e-12 { 0.0 } else { c })
}

/// `elevation {wall, framing: true}`: the drawing of the frame of one wall.
pub(super) fn run_wall_elevation(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "elevation";
    if !flag(CMD, p, "framing")? {
        return Err(bad(CMD, "`wall` alone is for the drawing of its frame: add `framing: true`. For the finished wall name its `room` too"));
    }
    if present(p, "side").is_some() || present(p, "scope").is_some() {
        return Err(bad(CMD, "`side` and `scope` cannot be given with a `wall`; `look` chooses the side one looks from"));
    }
    let model = &s.doc()?.arch;
    let label = present(p, "wall").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`wall` must be a wall label such as \"w5\""))?;
    let wall = super::views::label_id(label, 'w').and_then(|id| model.wall(id)).ok_or_else(|| bad(CMD, format!("`wall`: no wall `{label}`")))?;
    let house = HouseFrame::make(model, None);
    if house.wall(wall.id).is_none_or(|m| m.is_empty()) {
        return Err(bad(CMD, no_frame(model, &house, wall)));
    }
    let along = (wall.end - wall.start).normalized();
    let look = match present(p, "look") {
        None => look_at(model, wall),
        Some(v) => {
            let l = super::views::pair(CMD, "look", v)?;
            let across = along.perp().dot(Vec2::new(l[0], l[1]));
            if !across.is_finite() || across.abs() < 1e-9 {
                return Err(bad(CMD, "`look` runs along the wall; it must point at one of its faces"));
            }
            let n = along.perp() * across.signum();
            [n.x, n.y]
        }
    };
    let mut v = ArchView {
        name: format!("Wall {} Framing", wall_label(wall.id)),
        look,
        insert: [0.0, -15.0 * (model.views.len() as f64 + 1.0)],
        dimensions: true,
        wall: Some(wall.id),
        level: Some(wall.base_level),
        ..Default::default()
    };
    common(CMD, p, &mut v)?;
    create(s, CMD, v)
}

/// The drawings of the frames of single walls, in rows under everything the drawing has.
fn run_walls(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    if ["ids", "id"].iter().all(|k| present(p, k).is_none()) {
        return Err(bad(WALLS, "`ids` is missing: a list such as [\"w0\"], or \"all\""));
    }
    let house = HouseFrame::make(model, None);
    let framed = |id: ArchId| house.wall(id).is_some_and(|m| !m.is_empty());
    let all = || model.walls.iter().map(|w| w.id).filter(|id| framed(*id)).collect();
    let (ids, _) = targets(WALLS, p, "ids", 'w', all, |id| model.wall(id).is_some())?;
    if let Some(w) = ids.iter().filter(|id| !framed(**id)).find_map(|id| model.wall(*id)) {
        return Err(bad(WALLS, no_frame(model, &house, w)));
    }
    if ids.is_empty() {
        return Err(bad(
            WALLS,
            if settings(model).is_none() { "the house has no frame: `framing {enabled: true}` gives it one" } else { "no wall has a frame" },
        ));
    }
    let drawn = |id: &ArchId| model.views.iter().any(|v| v.framed_wall() == Some(*id));
    let (kept, new): (Vec<ArchId>, Vec<ArchId>) = ids.into_iter().partition(drawn);
    if model.views.len() + new.len() > MAX_VIEWS {
        return Err(bad(WALLS, format!("a drawing holds at most {MAX_VIEWS} views: name the walls you need in `ids`")));
    }
    let corners = model.walls.iter().flat_map(|w| [w.start, w.end]).filter(|p| p.is_finite());
    let left = corners.clone().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let below = corners.map(|p| p.y).chain(model.views.iter().map(|v| v.insert[1])).fold(f64::INFINITY, f64::min);
    let (mut x, mut top, mut lowest) = (left, below - 2.0 * GAP, below);
    let mut made = Vec::with_capacity(new.len());
    for id in new {
        let mut one = json!({ "wall": wall_label(id), "framing": true, "at": [x, top] });
        for key in ["scale", "dimensions"] {
            if let Some(v) = present(p, key) {
                one[key] = v.clone();
            }
        }
        made.push(run_elevation(s, &one)?);
        // Drawn up from its insert point: move it down by its own height, and on to the next row past its end.
        if let Some(v) = s.doc_mut()?.arch.views.last_mut()
            && let Some([x0, y0, x1, y1]) = v.bounds()
        {
            if x > left && x1 > left + ROW {
                (x, top) = (left, lowest - GAP);
            }
            v.insert = [x, top - (y1 - y0)];
            lowest = lowest.min(v.insert[1]);
            x += x1 - x0 + GAP;
        }
    }
    let kept: Vec<String> = kept.into_iter().map(wall_label).collect();
    Ok(json!({ "views": made, "kept": kept }))
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let label = present(p, "id").and_then(Value::as_str).ok_or_else(|| bad(EDIT, "`id` (such as \"v0\") is required"))?;
    let model = &s.doc()?.arch;
    let mut view = model.view_by_ref(label).cloned().ok_or_else(|| bad(EDIT, format!("no view `{label}`")))?;
    let whole_wall = view.framed_wall().is_some();
    common(EDIT, p, &mut view)?;
    if whole_wall && !view.framing {
        return Err(bad(EDIT, format!("{} is the drawing of a wall's frame: delete it instead", view_label(view.id))));
    }
    if view.framing && view.kind == ViewKind::Interior {
        return Err(bad(EDIT, "the view of a room shows its finish; `elevation {wall, framing: true}` draws the frame of a wall"));
    }
    view.validate().map_err(|e| bad(EDIT, format!("invalid view: {e}")))?;
    view.generated = None;
    let (id, framing) = (view.id, view.framing);
    let doc = s.doc_mut()?;
    if let Some(slot) = doc.arch.views.iter_mut().find(|v| v.id == id) {
        *slot = view;
    }
    super::views::refresh_views(s);
    let model = &s.doc()?.arch;
    let v = model.view(id).ok_or_else(|| EngineError::Other("the view vanished".into()))?;
    let mut out = json!({ "view": view_label(id), "name": v.name, "framing": framing, "dimensions": v.dimensions, "scale": v.scale });
    if let Some(note) = without_frame(model, v) {
        out["note"] = json!(note);
    }
    Ok(out)
}

/// What to say when `v` is to show a frame that is not there.
pub(super) fn without_frame(model: &ArchModel, v: &ArchView) -> Option<&'static str> {
    (v.framing && settings(model).is_none()).then_some("The house has no frame yet: the view shows it once Framing gives it one.")
}

/// The tool: pick walls one by one, or press Enter first for all of them.
struct WallsM;

impl Interactive for WallsM {
    fn name(&self) -> &'static str {
        WALLS
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Pick a wall to draw its frame, or press Enter for all walls", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let ids = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if !t.trim().is_empty() => return Err(EngineError::Other("Click a wall, or press Enter.".into())),
            Input::Enter | Input::Text(_) => json!("all"),
            Input::Point(p) if p.is_finite() => {
                let model = &s.doc()?.arch;
                let id = Pick::Wall.under(model, p).ok_or_else(|| EngineError::Other("There is no wall. Pick again.".into()))?;
                if let Some(why) = model.wall(id).and_then(|w| unframed(model, w)).filter(|_| settings(model).is_some()) {
                    return Err(EngineError::Other(format!("{} has no studs: {why}. Pick another wall.", wall_label(id))));
                }
                json!([wall_label(id)])
            }
            _ => return Ok(Step::Continue),
        };
        let reply = s.execute(WALLS, &json!({ "ids": ids })).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        let names: Vec<&str> = reply["views"].as_array().into_iter().flatten().filter_map(|v| v["name"].as_str()).collect();
        let said = if names.is_empty() { "The drawing has it already.".to_string() } else { format!("Drawn below the plan: {}.", names.join(", ")) };
        s.echo(said);
        Ok(Step::Done)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        Pick::Wall.preview(s, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{FRAME_LAYERS, LAYER_FRAME_FLOOR, LAYER_FRAME_ROOF, LAYER_FRAME_WALL};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true, "height": 2.7 }));
        run(&mut s, "wall", json!({ "points": [[0, 3], [8, 3]], "exterior": false, "height": 2.7 }));
        run(&mut s, "window", json!({ "wall": "w0", "offset": 4.0, "width": 1.5 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "level", json!({ "above": 0, "name": "Upper" }));
        s
    }

    fn on(s: &Session) -> Vec<&'static str> {
        let d = s.doc().unwrap();
        FRAME_LAYERS.into_iter().filter(|l| d.layer(l).is_some_and(|l| l.on)).collect()
    }

    #[test]
    fn the_joists_over_the_ceilings_of_a_level_have_a_plan_of_their_own() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true, "height": 2.7 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "framing", json!({ "enabled": true }));
        assert!(s.execute("framing.ceilings", &json!({})).unwrap_err().to_string().contains("no roof belongs to"));
        run(&mut s, "roofauto", json!({}));
        let r = run(&mut s, "framing.ceilings", json!({}));
        assert_eq!((&r["planView"], &r["kind"]), (&json!("Level 1 Ceiling Framing Plan"), &json!("framing")));
        assert_eq!(on(&s), [cadcraft_doc::arch::LAYER_FRAME_CEILING, cadcraft_doc::arch::LAYER_FRAME_LABEL]);
        // The one that is there is opened again, also by the other command.
        let views = s.doc().unwrap().arch.plan_views.len();
        run(&mut s, "framing.plan", json!({ "ceiling": true }));
        assert_eq!(s.doc().unwrap().arch.plan_views.len(), views);
        assert_eq!(run(&mut s, "framing.roofs", json!({}))["planView"], ROOF_FRAMING_PLAN);
        assert_eq!(on(&s), [LAYER_FRAME_ROOF, cadcraft_doc::arch::LAYER_FRAME_LABEL]);
    }

    #[test]
    fn a_framing_plan_opens_for_a_level_and_for_the_roofs_and_other_plans_stay_without() {
        let mut s = house();
        let plain = run(&mut s, "arch.inspect", json!({ "plan": "Floor Plan" }))["plan"].clone();
        let r = run(&mut s, "framing.plan", json!({}));
        assert!(r["note"].as_str().is_some_and(|n| n.contains("no frame")), "{r}");
        run(&mut s, "undo", json!({}));
        run(&mut s, "framing", json!({ "enabled": true }));
        assert!(on(&s).is_empty(), "the layers are there and off");
        assert_eq!(run(&mut s, "arch.inspect", json!({ "plan": "Floor Plan" }))["plan"], plain);
        let r = run(&mut s, "framing.plan", json!({ "level": "Upper" }));
        assert_eq!((&r["planView"], &r["level"], &r["kind"], &r["note"]), (&json!("Upper Framing Plan"), &json!(1), &json!("framing"), &Value::Null));
        assert!(on(&s).contains(&LAYER_FRAME_WALL) && on(&s).contains(&LAYER_FRAME_FLOOR) && !on(&s).contains(&LAYER_FRAME_ROOF));
        // The one that is there is opened again.
        let views = s.doc().unwrap().arch.plan_views.len();
        run(&mut s, "framing.plan", json!({ "level": 1 }));
        assert_eq!(s.doc().unwrap().arch.plan_views.len(), views);
        assert_eq!(run(&mut s, "framing.plan", json!({ "roof": true }))["planView"], ROOF_FRAMING_PLAN);
        assert_eq!(on(&s), [LAYER_FRAME_ROOF, cadcraft_doc::arch::LAYER_FRAME_LABEL]);
        run(&mut s, "planview.open", json!({ "name": "Working" }));
        assert!(on(&s).is_empty());
        assert!(s.execute("framing.plan", &json!({ "roof": true, "level": 0 })).is_err());
        assert!(s.execute("framing.plan", &json!({ "roof": true, "ceiling": true })).is_err());
        assert!(s.execute("framing.plan", &json!({ "level": 9 })).is_err());
    }

    #[test]
    fn the_roofs_of_one_level_have_a_framing_plan_of_their_own() {
        let mut s = house();
        run(&mut s, "wall", json!({ "points": [[0, 0], [5, 0], [5, 6], [0, 6]], "closed": true, "exterior": true, "height": 2.7, "level": 1 }));
        run(&mut s, "roofauto", json!({ "level": "Upper", "style": "gable" }));
        run(&mut s, "framing", json!({ "enabled": true }));
        let of = |s: &mut Session, plan: Value| {
            let plan = run(s, "arch.inspect", json!({ "plan": plan }))["plan"].clone();
            plan["lines"].as_array().unwrap().iter().filter(|l| l["layer"] == LAYER_FRAME_ROOF).count()
        };
        run(&mut s, "framing.plan", json!({ "roof": true }));
        let all = of(&mut s, json!(true));
        assert!(all > 40, "{all}");
        let r = run(&mut s, "framing.plan", json!({ "roof": true, "level": "Upper" }));
        assert_eq!((&r["planView"], &r["level"]), (&json!("Upper Roof Framing Plan"), &json!(1)));
        assert_eq!((of(&mut s, json!(true)), of(&mut s, json!("Upper Roof Framing Plan"))), (all, all));
        // The plan of its joists is another one, and a level without a roof has none.
        assert_eq!(run(&mut s, "framing.plan", json!({ "level": 1 }))["planView"], "Upper Framing Plan");
        let e = s.execute("framing.plan", &json!({ "roof": true, "level": 0 })).unwrap_err().to_string();
        assert!(e.contains("no roof"), "{e}");
    }

    #[test]
    fn a_framing_plan_of_ones_own_starts_with_its_layers_on() {
        let mut s = house();
        run(&mut s, "framing", json!({ "enabled": true }));
        run(&mut s, "planview", json!({ "name": "Mine", "kind": "framing", "level": 0 }));
        let plan = run(&mut s, "arch.inspect", json!({ "plan": true }))["plan"].clone();
        assert_eq!(plan["kind"], "framing");
        let some = |key: &str, kind: &str| plan[key].as_array().unwrap().iter().any(|l| l["kind"] == kind);
        assert!(
            some("lines", "joist") && some("lines", "header") && some("fills", "stud") && some("labels", "frameSize") && some("labels", "notice")
        );
        assert_eq!(run(&mut s, "arch.inspect", json!({ "plan": "Mine" }))["plan"], plan, "the same by its name");
        let floor = run(&mut s, "arch.inspect", json!({ "plan": "Floor Plan" }))["plan"].clone();
        assert!(floor["fills"].as_array().unwrap().is_empty());
    }

    #[test]
    fn the_frame_of_a_wall_is_drawn_from_outside_and_refused_where_there_is_none() {
        let mut s = house();
        let refused = |s: &mut Session, p: Value| s.execute("elevation", &p).unwrap_err().to_string();
        assert!(refused(&mut s, json!({ "wall": "w0", "framing": true })).contains("no frame"));
        run(&mut s, "framing", json!({ "enabled": true }));
        let r = run(&mut s, "elevation", json!({ "wall": "w0", "framing": true }));
        assert_eq!(r["name"], "Wall w0 Framing");
        assert!(r["lines"].as_u64() > Some(60), "{r}");
        let v = s.doc().unwrap().arch.views[0].clone();
        assert_eq!((v.look, v.wall, v.framing), ([0.0, 1.0], Some(ArchId(0)), true), "the south wall is seen looking north");
        // Its labels are in the report, the turned ones with their turn.
        let views = run(&mut s, "arch.inspect", json!({ "views": true }))["views"].clone();
        let labels = views[0]["labels"].as_array().unwrap();
        assert!(views[0]["framing"] == json!(true) && labels.iter().any(|l| l["rotation"].as_f64() > Some(1.0)));
        assert!(labels.iter().any(|l| l["text"].as_str().is_some_and(|t| t.contains("(2) 2x10"))), "{labels:?}");
        run(&mut s, "elevation", json!({ "wall": "w0", "framing": true, "look": [0.3, -5] }));
        assert_eq!(s.doc().unwrap().arch.views[1].look, [0.0, -1.0], "square to the wall");
        assert!(refused(&mut s, json!({ "wall": "w0", "framing": true, "look": [1, 0] })).contains("along the wall"));
        assert!(refused(&mut s, json!({ "wall": "w0" })).contains("framing: true"));
        assert!(refused(&mut s, json!({ "wall": "w77", "framing": true })).contains("w77"));
        assert!(refused(&mut s, json!({ "room": "r0", "side": "south", "framing": true })).contains("room"));
        run(&mut s, "wall.cast", json!({ "ids": ["w1"] }));
        assert!(refused(&mut s, json!({ "wall": "w1", "framing": true })).contains("cast"));
    }

    #[test]
    fn the_drawings_of_all_walls_lie_apart_under_the_plan_and_come_once() {
        let mut s = house();
        assert!(s.execute("framing.walls", &json!({ "ids": "all" })).is_err());
        run(&mut s, "framing", json!({ "enabled": true }));
        assert!(s.execute("framing.walls", &json!({})).is_err(), "it has to say which");
        run(&mut s, "framing.walls", json!({ "ids": ["w4"] }));
        let r = run(&mut s, "framing.walls", json!({ "ids": "all", "scale": 100 }));
        assert_eq!((r["views"].as_array().unwrap().len(), &r["kept"]), (4, &json!(["w4"])));
        let views = s.doc().unwrap().arch.views.clone();
        assert_eq!(views.len(), 5);
        let boxes: Vec<[f64; 4]> = views.iter().map(|v| v.bounds().unwrap()).collect();
        assert!(boxes.iter().all(|b| b[3] < 0.0), "under the plan: {boxes:?}");
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1], "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn the_tool_draws_the_wall_that_is_clicked() {
        let mut s = house();
        run(&mut s, "framing", json!({ "enabled": true }));
        s.doc_mut().unwrap().arch.plan_level = Some(0);
        s.start(WALLS).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 30.0))).unwrap();
        assert!(s.current_prompt().is_some() && s.doc().unwrap().arch.views.is_empty(), "nothing there: it asks again");
        s.input(Input::Point(Vec2::new(2.0, 3.0))).unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!(s.doc().unwrap().arch.views[0].framed_wall(), Some(ArchId(4)));
        assert!(s.log.iter().any(|l| l.contains("Wall w4 Framing")));
    }

    #[test]
    fn a_view_is_edited_in_one_step_and_shows_the_frame_when_asked() {
        let mut s = house();
        run(&mut s, "section", json!({ "from": [4, 8], "to": [4, -2] }));
        let filled = |s: &Session| s.doc().unwrap().arch.views[0].generated.as_ref().unwrap().rings.iter().filter(|r| !r.hollow).count();
        let plain = filled(&s);
        let r = run(&mut s, "view.edit", json!({ "id": "v0", "framing": true, "name": "Through the hall" }));
        assert!(r["note"].as_str().is_some_and(|n| n.contains("no frame")) && filled(&s) == plain);
        run(&mut s, "framing", json!({ "enabled": true }));
        assert!(filled(&s) < plain, "the frame came with the switch");
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        let v = &s.doc().unwrap().arch.views[0];
        assert!(!v.framing && v.name == "Section 1");
        assert!(s.execute("view.edit", &json!({ "id": "v7", "framing": true })).is_err());
        assert!(s.execute("view.edit", &json!({ "id": "v0", "framing": "yes" })).is_err());
        run(&mut s, "framing", json!({ "enabled": true }));
        run(&mut s, "elevation", json!({ "wall": "w0", "framing": true }));
        assert!(s.execute("view.edit", &json!({ "id": "v1", "framing": false })).is_err());
        assert_eq!(run(&mut s, "view.edit", json!({ "id": "v1", "dimensions": false }))["dimensions"], false);
    }

    #[test]
    fn a_wall_drawing_and_a_framing_plan_go_on_a_sheet_with_room_for_their_words() {
        let mut s = house();
        run(&mut s, "framing", json!({ "enabled": true }));
        run(&mut s, "elevation", json!({ "wall": "w0", "framing": true }));
        run(
            &mut s,
            "sheet",
            json!({ "name": "Frame", "views": [{ "view": "v0", "scale": 50 }, { "view": "Framing Plan", "level": 0, "scale": 100 }] }),
        );
        let sheet = s.doc().unwrap().arch.sheets[0].clone();
        let [_, y0, _, y1] = s.doc().unwrap().arch.views[0].bounds().unwrap();
        assert!(sheet.views[0].size[1] > (y1 - y0) * 20.0, "the words under the wall are in the view");
    }
}
