//! `wall.cast`, `opening.frame` and `canopy`: cast concrete walls, thin metal frames, and slabs
//! that stand out of a wall with nothing under them.

use cadcraft_doc::arch::{
    ArchId, ArchModel, BEAM_LAYER, Beam, CastFace, CastForm, FRAMING_SECTION, MAX_BEAMS, Opening, OpeningKind, OpeningSides, Side, Wall, beam_label,
    opening_label, wall_label,
};
use serde_json::{Value, json};

use super::framing::{material_key, number};
use super::trim::{Pick, set, set_material, style, targets, tool};
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const CAST_STYLES: [&str; 3] = ["none", "smooth", "boards"];

fn cast_params(cmd: &str, p: &Value, now: Option<CastFace>) -> Result<Option<CastFace>> {
    let named = style(cmd, p, &CAST_STYLES)?;
    let mut c = now.unwrap_or_default();
    match named.as_deref() {
        Some("none") => return Ok(None),
        Some("boards") => c.form = CastForm::Boards,
        Some(_) => c.form = CastForm::Smooth,
        None => {}
    }
    if let Some(v) = p.get("sides").filter(|v| !v.is_null()) {
        let sides = v.as_str().and_then(OpeningSides::parse).filter(|s| *s != OpeningSides::NONE);
        c.sides = sides.ok_or_else(|| bad(cmd, "`sides` must be left, right (outside) or both"))?;
    }
    set(cmd, p, "boardWidth", &mut c.board)?;
    set(cmd, p, "panelWidth", &mut c.panel_width)?;
    set(cmd, p, "panelHeight", &mut c.panel_height)?;
    set(cmd, p, "joint", &mut c.joint)?;
    set(cmd, p, "depth", &mut c.depth)?;
    set(cmd, p, "tieSpacing", &mut c.tie_spacing)?;
    set(cmd, p, "tieDiameter", &mut c.tie_diameter)?;
    set_material(cmd, p, "material", &mut c.material)?;
    c.check().map_err(|e| bad(cmd, e))?;
    Ok(Some(c))
}

fn run_cast(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "wall.cast";
    let model = &s.doc()?.arch;
    let takes = |w: &Wall| !w.divider && !w.is_curved() && !w.is_glass();
    let outside = || model.walls.iter().filter(|w| w.exterior && takes(w)).map(|w| w.id).collect();
    let (ids, _) = targets(cmd, p, "walls", 'w', outside, |id| model.wall(id).is_some())?;
    if ids.is_empty() {
        return Err(bad(cmd, "the drawing has no outside wall"));
    }
    let mut made = Vec::with_capacity(ids.len());
    for w in ids.iter().filter_map(|id| model.wall(*id)) {
        if !takes(w) {
            return Err(bad(cmd, format!("{} is curved, a glass wall or a room divider, and is not cast", wall_label(w.id))));
        }
        made.push((w.id, cast_params(cmd, p, w.cast.clone())?));
    }
    let labels: Vec<String> = made.iter().map(|(id, _)| wall_label(*id)).collect();
    let doc = s.doc_mut()?;
    for (id, cast) in made {
        if let Some(w) = doc.arch.walls.iter_mut().find(|w| w.id == id) {
            w.cast = cast;
        }
    }
    doc.touch_arch();
    Ok(json!({ "walls": labels }))
}

const FRAME_STYLES: [&str; 2] = ["none", "metal"];
/// The width of a thin metal frame, its depth, and its colour.
const METAL: (f64, f64, &str) = (0.03, 0.07, "#1c1d1f");

/// The frame of `o` with the params applied.
fn frame_params(cmd: &str, p: &Value, o: &Opening) -> Result<Opening> {
    let mut o = o.clone();
    match style(cmd, p, &FRAME_STYLES)?.as_deref() {
        Some("none") => {
            let d = Opening::default();
            (o.frame_width, o.frame_depth, o.frame_material) = (d.frame_width, d.frame_depth, None);
        }
        Some(_) => (o.frame_width, o.frame_depth, o.frame_material) = (METAL.0, METAL.1, Some(METAL.2.to_string())),
        None => {}
    }
    for (key, slot, hi) in [("width", &mut o.frame_width, 0.3), ("depth", &mut o.frame_depth, 0.6)] {
        if let Some(v) = number(cmd, p, key)? {
            if !(0.01..=hi).contains(&v) {
                return Err(bad(cmd, format!("`{key}` must be between 0.01 and {hi} m")));
            }
            *slot = v;
        }
    }
    if let Some(m) = material_key(cmd, p, "material")? {
        o.frame_material = m;
    }
    if o.frame_width * 2.0 + 0.05 > o.width.min(o.height) {
        return Err(bad(cmd, format!("a frame {:.3} m wide leaves no glass in {}", o.frame_width, opening_label(o.id))));
    }
    Ok(o)
}

