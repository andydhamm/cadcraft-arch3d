//! Backsplash commands (phase 18): `backsplash`, `backsplash.edit`, `backsplash.delete`, and the
//! `{"backsplashes": true}` inspect rows. A backsplash is data (a counter or wall to follow, a
//! height, a thickness); its segments are recomputed from the model by `cadcraft_arch::backsplash`.
//! Interactively `backsplash` is one click on a counter and one Enter, finished through the JSON form.

use super::paint::with_materials;
use cadcraft_arch::backsplash::segments;
use cadcraft_arch::countertop::{self, CounterKey};
use cadcraft_arch::paint::effective_material;
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{
    ArchId, ArchModel, Backsplash, CabinetKind, CounterRef, MAX_BACKSPLASHES, MaterialRef, Paint, Surface, backsplash_handle, backsplash_label,
    cabinet_label, countertop_label, handle_json, wall_label,
};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map, Value, json};

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// Longest material key accepted.
const MAX_MATERIAL_KEY: usize = 128;
/// The height range of a backsplash above its counter (m).
const HEIGHT_RANGE: std::ops::RangeInclusive<f64> = 0.05..=2.0;

/// The command specs of this module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("backsplash", "Backsplash", |s, p| with_materials("backsplash", s, p, run_backsplash))
            .menu(&["Architecture", "Kitchen and Bath", "Backsplash"])
            .params("{run: \"cb0\" | \"ct0\"} | {wall: \"w0\", level?: name|index}, plus height?: 0.45 (0.05..2), top?: \"ceiling\", material?: key")
            .interactive(|_| Ok(Box::new(BacksplashM::default()))),
        CommandSpec::new("backsplash.edit", "Edit Backsplash", |s, p| with_materials("backsplash.edit", s, p, run_edit))
            .menu(&["Architecture", "Kitchen and Bath", "Edit Backsplash"])
            .params("{id: \"bs0\", height?: m, top?: \"ceiling\" | \"auto\", material?: key | null}"),
        CommandSpec::new("backsplash.delete", "Delete Backsplash", run_delete)
            .menu(&["Architecture", "Kitchen and Bath", "Delete", "Delete Backsplash"])
            .params("{id: \"bs0\"}"),
    ]
}

/// `prefix` + digits to an id.
fn label_id(raw: &str, prefix: &str) -> Option<ArchId> {
    let t = raw.trim().to_ascii_lowercase();
    t.strip_prefix(prefix)?.parse::<u32>().ok().map(ArchId)
}

fn given<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    p.get(key).filter(|v| !v.is_null())
}

fn text<'a>(cmd: &str, v: &'a Value, key: &str) -> Result<&'a str> {
    v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be a string")))
}

fn parse_height(cmd: &str, v: &Value) -> Result<f64> {
    v.as_f64().filter(|h| h.is_finite() && HEIGHT_RANGE.contains(h)).ok_or_else(|| bad(cmd, "`height` must be a number from 0.05 to 2 metres"))
}

fn parse_top(cmd: &str, v: &Value, auto_ok: bool) -> Result<bool> {
    match v.as_str().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("ceiling") => Ok(true),
        Some(s) if auto_ok && s.eq_ignore_ascii_case("auto") => Ok(false),
        _ => Err(bad(cmd, if auto_ok { "`top` must be \"ceiling\" or \"auto\"" } else { "`top` must be \"ceiling\"" })),
    }
}

fn parse_material(cmd: &str, v: &Value) -> Result<MaterialRef> {
    let raw = v.as_str().map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= MAX_MATERIAL_KEY);
    raw.and_then(MaterialRef::parse).ok_or_else(|| bad(cmd, "`material` must be a finish, a library material item or a #rrggbb colour"))
}

fn parse_level(cmd: &str, model: &ArchModel, v: &Value) -> Result<u32> {
    let err = || bad(cmd, "`level` must be a level name or index");
    match v {
        Value::Number(n) => n.as_u64().and_then(|i| u32::try_from(i).ok()).filter(|i| model.level(*i).is_some()).ok_or_else(err),
        Value::String(s) => {
            let t = s.trim();
            if let Some(i) = t.parse::<u32>().ok().filter(|i| model.level(*i).is_some()) {
                return Ok(i);
            }
            model.levels.iter().find(|l| l.name.eq_ignore_ascii_case(t)).map(|l| l.index).ok_or_else(|| bad(cmd, format!("unknown level `{s}`")))
        }
        _ => Err(err()),
    }
}

