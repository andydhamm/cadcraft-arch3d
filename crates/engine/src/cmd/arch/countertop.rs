//! `countertop`, `countertop.detach`, `countertop.edit` and `countertop.delete` (phase 18).
//!
//! A custom countertop owns its outline: `countertop.detach` turns an automatic counter into one
//! that keeps its outline, `countertop` draws one from scratch, `countertop.edit` moves an edge
//! by a typed distance (or a vertex, the top, the thickness) and `countertop.delete` hands its
//! cabinets back to the automatic counter. Cabinets a countertop claims lose their automatic
//! counter.

use std::sync::Arc;

use cadcraft_arch::casework_layout::{CounterRun, counter_runs};
use cadcraft_arch::countertop::{self, CounterKey};
use cadcraft_arch::countertop_edit::{detach, move_edge, sagitta_for_radius, set_profile, set_sagitta, set_waterfall, validate};
use cadcraft_doc::arch::{
    ArchId, ArchModel, COUNTER_LAYER, Cabinet, CabinetKind, Countertop, EdgeProfile, MAX_COUNTER_VERTICES, MAX_COUNTERTOPS, MaterialRef,
    cabinet_label, countertop_handle, countertop_label, handle_json,
};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// The command specs of this module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("countertop", "Countertop", run_countertop)
            .menu(&["Architecture", "Kitchen and Bath", "Countertop"])
            .params("{polygon: [[x,y],...], elevation: m (the top above the level floor), thickness: m, level?: name | index}")
            .interactive(|_| Ok(Box::new(CounterM::default()))),
        CommandSpec::new("countertop.detach", "Detach Countertop", run_detach)
            .menu(&["Architecture", "Kitchen and Bath", "Detach Countertop"])
            .params("{run: \"cb3\" (any cabinet of the automatic counter)}"),
        CommandSpec::new("countertop.edit", "Edit Countertop", run_edit)
            .menu(&["Architecture", "Kitchen and Bath", "Edit Countertop"])
            .params("{id: \"ct0\", edge?: i, move?: m | sagitta?: s | radius?: R, inward?: bool | profile?: \"square\"|\"eased\"|\"bevel\"|\"bullnose\" | waterfall?: bool | vertex?: i, to?: [x,y], top?: m, thickness?: m}"),
        CommandSpec::new("countertop.delete", "Delete Countertop", run_delete).menu(&["Architecture", "Kitchen and Bath", "Delete", "Delete Countertop"]).params("{id: \"ct0\"}"),
    ]
}

/// A level named by `raw`: its name (exactly, else ignoring case), or its index.
fn parse_level(cmd: &str, model: &ArchModel, raw: &Value) -> Result<u32> {
    let found = match raw {
        Value::Number(n) => n.as_u64().and_then(|i| u32::try_from(i).ok()).filter(|i| model.level(*i).is_some()),
        Value::String(s) => model
            .levels
            .iter()
            .find(|l| l.name == *s)
            .or_else(|| model.levels.iter().find(|l| l.name.eq_ignore_ascii_case(s.trim())))
            .map(|l| l.index)
            .or_else(|| s.trim().parse::<u32>().ok().filter(|i| model.level(*i).is_some())),
        _ => return Err(bad(cmd, "`level` must be a level name or index")),
    };
    found.ok_or_else(|| bad(cmd, format!("unknown level {raw}")))
}

/// `<prefix><n>` (or a bare number) to an id.
fn parse_label(cmd: &str, key: &str, prefix: &str, v: Option<&Value>, what: &str) -> Result<ArchId> {
    let raw = match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(bad(cmd, format!("`{key}` (\"{prefix}0\") is required"))),
    };
    let t = raw.trim();
    let digits = t.get(..prefix.len()).filter(|p| p.eq_ignore_ascii_case(prefix)).and_then(|_| t.get(prefix.len()..)).unwrap_or(t);
    digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown {what} `{raw}`")))
}

fn parse_point(cmd: &str, key: &str, v: &Value) -> Result<Vec2> {
    let pair = v.as_array().filter(|a| a.len() == 2);
    let x = pair.and_then(|a| a.first()).and_then(Value::as_f64).filter(|n| n.is_finite());
    let y = pair.and_then(|a| a.get(1)).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (x, y) {
        (Some(x), Some(y)) => Ok(Vec2::new(x, y)),
        _ => Err(bad(cmd, format!("`{key}` holds a point that is not [x, y] of finite numbers"))),
    }
}

/// `polygon`: at most 256 points; a trailing repeat of the first is dropped.
fn parse_polygon(cmd: &str, v: Option<&Value>) -> Result<Vec<Vec2>> {
    let items = v
        .and_then(Value::as_array)
        .filter(|a| a.len() <= MAX_COUNTER_VERTICES + 1)
        .ok_or_else(|| bad(cmd, format!("`polygon` must be a list of 3 to {MAX_COUNTER_VERTICES} points")))?;
    let mut ring = items.iter().map(|p| parse_point(cmd, "polygon", p)).collect::<Result<Vec<_>>>()?;
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    Ok(ring)
}

