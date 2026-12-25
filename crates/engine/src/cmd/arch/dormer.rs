//! `dormer`, `skylight`, their `.edit` and `.delete`, and the `dormers` rows of `arch.inspect`.

use cadcraft_arch::dormer::{Built, build, resolve};
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchId, ArchModel, DORMER_LAYER, Dormer, DormerKind, MAX_DORMERS, dormer_handle, dormer_label, handle_json, roof_label};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// Wall heights tried in turn when none is given and the usual one does not fit the roof (metres).
const LOWER: [f64; 5] = [1.0, 0.8, 0.6, 0.45, 0.3];

fn number(cmd: &str, p: &Value, key: &str, slot: &mut f64) -> Result<bool> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(false) };
    *slot = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number")))?;
    Ok(true)
}

fn at_param(cmd: &str, p: &Value) -> Result<Option<Vec2>> {
    match p.get("at").filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => crate::cmd::point_value(v).filter(|p| p.is_finite()).map(Some).ok_or_else(|| bad(cmd, "`at` must be [x, y] of finite numbers")),
    }
}

/// The parameters every kind takes; `length` is a skylight's.
const SIZES: [&str; 9] = ["width", "wallHeight", "pitch", "rise", "overhang", "wallThickness", "windowWidth", "windowHeight", "length"];

fn known(cmd: &str, p: &Value, own: &[&str]) -> Result<()> {
    let obj = p.as_object().ok_or_else(|| bad(cmd, "parameters must be an object"))?;
    match obj.keys().find(|k| !own.contains(&k.as_str()) && !SIZES.contains(&k.as_str())) {
        Some(k) => Err(bad(cmd, format!("unknown parameter `{k}`"))),
        None => Ok(()),
    }
}

/// Take the sizes in `p`.
fn sizes(cmd: &str, p: &Value, d: &mut Dormer) -> Result<()> {
    if d.kind == DormerKind::Skylight {
        number(cmd, p, "width", &mut d.width)?;
        number(cmd, p, "length", &mut d.window_height)?;
        return Ok(());
    }
    number(cmd, p, "width", &mut d.width)?;
    number(cmd, p, "wallHeight", &mut d.wall_height)?;
    number(cmd, p, "pitch", &mut d.pitch)?;
    number(cmd, p, "rise", &mut d.rise)?;
    number(cmd, p, "overhang", &mut d.overhang)?;
    number(cmd, p, "wallThickness", &mut d.wall_thickness)?;
    number(cmd, p, "windowWidth", &mut d.window_width)?;
    number(cmd, p, "windowHeight", &mut d.window_height)?;
    Ok(())
}

/// Whether `d` stands beside the other dormers, or why it does not.
fn stands(model: &ArchModel, d: &Dormer) -> std::result::Result<Built, String> {
    let mut trial = model.clone();
    match trial.dormers.iter_mut().find(|x| x.id == d.id) {
        Some(x) => *x = d.clone(),
        None => trial.dormers.push(d.clone()),
    }
    // The new one goes last, so it is the one refused.
    trial.dormers.sort_by_key(|x| x.id == d.id);
    resolve(&trial).pop().map_or_else(|| Err("no roof".to_string()), |(_, b)| b)
}

/// `d` with what `p` leaves open fitted to the roof under it: the main roof's pitch, and side walls (with
/// the window in them) as high as there is room for.
fn fitted(model: &ArchModel, d: Dormer, p: &Value) -> std::result::Result<Dormer, String> {
    fit(model, d.clone(), p).map_err(|e| advised(model, &d, e))
}