/// What a `run` names: the counter reference and its level.
fn parse_run(cmd: &str, model: &ArchModel, raw: &str) -> Result<(CounterRef, u32)> {
    if let Some(id) = label_id(raw, "cb") {
        let c = model.cabinets.iter().find(|c| c.id == id).ok_or_else(|| bad(cmd, format!("unknown cabinet `{raw}`")))?;
        if c.kind == CabinetKind::Wall || !countertop::outlines(model).iter().any(|o| o.cabinets.contains(&id)) {
            return Err(bad(cmd, format!("cabinet `{raw}` has no automatic counter")));
        }
        return Ok((CounterRef::Cabinet(id), c.level));
    }
    if let Some(id) = label_id(raw, "ct") {
        let ct = model.countertop(id).ok_or_else(|| bad(cmd, format!("unknown countertop `{raw}`")))?;
        return Ok((CounterRef::Countertop(id), ct.level));
    }
    Err(bad(cmd, format!("`run` must be a cabinet (\"cb0\") or a countertop (\"ct0\"), got `{raw}`")))
}

fn run_backsplash(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "backsplash";
    let model = s.doc()?.arch.clone();
    let mut b = Backsplash { id: ArchId(model.next_backsplash_id), ..Default::default() };
    match (given(p, "run"), given(p, "wall")) {
        (Some(run), None) => {
            let (counter, level) = parse_run(CMD, &model, text(CMD, run, "run")?)?;
            b.counter = Some(counter);
            b.level = level;
        }
        (None, Some(wall)) => {
            let raw = text(CMD, wall, "wall")?;
            let id = label_id(raw, "w").ok_or_else(|| bad(CMD, format!("unknown wall `{raw}`")))?;
            let w = model.wall(id).ok_or_else(|| bad(CMD, format!("unknown wall `{raw}`")))?;
            b.wall = Some(id);
            b.level = match given(p, "level") {
                Some(v) => parse_level(CMD, &model, v)?,
                None => w.base_level,
            };
        }
        _ => return Err(bad(CMD, "exactly one of `run` or `wall` is required")),
    }
    if let Some(v) = given(p, "height") {
        b.height = parse_height(CMD, v)?;
    }
    if let Some(v) = given(p, "top") {
        b.to_ceiling = parse_top(CMD, v, false)?;
    }
    let material = given(p, "material").map(|v| parse_material(CMD, v)).transpose()?;
    if model.backsplashes.len() >= MAX_BACKSPLASHES {
        return Err(bad(CMD, format!("a drawing holds at most {MAX_BACKSPLASHES} backsplashes")));
    }
    let n = segments(&model, &b).len();
    if n == 0 {
        return Err(bad(CMD, "no counter edge lies on a wall face"));
    }
    let doc = s.doc_mut()?;
    let layer = b.layer.clone();
    let id = doc.arch.push_backsplash(b);
    if let Some(m) = material {
        doc.arch.paints.insert(Surface::Backsplash(id).key(), Paint { material: Some(m), ..Default::default() });
    }
    doc.ensure_layer(&layer);
    doc.touch_arch();
    Ok(json!({ "backsplash": backsplash_label(id), "handle": handle_json(backsplash_handle(id)), "segments": n }))
}

/// The keywords of the interactive tool.
const KEYWORDS: [&str; 2] = ["Height", "Material"];
/// The keyword of the height prompt that runs the backsplash up to the ceiling.
const CEILING: &str = "Ceiling";
const NO_COUNTER: &str = "No counter there: click on a countertop or a cabinet with one.";

/// An engine refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// Even-odd point in polygon.
fn inside(p: Vec2, ring: &[Vec2]) -> bool {
    let mut hit = false;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            hit = !hit;
        }
    }
    hit
}

