//! The settings of an automatic roof's style, as `roofauto` and `roof.edit` take them, `roof.edit`
//! itself and `wall.roof`.

use cadcraft_arch::roof::{RoofError, build_roof};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{
    ArchId, ArchModel, GableTrim, Parapet, Roof, RoofDirective, RoofShape, RoofStyle, RoofTrim, TailEnd, Wall, roof_label, wall_label,
};
use serde_json::{Map, Value, json};

use super::roofauto::change_end;
use crate::cmd::{CommandSpec, bad};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("roof.edit", "Edit Roof", run_roof_edit).menu(&["Architecture", "Roof and Ceilings", "Roof", "Edit"]),
        CommandSpec::new("wall.roof", "Roof at Wall", run_wall_roof).menu(&["Architecture", "Roof and Ceilings", "Roof at Wall"]),
    ]
}

/// The parameters of a roof's style, for a command that takes them beside its own.
pub(super) const STYLE_KEYS: [&str; 17] = [
    "style",
    "lowWall",
    "upperPitch",
    "breakHeight",
    "rise",
    "curvePoints",
    "fall",
    "parapetHeight",
    "parapetCapThickness",
    "returnLength",
    "rafterTailSpacing",
    "rafterEnd",
    "gableTrim",
    "beamSpacing",
    "memberWidth",
    "memberDepth",
    "gutters",
];

fn number(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number"))),
    }
}

/// Set `slot` from parameter `key`: left out keeps it, null clears it.
fn setting(cmd: &str, p: &Value, key: &str, slot: &mut Option<f64>) -> Result<()> {
    if p.get(key).is_some() {
        *slot = number(cmd, p, key)?;
    }
    Ok(())
}

/// The wall named by parameter `key`; null is no wall.
fn wall_param(cmd: &str, model: &ArchModel, p: &Value, key: &str) -> Result<Option<ArchId>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let id = v.as_str().and_then(|s| s.parse::<ArchId>().ok()).filter(|id| model.wall(*id).is_some());
    id.map(Some).ok_or_else(|| bad(cmd, format!("`{key}`: wall {v} not found")))
}

pub(super) fn through(cmd: &str, v: &Value) -> Result<Vec<[f64; 2]>> {
    let pair = |v: &Value| {
        let [x, z] = v.as_array()?.as_slice() else { return None };
        Some([x.as_f64()?, z.as_f64()?])
    };
    let points = v.as_array().map(|a| a.iter().map(pair).collect::<Option<Vec<_>>>());
    points.flatten().ok_or_else(|| bad(cmd, "`curvePoints` must be a list of [run, height] pairs"))
}

/// `shape` with the style parameters of `p`. Another style starts from its own defaults.
pub(super) fn shape_params(cmd: &str, model: &ArchModel, p: &Value, shape: &RoofShape) -> Result<RoofShape> {
    let mut out = shape.clone();
    if let Some(v) = p.get("style").filter(|v| !v.is_null()) {
        let style = v.as_str().and_then(RoofStyle::parse).ok_or_else(|| {
            let known: Vec<&str> = RoofStyle::ALL.iter().map(|s| s.key()).collect();
            bad(cmd, format!("unknown roof style {v}: use {}", known.join(", ")))
        })?;
        if style != out.style {
            out = RoofShape { style, ..RoofShape::default() };
        }
    }
    if p.get("lowWall").is_some() {
        out.low_wall = wall_param(cmd, model, p, "lowWall")?;
    }
    setting(cmd, p, "upperPitch", &mut out.upper_rise)?;
    setting(cmd, p, "breakHeight", &mut out.break_height)?;
    setting(cmd, p, "rise", &mut out.rise)?;
    setting(cmd, p, "fall", &mut out.fall)?;
    if let Some(v) = p.get("curvePoints") {
        out.through = if v.is_null() { Vec::new() } else { through(cmd, v)? };
        // New points come with their own height; a rise scales them.
        if p.get("rise").is_none() {
            out.rise = None;
        }
    }
    // 0 takes the parapet away; a cap alone changes the one there is.
    let mut height = out.parapet.map(|w| w.height);
    setting(cmd, p, "parapetHeight", &mut height)?;
    let cap = number(cmd, p, "parapetCapThickness")?.or(out.parapet.map(|w| w.cap)).unwrap_or(Parapet::default().cap);
    out.parapet = height.filter(|h| *h != 0.0).map(|height| Parapet { height, cap });
    out.check().map_err(|e| bad(cmd, e))?;
    Ok(out)
}

