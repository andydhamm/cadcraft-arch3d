//! `cabinet`, `fixture` and their edits (phase 13): kitchen and bath casework and the plumbing and
//! appliance fixtures, placed against a wall (`wall` + `offset`) or at a point (`at`).
//!
//! Every numeric field must be a finite JSON number of the right type; a bad value is refused,
//! never coerced or clamped, and on any refusal nothing is placed. The `arch.inspect` part
//! (`{"cabinets":true}`, `{"fixtures":true}`) lives here too ([`inspect_casework`]).

use super::level_ref::level_named;
use cadcraft_arch::casework::{cabinet_defaults, cabinet_layer, fixture_defaults, fixture_layer, on_wall, validate_cabinet, validate_fixture};
use cadcraft_arch::library::place::base_cabinet_under;
use cadcraft_arch::room::room_at;
use cadcraft_arch::wall::wall_dir;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{
    ArchId, ArchModel, Cabinet, CabinetKind, Fixture, FixtureKind, FrontStyle, Fronts, MAX_CABINETS, MAX_FIXTURES, SymbolMesh, cabinet_handle,
    cabinet_label, fixture_handle, fixture_label, handle_json, room_label, wall_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::library::packs;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Result, Session};

/// Most cabinets one `widths` run may place.
const MAX_RUN: usize = 32;

const CABINET_KINDS: [(&str, CabinetKind); 3] = [("base", CabinetKind::Base), ("wall", CabinetKind::Wall), ("tall", CabinetKind::Tall)];
pub(super) const FIXTURE_KINDS: [(&str, FixtureKind); 23] = [
    ("sink", FixtureKind::Sink),
    ("lavatory", FixtureKind::Lavatory),
    ("toilet", FixtureKind::Toilet),
    ("bathtub", FixtureKind::Bathtub),
    ("shower", FixtureKind::Shower),
    ("range", FixtureKind::Range),
    ("refrigerator", FixtureKind::Refrigerator),
    ("dishwasher", FixtureKind::Dishwasher),
    ("utility-sink", FixtureKind::UtilitySink),
    ("laundry-sink", FixtureKind::LaundrySink),
    ("faucet-bath", FixtureKind::FaucetBath),
    ("faucet-kitchen", FixtureKind::FaucetKitchen),
    ("faucet-bar", FixtureKind::FaucetBar),
    ("shower-valve", FixtureKind::ShowerValve),
    ("tub-filler", FixtureKind::TubFiller),
    ("water-heater", FixtureKind::WaterHeater),
    ("water-heater-tankless", FixtureKind::WaterHeaterTankless),
    ("furnace", FixtureKind::Furnace),
    ("air-handler", FixtureKind::AirHandler),
    ("heat-pump", FixtureKind::HeatPump),
    ("water-softener", FixtureKind::WaterSoftener),
    ("sump-pump", FixtureKind::SumpPump),
    ("electrical-panel", FixtureKind::ElectricalPanel),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("cabinet", "Cabinet", run_cabinet)
            .menu(&["Architecture", "Kitchen and Bath", "Cabinet"])
            .interactive(|_| Ok(Box::new(CaseworkM::new(false)))),
        CommandSpec::new("cabinet.edit", "Edit Cabinet", run_cabinet_edit).menu(&["Architecture", "Kitchen and Bath", "Edit Cabinet"]),
        CommandSpec::new("cabinet.delete", "Delete Cabinet", run_cabinet_delete).menu(&[
            "Architecture",
            "Kitchen and Bath",
            "Delete",
            "Delete Cabinet",
        ]),
        CommandSpec::new("fixture", "Fixture", run_fixture)
            .menu(&["Architecture", "Kitchen and Bath", "Fixture"])
            .interactive(|_| Ok(Box::new(CaseworkM::new(true)))),
        CommandSpec::new("fixture.edit", "Edit Fixture", run_fixture_edit).menu(&["Architecture", "Kitchen and Bath", "Edit Fixture"]),
        CommandSpec::new("fixture.delete", "Delete Fixture", run_fixture_delete).menu(&[
            "Architecture",
            "Kitchen and Bath",
            "Delete",
            "Delete Fixture",
        ]),
        CommandSpec::new("fixture.types", "Fixture Types", run_fixture_types).menu(&["Architecture", "Kitchen and Bath", "Fixture Types"]).noundo(),
    ]
}

// ---------- parameter parsing ----------

fn kind_name_cabinet(k: CabinetKind) -> &'static str {
    CABINET_KINDS.iter().find(|(_, c)| *c == k).map_or("base", |(n, _)| n)
}

fn kind_name_fixture(k: FixtureKind) -> &'static str {
    FIXTURE_KINDS.iter().find(|(_, c)| *c == k).map_or("sink", |(n, _)| n)
}

/// A door or drawer style ("slab", "shaker" or "raised-panel"); a bad value is refused.
fn parse_front_style(cmd: &str, p: &Value, key: &str) -> Result<Option<FrontStyle>> {
    match text(cmd, p, key)? {
        None => Ok(None),
        Some(s) => {
            FrontStyle::parse(s).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be \"slab\", \"shaker\" or \"raised-panel\"; got `{s}`")))
        }
    }
}

/// Resolve a `pull` item id to its mesh. Refuses unknown items and items whose
/// `symbol_type` is not "pull". Returns the mesh so it can be stored in the drawing; `None` for a
/// pull of a package that is not installed, which the plain pull stands for.
fn resolve_pull(cmd: &str, s: &mut Session, raw: &str) -> Result<Option<SymbolMesh>> {
    let rec = match packs::item_of(s, raw).or_else(|| packs::stand_in(s, raw)) {
        Some(r) => r,
        None => return Err(bad(cmd, format!("unknown pull item: {}", packs::no_item(s, raw)))),
    };
    if rec.symbol_type != "pull" {
        return Err(bad(cmd, format!("`{raw}` is not a pull item")));
    }
    if packs::is_stand_in(&rec) {
        return Ok(None);
    }
    match s.library.symbol(raw) {
        Ok(mesh) => Ok(Some(mesh)),
        Err(e) => Err(bad(cmd, format!("could not read pull `{raw}`: {e}"))),
    }
}

fn fronts_name(f: Fronts) -> &'static str {
    match f {
        Fronts::Doors => "doors",
        Fronts::Drawers => "drawers",
        Fronts::DrawerOverDoor => "drawerOverDoor",
        Fronts::Open => "open",
    }
}

fn present<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    p.get(key).filter(|v| !v.is_null())
}

fn num(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match present(p, key) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number"))),
    }
}

fn count(cmd: &str, p: &Value, key: &str) -> Result<Option<u32>> {
    match present(p, key) {
        None => Ok(None),
        Some(v) => v.as_u64().filter(|n| *n <= 1000).map(|n| Some(n as u32)).ok_or_else(|| bad(cmd, format!("`{key}` must be a whole number"))),
    }
}

fn flag(cmd: &str, p: &Value, key: &str) -> Result<Option<bool>> {
    match present(p, key) {
        None => Ok(None),
        Some(v) => v.as_bool().map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be true or false"))),
    }
}

fn text<'a>(cmd: &str, p: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match present(p, key) {
        None => Ok(None),
        Some(v) => v.as_str().map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a string"))),
    }
}

fn point(cmd: &str, p: &Value, key: &str) -> Result<Option<Vec2>> {
    let Some(v) = present(p, key) else { return Ok(None) };
    let err = || bad(cmd, format!("`{key}` must be [x, y] of finite numbers"));
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(err)?;
    let x = a.first().and_then(Value::as_f64).filter(|x| x.is_finite()).ok_or_else(err)?;
    let y = a.get(1).and_then(Value::as_f64).filter(|y| y.is_finite()).ok_or_else(err)?;
    Ok(Some(Vec2::new(x, y)))
}

fn parse_id(raw: &str, prefix: &str) -> Option<ArchId> {
    let t = raw.trim().to_ascii_lowercase();
    t.strip_prefix(prefix)?.parse::<u32>().ok().map(ArchId)
}

fn wall_id(cmd: &str, doc: &Drawing, raw: &str) -> Result<ArchId> {
    let id = parse_id(raw, "w").ok_or_else(|| bad(cmd, format!("unknown wall `{raw}`")))?;
    if doc.arch.wall(id).is_none() {
        return Err(bad(cmd, format!("unknown wall `{raw}`")));
    }
    Ok(id)
}

fn first_level(doc: &Drawing) -> u32 {
    doc.arch.levels.first().map_or(0, |l| l.index)
}

/// Placement and size fields shared by cabinets and fixtures.
struct Common {
    wall: Option<ArchId>,
    offset: Option<f64>,
    at: Option<Vec2>,
    rotation: Option<f64>,
    level: Option<u32>,
    width: Option<f64>,
    depth: Option<f64>,
    height: Option<f64>,
    elevation: Option<f64>,
}

fn parse_common(cmd: &str, doc: &Drawing, p: &Value) -> Result<Common> {
    let wall = match text(cmd, p, "wall")? {
        Some(raw) => Some(wall_id(cmd, doc, raw)?),
        None => None,
    };
    let level = match present(p, "level") {
        Some(v) => Some(level_named(cmd, "level", &doc.arch, v)?),
        None => None,
    };
    Ok(Common {
        wall,
        offset: num(cmd, p, "offset")?,
        at: point(cmd, p, "at")?,
        rotation: num(cmd, p, "rotation")?,
        level,
        width: num(cmd, p, "width")?,
        depth: num(cmd, p, "depth")?,
        height: num(cmd, p, "height")?,
        elevation: num(cmd, p, "elevation")?,
    })
}

/// Where an item goes: `shift` metres along its width axis from the base position (used by runs).
fn place(cmd: &str, doc: &Drawing, c: &Common, width: f64, depth: f64, shift: f64) -> Result<(Vec2, f64, u32)> {
    match (c.wall, c.at) {
        (Some(_), Some(_)) => Err(bad(cmd, "give either `wall` + `offset` or `at`, not both")),
        (Some(wall), None) => {
            if c.rotation.is_some() {
                return Err(bad(cmd, "`rotation` comes from the wall; do not give it with `wall`"));
            }
            let offset = c.offset.ok_or_else(|| bad(cmd, "`offset` is required with `wall`"))?;
            on_wall(&doc.arch, wall, offset + shift, width, depth).map_err(|e| bad(cmd, e.to_string()))
        }
        (None, Some(at)) => {
            if c.offset.is_some() {
                return Err(bad(cmd, "`offset` needs a `wall`"));
            }
            let rot = c.rotation.unwrap_or(0.0);
            let r = rot.to_radians();
            let pos = Vec2::new(at.x + r.cos() * shift, at.y + r.sin() * shift);
            Ok((pos, rot, c.level.unwrap_or_else(|| first_level(doc))))
        }
        (None, None) => Err(bad(cmd, "`wall` + `offset` or `at` is required")),
    }
}

fn parse_fronts(cmd: &str, p: &Value) -> Result<Option<Fronts>> {
    match text(cmd, p, "fronts")? {
        None => Ok(None),
        Some("doors") => Ok(Some(Fronts::Doors)),
        Some("drawers") => Ok(Some(Fronts::Drawers)),
        Some("drawerOverDoor") => Ok(Some(Fronts::DrawerOverDoor)),
        Some("open") => Ok(Some(Fronts::Open)),
        Some(o) => Err(bad(cmd, format!("`fronts` must be \"doors\", \"drawers\", \"drawerOverDoor\" or \"open\"; got `{o}`"))),
    }
}

fn parse_cabinet_kind(cmd: &str, p: &Value) -> Result<Option<CabinetKind>> {
    match text(cmd, p, "kind")? {
        None => Ok(None),
        Some(s) => CABINET_KINDS
            .iter()
            .find(|(n, _)| *n == s)
            .map(|(_, k)| Some(*k))
            .ok_or_else(|| bad(cmd, format!("`kind` must be \"base\", \"wall\" or \"tall\"; got `{s}`"))),
    }
}

fn parse_fixture_kind(cmd: &str, p: &Value) -> Result<Option<FixtureKind>> {
    match text(cmd, p, "kind")? {
        None => Ok(None),
        Some(s) => FIXTURE_KINDS.iter().find(|(n, _)| *n == s).map(|(_, k)| Some(*k)).ok_or_else(|| bad(cmd, format!("unknown fixture kind `{s}`"))),
    }
}

fn set<T>(target: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *target = v;
    }
}

/// The plan point a fixture's centre occupies.
///
/// The stored position is the middle of the fixture's back edge; its centre is half a depth in
/// front of that point along its own rotation. A sink-base decision reads this, so the formula is
/// explicit and follows the same rotation convention as the cabinet helpers.
fn fixture_plan_centre(f: &Fixture) -> [f64; 2] {
    let (sin, cos) = f.rotation.to_radians().sin_cos();
    let v = f.depth / 2.0;
    [f.position.x - sin * v, f.position.y + cos * v]
}

// ---------- cabinet ----------

