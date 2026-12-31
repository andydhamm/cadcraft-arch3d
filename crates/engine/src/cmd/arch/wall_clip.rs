//! Walls on the clipboard: with their doors, windows, niches and outlets, the types they have and the materials those show.
//! A paste brings a type that the drawing hasn't got; a type of the same name that is another one gets a new name.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cadcraft_doc::arch::{
    ArchId, ArchModel, MAX_ELECTRICAL, MAX_OPENINGS, MAX_TYPE_NAME, MAX_WALL_TYPES, MAX_WALLS, WallType, arch_object, object_handle,
};
use cadcraft_doc::{Drawing, EntityKind, Handle, Line};
use cadcraft_geom::{Mat3, Vec2};

use super::wall::MIN_INSIDE_RADIUS;
use super::wall_edit::change_walls;
use crate::cmd::bad;
use crate::{Result, Session};

/// The most segments one face of a curved wall is previewed with.
const PREVIEW_STEPS: u32 = 24;

/// The walls among the objects `hs`, each once.
pub(crate) fn walls_of(d: &Drawing, hs: &[Handle]) -> Vec<ArchId> {
    let mut seen = HashSet::new();
    let walls = hs.iter().filter_map(|h| arch_object(*h)).filter(|o| o.kind == "wall").map(|o| o.id);
    walls.filter(|id| d.arch.wall(*id).is_some() && seen.insert(*id)).collect()
}

/// The part of `m` that goes along with the walls `ids`.
pub(crate) fn part_of(m: &ArchModel, ids: &[ArchId]) -> ArchModel {
    let mut out = ArchModel { levels: m.levels.clone(), ..Default::default() };
    if ids.is_empty() {
        return out;
    }
    let held: HashSet<ArchId> = ids.iter().copied().collect();
    out.walls = m.walls.iter().filter(|w| held.contains(&w.id)).cloned().collect();
    out.openings = m.openings.iter().filter(|o| held.contains(&o.host)).cloned().collect();
    out.electrical = m.electrical.iter().filter(|e| held.contains(&e.wall)).cloned().collect();
    let own = |kind, id: ArchId| ((kind, id), id);
    let kept = out.walls.iter().map(|w| own("wall", w.id)).chain(out.openings.iter().map(|o| own("opening", o.id)));
    let kept_map: std::collections::HashMap<_, _> = kept.clone().collect();
    out.statuses = m.status_of_copies(&kept_map).into_iter().collect();
    out.paints = m.paint_of_copies(&kept.chain(out.electrical.iter().map(|e| own("electrical", e.id))).collect()).into_iter().collect();
    // Types, and those below them: a type below has none below itself.
    let mut names: Vec<&str> = Vec::new();
    for w in &out.walls {
        names.push(&w.wall_type);
        names.extend(w.split.iter().map(|s| s.upper.as_str()));
    }
    let below: Vec<&str> = names.iter().filter_map(|n| m.wall_type(n)?.below.as_ref()).map(|b| b.wall_type.as_str()).collect();
    names.extend(below);
    out.types = m.types.iter().filter(|t| names.iter().any(|n| n.trim().eq_ignore_ascii_case(t.name.trim()))).cloned().collect();
    for id in out.shown_materials() {
        carry_material(m, &mut out, &id);
    }
    out
}

/// Put the material `id` of `from`, with its pictures, into `to`, where that has none of this id.
fn carry_material(from: &ArchModel, to: &mut ArchModel, id: &str) {
    let Some(spec) = from.materials.get(id).filter(|_| !to.materials.contains_key(id)) else { return };
    let maps = &spec.maps;
    let named = [&spec.texture, &maps.normal_map, &maps.roughness_map, &maps.metalness_map, &maps.occlusion_map, &maps.height_map];
    let own = [id.to_string(), format!("{id}:normal")];
    for key in named.into_iter().flatten().chain(&own) {
        if let (Some(img), false) = (from.images.get(key), to.images.contains_key(key)) {
            to.images.insert(key.clone(), img.clone());
        }
        if let (Some(file), false) = (from.image_files.get(key), to.image_files.contains_key(key)) {
            to.image_files.insert(key.clone(), file.clone());
        }
    }
    to.materials.insert(id.to_string(), spec.clone());
}

/// The lower left corner of the lines of the walls of `part`.
pub(crate) fn corner(part: &ArchModel) -> Option<Vec2> {
    part.walls.iter().flat_map(|w| [w.start, w.end]).reduce(|a, b| Vec2::new(a.x.min(b.x), a.y.min(b.y)))
}