/// `why` a dormer does not fit its slope, with the changes that would each make it fit.
fn advised(model: &ArchModel, d: &Dormer, why: String) -> String {
    if !why.contains("does not fit on the roof plane") {
        return why;
    }
    // The first of 50 even steps from `from` to `to` at which it fits, kept to whole centimetres.
    let first = |from: f64, to: f64, with: &dyn Fn(f64) -> Dormer| {
        let step = |k: u32| ((from + (to - from) * f64::from(k) / 50.0) * 100.0).floor() / 100.0;
        (1..=50).map(step).find(|v| stands(model, &with(*v)).is_ok())
    };
    let upto = |name: &str, v: Option<f64>| v.map(|v| format!("`{name}` {v}"));
    let host = model.roofs.iter().filter(|r| r.level == d.level).flat_map(|r| &r.planes).find(|q| cadcraft_geom::point_in_polygon(&q.ring, d.at));
    let down = host.map_or(Vec2::ZERO, |q| -Vec2::new(q.base_edge[2] - q.base_edge[0], q.base_edge[3] - q.base_edge[1]).normalized().perp());
    let moved = |by: f64| Dormer { at: d.at + down * by, ..d.clone() };
    let skylight = d.kind == DormerKind::Skylight;
    let ways = [
        if skylight { None } else { upto("wallHeight", first(d.wall_height, 0.0, &|v| Dormer { wall_height: v, ..d.clone() })) },
        if skylight { None } else { upto("pitch", first(d.pitch, 0.0, &|v| Dormer { pitch: v, ..d.clone() })) },
        upto("width", first(d.width, 0.2, &|v| Dormer { width: v, ..d.clone() })),
        if skylight { upto("length", first(d.window_height, 0.2, &|v| Dormer { window_height: v, ..d.clone() })) } else { None },
        first(0.0, 3.0, &moved)
            .filter(|by| *by > 0.0)
            .map(|by| (moved(by).at, by))
            .map(|(at, by)| format!("`at` [{:.2}, {:.2}], {by} m down the slope", at.x, at.y)),
        first(0.0, 3.0, &|by| moved(-by))
            .filter(|by| *by > 0.0)
            .map(|by| (moved(-by).at, by))
            .map(|(at, by)| format!("`at` [{:.2}, {:.2}], {by} m up the slope", at.x, at.y)),
    ];
    let ways: Vec<String> = ways.into_iter().flatten().collect();
    if ways.is_empty() { format!("{why}; make it smaller, lower or flatter") } else { format!("{why}; it would fit with {}", ways.join(", or ")) }
}

fn fit(model: &ArchModel, mut d: Dormer, p: &Value) -> std::result::Result<Dormer, String> {
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    let host = model.roofs.iter().filter(|r| r.level == d.level).flat_map(|r| &r.planes);
    let slope = host.filter(|q| cadcraft_geom::point_in_polygon(&q.ring, d.at)).map(|q| q.slope).next();
    if let Some(slope) = slope.filter(|_| !given("pitch")) {
        match d.kind {
            DormerKind::Gable | DormerKind::Hip => d.pitch = (slope * 12.0).clamp(3.0, 14.0),
            DormerKind::Shed => d.pitch = d.pitch.min(slope * 6.0),
            _ => {}
        }
    }
    let first = match stands(model, &d) {
        Ok(_) => return Ok(d),
        Err(e) => e,
    };
    if d.kind == DormerKind::Eyebrow && !given("windowHeight") {
        // A low wave has room for a low window, or for none.
        let low = [0.2, 0.0].map(|window_height| Dormer { window_height, ..d.clone() });
        return low.into_iter().find(|d| stands(model, d).is_ok()).ok_or(first);
    }
    if d.kind == DormerKind::Skylight || d.kind == DormerKind::Eyebrow || given("wallHeight") {
        return Err(first);
    }
    let window = d.window_height;
    for wall in LOWER {
        let lower = Dormer { wall_height: wall, window_height: if given("windowHeight") { window } else { window.min(wall - 0.12) }, ..d.clone() };
        if stands(model, &lower).is_ok() {
            return Ok(lower);
        }
    }
    Err(first)
}