fn run_frame(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "opening.frame";
    let model = &s.doc()?.arch;
    let takes = |o: &Opening| o.kind != OpeningKind::Niche;
    let windows = || model.openings.iter().filter(|o| o.kind == OpeningKind::Window).map(|o| o.id).collect();
    let (ids, _) = targets(cmd, p, "openings", 'o', windows, |id| model.openings.iter().any(|o| o.id == id && takes(o)))?;
    if ids.is_empty() {
        return Err(bad(cmd, "the drawing has no window"));
    }
    let made = model.openings.iter().filter(|o| ids.contains(&o.id)).map(|o| frame_params(cmd, p, o)).collect::<Result<Vec<_>>>()?;
    let labels: Vec<String> = made.iter().map(|o| opening_label(o.id)).collect();
    let doc = s.doc_mut()?;
    for o in made {
        if let Some(slot) = doc.arch.openings.iter_mut().find(|x| x.id == o.id) {
            *slot = o;
        }
    }
    doc.touch_arch();
    Ok(json!({ "openings": labels }))
}

/// The slab as a wide beam along the outside of `wall`.
fn canopy_of(cmd: &str, model: &ArchModel, p: &Value) -> Result<Beam> {
    let (ids, named) = targets(cmd, p, "wall", 'w', Vec::new, |id| model.wall(id).is_some())?;
    let wall = ids
        .first()
        .filter(|_| named && ids.len() == 1)
        .and_then(|id: &ArchId| model.wall(*id))
        .ok_or_else(|| bad(cmd, "`wall` must name one wall"))?;
    if wall.is_curved() || wall.divider {
        return Err(bad(cmd, format!("{} is curved or a room divider and carries no canopy", wall_label(wall.id))));
    }
    let len = wall.start.dist(wall.end);
    let get = |key: &str, or: f64| Ok::<f64, crate::EngineError>(number(cmd, p, key)?.unwrap_or(or));
    let (offset, width) = (get("offset", len / 2.0)?, get("width", len)?);
    let (projection, thickness, height) = (get("projection", 1.2)?, get("thickness", 0.2)?, get("height", 2.4)?);
    if !(width > 0.0 && offset - width / 2.0 >= -1e-6 && offset + width / 2.0 <= len + 1e-6) {
        return Err(bad(cmd, format!("the canopy must lie within {}, which is {len:.3} m long", wall_label(wall.id))));
    }
    if projection > FRAMING_SECTION.1 {
        return Err(bad(cmd, format!("`projection` must not pass {} m", FRAMING_SECTION.1)));
    }
    let side = match p.get("side").and_then(Value::as_str).map(str::trim) {
        None | Some("right" | "outside") => Side::Right,
        Some("left") => Side::Left,
        Some(_) => return Err(bad(cmd, "`side` must be left or right (outside)")),
    };
    let dir = (wall.end - wall.start).normalized();
    let out = if side == Side::Left { dir.perp() } else { -dir.perp() };
    let mid = wall.start + dir * offset + out * (wall.thickness / 2.0 + projection / 2.0);
    let beam = Beam {
        level: wall.base_level,
        start: mid - dir * (width / 2.0),
        end: mid + dir * (width / 2.0),
        width: projection,
        depth: thickness,
        bottom: Some(height),
        material: material_key(cmd, p, "material")?.unwrap_or_else(|| Some("finish:concrete".to_string())),
        ..Default::default()
    };
    beam.check().map_err(|e| bad(cmd, e))?;
    Ok(beam)
}

