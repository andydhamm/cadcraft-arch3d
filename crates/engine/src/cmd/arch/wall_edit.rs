//! `wall.edit`: change the thickness, height, type or side of walls already drawn. Also what every
//! change to walls brings with it: rooms, automatic roofs and what stands against the walls follow.

use super::level_ref::level_named;
use std::collections::HashSet;

use cadcraft_arch::opening::{check_height, validate_niche_depth, validate_placement};
use cadcraft_arch::room::wall_on_level;
use cadcraft_arch::room_follow::rooms_follow;
use cadcraft_doc::arch::{ArchId, ArchModel, FurnishingHost, LightMount, Opening, OpeningKind, arch_object, is_glass_type, wall_label};
use cadcraft_doc::{Level, Wall};
use cadcraft_geom::{Mat3, Vec2};
use serde_json::{Value, json};

use super::delete::{roof_follows, standing_walls, storeys_from, with_ceilings};
use super::roofauto::{levels_with_roofs, refresh_auto_roofs_on};
use super::wall::MIN_INSIDE_RADIUS;
use super::wall_split::wall_type_default;
use super::{DEFAULT_EXT_THICKNESS, DEFAULT_INT_THICKNESS, MIN_WALL_THICKNESS, wall_layers};
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const CMD: &str = "wall.edit";
/// How far a cabinet's back may be from a wall's face and still stand against it, in metres.
const AGAINST: f64 = 0.01;

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "Edit Wall", run_wall_edit).menu(&["Architecture", "Walls", "Edit Wall"])]
}

/// Change the walls with `f`, in one undo step, or leave the drawing as it was when `f` refuses.
/// The rooms round the walls follow them, and so do the automatic roofs of the levels whose outside
/// walls changed and still close under them ([`roof_follows`]). `moved` is what [`rooms_follow`] takes.
pub(crate) fn change_walls<T>(s: &mut Session, moved: Option<(&[ArchId], &Mat3)>, f: impl FnOnce(&mut ArchModel) -> Result<T>) -> Result<T> {
    let before = s.doc()?.arch.clone();
    let mut after = before.clone();
    let out = f(&mut after)?;
    rooms_follow(&mut after, &before, moved);
    super::room::guard_doors(&before, &after, "wall")?;
    let outside = |m: &ArchModel, level: u32| -> Vec<Wall> {
        let ids: HashSet<ArchId> = storeys_from(m, level).into_iter().flat_map(|l| standing_walls(m, l)).collect();
        m.walls.iter().filter(|w| ids.contains(&w.id)).cloned().collect()
    };
    let mut levels = levels_with_roofs(&before);
    levels.retain(|l| outside(&before, *l) != outside(&after, *l));
    let (mut levels, open): (Vec<u32>, Vec<u32>) = levels.into_iter().partition(|l| roof_follows(&after, *l));
    // A house copied with its roof has it already.
    let roofs_on = |m: &ArchModel, l: u32| m.roofs.iter().filter(|r| r.level == l && !r.manual && !r.hand_edited).count();
    levels.retain(|l| roofs_on(&after, *l) <= roofs_on(&before, *l));
    let roofs = with_ceilings(s, |d| {
        d.arch = after;
        refresh_auto_roofs_on(d, |l| levels.contains(&l)).keep_open(d, &open)
    })?;
    roofs.tell(s);
    Ok(out)
}

/// The walls the call names, else the selected ones.
fn named(s: &Session, p: &Value) -> Result<Vec<ArchId>> {
    let read = |v: &Value| -> Result<ArchId> {
        let text = v.as_str().map_or_else(|| v.to_string(), |t| t.trim().to_ascii_lowercase());
        text.parse().map_err(|_| bad(CMD, format!("unknown wall {v}: give a label such as \"w0\"")))
    };
    let given = |key: &str| p.get(key).filter(|v| !v.is_null());
    let mut ids: Vec<ArchId> = match (given("ids"), given("id")) {
        (Some(Value::Array(list)), None) => list.iter().map(read).collect::<Result<_>>()?,
        (None, Some(one)) => vec![read(one)?],
        (None, None) => s.selection().into_iter().filter_map(arch_object).filter(|o| o.kind == "wall").map(|o| o.id).collect(),
        _ => return Err(bad(CMD, "give one `id`, or a list of `ids`")),
    };
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    if ids.is_empty() {
        return Err(bad(CMD, "select a wall, or give its `id` (\"w0\")"));
    }
    let doc = s.doc()?;
    if let Some(id) = ids.iter().find(|id| doc.arch.wall(**id).is_none()) {
        return Err(bad(CMD, format!("unknown wall `{}`", wall_label(*id))));
    }
    unlocked(CMD, s)?;
    Ok(ids)
}