/// The counter under the plan point `p` on the shown level (the lowest level when none is chosen).
fn counter_at(model: &ArchModel, p: Vec2) -> Option<CounterRef> {
    countertop::outlines(model)
        .into_iter()
        .filter(|o| model.plan_level.is_none_or(|l| o.level == l) && inside(p, &o.ring))
        .min_by_key(|o| o.level)
        .and_then(|o| match o.key? {
            CounterKey::Auto(id) => Some(CounterRef::Cabinet(id)),
            CounterKey::Custom(id) => Some(CounterRef::Countertop(id)),
        })
}

/// What the tool is asking for besides the counter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asking {
    Height,
    Material,
}

/// The interactive `backsplash` tool: a click on a counter, optional keywords, Enter.
#[derive(Default)]
struct BacksplashM {
    click: Option<Vec2>,
    height: Option<f64>,
    to_ceiling: bool,
    material: Option<String>,
    asking: Option<Asking>,
}

impl BacksplashM {
    fn make(&self, s: &mut Session) -> Result<Step> {
        let Some(pt) = self.click else {
            return Err(EngineError::Other("Click a countertop first.".into()));
        };
        let counter = counter_at(&s.doc()?.arch, pt).ok_or_else(|| EngineError::Other(NO_COUNTER.into()))?;
        let run = match counter {
            CounterRef::Cabinet(id) => cabinet_label(id),
            CounterRef::Countertop(id) => countertop_label(id),
        };
        let mut params = Map::new();
        params.insert("run".into(), json!(run));
        if let Some(h) = self.height {
            params.insert("height".into(), json!(h));
        }
        if self.to_ceiling {
            params.insert("top".into(), json!("ceiling"));
        }
        if let Some(m) = &self.material {
            params.insert("material".into(), json!(m));
        }
        s.execute("backsplash", &Value::Object(params)).map(|_| Step::Done).map_err(retry)
    }

    /// Take the answer to the height or material prompt.
    fn answer(&mut self, which: Asking, text: &str) -> Result<Step> {
        const CMD: &str = "backsplash";
        let text = text.trim();
        match which {
            Asking::Height => {
                if Prompt::new("", Accept::TEXT).kw(&[CEILING]).match_keyword(text).is_some() {
                    self.to_ceiling = true;
                    self.height = None;
                } else {
                    let h = text.parse::<f64>().ok().map_or(Value::Null, |h| json!(h));
                    self.height = Some(parse_height(CMD, &h).map_err(retry)?);
                    self.to_ceiling = false;
                }
            }
            Asking::Material => {
                parse_material(CMD, &json!(text)).map_err(retry)?;
                self.material = Some(text.to_string());
            }
        }
        self.asking = None;
        Ok(Step::Continue)
    }
}