fn run_cabinet(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "cabinet";
    // The kind's Set as Default parameters fill in what this call leaves out.
    let merged_params = match params.get("kind").and_then(Value::as_str) {
        Some(k) => super::defaults::merged(session, &format!("cabinet.{k}"), params),
        None => params.clone(),
    };
    let params = &merged_params;
    let kind = parse_cabinet_kind(CMD, params)?.ok_or_else(|| bad(CMD, "`kind` is required"))?;

    let opts = super::cabinet_opts::parse(CMD, session, params)?;
    let pull_raw = text(CMD, params, "pull")?;
    let pull_mesh: Option<SymbolMesh> = match pull_raw {
        Some(raw) => resolve_pull(CMD, session, raw)?,
        None => None,
    };
    let mut pull_symbol = pull_mesh.as_ref().map(|m| m.key.clone());
    // The hinge and latch meshes, and the pull again in the hardware finish.
    let cur = Cabinet { pull: pull_raw.map(String::from), ..Cabinet::default() };
    let hardware = super::cabinet_opts::hardware::resolve(CMD, session, &opts.hardware, &cur)?;
    if let Some(p) = hardware.pull_symbol {
        pull_symbol = p;
    }

    let doc = session.doc()?;
    let c = parse_common(CMD, &doc, params)?;
    let mut base = cabinet_defaults(kind);
    set(&mut base.width, c.width);
    set(&mut base.depth, c.depth);
    set(&mut base.height, c.height);
    set(&mut base.elevation, c.elevation);
    set(&mut base.fronts, parse_fronts(CMD, params)?);
    set(&mut base.door_style, parse_front_style(CMD, params, "doorStyle")?);
    set(&mut base.drawer_style, parse_front_style(CMD, params, "drawerStyle")?);
    base.pull = pull_raw.map(String::from);
    base.pull_symbol = pull_symbol;
    let doors = count(CMD, params, "doors")?;
    set(&mut base.drawers, count(CMD, params, "drawers")?);
    set(&mut base.counter, flag(CMD, params, "counter")?);
    if let Some(sb) = flag(CMD, params, "sinkBase")? {
        if kind != CabinetKind::Base {
            return Err(bad(CMD, "`sinkBase` is only for base cabinets"));
        }
        base.sink_base = sb;
    }

    let widths: Vec<f64> = match present(params, "widths") {
        None => vec![base.width],
        Some(v) => {
            if c.width.is_some() {
                return Err(bad(CMD, "give either `width` or `widths`, not both"));
            }
            let a = v
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= MAX_RUN)
                .ok_or_else(|| bad(CMD, format!("`widths` must list 1 to {MAX_RUN} widths")))?;
            a.iter()
                .map(|w| w.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(CMD, "`widths` must be finite numbers")))
                .collect::<Result<_>>()?
        }
    };
    if doc.arch.cabinets.len().saturating_add(widths.len()) > MAX_CABINETS {
        return Err(bad(CMD, format!("at most {MAX_CABINETS} cabinets are allowed")));
    }

    let first = widths.first().copied().unwrap_or(base.width);
    let mut cabinets = Vec::with_capacity(widths.len());
    let mut edge = 0.0; // start of this cabinet relative to the first one's left edge
    for w in &widths {
        let mut cab = base.clone();
        cab.width = *w;
        cab.doors = doors.unwrap_or(if *w > cadcraft_doc::arch::DOOR_PAIR_WIDTH { 2 } else { 1 });
        let shift = edge + w / 2.0 - first / 2.0;
        edge += w;
        let (pos, rot, level) = place(CMD, &doc, &c, *w, cab.depth, shift)?;
        cab.position = pos;
        cab.rotation = rot;
        cab.level = level;
        opts.apply(CMD, &mut cab)?;
        validate_cabinet(&cab).map_err(|e| bad(CMD, e.to_string()))?;
        cabinets.push(cab);
    }

    let mut d = session.doc_mut()?;
    if let Some(mesh) = pull_mesh {
        d.arch.symbols.insert(mesh.key.clone(), mesh);
    }
    for mesh in hardware.symbols {
        d.arch.symbols.insert(mesh.key.clone(), mesh);
    }
    let mut labels = Vec::new();
    let mut handles = Vec::new();
    for cab in cabinets {
        d.ensure_layer(cabinet_layer(cab.kind));
        let id = d.arch.push_cabinet(cab);
        labels.push(cabinet_label(id));
        handles.push(handle_json(cabinet_handle(id)));
    }
    d.touch_arch();
    Ok(json!({ "cabinets": labels, "handles": handles }))
}

fn run_cabinet_edit(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "cabinet.edit";
    let raw = text(CMD, params, "id")?.ok_or_else(|| bad(CMD, "`id` is required"))?;
    let id = parse_id(raw, "cb").ok_or_else(|| bad(CMD, format!("unknown cabinet `{raw}`")))?;
    let opts = super::cabinet_opts::parse(CMD, session, params)?;

    let pull_mesh: Option<SymbolMesh>;
    let clear_pull: bool;
    let new_pull: Option<String>;
    match params.get("pull") {
        None => {
            pull_mesh = None;
            clear_pull = false;
            new_pull = None;
        }
        Some(v) if v.is_null() => {
            pull_mesh = None;
            clear_pull = true;
            new_pull = None;
        }
        Some(v) => {
            let raw_pull = v.as_str().map(String::from).ok_or_else(|| bad(CMD, "`pull` must be a string or null"))?;
            let mesh = resolve_pull(CMD, session, &raw_pull)?;
            pull_mesh = mesh;
            clear_pull = false;
            new_pull = Some(raw_pull);
        }
    }

    let doc = session.doc()?;
    let idx = doc.arch.cabinets.iter().position(|c| c.id == id).ok_or_else(|| bad(CMD, format!("unknown cabinet `{raw}`")))?;
    let mut cab = doc.arch.cabinets.get(idx).cloned().ok_or_else(|| bad(CMD, format!("unknown cabinet `{raw}`")))?;
    if present(params, "widths").is_some() {
        return Err(bad(CMD, "`widths` is not an edit field"));
    }
    let c = parse_common(CMD, &doc, params)?;
    set(&mut cab.kind, parse_cabinet_kind(CMD, params)?);
    set(&mut cab.width, c.width);
    set(&mut cab.depth, c.depth);
    set(&mut cab.height, c.height);
    set(&mut cab.elevation, c.elevation);
    set(&mut cab.fronts, parse_fronts(CMD, params)?);
    set(&mut cab.door_style, parse_front_style(CMD, params, "doorStyle")?);
    set(&mut cab.drawer_style, parse_front_style(CMD, params, "drawerStyle")?);
    set(&mut cab.doors, count(CMD, params, "doors")?);
    set(&mut cab.drawers, count(CMD, params, "drawers")?);
    set(&mut cab.counter, flag(CMD, params, "counter")?);
    if let Some(sb) = flag(CMD, params, "sinkBase")? {
        if cab.kind != CabinetKind::Base {
            return Err(bad(CMD, "`sinkBase` is only for base cabinets"));
        }
        cab.sink_base = sb;
    }
    if cab.kind != CabinetKind::Base {
        cab.sink_base = false;
    }

    if clear_pull {
        cab.pull = None;
        cab.pull_symbol = None;
    } else if let Some(raw_pull) = new_pull {
        cab.pull = Some(raw_pull);
        cab.pull_symbol = pull_mesh.as_ref().map(|m| m.key.clone());
    }
    if c.wall.is_some() || c.at.is_some() {
        let (pos, rot, level) = place(CMD, &doc, &c, cab.width, cab.depth, 0.0)?;
        cab.position = pos;
        cab.rotation = rot;
        cab.level = level;
    } else {
        if c.offset.is_some() {
            return Err(bad(CMD, "`offset` needs a `wall`"));
        }
        set(&mut cab.rotation, c.rotation);
        set(&mut cab.level, c.level);
    }
    opts.apply(CMD, &mut cab)?;
    validate_cabinet(&cab).map_err(|e| bad(CMD, e.to_string()))?;
    let hardware = super::cabinet_opts::hardware::resolve(CMD, session, &opts.hardware, &cab)?;
    if let Some(p) = hardware.pull_symbol {
        cab.pull_symbol = p;
    }

    let mut d = session.doc_mut()?;
    if let Some(mesh) = pull_mesh {
        d.arch.symbols.insert(mesh.key.clone(), mesh);
    }
    for mesh in hardware.symbols {
        d.arch.symbols.insert(mesh.key.clone(), mesh);
    }
    d.ensure_layer(cabinet_layer(cab.kind));
    if let Some(slot) = d.arch.cabinets.get_mut(idx) {
        *slot = cab;
    }
    d.touch_arch();
    Ok(json!({ "cabinet": cabinet_label(id) }))
}

fn run_cabinet_delete(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "cabinet.delete";
    let raw = text(CMD, params, "id")?.ok_or_else(|| bad(CMD, "`id` is required"))?;
    let id = parse_id(raw, "cb").ok_or_else(|| bad(CMD, format!("unknown cabinet `{raw}`")))?;
    let mut d = session.doc_mut()?;
    // Its backsplash goes on with the rest of the counter's run.
    let run = cadcraft_arch::countertop::auto_outlines(&d.arch).into_iter().find(|o| o.cabinets.contains(&id));
    let mate = run.and_then(|o| o.cabinets.into_iter().find(|c| *c != id));
    if !d.arch.remove_cabinet(id) {
        return Err(bad(CMD, format!("unknown cabinet `{raw}`")));
    }
    d.arch.move_backsplashes(cadcraft_doc::arch::CounterRef::Cabinet(id), mate.map(cadcraft_doc::arch::CounterRef::Cabinet));
    d.touch_arch();
    Ok(json!({ "deleted": cabinet_label(id) }))
}

// ---------- fixture ----------

fn run_fixture(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "fixture";
    let doc = session.doc()?;
    let kind = parse_fixture_kind(CMD, params)?.ok_or_else(|| bad(CMD, "`kind` is required"))?;
    let c = parse_common(CMD, &doc, params)?;
    let mut fx = fixture_defaults(kind);
    set(&mut fx.width, c.width);
    set(&mut fx.depth, c.depth);
    set(&mut fx.height, c.height);
    set(&mut fx.elevation, c.elevation);
    if doc.arch.fixtures.len() >= MAX_FIXTURES {
        return Err(bad(CMD, format!("at most {MAX_FIXTURES} fixtures are allowed")));
    }
    let (pos, rot, level) = place(CMD, &doc, &c, fx.width, fx.depth, 0.0)?;
    fx.position = pos;
    fx.rotation = rot;
    fx.level = level;
    validate_fixture(&fx).map_err(|e| bad(CMD, e.to_string()))?;

    // A sink or lavatory over exactly one base cabinet makes that cabinet a sink base.
    let sink_host = matches!(fx.kind, FixtureKind::Sink | FixtureKind::Lavatory)
        .then(|| base_cabinet_under(&doc.arch, fx.level, fixture_plan_centre(&fx)))
        .flatten();
    let mut d = session.doc_mut()?;
    d.ensure_layer(fixture_layer(fx.kind));
    let id = d.arch.push_fixture(fx);
    if let Some(cab) = sink_host
        && let Some(c) = d.arch.cabinets.iter_mut().find(|c| c.id == cab)
    {
        c.sink_base = true;
    }
    d.touch_arch();
    Ok(json!({ "fixtures": [fixture_label(id)], "handles": [handle_json(fixture_handle(id))] }))
}

fn run_fixture_edit(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "fixture.edit";
    let raw = text(CMD, params, "id")?.ok_or_else(|| bad(CMD, "`id` is required"))?;
    let id = parse_id(raw, "fx").ok_or_else(|| bad(CMD, format!("unknown fixture `{raw}`")))?;
    let doc = session.doc()?;
    let idx = doc.arch.fixtures.iter().position(|f| f.id == id).ok_or_else(|| bad(CMD, format!("unknown fixture `{raw}`")))?;
    let mut fx = doc.arch.fixtures.get(idx).cloned().ok_or_else(|| bad(CMD, format!("unknown fixture `{raw}`")))?;
    let c = parse_common(CMD, &doc, params)?;
    set(&mut fx.kind, parse_fixture_kind(CMD, params)?);
    set(&mut fx.width, c.width);
    set(&mut fx.depth, c.depth);
    set(&mut fx.height, c.height);
    set(&mut fx.elevation, c.elevation);
    if c.wall.is_some() || c.at.is_some() {
        let (pos, rot, level) = place(CMD, &doc, &c, fx.width, fx.depth, 0.0)?;
        fx.position = pos;
        fx.rotation = rot;
        fx.level = level;
    } else {
        if c.offset.is_some() {
            return Err(bad(CMD, "`offset` needs a `wall`"));
        }
        set(&mut fx.rotation, c.rotation);
        set(&mut fx.level, c.level);
    }
    validate_fixture(&fx).map_err(|e| bad(CMD, e.to_string()))?;

    let mut d = session.doc_mut()?;
    d.ensure_layer(fixture_layer(fx.kind));
    if let Some(slot) = d.arch.fixtures.get_mut(idx) {
        *slot = fx;
    }
    d.touch_arch();
    Ok(json!({ "fixture": fixture_label(id) }))
}