/// A finite number under `key`; `None` when absent.
fn metres(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number"))),
    }
}

/// The area of countertop `id` as its outline reads.
fn area_of(model: &ArchModel, id: ArchId) -> f64 {
    model.countertop(id).and_then(|c| countertop::custom_outline(model, c)).map_or(0.0, |o| countertop::outline_area(&o))
}

fn reply(model: &ArchModel, id: ArchId) -> Value {
    let cabinets: Vec<String> = model.countertop(id).map(|c| c.cabinets.iter().map(|b| cabinet_label(*b)).collect()).unwrap_or_default();
    json!({
        "countertop": countertop_label(id),
        "handle": handle_json(countertop_handle(id)),
        "cabinets": cabinets,
        "area": area_of(model, id),
    })
}

fn run_detach(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "countertop.detach";
    let cab = parse_label(cmd, "run", "cb", p.get("run"), "cabinet")?;
    let model = &s.doc()?.arch;
    let Some(c) = model.cabinets.iter().find(|c| c.id == cab) else {
        return Err(bad(cmd, format!("unknown cabinet `{}`", cabinet_label(cab))));
    };
    if c.kind == CabinetKind::Wall {
        return Err(bad(cmd, format!("{} is a wall cabinet; it has no counter", cabinet_label(cab))));
    }
    if countertop::claimed_cabinets(model).contains(&cab) {
        return Err(bad(cmd, format!("{} already belongs to a custom countertop", cabinet_label(cab))));
    }
    if model.countertops.len() >= MAX_COUNTERTOPS {
        return Err(bad(cmd, format!("a drawing holds at most {MAX_COUNTERTOPS} countertops")));
    }
    let owner = countertop::auto_outlines(model).into_iter().find(|o| o.cabinets.contains(&cab)).and_then(|o| match o.key {
        Some(CounterKey::Auto(owner)) => Some(owner),
        _ => None,
    });
    let ct = detach(model, cab).map_err(|e| bad(cmd, e))?;
    validate(&ct).map_err(|e| bad(cmd, e))?;
    let paint = owner.and_then(|o| model.paints.get(&format!("cabinet/{}/counter", cabinet_label(o))).cloned());

    let doc = s.doc_mut()?;
    let id = doc.arch.push_countertop(ct);
    if let Some(paint) = paint {
        doc.arch.paints.insert(format!("countertop/{}", countertop_label(id)), paint);
    }
    doc.ensure_layer(COUNTER_LAYER);
    doc.touch_arch();
    Ok(reply(&doc.arch, id))
}

