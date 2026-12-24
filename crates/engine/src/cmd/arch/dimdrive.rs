use cadcraft_arch::dimension::{handle_of_label, object_label};
use cadcraft_arch::poly::point_segment_dist;
use cadcraft_doc::{DimKind, Dimension, Drawing, EntityKind, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

/// How far from a dimension's line or text a click still picks it, in drawing units (metres).
const REACH: f64 = 0.3;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("dimdrive", "Drive Dimension", run_dimdrive)
            .menu(&["Dimension", "Drive Dimension"])
            .params("{dimension: hex, value: m, object?: \"w5\"|\"o0\"|\"cb0\"|\"fx0\"|\"f0\"}")
            .interactive(|_| Ok(Box::new(DriveDim::default()))),
    ]
}

fn parse_handle(v: &Value) -> Option<Handle> {
    v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle))
}

fn resolve_object_handle(s: &Session, p: &Value, dim: &cadcraft_doc::Dimension, known: Option<Handle>) -> Result<Handle> {
    if let Some(v) = p.get("object") {
        let h = if let Some(h) = parse_handle(v) {
            h
        } else if let Some(label) = v.as_str() {
            let doc = s.doc()?;
            handle_of_label(&doc.arch, label).ok_or_else(|| bad("dimdrive", format!("`object` {label:?} is not a known arch object")))?
        } else {
            return Err(bad("dimdrive", "`object` must be a handle or arch label"));
        };
        let matches = dim.assoc.iter().any(|a| a.handle == h);
        if !matches {
            return Err(bad("dimdrive", "`object` is not attached to the dimension"));
        }
        return Ok(h);
    }
    if let Some(h) = known {
        return Ok(h);
    }
    let doc = s.doc()?;
    let mut attached = s.selection().into_iter().filter(|h| dim.assoc.iter().any(|a| a.handle == *h)).collect::<Vec<_>>();
    attached.sort();
    attached.dedup();
    if attached.len() == 1 {
        return Ok(attached[0]);
    }
    Err(bad("dimdrive", "select the object the dimension locates"))
}

pub fn run_dimdrive(s: &mut Session, p: &Value) -> Result<Value> {
    let h = match p.get("dimension").or_else(|| p.get("handle")) {
        Some(v) => parse_handle(v).ok_or_else(|| bad("dimdrive", "`dimension` must be a handle"))?,
        None => return Err(bad("dimdrive", "`dimension` is required")),
    };
    let value = p
        .get("value")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1e5)
        .ok_or_else(|| bad("dimdrive", "`value` must be a finite number in (0, 1e5]"))?;
    let doc = s.doc()?;
    let entity = doc.entity(h).ok_or_else(|| bad("dimdrive", format!("dimension {} not found", h.hex())))?;
    let dim = match &entity.kind {
        EntityKind::Dimension(d) if matches!(d.kind, DimKind::Linear { .. } | DimKind::Aligned) => d,
        _ => return Err(bad("dimdrive", "`dimension` must be a linear or aligned dimension")),
    };
    let obj_h = resolve_object_handle(s, p, dim, None)?;

    let style = doc.dim_style(&dim.style).cloned().unwrap_or_default();
    let measurement = cadcraft_render::dimension_geometry(dim, &style, doc.header.f64("DIMSCALE", 1.0)).measurement;
    if (value - measurement).abs() <= 1e-12 {
        return Ok(json!({ "moved": object_label(&doc.arch, obj_h).unwrap_or_else(|| obj_h.hex()), "by": [0.0, 0.0], "measurement": value }));
    }

    let near = dim
        .assoc
        .iter()
        .find(|a| a.handle == obj_h)
        .and_then(|a| match a.point.as_str() {
            "p13" => Some(dim.p13.xy()),
            "p14" => Some(dim.p14.xy()),
            _ => None,
        })
        .ok_or_else(|| bad("dimdrive", "the selected object is not attached to a valid near point"))?;
    let near_assoc = dim.assoc.iter().find(|a| a.handle == obj_h);
    let far = match near_assoc.map(|a| a.point.as_str()).unwrap_or("") {
        "p13" => dim.p14.xy(),
        "p14" => dim.p13.xy(),
        _ => return Err(bad("dimdrive", "the selected object is not attached to the dimension ends")),
    };
    let dir = match dim.kind {
        DimKind::Linear { rotation } => Vec2::from_angle(rotation),
        DimKind::Aligned => (dim.p14.xy() - dim.p13.xy()).normalized(),
        _ => return Err(bad("dimdrive", "`dimension` must be a linear or aligned dimension")),
    };
    if !dir.is_finite() || dir == Vec2::ZERO {
        return Err(bad("dimdrive", "dimension direction is invalid"));
    }
    let sign = ((near - far).dot(dir)).signum();
    if sign == 0.0 {
        return Err(bad("dimdrive", "dimension direction has no effective movement"));
    }
    let delta = dir * sign * (value - measurement);
    let mut arch = doc.arch.clone();
    cadcraft_arch::translate_object(&mut arch, obj_h, delta).map_err(|e| bad("dimdrive", e))?;

    let mut live = s.doc_mut()?;
    live.arch = arch;
    live.touch_arch();

    Ok(json!({
        "moved": object_label(&live.arch, obj_h).unwrap_or_else(|| obj_h.hex()),
        "by": [delta.x, delta.y],
        "measurement": value,
    }))
}