fn run_fixture_delete(session: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "fixture.delete";
    let raw = text(CMD, params, "id")?.ok_or_else(|| bad(CMD, "`id` is required"))?;
    let id = parse_id(raw, "fx").ok_or_else(|| bad(CMD, format!("unknown fixture `{raw}`")))?;
    let mut d = session.doc_mut()?;
    let idx = d.arch.fixtures.iter().position(|f| f.id == id).ok_or_else(|| bad(CMD, format!("unknown fixture `{raw}`")))?;
    d.arch.fixtures.remove(idx);
    d.touch_arch();
    Ok(json!({ "deleted": fixture_label(id) }))
}

fn run_fixture_types(_: &mut Session, _: &Value) -> Result<Value> {
    let types: Vec<Value> = FIXTURE_KINDS
        .iter()
        .map(|(name, kind)| {
            let f = fixture_defaults(*kind);
            json!({ "kind": name, "width": f.width, "depth": f.depth, "height": f.height, "elevation": f.elevation, "layer": fixture_layer(*kind) })
        })
        .collect();
    Ok(json!({ "types": types }))
}

// ---------- arch.inspect ----------

/// The elevation of the floor `c` stands on.
fn cabinet_floor(model: &ArchModel, c: &cadcraft_doc::arch::Cabinet) -> f64 {
    cadcraft_arch::floor::level_floor(model, c.level) + cadcraft_arch::floor::cabinet_offset(model, c)
}

/// Add `cabinets` and `fixtures` to `out` when `p` asks for them. Read-only.
pub(crate) fn inspect_casework(model: &ArchModel, p: &Value, out: &mut Map<String, Value>) {
    if p.get("cabinets").and_then(Value::as_bool) == Some(true) {
        let list: Vec<Value> = model
            .cabinets
            .iter()
            .map(|c| {
                let top = (c.counter && c.kind != CabinetKind::Wall).then(|| cabinet_floor(model, c) + c.elevation + c.height + c.counter_thickness);
                let host = cadcraft_arch::casework::host_wall(model, c);
                json!({
                    "wall": host.map_or(Value::Null, |(id, _, _)| Value::String(wall_label(id))),
                    "alongWall": host.map_or(Value::Null, |(_, s0, s1)| json!([s0, s1])),
                    "id": cabinet_label(c.id), "handle": handle_json(cabinet_handle(c.id)), "kind": kind_name_cabinet(c.kind),
                    "level": c.level, "at": [c.position.x, c.position.y], "rotation": c.rotation,
                    "width": c.width, "depth": c.depth, "height": c.height, "elevation": c.elevation,
                    "fronts": fronts_name(c.fronts), "doors": c.doors, "drawers": c.drawers, "counter": c.counter,
                    "counterTop": top, "layer": cabinet_layer(c.kind),
                    "mark": cadcraft_arch::casework_mark::cabinet_mark(model, c), "sinkBase": c.sink_base,
                })
            })
            .collect();
        out.insert("cabinets".to_string(), Value::Array(list));
    }
    if p.get("fixtures").and_then(Value::as_bool) == Some(true) {
        let list: Vec<Value> = model
            .fixtures
            .iter()
            .map(|f| {
                json!({
                    "id": fixture_label(f.id), "handle": handle_json(fixture_handle(f.id)), "kind": kind_name_fixture(f.kind),
                    "level": f.level, "at": [f.position.x, f.position.y], "rotation": f.rotation,
                    "width": f.width, "depth": f.depth, "height": f.height, "elevation": f.elevation,
                    "layer": f.kind.layer(), "symbol": f.kind.symbol_code(),
                    "room": room_at(model, f.level, f.position).map(room_label),
                })
            })
            .collect();
        out.insert("fixtures".to_string(), Value::Array(list));
    }
}

// ---------- interactive ----------

/// Asks for the kind, then a point; places with the defaults at rotation 0 through the JSON form.
/// The command parameters for a click at `pt` with the interactive tool: an item clicked near
/// either face of an interior wall, or the inside of an exterior one, stands against that face;
/// anywhere else it is placed free at the click.
fn click_params(doc: &Drawing, fixture: bool, kind: &str, pt: Vec2) -> Value {
    let size = if fixture {
        FIXTURE_KINDS.iter().find(|(n, _)| *n == kind).map(|(_, k)| fixture_defaults(*k)).map(|f| (f.width, f.depth))
    } else {
        CABINET_KINDS.iter().find(|(n, _)| *n == kind).map(|(_, k)| cabinet_defaults(*k)).map(|c| (c.width, c.depth))
    };
    let against = size.and_then(|(width, depth)| {
        let c = clicked_wall(doc, pt, depth).filter(|c| c.length >= width)?;
        let offset = c.along.max(width / 2.0).min(c.length - width / 2.0);
        if !c.right {
            return Some(json!({ "kind": kind, "wall": wall_label(c.id), "offset": offset }));
        }
        // The command's `wall` + `offset` is the left face. The right face is that place mirrored
        // in the centre line, facing the other way.
        let w = doc.arch.wall(c.id)?;
        let dir = wall_dir(w)?;
        let (pos, rotation, level) = on_wall(&doc.arch, c.id, offset, width, depth).ok()?;
        let across = (pos - w.start).dot(dir.perp());
        let at = pos - dir.perp() * (2.0 * across);
        Some(json!({ "kind": kind, "at": [at.x, at.y], "rotation": (rotation + 180.0).rem_euclid(360.0), "level": level }))
    });
    let mut p = against.unwrap_or_else(|| json!({ "kind": kind, "at": [pt.x, pt.y], "rotation": 0.0 }));
    // The casework goes on the level the plan shows (a wall it backs onto already carries it;
    // sending it here keeps a free placement on the shown level).
    if let Some(lv) = doc.arch.plan_level {
        p["level"] = json!(lv);
    }
    p
}

/// A wall face a click backs an item onto.
struct ClickedWall {
    id: ArchId,
    /// Distance of the click along the wall from its start.
    along: f64,
    length: f64,
    /// The face on the right of the wall's direction, not the left one.
    right: bool,
}

