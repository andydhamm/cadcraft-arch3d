//! `project.place` (phase 36): put any drawing of the project on a sheet.
//!
//! `sheet.edit` wants a scale for every view; this command finds one. It builds one row of
//! `views` and runs `sheet.edit`, so the row is placed, linked, titled and undone like any other.
//! `at` is the middle of the viewport on the paper, in millimetres, and is moved inwards when the
//! rectangle would stand over the edge of the paper.

use super::level_ref::level_named;
use super::sheets::{frame_of, paper_dims};
use crate::Session;
use crate::cmd::{CommandSpec, bad};
use crate::error::Result;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::ArchId;
use cadcraft_doc::arch::sheet::SheetSource;
use serde_json::{Map as JsonMap, Value, json};

const CMD: &str = "project.place";
/// Width of a camera picture when none is given, mm.
const CAMERA_WIDTH_MM: f64 = 250.0;
/// Render size of a camera picture when none is given, pixels.
const CAMERA_PIXELS: [u32; 2] = [960, 640];
/// Scales tried, larger than the one that started, when the first does not fit the paper.
const LADDER: [f64; 6] = [50.0, 75.0, 100.0, 200.0, 500.0, 1000.0];
/// Largest absolute paper coordinate accepted for `at`, mm.
const MAX_AT_MM: f64 = 1e5;

/// Command specs for the project commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "Place on Sheet", run).params("{item: {view|camera, ...}, sheet?, at?, scale?}")]
}

/// The value of `key` unless it is absent or null.
fn present<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    match p.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => Some(v),
    }
}

/// The value of `key` in an object, unless it is absent or null.
fn field<'a>(o: &'a JsonMap<String, Value>, key: &str) -> Option<&'a Value> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => Some(v),
    }
}

/// A string parameter that may be absent.
fn opt_str(cmd: &str, p: &Value, key: &str) -> Result<Option<String>> {
    match present(p, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
    }
}

/// A scale: "1:50" or 50, between 1 and 10000.
fn parse_scale(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            let t = t.strip_prefix("1:").unwrap_or(t);
            t.trim().parse::<f64>().ok()
        }
        _ => None,
    };
    n.filter(|n| n.is_finite() && (1.0..=10000.0).contains(n))
}

/// What the item names, and how `sheet.edit` is told of it.
#[derive(Clone, Debug)]
enum Thing {
    /// A plan view, by its name.
    Plan(String),
    /// An elevation, section or interior view, by its id or label.
    View(ArchId),
    /// A schedule, by its id or name.
    Schedule(ArchId),
    /// A camera, by its name.
    Camera(String),
}

/// Resolve an item's `view` name. A floor and a sheet are refused by name: neither is a drawing
/// that can stand on a sheet.
fn resolve(d: &Drawing, name: &str) -> Result<Thing> {
    if d.arch.sheet(name).is_some() {
        return Err(bad(CMD, "`item`: a sheet cannot stand on a sheet"));
    }
    if level_named(CMD, "`item`", &d.arch, &json!(name)).is_ok() {
        return Err(bad(CMD, "`item`: a floor is no drawing: place one of its plan views"));
    }
    if let Some(pv) = d.arch.plan_view(name) {
        return Ok(Thing::Plan(pv.name.clone()));
    }
    if let Some(v) = d.arch.view_by_ref(name) {
        return Ok(Thing::View(v.id));
    }
    if let Some(sc) = d.arch.schedule_by_ref(name) {
        return Ok(Thing::Schedule(sc.id));
    }
    Err(bad(CMD, format!("`item`: unknown drawing `{name}`")))
}

/// How large the view's viewport is on the paper at `scale`, mm. A camera is its own width by the
/// aspect of its picture; anything else is `sheet.edit`'s own frame at 1000 / scale.
fn size_of(d: &Drawing, source: &SheetSource, scale: f64) -> [f64; 2] {
    match source {
        SheetSource::Camera { .. } => {
            let aspect = f64::from(CAMERA_PIXELS[1]) / f64::from(CAMERA_PIXELS[0].max(1));
            [CAMERA_WIDTH_MM, CAMERA_WIDTH_MM * aspect]
        }
        other => {
            let frame = frame_of(d, other);
            let k = 1000.0 / scale;
            [frame.width() * k, frame.height() * k]
        }
    }
}

/// Whether the viewport stands on the paper at `scale`.
fn fits(d: &Drawing, source: &SheetSource, scale: f64, paper: (f64, f64)) -> bool {
    let (pw, ph) = paper;
    let size = size_of(d, source, scale);
    size.iter().zip([pw, ph]).all(|(s, p)| s.is_finite() && *s <= p)
}