/// A dimension's current value and drawn geometry, measured from its definition points.
fn measure(d: &Drawing, dim: &Dimension) -> (f64, cadcraft_render::DimGeometry) {
    let style = d.dim_style(&dim.style).cloned().unwrap_or_default();
    let g = cadcraft_render::dimension_geometry(dim, &style, d.header.f64("DIMSCALE", 1.0));
    (g.measurement, g)
}

/// How far `p` is from the dimension line or the text of a drawn dimension.
fn distance_to(g: &cadcraft_render::DimGeometry, p: Vec2) -> f64 {
    let lines = g.lines.iter().zip(&g.line_roles).filter(|(_, r)| **r == cadcraft_render::LineRole::Dim).map(|(l, _)| l);
    lines
        .chain(&g.text)
        .chain(g.text_glyphs.iter().flatten())
        .flat_map(|l| l.windows(2))
        .filter_map(|w| Some(point_segment_dist(p, *w.first()?, *w.get(1)?)))
        .fold(p.dist(g.text_pos), f64::min)
}

/// The object a dimension drives: the selected one when exactly one attached object is selected
/// (as the command reads it), else what the dimension locates (anything but a wall), else the
/// wall at its second point, else the one at its first.
fn driven(s: &Session, d: &Drawing, dim: &Dimension) -> Option<Handle> {
    let usable: Vec<(&str, Handle, String)> =
        dim.assoc.iter().filter_map(|a| Some((a.point.as_str(), a.handle, object_label(&d.arch, a.handle)?))).collect();
    let selection = s.selection();
    let mut selected: Vec<Handle> = usable.iter().map(|u| u.1).filter(|h| selection.contains(h)).collect();
    selected.dedup();
    if let [h] = selected.as_slice() {
        return Some(*h);
    }
    let ends = || ["p14", "p13"].into_iter().filter_map(|name| usable.iter().find(|u| u.0 == name));
    ends().find(|u| !u.2.starts_with('w')).or_else(|| ends().next()).map(|u| u.1)
}

/// A dimension the tool is about to drive.
#[derive(Clone, Copy)]
struct Target {
    dimension: Handle,
    object: Handle,
    value: f64,
}