/// The faces of the walls of `part`, moved by `m`: what a paste shows at the pointer.
pub(crate) fn preview(part: &ArchModel, m: &Mat3) -> Vec<EntityKind> {
    let mut out = Vec::new();
    for w in &part.walls {
        let Some(path) = w.path() else { continue };
        let steps = if path.is_curved() { PREVIEW_STEPS } else { 1 };
        for side in [0.5, -0.5] {
            let at = |i: u32| {
                let (p, dir) = path.at(w.length() * f64::from(i) / f64::from(steps));
                m.apply(p + dir.perp() * (w.thickness * side))
            };
            out.extend((0..steps).map(|i| EntityKind::Line(Line { a: at(i).to3(0.0), b: at(i + 1).to3(0.0) })));
        }
    }
    out
}

/// Paste the walls of `part` moved by `by`: the lowest storey copied comes on the current one, the others over it. The
/// handles of the new walls.
pub(crate) fn paste(s: &mut Session, part: &ArchModel, by: Vec2) -> Result<Vec<Handle>> {
    if part.walls.is_empty() {
        return Ok(Vec::new());
    }
    let made = change_walls(s, None, |m| put(m, part, by))?;
    let d = s.doc_mut()?;
    d.touch_arch();
    Ok(made.into_iter().filter_map(|id| object_handle("wall", id)).collect())
}

fn put(m: &mut ArchModel, part: &ArchModel, by: Vec2) -> Result<Vec<ArchId>> {
    let no = |why: String| bad("pasteclip", why);
    for (what, n, max) in [
        ("walls", m.walls.len() + part.walls.len(), MAX_WALLS),
        ("openings", m.openings.len() + part.openings.len(), MAX_OPENINGS),
        ("electrical devices", m.electrical.len() + part.electrical.len(), MAX_ELECTRICAL),
    ] {
        if n > max {
            return Err(no(format!("at most {max} {what} are allowed")));
        }
    }
    let storeys = storeys(m, part).map_err(no)?;
    let names = adopt_types(m, part).map_err(no)?;
    for id in part.materials.keys() {
        carry_material(part, m, id);
    }
    let level = |i: u32| storeys.get(&i).copied().unwrap_or(i);
    let type_now = |n: &str| names.get(&key(n)).cloned();
    let mut walls: HashMap<ArchId, ArchId> = HashMap::new();
    let mut made = Vec::new();
    for w in &part.walls {
        let mut new = w.clone();
        new.start = w.start + by;
        new.end = w.end + by;
        if let Some(c) = new.curve.as_mut() {
            c.center = [c.center[0] + by.x, c.center[1] + by.y];
        }
        new.base_level = level(w.base_level);
        new.top_level = w.top_level.map(level);
        new.wall_type = type_now(&w.wall_type).unwrap_or(new.wall_type);
        if let Some(s) = new.split.as_mut() {
            s.upper = type_now(&s.upper).unwrap_or_else(|| s.upper.clone());
        }
        // Where the drawing's own type of this name rules, it does so here too.
        m.follow_type(&mut new);
        if let Some(s) = new.split.as_ref().filter(|s| new.height < s.height + 0.1) {
            let (high, name, split) = (new.height, &new.wall_type, s.height);
            return Err(no(format!("a copied wall is {high:.3} m high, and here `{name}` has another type below it up to {split:.3} m")));
        }
        if new.curve.is_some_and(|c| c.placed(new.start, new.end).min_radius() < new.thickness / 2.0 + MIN_INSIDE_RADIUS) {
            return Err(no(format!("the curve of a copied wall is too tight for `{}`, {:.3} m thick here", new.wall_type, new.thickness)));
        }
        let id = m.push_wall(new);
        walls.insert(w.id, id);
        made.push(id);
    }
    let mut openings: HashMap<ArchId, ArchId> = HashMap::new();
    for o in &part.openings {
        let Some(host) = walls.get(&o.host) else { continue };
        let mut new = o.clone();
        (new.host, new.mull_group) = (*host, None);
        openings.insert(o.id, m.push_opening(new));
    }
    for o in &part.openings {
        let (Some(id), Some(group)) = (openings.get(&o.id), o.mull_group.and_then(|g| openings.get(&g))) else { continue };
        m.openings.iter_mut().filter(|x| x.id == *id).for_each(|x| x.mull_group = Some(*group));
    }
    for (_, id) in &walls {
        if let Some(f) = m.walls.iter_mut().find(|w| w.id == *id).and_then(|w| w.framing.as_mut()) {
            // A paste moves a wall rigidly, so its changes by hand keep their distances from the start;
            // only an opening they name becomes the paste's own.
            for edit in &mut f.edits {
                cadcraft_doc::arch::frame_edits::each_place_mut(edit, |p| {
                    if let cadcraft_doc::arch::frame_edits::EditPlace::Opening { opening, .. } = p {
                        if let Some(new) = openings.get(opening) {
                            *opening = *new;
                        }
                    }
                });
            }
        }
    }
    let mut now = HashMap::new();
    for e in &part.electrical {
        let Some(wall) = walls.get(&e.wall) else { continue };
        let mut new = e.clone();
        (new.wall, new.level) = (*wall, level(e.level));
        now.insert(("electrical", e.id), m.push_electrical(new));
    }
    now.extend(walls.iter().map(|(was, id)| (("wall", *was), *id)).chain(openings.iter().map(|(was, id)| (("opening", *was), *id))));
    m.paints.extend(part.paint_of_copies(&now));
    m.statuses.extend(part.status_of_copies(&now));
    Ok(made)
}

