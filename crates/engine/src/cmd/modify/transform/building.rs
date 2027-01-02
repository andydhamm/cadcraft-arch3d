//! MOVE, COPY, ROTATE and MIRROR of the objects of a building: walls, openings, rooms, roofs, stairs,
//! cabinets and the rest of the arch data. Posts, beams and furnishings have their own.

use std::collections::HashSet;

use cadcraft_arch::opening::{check_height, validate_niche_depth, validate_placement};
use cadcraft_arch::room_follow::{bounding_walls, fills_a_face};
use cadcraft_doc::arch as limits;
use cadcraft_doc::arch::transform::{ObjectId, Placed, Placing};
use cadcraft_doc::arch::{ArchId, ArchModel, Dormer, FurnishingHost, OpeningKind, Roof, RoomType, arch_object, object_handle};
use cadcraft_doc::{Handle, Wall};
use cadcraft_geom::{Mat3, Vec2};

use crate::cmd::arch::delete::{on_locked_layer, outside_walls};
use crate::cmd::arch::wall_edit::change_walls;
use crate::cmd::bad;
use crate::{Result, Session};

/// How far beside a wall's centre line a moved door, window or device may land and still go on that
/// wall, beyond half the wall's thickness, in metres.
const REACH: f64 = 0.3;
/// The same for the wall it was on already.
const HOST_REACH: f64 = 1.0;

/// What a transform of a selection does with the building objects in it.
#[derive(Clone, Debug, Default)]
pub(super) struct Plan {
    /// Objects that go as they are.
    whole: Vec<ObjectId>,
    /// Openings and devices without their wall: they slide along it, or go to another one.
    sliding: Vec<ObjectId>,
    /// Objects that only follow something else, which is not going with them, with the reason.
    left: Vec<(ObjectId, String)>,
}

impl Plan {
    pub(super) fn of(s: &Session, hs: &[Handle], copy: bool) -> Result<Plan> {
        let d = s.doc()?;
        let mut seen = HashSet::new();
        let objs: Vec<ObjectId> = hs
            .iter()
            .filter_map(|h| arch_object(*h))
            .filter(|o| !matches!(o.kind, "post" | "beam" | "furnishing"))
            .map(|o| (o.kind, o.id))
            .filter(|(kind, id)| d.arch.object_layer(kind, *id).is_some() && (copy || !on_locked_layer(d, kind, *id)) && seen.insert((*kind, *id)))
            .collect();
        let mut plan = Plan::default();
        for o in &objs {
            match place_of(&d.arch, &objs, *o, copy) {
                Go::Whole => plan.whole.push(*o),
                Go::Slide => plan.sliding.push(*o),
                Go::Along => {}
                Go::Stay(reason) => plan.left.push((*o, reason)),
            }
        }
        Ok(plan)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.sliding.is_empty()
    }

    /// Whether the selection itself named `o` (and not something on it).
    pub(super) fn names(&self, o: ObjectId) -> bool {
        self.whole.contains(&o) || self.sliding.contains(&o)
    }

    /// The furnishings that go with the objects: those set in, on or against them.
    pub(super) fn furnishings(&self, s: &Session) -> Result<Vec<ArchId>> {
        Ok(s.doc()?.arch.furnishings_on(&self.whole))
    }

    /// The handles and reasons of the objects left out.
    pub(super) fn left_out(&self) -> impl Iterator<Item = (Handle, String)> + '_ {
        self.left.iter().filter_map(|((kind, id), why)| object_handle(kind, *id).map(|h| (h, why.clone())))
    }
}

enum Go {
    Whole,
    Slide,
    /// With another object of the selection.
    Along,
    Stay(String),
}

fn place_of(m: &ArchModel, objs: &[ObjectId], (kind, id): ObjectId, copy: bool) -> Go {
    let has = |kind: &'static str, id: ArchId| objs.contains(&(kind, id));
    let label = |kind: &'static str, id: ArchId| object_handle(kind, id).and_then(arch_object).map_or_else(|| format!("{kind} {id}"), |o| o.label);
    let with = |kind, id| if has(kind, id) { Go::Along } else { Go::Stay(format!("it belongs to {}", label(kind, id))) };
    match kind {
        "opening" | "electrical" => {
            let on = if kind == "opening" { m.opening(id).map(|o| o.host) } else { m.electrical.iter().find(|e| e.id == id).map(|e| e.wall) };
            if on.is_some_and(|w| has("wall", w)) { Go::Along } else { Go::Slide }
        }
        "room" => {
            let Some(room) = m.room(id) else { return Go::Stay("it is not in the model".into()) };
            if let Some(stair) = m.stairs.iter().find(|s| s.well_room == Some(id)) {
                return with("stair", stair.id);
            }
            // Walls carry the rooms between them; a copy of the walls has no rooms yet.
            if copy || room.room_type == RoomType::OpenBelow || !fills_a_face(m, room) {
                return Go::Whole;
            }
            if bounding_walls(m, room).iter().all(|w| has("wall", *w)) { Go::Along } else { Go::Stay("its walls carry it: move them".into()) }
        }
        "roof" => {
            let Some(roof) = m.roofs.iter().find(|r| r.id == id) else { return Go::Stay("it is not in the model".into()) };
            // An automatic roof goes with the walls it stands on.
            let outline = if roof.manual || roof.hand_edited { HashSet::new() } else { under_roof(m, roof.level, copy) };
            let going = outline.iter().filter(|w| has("wall", **w)).count();
            if roof.manual || roof.hand_edited {
                // A manual or hand-edited roof is copied when it or all its walls are selected.
                if going == 0 || (copy && going == outline.len()) { Go::Whole } else { Go::Along }
            } else if copy {
                // An automatic roof is copied only when all its walls go with it.
                if going == outline.len() { Go::Whole } else { Go::Stay("it follows the walls under it: copy them with it".into()) }
            } else if going == 0 {
                Go::Whole
            } else {
                Go::Along
            }
        }
        "railing" => match m.railings.iter().find(|r| r.id == id).and_then(|r| m.railing_host(r)) {
            Some((kind, host)) => with(kind, host),
            None => Go::Whole,
        },
        "tray" if copy => m.tray(id).map_or(Go::Stay("it is not in the model".into()), |t| with("room", t.room)),
        "tray" => match m.tray(id) {
            Some(t) if has("room", t.room) => match place_of(m, objs, ("room", t.room), copy) {
                Go::Stay(why) => Go::Stay(why),
                _ => Go::Along,
            },
            Some(t) if t.polygon.is_empty() => Go::Stay("it has no outline".into()),
            Some(t) => Go::Stay(format!("it belongs to {}", label("room", t.room))),
            _ => Go::Whole,
        },
        // A soffit without an outline of its own is the space over its cabinets.
        "soffit" => match m.soffits.iter().find(|s| s.id == id) {
            Some(s) if s.polygon.is_empty() && !s.over.iter().all(|c| has("cabinet", *c)) => Go::Stay("it follows the cabinets under it".into()),
            _ => Go::Whole,
        },
        "backsplash" | "connection" | "foundation" | "terrain" | "terrain.modifier" => Go::Stay("it follows the walls or the ground".into()),
        "view" if copy => Go::Stay("a view is drawn once: make another".into()),
        _ => Go::Whole,
    }
}