/// Refuse to change walls while their layer is locked.
pub(super) fn unlocked(cmd: &str, s: &Session) -> Result<()> {
    if s.doc()?.layer("A-WALL").is_some_and(|l| l.locked) {
        return Err(bad(cmd, "layer A-WALL is locked"));
    }
    Ok(())
}

/// What one call changes; a field left out stays as it is on each wall.
#[derive(Default)]
struct Edit {
    thickness: Option<f64>,
    height: Option<f64>,
    /// Name, whether it is an outside wall, and its own thickness.
    kind: Option<(String, bool, f64)>,
    exterior: Option<bool>,
    to_ceiling: Option<bool>,
    /// `Some(None)` takes the top level off.
    top: Option<Option<Level>>,
}

impl Edit {
    fn parse(m: &ArchModel, p: &Value) -> Result<Edit> {
        let given = |key: &str| p.get(key).filter(|v| !v.is_null());
        let size = |key: &str| -> Result<Option<f64>> {
            let Some(v) = given(key) else { return Ok(None) };
            let ok = v.as_f64().filter(|x| x.is_finite() && *x > 0.0);
            ok.map(Some).ok_or_else(|| bad(CMD, format!("`{key}` must be a positive number of metres")))
        };
        let flag = |key: &str| -> Result<Option<bool>> {
            let Some(v) = given(key) else { return Ok(None) };
            v.as_bool().map(Some).ok_or_else(|| bad(CMD, format!("`{key}` must be true or false")))
        };
        let kind = match given("type") {
            None => None,
            Some(v) => {
                // The two everyday types are as thick as the Wall tool draws them.
                let drawn = |(name, exterior, own): (String, bool, f64)| match name.to_ascii_lowercase().as_str() {
                    "exterior" => (name, exterior, DEFAULT_EXT_THICKNESS),
                    "interior" => (name, exterior, DEFAULT_INT_THICKNESS),
                    _ => (name, exterior, own),
                };
                let found = v.as_str().and_then(|name| wall_type_default(m, name)).map(drawn);
                Some(found.ok_or_else(|| bad(CMD, format!("unknown wall type {v}")))?)
            }
        };
        let top = match p.get("topLevel") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(v) => {
                let level = m.level(level_named(CMD, "topLevel", m, v)?);
                Some(Some(level.cloned().ok_or_else(|| bad(CMD, "the drawing has no level yet"))?))
            }
        };
        let e =
            Edit { thickness: size("thickness")?, height: size("height")?, kind, exterior: flag("exterior")?, to_ceiling: flag("toCeiling")?, top };
        if e.height.is_some() && matches!(e.top, Some(Some(_))) {
            return Err(bad(CMD, "`height` cannot be given with `topLevel`"));
        }
        if e.to_ceiling == Some(true) && matches!(e.top, Some(Some(_))) {
            return Err(bad(CMD, "`toCeiling` cannot be given with `topLevel`"));
        }
        if e.thickness.is_some_and(|t| t <= MIN_WALL_THICKNESS) {
            return Err(bad(CMD, format!("`thickness` must be over {MIN_WALL_THICKNESS} m")));
        }
        let none =
            e.thickness.is_none() && e.height.is_none() && e.kind.is_none() && e.exterior.is_none() && e.to_ceiling.is_none() && e.top.is_none();
        if none {
            return Err(bad(CMD, "give what to change: thickness, height, type, exterior, toCeiling or topLevel"));
        }
        Ok(e)
    }

    /// The wall `w` becomes.
    fn apply(&self, m: &ArchModel, w: &Wall) -> Result<Wall> {
        let mut out = w.clone();
        self.apply_type(&mut out)?;
        if self.kind.is_some() {
            // What the type it had put under it goes with that type.
            let under = |t: &str| m.ruling_type(t).is_some_and(|t| t.below.is_some());
            if under(&w.wall_type) && !out.wall_type.eq_ignore_ascii_case(&w.wall_type) {
                out.split = None;
            }
        }
        let bare = out.divider || out.retaining;
        if let Some(t) = m.ruling_type(&out.wall_type).filter(|_| out.retaining && self.kind.is_some()) {
            return Err(bad(CMD, format!("{} is a retaining wall and has no layers, so it can't be of the type `{}`", wall_label(w.id), t.name)));
        }
        ruled_thickness(CMD, m, &out.wall_type, self.thickness.filter(|_| !bare), &wall_label(w.id))?;
        if m.wall_ruler(&out).is_some() && self.kind.is_some() && self.exterior.is_none() {
            // A type of the drawing's own says nothing about where the wall stands.
            out.exterior = w.exterior;
        }
        if m.loses_split(m, w, &out) {
            let (label, name) = (wall_label(w.id), &out.wall_type);
            return Err(bad(
                CMD,
                format!("{label} is split by hand, and `{name}` has a type below it that would replace that: take the split off first"),
            ));
        }
        m.follow_type(&mut out);
        self.apply_height(m, &mut out)?;
        let label = wall_label(w.id);
        if let Some(split) = &out.split {
            if out.thickness < split.upper_thickness {
                return Err(bad(CMD, format!("{label} is split: its thickness must be at least the upper part's {:.3} m", split.upper_thickness)));
            }
            if out.height < split.height + 0.1 {
                return Err(bad(CMD, format!("{label} is split at {:.3} m: its height must be at least 0.1 m more", split.height)));
            }
        }
        if out.curve.is_some_and(|c| c.placed(out.start, out.end).min_radius() < out.thickness / 2.0 + MIN_INSIDE_RADIUS) {
            return Err(bad(CMD, format!("the curve of {label} is too tight for a wall {} thick", out.thickness)));
        }
        Ok(out)
    }

    fn apply_type(&self, out: &mut Wall) -> Result<()> {
        let was = (out.wall_type.clone(), out.exterior);
        if let Some((name, exterior, own)) = &self.kind {
            if out.divider {
                return Err(bad(CMD, format!("{} is a room divider and has no type", wall_label(out.id))));
            }
            if !name.eq_ignore_ascii_case(&out.wall_type) {
                out.wall_type = name.clone();
                out.exterior = *exterior;
                if *own > MIN_WALL_THICKNESS {
                    out.thickness = *own;
                }
            }
        }
        if let Some(exterior) = self.exterior.filter(|_| !out.divider) {
            out.exterior = exterior;
            if ["exterior", "interior"].iter().any(|t| out.wall_type.eq_ignore_ascii_case(t)) {
                out.wall_type = if exterior { "exterior".into() } else { "interior".into() };
            }
        }
        if let Some(t) = self.thickness {
            out.thickness = t;
        }
        if (out.wall_type.as_str(), out.exterior) != (was.0.as_str(), was.1) {
            out.layers = if is_glass_type(&out.wall_type) { vec![("glass".to_string(), out.thickness)] } else { wall_layers(out.exterior) };
        } else if out.layers.is_empty() && !out.divider {
            out.layers = wall_layers(out.exterior);
        }
        let total: f64 = out.layers.iter().map(|(_, t)| *t).sum();
        if total > 0.0 && total.is_finite() {
            out.layers.iter_mut().for_each(|(_, t)| *t *= out.thickness / total);
        }
        Ok(())
    }

    fn apply_height(&self, m: &ArchModel, out: &mut Wall) -> Result<()> {
        if let Some(h) = self.height {
            // A height of its own ends what set the height before.
            (out.height, out.top_level, out.to_ceiling) = (h, None, false);
        }
        if let Some(on) = self.to_ceiling {
            out.to_ceiling = on;
            if on {
                // The ceiling is that of the level the wall stands on.
                out.top_level = None;
            }
        }
        match &self.top {
            None => {}
            Some(None) => out.top_level = None,
            Some(Some(top)) => {
                let base = m.level(out.base_level).map_or(0.0, |l| l.elevation);
                let height = top.elevation + top.ceiling_height - base;
                if !(top.elevation > base && height.is_finite() && height > 0.0) {
                    return Err(bad(CMD, format!("`topLevel` must be above the level {} stands on", wall_label(out.id))));
                }
                (out.top_level, out.height) = (Some(top.index), height);
            }
        }
        Ok(())
    }
}