/// `trim` with the parameters of `p` that dress the roof's edges.
pub(super) fn trim_params(cmd: &str, p: &Value, trim: &RoofTrim) -> Result<RoofTrim> {
    let mut out = *trim;
    let slots = [
        ("returnLength", &mut out.returns),
        ("rafterTailSpacing", &mut out.tails),
        ("beamSpacing", &mut out.beam_spacing),
        ("memberWidth", &mut out.width),
        ("memberDepth", &mut out.depth),
    ];
    for (key, slot) in slots {
        *slot = number(cmd, p, key)?.unwrap_or(*slot);
    }
    let word = |key: &str| p.get(key).filter(|v| !v.is_null()).map(|v| v.as_str().unwrap_or_default().to_string());
    if let Some(w) = word("rafterEnd") {
        out.tail_end = TailEnd::parse(&w).ok_or_else(|| bad(cmd, "`rafterEnd` must be plumb or taper"))?;
    }
    if let Some(w) = word("gableTrim") {
        out.gable = GableTrim::parse(&w).ok_or_else(|| bad(cmd, "`gableTrim` must be none, beams or truss"))?;
    }
    if let Some(v) = p.get("gutters").filter(|v| !v.is_null()) {
        out.gutters = v.as_bool().ok_or_else(|| bad(cmd, "`gutters` must be true or false"))?;
    }
    out.check().map_err(|e| bad(cmd, e))?;
    Ok(out)
}

/// The sentence a failed roof build is refused with.
pub(super) fn refusal(e: RoofError) -> EngineError {
    match e {
        RoofError::Shape(why) => EngineError::Other(why.to_string()),
        e => EngineError::Other(format!("roof build failed: {e:?}")),
    }
}

/// The style and its settings as `arch.inspect` lists them.
pub(super) fn shape_rows(roof: &Roof, out: &mut Map<String, Value>) {
    let (shape, trim) = (&roof.shape, &roof.trim);
    out.insert("style".to_string(), json!(shape.style.key()));
    let mut add = |key: &str, v: Value| {
        if !v.is_null() {
            out.insert(key.to_string(), v);
        }
    };
    add("lowWall", json!(shape.low_wall.map(wall_label)));
    add("upperPitch", json!(shape.upper_rise.map(|rise| roof.in_12(rise))));
    add("breakHeight", json!(shape.break_height));
    add("rise", json!(shape.rise));
    add("fall", json!(shape.fall));
    add("parapetHeight", json!(shape.parapet.map(|p| p.height)));
    add("parapetCapThickness", json!(shape.parapet.map(|p| p.cap)));
    if !trim.is_plain() {
        add("returnLength", json!(trim.returns));
        add("rafterTailSpacing", json!(trim.tails));
        add("rafterEnd", json!(trim.tail_end.key()));
        add("gableTrim", json!(trim.gable.key()));
        add("beamSpacing", json!(trim.beam_spacing));
        add("memberWidth", json!(trim.width));
        add("memberDepth", json!(trim.depth));
        add("gutters", json!(trim.gutters));
    }
    add("curvePoints", if shape.through.is_empty() { Value::Null } else { json!(shape.through) });
}

/// The `r2` (or bare number) in `id`.
fn roof_id(cmd: &str, p: &Value) -> Result<ArchId> {
    let raw = match p.get("id") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(bad(cmd, "`id` (\"r0\") is required")),
    };
    let digits = raw.strip_prefix(['r', 'R']).unwrap_or(&raw);
    digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown roof `{raw}`")))
}