/// `level`: a level's name or index; when not given, the highest one with a roof over `at`.
fn level_of(cmd: &str, model: &ArchModel, p: &Value, at: Vec2) -> Result<u32> {
    let named = match p.get("level").filter(|v| !v.is_null()) {
        None => None,
        Some(Value::String(s)) => Some(model.levels.iter().find(|l| l.name.eq_ignore_ascii_case(s.trim())).map(|l| l.index)),
        Some(v) => Some(v.as_u64().and_then(|i| u32::try_from(i).ok()).filter(|i| model.level(*i).is_some())),
    };
    if let Some(found) = named {
        return found.ok_or_else(|| bad(cmd, "unknown level"));
    }
    let over = |r: &&cadcraft_doc::arch::Roof| r.planes.iter().any(|q| cadcraft_geom::point_in_polygon(&q.ring, at));
    let level = model.roofs.iter().filter(over).map(|r| r.level).max();
    level.ok_or_else(|| bad(cmd, "there is no roof there: make one with Roof Automatic first"))
}

/// A row of `arch.inspect {"dormers": true}`.
fn row(d: &Dormer, built: &std::result::Result<Built, String>) -> Value {
    let mut out = json!({
        "id": dormer_label(d.id), "handle": handle_json(dormer_handle(d.id)), "level": d.level, "at": [d.at.x, d.at.y],
        "kind": d.kind.key(), "width": d.width, "built": built.is_ok(),
    });
    if d.kind == DormerKind::Skylight {
        out["length"] = json!(d.window_height);
    } else {
        for (key, v) in [
            ("wallHeight", d.wall_height),
            ("overhang", d.overhang),
            ("wallThickness", d.wall_thickness),
            ("windowWidth", d.window_width),
            ("windowHeight", d.window_height),
        ] {
            out[key] = json!(v);
        }
        if d.kind.is_curved() {
            out["rise"] = json!(d.rise);
        } else {
            out["pitch"] = json!(d.pitch);
        }
    }
    match built {
        Ok(b) => {
            out["roof"] = json!(roof_label(b.roof));
            out["hole"] = b.hole.iter().map(|p| json!([p.x, p.y])).collect();
        }
        Err(e) => out["problem"] = json!(e),
    }
    out
}

/// `arch.inspect {"dormers": true}`: every dormer and skylight, with why one does not stand.
pub(crate) fn inspect_dormers(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("dormers").and_then(Value::as_bool) == Some(true) {
        let rows = model.dormers.iter().zip(resolve(model)).map(|(d, (_, b))| row(d, &b));
        out.insert("dormers".to_string(), rows.collect());
    }
}

/// Change the dormers with `f`, with the ceilings under the roof of `level` seated again.
fn change<T>(s: &mut Session, level: u32, f: impl FnOnce(&mut ArchModel) -> T) -> Result<T> {
    let doc = s.doc_mut()?;
    doc.ensure_layer(DORMER_LAYER);
    let seated = cadcraft_arch::ceiling::seated_ceiling_items(&doc.arch, level);
    let out = f(&mut doc.arch);
    cadcraft_arch::ceiling::reseat(&mut doc.arch, &seated);
    doc.touch_arch();
    Ok(out)
}

fn add(s: &mut Session, cmd: &str, p: &Value, kind: DormerKind) -> Result<Value> {
    let model = &s.doc()?.arch;
    if model.dormers.len() >= MAX_DORMERS {
        return Err(bad(cmd, format!("at most {MAX_DORMERS} dormers and skylights are allowed")));
    }
    let at = at_param(cmd, p)?.ok_or_else(|| bad(cmd, "`at` is required: the middle of the front, in plan"))?;
    let mut d = Dormer { id: ArchId(model.next_dormer_id), at, level: level_of(cmd, model, p, at)?, ..Dormer::of(kind) };
    sizes(cmd, p, &mut d)?;
    let d = fitted(model, d, p).map_err(|e| bad(cmd, e))?;
    let id = change(s, d.level, |m| m.push_dormer(d))?;
    reply(s, id)
}

fn reply(s: &Session, id: ArchId) -> Result<Value> {
    let model = &s.doc()?.arch;
    let built = resolve(model).into_iter().find(|(i, _)| *i == id).map(|(_, b)| b);
    Ok(model.dormer(id).zip(built).map_or(Value::Null, |(d, b)| row(d, &b)))
}