/// Whether `o` fits its wall in `m`.
fn fits(m: &ArchModel, o: &Opening) -> std::result::Result<(), String> {
    let height = check_height(m, o);
    validate_placement(m, o.host, o.offset, o.width, o.sill, height, o.kind, &o.opening_type(), Some(o.id)).map_err(|e| e.0)?;
    if o.kind == OpeningKind::Niche { validate_niche_depth(m, o.host, o.depth).map_err(|e| e.0) } else { Ok(()) }
}

/// Refuse a thickness other than the one the type `name` gives its walls; `what` is the wall.
pub(super) fn ruled_thickness(cmd: &str, m: &ArchModel, name: &str, thickness: Option<f64>, what: &str) -> Result<()> {
    let (Some(t), Some(given)) = (m.ruling_type(name), thickness) else { return Ok(()) };
    let total = m.type_below(t).map_or_else(|| t.total(), |(b, _)| b.total());
    if (given - total).abs() < 1e-6 {
        return Ok(());
    }
    Err(bad(cmd, format!("{what} is as thick as its type `{}`, {total:.3} m: change the type, or give the wall another one", t.name)))
}

/// Give the walls `ids` of `m` what their types say, as `before` was made into `m`: their thickness, their layers and their
/// lower part. The face each type names stays, and what is joined to a wall or stands against it follows. The walls that
/// could not shift without coming apart from another one, and so grew to both sides, are the answer.
pub(super) fn follow_types(cmd: &str, m: &mut ArchModel, before: &ArchModel, ids: &[ArchId]) -> Result<Vec<ArchId>> {
    let mut walls = std::mem::take(&mut m.walls);
    walls.iter_mut().filter(|w| ids.contains(&w.id)).for_each(|w| m.follow_type(w));
    m.walls = walls;
    let shifted = cadcraft_arch::wall_shift::shift_walls(before, &super::walltype::shifts(before, m, ids));
    for w in &mut m.walls {
        let Some(&(start, end)) = shifted.ends.get(&w.id) else { continue };
        let (was, now) = (w.end - w.start, end - start);
        if now.dot(was) <= 0.0 || now.len() < super::MIN_WALL_LENGTH {
            return Err(bad(cmd, format!("{} would have no length left", wall_label(w.id))));
        }
        // What is in the wall keeps its place in the house.
        let along = (start - w.start).dot(was.normalized());
        m.openings.iter_mut().filter(|o| o.host == w.id).for_each(|o| o.offset -= along);
        m.electrical.iter_mut().filter(|e| e.wall == w.id).for_each(|e| e.offset -= along);
        (w.start, w.end) = (start, end);
    }
    let changed: Vec<ArchId> = m.walls.iter().zip(&before.walls).filter(|(a, b)| a != b).map(|(a, _)| a.id).collect();
    for id in &changed {
        let (Some(was), Some(now)) = (before.wall(*id), m.wall(*id).cloned()) else { continue };
        let label = wall_label(*id);
        if now.split.as_ref().is_some_and(|s| now.height < s.height + 0.1) {
            return Err(bad(cmd, format!("{label} is {:.3} m high: what is below its type must end at least 0.1 m lower", now.height)));
        }
        if now.split.as_ref().is_some_and(|s| s.upper_thickness > now.thickness + 1e-9) {
            return Err(bad(cmd, format!("{label} is split: its lower part would be thinner than its upper one")));
        }
        if now.curve.is_some_and(|c| c.placed(now.start, now.end).min_radius() < now.thickness / 2.0 + MIN_INSIDE_RADIUS) {
            return Err(bad(cmd, format!("the curve of {label} is too tight for a wall {:.3} thick", now.thickness)));
        }
        let half = (now.thickness - was.thickness) / 2.0;
        let line = if was.is_curved() { 0.0 } else { (now.start - was.start).dot((was.end - was.start).normalized().perp()) };
        push_faces(m, was, line + half, line - half);
    }
    for o in m.openings.iter().filter(|o| changed.contains(&o.host)) {
        if let (Err(why), Some(Ok(()))) = (fits(m, o), before.openings.iter().find(|b| b.id == o.id).map(|b| fits(before, b))) {
            return Err(bad(cmd, format!("o{} would no longer fit {}: {why}", o.id.0, wall_label(o.host))));
        }
    }
    for e in m.electrical.iter().filter(|e| changed.contains(&e.wall)) {
        let on = |m: &ArchModel, at: f64| m.wall(e.wall).is_some_and(|w| at >= 0.0 && at <= w.length());
        if !on(m, e.offset) && before.electrical.iter().find(|b| b.id == e.id).is_some_and(|b| on(before, b.offset)) {
            return Err(bad(
                cmd,
                format!("{} would no longer be on {}: move it first", cadcraft_doc::arch::electrical_label(e.id), wall_label(e.wall)),
            ));
        }
    }
    Ok(shifted.kept)
}