impl Interactive for BacksplashM {
    fn name(&self) -> &'static str {
        "backsplash"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.asking {
            Some(Asking::Height) => {
                let current = match (self.to_ceiling, self.height) {
                    (true, _) => CEILING.to_string(),
                    (false, h) => h.unwrap_or(Backsplash::default().height).to_string(),
                };
                Prompt::new("Specify backsplash height", Accept::NUMBER).kw(&[CEILING]).default(current)
            }
            Some(Asking::Material) => {
                let p = Prompt::new("Enter backsplash material", Accept::TEXT);
                match &self.material {
                    Some(m) => p.default(m.clone()),
                    None => p,
                }
            }
            None if self.click.is_none() => Prompt::new("Select a countertop", Accept::POINT).kw(&KEYWORDS),
            None => Prompt::new("Press Enter to make the backsplash, or click another countertop", Accept::POINT).kw(&KEYWORDS),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Some(which) = self.asking {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking = None;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.answer(which, &t),
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(pt) => {
                if counter_at(&s.doc()?.arch, pt).is_none() {
                    return Err(EngineError::Other(NO_COUNTER.into()));
                }
                self.click = Some(pt);
                Ok(Step::Continue)
            }
            Input::Enter => self.make(s),
            Input::Keyword(t) | Input::Text(t) => {
                match Prompt::new("", Accept::TEXT).kw(&KEYWORDS).match_keyword(&t).as_deref() {
                    Some("Height") => self.asking = Some(Asking::Height),
                    Some("Material") => self.asking = Some(Asking::Material),
                    _ if t.trim().is_empty() => return self.make(s),
                    _ => return Err(EngineError::Other("Click a countertop or choose Height or Material.".into())),
                }
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(counter) = counter_at(&d.arch, cursor).or_else(|| self.click.and_then(|p| counter_at(&d.arch, p))) else {
            return Vec::new();
        };
        let level = match counter {
            CounterRef::Cabinet(id) => d.arch.cabinets.iter().find(|c| c.id == id).map(|c| c.level),
            CounterRef::Countertop(id) => d.arch.countertop(id).map(|c| c.level),
        };
        let b = Backsplash { counter: Some(counter), level: level.unwrap_or(0), ..Default::default() };
        segments(&d.arch, &b)
            .iter()
            .map(|g| {
                // The room lies to the left of `a -> b`.
                let along = g.b - g.a;
                let out = along.perp() * (b.thickness / along.len().max(f64::EPSILON));
                lwpoly([g.a, g.b, g.b + out, g.a + out].into_iter().map(PolyVertex::new).collect(), true)
            })
            .collect()
    }
}

fn parse_bs_id(cmd: &str, model: &ArchModel, p: &Value) -> Result<ArchId> {
    let raw = str_param(p, "id").ok_or_else(|| bad(cmd, "`id` (\"bs0\") is required"))?;
    let id = label_id(raw, "bs").ok_or_else(|| bad(cmd, format!("unknown backsplash `{raw}`")))?;
    if model.backsplash(id).is_none() {
        return Err(bad(cmd, format!("unknown backsplash `{raw}`")));
    }
    Ok(id)
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "backsplash.edit";
    let model = s.doc()?.arch.clone();
    let id = parse_bs_id(CMD, &model, p)?;
    let mut b = model.backsplash(id).cloned().ok_or_else(|| bad(CMD, "unknown backsplash"))?;
    if let Some(v) = given(p, "height") {
        b.height = parse_height(CMD, v)?;
    }
    if let Some(v) = given(p, "top") {
        b.to_ceiling = parse_top(CMD, v, true)?;
    }
    // `Some(None)` removes the paint, `Some(Some(m))` sets it.
    let material = match p.get("material") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => Some(Some(parse_material(CMD, v)?)),
    };
    let doc = s.doc_mut()?;
    if let Some(slot) = doc.arch.backsplashes.iter_mut().find(|x| x.id == id) {
        *slot = b;
    }
    match material {
        Some(Some(m)) => {
            doc.arch.paints.insert(Surface::Backsplash(id).key(), Paint { material: Some(m), ..Default::default() });
        }
        Some(None) => {
            doc.arch.paints.remove(&Surface::Backsplash(id).key());
        }
        None => {}
    }
    doc.touch_arch();
    Ok(doc.arch.backsplash(id).map_or(Value::Null, |b| row(&doc.arch, b)))
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "backsplash.delete";
    let model = s.doc()?.arch.clone();
    let id = parse_bs_id(CMD, &model, p)?;
    let doc = s.doc_mut()?;
    doc.arch.backsplashes.retain(|b| b.id != id);
    doc.arch.paints.remove(&Surface::Backsplash(id).key());
    doc.touch_arch();
    Ok(json!({ "deleted": [backsplash_label(id)] }))
}

fn row(model: &ArchModel, b: &Backsplash) -> Value {
    let counter = b.counter.map(|c| match c {
        CounterRef::Cabinet(id) => cabinet_label(id),
        CounterRef::Countertop(id) => countertop_label(id),
    });
    let segs: Vec<Value> = segments(model, b)
        .iter()
        .map(|s| json!({ "from": [s.a.x, s.a.y], "to": [s.b.x, s.b.y], "wall": wall_label(s.wall), "bottom": s.bottom, "top": s.top }))
        .collect();
    json!({
        "id": backsplash_label(b.id), "handle": handle_json(backsplash_handle(b.id)), "level": b.level,
        "counter": counter, "wall": b.wall.map(wall_label), "height": b.height, "toCeiling": b.to_ceiling,
        "thickness": b.thickness, "segments": segs,
        "material": effective_material(model, &Surface::Backsplash(b.id)), "layer": b.layer,
    })
}

/// Add the `backsplashes` rows to `out` when `p` asks for them, and a `backsplash` flag to every
/// `cabinets` row already in `out`. Read-only.
pub(crate) fn inspect_backsplashes(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("backsplashes").and_then(Value::as_bool) == Some(true) {
        let rows: Vec<Value> = model.backsplashes.iter().map(|b| row(model, b)).collect();
        out.insert("backsplashes".to_string(), Value::Array(rows));
    }
    if let Some(Value::Array(rows)) = out.get_mut("cabinets") {
        for (r, c) in rows.iter_mut().zip(model.cabinets.iter()) {
            if let Value::Object(obj) = r {
                obj.insert("backsplash".to_string(), Value::Bool(!c.backsplash_off));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{Cabinet, Level, Wall};
    use cadcraft_geom::Vec2;

    fn cab(kind: CabinetKind, x0: f64, elevation: f64) -> Cabinet {
        let base = kind == CabinetKind::Base;
        Cabinet {
            kind,
            position: Vec2::new(x0 + 0.3, 0.0),
            width: 0.6,
            depth: if base { 0.6 } else { 0.33 },
            height: if base { 0.876 } else { 0.7 },
            elevation,
            doors: 1,
            counter: base,
            counter_thickness: 0.038,
            counter_overhang: 0.025,
            ..Default::default()
        }
    }

    /// A wall whose room face is y = 0, base cabinets cb0..cb2 (x 0.6..2.4) and a wall cabinet cb3
    /// over the first.
    fn kitchen() -> Session {
        let mut s = Session::new();
        {
            let mut d = s.doc_mut().unwrap();
            if d.arch.levels.is_empty() {
                d.arch.levels.push(Level::default());
            }
            d.arch.push_wall(Wall::new(Vec2::new(0.0, -0.1), Vec2::new(6.0, -0.1), 0.2));
            for i in 0..3 {
                d.arch.push_cabinet(cab(CabinetKind::Base, 0.6 + 0.6 * f64::from(i), 0.0));
            }
            d.arch.push_cabinet(cab(CabinetKind::Wall, 0.6, 1.372));
            d.touch_arch();
        }
        s
    }

    fn undo_len(s: &Session) -> usize {
        s.state().map(|st| st.undo.len()).unwrap_or_default()
    }

    fn near(v: &Value, want: f64) -> bool {
        v.as_f64().is_some_and(|x| (x - want).abs() < 1e-6)
    }

    fn inspect(s: &mut Session) -> Value {
        s.execute("arch.inspect", &json!({ "backsplashes": true, "cabinets": true })).unwrap()
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    fn message(s: &Session) -> String {
        s.current_prompt().map(|p| p.message).unwrap_or_default()
    }

    #[test]
    fn backsplash_tool_follows_the_clicked_counter() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        assert!(s.doc().unwrap().arch.backsplashes.is_empty(), "the click alone makes nothing");
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "done");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.backsplashes.is_empty(), "one undo takes it back");
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Enter).unwrap();
        let b = s.doc().unwrap().arch.backsplashes[0].clone();
        assert!(matches!(b.counter, Some(CounterRef::Cabinet(_))));
        assert_eq!((b.height, b.to_ceiling), (Backsplash::default().height, false));
        // A detached (custom) countertop is followed by its own id.
        let mut s = kitchen();
        s.execute("countertop.detach", &json!({ "run": "cb0" })).unwrap();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Enter).unwrap();
        assert_eq!(inspect(&mut s)["backsplashes"][0]["counter"], "ct0");
        assert!(s.execute("backsplash", &json!({})).is_err(), "no params is still refused");
    }