/// Transform (or copy) the objects of `plan` by `m`, as one change of the model; what each became.
pub(super) fn apply(s: &mut Session, plan: &Plan, m: &Mat3, copy: bool) -> Result<Placed> {
    let by = Placing::new(m).ok_or_else(|| bad("move", "building parts keep their size: change it with the part's own edit command"))?;
    let walls: Vec<ArchId> = plan.whole.iter().filter(|(kind, _)| *kind == "wall").map(|(_, id)| *id).collect();
    let moved = (!copy && !walls.is_empty()).then_some((walls.as_slice(), m));
    change_walls(s, moved, |model| {
        let (mut along, roofs) = if copy { Default::default() } else { goes_with_walls(model, &walls) };
        // A roof takes the dormers in it, and a building those on it.
        let going = |r: &Roof| roofs.contains(&r.id) || plan.names(("roof", r.id));
        let in_going = |d: &&Dormer| {
            let over = |r: &Roof| r.level == d.level && r.planes.iter().any(|p| cadcraft_geom::point_in_polygon(&p.ring, d.at));
            model.roofs.iter().any(|r| going(r) && over(r))
        };
        let mut on_top: Vec<ArchId> = model.dormers.iter().filter(in_going).map(|d| d.id).collect();
        if !copy {
            on_top.extend(cadcraft_arch::dormer::on_buildings(model, &walls));
        }
        on_top.sort_unstable();
        on_top.dedup();
        along.extend(on_top.into_iter().map(|id| ("dormer", id)).filter(|o| !plan.names(*o)));
        let objs: Vec<ObjectId> = plan.whole.iter().chain(&along).copied().collect();
        let stood: Vec<ArchId> = cadcraft_arch::dormer::standing_in(model).iter().map(|b| b.id).collect();
        // A room between walls that all go is made again there: its beams and joists turn with it.
        let whole = |r: &cadcraft_doc::arch::Room| {
            (r.ceiling_beams.is_some() || r.framing.is_some()) && bounding_walls(model, r).iter().all(|w| walls.contains(w))
        };
        let beamed: Vec<ArchId> =
            if copy { Vec::new() } else { model.rooms.iter().filter(|r| fills_a_face(model, r) && whole(r)).map(|r| r.id).collect() };
        let mut done = model.transform_objects(&objs, &by, copy);
        let turned = |d: f64| m.apply_vec(Vec2::from_angle(d.to_radians())).angle().to_degrees().rem_euclid(180.0);
        for r in model.rooms.iter_mut().filter(|r| beamed.contains(&r.id)) {
            if let Some(c) = r.ceiling_beams.as_mut() {
                c.direction = c.direction.map(turned);
            }
            if let Some(f) = r.framing.as_mut() {
                for way in [&mut f.joist_direction, &mut f.ceiling_joist_direction] {
                    *way = way.map(turned);
                }
            }
        }
        // Moved with all its walls, an automatic roof is still the automatic one.
        model.roofs.iter_mut().filter(|r| roofs.contains(&r.id)).for_each(|r| r.hand_edited = false);
        if copy {
            drop_spare_roofs(model, &mut done);
        }
        let slid = plan.sliding.iter().map(|o| Ok((*o, slide(model, *o, m, &by, copy)?))).collect::<Result<Vec<_>>>()?;
        for (_, (kind, id)) in &slid {
            if *kind == "opening" {
                settle(model, *id)?;
            }
        }
        // A corner pair that went with its walls stays at the corner.
        cadcraft_arch::corner::settle_corners(model);
        if copy {
            let now: std::collections::HashMap<_, _> = slid.iter().map(|(was, (_, now))| (*was, *now)).collect();
            model.copy_paint(&now);
            model.copy_status(&now);
        }
        done.made.extend(slid);
        within_limits(model)?;
        dormers_stand(model, plan, (&stood, &done), copy)?;
        Ok(done)
    })
}

/// Refuse a move or a copy that takes a dormer by itself to where it cannot stand, or onto one of those
/// that `stood` before.
fn dormers_stand(model: &ArchModel, plan: &Plan, (stood, done): (&[ArchId], &Placed), copy: bool) -> Result<()> {
    if plan.whole.iter().any(|(kind, _)| matches!(*kind, "wall" | "roof")) {
        return Ok(());
    }
    let now: Vec<ArchId> = done.made.iter().filter(|((kind, _), _)| *kind == "dormer").map(|(_, (_, id))| *id).collect();
    if now.is_empty() {
        return Ok(());
    }
    for (id, built) in cadcraft_arch::dormer::resolve(model) {
        if let (true, Err(e)) = (now.contains(&id) || stood.contains(&id), built) {
            return Err(bad(if copy { "copy" } else { "move" }, format!("{}: {e}", cadcraft_doc::arch::dormer_label(id))));
        }
    }
    Ok(())
}

/// The walls that the automatic roof of `level` goes with: those round the closed outlines, or without any all outside
/// walls. A copy of these is no house of its own.
fn under_roof(m: &ArchModel, level: u32, copy: bool) -> HashSet<ArchId> {
    let (standing, outline) = outside_walls(m, level);
    if outline.is_empty() && !copy { standing } else { outline }
}

/// What stands on `walls` and goes where they go: the drawn trays of the rooms between them, and the automatic
/// roofs whose whole outline they are. The roofs are also told by themselves.
fn goes_with_walls(m: &ArchModel, walls: &[ArchId]) -> (Vec<ObjectId>, Vec<ArchId>) {
    if walls.is_empty() {
        return Default::default();
    }
    let room_goes = |id: ArchId| {
        m.room(id).is_some_and(|r| {
            let round = bounding_walls(m, r);
            r.room_type != RoomType::OpenBelow && !round.is_empty() && round.iter().all(|w| walls.contains(w)) && fills_a_face(m, r)
        })
    };
    let trays = m.trays.iter().filter(|t| !t.polygon.is_empty() && room_goes(t.room)).map(|t| ("tray", t.id));
    let auto = m.roofs.iter().filter(|r| !r.manual && !r.hand_edited);
    let stands = |r: &&cadcraft_doc::arch::Roof| {
        let outline = under_roof(m, r.level, false);
        !outline.is_empty() && outline.iter().all(|w| walls.contains(w))
    };
    let roofs: Vec<ArchId> = auto.filter(stands).map(|r| r.id).collect();
    (trays.chain(roofs.iter().map(|id| ("roof", *id))).collect(), roofs)
}