/// Move what stands against wall `w`'s faces, or hangs on them, by `by` away from its centre line; what is set in
/// a cabinet goes with it.
fn push_out(m: &mut ArchModel, w: &Wall, by: f64) {
    push_faces(m, w, by, -by);
}

/// Move what stands against wall `w`'s left face, or hangs on it, by `left` to the left, and what is on its right face by
/// `right` to the left; what is set in a cabinet goes with it.
fn push_faces(m: &mut ArchModel, w: &Wall, left: f64, right: f64) {
    let Some(path) = w.path() else { return };
    let (length, half) = (path.length(), w.thickness / 2.0);
    let out_by = |p: Vec2| {
        let (u, n) = path.project(p);
        path.point(u, n + if n < 0.0 { right } else { left }) - p
    };
    let against = |p: Vec2| {
        let (u, n) = path.project(p);
        u > 0.0 && u < length && (n.abs() - half).abs() <= AGAINST
    };
    let levels: Vec<u32> = m.levels.iter().map(|l| l.index).chain([w.base_level]).filter(|l| wall_on_level(m, w, *l)).collect();
    let mut cabinets: Vec<(ArchId, Vec2)> = Vec::new();
    for c in m.cabinets.iter_mut().filter(|c| levels.contains(&c.level) && against(c.position)) {
        let d = out_by(c.position);
        c.position = c.position + d;
        cabinets.push((c.id, d));
    }
    let fixtures = m.fixtures.iter_mut().filter(|f| levels.contains(&f.level)).map(|f| &mut f.position);
    let lights = m.lights.iter_mut().filter(|l| levels.contains(&l.level) && l.mount == LightMount::Wall).map(|l| &mut l.position);
    fixtures.chain(lights).filter(|at| against(**at)).for_each(|at| *at = *at + out_by(*at));
    let of = |moved: &[(ArchId, Vec2)], id: ArchId| moved.iter().find(|(m, _)| *m == id).map(|(_, d)| *d);
    // A faucet is on a sink, and a sink in a cabinet: hosts first.
    let mut set_in: Vec<(ArchId, Vec2)> = Vec::new();
    for on_sink in [false, true] {
        for f in &mut m.furnishings {
            let d = match f.host {
                FurnishingHost::Sink { furnishing } if on_sink => of(&set_in, furnishing),
                FurnishingHost::Wall { wall } if !on_sink && wall == w.id => Some(out_by(Vec2::new(f.at[0], f.at[1]))),
                FurnishingHost::Cabinet { cabinet } if !on_sink => of(&cabinets, cabinet),
                FurnishingHost::Gap { left, right } if !on_sink => of(&cabinets, left).or_else(|| of(&cabinets, right)),
                _ => None,
            };
            if let Some(d) = d {
                f.at = [f.at[0] + d.x, f.at[1] + d.y];
                set_in.push((f.id, d));
            }
        }
    }
}