/// Which storey of `m` each storey of `part` becomes.
fn storeys(m: &ArchModel, part: &ArchModel) -> std::result::Result<BTreeMap<u32, u32>, String> {
    let ordered = |m: &ArchModel| {
        let mut all: Vec<(f64, u32)> = m.levels.iter().map(|l| (l.elevation, l.index)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        all.into_iter().map(|(_, i)| i).collect::<Vec<u32>>()
    };
    let used: BTreeSet<u32> = part.walls.iter().flat_map(|w| [Some(w.base_level), w.top_level]).flatten().collect();
    let theirs = ordered(part);
    let place = |i: u32| theirs.iter().position(|t| *t == i).unwrap_or(0);
    let lowest = part.walls.iter().map(|w| place(w.base_level)).min().unwrap_or(0);
    let here = m.plan_level.unwrap_or(0);
    let ours = ordered(m);
    let first = ours.iter().position(|t| *t == here);
    let mut out = BTreeMap::new();
    for i in used {
        let up = place(i).saturating_sub(lowest);
        let to = match first {
            _ if up == 0 => Some(here),
            Some(first) => ours.get(first + up).copied(),
            None => None,
        };
        let why =
            || format!("the copied walls reach {up} storeys up, and there are fewer over the current one: add a level, or make a lower one current");
        out.insert(i, to.ok_or_else(why)?);
    }
    Ok(out)
}

fn key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

/// Bring the types of `part` into `m`; what each is called there.
pub(super) fn adopt_types(m: &mut ArchModel, part: &ArchModel) -> std::result::Result<BTreeMap<String, String>, String> {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    // What lies below another comes first.
    let (first, then): (Vec<&WallType>, Vec<&WallType>) = part.types.iter().partition(|t| t.below.is_none());
    for t in first.into_iter().chain(then) {
        let mut new = t.clone();
        if let Some(b) = new.below.as_mut() {
            b.wall_type = names.get(&key(&b.wall_type)).cloned().unwrap_or_else(|| b.wall_type.clone());
        }
        let kept = new.clone();
        let same = |has: &WallType| (WallType { name: has.name.clone(), ..kept.clone() }) == *has;
        // Room for the number in the longest name.
        let stem: String = t.name.chars().take(MAX_TYPE_NAME - 8).collect();
        let numbered = || (2..=MAX_WALL_TYPES + 2).map(|n| format!("{stem} ({n})"));
        let name = match m.wall_type(&t.name) {
            // The same type, or one that says nothing of its walls: they take the drawing's own.
            Some(has) if !t.rules || same(has) => has.name.clone(),
            has => {
                if has.is_some() {
                    // It may have come before, under a number.
                    if let Some(came) = numbered().map_while(|n| m.wall_type(&n)).find(|has| same(has)) {
                        names.insert(key(&t.name), came.name.clone());
                        continue;
                    }
                    let free = numbered().find(|n| m.wall_type(n).is_none());
                    new.name = free.unwrap_or(new.name);
                }
                if m.types.len() >= MAX_WALL_TYPES {
                    return Err(format!("the drawing has {MAX_WALL_TYPES} wall types: no more fit"));
                }
                if new.rules {
                    m.check_type(&new)?;
                }
                m.types.push(new.clone());
                new.name
            }
        };
        names.insert(key(&t.name), name);
    }
    Ok(names)
}

#[cfg(test)]
mod tests;