/// `roof` with the dimensions in `p`.
fn dimensions(cmd: &str, p: &Value, roof: &mut Roof) -> Result<()> {
    let mut set = |key: &str, slot: &mut f64, ok: &dyn Fn(f64) -> bool, must: &str| -> Result<()> {
        if let Some(v) = number(cmd, p, key)? {
            if !ok(v) {
                return Err(bad(cmd, format!("`{key}` must be {must}")));
            }
            *slot = v;
        }
        Ok(())
    };
    set("pitch", &mut roof.pitch_rise, &|v| v >= 0.0, "0 or more")?;
    set("overhang", &mut roof.overhang, &|v| (0.0..=5.0).contains(&v), "between 0 and 5")?;
    set("thickness", &mut roof.thickness, &|v| v > 0.0 && v <= 2.0, "above 0 and at most 2")?;
    for (key, slot) in [("fascia", &mut roof.fascia), ("soffit", &mut roof.soffit)] {
        if let Some(v) = p.get(key) {
            *slot = v.as_bool().ok_or_else(|| bad(cmd, format!("`{key}` must be true or false")))?;
        }
    }
    Ok(())
}

/// Whether the roof over `level` is an automatic one that counts its rises over another run than 12.
fn has_own_run(model: &ArchModel, level: u32) -> bool {
    model.roofs.iter().any(|r| r.level == level && !r.manual && !r.hand_edited && r.pitch_run != 12.0)
}

/// The roof over wall `id` when it counts over another run than 12: the wall's own pitch counts over it too. A roof
/// drawn by hand does not follow the walls.
fn roof_over_another_run(model: &ArchModel, id: ArchId) -> Option<&Roof> {
    let own = |r: &&Roof| !r.manual && r.pitch_run != 12.0 && r.pitch_run.is_finite() && r.pitch_run > 0.0;
    model.roofs.iter().filter(own).find(|r| super::delete::outside_walls(model, r.level).0.contains(&id))
}

/// The pitch wall `w` gives the roof over it, as a rise in 12.
pub fn own_pitch(model: &ArchModel, w: &cadcraft_doc::arch::Wall) -> Option<f64> {
    w.roof_pitch.map(|pitch| roof_over_another_run(model, w.id).map_or(pitch, |r| r.in_12(pitch)))
}

/// Restate the automatic roof over `level` in rises in 12, see [`restate_roof_in_12`].
pub(super) fn restate_in_12(model: &mut ArchModel, level: u32) {
    if !has_own_run(model, level) {
        return;
    }
    for i in 0..model.roofs.len() {
        if model.roofs.get(i).is_some_and(|r| r.level == level && !r.manual && !r.hand_edited) {
            restate_roof_in_12(model, i);
        }
    }
}

/// Restate roof number `i` in rises in 12, and with it the own pitches of the walls under it, which count over the
/// same run. Its slopes stay.
pub(super) fn restate_roof_in_12(model: &mut ArchModel, i: usize) {
    let Some(old) = model.roofs.get(i).filter(|r| r.pitch_run != 12.0).cloned() else { return };
    let under = if old.manual { Default::default() } else { super::delete::outside_walls(model, old.level).0 };
    if let Some(roof) = model.roofs.get_mut(i) {
        roof.restate_in_12();
    }
    for wall in model.walls.iter_mut().filter(|w| under.contains(&w.id)) {
        wall.roof_pitch = wall.roof_pitch.map(|p| old.in_12(p));
    }
}

/// Run `roof.edit`: change an automatic roof and generate it again.
fn run_roof_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "roof.edit";
    let id = roof_id(cmd, p)?;
    let mut model = s.doc()?.arch.clone();
    let level = model.roof(id).map(|r| r.level);
    if let Some(level) = level.filter(|_| ["pitch", "upperPitch", "style"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()))) {
        restate_in_12(&mut model, level);
    }
    let model = &model;
    let old = model.roof(id).ok_or_else(|| bad(cmd, format!("roof `{}` not found", roof_label(id))))?;
    if old.manual || old.hand_edited {
        return Err(bad(cmd, "this roof was drawn or edited by hand: change its planes with Roof Plane"));
    }
    let mut roof = Roof { planes: Vec::new(), edges: Vec::new(), ..old.clone() };
    roof.shape = shape_params(cmd, model, p, &old.shape)?;
    roof.trim = trim_params(cmd, p, &old.trim)?;
    if roof.shape.style != old.shape.style {
        roof.pitch_rise = roof.shape.style.default_rise() * roof.pitch_run / 12.0;
    }
    dimensions(cmd, p, &mut roof)?;
    let built = build_roof(model, roof.level, &roof).map_err(refusal)?;
    let walls = model.walls.clone();
    let doc = s.doc_mut()?;
    doc.arch.walls = walls;
    replace_roof(doc, Roof { covering: roof.covering, ..built });
    let planes = doc.arch.roof(id).map_or(0, |r| r.planes.len());
    Ok(json!({ "id": roof_label(id), "planes": planes }))
}