fn run_dormer(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dormer";
    known(cmd, p, &["at", "kind", "level"])?;
    let kind = match p.get("kind").filter(|v| !v.is_null()) {
        None => DormerKind::Gable,
        Some(v) => v
            .as_str()
            .and_then(DormerKind::parse)
            .filter(|k| *k != DormerKind::Skylight)
            .ok_or_else(|| bad(cmd, "`kind` must be gable, hip, shed, arched or eyebrow"))?,
    };
    add(s, cmd, p, kind)
}

fn run_skylight(s: &mut Session, p: &Value) -> Result<Value> {
    known("skylight", p, &["at", "level"])?;
    add(s, "skylight", p, DormerKind::Skylight)
}

/// `dm3` (or a bare number) to an id of the drawing.
fn parse_id(cmd: &str, model: &ArchModel, p: &Value) -> Result<ArchId> {
    let raw = match p.get("id") {
        Some(Value::String(s)) => s.trim().to_ascii_lowercase(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(bad(cmd, "`id` (\"dm0\") is required")),
    };
    let id = raw.strip_prefix("dm").unwrap_or(&raw).parse::<u32>().ok().map(ArchId).filter(|id| model.dormer(*id).is_some());
    id.ok_or_else(|| bad(cmd, format!("unknown dormer `{raw}`")))
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dormer.edit";
    known(cmd, p, &["id", "at", "kind"])?;
    let model = &s.doc()?.arch;
    let id = parse_id(cmd, model, p)?;
    let old = model.dormer(id).ok_or_else(|| bad(cmd, "unknown dormer"))?.clone();
    let kind = match p.get("kind").filter(|v| !v.is_null()) {
        None => old.kind,
        Some(v) => v.as_str().and_then(DormerKind::parse).ok_or_else(|| bad(cmd, format!("unknown kind {v}")))?,
    };
    let at = at_param(cmd, p)?.unwrap_or(old.at);
    // Another kind keeps the place and the width, and takes the rest of its sizes anew.
    let changed = kind != old.kind;
    let mut d = if changed { Dormer { id, level: old.level, at, width: old.width, ..Dormer::of(kind) } } else { Dormer { at, ..old } };
    sizes(cmd, p, &mut d)?;
    let d = if changed { fitted(model, d, p) } else { stands(model, &d).map_err(|e| advised(model, &d, e)).map(|_| d) }.map_err(|e| bad(cmd, e))?;
    change(s, d.level, |m| m.dormers.iter_mut().filter(|x| x.id == id).for_each(|x| *x = d.clone()))?;
    reply(s, id)
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dormer.delete";
    let model = &s.doc()?.arch;
    let id = parse_id(cmd, model, p)?;
    let level = model.dormer(id).map_or(0, |d| d.level);
    change(s, level, |m| m.dormers.retain(|x| x.id != id))?;
    Ok(json!({ "deleted": dormer_label(id) }))
}

/// A refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// The dormers the tool offers, as its prompt spells them.
const KIND_WORDS: [(&str, DormerKind); 5] = [
    ("Gable", DormerKind::Gable),
    ("Hip", DormerKind::Hip),
    ("Shed", DormerKind::Shed),
    ("Arched", DormerKind::Arched),
    ("Eyebrow", DormerKind::Eyebrow),
];

/// The `dormer` and `skylight` tools: every click on a roof places one, Enter ends.
struct PlaceM {
    kind: DormerKind,
    width: Option<f64>,
    /// The width is being typed.
    asking: bool,
}

impl PlaceM {
    fn new(kind: DormerKind) -> Self {
        PlaceM { kind, width: None, asking: false }
    }

    fn width(&self) -> f64 {
        self.width.unwrap_or(Dormer::of(self.kind).width)
    }

    fn params(&self, at: Vec2) -> Value {
        let mut p = json!({ "at": [at.x, at.y] });
        if self.kind != DormerKind::Skylight {
            p["kind"] = json!(self.kind.key());
        }
        if let Some(w) = self.width {
            p["width"] = json!(w);
        }
        p
    }

    fn keyword(&mut self, k: &str) {
        if k.eq_ignore_ascii_case("Width") {
            self.asking = true;
        } else if let Some((_, kind)) = KIND_WORDS.iter().find(|(w, _)| w.eq_ignore_ascii_case(k)) {
            self.kind = *kind;
        }
    }
}

impl Interactive for PlaceM {
    fn name(&self) -> &'static str {
        if self.kind == DormerKind::Skylight { "skylight" } else { "dormer" }
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.asking {
            return Prompt::new("Enter width", Accept::NUMBER).default(self.width().to_string());
        }
        if self.kind == DormerKind::Skylight {
            return Prompt::new("Specify the lower edge of the skylight on the roof", Accept::POINT).kw(&["Width"]);
        }
        Prompt::new("Specify the front of the dormer on the roof", Accept::POINT).kw(&["Gable", "Hip", "Shed", "Arched", "Eyebrow", "Width"])
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) if !self.asking => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Text(t) if self.asking => {
                let w = t.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
                self.width = Some(w.ok_or_else(|| EngineError::Other("Enter a number above zero.".into()))?);
                self.asking = false;
            }
            Input::Enter if self.asking => self.asking = false,
            Input::Enter => return Ok(Step::Done),
            Input::Keyword(k) => self.keyword(&k),
            Input::Point(at) if at.is_finite() && !self.asking => {
                s.execute(self.name(), &self.params(at)).map_err(retry)?;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let line = |a: Vec2, b: Vec2| EntityKind::Line(cadcraft_doc::Line { a: a.to3(0.0), b: b.to3(0.0) });
        let Ok(doc) = s.doc() else { return Vec::new() };
        let Ok(level) = level_of("dormer", &doc.arch, &Value::Null, cursor) else { return Vec::new() };
        let d = Dormer { at: cursor, level, width: self.width(), ..Dormer::of(self.kind) };
        let Ok(built) = fitted(&doc.arch, d, &Value::Null).and_then(|d| build(&doc.arch, &d)) else { return Vec::new() };
        built.lines().iter().map(|e| line(e.a, e.b)).collect()
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("dormer", "Dormer", run_dormer)
            .menu(&["Architecture", "Roof and Ceilings", "Dormer"])
            .params("{at: [x, y], kind?: gable|hip|shed|arched|eyebrow, width?, wallHeight?, pitch?, rise?, overhang?, wallThickness?, windowWidth?, windowHeight?, level?}")
            .interactive(|_| Ok(Box::new(PlaceM::new(DormerKind::Gable)))),
        CommandSpec::new("skylight", "Skylight", run_skylight)
            .menu(&["Architecture", "Roof and Ceilings", "Skylight"])
            .params("{at: [x, y], width?, length?, level?}")
            .interactive(|_| Ok(Box::new(PlaceM::new(DormerKind::Skylight)))),
        CommandSpec::new("dormer.edit", "Edit Dormer", run_edit)
            .menu(&["Architecture", "Roof and Ceilings", "Edit Dormer"])
            .params("{id: \"dm0\", kind?, at?, width?, wallHeight?, pitch?, rise?, overhang?, wallThickness?, windowWidth?, windowHeight?, length?}"),
        CommandSpec::new("dormer.delete", "Delete Dormer", run_delete)
            .menu(&["Architecture", "Roof and Ceilings", "Delete Dormer"])
            .params("{id: \"dm0\"}"),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{RoofDirective, roof_handle};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    /// A 12 x 8 m house under a 9/12 gable roof, its long slopes to the south and north.
    fn house() -> Session {
        let mut s = Session::new();
        run(
            &mut s,
            "wall",
            json!({"points": [[0.0, 0.0], [12.0, 0.0], [12.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}),
        );
        run(&mut s, "roofauto", json!({"style": "gable", "pitchRise": 9, "overhang": 0.3}));
        s
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    fn built(s: &Session) -> Vec<bool> {
        resolve(&arch(s)).iter().map(|(_, b)| b.is_ok()).collect()
    }

    /// Two houses under one automatic roof, a dormer on each.
    fn two_houses() -> Session {
        let mut s = house();
        run(
            &mut s,
            "wall",
            json!({"points": [[20.0, 0.0], [32.0, 0.0], [32.0, 8.0], [20.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}),
        );
        run(&mut s, "dormer", json!({"at": [6.0, 0.8]}));
        run(&mut s, "dormer", json!({"at": [26.0, 0.8]}));
        assert_eq!(built(&s), [true, true]);
        s
    }

    fn handles(s: &Session, from: usize, to: usize) -> Vec<String> {
        arch(s).walls[from..to].iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex()).collect()
    }

    #[test]
    fn a_dormer_goes_with_its_own_building() {
        let mut s = two_houses();
        let second = handles(&s, 4, 8);
        run(&mut s, "move", json!({"handles": second, "from": [0.0, 0.0], "to": [3.0, 15.0]}));
        assert!(arch(&s).dormers[0].at.near(Vec2::new(6.0, 0.8), 1e-9));
        assert!(arch(&s).dormers[1].at.near(Vec2::new(29.0, 15.8), 1e-9), "{:?}", arch(&s).dormers[1].at);
        assert_eq!(built(&s), [true, true]);
        run(&mut s, "undo", json!({}));
        run(&mut s, "erase", json!({"handles": second}));
        assert_eq!(arch(&s).dormers.iter().map(|d| d.id.0).collect::<Vec<_>>(), [0]);
        assert_eq!(built(&s), [true]);
        run(&mut s, "undo", json!({}));
        // Wall by wall it goes with the last of them.
        for w in 4..8 {
            run(&mut s, "wall.delete", json!({"id": format!("w{w}")}));
        }
        assert_eq!(arch(&s).dormers.iter().map(|d| d.id.0).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn a_waiting_dormer_moves_with_the_house() {
        let mut s = house();
        run(&mut s, "dormer", json!({"at": [6.0, 0.8]}));
        run(&mut s, "roof.edit", json!({"id": "r0", "pitchRise": 0.3}));
        assert_eq!(built(&s), [false]);
        let all = handles(&s, 0, 4);
        run(&mut s, "move", json!({"handles": all, "from": [0.0, 0.0], "to": [30.0, 0.0]}));
        run(&mut s, "roof.edit", json!({"id": "r0", "pitchRise": 9}));
        assert!(arch(&s).dormers[0].at.near(Vec2::new(36.0, 0.8), 1e-9));
        assert_eq!(built(&s), [true]);
    }

    #[test]
    fn a_level_goes_with_its_dormers() {
        let mut s = house();
        run(&mut s, "dormer", json!({"at": [6.0, 0.8]}));
        run(&mut s, "level", json!({"above": 0, "name": "Up"}));
        run(
            &mut s,
            "wall",
            json!({"points": [[0.0, 0.0], [12.0, 0.0], [12.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true, "level": "Up"}),
        );
        run(&mut s, "roofauto", json!({"level": "Up", "style": "gable", "pitchRise": 9}));
        run(&mut s, "dormer", json!({"at": [4.0, 0.8], "level": "Up"}));
        let (before, up) = (arch(&s), arch(&s).levels.iter().find(|l| l.name == "Up").map(|l| l.index));
        assert!(before.dormers.len() == 2 && Some(before.dormers[1].level) == up);
        run(&mut s, "level.delete", json!({"level": "Up"}));
        assert_eq!(arch(&s).dormers.iter().map(|d| d.id.0).collect::<Vec<_>>(), [0]);
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s), before);
    }

    #[test]
    fn one_command_puts_a_dormer_of_every_kind_on_the_roof() {
        for kind in DormerKind::ALL {
            let mut s = house();
            let r = if kind == DormerKind::Skylight {
                run(&mut s, "skylight", json!({"at": [6.0, 1.5]}))
            } else {
                run(&mut s, "dormer", json!({"at": [6.0, 0.8], "kind": kind.key()}))
            };
            assert_eq!((r["id"].as_str(), r["built"].as_bool(), r["kind"].as_str()), (Some("dm0"), Some(true), Some(kind.key())));
            s.execute("undo", &json!({})).unwrap();
            assert!(arch(&s).dormers.is_empty(), "one step back");
        }
    }

    #[test]
    fn a_dormer_is_edited_moved_copied_and_deleted_as_one_thing() {
        let mut s = house();
        run(&mut s, "dormer", json!({"at": [4.0, 0.8]}));
        let first = arch(&s).dormers[0].clone();
        run(&mut s, "dormer.edit", json!({"id": "dm0", "width": 2.2, "kind": "hip"}));
        let d = arch(&s).dormers[0].clone();
        assert!(d.kind == DormerKind::Hip && d.width == 2.2 && d.at == first.at);
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s).dormers[0], first);

        let h = dormer_handle(ArchId(0)).hex();
        run(&mut s, "move", json!({"handles": [h], "from": [0.0, 0.0], "to": [1.0, 0.0]}));
        assert!(arch(&s).dormers[0].at.near(Vec2::new(5.0, 0.8), 1e-9));
        run(&mut s, "copy", json!({"handles": [h], "from": [0.0, 0.0], "to": [4.0, 0.0]}));
        assert_eq!(built(&s), [true, true]);
        // Off the roof, or into the other one, is no move.
        let before = arch(&s);
        assert!(s.execute("move", &json!({"handles": [h], "from": [0.0, 0.0], "to": [0.0, -9.0]})).is_err());
        assert!(s.execute("move", &json!({"handles": [h], "from": [0.0, 0.0], "to": [3.5, 0.0]})).is_err());
        assert_eq!(arch(&s), before);
        run(&mut s, "erase", json!({"handles": [h]}));
        assert_eq!(arch(&s).dormers.len(), 1);
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s), before);
    }

    #[test]
    fn dormers_stay_through_a_new_roof_and_go_with_the_house() {
        let mut s = house();
        run(&mut s, "dormer", json!({"at": [6.0, 0.8]}));
        run(&mut s, "skylight", json!({"at": [3.0, 2.0]}));
        run(&mut s, "roofauto", json!({"pitchRise": 12, "overhang": 0.3}));
        assert_eq!(built(&s), [true, true]);
        // Too flat for them for a while: they wait, and say why.
        run(&mut s, "roof.edit", json!({"id": "r0", "pitchRise": 0.4}));
        assert_eq!(built(&s), [false, false]);
        let rows = run(&mut s, "arch.inspect", json!({"dormers": true}));
        assert!(rows["dormers"][0]["problem"].as_str().unwrap().contains("flat"));
        run(&mut s, "roof.edit", json!({"id": "r0", "pitchRise": 9}));
        assert_eq!(built(&s), [true, true]);
        // The whole house moves with what stands on it.
        let walls: Vec<String> = arch(&s).walls.iter().map(|w| cadcraft_doc::arch::arch_handle(w.id).hex()).collect();
        run(&mut s, "move", json!({"handles": walls, "from": [0.0, 0.0], "to": [20.0, 5.0]}));
        assert!(arch(&s).dormers[0].at.near(Vec2::new(26.0, 5.8), 1e-9));
        assert_eq!(built(&s), [true, true]);
        // And goes with its roof.
        run(&mut s, "erase", json!({"handles": [roof_handle(ArchId(0)).hex()]}));
        assert!(arch(&s).dormers.is_empty() && arch(&s).roofs.is_empty());
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s).dormers.len(), 2);
    }

    #[test]
    fn hostile_parameters_change_nothing() {
        let mut s = house();
        run(&mut s, "dormer", json!({"at": [6.0, 0.8]}));
        let before = arch(&s);
        for (cmd, p) in [
            ("dormer", json!({})),
            ("dormer", json!([1])),
            ("dormer", json!({"at": [6.0]})),
            ("dormer", json!({"at": ["a", "b"]})),
            ("dormer", json!({"at": [60.0, 60.0]})),
            ("dormer", json!({"at": [6.2, 0.8]})),
            ("dormer", json!({"at": [2.0, 0.8], "kind": "round"})),
            ("dormer", json!({"at": [2.0, 0.8], "kind": "skylight"})),
            ("dormer", json!({"at": [2.0, 0.8], "width": 1e9})),
            ("dormer", json!({"at": [2.0, 0.8], "width": "wide"})),
            ("dormer", json!({"at": [2.0, 0.8], "colour": 1})),
            ("dormer", json!({"at": [2.0, 0.8], "level": 7})),
            ("skylight", json!({"at": [2.0, 0.8], "length": 40.0})),
            ("dormer.edit", json!({"id": "dm9", "width": 1.0})),
            ("dormer.edit", json!({"id": "dm0", "wallHeight": 9.0})),
            ("dormer.edit", json!({"id": "dm0", "kind": 4})),
            ("dormer.edit", json!({"width": 1.0})),
            ("dormer.delete", json!({"id": "w0"})),
        ] {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
            assert_eq!(arch(&s), before, "{cmd} {p}");
        }
        // Nothing to stand on.
        let mut bare = Session::new();
        assert!(bare.execute("dormer", &json!({"at": [0.0, 0.0]})).unwrap_err().to_string().contains("roof"));
    }

    #[test]
    fn the_tool_places_one_per_click_and_keeps_running_after_a_refusal() {
        let mut s = house();
        s.start("dormer").unwrap();
        s.input(Input::Text("s".into())).unwrap();
        s.input(Input::Text("w".into())).unwrap();
        s.input(Input::Text("2".into())).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.8))).unwrap();
        assert!(s.input(Input::Point(Vec2::new(4.2, 0.8))).is_err() || arch(&s).dormers.len() == 1);
        s.input(Input::Point(Vec2::new(9.0, 0.8))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let d = arch(&s).dormers;
        assert!(d.len() == 2 && d.iter().all(|d| d.kind == DormerKind::Shed && d.width == 2.0), "{d:?}");
        assert!(arch(&s).walls.iter().any(|w| w.roof_directive == RoofDirective::Auto));
    }

    /// The message names the limit that fails, and every change it offers does fit.
    #[test]
    fn a_dormer_too_long_for_its_slope_says_what_would_fit() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [11.5, 0], [11.5, 8.5], [0, 8.5]], "closed": true, "thickness": 0.25, "exterior": true }))
            .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let gables = json!([{ "wall": "w1", "directive": "gable" }, { "wall": "w3", "directive": "gable" }]);
        s.execute("roofauto", &json!({ "style": "gable", "pitchRise": 8, "overhang": 0.55, "walls": gables })).unwrap();
        let params =
            json!({ "at": [5.75, 1.5], "kind": "shed", "width": 3.6, "wallHeight": 1.0, "pitch": 3, "windowWidth": 2.4, "windowHeight": 0.7 });
        let bare = arch(&s);
        let e = s.execute("dormer", &params).unwrap_err().to_string();
        assert!(e.contains("it runs ") && e.contains(" m past the top of the slope; it would fit with "), "{e}");
        assert_eq!(arch(&s), bare);
        let ways = e.split("it would fit with ").nth(1).unwrap();
        let mut tried = 0;
        for way in ways.split(", or ") {
            let (name, value) = way.split_once("` ").map(|(n, v)| (n.trim_start_matches('`'), v)).unwrap();
            let value = value.split(", ").take(if name == "at" { 2 } else { 1 }).collect::<Vec<_>>().join(", ");
            let mut p = params.clone();
            p[name] = serde_json::from_str(&value).unwrap_or_else(|_| panic!("{way}"));
            s.execute("dormer", &p).unwrap_or_else(|e| panic!("{way}: {e}"));
            s.execute("undo", &json!({})).unwrap();
            tried += 1;
        }
        assert!(tried >= 2, "{e}");
        let side = s
            .execute("dormer", &json!({ "at": [0.3, 1.0], "kind": "gable", "width": 2.0, "wallHeight": 0.5, "windowWidth": 0 }))
            .unwrap_err()
            .to_string();
        assert!(side.contains("past the side of the slope"), "{side}");
    }
}