fn run_wall_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = named(s, p)?;
    let before = s.doc()?.arch.clone();
    let edit = Edit::parse(&before, p)?;
    change_walls(s, None, |m| {
        // A wall that goes to a type of the drawing's own keeps the face the type names, as when the type changes.
        let mut ruled = Vec::new();
        for id in &ids {
            let Some(w) = before.wall(*id) else { continue };
            let new = edit.apply(&before, w)?;
            if before.wall_ruler(&new).is_some() {
                ruled.push(*id);
            } else {
                push_out(m, w, (new.thickness - w.thickness) / 2.0);
            }
            if is_glass_type(&new.wall_type) && !m.types.iter().any(|t| is_glass_type(&t.name)) {
                m.types.push(cadcraft_doc::arch::glass_wall_type());
            }
            if let Some(slot) = m.walls.iter_mut().find(|x| x.id == *id) {
                *slot = new;
            }
        }
        if !ruled.is_empty() {
            follow_types(CMD, m, &before, &ruled)?;
        }
        for o in m.openings.iter().filter(|o| ids.contains(&o.host) && !ruled.contains(&o.host)) {
            if let (Err(why), Ok(())) = (fits(m, o), fits(&before, o)) {
                return Err(bad(CMD, format!("o{} would no longer fit {}: {why}", o.id.0, wall_label(o.host))));
            }
        }
        Ok(())
    })?;
    let m = &s.doc()?.arch;
    let rows = ids.iter().filter_map(|id| m.wall(*id)).map(|w| {
        json!({
            "id": wall_label(w.id), "thickness": w.thickness, "height": w.height, "type": w.wall_type, "exterior": w.exterior,
            "toCeiling": w.to_ceiling, "topLevel": w.top_level,
        })
    });
    Ok(json!({ "walls": rows.collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    /// A 10 by 8 house: walls w0-w3, w4 across it with a door, two rooms, a base cabinet on w4 and a roof.
    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "level": 0 }));
        run(&mut s, "wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1 }));
        run(&mut s, "door", json!({ "wall": "w4", "offset": 4.0, "width": 0.9, "height": 2.1 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "room.edit", json!({ "id": "r0", "name": "Study" }));
        run(&mut s, "roofauto", json!({}));
        s
    }

    #[test]
    fn thickness_changes_the_bands_the_rooms_and_what_stands_on_the_wall_in_one_undo_step() {
        let mut s = house();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [5.05, 2.0], "rotation": 270, "width": 0.6 }));
        let was = arch(&s);
        let r = run(&mut s, "wall.edit", json!({ "id": "w4", "thickness": 0.3 }));
        assert_eq!(r["walls"][0]["thickness"], json!(0.3));
        let now = arch(&s);
        assert!((now.walls[4].layers.iter().map(|l| l.1).sum::<f64>() - 0.3).abs() < 1e-9);
        assert_eq!((now.walls[4].start, now.walls[4].end), (was.walls[4].start, was.walls[4].end));
        for (a, b) in now.rooms.iter().zip(&was.rooms) {
            assert!((b.interior_area - a.interior_area - 0.1 * 7.8).abs() < 1e-6, "{}: {} was {}", a.name, a.interior_area, b.interior_area);
        }
        assert_eq!(now.rooms[0].name, "Study");
        assert!((now.cabinets[0].position.x - 5.15).abs() < 1e-9, "the cabinet stays on the wall's face: {:?}", now.cabinets[0].position);
        assert_eq!(now.roofs, was.roofs, "an inside wall carries no roof");
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s), was);
    }

    #[test]
    fn a_type_brings_its_thickness_and_a_given_thickness_wins() {
        let mut s = house();
        let get = |s: &Session| {
            let w = arch(s).walls[4].clone();
            (w.wall_type.to_lowercase(), w.exterior, w.thickness, w.layers[0].0.clone())
        };
        run(&mut s, "wall.edit", json!({ "id": "w4", "type": "exterior" }));
        assert_eq!(get(&s), ("exterior".into(), true, 0.2, "siding".into()));
        run(&mut s, "wall.edit", json!({ "id": "w4", "type": "interior", "thickness": 0.15 }));
        assert_eq!(get(&s), ("interior".into(), false, 0.15, "drywall".into()));
        run(&mut s, "wall.edit", json!({ "id": "w4", "type": "interior" }));
        assert_eq!(get(&s).2, 0.15, "the type it has already changes nothing");
        run(&mut s, "wall.edit", json!({ "id": "w4", "exterior": true }));
        assert_eq!(get(&s), ("exterior".into(), true, 0.15, "siding".into()));
        run(&mut s, "wall.edit", json!({ "id": "w4", "type": "glass", "thickness": 0.02 }));
        assert_eq!(get(&s).3, "glass");
        assert!(arch(&s).walls[4].is_glass());
        assert_eq!(arch(&s).validate(), Vec::<String>::new());
    }

    #[test]
    fn a_height_ends_a_span_and_a_span_sets_the_height() {
        let mut s = house();
        run(&mut s, "level", json!({ "above": 0 }));
        let w = |s: &Session| arch(s).walls[0].clone();
        run(&mut s, "wall.edit", json!({ "id": "w0", "topLevel": 1 }));
        let top = arch(&s).levels[1].clone();
        assert_eq!((w(&s).top_level, w(&s).height), (Some(1), top.elevation + top.ceiling_height));
        run(&mut s, "wall.edit", json!({ "id": "w0", "height": 1.2 }));
        assert_eq!((w(&s).top_level, w(&s).height, w(&s).to_ceiling), (None, 1.2, false));
        run(&mut s, "wall.edit", json!({ "id": "w0", "toCeiling": true }));
        assert!(w(&s).to_ceiling);
        run(&mut s, "wall.edit", json!({ "id": "w0", "topLevel": 1 }));
        run(&mut s, "wall.edit", json!({ "id": "w0", "topLevel": null }));
        assert_eq!(w(&s).top_level, None);
    }

    #[test]
    fn the_automatic_roof_follows_an_outside_wall() {
        let mut s = house();
        let was = arch(&s);
        run(&mut s, "wall.edit", json!({ "ids": ["w0", "w1", "w2", "w3"], "thickness": 0.4 }));
        let now = arch(&s);
        assert!(now.walls[..4].iter().all(|w| w.thickness == 0.4));
        let area = |m: &ArchModel| m.roofs[0].planes.iter().map(|p| p.projected_area).sum::<f64>();
        assert!(area(&now) > area(&was) + 1.0, "{} then {}", area(&was), area(&now));
    }

    #[test]
    fn the_selected_walls_are_the_ones_edited() {
        let mut s = house();
        run(&mut s, "select", json!({ "handles": [cadcraft_doc::arch_handle(ArchId(0)).hex(), cadcraft_doc::arch_handle(ArchId(2)).hex()] }));
        run(&mut s, "wall.edit", json!({ "height": 3.5 }));
        assert_eq!(arch(&s).walls.iter().map(|w| w.height == 3.5).collect::<Vec<_>>(), [true, false, true, false, false]);
    }

    #[test]
    fn a_refused_edit_changes_nothing() {
        let mut s = house();
        run(&mut s, "wall.split", json!({ "id": "w1", "height": 1.0 }));
        run(&mut s, "wall", json!({ "points": [[20, 0], [21, 0]], "arc": { "through": [20.5, 0.4] }, "thickness": 0.1 }));
        let was = arch(&s);
        for (p, why) in [
            (json!({ "id": "w4", "height": 1.5 }), "o0"),
            (json!({ "id": "w4", "thickness": 0 }), "thickness"),
            (json!({ "id": "w4", "thickness": "thick" }), "thickness"),
            (json!({ "id": "w4", "height": -2 }), "height"),
            (json!({ "id": "w4", "type": "cheese" }), "cheese"),
            (json!({ "id": "w4", "exterior": 3 }), "exterior"),
            (json!({ "id": "w4", "topLevel": 0 }), "topLevel"),
            (json!({ "id": "w4", "topLevel": "Attic" }), "Attic"),
            (json!({ "id": "w4" }), "give what to change"),
            (json!({ "id": "w99", "height": 2 }), "w99"),
            (json!({ "id": "w1", "height": 1.05 }), "split"),
            (json!({ "id": "w5", "thickness": 2.0 }), "too tight"),
            (json!({ "ids": ["w0", "w4"], "height": 1.5 }), "o0"),
            (json!({ "height": 3 }), "select a wall"),
        ] {
            let e = s.execute("wall.edit", &p).expect_err("refused").to_string();
            assert!(e.contains(why), "{p}: {e}");
            assert_eq!(arch(&s), was, "{p}");
        }
        s.doc_mut().unwrap().layers.iter_mut().filter(|l| l.name == "A-WALL").for_each(|l| l.locked = true);
        assert!(s.execute("wall.edit", &json!({ "id": "w4", "height": 3 })).expect_err("locked").to_string().contains("locked"));
    }

    #[test]
    fn dragging_a_wall_takes_its_rooms_and_roof_along() {
        let mut s = house();
        let was = arch(&s);
        run(&mut s, "arch.wall.move", json!({ "id": "w4", "distance": 1.0 }));
        let now = arch(&s);
        let mut change: Vec<f64> = now.rooms.iter().zip(&was.rooms).map(|(a, b)| a.interior_area - b.interior_area).collect();
        change.sort_by(f64::total_cmp);
        assert!((change[0] + 7.8).abs() < 1e-6 && (change[1] - 7.8).abs() < 1e-6, "{change:?}");
        run(&mut s, "arch.wall.move", json!({ "id": "w1", "distance": 1.0 }));
        let area = |m: &ArchModel| m.roofs[0].planes.iter().map(|p| p.projected_area).sum::<f64>();
        assert!((area(&arch(&s)) - area(&was)).abs() > 5.0, "the roof stayed");
        assert_eq!(arch(&s).rooms[0].name, "Study");
    }

    #[test]
    fn what_is_set_in_a_cabinet_or_hung_on_the_wall_goes_with_its_face() {
        let mut s = house();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [5.05, 2.0], "rotation": 270, "width": 0.6 }));
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [5.05, 3.4], "rotation": 270, "width": 0.6 }));
        let mut put = |host: FurnishingHost, x: f64| {
            let f = cadcraft_doc::arch::Furnishing { symbol: "sym".into(), name: "Set in".into(), host, at: [x, 2.0], ..Default::default() };
            s.doc_mut().unwrap().arch.push_furnishing(f)
        };
        // The faucet is stored before its sink.
        let faucet = put(FurnishingHost::Sink { furnishing: ArchId(1) }, 5.2);
        let sink = put(FurnishingHost::Cabinet { cabinet: ArchId(0) }, 5.3);
        let washer = put(FurnishingHost::Gap { left: ArchId(0), right: ArchId(1) }, 5.35);
        let picture = put(FurnishingHost::Wall { wall: ArchId(4) }, 4.94);
        let other = put(FurnishingHost::Wall { wall: ArchId(0) }, 5.1);
        run(&mut s, "wall.edit", json!({ "id": "w4", "thickness": 0.3 }));
        let m = arch(&s);
        for (id, x) in [(faucet, 5.3), (sink, 5.4), (washer, 5.45), (picture, 4.84), (other, 5.1)] {
            assert!((m.furnishing(id).unwrap().at[0] - x).abs() < 1e-9, "{id:?} at {:?}, not {x}", m.furnishing(id).unwrap().at);
        }
    }

    #[test]
    fn to_ceiling_takes_the_top_level_off() {
        let mut s = house();
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "wall.edit", json!({ "id": "w0", "topLevel": 1 }));
        run(&mut s, "wall.edit", json!({ "id": "w0", "toCeiling": true }));
        assert_eq!((arch(&s).walls[0].top_level, arch(&s).walls[0].to_ceiling), (None, true));
        let e = s.execute("wall.edit", &json!({ "id": "w0", "toCeiling": true, "topLevel": 1 })).expect_err("both").to_string();
        assert!(e.contains("toCeiling"), "{e}");
    }
}