fn run_countertop(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "countertop";
    let model = &s.doc()?.arch;
    let level = match p.get("level").filter(|v| !v.is_null()) {
        Some(raw) => parse_level(cmd, model, raw)?,
        None => 0,
    };
    let polygon = parse_polygon(cmd, p.get("polygon"))?;
    let top = metres(cmd, p, "elevation")?.ok_or_else(|| bad(cmd, "`elevation` (the top above the floor, in metres) is required"))?;
    let thickness = metres(cmd, p, "thickness")?.ok_or_else(|| bad(cmd, "`thickness` (in metres) is required"))?;
    if model.countertops.len() >= MAX_COUNTERTOPS {
        return Err(bad(cmd, format!("a drawing holds at most {MAX_COUNTERTOPS} countertops")));
    }
    let claimed = countertop::claimed_cabinets(model);
    let cabinets: Vec<ArchId> = countertop::counter_cabinets_under(model, level, &polygon).into_iter().filter(|c| !claimed.contains(c)).collect();
    let ct = Countertop { level, polygon, top, thickness, cabinets, layer: COUNTER_LAYER.to_string(), ..Default::default() };
    validate(&ct).map_err(|e| bad(cmd, e))?;

    let doc = s.doc_mut()?;
    let id = doc.arch.push_countertop(ct);
    doc.ensure_layer(COUNTER_LAYER);
    doc.touch_arch();
    Ok(reply(&doc.arch, id))
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "countertop.edit";
    let id = parse_label(cmd, "id", "ct", p.get("id"), "countertop")?;
    let model = &s.doc()?.arch;
    let mut ct = model.countertop(id).ok_or_else(|| bad(cmd, format!("unknown countertop `{}`", countertop_label(id))))?.clone();
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    let explicit_null = |k: &str| p.get(k).is_some_and(Value::is_null);
    let mut edited = false;
    let mut change_count = 0usize;
    for key in ["move", "sagitta", "radius", "profile", "waterfall", "vertex", "to", "top", "thickness"] {
        if explicit_null(key) {
            return Err(bad(cmd, format!("`{key}` cannot be null")));
        }
    }
    if given("move") {
        if !(given("edge") && given("move"))
            || given("vertex")
            || given("to")
            || given("sagitta")
            || given("radius")
            || given("profile")
            || given("waterfall")
        {
            return Err(bad(cmd, "`edge` and `move` go together, and not with vertex or shape edits"));
        }
        let edge =
            p.get("edge").and_then(Value::as_u64).and_then(|e| usize::try_from(e).ok()).ok_or_else(|| bad(cmd, "`edge` must be an edge index"))?;
        let d = metres(cmd, p, "move")?.ok_or_else(|| bad(cmd, "`move` must be a finite number of metres"))?;
        ct = move_edge(&ct, edge, d).map_err(|e| bad(cmd, e))?;
        edited = true;
        change_count += 1;
    } else if given("vertex") || given("to") {
        if !(given("vertex") && given("to")) || given("sagitta") || given("radius") || given("profile") || given("waterfall") {
            return Err(bad(cmd, "`vertex` and `to` go together, and not with shape edits"));
        }
        let i = p
            .get("vertex")
            .and_then(Value::as_u64)
            .and_then(|e| usize::try_from(e).ok())
            .ok_or_else(|| bad(cmd, "`vertex` must be a vertex index"))?;
        let to = parse_point(cmd, "to", p.get("to").unwrap_or(&Value::Null))?;
        let slot = ct.polygon.get_mut(i).ok_or_else(|| bad(cmd, format!("vertex {i} does not exist")))?;
        *slot = to;
        edited = true;
        change_count += 1;
    } else if given("edge") && (given("sagitta") || given("radius") || given("profile") || given("waterfall")) {
        let edge =
            p.get("edge").and_then(Value::as_u64).and_then(|e| usize::try_from(e).ok()).ok_or_else(|| bad(cmd, "`edge` must be an edge index"))?;
        let mut forms = 0usize;
        if given("sagitta") {
            forms += 1;
        }
        if given("radius") {
            forms += 1;
        }
        if given("profile") {
            forms += 1;
        }
        if given("waterfall") {
            forms += 1;
        }
        if forms != 1 {
            return Err(bad(cmd, "choose at most one of `sagitta`, `radius`, `profile`, `waterfall` per edit"));
        }
        if given("sagitta") {
            let s =
                p.get("sagitta").and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`sagitta` must be a finite number"))?;
            ct = set_sagitta(&ct, edge, s).map_err(|e| bad(cmd, e))?;
            edited = true;
            change_count += 1;
        }
        if given("radius") {
            let r = p.get("radius").and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`radius` must be a finite number"))?;
            let inward = p.get("inward").and_then(Value::as_bool).unwrap_or(false);
            let s = sagitta_for_radius(ct.polygon[edge].dist(ct.polygon[(edge + 1) % ct.polygon.len()]), r, inward).map_err(|e| bad(cmd, e))?;
            ct = set_sagitta(&ct, edge, s).map_err(|e| bad(cmd, e))?;
            edited = true;
            change_count += 1;
        }
        if given("profile") {
            let raw = p.get("profile").and_then(Value::as_str).ok_or_else(|| bad(cmd, "`profile` must be a string"))?;
            let pr = EdgeProfile::parse(raw).ok_or_else(|| bad(cmd, format!("unknown profile `{raw}`")))?;
            ct = set_profile(&ct, edge, pr).map_err(|e| bad(cmd, e))?;
            edited = true;
            change_count += 1;
        }
        if given("waterfall") {
            let on = p.get("waterfall").and_then(Value::as_bool).ok_or_else(|| bad(cmd, "`waterfall` must be a bool"))?;
            ct = set_waterfall(&ct, edge, on).map_err(|e| bad(cmd, e))?;
            edited = true;
            change_count += 1;
        }
    } else if given("profile") || given("waterfall") || given("sagitta") || given("radius") {
        return Err(bad(cmd, "shape edits require an `edge` index"));
    }
    if let Some(t) = metres(cmd, p, "top")? {
        ct.top = t;
        edited = true;
        change_count += 1;
    }
    if let Some(t) = metres(cmd, p, "thickness")? {
        ct.thickness = t;
        edited = true;
        change_count += 1;
    }
    if !edited || change_count == 0 {
        return Err(bad(cmd, "nothing to edit: give `edge` + `move`, `vertex` + `to`, `top`, `thickness`, or a shape edit"));
    }
    validate(&ct).map_err(|e| bad(cmd, e))?;

    let doc = s.doc_mut()?;
    if let Some(slot) = doc.arch.countertops.iter_mut().find(|c| c.id == id) {
        *slot = ct;
    }
    doc.touch_arch();
    Ok(json!({ "countertop": countertop_label(id), "area": area_of(&doc.arch, id) }))
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "countertop.delete";
    let id = parse_label(cmd, "id", "ct", p.get("id"), "countertop")?;
    if s.doc()?.arch.countertop(id).is_none() {
        return Err(bad(cmd, format!("unknown countertop `{}`", countertop_label(id))));
    }
    let doc = s.doc_mut()?;
    // The cabinets it held get their automatic counter back, and its backsplash follows that one.
    let held = doc.arch.countertop(id).and_then(|c| c.cabinets.first().copied());
    doc.arch.move_backsplashes(cadcraft_doc::arch::CounterRef::Countertop(id), held.map(cadcraft_doc::arch::CounterRef::Cabinet));
    doc.arch.countertops.retain(|c| c.id != id);
    doc.arch.paints.remove(&format!("countertop/{}", countertop_label(id)));
    doc.touch_arch();
    Ok(json!({ "deleted": [countertop_label(id)] }))
}