/// Put `roof` in the place of the one with its id, with the ceilings under it seated again.
pub(super) fn replace_roof(doc: &mut Drawing, roof: Roof) {
    let seated = cadcraft_arch::ceiling::seated_ceiling_items(&doc.arch, roof.level);
    if let Some(r) = doc.arch.roofs.iter_mut().find(|r| r.id == roof.id) {
        *r = roof;
    }
    cadcraft_arch::ceiling::reseat(&mut doc.arch, &seated);
    doc.touch_arch();
}

/// A wall's own overhang and eave height as parameters give them: left out keeps one, null clears it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct OwnEaves {
    overhang: Option<Option<f64>>,
    height: Option<Option<f64>>,
}

impl OwnEaves {
    pub(super) fn apply(&self, wall: &mut Wall) {
        wall.roof_overhang = self.overhang.unwrap_or(wall.roof_overhang);
        wall.eave_height = self.height.unwrap_or(wall.eave_height);
    }
}

/// `overhang` and `eaveHeight` (above the level's floor) of one wall in `p`.
pub(super) fn own_eaves(cmd: &str, p: &Value) -> Result<OwnEaves> {
    let read = |key: &str, lo: f64, hi: f64| -> Result<Option<Option<f64>>> {
        let v = number(cmd, p, key)?;
        if v.is_some_and(|v| !(lo..=hi).contains(&v)) {
            return Err(bad(cmd, format!("a wall's `{key}` must be between {lo} and {hi}")));
        }
        Ok(p.get(key).map(|_| v))
    };
    Ok(OwnEaves { overhang: read("overhang", 0.0, 5.0)?, height: read("eaveHeight", 0.1, 50.0)? })
}