/// The wall face an item `depth` deep clicked at `pt` backs onto: the nearest face with `pt` in
/// front of it.
fn clicked_wall(doc: &Drawing, pt: Vec2, depth: f64) -> Option<ClickedWall> {
    // Back onto a wall on the level the plan shows (fall back to the first level when none shown).
    let level = doc.arch.plan_level.unwrap_or(first_level(doc));
    doc.arch
        .walls
        .iter()
        .filter(|w| w.base_level == level)
        .filter_map(|w| {
            let dir = wall_dir(w)?;
            let length = w.start.dist(w.end);
            let along = (pt - w.start).dot(dir);
            let side = (pt - w.start).dot(dir.perp());
            // The right face of an exterior wall is outside the house: nothing backs onto it.
            let from_face = if w.exterior { side } else { side.abs() } - w.thickness / 2.0;
            // A click on the wall face (from_face ~ 0) backs onto it.
            // We check if the click is within the wall's extent and within the snap depth.
            ((0.0..=length).contains(&along) && (-0.05..=depth + 0.1).contains(&from_face))
                .then_some((from_face, ClickedWall { id: w.id, along, length, right: side < 0.0 }))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

struct CaseworkM {
    fixture: bool,
    kind: Option<&'static str>,
}

impl CaseworkM {
    fn new(fixture: bool) -> Self {
        Self { fixture, kind: None }
    }

    fn kind_from(&self, raw: &str) -> Option<&'static str> {
        // The prompt's keywords are CamelCase ("UtilitySink"); the kind names are hyphenated.
        let squash = |s: &str| s.chars().filter(|c| *c != '-' && *c != ' ').collect::<String>().to_ascii_lowercase();
        let l = squash(raw.trim());
        if self.fixture {
            FIXTURE_KINDS.iter().map(|(n, _)| *n).find(|n| squash(n) == l)
        } else {
            CABINET_KINDS.iter().map(|(n, _)| *n).find(|n| squash(n) == l)
        }
    }
}

impl Interactive for CaseworkM {
    fn name(&self) -> &'static str {
        if self.fixture { "fixture" } else { "cabinet" }
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.kind.is_none() {
            let (msg, kw): (&str, &[&str]) = if self.fixture {
                (
                    "Fixture kind",
                    &[
                        "Sink",
                        "Lavatory",
                        "Toilet",
                        "Bathtub",
                        "Shower",
                        "Range",
                        "Refrigerator",
                        "Dishwasher",
                        "UtilitySink",
                        "LaundrySink",
                        "FaucetBath",
                        "FaucetKitchen",
                        "FaucetBar",
                        "ShowerValve",
                        "TubFiller",
                        "WaterHeater",
                        "WaterHeaterTankless",
                        "Furnace",
                        "AirHandler",
                        "HeatPump",
                        "WaterSoftener",
                        "SumpPump",
                        "ElectricalPanel",
                    ],
                )
            } else {
                ("Cabinet kind", &["Base", "Wall", "Tall"])
            };
            Prompt::new(format!("{msg} [{}]:", kw.join("/")), Accept::TEXT).kw(kw)
        } else {
            Prompt::new("Specify insertion point:", Accept::POINT)
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (self.kind, i) {
            (_, Input::Cancel) => Ok(Step::Cancel),
            (None, Input::Keyword(k)) | (None, Input::Text(k)) => {
                self.kind = self.kind_from(&k);
                Ok(Step::Continue)
            }
            (Some(kind), Input::Point(pt)) if pt.is_finite() => {
                let cmd = self.name();
                let params = click_params(s.doc()?, self.fixture, kind, pt);
                s.execute(cmd, &params).map(|_| Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::Wall;

    fn session() -> Session {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
            d.touch_arch();
        }
        s
    }

    fn run(s: &mut Session, cmd: &str, p: Value) -> Result<Value> {
        s.execute(cmd, &p)
    }

    fn cabinets(s: &Session) -> Vec<Cabinet> {
        s.doc().map(|d| d.arch.cabinets.clone()).unwrap_or_default()
    }

    #[test]
    fn a_click_backs_an_item_onto_either_face_of_a_wall() {
        // The wall runs along +x, 0.2 thick: its left face is y = 0.1, its right face y = -0.1.
        for (y, rotation) in [(0.3, 0.0), (-0.3, 180.0)] {
            let mut s = session();
            s.doc_mut().unwrap().arch.walls[0].exterior = false;
            let p = click_params(s.doc().unwrap(), false, "base", Vec2::new(2.0, y));
            run(&mut s, "cabinet", p).unwrap();
            let c = cabinets(&s).remove(0);
            let turned = (c.rotation - rotation).rem_euclid(360.0);
            assert!(turned < 1e-6 || turned > 360.0 - 1e-6, "rotation {} on the side y = {y}", c.rotation);
            assert!((c.position.x - 2.0).abs() < 1e-9);
            // The position is the middle of the item's back edge.
            assert!((c.position.y.abs() - 0.1).abs() < 1e-9 && c.position.y * y > 0.0, "at {:?}", c.position);
        }
    }

    #[test]
    fn a_sink_over_a_base_makes_it_a_sink_base() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [3.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0] })).unwrap();
        let cabs = cabinets(&s);
        assert_eq!(cabs.iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true, false]);
        // Removing the sink does not clear it.
        run(&mut s, "fixture.delete", json!({ "id": "fx0" })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        // A wall cabinet is refused the field.
        assert!(run(&mut s, "cabinet", json!({ "kind": "wall", "at": [2.0, 2.0], "sinkBase": true })).is_err());
    }

    #[test]
    fn a_sink_across_two_cabinets_marks_neither() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "widths": [0.6, 0.6] })).unwrap();
        // The run's first cabinet is centred on `at`; the two share the edge at x = 1.3.
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.3, 1.0] })).unwrap();
        assert!(cabinets(&s).iter().all(|c| !c.sink_base));
    }

    #[test]
    fn a_lavatory_counts() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.0, 1.0] })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn sink_base_can_be_cleared() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "sinkBase": true })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        run(&mut s, "cabinet.edit", json!({ "id": "cb0", "sinkBase": false })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| !c.sink_base));
    }

    #[test]
    fn cabinet_rows_carry_their_trade_code() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [3.0, 1.0], "sinkBase": true })).unwrap();
        let r = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap();
        let rows = r.get("cabinets").and_then(Value::as_array).cloned().unwrap_or_default();
        let marks: Vec<String> = rows.iter().filter_map(|r| r.get("mark").and_then(Value::as_str).map(String::from)).collect();
        assert_eq!(marks.len(), 2);
        assert!(marks.first().is_some_and(|m| m.starts_with('B')));
        assert!(marks.get(1).is_some_and(|m| m.starts_with("SB")));
        assert_eq!(rows.get(1).and_then(|r| r.get("sinkBase")), Some(&json!(true)));
    }

    #[test]
    fn cabinet_opts_error_refuses_whole_call() {
        let mut s = session();
        // Invalid construction should refuse the whole call, placing nothing
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "widths": [0.6, 0.6], "construction": "invalid" }));
        assert!(r.is_err());
        assert!(cabinets(&s).is_empty());
        // Invalid mount should refuse the whole call
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [2.0, 1.0], "widths": [0.6, 0.6], "mount": "invalid" }));
        assert!(r.is_err());
        assert!(cabinets(&s).is_empty());
    }

    #[test]
    fn cabinet_accepts_fronts_open() {
        let mut s = session();
        let r = run(&mut s, "cabinet", json!({ "kind": "wall", "at": [1.0, 1.0], "fronts": "open" }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(cabinets(&s).first().map(|c| c.fronts), Some(Fronts::Open));
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [2.0, 1.0], "fronts": "sideways" }));
        assert!(r.is_err());
        let r = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "fronts": "doors" }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(cabinets(&s).first().map(|c| c.fronts), Some(Fronts::Doors));
        let r = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "fronts": "open" }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(cabinets(&s).first().map(|c| c.fronts), Some(Fronts::Open));
    }

    #[test]
    fn cabinet_opts_hook_is_called_on_create_and_edit() {
        use super::super::cabinet_opts::CALLS;
        let mut s = session();
        CALLS.with(|c| c.set((0, 0)));
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "widths": [0.6, 0.6] }));
        assert!(r.is_ok(), "{r:?}");
        // Parsed once per call, applied to every cabinet of the run.
        assert_eq!(CALLS.with(|c| c.get()), (1, 2));
        let r = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "height": 0.9 }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(CALLS.with(|c| c.get()), (2, 3));
    }

    /// A session on a 4 m wall whose library holds a "pull" item `own:bar` and a non-pull `own:chair`.
    fn pull_session(dir: &crate::temp_dir::TempDir) -> Session {
        use cadcraft_arch::library::{ItemKind, ItemRecord};
        std::fs::create_dir_all(dir.join("user")).ok();
        dir.file("user/bar.glb", crate::library::testing::glb([0.1, 0.02, 0.02]));
        dir.file("user/chair.glb", crate::library::testing::glb([0.5, 0.5, 0.9]));
        let mut s = crate::library::testing::session(dir);
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
            d.touch_arch();
        }
        for (id, ty, file) in [("own:bar", "pull", "bar.glb"), ("own:chair", "chair", "chair.glb")] {
            s.library.add_user_item(ItemRecord {
                id: id.into(),
                name: id.into(),
                kind: ItemKind::Symbol,
                symbol_type: ty.into(),
                licence: "CC0-1.0".into(),
                file: Some(file.into()),
                ..Default::default()
            });
        }
        s
    }

    fn symbol_keys(s: &Session) -> Vec<String> {
        s.doc().map(|d| d.arch.symbols.keys().cloned().collect()).unwrap_or_default()
    }

    /// The `cabinets` rows `arch.inspect` reports, or `Null` on a refusal.
    fn inspect_rows(s: &mut Session) -> Value {
        run(s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default()
    }

    #[test]
    fn cabinet_takes_hinge_latch_and_finish() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware");
        let mut s = pull_session(&dir);
        let r = run(
            &mut s,
            "cabinet",
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "fronts": "doors", "hinge": "hardware:hinge-butt", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass" }),
        );
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!(
            (c.hinge.as_deref(), c.latch.as_deref(), c.hardware_finish.as_deref()),
            (Some("hardware:hinge-butt"), Some("hardware:latch-magnetic"), Some("brass"))
        );
        let keys = symbol_keys(&s);
        assert!(keys.iter().any(|k| k == "hardware:hinge-butt") && keys.iter().any(|k| k == "hardware:latch-magnetic"), "{keys:?}");
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        let row = &v["cabinets"][0];
        assert_eq!((row["hinge"].as_str(), row["hardwareFinish"].as_str()), (Some("hardware:hinge-butt"), Some("brass")));
        assert!(row["hinges"].as_u64() >= Some(2) && row["latches"].as_u64() >= Some(1), "{row}");
        // Edits clear and replace.
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "hinge": null, "hardwareFinish": null })).is_ok());
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((c.hinge, c.hardware_finish), (None, None));
        assert_eq!(c.latch.as_deref(), Some("hardware:latch-magnetic"));
        // Anything else is refused, naming the field.
        for (field, value) in [
            ("hinge", json!("hardware:latch-roller")),
            ("latch", json!("hardware:hinge-butt")),
            ("hinge", json!("own:bar")),
            ("hinge", json!("nope")),
            ("latch", json!(3)),
            ("hardwareFinish", json!("gold-leaf")),
            ("hardwareFinish", json!(4)),
        ] {
            let msg = run(&mut s, "cabinet.edit", json!({ "id": "cb0", field: value })).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(msg.contains(field), "{field}: {msg}");
        }
    }

    /// A refused hardware option leaves the drawing exactly as it was, symbols included.
    #[test]
    fn a_refused_hardware_option_changes_nothing() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-refused");
        let mut s = pull_session(&dir);
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "fronts": "doors" })).is_ok());
        let before = s.doc().map(|d| d.arch.clone()).ok();
        for p in [
            json!({ "id": "cb0", "hinge": "own:chair" }),
            json!({ "id": "cb0", "latch": "" }),
            json!({ "id": "cb0", "hardwareFinish": "" }),
            json!({ "id": "cb0", "hardwareFinish": "gold-leaf" }),
            json!({ "id": "cb0", "hinge": null, "hardwareFinish": "gold-leaf" }),
            json!({ "id": "cb9", "hinge": "hardware:hinge-butt" }),
        ] {
            let msg = run(&mut s, "cabinet.edit", p.clone()).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(msg.contains("cb9") || msg.contains("hinge") || msg.contains("latch") || msg.contains("hardwareFinish"), "{p}: {msg}");
        }
        let after = s.doc().map(|d| d.arch.clone()).ok();
        assert_eq!(before, after);
        assert_eq!(cabinets(&s).len(), 1);
    }

    /// A user copy of a hardware item is accepted, keeps its own id and stores its mesh; a latch
    /// field still refuses a hinge item, naming the field.
    #[test]
    fn a_user_copy_of_a_hardware_item_is_accepted() {
        use cadcraft_arch::library::{ItemKind, ItemRecord};
        let dir = crate::temp_dir::TempDir::new("casework-hardware-copy");
        let mut s = pull_session(&dir);
        s.library.add_user_item(ItemRecord {
            id: "own:hinge-copy".into(),
            name: "own hinge".into(),
            kind: ItemKind::Symbol,
            symbol_type: "hinge".into(),
            licence: "CC0-1.0".into(),
            of: Some("hardware:hinge-butt".into()),
            ..Default::default()
        });
        let r = run(
            &mut s,
            "cabinet",
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "fronts": "doors", "hinge": "own:hinge-copy", "hardwareFinish": "brass" }),
        );
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!(c.hinge.as_deref(), Some("own:hinge-copy"));
        let keys = symbol_keys(&s);
        assert!(keys.iter().any(|k| k == "own:hinge-copy"), "{keys:?}");
        let msg = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 2.0, "latch": "own:hinge-copy" }))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(msg.contains("latch"), "{msg}");
    }

    #[test]
    fn hardware_finish_recolours_the_pull() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-pull");
        let mut s = pull_session(&dir);
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "pull": "hardware:pull-bar-128" }));
        assert!(r.is_ok(), "{r:?}");
        let colour = |s: &Session| {
            let d = s.doc().ok();
            let key = d.as_ref().and_then(|d| d.arch.cabinets.first()).and_then(|c| c.pull_symbol.clone()).unwrap_or_default();
            d.and_then(|d| d.arch.symbols.get(&key).and_then(|m| m.parts.first().map(|p| p.base_color)))
        };
        let before = colour(&s);
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "hardwareFinish": "black" })).is_ok());
        let after = colour(&s);
        assert!(before.is_some() && after.is_some());
        assert_ne!(before, after, "the pull took the finish");
        // A pull that is not hardware keeps its own mesh.
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "pull": "own:bar" })).is_ok());
        let own = colour(&s);
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "hardwareFinish": "brass" })).is_ok());
        assert_eq!(colour(&s), own);
    }

    #[test]
    fn cabinet_takes_styles_and_a_pull() {
        let dir = crate::temp_dir::TempDir::new("casework-pull");
        let mut s = pull_session(&dir);
        let r = run(
            &mut s,
            "cabinet",
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "doorStyle": "shaker", "drawerStyle": "raised-panel", "pull": "own:bar" }),
        );
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!(c.door_style, FrontStyle::Shaker);
        assert_eq!(c.drawer_style, FrontStyle::RaisedPanel);
        assert_eq!(c.pull.as_deref(), Some("own:bar"));
        let key = c.pull_symbol.clone().unwrap_or_default();
        assert!(!key.is_empty());
        assert_eq!(symbol_keys(&s), vec![key]);
        // Without the fields the defaults hold.
        let r = run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w0", "offset": 3.0 }));
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).get(1).cloned().unwrap_or_default();
        assert_eq!((c.door_style, c.drawer_style, c.pull), (FrontStyle::Slab, FrontStyle::Slab, None));
    }

    #[test]
    fn cabinet_edit_changes_and_clears_the_pull() {
        let dir = crate::temp_dir::TempDir::new("casework-pull-edit");
        let mut s = pull_session(&dir);
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 })).is_ok());
        let r = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "pull": "own:bar", "doorStyle": "shaker" }));
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!(c.pull.as_deref(), Some("own:bar"));
        assert!(c.pull_symbol.is_some());
        assert_eq!(c.door_style, FrontStyle::Shaker);
        assert_eq!(c.drawer_style, FrontStyle::Slab);
        // Editing something else keeps the pull.
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "drawerStyle": "shaker" })).is_ok());
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((c.pull.as_deref(), c.drawer_style), (Some("own:bar"), FrontStyle::Shaker));
        // null removes it.
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "pull": null })).is_ok());
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((c.pull, c.pull_symbol), (None, None));
    }

    #[test]
    fn a_run_shares_its_parts() {
        let dir = crate::temp_dir::TempDir::new("casework-pull-run");
        let mut s = pull_session(&dir);
        let r = run(
            &mut s,
            "cabinet",
            json!({ "kind": "base", "wall": "w0", "offset": 0.5, "widths": [0.6, 0.9, 0.45], "doorStyle": "raised-panel", "drawerStyle": "shaker", "pull": "own:bar" }),
        );
        assert!(r.is_ok(), "{r:?}");
        let cs = cabinets(&s);
        assert_eq!(cs.len(), 3);
        let first = cs.first().and_then(|c| c.pull_symbol.clone());
        for c in &cs {
            assert_eq!(c.door_style, FrontStyle::RaisedPanel);
            assert_eq!(c.drawer_style, FrontStyle::Shaker);
            assert_eq!(c.pull.as_deref(), Some("own:bar"));
            assert_eq!(c.pull_symbol, first);
        }
        assert_eq!(symbol_keys(&s).len(), 1);
    }

    #[test]
    fn unknown_styles_and_pulls_are_refused_before_any_change() {
        let dir = crate::temp_dir::TempDir::new("casework-pull-refused");
        let mut s = pull_session(&dir);
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 })).is_ok());
        let before = s.doc().map(|d| d.arch.clone()).ok();
        for p in [
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "doorStyle": "arched" }),
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "drawerStyle": 3 }),
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "pull": "nope" }),
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "pull": "own:chair" }),
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "pull": 5 }),
            json!({ "kind": "base", "wall": "w0", "offset": 2.0, "pull": "own:bar", "doorStyle": "arched" }),
        ] {
            assert!(run(&mut s, "cabinet", p.clone()).is_err(), "{p}");
        }
        for p in [
            json!({ "id": "cb0", "doorStyle": "Shaker" }),
            json!({ "id": "cb0", "pull": "nope" }),
            json!({ "id": "cb0", "pull": "own:chair" }),
            json!({ "id": "cb0", "pull": "own:bar", "drawerStyle": "fancy" }),
            json!({ "id": "cb0", "pull": 7 }),
        ] {
            assert!(run(&mut s, "cabinet.edit", p.clone()).is_err(), "{p}");
        }
        let after = s.doc().map(|d| d.arch.clone()).ok();
        assert_eq!(before, after);
        assert!(symbol_keys(&s).is_empty());
    }

    #[test]
    fn cabinet_on_a_wall_backs_onto_its_left_face() {
        let mut s = session();
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 })).unwrap_or(Value::Null);
        assert_eq!(r["cabinets"], json!(["cb0"]), "{r}");
        assert!(r["handles"][0].as_str().is_some_and(|h| h.starts_with("a005")), "{r}");
        let c = cabinets(&s);
        let c = c.first().cloned().unwrap_or_default();
        assert!((c.position.x - 1.0).abs() < 1e-9 && (c.position.y - 0.1).abs() < 1e-9);
        assert!(c.rotation.abs() < 1e-9);
        assert_eq!(c.doors, 1);
        // The wall cabinet layer and a wide cabinet's two doors.
        let r = run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w0", "offset": 2.5, "width": 0.9 }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(cabinets(&s).get(1).map(|c| c.doors), Some(2));
        let layers = s.doc().map(|d| d.layer("A-FLOR-CASE-UPPR").is_some()).unwrap_or(false);
        assert!(layers);
    }

    #[test]
    fn cabinet_command_door_pairs() {
        let mut s = session();
        for (w, offset) in [(0.610, 0.5), (0.686, 1.5), (0.762, 2.5)] {
            let r = run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w0", "offset": offset, "width": w }));
            assert!(r.is_ok(), "{r:?}");
        }
        assert_eq!(cabinets(&s).iter().map(|c| c.doors).collect::<Vec<_>>(), vec![1, 1, 2]);
        let r = run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w0", "offset": 3.3, "width": 0.762, "doors": 1 }));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(cabinets(&s).get(3).map(|c| c.doors), Some(1));
    }

    #[test]
    fn cabinet_run_places_edge_to_edge() {
        let mut s = session();
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 0.5, "widths": [0.6, 0.9, 0.45] })).unwrap_or(Value::Null);
        assert_eq!(r["cabinets"], json!(["cb0", "cb1", "cb2"]), "{r}");
        let c = cabinets(&s);
        let xs: Vec<f64> = c.iter().map(|c| c.position.x).collect();
        assert!((xs[0] - 0.5).abs() < 1e-9);
        assert!((xs[1] - (0.5 + 0.3 + 0.45)).abs() < 1e-9, "{xs:?}");
        assert!((xs[2] - (0.5 + 0.3 + 0.9 + 0.225)).abs() < 1e-9, "{xs:?}");
        assert_eq!(c.iter().map(|c| c.doors).collect::<Vec<_>>(), vec![1, 2, 1]);
    }

    #[test]
    fn cabinet_refuses_a_wall_cabinet_counter() {
        let mut s = session();
        assert!(run(&mut s, "cabinet", json!({ "kind": "wall", "at": [1, 1], "counter": true })).is_err());
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "at": [1, 1], "width": "0.6" })).is_err());
        assert!(run(&mut s, "cabinet", json!({ "kind": ["base"], "at": [1, 1] })).is_err());
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "at": [1, 1], "fronts": "glass" })).is_err());
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "at": [1, 1], "width": 0.6, "widths": [0.6] })).is_err());
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "at": [1, 1], "widths": [] })).is_err());
        assert!(cabinets(&s).is_empty());
    }

    #[test]
    fn cabinet_refuses_a_run_past_the_wall_end_and_places_nothing() {
        let mut s = session();
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 3.0, "widths": [0.6, 0.6, 0.6] }));
        assert!(r.is_err());
        assert!(cabinets(&s).is_empty());
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [0, 0], "widths": vec![0.3; 33] }));
        assert!(r.is_err());
        assert!(cabinets(&s).is_empty());
    }

    #[test]
    fn cabinet_edit_and_delete() {
        let mut s = session();
        let _ = run(&mut s, "cabinet", json!({ "kind": "base", "at": [1, 1] }));
        let r = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "width": 0.9, "rotation": 90, "drawers": 2 }));
        assert!(r.is_ok(), "{r:?}");
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert!((c.width - 0.9).abs() < 1e-12 && (c.rotation - 90.0).abs() < 1e-12 && c.drawers == 2);
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "width": 5.0 })).is_err());
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb9", "width": 0.5 })).is_err());
        assert!((cabinets(&s).first().map_or(0.0, |c| c.width) - 0.9).abs() < 1e-12);
        let r = run(&mut s, "cabinet.delete", json!({ "id": "cb0" })).unwrap_or(Value::Null);
        assert_eq!(r["deleted"], "cb0");
        assert!(cabinets(&s).is_empty());
        assert!(run(&mut s, "cabinet.delete", json!({ "id": "cb0" })).is_err());
    }

    #[test]
    fn fixture_kinds_take_their_defaults() {
        let mut s = session();
        for (name, kind) in FIXTURE_KINDS {
            let r = run(&mut s, "fixture", json!({ "kind": name, "at": [2, 2] }));
            assert!(r.is_ok(), "{name}: {r:?}");
            let d = fixture_defaults(kind);
            let f = s.doc().ok().and_then(|doc| doc.arch.fixtures.last().cloned()).unwrap_or_default();
            assert_eq!(f.kind, kind);
            assert!((f.width - d.width).abs() < 1e-12 && (f.elevation - d.elevation).abs() < 1e-12);
        }
        let t = run(&mut s, "fixture.types", json!({})).unwrap_or(Value::Null);
        assert_eq!(t["types"].as_array().map(Vec::len), Some(23));
        let r = run(&mut s, "fixture", json!({ "kind": "toilet", "wall": "w0", "offset": 1.0 })).unwrap_or(Value::Null);
        assert_eq!(r["fixtures"], json!(["fx23"]));
        assert!(run(&mut s, "fixture.edit", json!({ "id": "fx23", "rotation": 45 })).is_ok());
        assert!(run(&mut s, "fixture.delete", json!({ "id": "fx23" })).is_ok());
    }

    #[test]
    fn fixture_command_places_every_kind() {
        let mut s = session();
        for (name, _) in FIXTURE_KINDS {
            let r = run(&mut s, "fixture", json!({ "kind": name, "at": [2, 2] }));
            assert!(r.is_ok(), "{name}: {r:?}");
        }
        assert_eq!(fixtures(&s).len(), 23);
    }

    #[test]
    fn fixture_inspect_reports_symbol_and_layer() {
        let mut s = session();
        let _ = run(&mut s, "fixture", json!({ "kind": "water-heater", "at": [1, 1] }));
        let _ = run(&mut s, "fixture", json!({ "kind": "electrical-panel", "at": [2, 1] }));
        let _ = run(&mut s, "fixture", json!({ "kind": "sink", "at": [3, 1] }));
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        let f0 = &v["fixtures"][0];
        assert_eq!(f0["symbol"], "WH", "{v}");
        assert_eq!(f0["layer"], "M-EQPM", "{v}");
        let f1 = &v["fixtures"][1];
        assert_eq!(f1["symbol"], "EP", "{v}");
        assert_eq!(f1["layer"], "E-POWR-PANL", "{v}");
        let f2 = &v["fixtures"][2];
        assert_eq!(f2["symbol"], "SK", "{v}");
        assert_eq!(f2["layer"], "P-FLOR-FIXT", "{v}");
    }

    #[test]
    fn fixture_refuses_a_hostile_size() {
        let mut s = session();
        for p in [
            json!({ "kind": "sink", "at": [0, 0], "width": 1e300 }),
            json!({ "kind": "sink", "at": [0, 0], "width": -1 }),
            json!({ "kind": "sink", "at": [0, 0], "height": "tall" }),
            json!({ "kind": "sink", "at": [0, 0], "elevation": 9 }),
            json!({ "kind": "bidet", "at": [0, 0] }),
            json!({ "kind": "sink", "wall": "w9", "offset": 1 }),
            json!({ "kind": "sink", "at": [0, 0], "level": "attic" }),
            json!({ "kind": "sink", "at": [1e9, 0] }),
            json!({ "kind": "sink" }),
        ] {
            assert!(run(&mut s, "fixture", p.clone()).is_err(), "{p}");
        }
        assert!(s.doc().map(|d| d.arch.fixtures.is_empty()).unwrap_or(false));
    }

    #[test]
    fn inspect_cabinets_report_counter_top() {
        let mut s = session();
        let _ = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 }));
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        let c = &v["cabinets"][0];
        assert_eq!(c["wall"], "w0", "{v}");
        let a = c["alongWall"].as_array().cloned().unwrap_or_default();
        assert_eq!(a.len(), 2, "{v}");
        assert!((a[0].as_f64().unwrap_or(0.0) - 0.7).abs() < 1e-9 && (a[1].as_f64().unwrap_or(0.0) - 1.3).abs() < 1e-9, "{v}");
        assert!((c["counterTop"].as_f64().unwrap_or(0.0) - (0.876 + 0.038)).abs() < 1e-9, "{v}");
    }

    #[test]
    fn inspect_lists_cabinets_with_counter_top() {
        let mut s = session();
        let _ = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 }));
        let _ = run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w0", "offset": 2.0 }));
        let _ = run(&mut s, "fixture", json!({ "kind": "range", "wall": "w0", "offset": 3.0 }));
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true, "fixtures": true })).unwrap_or(Value::Null);
        let cabs = v["cabinets"].as_array().cloned().unwrap_or_default();
        assert_eq!(cabs.len(), 2, "{v}");
        assert_eq!(cabs[0]["id"], "cb0");
        assert_eq!(cabs[0]["kind"], "base");
        assert_eq!(cabs[0]["fronts"], "drawerOverDoor");
        assert_eq!(cabs[0]["layer"], "A-FLOR-CASE");
        assert!((cabs[0]["counterTop"].as_f64().unwrap_or(0.0) - 0.914).abs() < 1e-9, "{v}");
        assert!(cabs[1]["counterTop"].is_null());
        assert_eq!(v["fixtures"][0]["id"], "fx0");
        assert_eq!(v["fixtures"][0]["layer"], "A-FLOR-APPL");
    }

    #[test]
    fn inspect_fixture_and_furnishing_rows_report_room() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.rooms.push(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                room_type: cadcraft_doc::arch::RoomType::Living,
                ..cadcraft_doc::arch::Room::default()
            });
            d.touch_arch();
        }

        // A toilet fixture inside the 6x4 room reports r0.
        let r = run(&mut s, "fixture", json!({ "kind": "toilet", "at": [3.0, 2.0] }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        assert_eq!(v["fixtures"][0]["room"], json!("r0"));

        // The same fixture moved outside the room reports null.
        let r = run(&mut s, "fixture.edit", json!({ "id": "fx0", "at": [9.0, 9.0] }));
        assert!(r.is_ok(), "{r:?}");
        let v2 = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        assert_eq!(v2["fixtures"][0]["room"], Value::Null);

        // A furnishing at the room's centre reports r0.
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_furnishing(cadcraft_doc::arch::Furnishing {
                item: "armchair".into(),
                at: [3.0, 2.0],
                ..cadcraft_doc::arch::Furnishing::default()
            });
            d.touch_arch();
        }
        let v3 = run(&mut s, "arch.inspect", json!({ "furnishings": true })).unwrap_or(Value::Null);
        assert_eq!(v3["furnishings"][0]["room"], json!("r0"));
    }

    #[test]
    fn inspect_fixture_in_room_hole_reports_null() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.rooms.push(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 6.0), Vec2::new(0.0, 6.0)],
                holes: vec![vec![Vec2::new(2.0, 2.0), Vec2::new(4.0, 2.0), Vec2::new(4.0, 4.0), Vec2::new(2.0, 4.0)]],
                room_type: cadcraft_doc::arch::RoomType::Living,
                ..cadcraft_doc::arch::Room::default()
            });
            d.touch_arch();
        }

        // Fixture inside the hole.
        let r = run(&mut s, "fixture", json!({ "kind": "toilet", "at": [3.0, 3.0] }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        assert_eq!(v["fixtures"][0]["room"], Value::Null, "fixture in hole should report null room");

        // Fixture in the room but outside the hole.
        let r = run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0] }));
        assert!(r.is_ok(), "{r:?}");
        let v2 = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        assert_eq!(v2["fixtures"][1]["room"], json!("r0"), "fixture in room should report r0");
    }

    #[test]
    fn inspect_fixture_on_wrong_level_reports_null() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.rooms.push(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                room_type: cadcraft_doc::arch::RoomType::Living,
                ..cadcraft_doc::arch::Room::default()
            });
            d.arch.levels.push(cadcraft_doc::arch::Level {
                index: 1,
                name: "Level 2".to_string(),
                elevation: 3.0,
                ..cadcraft_doc::arch::Level::default()
            });
            d.touch_arch();
        }

        // Fixture on level 1, room on level 0.
        let r = run(&mut s, "fixture", json!({ "kind": "toilet", "at": [3.0, 2.0], "level": 1 }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "fixtures": true })).unwrap_or(Value::Null);
        assert_eq!(v["fixtures"][0]["room"], Value::Null, "fixture on different level should report null room");
    }

    #[test]
    fn inspect_free_standing_cabinet_reports_null_wall() {
        let mut s = session();
        // Place a cabinet free-standing (not against a wall)
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "at": [2.0, 2.0] }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        let c = &v["cabinets"][0];
        assert_eq!(c["wall"], Value::Null, "free-standing cabinet should report null wall: {v}");
        assert_eq!(c["alongWall"], Value::Null, "free-standing cabinet should report null alongWall: {v}");
    }

    #[test]
    fn inspect_multiple_cabinets_each_report_own_host() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), 0.2));
            d.touch_arch();
        }
        // Cabinet on w0 (horizontal wall)
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 }));
        assert!(r.is_ok(), "{r:?}");
        // Cabinet on w1 (vertical wall)
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w1", "offset": 2.0 }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w0", "{v}");
        let a0 = v["cabinets"][0]["alongWall"].as_array().cloned().unwrap_or_default();
        assert!((a0[0].as_f64().unwrap_or(0.0) - 0.7).abs() < 1e-9 && (a0[1].as_f64().unwrap_or(0.0) - 1.3).abs() < 1e-9, "{v}");
        assert_eq!(v["cabinets"][1]["wall"], "w1", "{v}");
        let a1 = v["cabinets"][1]["alongWall"].as_array().cloned().unwrap_or_default();
        assert!((a1[0].as_f64().unwrap_or(0.0) - 1.7).abs() < 1e-9 && (a1[1].as_f64().unwrap_or(0.0) - 2.3).abs() < 1e-9, "{v}");
    }

    #[test]
    fn inspect_cabinet_at_wall_end_reports_correct_span() {
        let mut s = session();
        // Wall is 4m; place cabinet at offset 3.7 so it ends exactly at the wall end
        let r = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 3.7 }));
        assert!(r.is_ok(), "{r:?}");
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        let c = &v["cabinets"][0];
        assert_eq!(c["wall"], "w0", "{v}");
        let a = c["alongWall"].as_array().cloned().unwrap_or_default();
        assert!((a[0].as_f64().unwrap_or(0.0) - 3.4).abs() < 1e-9 && (a[1].as_f64().unwrap_or(0.0) - 4.0).abs() < 1e-9, "{v}");
    }

    #[test]
    fn arch_default_on_cabinet_with_pull_includes_pull() {
        let dir = crate::temp_dir::TempDir::new("casework-pull-default");
        let mut s = pull_session(&dir);
        let _ = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "pull": "own:bar" }));
        let r = run(&mut s, "arch.default", json!({ "id": "cb0" })).unwrap_or(Value::Null);
        assert_eq!(r["kind"], "cabinet.base");
        assert_eq!(r["default"]["pull"], "own:bar");
    }

    #[test]
    fn arch_default_on_cabinet_with_pull_cleared_excludes_pull() {
        let dir = crate::temp_dir::TempDir::new("casework-pull-default-clear");
        let mut s = pull_session(&dir);
        let _ = run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "pull": "own:bar" }));
        let _ = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "pull": null }));
        let r = run(&mut s, "arch.default", json!({ "id": "cb0" })).unwrap_or(Value::Null);
        assert_eq!(r["kind"], "cabinet.base");
        assert!(r["default"].get("pull").is_none());
    }

    /// The 8 x 8 m house of the acceptance check, walls counter-clockwise.
    fn square_house() -> Session {
        let mut s = Session::new();
        let r = run(&mut s, "wall", json!({ "points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true }));
        assert!(r.is_ok(), "{r:?}");
        s
    }

    fn click(s: &mut Session, cmd: &str, kind: &str, x: f64, y: f64) {
        assert!(s.start(cmd).is_ok());
        assert!(s.input(Input::Keyword(kind.into())).is_ok());
        let r = s.input(Input::Point(Vec2::new(x, y)));
        assert!(r.is_ok(), "{r:?}");
    }

    fn fixtures(s: &Session) -> Vec<Fixture> {
        s.doc().map(|d| d.arch.fixtures.clone()).unwrap_or_default()
    }

    fn near(p: Vec2, x: f64, y: f64) -> bool {
        (p.x - x).abs() < 1e-6 && (p.y - y).abs() < 1e-6
    }

    /// A square house on level 0 and an identical square on level 1, with level 1 shown.
    fn two_level_square() -> Session {
        let mut s = Session::new();
        run(&mut s, "level", json!({ "above": 0 }));
        let ring = json!([[-0.1, -0.1], [4.1, -0.1], [4.1, 4.1], [-0.1, 4.1], [-0.1, -0.1]]);
        run(&mut s, "wall", json!({ "points": ring, "thickness": 0.2, "exterior": true }));
        run(&mut s, "wall", json!({ "points": ring, "thickness": 0.2, "exterior": true, "level": 1 }));
        s.doc_mut().unwrap().arch.plan_level = Some(1);
        s
    }

    /// A base cabinet clicked 0.4 m inside the level-1 north wall backs onto that wall and is on level 1.
    #[test]
    fn cabinet_click_on_level_two_backs_onto_a_level_two_wall() {
        let mut s = two_level_square();
        // The level-1 north wall's reference line is at y = 4.1, inside face at y = 4.0;
        // click 0.4 m inside the room from that face: (1.0, 3.6).
        click(&mut s, "cabinet", "Base", 1.0, 3.6);
        let c = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!(c.level, 1);
        assert!((c.position.y - 4.0).abs() < 1e-9, "backed onto the north wall: y {}", c.position.y);
        assert!(c.position.x > 0.0 && c.position.x < 4.1, "along the north wall: x {}", c.position.x);
    }

    /// A fixture clicked in open floor on the shown level 1 is placed on level 1.
    #[test]
    fn fixture_click_on_level_two_is_on_level_two() {
        let mut s = two_level_square();
        // Click far from any wall so the fixture is placed free.
        click(&mut s, "fixture", "sink", 2.0, 2.0);
        let f = fixtures(&s).first().cloned().unwrap_or_default();
        assert_eq!(f.level, 1);
    }

    #[test]
    fn cabinet_click_near_a_wall_backs_onto_its_inside_face() {
        let mut s = square_house();
        click(&mut s, "cabinet", "Base", 12.0, 12.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 12.9), "{:?}", c[0].position);
        assert!((c[0].rotation - 180.0).abs() < 1e-6, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w2", "{v}");
    }

    #[test]
    fn fixture_click_near_a_wall_backs_onto_it() {
        let mut s = square_house();
        click(&mut s, "fixture", "sink", 9.0, 5.3);
        let f = fixtures(&s);
        assert_eq!(f.len(), 1);
        assert!(near(f[0].position, 9.0, 5.1), "{:?}", f[0].position);
        assert!(f[0].rotation.abs() < 1e-6, "{}", f[0].rotation);
    }

    #[test]
    fn a_click_in_open_floor_still_places_a_free_cabinet() {
        let mut s = square_house();
        click(&mut s, "cabinet", "Base", 12.0, 9.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 9.0), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_on_the_wall_face_backs_onto_it() {
        let mut s = square_house();
        // Click exactly on the inside face of the north wall (y=12.9)
        click(&mut s, "cabinet", "Base", 12.0, 12.9);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Position should be on the face (12.9)
        assert!(near(c[0].position, 12.0, 12.9), "{:?}", c[0].position);
        // Rotation 180 (facing south/into room)
        assert!((c[0].rotation - 180.0).abs() < 1e-6, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w2", "{v}");
    }

    #[test]
    fn a_click_far_from_any_wall_is_free() {
        let mut s = square_house();
        // Click in the middle of the house, far from walls
        click(&mut s, "cabinet", "Base", 12.0, 9.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 9.0), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_deep_in_the_room_is_free() {
        let mut s = square_house();
        // Click deep in the room, beyond the depth threshold from the north wall
        // North wall inside face is 12.9. Cabinet depth is 0.6.
        // Threshold is thickness/2 + depth + 0.1 = 0.1 + 0.6 + 0.1 = 0.8.
        // So y < 12.9 - 0.8 = 12.1 should be free.
        click(&mut s, "cabinet", "Base", 12.0, 11.5);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 11.5), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_near_a_wall_end_keeps_the_cabinet_on_the_wall() {
        let mut s = session();
        // Wall is (0,0)->(4,0), thickness 0.2. Inside face y=0.1.
        // Click (0.1, 0.3).
        // w0 dir (1,0). perp (0,1). left (0,1).
        // t = 0.1. n = (0.1, 0.3).dot(0,1) - 0.1 = 0.2.
        // Range: 0.1 - 0.05 <= 0.2 <= 0.1 + 0.6 + 0.1 => 0.05 <= 0.2 <= 0.8. Qualifies.
        // Width 0.6. Offset clamped to [0.3, 3.7]. 0.1 -> 0.3.
        // Pos: start + dir*0.3 + left*0.1 = (0.3, 0.1).
        click(&mut s, "cabinet", "Base", 0.1, 0.3);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 0.3, 0.1), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_end_clamps_offset() {
        let mut s = square_house();
        // Click near the left end of the north wall (x=8).
        // Wall w2 runs from (16,13) to (8,13). Length 8.
        // Cabinet width 0.6. Half-width 0.3.
        // Click at x=8.1.
        // t = (8.1 - 16) * -1 = 7.9.
        // clamped to [0.3, 7.7]. 7.9 > 7.7, so offset becomes 7.7.
        // Position along wall: start + dir * 7.7 = (16,13) + (-1,0)*7.7 = (8.3, 13).
        // Left face is y=12.9. Position is (8.3, 12.9).
        // Note: Click (8.1, 12.8) is also close to w3 (west wall).
        // w3 from_face is 0.0, w2 from_face is 0.1. w3 wins.
        // w3 t=0.2, clamped to 0.3. Pos (8.1, 12.7).
        // To test w2 clamping, we click further from the corner.
        click(&mut s, "cabinet", "Base", 9.0, 12.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 9.0, 12.9), "{:?}", c[0].position);
        assert!((c[0].rotation - 180.0).abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_start_clamps_offset() {
        let mut s = square_house();
        // Click near the right end of the north wall (x=16).
        // t = (15.9 - 16) * -1 = 0.1.
        // clamped to [0.3, 7.7]. 0.1 < 0.3, so offset becomes 0.3.
        // Position: start + dir * 0.3 = (16,13) + (-1,0)*0.3 = (15.7, 13).
        // Left face y=12.9. Position (15.7, 12.9).
        // Note: Click (15.9, 12.8) is also close to w1 (east wall).
        // w1 from_face is 0.0, w2 from_face is 0.1. w1 wins.
        // w1 t=7.8, clamped to 7.7. Pos (15.9, 12.7).
        // To test w2 clamping, we click further from the corner.
        click(&mut s, "cabinet", "Base", 15.0, 12.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 15.0, 12.9), "{:?}", c[0].position);
        assert!((c[0].rotation - 180.0).abs() < 1e-6);
    }

    #[test]
    fn a_click_on_a_zero_length_wall_is_free() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
            d.touch_arch();
        }
        click(&mut s, "cabinet", "Base", 0.0, 0.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 0.0, 0.0), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_with_nan_coords_is_free() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            let w = Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, ..Wall::default() };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        click(&mut s, "cabinet", "Base", 2.0, 0.1);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 2.0, 0.1), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_but_wider_than_wall_is_free() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.5, 0.0), 0.2));
            d.touch_arch();
        }
        // Base cabinet default width is 0.6. Wall length is 0.5.
        // Click at (0.25, 0.1) which is near the wall.
        click(&mut s, "cabinet", "Base", 0.25, 0.1);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Should be free because width > length
        assert!(near(c[0].position, 0.25, 0.1), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_behind_a_wall_is_free() {
        let mut s = square_house();
        // Click outside the house, behind the north wall (y > 13.1).
        // n = (13.2 - 13) * -1? No.
        // w2 start (16,13), end (8,13). dir (-1,0). perp (0,-1).
        // left = perp = (0,-1).
        // n = (click - start).dot(left) = (12, 13.2 - 13).dot(0,-1) = -0.2.
        // Condition: thickness/2 - 0.05 <= n <= thickness/2 + depth + 0.1
        // 0.1 - 0.05 <= -0.2 <= 0.1 + 0.6 + 0.1
        // 0.05 <= -0.2 is false.
        // So it should be free.
        click(&mut s, "cabinet", "Base", 12.0, 13.2);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 13.2), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_on_the_wall_face_of_a_vertical_wall_backs_onto_it() {
        let mut s = square_house();
        // Click exactly on the inside face of the west wall (x=8.1).
        // w3 runs (8,13)->(8,5). dir (0,-1). perp (1,0). left (1,0).
        // start (8,13). face x = 8 + 0.1 = 8.1.
        // click (8.1, 9.0).
        click(&mut s, "cabinet", "Base", 8.1, 9.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Position should be on the face (8.1)
        assert!(near(c[0].position, 8.1, 9.0), "{:?}", c[0].position);
        // Rotation -90 (facing east/into room)
        // w3 dir is (0,-1). atan2(-1,0) is -90.
        // Local Y (depth) rotated -90 points East.
        assert!((c[0].rotation - -90.0).abs() < 1e-6, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w3", "{v}");
    }

    #[test]
    fn a_click_near_a_wall_but_behind_it_is_free() {
        let mut s = square_house();
        // Click just behind the south wall (y < 4.9).
        // w0 start (8,5), end (16,5). dir (1,0). perp (0,1). left (0,1).
        // face y = 5.1.
        // click (12, 4.8).
        // from_face = (12, 4.8-5).dot(0,1) - 0.1 = -0.2 - 0.1 = -0.3.
        // Range -0.05..=0.7. -0.3 is outside.
        click(&mut s, "cabinet", "Base", 12.0, 4.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 12.0, 4.8), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_near_a_wall_end_but_outside_the_wall_length_is_free() {
        let mut s = square_house();
        // Click near the left end of the north wall (x=8), but outside the wall segment.
        // w2 runs (16,13)->(8,13).
        // Click at (7.9, 12.8).
        // t = (7.9 - 16) * -1 = 8.1.
        // length = 8.
        // 0..=8 does not contain 8.1.
        click(&mut s, "cabinet", "Base", 7.9, 12.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 7.9, 12.8), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], Value::Null, "{v}");
    }

    #[test]
    fn a_click_near_a_wall_far_from_origin_backs_onto_it() {
        let mut s = Session::new();
        // House at 1000, 1000
        let r = run(
            &mut s,
            "wall",
            json!({ "points": [[1000, 1000], [1008, 1000], [1008, 1008], [1000, 1008]], "closed": true, "thickness": 0.2, "exterior": true }),
        );
        assert!(r.is_ok(), "{r:?}");
        // North wall is w2: (1008, 1008) -> (1000, 1008). Inside face y = 1007.9.
        // Click at (1004, 1007.8).
        click(&mut s, "cabinet", "Base", 1004.0, 1007.8);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Position should be on the face (1007.9)
        assert!((c[0].position.x - 1004.0).abs() < 1e-4 && (c[0].position.y - 1007.9).abs() < 1e-4, "{:?}", c[0].position);
        assert!((c[0].rotation - 180.0).abs() < 1e-4, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w2", "{v}");
    }

    #[test]
    fn a_click_near_a_vertical_wall_far_from_origin_backs_onto_it() {
        let mut s = Session::new();
        // House at 1000, 1000
        let r = run(
            &mut s,
            "wall",
            json!({ "points": [[1000, 1000], [1008, 1000], [1008, 1008], [1000, 1008]], "closed": true, "thickness": 0.2, "exterior": true }),
        );
        assert!(r.is_ok(), "{r:?}");
        // West wall is w3: (1000, 1008) -> (1000, 1000). Inside face x = 1000.1.
        // Click at (1000.2, 1004).
        click(&mut s, "cabinet", "Base", 1000.2, 1004.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Position should be on the face (1000.1)
        assert!((c[0].position.x - 1000.1).abs() < 1e-4 && (c[0].position.y - 1004.0).abs() < 1e-4, "{:?}", c[0].position);
        // Rotation -90 (facing east)
        assert!((c[0].rotation - -90.0).abs() < 1e-4, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w3", "{v}");
    }

    #[test]
    fn a_click_on_a_wall_face_far_from_origin_backs_onto_it() {
        let mut s = Session::new();
        // House at 1000, 1000
        let r = run(
            &mut s,
            "wall",
            json!({ "points": [[1000, 1000], [1008, 1000], [1008, 1008], [1000, 1008]], "closed": true, "thickness": 0.2, "exterior": true }),
        );
        assert!(r.is_ok(), "{r:?}");
        // North wall w2 inside face y = 1007.9.
        // Click exactly on face (1004, 1007.9).
        click(&mut s, "cabinet", "Base", 1004.0, 1007.9);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!((c[0].position.x - 1004.0).abs() < 1e-4 && (c[0].position.y - 1007.9).abs() < 1e-4, "{:?}", c[0].position);
        assert!((c[0].rotation - 180.0).abs() < 1e-4, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w2", "{v}");
    }

    #[test]
    fn a_click_on_a_vertical_wall_face_backs_onto_it() {
        let mut s = square_house();
        // Click exactly on the inside face of the west wall (x=8.1).
        // w3 runs (8,13)->(8,5). dir (0,-1). perp (1,0). left (1,0).
        // start (8,13). face x = 8 + 0.1 = 8.1.
        // click (8.1, 9.0).
        click(&mut s, "cabinet", "Base", 8.1, 9.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Position should be on the face (8.1)
        assert!(near(c[0].position, 8.1, 9.0), "{:?}", c[0].position);
        // Rotation -90 (facing east/into room)
        // w3 dir is (0,-1). atan2(-1,0) is -90.
        // Local Y (depth) rotated -90 points East.
        assert!((c[0].rotation - -90.0).abs() < 1e-6, "{}", c[0].rotation);
        let v = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or(Value::Null);
        assert_eq!(v["cabinets"][0]["wall"], "w3", "{v}");
    }

    #[test]
    fn a_click_on_a_zero_length_wall_is_free_regression() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
            d.touch_arch();
        }
        click(&mut s, "cabinet", "Base", 0.0, 0.0);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 0.0, 0.0), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_with_nan_coords_is_free_regression() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            let w = Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, ..Wall::default() };
            d.arch.push_wall(w);
            d.touch_arch();
        }
        click(&mut s, "cabinet", "Base", 2.0, 0.1);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        assert!(near(c[0].position, 2.0, 0.1), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    #[test]
    fn a_click_near_a_wall_but_wider_than_wall_is_free_regression() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.5, 0.0), 0.2));
            d.touch_arch();
        }
        // Base cabinet default width is 0.6. Wall length is 0.5.
        // Click at (0.25, 0.1) which is near the wall.
        click(&mut s, "cabinet", "Base", 0.25, 0.1);
        let c = cabinets(&s);
        assert_eq!(c.len(), 1);
        // Should be free because width > length
        assert!(near(c[0].position, 0.25, 0.1), "{:?}", c[0].position);
        assert!(c[0].rotation.abs() < 1e-6);
    }

    /// A hardware field carrying anything but an item id or null is refused, with the field named,
    /// and the drawing is left exactly as it was.
    #[test]
    fn hostile_hardware_fields_are_refused_by_name() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-hostile");
        let mut s = pull_session(&dir);
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0 })).is_ok());
        let before = s.doc().map(|d| d.arch.clone()).ok();
        for p in [
            json!({ "id": "cb0", "hinge": [] }),
            json!({ "id": "cb0", "hinge": {} }),
            json!({ "id": "cb0", "hinge": 5 }),
            json!({ "id": "cb0", "hinge": true }),
            json!({ "id": "cb0", "hinge": "   " }),
            json!({ "id": "cb0", "latch": [] }),
            json!({ "id": "cb0", "hardwareFinish": true }),
            json!({ "id": "cb0", "hardwareFinish": [] }),
        ] {
            let msg = run(&mut s, "cabinet.edit", p.clone()).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(msg.contains("hinge") || msg.contains("latch") || msg.contains("hardwareFinish"), "{p}: {msg}");
        }
        let after = s.doc().map(|d| d.arch.clone()).ok();
        assert_eq!(before, after);
        assert_eq!(cabinets(&s).len(), 1);
    }

    /// On the create path a bad hardware option places no cabinet and stores no symbol: the
    /// options are parsed before anything is written.
    #[test]
    fn a_bad_hardware_option_on_create_places_nothing() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-create-refused");
        let mut s = pull_session(&dir);
        for p in [
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "hinge": "own:chair" }),
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "latch": "hardware:hinge-butt" }),
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "hardwareFinish": "gold-leaf" }),
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "hinge": [] }),
            json!({ "kind": "base", "wall": "w0", "offset": 1.0, "hinge": "hardware:hinge-butt", "hardwareFinish": 4 }),
        ] {
            assert!(run(&mut s, "cabinet", p.clone()).is_err(), "{p}");
        }
        assert!(cabinets(&s).is_empty());
        assert!(symbol_keys(&s).is_empty(), "{:?}", symbol_keys(&s));
    }

    /// Hardware round-trips: clearing both items and setting them again gives the cabinet exactly
    /// what it had, and the `arch.inspect` counts follow it (0 when cleared, the same after).
    #[test]
    fn hardware_round_trips_through_clear_and_set() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-roundtrip");
        let mut s = pull_session(&dir);
        let set = json!({ "hinge": "hardware:hinge-butt", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass" });
        let mut p = json!({ "kind": "base", "wall": "w0", "offset": 1.0, "fronts": "doors" });
        for (k, v) in set.as_object().expect("object").clone() {
            p[k.as_str()] = v;
        }
        assert!(run(&mut s, "cabinet", p).is_ok());
        let first = cabinets(&s).first().cloned().unwrap_or_default();
        let before = inspect_rows(&mut s);
        assert!(before["cabinets"][0]["hinges"].as_u64().is_some_and(|n| n >= 2), "{before}");
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "hinge": null, "latch": null, "hardwareFinish": null })).is_ok());
        let cleared = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((cleared.hinge, cleared.latch, cleared.hardware_finish), (None, None, None));
        let cleared_rows = inspect_rows(&mut s);
        assert_eq!(cleared_rows["cabinets"][0]["hinges"], json!(0), "{cleared_rows}");
        assert_eq!(cleared_rows["cabinets"][0]["latches"], json!(0), "{cleared_rows}");
        let mut again = json!({ "id": "cb0" });
        for (k, v) in set.as_object().expect("object").clone() {
            again[k.as_str()] = v;
        }
        assert!(run(&mut s, "cabinet.edit", again).is_ok());
        let last = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((last.hinge, last.latch, last.hardware_finish), (first.hinge, first.latch, first.hardware_finish));
        let after = inspect_rows(&mut s);
        assert_eq!(after["cabinets"][0]["hinges"], before["cabinets"][0]["hinges"]);
        assert_eq!(after["cabinets"][0]["latches"], before["cabinets"][0]["latches"]);
    }

    /// Editing a cabinet to the hardware it already carries changes nothing: the three fields and
    /// the `arch.inspect` counts hold exactly as before the edit.
    #[test]
    fn a_redundant_hardware_edit_changes_nothing() {
        let dir = crate::temp_dir::TempDir::new("casework-hardware-redundant");
        let mut s = pull_session(&dir);
        assert!(
            run(
                &mut s,
                "cabinet",
                json!({ "kind": "base", "wall": "w0", "offset": 1.0, "fronts": "doors", "hinge": "hardware:hinge-butt", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass" })
            )
            .is_ok()
        );
        let first = cabinets(&s).first().cloned().unwrap_or_default();
        let before = inspect_rows(&mut s);
        let again = json!({ "id": "cb0", "hinge": "hardware:hinge-butt", "latch": "hardware:latch-magnetic", "hardwareFinish": "brass" });
        assert!(run(&mut s, "cabinet.edit", again).is_ok());
        let last = cabinets(&s).first().cloned().unwrap_or_default();
        assert_eq!((last.hinge, last.latch, last.hardware_finish), (first.hinge, first.latch, first.hardware_finish));
        let after = inspect_rows(&mut s);
        assert_eq!(after["cabinets"][0]["hinges"], before["cabinets"][0]["hinges"]);
        assert_eq!(after["cabinets"][0]["latches"], before["cabinets"][0]["latches"]);
        assert!(before["cabinets"][0]["hinges"].as_u64().is_some_and(|n| n >= 2), "{before}");
    }

    #[test]
    fn a_sink_on_a_rotated_base_marks_it() {
        let mut s = Session::new();
        let cab = Cabinet {
            kind: CabinetKind::Base,
            position: Vec2::new(1.0, 1.0),
            rotation: 90.0,
            width: 0.6,
            depth: 0.6,
            counter: true,
            ..Cabinet::default()
        };
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(cab);
            d.touch_arch();
        }

        // The fixture's own centre is depth/2 in front of its position. That point lies on the
        // rotated cabinet's footprint, not on the cabinet origin.
        let r = run(&mut s, "fixture", json!({ "kind": "sink", "at": [0.7, 1.0], "rotation": 0.0, "width": 0.6, "depth": 0.6 }));
        assert!(r.is_ok(), "{r:?}");
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn a_sink_over_a_wall_cabinet_marks_nothing() {
        let mut s = Session::new();
        let cab = Cabinet { kind: CabinetKind::Wall, position: Vec2::new(1.0, 1.0), width: 0.6, depth: 0.6, ..Cabinet::default() };
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(cab);
            d.touch_arch();
        }

        let r = run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.0, 1.0], "rotation": 0.0, "width": 0.5, "depth": 0.6 }));
        assert!(r.is_ok(), "{r:?}");
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn a_sink_on_one_level_does_not_mark_a_base_on_another() {
        let mut s = Session::new();
        let mut cab =
            Cabinet { kind: CabinetKind::Base, level: 1, position: Vec2::new(1.0, 1.0), width: 0.6, depth: 0.6, counter: true, ..Cabinet::default() };
        cab.elevation = 0.0;
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(cab);
            d.touch_arch();
        }

        let r = run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0], "rotation": 0.0, "width": 0.6, "depth": 0.6, "level": 0 }));
        assert!(r.is_ok(), "{r:?}");
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn sink_base_edit_refuses_a_wall_cabinet_by_name() {
        let mut s = Session::new();
        let cab = Cabinet { kind: CabinetKind::Wall, position: Vec2::new(1.0, 1.0), width: 0.6, depth: 0.6, ..Cabinet::default() };
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(cab);
            d.touch_arch();
        }

        let msg = run(&mut s, "cabinet.edit", json!({ "id": "cb0", "sinkBase": true })).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(msg.contains("sinkBase"), "{msg}");
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn sink_base_field_refuses_wall_and_tall_cabinets_by_name() {
        let mut s = session();
        assert!(run(&mut s, "cabinet", json!({ "kind": "wall", "at": [1.0, 1.0] })).is_ok());
        assert!(run(&mut s, "cabinet", json!({ "kind": "tall", "at": [2.0, 1.0] })).is_ok());
        for id in ["cb0", "cb1"] {
            let msg = run(&mut s, "cabinet.edit", json!({ "id": id, "sinkBase": true })).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(msg.contains("sinkBase"), "{id}: {msg}");
        }
        assert!(cabinets(&s).iter().all(|c| !c.sink_base));
    }

    #[test]
    fn a_cleared_sink_base_stays_cleared_through_an_unrelated_edit() {
        let mut s = session();
        assert!(run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "sinkBase": true })).is_ok());
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "sinkBase": false })).is_ok());
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "height": 0.9 })).is_ok());
        assert!(run(&mut s, "cabinet.edit", json!({ "id": "cb0", "rotation": 15.0 })).is_ok());
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    #[test]
    fn a_sink_marks_bases_only_on_its_own_level() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.levels.push(cadcraft_doc::arch::Level {
                index: 1,
                name: "Level 2".to_string(),
                elevation: 2.7,
                ..cadcraft_doc::arch::Level::default()
            });
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                level: 1,
                position: Vec2::new(1.0, 1.0),
                width: 0.6,
                depth: 0.6,
                counter: true,
                ..Cabinet::default()
            });
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                level: 0,
                position: Vec2::new(2.0, 1.0),
                width: 0.6,
                depth: 0.6,
                counter: true,
                ..Cabinet::default()
            });
            d.touch_arch();
        }

        assert!(run(&mut s, "fixture", json!({ "kind": "sink", "at": [2.0, 1.0], "level": 0 })).is_ok());
        let rows = cabinets(&s);
        assert!(!rows.first().is_some_and(|c| c.sink_base), "the level-1 base is not under the level-0 sink");
        assert!(rows.get(1).is_some_and(|c| c.sink_base));

        assert!(run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.0, 1.0], "level": 1 })).is_ok());
        let rows = cabinets(&s);
        assert!(rows.first().is_some_and(|c| c.sink_base));
        assert!(rows.get(1).is_some_and(|c| c.sink_base));
    }

    /// A sink whose centre is at the very edge of a base cabinet marks it, and one whose centre is
    /// just past that edge marks nothing; the mark is the cabinet the sink stands on.
    #[test]
    fn a_sink_at_the_edge_of_a_base_marks_it_and_just_past_does_not() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        // A second base at x = 3.0 leaves the first one's edge at x = 1.3 shared by nobody.
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [3.0, 1.0] })).unwrap();
        // The base cabinet spans x 0.7..1.3 with its back edge at y = 1.0.
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [0.7, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "the sink is on the cabinet's own edge");
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [0.66, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true, false]);
    }

    /// The far edge of a base cabinet marks it too, and a centre a little past that edge marks
    /// nothing: the footprint is closed on both sides and the mark names the cabinet under it.
    #[test]
    fn a_sink_at_the_far_edge_of_a_base_marks_it_and_just_past_does_not() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        // The base spans x 0.7..1.3; its centre line is at y = 1.3.
        run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.3, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "the sink is on the cabinet's far edge");
        run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.34, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true], "just past the edge marks nothing");
    }

    /// The sink base belongs to a base cabinet alone, so editing the cabinet into another kind
    /// clears the mark and the row reports what is stored.
    #[test]
    fn a_kind_change_clears_the_sink_base_and_the_row_reports_it() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0] })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        // A wall cabinet has no counter, so the edit asks for one; the kind change clears the mark.
        run(&mut s, "cabinet.edit", json!({ "id": "cb0", "kind": "wall", "counter": false })).unwrap();
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base), "a wall cabinet is no sink base");
        let rows = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        assert_eq!(rows["cabinets"][0]["sinkBase"], json!(false), "{rows}");
    }

    /// Moving a sink away from the base it marked leaves the mark: only a deletion or a kind change
    /// of the cabinet could clear it, and neither happens here. The row still reports it.
    #[test]
    fn a_sink_edit_away_from_the_base_does_not_clear_it() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        run(&mut s, "fixture.edit", json!({ "id": "fx0", "at": [9.0, 9.0] })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "the mark is stored, not derived");
        let rows = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        assert_eq!(rows["cabinets"][0]["sinkBase"], json!(true), "{rows}");
    }

    /// A sink centred on the middle cabinet of a three-cabinet run marks that cabinet alone: the
    /// neighbours' footprints are on either side of it and the shared edges are not near it.
    #[test]
    fn a_sink_centred_in_the_middle_of_a_run_marks_that_cabinet_only() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "widths": [0.6, 0.6, 0.6] })).unwrap();
        // The run spans x 0.7..2.5, sharing edges at 1.3 and 1.9; the middle one is 1.3..1.9.
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.6, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![false, true, false]);
    }

    /// A sink base cabinet with no depth at all still takes the mark when the sink's centre lies on
    /// its footprint's zero-thickness band, so a degenerate cabinet does not lose the mark.
    #[test]
    fn a_zero_depth_base_cabinet_takes_the_mark() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                position: Vec2::new(1.0, 1.0),
                width: 0.6,
                depth: 0.0,
                counter: true,
                ..Cabinet::default()
            });
            d.touch_arch();
        }
        // The fixture's centre is depth/2 in front of its position, so a 0.6 m deep sink clicked at
        // (1.0, 0.7) has its centre on the zero-depth cabinet's own footprint line.
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 0.7], "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
    }

    /// A filler is a base cabinet like any other, so a sink whose centre lies on its footprint marks
    /// it: the mark follows the stored kind, never the cabinet's role in a run.
    #[test]
    fn a_sink_over_a_filler_base_marks_it() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                position: Vec2::new(1.0, 1.0),
                width: 0.09,
                depth: 0.6,
                filler: true,
                ..Cabinet::default()
            });
            d.touch_arch();
        }
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "{:?}", cabinets(&s));
    }

    /// A sink placed against a wall marks the base whose footprint holds its centre: the wall
    /// placement puts the fixture's back edge on the face, and its centre is half a depth in front.
    #[test]
    fn a_wall_placed_sink_marks_the_base_under_its_centre() {
        let mut s = session();
        run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w0", "offset": 1.0, "width": 0.6, "depth": 0.6 })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "wall": "w0", "offset": 1.0, "width": 0.6, "depth": 0.6 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "{:?}", cabinets(&s));
    }

    /// A base cabinet stored with a non-finite frame is never a sink base: the sink still places,
    /// no cabinet is marked and the drawing is not disturbed.
    #[test]
    fn a_sink_over_a_cabinet_with_a_non_finite_position_marks_nothing() {
        let mut s = Session::new();
        if let Ok(mut d) = s.doc_mut() {
            d.arch.push_cabinet(Cabinet {
                kind: CabinetKind::Base,
                position: Vec2::new(f64::NAN, 1.0),
                width: 0.6,
                depth: 0.6,
                counter: true,
                ..Cabinet::default()
            });
            d.touch_arch();
        }
        let r = run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0], "width": 0.6, "depth": 0.6 }));
        assert!(r.is_ok(), "{r:?}");
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base), "a cabinet of no finite place is never a sink base");
    }

    /// Anything that is not `true` or `false` is refused for `sinkBase`, naming the field, and a
    /// refusal places no cabinet at all.
    #[test]
    fn a_hostile_sink_base_value_is_refused_by_name() {
        let mut s = Session::new();
        for value in [json!("yes"), json!(1), json!([]), json!({})] {
            let msg = run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "sinkBase": value.clone() }))
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
            assert!(msg.contains("sinkBase"), "{value}: {msg}");
        }
        let msg = run(&mut s, "cabinet.edit", json!({ "id": "cb9", "sinkBase": "yes" })).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(msg.contains("sinkBase") || msg.contains("cb9"), "{msg}");
        assert!(cabinets(&s).is_empty());
    }

    /// A sink base stays a sink base when the cabinet is resized: the mark is stored, never derived
    /// from what stands over it, and the row's trade code follows the new width.
    #[test]
    fn a_sink_base_survives_a_resize_and_the_row_reports_the_new_code() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0] })).unwrap();
        let before = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        let mark = before["cabinets"][0]["mark"].as_str().unwrap_or_default().to_string();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        run(&mut s, "cabinet.edit", json!({ "id": "cb0", "width": 0.9 })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "the mark is stored, not derived");
        let after = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        assert_eq!(after["cabinets"][0]["sinkBase"], json!(true), "{after}");
        let resized = after["cabinets"][0]["mark"].as_str().unwrap_or_default();
        assert!(resized.starts_with("SB"), "a sink base keeps its code: {resized}");
        assert_ne!(resized, mark, "the trade code follows the width: {mark} -> {resized}");
    }

    /// Two sinks on two bases each mark their own cabinet, and the marks stay when one of them is
    /// deleted: removing a sink never clears the base it marked.
    #[test]
    fn two_sinks_mark_their_own_bases_and_deleting_one_keeps_both() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [3.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [3.0, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true, true]);
        run(&mut s, "fixture.delete", json!({ "id": "fx0" })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true, true]);
        run(&mut s, "fixture.delete", json!({ "id": "fx1" })).unwrap();
        assert_eq!(cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>(), vec![true, true]);
    }

    /// A fixture carrying a hostile size is refused by name before anything is placed, so no
    /// cabinet is marked and no fixture is stored.
    #[test]
    fn a_hostile_sink_size_marks_nothing() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        for p in [
            json!({ "kind": "sink", "at": [1.0, 1.0], "depth": "deep" }),
            json!({ "kind": "sink", "at": [1.0, 1.0], "rotation": [] }),
            json!({ "kind": "sink", "at": [1.0, 1.0], "width": -1.0 }),
            json!({ "kind": "sink", "at": [1.0, 1.0], "width": 1e300 }),
        ] {
            assert!(run(&mut s, "fixture", p.clone()).is_err(), "{p}");
        }
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
        assert_eq!(fixtures(&s).len(), 0);
    }

    /// A sink centred exactly on the edge two cabinets of one run share marks neither, and the same
    /// sink a hundredth of a metre to one side marks the cabinet on that side: the rule reads the
    /// stored footprints, not the run's layout.
    #[test]
    fn a_sink_on_the_shared_edge_of_a_run_marks_neither() {
        let marks = |x: f64| {
            let mut s = Session::new();
            run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0], "widths": [0.6, 0.6] })).unwrap();
            // The run spans x 0.7..1.9 and shares its edge at x = 1.3. The fixture's centre is half
            // a depth in front of the click, so the click's x is the centre's x.
            run(&mut s, "fixture", json!({ "kind": "sink", "at": [x, 1.0], "width": 0.6, "depth": 0.6 })).unwrap();
            cabinets(&s).iter().map(|c| c.sink_base).collect::<Vec<_>>()
        };
        assert_eq!(marks(1.3), vec![false, false], "a centre on the shared edge names neither");
        assert_eq!(marks(1.29), vec![true, false], "a hundredth to one side names the first");
        assert_eq!(marks(1.31), vec![false, true], "a hundredth to the other names the second");
    }

    /// Turning the fixture that made a cabinet a sink base into another kind leaves the mark on the
    /// cabinet: only the cabinet's own deletion or a kind change clears it, never the fixture's. The
    /// rows report the stored mark, and its trade code follows it.
    #[test]
    fn a_fixture_changed_away_from_a_sink_keeps_the_base_it_marked() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "lavatory", "at": [1.0, 1.0] })).unwrap();
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base));
        assert!(run(&mut s, "fixture.edit", json!({ "id": "fx0", "kind": "range" })).is_ok());
        assert_eq!(fixtures(&s).first().map(|f| f.kind), Some(FixtureKind::Range));
        assert!(cabinets(&s).first().is_some_and(|c| c.sink_base), "the mark is the cabinet's, not the fixture's");
        let rows = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        assert_eq!(rows["cabinets"][0]["sinkBase"], json!(true), "{rows}");
        assert!(rows["cabinets"][0]["mark"].as_str().is_some_and(|m| m.starts_with("SB")), "{rows}");
    }

    /// A sink whose centre lies on no base cabinet marks nothing, whether the floor is bare or holds
    /// a cabinet of another kind, and every row still reports `sinkBase` and its own trade code.
    #[test]
    fn a_sink_with_no_base_under_it_marks_nothing_and_the_rows_say_so() {
        let mut s = Session::new();
        run(&mut s, "cabinet", json!({ "kind": "wall", "at": [1.0, 1.0] })).unwrap();
        run(&mut s, "fixture", json!({ "kind": "sink", "at": [1.0, 1.0] })).unwrap();
        assert!(!cabinets(&s).first().is_some_and(|c| c.sink_base));
        assert_eq!(fixtures(&s).len(), 1, "the sink is placed whatever it stands on");
        let rows = run(&mut s, "arch.inspect", json!({ "cabinets": true })).unwrap_or_default();
        assert_eq!(rows["cabinets"][0]["sinkBase"], json!(false), "{rows}");
        let mark = rows["cabinets"][0]["mark"].as_str().unwrap_or_default().to_string();
        assert!(!mark.is_empty() && !mark.starts_with("SB"), "a wall cabinet is no sink base: {mark}");
    }
}