    #[test]
    fn backsplash_tool_keywords_set_height_and_material() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Keyword("Height".into())).unwrap();
        let _ = s.input(Input::Text("9".into()));
        assert!(message(&s).contains("height"), "a height out of range asks again");
        s.input(Input::Text("0.3".into())).unwrap();
        s.input(Input::Keyword("Material".into())).unwrap();
        s.input(Input::Text("material-marble".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert!(near(&v["backsplashes"][0]["height"], 0.3));
        assert_eq!(v["backsplashes"][0]["material"], "item:material-marble");
        s.start("backsplash").unwrap();
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Keyword("Ceiling".into())).unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Enter).unwrap();
        assert_eq!(inspect(&mut s)["backsplashes"][1]["toCeiling"], true);
    }

    #[test]
    fn backsplash_tool_reprompts_away_from_counters() {
        let mut s = kitchen();
        let n = undo_len(&s);
        s.start("backsplash").unwrap();
        let _ = s.input(Input::Point(Vec2::new(4.0, 3.0)));
        let _ = s.input(Input::Enter);
        assert!(message(&s).contains("countertop"), "still asking for a counter");
        assert!(s.doc().unwrap().arch.backsplashes.is_empty());
        let _ = s.input(Input::Cancel);
        assert!(s.current_prompt().is_none());
        assert_eq!(undo_len(&s), n, "Escape leaves nothing");
        // A refusal (no wall behind the counter) keeps the tool at its prompt.
        s.doc_mut().unwrap().arch.walls.clear();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        let _ = s.input(Input::Enter);
        assert!(s.current_prompt().is_some(), "refusal is a re-prompt");
        assert!(s.doc().unwrap().arch.backsplashes.is_empty());
    }

    #[test]
    fn create_edit_delete_single_undo_steps() {
        let mut s = kitchen();
        let n = undo_len(&s);
        let r = s.execute("backsplash", &json!({ "run": "cb0" })).unwrap();
        assert_eq!(r["backsplash"], "bs0");
        assert_eq!(r["segments"], 2);
        assert!(r["handle"].is_string());
        assert_eq!(undo_len(&s), n + 1);
        assert!(s.doc().unwrap().layer("A-FLOR-CASE").is_some());
        let r = s.execute("backsplash.edit", &json!({ "id": "bs0", "top": "ceiling" })).unwrap();
        assert_eq!(r["toCeiling"], true);
        assert!(r["segments"].as_array().unwrap().iter().all(|g| near(&g["top"], 2.4)));
        assert_eq!(undo_len(&s), n + 2);
        let r = s.execute("backsplash.edit", &json!({ "id": "bs0", "top": "auto", "height": 0.3 })).unwrap();
        assert_eq!(r["toCeiling"], false);
        let tops: Vec<f64> = r["segments"].as_array().unwrap().iter().filter_map(|g| g["top"].as_f64()).collect();
        assert!((tops[0] - 1.372).abs() < 1e-6 && (tops[1] - 1.214).abs() < 1e-6, "{tops:?}");
        assert_eq!(undo_len(&s), n + 3);
        let r = s.execute("backsplash.delete", &json!({ "id": "bs0" })).unwrap();
        assert_eq!(r["deleted"], json!(["bs0"]));
        assert_eq!(undo_len(&s), n + 4);
        assert!(s.doc().unwrap().arch.backsplashes.is_empty());
        // Undo brings each step back.
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.backsplashes.len(), 1);
        // By wall: a second backsplash on the same face.
        let r = s.execute("backsplash", &json!({ "wall": "w0", "height": 0.3 })).unwrap();
        assert_eq!(r["backsplash"], "bs1");
        assert_eq!(r["segments"], 2);
    }

    #[test]
    fn material_param_writes_the_paint() {
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "run": "cb0", "material": "material-marble" })).unwrap();
        let d = s.doc().unwrap();
        let paint = d.arch.paints.get("backsplash/bs0").unwrap();
        assert_eq!(paint.material, Some(MaterialRef::Item("material-marble".into())));
        assert_eq!(paint.tint, None);
        drop(d);
        let v = inspect(&mut s);
        assert_eq!(v["backsplashes"][0]["material"], "item:material-marble");
        s.execute("backsplash.edit", &json!({ "id": "bs0", "material": "#c04020" })).unwrap();
        assert_eq!(inspect(&mut s)["backsplashes"][0]["material"], "colour:#c04020");
        s.execute("backsplash.edit", &json!({ "id": "bs0", "height": 0.5 })).unwrap();
        assert_eq!(inspect(&mut s)["backsplashes"][0]["material"], "colour:#c04020");
        s.execute("backsplash.edit", &json!({ "id": "bs0", "material": null })).unwrap();
        assert!(s.doc().unwrap().arch.paints.is_empty());
        assert_eq!(inspect(&mut s)["backsplashes"][0]["material"], "default:backsplash");
        s.execute("backsplash.edit", &json!({ "id": "bs0", "material": "siding" })).unwrap();
        s.execute("backsplash.delete", &json!({ "id": "bs0" })).unwrap();
        assert!(s.doc().unwrap().arch.paints.is_empty(), "delete removes the paint too");
    }

    #[test]
    fn backsplash_refusals_leave_nothing() {
        let mut s = kitchen();
        let before = s.doc().unwrap().arch.clone();
        let n = undo_len(&s);
        let bad_calls = [
            json!({}),
            json!({ "run": "cb0", "wall": "w0" }),
            json!({ "run": "cb9" }),
            json!({ "run": "ct0" }),
            json!({ "run": "cb3" }),
            json!({ "run": "nonsense" }),
            json!({ "run": 3 }),
            json!({ "wall": "w9" }),
            json!({ "wall": "w0", "level": "attic" }),
            json!({ "run": "cb0", "height": 0.04 }),
            json!({ "run": "cb0", "height": 2.5 }),
            json!({ "run": "cb0", "height": "tall" }),
            json!({ "run": "cb0", "height": [0.4] }),
            json!({ "run": "cb0", "top": "roof" }),
            json!({ "run": "cb0", "material": "" }),
            json!({ "run": "cb0", "material": "#12" }),
            json!({ "run": "cb0", "material": 5 }),
        ];
        for call in &bad_calls {
            assert!(s.execute("backsplash", call).is_err(), "{call}");
        }
        for call in [json!({}), json!({ "id": "bs0" }), json!({ "id": "w0" })] {
            assert!(s.execute("backsplash.edit", &call).is_err(), "{call}");
            assert!(s.execute("backsplash.delete", &call).is_err(), "{call}");
        }
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_len(&s), n);
        // A counter with no wall behind it: no edge lies on a wall face.
        s.doc_mut().unwrap().arch.walls.clear();
        let err = s.execute("backsplash", &json!({ "run": "cb0" })).unwrap_err().to_string();
        assert!(err.contains("no counter edge lies on a wall face"), "{err}");
        // Bad edits leave an existing backsplash alone.
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "run": "cb0" })).unwrap();
        let before = s.doc().unwrap().arch.clone();
        assert!(s.execute("backsplash.edit", &json!({ "id": "bs0", "height": 9.0 })).is_err());
        assert!(s.execute("backsplash.edit", &json!({ "id": "bs0", "top": "floor" })).is_err());
        assert!(s.execute("backsplash.edit", &json!({ "id": "bs0", "material": "" })).is_err());
        assert_eq!(s.doc().unwrap().arch, before);
        // The cap.
        s.doc_mut().unwrap().arch.backsplashes = vec![Backsplash::default(); MAX_BACKSPLASHES];
        assert!(s.execute("backsplash", &json!({ "run": "cb0" })).is_err());
    }

    #[test]
    fn inspect_backsplash_rows() {
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "run": "cb0", "material": "material-marble" })).unwrap();
        s.execute("cabinet.edit", &json!({ "id": "cb2", "backsplash": false })).unwrap();
        let v = inspect(&mut s);
        let rows = v["backsplashes"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r["id"], "bs0");
        assert!(r["handle"].is_string());
        assert_eq!(r["level"], 0);
        assert_eq!(r["counter"], "cb0");
        assert_eq!(r["wall"], Value::Null);
        assert!(near(&r["height"], 0.45) && near(&r["thickness"], 0.01));
        assert_eq!(r["toCeiling"], false);
        assert_eq!(r["material"], "item:material-marble");
        assert_eq!(r["layer"], "A-FLOR-CASE");
        let segs = r["segments"].as_array().unwrap();
        assert_eq!(segs.len(), 2, "{segs:?}");
        assert!(near(&segs[0]["top"], 1.372) && near(&segs[1]["top"], 1.364));
        assert!(near(&segs[0]["bottom"], 0.914));
        assert_eq!(segs[0]["wall"], "w0");
        assert!(near(&segs[0]["from"][0], 0.6) && near(&segs[1]["to"][0], 1.8), "cb2 is off: {segs:?}");
        assert!(near(&segs[0]["from"][1], 0.0) && near(&segs[0]["to"][1], 0.0));
        let cabs = v["cabinets"].as_array().unwrap();
        let flags: Vec<bool> = cabs.iter().filter_map(|c| c["backsplash"].as_bool()).collect();
        assert_eq!(flags, vec![true, true, false, true]);
        // By wall.
        s.execute("backsplash", &json!({ "wall": "w0" })).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["backsplashes"][1]["wall"], "w0");
        assert_eq!(v["backsplashes"][1]["counter"], Value::Null);
        // Without the flag there are no backsplash rows.
        let v = s.execute("arch.inspect", &json!({ "cabinets": true })).unwrap();
        assert!(v.get("backsplashes").is_none());
        assert_eq!(v["cabinets"][0]["backsplash"], true);
    }

    #[test]
    fn backsplash_edit_removes_paint_with_null_material() {
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "run": "cb0", "material": "material-marble" })).unwrap();
        assert!(s.doc().unwrap().arch.paints.contains_key("backsplash/bs0"));

        // Edit with null material removes the paint entry
        s.execute("backsplash.edit", &json!({ "id": "bs0", "material": null })).unwrap();
        assert!(!s.doc().unwrap().arch.paints.contains_key("backsplash/bs0"));

        // Edit with a new material adds it back
        s.execute("backsplash.edit", &json!({ "id": "bs0", "material": "siding" })).unwrap();
        assert!(s.doc().unwrap().arch.paints.contains_key("backsplash/bs0"));
    }

    #[test]
    fn backsplash_delete_removes_paint() {
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "run": "cb0", "material": "material-marble" })).unwrap();
        assert!(s.doc().unwrap().arch.paints.contains_key("backsplash/bs0"));

        s.execute("backsplash.delete", &json!({ "id": "bs0" })).unwrap();
        assert!(s.doc().unwrap().arch.backsplashes.is_empty());
        assert!(!s.doc().unwrap().arch.paints.contains_key("backsplash/bs0"));
    }

    #[test]
    fn backsplash_tool_enter_at_height_prompt_uses_default() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Enter).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert!(near(&v["backsplashes"][0]["height"], Backsplash::default().height));
    }

    #[test]
    fn backsplash_tool_keywords_are_case_insensitive() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Keyword("height".into())).unwrap();
        s.input(Input::Text("0.3".into())).unwrap();
        s.input(Input::Keyword("material".into())).unwrap();
        s.input(Input::Text("siding".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert!(near(&v["backsplashes"][0]["height"], 0.3));
        assert_eq!(v["backsplashes"][0]["material"], "finish:siding");
    }

    #[test]
    fn backsplash_tool_second_click_wins() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 0.9, 0.3);
        click(&mut s, 2.1, 0.3);
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["backsplashes"][0]["counter"], "cb0");
    }

    #[test]
    fn backsplash_tool_invalid_material_reprompts() {
        let mut s = kitchen();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Keyword("Material".into())).unwrap();
        // A material key longer than 128 chars is always rejected.
        let long = "a".repeat(129);
        let _ = s.input(Input::Text(long.into()));
        assert!(message(&s).contains("material"), "an invalid material asks again");
        s.input(Input::Text("siding".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["backsplashes"][0]["material"], "finish:siding");
    }

    #[test]
    fn backsplash_tool_does_not_affect_wall_backsplashes() {
        let mut s = kitchen();
        s.execute("backsplash", &json!({ "wall": "w0", "height": 0.3 })).unwrap();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        let rows = v["backsplashes"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["wall"], "w0");
        assert_eq!(rows[1]["counter"], "cb0");
    }

    #[test]
    fn backsplash_tool_detached_counter_with_keywords() {
        let mut s = kitchen();
        s.execute("countertop.detach", &json!({ "run": "cb0" })).unwrap();
        s.start("backsplash").unwrap();
        click(&mut s, 1.5, 0.3);
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("0.6".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let v = inspect(&mut s);
        assert_eq!(v["backsplashes"][0]["counter"], "ct0");
        assert!(near(&v["backsplashes"][0]["height"], 0.6));
    }
}