/// How far from a base cabinet's footprint a click still takes it, in metres.
const REACH: f64 = 0.4;

/// The widest front overhang the tool accepts, in metres.
const MAX_OVERHANG: f64 = 1.0;

/// The slab thickness used when the cabinet carries none, in metres.
const DEFAULT_THICKNESS: f64 = 0.038;

/// The options of the interactive tool.
const KEYWORDS: [&str; 3] = ["Thickness", "Overhang", "Material"];

/// The distance from `p` to the footprint of cabinet `c`; zero inside it.
fn footprint_distance(c: &Cabinet, p: Vec2) -> f64 {
    let (sin, cos) = c.rotation.to_radians().sin_cos();
    let d = p - c.position;
    let (u, y) = (d.x * cos + d.y * sin, d.y * cos - d.x * sin);
    let du = (u.abs() - c.width / 2.0).max(0.0);
    let dy = (-y).max(y - c.depth).max(0.0);
    du.hypot(dy)
}

/// The base cabinet on the plan's level under (or within [`REACH`] of) `p`.
fn cabinet_near(model: &ArchModel, p: Vec2) -> Option<&Cabinet> {
    let level = model.plan_level.unwrap_or(0);
    model
        .cabinets
        .iter()
        .filter(|c| c.kind == CabinetKind::Base && c.level == level)
        .map(|c| (footprint_distance(c, p), c))
        .filter(|(d, _)| *d <= REACH)
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)))
        .map(|(_, c)| c)
}

/// The counter run holding cabinet `id`: the run the automatic counter would cover, whether or
/// not its cabinets have their automatic counter switched on. `None` when a custom countertop
/// already holds the cabinet.
fn run_holding(model: &ArchModel, id: ArchId) -> Option<CounterRun> {
    let mut all = ArchModel {
        cabinets: model.cabinets.clone(),
        furnishings: model.furnishings.clone(),
        countertops: model.countertops.clone(),
        ..Default::default()
    };
    for c in &mut all.cabinets {
        c.counter = true;
    }
    counter_runs(&all).into_iter().find(|r| r.cabinets.contains(&id))
}