/// The middle of the viewport, moved inwards until the rectangle lies on the paper. A rectangle
/// wider or taller than the paper sits on its middle, since no place of it fits.
fn put_on_paper(at: [f64; 2], size: [f64; 2], paper: (f64, f64)) -> [f64; 2] {
    let (pw, ph) = paper;
    let one = |c: f64, span: f64, whole: f64| {
        let half = span / 2.0;
        if !(whole - span > 0.0) { whole / 2.0 } else { c.clamp(half, whole - half) }
    };
    [one(at[0], size[0], pw), one(at[1], size[1], ph)]
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let item = match present(p, "item").and_then(Value::as_object) {
        Some(o) => o,
        None => return Err(bad(CMD, "`item` (object) is required")),
    };
    let asked = opt_str(CMD, p, "sheet")?;
    let at = match present(p, "at") {
        None => None,
        Some(v) => {
            let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| bad(CMD, "`at` must be [x, y]"))?;
            let mut out = [0.0; 2];
            for (o, n) in out.iter_mut().zip(a) {
                *o = n
                    .as_f64()
                    .filter(|f| f.is_finite() && f.abs() <= MAX_AT_MM)
                    .ok_or_else(|| bad(CMD, "`at` must be two finite numbers within 1e5"))?;
            }
            Some(out)
        }
    };
    let scale = match present(p, "scale") {
        None => None,
        Some(v) => Some(parse_scale(v).ok_or_else(|| bad(CMD, "`scale` must be \"1:n\" or a number n within 1..=10000"))?),
    };

    let sheet_name = {
        let d = s.doc()?;
        match asked {
            Some(n) => {
                if d.arch.sheet(&n).is_none() {
                    return Err(bad(CMD, format!("unknown sheet `{n}`")));
                }
                n
            }
            None => match s.layout_space().layout().map(str::to_string) {
                Some(l) => match d.arch.sheets.iter().find(|sh| sh.name.eq_ignore_ascii_case(&l)) {
                    Some(sh) => sh.name.clone(),
                    None => return Err(bad(CMD, "no sheet is open: open one or name it")),
                },
                None => return Err(bad(CMD, "no sheet is open: open one or name it")),
            },
        }
    };

    let (source, own) = {
        let d = s.doc()?;
        let sheet = d.arch.sheet(&sheet_name).ok_or_else(|| bad(CMD, format!("unknown sheet `{sheet_name}`")))?;
        let thing = match field(item, "camera") {
            Some(c) => {
                let name = c.as_str().ok_or_else(|| bad(CMD, "`item`: `camera` must be a camera name"))?;
                if d.arch.camera_by_name(name).is_none() {
                    return Err(bad(CMD, format!("`item`: unknown camera `{name}`")));
                }
                Thing::Camera(name.to_string())
            }
            None => match field(item, "view") {
                Some(v) => {
                    let name = v.as_str().ok_or_else(|| bad(CMD, "`item`: `view` must be a name"))?;
                    resolve(d, name)?
                }
                None => return Err(bad(CMD, "`item`: give a `view` name or a `camera`")),
            },
        };
        let source = match thing {
            Thing::Plan(name) => SheetSource::Plan { view: name, level: None },
            Thing::View(id) => SheetSource::View { id },
            Thing::Schedule(id) => SheetSource::Schedule { id },
            Thing::Camera(name) => SheetSource::Camera { name, width: CAMERA_WIDTH_MM, pixels: CAMERA_PIXELS },
        };
        // A view starts with a scale of its own; anything else starts at 50.
        let own = match &source {
            SheetSource::View { id } => d.arch.view(*id).and_then(|v| (v.scale > 0.0).then_some(v.scale)),
            _ => None,
        };
        (source, own)
    };

    let scale = match (&source, scale) {
        (SheetSource::Camera { .. }, Some(_)) => return Err(bad(CMD, "`scale`: a camera takes no scale")),
        (_, Some(given)) => given,
        (_, None) => {
            let d = s.doc()?;
            let sheet = d.arch.sheet(&sheet_name).ok_or_else(|| bad(CMD, format!("unknown sheet `{sheet_name}`")))?;
            let (_, pw, ph) = paper_dims(CMD, &sheet.size, sheet.landscape)?;
            let paper = (pw, ph);
            let start = own.unwrap_or(50.0);
            if fits(d, &source, start, paper) {
                start
            } else {
                // Nothing that fits: `sheet.edit` says so, in its own words.
                LADDER.iter().copied().find(|n| *n > start && fits(d, &source, *n, paper)).unwrap_or(start)
            }
        }
    };

    let at = {
        let d = s.doc()?;
        let sheet = d.arch.sheet(&sheet_name).ok_or_else(|| bad(CMD, format!("unknown sheet `{sheet_name}`")))?;
        let (_, pw, ph) = paper_dims(CMD, &sheet.size, sheet.landscape)?;
        let paper = (pw, ph);
        let size = size_of(d, &source, scale);
        at.map(|a| put_on_paper(a, size, paper))
    };

    let mut row = JsonMap::new();
    match &source {
        SheetSource::Camera { name, .. } => {
            row.insert("camera".to_string(), json!(name));
        }
        SheetSource::Plan { view, .. } => {
            row.insert("view".to_string(), json!(view));
        }
        SheetSource::View { id } => {
            row.insert("view".to_string(), json!(format!("v{}", id.0)));
        }
        SheetSource::Schedule { id } => {
            row.insert("view".to_string(), json!(format!("sc{}", id.0)));
        }
    }
    // A picture takes no scale: `sheet.edit` refuses one.
    if !matches!(source, SheetSource::Camera { .. }) {
        row.insert("scale".to_string(), json!(scale));
    }
    if let Some([x, y]) = at {
        row.insert("at".to_string(), json!([x, y]));
    }

    let reply = s.execute("sheet.edit", &json!({"name": sheet_name, "add": [Value::Object(row)]}))?;
    let made = reply.get("views").and_then(Value::as_array).and_then(|a| a.last()).cloned().unwrap_or_default();
    Ok(json!({
        "sheet": sheet_name,
        "number": made.get("number").cloned().unwrap_or(Value::Null),
        "scale": json!(scale),
        "at": made.get("at").cloned().unwrap_or(Value::Null),
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::Wall;
    use cadcraft_geom::Vec2;

    fn box_of(w: f64, h: f64) -> Session {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            let c = [Vec2::new(0.0, 0.0), Vec2::new(w, 0.0), Vec2::new(w, h), Vec2::new(0.0, h)];
            for i in 0..4 {
                d.arch.push_wall(Wall { start: c[i], end: c[(i + 1) % 4], thickness: 0.2, height: 2.7, ..Wall::default() });
            }
            d.touch_arch();
        }
        s
    }

    fn house() -> Session {
        box_of(8.0, 6.0)
    }

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn refused(s: &mut Session, p: Value) -> String {
        s.execute("project.place", &p).expect_err(&format!("project.place {p} must be refused")).to_string()
    }

    fn sheet_on_plan(s: &mut Session) {
        run(s, "sheet", json!({"name": "S", "views": [{"view": "Floor Plan", "scale": 200}]}));
    }

    #[test]
    fn a_view_keeps_its_own_scale() {
        let mut s = house();
        sheet_on_plan(&mut s);
        run(&mut s, "elevation", json!({"side": "south"}));
        let r = run(&mut s, "project.place", json!({"item": {"view": "v0"}, "sheet": "S", "at": [500, 300], "scale": 50}));
        assert_eq!(r["number"].as_u64(), Some(2), "{r}");
        assert!((r["scale"].as_f64().unwrap() - 50.0).abs() < 1e-9, "{r}");
        let at = r["at"].as_array().unwrap();
        assert!((at[0].as_f64().unwrap() - 500.0).abs() < 1e-9 && (at[1].as_f64().unwrap() - 300.0).abs() < 1e-9, "{r}");
    }

    #[test]
    fn a_plan_too_large_takes_the_next_scale() {
        let mut s = box_of(80.0, 60.0);
        sheet_on_plan(&mut s);
        // 85.2 x 65.2 m of frame: 50, 75 and 100 stand off the paper, 200 is the first that fits.
        let r = run(&mut s, "project.place", json!({"item": {"view": "Floor Plan"}, "sheet": "S", "at": [400, 300]}));
        assert!((r["scale"].as_f64().unwrap() - 200.0).abs() < 1e-9, "{r}");
    }

    #[test]
    fn a_drop_at_the_edge_is_moved_onto_the_paper() {
        let mut s = box_of(80.0, 60.0);
        sheet_on_plan(&mut s);
        let r = run(&mut s, "project.place", json!({"item": {"view": "Floor Plan"}, "sheet": "S", "at": [10, 300]}));
        let at = r["at"].as_array().unwrap();
        let x = at[0].as_f64().unwrap();
        assert!(x > 10.0, "{r}");
        let sheet = s.doc().unwrap().arch.sheet("S").unwrap();
        let number = r["number"].as_u64().unwrap_or_default();
        let view = sheet.views.iter().find(|v| v.number == u32::try_from(number).unwrap_or(u32::MAX)).unwrap();
        let left = view.at[0] - view.size[0] / 2.0;
        assert!(left.abs() < 1e-6, "{left} {r}");
    }

    #[test]
    fn no_open_sheet_is_said() {
        let mut s = house();
        let e = refused(&mut s, json!({"item": {"view": "Floor Plan"}}));
        assert!(e.contains("no sheet is open"), "{e}");
        let e = refused(&mut s, json!({"item": {"view": "Floor Plan"}, "sheet": "Nope"}));
        assert!(e.contains("unknown sheet"), "{e}");
    }

    #[test]
    fn floors_and_sheets_are_not_placed() {
        let mut s = house();
        run(&mut s, "level", json!({"elevation": 3.0, "name": "Loft"}));
        sheet_on_plan(&mut s);
        let e = refused(&mut s, json!({"item": {"view": "Loft"}, "sheet": "S"}));
        assert!(e.contains("a floor is no drawing"), "{e}");
        let e = refused(&mut s, json!({"item": {"view": "S"}, "sheet": "S"}));
        assert!(e.contains("a sheet cannot stand on a sheet"), "{e}");
    }
}