/// Take out the copies of automatic roofs on levels whose roof is remade over every outline, copied walls too. With other
/// outside walls on the level the copy stays over its house until a change of the walls makes one roof of both.
fn drop_spare_roofs(m: &mut ArchModel, done: &mut Placed) {
    let enclosed = |level: u32| {
        let (standing, outline) = outside_walls(m, level);
        standing.is_subset(&outline)
    };
    let remade = |m: &ArchModel, id: ArchId| m.roofs.iter().find(|r| r.id == id && !r.manual && !r.hand_edited).is_some_and(|r| enclosed(r.level));
    let pairs = done.made.iter().filter(|((kind, was), _)| *kind == "roof" && remade(m, *was));
    let pairs: Vec<(ArchId, ArchId)> = pairs.map(|((_, was), (_, now))| (*was, *now)).collect();
    // What is set for single slopes of the copy goes on in the one roof over both.
    for (was, now) in &pairs {
        let own = m.roofs.iter().find(|r| r.id == *now).and_then(|r| r.framing.as_ref()).map_or_else(Vec::new, |f| f.planes.clone());
        if let Some(f) = m.roofs.iter_mut().find(|r| r.id == *was).and_then(|r| r.framing.as_mut()) {
            f.planes.extend(own);
        }
    }
    let spare: Vec<ArchId> = pairs.into_iter().map(|p| p.1).collect();
    m.roofs.retain(|r| !spare.contains(&r.id));
    done.made.retain(|(_, (kind, now))| *kind != "roof" || !spare.contains(now));
}

/// The wall on the level of `host` a point goes on, how far along it, and which way the wall runs
/// there: `host` when the point is still near it, else the nearest wall it lies on.
fn wall_under(model: &ArchModel, host: &Wall, p: Vec2) -> Option<(ArchId, f64, Vec2)> {
    let on = |w: &Wall, reach: f64| {
        let path = w.path()?;
        let (u, _) = path.project(p);
        let (q, dir) = path.at(u);
        (q.dist(p) <= reach).then_some((q.dist(p), w.id, u, dir))
    };
    let own = on(host, HOST_REACH);
    let others = model.walls.iter().filter(|w| w.id != host.id && !w.divider && w.base_level == host.base_level);
    let nearest = others.filter_map(|w| on(w, w.thickness / 2.0 + REACH)).min_by(|a, b| a.0.total_cmp(&b.0));
    let best = match (own, nearest) {
        (Some(own), Some(other)) if other.0 + 1e-6 < own.0 && own.0 > host.thickness / 2.0 => other,
        (Some(own), _) => own,
        (None, other) => other?,
    };
    Some((best.1, best.2, best.3))
}

/// Move or copy an opening or a device to where `m` takes it on a wall.
fn slide(model: &mut ArchModel, (kind, id): ObjectId, m: &Mat3, by: &Placing, copy: bool) -> Result<ObjectId> {
    let label = object_handle(kind, id).and_then(arch_object).map_or_else(String::new, |o| o.label);
    let gone = || bad("move", format!("{label} has no wall"));
    let (host, offset) = match kind {
        "opening" => model.opening(id).map(|o| (o.host, o.offset)),
        _ => model.electrical.iter().find(|e| e.id == id).map(|e| (e.wall, e.offset)),
    }
    .ok_or_else(gone)?;
    let wall = model.wall(host).ok_or_else(gone)?;
    let (at, was) = wall.path().ok_or_else(gone)?.at(offset);
    let (to, u, now) =
        wall_under(model, wall, m.apply(at)).ok_or_else(|| bad("move", format!("{label} needs a wall: there is none where it would go")))?;
    if kind == "opening" {
        let mut o = model.opening(id).ok_or_else(gone)?.clone();
        if o.corner.is_some() && !copy {
            return Err(bad("move", format!("{} is joined at a corner: it stays at the corner (take it apart with opening.uncorner first)", label)));
        }
        (o.host, o.offset) = (to, u);
        by.opening(&mut o, was, now);
        if copy {
            o.mull_group = None;
            if let Some(corner) = o.corner.take() {
                // A copy of one window of a pair is an ordinary window: it keeps no
                // link, and a copy left where it stood pulls back to the least distance.
                if to == host && (u - offset).abs() < 1e-9 {
                    let len = model.wall(to).map_or(0.0, |w| w.length());
                    o.offset = match corner.end {
                        cadcraft_doc::arch::WallEnd::End => (len - 0.15 - o.rough_width / 2.0).clamp(0.0, len),
                        cadcraft_doc::arch::WallEnd::Start => (0.15 + o.rough_width / 2.0).clamp(0.0, len),
                    };
                }
            }
            return Ok((kind, model.push_opening(o)));
        }
        model.openings.iter_mut().filter(|x| x.id == id).for_each(|x| *x = o.clone());
    } else {
        let mut e = model.electrical.iter().find(|e| e.id == id).ok_or_else(gone)?.clone();
        (e.wall, e.offset, e.side) = (to, u, by.wall_side(e.side, was, now));
        if copy {
            return Ok((kind, model.push_electrical(e)));
        }
        model.electrical.iter_mut().filter(|x| x.id == id).for_each(|x| *x = e.clone());
    }
    Ok((kind, id))
}

/// Set opening `id` on its wall, or say why it does not fit there.
fn settle(model: &mut ArchModel, id: ArchId) -> Result<()> {
    let Some(o) = model.opening(id) else { return Ok(()) };
    if o.corner.is_some() {
        // A corner window's rough span runs to the mitre; its offset is settled by settle_corners.
        return Ok(());
    }
    let height = check_height(model, o);
    let offset = validate_placement(model, o.host, o.offset, o.width, o.sill, height, o.kind, &o.opening_type(), Some(id))
        .and_then(|at| if o.kind == OpeningKind::Niche { validate_niche_depth(model, o.host, o.depth).map(|()| at) } else { Ok(at) })
        .map_err(|e| bad("move", format!("o{} does not fit w{} there: {}", id.0, o.host.0, e.0)))?;
    model.openings.iter_mut().filter(|o| o.id == id).for_each(|o| o.offset = offset);
    Ok(())
}