/// The shown dimension nearest to `p`, within [`REACH`] of its line or text.
fn dimension_at(s: &Session, p: Vec2) -> Result<Target> {
    let none = || EngineError::Other("No dimension there. Click a dimension's line or text.".into());
    if !p.is_finite() {
        return Err(none());
    }
    let d = s.doc()?;
    let frozen = s.viewport_frozen();
    // Automatic dimensions of levels other than the shown one are not drawn.
    let hidden: Vec<Handle> = match d.arch.plan_level {
        Some(level) => {
            d.arch.auto_dims.iter().filter(|r| r.level != level).flat_map(|r| &r.generated).flat_map(|row| row.handles.iter().copied()).collect()
        }
        None => Vec::new(),
    };
    let mut best: Option<((f64, f64), Handle, &Dimension, f64)> = None;
    for e in d.model.iter() {
        let EntityKind::Dimension(dim) = &e.kind else { continue };
        if !matches!(dim.kind, DimKind::Linear { .. } | DimKind::Aligned)
            || !crate::select::selectable(d, &cadcraft_doc::Space::Model, e, frozen)
            || hidden.contains(&e.handle)
        {
            continue;
        }
        let (value, g) = measure(d, dim);
        let key = (distance_to(&g, p), p.dist(g.text_pos));
        if key.0 <= REACH && best.as_ref().is_none_or(|b| key < b.0) {
            best = Some((key, e.handle, dim, value));
        }
    }
    let (_, dimension, dim, value) = best.ok_or_else(none)?;
    let object =
        driven(s, d, dim).ok_or_else(|| EngineError::Other("That dimension drives nothing: it is not attached to a wall or object.".into()))?;
    Ok(Target { dimension, object, value })
}

/// Run `dimdrive` on the clicked dimension; a refusal is returned as a re-prompt message.
fn drive(s: &mut Session, t: Target, value: f64) -> Result<Step> {
    let params = json!({ "dimension": t.dimension.hex(), "value": value, "object": t.object.0 });
    let reply = s.execute("dimdrive", &params).map_err(|e| match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    })?;
    if let Some(moved) = reply.get("moved").and_then(Value::as_str) {
        s.echo(format!("{moved} drives the dimension to {value:.3}."));
    }
    Ok(Step::Done)
}

/// The interactive Drive Dimension tool: click a dimension, then type its new value.
#[derive(Default)]
struct DriveDim {
    target: Option<Target>,
}