/// Run `wall.roof`: what the roof does over one wall.
fn run_wall_roof(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "wall.roof";
    let model = &s.doc()?.arch;
    let id = wall_param(cmd, model, p, "id")?.ok_or_else(|| bad(cmd, "`id` must be a wall id such as `w1`"))?;
    let directive = match p.get("roof") {
        None => None,
        Some(v) => Some(v.as_str().and_then(RoofDirective::parse).ok_or_else(|| {
            let known: Vec<&str> = RoofDirective::ALL.iter().map(|d| d.key()).collect();
            bad(cmd, format!("`roof` must be one of {}", known.join(", ")))
        })?),
    };
    let pitch = number(cmd, p, "pitch")?;
    if pitch.is_some_and(|v| v < 0.0) {
        return Err(bad(cmd, "`pitch` must be 0 or more"));
    }
    let eaves = own_eaves(cmd, p)?;
    if p.as_object().is_none_or(|o| o.len() < 2) {
        return Err(bad(cmd, "give `roof`, `pitch`, `overhang` or `eaveHeight`"));
    }
    let pitched = p.get("pitch").is_some();
    // Stored over the run of the roof it is under.
    let pitch = pitch.map(|rise| roof_over_another_run(model, id).map_or(rise, |r| rise * r.pitch_run / 12.0));
    let rebuilt = change_end(s, id, |w| {
        w.roof_directive = directive.unwrap_or(w.roof_directive);
        if pitched {
            w.roof_pitch = pitch;
        }
        eaves.apply(w);
    })?;
    let now = s.doc()?.arch.wall(id).map_or("auto", |w| w.roof_directive.key());
    Ok(json!({ "wall": wall_label(id), "roof": now, "roofsRebuilt": rebuilt }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::Input;

    fn house() -> Session {
        let mut s = Session::new();
        let walls = json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true});
        s.execute("wall", &walls).unwrap();
        s
    }

    fn roof(s: &Session) -> Roof {
        s.doc().unwrap().arch.roofs[0].clone()
    }

    /// With all four walls gables there is nothing for a roof to stand on: the last one is refused, by both
    /// commands that set it.
    #[test]
    fn an_end_that_leaves_no_roof_is_refused() {
        for (cmd, gable) in [("wall.roof", json!({"roof": "gable"})), ("wall.gable", json!({"gable": true}))] {
            let mut s = house();
            s.execute("roofauto", &json!({"overhang": 0.3, "pitch": 9})).unwrap();
            s.execute("dormer", &json!({"at": [5.0, 0.8]})).unwrap();
            for w in 0..4 {
                let mut p = gable.clone();
                p["id"] = json!(format!("w{w}"));
                let before = s.doc().unwrap().arch.clone();
                let steps = s.state().unwrap().undo.len();
                let r = s.execute(cmd, &p);
                assert_eq!(r.is_ok(), w < 3, "{cmd} w{w}: {r:?}");
                if w == 3 {
                    assert_eq!(s.doc().unwrap().arch, before, "{cmd}");
                    assert_eq!(s.state().unwrap().undo.len(), steps);
                }
            }
            assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
        }
    }

    /// A roof from before the run was fixed at 12, and the same roof counted over 12: `run` times smaller rises, the
    /// same slopes. Without an upper pitch the wall w1 has a pitch of its own.
    fn roof_over(run: f64, upper: bool) -> Session {
        let mut s = house();
        if upper {
            s.execute("roofauto", &json!({"style": "mansard", "pitch": 24, "upperPitch": 4, "breakHeight": 1.5})).unwrap();
        } else {
            s.execute("wall.roof", &json!({"id": "w1", "pitch": 18})).unwrap();
            s.execute("roofauto", &json!({"pitch": 6})).unwrap();
        }
        let arch = &mut s.doc_mut().unwrap().arch;
        let roof = &mut arch.roofs[0];
        roof.pitch_rise *= run / 12.0;
        roof.shape.upper_rise = roof.shape.upper_rise.map(|r| r * run / 12.0);
        roof.pitch_run = run;
        for w in &mut arch.walls {
            w.roof_pitch = w.roof_pitch.map(|p| p * run / 12.0);
        }
        s
    }

    /// Old drawings hold roofs whose rises count over another run than 12. They read in 12, keep their run until a
    /// pitch is set, and then every rise that counted over the run moves with it.
    #[test]
    fn a_roof_over_another_run_reads_and_changes_in_12() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let shape = |s: &Session| -> Vec<f64> {
            roof(s).planes.iter().flat_map(|p| p.ring.iter().flat_map(|q| [q.x, q.y]).chain([p.slope, p.eave_z])).collect()
        };
        for (upper, p) in [
            (true, json!({"overhang": 0.45})),
            (true, json!({"pitch": 30})),
            (true, json!({"upperPitch": 2})),
            (true, json!({"style": "gambrel"})),
            (true, json!({"pitch": 20, "upperPitch": 3, "overhang": 0.2})),
            (false, json!({"overhang": 0.45})),
            (false, json!({"pitch": 9})),
        ] {
            let (mut old, mut now) = (roof_over(10.0, upper), roof_over(12.0, upper));
            let read = |s: &mut Session| {
                let rows = s.execute("arch.inspect", &json!({"roofs": true, "walls": true})).unwrap();
                [&rows["roofs"][0]["upperPitch"], &rows["walls"][1]["roofPitch"]].map(Value::as_f64)
            };
            let same = |a: Option<f64>, b: Option<f64>| a.is_some() == b.is_some() && a.zip(b).is_none_or(|(a, b)| near(a, b));
            let [high, own] = read(&mut old);
            assert!(if upper { same(high, Some(4.0)) } else { same(own, Some(18.0)) }, "{p}: {high:?} {own:?}");
            let mut edit = p.clone();
            edit["id"] = json!("r0");
            for s in [&mut old, &mut now] {
                s.execute("roof.edit", &edit).unwrap();
            }
            assert_eq!(roof(&old).pitch_run, if p.get("overhang").is_some() && p.get("pitch").is_none() { 10.0 } else { 12.0 }, "{p}");
            let (a, b) = (shape(&old), shape(&now));
            assert!(a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| near(*a, *b)), "{p}: {a:?}\n{b:?}");
            let (a, b) = (read(&mut old), read(&mut now));
            assert!(same(a[0], b[0]) && same(a[1], b[1]) && (upper || same(a[1], Some(18.0))), "{p}: {a:?} {b:?}");
        }
        // So does one of its planes: the walls' own pitches go with the roof, and a refusal changes nothing.
        let mut s = roof_over(10.0, false);
        let before = s.doc().unwrap().arch.clone();
        for p in [json!({"pitch": 6, "thickness": -1}), json!({"pitch": true})] {
            let mut edit = p.clone();
            edit["id"] = json!("r0p0");
            assert!(s.execute("roofplane.edit", &edit).is_err(), "{p}");
            assert_eq!(s.doc().unwrap().arch, before, "{p}");
        }
        s.execute("roofplane.edit", &json!({"id": "r0p0", "pitch": 7})).unwrap();
        let own = |s: &mut Session| s.execute("arch.inspect", &json!({"walls": true})).unwrap()["walls"][1]["roofPitch"].as_f64();
        assert!(near(own(&mut s).unwrap(), 18.0));
        // A roof edited by hand keeps its run, and what is set reads back.
        let mut s = roof_over(10.0, false);
        s.doc_mut().unwrap().arch.roofs[0].hand_edited = true;
        s.execute("wall.roof", &json!({"id": "w1", "pitch": 8})).unwrap();
        assert!(near(own(&mut s).unwrap(), 8.0));
        // The pitch of one wall is given in 12 and kept over the roof's run.
        let mut s = roof_over(10.0, false);
        s.execute("wall.roof", &json!({"id": "w0", "pitch": 12})).unwrap();
        assert!(near(s.doc().unwrap().arch.walls[0].roof_pitch.unwrap(), 10.0));
        // A new automatic roof counts over 12.
        s.execute("roofauto", &json!({})).unwrap();
        assert_eq!(roof(&s).pitch_run, 12.0);
        assert!(near(s.doc().unwrap().arch.walls[0].roof_pitch.unwrap(), 12.0));
    }

    #[test]
    fn the_rise_of_a_roof_through_points_does_something() {
        let mut s = house();
        s.execute("roofauto", &json!({"style": "curved", "curvePoints": [[0.0, 0.0], [2.0, 1.5], [4.0, 1.8]]})).unwrap();
        let crown = |s: &Session| {
            let points = roof(s).planes[0].profile.clone().unwrap().points;
            points.iter().map(|p| p[1]).fold(0.0, f64::max)
        };
        assert!((crown(&s) - 1.8).abs() < 1e-9);
        s.execute("roof.edit", &json!({"id": "r0", "rise": 3.5})).unwrap();
        assert!((crown(&s) - 3.5).abs() < 1e-9, "{}", crown(&s));
        // Other points come with their own height.
        s.execute("roof.edit", &json!({"id": "r0", "curvePoints": [[0.0, 0.0], [4.0, 1.2]]})).unwrap();
        assert!((crown(&s) - 1.2).abs() < 1e-9);
    }

    #[test]
    fn roofauto_builds_every_style_and_keeps_it_through_a_rebuild() {
        for style in RoofStyle::ALL {
            let mut s = house();
            s.execute("roofauto", &json!({"style": style.key()})).unwrap_or_else(|e| panic!("{style:?}: {e}"));
            let made = roof(&s);
            assert_eq!(made.shape.style, style);
            assert!((made.pitch_rise - style.default_rise()).abs() < 1e-9);
            s.execute("wall.edit", &json!({"id": "w0", "height": 2.8})).unwrap();
            assert_eq!(roof(&s).shape, made.shape, "a wall edit keeps the style");
            s.execute("roofauto", &json!({"overhang": 0.1, "pitch": made.pitch_rise})).unwrap();
            assert_eq!(roof(&s).shape, made.shape, "so does roofauto without one");
        }
    }

    #[test]
    fn roof_edit_changes_one_setting_and_undoes_in_one_step() {
        let mut s = house();
        s.execute("roofauto", &json!({"style": "flat", "parapetHeight": 0.4})).unwrap();
        let before = roof(&s);
        assert_eq!(before.shape.parapet, Some(Parapet { height: 0.4, cap: 0.05 }));
        s.execute("roof.edit", &json!({"id": "r0", "parapetCapThickness": 0.1})).unwrap();
        assert_eq!(roof(&s).shape.parapet, Some(Parapet { height: 0.4, cap: 0.1 }));
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(roof(&s), before);
        s.execute("roof.edit", &json!({"id": "r0", "parapetHeight": 0})).unwrap();
        assert_eq!((roof(&s).shape.parapet, roof(&s).planes.len()), (None, 1));
        // Another style forgets the settings of the last one and takes its own pitch.
        s.execute("roof.edit", &json!({"id": "r0", "style": "gambrel"})).unwrap();
        assert_eq!((roof(&s).planes.len(), roof(&s).pitch_rise), (2, 20.0));
    }

    #[test]
    fn what_cannot_be_built_changes_nothing() {
        let mut s = house();
        s.execute("roofauto", &json!({"style": "arched", "rise": 2.0})).unwrap();
        let before = s.doc().unwrap().arch.clone();
        for (cmd, p) in [
            ("roof.edit", json!({"id": "r0", "rise": 9.0})),
            ("roof.edit", json!({"id": "r0", "style": "dome"})),
            ("roof.edit", json!({"id": "r9", "rise": 1.0})),
            ("roof.edit", json!({"id": "r0", "rise": "high"})),
            ("roof.edit", json!({"id": "r0", "colour": "red"})),
            ("roof.edit", json!({"id": "r0", "overhang": -1.0})),
            ("roof.edit", json!({"id": "r0", "curvePoints": [[1.0]]})),
            ("roof.edit", json!({"id": "r0", "curvePoints": [[2.0, 1.0], [1.0, 1.0]]})),
            ("roof.edit", json!({"rise": 1.0})),
            ("roof.edit", json!({"id": "r0", "gableTrim": "gold"})),
            ("roof.edit", json!({"id": "r0", "rafterTailSpacing": 0.01})),
            ("roof.edit", json!({"id": "r0", "gutters": 1})),
            ("roof.edit", json!([1])),
            ("roofauto", json!({"style": "gambrel", "upperPitch": 30.0})),
            ("roofauto", json!({"style": "shed", "lowWall": "w77"})),
            ("wall.roof", json!({"id": "w0"})),
            ("wall.roof", json!({"id": "w0", "roof": "round"})),
            ("wall.roof", json!({"id": "w9", "roof": "gable"})),
            ("wall.roof", json!({"id": "w0", "pitch": -2.0})),
            ("wall.roof", json!({"id": "w1", "roof": "dutchGable"})),
        ] {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
            assert_eq!(s.doc().unwrap().arch, before, "{cmd} {p}");
        }
    }

    #[test]
    fn the_dressing_of_the_edges_is_set_and_kept() {
        let mut s = house();
        s.execute("roofauto", &json!({"style": "gable", "overhang": 0.4, "returnLength": 0.6, "rafterTailSpacing": 0.6})).unwrap();
        s.execute("roof.edit", &json!({"id": "r0", "gableTrim": "truss", "gutters": true})).unwrap();
        s.execute("wall.edit", &json!({"id": "w0", "height": 2.8})).unwrap();
        s.execute("roofauto", &json!({"overhang": 0.5})).unwrap();
        let t = roof(&s).trim;
        assert_eq!((t.returns, t.tails, t.gable, t.gutters), (0.6, 0.6, GableTrim::Truss, true));
        let rows = s.execute("arch.inspect", &json!({"roofs": true})).unwrap();
        assert_eq!(rows["roofs"][0]["gableTrim"], "truss");
    }

    #[test]
    fn a_wall_takes_its_own_overhang_and_eave_height() {
        let mut s = house();
        s.execute("roofauto", &json!({"overhang": 0.4, "walls": [{"wall": "w0", "roof": "auto", "overhang": 1.0}]})).unwrap();
        let area = |s: &Session| roof(s).planes.iter().map(|p| p.projected_area).sum::<f64>();
        assert!((area(&s) - 11.0 * (8.2 + 1.4)).abs() < 1e-6, "{}", area(&s));
        s.execute("wall.roof", &json!({"id": "w0", "overhang": null, "eaveHeight": 3.0})).unwrap();
        assert!((area(&s) - 11.0 * 9.0).abs() < 1e-6, "{}", area(&s));
        assert!(roof(&s).planes.iter().any(|p| p.eave_wall == Some(ArchId(0)) && (p.eave_z - 3.0).abs() < 1e-9));
        let rows = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        assert_eq!((&rows["walls"][0]["eaveHeight"], &rows["walls"][0]["roofOverhang"]), (&json!(3.0), &Value::Null));
        // A rebuild keeps it, and null gives the plain roof back.
        s.execute("wall.edit", &json!({"id": "w2", "thickness": 0.2})).unwrap();
        assert!(roof(&s).planes.iter().any(|p| (p.eave_z - 3.0).abs() < 1e-9));
        s.execute("wall.roof", &json!({"id": "w0", "eaveHeight": null})).unwrap();
        assert!(roof(&s).planes.iter().all(|p| p.part == Default::default()));
        let before = s.doc().unwrap().arch.clone();
        for bad in [json!({"id": "w0", "overhang": -1.0}), json!({"id": "w0", "overhang": 9.0}), json!({"id": "w0", "eaveHeight": "x"})] {
            assert!(s.execute("wall.roof", &bad).is_err(), "{bad}");
            assert_eq!(s.doc().unwrap().arch, before);
        }
        assert!(s.execute("roofauto", &json!({"walls": [{"wall": "w0", "eaveHeight": -2.0}]})).is_err());
    }

    #[test]
    fn a_wall_takes_its_own_roof_end() {
        let mut s = house();
        s.execute("roofauto", &json!({})).unwrap();
        for (key, planes) in [("dutchGable", 4), ("halfHip", 4), ("gable", 3), ("shed", 1), ("auto", 4)] {
            let r = s.execute("wall.roof", &json!({"id": "w1", "roof": key})).unwrap();
            assert_eq!((r["roof"].as_str(), r["roofsRebuilt"].as_u64()), (Some(key), Some(1)));
            assert_eq!(roof(&s).planes.len(), planes, "{key}");
        }
        s.execute("wall.roof", &json!({"id": "w1", "pitch": 12.0})).unwrap();
        assert!(roof(&s).planes.iter().any(|p| (p.slope - 1.0).abs() < 1e-9));
        let walls = s.execute("arch.inspect", &json!({"walls": true})).unwrap();
        assert_eq!(walls["walls"][1]["roof"], "hip");
    }

    #[test]
    fn the_roof_tool_asks_for_a_style() {
        let mut s = house();
        s.execute("roofauto", &json!({})).unwrap();
        s.start("roofauto").unwrap();
        s.input(Input::Keyword("Style".into())).unwrap();
        assert!(s.current_prompt().unwrap().keywords.iter().any(|k| k.eq_ignore_ascii_case("gambrel")));
        s.input(Input::Keyword("Mansard".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!((roof(&s).shape.style, roof(&s).pitch_rise), (RoofStyle::Mansard, 30.0));
        // A flat roof asks how high its parapet is.
        s.start("roofauto").unwrap();
        s.input(Input::Text("s".into())).unwrap();
        s.input(Input::Text("flat".into())).unwrap();
        s.input(Input::Keyword("Parapet".into())).unwrap();
        s.input(Input::Text("0.5".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(roof(&s).shape.parapet.map(|p| p.height), Some(0.5));
    }
}