/// Put furnishings back on what they were on, when that went with them. `moved` has each furnishing, the
/// one it became and what it was on.
pub(super) fn keep_hosts(m: &mut ArchModel, moved: &[(ArchId, ArchId, FurnishingHost)], placed: &Placed) {
    let became = |id: ArchId| moved.iter().find(|(was, ..)| *was == id).map(|(_, now, _)| *now);
    for (_, now, host) in moved {
        let host = match *host {
            FurnishingHost::None => None,
            FurnishingHost::Wall { wall } => placed.of("wall", wall).map(|wall| FurnishingHost::Wall { wall }),
            FurnishingHost::Cabinet { cabinet } => placed.of("cabinet", cabinet).map(|cabinet| FurnishingHost::Cabinet { cabinet }),
            FurnishingHost::Sink { furnishing } => became(furnishing).map(|furnishing| FurnishingHost::Sink { furnishing }),
            FurnishingHost::Gap { left, right } => {
                // The neighbours of a gap are cabinets.
                placed.of("cabinet", left).zip(placed.of("cabinet", right)).map(|(left, right)| FurnishingHost::Gap { left, right })
            }
        };
        if let Some(f) = host.and_then(|h| m.furnishing_mut(*now).map(|f| (f, h))) {
            f.0.host = f.1;
        }
    }
}