fn run_canopy(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "canopy";
    let model = &s.doc()?.arch;
    if model.beams.len() >= MAX_BEAMS {
        return Err(bad(cmd, format!("at most {MAX_BEAMS} beams are allowed")));
    }
    let beam = canopy_of(cmd, model, p)?;
    let doc = s.doc_mut()?;
    let id = doc.arch.push_beam(beam);
    doc.ensure_layer(BEAM_LAYER);
    doc.touch_arch();
    Ok(json!({ "id": beam_label(id) }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall.cast", "Cast Concrete Wall", run_cast)
            .menu(&["Architecture", "Walls", "Trim and Panelling", "Cast Concrete Wall"])
            .params(
                "{walls?: all (every outside wall) | [ids], style?: none | smooth | boards, sides?: left | right (outside) | both, boardWidth?: m, \
                 panelWidth?: m, panelHeight?: m, joint?: m, depth?: m, tieSpacing?: m (0: none), tieDiameter?: m, material?: key | null}",
            )
            .interactive(|_| tool("wall.cast", Pick::Wall, &["None", "Smooth", "Boards"], "Boards")),
        CommandSpec::new("opening.frame", "Window Frame", run_frame)
            .menu(&["Architecture", "Walls", "Trim and Panelling", "Window Frame"])
            .params("{openings?: all (every window) | [ids], style?: none | metal, width?: m, depth?: m, material?: key | null}")
            .interactive(|_| tool("opening.frame", Pick::Opening, &["None", "Metal"], "Metal")),
        CommandSpec::new("canopy", "Canopy", run_canopy)
            .menu(&["Architecture", "Walls", "Posts and Beams", "Canopy"])
            .params(
                "{wall: id, offset?: m (its middle along the wall), width?: m (default: the whole wall), projection?: m, thickness?: m, height?: m \
                 (its underside above the floor), side?: left | right (outside), material?: key | null}",
            )
            .interactive(|_| tool("canopy", Pick::OneWall, &[], "")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::Input;
    use cadcraft_geom::Vec2;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("window", &json!({ "wall": "w0", "offset": 4.0, "width": 3.0, "height": 1.4, "sill": 0.6 })).unwrap();
        s
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    #[test]
    fn a_concrete_house_gets_cast_walls_metal_frames_and_a_canopy() {
        let mut s = house();
        let bare = arch(&s);
        s.execute("wall.cast", &json!({ "style": "boards", "tieSpacing": 0 })).unwrap();
        s.execute("opening.frame", &json!({ "style": "metal" })).unwrap();
        let id = s.execute("canopy", &json!({ "wall": "w0", "offset": 2.0, "width": 3.0, "projection": 1.5 })).unwrap()["id"].clone();
        assert_eq!(id, "bm0");
        let m = arch(&s);
        assert!(m.walls.iter().all(|w| w.cast.as_ref().is_some_and(|c| c.form == CastForm::Boards && c.tie_spacing == 0.0)));
        assert_eq!((m.openings[0].frame_width, m.openings[0].frame_material.as_deref()), (METAL.0, Some(METAL.2)));
        let ring = m.beams[0].outline();
        let half = m.walls[0].thickness / 2.0;
        assert!(ring.iter().all(|p| p.y <= -half + 1e-9 && p.y >= -half - 1.5 - 1e-9 && p.x >= 0.5 - 1e-9 && p.x <= 3.5 + 1e-9), "{ring:?}");
        for _ in 0..3 {
            s.execute("undo", &json!({})).unwrap();
        }
        assert_eq!(arch(&s), bare);
    }

    #[test]
    fn what_makes_no_sense_is_refused_and_changes_nothing() {
        let mut s = house();
        let before = arch(&s);
        for (cmd, p) in [
            ("wall.cast", json!({ "walls": ["w0"], "panelWidth": 0.01 })),
            ("wall.cast", json!({ "walls": ["w0"], "depth": 1e300 })),
            ("wall.cast", json!({ "walls": ["w9"] })),
            ("opening.frame", json!({ "openings": ["o0"], "width": 2.0 })),
            ("opening.frame", json!({ "openings": ["o7"], "style": "metal" })),
            ("canopy", json!({})),
            ("canopy", json!({ "wall": "w0", "width": 20 })),
            ("canopy", json!({ "wall": "w0", "projection": 9 })),
            ("canopy", json!({ "wall": "w0", "thickness": -1 })),
        ] {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
            assert_eq!(arch(&s), before, "{cmd} {p}");
        }
    }

    #[test]
    fn the_canopy_tool_puts_a_slab_over_the_wall_clicked() {
        let mut s = house();
        s.start("canopy").unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(arch(&s).beams.len(), 1);
    }
}