/// Run `cmd` inside the running tool without an undo step of its own: the one step the tool
/// records when it ends covers it.
fn execute_in_run(s: &mut Session, cmd: &str, params: &Value) -> Result<Value> {
    let before = s.state()?.doc.clone();
    let reply = s.execute(cmd, params)?;
    let st = s.state_mut()?;
    if st.undo.last().is_some_and(|u| Arc::ptr_eq(&u.doc, &before)) {
        st.undo.pop();
    }
    Ok(reply)
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

fn refuse(msg: &str) -> EngineError {
    EngineError::Other(msg.into())
}

/// Which option the next typed value sets.
#[derive(Clone, Copy)]
enum Setting {
    Thickness,
    Overhang,
    Material,
}

/// The interactive `countertop` tool: a click on a cabinet run, optional keywords, Enter.
#[derive(Default)]
struct CounterM {
    cabinet: Option<ArchId>,
    thickness: Option<f64>,
    overhang: Option<f64>,
    material: Option<String>,
    asking: Option<Setting>,
}

impl CounterM {
    /// The run holding `id`, with the chosen overhang.
    fn run(&self, model: &ArchModel, id: ArchId) -> Option<CounterRun> {
        let mut run = run_holding(model, id)?;
        run.overhang = self.overhang.unwrap_or(run.overhang);
        Some(run)
    }

    /// The `countertop` params over `run`.
    fn params(&self, run: &CounterRun) -> Value {
        let own = if run.thickness > 0.0 { run.thickness } else { DEFAULT_THICKNESS };
        let thickness = self.thickness.unwrap_or(own);
        let polygon: Vec<Value> = countertop::run_ring(run).iter().map(|p| json!([p.x, p.y])).collect();
        json!({ "polygon": polygon, "elevation": run.top + thickness, "thickness": thickness, "level": run.level })
    }

    /// Make the countertop and paint it: with the chosen material, else with the run's own counter
    /// paint. A refusal leaves the drawing as it was.
    fn make(&self, s: &mut Session) -> Result<Step> {
        let id = self.cabinet.ok_or_else(|| refuse("Click a base cabinet first."))?;
        let model = &s.doc()?.arch;
        let run = self.run(model, id).ok_or_else(|| refuse("That cabinet already has a custom countertop."))?;
        let own = model.paints.get(&format!("cabinet/{}/counter", cabinet_label(run.owner))).cloned();
        let params = self.params(&run);
        let before = s.state()?.doc.clone();
        let reply = execute_in_run(s, "countertop", &params).map_err(retry)?;
        let Some(label) = reply.get("countertop").and_then(Value::as_str) else { return Ok(Step::Done) };
        let surface = format!("countertop/{label}");
        if let Some(material) = &self.material {
            let paint = json!({ "material": material, "target": surface, "scope": "component" });
            if let Err(e) = execute_in_run(s, "paint.material", &paint) {
                s.state_mut()?.restore_drawing(before);
                return Err(retry(e));
            }
        } else if let Some(paint) = own {
            let doc = s.doc_mut()?;
            doc.arch.paints.insert(surface, paint);
            doc.touch_arch();
        }
        Ok(Step::Done)
    }

    /// Take the value typed for `which`; Enter keeps what was there.
    fn set(&mut self, which: Setting, text: &str) -> Result<Step> {
        let text = text.trim();
        if !text.is_empty() {
            let number = text.parse::<f64>().ok().filter(|v| v.is_finite());
            match which {
                Setting::Thickness => {
                    self.thickness = Some(number.filter(|v| *v > 0.0).ok_or_else(|| refuse("Enter a number greater than zero."))?);
                }
                Setting::Overhang => {
                    let v = number.filter(|v| (0.0..=MAX_OVERHANG).contains(v));
                    self.overhang = Some(v.ok_or_else(|| refuse("Enter an overhang from 0 to 1 metre."))?);
                }
                Setting::Material => {
                    MaterialRef::parse(text).ok_or_else(|| refuse("Enter a finish name, #rrggbb or a library material."))?;
                    self.material = Some(text.to_string());
                }
            }
        }
        self.asking = None;
        Ok(Step::Continue)
    }
}

impl Interactive for CounterM {
    fn name(&self) -> &'static str {
        "countertop"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let number = |message: &str, value: Option<f64>| {
            let p = Prompt::new(message, Accept::NUMBER);
            match value {
                Some(v) => p.default(format!("{v}")),
                None => p,
            }
        };
        match self.asking {
            Some(Setting::Thickness) => return number("Specify countertop thickness", self.thickness),
            Some(Setting::Overhang) => return number("Specify countertop overhang", self.overhang),
            Some(Setting::Material) => return Prompt::new("Enter a material (finish name, #rrggbb or library item)", Accept::TEXT),
            None => {}
        }
        let message = match self.cabinet {
            None => "Click a base cabinet",
            Some(_) => "Press Enter to make the countertop, or click another cabinet",
        };
        Prompt::new(message, Accept::POINT).kw(&KEYWORDS)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        if let Some(which) = self.asking {
            return match i {
                Input::Enter => self.set(which, ""),
                Input::Text(t) | Input::Keyword(t) => self.set(which, &t),
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Point(pt) => {
                let model = &s.doc()?.arch;
                let id = cabinet_near(model, pt).map(|c| c.id).ok_or_else(|| refuse("No base cabinet there: click on a base cabinet."))?;
                if run_holding(model, id).is_none() {
                    return Err(refuse("That cabinet already has a custom countertop."));
                }
                self.cabinet = Some(id);
                Ok(Step::Continue)
            }
            Input::Enter => self.make(s),
            Input::Keyword(t) | Input::Text(t) => {
                if t.trim().is_empty() {
                    return self.make(s);
                }
                match Prompt::new("", Accept::TEXT).kw(&KEYWORDS).match_keyword(&t).as_deref() {
                    Some("Thickness") => self.asking = Some(Setting::Thickness),
                    Some("Overhang") => self.asking = Some(Setting::Overhang),
                    Some("Material") => self.asking = Some(Setting::Material),
                    _ => return Err(refuse("Click a base cabinet or choose Thickness, Overhang or Material.")),
                }
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(id) = self.cabinet.or_else(|| cabinet_near(&d.arch, cursor).map(|c| c.id)) else { return Vec::new() };
        let Some(run) = self.run(&d.arch, id) else { return Vec::new() };
        vec![lwpoly(countertop::run_ring(&run).into_iter().map(PolyVertex::new).collect(), true)]
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::{Cabinet, Furnishing, FurnishingHost, Paint};

    fn island() -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        for x in [2.0, 2.9] {
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                position: Vec2::new(x, 2.0),
                width: 0.9,
                depth: 0.6,
                height: 0.876,
                counter: true,
                counter_thickness: 0.038,
                counter_overhang: 0.025,
                ..Default::default()
            });
        }
        d.touch_arch();
        s
    }

    fn undo_len(s: &Session) -> usize {
        s.state().map(|st| st.undo.len()).unwrap_or_default()
    }

    fn rows(s: &mut Session) -> Vec<Value> {
        let r = s.execute("arch.inspect", &json!({"countertops": true})).unwrap();
        r["countertops"].as_array().cloned().unwrap_or_default()
    }

    #[test]
    fn detach_create_edit_delete_are_single_undo_steps() {
        let mut s = island();
        let n = undo_len(&s);
        let r = s.execute("countertop.detach", &json!({"run": "cb1"})).unwrap();
        assert_eq!(r["countertop"], "ct0");
        assert_eq!(r["cabinets"], json!(["cb0", "cb1"]));
        assert!((r["area"].as_f64().unwrap() - 1.8 * 0.625).abs() < 1e-9, "{r}");
        assert_eq!(undo_len(&s), n + 1);
        let r = s.execute("countertop.edit", &json!({"id": "ct0", "edge": 2, "move": 0.3})).unwrap();
        assert!((r["area"].as_f64().unwrap() - (1.125 + 0.54)).abs() < 1e-9, "{r}");
        assert_eq!(undo_len(&s), n + 2);
        let r =
            s.execute("countertop", &json!({"polygon": [[5, 0], [6, 0], [6, 1], [5, 1], [5, 0]], "elevation": 0.914, "thickness": 0.03})).unwrap();
        assert_eq!(r["countertop"], "ct1");
        assert!((r["area"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(undo_len(&s), n + 3);
        let r = s.execute("countertop.delete", &json!({"id": "ct0"})).unwrap();
        assert_eq!(r["deleted"], json!(["ct0"]));
        assert_eq!(undo_len(&s), n + 4);
        assert_eq!(s.doc().unwrap().arch.countertops.len(), 1);
        assert_eq!(s.undo().unwrap().as_deref(), Some("Delete Countertop"));
        assert_eq!(s.doc().unwrap().arch.countertops.len(), 2);
        assert_eq!(s.undo().unwrap().as_deref(), Some("Countertop"));
        assert_eq!(s.undo().unwrap().as_deref(), Some("Edit Countertop"));
        assert_eq!(s.undo().unwrap().as_deref(), Some("Detach Countertop"));
        assert!(s.doc().unwrap().arch.countertops.is_empty());
    }

    #[test]
    fn detach_copies_the_counter_paint() {
        let mut s = island();
        s.doc_mut().unwrap().arch.paints.insert("cabinet/cb0/counter".into(), Paint::default());
        s.execute("countertop.detach", &json!({"run": "cb1"})).unwrap();
        assert!(s.doc().unwrap().arch.paints.contains_key("countertop/ct0"));
        s.doc_mut().unwrap().arch.paints.insert("countertop/ct0".into(), Paint::default());
        s.execute("countertop.delete", &json!({"id": "ct0"})).unwrap();
        assert!(!s.doc().unwrap().arch.paints.contains_key("countertop/ct0"), "the paint entry goes with it");
    }

    #[test]
    fn detach_refusals_leave_nothing() {
        let mut s = island();
        s.doc_mut().unwrap().arch.push_cabinet(Cabinet { kind: CabinetKind::Wall, position: Vec2::new(9.0, 9.0), ..Default::default() });
        s.execute("countertop.detach", &json!({"run": "cb0"})).unwrap();
        let before = s.doc().unwrap().clone();
        let n = undo_len(&s);
        for (c, p) in [
            ("countertop.detach", json!({"run": "cb1"})),
            ("countertop.detach", json!({"run": "cb9"})),
            ("countertop.detach", json!({"run": "cb2"})),
            ("countertop.detach", json!({})),
            ("countertop.detach", json!({"run": "x"})),
            ("countertop.edit", json!({"id": "ct9", "top": 0.9})),
            ("countertop.edit", json!({"id": "ct0"})),
            ("countertop.edit", json!({"id": "ct0", "edge": 2})),
            ("countertop.edit", json!({"id": "ct0", "edge": 9, "move": 0.1})),
            ("countertop.edit", json!({"id": "ct0", "edge": 2, "move": 5.0})),
            ("countertop.edit", json!({"id": "ct0", "edge": 2, "move": -2.0})),
            ("countertop.edit", json!({"id": "ct0", "edge": 2, "move": null, "top": 1})),
            ("countertop.edit", json!({"id": "ct0", "top": 7})),
            ("countertop.edit", json!({"id": "ct0", "thickness": 0.5})),
            ("countertop.edit", json!({"id": "ct0", "vertex": 0, "to": [3.0, 2.7]})),
            ("countertop.edit", json!({"id": "ct0", "vertex": 9, "to": [0, 0]})),
            ("countertop.delete", json!({"id": "ct9"})),
            ("countertop", json!({"polygon": [[0, 0], [1, 0]], "elevation": 0.9, "thickness": 0.03})),
            ("countertop", json!({"polygon": [[0, 0], [1, 0], [1, 1]], "thickness": 0.03})),
            ("countertop", json!({"polygon": [[0, 0], [1, 1], [1, 0], [0, 1]], "elevation": 0.9, "thickness": 0.03})),
            ("countertop", json!({"polygon": [[0, 0], [1, 0], [1, 1]], "elevation": 0.9, "thickness": 0.03, "level": "Moon"})),
        ] {
            assert!(s.execute(c, &p).is_err(), "{c} {p} is refused");
        }
        assert_eq!(*s.doc().unwrap(), before, "nothing changed");
        assert_eq!(undo_len(&s), n, "no undo step");
    }

    #[test]
    fn edit_sagitta_radius_profile_waterfall_single_undo_steps() {
        let mut s = island();
        let before = undo_len(&s);
        let r = s.execute("countertop.detach", &json!({"run": "cb1"})).unwrap();
        assert_eq!(r["countertop"], "ct0");
        let r = s.execute("countertop.edit", &json!({"id": "ct0", "edge": 0, "sagitta": 0.15})).unwrap();
        assert!(r["area"].as_f64().is_some());
        let r = s.execute("countertop.edit", &json!({"id": "ct0", "edge": 0, "radius": 2.125, "inward": false})).unwrap();
        assert!(r["area"].as_f64().is_some());
        let r = s.execute("countertop.edit", &json!({"id": "ct0", "edge": 0, "profile": "bullnose"})).unwrap();
        assert!(r["area"].as_f64().is_some());
        assert!(s.execute("countertop.edit", &json!({"id": "ct0", "edge": 0, "waterfall": true})).is_err());
        assert_eq!(undo_len(&s), before + 4);
    }

    #[test]
    fn shape_refusals_leave_nothing() {
        let mut s = island();
        let before = s.doc().unwrap().clone();
        let invalid = [
            ("countertop.edit", json!({"id": "ct0", "edge": 0, "sagitta": 1e9})),
            ("countertop.edit", json!({"id": "ct0", "edge": 0, "radius": 0.01})),
            ("countertop.edit", json!({"id": "ct0", "edge": 0, "profile": "ogee"})),
            ("countertop.edit", json!({"id": "ct0", "edge": 0, "move": 0.1, "sagitta": 0.1})),
            ("countertop.edit", json!({"id": "ct0", "edge": 0, "waterfall": true, "sagitta": 0.1})),
        ];
        for (cmd, p) in invalid {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p:?}");
        }
        assert_eq!(*s.doc().unwrap(), before);
        assert_eq!(undo_len(&s), 0);
    }

    #[test]
    fn countertop_from_scratch_claims_cabinets_under_it() {
        let mut s = island();
        assert_eq!(rows(&mut s).len(), 1);
        let r = s
            .execute("countertop", &json!({"polygon": [[1.0, 1.9], [4.0, 1.9], [4.0, 2.8], [1.0, 2.8]], "elevation": 0.914, "thickness": 0.038}))
            .unwrap();
        assert_eq!(r["cabinets"], json!(["cb0", "cb1"]));
        let rs = rows(&mut s);
        assert_eq!(rs.len(), 1, "the claimed cabinets lose their automatic counter: {rs:?}");
        assert_eq!(rs[0]["id"], "ct0");
        s.execute("countertop.delete", &json!({"id": "ct0"})).unwrap();
        let rs = rows(&mut s);
        assert_eq!((rs.len(), &rs[0]["id"]), (1, &json!("cb0")));
    }

    #[test]
    fn pick3d_on_a_countertop_names_it() {
        let mut s = Session::new();
        let r = s.execute("countertop", &json!({"polygon": [[0, 0], [1, 0], [1, 1], [0, 1]], "elevation": 0.9, "thickness": 0.04})).unwrap();
        let cam = json!({ "kind": "full", "eye": [0.5, -2.0, 3.0], "target": [0.5, 0.5, 0.9], "fov": 45 });
        let p = json!({ "camera": cam, "size": [100, 100], "pixel": [50, 50] });
        let hit = s.execute("pick3d", &p).unwrap()["hit"].clone();
        assert_eq!(hit["id"], "ct0", "{hit}");
        assert_eq!(hit["handle"], r["handle"]);
        assert_eq!(hit["part"], "counter");
    }

    #[test]
    fn inspect_rows_follow_detach_and_move() {
        let mut s = island();
        s.doc_mut().unwrap().arch.push_furnishing(Furnishing {
            item: "sink".into(),
            at: [2.2, 2.3],
            cutout: Some([0.5, 0.4]),
            host: FurnishingHost::Cabinet { cabinet: ArchId(0) },
            ..Default::default()
        });
        let r = rows(&mut s);
        assert_eq!((r[0]["id"].clone(), r[0]["auto"].clone()), (json!("cb0"), json!(true)));
        assert_eq!(r[0]["holes"].as_array().map(Vec::len), Some(1));
        s.execute("countertop.detach", &json!({"run": "cb1"})).unwrap();
        let r = rows(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0]["id"].clone(), r[0]["auto"].clone()), (json!("ct0"), json!(false)));
        assert!((r[0]["area"].as_f64().unwrap() - 1.125).abs() < 1e-9);
        assert_eq!(r[0]["holes"].as_array().map(Vec::len), Some(1), "the cut-out carries over");
        let e = r[0]["edges"].as_array().unwrap().iter().position(|e| (e["from"][1].as_f64().unwrap() - 2.625).abs() < 1e-9).unwrap();
        s.execute("countertop.edit", &json!({"id": "ct0", "edge": e, "move": 0.3})).unwrap();
        let r = rows(&mut s);
        assert!((r[0]["area"].as_f64().unwrap() - 1.665).abs() < 1e-9, "{}", r[0]["area"]);
    }

    /// Two touching base cabinets at y = 12.8 (their fronts toward +y), and one apart from them.
    fn kitchen() -> Session {
        let mut s = Session::new();
        for x in [12.0, 12.9, 16.0] {
            s.execute("cabinet", &json!({"kind": "base", "at": [x, 12.8], "width": 0.9})).unwrap();
        }
        s
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    fn word(s: &mut Session, t: &str) {
        s.input(Input::Keyword(t.into())).unwrap();
    }

    fn typed(s: &mut Session, t: &str) {
        s.input(Input::Text(t.into())).unwrap();
    }

    fn running(s: &Session) -> bool {
        s.running.is_some()
    }

    #[test]
    fn countertop_tool_covers_the_clicked_cabinet_run() {
        let mut s = kitchen();
        assert!(s.execute("countertop", &json!({})).is_err(), "no params is still refused");
        let n = undo_len(&s);
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        s.input(Input::Enter).unwrap();
        assert!(!running(&s));
        let ct = s.doc().unwrap().arch.countertops.clone();
        assert_eq!(ct.len(), 1);
        assert_eq!(ct[0].cabinets, vec![ArchId(0), ArchId(1)], "the run, not the cabinet apart");
        assert_eq!(rows(&mut s).len(), 2, "the run's countertop and the lone cabinet's counter");
        assert_eq!(undo_len(&s), n + 1, "one undo step");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.countertops.is_empty());
    }

    #[test]
    fn countertop_tool_keywords_set_thickness_and_overhang() {
        let mut s = kitchen();
        let n = undo_len(&s);
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Thickness");
        typed(&mut s, "0.06");
        word(&mut s, "Overhang");
        typed(&mut s, "0.2");
        word(&mut s, "Material");
        typed(&mut s, "#102030");
        s.input(Input::Enter).unwrap();
        let arch = &s.doc().unwrap().arch;
        let ct = arch.countertops.first().unwrap();
        let front = ct.polygon.iter().map(|p| p.y).fold(f64::MIN, f64::max);
        assert!((ct.thickness - 0.06).abs() < 1e-9);
        assert!((front - (12.8 + arch.cabinets[0].depth + 0.2)).abs() < 1e-9, "{front}");
        assert!(arch.paints.contains_key("countertop/ct0"));
        assert_eq!(undo_len(&s), n + 1, "counter and paint are one undo step");
        s.undo().unwrap();
        let arch = &s.doc().unwrap().arch;
        assert!(arch.countertops.is_empty() && arch.paints.is_empty());
    }

    #[test]
    fn countertop_tool_reprompts_away_from_cabinets() {
        let mut s = kitchen();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 2.0, 2.0);
        s.input(Input::Enter).unwrap();
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        // A refusal from the command keeps the tool running too, and leaves nothing behind.
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Thickness");
        typed(&mut s, "5");
        s.input(Input::Enter).unwrap();
        assert!(running(&s));
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
        assert_eq!(*s.doc().unwrap(), before);
    }

    #[test]
    fn edit_vertex_moves_one_vertex() {
        let mut s = island();
        let r = s.execute("countertop.detach", &json!({"run": "cb1"})).unwrap();
        assert_eq!(r["countertop"], "ct0");
        // Move vertex 0 to a new position
        let r = s.execute("countertop.edit", &json!({"id": "ct0", "vertex": 0, "to": [1.5, 1.9]})).unwrap();
        assert!(r["area"].as_f64().is_some());
        // The area should have changed from the original
        let original_area = 1.125; // 1.8 * 0.625
        let new_area = r["area"].as_f64().unwrap();
        assert!((new_area - original_area).abs() > 1e-9, "moving a vertex changes the area");
    }

    #[test]
    fn countertop_tool_refuses_cabinet_with_custom_countertop() {
        let mut s = kitchen();
        // Create a custom countertop over the first two cabinets.
        s.execute(
            "countertop",
            &json!({"polygon": [[12.0, 12.8], [13.8, 12.8], [13.8, 13.4], [12.0, 13.4]], "elevation": 0.914, "thickness": 0.038}),
        )
        .unwrap();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
    }

    #[test]
    fn countertop_tool_invalid_thickness_reprompts() {
        let mut s = kitchen();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Thickness");
        typed(&mut s, "abc");
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
    }

    #[test]
    fn countertop_tool_thickness_zero_reprompts() {
        let mut s = kitchen();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Thickness");
        typed(&mut s, "0");
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
    }

    #[test]
    fn countertop_tool_overhang_too_large_reprompts() {
        let mut s = kitchen();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Overhang");
        typed(&mut s, "2");
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
    }

    #[test]
    fn countertop_tool_invalid_material_reprompts() {
        let mut s = kitchen();
        let before = s.doc().unwrap().clone();
        s.start("countertop").unwrap();
        click(&mut s, 12.0, 12.6);
        word(&mut s, "Material");
        typed(&mut s, "not a material");
        assert!(running(&s), "the tool stays at its prompt");
        assert_eq!(*s.doc().unwrap(), before);
        s.input(Input::Cancel).unwrap();
        assert!(!running(&s));
    }

    #[test]
    fn countertop_tool_clicks_middle_cabinet_of_run() {
        let mut s = kitchen();
        let n = undo_len(&s);
        s.start("countertop").unwrap();
        // Click cabinet 1 (at x=12.9), the middle of the two-cabinet run.
        click(&mut s, 12.9, 12.6);
        s.input(Input::Enter).unwrap();
        assert!(!running(&s));
        let ct = s.doc().unwrap().arch.countertops.clone();
        assert_eq!(ct.len(), 1);
        assert_eq!(ct[0].cabinets, vec![ArchId(0), ArchId(1)], "the run, not just the clicked cabinet");
        assert_eq!(undo_len(&s), n + 1);
    }
}