/// Refuse a copy that takes the drawing past a kind's limit.
fn within_limits(m: &ArchModel) -> Result<()> {
    let counts = [
        ("walls", m.walls.len(), limits::MAX_WALLS),
        ("openings", m.openings.len(), limits::MAX_OPENINGS),
        ("rooms", m.rooms.len(), limits::MAX_ROOMS),
        ("roofs", m.roofs.len(), limits::MAX_ROOFS),
        ("dormers", m.dormers.len(), limits::MAX_DORMERS),
        ("stairs", m.stairs.len(), limits::MAX_STAIRS),
        ("railings", m.railings.len(), limits::MAX_RAILINGS),
        ("cabinets", m.cabinets.len(), limits::MAX_CABINETS),
        ("fixtures", m.fixtures.len(), limits::MAX_FIXTURES),
        ("countertops", m.countertops.len(), limits::MAX_COUNTERTOPS),
        ("backsplashes", m.backsplashes.len(), limits::MAX_BACKSPLASHES),
        ("soffits", m.soffits.len(), limits::MAX_SOFFITS),
        ("trays", m.trays.len(), limits::MAX_TRAYS),
        ("light fixtures", m.lights.len(), limits::MAX_LIGHT_FIXTURES),
        ("electrical devices", m.electrical.len(), limits::MAX_ELECTRICAL),
        ("plants", m.plants.len(), limits::MAX_PLANTS),
        ("molding lines", m.molding_lines.len(), limits::MAX_MOLDING_LINES),
    ];
    match counts.iter().find(|(_, n, max)| n > max) {
        Some((what, _, max)) => Err(bad("copy", format!("at most {max} {what} are allowed"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use cadcraft_arch::casework_symbol::{cabinet_symbol_in, fixture_symbol};
    use cadcraft_arch::{symbol::opening_symbol, wall::wall_layer_polygons};
    use serde_json::{Value, json};

    use super::*;

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    fn handle(kind: &str, id: u32) -> String {
        object_handle(kind, ArchId(id)).unwrap().hex()
    }

    fn all(m: &ArchModel) -> Vec<String> {
        let kinds: [(&str, Vec<ArchId>); 14] = [
            ("wall", m.walls.iter().map(|x| x.id).collect()),
            ("opening", m.openings.iter().map(|x| x.id).collect()),
            ("room", m.rooms.iter().map(|x| x.id).collect()),
            ("roof", m.roofs.iter().map(|x| x.id).collect()),
            ("stair", m.stairs.iter().map(|x| x.id).collect()),
            ("railing", m.railings.iter().map(|x| x.id).collect()),
            ("cabinet", m.cabinets.iter().map(|x| x.id).collect()),
            ("fixture", m.fixtures.iter().map(|x| x.id).collect()),
            ("countertop", m.countertops.iter().map(|x| x.id).collect()),
            ("electrical", m.electrical.iter().map(|x| x.id).collect()),
            ("lightfixture", m.lights.iter().map(|x| x.id).collect()),
            ("plant", m.plants.iter().map(|x| x.id).collect()),
            ("moldingline", m.molding_lines.iter().map(|x| x.id).collect()),
            ("soffit", m.soffits.iter().map(|x| x.id).collect()),
        ];
        kinds.iter().flat_map(|(kind, ids)| ids.iter().map(|id| handle(kind, id.0))).collect()
    }

    /// Two floors with rooms, a door, windows, devices, a stair, cabinets, a fixture, a countertop, a light, a
    /// plant, a moulding, a soffit, a deck and a roof.
    fn house() -> Session {
        let mut s = Session::new();
        let ring = [[0, 0], [10, 0], [10, 8], [0, 8]];
        run(&mut s, "wall", json!({ "points": ring, "closed": true, "thickness": 0.2, "level": 0 }));
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "wall", json!({ "points": ring, "closed": true, "thickness": 0.2, "level": 1 }));
        run(&mut s, "wall", json!({ "points": [[6, 0], [6, 8]], "thickness": 0.1, "level": 0 }));
        run(&mut s, "wall", json!({ "points": [[12, 0], [15, 0]], "arc": { "through": [13.5, 1.0] }, "thickness": 0.1, "level": 0 }));
        run(&mut s, "door", json!({ "wall": "w8", "offset": 2.0, "width": 0.9, "height": 2.1, "swing": "out" }));
        run(&mut s, "window", json!({ "wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "room.edit", json!({ "id": "r0", "name": "Study" }));
        run(&mut s, "outlet", json!({ "kind": "duplex", "wall": "w8", "offset": 6.0, "side": "left" }));
        run(&mut s, "stair", json!({ "start": [1.0, 2.0], "direction": 0.0, "width": 0.9, "fromLevel": 0, "toLevel": 1 }));
        run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w1", "offset": 3.0, "width": 0.9 }));
        run(&mut s, "fixture", json!({ "kind": "toilet", "wall": "w1", "offset": 6.0 }));
        run(&mut s, "countertop", json!({ "polygon": [[7, 5], [9, 5], [9, 5.6], [7.5, 5.6]], "top": 0.9, "thickness": 0.04 }));
        run(&mut s, "lightfixture", json!({ "at": [3.0, 5.0] }));
        run(&mut s, "plant", json!({ "species": "Sugar Maple", "at": [-4.0, 3.0] }));
        run(&mut s, "moldingline", json!({ "points": [[7, 1], [9, 1], [9, 2]], "elevation": 1.0, "inset": 0.05 }));
        run(&mut s, "soffit", json!({ "polygon": [[7, 6], [9, 6], [9, 7]], "depth": 0.3 }));
        run(&mut s, "deck", json!({ "polygon": [[2, -4], [6, -4], [6, -1], [2, -1], [2, -4]], "height": 0.3 }));
        run(&mut s, "roofauto", json!({ "level": 1 }));
        s
    }

    /// Every plan point the model draws, by what draws it.
    fn drawn(m: &ArchModel) -> Vec<(String, Vec2)> {
        let mut out: Vec<(String, Vec2)> = Vec::new();
        let mut add = |what: String, lines: Vec<Vec<Vec2>>| out.extend(lines.into_iter().flatten().map(|p| (what.clone(), p)));
        for w in &m.walls {
            for (band, ring) in wall_layer_polygons(w) {
                add(format!("wall {band}"), vec![ring]);
            }
        }
        m.openings.iter().for_each(|o| add("opening".into(), opening_symbol(m, o).map(|s| s.polylines).unwrap_or_default()));
        m.electrical.iter().for_each(|e| add("device".into(), vec![vec![cadcraft_arch::electrical::place_device(m, e).unwrap().at]]));
        for r in &m.rooms {
            add(format!("room {} {:?}", r.name, r.room_type), vec![r.polygon.clone()]);
            add(format!("holes {}", r.name), r.holes.clone());
        }
        for s in &m.stairs {
            let parts = cadcraft_arch::stair_layout::stair_parts(m, s).unwrap();
            add("stair".into(), parts.flights.iter().map(|f| f.footprint().to_vec()).chain([parts.outline()]).collect());
            add("well".into(), vec![s.well.clone()]);
        }
        m.railings.iter().for_each(|r| add("railing".into(), vec![r.path.clone()]));
        m.cabinets.iter().for_each(|c| add("cabinet".into(), cabinet_symbol_in(m, c)));
        m.fixtures.iter().for_each(|f| add("fixture".into(), fixture_symbol(f)));
        m.countertops.iter().for_each(|c| add("countertop".into(), vec![c.polygon.clone()]));
        m.lights.iter().for_each(|l| add("light".into(), vec![vec![l.position]]));
        m.plants.iter().for_each(|p| add("plant".into(), vec![vec![p.position]]));
        m.molding_lines.iter().for_each(|l| add("molding".into(), vec![l.points.clone()]));
        m.soffits.iter().for_each(|x| add("soffit".into(), vec![x.polygon.clone()]));
        for p in m.roofs.iter().flat_map(|r| &r.planes) {
            add("roof".into(), vec![p.ring.clone()]);
        }
        out
    }

    /// Every point of `was`, taken by `m`, is drawn in `now` by the same kind of thing.
    fn assert_went(was: &ArchModel, now: &ArchModel, m: &Mat3) {
        let now = drawn(now);
        for (what, p) in drawn(was) {
            let q = m.apply(p);
            assert!(now.iter().any(|(w, r)| *w == what && r.dist(q) < 1e-6), "{what} at {p:?} is not at {q:?}");
        }
    }

    #[test]
    fn a_whole_house_moves_turns_and_mirrors_with_everything_in_it() {
        let c = Vec2::new(3.0, -2.0);
        for (cmd, p, m) in [
            ("move", json!({ "delta": [25.0, 4.0] }), Mat3::translate(Vec2::new(25.0, 4.0))),
            ("move", json!({ "delta": [4.0, 0.5] }), Mat3::translate(Vec2::new(4.0, 0.5))),
            ("rotate", json!({ "base": [3.0, -2.0], "angle": 30.0 }), Mat3::rotate_about(c, 30f64.to_radians())),
            ("mirror", json!({ "p1": [3.0, -2.0], "p2": [4.0, 1.0], "erase": true }), Mat3::mirror(c, Vec2::new(4.0, 1.0))),
        ] {
            let mut s = house();
            let was = arch(&s);
            let mut p = p;
            p["handles"] = json!(all(&was));
            run(&mut s, cmd, p);
            let mut now = arch(&s);
            assert_went(&was, &now, &m);
            assert_went(&now, &was, &m.inverse().unwrap());
            assert_eq!(now.validate(), was.clone().validate(), "{cmd}");
            let names = |m: &ArchModel| m.rooms.iter().map(|r| (r.id, r.name.clone())).collect::<Vec<_>>();
            assert_eq!(names(&now), names(&was), "{cmd}");
            run(&mut s, "undo", json!({}));
            assert_eq!(arch(&s), was, "{cmd}: one undo step");
        }
    }

    #[test]
    fn a_copy_of_a_house_is_a_second_whole_house() {
        let mut s = house();
        run(&mut s, "paint.material", json!({ "material": "#c04020", "target": "wall/w1/left", "scope": "component" }));
        let was = arch(&s);
        run(&mut s, "copy", json!({ "handles": all(&was), "delta": [40.0, 0.0] }));
        let mut now = arch(&s);
        assert_went(&was, &now, &Mat3::translate(Vec2::new(40.0, 0.0)));
        assert_went(&was, &now, &Mat3::translate(Vec2::ZERO));
        for (what, a, b) in [
            ("walls", was.walls.len(), now.walls.len()),
            ("openings", was.openings.len(), now.openings.len()),
            ("devices", was.electrical.len(), now.electrical.len()),
            ("rooms", was.rooms.len(), now.rooms.len()),
            ("stairs", was.stairs.len(), now.stairs.len()),
            ("railings", was.railings.len(), now.railings.len()),
            ("cabinets", was.cabinets.len(), now.cabinets.len()),
        ] {
            assert_eq!(b, 2 * a, "{what}");
        }
        assert_eq!(now.roofs.len(), was.roofs.len(), "the automatic roof covers both houses");
        assert_eq!(now.paints.len(), 2 * was.paints.len());
        assert_eq!(now.stairs[1].well_room, Some(now.rooms.iter().filter(|r| r.room_type == RoomType::OpenBelow).nth(1).unwrap().id));
        assert_eq!(now.validate(), Vec::<String>::new());
    }

    #[test]
    fn a_door_copied_by_itself_keeps_its_paint() {
        let mut s = house();
        for part in ["leaf", "frame"] {
            run(&mut s, "paint.material", json!({ "material": "#c04020", "target": format!("opening/o0/{part}"), "scope": "component" }));
        }
        let was = arch(&s);
        run(&mut s, "copy", json!({ "handles": [handle("opening", 0)], "delta": [-2.6, 6.0] }));
        let now = arch(&s);
        let id = now.openings.last().unwrap().id;
        assert_eq!(now.openings.len(), was.openings.len() + 1);
        for part in ["leaf", "frame"] {
            assert_eq!(now.paints.get(&format!("opening/o{}/{part}", id.0)), was.paints.get(&format!("opening/o0/{part}")), "{part}");
        }
        assert_eq!(now.paints.len(), was.paints.len() + 2);
        run(&mut s, "undo", json!({}));
        run(&mut s, "move", json!({ "handles": [handle("opening", 0)], "delta": [-2.6, 6.0] }));
        assert_eq!(arch(&s).paints, was.paints, "a move adds none");
    }

    #[test]
    fn a_door_slides_along_its_wall_goes_to_another_and_is_refused_without_one() {
        let mut s = house();
        let door = |s: &Session| arch(s).openings[0].clone();
        run(&mut s, "move", json!({ "handles": [handle("opening", 0)], "delta": [0.4, 1.0] }));
        assert_eq!(door(&s).host, ArchId(8));
        assert!((door(&s).offset - 3.0).abs() < 1e-9);
        // Onto the long wall at the back.
        run(&mut s, "move", json!({ "handles": [handle("opening", 0)], "delta": [-3.0, 5.0] }));
        assert_eq!(door(&s).host, ArchId(2));
        assert!((door(&s).offset - 7.0).abs() < 1e-9, "{}", door(&s).offset);
        let was = arch(&s);
        for (delta, why) in [(json!([0.0, -20.0]), "needs a wall"), (json!([-2.8, 0.0]), "does not fit")] {
            let e = s.execute("move", &json!({ "handles": [handle("opening", 0)], "delta": delta })).expect_err("refused").to_string();
            assert!(e.contains(why), "{e}");
            assert_eq!(arch(&s), was);
        }
        let n = run(&mut s, "copy", json!({ "handles": [handle("opening", 0)], "delta": [2.0, 0.0] }));
        assert_eq!(n["handles"].as_array().unwrap().len(), 1);
        assert_eq!(arch(&s).openings.len(), was.openings.len() + 1);
    }

    #[test]
    fn a_wall_moved_alone_takes_its_door_and_the_rooms_beside_it_follow() {
        let mut s = house();
        let was = arch(&s);
        run(&mut s, "move", json!({ "handles": [handle("wall", 8), handle("opening", 0)], "delta": [1.0, 0.0] }));
        let now = arch(&s);
        assert_eq!(now.openings[0], was.openings[0], "the door is where it was on its wall");
        let study = |m: &ArchModel| m.rooms.iter().find(|r| r.name == "Study").unwrap().interior_area;
        assert!(((study(&now) - study(&was)).abs() - 7.8).abs() < 1e-6, "{} then {}", study(&was), study(&now));
    }

    #[test]
    fn a_sink_stays_in_its_cabinet() {
        let mut s = house();
        let sink = {
            let m = &mut s.doc_mut().unwrap().arch;
            let mut f = cadcraft_doc::arch::Furnishing { symbol: "sym".into(), name: "Sink".into(), ..Default::default() };
            f.host = FurnishingHost::Cabinet { cabinet: ArchId(0) };
            m.push_furnishing(f)
        };
        run(&mut s, "move", json!({ "handles": [handle("cabinet", 0)], "delta": [0.0, 1.0] }));
        let f = arch(&s).furnishing(sink).unwrap().clone();
        assert_eq!((f.at, f.host), ([0.0, 1.0], FurnishingHost::Cabinet { cabinet: ArchId(0) }));
        run(&mut s, "copy", json!({ "handles": [handle("cabinet", 0)], "delta": [0.0, 1.0] }));
        assert_eq!(
            arch(&s).furnishings.iter().map(|f| f.host.clone()).collect::<Vec<_>>(),
            [0, 1].map(|c| FurnishingHost::Cabinet { cabinet: ArchId(c) })
        );
    }

    #[test]
    fn what_only_follows_stays_and_is_told_and_nothing_is_scaled() {
        let mut s = house();
        let was = arch(&s);
        let study = was.rooms.iter().find(|r| r.name == "Study").unwrap().id.0;
        let h = handle("room", study);
        let r = run(&mut s, "move", json!({ "handles": [h.clone()], "delta": [1.0, 0.0] }));
        assert_eq!((&r["moved"], &r["skipped"]), (&json!(0), &json!([h])));
        assert_eq!(arch(&s), was, "a room between walls goes with its walls");
        let e = s.execute("scale", &json!({ "handles": [handle("wall", 0)], "base": [0, 0], "factor": 2.0 })).expect_err("refused").to_string();
        assert!(e.contains("keep their size"), "{e}");
        assert_eq!(arch(&s), was);
        // A roof moved by hand is no longer the automatic one.
        run(&mut s, "move", json!({ "handles": [handle("roof", 0)], "delta": [1.0, 0.0] }));
        assert!(arch(&s).roofs[0].hand_edited);
        s.doc_mut().unwrap().layers.iter_mut().filter(|l| l.name == "A-WALL").for_each(|l| l.locked = true);
        let was = arch(&s);
        run(&mut s, "move", json!({ "handles": [handle("wall", 0)], "delta": [1.0, 0.0] }));
        assert_eq!(arch(&s), was, "a locked layer stays");
    }

    fn furnishing(s: &mut Session, host: FurnishingHost) -> ArchId {
        let f = cadcraft_doc::arch::Furnishing { symbol: "sym".into(), name: "Set in".into(), host, ..Default::default() };
        s.doc_mut().unwrap().arch.push_furnishing(f)
    }

    #[test]
    fn a_refused_copy_leaves_no_copies_behind() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0]] }));
        run(&mut s, "door", json!({ "wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1 }));
        run(&mut s, "line", json!({ "points": [[0, 5], [1, 5]] }));
        let line = s.doc().unwrap().model.handles()[0].hex();
        let (was, steps) = (s.doc().unwrap().clone(), s.state().unwrap().undo.len());
        let e = s.execute("copy", &json!({ "handles": [line, handle("opening", 0)], "delta": [2.0, 0.0], "count": 6 })).expect_err("too many");
        assert!(e.to_string().contains("o"), "{e}");
        assert_eq!(s.doc().unwrap().arch, was.arch);
        assert_eq!(s.doc().unwrap().model.handles(), was.model.handles());
        assert_eq!(s.state().unwrap().undo.len(), steps, "nothing to undo");
    }

    #[test]
    fn a_drawn_tray_and_its_strip_go_with_the_walls_round_the_room() {
        for (cmd, p, m) in [
            ("move", json!({ "delta": [20.0, 0.0] }), Mat3::translate(Vec2::new(20.0, 0.0))),
            ("mirror", json!({ "p1": [-1.0, 0.0], "p2": [-1.0, 1.0], "erase": true }), Mat3::mirror(Vec2::new(-1.0, 0.0), Vec2::new(-1.0, 1.0))),
        ] {
            let mut s = Session::new();
            run(&mut s, "wall", json!({ "points": [[0, 0], [6, 0], [6, 5], [0, 5]], "closed": true, "thickness": 0.2 }));
            run(&mut s, "roomdetect", json!({}));
            run(&mut s, "roofauto", json!({}));
            run(&mut s, "tray", json!({ "polygon": [[1, 1], [5, 1], [5, 4], [1, 4], [1, 1]], "depth": 0.2 }));
            run(&mut s, "lightfixture", json!({ "points": [[1, 1], [5, 1], [5, 4], [1, 4]], "closed": true, "facing": "out" }));
            s.doc_mut().unwrap().arch.lights[0].tray = Some(ArchId(0));
            let was = arch(&s);
            let shines = |m: &ArchModel| cadcraft_arch::light::strip_samples(m, &m.lights[0]);
            // With the walls alone, and with the tray, the light and the room picked too.
            let walls: Vec<String> = (0..4).map(|w| handle("wall", w)).collect();
            let mut more = walls.clone();
            more.extend([handle("tray", 0), handle("lightfixture", 0), handle("room", 0)]);
            for picked in [walls, more] {
                let mut p = p.clone();
                p["handles"] = json!(picked);
                assert_eq!(run(&mut s, cmd, p)["skipped"], json!([]));
                let now = arch(&s);
                for q in &was.trays[0].polygon {
                    assert!(now.trays[0].polygon.iter().any(|r| r.dist(m.apply(*q)) < 1e-9), "{cmd}: the tray is not at {:?}", m.apply(*q));
                }
                for (at, out, _) in shines(&was) {
                    let (to, dir) = (m.apply(at.xy()), m.apply_vec(out.xy()));
                    assert!(shines(&now).iter().any(|(p, n, _)| p.xy().dist(to) < 1e-6 && n.xy().dist(dir) < 1e-6), "{cmd}: strip at {to:?}");
                }
                assert_eq!(now.clone().validate(), was.clone().validate());
                run(&mut s, "undo", json!({}));
            }
        }
    }

    #[test]
    fn an_automatic_roof_goes_with_its_house_past_a_wall_that_stands_free() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2 }));
        run(&mut s, "roofauto", json!({}));
        run(&mut s, "wall", json!({ "points": [[14, 0], [14, 5]], "thickness": 0.2, "exterior": true }));
        run(&mut s, "wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1, "exterior": false }));
        let was = arch(&s);
        let points = |m: &ArchModel, i: usize| -> Vec<Vec2> { m.roofs[i].planes.iter().flat_map(|p| p.ring.clone()).collect() };
        let went = |a: &[Vec2], b: &[Vec2], by: Vec2| a.iter().all(|p| b.iter().any(|q| q.dist(*p + by) < 1e-6));
        let house: Vec<String> = (0..4).map(|w| handle("wall", w)).chain([handle("wall", 4), handle("wall", 5), handle("roof", 0)]).collect();
        let by = Vec2::new(20.0, 0.0);
        run(&mut s, "move", json!({ "handles": house, "delta": [20, 0] }));
        let now = arch(&s);
        assert!(went(&points(&was, 0), &points(&now, 0), by) && !now.roofs[0].hand_edited, "still the automatic roof");
        run(&mut s, "undo", json!({}));
        run(&mut s, "copy", json!({ "handles": house, "delta": [20, 0] }));
        let now = arch(&s);
        assert_eq!(now.roofs.len(), 2);
        assert!(went(&points(&was, 0), &points(&now, 1), by));
        run(&mut s, "undo", json!({}));
        // With an inside wall only, the roof goes by itself.
        run(&mut s, "move", json!({ "handles": [handle("wall", 5), handle("roof", 0)], "delta": [1, 0] }));
        assert!(went(&points(&was, 0), &points(&arch(&s), 0), Vec2::new(1.0, 0.0)));
    }

    #[test]
    fn an_appliance_between_two_cabinets_goes_with_both() {
        let mut s = house();
        run(&mut s, "cabinet", json!({ "kind": "base", "at": [7.0, 7.9], "rotation": 180, "width": 0.6 }));
        let host = FurnishingHost::Gap { left: ArchId(0), right: ArchId(1) };
        let washer = furnishing(&mut s, host.clone());
        run(&mut s, "move", json!({ "handles": [handle("cabinet", 0)], "delta": [0.0, 1.0] }));
        assert_eq!(arch(&s).furnishing(washer).unwrap().at, [0.0, 0.0], "one neighbour does not take it");
        let both = json!([handle("cabinet", 0), handle("cabinet", 1)]);
        run(&mut s, "move", json!({ "handles": both, "delta": [0.0, 1.0] }));
        let f = arch(&s).furnishing(washer).unwrap().clone();
        assert_eq!((f.at, f.host), ([0.0, 1.0], host));
        run(&mut s, "copy", json!({ "handles": both, "delta": [0.0, 1.0] }));
        assert_eq!(arch(&s).furnishings.last().unwrap().host, FurnishingHost::Gap { left: ArchId(2), right: ArchId(3) });
    }

    #[test]
    fn a_soffit_over_cabinets_goes_only_with_them_and_turns_with_them() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [6, 0], [6, 5], [0, 5]], "closed": true, "thickness": 0.2 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "cabinet", json!({ "kind": "wall", "wall": "w1", "offset": 2.0, "width": 0.9 }));
        run(&mut s, "soffit", json!({ "over": ["cb0"] }));
        let was = arch(&s);
        let sf = handle("soffit", 0);
        for cmd in ["move", "copy"] {
            let r = run(&mut s, cmd, json!({ "handles": [sf], "delta": [1, 0] }));
            assert_eq!(r["skipped"], json!([sf]), "{cmd}");
            assert_eq!(arch(&s), was, "{cmd}");
        }
        let ring = |m: &ArchModel| cadcraft_arch::ceiling::soffit::soffit_ring(m, &m.soffits[0]).expect("an outline");
        let all = json!([handle("wall", 0), handle("wall", 1), handle("wall", 2), handle("wall", 3), handle("cabinet", 0), sf]);
        for angle in [180.0, 90.0, 90.0, 37.0] {
            let before = arch(&s);
            run(&mut s, "rotate", json!({ "handles": all, "base": [0, 0], "angle": angle }));
            let m = Mat3::rotate_about(Vec2::ZERO, f64::to_radians(angle));
            for p in ring(&before) {
                assert!(ring(&arch(&s)).iter().any(|q| q.dist(m.apply(p)) < 1e-6), "{angle}");
            }
        }
    }

    #[test]
    fn a_copy_tells_what_it_left_out_not_what_a_move_would() {
        let mut s = house();
        let was = arch(&s);
        let study = handle("room", was.rooms.iter().find(|r| r.name == "Study").unwrap().id.0);
        let r = run(&mut s, "copy", json!({ "handles": [study], "delta": [30, 0] }));
        assert_eq!((r["handles"].as_array().map(Vec::len), &r["skipped"]), (Some(1), &json!([])));
        run(&mut s, "elevation", json!({ "side": "south" }));
        let view = handle("view", 0);
        let r = run(&mut s, "copy", json!({ "handles": [view], "delta": [30, 0] }));
        assert_eq!((&r["handles"], &r["skipped"]), (&json!([]), &json!([view])));
    }

    #[test]
    fn undo_inside_the_copy_tool_takes_a_copied_wall_back() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [4, 0]] }));
        s.set_selection(vec![object_handle("wall", ArchId(0)).unwrap()]);
        s.start("copy").unwrap();
        for i in [Vec2::ZERO, Vec2::new(0.0, 3.0)] {
            s.input(crate::prompt::Input::Point(i)).unwrap();
        }
        assert_eq!(arch(&s).walls.len(), 2);
        s.input(crate::prompt::Input::Keyword("Undo".into())).unwrap();
        assert_eq!(arch(&s).walls.len(), 1);
    }

    #[test]
    fn a_niche_goes_only_on_a_wall_thick_enough() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [6, 0]], "thickness": 0.2 }));
        run(&mut s, "wall", json!({ "points": [[0, 2], [6, 2]], "thickness": 0.08 }));
        run(&mut s, "niche", json!({ "wall": "w0", "offset": 3.0, "depth": 0.1 }));
        let was = arch(&s);
        let e = s.execute("move", &json!({ "handles": [handle("opening", 0)], "delta": [0, 2] })).expect_err("too thin").to_string();
        assert!(e.contains("niche"), "{e}");
        let e = s.execute("wall.edit", &json!({ "id": "w0", "thickness": 0.1 })).expect_err("too thin").to_string();
        assert!(e.contains("niche"), "{e}");
        assert_eq!(arch(&s), was);
    }

    #[test]
    fn a_stair_with_a_landing_moves_turns_and_mirrors_with_its_house() {
        for (shape, turn) in [("l", "left"), ("l", "right"), ("u", "left"), ("u", "right")] {
            for (cmd, p, m) in [
                ("rotate", json!({ "base": [3.0, -2.0], "angle": 30.0 }), Mat3::rotate_about(Vec2::new(3.0, -2.0), 30f64.to_radians())),
                ("mirror", json!({ "p1": [3.0, -2.0], "p2": [4.0, 1.0], "erase": true }), Mat3::mirror(Vec2::new(3.0, -2.0), Vec2::new(4.0, 1.0))),
            ] {
                let mut s = house();
                run(&mut s, "stair.edit", json!({ "id": "s0", "shape": shape, "turn": turn, "risersToLanding": 6 }));
                let was = arch(&s);
                let mut p = p;
                p["handles"] = json!(all(&was));
                run(&mut s, cmd, p);
                assert_went(&was, &arch(&s), &m);
                assert_went(&arch(&s), &was, &m.inverse().unwrap());
            }
        }
    }

    #[test]
    fn a_wall_is_not_made_too_low_for_a_door_on_a_raised_floor() {
        let mut s = house();
        run(&mut s, "room.edit", json!({ "id": "r0", "floorHeight": 0.3 }));
        run(&mut s, "room.edit", json!({ "id": "r1", "floorHeight": 0.3 }));
        let was = arch(&s);
        let e = s.execute("wall.edit", &json!({ "id": "w8", "height": 2.3 })).expect_err("too low").to_string();
        assert!(e.contains("door o0"), "{e}");
        assert_eq!(arch(&s), was);
    }

    #[test]
    fn a_roof_copied_alone_says_why_not() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2 }));
        run(&mut s, "roofauto", json!({}));
        let was = arch(&s);
        let r = run(&mut s, "copy", json!({ "handles": [handle("roof", 0)], "delta": [20, 0] }));
        assert_eq!(r["handles"].as_array().unwrap().len(), 0);
        assert_eq!(r["leftOut"].as_array().unwrap().len(), 1);
        assert_eq!(r["leftOut"][0]["id"], arch_object(cadcraft_doc::arch::object_handle("roof", ArchId(0)).unwrap()).unwrap().label);
        assert!(r["leftOut"][0]["why"].as_str().unwrap().contains("follows the walls"));
        assert_eq!(arch(&s), was);
    }

    #[test]
    fn a_railing_left_out_names_its_stair() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2 }));
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "level": 1 }));
        run(&mut s, "stair", json!({ "start": [1.0, 2.0], "direction": 0.0, "width": 0.9, "fromLevel": 0, "toLevel": 1 }));
        let was = arch(&s);
        // The railing is created by the stair, usually r0.
        let r = run(&mut s, "copy", json!({ "handles": [handle("railing", 0)], "delta": [20, 0] }));
        assert_eq!(r["handles"].as_array().unwrap().len(), 0);
        assert_eq!(r["leftOut"].as_array().unwrap().len(), 1);
        assert_eq!(r["leftOut"][0]["id"], arch_object(cadcraft_doc::arch::object_handle("railing", ArchId(0)).unwrap()).unwrap().label);
        assert!(r["leftOut"][0]["why"].as_str().unwrap().contains("belongs to s0"));
        assert_eq!(arch(&s), was);
    }

    #[test]
    fn a_whole_house_leaves_nothing_out() {
        let mut s = house();
        let was = arch(&s);
        let r = run(&mut s, "copy", json!({ "handles": all(&was), "delta": [40, 0] }));
        assert!(r["leftOut"].is_null() || r["leftOut"].as_array().map_or(true, |a| a.is_empty()));
        assert_eq!(r["skipped"].as_array().unwrap().len(), 0);
    }
}