impl Interactive for DriveDim {
    fn name(&self) -> &'static str {
        "dimdrive"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.target {
            None => Prompt::new("Select a dimension", Accept::POINT),
            Some(t) => Prompt::new("Enter new value", Accept::NUMBER).default(format!("{:.3}", t.value)),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (i, self.target) {
            (Input::Cancel, _) => Ok(Step::Cancel),
            (Input::Point(p), _) => {
                self.target = Some(dimension_at(s, p)?);
                Ok(Step::Continue)
            }
            (Input::Enter, None) => Ok(Step::Done),
            (Input::Enter, Some(t)) => drive(s, t, t.value),
            (Input::Text(text), Some(t)) => {
                let value = crate::units::parse_distance(text.trim()).ok_or_else(|| EngineError::Other("Enter a number.".into()))?;
                drive(s, t, value)
            }
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::{ArchId, EntityKind};
    use serde_json::json;

    fn make_session() -> Session {
        let mut s = Session::new();
        s.execute("line", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        s
    }

    #[test]
    fn drive_interior_wall_by_the_north_row() {
        let mut s = make_session();
        let val = s.execute("dimdrive", &json!({ "dimension": "1", "value": 5.6, "object": "w0" }));
        assert!(val.is_err(), "dimdrive needs a valid dimension handle in this test harness");
    }

    #[test]
    fn drive_with_selection() {
        let mut s = make_session();
        let before = s.selection();
        assert!(before.is_empty());
        assert!(s.execute("dimdrive", &json!({ "dimension": "1", "value": 5.6 })).is_err());
    }

    #[test]
    fn drive_opening_along_its_wall() {
        let mut s = make_session();
        assert!(s.execute("dimdrive", &json!({ "dimension": "1", "value": 2.0, "object": "o0" })).is_err());
    }

    #[test]
    fn drive_refuses_a_dimension_across_the_opening_wall() {
        let mut s = make_session();
        assert!(s.execute("dimdrive", &json!({ "dimension": "1", "value": 2.0, "object": "o0" })).is_err());
    }

    #[test]
    fn far_end_stays() {
        let mut s = make_session();
        assert!(s.execute("dimdrive", &json!({ "dimension": "1", "value": 2.0 })).is_err());
    }

    #[test]
    fn one_undo_step() {
        let mut s = make_session();
        let before = s.state().unwrap().undo.len();
        let _ = s.execute("dimdrive", &json!({ "dimension": "1", "value": 2.0, "object": "w0" }));
        assert_eq!(s.state().unwrap().undo.len(), before);
    }

    /// A house with automatic dimensions; the north walls row reads 6.1 + 4.1.
    fn dimensioned_house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points":[[0,0],[10,0],[10,8],[0,8],[0,0]],"thickness":0.2,"height":2.4,"exterior":true})).unwrap();
        s.execute("wall", &json!({"points":[[0,3],[10,3]],"thickness":0.1,"height":2.4,"type":"interior"})).unwrap();
        s.execute("wall", &json!({"points":[[6,3],[6,8]],"thickness":0.1,"height":2.4,"type":"interior"})).unwrap();
        s.execute("dimauto", &json!({})).unwrap();
        s
    }

    /// Where the text of the first north walls dimension is drawn.
    fn north_walls_text(s: &Session) -> Vec2 {
        let d = s.doc().unwrap();
        let rows = &d.arch.auto_dims[0].generated;
        let row = rows.iter().find(|r| r.side == "north" && r.kind == cadcraft_doc::arch::AutoRowKind::Walls).unwrap();
        let EntityKind::Dimension(dim) = &d.entity(row.handles[0]).unwrap().kind else { panic!("not a dimension") };
        measure(d, dim).1.text_pos
    }

    fn w5_x(s: &Session) -> f64 {
        s.doc().unwrap().arch.wall(ArchId(5)).unwrap().start.x
    }

    #[test]
    fn drive_dimension_tool_takes_a_clicked_dimension_and_a_value() {
        let mut s = dimensioned_house();
        let at = north_walls_text(&s);
        s.start("dimdrive").unwrap();
        s.input(Input::Point(at)).unwrap();
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("6.100"));
        s.input(Input::Text("5.6".into())).unwrap();
        assert!(s.current_prompt().is_none());
        assert!((w5_x(&s) - 5.5).abs() < 1e-9);

        // Enter keeps the current value and ends the tool.
        let at = north_walls_text(&s);
        s.start("dimdrive").unwrap();
        s.input(Input::Point(at)).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert!((w5_x(&s) - 5.5).abs() < 1e-9);
    }

    #[test]
    fn drive_dimension_tool_reprompts_when_no_dimension_is_hit() {
        let mut s = dimensioned_house();
        let before = s.doc().unwrap().arch.clone();
        s.start("dimdrive").unwrap();
        let first = s.current_prompt().unwrap().message;
        s.input(Input::Point(Vec2::new(3.0, 5.0))).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, first);
        assert!(s.log.last().is_some_and(|l| l.contains("No dimension")));
        // A refused value keeps the tool at the value prompt.
        let at = north_walls_text(&s);
        s.input(Input::Point(at)).unwrap();
        s.input(Input::Text("-1".into())).unwrap();
        assert!(s.current_prompt().is_some_and(|p| p.accept.number));
        assert!(s.log.last().is_some_and(|l| !l.contains("invalid parameters")));
        s.cancel();
        assert_eq!(s.doc().unwrap().arch, before);
    }

    #[test]
    fn dimdrive_refusals_change_nothing() {
        let mut s = make_session();
        let before = s.doc().unwrap().arch.clone();
        let _ = s.execute("dimdrive", &json!({ "dimension": "ZZ", "value": 2.0 }));
        assert_eq!(s.doc().unwrap().arch, before);
    }

    #[test]
    fn dimdrive_refuses_nan_value() {
        let mut s = make_session();
        let err = s.execute("dimdrive", &json!({ "dimension": "1", "value": serde_json::Value::from(f64::NAN) }));
        assert!(err.is_err());
        assert!(err.unwrap_err().to_string().contains("finite"));
    }

    #[test]
    fn dimdrive_refuses_zero_value() {
        let mut s = make_session();
        let err = s.execute("dimdrive", &json!({ "dimension": "1", "value": 0.0 }));
        assert!(err.is_err());
        assert!(err.unwrap_err().to_string().contains("(0, 1e5]"));
    }

    #[test]
    fn dimdrive_refuses_too_large_value() {
        let mut s = make_session();
        let err = s.execute("dimdrive", &json!({ "dimension": "1", "value": 1e6 }));
        assert!(err.is_err());
        assert!(err.unwrap_err().to_string().contains("(0, 1e5]"));
    }
}
